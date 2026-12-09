use crate::{
    Actor,
    authority::{PrecheckedAuthority, UsersLockedAdminAuthority, authorize_admin_mutation},
    transaction::TenantTransaction,
};
use async_trait::async_trait;
use domain::{Error, InvitationId, OrganizationId, UserId};
use std::sync::Arc;

#[async_trait]
pub trait MembershipRepository: Send {
    async fn member_is_admin(&mut self, user: UserId) -> Result<bool, Error>;
    /// Returns whether another active (`NOT disabled`) admin remains in this organization.
    async fn has_other_active_admin(&mut self, excluded: UserId) -> Result<bool, Error>;
    async fn set_admin(&mut self, user: UserId, is_admin: bool) -> Result<(), Error>;
    /// Retire existing credentials atomically with an authority change.
    /// The user must be included in the upfront `lock_users` call.
    async fn retire_sessions(&mut self, user: UserId) -> Result<(), Error>;
    async fn remove_member(&mut self, user: UserId) -> Result<(), Error>;
    /// Revoke all still-pending invitations in this organization for the removed user's email.
    async fn revoke_pending_invitations(
        &mut self,
        user: UserId,
    ) -> Result<Vec<InvitationId>, Error>;
}

/// Unchecked membership transaction entry state. Callers must pass a
/// non-locking admin pre-check and acquire organization and identity locks
/// before mutating membership rows.
///
/// ```compile_fail,E0599
/// use application::memberships::MembershipTransaction;
/// async fn mutate_before_locking(tx: &mut dyn MembershipTransaction, user: domain::UserId) {
///     tx.set_admin(user, true).await.unwrap();
/// }
/// ```
#[async_trait]
pub trait MembershipTransaction: Send {
    /// Lock organization, caller and session; bind the verified membership to a self-leave.
    async fn authorize_leave(self: Box<Self>, actor: &Actor) -> Result<OwnMembership, Error>;
    /// Non-locking pre-check before acquiring organization or identity locks.
    /// Rejects non-admins and missing/foreign organizations with `Forbidden`.
    async fn precheck_admin(
        self: Box<Self>,
        actor: &Actor,
        organization: OrganizationId,
    ) -> Result<
        Box<
            dyn PrecheckedAuthority<
                dyn UsersLockedAdminAuthority<dyn AuthorizedMembershipTransaction>,
            >,
        >,
        Error,
    >;
}

/// Authorized membership mutation handle after locks and post-wait admin verification.
/// Cannot issue or revoke arbitrary invitations, or acquire additional identity locks.
///
/// ```compile_fail,E0599
/// use application::memberships::AuthorizedMembershipTransaction;
/// async fn revoke(tx: &mut dyn AuthorizedMembershipTransaction, invitation: domain::InvitationId) {
///     tx.revoke_invitation(invitation).await.unwrap();
/// }
/// ```
///
/// ```compile_fail,E0599
/// use application::memberships::AuthorizedMembershipTransaction;
/// async fn relock(tx: Box<dyn AuthorizedMembershipTransaction>, user: domain::UserId) {
///     tx.lock_users(&[user]).await.unwrap();
/// }
/// ```
pub trait AuthorizedMembershipTransaction: MembershipRepository + TenantTransaction {}
impl<T: MembershipRepository + TenantTransaction> AuthorizedMembershipTransaction for T {}

/// A live member's removal authority is limited to that member. Unlike admin
/// authorization, this handle never exposes the membership repository.
pub struct OwnMembership {
    tx: Box<dyn AuthorizedMembershipTransaction>,
    user: UserId,
}

impl OwnMembership {
    #[must_use]
    pub fn new(tx: Box<dyn AuthorizedMembershipTransaction>, actor: &Actor) -> Self {
        Self {
            tx,
            user: actor.user_id,
        }
    }
}

#[async_trait]
pub trait MembershipUnitOfWork: Send + Sync {
    async fn begin_memberships(
        &self,
        organization: OrganizationId,
    ) -> Result<Box<dyn MembershipTransaction>, Error>;
}

pub struct Memberships {
    uow: Arc<dyn MembershipUnitOfWork>,
}
impl Memberships {
    pub fn new(uow: Arc<dyn MembershipUnitOfWork>) -> Self {
        Self { uow }
    }
    /// Remove a member and revoke their pending invitations in this organization
    /// without removing the last active admin. Unlike a role change, removal does
    /// not retire the user's global sessions.
    ///
    /// # Errors
    /// Rejects insufficient authority, self-removal or last-admin removal.
    pub async fn remove(
        &self,
        actor: &Actor,
        org: OrganizationId,
        user: UserId,
    ) -> Result<(), Error> {
        let prechecked = self
            .uow
            .begin_memberships(org)
            .await?
            .precheck_admin(actor, org)
            .await?;
        let tx = authorize_admin_mutation(prechecked, actor, org, &[user]).await?;
        if actor.user_id == user {
            return Err(Error::Conflict);
        }
        Self::depart(tx, actor, user, "membership.removed").await
    }

    /// Leave only the caller's own membership without retiring their global session.
    ///
    /// # Errors
    /// Rejects stale/non-member callers or removal of the last enabled admin.
    pub async fn leave(&self, actor: &Actor, org: OrganizationId) -> Result<(), Error> {
        let own = self
            .uow
            .begin_memberships(org)
            .await?
            .authorize_leave(actor)
            .await?;
        Self::depart(own.tx, actor, own.user, "membership.left").await
    }

    /// Reject removing the last enabled admin. Returns the member's prior admin
    /// status so callers can distinguish effective role changes.
    async fn ensure_not_last_admin(
        tx: &mut dyn AuthorizedMembershipTransaction,
        user: UserId,
        removing_admin: bool,
    ) -> Result<bool, Error> {
        let old = tx.member_is_admin(user).await?;
        if removing_admin && old && !tx.has_other_active_admin(user).await? {
            return Err(Error::Conflict);
        }
        Ok(old)
    }

    async fn depart(
        mut tx: Box<dyn AuthorizedMembershipTransaction>,
        actor: &Actor,
        user: UserId,
        event: &str,
    ) -> Result<(), Error> {
        Self::ensure_not_last_admin(tx.as_mut(), user, true).await?;
        tx.remove_member(user).await?;
        for invitation in tx.revoke_pending_invitations(user).await? {
            tx.audit(actor, "invitation.revoked", invitation.into_uuid())
                .await?;
        }
        tx.audit(actor, event, user.into_uuid()).await?;
        tx.commit().await
    }
    /// Change a role and retire affected credentials atomically. A no-op still
    /// records an audit event but does not retire sessions.
    ///
    /// # Errors
    /// Rejects insufficient authority or last-admin demotion; propagates transaction errors.
    pub async fn change_role(
        &self,
        actor: &Actor,
        org: OrganizationId,
        user: UserId,
        is_admin: bool,
    ) -> Result<(), Error> {
        let prechecked = self
            .uow
            .begin_memberships(org)
            .await?
            .precheck_admin(actor, org)
            .await?;
        let mut tx = authorize_admin_mutation(prechecked, actor, org, &[user]).await?;
        let old = Self::ensure_not_last_admin(tx.as_mut(), user, !is_admin).await?;
        tx.set_admin(user, is_admin).await?;
        if old != is_admin {
            tx.retire_sessions(user).await?;
        }
        tx.audit(actor, "membership.role_changed", user.into_uuid())
            .await?;
        tx.commit().await
    }
}
