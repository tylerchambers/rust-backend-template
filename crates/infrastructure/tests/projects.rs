#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Test setup and assertions must fail immediately on unexpected errors"
)]

use application::Actor;
use application::Organizations;
use application::authentication::IdentityRepository;
use application::authentication::LoginProof;
use application::projects::ProjectCache;
use application::{Projects, Secrets};
use domain::{Error, OrganizationId, Project};
use infrastructure::postgres::Database;
use infrastructure::system::{SystemClock, SystemIds, SystemSecrets};
use std::sync::Arc;
use uuid::Uuid;
struct FixedIds {
    organization: domain::OrganizationId,
    project: domain::ProjectId,
}
impl application::IdGenerator for FixedIds {
    fn organization(&self) -> domain::OrganizationId {
        self.organization
    }
    fn project(&self) -> domain::ProjectId {
        self.project
    }
    fn invitation(&self) -> domain::InvitationId {
        Uuid::now_v7().into()
    }
    fn notification(&self) -> domain::NotificationId {
        Uuid::now_v7().into()
    }
}

async fn sign_in(db: &Database) -> Actor {
    let link = db
        .issue_login(&format!("{}@example.test", Uuid::now_v7()), &SystemSecrets)
        .await
        .unwrap()
        .0
        .token;
    db.consume_login(
        LoginProof::Token(&link),
        &SystemSecrets.token(),
        application::authentication::SignInDetails::UNKNOWN,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn project_policy_concurrency_and_organization_atomicity() {
    let (pool, db) = project_database().await;
    let actor = sign_in(&db).await;
    let ids = Arc::new(FixedIds {
        organization: Uuid::now_v7().into(),
        project: Uuid::now_v7().into(),
    });
    let invalid = Actor {
        correlation_id: Uuid::now_v7(),
        user_id: actor.user_id,
        session_id: Uuid::now_v7().into(),
    };
    assert!(
        Organizations::new(db.clone(), ids.clone())
            .create(&invalid, "forged".into())
            .await
            .is_err()
    );
    let org = Organizations::new(db.clone(), ids.clone())
        .create(&actor, "Organization".into())
        .await
        .unwrap();
    let projects = Projects::new(db.clone(), ids.clone(), Arc::new(SystemClock));
    let p = projects
        .create(&actor, org, "Project".into())
        .await
        .unwrap();
    assert_eq!(org, ids.organization);
    assert_eq!(p.id, ids.project);
    let updated = projects
        .rename(&actor, org, p.id, 1, "Revised".into())
        .await
        .unwrap();
    assert_eq!(updated.version, 2);
    let correlated: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM audit_events a JOIN river_job j ON j.args->>'project_id'=a.subject::text AND j.args->>'correlation_id'=a.correlation_id::text WHERE a.subject=$1 AND a.correlation_id IS NOT NULL)").bind(p.id.into_uuid()).fetch_one(&pool).await.unwrap();
    assert!(
        correlated,
        "audit and durable job must share request correlation"
    );
    assert!(matches!(
        projects.rename(&actor, org, p.id, 1, "Stale".into()).await,
        Err(Error::Conflict)
    ));
    assert!(matches!(
        projects
            .list(&actor, Uuid::now_v7().into(), None, false)
            .await,
        Err(Error::Forbidden)
    ));
    let member = sign_in(&db).await;
    sqlx::query("INSERT INTO memberships(organization_id,user_id,is_admin) VALUES($1,$2,false)")
        .bind(org.into_uuid())
        .bind(member.user_id.into_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let projects = Projects::new(db, Arc::new(SystemIds), Arc::new(SystemClock));
    let created = projects
        .create(&member, org, "Member project".into())
        .await
        .unwrap();
    assert_eq!(
        projects.get(&actor, org, created.id).await.unwrap().id,
        created.id
    );
    let renamed = projects
        .rename(&member, org, p.id, updated.version, "Shared".into())
        .await
        .unwrap();
    assert_eq!(renamed.version, 3);
    assert_eq!(
        projects.get(&member, org, p.id).await.unwrap().name,
        "Shared"
    );
    assert_eq!(
        projects
            .list(&member, org, None, false)
            .await
            .unwrap()
            .len(),
        2
    );
    sqlx::query("DELETE FROM memberships WHERE organization_id=$1 AND user_id=$2")
        .bind(org.into_uuid())
        .bind(member.user_id.into_uuid())
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        projects.list(&member, org, None, false).await,
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        projects
            .rename(&member, org, p.id, 3, "Denied".into())
            .await,
        Err(Error::Forbidden)
    ));
}

async fn project_database() -> (sqlx::PgPool, Arc<Database>) {
    let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&pool).await.unwrap();
    let runtime = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap())
        .await
        .unwrap();
    (pool, Arc::new(Database::new(runtime, &[17; 32]).unwrap()))
}

async fn project_workspace() -> (sqlx::PgPool, Arc<Database>, Projects, Actor, OrganizationId) {
    let (pool, db) = project_database().await;
    let actor = sign_in(&db).await;
    let org = Organizations::new(db.clone(), Arc::new(SystemIds))
        .create(&actor, "Lifecycle".into())
        .await
        .unwrap();
    let projects = Projects::new(db.clone(), Arc::new(SystemIds), Arc::new(SystemClock));
    (pool, db, projects, actor, org)
}

// Models a late cache fill, or successful Redis reads while invalidation fails.
struct StalePage(Project);
#[async_trait::async_trait]
impl ProjectCache for StalePage {
    async fn get(&self, _: OrganizationId) -> Result<Option<Vec<Project>>, Error> {
        Ok(Some(vec![self.0.clone()]))
    }
    async fn invalidate(&self, _: OrganizationId) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
    async fn put(&self, _: OrganizationId, _: &[Project]) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
}

#[tokio::test]
async fn archive_transitions_require_live_authority_and_version_even_with_stale_cache() {
    let (pool, db, projects, admin, org) = project_workspace().await;
    let member = sign_in(&db).await;
    sqlx::query("INSERT INTO memberships(organization_id,user_id,is_admin) VALUES($1,$2,false)")
        .bind(org.into_uuid())
        .bind(member.user_id.into_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let project = projects
        .create(&member, org, "Original".into())
        .await
        .unwrap();
    let id = project.id;
    let projects = projects.with_cache(Arc::new(StalePage(project)));
    projects
        .set_archived(&member, org, id, 1, true)
        .await
        .unwrap();
    let listed = projects.list(&member, org, None, false).await.unwrap();
    assert!(!listed[0].archived);
    assert_eq!(listed[0].version, 1);
    assert!(projects.get(&member, org, id).await.unwrap().archived);
    let archived = projects.list(&member, org, None, true).await.unwrap();
    assert_eq!((archived[0].id, archived[0].version), (id, 2));
    assert!(matches!(
        projects.set_archived(&member, org, id, 1, false).await,
        Err(Error::Conflict)
    ));
    let error = sqlx::query(
        "UPDATE projects SET archived=false,name='Bypass',version=version+1 WHERE id=$1",
    )
    .bind(id.into_uuid())
    .execute(&pool)
    .await
    .unwrap_err();
    assert_eq!(
        error
            .as_database_error()
            .and_then(sqlx::error::DatabaseError::constraint),
        Some("projects_archived_name")
    );
    let other_org = Organizations::new(db, Arc::new(SystemIds))
        .create(&admin, "Other".into())
        .await
        .unwrap();
    // The cache always returns the first organization's page, even for other keys.
    assert!(
        projects
            .list(&admin, other_org, None, false)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        projects.set_archived(&admin, other_org, id, 2, false).await,
        Err(Error::NotFound)
    ));
    projects
        .set_archived(&member, org, id, 2, false)
        .await
        .unwrap();
    assert!(
        projects
            .list(&admin, org, None, true)
            .await
            .unwrap()
            .is_empty()
    );
    sqlx::query("DELETE FROM memberships WHERE organization_id=$1 AND user_id=$2")
        .bind(org.into_uuid())
        .bind(member.user_id.into_uuid())
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        projects.list(&member, org, None, false).await,
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        projects.set_archived(&member, org, id, 3, true).await,
        Err(Error::Forbidden)
    ));
    let actions: Vec<String> = sqlx::query_scalar("SELECT action FROM audit_events WHERE organization_id=$1 AND subject=$2 ORDER BY occurred_at,id")
        .bind(org.into_uuid()).bind(id.into_uuid()).fetch_all(&pool).await.unwrap();
    assert_eq!(
        actions,
        ["project.created", "project.archived", "project.unarchived"]
    );
    let jobs: i64 =
        sqlx::query_scalar("SELECT count(*) FROM river_job WHERE args->>'project_id'=$1")
            .bind(id.to_string())
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(jobs, 3);
}

#[tokio::test]
async fn runtime_cannot_delete_project_rows_directly() {
    let (_, db, projects, actor, org) = project_workspace().await;
    let project = projects
        .create(&actor, org, "Retained".into())
        .await
        .unwrap();
    let mut tx = db.begin_tenant(org.into_uuid()).await.unwrap();
    let denied = sqlx::query("DELETE FROM projects WHERE organization_id=$1 AND id=$2")
        .bind(org.into_uuid())
        .bind(project.id.into_uuid())
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        denied
            .as_database_error()
            .and_then(sqlx::error::DatabaseError::code)
            .as_deref(),
        Some("42501")
    );
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn competing_rename_and_archive_cannot_both_commit_the_reviewed_version() {
    let (_, _, projects, actor, org) = project_workspace().await;
    let project = projects
        .create(&actor, org, "Initial".into())
        .await
        .unwrap();
    let (renamed, archived) = tokio::join!(
        projects.rename(&actor, org, project.id, 1, "New".into()),
        projects.set_archived(&actor, org, project.id, 1, true),
    );
    let live = projects.get(&actor, org, project.id).await.unwrap();
    assert_eq!(live.version, 2);
    match archived {
        Ok(_) => {
            assert!(matches!(renamed, Err(Error::Conflict)));
            assert!(live.archived);
            assert_eq!(live.name, "Initial");
        }
        Err(error) => {
            assert_eq!(error, Error::Conflict);
            assert_eq!(renamed.unwrap().version, 2);
            assert!(!live.archived);
            assert_eq!(live.name, "New");
        }
    }
}

#[tokio::test]
async fn search_pages_literal_indexed_names_and_returns_only_the_authorized_tenant() {
    let (pool, db, projects, actor, org) = project_workspace().await;
    let stranger = sign_in(&db).await;
    let other = Organizations::new(db, Arc::new(SystemIds))
        .create(&stranger, "Hidden".into())
        .await
        .unwrap();
    for (tenant, count) in [(org, 107), (other, 56)] {
        sqlx::query(
            r"WITH added AS (INSERT INTO projects(id,organization_id,name,archived)
                SELECT gen_random_uuid(),$1,CASE n WHEN 52 THEN 'BuildXY'
                    WHEN 53 THEN 'X猫\%_!' WHEN 54 THEN 'X猫\%_?'
                    WHEN 55 THEN repeat(chr(1114111),120) ELSE 'Build%_' || n END, n>55
                FROM generate_series(1,$2::int) n RETURNING *)
             INSERT INTO project_index(organization_id,project_id,name,version,archived)
                SELECT organization_id,id,name,version,archived FROM added",
        )
        .bind(tenant.into_uuid())
        .bind(count)
        .execute(&pool)
        .await
        .unwrap();
    }
    let maximum = char::MAX.to_string().repeat(120);
    for (term, expected) in [(r"猫\%_!", r"X猫\%_!"), ("\u{10ffff}", maximum.as_str())] {
        let matches = projects
            .search(&actor, org, term, None, false)
            .await
            .unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].name, expected);
    }
    let first = projects
        .search(&actor, org, "ild%_", None, false)
        .await
        .unwrap();
    assert_eq!(first.len(), 50);
    let last = first.last().unwrap();
    let next = projects
        .search(&actor, org, "ILD%_", Some(last.id), false)
        .await
        .unwrap();
    assert_eq!(next.len(), 1);
    assert!(
        first
            .iter()
            .chain(&next)
            .map(|p| p.id.into_uuid())
            .is_sorted_by(|a, b| a < b)
    );
    assert!(
        first
            .iter()
            .chain(&next)
            .all(|p| p.organization_id == org && !p.archived)
    );
    assert_archived_pages(&projects, &actor, org).await;
    let one = &next[0];
    projects
        .rename(&actor, org, one.id, 1, "Different".into())
        .await
        .unwrap();
    let lagged = projects
        .search(&actor, org, "build%_", Some(last.id), false)
        .await
        .unwrap();
    assert_eq!(
        (lagged[0].name.as_str(), lagged[0].version),
        (one.name.as_str(), 1)
    );
    assert!(
        projects
            .search(&actor, org, "Different", None, false)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        projects.search(&stranger, org, "Build", None, false).await,
        Err(Error::Forbidden)
    ));
    // A lagging indexed name may still match, but an archived row must never
    // remain actionable in active search results.
    projects
        .set_archived(&actor, org, one.id, 2, true)
        .await
        .unwrap();
    assert!(
        projects
            .search(&actor, org, "build%_", Some(last.id), false)
            .await
            .unwrap()
            .is_empty()
    );
}

async fn assert_archived_pages(projects: &Projects, actor: &Actor, org: OrganizationId) {
    let first = projects
        .search(actor, org, "ild%_", None, true)
        .await
        .unwrap();
    assert_eq!(first.len(), 50);
    let cursor = first.last().unwrap().id;
    let rest = projects
        .search(actor, org, "ild%_", Some(cursor), true)
        .await
        .unwrap();
    assert_eq!(rest.len(), 2);
    assert!(
        first
            .iter()
            .chain(&rest)
            .all(|p| p.organization_id == org && p.archived)
    );
    assert!(rest.iter().all(|p| p.id.into_uuid() > cursor.into_uuid()));
    let list = projects.list(actor, org, Some(cursor), true).await.unwrap();
    assert!(list.iter().map(|p| p.id).eq(rest.iter().map(|p| p.id)));
}

#[tokio::test]
async fn session_expiring_while_archive_waits_cannot_publish_the_change_or_audit() {
    let (pool, _, projects, admin, org) = project_workspace().await;
    let project = projects.create(&admin, org, "Held".into()).await.unwrap();
    let mut barrier = pool.begin().await.unwrap();
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *barrier)
        .await
        .unwrap();
    sqlx::query("SELECT id FROM projects WHERE id=$1 FOR UPDATE")
        .bind(project.id.into_uuid())
        .execute(&mut *barrier)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE sessions SET expires_at=clock_timestamp()+interval '2 seconds' WHERE id=$1",
    )
    .bind(admin.session_id.into_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let (result, ()) = tokio::join!(
        projects.set_archived(&admin, org, project.id, 1, true),
        async {
            tokio::time::timeout(std::time::Duration::from_secs(5), async {
                loop {
                    let expired_and_waiting: bool = sqlx::query_scalar(
                        "SELECT expires_at<=clock_timestamp() AND
                    EXISTS(SELECT FROM pg_stat_activity WHERE $1=ANY(pg_blocking_pids(pid)))
                    FROM sessions WHERE id=$2",
                    )
                    .bind(pid)
                    .bind(admin.session_id.into_uuid())
                    .fetch_one(&pool)
                    .await
                    .unwrap();
                    if expired_and_waiting {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
            })
            .await
            .unwrap();
            barrier.commit().await.unwrap();
        }
    );
    assert!(matches!(result, Err(Error::Unauthenticated)));
    let outcome: (bool, bool) = sqlx::query_as(
        "SELECT archived,
            EXISTS(SELECT FROM audit_events WHERE subject=$1 AND action='project.archived') FROM projects WHERE id=$1",
    )
    .bind(project.id.into_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(outcome, (false, false));
}
