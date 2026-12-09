use super::{
    Database,
    authentication::{charge_budget, lock_mailboxes, token_hash},
    invitations::pending_invitation_predicate,
    sessions::{live_session_predicate, touch_live_session},
};
use domain::Error;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

type Tx<'a> = Transaction<'a, Postgres>;
const RECENT_SIGN_IN_MINUTES: i32 = 10;

fn storage(error: sqlx::Error) -> Error {
    super::errors::unavailable(error, "accounts")
}

#[derive(sqlx::FromRow)]
struct Caller {
    user_id: Uuid,
    session_id: Uuid,
    email: String,
    recent_sign_in: bool,
}

impl Caller {
    // Non-locking precheck before discovering which mailbox and tenant locks
    // we need. This snapshot alone never authorizes a mutation.
    async fn resolve<'e>(executor: impl sqlx::PgExecutor<'e>, hash: &[u8]) -> Result<Self, Error> {
        sqlx::query_as(concat!(
            "SELECT u.id AS user_id,s.id AS session_id,u.email,
            s.created_at > clock_timestamp() - make_interval(mins => $2) AS recent_sign_in
            FROM sessions s JOIN users u ON u.id=s.user_id
            WHERE s.token_hash=$1 AND ",
            live_session_predicate!("s.", "u."),
        ))
        .bind(hash)
        .bind(RECENT_SIGN_IN_MINUTES)
        .fetch_optional(executor)
        .await
        .map_err(storage)?
        .ok_or(Error::Unauthenticated)
    }

    fn check_email_change(&self, email: &str) -> Result<(), Error> {
        if !self.recent_sign_in {
            return Err(Error::RecentSignInRequired);
        }
        if self.email == email {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    async fn require_recent_sign_in(&self, tx: &mut Tx<'_>) -> Result<(), Error> {
        let fresh: bool = sqlx::query_scalar(
            "SELECT created_at > clock_timestamp()-make_interval(mins => $2) FROM sessions WHERE id=$1",
        )
        .bind(self.session_id)
        .bind(RECENT_SIGN_IN_MINUTES)
        .fetch_optional(&mut **tx)
        .await
        .map_err(storage)?
        .ok_or(Error::Unauthenticated)?;
        if fresh {
            Ok(())
        } else {
            Err(Error::RecentSignInRequired)
        }
    }

    async fn lock_identity(&self, tx: &mut Tx<'_>) -> Result<(), Error> {
        sqlx::query("SELECT id FROM users WHERE id=$1 AND email=$2 AND NOT disabled FOR UPDATE")
            .bind(self.user_id)
            .bind(&self.email)
            .fetch_optional(&mut **tx)
            .await
            .map_err(storage)?
            .ok_or(Error::Unauthenticated)?;
        Ok(())
    }

    async fn lock_sessions(&self, tx: &mut Tx<'_>) -> Result<(), Error> {
        sqlx::query("SELECT id FROM sessions WHERE user_id=$1 AND revoked_at IS NULL ORDER BY id FOR UPDATE")
            .bind(self.user_id).execute(&mut **tx).await.map_err(storage)?;
        Ok(())
    }

    async fn retire_sessions(&self, tx: &mut Tx<'_>, hash: &[u8]) -> Result<(), Error> {
        // Fresh check after organization, mailbox, identity and session lock waits.
        touch_live_session(tx, self.user_id, self.session_id, hash).await?;
        sqlx::query("UPDATE sessions SET revoked_at=clock_timestamp() WHERE user_id=$1 AND revoked_at IS NULL")
            .bind(self.user_id).execute(&mut **tx).await.map_err(storage)?;
        Ok(())
    }

    async fn affected_organizations(
        &self,
        tx: &mut Tx<'_>,
        membership_owner: Option<Uuid>,
    ) -> Result<Vec<Uuid>, Error> {
        sqlx::query("SELECT set_config('app.discovery_user_id',COALESCE($1::uuid::text,''),true), set_config('app.invitation_recipient',$2,true)")
            .bind(membership_owner).bind(&self.email).execute(&mut **tx).await.map_err(storage)?;
        let orgs = sqlx::query_scalar(concat!(
            "SELECT organization_id FROM memberships WHERE user_id=$1 UNION ",
            "SELECT organization_id FROM invitations WHERE email=$2 AND ",
            pending_invitation_predicate!(),
            " ORDER BY organization_id"
        ))
        .bind(membership_owner)
        .bind(&self.email)
        .fetch_all(&mut **tx)
        .await
        .map_err(storage)?;
        sqlx::query("SELECT set_config('app.discovery_user_id','',true), set_config('app.invitation_recipient','',true)")
            .execute(&mut **tx).await.map_err(storage)?;
        Ok(orgs)
    }

    /// Lock all affected tenants in UUID order, mailbox(es), then the identity.
    /// An issuer in an undiscovered tenant can win the mailbox before us, or
    /// a membership can appear before the identity lock. Never lock that tenant
    /// out of order: return None so the caller restarts in a fresh transaction.
    async fn lock_for_release(
        &self,
        tx: &mut Tx<'_>,
        new_email: Option<&str>,
    ) -> Result<Option<Vec<Uuid>>, Error> {
        // Only erasure touches memberships. Changing an address need not lock
        // tenants where the account is a member but has no pending offers.
        let membership_owner = new_email.is_none().then_some(self.user_id);
        let locked = self.affected_organizations(tx, membership_owner).await?;
        for &org in &locked {
            select_tenant(tx, org).await?;
            sqlx::query("SELECT id FROM organizations WHERE id=$1 FOR NO KEY UPDATE")
                .bind(org)
                .execute(&mut **tx)
                .await
                .map_err(storage)?;
        }
        lock_mailboxes(tx, &self.email, new_email).await?;
        self.lock_identity(tx).await?;
        let current = self.affected_organizations(tx, membership_owner).await?;
        if current.iter().any(|org| locked.binary_search(org).is_err()) {
            return Ok(None);
        }
        Ok(Some(current))
    }

    async fn remove_membership(
        &self,
        tx: &mut Tx<'_>,
        org: Uuid,
        correlation: Uuid,
    ) -> Result<(), Error> {
        let sole_admin: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT FROM public.account_deletion_blocker($1,$2))")
                .bind(org)
                .bind(self.user_id)
                .fetch_one(&mut **tx)
                .await
                .map_err(storage)?;
        if sole_admin {
            return Err(Error::Conflict);
        }
        sqlx::query(
            "WITH removed AS (
            DELETE FROM memberships WHERE user_id=$2 AND organization_id=$1 RETURNING user_id
        ) INSERT INTO audit_events(id,organization_id,actor_id,action,subject,correlation_id)
          SELECT uuidv7(),$1,$2,'membership.removed',user_id,$3 FROM removed",
        )
        .bind(org)
        .bind(self.user_id)
        .bind(correlation)
        .execute(&mut **tx)
        .await
        .map_err(storage)?;
        Ok(())
    }

    async fn revoke_released_invitations(
        &self,
        tx: &mut Tx<'_>,
        org: Uuid,
        correlation: Uuid,
    ) -> Result<(), Error> {
        sqlx::query(concat!(
            "WITH retired AS (UPDATE invitations SET revoked_at=clock_timestamp() ",
            "WHERE organization_id=$1 AND email=$3 AND ",
            pending_invitation_predicate!(),
            " RETURNING id) ",
            "INSERT INTO audit_events(id,organization_id,actor_id,action,subject,correlation_id) ",
            "SELECT uuidv7(),$1,$2,'invitation.revoked',id,$4 FROM retired"
        ))
        .bind(org)
        .bind(self.user_id)
        .bind(&self.email)
        .bind(correlation)
        .execute(&mut **tx)
        .await
        .map_err(storage)?;
        Ok(())
    }
}

async fn select_tenant(tx: &mut Tx<'_>, org: Uuid) -> Result<(), Error> {
    sqlx::query("SELECT set_config('app.organization_id',$1,true)")
        .bind(org.to_string())
        .execute(&mut **tx)
        .await
        .map_err(storage)?;
    Ok(())
}

impl Database {
    async fn has_pending_email_change<'e>(
        executor: impl sqlx::PgExecutor<'e>,
        user_id: Uuid,
    ) -> Result<bool, Error> {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM email_change_proofs WHERE user_id=$1 AND expires_at>clock_timestamp())",
        )
        .bind(user_id)
        .fetch_one(executor)
        .await
        .map_err(storage)
    }

    pub(super) async fn check_email_change_request(
        &self,
        session: &str,
        email: &str,
    ) -> Result<domain::UserId, Error> {
        let caller = Caller::resolve(&self.pool, &token_hash(session)).await?;
        caller.check_email_change(email)?;
        if Self::has_pending_email_change(&self.pool, caller.user_id).await? {
            return Err(Error::Conflict);
        }
        Ok(caller.user_id.into())
    }

    pub(super) async fn store_email_change(
        &self,
        session: &str,
        email: &str,
        proof: &str,
    ) -> Result<(), Error> {
        let hash = token_hash(session);
        let mut tx = riverqueue::database::begin_postgres(&self.pool)
            .await
            .map_err(storage)?;
        let caller = Caller::resolve(&mut *tx, &hash).await?;
        caller.check_email_change(email)?;
        caller.lock_identity(&mut tx).await?;
        let admitted = charge_budget(&mut *tx, &format!("change-email:{}", caller.user_id), 5)
            .await?
            && charge_budget(&mut *tx, email, 5).await?;
        let conflict = if admitted {
            // Take the session lock before its proof row, matching retirement and
            // session cleanup. Check session lifetime/freshness after all waits.
            sqlx::query("SELECT id FROM sessions WHERE id=$1 FOR NO KEY UPDATE")
                .bind(caller.session_id)
                .execute(&mut *tx)
                .await
                .map_err(storage)?;
            sqlx::query(
                "INSERT INTO email_change_proofs(user_id,session_id,new_email,token_hash)
                 VALUES($1,$2,$3,$4) ON CONFLICT(user_id) DO UPDATE SET session_id=EXCLUDED.session_id,
                 new_email=EXCLUDED.new_email, token_hash=EXCLUDED.token_hash, expires_at=EXCLUDED.expires_at
                 WHERE email_change_proofs.expires_at<=clock_timestamp()",
            )
            .bind(caller.user_id)
            .bind(caller.session_id)
            .bind(email)
            .bind(token_hash(proof))
            .execute(&mut *tx)
            .await
            .map_err(storage)?
            .rows_affected() == 0
        } else {
            Self::has_pending_email_change(&mut *tx, caller.user_id).await?
        };
        touch_live_session(&mut tx, caller.user_id, caller.session_id, &hash).await?;
        caller.require_recent_sign_in(&mut tx).await?;
        if conflict {
            // The original request and its budgets stand; do not charge a duplicate.
            return Err(Error::Conflict);
        }
        tx.commit().await.map_err(storage)?;
        if admitted {
            Ok(())
        } else {
            Err(Error::RateLimited)
        }
    }

    pub(super) async fn apply_email_change(
        &self,
        session: &str,
        proof: &str,
        correlation: Uuid,
    ) -> Result<(), Error> {
        let hash = token_hash(session);
        let proof_hash = token_hash(proof);
        let (mut tx, caller, proposed, orgs) = loop {
            let mut tx = riverqueue::database::begin_postgres(&self.pool)
                .await
                .map_err(storage)?;
            let caller = Caller::resolve(&mut *tx, &hash).await?;
            // Re-read and consume after locks; never lock an address supplied by the confirmer.
            let proposed: String = sqlx::query_scalar(
                "SELECT new_email FROM email_change_proofs
                 WHERE user_id=$1 AND session_id=$2 AND token_hash=$3 AND expires_at>clock_timestamp()",
            )
            .bind(caller.user_id)
            .bind(caller.session_id)
            .bind(&proof_hash)
            .fetch_optional(&mut *tx)
            .await
            .map_err(storage)?
            .ok_or(Error::Invalid)?;
            if let Some(orgs) = caller.lock_for_release(&mut tx, Some(&proposed)).await? {
                break (tx, caller, proposed, orgs);
            }
            tx.rollback().await.map_err(storage)?;
        };
        caller.lock_sessions(&mut tx).await?;
        let deadline: jiff_sqlx::Timestamp = sqlx::query_scalar("DELETE FROM email_change_proofs WHERE user_id=$1 AND session_id=$2
            AND token_hash=$3 AND new_email=$4 AND expires_at>clock_timestamp() RETURNING expires_at")
            .bind(caller.user_id).bind(caller.session_id).bind(proof_hash).bind(&proposed)
            .fetch_optional(&mut *tx).await.map_err(storage)?.ok_or(Error::Invalid)?;
        let taken: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE email=$1)")
            .bind(&proposed)
            .fetch_one(&mut *tx)
            .await
            .map_err(storage)?;
        if taken {
            touch_live_session(&mut tx, caller.user_id, caller.session_id, &hash).await?;
            tx.commit().await.map_err(storage)?;
            return Err(Error::Conflict);
        }
        sqlx::query("DELETE FROM magic_links WHERE email=$1 OR email=$2")
            .bind(&caller.email)
            .bind(&proposed)
            .execute(&mut *tx)
            .await
            .map_err(storage)?;
        for org in orgs {
            select_tenant(&mut tx, org).await?;
            caller
                .revoke_released_invitations(&mut tx, org, correlation)
                .await?;
        }
        caller.retire_sessions(&mut tx, &hash).await?;
        let changed = sqlx::query("UPDATE users SET email=$2,verified_at=clock_timestamp() WHERE id=$1 AND $3::timestamptz>clock_timestamp()")
            .bind(caller.user_id).bind(proposed).bind(deadline).execute(&mut *tx).await.map_err(|error| {
                if error.as_database_error().is_some_and(|db| db.constraint()==Some("users_email_key")) {
                    Error::Conflict
                } else { storage(error) }
            })?.rows_affected();
        if changed == 0 {
            return Err(Error::Invalid);
        }
        tx.commit().await.map_err(storage)
    }

    pub(super) async fn account_deletion_blockers(
        &self,
        actor: &application::Actor,
    ) -> Result<Vec<application::authentication::DeletionBlocker>, Error> {
        let mut tx = riverqueue::database::begin_postgres(&self.pool)
            .await
            .map_err(storage)?;
        super::authority::lock_actor(&mut tx, actor).await?;
        super::authority::live_email(&mut tx, actor)
            .await?
            .ok_or(Error::Unauthenticated)?;
        sqlx::query("SELECT set_config('app.discovery_user_id',$1,true)")
            .bind(actor.user_id.to_string())
            .execute(&mut *tx)
            .await
            .map_err(storage)?;
        let rows = sqlx::query_as::<_, (Uuid, String, bool, bool)>(
            "SELECT b.id,b.name,b.archived,b.only_member FROM memberships own
             CROSS JOIN LATERAL public.account_deletion_blocker(own.organization_id,own.user_id) b
             WHERE own.user_id=$1 AND own.is_admin ORDER BY b.name,b.id",
        )
        .bind(actor.user_id.into_uuid())
        .fetch_all(&mut *tx)
        .await
        .map_err(storage)?;
        tx.commit().await.map_err(storage)?;
        Ok(rows
            .into_iter()
            .map(
                |(id, name, archived, only_member)| application::authentication::DeletionBlocker {
                    id: id.into(),
                    name,
                    archived,
                    only_member,
                },
            )
            .collect())
    }

    pub(super) async fn erase_blocking_organization(
        &self,
        session: &str,
        organization: domain::OrganizationId,
        reviewed_archived: bool,
        correlation: Uuid,
    ) -> Result<(), Error> {
        let mut tx = riverqueue::database::begin_postgres(&self.pool)
            .await
            .map_err(storage)?;
        sqlx::query("SELECT public.delete_account_exit_organization($1,$2,$3,$4)")
            .bind(organization.into_uuid())
            .bind(session)
            .bind(reviewed_archived)
            .bind(correlation)
            .execute(&mut *tx)
            .await
            .map_err(|error| {
                if let Some(code) = error
                    .as_database_error()
                    .and_then(sqlx::error::DatabaseError::code)
                {
                    match code.as_ref() {
                        "AE401" => return Error::Unauthenticated,
                        "AE403" => return Error::RecentSignInRequired,
                        "AE404" => return Error::NotFound,
                        "AE409" => return Error::Conflict,
                        _ => {}
                    }
                }
                storage(error)
            })?;
        tx.commit().await.map_err(storage)
    }

    pub(super) async fn erase_account(
        &self,
        session: &str,
        correlation: Uuid,
    ) -> Result<(), Error> {
        let hash = token_hash(session);
        loop {
            let mut tx = riverqueue::database::begin_postgres(&self.pool)
                .await
                .map_err(storage)?;
            let caller = Caller::resolve(&mut *tx, &hash).await?;
            caller.require_recent_sign_in(&mut tx).await?;
            let Some(current) = caller.lock_for_release(&mut tx, None).await? else {
                tx.rollback().await.map_err(storage)?;
                continue;
            };
            caller.lock_sessions(&mut tx).await?;
            for org in current {
                select_tenant(&mut tx, org).await?;
                caller.remove_membership(&mut tx, org, correlation).await?;
                caller
                    .revoke_released_invitations(&mut tx, org, correlation)
                    .await?;
            }
            sqlx::query("DELETE FROM email_change_proofs WHERE user_id=$1")
                .bind(caller.user_id)
                .execute(&mut *tx)
                .await
                .map_err(storage)?;
            sqlx::query("DELETE FROM magic_links WHERE email=$1")
                .bind(&caller.email)
                .execute(&mut *tx)
                .await
                .map_err(storage)?;
            caller.retire_sessions(&mut tx, &hash).await?;
            caller.require_recent_sign_in(&mut tx).await?;
            sqlx::query("UPDATE users SET email=NULL,disabled=true WHERE id=$1")
                .bind(caller.user_id)
                .execute(&mut *tx)
                .await
                .map_err(storage)?;
            return tx.commit().await.map_err(storage);
        }
    }
}
