use crate::{
    Actor,
    authentication::SecurityLimiter,
    authority::{PrecheckedAuthority, UsersLockedAdminAuthority, authorize_admin_mutation},
    transaction::TenantTransaction,
};
use async_trait::async_trait;
use domain::{EmailAddress, Error, InvitationId, OrganizationId};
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

/// Issuance authority bound to the locked, normalized recipient. Publication
/// enforces the recipient budget and enqueues delivery in the same transaction.
#[async_trait]
pub trait AuthorizedInvitationIssue: Send {
    async fn publish(
        self: Box<Self>,
        id: InvitationId,
        inviter: domain::UserId,
        is_admin: bool,
        expires_at: jiff::Timestamp,
        correlation_id: Uuid,
    ) -> Result<Box<dyn TenantTransaction>, Error>;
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
    ) -> Result<(Box<dyn TenantTransaction>, AcceptedInvitation), Error>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptedInvitation {
    pub invited_by: domain::UserId,
    pub invitee_email: String,
    pub is_admin: bool,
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
    /// Precheck the admin, lock organization -> recipient mailbox -> actor, then
    /// recheck authority and admit the organization budget before recipient limits.
    async fn authorize_issuance<'a>(
        self: Box<Self>,
        actor: &Actor,
        recipient: &'a EmailAddress,
    ) -> Result<Box<dyn AuthorizedInvitationIssue + 'a>, Error>;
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

/// Revocation authority after locks and post-wait admin verification. This
/// handle cannot issue a grant: it does not hold the recipient mailbox lock.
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
#[async_trait]
pub trait AuthorizedInvitationTransaction: TenantTransaction {
    async fn revoke_invitation(&mut self, id: InvitationId) -> Result<(), Error>;
}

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
        let email = EmailAddress::parse(email)?;
        let issuer = self
            .uow
            .begin_invitations(org)
            .await?
            .authorize_issuance(actor, &email)
            .await?;
        if let Some(limiter) = &self.limiter {
            limiter.admit(&format!("invite:{}", email.as_str())).await?;
        }
        let id = self.ids.invitation();
        let mut tx = issuer
            .publish(
                id,
                actor.user_id,
                is_admin,
                self.clock.now() + jiff::SignedDuration::from_hours(24),
                actor.correlation_id,
            )
            .await?;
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
        let (mut tx, accepted) = self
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
        let notification = domain::Notification::new(
            self.ids.notification(),
            org,
            domain::NotificationAudience::User(accepted.invited_by),
            actor.user_id,
            id.into_uuid(),
            domain::NotificationPayload::InvitationAccepted {
                invitee_email: accepted.invitee_email,
                is_admin: accepted.is_admin,
            },
            self.clock.now(),
        );
        tx.notify(&notification).await?;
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
