use super::Database;
use crate::crypto::{code_mac, token_hash_bytes};
use application::authentication::{
    CurrentAccount, IdentityRepository, LoginAudience, LoginChallenge, LoginProof,
    PendingEmailChange, SessionSummary, SignInDetails,
};
use application::{Actor, Secrets};
use async_trait::async_trait;
use domain::{Error, SessionId};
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
fn storage(error: sqlx::Error) -> Error {
    super::errors::unavailable(error, "auth")
}

pub(super) async fn charge_budget<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    key: &str,
    limit: i32,
) -> Result<bool, Error> {
    let key_hash = token_hash_bytes(key);
    let attempts: i32 = sqlx::query_scalar(ADMIT_ATTEMPT)
        .bind(&key_hash[..])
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

impl Database {
    // A database dump must not permit brute-forcing a million short codes.
    // Domain separation and the normalized mailbox bind each tag to its purpose.
    fn login_code_tag(&self, email: &str, code: &str) -> ring::hmac::Tag {
        code_mac(&self.login_code_key, b"login-code-v1\0", email, code)
    }

    /// Caller holds the mailbox lock and commits the debit even on `Error::RateLimited`.
    /// Invitation delivery uses this same transaction to authorize delivery.
    pub(super) async fn store_login_challenge(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        email: &str,
        secrets: &dyn Secrets,
    ) -> Result<(LoginChallenge, LoginAudience), Error> {
        if !charge_budget(&mut **tx, email, 5).await? {
            return Err(Error::RateLimited);
        }
        // Don't accidentally reissue a superseded code while its email still
        // promises validity. Issuance and these reads share the mailbox lock.
        let (code, tag) = loop {
            let code = secrets.login_code();
            let tag = self.login_code_tag(email, &code);
            let reused: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM magic_links WHERE email=$1 AND code_mac=$2
                 AND expires_at>clock_timestamp())",
            )
            .bind(email)
            .bind(tag.as_ref())
            .fetch_one(&mut **tx)
            .await
            .map_err(storage)?;
            if !reused {
                break (code, tag);
            }
        };
        sqlx::query("UPDATE magic_links SET consumed_at=clock_timestamp() WHERE email=$1 AND consumed_at IS NULL")
            .bind(email)
            .execute(&mut **tx)
            .await
            .map_err(storage)?;
        let token = secrets.token();
        let token_digest = token_hash_bytes(&token);
        sqlx::query("INSERT INTO magic_links(token_hash,email,code_mac) VALUES($1,$2,$3)")
            .bind(&token_digest[..])
            .bind(email)
            .bind(tag.as_ref())
            .execute(&mut **tx)
            .await
            .map_err(storage)?;
        let returning: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE email=$1)")
                .bind(email)
                .fetch_one(&mut **tx)
                .await
                .map_err(storage)?;
        let audience = if returning {
            LoginAudience::Returning
        } else {
            LoginAudience::New
        };
        Ok((LoginChallenge { token, code }, audience))
    }
}

#[async_trait]
impl IdentityRepository for Database {
    async fn admit_source(&self, source: &str) -> Result<(), Error> {
        admit_budget(&self.pool, &format!("auth-source:{source}"), 120).await
    }
    async fn admit_write_source(&self, source: &str) -> Result<(), Error> {
        admit_budget(&self.pool, &format!("write-source:{source}"), 300).await
    }
    async fn issue_login(
        &self,
        email: &str,
        secrets: &dyn Secrets,
    ) -> Result<(LoginChallenge, LoginAudience), Error> {
        let mut tx = self.begin("auth").await?;
        lock_mailboxes(&mut tx, email, None).await?;
        let result = self.store_login_challenge(&mut tx, email, secrets).await;
        if result.is_ok() || matches!(result, Err(Error::RateLimited)) {
            tx.commit().await.map_err(storage)?;
        }
        result
    }
    async fn consume_login(
        &self,
        proof: LoginProof<'_>,
        session: &str,
        details: SignInDetails<'_>,
    ) -> Result<Actor, Error> {
        use std::borrow::Cow;
        let link_hash;
        let code_tag;
        let (mailbox, verifier, by_code): (Cow<'_, str>, &[u8], bool) = match &proof {
            LoginProof::Token(token) => {
                if token.len() != 64
                    || !token
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                {
                    return Err(Error::Unauthenticated);
                }
                link_hash = token_hash_bytes(token);
                let email: String =
                    sqlx::query_scalar("SELECT email FROM magic_links WHERE token_hash=$1")
                        .bind(&link_hash[..])
                        .fetch_optional(&self.pool)
                        .await
                        .map_err(storage)?
                        .ok_or(Error::Unauthenticated)?;
                (Cow::Owned(email), &link_hash[..], false)
            }
            LoginProof::Code { email, code } => {
                let email = email.as_str();
                code_tag = self.login_code_tag(email, code.as_str());
                (Cow::Borrowed(email), code_tag.as_ref(), true)
            }
        };
        // Debit before checking whether a challenge exists. Invalid guesses and
        // replayed proofs must survive a failed or rolled-back consumption.
        admit_budget(&self.pool, &format!("confirm-email:{mailbox}"), 5).await?;
        let mut tx = self.begin("auth").await?;
        lock_mailboxes(&mut tx, &mailbox, None).await?;
        let stored_hash: Vec<u8> = sqlx::query_scalar(
            "SELECT token_hash FROM magic_links WHERE email=$1 AND consumed_at IS NULL
             AND expires_at>clock_timestamp() AND CASE WHEN $3 THEN code_mac=$2 ELSE token_hash=$2 END",
        )
        .bind(mailbox.as_ref())
        .bind(verifier)
        .bind(by_code)
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage)?
        .ok_or(Error::Unauthenticated)?;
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
        .bind(mailbox.as_ref())
        .fetch_one(&mut *tx)
        .await
        .map_err(storage)?;
        // The user upsert may have waited for another account operation. Check
        // database time again after that final lock, before minting a session.
        let consumed = sqlx::query(
            "UPDATE magic_links SET consumed_at=clock_timestamp()
             WHERE token_hash=$1 AND consumed_at IS NULL AND expires_at>clock_timestamp()",
        )
        .bind(&stored_hash)
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
        if consumed.rows_affected() != 1 {
            return Err(Error::Unauthenticated);
        }
        if disabled {
            tx.commit().await.map_err(storage)?;
            return Err(Error::Unauthenticated);
        }
        // The helper borrows this transaction; link consumption, user upsert
        // and session creation are published by the single commit below.
        let session_id =
            super::sessions::insert_session(&mut tx, user_id, session, details).await?;
        // Bind only the purpose attached to the consumed challenge. An expired
        // intent must not prevent an otherwise valid ordinary email sign-in.
        sqlx::query("UPDATE federation_mailbox_intents SET session_id=$1 WHERE challenge_hash=$2 AND session_id IS NULL AND (expected_user IS NULL OR expected_user=$3) AND expires_at>clock_timestamp()")
            .bind(session_id).bind(&stored_hash).bind(user_id).execute(&mut *tx).await.map_err(storage)?;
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
    async fn pending_email_change(
        &self,
        actor: &Actor,
    ) -> Result<Option<PendingEmailChange>, Error> {
        let mut tx = self.begin("accounts").await?;
        super::authority::lock_actor(&mut tx, actor).await?;
        super::authority::live_email(&mut tx, actor)
            .await?
            .ok_or(Error::Unauthenticated)?;
        super::authority::require_account_scope(
            &mut tx,
            actor.user_id.into_uuid(),
            actor.session_id.into_uuid(),
        )
        .await?;
        let row = sqlx::query_as::<_, (String, jiff_sqlx::Timestamp, bool)>(
            "SELECT new_email, expires_at, session_id=$2 FROM email_change_proofs
             WHERE user_id=$1 AND expires_at>clock_timestamp()",
        )
        .bind(actor.user_id.into_uuid())
        .bind(actor.session_id.into_uuid())
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage)?;
        tx.commit().await.map_err(storage)?;
        Ok(row.map(
            |(email, expires_at, requested_in_this_session)| PendingEmailChange {
                email,
                expires_at: expires_at.to_jiff(),
                requested_in_this_session,
            },
        ))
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
    async fn deletion_blockers(
        &self,
        actor: &Actor,
    ) -> Result<Vec<application::authentication::DeletionBlocker>, Error> {
        self.account_deletion_blockers(actor).await
    }
    async fn delete_blocking_organization(
        &self,
        session: &str,
        organization: domain::OrganizationId,
        reviewed_archived: bool,
        correlation: Uuid,
    ) -> Result<(), Error> {
        self.erase_blocking_organization(session, organization, reviewed_archived, correlation)
            .await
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
        sqlx::query("DELETE FROM federation_attempts WHERE expires_at <= clock_timestamp()")
            .execute(&self.pool)
            .await
            .map_err(storage)?;
        sqlx::query("DELETE FROM pending_federation_links WHERE expires_at<clock_timestamp()")
            .execute(&self.pool)
            .await
            .map_err(storage)?;
        sqlx::query("DELETE FROM federation_mailbox_intents WHERE expires_at<clock_timestamp()")
            .execute(&self.pool)
            .await
            .map_err(storage)?;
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
