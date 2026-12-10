//! Shared browser code grant: attempt secrets belong to the caller, not to an in-memory grant.
use super::{Entry, http::Transport};
use domain::Error;
use huskarl::{
    core::{client_auth::ClientSecret, secrets::ProvidedSecret},
    grant::{
        authorization_code::{AuthorizationCodeGrant, AuthorizationCodeGrantParameters},
        core::{OAuth2ExchangeGrant, TokenResponse},
    },
};
use reqwest::Url;

type IdentityReader = fn(&[u8]) -> Result<(String, Option<String>), Error>;
pub(super) struct UserApi {
    pub authorize: Url,
    pub token: Url,
    pub account: Url,
    pub scopes: &'static [&'static str],
    pub identity: IdentityReader,
}

pub(super) fn authorize(
    entry: &Entry,
    endpoint: &Url,
    state: &str,
    nonce: Option<&str>,
    challenge: &str,
    scopes: &[&str],
) -> Url {
    let mut url = endpoint.clone();
    let mut query = url.query_pairs_mut();
    query.extend_pairs([
        ("client_id", entry.client_id.as_str()),
        ("redirect_uri", entry.redirect.as_str()),
        ("response_type", "code"),
        ("state", state),
        ("code_challenge_method", "S256"),
        ("code_challenge", challenge),
    ]);
    if !scopes.is_empty() {
        query.append_pair("scope", &scopes.join(" "));
    }
    if let Some(nonce) = nonce {
        query.append_pair("nonce", nonce);
    }
    drop(query);
    url
}

pub(super) fn credentials(entry: &Entry, basic: bool) -> ClientSecret {
    ClientSecret::builder()
        .client_secret(ProvidedSecret::new(entry.secret.clone()))
        .prefer_basic_auth(basic)
        .build()
}

pub(super) async fn token(
    grant: &AuthorizationCodeGrant,
    code: &str,
    verifier: &str,
) -> Result<TokenResponse, Error> {
    let request = AuthorizationCodeGrantParameters::builder()
        .code(code)
        .pkce_verifier(verifier)
        .build();
    grant.exchange(request).await.map_err(|e| {
        if e.verdict().is_some() {
            Error::Unauthenticated
        } else {
            Error::Unavailable
        }
    })
}

impl UserApi {
    pub fn begin(&self, entry: &Entry, state: &str, challenge: &str) -> Url {
        authorize(entry, &self.authorize, state, None, challenge, self.scopes)
    }
    pub async fn exchange(
        &self,
        entry: &Entry,
        http: &Transport,
        code: &str,
        verifier: &str,
    ) -> Result<(String, Option<String>), Error> {
        let grant = AuthorizationCodeGrant::builder()
            .authorization_endpoint(
                self.authorize
                    .as_str()
                    .parse()
                    .map_err(|_| Error::Invalid)?,
            )
            .token_endpoint(self.token.as_str().parse().map_err(|_| Error::Invalid)?)
            .client_id(entry.client_id.clone())
            .client_auth(credentials(entry, false))
            .http_client(http.clone())
            .redirect_uri(entry.redirect.as_str())
            .oidc(false)
            .build()
            .await
            .map_err(|_| Error::Unavailable)?;
        let response = token(&grant, code, verifier).await?;
        let access = response.access_token();
        if !access.token_type().eq_ignore_ascii_case("Bearer") {
            return Err(Error::Unauthenticated);
        }
        let request = http
            .client
            .get(self.account.clone())
            .bearer_auth(access.token().expose_secret())
            .build()
            .map_err(|_| Error::Invalid)?;
        let account = http.send(request).await?;
        if !account.status.is_success() {
            return Err(Error::Unauthenticated);
        }
        (self.identity)(&account.body)
    }
}
