use crate::Config;
use infrastructure::InfraResult;
use infrastructure::smtp::SmtpMailer;
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::{sync::Arc, time::Duration};

impl Config {
    /// Connect the runtime pool with bounded acquisition and database timeouts.
    ///
    /// # Errors
    /// Returns an error if the pool cannot connect or initialize its connections.
    pub async fn pool(&self) -> InfraResult<PgPool> {
        Ok(PgPoolOptions::new()
            .max_connections(10)
            .acquire_timeout(Duration::from_secs(5))
            .after_connect(|connection,_metadata|Box::pin(async move {
                sqlx::raw_sql("SET statement_timeout='5s'; SET lock_timeout='3s'; SET idle_in_transaction_session_timeout='10s'").execute(connection).await?;Ok(())
            }))
            .connect(&self.database)
            .await?)
    }

    /// Construct the mail adapter for the configured delivery mode.
    ///
    /// # Errors
    /// Returns an error for missing or invalid SMTP settings.
    pub fn mail(&self) -> InfraResult<Arc<SmtpMailer>> {
        if self.capture {
            Ok(Arc::new(SmtpMailer::local_capture(
                "127.0.0.1",
                std::env::var("SMTP_PORT")
                    .unwrap_or_else(|_| "1025".into())
                    .parse()?,
                &self.origin,
            )?))
        } else {
            Ok(Arc::new(SmtpMailer::production(
                &std::env::var("SMTP_HOST")?,
                std::env::var("SMTP_USERNAME")?,
                std::env::var("SMTP_PASSWORD")?,
                &std::env::var("SMTP_FROM")?,
                self.origin.clone(),
            )?))
        }
    }
}

/// Reject privileged database connections before serving requests or jobs.
///
/// # Errors
/// Returns an error if the role cannot be inspected, owns application tables,
/// is a superuser or bypasses row-level security.
pub async fn enforce_runtime_role(pool: &PgPool) -> InfraResult<()> {
    let unsafe_role:bool=sqlx::query_scalar("SELECT rolsuper OR rolbypassrls OR EXISTS(SELECT 1 FROM pg_tables WHERE schemaname='public' AND tableowner=current_user) FROM pg_roles WHERE rolname=current_user").fetch_one(pool).await?;
    if unsafe_role {
        return Err("runtime role must be nonowner and NOBYPASSRLS".into());
    }
    Ok(())
}
