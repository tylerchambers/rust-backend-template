use super::{Database, errors::unavailable, token_hash};
use application::federation_flow::{Attempt, AttemptStore, ClaimedAttempt, ExchangeSecrets};
use async_trait::async_trait;
use domain::Error;
use jiff_sqlx::Timestamp;
use sqlx::FromRow;
use uuid::Uuid;

#[derive(FromRow)]
struct Claim {
    purpose: String,
    organization_id: Option<Uuid>,
    user_id: Option<Uuid>,
    session_id: Option<Uuid>,
    expires_at: Timestamp,
}

impl Database {
    // Independent key domains; a DB dump cannot recover the PKCE verifier, and
    // even the provider (which sees state and nonce) does not know the browser secret.
    fn exchange_secrets(&self, state: &str, browser: &str) -> ExchangeSecrets {
        let derive = |purpose| {
            hex::encode(
                crate::crypto::code_mac(&self.login_code_key, purpose, state, browser).as_ref(),
            )
        };
        ExchangeSecrets {
            nonce: derive(b"oidc-nonce-v1\0"),
            verifier: derive(b"oauth-pkce-v1\0"),
        }
    }
}

#[async_trait]
impl AttemptStore for Database {
    async fn save(&self, attempt: Attempt<'_>) -> Result<ExchangeSecrets, Error> {
        sqlx::query("INSERT INTO federation_attempts(state_hash,browser_hash,connection_id,organization_id,purpose,user_id,session_id) VALUES ($1,$2,$3,$4,$5,$6,$7)")
            .bind(token_hash(attempt.state)).bind(token_hash(attempt.browser)).bind(&attempt.connection.id)
            .bind(attempt.connection.organization.map(domain::OrganizationId::into_uuid)).bind(attempt.purpose.name())
            .bind(attempt.actor.map(|a|a.user_id.into_uuid())).bind(attempt.actor.map(|a|a.session_id.into_uuid()))
            .execute(&self.pool).await.map_err(|e|unavailable(e,"federation.start"))?;
        Ok(self.exchange_secrets(attempt.state, attempt.browser))
    }
    async fn claim(
        &self,
        connection: &str,
        state: &str,
        browser: &str,
    ) -> Result<ClaimedAttempt, Error> {
        let row: Claim = sqlx::query_as("DELETE FROM federation_attempts WHERE state_hash=$1 AND browser_hash=$2 AND connection_id=$3 AND expires_at>clock_timestamp() RETURNING purpose,organization_id,user_id,session_id,expires_at")
            .bind(token_hash(state)).bind(token_hash(browser)).bind(connection).fetch_optional(&self.pool).await.map_err(|e|unavailable(e,"federation.claim"))?.ok_or(Error::Unauthenticated)?;
        Ok(ClaimedAttempt {
            purpose: row.purpose.parse()?,
            organization: row.organization_id.map(Into::into),
            actor: row
                .user_id
                .zip(row.session_id)
                .map(|(u, s)| (u.into(), s.into())),
            expires_at: row.expires_at.to_jiff(),
            secrets: self.exchange_secrets(state, browser),
        })
    }
}
