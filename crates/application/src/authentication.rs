use crate::{Actor, CaptchaAction, CaptchaPass, Secrets};
use async_trait::async_trait;
use domain::{Error, SessionId, UserId};
use jiff::Timestamp;
use std::sync::Arc;

/// Account identity resolved from a live session.
pub struct CurrentAccount {
    pub user_id: UserId,
    pub email: String,
}

/// An organization that would lose its last active administrator on account deletion.
#[derive(Debug, PartialEq, Eq)]
pub struct DeletionBlocker {
    pub id: domain::OrganizationId,
    pub name: String,
    pub archived: bool,
    pub only_member: bool,
}

/// Unexpired address change. Only the session that requested it can confirm.
pub struct PendingEmailChange {
    pub email: String,
    pub expires_at: Timestamp,
    pub requested_in_this_session: bool,
}

/// Descriptive hints captured at sign-in. Never used to authenticate or authorize.
#[derive(Clone, Copy)]
pub struct SignInDetails<'a> {
    pub device_label: &'a str,
    pub country_code: Option<&'a str>,
}

impl SignInDetails<'_> {
    pub const UNKNOWN: Self = Self {
        device_label: "Unknown device",
        country_code: None,
    };
}

/// Live session metadata scoped to the authenticated account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionSummary {
    pub id: SessionId,
    pub is_current: bool,
    pub device_label: String,
    pub country_code: Option<String>,
    pub created_at: Timestamp,
    pub last_seen_at: Timestamp,
    pub expires_at: Timestamp,
}

/// Newly issued bearer credentials; never include the token in logs.
pub struct IssuedSession {
    pub token: String,
    pub user_id: UserId,
    pub id: SessionId,
}

impl IssuedSession {
    const fn from_actor(token: String, actor: &Actor) -> Self {
        Self {
            token,
            user_id: actor.user_id,
            id: actor.session_id,
        }
    }
}

/// Typed supplemental rate-limit bucket key preventing accidental namespace collisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RateLimitKey<'a> {
    Login(&'a domain::EmailAddress),
    EmailChange(UserId),
    Invite(&'a domain::EmailAddress),
}

impl<'a> RateLimitKey<'a> {
    #[must_use]
    pub fn as_key(self) -> std::borrow::Cow<'a, str> {
        match self {
            Self::Login(email) => std::borrow::Cow::Borrowed(email.as_str()),
            Self::EmailChange(user) => std::borrow::Cow::Owned(format!("change-email:{user}")),
            Self::Invite(email) => std::borrow::Cow::Owned(format!("invite:{}", email.as_str())),
        }
    }
}

/// Optional local IP-to-country lookup used to enrich sign-in session metadata.
pub trait SessionCountryLookup: Send + Sync {
    fn country_code(&self, source: std::net::IpAddr) -> Option<String>;
}

/// Supplemental fail-closed admission, not a replacement for durable budgets.
#[async_trait]
pub trait SecurityLimiter: Send + Sync {
    async fn admit(&self, key: RateLimitKey<'_>) -> Result<(), Error>;
}

/// Alternative proofs for one mailbox challenge. Never serialize or log these credentials.
pub struct EmailChallenge {
    pub token: String,
    pub code: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LoginAudience {
    New,
    Returning,
}

/// The requesting session identifies the pending change and its destination.
pub enum EmailChangeProof<'a> {
    Token(&'a str),
    Code(domain::LoginCode<'a>),
}

pub enum LoginProof<'a> {
    Token(&'a str),
    Code {
        email: domain::EmailAddress,
        code: domain::LoginCode<'a>,
    },
}

impl<'a> LoginProof<'a> {
    /// Parse the mailbox and preserve the exact six digits, including leading zeroes.
    ///
    /// # Errors
    /// Rejects invalid email addresses or codes other than six ASCII digits.
    pub fn code(email: &str, code: &'a str) -> Result<Self, Error> {
        Ok(Self::Code {
            code: domain::LoginCode::parse(code)?,
            email: domain::EmailAddress::parse(email)?,
        })
    }
}

#[async_trait]
pub trait LoginMailer: Send + Sync {
    async fn send_login(
        &self,
        email: &str,
        challenge: &EmailChallenge,
        audience: LoginAudience,
    ) -> Result<(), Error>;
    async fn send_email_change(&self, email: &str, challenge: &EmailChallenge)
    -> Result<(), Error>;
}
/// Atomic identity operations. The adapter owns database-time validity, budgets,
/// token hashing and conditional consumption; these are not generic user CRUD.
/// Session and credential rules live below this port because they must execute
/// inside the adapter's single transaction; new authentication rules default to
/// the application/domain layer unless they need the same transaction-atomic
/// justification.
#[async_trait]
pub trait IdentityRepository: Send + Sync {
    /// Bound untrusted authentication traffic independently of account existence.
    async fn admit_source(&self, source: &str) -> Result<(), Error>;
    /// Bound authenticated mutating requests per source independently of auth traffic.
    async fn admit_write_source(&self, source: &str) -> Result<(), Error>;
    async fn issue_login(
        &self,
        email: &str,
        secrets: &dyn Secrets,
    ) -> Result<(EmailChallenge, LoginAudience), Error>;
    async fn consume_login(
        &self,
        proof: LoginProof<'_>,
        session: &str,
        details: SignInDetails<'_>,
    ) -> Result<Actor, Error>;
    async fn authenticate(&self, token: &str) -> Result<Actor, Error>;
    async fn current_account(&self, token: &str) -> Result<CurrentAccount, Error>;
    async fn pending_email_change(
        &self,
        actor: &Actor,
    ) -> Result<Option<PendingEmailChange>, Error>;
    /// Validate session freshness and a different target before debiting the caller's Redis budget.
    async fn email_change_requester(&self, session: &str, email: &str) -> Result<UserId, Error>;
    async fn issue_email_change(
        &self,
        session: &str,
        email: &str,
        challenge: &EmailChallenge,
    ) -> Result<(), Error>;
    async fn confirm_email_change(
        &self,
        session: &str,
        proof: EmailChangeProof<'_>,
        correlation: uuid::Uuid,
    ) -> Result<(), Error>;
    async fn deletion_blockers(&self, actor: &Actor) -> Result<Vec<DeletionBlocker>, Error>;
    async fn delete_blocking_organization(
        &self,
        session: &str,
        organization: domain::OrganizationId,
        reviewed_archived: bool,
        correlation: uuid::Uuid,
    ) -> Result<(), Error>;
    async fn delete_account(&self, session: &str, correlation_id: uuid::Uuid) -> Result<(), Error>;
    async fn revoke(&self, token: &str) -> Result<(), Error>;
    async fn list_sessions(
        &self,
        token: &str,
        after: Option<SessionId>,
    ) -> Result<Vec<SessionSummary>, Error>;
    async fn rotate(&self, old: &str, new: &str) -> Result<Actor, Error>;
    /// Revoke one session belonging to the authenticated account, returning
    /// `true` when the caller revoked their own active session.
    async fn revoke_session(&self, token: &str, session: SessionId) -> Result<bool, Error>;
    /// Validate the current bearer and retire the account's sessions atomically with respect to login.
    async fn revoke_all(&self, token: &str) -> Result<(), Error>;
}

pub struct Authentication {
    identities: Arc<dyn IdentityRepository>,
    mail: Arc<dyn LoginMailer>,
    secrets: Arc<dyn Secrets>,
    limiter: Option<Arc<dyn SecurityLimiter>>,
}
impl Authentication {
    pub fn new(
        identities: Arc<dyn IdentityRepository>,
        mail: Arc<dyn LoginMailer>,
        secrets: Arc<dyn Secrets>,
    ) -> Self {
        Self {
            identities,
            mail,
            secrets,
            limiter: None,
        }
    }
    #[must_use]
    pub fn with_limiter(mut self, limiter: Arc<dyn SecurityLimiter>) -> Self {
        self.limiter = Some(limiter);
        self
    }
    /// Admit an authentication request against the source budget.
    ///
    /// # Errors
    /// Returns rate-limit or repository availability errors.
    pub async fn admit_source(&self, source: &str) -> Result<(), Error> {
        self.identities.admit_source(source).await
    }
    /// Admit a non-authentication mutating request against the source write budget.
    ///
    /// # Errors
    /// Returns rate-limit or repository availability errors.
    pub async fn admit_write_source(&self, source: &str) -> Result<(), Error> {
        self.identities.admit_write_source(source).await
    }
    /// Send the appropriate welcome or returning-user email without revealing which was sent.
    ///
    /// The caller must have passed a sign-in CAPTCHA: this emails any address.
    ///
    /// # Errors
    /// Rejects a pass for another action, invalid email or exhausted budgets;
    /// propagates storage and delivery errors.
    pub async fn request(&self, email: &str, captcha: CaptchaPass) -> Result<(), Error> {
        captcha.redeem(CaptchaAction::SignIn)?;
        let email = domain::EmailAddress::parse(email)?;
        if let Some(limiter) = &self.limiter {
            limiter.admit(RateLimitKey::Login(&email)).await?;
        }
        let email = email.as_str();
        let (challenge, audience) = self
            .identities
            .issue_login(email, self.secrets.as_ref())
            .await?;
        self.mail.send_login(email, &challenge, audience).await
    }
    /// Consume a login proof and create a session.
    ///
    /// # Errors
    /// Propagates expired, invalid or replayed proof and repository errors.
    pub async fn confirm(
        &self,
        proof: LoginProof<'_>,
        details: SignInDetails<'_>,
    ) -> Result<IssuedSession, Error> {
        let session = self.secrets.token();
        let actor = self
            .identities
            .consume_login(proof, &session, details)
            .await?;
        Ok(IssuedSession::from_actor(session, &actor))
    }
    /// Resolve a currently valid session.
    ///
    /// # Errors
    /// Rejects invalid, revoked or expired credentials; propagates repository errors.
    pub async fn authenticate(&self, token: &str) -> Result<Actor, Error> {
        self.identities.authenticate(token).await
    }
    /// Resolve the session owner's identity and verified email.
    ///
    /// # Errors
    /// Propagates authentication and repository errors.
    pub async fn current_account(&self, token: &str) -> Result<CurrentAccount, Error> {
        self.identities.current_account(token).await
    }
    /// Get the account's unexpired email change, if any.
    ///
    /// # Errors
    /// Propagates repository errors.
    pub async fn pending_email_change(
        &self,
        actor: &Actor,
    ) -> Result<Option<PendingEmailChange>, Error> {
        self.identities.pending_email_change(actor).await
    }
    /// Send a confirmation link and six-digit code to the proposed sign-in address.
    ///
    /// # Errors
    /// Rejects a pass for another action, invalid addresses, inactive sessions, an
    /// unexpired request or exhausted budgets; mail may fail.
    pub async fn request_email_change(
        &self,
        session: &str,
        email: &str,
        captcha: CaptchaPass,
    ) -> Result<(), Error> {
        captcha.redeem(CaptchaAction::EmailChange)?;
        let email = domain::EmailAddress::parse(email)?;
        if let Some(limiter) = &self.limiter {
            let user = self
                .identities
                .email_change_requester(session, email.as_str())
                .await?;
            limiter.admit(RateLimitKey::EmailChange(user)).await?;
        }
        let challenge = EmailChallenge {
            token: self.secrets.token(),
            code: self.secrets.login_code(),
        };
        self.identities
            .issue_email_change(session, email.as_str(), &challenge)
            .await?;
        self.mail
            .send_email_change(email.as_str(), &challenge)
            .await
    }

    /// Verify the new address without changing any session credentials or lifetimes.
    ///
    /// # Errors
    /// Rejects invalid sessions, invalid or expired proofs, excess attempts and address collisions.
    pub async fn confirm_email_change(
        &self,
        session: &str,
        proof: EmailChangeProof<'_>,
        correlation: uuid::Uuid,
    ) -> Result<(), Error> {
        self.identities
            .confirm_email_change(session, proof, correlation)
            .await
    }

    /// List the caller's last-admin organizations, including archived organizations.
    ///
    /// # Errors
    /// Rejects inactive sessions and propagates repository errors.
    pub async fn deletion_blockers(&self, actor: &Actor) -> Result<Vec<DeletionBlocker>, Error> {
        self.identities.deletion_blockers(actor).await
    }

    /// Delete a blocking organization only when the caller is its only member.
    ///
    /// # Errors
    /// Rejects stale sessions, lost authority, additional members and archive state changes.
    pub async fn delete_blocking_organization(
        &self,
        session: &str,
        organization: domain::OrganizationId,
        reviewed_archived: bool,
        correlation: uuid::Uuid,
    ) -> Result<(), Error> {
        self.identities
            .delete_blocking_organization(session, organization, reviewed_archived, correlation)
            .await
    }

    /// Erase the account's identity and access without orphaning an organization.
    ///
    /// # Errors
    /// Rejects inactive sessions and deletion by a sole active administrator.
    pub async fn delete_account(
        &self,
        session: &str,
        correlation_id: uuid::Uuid,
    ) -> Result<(), Error> {
        self.identities
            .delete_account(session, correlation_id)
            .await
    }
    /// List at most 50 live sessions in ascending ID order after an exclusive cursor.
    /// Continue with the last returned ID until an empty page; concurrent creation
    /// or revocation is not a snapshot. Every page remains account-scoped.
    ///
    /// # Errors
    /// Propagates authentication and repository errors.
    pub async fn sessions(
        &self,
        token: &str,
        after: Option<SessionId>,
    ) -> Result<Vec<SessionSummary>, Error> {
        self.identities.list_sessions(token, after).await
    }
    /// Revoke one session belonging to the authenticated account.
    /// Returns `true` when the caller revoked their own current session.
    ///
    /// # Errors
    /// Propagates authentication, ownership and repository errors.
    pub async fn revoke_session(&self, token: &str, session: SessionId) -> Result<bool, Error> {
        self.identities.revoke_session(token, session).await
    }
    /// Revoke all sessions belonging to the authenticated account.
    ///
    /// # Errors
    /// Propagates authentication and repository errors.
    pub async fn revoke_all(&self, token: &str) -> Result<(), Error> {
        self.identities.revoke_all(token).await
    }
    /// Rotate credentials while retaining revocation-only lineage.
    ///
    /// # Errors
    /// Propagates authentication and repository errors.
    pub async fn rotate(&self, token: &str) -> Result<IssuedSession, Error> {
        let new = self.secrets.token();
        let actor = self.identities.rotate(token, &new).await?;
        Ok(IssuedSession::from_actor(new, &actor))
    }
    /// Revoke a session through its current token or revocation lineage.
    ///
    /// # Errors
    /// Propagates repository errors.
    pub async fn logout(&self, token: &str) -> Result<(), Error> {
        self.identities.revoke(token).await
    }
}
