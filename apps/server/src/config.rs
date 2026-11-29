use bootstrap::Config;
use infrastructure::InfraResult;

pub(crate) struct ServerConfig {
    pub(crate) runtime: Config,
    pub(crate) bind: String,
    pub(crate) trusted_proxies: Vec<api::TrustedProxy>,
}

impl ServerConfig {
    fn parse_trusted_proxies(raw: &str) -> Result<Vec<api::TrustedProxy>, domain::Error> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        trimmed.split(',').map(str::parse).collect()
    }

    pub(crate) fn load() -> InfraResult<Self> {
        let trusted_proxies = match std::env::var("TRUSTED_PROXIES") {
            Ok(raw) => Self::parse_trusted_proxies(&raw)?,
            Err(std::env::VarError::NotPresent) => Vec::new(),
            Err(error) => return Err(error.into()),
        };
        Ok(Self {
            runtime: Config::load()?,
            bind: std::env::var("BIND_ADDRESS").unwrap_or_else(|_| "127.0.0.1:8080".into()),
            trusted_proxies,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::ServerConfig;

    #[test]
    fn trusted_proxies_parsing_accepts_empty_and_csv_and_rejects_malformed() {
        assert_eq!(ServerConfig::parse_trusted_proxies(""), Ok(Vec::new()));
        assert_eq!(ServerConfig::parse_trusted_proxies("   "), Ok(Vec::new()));
        assert_eq!(
            ServerConfig::parse_trusted_proxies("172.30.0.2/32, fd00::/64").map(|v| v.len()),
            Ok(2)
        );
        for invalid in ["172.30.0.2,", ",172.30.0.2", "172.30.0.2/33", "not-an-ip"] {
            assert!(
                ServerConfig::parse_trusted_proxies(invalid).is_err(),
                "{invalid}"
            );
        }
    }
}
