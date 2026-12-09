use crate::Config;
use crate::config::MailConfig;
use infrastructure::InfraResult;
use infrastructure::smtp::SmtpMailer;
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use std::{sync::Arc, time::Duration};

async fn connect_pool(options: PgConnectOptions, connections: u32) -> InfraResult<PgPool> {
    Ok(PgPoolOptions::new()
        .max_connections(connections)
        .acquire_timeout(Duration::from_secs(5))
        .after_connect(|connection,_metadata|Box::pin(async move {
            sqlx::raw_sql("SET statement_timeout='5s'; SET lock_timeout='3s'; SET idle_in_transaction_session_timeout='10s'").execute(connection).await?;Ok(())
        }))
        .connect_with(options)
        .await?)
}

fn issuer_options(runtime: &PgConnectOptions, password: &str) -> PgConnectOptions {
    // With no explicit database, PostgreSQL defaults to the login name. Resolve
    // that default before replacing the login, or the issuer targets another DB.
    runtime
        .clone()
        .database(runtime.get_database().unwrap_or(runtime.get_username()))
        .username("template_operator_issuer")
        .password(password)
}

/// Connect the API-only credential that can issue operator mailbox proofs and sessions.
///
/// # Errors
/// Refuses an unavailable or privileged connection, or a credential for a different role.
pub async fn operator_issuer_pool(runtime: &PgPool, password: &str) -> InfraResult<PgPool> {
    let pool = connect_pool(issuer_options(&runtime.connect_options(), password), 2).await?;
    enforce_runtime_role(&pool).await?;
    if !sqlx::query_scalar::<_, bool>("SELECT current_user = 'template_operator_issuer'")
        .fetch_one(&pool)
        .await?
    {
        return Err("operator issuer must use the dedicated issuer role".into());
    }
    Ok(pool)
}

impl Config {
    /// Connect the runtime pool with bounded acquisition and database timeouts.
    ///
    /// # Errors
    /// Returns an error if the pool cannot connect or initialize its connections.
    pub async fn pool(&self) -> InfraResult<PgPool> {
        connect_pool(self.database.parse()?, 10).await
    }

    /// Construct the mail adapter for the configured delivery mode.
    ///
    /// # Errors
    /// Returns an error for invalid SMTP settings.
    pub fn mail(&self) -> InfraResult<Arc<SmtpMailer>> {
        match &self.mail {
            MailConfig::Capture { port } => Ok(Arc::new(SmtpMailer::local_capture(
                "127.0.0.1",
                *port,
                &self.origin,
            )?)),
            MailConfig::Smtp(smtp) => Ok(Arc::new(SmtpMailer::production(
                &smtp.host,
                smtp.username.clone(),
                smtp.password.clone(),
                &smtp.from,
                self.origin.clone(),
            )?)),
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

#[cfg(test)]
mod tests {
    use super::{PgConnectOptions, issuer_options};

    #[test]
    fn changing_the_login_preserves_explicit_and_implicit_database_targets() {
        let runtime = PgConnectOptions::new_without_pgpass()
            .host("db.example.test")
            .port(5439)
            .username("customer_runtime");
        for options in [runtime.clone(), runtime.database("tenant_data")] {
            let issuer = issuer_options(&options, "test-password");
            assert_eq!(issuer.get_username(), "template_operator_issuer");
            assert_eq!(issuer.get_host(), options.get_host());
            assert_eq!(issuer.get_port(), options.get_port());
            assert_eq!(
                issuer.get_database(),
                Some(options.get_database().unwrap_or(options.get_username()))
            );
        }
    }
}
