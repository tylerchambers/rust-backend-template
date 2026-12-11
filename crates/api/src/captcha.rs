//! HTTP binding for human verification: the public widget configuration and
//! the `x-captcha-token` header on protected operations. Which operations are
//! protected, and why, is documented in `docs/captcha.md`.

use crate::{cookies::single_header, error::ApiError, state::State};
use application::{CaptchaAction, CaptchaPass, captcha::CaptchaWidget};
use axum::{Json, extract::FromRequestParts, extract::State as Extract, http::request::Parts};
use serde::Serialize;
use std::{future::Future, net::IpAddr};
use utoipa::ToSchema;

/// Request header carrying the provider token. Kept out of JSON bodies so DTOs
/// stay vendor-neutral and `deny_unknown_fields` still applies.
pub(crate) const CAPTCHA_HEADER: &str = "x-captcha-token";

/// What the browser renders to obtain a token. Never includes a secret.
#[derive(Serialize, ToSchema)]
#[serde(tag = "provider", rename_all = "snake_case")]
pub enum CaptchaConfigResponse {
    Recaptcha {
        site_key: String,
    },
    Hcaptcha {
        site_key: String,
    },
    /// Local checkbox; tokens are `sim1.<action>.<issued_unix_ms>.<32 hex>`.
    Simulated,
}

impl From<CaptchaWidget> for CaptchaConfigResponse {
    fn from(widget: CaptchaWidget) -> Self {
        match widget {
            CaptchaWidget::Recaptcha { site_key } => Self::Recaptcha { site_key },
            CaptchaWidget::Hcaptcha { site_key } => Self::Hcaptcha { site_key },
            CaptchaWidget::Simulated => Self::Simulated,
        }
    }
}

#[utoipa::path(
    get,
    path = "/v1/captcha",
    responses(
        (status = 200, description = "Widget the browser must render for CAPTCHA-protected operations", body = CaptchaConfigResponse),
    )
)]
pub(crate) async fn captcha_config(Extract(state): Extract<State>) -> Json<CaptchaConfigResponse> {
    Json(state.captcha.widget().into())
}

/// The client's CAPTCHA token (absent or duplicated headers read as missing)
/// and the source address the security middleware admitted.
pub(crate) struct CaptchaResponse {
    token: Option<String>,
    source: Option<IpAddr>,
}

impl CaptchaResponse {
    fn from_parts(parts: &Parts) -> Self {
        Self {
            token: single_header(&parts.headers, CAPTCHA_HEADER).map(str::to_owned),
            source: parts.extensions.get::<IpAddr>().copied(),
        }
    }

    /// Verify before any business logic, lock or side effect.
    ///
    /// # Errors
    /// `captcha_failed` (400) for a missing or rejected token; `unavailable`
    /// (503) when the provider cannot answer.
    pub(crate) async fn verify(
        &self,
        state: &State,
        action: CaptchaAction,
    ) -> Result<CaptchaPass, ApiError> {
        Ok(state
            .captcha
            .verify(action, self.token.as_deref(), self.source)
            .await?)
    }
}

impl FromRequestParts<State> for CaptchaResponse {
    type Rejection = std::convert::Infallible;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &State,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(Ok(Self::from_parts(parts)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderValue, Request};

    #[test]
    fn reads_one_token_and_the_admitted_source() {
        let mut request = Request::new(());
        request
            .headers_mut()
            .insert(CAPTCHA_HEADER, HeaderValue::from_static("token"));
        request
            .extensions_mut()
            .insert(IpAddr::from([198, 51, 100, 4]));
        let (parts, ()) = request.into_parts();
        let response = CaptchaResponse::from_parts(&parts);
        assert_eq!(response.token.as_deref(), Some("token"));
        assert_eq!(response.source, Some(IpAddr::from([198, 51, 100, 4])));

        let mut request = Request::new(());
        for value in ["one", "two"] {
            request
                .headers_mut()
                .append(CAPTCHA_HEADER, HeaderValue::from_static(value));
        }
        let (parts, ()) = request.into_parts();
        let response = CaptchaResponse::from_parts(&parts);
        assert_eq!(response.token, None);
        assert_eq!(response.source, None);
    }

    #[test]
    fn widget_configuration_serializes_without_secrets() {
        let json = |widget| serde_json::to_value(CaptchaConfigResponse::from(widget)).ok();
        assert_eq!(
            json(CaptchaWidget::Recaptcha {
                site_key: "key".into()
            }),
            Some(serde_json::json!({"provider":"recaptcha","site_key":"key"}))
        );
        assert_eq!(
            json(CaptchaWidget::Hcaptcha {
                site_key: "key".into()
            }),
            Some(serde_json::json!({"provider":"hcaptcha","site_key":"key"}))
        );
        assert_eq!(
            json(CaptchaWidget::Simulated),
            Some(serde_json::json!({"provider":"simulated"}))
        );
    }
}
