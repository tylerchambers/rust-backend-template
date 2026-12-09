//! Installation-wide projections and explicit commands. Implementations authenticate
//! the operator inside the transaction that reads or changes the resource.
use async_trait::async_trait;
use domain::{
    AuditReason, Error, InvitationId, InvitationStatus, OperatorId, OrganizationId, ProjectId,
    UserId,
};
use jiff::Timestamp;
use std::sync::Arc;
use uuid::Uuid;

fn validate_term(term: String) -> Result<String, Error> {
    if term.chars().count() > 200 {
        return Err(Error::Invalid);
    }
    Ok(term)
}

#[derive(Default)]
pub struct PlatformPage {
    q: String,
    after: Option<Uuid>,
}

impl PlatformPage {
    /// Validate a cursor-paginated platform search query.
    ///
    /// # Errors
    /// Rejects search terms longer than 200 characters.
    pub fn new(q: Option<String>, after: Option<Uuid>) -> Result<Self, Error> {
        Ok(Self {
            q: validate_term(q.unwrap_or_default())?,
            after,
        })
    }

    #[must_use]
    pub fn q(&self) -> &str {
        &self.q
    }

    #[must_use]
    pub const fn after(&self) -> Option<Uuid> {
        self.after
    }
}

#[derive(Default)]
pub struct TenantResourceFilter {
    q: String,
    after: Option<Uuid>,
    organization: Option<OrganizationId>,
}

impl TenantResourceFilter {
    /// Validate a tenant-scoped platform collection query.
    ///
    /// # Errors
    /// Rejects search terms longer than 200 characters.
    pub fn new(
        q: Option<String>,
        after: Option<Uuid>,
        organization: Option<OrganizationId>,
    ) -> Result<Self, Error> {
        Ok(Self {
            q: validate_term(q.unwrap_or_default())?,
            after,
            organization,
        })
    }

    #[must_use]
    pub fn q(&self) -> &str {
        &self.q
    }

    #[must_use]
    pub const fn after(&self) -> Option<Uuid> {
        self.after
    }

    #[must_use]
    pub const fn organization(&self) -> Option<OrganizationId> {
        self.organization
    }
}

#[derive(Default)]
pub struct AuditLogFilter {
    q: String,
    after: Option<Uuid>,
    actor: Option<OperatorId>,
    action: Option<String>,
    resource_type: Option<String>,
    from: Option<Timestamp>,
    until: Option<Timestamp>,
}

impl AuditLogFilter {
    /// Validate a platform audit log query, including range ordering and term bounds.
    ///
    /// # Errors
    /// Rejects inverted time ranges (`from >= until`) or text filters longer than 200 characters.
    pub fn new(
        q: Option<String>,
        after: Option<Uuid>,
        actor: Option<OperatorId>,
        action: Option<String>,
        resource_type: Option<String>,
        from: Option<Timestamp>,
        until: Option<Timestamp>,
    ) -> Result<Self, Error> {
        if matches!((from, until), (Some(from), Some(until)) if from >= until) {
            return Err(Error::Invalid);
        }
        Ok(Self {
            q: validate_term(q.unwrap_or_default())?,
            after,
            actor,
            action: action.map(validate_term).transpose()?,
            resource_type: resource_type.map(validate_term).transpose()?,
            from,
            until,
        })
    }

    #[must_use]
    pub fn q(&self) -> &str {
        &self.q
    }

    #[must_use]
    pub const fn after(&self) -> Option<Uuid> {
        self.after
    }

    #[must_use]
    pub const fn actor(&self) -> Option<OperatorId> {
        self.actor
    }

    #[must_use]
    pub fn action(&self) -> Option<&str> {
        self.action.as_deref()
    }

    #[must_use]
    pub fn resource_type(&self) -> Option<&str> {
        self.resource_type.as_deref()
    }

    #[must_use]
    pub const fn from(&self) -> Option<Timestamp> {
        self.from
    }

    #[must_use]
    pub const fn until(&self) -> Option<Timestamp> {
        self.until
    }
}

pub struct PlatformAccount {
    pub id: UserId,
    pub email: String,
    pub disabled: bool,
    pub verified_at: Timestamp,
}
pub struct PlatformOrganization {
    pub id: OrganizationId,
    pub name: String,
    pub archived: bool,
}
pub struct PlatformProject {
    pub id: ProjectId,
    pub name: String,
    pub organization_id: OrganizationId,
    pub organization_name: String,
    pub organization_archived: bool,
    pub archived: bool,
    pub version: i64,
}
pub struct PlatformInvitation {
    pub id: InvitationId,
    pub email: String,
    pub organization_id: OrganizationId,
    pub organization_name: String,
    pub organization_archived: bool,
    pub is_admin: bool,
    pub status: InvitationStatus,
    pub expires_at: Timestamp,
}
pub struct PlatformOperator {
    pub id: OperatorId,
    pub email: String,
    pub revoked: bool,
    pub created_at: Timestamp,
}
pub struct PlatformMembership {
    pub account_id: UserId,
    pub email: String,
    pub disabled: bool,
    pub organization_id: OrganizationId,
    pub organization_name: String,
    pub is_admin: bool,
}
pub struct PlatformAuditEvent {
    pub id: Uuid,
    pub operator_id: OperatorId,
    pub action: String,
    pub resource_type: String,
    pub target_id: Uuid,
    pub organization_id: Option<OrganizationId>,
    pub occurred_at: Timestamp,
    pub correlation_id: Uuid,
    pub reason: String,
    pub reviewed_version: Option<i64>,
}

#[async_trait]
pub trait PlatformRead: Send + Sync {
    async fn accounts(
        &self,
        token: &str,
        page: &PlatformPage,
    ) -> Result<Vec<PlatformAccount>, Error>;
    async fn account(&self, token: &str, id: UserId) -> Result<PlatformAccount, Error>;
    async fn organizations(
        &self,
        token: &str,
        page: &PlatformPage,
    ) -> Result<Vec<PlatformOrganization>, Error>;
    async fn organization(
        &self,
        token: &str,
        id: OrganizationId,
    ) -> Result<PlatformOrganization, Error>;
    async fn projects(
        &self,
        token: &str,
        filter: &TenantResourceFilter,
    ) -> Result<Vec<PlatformProject>, Error>;
    async fn project(&self, token: &str, id: ProjectId) -> Result<PlatformProject, Error>;
    async fn invitations(
        &self,
        token: &str,
        filter: &TenantResourceFilter,
    ) -> Result<Vec<PlatformInvitation>, Error>;
    async fn invitation(&self, token: &str, id: InvitationId) -> Result<PlatformInvitation, Error>;
    async fn operators(
        &self,
        token: &str,
        page: &PlatformPage,
    ) -> Result<Vec<PlatformOperator>, Error>;
    async fn operator(&self, token: &str, id: OperatorId) -> Result<PlatformOperator, Error>;
    async fn account_memberships(
        &self,
        token: &str,
        id: UserId,
        page: &PlatformPage,
    ) -> Result<Vec<PlatformMembership>, Error>;
    async fn organization_members(
        &self,
        token: &str,
        id: OrganizationId,
        page: &PlatformPage,
    ) -> Result<Vec<PlatformMembership>, Error>;
    async fn audit_log(
        &self,
        token: &str,
        filter: &AuditLogFilter,
    ) -> Result<Vec<PlatformAuditEvent>, Error>;
}

#[derive(Clone, Copy)]
pub enum PlatformCommand {
    SuspendAccount(UserId),
    RestoreAccount(UserId),
    ArchiveOrganization(OrganizationId),
    RestoreOrganization(OrganizationId),
    ArchiveProject { id: ProjectId, version: i64 },
    RestoreProject { id: ProjectId, version: i64 },
    RevokeInvitation(InvitationId),
}

#[async_trait]
pub trait PlatformWrite: Send + Sync {
    async fn change(
        &self,
        token: &str,
        command: PlatformCommand,
        correlation: Uuid,
        reason: &str,
    ) -> Result<Option<OrganizationId>, Error>;
}

pub trait PlatformResources: PlatformRead + PlatformWrite {}
impl<T: PlatformRead + PlatformWrite> PlatformResources for T {}

pub struct PlatformAdministration {
    resources: Arc<dyn PlatformResources>,
    cache: Option<Arc<dyn crate::projects::ProjectCache>>,
}

impl PlatformAdministration {
    pub fn new(resources: Arc<dyn PlatformResources>) -> Self {
        Self {
            resources,
            cache: None,
        }
    }

    #[must_use]
    pub fn with_cache(mut self, cache: Arc<dyn crate::projects::ProjectCache>) -> Self {
        self.cache = Some(cache);
        self
    }

    /// # Errors
    /// Rejects unauthorized operators or propagates storage errors.
    pub async fn accounts(
        &self,
        token: &str,
        page: &PlatformPage,
    ) -> Result<Vec<PlatformAccount>, Error> {
        self.resources.accounts(token, page).await
    }

    /// # Errors
    /// Rejects unauthorized operators, missing records, or storage errors.
    pub async fn account(&self, token: &str, id: UserId) -> Result<PlatformAccount, Error> {
        self.resources.account(token, id).await
    }

    /// # Errors
    /// Rejects unauthorized operators or propagates storage errors.
    pub async fn organizations(
        &self,
        token: &str,
        page: &PlatformPage,
    ) -> Result<Vec<PlatformOrganization>, Error> {
        self.resources.organizations(token, page).await
    }

    /// # Errors
    /// Rejects unauthorized operators, missing records, or storage errors.
    pub async fn organization(
        &self,
        token: &str,
        id: OrganizationId,
    ) -> Result<PlatformOrganization, Error> {
        self.resources.organization(token, id).await
    }

    /// # Errors
    /// Rejects unauthorized operators or propagates storage errors.
    pub async fn projects(
        &self,
        token: &str,
        filter: &TenantResourceFilter,
    ) -> Result<Vec<PlatformProject>, Error> {
        self.resources.projects(token, filter).await
    }

    /// # Errors
    /// Rejects unauthorized operators, missing records, or storage errors.
    pub async fn project(&self, token: &str, id: ProjectId) -> Result<PlatformProject, Error> {
        self.resources.project(token, id).await
    }

    /// # Errors
    /// Rejects unauthorized operators or propagates storage errors.
    pub async fn invitations(
        &self,
        token: &str,
        filter: &TenantResourceFilter,
    ) -> Result<Vec<PlatformInvitation>, Error> {
        self.resources.invitations(token, filter).await
    }

    /// # Errors
    /// Rejects unauthorized operators, missing records, or storage errors.
    pub async fn invitation(
        &self,
        token: &str,
        id: InvitationId,
    ) -> Result<PlatformInvitation, Error> {
        self.resources.invitation(token, id).await
    }

    /// # Errors
    /// Rejects unauthorized operators or propagates storage errors.
    pub async fn operators(
        &self,
        token: &str,
        page: &PlatformPage,
    ) -> Result<Vec<PlatformOperator>, Error> {
        self.resources.operators(token, page).await
    }

    /// # Errors
    /// Rejects unauthorized operators, missing records, or storage errors.
    pub async fn operator(&self, token: &str, id: OperatorId) -> Result<PlatformOperator, Error> {
        self.resources.operator(token, id).await
    }

    /// # Errors
    /// Rejects unauthorized operators or propagates storage errors.
    pub async fn account_memberships(
        &self,
        token: &str,
        id: UserId,
        page: &PlatformPage,
    ) -> Result<Vec<PlatformMembership>, Error> {
        self.resources.account_memberships(token, id, page).await
    }

    /// # Errors
    /// Rejects unauthorized operators or propagates storage errors.
    pub async fn organization_members(
        &self,
        token: &str,
        id: OrganizationId,
        page: &PlatformPage,
    ) -> Result<Vec<PlatformMembership>, Error> {
        self.resources.organization_members(token, id, page).await
    }

    /// # Errors
    /// Rejects unauthorized operators or propagates storage errors.
    pub async fn audit_log(
        &self,
        token: &str,
        filter: &AuditLogFilter,
    ) -> Result<Vec<PlatformAuditEvent>, Error> {
        self.resources.audit_log(token, filter).await
    }

    /// Apply a governed lifecycle transition and invalidate affected customer data after commit.
    ///
    /// # Errors
    /// Rejects unauthorized operators, invalid reasons and conflicting transitions.
    pub async fn change(
        &self,
        token: &str,
        command: PlatformCommand,
        correlation: Uuid,
        reason: &str,
    ) -> Result<(), Error> {
        let reason = AuditReason::parse(reason)?;
        let affected = self
            .resources
            .change(token, command, correlation, reason.as_str())
            .await?;
        if let (Some(org), Some(cache)) = (affected, &self.cache) {
            let _ = cache.invalidate(org).await;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{AuditLogFilter, PlatformPage, TenantResourceFilter};
    use domain::Error;
    use jiff::Timestamp;

    #[test]
    fn platform_filters_enforce_term_length_and_time_range_order() {
        let overlong = "a".repeat(201);
        assert!(PlatformPage::new(Some("a".repeat(200)), None).is_ok());
        assert!(matches!(
            PlatformPage::new(Some(overlong.clone()), None),
            Err(Error::Invalid)
        ));
        assert!(matches!(
            TenantResourceFilter::new(Some(overlong.clone()), None, None),
            Err(Error::Invalid)
        ));
        let earlier = Timestamp::from_second(1_700_000_000).ok();
        let later = Timestamp::from_second(1_700_000_100).ok();
        assert!(AuditLogFilter::new(None, None, None, None, None, earlier, later).is_ok());
        assert!(matches!(
            AuditLogFilter::new(None, None, None, None, None, later, earlier),
            Err(Error::Invalid)
        ));
        assert!(matches!(
            AuditLogFilter::new(None, None, None, None, None, earlier, earlier),
            Err(Error::Invalid)
        ));
        assert!(matches!(
            AuditLogFilter::new(None, None, None, Some(overlong), None, None, None),
            Err(Error::Invalid)
        ));
    }
}
