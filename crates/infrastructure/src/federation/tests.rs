use super::*;
use application::federation_flow::Providers;
use reqwest::Url;
use std::collections::HashMap;

// RFC 7636 Appendix B; the fixture independently checks the challenge and verifier.
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

fn parameters(url: &Url) -> HashMap<String, String> {
    url.query_pairs().into_owned().collect()
}

#[test]
fn absent_configuration_enables_no_connections() -> crate::InfraResult<()> {
    let registry = Registry::load(None, "https://customer.example")?;
    assert!(registry.connections.is_empty());
    Ok(())
}

const CUSTOMER: &str = "https://customer.example";
const GITHUB: &str = r#"[[auth.connections]]
id = "github"
label = "GitHub"
protocol = "github"
client_id = "project-desk"
client_secret_env = "PROVIDER_FIXTURE_SECRET"
"#;
const OIDC: &str = r#"[[auth.connections]]
id = "third-work"
label = "Third Co"
organization_id = "79c4bc77-3915-49bd-9a10-f4ef084591b5"
protocol = "oidc"
issuer = "https://third.example/tenant"
client_id = "project-desk"
client_secret_env = "PROVIDER_FIXTURE_SECRET"
"#;

fn configured(source: &str, origin: &str) -> crate::InfraResult<Registry> {
    Registry::parse(source, origin, |name| {
        (name == "PROVIDER_FIXTURE_SECRET").then(|| "fixture".into())
    })
}

#[test]
fn catalog_preserves_the_fixed_issuer_and_organization_without_discovery() -> crate::InfraResult<()>
{
    let registry = configured(&format!("{GITHUB}{OIDC}"), CUSTOMER)?;
    let entries = registry.connections();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].id, "github");
    assert_eq!(entries[0].namespace, "https://github.com");
    assert!(entries[0].organization.is_none());
    assert_eq!(entries[1].label, "Third Co");
    assert_eq!(entries[1].namespace, "https://third.example/tenant");
    assert_eq!(
        entries[1]
            .organization
            .map(|org| org.to_string())
            .as_deref(),
        Some("79c4bc77-3915-49bd-9a10-f4ef084591b5")
    );
    Ok(())
}

#[test]
fn invalid_connections_do_not_start_or_print_credentials() {
    for invalid in [
        format!("{GITHUB}{GITHUB}"),
        OIDC.replace(
            "https://third.example/tenant",
            "http://third.example/tenant",
        ),
        OIDC.replace("third-work", "../../bad"),
        OIDC.replace("PROVIDER_FIXTURE_SECRET", "MISSING_SECRET"),
        GITHUB.replace(
            "protocol =",
            "organization_id = \"79c4bc77-3915-49bd-9a10-f4ef084591b5\"\nprotocol =",
        ),
        format!("{GITHUB}client_secret = \"never-echo-this\""),
    ] {
        let Some(error) = configured(&invalid, CUSTOMER).err() else {
            panic!("invalid configuration accepted")
        };
        assert!(!error.to_string().contains("never-echo-this"));
    }
}

#[tokio::test]
async fn github_begin_binds_the_exact_callback_state_and_challenge() -> crate::InfraResult<()> {
    let registry = configured(GITHUB, CUSTOMER)?;
    let url = Url::parse(&registry.begin("github", "csrf", "nonce", VERIFIER).await?)?;
    assert_eq!(url.origin().ascii_serialization(), "https://github.com");
    assert_eq!(url.path(), "/login/oauth/authorize");
    let query = parameters(&url);
    assert_eq!(query["response_type"], "code");
    assert_eq!(query["client_id"], "project-desk");
    assert_eq!(
        query["redirect_uri"],
        "https://customer.example/v1/auth/federation/github/callback"
    );
    assert_eq!(query["state"], "csrf");
    assert_eq!(query["code_challenge_method"], "S256");
    assert_eq!(query["code_challenge"], CHALLENGE);
    assert!(!query.contains_key("scope"));
    assert!(!query.contains_key("nonce"));
    assert!(
        registry
            .begin("github", "csrf", "nonce", "bad")
            .await
            .is_err()
    );
    assert!(
        registry
            .begin("not-registered", "csrf", "nonce", VERIFIER)
            .await
            .is_err()
    );
    Ok(())
}
mod github_fixture;
mod oidc_fixture;

// Run this against every identity adapter: a changed display name doesn't change the key,
// and an authenticated response without an immutable account ID isn't an identity.
async fn adapter_contract(
    registry: &Registry,
    connection: &str,
    namespace: &str,
    expected: &str,
) -> crate::InfraResult<()> {
    for (code, label) in [("first", "then"), ("renamed", "now")] {
        let identity = registry
            .exchange(connection, code, "nonce", VERIFIER)
            .await?;
        assert_eq!(identity.namespace, namespace);
        assert_eq!(identity.subject, expected);
        assert_eq!(identity.label.as_deref(), Some(label));
    }
    assert!(
        registry
            .exchange(connection, "missing", "nonce", VERIFIER)
            .await
            .is_err()
    );
    Ok(())
}
