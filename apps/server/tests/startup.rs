#![allow(clippy::unwrap_used, reason = "Subprocess assertions fail immediately")]
use std::process::Command;

#[test]
fn rejects_role_arguments_before_loading_configuration() {
    for role in ["worker", "migrate", "secret-marker"] {
        let output = Command::new(env!("CARGO_BIN_EXE_server"))
            .env_clear()
            .arg(role)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert_eq!(
            output.stderr,
            b"{\"level\":\"error\",\"code\":\"invalid_command\"}\n"
        );
    }
}

#[test]
fn runtime_role_and_listener_failures_are_distinct() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let admin = std::env::var("TEST_DATABASE_URL").unwrap();
    let runtime = std::env::var("DATABASE_URL").unwrap();
    for (database, category) in [
        (admin.as_str(), "runtime_role"),
        (runtime.as_str(), "listener_bind"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_server"))
            .env_clear()
            .env("DATABASE_URL", database)
            .env("LOGIN_CODE_KEY", "11".repeat(32))
            .env("PUBLIC_ORIGIN", "http://localhost:58039")
            .env("ADMIN_ORIGIN", "http://admin.localhost:58039")
            .env("ENVIRONMENT", "development")
            .env("MAIL_MODE", "capture")
            .env("CAPTCHA_PROVIDER", "simulated")
            .env("BIND_ADDRESS", listener.local_addr().unwrap().to_string())
            .output()
            .unwrap();
        assert!(!output.status.success());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(category), "{stderr}");
        assert!(!stderr.contains("local-app-test"));
        assert!(!stderr.contains(&admin));
    }
}

#[test]
fn startup_failures_are_classified_without_echoing_configuration() {
    for (database, origin, category) in [
        (None, None, "configuration"),
        (None, Some("http://localhost:58039"), "configuration"),
        (
            Some("postgres://secret-marker:secret-marker@127.0.0.1:1/missing"),
            Some("http://localhost:58039"),
            "database_connect",
        ),
        (
            Some("secret-marker"),
            Some("https://secret-marker:secret-marker@example.test"),
            "configuration",
        ),
    ] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_server"));
        command
            .env_clear()
            .env("LOGIN_CODE_KEY", "11".repeat(32))
            .env("ADMIN_ORIGIN", "http://admin.localhost:58039")
            .env("MAIL_MODE", "capture")
            .env("CAPTCHA_PROVIDER", "simulated")
            .env("ENVIRONMENT", "development");
        if let Some(value) = database {
            command.env("DATABASE_URL", value);
        }
        if let Some(value) = origin {
            command.env("PUBLIC_ORIGIN", value);
        }
        let output = command.output().unwrap();
        assert!(!output.status.success());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(category), "{stderr}");
        assert!(!stderr.contains("secret-marker"), "{stderr}");
    }
}

#[test]
fn missing_admin_origin_is_a_configuration_error_even_without_an_issuer() {
    let output = Command::new(env!("CARGO_BIN_EXE_server"))
        .env_clear()
        .env("DATABASE_URL", "postgres://localhost:1/missing")
        .env("PUBLIC_ORIGIN", "http://localhost:58039")
        .env("LOGIN_CODE_KEY", "11".repeat(32))
        .env("ENVIRONMENT", "development")
        .env("MAIL_MODE", "capture")
        .env("CAPTCHA_PROVIDER", "simulated")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(
        output.stderr,
        b"{\"level\":\"error\",\"code\":\"configuration\"}\n"
    );
}

#[test]
fn blank_redis_url_is_rejected_during_configuration() {
    let output = Command::new(env!("CARGO_BIN_EXE_server"))
        .env_clear()
        .env(
            "DATABASE_URL",
            "postgres://secret-marker:secret-marker@127.0.0.1:1/missing",
        )
        .env("PUBLIC_ORIGIN", "http://localhost:58039")
        .env("ADMIN_ORIGIN", "http://admin.localhost:58039")
        .env("LOGIN_CODE_KEY", "11".repeat(32))
        .env("ENVIRONMENT", "development")
        .env("MAIL_MODE", "capture")
        .env("CAPTCHA_PROVIDER", "simulated")
        .env("REDIS_URL", "")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(stderr, "{\"level\":\"error\",\"code\":\"configuration\"}\n");
}

/// The same otherwise-valid production configuration either reaches the
/// database (proving configuration passed) or is refused for its CAPTCHA.
#[test]
fn production_refuses_simulated_or_missing_captcha() {
    for (provider, category) in [
        (Some("hcaptcha"), "database_connect"),
        (Some("recaptcha"), "database_connect"),
        (Some("simulated"), "configuration"),
        (None, "configuration"),
    ] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_server"));
        command
            .env_clear()
            .env("DATABASE_URL", "postgres://u:p@127.0.0.1:1/missing")
            .env("LOGIN_CODE_KEY", "11".repeat(32))
            .env("PUBLIC_ORIGIN", "https://app.example.test")
            .env("ADMIN_ORIGIN", "https://admin.example.test")
            .env("ENVIRONMENT", "production")
            .env("MAIL_MODE", "smtp")
            .env("SMTP_HOST", "smtp.example.test")
            .env("SMTP_USERNAME", "user")
            .env("SMTP_PASSWORD", "password")
            .env("SMTP_FROM", "from@example.test")
            .env("CAPTCHA_SITE_KEY", "site-key")
            .env("CAPTCHA_SECRET", "secret-marker");
        if let Some(provider) = provider {
            command.env("CAPTCHA_PROVIDER", provider);
        }
        let output = command.output().unwrap();
        assert!(!output.status.success());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(stderr.contains(category), "{provider:?}: {stderr}");
        assert!(!stderr.contains("secret-marker"), "{stderr}");
    }
}
