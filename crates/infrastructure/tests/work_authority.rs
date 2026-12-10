#![allow(
    clippy::unwrap_used,
    reason = "Database fixtures must fail at the violated assertion"
)]

use application::{
    Actor, Notifications, Organizations, Projects, Secrets, authentication::IdentityRepository,
    invitations::Invitations,
};
use domain::{Error, NotificationFilter, OrganizationId};
use infrastructure::{
    postgres::Database,
    system::{SystemClock, SystemIds, SystemSecrets},
};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

struct Fixture {
    db: Arc<Database>,
    owner: PgPool,
    actor: Actor,
    bearer: String,
    email: String,
    orgs: Organizations,
    projects: Projects,
    org: OrganizationId,
    connection: String,
}

impl Fixture {
    async fn new() -> Self {
        let owner = PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
            .await
            .unwrap();
        migrate::migrate(&owner).await.unwrap();
        let pool = PgPool::connect(&std::env::var("DATABASE_URL").unwrap())
            .await
            .unwrap();
        let db = Arc::new(Database::new(pool, &[17; 32]).unwrap());
        let user = Uuid::now_v7();
        let session = Uuid::now_v7();
        let email = format!("{user}@example.test");
        let bearer = SystemSecrets.token();
        sqlx::query("INSERT INTO users(id,email) VALUES($1,$2)")
            .bind(user)
            .bind(&email)
            .execute(&owner)
            .await
            .unwrap();
        sqlx::query("INSERT INTO sessions(id,user_id,token_hash) VALUES($1,$2,sha256(convert_to($3,'UTF8')))").bind(session).bind(user).bind(&bearer).execute(&owner).await.unwrap();
        let actor = db.authenticate(&bearer).await.unwrap();
        let orgs = Organizations::new(db.clone(), Arc::new(SystemIds));
        let org = orgs.create(&actor, "Private".into()).await.unwrap();
        let projects = Projects::new(db.clone(), Arc::new(SystemIds), Arc::new(SystemClock));
        let connection = org.to_string();
        sqlx::query(
            "INSERT INTO federation_connections(id,namespace,organization_id) VALUES($1,$1,$2)",
        )
        .bind(&connection)
        .bind(org.into_uuid())
        .execute(&owner)
        .await
        .unwrap();
        Self {
            db,
            owner,
            actor,
            bearer,
            email,
            orgs,
            projects,
            org,
            connection,
        }
    }
    async fn scoped_session(&self) -> Actor {
        let other_session = Uuid::now_v7();
        let token = SystemSecrets.token();
        sqlx::query("INSERT INTO sessions(id,user_id,token_hash,work_organization_id) VALUES($1,$2,sha256(convert_to($3,'UTF8')),$4)")
        .bind(other_session).bind(self.actor.user_id.into_uuid()).bind(&token).bind(self.org.into_uuid()).execute(&self.owner).await.unwrap();
        self.db.authenticate(&token).await.unwrap()
    }
    async fn enforce(&self) {
        sqlx::query(
            "INSERT INTO organization_sso_policies(organization_id,connection_id) VALUES($1,$2)",
        )
        .bind(self.org.into_uuid())
        .bind(&self.connection)
        .execute(&self.owner)
        .await
        .unwrap();
    }
    async fn prove(&self, actor: &Actor) -> Uuid {
        let user = actor.user_id.into_uuid();
        sqlx::query("INSERT INTO federation_accounts VALUES($1) ON CONFLICT DO NOTHING")
            .bind(user)
            .execute(&self.owner)
            .await
            .unwrap();
        let binding:Uuid=sqlx::query_scalar("INSERT INTO work_bindings(organization_id,connection_id,user_id,namespace,subject) VALUES($1,$2,$3,$2,$4) RETURNING id").bind(self.org.into_uuid()).bind(&self.connection).bind(user).bind(user.to_string()).fetch_one(&self.owner).await.unwrap();
        sqlx::query("INSERT INTO session_work_proofs(session_id,organization_id,connection_id,binding_id,user_id,expires_at) VALUES($1,$2,$3,$4,$5,clock_timestamp()+interval '1 hour')").bind(actor.session_id.into_uuid()).bind(self.org.into_uuid()).bind(&self.connection).bind(binding).bind(user).execute(&self.owner).await.unwrap();
        binding
    }
}

#[tokio::test]
async fn an_inbox_read_handle_cannot_publish_state_for_a_protected_notice() {
    use application::notifications::NotificationUnitOfWork;
    let f = Fixture::new().await;
    let inbox = Notifications::new(f.db.clone());
    f.projects
        .create(&f.actor, f.org, "Private".into())
        .await
        .unwrap();
    let id = inbox
        .list(&f.actor, None, NotificationFilter::Active)
        .await
        .unwrap()[0]
        .notification
        .id;
    f.enforce().await;
    let mut tx = f.db.begin_notifications(&f.actor, None).await.unwrap();
    assert_eq!(tx.dismiss_notification(id).await, Err(Error::Forbidden));
    tx.commit().await.unwrap();
    let written: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM notification_user_states WHERE notification_id=$1)",
    )
    .bind(id.into_uuid())
    .fetch_one(&f.owner)
    .await
    .unwrap();
    assert!(!written);
}

#[tokio::test]
async fn enforcing_a_connection_locks_existing_members_and_their_inbox_until_proved() {
    let f = Fixture::new().await;
    let project = f
        .projects
        .create(&f.actor, f.org, "Sensitive project".into())
        .await
        .unwrap();
    let inbox = Notifications::new(f.db.clone());
    let id = inbox
        .list(&f.actor, None, NotificationFilter::All)
        .await
        .unwrap()[0]
        .notification
        .id;
    f.enforce().await;
    assert!(matches!(
        f.projects.get(&f.actor, f.org, project.id).await,
        Err(Error::Forbidden)
    ));
    assert_eq!(
        f.orgs.rename(&f.actor, f.org, "Denied").await,
        Err(Error::Forbidden)
    );
    assert_eq!(inbox.active_count(&f.actor).await, Ok(0));
    assert_eq!(
        inbox
            .list(&f.actor, None, NotificationFilter::All)
            .await
            .unwrap(),
        Vec::new()
    );
    assert_eq!(inbox.dismiss(&f.actor, id).await, Err(Error::NotFound));
    assert_eq!(f.db.deletion_blockers(&f.actor).await.unwrap(), Vec::new());
    assert_eq!(
        f.db.delete_blocking_organization(&f.bearer, f.org, false, Uuid::now_v7())
            .await,
        Err(Error::Forbidden)
    );
    let binding = f.prove(&f.actor).await;
    assert_eq!(
        f.projects
            .get(&f.actor, f.org, project.id)
            .await
            .unwrap()
            .name,
        "Sensitive project"
    );
    assert_eq!(inbox.active_count(&f.actor).await, Ok(1));
    sqlx::query("DELETE FROM work_bindings WHERE id=$1")
        .bind(binding)
        .execute(&f.owner)
        .await
        .unwrap();
    assert!(matches!(
        f.orgs.get(&f.actor, f.org).await,
        Err(Error::Forbidden)
    ));
    f.prove(&f.actor).await;
    let blockers = f.db.deletion_blockers(&f.actor).await.unwrap();
    assert_eq!(blockers.len(), 1);
    assert_eq!(blockers[0].id, f.org);
    assert!(blockers[0].only_member);
    f.db.delete_blocking_organization(&f.bearer, f.org, false, Uuid::now_v7())
        .await
        .unwrap();
    let retained: bool = sqlx::query_scalar("SELECT EXISTS(SELECT FROM organizations WHERE id=$1)")
        .bind(f.org.into_uuid())
        .fetch_one(&f.owner)
        .await
        .unwrap();
    assert!(!retained);
}

#[tokio::test]
async fn invitation_requires_the_invitees_own_proof_and_still_needs_explicit_acceptance() {
    let f = Fixture::new().await;
    let recipient = Fixture::new().await;
    let invites = Invitations::new(f.db.clone(), Arc::new(SystemIds), Arc::new(SystemClock));
    let id = invites
        .invite(&f.actor, f.org, &recipient.email, false)
        .await
        .unwrap();
    f.enforce().await;
    assert_eq!(
        invites.accept(&recipient.actor, id).await,
        Err(Error::Forbidden)
    );
    assert_eq!(
        invites.decline_invitation(&recipient.actor, id).await,
        Err(Error::Forbidden)
    );
    let rows = invites
        .received_invitations(&recipient.actor, None)
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert!(rows[0].work_sso_required);
    assert_ne!(rows[0].inviter_name, f.email);
    f.prove(&recipient.actor).await;
    assert!(matches!(
        f.orgs.get(&recipient.actor, f.org).await,
        Err(Error::Forbidden)
    ));
    invites.accept(&recipient.actor, id).await.unwrap();
    assert!(!f.orgs.get(&recipient.actor, f.org).await.unwrap().is_admin);
}

#[tokio::test]
async fn proof_is_private_to_one_session_and_connection_and_does_not_replace_membership() {
    let f = Fixture::new().await;
    let other = Fixture::new().await;
    let work = f.scoped_session().await;
    // Membership in another tenant does not make it discoverable by this session.
    sqlx::query("INSERT INTO memberships(organization_id,user_id,is_admin) VALUES($1,$2,true)")
        .bind(other.org.into_uuid())
        .bind(work.user_id.into_uuid())
        .execute(&f.owner)
        .await
        .unwrap();
    let invites = Invitations::new(f.db.clone(), Arc::new(SystemIds), Arc::new(SystemClock));
    let foreign = invites
        .invite(&other.actor, other.org, &f.email, false)
        .await
        .unwrap();
    other
        .projects
        .create(&other.actor, other.org, "Foreign notice".into())
        .await
        .unwrap();
    assert_eq!(
        invites.received_invitations(&work, None).await.unwrap(),
        Vec::new()
    );
    assert_eq!(invites.accept(&work, foreign).await, Err(Error::NotFound));
    assert_eq!(
        Notifications::new(f.db.clone()).active_count(&work).await,
        Ok(0)
    );
    f.prove(&work).await;
    f.enforce().await;
    assert!(f.orgs.get(&work, f.org).await.is_ok());
    assert!(matches!(
        f.orgs.get(&work, other.org).await,
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        f.orgs.get(&f.actor, f.org).await,
        Err(Error::Forbidden)
    ));
    let locked = f
        .orgs
        .list(&f.actor, None, false)
        .await
        .unwrap()
        .into_iter()
        .find(|row| row.id == f.org)
        .unwrap();
    assert!(locked.work_sso_required && !locked.is_admin);
    let discovered = f.orgs.list(&work, None, false).await.unwrap();
    assert_eq!(discovered.len(), 1);
    assert!(discovered[0].is_admin && !discovered[0].work_sso_required);
    let replacement = Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO federation_connections(id,namespace,organization_id) VALUES($1,$1,$2)",
    )
    .bind(&replacement)
    .bind(f.org.into_uuid())
    .execute(&f.owner)
    .await
    .unwrap();
    sqlx::query("UPDATE organization_sso_policies SET connection_id=$2 WHERE organization_id=$1")
        .bind(f.org.into_uuid())
        .bind(replacement)
        .execute(&f.owner)
        .await
        .unwrap();
    assert!(matches!(
        f.orgs.get(&work, f.org).await,
        Err(Error::Forbidden)
    ));
    sqlx::query("DELETE FROM organization_sso_policies WHERE organization_id=$1")
        .bind(f.org.into_uuid())
        .execute(&f.owner)
        .await
        .unwrap();
    assert!(f.orgs.get(&f.actor, f.org).await.is_ok());
    sqlx::query("DELETE FROM memberships WHERE organization_id=$1 AND user_id=$2")
        .bind(f.org.into_uuid())
        .bind(work.user_id.into_uuid())
        .execute(&f.owner)
        .await
        .unwrap();
    assert!(matches!(
        f.orgs.get(&work, f.org).await,
        Err(Error::Forbidden)
    ));
    sqlx::query("INSERT INTO memberships(organization_id,user_id,is_admin) VALUES($1,$2,true)")
        .bind(f.org.into_uuid())
        .bind(work.user_id.into_uuid())
        .execute(&f.owner)
        .await
        .unwrap();
    // Disabled enforcement does not transform a work credential into an ordinary one;
    // rejoining cannot resurrect the removed membership's proof.
    assert!(matches!(
        f.orgs.get(&work, f.org).await,
        Err(Error::Forbidden)
    ));
}

#[tokio::test]
async fn work_proof_expiring_before_publication_rolls_back_the_entire_change() {
    use application::projects::ProjectUnitOfWork;
    let f = Fixture::new().await;
    f.enforce().await;
    let binding = f.prove(&f.actor).await;
    sqlx::query("UPDATE session_work_proofs SET expires_at=clock_timestamp()+interval '1 second' WHERE binding_id=$1")
        .bind(binding).execute(&f.owner).await.unwrap();
    let mut tx = f.db.begin_projects(f.org).await.unwrap();
    tx.require_member(&f.actor, f.org).await.unwrap();
    let id = Uuid::now_v7();
    let project = domain::Project::new(id.into(), f.org, "Unpublished".into()).unwrap();
    tx.insert_project(&project).await.unwrap();
    tx.audit(&f.actor, "project.created", id).await.unwrap();
    sqlx::query("SELECT pg_sleep(greatest(0,extract(epoch FROM expires_at-clock_timestamp()))::double precision) FROM session_work_proofs WHERE binding_id=$1")
        .bind(binding).execute(&f.owner).await.unwrap();
    assert_eq!(tx.commit_change(&f.actor).await, Err(Error::Forbidden));
    let remains: bool = sqlx::query_scalar("SELECT EXISTS(SELECT FROM projects WHERE id=$1) OR EXISTS(SELECT FROM audit_events WHERE subject=$1)")
        .bind(id).fetch_one(&f.owner).await.unwrap();
    assert!(!remains);
}
