use super::Database;
use application::Actor;
use application::authentication::{CurrentAccount, IdentityRepository, SessionSummary};
use async_trait::async_trait;
use domain::{Error, SessionId};
use sha2::{Digest, Sha256};
use uuid::Uuid;
// Callers retain their own executor and commit boundary.
const ADMIT_ATTEMPT: &str = r"
    INSERT INTO auth_limits(key_hash, window_start, attempts)
    VALUES($1, clock_timestamp(), 1)
    ON CONFLICT(key_hash) DO UPDATE SET
        attempts = CASE
            WHEN auth_limits.window_start < clock_timestamp() - interval '15 minutes' THEN 1
            ELSE auth_limits.attempts + 1
        END,
        window_start = CASE
            WHEN auth_limits.window_start < clock_timestamp() - interval '15 minutes' THEN clock_timestamp()
            ELSE auth_limits.window_start
        END
    RETURNING attempts
";
#[must_use]
pub fn token_hash(value: &str) -> Vec<u8> {
    Sha256::digest(value.as_bytes()).to_vec()
}
fn storage(error: sqlx::Error) -> Error {
    super::errors::unavailable(error, "auth")
}

pub(super) async fn charge_budget<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    key: &str,
    limit: i32,
) -> Result<bool, Error> {
    let attempts: i32 = sqlx::query_scalar(ADMIT_ATTEMPT)
        .bind(token_hash(key))
        .fetch_one(executor)
        .await
        .map_err(storage)?;
    Ok(attempts <= limit)
}

pub(super) async fn admit_budget(pool: &sqlx::PgPool, key: &str, limit: i32) -> Result<(), Error> {
    if charge_budget(pool, key, limit).await? {
        Ok(())
    } else {
        Err(Error::RateLimited)
    }
}

/// Serialize login issuance/consumption with changes of mailbox ownership.
/// Unlike a user row, this lock exists even before the address has an account.
/// Sorting lock keys keeps opposite-direction changes in the same order.
pub(super) async fn lock_mailboxes(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    first: &str,
    second: Option<&str>,
) -> Result<(), Error> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock(key) FROM (
             SELECT DISTINCT hashtextextended(address, 710016) AS key
             FROM (VALUES ($1::text), ($2::text)) AS mailboxes(address)
             WHERE address IS NOT NULL ORDER BY key
         ) ordered",
    )
    .bind(first)
    .bind(second)
    .execute(&mut **tx)
    .await
    .map_err(storage)?;
    Ok(())
}

#[async_trait]
impl IdentityRepository for Database {
    async fn admit_source(&self, source: &str) -> Result<(), Error> {
        admit_budget(&self.pool, &format!("auth-source:{source}"), 120).await
    }
    async fn admit_write_source(&self, source: &str) -> Result<(), Error> {
        admit_budget(&self.pool, &format!("write-source:{source}"), 300).await
    }
    async fn issue_login(&self, email: &str, token: &str) -> Result<(), Error> {
        let mut tx = riverqueue::database::begin_postgres(&self.pool)
            .await
            .map_err(storage)?;
        lock_mailboxes(&mut tx, email, None).await?;
        if !charge_budget(&mut *tx, email, 5).await? {
            tx.commit().await.map_err(storage)?;
            return Err(Error::RateLimited);
        }
        sqlx::query("INSERT INTO magic_links(token_hash,email) VALUES($1,$2)")
            .bind(token_hash(token))
            .bind(email)
            .execute(&mut *tx)
            .await
            .map_err(storage)?;
        tx.commit().await.map_err(storage)
    }
    async fn consume_login(&self, token: &str, session: &str) -> Result<Actor, Error> {
        if token.len() != 64 {
            return Err(Error::Unauthenticated);
        }
        // The token, not caller-supplied email, determines the mailbox bucket.
        // Admission commits outside consumption so failed/replayed attempts count.
        let mailbox: Option<String> =
            sqlx::query_scalar("SELECT email FROM magic_links WHERE token_hash=$1")
                .bind(token_hash(token))
                .fetch_optional(&self.pool)
                .await
                .map_err(storage)?;
        let mailbox = mailbox.ok_or(Error::Unauthenticated)?;
        admit_budget(&self.pool, &format!("confirm-email:{mailbox}"), 5).await?;
        let mut tx = riverqueue::database::begin_postgres(&self.pool)
            .await
            .map_err(storage)?;
        lock_mailboxes(&mut tx, &mailbox, None).await?;
        let email: Option<String> = sqlx::query_scalar(
            r"
            UPDATE magic_links
            SET consumed_at=clock_timestamp()
            WHERE token_hash=$1
            AND consumed_at IS NULL
            AND expires_at>clock_timestamp()
            RETURNING email
            ",
        )
        .bind(token_hash(token))
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage)?;
        let email = email.ok_or(Error::Unauthenticated)?;
        let (user_id, disabled): (Uuid, bool) = sqlx::query_as(
            r"
            INSERT INTO users(id,email)
            VALUES($1,$2)
            ON CONFLICT(email)
            DO UPDATE SET email=EXCLUDED.email
            RETURNING id,disabled
            ",
        )
        .bind(Uuid::now_v7())
        .bind(email)
        .fetch_one(&mut *tx)
        .await
        .map_err(storage)?;
        if disabled {
            tx.commit().await.map_err(storage)?;
            return Err(Error::Unauthenticated);
        }
        // The helper borrows this transaction; link consumption, user upsert
        // and session creation are published by the single commit below.
        let session_id = super::sessions::insert_session(&mut tx, user_id, session).await?;
        tx.commit().await.map_err(storage)?;
        Ok(Actor {
            correlation_id: Uuid::now_v7(),
            user_id: user_id.into(),
            session_id: session_id.into(),
        })
    }
    async fn authenticate(&self, token: &str) -> Result<Actor, Error> {
        self.session_authenticate(token).await
    }
    async fn current_account(&self, token: &str) -> Result<CurrentAccount, Error> {
        self.session_current_account(token).await
    }
    async fn email_change_requester(
        &self,
        session: &str,
        email: &str,
    ) -> Result<domain::UserId, Error> {
        self.check_email_change_request(session, email).await
    }
    async fn issue_email_change(
        &self,
        session: &str,
        email: &str,
        proof: &str,
    ) -> Result<(), Error> {
        self.store_email_change(session, email, proof).await
    }
    async fn confirm_email_change(
        &self,
        session: &str,
        proof: &str,
        correlation: Uuid,
    ) -> Result<(), Error> {
        self.apply_email_change(session, proof, correlation).await
    }
    async fn delete_account(&self, session: &str, correlation_id: Uuid) -> Result<(), Error> {
        self.erase_account(session, correlation_id).await
    }
    async fn revoke(&self, token: &str) -> Result<(), Error> {
        self.session_revoke(token).await
    }
    async fn list_sessions(
        &self,
        token: &str,
        after: Option<SessionId>,
    ) -> Result<Vec<SessionSummary>, Error> {
        self.session_list_sessions(token, after).await
    }
    async fn rotate(&self, old: &str, new: &str) -> Result<Actor, Error> {
        self.session_rotate(old, new).await
    }
    async fn revoke_session(&self, token: &str, session: SessionId) -> Result<bool, Error> {
        self.session_revoke_session(token, session).await
    }
    async fn revoke_all(&self, token: &str) -> Result<(), Error> {
        self.session_revoke_all(token).await
    }
}

impl Database {
    /// Global credential garbage collection only; each deletion is retry-safe.
    /// Deleting long-expired or long-revoked sessions cascades to
    /// `session_revocation_handles` while preserving `identity_audit`.
    pub(crate) async fn cleanup_identity_records(&self) -> Result<(), Error> {
        sqlx::query("DELETE FROM email_change_proofs WHERE expires_at<clock_timestamp()")
            .execute(&self.pool)
            .await
            .map_err(storage)?;
        sqlx::query("DELETE FROM magic_links WHERE expires_at<clock_timestamp()-interval '1 day'")
            .execute(&self.pool)
            .await
            .map_err(storage)?;
        sqlx::query(
            "DELETE FROM auth_limits WHERE window_start<clock_timestamp()-interval '1 day'",
        )
        .execute(&self.pool)
        .await
        .map_err(storage)?;
        sqlx::query(
            r"
            DELETE FROM sessions
            WHERE expires_at < clock_timestamp() - interval '1 day'
               OR revoked_at < clock_timestamp() - interval '1 day'
            ",
        )
        .execute(&self.pool)
        .await
        .map_err(storage)?;
        Ok(())
    }
}
