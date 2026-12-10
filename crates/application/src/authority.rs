use crate::Actor;
use async_trait::async_trait;
use domain::{Error, OrganizationId, UserId};

/// Tenant access requires a live session and membership, not either in isolation.
/// A work-only session must target its own organization and prove a live bound
/// work identity even without an enforced policy. When SSO is enforced, every
/// session must prove the policy's current connection. Hold that authority
/// through publication; a proof from another session or organization never counts.
/// Membership writers must first lock every involved identity via `lock_users`;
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

/// Authority transaction after a non-locking pre-check. Must serialize the
/// organization before locking any identities.
///
/// ```compile_fail,E0599
/// use application::authority::PrecheckedAuthority;
/// async fn skip_org_lock<L: ?Sized>(tx: Box<dyn PrecheckedAuthority<L>>, user: domain::UserId) {
///     tx.lock_users(&[user]).await.unwrap();
/// }
/// ```
#[async_trait]
pub trait PrecheckedAuthority<Locked: ?Sized>: Send {
    /// Serializes authority changes for an organization, including last-admin checks.
    async fn lock_organization(
        self: Box<Self>,
    ) -> Result<Box<dyn OrganizationLockedAuthority<Locked>>, Error>;
}

/// Authority transaction holding the organization lock. Must lock all involved
/// identities in deterministic order before reading authority or mutating rows.
///
/// ```compile_fail,E0599
/// use application::authority::{OrganizationLockedAuthority, UsersLockedAdminAuthority};
/// async fn skip_user_locks<M: ?Sized>(
///     tx: Box<dyn OrganizationLockedAuthority<dyn UsersLockedAdminAuthority<M>>>,
///     actor: &application::Actor,
///     org: domain::OrganizationId,
/// ) {
///     tx.authorize_admin(actor, org).await.unwrap();
/// }
/// ```
#[async_trait]
pub trait OrganizationLockedAuthority<Locked: ?Sized>: Send {
    /// Lock all involved identities at retirement strength in deterministic order.
    /// Call once after organization serialization, before any authority/row reads.
    /// Include actor and target; no additional identities may be acquired later.
    async fn lock_users(self: Box<Self>, users: &[UserId]) -> Result<Box<Locked>, Error>;
}

/// Authority transaction holding organization and identity locks, awaiting
/// post-wait admin verification before exposing mutation capabilities.
#[async_trait]
pub trait UsersLockedAdminAuthority<M: ?Sized>: Send {
    /// Re-verify current session and admin authority after lock waits, returning
    /// the authorized mutation handle or `Forbidden`.
    async fn authorize_admin(
        self: Box<Self>,
        actor: &Actor,
        organization: OrganizationId,
    ) -> Result<Box<M>, Error>;
}

/// Acquire organization and identity locks in canonical order after a
/// non-locking pre-check, always including the actor alongside any target
/// identities, then re-verify current admin authority after lock waits.
pub(crate) async fn authorize_admin_mutation<M: ?Sized>(
    tx: Box<dyn PrecheckedAuthority<dyn UsersLockedAdminAuthority<M>>>,
    actor: &Actor,
    organization: OrganizationId,
    targets: &[UserId],
) -> Result<Box<M>, Error> {
    let mut users = Vec::with_capacity(targets.len() + 1);
    users.push(actor.user_id);
    for &target in targets {
        if target != actor.user_id {
            users.push(target);
        }
    }
    tx.lock_organization()
        .await?
        .lock_users(&users)
        .await?
        .authorize_admin(actor, organization)
        .await
}
