#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Test setup and assertions must fail immediately on unexpected errors"
)]

use application::authentication::{LoginAudience, LoginChallenge, LoginMailer};
use infrastructure::smtp::SmtpMailer;
#[tokio::test]
async fn production_smtp_requires_verified_starttls_and_delivers_to_capture() {
    let ca = std::fs::read(std::env::var("TEST_SMTP_CERT").unwrap()).unwrap();
    let port = std::env::var("SMTP_PORT").unwrap().parse().unwrap();
    let mail = SmtpMailer::production_endpoint(
        "localhost",
        port,
        "capture".into(),
        "capture".into(),
        "login@example.test",
        "https://example.test".into(),
        Some(&ca),
    )
    .unwrap();
    let challenge = LoginChallenge {
        token: "tls-test-only-not-an-actual-login-token".into(),
        code: "000042".into(),
    };
    mail.send_login("tls@example.test", &challenge, LoginAudience::Returning)
        .await
        .unwrap();
    let untrusted = SmtpMailer::production_endpoint(
        "localhost",
        port,
        "capture".into(),
        "capture".into(),
        "login@example.test",
        "https://example.test".into(),
        None,
    )
    .unwrap();
    assert!(
        untrusted
            .send_login("tls@example.test", &challenge, LoginAudience::New)
            .await
            .is_err()
    );
}
