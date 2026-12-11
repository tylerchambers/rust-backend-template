use super::{Database, errors, transaction::TenantWork};
use crate::{InfraResult, river::jobs::ProjectChanged};
use application::projects::ProjectRepository;
use async_trait::async_trait;
use domain::{Error, Project, ProjectId};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

fn storage(error: sqlx::Error) -> Error {
    if error
        .as_database_error()
        .and_then(sqlx::error::DatabaseError::constraint)
        == Some("projects_archived_name")
    {
        return Error::Conflict;
    }
    errors::unavailable(error, "projects")
}
#[async_trait]
impl application::projects::ProjectTransaction for TenantWork {
    async fn commit_change(mut self: Box<Self>, actor: &application::Actor) -> Result<(), Error> {
        super::authority::live_email(&mut self.tx, actor)
            .await?
            .ok_or(Error::Unauthenticated)?;
        application::transaction::TenantTransaction::commit(self).await
    }
}
#[derive(sqlx::FromRow)]
struct ProjectRow {
    id: Uuid,
    organization_id: Uuid,
    name: String,
    version: i64,
    archived: bool,
}
impl From<ProjectRow> for Project {
    fn from(row: ProjectRow) -> Self {
        Self {
            id: row.id.into(),
            organization_id: row.organization_id.into(),
            name: row.name,
            version: row.version,
            archived: row.archived,
        }
    }
}
#[async_trait]
impl ProjectRepository for TenantWork {
    async fn enqueue_project_change(
        &mut self,
        id: ProjectId,
        correlation_id: Uuid,
    ) -> Result<(), Error> {
        self.db
            .enqueue_project_correlated(
                &mut self.tx,
                self.organization,
                id.into_uuid(),
                correlation_id,
            )
            .await
            .map_err(|_| errors::river_unavailable("projects"))
    }

    async fn insert_project(&mut self, p: &Project) -> Result<(), Error> {
        sqlx::query!(
            "INSERT INTO projects(id,organization_id,name,version,archived) VALUES($1,$2,$3,$4,$5)",
            p.id.into_uuid(),
            p.organization_id.into_uuid(),
            p.name,
            p.version,
            p.archived
        )
        .execute(&mut *self.tx)
        .await
        .map_err(storage)?;
        Ok(())
    }
    async fn load_project(&mut self, id: ProjectId) -> Result<Project, Error> {
        sqlx::query_as::<_, ProjectRow>(
            r"
            SELECT id,organization_id,name,version,archived
            FROM projects
            WHERE id=$1
            AND organization_id=$2
            ",
        )
        .bind(id.into_uuid())
        .bind(self.organization)
        .fetch_optional(&mut *self.tx)
        .await
        .map_err(storage)?
        .map(Into::into)
        .ok_or(Error::NotFound)
    }
    async fn save_project(&mut self, p: &Project, expected: i64) -> Result<(), Error> {
        let n = sqlx::query!(
            "UPDATE projects SET name=$1,version=$2,archived=$3 WHERE id=$4 AND organization_id=$5 AND version=$6",
            p.name,
            p.version,
            p.archived,
            p.id.into_uuid(),
            self.organization,
            expected
        )
            .execute(&mut *self.tx)
            .await
            .map_err(storage)?
            .rows_affected();
        if n == 1 { Ok(()) } else { Err(Error::Conflict) }
    }
    async fn search_projects(
        &mut self,
        term: &str,
        after: Option<ProjectId>,
        archived: bool,
    ) -> Result<Vec<Project>, Error> {
        Ok(sqlx::query_as::<_, ProjectRow>(
            r"SELECT i.project_id AS id, i.organization_id, i.name, i.version, i.archived
            FROM project_index i JOIN projects p ON (p.organization_id,p.id)=(i.organization_id,i.project_id)
            WHERE i.organization_id=$1 AND i.archived=$4 AND p.archived=i.archived
            AND strpos(i.search_name, lower($2)) > 0
            AND ($3::uuid IS NULL OR i.project_id>$3) ORDER BY i.project_id LIMIT 50",
        )
        .bind(self.organization)
        .bind(term)
        .bind(after.map(ProjectId::into_uuid))
        .bind(archived)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(storage)?
        .into_iter()
        .map(Into::into)
        .collect())
    }
    async fn list_projects(
        &mut self,
        after: Option<ProjectId>,
        archived: bool,
    ) -> Result<Vec<Project>, Error> {
        Ok(sqlx::query_as::<_, ProjectRow>(
            r"
            SELECT id,organization_id,name,version,archived
            FROM projects
            WHERE organization_id=$1 AND archived=$3
            AND ($2::uuid IS NULL OR id>$2)
            ORDER BY id
            LIMIT 50
            ",
        )
        .bind(self.organization)
        .bind(after.map(ProjectId::into_uuid))
        .bind(archived)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(storage)?
        .into_iter()
        .map(Into::into)
        .collect())
    }
}

impl Database {
    pub(crate) async fn refresh_project_index(
        &self,
        organization: Uuid,
        project: Uuid,
    ) -> Result<(), Error> {
        let mut tx = self.begin_tenant(organization).await.map_err(storage)?;
        // Match the organization lifecycle lock order before locking project/index rows.
        sqlx::query("SELECT id FROM organizations WHERE id=$1 FOR KEY SHARE")
            .bind(organization)
            .execute(&mut *tx)
            .await
            .map_err(storage)?;
        // Lock source before projection: deletion either wins first (no source),
        // or waits until our upsert commits and cascades the resulting index row.
        sqlx::query(
            "INSERT INTO project_index(organization_id,project_id,name,version,archived)
             SELECT organization_id,id,name,version,archived FROM (
                SELECT organization_id,id,name,version,archived FROM projects
                WHERE organization_id=$1 AND id=$2 FOR SHARE
             ) current_project
             ON CONFLICT(project_id) DO UPDATE SET name=EXCLUDED.name,
                 version=EXCLUDED.version,archived=EXCLUDED.archived
             WHERE project_index.version<=EXCLUDED.version",
        )
        .bind(organization)
        .bind(project)
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
        tx.commit().await.map_err(storage)
    }
}

impl Database {
    /// Enqueue a project change in the caller-owned transaction.
    ///
    /// # Errors
    /// Propagates River insertion errors; the caller owns commit or rollback.
    pub async fn enqueue_project(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        organization_id: Uuid,
        project_id: Uuid,
    ) -> InfraResult<()> {
        self.enqueue_project_correlated(tx, organization_id, project_id, Uuid::now_v7())
            .await
    }
    /// Enqueue a project change carrying the invocation correlation ID.
    ///
    /// # Errors
    /// Propagates River insertion errors; the caller owns commit or rollback.
    pub async fn enqueue_project_correlated(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        organization_id: Uuid,
        project_id: Uuid,
        correlation_id: Uuid,
    ) -> InfraResult<()> {
        self.jobs
            .insert(ProjectChanged {
                correlation_id,
                organization_id,
                project_id,
            })
            .tx(tx)
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod row_tests {
    #[tokio::test]
    #[allow(clippy::unwrap_used, reason = "Test setup must fail immediately")]
    async fn malformed_project_rows_return_decode_errors() {
        let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
            .await
            .unwrap();
        let result = sqlx::query_as::<_, super::ProjectRow>(r"
            SELECT 'not-a-uuid'::text AS id, gen_random_uuid() AS organization_id, 'name'::text AS name, 1::bigint AS version, false AS archived
            ").fetch_one(&pool).await;
        assert!(matches!(result, Err(sqlx::Error::ColumnDecode { .. })));
    }

    #[tokio::test]
    #[allow(
        clippy::unwrap_used,
        reason = "Test setup and assertions must fail immediately"
    )]
    async fn delayed_index_refresh_cannot_resurrect_a_project_after_organization_purge() {
        let pool = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
            .await
            .unwrap();
        migrate::migrate(&pool).await.unwrap();
        // The River worker runs this refresh as the RLS-enforced runtime role.
        let runtime = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap())
            .await
            .unwrap();
        let db = super::Database::new(runtime, &[17; 32]).unwrap();
        let org = uuid::Uuid::now_v7();
        let id = uuid::Uuid::now_v7();
        sqlx::query("INSERT INTO organizations(id,name) VALUES($1,'Index worker')")
            .bind(org)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO projects(organization_id,id,name) VALUES($1,$2,'Stable')")
            .bind(org)
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        db.refresh_project_index(org, id).await.unwrap();
        sqlx::query("UPDATE projects SET archived=true,version=2 WHERE id=$1")
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        db.refresh_project_index(org, id).await.unwrap();
        let indexed: (bool, i64) =
            sqlx::query_as("SELECT archived,version FROM project_index WHERE project_id=$1")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(indexed, (true, 2));

        let mut deletion = pool.begin().await.unwrap();
        let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut *deletion)
            .await
            .unwrap();
        sqlx::query("DELETE FROM organizations WHERE id=$1")
            .bind(org)
            .execute(&mut *deletion)
            .await
            .unwrap();
        let (refresh, ()) = tokio::join!(db.refresh_project_index(org, id), async {
            tokio::time::timeout(std::time::Duration::from_secs(5), async {
                loop {
                    let blocked: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT FROM pg_stat_activity WHERE $1=ANY(pg_blocking_pids(pid)))",
                    ).bind(pid).fetch_one(&pool).await.unwrap();
                    if blocked { break; }
                    tokio::task::yield_now().await;
                }
            }).await.unwrap();
            deletion.commit().await.unwrap();
        });
        refresh.unwrap();
        db.refresh_project_index(org, id).await.unwrap();
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT FROM project_index WHERE project_id=$1)")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(!exists);
    }
}
