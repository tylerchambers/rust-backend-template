use crate::{
    Actor,
    authentication::{LoginAudience, LoginChallenge, RateLimitKey, SecurityLimiter},
    authority::{PrecheckedAuthority, UsersLockedAdminAuthority, authorize_admin_mutation},
    transaction::{NotifyingTenantTransaction, TenantTransaction},
};
use async_trait::async_trait;
use domain::{EmailAddress, Error, InvitationId, OrganizationId};
use std::sync::Arc;
use uuid::Uuid;

/// Transient SMTP payload; never persisted, logged, or returned to the inviter.
pub struct InvitationDelivery {
    pub email: String,
    pub organization_name: String,
    pub inviter_name: String,
    pub audience: LoginAudience,
    pub challenge: LoginChallenge,
}

#[async_trait]
pub trait InvitationMailer: Send + Sync {
    async fn send_invitation(&self, delivery: &InvitationDelivery) -> Result<(), Error>;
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
    /// Commit only the durable organization budget debit when an external check
    /// rejects after issuance authorization, before any invitation is written.
    async fn abort_preserving_budget(self: Box<Self>) -> Result<(), Error>;
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptedInvitation {
    pub organization: OrganizationId,
    pub invited_by: domain::UserId,
    pub invitee_email: String,
    pub is_admin: bool,
}

/// Unchecked invitation administration transaction.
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
///     tx.accept_invitation(actor, id).await.unwrap();
/// }
/// ```
#[async_trait]
pub trait AuthorizedInvitationTransaction: TenantTransaction {
    async fn revoke_invitation(&mut self, id: InvitationId) -> Result<(), Error>;
}

/// A pending offer addressed to the current account, independent of membership.
#[derive(Debug, PartialEq, Eq)]
pub struct ReceivedInvitation {
    /// This session must prove work identity before opening the organization.
    pub work_sso_required: bool,
    pub id: InvitationId,
    pub organization_id: OrganizationId,
    pub organization_name: String,
    pub inviter_name: String,
    pub is_admin: bool,
    pub expires_at: jiff::Timestamp,
}

#[async_trait]
pub trait InvitationUnitOfWork: Send + Sync {
    async fn begin_invitations(
        &self,
        organization: OrganizationId,
    ) -> Result<Box<dyn InvitationTransaction>, Error>;
    /// Return only addressed offers in scope. A locked workspace can disclose
    /// its name and a work-sign-in prompt, not the inviter or admin role.
    async fn received_invitations(
        &self,
        actor: &Actor,
        after: Option<InvitationId>,
    ) -> Result<Vec<ReceivedInvitation>, Error>;
    /// Require a live, mailbox-addressed offer and the same session-bound work
    /// authority as opening the tenant, without requiring membership *before*
    /// acceptance. Creating a proof does not consume the invitation.
    async fn accept_invitation(
        &self,
        actor: &Actor,
        id: InvitationId,
    ) -> Result<(Box<dyn NotifyingTenantTransaction>, AcceptedInvitation), Error>;
    /// Discover a matching offer without locks, serialize tenant writers, then
    /// revalidate the locked account, session, work policy and offer before the transition.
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
        if let Some(limiter) = &self.limiter
            && let Err(error) = limiter.admit(RateLimitKey::Invite(&email)).await
        {
            issuer.abort_preserving_budget().await?;
            return Err(error);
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
    pub async fn accept(&self, actor: &Actor, id: InvitationId) -> Result<(), Error> {
        let (mut tx, accepted) = self.uow.accept_invitation(actor, id).await?;
        let notification = domain::Notification::new(
            self.ids.notification(),
            accepted.organization,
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

    /// Decline without changing any membership.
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
