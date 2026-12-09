use crate::{Secrets, platform::PlatformOperator};
use async_trait::async_trait;
use domain::{EmailAddress, Error};
use std::sync::Arc;
use uuid::Uuid;

/// A single reserved slot. Submit a committed proof, or drop it to release capacity.
pub type ReservedOperatorDelivery<'a> = Box<dyn FnOnce(EmailAddress, String) + Send + 'a>;

pub trait OperatorCodeDelivery: Send + Sync {
    /// Reserve without waiting for SMTP or looking up the recipient.
    ///
    /// # Errors
    /// Returns `Unavailable` when delivery cannot accept another request.
    fn try_reserve(&self) -> Result<ReservedOperatorDelivery<'_>, Error>;
}

/// Operations against the operator directory. Privileged reads and writes must
/// validate the bearer inside their transaction, never trust an HTTP actor ID.
#[async_trait]
pub trait OperatorRepository: Send + Sync {
    async fn issue_code(&self, email: &str, secrets: &dyn Secrets)
    -> Result<Option<String>, Error>;
    async fn consume_code(&self, email: &str, code: &str, session: &str) -> Result<(), Error>;
    async fn current_operator(&self, token: &str) -> Result<PlatformOperator, Error>;
    async fn logout_operator(&self, token: &str) -> Result<(), Error>;
    async fn provision_operator(
        &self,
        token: &str,
        email: &str,
        correlation: Uuid,
        reason: &str,
    ) -> Result<(), Error>;
    async fn revoke_operator(
        &self,
        token: &str,
        target: Uuid,
        correlation: Uuid,
        reason: &str,
    ) -> Result<(), Error>;
}

pub struct OperatorAuthentication {
    repository: Arc<dyn OperatorRepository>,
    delivery: Arc<dyn OperatorCodeDelivery>,
    secrets: Arc<dyn Secrets>,
}

impl OperatorAuthentication {
    pub fn new(
        repository: Arc<dyn OperatorRepository>,
        delivery: Arc<dyn OperatorCodeDelivery>,
        secrets: Arc<dyn Secrets>,
    ) -> Self {
        Self {
            repository,
            delivery,
            secrets,
        }
    }

    /// Accept without waiting for SMTP. Reserve before issuance so overload never
    /// replaces a usable proof and never reveals whether the mailbox is provisioned.
    ///
    /// # Errors
    /// Rejects malformed addresses, exhausted budgets and unavailable dependencies.
    pub async fn request(&self, email: &str) -> Result<(), Error> {
        let email = EmailAddress::parse(email)?;
        let submit = self.delivery.try_reserve()?;
        if let Some(code) = self
            .repository
            .issue_code(email.as_str(), self.secrets.as_ref())
            .await?
        {
            submit(email, code);
        }
        Ok(())
    }

    /// Create a separate operator session after one-time mailbox verification.
    ///
    /// # Errors
    /// Rejects malformed, expired or consumed proofs and exhausted attempt budgets.
    pub async fn confirm(&self, email: &str, code: &str) -> Result<String, Error> {
        let email = EmailAddress::parse(email)?;
        if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::Invalid);
        }
        let token = self.secrets.token();
        self.repository
            .consume_code(email.as_str(), code, &token)
            .await?;
        Ok(token)
    }

    /// # Errors
    /// Rejects inactive sessions or operators and propagates storage errors.
    pub async fn me(&self, token: &str) -> Result<PlatformOperator, Error> {
        self.repository.current_operator(token).await
    }

    /// # Errors
    /// Rejects inactive sessions or operators and propagates storage errors.
    pub async fn logout(&self, token: &str) -> Result<(), Error> {
        self.repository.logout_operator(token).await
    }

    /// # Errors
    /// Rejects invalid input, inactive callers and already active recipients.
    pub async fn provision(
        &self,
        token: &str,
        email: &str,
        correlation: Uuid,
        reason: &str,
    ) -> Result<(), Error> {
        let email = EmailAddress::parse(email)?;
        self.repository
            .provision_operator(
                token,
                email.as_str(),
                correlation,
                crate::platform::audit_reason(reason)?,
            )
            .await
    }

    /// # Errors
    /// Rejects inactive callers, missing targets and revocation of the final operator.
    pub async fn revoke(
        &self,
        token: &str,
        target: Uuid,
        correlation: Uuid,
        reason: &str,
    ) -> Result<(), Error> {
        self.repository
            .revoke_operator(
                token,
                target,
                correlation,
                crate::platform::audit_reason(reason)?,
            )
            .await
    }
}
