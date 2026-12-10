//! HTTP management journey with a verified-identity fixture and a restricted PostgreSQL role.
use super::{Mail, test_state};
use application::{
    Secrets,
    authentication::{LoginAudience, LoginChallenge, LoginMailer, SignInDetails},
    federation::{FederationMailbox, FederationOutcome, FederationRepository, Finalize},
    federation_flow::{Connection, FederationFlow, Providers, Purpose, VerifiedSubject},
};
use async_trait::async_trait;
use axum::{
    Router,
    body::Body,
    http::{Method, Request},
    response::Response,
};
use domain::Error;
use infrastructure::{postgres::Database, system::SystemSecrets};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;
use uuid::Uuid;

struct Catalog(Vec<Connection>);
#[async_trait]
impl Providers for Catalog {
    fn connections(&self) -> Vec<Connection> {
        self.0.clone()
    }
    async fn begin(&self, _: &str, _: &str, _: &str, _: &str) -> Result<String, Error> {
        Err(Error::Unavailable)
    }
    async fn exchange(&self, _: &str, _: &str, _: &str, _: &str) -> Result<VerifiedSubject, Error> {
        Err(Error::Unavailable)
    }
}
#[derive(Default)]
struct Outbox(Mutex<Option<String>>);
#[async_trait]
impl LoginMailer for Outbox {
    async fn send_login(
        &self,
        _: &str,
        challenge: &LoginChallenge,
        _: LoginAudience,
    ) -> Result<(), Error> {
        *self.0.lock().unwrap() = Some(challenge.token.clone());
        Ok(())
    }
    async fn send_email_change(&self, _: &str, _: &str) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
}

async fn request(
    app: &Router,
    method: Method,
    path: &str,
    cookies: &str,
    body: Option<Value>,
) -> Response {
    let csrf = "a".repeat(64);
    let cookies = if cookies.is_empty() {
        format!("__Host-csrf={csrf}")
    } else {
        format!("__Host-csrf={csrf}; {cookies}")
    };
    app.clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("origin", "http://localhost:58039")
                .header("cookie", cookies)
                .header("x-csrf-token", csrf)
                .header("content-type", "application/json")
                .body(body.map_or_else(Body::empty, |v| Body::from(v.to_string())))
                .unwrap(),
        )
        .await
        .unwrap()
}
async fn json_response(response: Response) -> Value {
    assert_eq!(response.status(), 200);
    serde_json::from_slice(
        &axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap(),
    )
    .unwrap()
}
fn set_cookie(response: &Response, name: &str) -> cookie::Cookie<'static> {
    response
        .headers()
        .get_all("set-cookie")
        .iter()
        .map(|v| cookie::Cookie::parse(v.to_str().unwrap().to_owned()).unwrap())
        .find(|c| c.name() == name)
        .unwrap()
}
async fn confirm_email(app: &Router, outbox: &Outbox) -> String {
    let token = outbox.0.lock().unwrap().take().unwrap();
    let response = request(
        app,
        Method::POST,
        "/v1/auth/confirm",
        "",
        Some(json!({"token":token})),
    )
    .await;
    assert_eq!(response.status(), 200);
    let session = set_cookie(&response, "__Host-session");
    format!("{}={}", session.name(), session.value())
}

async fn restricted_database() -> Arc<Database> {
    let url = std::env::var("TEST_DATABASE_URL").unwrap();
    let owner = sqlx::PgPool::connect(&url).await.unwrap();
    migrate::migrate(&owner).await.unwrap();
    let runtime = sqlx::PgPool::connect(&std::env::var("DATABASE_URL").unwrap())
        .await
        .unwrap();
    let role: (String, bool, bool) = sqlx::query_as(
        "SELECT rolname,rolsuper,rolbypassrls FROM pg_roles WHERE rolname=current_user",
    )
    .fetch_one(&runtime)
    .await
    .unwrap();
    assert_eq!(role, ("template_app".into(), false, false));
    Arc::new(Database::new(runtime, &[19; 32]).unwrap())
}

struct PendingFixture {
    app: Router,
    outbox: Arc<Outbox>,
    id: String,
    pending: Uuid,
    browser: String,
}

fn management_app(db: Arc<Database>, connections: Vec<Connection>) -> (Router, Arc<Outbox>) {
    let outbox = Arc::new(Outbox::default());
    let state =
        test_state(&db, Arc::new(Mail::default())).with_federation(Arc::new(FederationFlow {
            providers: Arc::new(Catalog(connections)),
            repository: db.clone(),
            attempts: db.clone(),
            secrets: Arc::new(SystemSecrets),
            mailbox: FederationMailbox::new(db, outbox.clone(), Arc::new(SystemSecrets)),
        }));
    let app = api::router(state).layer(axum::Extension(axum::extract::ConnectInfo(
        std::net::SocketAddr::new(
            std::net::IpAddr::V6(std::net::Ipv6Addr::from(Uuid::now_v7().as_u128())),
            1234,
        ),
    )));

    (app, outbox)
}

async fn pending_fixture() -> PendingFixture {
    let db = restricted_database().await;
    let id = format!("example-{}", Uuid::now_v7());
    let provider = Connection {
        id: id.clone(),
        label: "Example".into(),
        namespace: format!("urn:{id}"),
        organization: None,
    };
    db.register_connection(&provider).await.unwrap();
    let browser = SystemSecrets.token();
    let outcome = db
        .finalize(Finalize {
            purpose: Purpose::SignIn,
            connection: &provider,
            identity: &VerifiedSubject {
                namespace: provider.namespace.clone(),
                subject: "opaque-subject".into(),
                label: Some("Example account".into()),
            },
            browser: &browser,
            actor: None,
            correlation: Uuid::now_v7(),
            session_token: &SystemSecrets.token(),
            details: SignInDetails::UNKNOWN,
            expires_at: jiff::Timestamp::now() + jiff::SignedDuration::from_secs(60),
        })
        .await
        .unwrap();
    let FederationOutcome::Pending(pending) = outcome else {
        panic!("expected first-use account verification")
    };
    let (app, outbox) = management_app(db, vec![provider]);
    PendingFixture {
        app,
        outbox,
        id,
        pending,
        browser,
    }
}

#[tokio::test]
async fn organization_discovery_keeps_an_unconfigured_policy_visible_and_excludes_other_tenants() {
    use application::authentication::{IdentityRepository, LoginProof};
    let db = restricted_database().await;
    let email = format!("{}@example.test", Uuid::now_v7());
    let token = SystemSecrets.token();
    let (login, _) = db.issue_login(&email, &SystemSecrets).await.unwrap();
    let actor = db
        .consume_login(
            LoginProof::Token(&login.token),
            &token,
            SignInDetails::UNKNOWN,
        )
        .await
        .unwrap();
    let org =
        application::Organizations::new(db.clone(), Arc::new(infrastructure::system::SystemIds))
            .create(&actor, "Federated workspace".into())
            .await
            .unwrap();
    let connection = |organization| {
        let id = Uuid::now_v7().to_string();
        Connection {
            label: "Work login".into(),
            namespace: format!("urn:{id}"),
            id,
            organization,
        }
    };
    let removed = connection(Some(org));
    let active = connection(Some(org));
    let foreign = connection(Some(Uuid::now_v7().into()));
    let public = connection(None);
    db.register_connection(&removed).await.unwrap();
    let mut tx = db.begin_tenant(org.into_uuid()).await.unwrap();
    sqlx::query(
        "INSERT INTO organization_sso_policies(organization_id,connection_id) VALUES($1,$2)",
    )
    .bind(org.into_uuid())
    .bind(&removed.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let expected =
        json!({"required":removed.id,"connections":[{"id":active.id,"label":active.label}]});
    let foreign_id = foreign.id.clone();
    let (app, _) = management_app(db, vec![foreign, public, active]);
    let path = format!("/v1/organizations/{org}/sso");
    assert_eq!(
        json_response(request(&app, Method::GET, &path, "", None).await).await,
        expected
    );
    let session = format!("__Host-session={token}");
    assert_eq!(
        request(
            &app,
            Method::POST,
            &format!("{path}/require"),
            &session,
            Some(json!({"connection_id":foreign_id}))
        )
        .await
        .status(),
        404
    );
    // Even the right customer admin may not perform operator recovery from the customer host.
    assert_eq!(
        request(
            &app,
            Method::POST,
            &format!("/v1/admin/organizations/{org}/sso/recover"),
            &session,
            Some(json!({"reason":"Issuer unavailable"}))
        )
        .await
        .status(),
        403
    );
    assert_eq!(
        json_response(request(&app, Method::GET, &path, "", None).await).await,
        expected
    );
}

#[tokio::test]
async fn pending_and_disconnect_use_the_exact_mailbox_challenge_and_connection_id() {
    let PendingFixture {
        app,
        outbox,
        id,
        pending,
        browser,
    } = pending_fixture().await;
    let pending_path = "/v1/auth/federation/pending";
    let mailbox_path = "/v1/auth/federation/mailbox";
    let methods_path = "/v1/account/sign-in-methods";
    let disconnect = format!("{methods_path}/{id}/disconnect");
    let email = format!("{}@example.test", Uuid::now_v7());
    let pending_cookie = format!("__Host-federation-pending={pending}");
    let cookies = format!("{pending_cookie}; __Host-federation={browser}");
    let other = format!(
        "{pending_cookie}; __Host-federation={}",
        SystemSecrets.token()
    );
    assert_eq!(
        request(&app, Method::GET, pending_path, &other, None)
            .await
            .status(),
        204
    );
    assert_eq!(
        json_response(request(&app, Method::GET, pending_path, &cookies, None).await).await,
        json!({"connection":{"id":id,"label":"Example"},"account_label":"Example account"})
    );
    assert_eq!(
        request(
            &app,
            Method::POST,
            mailbox_path,
            &format!("{cookies}; __Host-session={}", SystemSecrets.token()),
            Some(json!({"purpose":"pending","email":email}))
        )
        .await
        .status(),
        202
    );
    let session = confirm_email(&app, &outbox).await;
    assert_eq!(
        request(
            &app,
            Method::POST,
            pending_path,
            &format!("{other}; {session}"),
            None
        )
        .await
        .status(),
        404
    );
    let confirmed = request(
        &app,
        Method::POST,
        pending_path,
        &format!("{cookies}; {session}"),
        None,
    )
    .await;
    assert_eq!(confirmed.status(), 204);
    assert_eq!(
        set_cookie(&confirmed, "__Host-federation-pending").max_age(),
        Some(cookie::time::Duration::ZERO)
    );
    assert_eq!(
        request(&app, Method::GET, pending_path, &cookies, None)
            .await
            .status(),
        204
    );
    assert_eq!(
        json_response(request(&app, Method::GET, methods_path, &session, None).await).await,
        json!({"email":email,"linked":[{"id":id,"label":"Example"}]})
    );
    assert_eq!(
        request(&app, Method::POST, &disconnect, &session, None)
            .await
            .status(),
        403
    );

    disconnect_with_new_proof(&app, &outbox, &email, &id, &session).await;
}

async fn disconnect_with_new_proof(
    app: &Router,
    outbox: &Outbox,
    email: &str,
    id: &str,
    session: &str,
) {
    let methods_path = "/v1/account/sign-in-methods";
    let disconnect = format!("{methods_path}/{id}/disconnect");
    let mailbox_path = "/v1/auth/federation/mailbox";
    let challenge = request(
        app,
        Method::POST,
        mailbox_path,
        session,
        Some(json!({"purpose":"disconnect","connection_id":id,"email":email})),
    )
    .await;
    assert_eq!(challenge.status(), 202);
    let fresh = set_cookie(&challenge, "__Host-federation");
    assert_eq!(fresh.value().len(), 64);
    assert_eq!(fresh.http_only(), Some(true));
    assert_eq!(fresh.secure(), Some(true));
    assert_eq!(fresh.path(), Some("/"));
    assert!(fresh.domain().is_none());
    let new_session = confirm_email(app, outbox).await;
    assert_eq!(
        request(app, Method::POST, &disconnect, session, None)
            .await
            .status(),
        403
    );
    assert_eq!(
        request(
            app,
            Method::POST,
            &disconnect,
            &format!("{new_session}; __Host-federation={}", fresh.value()),
            None
        )
        .await
        .status(),
        204
    );
    assert_eq!(
        json_response(request(app, Method::GET, methods_path, &new_session, None).await).await,
        json!({"email":email,"linked":[]})
    );
}
