//! Vendor-neutral human verification for operations that are open to automated abuse.
//!
//! Adapters (reCAPTCHA, hCaptcha, a local simulation) implement [`CaptchaVerifier`].
//! Workflows never see a vendor. A protected workflow takes a [`CaptchaPass`], and
//! only [`HumanVerification`] can mint one, after the configured verifier accepts a
//! token for the same [`CaptchaAction`]. See `docs/captcha.md` for which
//! operations are protected and why.

use async_trait::async_trait;
use domain::Error;
use std::{net::IpAddr, sync::Arc};

/// Upper bound on accepted token length. Provider tokens are a few kilobytes at
/// most. Anything longer is rejected without calling the provider.
pub const MAX_TOKEN_LEN: usize = 8192;

/// The protected operation a challenge was solved for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptchaAction {
    /// Request a sign-in email (also registration and account recovery).
    SignIn,
    /// Send a confirmation link and code to a proposed new sign-in address.
    EmailChange,
    /// Email an organization invitation to a recipient.
    Invitation,
}

impl CaptchaAction {
    /// Stable wire name, shared with the browser and with providers that bind actions.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SignIn => "sign_in",
            Self::EmailChange => "email_change",
            Self::Invitation => "invitation",
        }
    }
}

/// One verification attempt. The token is a bearer proof: never log it.
pub struct CaptchaChallenge<'a> {
    pub token: &'a str,
    pub action: CaptchaAction,
    /// Admitted client address, forwarded to providers that use it as a signal.
    pub remote_ip: Option<IpAddr>,
}

/// Why a provider rejected a challenge. A rejection is the client's fault and
/// must be distinguishable from a provider outage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptchaRejection {
    Missing,
    Invalid,
    Expired,
    Replayed,
    HostnameMismatch,
    ActionMismatch,
}

impl CaptchaRejection {
    /// Log-safe reason category.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Invalid => "invalid",
            Self::Expired => "expired",
            Self::Replayed => "replayed",
            Self::HostnameMismatch => "hostname_mismatch",
            Self::ActionMismatch => "action_mismatch",
        }
    }
}

/// Verification could not complete: timeout, transport failure, unexpected
/// response or a rejected server credential. The caller fails closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptchaUnavailable;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptchaFailure {
    Rejected(CaptchaRejection),
    Unavailable(CaptchaUnavailable),
}

impl From<CaptchaRejection> for CaptchaFailure {
    fn from(value: CaptchaRejection) -> Self {
        Self::Rejected(value)
    }
}

impl From<CaptchaUnavailable> for CaptchaFailure {
    fn from(value: CaptchaUnavailable) -> Self {
        Self::Unavailable(value)
    }
}

/// Public widget configuration for browsers. Never includes the server secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptchaWidget {
    Recaptcha {
        site_key: String,
    },
    Hcaptcha {
        site_key: String,
    },
    /// Local checkbox that issues a synthetic token. Development only.
    Simulated,
}

/// Provider adapter. Implementations own credentials, wire format, timeouts,
/// expiry and replay checks, and log-safe diagnostics.
#[async_trait]
pub trait CaptchaVerifier: Send + Sync {
    /// What the browser must render to obtain tokens this verifier accepts.
    fn widget(&self) -> CaptchaWidget;
    /// Verify a single-use token for `challenge.action`.
    async fn verify(&self, challenge: &CaptchaChallenge<'_>) -> Result<(), CaptchaFailure>;
}

/// Proof that a challenge for one action passed. It cannot be cloned or built
/// outside this module, and a protected workflow consumes it.
#[derive(Debug)]
#[must_use = "a protected workflow must consume the pass"]
pub struct CaptchaPass {
    action: CaptchaAction,
}

impl CaptchaPass {
    /// Consume the pass for `action`.
    ///
    /// # Errors
    /// Returns `CaptchaFailed` when the pass was minted for a different operation.
    pub fn redeem(self, action: CaptchaAction) -> Result<(), Error> {
        if self.action == action {
            Ok(())
        } else {
            Err(Error::CaptchaFailed)
        }
    }

    /// A pass for workflow tests that exercise behavior behind the CAPTCHA.
    /// Only built with the `test-support` feature, which production crates never enable.
    #[cfg(feature = "test-support")]
    pub const fn for_tests(action: CaptchaAction) -> Self {
        Self { action }
    }
}

/// The single place that turns a client token into a [`CaptchaPass`].
pub struct HumanVerification {
    verifier: Arc<dyn CaptchaVerifier>,
}

impl HumanVerification {
    pub fn new(verifier: Arc<dyn CaptchaVerifier>) -> Self {
        Self { verifier }
    }

    #[must_use]
    pub fn widget(&self) -> CaptchaWidget {
        self.verifier.widget()
    }

    /// Verify a client token before any protected side effect.
    ///
    /// # Errors
    /// `CaptchaFailed` for a missing, oversized or rejected token. `Unavailable`
    /// when the provider cannot give an answer. Neither produces a pass.
    pub async fn verify(
        &self,
        action: CaptchaAction,
        token: Option<&str>,
        remote_ip: Option<IpAddr>,
    ) -> Result<CaptchaPass, Error> {
        let token = token.map_or("", str::trim);
        if token.is_empty() || token.len() > MAX_TOKEN_LEN {
            return Err(Error::CaptchaFailed);
        }
        let challenge = CaptchaChallenge {
            token,
            action,
            remote_ip,
        };
        match self.verifier.verify(&challenge).await {
            Ok(()) => Ok(CaptchaPass { action }),
            Err(CaptchaFailure::Rejected(_)) => Err(Error::CaptchaFailed),
            Err(CaptchaFailure::Unavailable(_)) => Err(Error::Unavailable),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Scripted {
        outcome: Result<(), CaptchaFailure>,
        seen: Mutex<Vec<(String, CaptchaAction, Option<IpAddr>)>>,
    }

    #[async_trait]
    impl CaptchaVerifier for Scripted {
        fn widget(&self) -> CaptchaWidget {
            CaptchaWidget::Simulated
        }
        async fn verify(&self, challenge: &CaptchaChallenge<'_>) -> Result<(), CaptchaFailure> {
            self.seen.lock().map_err(|_| CaptchaUnavailable)?.push((
                challenge.token.to_owned(),
                challenge.action,
                challenge.remote_ip,
            ));
            self.outcome
        }
    }

    fn verification(outcome: Result<(), CaptchaFailure>) -> (Arc<Scripted>, HumanVerification) {
        let verifier = Arc::new(Scripted {
            outcome,
            seen: Mutex::default(),
        });
        (verifier.clone(), HumanVerification::new(verifier))
    }

    #[tokio::test]
    async fn a_pass_is_minted_only_on_success_and_only_redeems_for_its_action() {
        let (seen, verification) = verification(Ok(()));
        let ip = Some(IpAddr::from([192, 0, 2, 7]));
        let pass = verification
            .verify(CaptchaAction::SignIn, Some(" token "), ip)
            .await;
        assert!(matches!(
            pass,
            Ok(CaptchaPass {
                action: CaptchaAction::SignIn
            })
        ));
        assert_eq!(
            seen.seen
                .lock()
                .map_or_else(|_| Vec::new(), |seen| seen.clone()),
            vec![("token".to_owned(), CaptchaAction::SignIn, ip)]
        );
        let pass = CaptchaPass {
            action: CaptchaAction::SignIn,
        };
        assert_eq!(
            pass.redeem(CaptchaAction::Invitation),
            Err(Error::CaptchaFailed)
        );
        let pass = CaptchaPass {
            action: CaptchaAction::Invitation,
        };
        assert_eq!(pass.redeem(CaptchaAction::Invitation), Ok(()));
    }

    #[tokio::test]
    async fn missing_and_oversized_tokens_never_reach_the_provider() {
        let (seen, verification) = verification(Ok(()));
        let oversized = "a".repeat(MAX_TOKEN_LEN + 1);
        for token in [None, Some(""), Some("   "), Some(oversized.as_str())] {
            assert_eq!(
                verification
                    .verify(CaptchaAction::EmailChange, token, None)
                    .await
                    .map(|_| ()),
                Err(Error::CaptchaFailed)
            );
        }
        assert!(seen.seen.lock().is_ok_and(|seen| seen.is_empty()));
    }

    #[tokio::test]
    async fn rejections_and_outages_fail_closed_with_distinct_errors() {
        for (failure, expected) in [
            (CaptchaRejection::Invalid.into(), Error::CaptchaFailed),
            (CaptchaRejection::Expired.into(), Error::CaptchaFailed),
            (CaptchaRejection::Replayed.into(), Error::CaptchaFailed),
            (
                CaptchaRejection::HostnameMismatch.into(),
                Error::CaptchaFailed,
            ),
            (
                CaptchaRejection::ActionMismatch.into(),
                Error::CaptchaFailed,
            ),
            (CaptchaUnavailable.into(), Error::Unavailable),
        ] {
            let (_, verification) = verification(Err(failure));
            assert_eq!(
                verification
                    .verify(CaptchaAction::Invitation, Some("token"), None)
                    .await
                    .map(|_| ()),
                Err(expected),
                "{failure:?}"
            );
        }
    }
}
