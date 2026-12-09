//! Installation-wide projections and explicit commands. Implementations authenticate
//! the operator inside the transaction that reads or changes the resource.
use async_trait::async_trait;
use domain::{Error, InvitationStatus};
use jiff::Timestamp;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Default)]
pub struct PlatformFilter {
    pub q: String,
    pub after: Option<Uuid>,
    pub organization: Option<Uuid>,
    pub actor: Option<Uuid>,
    pub action: Option<String>,
    pub resource_type: Option<String>,
    pub from: Option<Timestamp>,
    pub until: Option<Timestamp>,
}

pub struct PlatformAccount {
    pub id: Uuid,
    pub email: String,
    pub disabled: bool,
    pub verified_at: Timestamp,
}
pub struct PlatformOrganization {
    pub id: Uuid,
    pub name: String,
    pub archived: bool,
}
pub struct PlatformProject {
    pub id: Uuid,
    pub name: String,
    pub organization_id: Uuid,
    pub organization_name: String,
    pub organization_archived: bool,
    pub archived: bool,
    pub version: i64,
}
pub struct PlatformInvitation {
    pub id: Uuid,
    pub email: String,
    pub organization_id: Uuid,
    pub organization_name: String,
    pub organization_archived: bool,
    pub is_admin: bool,
    pub status: InvitationStatus,
    pub expires_at: Timestamp,
}
pub struct PlatformOperator {
    pub id: Uuid,
    pub email: String,
    pub revoked: bool,
    pub created_at: Timestamp,
}
pub struct PlatformMembership {
    pub account_id: Uuid,
    pub email: String,
    pub disabled: bool,
    pub organization_id: Uuid,
    pub organization_name: String,
    pub is_admin: bool,
}
pub struct PlatformAuditEvent {
    pub id: Uuid,
    pub operator_id: Uuid,
    pub action: String,
    pub resource_type: String,
    pub target_id: Uuid,
    pub organization_id: Option<Uuid>,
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
        filter: &PlatformFilter,
    ) -> Result<Vec<PlatformAccount>, Error>;
    async fn account(&self, token: &str, id: Uuid) -> Result<PlatformAccount, Error>;
    async fn organizations(
        &self,
        token: &str,
        filter: &PlatformFilter,
    ) -> Result<Vec<PlatformOrganization>, Error>;
    async fn organization(&self, token: &str, id: Uuid) -> Result<PlatformOrganization, Error>;
    async fn projects(
        &self,
        token: &str,
        filter: &PlatformFilter,
    ) -> Result<Vec<PlatformProject>, Error>;
    async fn project(&self, token: &str, id: Uuid) -> Result<PlatformProject, Error>;
    async fn invitations(
        &self,
        token: &str,
        filter: &PlatformFilter,
    ) -> Result<Vec<PlatformInvitation>, Error>;
    async fn invitation(&self, token: &str, id: Uuid) -> Result<PlatformInvitation, Error>;
    async fn operators(
        &self,
        token: &str,
        filter: &PlatformFilter,
    ) -> Result<Vec<PlatformOperator>, Error>;
    async fn operator(&self, token: &str, id: Uuid) -> Result<PlatformOperator, Error>;
    async fn account_memberships(
        &self,
        token: &str,
        id: Uuid,
        filter: &PlatformFilter,
    ) -> Result<Vec<PlatformMembership>, Error>;
    async fn organization_members(
        &self,
        token: &str,
        id: Uuid,
        filter: &PlatformFilter,
    ) -> Result<Vec<PlatformMembership>, Error>;
    async fn audit_log(
        &self,
        token: &str,
        filter: &PlatformFilter,
    ) -> Result<Vec<PlatformAuditEvent>, Error>;
}

#[derive(Clone, Copy)]
pub enum PlatformCommand {
    SuspendAccount,
    RestoreAccount,
    ArchiveOrganization,
    RestoreOrganization,
    ArchiveProject { version: i64 },
    RestoreProject { version: i64 },
    RevokeInvitation,
}

#[async_trait]
pub trait PlatformWrite: Send + Sync {
    async fn change(
        &self,
        token: &str,
        command: PlatformCommand,
        id: Uuid,
        correlation: Uuid,
        reason: &str,
    ) -> Result<Option<domain::OrganizationId>, Error>;
}

pub trait PlatformResources: PlatformRead + PlatformWrite {}
impl<T: PlatformRead + PlatformWrite> PlatformResources for T {}

/// Validate the operator-supplied audit note at the command boundary.
///
/// # Errors
/// Rejects blank, multiline or overlong notes.
pub fn audit_reason(raw: &str) -> Result<&str, Error> {
    let reason = raw.trim();
    if reason.is_empty() || reason.chars().count() > 500 || reason.chars().any(char::is_control) {
        return Err(Error::Invalid);
    }
    Ok(reason)
}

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

    #[must_use]
    pub fn reads(&self) -> &dyn PlatformRead {
        self.resources.as_ref()
    }

    /// Apply a governed lifecycle transition and invalidate affected customer data after commit.
    ///
    /// # Errors
    /// Rejects unauthorized operators, invalid reasons and conflicting transitions.
    pub async fn change(
        &self,
        token: &str,
        command: PlatformCommand,
        id: Uuid,
        correlation: Uuid,
        reason: &str,
    ) -> Result<(), Error> {
        let affected = self
            .resources
            .change(token, command, id, correlation, audit_reason(reason)?)
            .await?;
        if let (Some(org), Some(cache)) = (affected, &self.cache) {
            let _ = cache.invalidate(org).await;
        }
        Ok(())
    }
}
