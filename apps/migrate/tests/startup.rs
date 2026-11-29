#![allow(clippy::unwrap_used, reason = "Subprocess assertions fail immediately")]

#[test]
fn invalid_command_is_rejected_before_configuration_without_echoing_arguments() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_migrate"))
        .args(["migrate", "secret-marker"])
        .env_clear()
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("invalid_command"));
    assert!(!stderr.contains("secret-marker"));
}

#[test]
fn missing_and_invalid_owner_urls_have_distinct_safe_categories() {
    for (url, code) in [
        (None, "configuration"),
        (Some("secret-marker"), "database_connect"),
    ] {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_migrate"));
        command.env_clear();
        if let Some(url) = url {
            command.env("DATABASE_URL", url);
        }
        let output = command.output().unwrap();
        assert!(!output.status.success());
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            format!("{{\"level\":\"error\",\"code\":\"{code}\"}}\n")
        );
    }
}
