#[test]
fn production_rejects_insecure_origin_and_capture_mail() {
    assert!(bootstrap::Config::validate("http://example.com", "smtp", false).is_err());
    assert!(bootstrap::Config::validate("https://example.com", "capture", false).is_err());
    assert!(bootstrap::Config::validate("http://localhost:58039", "capture", true).is_ok());
    for origin in [
        "https://",
        "https://user:secret@example.com",
        "https://example.com/path",
        "https://example.com/",
        "https://example.com#fragment",
        "https://example.com?token=x",
        "http://localhost:58039@evil.test",
    ] {
        assert!(
            bootstrap::Config::validate(origin, "smtp", true).is_err(),
            "accepted {origin}"
        );
    }
}

#[test]
fn capture_port_defaults_and_rejects_invalid_ports() {
    assert!(matches!(bootstrap::Config::capture_port(None), Ok(1025)));
    assert!(matches!(
        bootstrap::Config::capture_port(Some("2525")),
        Ok(2525)
    ));
    assert!(bootstrap::Config::capture_port(Some("not-a-port")).is_err());
    assert!(bootstrap::Config::capture_port(Some("70000")).is_err());
}

#[test]
fn smtp_requires_every_production_setting() {
    let settings = [
        "mail.example.com",
        "username",
        "password",
        "login@example.com",
    ];
    assert!(
        bootstrap::Config::validate_smtp(
            Some(settings[0]),
            Some(settings[1]),
            Some(settings[2]),
            Some(settings[3])
        )
        .is_ok()
    );
    for missing in 0..settings.len() {
        let mut values = settings.map(Some);
        values[missing] = None;
        assert!(
            bootstrap::Config::validate_smtp(values[0], values[1], values[2], values[3]).is_err(),
            "accepted missing SMTP setting {missing}"
        );
    }
}
