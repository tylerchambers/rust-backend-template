#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Test setup and assertions must fail immediately"
)]

use super::*;
use application::captcha::CaptchaAction;
use std::sync::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const SECRET: &str = "secret-marker-0123456789";
const TOKEN: &str = "token-marker-abcdef";
const HOST: &str = "app.example.test";

struct FixedClock(jiff::Timestamp);
impl Clock for FixedClock {
    fn now(&self) -> jiff::Timestamp {
        self.0
    }
}

fn now() -> jiff::Timestamp {
    "2026-12-11T12:00:00Z".parse().unwrap()
}

fn verifier(provider: Provider, endpoint: &str) -> SiteVerifier {
    SiteVerifier {
        provider,
        endpoint: endpoint.parse().unwrap(),
        secret: SECRET.into(),
        site_key: "site-key".into(),
        hostname: HOST.into(),
        client: https_client(false).unwrap(),
        clock: Arc::new(FixedClock(now())),
        timeout: Duration::from_millis(500),
    }
}

fn challenge() -> CaptchaChallenge<'static> {
    CaptchaChallenge {
        token: TOKEN,
        action: CaptchaAction::SignIn,
        remote_ip: Some([192, 0, 2, 9].into()),
    }
}

fn judged(provider: Provider, body: &serde_json::Value) -> Result<(), CaptchaFailure> {
    match verifier(provider, "https://unused.invalid/").judge(body.to_string().as_bytes()) {
        Verdict::Passed => Ok(()),
        Verdict::Rejected(reason) => Err(reason.into()),
        Verdict::Unavailable(_) => Err(CaptchaUnavailable.into()),
    }
}

fn solved(seconds_ago: i64, hostname: &str) -> serde_json::Value {
    let solved_at = now() - jiff::SignedDuration::from_secs(seconds_ago);
    serde_json::json!({"success": true, "challenge_ts": solved_at.to_string(), "hostname": hostname})
}

fn failed(codes: &[&str]) -> serde_json::Value {
    serde_json::json!({"success": false, "error-codes": codes})
}

#[test]
fn success_requires_our_hostname_and_a_fresh_challenge() {
    for provider in [Provider::Recaptcha, Provider::Hcaptcha] {
        assert_eq!(judged(provider, &solved(5, HOST)), Ok(()));
        assert_eq!(judged(provider, &solved(5, "APP.Example.Test")), Ok(()));
        assert_eq!(
            judged(provider, &solved(5, "evil.example.test")),
            Err(CaptchaRejection::HostnameMismatch.into())
        );
        assert_eq!(
            judged(
                provider,
                &serde_json::json!({"success": true, "challenge_ts": now().to_string()})
            ),
            Err(CaptchaRejection::HostnameMismatch.into())
        );
        assert_eq!(
            judged(provider, &solved(181, HOST)),
            Err(CaptchaRejection::Expired.into())
        );
        assert_eq!(
            judged(provider, &solved(-61, HOST)),
            Err(CaptchaRejection::Invalid.into())
        );
        // A success without a timestamp breaks the contract: fail closed as an outage.
        assert_eq!(
            judged(
                provider,
                &serde_json::json!({"success": true, "hostname": HOST})
            ),
            Err(CaptchaUnavailable.into())
        );
    }
}

#[test]
fn provider_error_codes_separate_client_rejections_from_our_misconfiguration() {
    let cases: &[(Provider, &[&str], Result<(), CaptchaFailure>)] = &[
        (
            Provider::Recaptcha,
            &["invalid-input-response"],
            Err(CaptchaRejection::Invalid.into()),
        ),
        (
            Provider::Recaptcha,
            &["missing-input-response"],
            Err(CaptchaRejection::Missing.into()),
        ),
        (
            Provider::Recaptcha,
            &["timeout-or-duplicate"],
            Err(CaptchaRejection::Expired.into()),
        ),
        (
            Provider::Recaptcha,
            &["invalid-input-secret"],
            Err(CaptchaUnavailable.into()),
        ),
        (
            Provider::Recaptcha,
            &["bad-request"],
            Err(CaptchaUnavailable.into()),
        ),
        (
            Provider::Recaptcha,
            &[],
            Err(CaptchaRejection::Invalid.into()),
        ),
        (
            Provider::Recaptcha,
            &["something-new"],
            Err(CaptchaRejection::Invalid.into()),
        ),
        (
            Provider::Hcaptcha,
            &["expired-input-response"],
            Err(CaptchaRejection::Expired.into()),
        ),
        (
            Provider::Hcaptcha,
            &["already-seen-response"],
            Err(CaptchaRejection::Replayed.into()),
        ),
        (
            Provider::Hcaptcha,
            &["invalid-or-already-seen-response"],
            Err(CaptchaRejection::Replayed.into()),
        ),
        (
            Provider::Hcaptcha,
            &["sitekey-secret-mismatch"],
            Err(CaptchaUnavailable.into()),
        ),
        // Our misconfiguration wins over a client fault reported alongside it.
        (
            Provider::Hcaptcha,
            &["invalid-input-response", "invalid-input-secret"],
            Err(CaptchaUnavailable.into()),
        ),
        // Codes are provider-specific.
        (
            Provider::Hcaptcha,
            &["timeout-or-duplicate"],
            Err(CaptchaRejection::Invalid.into()),
        ),
    ];
    for (provider, codes, expected) in cases {
        assert_eq!(
            judged(*provider, &failed(codes)),
            *expected,
            "{provider:?} {codes:?}"
        );
    }
    assert!(
        verifier(Provider::Recaptcha, "https://unused.invalid/")
            .judge(b"<html>")
            .is_unavailable()
    );
}

impl Verdict {
    const fn is_unavailable(&self) -> bool {
        matches!(self, Self::Unavailable(_))
    }
}

/// Minimal HTTP/1.1 server answering one request per connection with a fixed
/// response, recording each request body.
async fn fake_siteverify(
    status: u16,
    body: &'static str,
    delay: Duration,
) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut raw = Vec::new();
                let mut buffer = [0u8; 4096];
                let received = loop {
                    let read = stream.read(&mut buffer).await.unwrap_or(0);
                    if read == 0 {
                        return;
                    }
                    raw.extend_from_slice(&buffer[..read]);
                    let text = String::from_utf8_lossy(&raw).to_string();
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let length: usize = head
                            .lines()
                            .find_map(|line| {
                                line.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse().unwrap())
                            })
                            .unwrap_or(0);
                        if body.len() >= length {
                            break body.to_owned();
                        }
                    }
                };
                seen.lock().unwrap().push(received);
                tokio::time::sleep(delay).await;
                let response = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes()).await;
            });
        }
    });
    (format!("http://{address}/siteverify"), requests)
}

#[tokio::test]
async fn posts_the_provider_form_and_accepts_a_valid_answer() {
    let body = Box::leak(solved(1, HOST).to_string().into_boxed_str());
    let (endpoint, requests) = fake_siteverify(200, body, Duration::ZERO).await;
    assert_eq!(
        verifier(Provider::Recaptcha, &endpoint)
            .verify(&challenge())
            .await,
        Ok(())
    );
    assert_eq!(
        verifier(Provider::Hcaptcha, &endpoint)
            .verify(&challenge())
            .await,
        Ok(())
    );
    let requests = requests.lock().unwrap().clone();
    assert_eq!(
        requests,
        [
            format!("secret={SECRET}&response={TOKEN}&remoteip=192.0.2.9"),
            format!("secret={SECRET}&response={TOKEN}&remoteip=192.0.2.9&sitekey=site-key"),
        ]
    );
}

#[tokio::test]
async fn outages_fail_closed_as_unavailable() {
    let slow = solved(1, HOST).to_string();
    let slow = Box::leak(slow.into_boxed_str());
    for (status, body, delay) in [
        (500, "{}", Duration::ZERO),
        (200, "not json", Duration::ZERO),
        (200, &*slow, Duration::from_secs(5)),
    ] {
        let (endpoint, _) = fake_siteverify(status, body, delay).await;
        assert_eq!(
            verifier(Provider::Hcaptcha, &endpoint)
                .verify(&challenge())
                .await,
            Err(CaptchaUnavailable.into()),
            "{status} {body}"
        );
    }
    // Nothing listening: a connection failure is also an outage.
    let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/siteverify", closed.local_addr().unwrap());
    drop(closed);
    assert_eq!(
        verifier(Provider::Recaptcha, &endpoint)
            .verify(&challenge())
            .await,
        Err(CaptchaUnavailable.into())
    );
}

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);
impl std::io::Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// One process-wide capture. A scoped subscriber races with tracing's callsite
/// interest cache when other tests hit the same callsites on other threads.
fn captured_logs() -> Captured {
    static LOGS: std::sync::OnceLock<Captured> = std::sync::OnceLock::new();
    LOGS.get_or_init(|| {
        let captured = Captured::default();
        let writer = captured.clone();
        tracing_subscriber::fmt()
            .json()
            .with_writer(move || writer.clone())
            .init();
        captured
    })
    .clone()
}

#[tokio::test]
async fn logs_name_the_reason_but_never_the_token_or_secret() {
    let captured = captured_logs();
    let rejected = Box::leak(
        failed(&["invalid-input-response"])
            .to_string()
            .into_boxed_str(),
    );
    let (endpoint, _) = fake_siteverify(200, rejected, Duration::ZERO).await;
    let _ = verifier(Provider::Recaptcha, &endpoint)
        .verify(&challenge())
        .await;
    let (endpoint, _) = fake_siteverify(502, "{}", Duration::ZERO).await;
    let _ = verifier(Provider::Hcaptcha, &endpoint)
        .verify(&challenge())
        .await;
    let logs = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    assert!(
        logs.contains("captcha.rejected") && logs.contains("\"reason\":\"invalid\""),
        "{logs}"
    );
    assert!(
        logs.contains("captcha.unavailable") && logs.contains("http_status"),
        "{logs}"
    );
    assert!(!logs.contains(TOKEN) && !logs.contains(SECRET), "{logs}");
}

#[test]
fn production_endpoints_are_https() {
    for provider in [Provider::Recaptcha, Provider::Hcaptcha] {
        assert!(provider.endpoint().starts_with("https://"));
    }
    let verifier = SiteVerifier::recaptcha(
        SECRET.into(),
        "key".into(),
        "App.Example.Test",
        Arc::new(FixedClock(now())),
    )
    .unwrap();
    assert_eq!(verifier.hostname, HOST);
    assert_eq!(
        verifier.widget(),
        CaptchaWidget::Recaptcha {
            site_key: "key".into()
        }
    );
}
