#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Test setup and assertions must fail immediately on unexpected errors"
)]

mod support;

use application::administration::Administration;
use application::authentication::IdentityRepository;
use application::invitations::Invitations;
use application::notifications::NotificationCursor;
use application::{Actor, Notifications, Organizations, Projects, Secrets};
use domain::{
    Error, InvitationId, InvitationOutcome, InvitationStatus, NotificationFilter, OrganizationId,
};
use infrastructure::postgres::Database;
use infrastructure::system::{SystemIds, SystemSecrets};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

/// A pass for exercising the workflow behind its CAPTCHA.
fn invite_pass() -> application::CaptchaPass {
    application::CaptchaPass::for_tests(application::CaptchaAction::Invitation)
}
struct FixedClock(jiff::Timestamp);
impl application::Clock for FixedClock {
    fn now(&self) -> jiff::Timestamp {
        self.0
    }
}

async fn assert_database_lifecycle_guards(
    admin: &sqlx::PgPool,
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
            "UPDATE invitations SET email='tampered@example.test' WHERE id=$1",
            expired,
        ),
    ] {
        assert!(
            sqlx::query(statement)
                .bind(id.into_uuid())
                .execute(admin)
                .await
                .is_err(),
            "database must reject illegal invitation transition: {statement}"
        );
    }
}

#[tokio::test]
async fn concurrent_invitation_acceptance_is_mailbox_bound_and_single_use() {
    let support::TestDatabase {
        admin: admin_pool,
        db,
        ..
    } = support::database().await;
    let admin = support::sign_in(&db).await.actor;
    let support::SignedIn {
        actor: member,
        email,
        ..
    } = support::sign_in(&db).await;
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
            invite_pass(),
        )
        .await
        .unwrap();
    let expires_at: jiff_sqlx::Timestamp =
        sqlx::query_scalar("SELECT expires_at FROM invitations WHERE id=$1")
            .bind(invitation.into_uuid())
            .fetch_one(&admin_pool)
            .await
            .unwrap();
    assert_eq!(
        expires_at.to_jiff(),
        fixed_now + jiff::SignedDuration::from_hours(24)
    );
    let missing_org: OrganizationId = Uuid::now_v7().into();
    for (actor, id) in [(&admin, invitation), (&member, Uuid::now_v7().into())] {
        assert_eq!(service.accept(actor, id).await, Err(Error::NotFound));
    }
    assert_eq!(
        service
            .invite(&member, missing_org, &email, false, invite_pass())
            .await,
        Err(Error::Forbidden)
    );
    assert_eq!(
        service
            .revoke_invitation(&member, missing_org, invitation)
            .await,
        Err(Error::Forbidden)
    );
    let (a, b) = tokio::join!(
        service.accept(&member, invitation),
        service.accept(&member, invitation)
    );
    assert!(matches!(
        (a, b),
        (Ok(()), Err(Error::NotFound)) | (Err(Error::NotFound), Ok(()))
    ));

    // Accepting a second invitation must not elevate an existing member.
    let duplicate = service
        .invite(&admin, org, &email, true, invite_pass())
        .await
        .unwrap();
    service.accept(&member, duplicate).await.unwrap();
    let is_admin: bool = sqlx::query_scalar(
        "SELECT is_admin FROM memberships WHERE organization_id=$1 AND user_id=$2",
    )
    .bind(org.into_uuid())
    .bind(member.user_id.into_uuid())
    .fetch_one(&admin_pool)
    .await
    .unwrap();
    assert!(!is_admin);

    assert_invitation_controls(&db, &admin_pool, &service, org, &admin, &member, &email).await;
}

async fn assert_invitation_controls(
    db: &Database,
    admin_pool: &sqlx::PgPool,
    service: &Invitations,
    org: OrganizationId,
    admin: &Actor,
    member: &Actor,
    member_email: &str,
) {
    let support::SignedIn {
        actor: other,
        email: other_email,
        ..
    } = support::sign_in(db).await;
    assert_eq!(
        service
            .invite(member, org, &other_email, true, invite_pass())
            .await,
        Err(Error::Forbidden)
    );

    let grant = service
        .invite(admin, org, &other_email, true, invite_pass())
        .await
        .unwrap();
    assert_eq!(
        service.revoke_invitation(member, org, grant).await,
        Err(Error::Forbidden)
    );
    service.accept(&other, grant).await.unwrap();

    // An invited admin can perform administrative actions immediately.
    let cancelled = service
        .invite(&other, org, member_email, false, invite_pass())
        .await
        .unwrap();
    service
        .revoke_invitation(&other, org, cancelled)
        .await
        .unwrap();
    let revoked_at: jiff_sqlx::Timestamp =
        sqlx::query_scalar("SELECT revoked_at FROM invitations WHERE id=$1")
            .bind(cancelled.into_uuid())
            .fetch_one(admin_pool)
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
    .fetch_one(admin_pool)
    .await
    .unwrap();
    assert_eq!(after_repeat, (revoked_at, 1));

    // Expired invitations are terminal and must not transition to revoked.
    let expired = service
        .invite(&other, org, member_email, false, invite_pass())
        .await
        .unwrap();
    sqlx::query(
        "UPDATE invitations SET expires_at=clock_timestamp()-interval '1 second' WHERE id=$1",
    )
    .bind(expired.into_uuid())
    .execute(admin_pool)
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
    .fetch_one(admin_pool)
    .await
    .unwrap();
    assert_eq!(expired_state, (true, 0));

    assert_eq!(
        service.accept(member, cancelled).await,
        Err(Error::NotFound)
    );
    assert!(
        db.prepare_invitation_delivery(org.into_uuid(), cancelled.into_uuid(), &SystemSecrets)
            .await
            .unwrap()
            .is_none()
    );
    assert_database_lifecycle_guards(admin_pool, grant, cancelled, expired).await;
}

#[tokio::test]
async fn invitation_budgets_cap_recipient_and_organization_volume_independently() {
    let support::TestDatabase {
        admin: admin_pool,
        db,
        ..
    } = support::database().await;
    let admin = support::sign_in(&db).await.actor;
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
            .invite(&admin, org_a, &targeted, false, invite_pass())
            .await
            .unwrap();
    }
    assert_eq!(
        service
            .invite(&admin, org_a, &targeted, false, invite_pass())
            .await,
        Err(Error::RateLimited)
    );
    assert_eq!(
        service
            .invite(&admin, org_b, &targeted, false, invite_pass())
            .await,
        Err(Error::RateLimited)
    );
    let targeted_count: i64 = sqlx::query_scalar("SELECT count(*) FROM invitations WHERE email=$1")
        .bind(&targeted)
        .fetch_one(&admin_pool)
        .await
        .unwrap();
    assert_eq!(targeted_count, 5);

    // Per-organization cap: 20 attempts per 15 minutes; once exhausted, it must not
    // consume an innocent recipient's quota in another organization.
    let org_c = organizations.create(&admin, "Org C".into()).await.unwrap();
    for i in 0..20 {
        let recipient = format!("{i}-{}@example.test", Uuid::now_v7());
        service
            .invite(&admin, org_c, &recipient, false, invite_pass())
            .await
            .unwrap();
    }
    let bystander = format!("bystander-{}@example.test", Uuid::now_v7());
    for _ in 0..6 {
        assert_eq!(
            service
                .invite(&admin, org_c, &bystander, false, invite_pass())
                .await,
            Err(Error::RateLimited)
        );
    }
    service
        .invite(&admin, org_b, &bystander, false, invite_pass())
        .await
        .unwrap();
}

struct InboxFixture {
    setup: PgPool,
    runtime: PgPool,
    db: Arc<Database>,
    offers: Arc<Invitations>,
    organizations: Organizations,
    sender: Actor,
    recipient: Actor,
    email: String,
}

impl InboxFixture {
    async fn new() -> Self {
        let support::TestDatabase {
            admin: setup,
            runtime,
            db,
        } = support::database().await;
        let sender = support::sign_in(&db).await.actor;
        let support::SignedIn {
            actor: recipient,
            email,
            ..
        } = support::sign_in(&db).await;
        let organizations = Organizations::new(db.clone(), Arc::new(SystemIds));
        let offers = Arc::new(Invitations::new(
            db.clone(),
            Arc::new(SystemIds),
            Arc::new(FixedClock(jiff::Timestamp::now())),
        ));
        Self {
            setup,
            runtime,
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
        "INSERT INTO invitations(id,organization_id,invited_by_user_id,email,is_admin,expires_at,accepted_at,revoked_at,declined_at)
         SELECT id,CASE WHEN n>51 THEN $3::uuid WHEN n%2=1 THEN $1::uuid ELSE $2::uuid END,$6,
             CASE WHEN n=56 THEN id::text||'@example.test' ELSE $4 END,n%2=1,
             CASE WHEN n=52 THEN now()-interval '1 day' ELSE now()+interval '1 day' END,
             CASE WHEN n=53 THEN now() END,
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
    assert_notice_pagination_survives_revocation(&f, a, &ids[..51]).await;
}

async fn assert_notice_pagination_survives_revocation(
    f: &InboxFixture,
    member_org: OrganizationId,
    expected: &[Uuid],
) {
    // Tie offer times down to the microsecond. The cursor must still split
    // ties by ID and page past a boundary that has since become invisible.
    sqlx::query(
        "UPDATE notifications SET occurred_at='2026-01-01T01:02:03.123456Z' WHERE id = ANY($1)",
    )
    .bind(expected)
    .execute(&f.setup)
    .await
    .unwrap();
    let projects = Projects::new(
        f.db.clone(),
        Arc::new(SystemIds),
        Arc::new(FixedClock("2026-01-01T01:02:03.123457Z".parse().unwrap())),
    );
    let project = projects
        .create(&f.sender, member_org, "New project".into())
        .await
        .unwrap();
    let notifications = Notifications::new(f.db.clone());
    assert_eq!(notifications.active_count(&f.recipient).await, Ok(52));
    let first = notifications
        .list(&f.recipient, None, NotificationFilter::Active)
        .await
        .unwrap();
    assert_eq!(first.len(), 50);
    assert_eq!(first[0].notification.subject_id, project.id.into_uuid());
    let boundary = &first[49].notification;
    f.offers
        .revoke_invitation(
            &f.sender,
            boundary.organization_id,
            boundary.subject_id.into(),
        )
        .await
        .unwrap();
    let next = notifications
        .list(
            &f.recipient,
            Some(NotificationCursor {
                occurred_at: boundary.occurred_at,
                id: boundary.id,
            }),
            NotificationFilter::Active,
        )
        .await
        .unwrap();
    let mut visible: Vec<_> = first
        .iter()
        .skip(1)
        .chain(&next)
        .map(|row| row.notification.subject_id)
        .collect();
    visible.sort_unstable();
    assert_eq!(visible, expected);
    assert_eq!(
        notifications.mark_read(&f.recipient, boundary.id).await,
        Err(Error::NotFound)
    );
}

async fn assert_read_only_inbox_scope(
    f: &InboxFixture,
    a: OrganizationId,
    b: OrganizationId,
    expected: &[Uuid],
) {
    let mut connection = f.runtime.acquire().await.unwrap();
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
        .invite(&f.sender, org, &f.email, true, invite_pass())
        .await
        .unwrap();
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
        f.offers.accept(&f.recipient, id).await,
        Err(Error::NotFound)
    );
    assert_eq!(
        f.offers.revoke_invitation(&f.sender, org, id).await,
        Err(Error::NotFound)
    );
    assert!(
        f.db.prepare_invitation_delivery(org.into_uuid(), id.into_uuid(), &SystemSecrets)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        f.offers
            .received_invitations(&f.recipient, None)
            .await
            .unwrap(),
        []
    );
    assert_eq!(
        Notifications::new(f.db.clone())
            .active_count(&f.recipient)
            .await,
        Ok(0)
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
        .invite(&f.sender, org, &f.email, false, invite_pass())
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

#[tokio::test]
async fn invitation_delivery_authenticates_new_and_returning_mailboxes_without_joining() {
    use application::authentication::{LoginAudience, LoginProof, SignInDetails};

    let f = InboxFixture::new().await;
    let org = f.organization("Research").await;
    let sender: String = sqlx::query_scalar("SELECT email FROM users WHERE id=$1")
        .bind(f.sender.user_id.into_uuid())
        .fetch_one(&f.setup)
        .await
        .unwrap();
    let new_email = format!("{}@example.test", Uuid::now_v7());
    for (email, audience) in [
        (&new_email, LoginAudience::New),
        (&f.email, LoginAudience::Returning),
    ] {
        let id = f
            .offers
            .invite(&f.sender, org, email, true, invite_pass())
            .await
            .unwrap();
        let delivery =
            f.db.prepare_invitation_delivery(org.into_uuid(), id.into_uuid(), &SystemSecrets)
                .await
                .unwrap()
                .unwrap();
        assert_eq!(delivery.audience, audience);
        assert_eq!(delivery.email.as_str(), email.as_str());
        assert_eq!(delivery.organization_name, "Research");
        assert_eq!(delivery.inviter_name, sender);

        // No account is created by issuing an invitation or preparing its email.
        let owner: Option<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE email=$1")
            .bind(email)
            .fetch_optional(&f.setup)
            .await
            .unwrap();
        assert_eq!(
            owner,
            match audience {
                LoginAudience::New => None,
                LoginAudience::Returning => Some(f.recipient.user_id.into_uuid()),
            }
        );
        let challenge = &delivery.challenge;
        let proof = match audience {
            LoginAudience::New => LoginProof::code(email, &challenge.code).unwrap(),
            LoginAudience::Returning => LoginProof::Token(&challenge.token),
        };
        let actor =
            f.db.consume_login(proof, &SystemSecrets.token(), SignInDetails::UNKNOWN)
                .await
                .unwrap();
        let inbox = f.offers.received_invitations(&actor, None).await.unwrap();
        let notices = Notifications::new(f.db.clone());
        let page = notices
            .list(&actor, None, NotificationFilter::Active)
            .await
            .unwrap();
        assert_eq!(page.len(), 1);
        let notice = &page[0];
        assert_eq!(notice.notification.subject_id, id.into_uuid());
        assert_eq!(notice.organization_name.as_deref(), Some("Research"));
        assert!(matches!(&notice.notification.payload,
            domain::NotificationPayload::InvitationReceived { inviter_name, outcome: None } if inviter_name == &sender));
        assert!(matches!(&inbox[..], [offer] if offer.id == id && offer.inviter_name == sender));
        assert!(
            f.organizations
                .list(&actor, None, false)
                .await
                .unwrap()
                .is_empty()
        );
        f.offers.accept(&actor, id).await.unwrap();
        assert!(f.organizations.get(&actor, org).await.unwrap().is_admin);
        assert_eq!(notices.active_count(&actor).await, Ok(0));
        assert_eq!(
            f.offers.received_invitations(&actor, None).await,
            Ok(Vec::new())
        );
    }
}

#[tokio::test]
async fn disabling_the_recipient_blocks_invitation_delivery_discovery_and_join() {
    let f = InboxFixture::new().await;
    let org = f.organization("Restricted").await;
    let id = f
        .offers
        .invite(&f.sender, org, &f.email, false, invite_pass())
        .await
        .unwrap();
    sqlx::query("UPDATE users SET disabled=true WHERE id=$1")
        .bind(f.recipient.user_id.into_uuid())
        .execute(&f.setup)
        .await
        .unwrap();
    assert!(
        f.db.prepare_invitation_delivery(org.into_uuid(), id.into_uuid(), &SystemSecrets)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        f.offers.received_invitations(&f.recipient, None).await,
        Err(Error::Unauthenticated)
    );
    assert_eq!(
        f.offers.accept(&f.recipient, id).await,
        Err(Error::Unauthenticated)
    );
    let untouched: bool = sqlx::query_scalar(
        "SELECT accepted_at IS NULL AND NOT EXISTS (
            SELECT 1 FROM memberships WHERE user_id=$2 AND organization_id=$3
         ) FROM invitations WHERE id=$1",
    )
    .bind(id.into_uuid())
    .bind(f.recipient.user_id.into_uuid())
    .bind(org.into_uuid())
    .fetch_one(&f.setup)
    .await
    .unwrap();
    assert!(untouched);
}

#[tokio::test]
async fn accepted_offer_stays_dismissed_for_the_responder_after_leaving() {
    assert_private_decision_history(InvitationOutcome::Accepted).await;
}

#[tokio::test]
async fn declined_offer_stays_dismissed_for_the_responder_without_membership() {
    assert_private_decision_history(InvitationOutcome::Declined).await;
}

async fn transfer_mailbox(f: &InboxFixture, from: &Actor, to: &Actor) {
    let mut tx = f.setup.begin().await.unwrap();
    for (user_id, email) in [
        (from.user_id, format!("{}@example.test", Uuid::now_v7())),
        (to.user_id, f.email.clone()),
    ] {
        sqlx::query("UPDATE users SET email=$2 WHERE id=$1")
            .bind(user_id.into_uuid())
            .bind(email)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
}

async fn assert_private_decision_history(outcome: InvitationOutcome) {
    use domain::{NotificationAudience, NotificationPayload, NotificationState};

    let f = InboxFixture::new().await;
    let org = f.organization("Research").await;
    let id = f
        .offers
        .invite(&f.sender, org, &f.email, false, invite_pass())
        .await
        .unwrap();
    let notices = Notifications::new(f.db.clone());
    let [mut expected]: [_; 1] = notices
        .list(&f.recipient, None, NotificationFilter::Active)
        .await
        .unwrap()
        .try_into()
        .unwrap();
    let notice_id = expected.notification.id;
    assert_eq!(expected.organization_name.as_deref(), Some("Research"));
    assert_eq!(expected.notification.actor_id, f.sender.user_id);
    assert_eq!(expected.notification.subject_id, id.into_uuid());
    notices.dismiss(&f.recipient, notice_id).await.unwrap();

    // Prior mailbox ownership and a manual dismissal do not reserve the decision.
    let responder = support::sign_in(&f.db).await.actor;
    transfer_mailbox(&f, &f.recipient, &responder).await;
    assert_eq!(notices.active_count(&responder).await, Ok(1));
    notices.mark_read(&responder, notice_id).await.unwrap();
    match outcome {
        InvitationOutcome::Accepted => {
            notices.dismiss(&responder, notice_id).await.unwrap();
            let pending = notices
                .list(&responder, None, NotificationFilter::Dismissed)
                .await
                .unwrap();
            assert!(matches!(&pending[..], [row] if row.notification == expected.notification));
            f.offers.accept(&responder, id).await.unwrap();
            application::memberships::Memberships::new(f.db.clone())
                .leave(&responder, org)
                .await
                .unwrap();
        }
        InvitationOutcome::Declined => f.offers.decline_invitation(&responder, id).await.unwrap(),
    }
    assert_eq!(f.offers.accept(&responder, id).await, Err(Error::NotFound));
    assert_eq!(
        f.offers.decline_invitation(&responder, id).await,
        Err(Error::NotFound)
    );
    f.organizations
        .rename(&f.sender, org, "Private new name")
        .await
        .unwrap();
    let successor = support::sign_in(&f.db).await.actor;
    transfer_mailbox(&f, &responder, &successor).await;

    let dismissed = notices
        .list(&responder, None, NotificationFilter::Dismissed)
        .await
        .unwrap();
    expected.state = NotificationState::Dismissed;
    expected.notification.audience = NotificationAudience::User(responder.user_id);
    let NotificationPayload::InvitationReceived {
        outcome: decision, ..
    } = &mut expected.notification.payload
    else {
        panic!("expected an invitation")
    };
    assert_eq!(decision.replace(outcome), None);
    assert_eq!(dismissed, [expected]);
    assert_eq!(
        notices
            .list(&responder, None, NotificationFilter::All)
            .await,
        Ok(dismissed)
    );
    assert_eq!(
        notices
            .list(&responder, None, NotificationFilter::Active)
            .await,
        Ok(vec![])
    );
    assert_eq!(notices.active_count(&responder).await, Ok(0));
    for other in [&f.recipient, &successor] {
        assert_eq!(
            notices.list(other, None, NotificationFilter::All).await,
            Ok(vec![])
        );
        assert_eq!(notices.active_count(other).await, Ok(0));
        assert_eq!(
            notices.dismiss(other, notice_id).await,
            Err(Error::NotFound)
        );
    }
    assert_eq!(
        notices.dismiss(&f.sender, notice_id).await,
        Err(Error::NotFound)
    );
}

#[tokio::test]
async fn dismissed_unanswered_offers_disappear_on_revocation_or_expiry() {
    let f = InboxFixture::new().await;
    let org = f.organization("Unanswered").await;
    let expired = f
        .offers
        .invite(&f.sender, org, &f.email, false, invite_pass())
        .await
        .unwrap();
    let revoked = f
        .offers
        .invite(&f.sender, org, &f.email, false, invite_pass())
        .await
        .unwrap();
    let notices = Notifications::new(f.db.clone());
    for id in [expired, revoked] {
        notices
            .dismiss(&f.recipient, id.into_uuid().into())
            .await
            .unwrap();
    }
    sqlx::query("UPDATE invitations SET expires_at=clock_timestamp() WHERE id=$1")
        .bind(expired.into_uuid())
        .execute(&f.setup)
        .await
        .unwrap();
    f.offers
        .revoke_invitation(&f.sender, org, revoked)
        .await
        .unwrap();
    assert_eq!(
        notices
            .list(&f.recipient, None, NotificationFilter::All)
            .await,
        Ok(vec![])
    );
    assert_eq!(notices.active_count(&f.recipient).await, Ok(0));
    for id in [expired, revoked] {
        assert_eq!(
            f.offers.accept(&f.recipient, id).await,
            Err(Error::NotFound)
        );
        assert_eq!(
            f.offers.decline_invitation(&f.recipient, id).await,
            Err(Error::NotFound)
        );
    }
}

struct RejectingLimiter;

#[async_trait::async_trait]
impl application::authentication::SecurityLimiter for RejectingLimiter {
    async fn admit(&self, _: application::authentication::RateLimitKey<'_>) -> Result<(), Error> {
        Err(Error::RateLimited)
    }
}

#[tokio::test]
async fn invite_preserves_org_budget_when_supplemental_limiter_rejects() {
    let f = InboxFixture::new().await;
    let org = f.organization("Rate Limited").await;
    let limited = Invitations::new(
        f.db.clone(),
        Arc::new(SystemIds),
        Arc::new(FixedClock("2026-01-01T00:00:00Z".parse().unwrap())),
    )
    .with_limiter(Arc::new(RejectingLimiter));

    for _ in 0..20 {
        assert_eq!(
            limited
                .invite(&f.sender, org, &f.email, false, invite_pass())
                .await,
            Err(Error::RateLimited)
        );
    }

    // All 20 durable organization slots were consumed despite the supplemental
    // limiter rejecting every attempt, so even a different recipient is blocked.
    assert_eq!(
        f.offers
            .invite(&f.sender, org, "other@example.test", false, invite_pass())
            .await,
        Err(Error::RateLimited)
    );

    let created: i64 =
        sqlx::query_scalar("SELECT count(*) FROM invitations WHERE organization_id=$1")
            .bind(org.into_uuid())
            .fetch_one(&f.setup)
            .await
            .unwrap();
    assert_eq!(created, 0);
}
