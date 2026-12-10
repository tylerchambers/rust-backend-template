use super::*;
use axum::{
    Form, Json, Router,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use serde_json::{Value, json};
use tokio::net::TcpListener;

async fn token(
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    // GitHub's token endpoint defaults to form-encoded responses without explicit negotiation.
    if headers.get("accept").and_then(|v| v.to_str().ok()) != Some("application/json") {
        return Err(StatusCode::NOT_ACCEPTABLE);
    }
    if form.get("client_id").map(String::as_str) != Some("project-desk")
        || form.get("client_secret").map(String::as_str) != Some("fixture")
        || form.get("grant_type").map(String::as_str) != Some("authorization_code")
        || form.get("redirect_uri").map(String::as_str)
            != Some("http://localhost/v1/auth/federation/github/callback")
        || form.get("code_verifier").map(String::as_str) != Some(VERIFIER)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(Json(
        json!({"token_type":"bearer", "access_token": form.get("code")}),
    ))
}

async fn account(headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    let login = match headers.get("authorization").and_then(|v| v.to_str().ok()) {
        Some("Bearer first") => "then",
        Some("Bearer renamed") => "now",
        Some("Bearer missing") => return Ok(Json(json!({"login":"then"}))),
        _ => return Err(StatusCode::UNAUTHORIZED),
    };
    Ok(Json(json!({"id": u64::MAX, "login": login, "email": null})))
}

#[tokio::test]
async fn github_uses_the_authenticated_numeric_subject_without_email() -> crate::InfraResult<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}", listener.local_addr()?);
    let router = Router::new()
        .route("/token", post(token))
        .route("/user", get(account));
    let server = tokio::spawn(async move { axum::serve(listener, router).await });
    let mut registry = configured(GITHUB, "http://localhost")?;
    let entry = registry
        .connections
        .get_mut("github")
        .ok_or("missing test entry")?;
    let Protocol::UserApi(adapter) = &mut entry.protocol else {
        return Err("wrong fixture adapter".into());
    };
    adapter.account = Url::parse(&format!("{base}/user"))?;
    adapter.token = Url::parse(&format!("{base}/token"))?;
    adapter_contract(
        &registry,
        "github",
        "https://github.com",
        "18446744073709551615",
    )
    .await?;
    assert!(
        registry
            .exchange("github", "first", "nonce", &"x".repeat(43))
            .await
            .is_err()
    );
    server.abort();
    Ok(())
}
