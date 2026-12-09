#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Test setup and assertions must fail immediately on unexpected errors"
)]

use application::administration::{Administration, InvitationStatus};
use application::authentication::IdentityRepository;
use application::invitations::Invitations;
use application::{Actor, Organizations, Secrets};
use domain::{Error, InvitationId, OrganizationId};
use infrastructure::postgres::Database;
use infrastructure::system::{SystemIds, SystemSecrets};
use sqlx::PgPool;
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

struct InboxFixture {
    setup: PgPool,
    db: Arc<Database>,
    offers: Arc<Invitations>,
    organizations: Organizations,
    sender: Actor,
    recipient: Actor,
    email: String,
}

impl InboxFixture {
    async fn new() -> Self {
        let setup = PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
            .await
            .unwrap();
        migrate::migrate(&setup).await.unwrap();
        let runtime = PgPool::connect(&std::env::var("DATABASE_URL").unwrap())
            .await
            .unwrap();
        let db = Arc::new(Database::new(runtime).unwrap());
        let (sender, _) = login(&db).await;
        let (recipient, email) = login(&db).await;
        let organizations = Organizations::new(db.clone(), Arc::new(SystemIds));
        let offers = Arc::new(Invitations::new(
            db.clone(),
            Arc::new(SystemIds),
            Arc::new(FixedClock(jiff::Timestamp::now())),
        ));
        Self {
            setup,
            db,
            offers,
            organizations,
            sender,
            recipient,
            email,
        }
    }

    async fn organization(&self, name: &str) -> OrganizationId {
        self.organizations
            .create(&self.sender, name.into())
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn inbox_pages_only_addressed_live_offers_and_grants_no_tenant_write_access() {
    let f = InboxFixture::new().await;
    let a = f.organization("First").await;
    let b = f.organization("Second").await;
    let hidden = f.organization("Hidden").await;
    // Membership in one tenant must neither hide its offers nor be required for others.
    sqlx::query("INSERT INTO memberships(organization_id,user_id,is_admin) VALUES($1,$2,false)")
        .bind(a.into_uuid())
        .bind(f.recipient.user_id.into_uuid())
        .execute(&f.setup)
        .await
        .unwrap();
    let mut ids = (0..56).map(|_| Uuid::now_v7()).collect::<Vec<_>>();
    ids.sort_unstable();
    // 51 pending for this mailbox across two tenants. The hidden tenant has
    // only expired, accepted, revoked, declined, or differently addressed offers.
    sqlx::query(
        "INSERT INTO invitations(id,organization_id,invited_by_user_id,email,is_admin,expires_at,token_hash,accepted_at,revoked_at,declined_at)
         SELECT id,CASE WHEN n>51 THEN $3::uuid WHEN n%2=1 THEN $1::uuid ELSE $2::uuid END,$6,
             CASE WHEN n=56 THEN id::text||'@example.test' ELSE $4 END,n%2=1,
             CASE WHEN n=52 THEN now()-interval '1 day' ELSE now()+interval '1 day' END,
             CASE WHEN n=53 THEN sha256(uuid_send(id)) END,CASE WHEN n=53 THEN now() END,
             CASE WHEN n=54 THEN now() END,CASE WHEN n=55 THEN now() END
         FROM unnest($5::uuid[]) WITH ORDINALITY AS seed(id,n) ORDER BY n DESC"
    ).bind(a.into_uuid()).bind(b.into_uuid()).bind(hidden.into_uuid()).bind(&f.email).bind(&ids)
        .bind(f.sender.user_id.into_uuid()).execute(&f.setup).await.unwrap();
    let page = f
        .offers
        .received_invitations(&f.recipient, None)
        .await
        .unwrap();
    assert_eq!(
        page.iter().map(|i| i.id.into_uuid()).collect::<Vec<_>>(),
        ids[..50]
    );
    for (i, offer) in page.iter().enumerate() {
        let first = i.is_multiple_of(2);
        assert_eq!(offer.organization_id, if first { a } else { b });
        assert_eq!(
            offer.organization_name,
            if first { "First" } else { "Second" }
        );
        assert_eq!(offer.is_admin, first);
    }
    let next = f
        .offers
        .received_invitations(&f.recipient, Some(ids[49].into()))
        .await
        .unwrap();
    assert_eq!(
        next.iter().map(|i| i.id.into_uuid()).collect::<Vec<_>>(),
        [ids[50]]
    );
    for id in &ids[51..] {
        assert_eq!(
            f.offers
                .decline_invitation(&f.recipient, (*id).into())
                .await,
            Err(Error::NotFound)
        );
    }
    assert_read_only_inbox_scope(&f, a, b, &ids[..51]).await;
}

async fn assert_read_only_inbox_scope(
    f: &InboxFixture,
    a: OrganizationId,
    b: OrganizationId,
    expected: &[Uuid],
) {
    let mut connection = f.db.pool.acquire().await.unwrap();
    let mut scope = sqlx::Connection::begin(&mut *connection).await.unwrap();
    sqlx::query("SELECT set_config('app.invitation_recipient',$1,true)")
        .bind(&f.email)
        .execute(&mut *scope)
        .await
        .unwrap();
    let visible: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM invitations ORDER BY id")
        .fetch_all(&mut *scope)
        .await
        .unwrap();
    assert_eq!(visible, expected);
    let visible_orgs: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM organizations")
        .fetch_all(&mut *scope)
        .await
        .unwrap();
    assert_eq!(visible_orgs.len(), 2);
    assert!(visible_orgs.contains(&a.into_uuid()) && visible_orgs.contains(&b.into_uuid()));
    for query in [
        "UPDATE organizations SET name='forbidden' WHERE id=$1",
        "UPDATE invitations SET declined_at=now() WHERE organization_id=$1",
        "DELETE FROM memberships WHERE organization_id=$1",
    ] {
        assert_eq!(
            sqlx::query(query)
                .bind(a.into_uuid())
                .execute(&mut *scope)
                .await
                .unwrap()
                .rows_affected(),
            0
        );
    }
    scope.commit().await.unwrap();
    let leaked: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM invitations) OR EXISTS(SELECT 1 FROM organizations)",
    )
    .fetch_one(&mut *connection)
    .await
    .unwrap();
    assert!(!leaked, "recipient scope must not survive the transaction");
}

#[tokio::test]
async fn concurrent_declines_publish_one_terminal_event_and_block_accept_revoke_and_delivery() {
    let f = InboxFixture::new().await;
    let org = f.organization("Decline").await;
    let id = f
        .offers
        .invite(&f.sender, org, &f.email, true)
        .await
        .unwrap();
    let token = deliver(&f.db, org, id).await;
    assert_eq!(
        f.offers.decline_invitation(&f.sender, id).await,
        Err(Error::NotFound)
    );
    let (a, b) = tokio::join!(
        f.offers.decline_invitation(&f.recipient, id),
        f.offers.decline_invitation(&f.recipient, id)
    );
    assert!(matches!(
        (a, b),
        (Ok(()), Err(Error::NotFound)) | (Err(Error::NotFound), Ok(()))
    ));
    assert_eq!(
        f.offers.accept(&f.recipient, org, id, &token).await,
        Err(Error::Forbidden)
    );
    assert_eq!(
        f.offers.revoke_invitation(&f.sender, org, id).await,
        Err(Error::NotFound)
    );
    assert_eq!(
        f.db.prepare_invitation_delivery(org.into_uuid(), id.into_uuid(), &SystemSecrets.token())
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        f.offers
            .received_invitations(&f.recipient, None)
            .await
            .unwrap(),
        []
    );
    let history = Administration::new(f.db.clone())
        .invitations(&f.sender, org, None)
        .await
        .unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(
        (history[0].id, history[0].status),
        (id, InvitationStatus::Declined)
    );
    assert_decline_record(&f, org, id).await;
}

async fn assert_decline_record(f: &InboxFixture, org: OrganizationId, id: InvitationId) {
    let audit: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT actor_id,subject,correlation_id FROM audit_events WHERE organization_id=$1 AND action='invitation.declined'"
    ).bind(org.into_uuid()).fetch_all(&f.setup).await.unwrap();
    assert_eq!(
        audit,
        [(
            f.recipient.user_id.into_uuid(),
            id.into_uuid(),
            f.recipient.correlation_id
        )]
    );
    let joined: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM memberships WHERE organization_id=$1 AND user_id=$2)",
    )
    .bind(org.into_uuid())
    .bind(f.recipient.user_id.into_uuid())
    .fetch_one(&f.setup)
    .await
    .unwrap();
    assert!(!joined);
    assert!(
        sqlx::query("UPDATE invitations SET declined_at=NULL WHERE id=$1")
            .bind(id.into_uuid())
            .execute(&f.setup)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn decline_rechecks_current_recipient_after_organization_lock_wait() {
    let f = InboxFixture::new().await;
    let org = f.organization("Address change").await;
    let id = f
        .offers
        .invite(&f.sender, org, &f.email, false)
        .await
        .unwrap();
    let mut barrier = f.setup.begin().await.unwrap();
    let blocker: i32 = sqlx::query_scalar(
        "SELECT pg_backend_pid() FROM organizations WHERE id=$1 FOR NO KEY UPDATE",
    )
    .bind(org.into_uuid())
    .fetch_one(&mut *barrier)
    .await
    .unwrap();
    let service = f.offers.clone();
    let recipient = f.recipient.clone();
    let decline = tokio::spawn(async move { service.decline_invitation(&recipient, id).await });
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let waiting: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE $1=ANY(pg_blocking_pids(pid)))",
            )
            .bind(blocker)
            .fetch_one(&f.setup)
            .await
            .unwrap();
            if waiting {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("decline reached its organization lock");
    sqlx::query("UPDATE users SET email=$1 WHERE id=$2")
        .bind(format!("{}@example.test", Uuid::now_v7()))
        .bind(f.recipient.user_id.into_uuid())
        .execute(&mut *barrier)
        .await
        .unwrap();
    barrier.commit().await.unwrap();
    assert_eq!(decline.await.unwrap(), Err(Error::NotFound));
    assert_eq!(
        f.offers
            .received_invitations(&f.recipient, None)
            .await
            .unwrap(),
        []
    );
    sqlx::query("UPDATE sessions SET revoked_at=now() WHERE id=$1")
        .bind(f.recipient.session_id.into_uuid())
        .execute(&f.setup)
        .await
        .unwrap();
    assert_eq!(
        f.offers.received_invitations(&f.recipient, None).await,
        Err(Error::Unauthenticated)
    );
    assert_eq!(
        f.offers.decline_invitation(&f.recipient, id).await,
        Err(Error::Unauthenticated)
    );
    let state: (bool, i64) = sqlx::query_as(
        "SELECT declined_at IS NULL,(SELECT count(*) FROM audit_events WHERE subject=$1 AND action='invitation.declined') FROM invitations WHERE id=$1"
    ).bind(id.into_uuid()).fetch_one(&f.setup).await.unwrap();
    assert_eq!(state, (true, 0));
}
