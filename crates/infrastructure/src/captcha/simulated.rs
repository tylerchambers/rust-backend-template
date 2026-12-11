//! Local CAPTCHA for development and automated tests. No network, no credentials.
//!
//! The browser widget issues `sim1.<action>.<issued_unix_ms>.<32 hex nonce>`
//! when its checkbox is ticked. This verifier enforces the same properties as
//! the real providers: the token is bound to an action, lives two minutes and
//! is accepted once. The token is not a secret and proves nothing about the
//! caller, which is why server configuration refuses this provider outside
//! `ENVIRONMENT=development`.

use super::log_failure;
use application::{
    Clock,
    captcha::{
        CaptchaChallenge, CaptchaFailure, CaptchaRejection, CaptchaUnavailable, CaptchaVerifier,
        CaptchaWidget,
    },
};
use async_trait::async_trait;
use std::{collections::HashMap, sync::Arc, sync::Mutex};

const PREFIX: &str = "sim1";
/// Matches the roughly two-minute token lifetime of reCAPTCHA and hCaptcha.
pub const TOKEN_LIFETIME_MS: i64 = 120_000;
const CLOCK_SKEW_MS: i64 = 30_000;
/// Bounds replay-cache memory. A full cache refuses new tokens; it never forgets early.
const MAX_REMEMBERED: usize = 100_000;

pub struct SimulatedVerifier {
    clock: Arc<dyn Clock>,
    /// Accepted nonces, each with the time after which it could no longer verify anyway.
    seen: Mutex<HashMap<String, i64>>,
}

impl SimulatedVerifier {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            seen: Mutex::default(),
        }
    }

    fn check(&self, challenge: &CaptchaChallenge<'_>) -> Result<(), CaptchaFailure> {
        let mut parts = challenge.token.split('.');
        let (Some(PREFIX), Some(action), Some(issued), Some(nonce), None) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            return Err(CaptchaRejection::Invalid.into());
        };
        let issued: i64 = issued.parse().map_err(|_| CaptchaRejection::Invalid)?;
        if nonce.len() != 32
            || !nonce
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(CaptchaRejection::Invalid.into());
        }
        if action != challenge.action.as_str() {
            return Err(CaptchaRejection::ActionMismatch.into());
        }
        let now = self.clock.now().as_millisecond();
        if issued > now + CLOCK_SKEW_MS {
            return Err(CaptchaRejection::Invalid.into());
        }
        if now - issued > TOKEN_LIFETIME_MS {
            return Err(CaptchaRejection::Expired.into());
        }
        let mut seen = self.seen.lock().map_err(|_| CaptchaUnavailable)?;
        seen.retain(|_, forget_after| *forget_after >= now);
        if seen.contains_key(nonce) {
            return Err(CaptchaRejection::Replayed.into());
        }
        if seen.len() >= MAX_REMEMBERED {
            return Err(CaptchaUnavailable.into());
        }
        seen.insert(nonce.to_owned(), issued + TOKEN_LIFETIME_MS + CLOCK_SKEW_MS);
        Ok(())
    }
}

#[async_trait]
impl CaptchaVerifier for SimulatedVerifier {
    fn widget(&self) -> CaptchaWidget {
        CaptchaWidget::Simulated
    }

    async fn verify(&self, challenge: &CaptchaChallenge<'_>) -> Result<(), CaptchaFailure> {
        self.check(challenge).inspect_err(|failure| {
            log_failure("simulated", challenge.action, *failure, "replay_cache");
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::captcha::CaptchaAction;
    use std::sync::atomic::{AtomicI64, Ordering};

    struct ManualClock(AtomicI64);
    impl Clock for ManualClock {
        fn now(&self) -> jiff::Timestamp {
            jiff::Timestamp::from_millisecond(self.0.load(Ordering::SeqCst))
                .unwrap_or(jiff::Timestamp::UNIX_EPOCH)
        }
    }

    const NOW: i64 = 1_800_000_000_000;

    fn verifier() -> (Arc<ManualClock>, SimulatedVerifier) {
        let clock = Arc::new(ManualClock(AtomicI64::new(NOW)));
        (clock.clone(), SimulatedVerifier::new(clock))
    }

    fn token(action: &str, issued: i64, nonce: u128) -> String {
        format!("sim1.{action}.{issued}.{nonce:032x}")
    }

    fn check(
        verifier: &SimulatedVerifier,
        token: &str,
        action: CaptchaAction,
    ) -> Result<(), CaptchaFailure> {
        verifier.check(&CaptchaChallenge {
            token,
            action,
            remote_ip: None,
        })
    }

    #[test]
    fn accepts_a_fresh_token_once_for_its_own_action() {
        let (_, verifier) = verifier();
        let fresh = token("sign_in", NOW - 1_000, 1);
        assert_eq!(check(&verifier, &fresh, CaptchaAction::SignIn), Ok(()));
        assert_eq!(
            check(&verifier, &fresh, CaptchaAction::SignIn),
            Err(CaptchaRejection::Replayed.into())
        );
        assert_eq!(
            check(
                &verifier,
                &token("sign_in", NOW, 2),
                CaptchaAction::Invitation
            ),
            Err(CaptchaRejection::ActionMismatch.into())
        );
        assert_eq!(
            check(
                &verifier,
                &token("invitation", NOW, 2),
                CaptchaAction::Invitation
            ),
            Ok(())
        );
    }

    #[test]
    fn rejects_expired_future_and_malformed_tokens() {
        let (clock, verifier) = verifier();
        let issued = NOW - TOKEN_LIFETIME_MS;
        let edge = token("email_change", issued, 3);
        clock.0.store(NOW + 1, Ordering::SeqCst);
        assert_eq!(
            check(&verifier, &edge, CaptchaAction::EmailChange),
            Err(CaptchaRejection::Expired.into())
        );
        assert_eq!(
            check(
                &verifier,
                &token("email_change", NOW + CLOCK_SKEW_MS + 2, 4),
                CaptchaAction::EmailChange
            ),
            Err(CaptchaRejection::Invalid.into())
        );
        for malformed in [
            String::new(),
            "simulated".into(),
            format!("sim2.sign_in.{NOW}.{:032x}", 5),
            format!("sim1.sign_in.{NOW}.{:031x}", 5),
            format!("sim1.sign_in.{NOW}.{}", "G".repeat(32)),
            format!("sim1.sign_in.{NOW}.{}", "A".repeat(32)),
            format!("sim1.sign_in.soon.{:032x}", 5),
            format!("sim1.sign_in.{NOW}.{:032x}.extra", 5),
        ] {
            assert_eq!(
                check(&verifier, &malformed, CaptchaAction::SignIn),
                Err(CaptchaRejection::Invalid.into()),
                "{malformed}"
            );
        }
    }

    #[test]
    fn forgets_nonces_only_after_they_could_no_longer_verify() {
        let (clock, verifier) = verifier();
        let first = token("sign_in", NOW, 6);
        assert_eq!(check(&verifier, &first, CaptchaAction::SignIn), Ok(()));
        clock.0.store(
            NOW + TOKEN_LIFETIME_MS + CLOCK_SKEW_MS + 1,
            Ordering::SeqCst,
        );
        assert_eq!(
            check(
                &verifier,
                &token("sign_in", NOW + TOKEN_LIFETIME_MS, 7),
                CaptchaAction::SignIn
            ),
            Ok(())
        );
        assert!(verifier.seen.lock().is_ok_and(|seen| seen.len() == 1));
        assert_eq!(
            check(&verifier, &first, CaptchaAction::SignIn),
            Err(CaptchaRejection::Expired.into())
        );
    }
}
