use super::*;
use axum::{
    Form, Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD as B64};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use tokio::{net::TcpListener, task::JoinHandle};

struct Issuer {
    namespace: String,
    keys: [Ed25519KeyPair; 2],
    active: AtomicUsize,
    exchanges: AtomicUsize,
}

async fn metadata(State(issuer): State<Arc<Issuer>>) -> Json<Value> {
    let url = &issuer.namespace;
    Json(
        json!({"issuer":url,"authorization_endpoint": format!("{url}/authorize"),
        "token_endpoint": format!("{url}/token"),"jwks_uri":format!("{url}/keys"),
        "response_types_supported":["code"], "subject_types_supported":["public"],
        "id_token_signing_alg_values_supported":["EdDSA","HS256","none"]}),
    )
}

async fn jwks(State(issuer): State<Arc<Issuer>>) -> Json<Value> {
    let i = issuer.active.load(Ordering::SeqCst);
    Json(
        json!({"keys":[{"kty":"OKP","use":"sig","crv":"Ed25519","alg":"EdDSA",
        "kid":i.to_string(),"x":B64.encode(issuer.keys[i].public_key().as_ref())}]}),
    )
}

async fn token(
    State(issuer): State<Arc<Issuer>>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    issuer.exchanges.fetch_add(1, Ordering::SeqCst);
    let auth = format!("Basic {}", STANDARD.encode("project-desk:fixture"));
    if headers.get("authorization").and_then(|h| h.to_str().ok()) != Some(&auth)
        || form.get("grant_type").map(String::as_str) != Some("authorization_code")
        || form.get("code_verifier").map(String::as_str) != Some(VERIFIER)
        || form.get("redirect_uri").map(String::as_str)
            != Some("http://localhost/v1/auth/federation/third-work/callback")
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let code = form.get("code").ok_or(StatusCode::BAD_REQUEST)?.as_str();
    let i = issuer.active.load(Ordering::SeqCst);
    let now = jiff::Timestamp::now().as_second();
    let mut claims = json!({"sub":"opaque:001", "iss":issuer.namespace,"aud":"project-desk","azp":"project-desk",
        "preferred_username": if code=="renamed" {"now"} else {"then"},"iat":now,"exp":now+300,"nonce":"nonce"});
    match code {
        "issuer" => claims["iss"] = json!(format!("{}/", issuer.namespace)),
        "audience" => claims["aud"] = json!("other"),
        "azp" => claims["azp"] = json!("other"),
        "expired" => claims["exp"] = json!(now - 1),
        "missing" => claims["sub"] = Value::Null,
        "no-id-token" => {
            return Ok(Json(
                json!({"access_token":"fixture", "token_type":"Bearer"}),
            ));
        }
        _ => {}
    }
    let alg = match code {
        "unsigned" => "none",
        "symmetric" => "HS256",
        _ => "EdDSA",
    };
    let header = json!({"alg":alg, "kid":i.to_string()});
    let message = format!(
        "{}.{}",
        B64.encode(header.to_string()),
        B64.encode(claims.to_string())
    );
    let signature = match code {
        "unsigned" => String::new(),
        "symmetric" => B64.encode(ring::hmac::sign(
            &ring::hmac::Key::new(ring::hmac::HMAC_SHA256, b"fixture"),
            message.as_bytes(),
        )),
        _ => B64.encode(
            issuer.keys[if code == "signature" { 1 - i } else { i }].sign(message.as_bytes()),
        ),
    };
    Ok(Json(
        json!({"access_token":"fixture","token_type":"Bearer","id_token":format!("{message}.{signature}")}),
    ))
}

async fn fixture() -> crate::InfraResult<(Arc<Issuer>, Registry, JoinHandle<std::io::Result<()>>)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let namespace = format!("http://{}/tenant", listener.local_addr()?);
    let key = || -> crate::InfraResult<_> {
        let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .map_err(|_| "cannot create test key")?;
        Ok(Ed25519KeyPair::from_pkcs8(doc.as_ref()).map_err(|_| "cannot read test key")?)
    };
    let registry = configured(
        &OIDC.replace("https://third.example/tenant", &namespace),
        "http://localhost",
    )?;
    let issuer = Arc::new(Issuer {
        namespace,
        keys: [key()?, key()?],
        active: AtomicUsize::new(0),
        exchanges: AtomicUsize::new(0),
    });
    let router = Router::new()
        .route("/tenant/.well-known/openid-configuration", get(metadata))
        .route("/tenant/keys", get(jwks))
        .route("/tenant/token", post(token))
        .with_state(issuer.clone());
    let server = tokio::spawn(async move { axum::serve(listener, router).await });
    Ok((issuer, registry, server))
}

#[tokio::test]
async fn configured_work_issuer_uses_code_nonce_pkce_and_tracks_rotated_keys()
-> crate::InfraResult<()> {
    let (issuer, registry, server) = fixture().await?;
    let url = Url::parse(
        &registry
            .begin("third-work", "csrf", "nonce", VERIFIER)
            .await?,
    )?;
    assert_eq!(url.path(), "/tenant/authorize");
    let params = parameters(&url);
    for (key, value) in [
        ("scope", "openid"),
        ("nonce", "nonce"),
        ("state", "csrf"),
        ("client_id", "project-desk"),
        ("response_type", "code"),
        ("code_challenge_method", "S256"),
        ("code_challenge", CHALLENGE),
        (
            "redirect_uri",
            "http://localhost/v1/auth/federation/third-work/callback",
        ),
    ] {
        assert_eq!(params[key], value);
    }
    adapter_contract(&registry, "third-work", &issuer.namespace, "opaque:001").await?;
    issuer.active.store(1, Ordering::SeqCst);
    adapter_contract(&registry, "third-work", &issuer.namespace, "opaque:001").await?;
    server.abort();
    Ok(())
}

#[tokio::test]
async fn invalid_tokens_or_pkce_never_return_a_subject_or_retry_a_code() -> crate::InfraResult<()> {
    let (issuer, registry, server) = fixture().await?;
    let invalid = [
        "issuer",
        "audience",
        "azp",
        "expired",
        "signature",
        "unsigned",
        "symmetric",
        "no-id-token",
    ];
    for code in invalid {
        assert!(
            registry
                .exchange("third-work", code, "nonce", VERIFIER)
                .await
                .is_err(),
            "accepted {code}"
        );
    }
    assert!(
        registry
            .exchange("third-work", "first", "mismatch", VERIFIER)
            .await
            .is_err()
    );
    assert!(
        registry
            .exchange("third-work", "first", "nonce", &"x".repeat(43))
            .await
            .is_err()
    );
    assert_eq!(issuer.exchanges.load(Ordering::SeqCst), invalid.len() + 2);
    server.abort();
    Ok(())
}
