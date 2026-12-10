use bootstrap::{Config, optional_env};
use infrastructure::InfraResult;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RedisConfig {
    pub(crate) url: String,
    pub(crate) environment: String,
}

pub(crate) struct ServerConfig {
    pub(crate) runtime: Config,
    pub(crate) admin_origin: String,
    pub(crate) bind: String,
    pub(crate) trusted_proxies: Vec<api::TrustedProxy>,
    pub(crate) session_country_db: Option<std::path::PathBuf>,
    pub(crate) redis: Option<RedisConfig>,
    pub(crate) federation_config: Option<std::path::PathBuf>,
    pub(crate) operator_issuer_password: Option<String>,
}

impl ServerConfig {
    fn parse_trusted_proxies(raw: &str) -> Result<Vec<api::TrustedProxy>, domain::Error> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        trimmed.split(',').map(str::parse).collect()
    }

    fn parse_redis(
        raw_url: Option<&str>,
        raw_environment: Option<&str>,
    ) -> Result<Option<RedisConfig>, domain::Error> {
        let Some(url) = raw_url else {
            return Ok(None);
        };
        if url.trim().is_empty() {
            return Err(domain::Error::Invalid);
        }
        let environment = raw_environment.unwrap_or("production");
        if environment.is_empty()
            || !environment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(domain::Error::Invalid);
        }
        Ok(Some(RedisConfig {
            url: url.to_owned(),
            environment: environment.to_owned(),
        }))
    }

    pub(crate) fn load() -> InfraResult<Self> {
        let trusted_proxies = optional_env("TRUSTED_PROXIES")?
            .as_deref()
            .map_or_else(|| Ok(Vec::new()), Self::parse_trusted_proxies)?;
        let runtime = Config::load()?;
        let redis =
            Self::parse_redis(optional_env("REDIS_URL")?.as_deref(), runtime.environment())?;
        let admin_origin = std::env::var("ADMIN_ORIGIN")?;
        Config::validate_admin_origin(
            runtime.origin(),
            &admin_origin,
            runtime.environment() == Some("development"),
        )?;
        Ok(Self {
            runtime,
            admin_origin,
            bind: optional_env("BIND_ADDRESS")?.unwrap_or_else(|| "127.0.0.1:8080".into()),
            trusted_proxies,
            session_country_db: optional_env("SESSION_COUNTRY_DB")?
                .filter(|value| !value.is_empty())
                .map(Into::into),
            redis,
            federation_config: optional_env("FEDERATION_CONFIG")?.map(Into::into),
            operator_issuer_password: optional_env("OPERATOR_ISSUER_PASSWORD")?
                .filter(|password| !password.is_empty()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{RedisConfig, ServerConfig};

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

    #[test]
    fn redis_parsing_defaults_environment_and_rejects_blank_or_invalid_namespace() {
        assert_eq!(ServerConfig::parse_redis(None, None), Ok(None));
        assert_eq!(
            ServerConfig::parse_redis(Some("redis://redis.internal:6379/0"), None),
            Ok(Some(RedisConfig {
                url: "redis://redis.internal:6379/0".into(),
                environment: "production".into(),
            }))
        );
        assert_eq!(
            ServerConfig::parse_redis(Some("redis://127.0.0.1:6379"), Some("staging-1")),
            Ok(Some(RedisConfig {
                url: "redis://127.0.0.1:6379".into(),
                environment: "staging-1".into(),
            }))
        );
        assert!(ServerConfig::parse_redis(Some(""), Some("production")).is_err());
        assert!(ServerConfig::parse_redis(Some("   "), Some("production")).is_err());
        assert!(ServerConfig::parse_redis(Some("redis://127.0.0.1:6379"), Some("")).is_err());
        assert!(
            ServerConfig::parse_redis(Some("redis://127.0.0.1:6379"), Some("bad_env")).is_err()
        );
    }
}
