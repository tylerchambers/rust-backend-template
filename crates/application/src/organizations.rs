use crate::{Actor, authority::TenantAuthority, transaction::TenantTransaction};
use async_trait::async_trait;
use domain::{Error, OrganizationId, UserId, validate_name};
use std::sync::Arc;

pub struct OrganizationSummary {
    /// This session must prove work identity before opening the organization.
    pub work_sso_required: bool,
    pub id: OrganizationId,
    pub name: String,
    pub is_admin: bool,
}
pub struct OrganizationDetail {
    pub id: OrganizationId,
    pub name: String,
    pub is_admin: bool,
    pub can_leave: bool,
}
pub struct MemberSummary {
    pub user_id: UserId,
    pub is_admin: bool,
}

/// Account-scoped discovery transaction before actor validation; carries no
/// tenant context, mutation, or audit capability.
///
/// ```compile_fail,E0599
/// use application::organizations::DiscoveryTransaction;
/// async fn mutate(tx: &mut dyn DiscoveryTransaction, org: domain::OrganizationId) {
///     tx.insert_organization(org, "Bad").await.unwrap();
/// }
/// ```
///
/// ```compile_fail,E0599
/// use application::organizations::DiscoveryTransaction;
/// async fn list_before_validation(tx: &mut dyn DiscoveryTransaction) {
///     tx.list_organizations(None, false).await.unwrap();
/// }
/// ```
#[async_trait]
pub trait DiscoveryTransaction: Send {
    /// Lock and verify the caller's live session, enabling SELECT-only
    /// self-discovery for that actor within this transaction.
    async fn authorize_discovery(
        self: Box<Self>,
        actor: &Actor,
    ) -> Result<Box<dyn AuthorizedDiscoveryTransaction>, Error>;
}

/// Account-scoped discovery transaction after locked live-session validation.
///
/// ```compile_fail,E0599
/// use application::organizations::AuthorizedDiscoveryTransaction;
/// async fn audit(tx: &mut dyn AuthorizedDiscoveryTransaction, actor: &application::Actor) {
///     tx.audit(actor, "organization.created", uuid::Uuid::nil()).await.unwrap();
/// }
/// ```
#[async_trait]
pub trait AuthorizedDiscoveryTransaction: Send {
    async fn list_organizations(
        &mut self,
        after: Option<OrganizationId>,
        archived: bool,
    ) -> Result<Vec<OrganizationSummary>, Error>;
    async fn commit(self: Box<Self>) -> Result<(), Error>;
}

#[async_trait]
pub trait OrganizationRepository: Send {
    /// Serialize organization changes, then verify the caller's live admin membership.
    async fn authorize_change(
        self: Box<Self>,
        actor: &Actor,
    ) -> Result<Box<dyn OrganizationChange>, Error>;
    async fn load_organization(
        &mut self,
        user: UserId,
        is_admin: bool,
    ) -> Result<OrganizationDetail, Error>;
    async fn list_members(&mut self, after: Option<UserId>) -> Result<Vec<MemberSummary>, Error>;
    /// Creating a tenant is an account action: a work-only session cannot authorize it.
    async fn require_account_session(&mut self, actor: &Actor) -> Result<(), Error>;
    async fn insert_organization(&mut self, id: OrganizationId, name: &str) -> Result<(), Error>;
    async fn insert_admin(
        &mut self,
        organization: OrganizationId,
        user: UserId,
    ) -> Result<(), Error>;
}

#[async_trait]
pub trait OrganizationChange: TenantTransaction {
    async fn rename(&mut self, name: &str) -> Result<(), Error>;
    async fn set_archived(
        &mut self,
        archived: bool,
        correlation_id: uuid::Uuid,
    ) -> Result<(), Error>;
}

/// Tenant-scoped organization creation and member reads share one transaction boundary.
///
/// ```compile_fail,E0599
/// use application::organizations::OrganizationTransaction;
/// async fn discover(tx: &mut dyn OrganizationTransaction) {
///     tx.list_organizations(None, false).await.unwrap();
/// }
/// ```
pub trait OrganizationTransaction:
    TenantAuthority + OrganizationRepository + TenantTransaction
{
}
impl<T: TenantAuthority + OrganizationRepository + TenantTransaction> OrganizationTransaction
    for T
{
}

/// Begins organization creation or discovery without project or membership administration.
#[async_trait]
pub trait OrganizationUnitOfWork: Send + Sync {
    /// Begin account-scoped discovery with no selected tenant. The returned
    /// handle must validate a live session before enabling SELECT-only visibility.
    async fn begin_discovery(&self) -> Result<Box<dyn DiscoveryTransaction>, Error>;

    async fn begin_organization(
        &self,
        organization: OrganizationId,
    ) -> Result<Box<dyn OrganizationTransaction>, Error>;
}

pub struct Organizations {
    uow: Arc<dyn OrganizationUnitOfWork>,
    ids: Arc<dyn crate::IdGenerator>,
}
impl Organizations {
    /// List one page of the authenticated actor's organizations.
    ///
    /// # Errors
    /// Propagates invalid session and transaction errors.
    pub async fn list(
        &self,
        actor: &Actor,
        after: Option<OrganizationId>,
        archived: bool,
    ) -> Result<Vec<OrganizationSummary>, Error> {
        let mut tx = self
            .uow
            .begin_discovery()
            .await?
            .authorize_discovery(actor)
            .await?;
        let rows = tx.list_organizations(after, archived).await?;
        tx.commit().await?;
        Ok(rows)
    }
    /// Load one organization summary after checking current tenant membership.
    ///
    /// # Errors
    /// Propagates invalid session, non-membership, and transaction errors.
    pub async fn get(
        &self,
        actor: &Actor,
        org: OrganizationId,
    ) -> Result<OrganizationDetail, Error> {
        let mut tx = self.uow.begin_organization(org).await?;
        let is_admin = tx.admin_status(actor, org).await?;
        let detail = tx.load_organization(actor.user_id, is_admin).await?;
        tx.commit().await?;
        Ok(detail)
    }
    /// List one member page after checking current tenant membership.
    ///
    /// # Errors
    /// Propagates session, membership and transaction errors.
    pub async fn members(
        &self,
        actor: &Actor,
        org: OrganizationId,
        after: Option<UserId>,
    ) -> Result<Vec<MemberSummary>, Error> {
        let mut tx = self.uow.begin_organization(org).await?;
        tx.require_member(actor, org).await?;
        let rows = tx.list_members(after).await?;
        tx.commit().await?;
        Ok(rows)
    }
    pub fn new(uow: Arc<dyn OrganizationUnitOfWork>, ids: Arc<dyn crate::IdGenerator>) -> Self {
        Self { uow, ids }
    }
    /// Rename an organization and record the change atomically.
    ///
    /// # Errors
    /// Rejects invalid names and callers without current admin authority.
    pub async fn rename(
        &self,
        actor: &Actor,
        org: OrganizationId,
        name: &str,
    ) -> Result<(), Error> {
        validate_name(name)?;
        let mut tx = self
            .uow
            .begin_organization(org)
            .await?
            .authorize_change(actor)
            .await?;
        tx.rename(name).await?;
        tx.audit(actor, "organization.renamed", org.into_uuid())
            .await?;
        tx.commit().await
    }

    /// Archive or restore an organization without changing its contents.
    ///
    /// # Errors
    /// Requires current admin authority. A repeated transition returns a conflict.
    pub async fn set_archived(
        &self,
        actor: &Actor,
        org: OrganizationId,
        archived: bool,
    ) -> Result<(), Error> {
        let mut tx = self
            .uow
            .begin_organization(org)
            .await?
            .authorize_change(actor)
            .await?;
        tx.set_archived(archived, actor.correlation_id).await?;
        let action = if archived {
            "organization.archived"
        } else {
            "organization.restored"
        };
        tx.audit(actor, action, org.into_uuid()).await?;
        tx.commit().await
    }

    /// Create an organization, admin membership and audit record atomically.
    ///
    /// # Errors
    /// Rejects invalid names or sessions; propagates transaction errors.
    pub async fn create(&self, actor: &Actor, name: String) -> Result<OrganizationId, Error> {
        validate_name(&name)?;
        let id = self.ids.organization();
        let mut tx = self.uow.begin_organization(id).await?;
        tx.require_account_session(actor).await?;
        tx.insert_organization(id, &name).await?;
        tx.insert_admin(id, actor.user_id).await?;
        tx.audit(actor, "organization.created", id.into_uuid())
            .await?;
        tx.commit().await?;
        Ok(id)
    }
}
