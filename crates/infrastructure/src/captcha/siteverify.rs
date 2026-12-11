//! reCAPTCHA v2 and hCaptcha over their shared `siteverify` contract: an
//! HTTPS form POST of the secret and the token that returns
//! `{success, challenge_ts, hostname, error-codes}`. The two differ in
//! endpoint, site-key binding and error codes. Those differences stay here.

use super::log_failure;
use application::{
    Clock,
    captcha::{
        CaptchaChallenge, CaptchaFailure, CaptchaRejection, CaptchaUnavailable, CaptchaVerifier,
        CaptchaWidget,
    },
};
use async_trait::async_trait;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Request,
    body::Bytes,
    header::{ACCEPT, CONTENT_TYPE},
};
use hyper_rustls::HttpsConnector;
use hyper_util::{
    client::legacy::{Client, connect::HttpConnector},
    rt::TokioExecutor,
};
use serde::Deserialize;
use std::{sync::Arc, time::Duration};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// Whole verification budget, well inside the API's 15-second request limit.
const VERIFY_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_RESPONSE_BYTES: usize = 16 * 1024;
/// Providers expire tokens after about two minutes. Allow clock skew on top.
const MAX_CHALLENGE_AGE: jiff::SignedDuration = jiff::SignedDuration::from_secs(180);
const MAX_FUTURE_SKEW: jiff::SignedDuration = jiff::SignedDuration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Provider {
    Recaptcha,
    Hcaptcha,
}

/// How a provider error code is treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Code {
    Rejected(CaptchaRejection),
    /// Our secret, site key or request is wrong. A client retry cannot fix it.
    Misconfigured,
    Unknown,
}

impl Provider {
    const fn name(self) -> &'static str {
        match self {
            Self::Recaptcha => "recaptcha",
            Self::Hcaptcha => "hcaptcha",
        }
    }

    const fn endpoint(self) -> &'static str {
        match self {
            Self::Recaptcha => "https://www.google.com/recaptcha/api/siteverify",
            Self::Hcaptcha => "https://api.hcaptcha.com/siteverify",
        }
    }

    /// <https://developers.google.com/recaptcha/docs/verify#error_code_reference>,
    /// <https://docs.hcaptcha.com/#siteverify-error-codes-table>.
    fn classify(self, code: &str) -> Code {
        match (self, code) {
            (_, "missing-input-response") => Code::Rejected(CaptchaRejection::Missing),
            (_, "invalid-input-response") => Code::Rejected(CaptchaRejection::Invalid),
            (Self::Recaptcha, "timeout-or-duplicate")
            | (Self::Hcaptcha, "expired-input-response") => {
                Code::Rejected(CaptchaRejection::Expired)
            }
            (Self::Hcaptcha, "already-seen-response" | "invalid-or-already-seen-response") => {
                Code::Rejected(CaptchaRejection::Replayed)
            }
            (_, "missing-input-secret" | "invalid-input-secret" | "bad-request")
            | (
                Self::Hcaptcha,
                "sitekey-secret-mismatch" | "invalid-sitekey" | "not-using-dummy-passcode",
            ) => Code::Misconfigured,
            _ => Code::Unknown,
        }
    }
}

#[derive(Deserialize)]
struct SiteVerifyResponse {
    success: bool,
    #[serde(default)]
    challenge_ts: Option<String>,
    #[serde(default)]
    hostname: Option<String>,
    #[serde(default, rename = "error-codes")]
    error_codes: Vec<String>,
}

/// Why verification could not complete. Logged; never sent to the client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outage {
    Timeout,
    Transport,
    Status,
    MalformedResponse,
    Misconfigured,
}

impl Outage {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Timeout => "timeout",
            Self::Transport => "transport",
            Self::Status => "http_status",
            Self::MalformedResponse => "malformed_response",
            Self::Misconfigured => "provider_configuration",
        }
    }
}

enum Verdict {
    Passed,
    Rejected(CaptchaRejection),
    Unavailable(Outage),
}

type HttpsClient = Client<HttpsConnector<HttpConnector>, Full<Bytes>>;

/// Verifies reCAPTCHA v2 or hCaptcha tokens for one site key and hostname.
pub struct SiteVerifier {
    provider: Provider,
    endpoint: hyper::Uri,
    secret: String,
    site_key: String,
    hostname: String,
    client: HttpsClient,
    clock: Arc<dyn Clock>,
    timeout: Duration,
}

impl SiteVerifier {
    /// reCAPTCHA v2 (checkbox) verifier. `hostname` is the public origin's host.
    ///
    /// # Errors
    /// Fails if the TLS client cannot be built.
    pub fn recaptcha(
        secret: String,
        site_key: String,
        hostname: &str,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, rustls::Error> {
        Self::new(Provider::Recaptcha, secret, site_key, hostname, clock)
    }

    /// hCaptcha verifier. hCaptcha also checks that the token belongs to `site_key`.
    ///
    /// # Errors
    /// Fails if the TLS client cannot be built.
    pub fn hcaptcha(
        secret: String,
        site_key: String,
        hostname: &str,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, rustls::Error> {
        Self::new(Provider::Hcaptcha, secret, site_key, hostname, clock)
    }

    fn new(
        provider: Provider,
        secret: String,
        site_key: String,
        hostname: &str,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, rustls::Error> {
        Ok(Self {
            provider,
            endpoint: hyper::Uri::from_static(provider.endpoint()),
            secret,
            site_key,
            hostname: hostname.to_ascii_lowercase(),
            client: https_client(true)?,
            clock,
            timeout: VERIFY_TIMEOUT,
        })
    }

    fn form(
        &self,
        challenge: &CaptchaChallenge<'_>,
    ) -> Result<String, serde_urlencoded::ser::Error> {
        let remote_ip = challenge.remote_ip.map(|ip| ip.to_string());
        let mut form = vec![
            ("secret", self.secret.as_str()),
            ("response", challenge.token),
        ];
        if let Some(remote_ip) = &remote_ip {
            form.push(("remoteip", remote_ip));
        }
        if self.provider == Provider::Hcaptcha {
            form.push(("sitekey", &self.site_key));
        }
        serde_urlencoded::to_string(form)
    }

    async fn exchange(&self, challenge: &CaptchaChallenge<'_>) -> Result<Bytes, Outage> {
        let body = self.form(challenge).map_err(|_| Outage::Transport)?;
        let request = Request::post(self.endpoint.clone())
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(ACCEPT, "application/json")
            .body(Full::new(Bytes::from(body)))
            .map_err(|_| Outage::Transport)?;
        let response = self
            .client
            .request(request)
            .await
            .map_err(|_| Outage::Transport)?;
        if !response.status().is_success() {
            return Err(Outage::Status);
        }
        Ok(Limited::new(response.into_body(), MAX_RESPONSE_BYTES)
            .collect()
            .await
            .map_err(|_| Outage::MalformedResponse)?
            .to_bytes())
    }

    /// Judge a decoded provider response. Pure, so every branch is unit tested.
    fn judge(&self, body: &[u8]) -> Verdict {
        let Ok(response) = serde_json::from_slice::<SiteVerifyResponse>(body) else {
            return Verdict::Unavailable(Outage::MalformedResponse);
        };
        if !response.success {
            let codes = response
                .error_codes
                .iter()
                .map(|code| self.provider.classify(code));
            let mut rejected = None;
            for code in codes {
                match code {
                    Code::Misconfigured => return Verdict::Unavailable(Outage::Misconfigured),
                    Code::Rejected(reason) => rejected = rejected.or(Some(reason)),
                    Code::Unknown => {}
                }
            }
            return Verdict::Rejected(rejected.unwrap_or(CaptchaRejection::Invalid));
        }
        let Some(solved_at) = response
            .challenge_ts
            .as_deref()
            .and_then(|ts| ts.parse::<jiff::Timestamp>().ok())
        else {
            return Verdict::Unavailable(Outage::MalformedResponse);
        };
        if !response
            .hostname
            .is_some_and(|host| host.eq_ignore_ascii_case(&self.hostname))
        {
            return Verdict::Rejected(CaptchaRejection::HostnameMismatch);
        }
        let age = self.clock.now().duration_since(solved_at);
        if age > MAX_CHALLENGE_AGE {
            return Verdict::Rejected(CaptchaRejection::Expired);
        }
        if age < -MAX_FUTURE_SKEW {
            return Verdict::Rejected(CaptchaRejection::Invalid);
        }
        Verdict::Passed
    }
}

fn https_client(https_only: bool) -> Result<HttpsClient, rustls::Error> {
    let mut http = HttpConnector::new();
    http.enforce_http(false);
    http.set_connect_timeout(Some(CONNECT_TIMEOUT));
    let schemes = hyper_rustls::HttpsConnectorBuilder::new()
        .with_provider_and_webpki_roots(rustls::crypto::ring::default_provider())?;
    let schemes = if https_only {
        schemes.https_only()
    } else {
        schemes.https_or_http()
    };
    Ok(Client::builder(TokioExecutor::new())
        .pool_idle_timeout(Duration::from_secs(60))
        .build(schemes.enable_http1().wrap_connector(http)))
}

#[async_trait]
impl CaptchaVerifier for SiteVerifier {
    fn widget(&self) -> CaptchaWidget {
        let site_key = self.site_key.clone();
        match self.provider {
            Provider::Recaptcha => CaptchaWidget::Recaptcha { site_key },
            Provider::Hcaptcha => CaptchaWidget::Hcaptcha { site_key },
        }
    }

    async fn verify(&self, challenge: &CaptchaChallenge<'_>) -> Result<(), CaptchaFailure> {
        let verdict = match tokio::time::timeout(self.timeout, self.exchange(challenge)).await {
            Err(_) => Verdict::Unavailable(Outage::Timeout),
            Ok(Err(outage)) => Verdict::Unavailable(outage),
            Ok(Ok(body)) => self.judge(&body),
        };
        let (failure, detail) = match verdict {
            Verdict::Passed => return Ok(()),
            Verdict::Rejected(reason) => (CaptchaFailure::Rejected(reason), reason.as_str()),
            Verdict::Unavailable(outage) => (
                CaptchaFailure::Unavailable(CaptchaUnavailable),
                outage.as_str(),
            ),
        };
        log_failure(self.provider.name(), challenge.action, failure, detail);
        Err(failure)
    }
}

#[cfg(test)]
mod tests;
