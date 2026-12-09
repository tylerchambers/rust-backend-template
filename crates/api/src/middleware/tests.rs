#![allow(
    clippy::unwrap_used,
    reason = "Test setup and assertions fail immediately"
)]
use crate::State;
use application::{
    Authentication, Organizations, Projects, administration::Administration,
    invitations::Invitations, memberships::Memberships,
};
use axum::{
    Router,
    extract::Request,
    http::{StatusCode, header},
    response::Response,
    routing::get,
};
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;

#[tokio::test(start_paused = true)]
async fn timeout_retains_json_and_outer_transport_policy() {
    let state = test_state();
    let app = super::layers(
        Router::new().route("/pending", get(std::future::pending::<Response>)),
        state.clone(),
    );
    let response = app
        .oneshot(
            Request::builder()
                .uri("/pending")
                .header("x-request-id", "untrusted")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(response.headers()["referrer-policy"], "no-referrer");
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    assert_eq!(response.headers()["x-frame-options"], "DENY");
    assert_eq!(
        response.headers()[header::CONTENT_SECURITY_POLICY],
        "default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
    );
    assert_eq!(
        Uuid::parse_str(response.headers()["x-request-id"].to_str().unwrap())
            .unwrap()
            .get_version_num(),
        7
    );
    let bytes = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
        serde_json::json!({"code":"unavailable"})
    );
    assert_eq!(state.metrics.requests.get(), 1);
}

fn test_state() -> State {
    // Tested routes never invoke these adapters. The lazy pool opens no socket.
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://unused:unused@127.0.0.1:1/unused")
        .unwrap();
    let db = Arc::new(infrastructure::postgres::Database::new(pool, &[17; 32]).unwrap());
    let secrets = Arc::new(infrastructure::system::SystemSecrets);
    let ids = Arc::new(infrastructure::system::SystemIds);
    let mail = Arc::new(
        infrastructure::smtp::SmtpMailer::local_capture("127.0.0.1", 1, "http://localhost")
            .unwrap(),
    );
    let operator_auth = application::OperatorAuthentication::new(
        Arc::new(infrastructure::postgres::OperatorIdentity::new(
            db.as_ref().clone(),
            None,
        )),
        Arc::new(infrastructure::smtp::operator::OperatorMailQueue::start(
            mail.clone(),
        )),
        secrets.clone(),
    );
    State::new(
        Arc::new(Authentication::new(db.clone(), mail, secrets.clone())),
        Arc::new(Organizations::new(db.clone(), ids.clone())),
        Arc::new(Projects::new(
            db.clone(),
            ids.clone(),
            Arc::new(infrastructure::system::SystemClock),
        )),
        Arc::new(application::Notifications::new(db.clone())),
        secrets,
        "http://localhost".into(),
        "http://admin.localhost".into(),
        Arc::new(Memberships::new(db.clone())),
        Arc::new(Invitations::new(
            db.clone(),
            ids,
            Arc::new(infrastructure::system::SystemClock),
        )),
        Arc::new(Administration::new(db.clone())),
        Arc::new(application::platform::PlatformAdministration::new(db)),
        Arc::new(operator_auth),
    )
}

#[tokio::test]
async fn every_documented_method_is_mounted_on_the_router() {
    // Inspect the production route table before security normalizes 405 rejections.
    let app = crate::router::routes().with_state(test_state());
    let contract: serde_json::Value = serde_json::from_str(&crate::openapi()).unwrap();
    for (path, item) in contract["paths"].as_object().unwrap() {
        let concrete_path = path
            .split('/')
            .map(|segment| {
                if segment.starts_with('{') {
                    "00000000-0000-0000-0000-000000000001"
                } else {
                    segment
                }
            })
            .collect::<Vec<_>>()
            .join("/");
        // OPTIONS discovers Axum's method table without authenticating or mutating.
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("OPTIONS")
                    .uri(concrete_path)
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED, "{path}");
        let allowed = response.headers()[header::ALLOW].to_str().unwrap();
        for method in item.as_object().unwrap().keys() {
            assert!(
                allowed
                    .split(',')
                    .any(|value| value.trim().eq_ignore_ascii_case(method)),
                "{method} {path}: {allowed}"
            );
        }
    }
    for &path in crate::router::AUTH_ADMISSION_ROUTES {
        assert!(
            contract["paths"][path]["post"].is_object(),
            "AUTH_ADMISSION_ROUTES entry {path} must be a documented POST route"
        );
    }
}

#[tokio::test]
async fn confirmation_pages_render_assets_without_issuing_a_session() {
    let app = crate::router(test_state());
    let expected = include_str!("../pages/authentication.html");
    for path in ["/v1/auth/confirmation", "/v1/admin/auth/confirmation"] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(path)
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/html; charset=utf-8"
        );
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(response.headers()["x-frame-options"], "DENY");
        assert_eq!(
            response.headers()[header::CONTENT_SECURITY_POLICY],
            "default-src 'none'; script-src 'sha256-GWvDRI9iVd1v96j7gJdXiLvhplv/k3iGWsEUWy6C2+E='; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
        );
        let mut cookies = response.headers().get_all(header::SET_COOKIE).iter();
        let csrf = cookie::Cookie::parse(cookies.next().unwrap().to_str().unwrap()).unwrap();
        assert_eq!(csrf.name(), "__Host-csrf", "{path}");
        assert_eq!(csrf.value().len(), 64);
        assert_eq!(csrf.secure(), Some(true));
        assert_eq!(csrf.path(), Some("/"));
        assert_eq!(csrf.domain(), None);
        assert_eq!(csrf.same_site(), Some(cookie::SameSite::Strict));
        assert_ne!(csrf.http_only(), Some(true));
        assert!(cookies.next().is_none(), "{path} issued an extra cookie");
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        assert_eq!(std::str::from_utf8(&body).unwrap(), expected, "{path}");
        assert!(
            expected.contains("<script>location.replace('/sign-in' + location.hash);</script>"),
            "Update CONFIRMATION_CSP sha256 hash when changing pages/authentication.html"
        );
    }
}

#[test]
fn trusted_proxy_parses_single_hosts_and_cidrs_and_rejects_invalid_entries() {
    use crate::TrustedProxy;
    use std::net::IpAddr;

    let host: TrustedProxy = "172.30.0.2".parse().unwrap();
    assert!(host.contains("172.30.0.2".parse::<IpAddr>().unwrap()));
    assert!(!host.contains("172.30.0.3".parse::<IpAddr>().unwrap()));
    assert!(!host.contains("::1".parse::<IpAddr>().unwrap()));

    let cidr: TrustedProxy = "172.30.0.0/28".parse().unwrap();
    assert!(cidr.contains("172.30.0.15".parse::<IpAddr>().unwrap()));
    assert!(!cidr.contains("172.30.0.16".parse::<IpAddr>().unwrap()));

    let v6: TrustedProxy = "fd00::/64".parse().unwrap();
    assert!(v6.contains("fd00::1".parse::<IpAddr>().unwrap()));
    assert!(!v6.contains("fd00:0:0:1::1".parse::<IpAddr>().unwrap()));

    for invalid in [
        "",
        "172.30.0.2/33",
        "fd00::/129",
        "not-an-ip",
        "1.2.3.4/abc",
    ] {
        assert!(invalid.parse::<TrustedProxy>().is_err(), "{invalid}");
    }
}

#[tokio::test]
async fn trusted_proxy_fails_closed_when_client_ip_header_is_missing_ambiguous_or_invalid() {
    let proxy: crate::TrustedProxy = "172.30.0.2/32".parse().unwrap();
    let app = crate::router(test_state().with_trusted_proxies(vec![proxy])).layer(axum::Extension(
        axum::extract::ConnectInfo(std::net::SocketAddr::new(
            std::net::IpAddr::V4(std::net::Ipv4Addr::new(172, 30, 0, 2)),
            44321,
        )),
    ));
    let csrf = "a".repeat(64);
    for (uri, body) in [
        ("/v1/auth/confirm", r#"{"token":"x"}"#),
        ("/v1/organizations", r#"{"name":"Acme"}"#),
    ] {
        for headers in [
            vec![],
            vec!["not-an-ip"],
            vec!["203.0.113.1, 203.0.113.2"],
            vec!["203.0.113.1", "203.0.113.2"],
        ] {
            let mut request = Request::builder()
                .method("POST")
                .uri(uri)
                .header("origin", "http://localhost")
                .header("cookie", format!("__Host-csrf={csrf}"))
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json");
            for value in headers {
                request = request.header("x-client-ip", value);
            }
            let response = app
                .clone()
                .oneshot(request.body(axum::body::Body::from(body)).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE, "{uri}");
        }
    }
}
