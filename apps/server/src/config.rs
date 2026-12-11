use bootstrap::{Config, optional_env};
use infrastructure::InfraResult;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RedisConfig {
    pub(crate) url: String,
    pub(crate) environment: String,
}

/// The one CAPTCHA provider this API verifies against. See `docs/captcha.md`.
#[derive(PartialEq, Eq)]
pub(crate) enum CaptchaConfig {
    Recaptcha {
        site_key: String,
        secret: String,
    },
    Hcaptcha {
        site_key: String,
        secret: String,
    },
    /// Local checkbox with synthetic tokens. Refused outside `ENVIRONMENT=development`.
    Simulated,
}

// Hand-written so a secret can never reach a log or panic message.
impl std::fmt::Debug for CaptchaConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Recaptcha { site_key, .. } => f
                .debug_struct("Recaptcha")
                .field("site_key", site_key)
                .finish_non_exhaustive(),
            Self::Hcaptcha { site_key, .. } => f
                .debug_struct("Hcaptcha")
                .field("site_key", site_key)
                .finish_non_exhaustive(),
            Self::Simulated => f.write_str("Simulated"),
        }
    }
}

impl CaptchaConfig {
    /// Fail closed: an unset or unknown provider, missing or malformed keys, or the
    /// simulated provider outside development all refuse to start the server.
    pub(crate) fn parse(
        provider: Option<&str>,
        site_key: Option<&str>,
        secret: Option<&str>,
        development: bool,
    ) -> Result<Self, domain::Error> {
        fn key(value: Option<&str>) -> Result<String, domain::Error> {
            value
                .filter(|v| {
                    !v.is_empty() && v.len() <= 256 && v.bytes().all(|b| b.is_ascii_graphic())
                })
                .map(str::to_owned)
                .ok_or(domain::Error::Invalid)
        }
        match provider {
            Some("recaptcha") => Ok(Self::Recaptcha {
                site_key: key(site_key)?,
                secret: key(secret)?,
            }),
            Some("hcaptcha") => Ok(Self::Hcaptcha {
                site_key: key(site_key)?,
                secret: key(secret)?,
            }),
            Some("simulated") if development => Ok(Self::Simulated),
            _ => Err(domain::Error::Invalid),
        }
    }
}

pub(crate) struct ServerConfig {
    pub(crate) runtime: Config,
    pub(crate) admin_origin: String,
    pub(crate) bind: String,
    pub(crate) trusted_proxies: Vec<api::TrustedProxy>,
    pub(crate) session_country_db: Option<std::path::PathBuf>,
    pub(crate) redis: Option<RedisConfig>,
    pub(crate) operator_issuer_password: Option<String>,
    pub(crate) captcha: CaptchaConfig,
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
        let captcha = CaptchaConfig::parse(
            optional_env("CAPTCHA_PROVIDER")?.as_deref(),
            optional_env("CAPTCHA_SITE_KEY")?.as_deref(),
            optional_env("CAPTCHA_SECRET")?.as_deref(),
            runtime.is_development(),
        )?;
        Ok(Self {
            captcha,
            runtime,
            admin_origin,
            bind: optional_env("BIND_ADDRESS")?.unwrap_or_else(|| "127.0.0.1:8080".into()),
            trusted_proxies,
            session_country_db: optional_env("SESSION_COUNTRY_DB")?
                .filter(|value| !value.is_empty())
                .map(Into::into),
            redis,
            operator_issuer_password: optional_env("OPERATOR_ISSUER_PASSWORD")?
                .filter(|password| !password.is_empty()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{CaptchaConfig, RedisConfig, ServerConfig};

    #[test]
    fn simulated_captcha_is_refused_outside_development() {
        assert_eq!(
            CaptchaConfig::parse(Some("simulated"), None, None, true),
            Ok(CaptchaConfig::Simulated)
        );
        assert!(CaptchaConfig::parse(Some("simulated"), None, None, false).is_err());
        // Keys do not make the simulation acceptable in production.
        assert!(CaptchaConfig::parse(Some("simulated"), Some("k"), Some("s"), false).is_err());
    }

    #[test]
    fn captcha_configuration_fails_closed() {
        for development in [true, false] {
            for provider in [
                None,
                Some(""),
                Some("none"),
                Some("Recaptcha"),
                Some("disabled"),
            ] {
                assert!(
                    CaptchaConfig::parse(provider, Some("key"), Some("secret"), development)
                        .is_err(),
                    "{provider:?}"
                );
            }
            for provider in ["recaptcha", "hcaptcha"] {
                for (site_key, secret) in [
                    (None, Some("secret")),
                    (Some("key"), None),
                    (Some(""), Some("secret")),
                    (Some("key"), Some("has space")),
                    (Some("key\n"), Some("secret")),
                ] {
                    assert!(
                        CaptchaConfig::parse(Some(provider), site_key, secret, development)
                            .is_err(),
                        "{provider} {site_key:?} {secret:?}"
                    );
                }
            }
        }
        assert_eq!(
            CaptchaConfig::parse(Some("hcaptcha"), Some("key"), Some("secret"), false),
            Ok(CaptchaConfig::Hcaptcha {
                site_key: "key".into(),
                secret: "secret".into()
            })
        );
        assert!(matches!(
            CaptchaConfig::parse(Some("recaptcha"), Some("key"), Some("secret"), false),
            Ok(CaptchaConfig::Recaptcha { .. })
        ));
    }

    #[test]
    fn captcha_debug_output_redacts_the_secret() {
        let config = CaptchaConfig::Recaptcha {
            site_key: "public-key".into(),
            secret: "secret-marker".into(),
        };
        let debug = format!("{config:?}");
        assert!(
            debug.contains("public-key") && !debug.contains("secret-marker"),
            "{debug}"
        );
    }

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
