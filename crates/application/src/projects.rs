use crate::{Actor, authority::TenantAuthority, transaction::TenantTransaction};
use async_trait::async_trait;
use domain::{Error, OrganizationId, Project, ProjectId};
use std::sync::Arc;
use uuid::Uuid;

/// Best-effort, eventually consistent read projection; never an authority source.
#[async_trait]
pub trait ProjectCache: Send + Sync {
    async fn get(&self, organization: OrganizationId) -> Result<Option<Vec<Project>>, Error>;
    async fn put(&self, organization: OrganizationId, projects: &[Project]) -> Result<(), Error>;
    async fn invalidate(&self, organization: OrganizationId) -> Result<(), Error>;
}

#[async_trait]
pub trait ProjectRepository: Send {
    async fn enqueue_project_change(
        &mut self,
        project: ProjectId,
        correlation_id: Uuid,
    ) -> Result<(), Error>;
    async fn insert_project(&mut self, project: &Project) -> Result<(), Error>;
    async fn load_project(&mut self, id: ProjectId) -> Result<Project, Error>;
    async fn save_project(&mut self, project: &Project, expected: i64) -> Result<(), Error>;
    async fn delete_project(&mut self, id: ProjectId, expected: i64) -> Result<(), Error>;
    async fn search_projects(
        &mut self,
        prefix: &str,
        after: Option<ProjectId>,
    ) -> Result<Vec<Project>, Error>;
    async fn list_projects(&mut self, after: Option<ProjectId>) -> Result<Vec<Project>, Error>;
}

/// A project consumer cannot mutate membership authority.
///
/// ```compile_fail,E0599
/// use application::projects::ProjectTransaction;
/// async fn change(tx: &mut dyn ProjectTransaction, user: domain::UserId) {
///     tx.set_admin(user, true).await.unwrap();
/// }
/// ```
///
/// ```compile_fail,E0599
/// use application::projects::ProjectTransaction;
/// async fn remove(tx: &mut dyn ProjectTransaction, user: domain::UserId) {
///     tx.remove_member(user).await.unwrap();
/// }
/// ```
/// Locking: project mutations deliberately do not use the phased
/// organization/identity lock ladder that memberships and invitations
/// require. A project row is a single-tenant resource: the version check
/// serializes concurrent writers, and the authority read already holds the
/// organization row `FOR KEY SHARE`, ordering mutations against
/// organization deletion. No mutation here touches identity, session or
/// membership rows; any future project feature that does must adopt the
/// phased ladder instead of extending this trait.
#[async_trait]
pub trait ProjectTransaction: TenantAuthority + ProjectRepository + TenantTransaction {
    /// After potential project/queue lock waits, check the already-locked actor's
    /// database-time session validity before publishing a write.
    async fn commit_change(self: Box<Self>, actor: &Actor) -> Result<(), Error>;
}

/// Begins project work with no organization or membership mutation capability.
#[async_trait]
pub trait ProjectUnitOfWork: Send + Sync {
    async fn begin_projects(
        &self,
        organization: OrganizationId,
    ) -> Result<Box<dyn ProjectTransaction>, Error>;
}

pub struct Projects {
    uow: Arc<dyn ProjectUnitOfWork>,
    ids: Arc<dyn crate::IdGenerator>,
    clock: Arc<dyn crate::Clock>,
    cache: Option<Arc<dyn ProjectCache>>,
}
impl Projects {
    pub fn new(
        uow: Arc<dyn ProjectUnitOfWork>,
        ids: Arc<dyn crate::IdGenerator>,
        clock: Arc<dyn crate::Clock>,
    ) -> Self {
        Self {
            uow,
            ids,
            clock,
            cache: None,
        }
    }
    #[must_use]
    pub fn with_cache(mut self, cache: Arc<dyn ProjectCache>) -> Self {
        self.cache = Some(cache);
        self
    }
    async fn authorized(
        &self,
        actor: &Actor,
        org: OrganizationId,
    ) -> Result<Box<dyn ProjectTransaction>, Error> {
        let mut tx = self.uow.begin_projects(org).await?;
        tx.require_member(actor, org).await?;
        Ok(tx)
    }
    /// Create a project with an atomic audit record and durable change job.
    ///
    /// # Errors
    /// Rejects invalid names or insufficient authority; propagates transaction errors.
    pub async fn create(
        &self,
        actor: &Actor,
        org: OrganizationId,
        name: String,
    ) -> Result<Project, Error> {
        let project = Project::new(self.ids.project(), org, name)?;
        let notification = domain::Notification::new(
            self.ids.notification(),
            org,
            domain::NotificationAudience::Organization,
            actor.user_id,
            project.id.into_uuid(),
            domain::NotificationPayload::ProjectCreated {
                project_name: project.name.clone(),
            },
            self.clock.now(),
        );
        let mut tx = self.authorized(actor, org).await?;
        tx.insert_project(&project).await?;
        tx.notify(&notification).await?;
        self.publish_change(tx, actor, &project, "project.created")
            .await?;
        Ok(project)
    }
    /// Rename a project with optimistic concurrency and atomic publication.
    ///
    /// # Errors
    /// Rejects invalid names, missing projects, stale versions or insufficient authority;
    /// propagates transaction errors. Cache invalidation is best effort.
    pub async fn rename(
        &self,
        actor: &Actor,
        org: OrganizationId,
        id: ProjectId,
        expected: i64,
        name: String,
    ) -> Result<Project, Error> {
        let mut tx = self.authorized(actor, org).await?;
        let mut project = tx.load_project(id).await?;
        project.rename(expected, name)?;
        tx.save_project(&project, expected).await?;
        self.publish_change(tx, actor, &project, "project.updated")
            .await?;
        Ok(project)
    }
    /// Change archive status at the reviewed version and publish the new state.
    ///
    /// # Errors
    /// Rejects missing authority, a missing project or a conflicting transition.
    pub async fn set_archived(
        &self,
        actor: &Actor,
        org: OrganizationId,
        id: ProjectId,
        expected: i64,
        archived: bool,
    ) -> Result<Project, Error> {
        let mut tx = self.authorized(actor, org).await?;
        let mut project = tx.load_project(id).await?;
        project.set_archived(expected, archived)?;
        tx.save_project(&project, expected).await?;
        let action = if archived {
            "project.archived"
        } else {
            "project.unarchived"
        };
        self.publish_change(tx, actor, &project, action).await?;
        Ok(project)
    }

    async fn publish_change(
        &self,
        mut tx: Box<dyn ProjectTransaction>,
        actor: &Actor,
        project: &Project,
        action: &str,
    ) -> Result<(), Error> {
        tx.enqueue_project_change(project.id, actor.correlation_id)
            .await?;
        tx.audit(actor, action, project.id.into_uuid()).await?;
        tx.commit_change(actor).await?;
        self.invalidate(project.organization_id).await;
        Ok(())
    }

    /// Permanently delete a project and its projection at the reviewed version.
    ///
    /// # Errors
    /// Requires current admin authority. Rejects a missing or stale project.
    pub async fn delete(
        &self,
        actor: &Actor,
        org: OrganizationId,
        id: ProjectId,
        expected: i64,
    ) -> Result<(), Error> {
        let mut tx = self.uow.begin_projects(org).await?;
        tx.require_admin(actor, org).await?;
        tx.load_project(id).await?.expect_version(expected)?;
        tx.delete_project(id, expected).await?;
        tx.audit(actor, "project.deleted", id.into_uuid()).await?;
        tx.commit_change(actor).await?;
        self.invalidate(org).await;
        Ok(())
    }

    async fn invalidate(&self, org: OrganizationId) {
        if let Some(cache) = &self.cache {
            let _ = cache.invalidate(org).await;
        }
    }

    /// Search one page of asynchronously indexed project names by literal prefix.
    ///
    /// # Errors
    /// Rejects an invalid prefix or missing membership; propagates transaction errors.
    pub async fn search(
        &self,
        actor: &Actor,
        org: OrganizationId,
        prefix: &str,
        after: Option<ProjectId>,
    ) -> Result<Vec<Project>, Error> {
        domain::validate_name(prefix)?;
        let mut tx = self.authorized(actor, org).await?;
        let projects = tx.search_projects(prefix, after).await?;
        tx.commit().await?;
        Ok(projects)
    }
    /// Load one project within the caller's organization.
    ///
    /// # Errors
    /// Rejects insufficient authority or a missing project; propagates transaction errors.
    pub async fn get(
        &self,
        actor: &Actor,
        org: OrganizationId,
        id: ProjectId,
    ) -> Result<Project, Error> {
        let mut tx = self.authorized(actor, org).await?;
        let project = tx.load_project(id).await?;
        tx.commit().await?;
        Ok(project)
    }
    /// List one project page after checking current tenant membership.
    ///
    /// # Errors
    /// Propagates session, membership and transaction errors. Cache failures fall back to storage.
    pub async fn list(
        &self,
        actor: &Actor,
        org: OrganizationId,
        after: Option<ProjectId>,
    ) -> Result<Vec<Project>, Error> {
        let mut tx = self.authorized(actor, org).await?;
        if after.is_none()
            && let Some(cache) = &self.cache
            && let Ok(Some(rows)) = cache.get(org).await
            && rows.iter().all(|p| p.organization_id == org)
        {
            tx.commit().await?;
            return Ok(rows);
        }
        let result = tx.list_projects(after).await?;
        tx.commit().await?;
        if after.is_none()
            && let Some(cache) = &self.cache
        {
            let _ = cache.put(org, &result).await;
        }
        Ok(result)
    }
}
