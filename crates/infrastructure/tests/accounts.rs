#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Database integration assertions"
)]

use application::{
    Actor, Organizations, Secrets, authentication::IdentityRepository, invitations::Invitations,
};
use domain::{Error, InvitationId};
use infrastructure::{
    postgres::Database,
    system::{SystemClock, SystemIds, SystemSecrets},
};
use sqlx::PgPool;
use std::{sync::Arc, time::Duration};
use uuid::Uuid;

struct Fixture {
    admin: PgPool,
    db: Arc<Database>,
}

fn address() -> String {
    format!("{}@example.test", Uuid::now_v7())
}

impl Fixture {
    async fn new() -> Self {
        let admin = PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
            .await
            .unwrap();
        migrate::migrate(&admin).await.unwrap();
        let pool = PgPool::connect(&std::env::var("DATABASE_URL").unwrap())
            .await
            .unwrap();
        Self {
            admin,
            db: Arc::new(Database::new(pool).unwrap()),
        }
    }
    async fn login_link(&self, email: &str) -> String {
        let link = SystemSecrets.token();
        self.db.issue_login(email, &link).await.unwrap();
        link
    }
    async fn login(&self, email: &str) -> (Actor, String) {
        let session = SystemSecrets.token();
        (
            self.db
                .consume_login(&self.login_link(email).await, &session)
                .await
                .unwrap(),
            session,
        )
    }
    async fn proof(&self, session: &str, email: &str) -> String {
        let proof = SystemSecrets.token();
        self.db
            .issue_email_change(session, email, &proof)
            .await
            .unwrap();
        proof
    }
    async fn org(&self, actor: &Actor) -> Uuid {
        Organizations::new(self.db.clone(), Arc::new(SystemIds))
            .create(actor, "Account lifecycle".into())
            .await
            .unwrap()
            .into_uuid()
    }
    fn invites(&self) -> Invitations {
        Invitations::new(self.db.clone(), Arc::new(SystemIds), Arc::new(SystemClock))
    }

    async fn assert_release_audit(
        &self,
        actor: &Actor,
        correlation: Uuid,
        expected: &[(Uuid, InvitationId)],
    ) {
        let events: Vec<(Uuid, Uuid, bool)> = sqlx::query_as(
            "SELECT a.organization_id, a.subject,
                a.actor_id=$2 AND a.action='invitation.revoked' AND uuid_extract_version(a.id)=7
                AND EXISTS (SELECT 1 FROM invitations i
                    WHERE i.organization_id=a.organization_id AND i.id=a.subject
                    AND i.revoked_at IS NOT NULL AND i.token_hash IS NULL)
             FROM audit_events a WHERE a.correlation_id=$1",
        )
        .bind(correlation)
        .bind(actor.user_id.into_uuid())
        .fetch_all(&self.admin)
        .await
        .unwrap();
        assert_eq!(events.len(), expected.len());
        for &(org, id) in expected {
            assert!(events.contains(&(org, id.into_uuid(), true)));
        }
    }
}

#[tokio::test]
async fn changing_email_requires_the_latest_code_in_its_issuing_session_and_retires_old_credentials()
 {
    let f = Fixture::new().await;
    let (old, new) = (address(), address());
    let (actor, session) = f.login(&old).await;
    let (_, second) = f.login(&old).await;
    let (_, stranger) = f.login(&address()).await;
    let old_login = f.login_link(&old).await;
    let new_login = f.login_link(&new).await;
    let superseded = f.proof(&session, &new).await;
    let proof = f.proof(&session, &new).await;
    assert_eq!(f.db.current_account(&session).await.unwrap().email, old);
    for (session, code) in [
        (&session, &superseded),
        (&second, &proof),
        (&stranger, &proof),
        (&session, &new_login),
    ] {
        assert_eq!(
            f.db.confirm_email_change(session, code, Uuid::now_v7())
                .await,
            Err(Error::Invalid)
        );
    }
    assert!(matches!(
        f.db.consume_login(&proof, &SystemSecrets.token()).await,
        Err(Error::Unauthenticated)
    ));
    f.db.confirm_email_change(&session, &proof, Uuid::now_v7())
        .await
        .unwrap();
    for stale in [&session, &second] {
        assert!(matches!(
            f.db.current_account(stale).await,
            Err(Error::Unauthenticated)
        ));
    }
    for stale in [&old_login, &new_login] {
        assert!(matches!(
            f.db.consume_login(stale, &SystemSecrets.token()).await,
            Err(Error::Unauthenticated)
        ));
    }
    let (renamed, fresh_session) = f.login(&new).await;
    assert_eq!(renamed.user_id, actor.user_id);
    assert_eq!(
        f.db.current_account(&fresh_session).await.unwrap().email,
        new
    );
    assert_eq!(
        f.db.confirm_email_change(&fresh_session, &proof, Uuid::now_v7())
            .await,
        Err(Error::Invalid)
    );
    let (replacement, _) = f.login(&old).await;
    assert_ne!(replacement.user_id, actor.user_id);
}

#[tokio::test]
async fn two_accounts_racing_for_one_verified_email_never_merge() {
    let f = Fixture::new().await;
    let (left, right, target) = (address(), address(), address());
    let (a, a_session) = f.login(&left).await;
    let (b, b_session) = f.login(&right).await;
    let a_proof = f.proof(&a_session, &target).await;
    let b_proof = f.proof(&b_session, &target).await;
    let (a_result, b_result) = tokio::join!(
        f.db.confirm_email_change(&a_session, &a_proof, Uuid::now_v7()),
        f.db.confirm_email_change(&b_session, &b_proof, Uuid::now_v7())
    );
    let (winner, loser, loser_session, loser_email, spent) = match (a_result, b_result) {
        (Ok(()), Err(Error::Conflict)) => (a, b, b_session, right, b_proof),
        (Err(Error::Conflict), Ok(())) => (b, a, a_session, left, a_proof),
        other => panic!("expected exactly one owner: {other:?}"),
    };
    let (owner, _) = f.login(&target).await;
    assert_eq!(owner.user_id, winner.user_id);
    let other = f.db.current_account(&loser_session).await.unwrap();
    assert_eq!((other.user_id, other.email), (loser.user_id, loser_email));
    assert_eq!(
        f.db.confirm_email_change(&loser_session, &spent, Uuid::now_v7())
            .await,
        Err(Error::Invalid)
    );
}

#[tokio::test]
async fn racing_a_first_login_cannot_give_a_preexisting_proof_access_to_a_renamed_account() {
    let f = Fixture::new().await;
    let (old, target) = (address(), address());
    let (original, session) = f.login(&old).await;
    let change = f.proof(&session, &target).await;
    let login = f.login_link(&target).await;
    let contested_session = SystemSecrets.token();
    let (change_result, login_result) = tokio::join!(
        f.db.confirm_email_change(&session, &change, Uuid::now_v7()),
        f.db.consume_login(&login, &contested_session),
    );
    match (change_result, login_result) {
        (Ok(()), Err(Error::Unauthenticated)) => {
            let (owner, _) = f.login(&target).await;
            assert_eq!(owner.user_id, original.user_id);
            assert!(matches!(
                f.db.authenticate(&contested_session).await,
                Err(Error::Unauthenticated)
            ));
        }
        (Err(Error::Conflict), Ok(new_account)) => {
            assert_ne!(new_account.user_id, original.user_id);
            assert_eq!(f.db.current_account(&session).await.unwrap().email, old);
            assert_eq!(
                f.db.current_account(&contested_session)
                    .await
                    .unwrap()
                    .email,
                target
            );
        }
        _ => panic!("login and change must serialize on mailbox ownership"),
    }
}

#[tokio::test]
async fn recipient_discovery_switches_to_the_new_address_only_after_confirmation() {
    let f = Fixture::new().await;
    let (old, new) = (address(), address());
    let (actor, session) = f.login(&old).await;
    let owned_org = f.org(&actor).await;
    let taken = address();
    let (admin, _) = f.login(&taken).await;
    let org = f.org(&admin).await;
    let invites = f.invites();
    let old_id = invites
        .invite(&admin, org.into(), &old, false)
        .await
        .unwrap();
    let old_token = SystemSecrets.token();
    assert_eq!(
        f.db.prepare_invitation_delivery(org, old_id.into_uuid(), &old_token)
            .await
            .unwrap(),
        Some(old.clone())
    );
    let new_id = invites
        .invite(&admin, org.into(), &new, false)
        .await
        .unwrap();
    // A rejected release must preserve the delivered invitation, not just the user row.
    let conflict = Uuid::now_v7();
    let unusable_proof = f.proof(&session, &taken).await;
    assert_eq!(
        f.db.confirm_email_change(&session, &unusable_proof, conflict)
            .await,
        Err(Error::Conflict)
    );
    f.assert_release_audit(&actor, conflict, &[]).await;
    let still_delivered: bool = sqlx::query_scalar(
        "SELECT revoked_at IS NULL AND token_hash IS NOT NULL FROM invitations WHERE id=$1",
    )
    .bind(old_id.into_uuid())
    .fetch_one(&f.admin)
    .await
    .unwrap();
    assert!(still_delivered);
    let proof = f.proof(&session, &new).await;
    let old_offers = invites.received_invitations(&actor, None).await.unwrap();
    assert!(matches!(&old_offers[..], [offer] if offer.id == old_id));
    let correlation = Uuid::now_v7();
    f.db.confirm_email_change(&session, &proof, correlation)
        .await
        .unwrap();
    f.assert_release_audit(&actor, correlation, &[(org, old_id)])
        .await;
    assert_eq!(
        invites.received_invitations(&actor, None).await,
        Err(Error::Unauthenticated)
    );
    let (renamed, _) = f.login(&new).await;
    let new_offers = invites.received_invitations(&renamed, None).await.unwrap();
    assert!(matches!(&new_offers[..], [offer] if offer.id == new_id));
    let kept_admin: bool = sqlx::query_scalar(
        "SELECT is_admin FROM memberships WHERE user_id=$1 AND organization_id=$2",
    )
    .bind(renamed.user_id.into_uuid())
    .bind(owned_org)
    .fetch_one(&f.admin)
    .await
    .unwrap();
    assert!(kept_admin);
    assert_eq!(
        f.db.prepare_invitation_delivery(org, old_id.into_uuid(), &SystemSecrets.token())
            .await
            .unwrap(),
        None
    );
    // Issued after release, while the address is unowned: only this new grant is valid.
    let fresh = invites
        .invite(&admin, org.into(), &old, false)
        .await
        .unwrap();
    let (replacement, _) = f.login(&old).await;
    let inbox = invites
        .received_invitations(&replacement, None)
        .await
        .unwrap();
    assert!(matches!(&inbox[..], [offer] if offer.id == fresh));
    assert_eq!(
        invites
            .accept(&replacement, org.into(), old_id, &old_token)
            .await,
        Err(Error::Forbidden)
    );
}

#[tokio::test]
async fn expired_proofs_disabled_accounts_and_stale_but_live_sessions_cannot_publish() {
    let f = Fixture::new().await;
    let (actor, session) = f.login(&address()).await;
    let target = address();
    let proof = f.proof(&session, &target).await;
    sqlx::query("UPDATE email_change_proofs SET expires_at=clock_timestamp() WHERE user_id=$1")
        .bind(actor.user_id.into_uuid())
        .execute(&f.admin)
        .await
        .unwrap();
    assert_eq!(
        f.db.confirm_email_change(&session, &proof, Uuid::now_v7())
            .await,
        Err(Error::Invalid)
    );
    let proof = f.proof(&session, &target).await;
    sqlx::query("UPDATE users SET disabled=true WHERE id=$1")
        .bind(actor.user_id.into_uuid())
        .execute(&f.admin)
        .await
        .unwrap();
    assert_eq!(
        f.db.confirm_email_change(&session, &proof, Uuid::now_v7())
            .await,
        Err(Error::Unauthenticated)
    );
    assert_eq!(
        f.db.delete_account(&session, Uuid::now_v7()).await,
        Err(Error::Unauthenticated)
    );
    sqlx::query("UPDATE users SET disabled=false WHERE id=$1")
        .bind(actor.user_id.into_uuid())
        .execute(&f.admin)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE sessions SET created_at=clock_timestamp()-interval '11 minutes' WHERE id=$1",
    )
    .bind(actor.session_id.into_uuid())
    .execute(&f.admin)
    .await
    .unwrap();
    let rotated = SystemSecrets.token();
    f.db.rotate(&session, &rotated).await.unwrap();
    assert!(f.db.current_account(&rotated).await.is_ok());
    assert_eq!(
        f.db.issue_email_change(&rotated, &target, &SystemSecrets.token())
            .await,
        Err(Error::RecentSignInRequired)
    );
    assert_eq!(
        f.db.delete_account(&rotated, Uuid::now_v7()).await,
        Err(Error::RecentSignInRequired)
    );
    // The already issued code is short lived, and rotation preserves the initiating session ID.
    f.db.confirm_email_change(&rotated, &proof, Uuid::now_v7())
        .await
        .unwrap();
}

#[tokio::test]
async fn changing_email_shares_the_mailbox_budget_and_limits_target_hopping() {
    let f = Fixture::new().await;
    let (_, session) = f.login(&address()).await;
    let target = address();
    for _ in 0..5 {
        f.login_link(&target).await;
    }
    assert_eq!(
        f.db.issue_email_change(&session, &target, &SystemSecrets.token())
            .await,
        Err(Error::RateLimited)
    );
    for _ in 0..4 {
        f.proof(&session, &address()).await;
    }
    assert_eq!(
        f.db.issue_email_change(&session, &address(), &SystemSecrets.token())
            .await,
        Err(Error::RateLimited)
    );
}

#[tokio::test]
async fn deletion_cannot_strand_a_tenant_and_erases_identity_but_not_audit() {
    let f = Fixture::new().await;
    let old = address();
    let (actor, session) = f.login(&old).await;
    let (_, other_session) = f.login(&old).await;
    let pending_login = f.login_link(&old).await;
    let pending_change = f.proof(&session, &address()).await;
    let (other, invitation) = deletion_relationships(&f, &actor, &old).await;
    let correlation = Uuid::now_v7();
    assert_eq!(
        f.db.delete_account(&session, correlation).await,
        Err(Error::Conflict)
    );
    assert_eq!(f.db.current_account(&session).await.unwrap().email, old);
    let before: (i64,i64) = sqlx::query_as("SELECT (SELECT count(*) FROM memberships WHERE user_id=$1),(SELECT count(*) FROM audit_events WHERE correlation_id=$2)")
        .bind(actor.user_id.into_uuid()).bind(correlation).fetch_one(&f.admin).await.unwrap();
    assert_eq!(before, (2, 0));
    sqlx::query("UPDATE users SET disabled=false WHERE id=$1")
        .bind(other.user_id.into_uuid())
        .execute(&f.admin)
        .await
        .unwrap();
    f.db.delete_account(&session, correlation).await.unwrap();
    let after: (bool, i64, bool, i64, i64, i64) = sqlx::query_as(
        "SELECT
        (SELECT disabled AND email IS NULL FROM users WHERE id=$1),
        (SELECT count(*) FROM memberships WHERE user_id=$1),
        (SELECT revoked_at IS NOT NULL AND token_hash IS NULL FROM invitations WHERE id=$2),
        (SELECT count(*) FROM audit_events WHERE actor_id=$1 AND correlation_id=$3
            AND uuid_extract_version(id)=7 AND ((action='membership.removed' AND subject=$1)
            OR (action='invitation.revoked' AND subject=$2))),
        (SELECT count(*) FROM identity_audit WHERE user_id=$1 AND action='identity.created'),
        (SELECT count(*) FROM identity_audit WHERE user_id=$1 AND action='identity.deleted')",
    )
    .bind(actor.user_id.into_uuid())
    .bind(invitation)
    .bind(correlation)
    .fetch_one(&f.admin)
    .await
    .unwrap();
    assert_eq!(after, (true, 0, true, 3, 1, 1));
    assert!(matches!(
        f.db.current_account(&other_session).await,
        Err(Error::Unauthenticated)
    ));
    assert!(matches!(
        f.db.consume_login(&pending_login, &SystemSecrets.token())
            .await,
        Err(Error::Unauthenticated)
    ));
    let (replacement, fresh) = f.login(&old).await;
    assert_ne!(replacement.user_id, actor.user_id);
    assert_eq!(
        f.db.confirm_email_change(&fresh, &pending_change, Uuid::now_v7())
            .await,
        Err(Error::Invalid)
    );
}

/// A membership outside the owned tenant, a disabled backup administrator, and
/// a live invitation in a third tenant where the account isn't yet a member.
async fn deletion_relationships(f: &Fixture, actor: &Actor, email: &str) -> (Actor, Uuid) {
    let (other, _) = f.login(&address()).await;
    let first = f.org(&other).await;
    let sole = f.org(actor).await;
    let invitation_org = f.org(&other).await;
    sqlx::query("INSERT INTO memberships(organization_id,user_id,is_admin) VALUES($1,$2,false),($3,$4,true)")
        .bind(first).bind(actor.user_id.into_uuid()).bind(sole).bind(other.user_id.into_uuid()).execute(&f.admin).await.unwrap();
    let invitation = Uuid::now_v7();
    sqlx::query("INSERT INTO invitations(id,organization_id,invited_by_user_id,email,is_admin,expires_at) VALUES($1,$2,$3,$4,false,clock_timestamp()+interval '1 hour')")
        .bind(invitation).bind(invitation_org).bind(other.user_id.into_uuid()).bind(email).execute(&f.admin).await.unwrap();
    assert_eq!(
        f.db.prepare_invitation_delivery(invitation_org, invitation, &SystemSecrets.token())
            .await
            .unwrap()
            .as_deref(),
        Some(email)
    );
    sqlx::query("UPDATE users SET disabled=true WHERE id=$1")
        .bind(other.user_id.into_uuid())
        .execute(&f.admin)
        .await
        .unwrap();
    (other, invitation)
}

#[tokio::test]
async fn deletion_rechecks_memberships_created_while_waiting_for_identity() {
    let f = Fixture::new().await;
    let (actor, session) = f.login(&address()).await;
    // Reproduce the organization-creation transaction's identity-before-insert ordering.
    let mut creating = f.admin.begin().await.unwrap();
    let blocker: i32 =
        sqlx::query_scalar("SELECT pg_backend_pid() FROM users WHERE id=$1 FOR SHARE")
            .bind(actor.user_id.into_uuid())
            .fetch_one(&mut *creating)
            .await
            .unwrap();
    let org = Uuid::now_v7();
    sqlx::query("INSERT INTO organizations(id,name) VALUES($1,'Concurrent creation')")
        .bind(org)
        .execute(&mut *creating)
        .await
        .unwrap();
    sqlx::query("INSERT INTO memberships(organization_id,user_id,is_admin) VALUES($1,$2,true)")
        .bind(org)
        .bind(actor.user_id.into_uuid())
        .execute(&mut *creating)
        .await
        .unwrap();
    let db = f.db.clone();
    let deletion = tokio::spawn(async move { db.delete_account(&session, Uuid::now_v7()).await });
    blocked_backend(&f.admin, blocker).await;
    creating.commit().await.unwrap();
    assert_eq!(deletion.await.unwrap(), Err(Error::Conflict));
    let intact: bool = sqlx::query_scalar("SELECT NOT u.disabled AND m.is_admin FROM users u JOIN memberships m ON u.id=m.user_id WHERE m.organization_id=$1 AND u.id=$2")
        .bind(org).bind(actor.user_id.into_uuid()).fetch_one(&f.admin).await.unwrap();
    assert!(intact);
}

async fn blocked_backend(pool: &PgPool, blocker: i32) -> i32 {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let waiting = sqlx::query_scalar::<_, i32>(
                "SELECT pid FROM pg_stat_activity WHERE $1=ANY(pg_blocking_pids(pid))",
            )
            .bind(blocker)
            .fetch_optional(pool)
            .await
            .unwrap();
            if let Some(pid) = waiting {
                return pid;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("transaction reached its lock wait")
}

#[derive(Clone, Copy)]
enum Release {
    Change,
    Delete,
}

async fn release_while_another_tenant_is_issuing(release: Release) {
    let f = Fixture::new().await;
    let old = address();
    let (recipient, session) = f.login(&old).await;
    let (sender, _) = f.login(&address()).await;
    let known_org = f.org(&sender).await;
    let racing_org = f.org(&sender).await;
    let existing = f
        .invites()
        .invite(&sender, known_org.into(), &old, false)
        .await
        .unwrap();
    let proof = match release {
        Release::Change => Some(f.proof(&session, &address()).await),
        Release::Delete => None,
    };

    // Stop the issuer *after* it has reserved the recipient mailbox, but
    // before any invitation is visible to discovery. No sleeps or timing race.
    let mut gate = f.admin.begin().await.unwrap();
    let blocker: i32 =
        sqlx::query_scalar("SELECT pg_backend_pid() FROM users WHERE id=$1 FOR UPDATE")
            .bind(sender.user_id.into_uuid())
            .fetch_one(&mut *gate)
            .await
            .unwrap();
    let invites = f.invites();
    let mixed_case = old.to_ascii_uppercase();
    let issuing = tokio::spawn(async move {
        invites
            .invite(&sender, racing_org.into(), &mixed_case, true)
            .await
    });
    let issuer_pid = blocked_backend(&f.admin, blocker).await;

    let db = f.db.clone();
    let correlation = Uuid::now_v7();
    let releasing = tokio::spawn(async move {
        match proof {
            Some(proof) => db.confirm_email_change(&session, &proof, correlation).await,
            None => db.delete_account(&session, correlation).await,
        }
    });
    blocked_backend(&f.admin, issuer_pid).await;
    gate.commit().await.unwrap();
    let issued = issuing.await.unwrap().unwrap();
    releasing.await.unwrap().unwrap();

    // The lock wait let the previously undiscoverable tenant publish first.
    // Release must restart with that tenant in its lock set, not skip its offer.
    f.assert_release_audit(
        &recipient,
        correlation,
        &[(known_org, existing), (racing_org, issued)],
    )
    .await;
    let (replacement, _) = f.login(&old).await;
    assert_eq!(
        f.invites()
            .received_invitations(&replacement, None)
            .await
            .unwrap(),
        []
    );
}

#[tokio::test]
async fn email_change_rechecks_grants_issued_by_an_undiscovered_organization() {
    release_while_another_tenant_is_issuing(Release::Change).await;
}

#[tokio::test]
async fn deletion_rechecks_grants_issued_by_an_undiscovered_organization() {
    release_while_another_tenant_is_issuing(Release::Delete).await;
}

#[tokio::test]
async fn self_invitation_waiting_on_email_change_cannot_use_the_retired_admin_session() {
    let f = Fixture::new().await;
    let old = address();
    let (admin, session) = f.login(&old).await;
    let org = f.org(&admin).await;
    let proof = f.proof(&session, &address()).await;

    let mut gate = f.admin.begin().await.unwrap();
    let holder: i32 =
        sqlx::query_scalar("SELECT pg_backend_pid() FROM users WHERE id=$1 FOR UPDATE")
            .bind(admin.user_id.into_uuid())
            .fetch_one(&mut *gate)
            .await
            .unwrap();
    let db = f.db.clone();
    let change = tokio::spawn(async move {
        db.confirm_email_change(&session, &proof, Uuid::now_v7())
            .await
    });
    // Change holds the mailbox but cannot retire the admin/session yet. The
    // invite's nonlocking precheck still sees a live admin in its own tenant.
    let change_pid = blocked_backend(&f.admin, holder).await;
    let invites = f.invites();
    let issuing = tokio::spawn(async move { invites.invite(&admin, org.into(), &old, true).await });
    let issuer_pid = blocked_backend(&f.admin, change_pid).await;
    let waiting_on_mailbox: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM pg_locks WHERE pid=$1 AND locktype='advisory' AND NOT granted)",
    )
    .bind(issuer_pid)
    .fetch_one(&f.admin)
    .await
    .unwrap();
    assert!(waiting_on_mailbox);
    gate.commit().await.unwrap();
    change.await.unwrap().unwrap();
    assert_eq!(issuing.await.unwrap(), Err(Error::Unauthenticated));
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM invitations WHERE organization_id=$1")
            .bind(org)
            .fetch_one(&f.admin)
            .await
            .unwrap();
    assert_eq!(count, 0);
}
