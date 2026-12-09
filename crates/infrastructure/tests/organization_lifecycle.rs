#![allow(
    clippy::unwrap_used,
    reason = "Unexpected database behavior must fail the test"
)]

use application::{
    Actor, Organizations, Secrets, authentication::IdentityRepository, memberships::Memberships,
};
use domain::{Error, OrganizationId};
use infrastructure::{
    postgres::Database,
    system::{SystemIds, SystemSecrets},
};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

async fn login(db: &Database) -> (Actor, String) {
    let email = format!("{}@example.test", Uuid::now_v7());
    let link = SystemSecrets.token();
    db.issue_login(&email, &link).await.unwrap();
    (
        db.consume_login(&link, &SystemSecrets.token())
            .await
            .unwrap(),
        email,
    )
}

async fn populate(pool: &PgPool, org: OrganizationId, email: &str) {
    let id = org.into_uuid();
    sqlx::query("INSERT INTO projects(id,organization_id,name) VALUES($1,$1,'Active')")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO project_index(project_id,organization_id,name,version) VALUES($1,$1,'Active',1)")
        .bind(id).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO invitations(id,organization_id,invited_by_user_id,email,is_admin,expires_at) VALUES($1,$1,(SELECT user_id FROM memberships WHERE organization_id=$1 AND is_admin),$2,false,clock_timestamp()+interval '1 day')")
        .bind(id).bind(email).execute(pool).await.unwrap();
}

async fn tenant_counts(pool: &PgPool, org: OrganizationId) -> (i64, i64, i64, i64, i64) {
    sqlx::query_as("SELECT (SELECT count(*) FROM organizations WHERE id=$1), (SELECT count(*) FROM memberships WHERE organization_id=$1), (SELECT count(*) FROM projects WHERE organization_id=$1), (SELECT count(*) FROM project_index WHERE organization_id=$1), (SELECT count(*) FROM invitations WHERE organization_id=$1)")
        .bind(org.into_uuid()).fetch_one(pool).await.unwrap()
}

#[tokio::test]
async fn only_live_admins_change_org_and_deletion_retains_inaccessible_history() {
    let pool = PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let runtime = PgPool::connect(&std::env::var("DATABASE_URL").unwrap())
        .await
        .unwrap();
    let db = Arc::new(Database::new(runtime).unwrap());
    let organizations = Organizations::new(db.clone(), Arc::new(SystemIds));
    let (admin, _) = login(&db).await;
    let (member, email) = login(&db).await;
    let org = organizations
        .create(&admin, "Original".into())
        .await
        .unwrap();
    let other = organizations.create(&member, "Other".into()).await.unwrap();
    sqlx::query("INSERT INTO memberships(organization_id,user_id,is_admin) VALUES($1,$2,false)")
        .bind(org.into_uuid())
        .bind(member.user_id.into_uuid())
        .execute(&pool)
        .await
        .unwrap();
    for id in [org, other] {
        populate(&pool, id, &email).await;
    }

    rename_and_leave(&organizations, &db, &admin, &member, org, other).await;

    assert_eq!(tenant_counts(&pool, org).await, (1, 1, 1, 1, 1));
    organizations.delete(&admin, org).await.unwrap();
    assert_eq!(tenant_counts(&pool, org).await, (0, 0, 0, 0, 0));
    assert_eq!(tenant_counts(&pool, other).await, (1, 1, 1, 1, 1));
    assert!(organizations.list(&admin, None).await.unwrap().is_empty());
    assert!(matches!(
        organizations.get(&admin, org).await,
        Err(Error::Forbidden)
    ));
    assert_eq!(
        organizations.get(&member, other).await.unwrap().name,
        "Other"
    );
    assert!(
        db.prepare_invitation_delivery(org.into_uuid(), org.into_uuid(), &SystemSecrets.token())
            .await
            .unwrap()
            .is_none()
    );

    let history: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_events WHERE organization_id=$1 ORDER BY occurred_at, id",
    )
    .bind(org.into_uuid())
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        history,
        [
            "organization.created",
            "organization.renamed",
            "invitation.revoked",
            "membership.left",
            "organization.deleted"
        ]
    );
    let mut stale_scope = db.begin_tenant(org.into_uuid()).await.unwrap();
    let visible: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events")
        .fetch_one(&mut *stale_scope)
        .await
        .unwrap();
    assert_eq!(visible, 0);
    stale_scope.rollback().await.unwrap();
}

async fn rename_and_leave(
    organizations: &Organizations,
    db: &Arc<Database>,
    admin: &Actor,
    member: &Actor,
    org: OrganizationId,
    other: OrganizationId,
) {
    let stale = Actor {
        session_id: member.session_id,
        ..admin.clone()
    };
    for (caller, id) in [(member, org), (admin, other), (&stale, org)] {
        assert_eq!(
            organizations.rename(caller, id, "Denied").await,
            Err(Error::Forbidden)
        );
        assert_eq!(
            organizations.delete(caller, id).await,
            Err(Error::Forbidden)
        );
    }
    assert_eq!(
        organizations.rename(admin, org, " \t ").await,
        Err(Error::Invalid)
    );
    organizations.rename(admin, org, "Renamed").await.unwrap();
    assert_eq!(
        organizations.get(member, org).await.unwrap().name,
        "Renamed"
    );
    let memberships = Memberships::new(db.clone());
    assert_eq!(memberships.leave(admin, org).await, Err(Error::Conflict));
    assert_eq!(memberships.leave(admin, other).await, Err(Error::Forbidden));
    memberships.leave(member, org).await.unwrap();
    assert!(matches!(
        organizations.get(member, org).await,
        Err(Error::Forbidden)
    ));
    assert!(
        db.prepare_invitation_delivery(org.into_uuid(), org.into_uuid(), &SystemSecrets.token())
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        db.prepare_invitation_delivery(
            other.into_uuid(),
            other.into_uuid(),
            &SystemSecrets.token()
        )
        .await
        .unwrap()
        .is_some()
    );
}
