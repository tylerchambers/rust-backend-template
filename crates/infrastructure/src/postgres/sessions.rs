use super::Database;
use crate::crypto::token_hash;
use application::Actor;
use application::authentication::{CurrentAccount, SessionSummary, SignInDetails};
use domain::{Error, SessionId};
use jiff_sqlx::Timestamp;
use uuid::Uuid;
fn storage(error: sqlx::Error) -> Error {
    super::errors::unavailable(error, "auth")
}

/// Caller holds the identity lock, so a concurrent login cannot publish a surviving session.
pub(super) async fn retire_user_sessions(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
) -> Result<(), Error> {
    sqlx::query(
        "UPDATE sessions SET revoked_at=clock_timestamp() WHERE user_id=$1 AND revoked_at IS NULL",
    )
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(storage)?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct SessionRow {
    id: Uuid,
    created_at: Timestamp,
    last_seen_at: Timestamp,
    expires_at: Timestamp,
    device_label: String,
    country_code: Option<String>,
}

/// Single authoritative SQL predicate for a live session: not revoked, not
/// expired, and active within the idle window. Pass each table alias prefixed
/// with its dot; the owner's alias additionally requires an enabled user.
macro_rules! live_session_predicate {
    ($session:literal) => {
        concat!(
            $session,
            "revoked_at IS NULL AND ",
            $session,
            "expires_at>clock_timestamp() AND ",
            $session,
            "last_seen_at>clock_timestamp()-interval '30 minutes'"
        )
    };
    ($session:literal, $user:literal) => {
        concat!(
            "NOT ",
            $user,
            "disabled AND ",
            live_session_predicate!($session)
        )
    };
}
pub(super) use live_session_predicate;

macro_rules! authenticated_session_sql {
    ($projection:literal) => {
        concat!(
            r"
            UPDATE sessions s
            SET last_seen_at=clock_timestamp()
            FROM users u
            WHERE s.token_hash=$1
            AND u.id=s.user_id
            AND ",
            live_session_predicate!("s.", "u."),
            " RETURNING ",
            $projection
        )
    };
}
impl Database {
    pub(super) async fn session_authenticate(&self, token: &str) -> Result<Actor, Error> {
        if token.len() != 64 {
            return Err(Error::Unauthenticated);
        }
        let row: Option<(Uuid, Uuid)> =
            sqlx::query_as(authenticated_session_sql!("s.user_id,s.id"))
                .bind(token_hash(token))
                .fetch_optional(&self.pool)
                .await
                .map_err(storage)?;
        row.map(|(user_id, session_id)| Actor {
            correlation_id: Uuid::now_v7(),
            user_id: user_id.into(),
            session_id: session_id.into(),
        })
        .ok_or(Error::Unauthenticated)
    }
    pub(super) async fn session_current_account(
        &self,
        token: &str,
    ) -> Result<CurrentAccount, Error> {
        if token.len() != 64 {
            return Err(Error::Unauthenticated);
        }
        let row: Option<(Uuid, String)> =
            sqlx::query_as(authenticated_session_sql!("s.user_id,u.email"))
                .bind(token_hash(token))
                .fetch_optional(&self.pool)
                .await
                .map_err(storage)?;
        row.map(|(id, email)| CurrentAccount {
            user_id: id.into(),
            email,
        })
        .ok_or(Error::Unauthenticated)
    }
    pub(super) async fn session_revoke(&self, token: &str) -> Result<(), Error> {
        // Resolve immutable identity before waiting on a rotating session row. A
        // single UPDATE can recheck the new hash against a pre-rotation snapshot
        // that cannot yet see the revocation handle and silently miss the row.
        let id: Option<Uuid> = sqlx::query_scalar(
            r"
            SELECT id
            FROM sessions
            WHERE token_hash=$1
            UNION SELECT session_id
            FROM session_revocation_handles
            WHERE token_hash=$1
            ",
        )
        .bind(token_hash(token))
        .fetch_optional(&self.pool)
        .await
        .map_err(storage)?;
        if let Some(id) = id {
            sqlx::query(
                "UPDATE sessions SET revoked_at=clock_timestamp() WHERE id=$1 AND revoked_at IS NULL",
            )
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(storage)?;
        }
        Ok(())
    }
    pub(super) async fn session_list_sessions(
        &self,
        token: &str,
        after: Option<SessionId>,
    ) -> Result<Vec<SessionSummary>, Error> {
        if token.len() != 64 {
            return Err(Error::Unauthenticated);
        }
        let hash = token_hash(token);
        let mut tx = riverqueue::database::begin_postgres(&self.pool)
            .await
            .map_err(storage)?;
        let (user_id, caller_id) = lock_live_caller_user(&mut tx, &hash).await?;
        touch_live_session(&mut tx, user_id, caller_id, &hash).await?;
        let rows = sqlx::query_as::<_, SessionRow>(concat!(
            r"
            SELECT id, created_at, last_seen_at, expires_at, device_label, country_code
            FROM sessions
            WHERE user_id=$1
            AND ",
            live_session_predicate!(""),
            r"
            AND ($2::uuid IS NULL OR id>$2)
            ORDER BY id
            LIMIT 50
            ",
        ))
        .bind(user_id)
        .bind(after.map(SessionId::into_uuid))
        .fetch_all(&mut *tx)
        .await
        .map_err(storage)?;
        tx.commit().await.map_err(storage)?;
        Ok(rows
            .into_iter()
            .map(|row| SessionSummary {
                id: SessionId::from(row.id),
                is_current: row.id == caller_id,
                device_label: row.device_label,
                country_code: row.country_code,
                created_at: row.created_at.to_jiff(),
                last_seen_at: row.last_seen_at.to_jiff(),
                expires_at: row.expires_at.to_jiff(),
            })
            .collect())
    }
    pub(super) async fn session_rotate(&self, old: &str, new: &str) -> Result<Actor, Error> {
        if old.len() != 64 {
            return Err(Error::Unauthenticated);
        }
        let old_hash = token_hash(old);
        let mut tx = riverqueue::database::begin_postgres(&self.pool)
            .await
            .map_err(storage)?;
        let (user_id, session_id) = lock_live_caller_user(&mut tx, &old_hash).await?;
        let n = sqlx::query(concat!(
            r"
            UPDATE sessions s
            SET token_hash=$1, last_seen_at=clock_timestamp()
            FROM users u
            WHERE s.id=$2
            AND s.user_id=$3
            AND u.id=s.user_id
            AND NOT u.disabled
            AND s.token_hash=$4
            AND ",
            live_session_predicate!("s."),
        ))
        .bind(token_hash(new))
        .bind(session_id)
        .bind(user_id)
        .bind(&old_hash)
        .execute(&mut *tx)
        .await
        .map_err(storage)?
        .rows_affected();
        if n != 1 {
            return Err(Error::Unauthenticated);
        }
        sqlx::query("INSERT INTO session_revocation_handles(token_hash,session_id) VALUES($1,$2)")
            .bind(&old_hash)
            .bind(session_id)
            .execute(&mut *tx)
            .await
            .map_err(storage)?;
        tx.commit().await.map_err(storage)?;
        Ok(Actor {
            correlation_id: Uuid::now_v7(),
            user_id: user_id.into(),
            session_id: session_id.into(),
        })
    }
    pub(super) async fn session_revoke_session(
        &self,
        token: &str,
        session: SessionId,
    ) -> Result<bool, Error> {
        if token.len() != 64 {
            return Err(Error::Unauthenticated);
        }
        let hash = token_hash(token);
        let target = session.into_uuid();
        let mut tx = riverqueue::database::begin_postgres(&self.pool)
            .await
            .map_err(storage)?;
        let (user_id, caller_id) = lock_live_caller_user(&mut tx, &hash).await?;
        // Lock involved sessions in deterministic UUID order to prevent cross-session deadlocks.
        sqlx::query(
            r"
            SELECT id
            FROM sessions
            WHERE user_id=$1 AND id=ANY($2)
            ORDER BY id
            FOR NO KEY UPDATE
            ",
        )
        .bind(user_id)
        .bind(vec![caller_id, target])
        .fetch_all(&mut *tx)
        .await
        .map_err(storage)?;
        touch_live_session(&mut tx, user_id, caller_id, &hash).await?;
        let changed = sqlx::query(
            r"
            UPDATE sessions
            SET revoked_at=COALESCE(revoked_at,clock_timestamp())
            WHERE id=$1
            AND user_id=$2
            ",
        )
        .bind(target)
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(storage)?
        .rows_affected();
        if changed != 1 {
            return Err(Error::NotFound);
        }
        tx.commit().await.map_err(storage)?;
        Ok(caller_id == target)
    }
    pub(super) async fn session_revoke_all(&self, token: &str) -> Result<(), Error> {
        if token.len() != 64 {
            return Err(Error::Unauthenticated);
        }
        let hash = token_hash(token);
        let mut tx = riverqueue::database::begin_postgres(&self.pool)
            .await
            .map_err(storage)?;
        // Login holds this identity lock from its upsert through session insertion.
        // Take it before any session locks; the next statement sees preceding logins.
        let user_id: Uuid = sqlx::query_scalar(
            r"
            SELECT u.id FROM users u JOIN sessions s ON s.user_id=u.id
            WHERE s.token_hash=$1 AND s.revoked_at IS NULL AND NOT u.disabled
            FOR UPDATE OF u
            ",
        )
        .bind(&hash)
        .fetch_optional(&mut *tx)
        .await
        .map_err(storage)?
        .ok_or(Error::Unauthenticated)?;
        // Acquire every row lock the mutation needs before its database-time authority check.
        sqlx::query(
            r"
            SELECT count(*) FROM (
                SELECT id FROM sessions WHERE user_id=$1 AND revoked_at IS NULL FOR NO KEY UPDATE
            ) locked
            ",
        )
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(storage)?;
        let retired = sqlx::query(concat!(
            r"
            UPDATE sessions SET revoked_at=clock_timestamp()
            WHERE user_id=$1 AND revoked_at IS NULL AND EXISTS (
                SELECT 1 FROM sessions caller
                WHERE caller.user_id=$1 AND caller.token_hash=$2 AND ",
            live_session_predicate!("caller."),
            r"
            )
            ",
        ))
        .bind(user_id)
        .bind(hash)
        .execute(&mut *tx)
        .await
        .map_err(storage)?
        .rows_affected();
        if retired == 0 {
            return Err(Error::Unauthenticated);
        }
        tx.commit().await.map_err(storage)
    }
}

/// Lock the caller's identity `FOR SHARE` before touching any session rows,
/// preserving the global `users -> sessions` lock order and serializing with
/// concurrent disablement, role retirement, and account-wide revocation.
async fn lock_live_caller_user(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    hash: &[u8],
) -> Result<(Uuid, Uuid), Error> {
    sqlx::query_as(
        r"
        SELECT u.id, s.id
        FROM users u
        JOIN sessions s ON s.user_id=u.id
        WHERE s.token_hash=$1
        AND s.revoked_at IS NULL
        AND NOT u.disabled
        FOR SHARE OF u
        ",
    )
    .bind(hash)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?
    .ok_or(Error::Unauthenticated)
}

/// Re-validate database-time expiry, idle window, token hash, and enabled user
/// status in a fresh statement after all lock waits, refreshing `last_seen_at`.
pub(super) async fn touch_live_session(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    session_id: Uuid,
    hash: &[u8],
) -> Result<(), Error> {
    let n = sqlx::query(concat!(
        r"
        UPDATE sessions s
        SET last_seen_at=clock_timestamp()
        FROM users u
        WHERE s.id=$1
        AND s.user_id=$2
        AND u.id=s.user_id
        AND NOT u.disabled
        AND s.token_hash=$3
        AND ",
        live_session_predicate!("s."),
    ))
    .bind(session_id)
    .bind(user_id)
    .bind(hash)
    .execute(&mut **tx)
    .await
    .map_err(storage)?
    .rows_affected();
    if n == 1 {
        Ok(())
    } else {
        Err(Error::Unauthenticated)
    }
}

/// Session insertion participates in login's caller-owned transaction only.
pub(super) async fn insert_session(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    token: &str,
    details: SignInDetails<'_>,
) -> Result<Uuid, Error> {
    let session_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO sessions(id,user_id,token_hash,device_label,country_code) VALUES($1,$2,$3,$4,$5)",
    )
    .bind(session_id)
    .bind(user_id)
    .bind(token_hash(token))
    .bind(details.device_label)
    .bind(details.country_code)
    .execute(&mut **tx)
    .await
    .map_err(storage)?;
    Ok(session_id)
}
