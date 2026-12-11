use crate::Actor;
use async_trait::async_trait;
use domain::{Error, OrganizationId};

/// Current session and tenant membership authority, held until transaction completion.
/// Membership writers lock every involved identity through `authorize_admin`;
/// authority reads cannot safely be followed by acquiring another identity.
#[async_trait]
pub trait TenantAuthority: Send {
    /// Whether the actor is an admin member, for use as response data only.
    /// Returns an error for a stale session or missing membership, never `false`.
    /// Authorization gates must use `require_member` or `require_admin` instead.
    async fn admin_status(
        &mut self,
        actor: &Actor,
        organization: OrganizationId,
    ) -> Result<bool, Error>;

    /// Errors with `Forbidden` unless the actor holds a live membership.
    async fn require_member(
        &mut self,
        actor: &Actor,
        organization: OrganizationId,
    ) -> Result<(), Error> {
        self.admin_status(actor, organization).await?;
        Ok(())
    }

    /// Errors with `Forbidden` unless the actor holds a live admin membership.
    async fn require_admin(
        &mut self,
        actor: &Actor,
        organization: OrganizationId,
    ) -> Result<(), Error> {
        if !self.admin_status(actor, organization).await? {
            return Err(Error::Forbidden);
        }
        Ok(())
    }
}
