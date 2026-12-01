use crate::{
    Actor,
    authentication::SecurityLimiter,
    authority::{PrecheckedAuthority, UsersLockedAdminAuthority, authorize_admin_mutation},
    transaction::TenantTransaction,
};
use async_trait::async_trait;
use domain::{Error, InvitationId, OrganizationId};
use std::sync::Arc;
use uuid::Uuid;

#[async_trait]
pub trait InvitationMailer: Send + Sync {
    async fn send_invitation(
        &self,
        email: &str,
        organization: OrganizationId,
        invitation: InvitationId,
        token: &str,
    ) -> Result<(), Error>;
}

/// Transaction-scoped admin invitation persistence after authority verification.
#[async_trait]
pub trait InvitationRepository: Send {
    /// Enforce durable organization and recipient invitation budgets before publishing.
    async fn admit_invitation(&mut self, email: &str) -> Result<(), Error>;
    async fn insert_invitation(
        &mut self,
        id: InvitationId,
        email: &str,
        is_admin: bool,
        expires_at: jiff::Timestamp,
    ) -> Result<(), Error>;
    async fn enqueue_invitation(
        &mut self,
        id: InvitationId,
        correlation_id: Uuid,
    ) -> Result<(), Error>;
    async fn revoke_invitation(&mut self, id: InvitationId) -> Result<(), Error>;
}

/// Locked invitation acceptance handle after non-locking pre-check,
/// organization serialization, and actor identity locking.
#[async_trait]
pub trait UsersLockedInvitationAcceptance: Send {
    /// Validate the live actor and matching mailbox, then conditionally consume
    /// an active invitation and insert membership only when absent. Acceptance
    /// must preserve an existing member's role and share this transaction's audit.
    async fn accept_invitation(
        self: Box<Self>,
        actor: &Actor,
        id: InvitationId,
        token: &str,
    ) -> Result<Box<dyn TenantTransaction>, Error>;
}

/// Unchecked invitation transaction entry state. Callers must pass either an
/// admin pre-check or a pending-invitation pre-check before acquiring locks.
///
/// ```compile_fail,E0599
/// use application::invitations::InvitationTransaction;
/// async fn revoke_before_locking(tx: &mut dyn InvitationTransaction, id: domain::InvitationId) {
///     tx.revoke_invitation(id).await.unwrap();
/// }
/// ```
#[async_trait]
pub trait InvitationTransaction: Send {
    /// Non-locking admin pre-check before acquiring organization or identity locks.
    async fn precheck_admin(
        self: Box<Self>,
        actor: &Actor,
        organization: OrganizationId,
    ) -> Result<
        Box<
            dyn PrecheckedAuthority<
                dyn UsersLockedAdminAuthority<dyn AuthorizedInvitationTransaction>,
            >,
        >,
        Error,
    >;
    /// Non-locking invitation pre-check before acquiring organization or identity locks.
    async fn precheck_invitation(
        self: Box<Self>,
        actor: &Actor,
        id: InvitationId,
        token: &str,
    ) -> Result<Box<dyn PrecheckedAuthority<dyn UsersLockedInvitationAcceptance>>, Error>;
}

/// Authorized invitation mutation handle after locks and post-wait admin verification.
/// Cannot perform arbitrary member-role changes, accept invitations, or relock identities.
///
/// ```compile_fail,E0599
/// use application::invitations::AuthorizedInvitationTransaction;
/// async fn change(tx: &mut dyn AuthorizedInvitationTransaction, user: domain::UserId) {
///     tx.set_admin(user, true).await.unwrap();
/// }
/// ```
///
/// ```compile_fail,E0599
/// use application::invitations::AuthorizedInvitationTransaction;
/// async fn accept(
///     tx: Box<dyn AuthorizedInvitationTransaction>,
///     actor: &application::Actor,
///     id: domain::InvitationId,
/// ) {
///     tx.accept_invitation(actor, id, "tok").await.unwrap();
/// }
/// ```
pub trait AuthorizedInvitationTransaction: InvitationRepository + TenantTransaction {}
impl<T: InvitationRepository + TenantTransaction> AuthorizedInvitationTransaction for T {}

/// A pending offer addressed to the current account, independent of membership.
#[derive(Debug, PartialEq, Eq)]
pub struct ReceivedInvitation {
    pub id: InvitationId,
    pub organization_id: OrganizationId,
    pub organization_name: String,
    pub is_admin: bool,
    pub expires_at: jiff::Timestamp,
}

#[async_trait]
pub trait InvitationUnitOfWork: Send + Sync {
    async fn begin_invitations(
        &self,
        organization: OrganizationId,
    ) -> Result<Box<dyn InvitationTransaction>, Error>;
    /// Read only the live caller's pending offers, under locked identity and session authority.
    async fn received_invitations(
        &self,
        actor: &Actor,
        after: Option<InvitationId>,
    ) -> Result<Vec<ReceivedInvitation>, Error>;
    /// Discover a matching offer without locks, serialize tenant writers, then
    /// revalidate the locked account, session and offer before the transition.
    /// Return its tenant transaction for atomic audit and commit.
    async fn decline_invitation(
        &self,
        actor: &Actor,
        id: InvitationId,
    ) -> Result<Box<dyn TenantTransaction>, Error>;
}

pub struct Invitations {
    uow: Arc<dyn InvitationUnitOfWork>,
    ids: Arc<dyn crate::IdGenerator>,
    clock: Arc<dyn crate::Clock>,
    limiter: Option<Arc<dyn SecurityLimiter>>,
}
impl Invitations {
    pub fn new(
        uow: Arc<dyn InvitationUnitOfWork>,
        ids: Arc<dyn crate::IdGenerator>,
        clock: Arc<dyn crate::Clock>,
    ) -> Self {
        Self {
            uow,
            ids,
            clock,
            limiter: None,
        }
    }
    #[must_use]
    pub fn with_limiter(mut self, limiter: Arc<dyn SecurityLimiter>) -> Self {
        self.limiter = Some(limiter);
        self
    }
    /// Publish an invitation and its delivery job atomically.
    ///
    /// # Errors
    /// Rejects invalid email, insufficient authority or exhausted budgets; propagates transaction errors.
    pub async fn invite(
        &self,
        actor: &Actor,
        org: OrganizationId,
        email: &str,
        is_admin: bool,
    ) -> Result<InvitationId, Error> {
        let email = domain::EmailAddress::parse(email)?;
        let email = email.as_str();
        let prechecked = self
            .uow
            .begin_invitations(org)
            .await?
            .precheck_admin(actor, org)
            .await?;
        let mut tx = authorize_admin_mutation(prechecked, actor, org, &[]).await?;
        if let Some(limiter) = &self.limiter {
            limiter.admit(&format!("invite:{email}")).await?;
        }
        tx.admit_invitation(email).await?;
        let id = self.ids.invitation();
        tx.insert_invitation(
            id,
            email,
            is_admin,
            self.clock.now() + jiff::SignedDuration::from_hours(24),
        )
        .await?;
        tx.enqueue_invitation(id, actor.correlation_id).await?;
        tx.audit(actor, "invitation.created", id.into_uuid())
            .await?;
        tx.commit().await?;
        Ok(id)
    }
    /// Consume an invitation with its audit record atomically. Prior membership
    /// is not required; an existing membership keeps its current role.
    ///
    /// # Errors
    /// Rejects invalid, expired or mismatched invitations; propagates session and transaction errors.
    pub async fn accept(
        &self,
        actor: &Actor,
        org: OrganizationId,
        id: InvitationId,
        token: &str,
    ) -> Result<(), Error> {
        let mut tx = self
            .uow
            .begin_invitations(org)
            .await?
            .precheck_invitation(actor, id, token)
            .await?
            .lock_organization()
            .await?
            .lock_users(&[actor.user_id])
            .await?
            .accept_invitation(actor, id, token)
            .await?;
        tx.audit(actor, "invitation.accepted", id.into_uuid())
            .await?;
        tx.commit().await
    }
    /// List a page of pending offers addressed to the live caller.
    ///
    /// # Errors
    /// Rejects invalid sessions and propagates storage failures.
    pub async fn received_invitations(
        &self,
        actor: &Actor,
        after: Option<InvitationId>,
    ) -> Result<Vec<ReceivedInvitation>, Error> {
        self.uow.received_invitations(actor, after).await
    }

    /// Decline without consuming a delivery token or changing any membership.
    ///
    /// # Errors
    /// Rejects invalid sessions; a missing, inactive or mismatched offer is not found.
    pub async fn decline_invitation(&self, actor: &Actor, id: InvitationId) -> Result<(), Error> {
        let mut tx = self.uow.decline_invitation(actor, id).await?;
        tx.audit(actor, "invitation.declined", id.into_uuid())
            .await?;
        tx.commit().await
    }

    /// Revoke a pending invitation under the organization lock.
    ///
    /// # Errors
    /// Rejects insufficient authority; propagates lookup and transaction errors.
    pub async fn revoke_invitation(
        &self,
        actor: &Actor,
        org: OrganizationId,
        id: InvitationId,
    ) -> Result<(), Error> {
        let prechecked = self
            .uow
            .begin_invitations(org)
            .await?
            .precheck_admin(actor, org)
            .await?;
        let mut tx = authorize_admin_mutation(prechecked, actor, org, &[]).await?;
        tx.revoke_invitation(id).await?;
        tx.audit(actor, "invitation.revoked", id.into_uuid())
            .await?;
        tx.commit().await
    }
}
