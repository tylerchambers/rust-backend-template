//! Browser authorization attempts. An attempt is spent before contacting its provider;
//! neither the protocol adapter nor an authorization URL confers local authority.
use crate::{
    Actor, Secrets,
    authentication::SignInDetails,
    federation::{FederationMailbox, FederationOutcome, FederationRepository, Finalize},
};
use async_trait::async_trait;
use domain::{Error, OrganizationId, SessionId, UserId};
use std::sync::Arc;
use uuid::Uuid;

#[derive(Clone)]
pub struct Connection {
    pub id: String,
    pub label: String,
    pub namespace: String,
    pub organization: Option<OrganizationId>,
}

pub struct VerifiedSubject {
    pub namespace: String,
    pub subject: String,
    pub label: Option<String>,
}

#[async_trait]
pub trait Providers: Send + Sync {
    fn connections(&self) -> Vec<Connection>;
    async fn begin(
        &self,
        connection: &str,
        state: &str,
        nonce: &str,
        verifier: &str,
    ) -> Result<String, Error>;
    async fn exchange(
        &self,
        connection: &str,
        code: &str,
        nonce: &str,
        verifier: &str,
    ) -> Result<VerifiedSubject, Error>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    SignIn,
    Link,
    Enroll,
    Unlock,
    Test,
}
impl Purpose {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::SignIn => "sign_in",
            Self::Link => "link",
            Self::Enroll => "enroll",
            Self::Unlock => "unlock",
            Self::Test => "test",
        }
    }
}
impl std::str::FromStr for Purpose {
    type Err = Error;
    fn from_str(value: &str) -> Result<Self, Error> {
        match value {
            "sign_in" => Ok(Self::SignIn),
            "link" => Ok(Self::Link),
            "enroll" => Ok(Self::Enroll),
            "unlock" => Ok(Self::Unlock),
            "test" => Ok(Self::Test),
            _ => Err(Error::Invalid),
        }
    }
}

pub struct Attempt<'a> {
    pub connection: &'a Connection,
    pub purpose: Purpose,
    pub actor: Option<&'a Actor>,
    pub state: &'a str,
    pub browser: &'a str,
}
pub struct ExchangeSecrets {
    pub nonce: String,
    pub verifier: String,
}
pub struct ClaimedAttempt {
    pub purpose: Purpose,
    pub organization: Option<OrganizationId>,
    pub actor: Option<(UserId, SessionId)>,
    pub secrets: ExchangeSecrets,
    pub expires_at: jiff::Timestamp,
}
#[async_trait]
pub trait AttemptStore: Send + Sync {
    async fn save(&self, attempt: Attempt<'_>) -> Result<ExchangeSecrets, Error>;
    async fn claim(
        &self,
        connection: &str,
        state: &str,
        browser: &str,
    ) -> Result<ClaimedAttempt, Error>;
}

pub struct FederationFlow {
    pub providers: Arc<dyn Providers>,
    pub repository: Arc<dyn FederationRepository>,
    pub mailbox: FederationMailbox,
    pub attempts: Arc<dyn AttemptStore>,
    pub secrets: Arc<dyn Secrets>,
}
pub struct Callback<'a> {
    pub connection: &'a str,
    pub state: &'a str,
    pub browser: &'a str,
    pub code: Option<&'a str>,
    pub actor: Option<&'a Actor>,
    pub correlation: Uuid,
    pub details: SignInDetails<'a>,
}
pub struct Completion {
    pub outcome: FederationOutcome,
    pub session_token: String,
    pub organization: Option<OrganizationId>,
    pub purpose: Purpose,
}
impl FederationFlow {
    fn connection(&self, id: &str) -> Result<Connection, Error> {
        self.providers
            .connections()
            .into_iter()
            .find(|c| c.id == id)
            .ok_or(Error::NotFound)
    }
    /// Start only a registered connection in its own audience. Authenticated operations
    /// retain the initiating session identity even if its bearer cookie is rotated.
    ///
    /// # Errors
    /// Rejects an unknown connection, a mismatched audience or actor, or failure to persist or start the attempt.
    pub async fn start(
        &self,
        id: &str,
        organization: Option<OrganizationId>,
        purpose: Purpose,
        actor: Option<&Actor>,
        browser: &str,
    ) -> Result<String, Error> {
        let connection = self.connection(id)?;
        if connection.organization != organization
            || (purpose == Purpose::Link && organization.is_some())
            || (matches!(purpose, Purpose::Enroll | Purpose::Unlock | Purpose::Test)
                && organization.is_none())
        {
            return Err(Error::NotFound);
        }
        if purpose != Purpose::SignIn && actor.is_none() {
            return Err(Error::Unauthenticated);
        }
        if purpose == Purpose::SignIn && actor.is_some() {
            return Err(Error::Conflict);
        }
        let state = self.secrets.token();
        let secrets = self
            .attempts
            .save(Attempt {
                connection: &connection,
                purpose,
                actor,
                state: &state,
                browser,
            })
            .await?;
        self.providers
            .begin(id, &state, &secrets.nonce, &secrets.verifier)
            .await
    }
    /// Claim once, exchange outside all database transactions, then finalize under live locks.
    ///
    /// # Errors
    /// Rejects a spent, expired or unbound attempt, provider failure, or a local authority conflict.
    pub async fn finish(&self, input: Callback<'_>) -> Result<Completion, Error> {
        let connection = self.connection(input.connection)?;
        let attempt = self
            .attempts
            .claim(&connection.id, input.state, input.browser)
            .await?;
        if attempt.organization != connection.organization
            || attempt.actor != input.actor.map(|a| (a.user_id, a.session_id))
        {
            return Err(Error::Forbidden);
        }
        let code = input
            .code
            .filter(|c| !c.is_empty())
            .ok_or(Error::Unauthenticated)?;
        let identity = self
            .providers
            .exchange(
                &connection.id,
                code,
                &attempt.secrets.nonce,
                &attempt.secrets.verifier,
            )
            .await?;
        if identity.namespace != connection.namespace || identity.subject.is_empty() {
            return Err(Error::Unauthenticated);
        }
        let token = self.secrets.token();
        let outcome = self
            .repository
            .finalize(Finalize {
                purpose: attempt.purpose,
                connection: &connection,
                identity: &identity,
                browser: input.browser,
                actor: input.actor,
                correlation: input.correlation,
                session_token: &token,
                details: input.details,
                expires_at: attempt.expires_at,
            })
            .await?;
        Ok(Completion {
            outcome,
            session_token: token,
            organization: connection.organization,
            purpose: attempt.purpose,
        })
    }
}
