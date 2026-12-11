//! CAPTCHA provider adapters behind `application::captcha::CaptchaVerifier`.
//!
//! Each adapter keeps its credentials, wire contract, error-code mapping and
//! diagnostics to itself. The composition root picks exactly one.

mod simulated;
mod siteverify;

pub use simulated::SimulatedVerifier;
pub use siteverify::SiteVerifier;

use application::captcha::{CaptchaAction, CaptchaFailure};

/// Log one failed verification without the token, secret or raw provider body.
fn log_failure(
    provider: &'static str,
    action: CaptchaAction,
    failure: CaptchaFailure,
    detail: &'static str,
) {
    match failure {
        CaptchaFailure::Rejected(reason) => tracing::warn!(
            operation = "captcha.rejected",
            provider,
            action = action.as_str(),
            reason = reason.as_str(),
        ),
        CaptchaFailure::Unavailable(_) => tracing::error!(
            operation = "captcha.unavailable",
            provider,
            action = action.as_str(),
            reason = detail,
        ),
    }
}
