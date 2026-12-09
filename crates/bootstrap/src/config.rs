use infrastructure::InfraResult;
use std::env::VarError;

pub struct Config {
    pub(crate) database: String,
    login_code_key: [u8; 32],
    pub(crate) origin: String,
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
            let port = std::env::var("SMTP_PORT").ok();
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

fn optional_env(name: &str) -> InfraResult<Option<String>> {
    match std::env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(VarError::NotPresent) => Ok(None),
        Err(error) => Err(error.into()),
    }
}
impl Config {
    /// Validate the canonical public origin and mail mode.
    ///
    /// # Errors
    /// Returns `Invalid` for unsupported or insecure configuration.
    pub fn validate(origin: &str, mail: &str, development: bool) -> Result<(), domain::Error> {
        let url = url::Url::parse(origin).map_err(|_| domain::Error::Invalid)?;
        if !matches!(mail, "smtp" | "capture")
            || !matches!(url.scheme(), "http" | "https")
            || url.origin().ascii_serialization() != origin
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || (!development && (mail == "capture" || url.scheme() != "https"))
            || (url.scheme() == "http"
                && !matches!(url.host_str(), Some("localhost" | "127.0.0.1")))
        {
            return Err(domain::Error::Invalid);
        }
        Ok(())
    }
    /// The canonical, externally visible browser origin.
    #[must_use]
    pub fn origin(&self) -> &str {
        &self.origin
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
        Self::validate(
            &origin,
            &mail,
            std::env::var("ENVIRONMENT").as_deref() == Ok("development"),
        )?;
        let database = std::env::var("DATABASE_URL")?;
        let mut login_code_key = [0u8; 32];
        hex::decode_to_slice(std::env::var("LOGIN_CODE_KEY")?, &mut login_code_key)?;
        Ok(Self {
            database,
            login_code_key,
            origin,
            mail: MailConfig::load(&mail)?,
        })
    }
}
