#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Test setup and assertions must fail immediately on unexpected errors"
)]

use application::authentication::IdentityRepository;
use application::invitations::Invitations;
use application::{Actor, Organizations, Secrets};
use domain::{Error, InvitationId, OrganizationId};
use infrastructure::postgres::Database;
use infrastructure::system::{SystemIds, SystemSecrets};
use std::sync::Arc;
use uuid::Uuid;
struct FixedClock(jiff::Timestamp);
impl application::Clock for FixedClock {
    fn now(&self) -> jiff::Timestamp {
        self.0
    }
}

async fn login(db: &Database) -> (Actor, String) {
    let email = format!("{}@example.test", Uuid::now_v7());
    let link = SystemSecrets.token();
    db.issue_login(&email, &link).await.unwrap();
    let actor = db
        .consume_login(&link, &SystemSecrets.token())
        .await
        .unwrap();
    (actor, email)
}

async fn assert_undelivered_invitation(db: &Database, id: InvitationId) {
    let undelivered: bool =
        sqlx::query_scalar("SELECT token_hash IS NULL FROM invitations WHERE id=$1")
            .bind(id.into_uuid())
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert!(
        undelivered,
        "new invitations must start without a token hash"
    );
    assert!(
        sqlx::query("UPDATE invitations SET accepted_at=clock_timestamp() WHERE id=$1")
            .bind(id.into_uuid())
            .execute(&db.pool)
            .await
            .is_err(),
        "undelivered invitations must not transition to accepted"
    );
}

async fn assert_database_lifecycle_guards(
    db: &Database,
    accepted: InvitationId,
    revoked: InvitationId,
    expired: InvitationId,
) {
    for (statement, id) in [
        (
            "UPDATE invitations SET revoked_at=clock_timestamp() WHERE id=$1",
            accepted,
        ),
        (
            "UPDATE invitations SET accepted_at=clock_timestamp() WHERE id=$1",
            revoked,
        ),
        (
            "UPDATE invitations SET revoked_at=clock_timestamp() WHERE id=$1",
            expired,
        ),
        (
            "UPDATE invitations SET token_hash=sha256(uuid_send(id)) WHERE id=$1",
            expired,
        ),
        (
            "UPDATE invitations SET email='tampered@example.test' WHERE id=$1",
            expired,
        ),
    ] {
        assert!(
            sqlx::query(statement)
                .bind(id.into_uuid())
                .execute(&db.pool)
                .await
                .is_err(),
            "database must reject illegal invitation transition: {statement}"
        );
    }
}

async fn deliver(db: &Database, org: OrganizationId, id: InvitationId) -> String {
    let token = SystemSecrets.token();
    assert!(
        db.prepare_invitation_delivery(org.into_uuid(), id.into_uuid(), &token)
            .await
            .unwrap()
            .is_some()
    );
    token
}

#[tokio::test]
async fn concurrent_invitation_acceptance_is_mailbox_request_and_token_bound() {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let db = Arc::new(Database::new(pool).unwrap());
    let (admin, _) = login(&db).await;
    let (member, email) = login(&db).await;
    let organizations = Organizations::new(db.clone(), Arc::new(SystemIds));
    let org = organizations
        .create(&admin, "Invitations".into())
        .await
        .unwrap();
    let fixed_now = jiff::Timestamp::from_second(jiff::Timestamp::now().as_second() + 300).unwrap();
    let service = Invitations::new(
        db.clone(),
        Arc::new(SystemIds),
        Arc::new(FixedClock(fixed_now)),
    );
    let invitation = service
        .invite(
            &admin,
            org,
            &format!(" {} ", email.to_ascii_uppercase()),
            false,
        )
        .await
        .unwrap();
    let expires_at: jiff_sqlx::Timestamp =
        sqlx::query_scalar("SELECT expires_at FROM invitations WHERE id=$1")
            .bind(invitation.into_uuid())
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(
        expires_at.to_jiff(),
        fixed_now + jiff::SignedDuration::from_hours(24)
    );
    assert_undelivered_invitation(&db, invitation).await;
    let token = deliver(&db, org, invitation).await;
    let other_org = organizations
        .create(&admin, "Elsewhere".into())
        .await
        .unwrap();
    let missing_org: OrganizationId = Uuid::now_v7().into();
    let wrong_token = SystemSecrets.token();
    for (actor, requested_org, id, secret) in [
        (&admin, org, invitation, &token),
        (&member, other_org, invitation, &token),
        (&member, missing_org, invitation, &token),
        (&member, org, Uuid::now_v7().into(), &token),
        (&member, org, invitation, &wrong_token),
    ] {
        assert_eq!(
            service.accept(actor, requested_org, id, secret).await,
            Err(Error::Forbidden)
        );
    }
    assert_eq!(
        service.invite(&member, missing_org, &email, false).await,
        Err(Error::Forbidden)
    );
    assert_eq!(
        service
            .revoke_invitation(&member, missing_org, invitation)
            .await,
        Err(Error::Forbidden)
    );
    let (a, b) = tokio::join!(
        service.accept(&member, org, invitation, &token),
        service.accept(&member, org, invitation, &token)
    );
    assert!(matches!(
        (a, b),
        (Ok(()), Err(Error::Forbidden)) | (Err(Error::Forbidden), Ok(()))
    ));

    // Accepting a second invitation must not elevate an existing member.
    let duplicate = service.invite(&admin, org, &email, true).await.unwrap();
    let token = deliver(&db, org, duplicate).await;
    service
        .accept(&member, org, duplicate, &token)
        .await
        .unwrap();
    let is_admin: bool = sqlx::query_scalar(
        "SELECT is_admin FROM memberships WHERE organization_id=$1 AND user_id=$2",
    )
    .bind(org.into_uuid())
    .bind(member.user_id.into_uuid())
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert!(!is_admin);

    assert_invitation_controls(&db, &service, org, &admin, &member, &email).await;
}

async fn assert_invitation_controls(
    db: &Database,
    service: &Invitations,
    org: OrganizationId,
    admin: &Actor,
    member: &Actor,
    member_email: &str,
) {
    let (other, other_email) = login(db).await;
    assert_eq!(
        service.invite(member, org, &other_email, true).await,
        Err(Error::Forbidden)
    );

    let grant = service
        .invite(admin, org, &other_email, true)
        .await
        .unwrap();
    assert_eq!(
        service.revoke_invitation(member, org, grant).await,
        Err(Error::Forbidden)
    );
    let token = deliver(db, org, grant).await;
    service.accept(&other, org, grant, &token).await.unwrap();

    // An invited admin can perform administrative actions immediately.
    let cancelled = service
        .invite(&other, org, member_email, false)
        .await
        .unwrap();
    let token = deliver(db, org, cancelled).await;
    service
        .revoke_invitation(&other, org, cancelled)
        .await
        .unwrap();
    let revoked_at: jiff_sqlx::Timestamp =
        sqlx::query_scalar("SELECT revoked_at FROM invitations WHERE id=$1")
            .bind(cancelled.into_uuid())
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(
        service.revoke_invitation(&other, org, cancelled).await,
        Err(Error::NotFound)
    );
    let after_repeat: (jiff_sqlx::Timestamp, i64) = sqlx::query_as(
        "SELECT revoked_at, (SELECT count(*) FROM audit_events WHERE organization_id=$1 AND action='invitation.revoked' AND subject=$2) FROM invitations WHERE id=$2",
    )
    .bind(org.into_uuid())
    .bind(cancelled.into_uuid())
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(after_repeat, (revoked_at, 1));

    // Expired invitations are terminal and must not transition to revoked.
    let expired = service
        .invite(&other, org, member_email, false)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE invitations SET expires_at=clock_timestamp()-interval '1 second' WHERE id=$1",
    )
    .bind(expired.into_uuid())
    .execute(&db.pool)
    .await
    .unwrap();
    assert_eq!(
        service.revoke_invitation(&other, org, expired).await,
        Err(Error::NotFound)
    );
    let expired_state: (bool, i64) = sqlx::query_as(
        "SELECT revoked_at IS NULL, (SELECT count(*) FROM audit_events WHERE organization_id=$1 AND action='invitation.revoked' AND subject=$2) FROM invitations WHERE id=$2",
    )
    .bind(org.into_uuid())
    .bind(expired.into_uuid())
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(expired_state, (true, 0));

    assert_eq!(
        service.accept(member, org, cancelled, &token).await,
        Err(Error::Forbidden)
    );
    assert!(
        db.prepare_invitation_delivery(
            org.into_uuid(),
            cancelled.into_uuid(),
            &SystemSecrets.token()
        )
        .await
        .unwrap()
        .is_none()
    );
    assert_database_lifecycle_guards(db, grant, cancelled, expired).await;
}

#[tokio::test]
async fn invitation_budgets_cap_recipient_and_organization_volume_independently() {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let db = Arc::new(Database::new(pool).unwrap());
    let (admin, _) = login(&db).await;
    let organizations = Organizations::new(db.clone(), Arc::new(SystemIds));
    let org_a = organizations.create(&admin, "Org A".into()).await.unwrap();
    let org_b = organizations.create(&admin, "Org B".into()).await.unwrap();
    let service = Invitations::new(
        db.clone(),
        Arc::new(SystemIds),
        Arc::new(FixedClock(jiff::Timestamp::now())),
    );

    // Per-recipient cap: 5 invitations per 15 minutes across organizations.
    let targeted = format!("{}@example.test", Uuid::now_v7());
    for _ in 0..5 {
        service
            .invite(&admin, org_a, &targeted, false)
            .await
            .unwrap();
    }
    assert_eq!(
        service.invite(&admin, org_a, &targeted, false).await,
        Err(Error::RateLimited)
    );
    assert_eq!(
        service.invite(&admin, org_b, &targeted, false).await,
        Err(Error::RateLimited)
    );
    let targeted_count: i64 = sqlx::query_scalar("SELECT count(*) FROM invitations WHERE email=$1")
        .bind(&targeted)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(targeted_count, 5);

    // Per-organization cap: 20 attempts per 15 minutes; once exhausted, it must not
    // consume an innocent recipient's quota in another organization.
    let org_c = organizations.create(&admin, "Org C".into()).await.unwrap();
    for i in 0..20 {
        let recipient = format!("{i}-{}@example.test", Uuid::now_v7());
        service
            .invite(&admin, org_c, &recipient, false)
            .await
            .unwrap();
    }
    let bystander = format!("bystander-{}@example.test", Uuid::now_v7());
    for _ in 0..6 {
        assert_eq!(
            service.invite(&admin, org_c, &bystander, false).await,
            Err(Error::RateLimited)
        );
    }
    service
        .invite(&admin, org_b, &bystander, false)
        .await
        .unwrap();
}
