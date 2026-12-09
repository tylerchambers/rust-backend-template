#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Test setup and assertions must fail immediately on unexpected errors"
)]

use application::Actor;
use application::Organizations;
use application::Secrets;
use application::authentication::LoginProof;
use application::authentication::{IdentityRepository, SignInDetails};
use application::memberships::Memberships;
use domain::Error;
use infrastructure::postgres::Database;
use infrastructure::system::{SystemIds, SystemSecrets};
use std::sync::Arc;
use uuid::Uuid;

async fn sign_in(db: &Database, email: &str) -> (Actor, String) {
    let session = SystemSecrets.token();
    let link = db.issue_login(email, &SystemSecrets).await.unwrap().0.token;
    let actor = db
        .consume_login(LoginProof::Token(&link), &session, SignInDetails::UNKNOWN)
        .await
        .unwrap();
    (actor, session)
}

#[tokio::test]
async fn membership_changes_require_a_live_admin_and_only_real_changes_retire_sessions() {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let db = Arc::new(Database::new(pool.clone(), &[17; 32]).unwrap());
    let (actor, session) = sign_in(&db, &format!("{}@example.test", Uuid::now_v7())).await;
    let organizations = Organizations::new(db.clone(), Arc::new(SystemIds));
    let org = organizations
        .create(&actor, "Memberships".into())
        .await
        .unwrap();
    let service = Memberships::new(db.clone());
    let target = Uuid::now_v7();
    sqlx::query("INSERT INTO users(id,email) VALUES($1,$2)")
        .bind(target)
        .bind(format!("{target}@example.test"))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO memberships(organization_id,user_id,is_admin) VALUES($1,$2,false)")
        .bind(org.into_uuid())
        .bind(target)
        .execute(&pool)
        .await
        .unwrap();
    let (member, target_session) = sign_in(&db, &format!("{target}@example.test")).await;
    let other_org = organizations
        .create(&member, "Other tenant".into())
        .await
        .unwrap();
    let wrong = Actor {
        correlation_id: Uuid::now_v7(),
        user_id: actor.user_id,
        session_id: member.session_id,
    };
    let missing_org = Uuid::now_v7().into();
    for (unauthorized, tenant) in [
        (&wrong, org),
        (&member, org),
        (&actor, other_org),
        (&actor, missing_org),
    ] {
        assert_eq!(
            service
                .change_role(unauthorized, tenant, member.user_id, true)
                .await,
            Err(Error::Forbidden)
        );
        assert_eq!(
            service.remove(unauthorized, tenant, member.user_id).await,
            Err(Error::Forbidden)
        );
    }
    assert_eq!(
        service.remove(&actor, org, actor.user_id).await,
        Err(Error::Conflict)
    );
    assert_eq!(
        service.change_role(&actor, org, actor.user_id, false).await,
        Err(Error::Conflict)
    );
    service
        .change_role(&actor, org, member.user_id, false)
        .await
        .unwrap();
    assert!(db.authenticate(&target_session).await.is_ok());
    service
        .change_role(&actor, org, member.user_id, true)
        .await
        .unwrap();
    assert!(matches!(
        db.authenticate(&target_session).await,
        Err(Error::Unauthenticated)
    ));
    assert!(db.authenticate(&session).await.is_ok());
    assert_eq!(
        service.remove(&member, org, actor.user_id).await,
        Err(Error::Forbidden),
        "a promotion does not authorize the now-retired session"
    );
    assert_disabled_admin_and_pending_invitation_revocation(
        &pool, &db, &service, org, &actor, &member,
    )
    .await;
}

async fn assert_disabled_admin_and_pending_invitation_revocation(
    pool: &sqlx::PgPool,
    db: &Arc<Database>,
    service: &Memberships,
    org: domain::OrganizationId,
    actor: &Actor,
    member: &Actor,
) {
    let organizations = Organizations::new(db.clone(), Arc::new(SystemIds));
    assert!(organizations.get(actor, org).await.unwrap().can_leave);
    // A disabled admin does not satisfy the last-active-admin invariant,
    // while an active admin can still remove the disabled admin.
    sqlx::query("UPDATE users SET disabled=true WHERE id=$1")
        .bind(member.user_id.into_uuid())
        .execute(pool)
        .await
        .unwrap();
    assert!(!organizations.get(actor, org).await.unwrap().can_leave);
    assert_eq!(
        service.change_role(actor, org, actor.user_id, false).await,
        Err(Error::Conflict)
    );
    assert_eq!(
        service.remove(actor, org, actor.user_id).await,
        Err(Error::Conflict)
    );
    service.remove(actor, org, member.user_id).await.unwrap();

    // Removing a member must revoke their pending invitations in the same
    // transaction so a pending admin invite cannot resurrect or escalate them.
    let rejoin_email = format!("{}@example.test", Uuid::now_v7());
    let (rejoin_member, _) = sign_in(db, &rejoin_email).await;
    sqlx::query("INSERT INTO memberships(organization_id,user_id,is_admin) VALUES($1,$2,false)")
        .bind(org.into_uuid())
        .bind(rejoin_member.user_id.into_uuid())
        .execute(pool)
        .await
        .unwrap();
    let invitations = application::invitations::Invitations::new(
        db.clone(),
        Arc::new(SystemIds),
        Arc::new(infrastructure::system::SystemClock),
    );
    let pending = invitations
        .invite(actor, org, &rejoin_email, true)
        .await
        .unwrap();
    service
        .remove(actor, org, rejoin_member.user_id)
        .await
        .unwrap();
    assert_eq!(
        invitations.accept(&rejoin_member, pending).await,
        Err(Error::NotFound)
    );
    let still_member: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM memberships WHERE organization_id=$1 AND user_id=$2)",
    )
    .bind(org.into_uuid())
    .bind(rejoin_member.user_id.into_uuid())
    .fetch_one(pool)
    .await
    .unwrap();
    assert!(!still_member);
    let admin_reads = application::administration::Administration::new(db.clone());
    let listed = admin_reads.invitations(actor, org, None).await.unwrap();
    let row = listed.iter().find(|row| row.id == pending).unwrap();
    assert_eq!(
        row.status,
        application::administration::InvitationStatus::Revoked
    );
}
