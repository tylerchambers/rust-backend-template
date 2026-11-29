#![allow(clippy::unwrap_used, reason = "Subprocess assertions fail immediately")]
use std::process::Command;

#[test]
fn rejects_arguments_before_loading_configuration() {
    let output = Command::new(env!("CARGO_BIN_EXE_worker"))
        .env_clear()
        .arg("secret-marker")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(
        output.stderr,
        b"{\"level\":\"error\",\"code\":\"invalid_command\"}\n"
    );
}
