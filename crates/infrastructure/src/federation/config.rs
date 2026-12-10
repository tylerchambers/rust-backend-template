use std::collections::BTreeMap;

use application::federation_flow::Connection;
use domain::OrganizationId;
use huskarl::core::secrets::SecretString;
use reqwest::Url;
use serde::Deserialize;

use super::{Entry, Protocol};
use crate::InfraResult;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    auth: Auth,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Auth {
    connections: Vec<Record>,
}
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Oidc,
    Github,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    label: String,
    organization_id: Option<OrganizationId>,
    protocol: Kind,
    issuer: Option<String>,
    client_id: String,
    client_secret_env: String,
}

pub(super) fn loopback(url: &Url) -> bool {
    matches!(url.host(), Some(url::Host::Domain("localhost")))
        || matches!(url.host(), Some(url::Host::Ipv4(ip)) if ip.is_loopback())
        || matches!(url.host(), Some(url::Host::Ipv6(ip)) if ip.is_loopback())
}

pub(super) fn endpoint(url: &Url, local_http: bool) -> bool {
    url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && (url.scheme() == "https" || (local_http && url.scheme() == "http" && loopback(url)))
}

pub(super) fn parse(
    source: &str,
    origin: &str,
    secret: impl Fn(&str) -> Option<String>,
) -> InfraResult<BTreeMap<String, Entry>> {
    let origin_url = Url::parse(origin).map_err(|_| "invalid customer origin")?;
    if !endpoint(&origin_url, true) || origin_url.origin().ascii_serialization() != origin {
        return Err("invalid customer origin".into());
    }
    let settings: Settings =
        toml::from_str(source).map_err(|_| "invalid federation configuration")?;
    let mut entries = BTreeMap::new();
    for record in settings.auth.connections {
        let id = record.id;
        if !(1..=64).contains(&id.len())
            || !id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
            || record.label.trim().is_empty()
            || record.label.len() > 128
            || record.client_id.trim().is_empty()
        {
            return Err("invalid federation connection".into());
        }
        if entries.contains_key(&id) {
            return Err("duplicate federation connection ID".into());
        }
        if record.client_secret_env.is_empty()
            || !record
                .client_secret_env
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err("invalid federation secret reference".into());
        }
        let client_secret = secret(&record.client_secret_env)
            .filter(|s| !s.trim().is_empty())
            .ok_or("missing federation client secret")?;
        let (protocol, namespace) = match (record.protocol, record.issuer) {
            (Kind::Oidc, Some(namespace)) => {
                let issuer = Url::parse(&namespace).map_err(|_| "invalid OIDC issuer")?;
                if !endpoint(&issuer, origin_url.scheme() == "http") || issuer.query().is_some() {
                    return Err("invalid OIDC issuer".into());
                }
                (Protocol::Oidc(issuer), namespace)
            }
            (Kind::Github, None) if record.organization_id.is_none() => (
                Protocol::UserApi(Box::new(super::github::adapter()?)),
                super::github::NAMESPACE.into(),
            ),
            _ => return Err("invalid protocol or connection audience".into()),
        };
        let redirect = Url::parse(&format!("{origin}/v1/auth/federation/{id}/callback"))
            .map_err(|_| "invalid federation callback")?;
        entries.insert(
            id.clone(),
            Entry {
                public: Connection {
                    id,
                    label: record.label,
                    namespace,
                    organization: record.organization_id,
                },
                client_id: record.client_id,
                secret: SecretString::new(client_secret),
                redirect,
                protocol,
            },
        );
    }
    Ok(entries)
}
