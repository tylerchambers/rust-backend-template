use infrastructure::InfraResult;

pub struct Config {
    pub(crate) database: String,
    pub(crate) origin: String,
    pub(crate) capture: bool,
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
        Ok(Self {
            database: std::env::var("DATABASE_URL")?,
            origin,
            capture: mail == "capture",
        })
    }
}
