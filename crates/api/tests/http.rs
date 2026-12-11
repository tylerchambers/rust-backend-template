#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "Test setup and assertions must fail immediately on unexpected errors"
)]

use application::Secrets;
use application::authentication::LoginProof;
use application::captcha::{
    CaptchaAction, CaptchaChallenge, CaptchaFailure, CaptchaRejection, CaptchaUnavailable,
    CaptchaVerifier, CaptchaWidget,
};
use application::{
    Authentication, Organizations, Projects,
    authentication::{IdentityRepository, LoginMailer},
};
use async_trait::async_trait;
use axum::{body::Body, http::Request};
use domain::Error;
use infrastructure::postgres::Database;
use infrastructure::smtp::operator::{OperatorMailQueue, OperatorMailer};
use std::sync::Arc;
use tower::ServiceExt;
#[derive(Default)]
struct Mail {
    email_change: std::sync::Mutex<Option<(String, String, String)>>,
    operator_code: std::sync::Mutex<Option<(String, String)>>,
    logins: std::sync::Mutex<Vec<String>>,
}
#[async_trait]
impl LoginMailer for Mail {
    async fn send_login(
        &self,
        email: &str,
        _: &application::authentication::EmailChallenge,
        _: application::authentication::LoginAudience,
    ) -> Result<(), Error> {
        self.logins.lock().unwrap().push(email.to_owned());
        Ok(())
    }

    async fn send_email_change(
        &self,
        email: &str,
        challenge: &application::authentication::EmailChallenge,
    ) -> Result<(), Error> {
        *self.email_change.lock().unwrap() = Some((
            email.to_owned(),
            challenge.token.clone(),
            challenge.code.clone(),
        ));
        Ok(())
    }
}

#[async_trait]
impl OperatorMailer for Mail {
    async fn send_operator_code(&self, email: &str, code: &str) -> Result<(), Error> {
        *self.operator_code.lock().unwrap() = Some((email.to_owned(), code.to_owned()));
        Ok(())
    }
}

/// Migrates as the superuser (returned for seeding and assertions) and builds the
/// adapter on the RLS-enforced runtime role, as the server does.
async fn database() -> (sqlx::PgPool, Arc<Database>) {
    let admin = sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    migrate::migrate(&admin).await.unwrap();
    let runtime = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap())
        .await
        .unwrap();
    (admin, Arc::new(Database::new(runtime, &[17; 32]).unwrap()))
}

/// The operator issuer connects as its own role, derived from the runtime URL the
/// same way `bootstrap::operator_issuer_pool` does in production.
fn issuer_pool() -> sqlx::PgPool {
    let options: sqlx::postgres::PgConnectOptions =
        std::env::var("DATABASE_URL").unwrap().parse().unwrap();
    sqlx::PgPool::connect_lazy_with(
        options
            .username("template_operator_issuer")
            .password(&std::env::var("OPERATOR_ISSUER_PASSWORD").unwrap()),
    )
}

/// The token the default fake provider accepts. `test_app` attaches it to any
/// request without one, so ordinary tests exercise behavior behind the CAPTCHA.
/// CAPTCHA tests build their app with `captcha_app` and send tokens explicitly.
const PASSING_CAPTCHA: &str = "test-pass";

/// Deterministic provider: never touches the network.
struct FakeCaptcha {
    outcome: std::sync::Mutex<Result<(), CaptchaFailure>>,
    calls: std::sync::Mutex<Vec<(String, CaptchaAction, Option<std::net::IpAddr>)>>,
}

impl FakeCaptcha {
    fn new(outcome: Result<(), CaptchaFailure>) -> Arc<Self> {
        Arc::new(Self {
            outcome: std::sync::Mutex::new(outcome),
            calls: std::sync::Mutex::default(),
        })
    }
    fn answer(&self, outcome: Result<(), CaptchaFailure>) {
        *self.outcome.lock().unwrap() = outcome;
    }
}

#[async_trait]
impl CaptchaVerifier for FakeCaptcha {
    fn widget(&self) -> CaptchaWidget {
        CaptchaWidget::Hcaptcha {
            site_key: "fake-site-key".into(),
        }
    }
    async fn verify(&self, challenge: &CaptchaChallenge<'_>) -> Result<(), CaptchaFailure> {
        self.calls.lock().unwrap().push((
            challenge.token.to_owned(),
            challenge.action,
            challenge.remote_ip,
        ));
        if challenge.token != PASSING_CAPTCHA {
            return Err(CaptchaRejection::Invalid.into());
        }
        *self.outcome.lock().unwrap()
    }
}

fn test_app(db: &Arc<Database>) -> axum::Router {
    test_app_with_mail(db, Arc::new(Mail::default()))
}

fn test_state(db: &Arc<Database>, mail: Arc<Mail>) -> api::State {
    test_state_with_captcha(db, mail, FakeCaptcha::new(Ok(())))
}

fn test_state_with_captcha(
    db: &Arc<Database>,
    mail: Arc<Mail>,
    captcha: Arc<dyn CaptchaVerifier>,
) -> api::State {
    let secrets = Arc::new(infrastructure::system::SystemSecrets);
    let operator_auth = application::OperatorAuthentication::new(
        Arc::new(infrastructure::postgres::OperatorIdentity::new(
            db.as_ref().clone(),
            Some(issuer_pool()),
        )),
        Arc::new(OperatorMailQueue::start(mail.clone())),
        secrets.clone(),
    );
    api::State::new(
        Arc::new(Authentication::new(db.clone(), mail, secrets.clone())),
        Arc::new(Organizations::new(
            db.clone(),
            std::sync::Arc::new(infrastructure::system::SystemIds),
        )),
        Arc::new(Projects::new(
            db.clone(),
            std::sync::Arc::new(infrastructure::system::SystemIds),
            std::sync::Arc::new(infrastructure::system::SystemClock),
        )),
        Arc::new(application::Notifications::new(db.clone())),
        secrets,
        "http://localhost:58039".into(),
        "http://admin.localhost:58039".into(),
        Arc::new(application::memberships::Memberships::new(db.clone())),
        Arc::new(application::invitations::Invitations::new(
            db.clone(),
            std::sync::Arc::new(infrastructure::system::SystemIds),
            std::sync::Arc::new(infrastructure::system::SystemClock),
        )),
        Arc::new(application::administration::Administration::new(db.clone())),
        Arc::new(application::platform::PlatformAdministration::new(
            db.clone(),
        )),
        Arc::new(operator_auth),
        Arc::new(application::HumanVerification::new(captcha)),
    )
}

fn with_unique_peer(router: axum::Router) -> axum::Router {
    router.layer(axum::Extension(axum::extract::ConnectInfo(
        std::net::SocketAddr::new(
            std::net::IpAddr::V6(std::net::Ipv6Addr::from(uuid::Uuid::now_v7().as_u128())),
            1234,
        ),
    )))
}

fn test_app_with_mail(db: &Arc<Database>, mail: Arc<Mail>) -> axum::Router {
    with_passing_captcha(with_unique_peer(api::router(test_state(db, mail))))
}

fn with_passing_captcha(router: axum::Router) -> axum::Router {
    router.layer(axum::middleware::map_request(
        |mut request: Request<Body>| async move {
            if !request.headers().contains_key("x-captcha-token") {
                request
                    .headers_mut()
                    .insert("x-captcha-token", PASSING_CAPTCHA.parse().unwrap());
            }
            request
        },
    ))
}

/// An app with no default token, so each request shows its own CAPTCHA outcome.
fn captcha_app(
    db: &Arc<Database>,
    mail: Arc<Mail>,
    captcha: Arc<dyn CaptchaVerifier>,
) -> axum::Router {
    with_unique_peer(api::router(test_state_with_captcha(db, mail, captcha)))
}

#[tokio::test]
async fn customer_and_operator_mutations_require_their_own_exact_origin() {
    let (_, db) = database().await;
    let app = test_app(&db);
    let csrf = "a".repeat(64);
    let email = format!("{}@example.test", uuid::Uuid::now_v7());
    let customer = "http://localhost:58039";
    let admin = "http://admin.localhost:58039";
    for (base, own, other, wrong_port) in [
        ("/v1/auth", customer, admin, "http://localhost:58040"),
        (
            "/v1/admin/auth",
            admin,
            customer,
            "http://admin.localhost:58040",
        ),
    ] {
        for (action, json, allowed_status) in [
            ("request", serde_json::json!({"email":email}), 202),
            (
                "confirm",
                serde_json::json!({"email":email,"code":"bad"}),
                400,
            ),
            ("logout", serde_json::Value::Null, 401),
        ] {
            let uri = format!("{base}/{action}");
            for (origin, expected) in [
                (Some(other), 403),
                (Some(wrong_port), 403),
                (None, 403),
                (Some(own), allowed_status),
            ] {
                let mut request = Request::post(uri.as_str())
                    .header("cookie", format!("__Host-csrf={csrf}"))
                    .header("x-csrf-token", &csrf)
                    .header("content-type", "application/json");
                if let Some(origin) = origin {
                    request = request.header("origin", origin);
                }
                let response = app
                    .clone()
                    .oneshot(request.body(Body::from(json.to_string())).unwrap())
                    .await
                    .unwrap();
                assert_eq!(response.status(), expected, "{uri} {origin:?}");
            }
        }
    }
}

#[tokio::test]
async fn sessions_report_sign_in_devices_and_only_use_the_admitted_source_for_country() {
    let (_, db) = database().await;
    let countries = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/GeoIP2-Country-Test.mmdb");
    let lookup = Arc::new(infrastructure::system::MaxMindCountryLookup::open(&countries).unwrap());
    let app = api::router(
        test_state(&db, Arc::new(Mail::default()))
            .with_trusted_proxies(vec!["172.30.0.2/32".parse().unwrap()])
            .with_session_countries(lookup),
    );
    let email = format!("{}@example.test", uuid::Uuid::now_v7());
    let csrf = "a".repeat(64);
    let mut cookie = String::new();
    for (peer, agent) in [
        (
            "172.30.0.2:1234",
            "Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) Version/17.0 Mobile Safari/604.1",
        ),
        ("127.0.0.1:4321", "Custom private client ID"),
    ] {
        let (challenge, _) = db
            .issue_login(&email, &infrastructure::system::SystemSecrets)
            .await
            .unwrap();
        let body = if cookie.is_empty() {
            serde_json::json!({"token":challenge.token})
        } else {
            serde_json::json!({"email":email.to_ascii_uppercase(),"code":challenge.code})
        };
        let login = app
            .clone()
            .oneshot(
                Request::post("/v1/auth/confirm")
                    .extension(axum::extract::ConnectInfo(
                        peer.parse::<std::net::SocketAddr>().unwrap(),
                    ))
                    .header("origin", "http://localhost:58039")
                    .header("content-type", "application/json")
                    .header("cookie", format!("__Host-csrf={csrf}"))
                    .header("x-csrf-token", &csrf)
                    .header("user-agent", agent)
                    .header("x-client-ip", "2001:218::42")
                    .header("x-forwarded-for", "2001:220::1")
                    .header("cf-ipcountry", "US")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(login.status(), 200);
        cookie = login.headers()["set-cookie"]
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned();
    }
    let page = app
        .oneshot(
            Request::get("/v1/auth/sessions")
                .header("cookie", cookie)
                .header("user-agent", "Firefox/130.0")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(page.status(), 200);
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&axum::body::to_bytes(page.into_body(), 4096).await.unwrap())
            .unwrap();
    assert_eq!(rows.len(), 2);
    let current = rows.iter().find(|row| row["is_current"] == true).unwrap();
    assert_eq!(current["device_label"], "Unknown device");
    assert_eq!(current.get("country_code"), Some(&serde_json::Value::Null));
    let other = rows.iter().find(|row| row["is_current"] == false).unwrap();
    assert_eq!(other["device_label"], "Safari on iPad");
    assert_eq!(other["country_code"], "JP");
}

#[tokio::test]
async fn membership_mutations_preserve_the_last_admin() {
    let (_, db) = database().await;
    let app = test_app(&db);
    let session = infrastructure::system::SystemSecrets.token();
    let login = db
        .issue_login(
            &format!("{}@example.test", uuid::Uuid::now_v7()),
            &infrastructure::system::SystemSecrets,
        )
        .await
        .unwrap()
        .0
        .token;
    let actor = db
        .consume_login(
            LoginProof::Token(&login),
            &session,
            application::authentication::SignInDetails::UNKNOWN,
        )
        .await
        .unwrap();
    let org = Organizations::new(db, Arc::new(infrastructure::system::SystemIds))
        .create(&actor, "Membership mutations".into())
        .await
        .unwrap();
    let member = format!("/v1/organizations/{org}/members/{}", actor.user_id);
    let csrf = "a".repeat(64);
    for (action, body, expected_status) in [
        ("role", Some(r#"{"is_admin":true}"#), 204),
        ("role", Some(r#"{"is_admin":false}"#), 409),
        ("remove", None, 409),
    ] {
        let mut request = Request::post(format!("{member}/{action}"))
            .header("origin", "http://localhost:58039")
            .header(
                "cookie",
                format!("__Host-csrf={csrf}; __Host-session={session}"),
            )
            .header("x-csrf-token", &csrf);
        let body = if let Some(json) = body {
            request = request.header("content-type", "application/json");
            Body::from(json)
        } else {
            Body::empty()
        };
        let response = app
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), expected_status);
    }
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "One ordered integration journey retains shared state and security assertions"
)]
async fn csrf_bootstrap_does_not_authenticate_and_mutations_require_csrf() {
    let (pool, db) = database().await;
    let app = test_app(&db);
    let contract: serde_json::Value = serde_json::from_str(&api::openapi()).unwrap();
    for (method, path, status, code) in [
        ("GET", "/v1/auth/sessions", 401, "unauthenticated"),
        ("POST", "/v1/organizations", 403, "forbidden"),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        assert_eq!(response.headers()["content-type"], "application/json");
        let bytes = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .unwrap();
        let error: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(error, serde_json::json!({"code": code}));
        assert_eq!(
            contract["paths"][path][method.to_lowercase()]["responses"]["default"]["content"]["application/json"]
                ["schema"]["$ref"],
            "#/components/schemas/ErrorBody"
        );
    }
    let session = infrastructure::system::SystemSecrets.token();
    let login = db
        .issue_login(
            &format!("{}@example.test", uuid::Uuid::now_v7()),
            &infrastructure::system::SystemSecrets,
        )
        .await
        .unwrap()
        .0
        .token;
    let admin = db
        .consume_login(
            LoginProof::Token(&login),
            &session,
            application::authentication::SignInDetails::UNKNOWN,
        )
        .await
        .unwrap();
    let org = Organizations::new(db.clone(), Arc::new(infrastructure::system::SystemIds))
        .create(&admin, "Discoverable".into())
        .await
        .unwrap();
    // All sessions share a timestamp: pagination must use unique IDs, not time.
    let mut expected = vec![admin.session_id.into_uuid()];
    for index in 0..105 {
        let id = uuid::Uuid::now_v7();
        sqlx::query(
            "INSERT INTO sessions(id,user_id,token_hash,created_at) VALUES($1,$2,$3,'2026-01-01')",
        )
        .bind(id)
        .bind(admin.user_id.into_uuid())
        .bind(infrastructure::postgres::token_hash(&format!(
            "{session}-{index}"
        )))
        .execute(&pool)
        .await
        .unwrap();
        expected.push(id);
    }
    let hidden = expected[1];
    sqlx::query("UPDATE sessions SET created_at='2025-01-01' WHERE id=$1")
        .bind(hidden)
        .execute(&pool)
        .await
        .unwrap();
    let foreign = uuid::Uuid::now_v7();
    sqlx::query("INSERT INTO users(id,email) VALUES($1,$2)")
        .bind(foreign)
        .bind(format!("{foreign}@example.test"))
        .execute(&pool)
        .await
        .unwrap();
    for (index, user, state) in [
        (0, foreign, "live"),
        (1, admin.user_id.into_uuid(), "expired"),
        (2, admin.user_id.into_uuid(), "revoked"),
        (3, admin.user_id.into_uuid(), "idle"),
    ] {
        sqlx::query("INSERT INTO sessions(id,user_id,token_hash,expires_at,revoked_at,last_seen_at) VALUES($1,$2,$3,CASE WHEN $4='expired' THEN clock_timestamp()-interval '1 day' ELSE clock_timestamp()+interval '1 day' END,CASE WHEN $4='revoked' THEN clock_timestamp() END,CASE WHEN $4='idle' THEN clock_timestamp()-interval '1 hour' ELSE clock_timestamp() END)")
            .bind(uuid::Uuid::now_v7()).bind(user)
            .bind(infrastructure::postgres::token_hash(&format!("{session}-excluded-{index}")))
            .bind(state).execute(&pool).await.unwrap();
    }
    let mut collected = Vec::new();
    let mut terminated = false;
    let mut path = "/v1/auth/sessions".to_owned();
    for _ in 0..5 {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(&path)
                    .header("cookie", format!("__Host-session={session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let bytes = axum::body::to_bytes(response.into_body(), 16384)
            .await
            .unwrap();
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
        assert!(rows.len() <= 50, "session pages must remain bounded");
        if rows.is_empty() {
            terminated = true;
            break;
        }
        for row in &rows {
            let id = uuid::Uuid::parse_str(row["id"].as_str().unwrap()).unwrap();
            assert_eq!(row["is_current"], id == admin.session_id.into_uuid());
            assert!(row["created_at"].as_str().is_some());
            assert!(row["last_seen_at"].as_str().is_some());
            assert!(row["expires_at"].as_str().is_some());
            collected.push(id);
        }
        path = format!(
            "/v1/auth/sessions?after={}",
            rows.last().unwrap()["id"].as_str().unwrap()
        );
    }
    assert!(
        terminated,
        "session traversal must reach an empty terminal page"
    );
    expected.sort_unstable();
    assert_eq!(
        collected, expected,
        "all live sessions exactly once in UUID order"
    );
    let csrf = "a".repeat(64);
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/v1/auth/sessions/{hidden}/revoke"))
                .header("origin", "http://localhost:58039")
                .header("x-csrf-token", &csrf)
                .header(
                    "cookie",
                    format!("__Host-csrf={csrf}; __Host-session={session}"),
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 204);
    let revoked: bool =
        sqlx::query_scalar("SELECT revoked_at IS NOT NULL FROM sessions WHERE id=$1")
            .bind(hidden)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(revoked);
    for path in [
        "/v1/organizations".to_string(),
        format!("/v1/organizations/{org}/members"),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(&path)
                    .header("x-request-id", "untrusted-client-id")
                    .header("cookie", format!("__Host-session={session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 200, "discovery route {path}");
        let request_id = response.headers()["x-request-id"].to_str().unwrap();
        assert_ne!(request_id, "untrusted-client-id");
        assert_eq!(
            uuid::Uuid::parse_str(request_id).unwrap().get_version_num(),
            7
        );
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_eq!(response.headers()["referrer-policy"], "no-referrer");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
        let body = axum::body::to_bytes(response.into_body(), 16384)
            .await
            .unwrap();
        let rows: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(rows.as_array().unwrap().len(), 1);
        assert_eq!(rows[0]["is_admin"], true);
    }
    let org_detail = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/v1/organizations/{org}"))
                .header("cookie", format!("__Host-session={session}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(org_detail.status(), 200);
    let org_body = axum::body::to_bytes(org_detail.into_body(), 4096)
        .await
        .unwrap();
    let org_json: serde_json::Value = serde_json::from_slice(&org_body).unwrap();
    assert_eq!(
        org_json,
        serde_json::json!({"id": org.into_uuid(), "name": "Discoverable", "is_admin": true, "can_leave": false})
    );
    let missing_org = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/v1/organizations/{}", uuid::Uuid::now_v7()))
                .header("cookie", format!("__Host-session={session}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing_org.status(), 403);
    for cookies in [
        vec![format!(
            "__Host-session={session}; __Host-session={session}"
        )],
        vec![
            format!("__Host-session={session}"),
            format!("__Host-session={session}"),
        ],
    ] {
        let mut request = Request::builder().uri("/v1/auth/sessions");
        for value in cookies {
            request = request.header("cookie", value);
        }
        assert_eq!(
            app.clone()
                .oneshot(request.body(Body::empty()).unwrap())
                .await
                .unwrap()
                .status(),
            401,
            "ambiguous session cookies must not authenticate"
        );
    }
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/auth/csrf")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 204);
    let cookie = response
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(cookie.starts_with("__Host-csrf="));
    assert!(!cookie.contains("session="));
    let csrf = cookie
        .split(';')
        .next()
        .unwrap()
        .strip_prefix("__Host-csrf=")
        .unwrap();
    for (origin, token) in [
        ("https://foreign.example", csrf),
        ("http://localhost:58039", "incorrect"),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/confirm")
                    .header("origin", origin)
                    .header("x-csrf-token", token)
                    .header("cookie", format!("__Host-csrf={csrf}"))
                    .header("content-type", "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 403);
    }
    for ambiguous in ["origin", "x-csrf-token", "cookie"] {
        let mut request = Request::builder()
            .method("POST")
            .uri("/v1/auth/logout")
            .header("origin", "http://localhost:58039")
            .header("x-csrf-token", csrf)
            .header(
                "cookie",
                format!("__Host-csrf={csrf}; __Host-session={session}"),
            );
        request = request.header(
            ambiguous,
            match ambiguous {
                "origin" => "http://localhost:58039".to_owned(),
                "x-csrf-token" => csrf.to_owned(),
                _ => format!("__Host-csrf={csrf}"),
            },
        );
        assert_eq!(
            app.clone()
                .oneshot(request.body(Body::empty()).unwrap())
                .await
                .unwrap()
                .status(),
            403
        );
    }
    let malformed = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/auth/confirm")
                .header("content-type", "application/json")
                .header("origin", "http://localhost:58039")
                .header("cookie", format!("__Host-csrf={csrf}"))
                .header("x-csrf-token", csrf)
                .body(Body::from("{"))
                .unwrap(),
        )
        .await
        .unwrap();
    let body = axum::body::to_bytes(malformed.into_body(), 4096)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&body).unwrap()["code"],
        "invalid_input"
    );
    // Distinct mailboxes still consume the same trusted socket budget.
    for _ in 0..60 {
        let response = app.clone().oneshot(Request::builder().method("POST")
            .uri("/v1/auth/request").header("content-type", "application/json")
            .header("origin", "http://localhost:58039").header("cookie", format!("__Host-csrf={csrf}"))
            .header("x-csrf-token", csrf).header("x-forwarded-for", uuid::Uuid::now_v7().to_string())
            .body(Body::from(serde_json::json!({"email":format!("{}@example.test",uuid::Uuid::now_v7())}).to_string())).unwrap()).await.unwrap();
        assert_eq!(response.status(), 202);
    }
    let mut limited = false;
    for _ in 0..125 {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/auth/confirm")
                    .header("content-type", "application/json")
                    .header("origin", "http://localhost:58039")
                    .header("cookie", format!("__Host-csrf={csrf}"))
                    .header("x-csrf-token", csrf)
                    .header("x-forwarded-for", uuid::Uuid::now_v7().to_string())
                    .header("x-client-ip", "203.0.113.99")
                    .body(Body::from(
                        serde_json::json!({"token":"f".repeat(64)}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        if response.status() == 429 {
            limited = true;
            break;
        }
        assert_eq!(response.status(), 401);
    }
    assert!(
        limited,
        "confirmation guessing must be limited by socket IP, not forwarded headers"
    );
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/auth/confirm")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"token":"invalid"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 403);
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/organizations/00000000-0000-0000-0000-000000000001/projects")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 401);
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/metrics/http")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let body = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let metrics = std::str::from_utf8(&body).unwrap();
    assert!(metrics.contains("# TYPE http_request_duration_seconds histogram"));
    assert!(metrics.contains("http_request_duration_seconds_bucket{le=\"+Inf\"}"));
    assert!(metrics.ends_with("# EOF\n"));
    assert!(metrics.contains("http_request_duration_seconds_sum "));
    assert!(metrics.contains("authentication_rate_limited_total 1"));
    let post_request = |path: &str| {
        Request::builder()
            .method("POST")
            .uri(path)
            .header("origin", "http://localhost:58039")
            .header(
                "cookie",
                format!("__Host-csrf={csrf}; __Host-session={session}"),
            )
            .header("x-csrf-token", csrf)
            .header("content-type", "application/json")
            .body(Body::from("{}"))
            .unwrap()
    };
    for (path, origin) in [
        ("/v1/auth/request", "http://localhost:58039"),
        ("/v1/me/email/request", "http://localhost:58039"),
        ("/v1/me/email/confirm", "http://localhost:58039"),
        ("/v1/admin/auth/request", "http://admin.localhost:58039"),
        ("/v1/admin/auth/confirm", "http://admin.localhost:58039"),
    ] {
        let request = Request::builder()
            .method("POST")
            .uri(path)
            .header("origin", origin)
            .header(
                "cookie",
                format!("__Host-csrf={csrf}; __Host-session={session}"),
            )
            .header("x-csrf-token", csrf)
            .header("content-type", "application/json")
            .body(Body::from("{}"))
            .unwrap();
        let limited = app.clone().oneshot(request).await.unwrap();
        assert_eq!(limited.status(), 429, "{path} must share socket admission");
    }
    // Hold the rotated response in the test instead of delivering its cookie to
    // the browser; logout still arrives with the original cookie.
    let rotated = app
        .clone()
        .oneshot(post_request("/v1/auth/sessions/rotate"))
        .await
        .unwrap();
    assert_eq!(rotated.status(), 204);
    let replacement = rotated
        .headers()
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    let replay = || {
        Request::builder()
            .uri("/v1/auth/sessions")
            .header("cookie", replacement)
            .body(Body::empty())
            .unwrap()
    };
    assert_eq!(
        app.clone().oneshot(replay()).await.unwrap().status(),
        200,
        "live no-logout control"
    );
    assert_eq!(
        app.clone()
            .oneshot(post_request("/v1/auth/logout"))
            .await
            .unwrap()
            .status(),
        204
    );
    assert_eq!(
        app.oneshot(replay()).await.unwrap().status(),
        401,
        "delayed replacement cookie survived logout"
    );
}

#[tokio::test]
async fn trusted_proxy_isolates_client_admission_buckets() {
    let (_, db) = database().await;
    let state = test_state(&db, Arc::new(Mail::default()));
    let proxy_ip = std::net::IpAddr::V6(std::net::Ipv6Addr::from(uuid::Uuid::now_v7().as_u128()));
    let state = state.with_trusted_proxies(vec![proxy_ip.to_string().parse().unwrap()]);
    let app = api::router(state).layer(axum::Extension(axum::extract::ConnectInfo(
        std::net::SocketAddr::new(proxy_ip, 50000),
    )));

    let csrf = "b".repeat(64);
    let client_a = std::net::IpAddr::V6(std::net::Ipv6Addr::from(uuid::Uuid::now_v7().as_u128()));
    let client_b = std::net::IpAddr::V6(std::net::Ipv6Addr::from(uuid::Uuid::now_v7().as_u128()));
    let confirm = |client: std::net::IpAddr| {
        Request::builder()
            .method("POST")
            .uri("/v1/auth/confirm")
            .header("origin", "http://localhost:58039")
            .header("cookie", format!("__Host-csrf={csrf}"))
            .header("x-csrf-token", &csrf)
            .header("x-client-ip", client.to_string())
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({"token":"e".repeat(64)}).to_string(),
            ))
            .unwrap()
    };
    for _ in 0..120 {
        let response = app.clone().oneshot(confirm(client_a)).await.unwrap();
        assert_eq!(response.status(), 401);
    }
    assert_eq!(
        app.clone()
            .oneshot(confirm(client_a))
            .await
            .unwrap()
            .status(),
        429
    );
    assert_eq!(
        app.oneshot(confirm(client_b)).await.unwrap().status(),
        401,
        "exhausting one client's bucket behind a trusted proxy must not rate-limit another client"
    );
}

#[tokio::test]
async fn revoke_all_and_self_revoke_clear_session_cookie() {
    let (_, db) = database().await;
    let app = test_app(&db);
    let csrf = "b".repeat(64);
    let email = format!("{}@example.test", uuid::Uuid::now_v7());
    let mut sessions = Vec::new();
    for _ in 0..3 {
        let token = infrastructure::system::SystemSecrets.token();
        let link = db
            .issue_login(&email, &infrastructure::system::SystemSecrets)
            .await
            .unwrap()
            .0
            .token;
        sessions.push((
            db.consume_login(
                LoginProof::Token(&link),
                &token,
                application::authentication::SignInDetails::UNKNOWN,
            )
            .await
            .unwrap(),
            token,
        ));
    }
    let post = |uri: String, token: &str| {
        Request::builder()
            .method("POST")
            .uri(uri)
            .header("origin", "http://localhost:58039")
            .header(
                "cookie",
                format!("__Host-csrf={csrf}; __Host-session={token}"),
            )
            .header("x-csrf-token", &csrf)
            .body(Body::empty())
            .unwrap()
    };

    let sibling_revoke = app
        .clone()
        .oneshot(post(
            format!("/v1/auth/sessions/{}/revoke", sessions[1].0.session_id),
            &sessions[0].1,
        ))
        .await
        .unwrap();
    assert_eq!(sibling_revoke.status(), 204);
    assert!(sibling_revoke.headers().get("set-cookie").is_none());

    let self_revoke = app
        .clone()
        .oneshot(post(
            format!("/v1/auth/sessions/{}/revoke", sessions[0].0.session_id),
            &sessions[0].1,
        ))
        .await
        .unwrap();
    assert_eq!(self_revoke.status(), 204);
    assert!(
        self_revoke.headers()["set-cookie"]
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );

    let revoke_all = app
        .oneshot(post("/v1/auth/sessions/revoke-all".into(), &sessions[2].1))
        .await
        .unwrap();
    assert_eq!(revoke_all.status(), 204);
    assert!(
        revoke_all.headers()["set-cookie"]
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );
}

#[tokio::test]
async fn mutating_endpoints_enforce_source_and_invitation_rate_limits() {
    let (_, db) = database().await;
    let app = test_app(&db);
    let session = infrastructure::system::SystemSecrets.token();
    let login = db
        .issue_login(
            &format!("{}@example.test", uuid::Uuid::now_v7()),
            &infrastructure::system::SystemSecrets,
        )
        .await
        .unwrap()
        .0
        .token;
    let admin = db
        .consume_login(
            LoginProof::Token(&login),
            &session,
            application::authentication::SignInDetails::UNKNOWN,
        )
        .await
        .unwrap();
    let org = Organizations::new(db, Arc::new(infrastructure::system::SystemIds))
        .create(&admin, "Rate limits".into())
        .await
        .unwrap();
    let csrf = "c".repeat(64);
    let invite_uri = format!("/v1/organizations/{org}/invitations");
    let recipient = format!("{}@example.test", uuid::Uuid::now_v7());
    let invite_request = || {
        Request::builder()
            .method("POST")
            .uri(&invite_uri)
            .header("origin", "http://localhost:58039")
            .header(
                "cookie",
                format!("__Host-csrf={csrf}; __Host-session={session}"),
            )
            .header("x-csrf-token", &csrf)
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({"email": recipient, "is_admin": false}).to_string(),
            ))
            .unwrap()
    };
    for _ in 0..5 {
        assert_eq!(
            app.clone()
                .oneshot(invite_request())
                .await
                .unwrap()
                .status(),
            201
        );
    }
    let limited_invite = app.clone().oneshot(invite_request()).await.unwrap();
    assert_eq!(limited_invite.status(), 429);
    let bytes = axum::body::to_bytes(limited_invite.into_body(), 1024)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
        serde_json::json!({"code": "rate_limited"})
    );

    // Exhaust the remaining per-source write budget (300 total; 6 requests used above).
    let unauthenticated_write = || {
        Request::builder()
            .method("POST")
            .uri("/v1/organizations")
            .header("origin", "http://localhost:58039")
            .header("cookie", format!("__Host-csrf={csrf}"))
            .header("x-csrf-token", &csrf)
            .header("content-type", "application/json")
            .body(Body::from(r#"{"name":"Flood"}"#))
            .unwrap()
    };
    for _ in 0..294 {
        assert_eq!(
            app.clone()
                .oneshot(unauthenticated_write())
                .await
                .unwrap()
                .status(),
            401
        );
    }
    let limited_write = app.clone().oneshot(unauthenticated_write()).await.unwrap();
    assert_eq!(limited_write.status(), 429);
    assert_lifecycle_admission_buckets(&app, &csrf).await;
}

async fn assert_lifecycle_admission_buckets(app: &axum::Router, csrf: &str) {
    // A full write-source bucket does not block customer/operator sign-in or email-proof routes.
    for (method, path, origin, body, expected) in [
        (
            "POST",
            "/v1/auth/confirm",
            "http://localhost:58039",
            r#"{"token":"invalid"}"#,
            401,
        ),
        (
            "POST",
            "/v1/me/email/request",
            "http://localhost:58039",
            r#"{"email":"test@example.test"}"#,
            401,
        ),
        (
            "POST",
            "/v1/me/email/confirm",
            "http://localhost:58039",
            r#"{"token":"invalid"}"#,
            401,
        ),
        (
            "POST",
            "/v1/admin/auth/request",
            "http://admin.localhost:58039",
            r#"{"email":"test@example.test"}"#,
            202,
        ),
        (
            "POST",
            "/v1/admin/auth/confirm",
            "http://admin.localhost:58039",
            r#"{"email":"test@example.test","code":"000000"}"#,
            401,
        ),
        ("DELETE", "/v1/me", "http://localhost:58039", "", 429),
        (
            "POST",
            "/v1/organizations/00000000-0000-0000-0000-000000000001/leave",
            "http://localhost:58039",
            "",
            429,
        ),
    ] {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("origin", origin)
            .header("cookie", format!("__Host-csrf={csrf}"))
            .header("x-csrf-token", csrf)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .unwrap();
        assert_eq!(
            app.clone().oneshot(request).await.unwrap().status(),
            expected,
            "{path}"
        );
    }
}

async fn assert_email_change_state(app: &axum::Router, session: &str, email: Option<&str>) {
    let response = app
        .clone()
        .oneshot(
            Request::get("/v1/me/email")
                .header("cookie", format!("__Host-session={session}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let body = axum::body::to_bytes(response.into_body(), 4096)
        .await
        .unwrap();
    let state: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let expected = email.map(|email| {
        let expiry = state["pending"]["expires_at"].as_str().unwrap();
        assert!(expiry.parse::<jiff::Timestamp>().is_ok());
        serde_json::json!({"email": email, "expires_at": expiry, "requested_in_this_session": true})
    });
    assert_eq!(state, serde_json::json!({"pending": expected}));
}

fn assert_session_cookie_cleared(response: &axum::response::Response) {
    assert!(
        response.headers()["set-cookie"]
            .to_str()
            .unwrap()
            .contains("__Host-session=;")
    );
}

#[tokio::test]
async fn verified_email_change_keeps_the_session_cookie_and_deletion_clears_it() {
    let (_, db) = database().await;
    let mail = Arc::new(Mail::default());
    let app = test_app_with_mail(&db, mail.clone());
    let csrf = "d".repeat(64);
    let secret = infrastructure::system::SystemSecrets;
    let old_email = format!("{}@example.test", uuid::Uuid::now_v7());
    let new_email = format!("{}@example.test", uuid::Uuid::now_v7());
    let session = secret.token();
    let login = db.issue_login(&old_email, &secret).await.unwrap().0.token;
    let actor = db
        .consume_login(
            LoginProof::Token(&login),
            &session,
            application::authentication::SignInDetails::UNKNOWN,
        )
        .await
        .unwrap();
    let request = |method: &str, path: &str, session: &str, body: Body| {
        Request::builder()
            .method(method)
            .uri(path)
            .header("origin", "http://localhost:58039")
            .header(
                "cookie",
                format!("__Host-csrf={csrf}; __Host-session={session}"),
            )
            .header("x-csrf-token", &csrf)
            .header("content-type", "application/json")
            .body(body)
            .unwrap()
    };
    assert_email_change_state(&app, &session, None).await;
    for expected in [202, 409] {
        let issued = app
            .clone()
            .oneshot(request(
                "POST",
                "/v1/me/email/request",
                &session,
                Body::from(serde_json::json!({"email": new_email}).to_string()),
            ))
            .await
            .unwrap();
        assert_eq!(issued.status(), expected);
    }
    assert_email_change_state(&app, &session, Some(&new_email)).await;
    let (recipient, proof, _) = mail.email_change.lock().unwrap().take().unwrap();
    assert_eq!(recipient, new_email);
    assert_eq!(db.current_account(&session).await.unwrap().email, old_email);
    let confirmed = app
        .clone()
        .oneshot(request(
            "POST",
            "/v1/me/email/confirm",
            &session,
            Body::from(serde_json::json!({"token": proof}).to_string()),
        ))
        .await
        .unwrap();
    assert_eq!(confirmed.status(), 204);
    assert!(!confirmed.headers().contains_key("set-cookie"));
    let current = db.current_account(&session).await.unwrap();
    assert_eq!(current.user_id, actor.user_id);
    assert_eq!(current.email, new_email);
    assert_email_change_state(&app, &session, None).await;
    let deleted = app
        .oneshot(request("DELETE", "/v1/me", &session, Body::empty()))
        .await
        .unwrap();
    assert_eq!(deleted.status(), 204);
    assert_session_cookie_cleared(&deleted);
    assert!(matches!(
        db.current_account(&session).await,
        Err(Error::Unauthenticated)
    ));
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "One ordered HTTP journey retains cookies and notification state across assertions"
)]
async fn notification_routes_expose_read_and_dismiss_state() {
    let (_, db) = database().await;
    let app = test_app(&db);
    let session = infrastructure::system::SystemSecrets.token();
    let login = db
        .issue_login(
            &format!("{}@example.test", uuid::Uuid::now_v7()),
            &infrastructure::system::SystemSecrets,
        )
        .await
        .unwrap()
        .0
        .token;
    let actor = db
        .consume_login(
            LoginProof::Token(&login),
            &session,
            application::authentication::SignInDetails::UNKNOWN,
        )
        .await
        .unwrap();
    let org = Organizations::new(db.clone(), Arc::new(infrastructure::system::SystemIds))
        .create(&actor, "Notification HTTP".into())
        .await
        .unwrap();
    Projects::new(
        db,
        Arc::new(infrastructure::system::SystemIds),
        Arc::new(infrastructure::system::SystemClock),
    )
    .create(&actor, org, "Apollo".into())
    .await
    .unwrap();

    let base = "/v1/me/notifications";
    let response = app
        .clone()
        .oneshot(
            Request::get(base)
                .header("cookie", format!("__Host-session={session}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let bytes = axum::body::to_bytes(response.into_body(), 16_384)
        .await
        .unwrap();
    let page: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(page[0]["kind"], "project.created");
    assert_eq!(page[0]["audience"], "organization");
    assert_eq!(page[0]["state"], "unread");
    assert_eq!(
        page[0]["payload"],
        serde_json::json!({"project_name":"Apollo"})
    );
    let notification = page[0]["id"].as_str().unwrap();
    let time = page[0]["occurred_at"].as_str().unwrap();
    for (after, status) in [
        (format!("{time}%2C{notification}"), 200),
        (format!("invalid%2C{notification}"), 400),
        (format!("{time}%2Cmissing-id"), 400),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::get(format!("{base}?after={after}"))
                    .header("cookie", format!("__Host-session={session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        if status == 200 {
            let body = axum::body::to_bytes(response.into_body(), 4096)
                .await
                .unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
                serde_json::json!([])
            );
        }
    }

    let csrf = "n".repeat(64);
    let mutate = |action: &str| {
        Request::post(format!("{base}/{notification}/{action}"))
            .header("origin", "http://localhost:58039")
            .header(
                "cookie",
                format!("__Host-csrf={csrf}; __Host-session={session}"),
            )
            .header("x-csrf-token", &csrf)
            .body(Body::empty())
            .unwrap()
    };
    assert_eq!(
        app.clone().oneshot(mutate("read")).await.unwrap().status(),
        204
    );
    let count = app
        .clone()
        .oneshot(
            Request::get(format!("{base}/active-count"))
                .header("cookie", format!("__Host-session={session}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(count.into_body(), 1024).await.unwrap();
    let count: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(count, serde_json::json!({"count":1}));
    assert_eq!(
        app.clone()
            .oneshot(mutate("dismiss"))
            .await
            .unwrap()
            .status(),
        204
    );
    assert_eq!(
        app.clone().oneshot(mutate("read")).await.unwrap().status(),
        409
    );
    let remaining = app
        .clone()
        .oneshot(
            Request::get(base)
                .header("cookie", format!("__Host-session={session}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(remaining.into_body(), 1024)
        .await
        .unwrap();
    let page: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(page, serde_json::json!([]));
    let dismissed = app
        .oneshot(
            Request::get(format!("{base}?filter=dismissed"))
                .header("cookie", format!("__Host-session={session}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(dismissed.into_body(), 4096)
        .await
        .unwrap();
    let page: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(page.as_array().unwrap().len(), 1);
    assert_eq!(page[0]["state"], "dismissed");
    assert_eq!(page[0]["organization_name"], "Notification HTTP");
}

#[tokio::test]
async fn confirmation_requires_exactly_one_complete_proof_and_six_ascii_digits() {
    let (_, db) = database().await;
    let app = test_app(&db);
    let csrf = "e".repeat(64);
    let email = format!("{}@example.test", uuid::Uuid::now_v7());
    let (challenge, _) = db
        .issue_login(&email, &infrastructure::system::SystemSecrets)
        .await
        .unwrap();
    for (body, expected) in [
        (
            serde_json::json!({"token":challenge.token, "email":email, "code":challenge.code}),
            422,
        ),
        (serde_json::json!({"token":challenge.token, "extra":1}), 422),
        (serde_json::json!({"code":challenge.code}), 422),
        (serde_json::json!({"email":email}), 422),
        (serde_json::json!({"email":email, "code":123_456}), 422),
        (
            serde_json::json!({"email":email, "code":"１２３４５６"}),
            400,
        ),
        (serde_json::json!({"email":email, "code":"12345"}), 400),
        (serde_json::json!({"email":"@", "code":challenge.code}), 400),
        (
            serde_json::json!({"email":email, "code":challenge.code}),
            200,
        ),
        (serde_json::json!({"token":challenge.token}), 401),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::post("/v1/auth/confirm")
                    .header("origin", "http://localhost:58039")
                    .header("content-type", "application/json")
                    .header("cookie", format!("__Host-csrf={csrf}"))
                    .header("x-csrf-token", &csrf)
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), expected);
        assert_eq!(
            response.headers().contains_key("set-cookie"),
            expected == 200
        );
    }
}

async fn pending_email_change(
    app: &axum::Router,
    mail: &Mail,
    session: &str,
) -> (String, String, String) {
    let email = format!("{}@example.test", uuid::Uuid::now_v7());
    let response = app
        .clone()
        .oneshot(protected_post(
            "/v1/me/email/request",
            Some(session),
            None,
            &serde_json::json!({"email": email}),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), 202);
    let challenge = mail.email_change.lock().unwrap().take().unwrap();
    assert_eq!(challenge.0, email);
    challenge
}

#[tokio::test]
async fn email_change_requires_exactly_one_proof_and_accepts_the_mailed_code() {
    let (_, db) = database().await;
    let mail = Arc::new(Mail::default());
    let app = test_app_with_mail(&db, mail.clone());
    let (session, _) = signed_in(&db).await;
    let (email, token, code) = pending_email_change(&app, &mail, &session).await;
    for (body, expected) in [
        (serde_json::json!({}), 422),
        (serde_json::json!([token]), 422),
        (serde_json::json!([code]), 422),
        (serde_json::json!({"token":token, "code":code}), 422),
        (serde_json::json!({"token":token, "extra":true}), 422),
        (serde_json::json!({"email":email, "code":code}), 422),
        (serde_json::json!({"code":123_456}), 422),
        (serde_json::json!({"code":"１２３４５６"}), 400),
        (serde_json::json!({"code":"12345"}), 400),
        (serde_json::json!({"code":"1234567"}), 400),
        (serde_json::json!({"code":"12345a"}), 400),
        (serde_json::json!({"token":"A".repeat(64)}), 400),
        (serde_json::json!({"token":"a".repeat(63)}), 400),
    ] {
        let response = app
            .clone()
            .oneshot(protected_post(
                "/v1/me/email/confirm",
                Some(&session),
                None,
                &body,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), expected);
        assert!(!response.headers().contains_key("set-cookie"));
    }
    assert_email_change_state(&app, &session, Some(&email)).await;
    let confirmed = app
        .oneshot(protected_post(
            "/v1/me/email/confirm",
            Some(&session),
            None,
            &serde_json::json!({"code":code}),
        ))
        .await
        .unwrap();
    assert_eq!(confirmed.status(), 204);
    assert!(!confirmed.headers().contains_key("set-cookie"));
    assert_eq!(db.current_account(&session).await.unwrap().email, email);
}

#[tokio::test]
async fn email_change_link_and_code_share_five_confirmation_attempts() {
    let (_, db) = database().await;
    let mail = Arc::new(Mail::default());
    let app = test_app_with_mail(&db, mail.clone());
    let (session, _) = signed_in(&db).await;
    let (email, token, code) = pending_email_change(&app, &mail, &session).await;
    let wrong_code = if code == "000000" { "000001" } else { "000000" };
    for _ in 0..5 {
        let rejected = app
            .clone()
            .oneshot(protected_post(
                "/v1/me/email/confirm",
                Some(&session),
                None,
                &serde_json::json!({"code":wrong_code}),
            ))
            .await
            .unwrap();
        assert_eq!(rejected.status(), 400);
        assert_eq!(error_code(rejected).await, "invalid_input");
    }
    let limited = app
        .clone()
        .oneshot(protected_post(
            "/v1/me/email/confirm",
            Some(&session),
            None,
            &serde_json::json!({"token":token}),
        ))
        .await
        .unwrap();
    assert_eq!(limited.status(), 429);
    assert_eq!(error_code(limited).await, "rate_limited");
    assert_email_change_state(&app, &session, Some(&email)).await;
}

async fn error_code(response: axum::response::Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), 1024)
        .await
        .unwrap();
    serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["code"].clone()
}

/// A token header (if any), the provider's answer, and the status and code the client sees.
type CaptchaCase = (
    Option<&'static str>,
    Result<(), CaptchaFailure>,
    u16,
    &'static str,
);

/// Every way a CAPTCHA can fail.
fn captcha_failures() -> Vec<CaptchaCase> {
    vec![
        (None, Ok(()), 400, "captcha_failed"),
        (Some(""), Ok(()), 400, "captcha_failed"),
        (Some("forged"), Ok(()), 400, "captcha_failed"),
        (
            Some(PASSING_CAPTCHA),
            Err(CaptchaRejection::Expired.into()),
            400,
            "captcha_failed",
        ),
        (
            Some(PASSING_CAPTCHA),
            Err(CaptchaRejection::Replayed.into()),
            400,
            "captcha_failed",
        ),
        (
            Some(PASSING_CAPTCHA),
            Err(CaptchaUnavailable.into()),
            503,
            "unavailable",
        ),
    ]
}

fn protected_post(
    uri: &str,
    session: Option<&str>,
    token: Option<&str>,
    body: &serde_json::Value,
) -> Request<Body> {
    let csrf = "e".repeat(64);
    let cookie = session.map_or_else(
        || format!("__Host-csrf={csrf}"),
        |session| format!("__Host-csrf={csrf}; __Host-session={session}"),
    );
    let mut request = Request::post(uri)
        .header("origin", "http://localhost:58039")
        .header("cookie", cookie)
        .header("x-csrf-token", csrf)
        .header("content-type", "application/json");
    if let Some(token) = token {
        request = request.header("x-captcha-token", token);
    }
    request.body(Body::from(body.to_string())).unwrap()
}

async fn signed_in(db: &Database) -> (String, application::Actor) {
    let session = infrastructure::system::SystemSecrets.token();
    let login = db
        .issue_login(
            &format!("{}@example.test", uuid::Uuid::now_v7()),
            &infrastructure::system::SystemSecrets,
        )
        .await
        .unwrap()
        .0
        .token;
    let actor = db
        .consume_login(
            LoginProof::Token(&login),
            &session,
            application::authentication::SignInDetails::UNKNOWN,
        )
        .await
        .unwrap();
    (session, actor)
}

#[tokio::test]
async fn sign_in_email_is_sent_only_after_a_passing_captcha() {
    let (admin, db) = database().await;
    let mail = Arc::new(Mail::default());
    let captcha = FakeCaptcha::new(Ok(()));
    let app = captcha_app(&db, mail.clone(), captcha.clone());
    let email = format!("{}@example.test", uuid::Uuid::now_v7());
    let body = serde_json::json!({ "email": email });
    for (token, outcome, status, code) in captcha_failures() {
        captcha.answer(outcome);
        let response = app
            .clone()
            .oneshot(protected_post("/v1/auth/request", None, token, &body))
            .await
            .unwrap();
        assert_eq!(response.status(), status, "{token:?} {outcome:?}");
        assert_eq!(error_code(response).await, code);
    }
    let issued: i64 = sqlx::query_scalar("SELECT count(*) FROM magic_links WHERE email=$1")
        .bind(&email)
        .fetch_one(&admin)
        .await
        .unwrap();
    assert_eq!(issued, 0, "no challenge may be issued without a pass");
    assert!(mail.logins.lock().unwrap().is_empty());

    captcha.answer(Ok(()));
    let accepted = app
        .clone()
        .oneshot(protected_post(
            "/v1/auth/request",
            None,
            Some(PASSING_CAPTCHA),
            &body,
        ))
        .await
        .unwrap();
    assert_eq!(accepted.status(), 202);
    assert_eq!(*mail.logins.lock().unwrap(), [email]);
    // The provider saw the operation and the admitted source, never just a token.
    let (token, action, source) = captcha.calls.lock().unwrap().last().cloned().unwrap();
    assert_eq!(
        (token.as_str(), action),
        (PASSING_CAPTCHA, CaptchaAction::SignIn)
    );
    assert!(source.is_some());
}

#[tokio::test]
async fn email_change_challenge_is_sent_only_after_a_passing_captcha() {
    let (admin, db) = database().await;
    let mail = Arc::new(Mail::default());
    let captcha = FakeCaptcha::new(Ok(()));
    let app = captcha_app(&db, mail.clone(), captcha.clone());
    let (session, actor) = signed_in(&db).await;
    let body = serde_json::json!({ "email": format!("{}@example.test", uuid::Uuid::now_v7()) });
    for (token, outcome, status, code) in captcha_failures() {
        captcha.answer(outcome);
        let response = app
            .clone()
            .oneshot(protected_post(
                "/v1/me/email/request",
                Some(&session),
                token,
                &body,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), status, "{token:?} {outcome:?}");
        assert_eq!(error_code(response).await, code);
    }
    let pending: i64 =
        sqlx::query_scalar("SELECT count(*) FROM email_change_proofs WHERE user_id=$1")
            .bind(actor.user_id.into_uuid())
            .fetch_one(&admin)
            .await
            .unwrap();
    assert_eq!(pending, 0);
    assert!(mail.email_change.lock().unwrap().is_none());

    captcha.answer(Ok(()));
    let accepted = app
        .clone()
        .oneshot(protected_post(
            "/v1/me/email/request",
            Some(&session),
            Some(PASSING_CAPTCHA),
            &body,
        ))
        .await
        .unwrap();
    assert_eq!(accepted.status(), 202);
    assert!(mail.email_change.lock().unwrap().is_some());
    assert_eq!(
        captcha.calls.lock().unwrap().last().unwrap().1,
        CaptchaAction::EmailChange
    );
}

#[tokio::test]
async fn invitations_are_created_only_after_a_passing_captcha_and_rejections_cost_no_budget() {
    let (admin, db) = database().await;
    let captcha = FakeCaptcha::new(Ok(()));
    let app = captcha_app(&db, Arc::new(Mail::default()), captcha.clone());
    let (session, actor) = signed_in(&db).await;
    let org = Organizations::new(db.clone(), Arc::new(infrastructure::system::SystemIds))
        .create(&actor, "Captcha".into())
        .await
        .unwrap();
    let uri = format!("/v1/organizations/{org}/invitations");
    let body = serde_json::json!({
        "email": format!("{}@example.test", uuid::Uuid::now_v7()),
        "is_admin": false,
    });

    // An unauthenticated caller is refused before the provider is consulted.
    let anonymous = app
        .clone()
        .oneshot(protected_post(&uri, None, Some(PASSING_CAPTCHA), &body))
        .await
        .unwrap();
    assert_eq!(anonymous.status(), 401);
    assert!(captcha.calls.lock().unwrap().is_empty());

    for (token, outcome, status, code) in captcha_failures() {
        captcha.answer(outcome);
        let response = app
            .clone()
            .oneshot(protected_post(&uri, Some(&session), token, &body))
            .await
            .unwrap();
        assert_eq!(response.status(), status, "{token:?} {outcome:?}");
        assert_eq!(error_code(response).await, code);
    }
    let count = || async {
        sqlx::query_scalar::<_, i64>(
            "SELECT (SELECT count(*) FROM invitations WHERE organization_id=$1) \
             + (SELECT count(*) FROM river_job WHERE args->>'organization_id'=$1::text)",
        )
        .bind(org.into_uuid())
        .fetch_one(&admin)
        .await
        .unwrap()
    };
    assert_eq!(
        count().await,
        0,
        "no invitation or delivery job without a pass"
    );

    // Six rejected attempts did not spend the recipient's budget of five.
    captcha.answer(Ok(()));
    for _ in 0..5 {
        let created = app
            .clone()
            .oneshot(protected_post(
                &uri,
                Some(&session),
                Some(PASSING_CAPTCHA),
                &body,
            ))
            .await
            .unwrap();
        assert_eq!(created.status(), 201);
    }
    assert_eq!(
        captcha.calls.lock().unwrap().last().unwrap().1,
        CaptchaAction::Invitation
    );
}

#[tokio::test]
async fn unprotected_operations_ignore_captcha_and_config_exposes_no_secret() {
    let (_, db) = database().await;
    // A provider that rejects everything must not affect unprotected writes.
    let captcha = FakeCaptcha::new(Err(CaptchaUnavailable.into()));
    let app = captcha_app(&db, Arc::new(Mail::default()), captcha.clone());
    let (session, _) = signed_in(&db).await;
    let created = app
        .clone()
        .oneshot(protected_post(
            "/v1/organizations",
            Some(&session),
            None,
            &serde_json::json!({"name": "No captcha"}),
        ))
        .await
        .unwrap();
    assert_eq!(created.status(), 201);
    let operator = app
        .clone()
        .oneshot(
            Request::post("/v1/admin/auth/request")
                .header("origin", "http://admin.localhost:58039")
                .header("cookie", format!("__Host-csrf={}", "f".repeat(64)))
                .header("x-csrf-token", "f".repeat(64))
                .header("content-type", "application/json")
                .body(Body::from(r#"{"email":"nobody@example.test"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(operator.status(), 202);
    assert!(captcha.calls.lock().unwrap().is_empty());

    let config = app
        .oneshot(Request::get("/v1/captcha").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(config.status(), 200);
    let bytes = axum::body::to_bytes(config.into_body(), 1024)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
        serde_json::json!({"provider": "hcaptcha", "site_key": "fake-site-key"})
    );
}

#[tokio::test]
async fn simulated_tokens_are_single_use_and_bound_to_their_operation() {
    let (_, db) = database().await;
    let mail = Arc::new(Mail::default());
    let app = captcha_app(
        &db,
        mail.clone(),
        Arc::new(infrastructure::captcha::SimulatedVerifier::new(Arc::new(
            infrastructure::system::SystemClock,
        ))),
    );
    let issued = jiff::Timestamp::now().as_millisecond();
    let token = |action: &str, nonce: u128| format!("sim1.{action}.{issued}.{nonce:032x}");
    let body = serde_json::json!({ "email": format!("{}@example.test", uuid::Uuid::now_v7()) });
    let sign_in = token("sign_in", uuid::Uuid::now_v7().as_u128());
    for (token, status) in [
        (sign_in.as_str(), 202),
        (sign_in.as_str(), 400),
        (&*token("invitation", uuid::Uuid::now_v7().as_u128()), 400),
    ] {
        let response = app
            .clone()
            .oneshot(protected_post("/v1/auth/request", None, Some(token), &body))
            .await
            .unwrap();
        assert_eq!(response.status(), status);
    }
    assert_eq!(mail.logins.lock().unwrap().len(), 1);
}
