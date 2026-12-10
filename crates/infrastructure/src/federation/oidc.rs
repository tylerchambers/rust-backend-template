//! Fixed-issuer discovery and asymmetric ID-token verification.
use super::{Entry, http::Transport, oauth};
use domain::Error;
use huskarl::{
    core::server_metadata::AuthorizationServerMetadata,
    grant::{authorization_code::AuthorizationCodeGrant, core::OAuth2ExchangeGrant},
    token::id_token::IdTokenValidator,
};
use reqwest::Url;
use std::{collections::HashSet, time::Duration};

async fn discover(
    entry: &Entry,
    http: &Transport,
) -> Result<(AuthorizationServerMetadata, Url), Error> {
    let metadata = AuthorizationServerMetadata::oidc_fetch()
        .http_client(http)
        .issuer(entry.public.namespace.clone())
        .call()
        .await
        .map_err(|_| Error::Unavailable)?;
    let authorize = metadata
        .authorization_endpoint
        .as_ref()
        .ok_or(Error::Unavailable)?;
    let url = Url::parse(&authorize.to_string()).map_err(|_| Error::Unavailable)?;
    if !http.allows(&url)
        || metadata.require_pushed_authorization_requests
        || !metadata
            .response_types_supported
            .iter()
            .any(|t| t == "code")
    {
        return Err(Error::Unavailable);
    }
    Ok((metadata, url))
}

pub(super) async fn begin(
    entry: &Entry,
    http: &Transport,
    state: &str,
    nonce: &str,
    challenge: &str,
) -> Result<Url, Error> {
    let (_, url) = discover(entry, http).await?;
    Ok(oauth::authorize(
        entry,
        &url,
        state,
        Some(nonce),
        challenge,
        &["openid"],
    ))
}

pub(super) async fn exchange(
    entry: &Entry,
    http: &Transport,
    code: &str,
    nonce: &str,
    verifier: &str,
) -> Result<(String, Option<String>), Error> {
    let (metadata, _) = discover(entry, http).await?;
    let algorithms: HashSet<_> = metadata
        .id_token_signing_alg_values_supported
        .as_ref()
        .ok_or(Error::Unavailable)?
        .iter()
        .filter(|alg| {
            matches!(
                alg.as_str(),
                "RS256"
                    | "RS384"
                    | "RS512"
                    | "PS256"
                    | "PS384"
                    | "PS512"
                    | "ES256"
                    | "ES384"
                    | "EdDSA"
            )
        })
        .cloned()
        .collect();
    if algorithms.is_empty() {
        return Err(Error::Unavailable);
    }
    let grant = AuthorizationCodeGrant::builder_from_metadata(&metadata)
        .map_err(|_| Error::Unavailable)?
        .client_id(entry.client_id.clone())
        .client_auth(oauth::credentials(entry, true))
        .redirect_uri(entry.redirect.as_str())
        .http_client(http.clone())
        .oidc(true)
        .build()
        .await
        .map_err(|_| Error::Unavailable)?;
    let response = oauth::token(&grant, code, verifier).await?;
    let validator = IdTokenValidator::builder()
        .issuer(metadata.issuer)
        .audience(entry.client_id.clone())
        .allowed_algorithms(algorithms)
        .clock_leeway(Duration::ZERO)
        .verifier(grant.jws_verifier().ok_or(Error::Unavailable)?)
        .build();
    let claims = validator
        .validate(
            response.id_token().ok_or(Error::Unauthenticated)?,
            Some(nonce),
        )
        .await
        .map_err(|_| Error::Unauthenticated)?;
    // Enforce authorized-party binding even on a single-audience assertion.
    if claims
        .claims
        .azp
        .as_ref()
        .is_some_and(|azp| azp != &entry.client_id)
        || (claims.aud.len() > 1 && claims.claims.azp.is_none())
    {
        return Err(Error::Unauthenticated);
    }
    let label = claims
        .claims
        .profile
        .preferred_username
        .or(claims.claims.profile.name);
    Ok((claims.sub.ok_or(Error::Unauthenticated)?, label))
}
