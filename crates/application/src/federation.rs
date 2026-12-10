//! Account linking and work authentication. The caller supplies a verified subject,
//! never a provider-reported mailbox. The repository finalizes each decision atomically.
use crate::authentication::{LoginAudience, LoginChallenge, LoginMailer, SignInDetails};
use crate::federation_flow::{Connection, Purpose, VerifiedSubject};
use crate::{Actor, Secrets};
use async_trait::async_trait;
use domain::{EmailAddress, Error, OrganizationId, UserId};
use std::sync::Arc;
use uuid::Uuid;

pub struct Finalize<'a> {
    pub purpose: Purpose,
    pub connection: &'a Connection,
    pub identity: &'a VerifiedSubject,
    pub browser: &'a str,
    pub actor: Option<&'a Actor>,
    pub correlation: Uuid,
    pub session_token: &'a str,
    pub details: SignInDetails<'a>,
    pub expires_at: jiff::Timestamp,
}

/// Issuance is an anonymous sign-in operation. An authenticated callback may
/// link or attach proof, but cannot replace its initiating account or session.
impl Finalize<'_> {
    /// # Errors
    /// Rejects untrusted identity namespaces, invalid subjects and malformed finalization material.
    fn validate_identity(&self) -> Result<(), Error> {
        if self.identity.namespace != self.connection.namespace
            || self.identity.subject.is_empty()
            || self.identity.subject.len() > 512
            || self.identity.label.as_ref().is_some_and(|v| v.len() > 512)
            || self.browser.is_empty()
            || self.session_token.len() != 64
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}

/// Returning work subjects always issue organization-scoped sessions. Neither a
/// public link nor an organization can be omitted from an issuance decision.
#[derive(Clone, Copy)]
pub enum SessionOrigin {
    Public(Uuid),
    Work {
        organization: OrganizationId,
        binding: Uuid,
    },
}

pub enum WorkAction {
    Enroll,
    Test,
    Unlock(Uuid),
}
pub enum CallbackDecision<'a> {
    Pending,
    Issue(UserId, SessionOrigin),
    Link(&'a Actor),
    Work(&'a Actor, OrganizationId, WorkAction),
}

impl<'a> Finalize<'a> {
    /// Decide what this verified subject may prove. The repository resolves the
    /// existing link in its immutable audience, then rechecks all live authority,
    /// mailbox evidence and deadlines before committing the decision.
    ///
    /// # Errors
    /// Rejects audience/purpose mismatches and a proof belonging to another user.
    pub fn decide(&self, known: Option<(Uuid, UserId)>) -> Result<CallbackDecision<'a>, Error> {
        self.validate_identity()?;
        match (self.purpose, self.actor, self.connection.organization) {
            (Purpose::SignIn, None, organization) => {
                Ok(known.map_or(CallbackDecision::Pending, |(id, user)| {
                    let origin = organization.map_or(SessionOrigin::Public(id), |organization| {
                        SessionOrigin::Work {
                            organization,
                            binding: id,
                        }
                    });
                    CallbackDecision::Issue(user, origin)
                }))
            }
            (Purpose::Link, Some(actor), None) => Ok(CallbackDecision::Link(actor)),
            (purpose, Some(actor), Some(org)) => {
                let action = match purpose {
                    Purpose::Test => WorkAction::Test,
                    Purpose::Enroll => WorkAction::Enroll,
                    Purpose::Unlock => WorkAction::Unlock(
                        known
                            .filter(|(_, user)| *user == actor.user_id)
                            .ok_or(Error::Forbidden)?
                            .0,
                    ),
                    _ => return Err(Error::Forbidden),
                };
                Ok(CallbackDecision::Work(actor, org, action))
            }
            _ => Err(Error::Forbidden),
        }
    }
    #[must_use]
    pub fn mailbox_intent(&self) -> Option<MailboxIntent<'a>> {
        match self.purpose {
            Purpose::Link => Some(MailboxIntent::Link(&self.connection.id)),
            Purpose::Enroll => Some(MailboxIntent::Enroll(&self.connection.id)),
            Purpose::Test => Some(MailboxIntent::Test(&self.connection.id)),
            Purpose::Unlock | Purpose::SignIn => None,
        }
    }
}

pub enum FederationOutcome {
    Issued(Actor),
    Pending(Uuid),
    Linked,
    Unlocked,
}
pub struct LinkedMethod {
    pub id: Uuid,
    pub connection_id: String,
    pub label: Option<String>,
}
pub struct PendingIdentity {
    pub connection_id: String,
    pub label: Option<String>,
}
#[derive(Clone, Copy)]
pub enum MailboxIntent<'a> {
    Pending(Uuid),
    Link(&'a str),
    Disconnect(Uuid),
    Enroll(&'a str),
    Test(&'a str),
}
impl MailboxIntent<'_> {
    #[must_use]
    pub fn key(self) -> (&'static str, String) {
        match self {
            Self::Pending(id) => ("pending", id.to_string()),
            Self::Link(id) => ("link", id.into()),
            Self::Disconnect(id) => ("disconnect", id.to_string()),
            Self::Enroll(id) => ("enroll", id.into()),
            Self::Test(id) => ("test", id.into()),
        }
    }
}
#[async_trait]
pub trait FederationRepository: Send + Sync {
    async fn register_connection(&self, connection: &Connection) -> Result<(), Error>;
    async fn finalize(&self, command: Finalize<'_>) -> Result<FederationOutcome, Error>;
    async fn methods(&self, actor: &Actor) -> Result<Vec<LinkedMethod>, Error>;
    async fn pending(&self, id: Uuid, browser: &str) -> Result<PendingIdentity, Error>;
    async fn confirm_pending(&self, id: Uuid, browser: &str, actor: &Actor) -> Result<(), Error>;
    async fn disconnect(&self, actor: &Actor, link: Uuid) -> Result<(), Error>;
    async fn required_connection(&self, org: OrganizationId) -> Result<Option<String>, Error>;
    async fn set_policy(
        &self,
        actor: &Actor,
        org: OrganizationId,
        connection: Option<&str>,
    ) -> Result<(), Error>;
    async fn reset_binding(
        &self,
        actor: &Actor,
        org: OrganizationId,
        member: UserId,
        connection: &str,
    ) -> Result<(), Error>;
    async fn recover_policy(
        &self,
        operator_token: &str,
        org: OrganizationId,
        reason: &str,
        correlation: Uuid,
    ) -> Result<(), Error>;
    async fn issue_mailbox(
        &self,
        actor: Option<&Actor>,
        intent: MailboxIntent<'_>,
        email: &EmailAddress,
        browser: &str,
        secrets: &dyn Secrets,
    ) -> Result<(LoginChallenge, LoginAudience), Error>;
}

/// Reuse the ordinary mailbox ceremony. Its two forms (code and magic link)
/// identify the exact same challenge; only that challenge can prove the intent.
pub struct FederationMailbox {
    repo: Arc<dyn FederationRepository>,
    mail: Arc<dyn LoginMailer>,
    secrets: Arc<dyn Secrets>,
}
impl FederationMailbox {
    pub fn new(
        repo: Arc<dyn FederationRepository>,
        mail: Arc<dyn LoginMailer>,
        secrets: Arc<dyn Secrets>,
    ) -> Self {
        Self {
            repo,
            mail,
            secrets,
        }
    }
    /// # Errors
    /// Rejects invalid or unauthorized intents and propagates rate limit and delivery errors.
    pub async fn request(
        &self,
        actor: Option<&Actor>,
        intent: MailboxIntent<'_>,
        email: &str,
        browser: &str,
    ) -> Result<(), Error> {
        let email = EmailAddress::parse(email)?;
        if browser.is_empty() || (actor.is_none() && !matches!(intent, MailboxIntent::Pending(_))) {
            return Err(Error::Forbidden);
        }
        let (challenge, audience) = self
            .repo
            .issue_mailbox(actor, intent, &email, browser, self.secrets.as_ref())
            .await?;
        self.mail
            .send_login(email.as_str(), &challenge, audience)
            .await
    }
}
