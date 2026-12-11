use infrastructure::InfraResult;
use std::env::VarError;

pub struct Config {
    pub(crate) database: String,
    login_code_key: [u8; 32],
    pub(crate) origin: String,
    environment: Option<String>,
    pub(crate) mail: MailConfig,
}

pub(crate) enum MailConfig {
    Capture { port: u16 },
    Smtp(SmtpConfig),
}

pub(crate) struct SmtpConfig {
    pub(crate) host: String,
    pub(crate) username: String,
    pub(crate) password: String,
    pub(crate) from: String,
}

impl MailConfig {
    fn load(mail: &str) -> InfraResult<Self> {
        if mail == "capture" {
            let port = optional_env("SMTP_PORT")?;
            return Ok(Self::Capture {
                port: Config::capture_port(port.as_deref())?,
            });
        }
        let host = optional_env("SMTP_HOST")?;
        let username = optional_env("SMTP_USERNAME")?;
        let password = optional_env("SMTP_PASSWORD")?;
        let from = optional_env("SMTP_FROM")?;
        Ok(Self::Smtp(Config::smtp_config(
            host.as_deref(),
            username.as_deref(),
            password.as_deref(),
            from.as_deref(),
        )?))
    }
}

/// Read an optional UTF-8 environment variable, failing on invalid Unicode.
///
/// # Errors
/// Returns an error if the environment variable is set to non-UTF-8 data.
pub fn optional_env(name: &str) -> InfraResult<Option<String>> {
    match std::env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(VarError::NotPresent) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn canonical_origin(origin: &str, http_hosts: &[&str]) -> Result<url::Url, domain::Error> {
    let url = url::Url::parse(origin).map_err(|_| domain::Error::Invalid)?;
    let secure = match url.scheme() {
        "https" => true,
        "http" => url
            .host_str()
            .is_some_and(|host| http_hosts.contains(&host)),
        _ => false,
    };
    if !secure || url.origin().ascii_serialization() != origin {
        return Err(domain::Error::Invalid);
    }
    Ok(url)
}

impl Config {
    /// Validate the canonical public origin and mail mode.
    ///
    /// # Errors
    /// Returns `Invalid` for unsupported or insecure configuration.
    pub fn validate(origin: &str, mail: &str, development: bool) -> Result<(), domain::Error> {
        if !matches!(mail, "smtp" | "capture") || (!development && mail == "capture") {
            return Err(domain::Error::Invalid);
        }
        let local_hosts: &[&str] = if development {
            &["localhost", "127.0.0.1"]
        } else {
            &[]
        };
        canonical_origin(origin, local_hosts)?;
        Ok(())
    }

    /// Validate the operator portal origin separately from the customer mail/link origin.
    ///
    /// # Errors
    /// Rejects an insecure or noncanonical admin origin, or one with the same cookie
    /// host as the validated public origin.
    pub fn validate_admin_origin(
        public: &str,
        admin: &str,
        development: bool,
    ) -> Result<(), domain::Error> {
        fn cookie_host(url: &url::Url) -> Option<&str> {
            url.host_str().map(|host| host.trim_end_matches('.'))
        }
        let local_hosts: &[&str] = if development {
            &["admin.localhost", "localhost", "127.0.0.1"]
        } else {
            &[]
        };
        let admin = canonical_origin(admin, local_hosts)?;
        let public = url::Url::parse(public).map_err(|_| domain::Error::Invalid)?;
        if cookie_host(&public) == cookie_host(&admin) {
            return Err(domain::Error::Invalid);
        }
        Ok(())
    }
    /// The canonical, externally visible browser origin.
    #[must_use]
    pub fn origin(&self) -> &str {
        &self.origin
    }

    /// Host of the canonical public origin, as browsers report it to CAPTCHA providers.
    #[must_use]
    pub fn public_host(&self) -> Option<String> {
        url::Url::parse(&self.origin)
            .ok()?
            .host_str()
            .map(str::to_ascii_lowercase)
    }

    /// Whether `ENVIRONMENT=development`, which alone permits local-only adapters.
    #[must_use]
    pub fn is_development(&self) -> bool {
        self.environment.as_deref() == Some("development")
    }

    /// Configured `ENVIRONMENT` value, if set.
    #[must_use]
    pub fn environment(&self) -> Option<&str> {
        self.environment.as_deref()
    }

    /// Shared API/worker key; never persist it with the login verifiers.
    #[must_use]
    pub fn login_code_key(&self) -> &[u8; 32] {
        &self.login_code_key
    }

    /// Parse the loopback capture SMTP port, defaulting to 1025.
    ///
    /// # Errors
    /// Returns an error when the port is not a valid `u16`.
    pub fn capture_port(raw: Option<&str>) -> InfraResult<u16> {
        Ok(raw.unwrap_or("1025").parse()?)
    }

    /// Validate that the production SMTP settings are present.
    ///
    /// # Errors
    /// Returns an error for any missing SMTP setting.
    pub fn validate_smtp(
        host: Option<&str>,
        username: Option<&str>,
        password: Option<&str>,
        from: Option<&str>,
    ) -> InfraResult<()> {
        Self::smtp_config(host, username, password, from).map(|_| ())
    }

    fn smtp_config(
        host: Option<&str>,
        username: Option<&str>,
        password: Option<&str>,
        from: Option<&str>,
    ) -> InfraResult<SmtpConfig> {
        Ok(SmtpConfig {
            host: host.ok_or(VarError::NotPresent)?.to_owned(),
            username: username.ok_or(VarError::NotPresent)?.to_owned(),
            password: password.ok_or(VarError::NotPresent)?.to_owned(),
            from: from.ok_or(VarError::NotPresent)?.to_owned(),
        })
    }

    /// Load the common database, origin and mail settings for a runtime process.
    ///
    /// # Errors
    /// Returns an error for missing or invalid settings.
    pub fn load() -> InfraResult<Self> {
        let origin = std::env::var("PUBLIC_ORIGIN")?;
        let mail = std::env::var("MAIL_MODE")?;
        let environment = optional_env("ENVIRONMENT")?;
        Self::validate(
            &origin,
            &mail,
            environment.as_deref() == Some("development"),
        )?;
        let database = std::env::var("DATABASE_URL")?;
        let mut login_code_key = [0u8; 32];
        hex::decode_to_slice(std::env::var("LOGIN_CODE_KEY")?, &mut login_code_key)?;
        Ok(Self {
            database,
            login_code_key,
            origin,
            environment,
            mail: MailConfig::load(&mail)?,
        })
    }
}
