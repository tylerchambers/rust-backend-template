use crate::metrics::HttpMetrics;
use application::{
    Authentication, Notifications, Organizations, Projects, Secrets,
    administration::Administration, invitations::Invitations, memberships::Memberships,
};
use domain::Error;
use prometheus_client::registry::Registry;
use std::{net::IpAddr, str::FromStr, sync::Arc};

/// Explicitly configured reverse-proxy IP or CIDR permitted to supply `x-client-ip`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrustedProxy {
    V4 { network: u32, mask: u32 },
    V6 { network: u128, mask: u128 },
}

impl TrustedProxy {
    #[must_use]
    pub fn contains(self, ip: IpAddr) -> bool {
        match (self, ip) {
            (Self::V4 { network, mask }, IpAddr::V4(v4)) => (u32::from(v4) & mask) == network,
            (Self::V6 { network, mask }, IpAddr::V6(v6)) => (u128::from(v6) & mask) == network,
            _ => false,
        }
    }
}

impl FromStr for TrustedProxy {
    type Err = Error;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        let trimmed = input.trim();
        let (addr, prefix) = match trimmed.split_once('/') {
            Some((addr, prefix)) => (
                addr,
                Some(prefix.parse::<u8>().map_err(|_| Error::Invalid)?),
            ),
            None => (trimmed, None),
        };
        match addr.parse::<IpAddr>().map_err(|_| Error::Invalid)? {
            IpAddr::V4(v4) => {
                let bits = prefix.unwrap_or(32);
                if bits > 32 {
                    return Err(Error::Invalid);
                }
                let mask = if bits == 0 {
                    0
                } else {
                    u32::MAX << (32 - bits)
                };
                Ok(Self::V4 {
                    network: u32::from(v4) & mask,
                    mask,
                })
            }
            IpAddr::V6(v6) => {
                let bits = prefix.unwrap_or(128);
                if bits > 128 {
                    return Err(Error::Invalid);
                }
                let mask = if bits == 0 {
                    0
                } else {
                    u128::MAX << (128 - bits)
                };
                Ok(Self::V6 {
                    network: u128::from(v6) & mask,
                    mask,
                })
            }
        }
    }
}

#[derive(Clone)]
pub struct State {
    pub(crate) metrics: Arc<HttpMetrics>,
    pub(crate) auth: Arc<Authentication>,
    pub(crate) federation: Option<Arc<application::federation_flow::FederationFlow>>,
    pub(crate) organizations: Arc<Organizations>,
    pub(crate) projects: Arc<Projects>,
    pub(crate) notifications: Arc<Notifications>,
    pub(crate) secrets: Arc<dyn Secrets>,
    pub(crate) origin: Arc<str>,
    pub(crate) admin_origin: Arc<str>,
    pub(crate) trusted_proxies: Arc<[TrustedProxy]>,
    pub(crate) session_countries:
        Option<Arc<dyn application::authentication::SessionCountryLookup>>,
    pub(crate) invitations: Arc<Invitations>,
    pub(crate) memberships: Arc<Memberships>,
    pub(crate) administration: Arc<Administration>,
    pub(crate) platform: Arc<application::PlatformAdministration>,
    pub(crate) operator_auth: Arc<application::OperatorAuthentication>,
}
impl State {
    #[must_use]
    pub fn with_federation(
        mut self,
        flow: Arc<application::federation_flow::FederationFlow>,
    ) -> Self {
        self.federation = Some(flow);
        self
    }

    /// Register this application's instruments in the composition root's registry.
    pub fn register_metrics(&self, registry: &mut Registry) {
        self.metrics.register(registry);
    }

    #[must_use]
    pub fn with_trusted_proxies(mut self, proxies: Vec<TrustedProxy>) -> Self {
        self.trusted_proxies = proxies.into();
        self
    }

    /// Attach an optional local IP-to-country lookup adapter for sign-in session metadata.
    #[must_use]
    pub fn with_session_countries(
        mut self,
        lookup: Arc<dyn application::authentication::SessionCountryLookup>,
    ) -> Self {
        self.session_countries = Some(lookup);
        self
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "Explicit injected resource services keep composition dependencies visible"
    )]
    pub fn new(
        auth: Arc<Authentication>,
        organizations: Arc<Organizations>,
        projects: Arc<Projects>,
        notifications: Arc<Notifications>,
        secrets: Arc<dyn Secrets>,
        origin: Arc<str>,
        admin_origin: Arc<str>,
        memberships: Arc<Memberships>,
        invitations: Arc<Invitations>,
        administration: Arc<Administration>,
        platform: Arc<application::PlatformAdministration>,
        operator_auth: Arc<application::OperatorAuthentication>,
    ) -> Self {
        Self {
            metrics: Arc::new(HttpMetrics::default()),
            auth,
            federation: None,
            organizations,
            projects,
            notifications,
            secrets,
            origin,
            admin_origin,
            trusted_proxies: Arc::from([]),
            session_countries: None,
            memberships,
            invitations,
            administration,
            platform,
            operator_auth,
        }
    }
}
