//! Customer sign-in protocol adapters. No session or account authority.
mod config;
mod github;
mod http;
mod oauth;
mod oidc;

use crate::InfraResult;
use application::federation_flow::{Connection, Providers, VerifiedSubject};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use domain::Error;
use huskarl::core::secrets::SecretString;
use reqwest::Url;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};

enum Protocol {
    Oidc(Url),
    UserApi(Box<oauth::UserApi>),
}
struct Entry {
    public: Connection,
    client_id: String,
    secret: SecretString,
    redirect: Url,
    protocol: Protocol,
}

/// Immutable deployment-owned customer and organization connections.
pub struct Registry {
    connections: BTreeMap<String, Entry>,
    http: reqwest::Client,
}

impl Registry {
    /// Loads connection settings and resolves secret references without contacting providers.
    /// An absent path leaves the application in email-only mode.
    ///
    /// # Errors
    /// Returns a sanitized configuration error for unreadable files, invalid records or missing secrets.
    pub fn load(path: Option<&Path>, origin: &str) -> InfraResult<Self> {
        let source = match path {
            Some(path) => {
                std::fs::read_to_string(path).map_err(|_| "cannot read federation configuration")?
            }
            None => "[auth]\nconnections = []".to_owned(),
        };
        Self::parse(&source, origin, |name| std::env::var(name).ok())
    }

    fn parse(
        source: &str,
        origin: &str,
        secret: impl Fn(&str) -> Option<String>,
    ) -> InfraResult<Self> {
        Ok(Self {
            connections: config::parse(source, origin, secret)?,
            http: http::client()?,
        })
    }
}

fn verifier(raw: &str) -> Result<&str, Error> {
    if !(43..=128).contains(&raw.len())
        || !raw
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-._~".contains(&c))
    {
        return Err(Error::Invalid);
    }
    Ok(raw)
}

#[async_trait::async_trait]
impl Providers for Registry {
    async fn begin(
        &self,
        connection: &str,
        state: &str,
        nonce: &str,
        raw: &str,
    ) -> Result<String, Error> {
        let entry = self.connections.get(connection).ok_or(Error::NotFound)?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier(raw)?.as_bytes()));
        if state.is_empty() || nonce.is_empty() {
            return Err(Error::Invalid);
        }
        match &entry.protocol {
            Protocol::UserApi(adapter) => Ok(adapter.begin(entry, state, &challenge).into()),
            Protocol::Oidc(issuer) => {
                let http = http::Transport {
                    client: self.http.clone(),
                    local_http: issuer.scheme() == "http",
                };
                Ok(oidc::begin(entry, &http, state, nonce, &challenge)
                    .await?
                    .into())
            }
        }
    }

    async fn exchange(
        &self,
        connection: &str,
        code: &str,
        nonce: &str,
        raw: &str,
    ) -> Result<VerifiedSubject, Error> {
        let entry = self.connections.get(connection).ok_or(Error::NotFound)?;
        if code.is_empty() || nonce.is_empty() {
            return Err(Error::Invalid);
        }
        let verifier = verifier(raw)?;
        let (subject, label) = match &entry.protocol {
            Protocol::UserApi(adapter) => {
                let http = http::Transport {
                    client: self.http.clone(),
                    local_http: entry.redirect.scheme() == "http",
                };
                adapter.exchange(entry, &http, code, verifier).await?
            }
            Protocol::Oidc(issuer) => {
                let http = http::Transport {
                    client: self.http.clone(),
                    local_http: issuer.scheme() == "http",
                };
                oidc::exchange(entry, &http, code, nonce, verifier).await?
            }
        };
        if subject.trim().is_empty() {
            return Err(Error::Unauthenticated);
        }
        Ok(VerifiedSubject {
            namespace: entry.public.namespace.clone(),
            subject,
            label,
        })
    }

    fn connections(&self) -> Vec<Connection> {
        self.connections
            .values()
            .map(|entry| entry.public.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests;
