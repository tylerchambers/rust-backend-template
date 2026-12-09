use super::{
    Database,
    authentication::lock_mailboxes,
    operator_auth::{append_operator_audit, authorize_operator},
    sessions::retire_user_sessions,
    transaction::{TenantWork, select_tenant},
};
use application::{
    invitations::AuthorizedInvitationTransaction,
    organizations::OrganizationChange,
    platform::{PlatformCommand, PlatformWrite},
    projects::ProjectRepository,
};
use domain::{Error, OrganizationId};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

fn storage(error: sqlx::Error) -> Error {
    if error
        .as_database_error()
        .and_then(sqlx::error::DatabaseError::code)
        .as_deref()
        == Some("OP401")
    {
        return Error::Unauthenticated;
    }
    super::errors::unavailable(error, "platform_lifecycle")
}

#[derive(Clone, Copy)]
enum TenantTarget {
    Organization,
    Project,
    Invitation,
}

impl TenantTarget {
    /// Resolve the owning tenant without impersonating a customer, then use the
    /// normal runtime role and the same organization lock as the tenant writer.
    async fn lock(
        self,
        db: &Database,
        mut tx: Transaction<'static, Postgres>,
        token: &str,
        id: Uuid,
    ) -> Result<TenantWork, Error> {
        let lookup = match self {
            Self::Organization => None,
            Self::Project => Some(
                "SELECT organization_id FROM public.platform_read_projects($1,$2,NULL,NULL,'')",
            ),
            Self::Invitation => Some(
                "SELECT organization_id FROM public.platform_read_invitations($1,$2,NULL,NULL,'')",
            ),
        };
        let organization = if let Some(sql) = lookup {
            sqlx::query_scalar(sql)
                .bind(token)
                .bind(id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(storage)?
                .ok_or(Error::NotFound)?
        } else {
            id
        };
        select_tenant(&mut tx, organization)
            .await
            .map_err(storage)?;
        let lock = match self {
            Self::Organization => "SELECT archived FROM organizations WHERE id=$1 FOR UPDATE",
            Self::Project => "SELECT archived FROM organizations WHERE id=$1 FOR KEY SHARE",
            Self::Invitation => "SELECT archived FROM organizations WHERE id=$1 FOR NO KEY UPDATE",
        };
        let archived: bool = sqlx::query_scalar(lock)
            .bind(organization)
            .fetch_optional(&mut *tx)
            .await
            .map_err(storage)?
            .ok_or(Error::NotFound)?;
        if archived && !matches!(self, Self::Organization) {
            return Err(Error::Conflict);
        }
        Ok(TenantWork {
            tx,
            organization,
            db: db.clone(),
        })
    }
}

async fn lock_admin_organizations(
    tx: &mut Transaction<'_, Postgres>,
    token: &str,
    account: Uuid,
) -> Result<Vec<Uuid>, Error> {
    let orgs = sqlx::query_scalar::<_, Uuid>(
        "SELECT org FROM public.platform_admin_organizations($1,$2) AS org ORDER BY org",
    )
    .bind(token)
    .bind(account)
    .fetch_all(&mut **tx)
    .await
    .map_err(storage)?;
    for &org in &orgs {
        select_tenant(tx, org).await.map_err(storage)?;
        sqlx::query("SELECT id FROM organizations WHERE id=$1 FOR NO KEY UPDATE")
            .bind(org)
            .execute(&mut **tx)
            .await
            .map_err(storage)?;
    }
    Ok(orgs)
}

enum AccountChange {
    Applied,
    LockSetChanged,
}

async fn set_suspended(
    tx: &mut Transaction<'_, Postgres>,
    token: &str,
    id: Uuid,
    suspended: bool,
) -> Result<AccountChange, Error> {
    // Tombstones have no mailbox. Never reactivate them, even if their old
    // address has since been registered by another account.
    let email: String =
        sqlx::query_scalar("SELECT email FROM users WHERE id=$1 AND email IS NOT NULL")
            .bind(id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(storage)?
            .ok_or(Error::NotFound)?;
    let orgs = if suspended {
        lock_admin_organizations(tx, token, id).await?
    } else {
        Vec::new()
    };
    lock_mailboxes(tx, &email, None).await?;
    let (same_mailbox, disabled): (bool, bool) = sqlx::query_as(
        "SELECT email=$2,disabled FROM users WHERE id=$1 AND email IS NOT NULL FOR UPDATE",
    )
    .bind(id)
    .bind(&email)
    .fetch_optional(&mut **tx)
    .await
    .map_err(storage)?
    .ok_or(Error::NotFound)?;
    if !same_mailbox {
        return Ok(AccountChange::LockSetChanged);
    }
    if disabled == suspended {
        return Err(Error::Conflict);
    }
    if suspended {
        // An organization creation, invitation acceptance or promotion can
        // commit between discovery and the identity lock. Never acquire that
        // newly discovered organization lock after the identity lock.
        let missed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM public.platform_admin_organizations($1,$2) AS org
             WHERE NOT (org = ANY($3::uuid[])))",
        )
        .bind(token)
        .bind(id)
        .bind(&orgs)
        .fetch_one(&mut **tx)
        .await
        .map_err(storage)?;
        if missed {
            return Ok(AccountChange::LockSetChanged);
        }
        let blocked: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT FROM unnest($1::uuid[]) AS org
             CROSS JOIN LATERAL public.account_deletion_blocker(org,$2))",
        )
        .bind(&orgs)
        .bind(id)
        .fetch_one(&mut **tx)
        .await
        .map_err(storage)?;
        if blocked {
            return Err(Error::Conflict);
        }
        retire_user_sessions(tx, id).await?;
    }
    // Break-glass disablement revokes sessions but leaves their email-change proofs.
    sqlx::query("DELETE FROM email_change_proofs WHERE user_id=$1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(storage)?;
    // No sign-in challenge issued before or during suspension can be redeemed
    // after restoration. Retain the consumed code tag for the normal reuse guard.
    sqlx::query("UPDATE magic_links SET consumed_at=clock_timestamp() WHERE email=$1 AND consumed_at IS NULL")
        .bind(&email).execute(&mut **tx).await.map_err(storage)?;
    sqlx::query("UPDATE users SET disabled=$2 WHERE id=$1")
        .bind(id)
        .bind(suspended)
        .execute(&mut **tx)
        .await
        .map_err(storage)?;
    Ok(AccountChange::Applied)
}

struct AppliedCommand {
    action: &'static str,
    resource: &'static str,
    target_id: Uuid,
    org: Option<Uuid>,
    reviewed_version: Option<i64>,
}

enum CommandOutcome {
    Applied(AppliedCommand),
    Retry,
}

async fn apply_command(
    db: &Database,
    mut tx: Transaction<'static, Postgres>,
    token: &str,
    command: PlatformCommand,
    correlation: Uuid,
) -> Result<(Transaction<'static, Postgres>, CommandOutcome), Error> {
    use PlatformCommand::{
        ArchiveOrganization, ArchiveProject, RestoreAccount, RestoreOrganization, RestoreProject,
        RevokeInvitation, SuspendAccount,
    };
    match command {
        SuspendAccount(id) | RestoreAccount(id) => {
            let suspend = matches!(command, SuspendAccount(_));
            let raw_id = id.into_uuid();
            if let AccountChange::LockSetChanged =
                set_suspended(&mut tx, token, raw_id, suspend).await?
            {
                return Ok((tx, CommandOutcome::Retry));
            }
            let action = if suspend {
                "account.suspended"
            } else {
                "account.restored"
            };
            Ok((
                tx,
                CommandOutcome::Applied(AppliedCommand {
                    action,
                    resource: "account",
                    target_id: raw_id,
                    org: None,
                    reviewed_version: None,
                }),
            ))
        }
        ArchiveOrganization(id) | RestoreOrganization(id) => {
            let raw_id = id.into_uuid();
            let mut work = TenantTarget::Organization
                .lock(db, tx, token, raw_id)
                .await?;
            let archive = matches!(command, ArchiveOrganization(_));
            work.set_archived(archive, correlation).await?;
            let action = if archive {
                "organization.archived"
            } else {
                "organization.restored"
            };
            Ok((
                work.tx,
                CommandOutcome::Applied(AppliedCommand {
                    action,
                    resource: "organization",
                    target_id: raw_id,
                    org: Some(raw_id),
                    reviewed_version: None,
                }),
            ))
        }
        ArchiveProject { id, version } | RestoreProject { id, version } => {
            let raw_id = id.into_uuid();
            let mut work = TenantTarget::Project.lock(db, tx, token, raw_id).await?;
            let archive = matches!(command, ArchiveProject { .. });
            let mut project = work.load_project(id).await?;
            project.set_archived(version, archive)?;
            work.save_project(&project, version).await?;
            work.enqueue_project_change(project.id, correlation).await?;
            let action = if archive {
                "project.archived"
            } else {
                "project.restored"
            };
            Ok((
                work.tx,
                CommandOutcome::Applied(AppliedCommand {
                    action,
                    resource: "project",
                    target_id: raw_id,
                    org: Some(work.organization),
                    reviewed_version: Some(version),
                }),
            ))
        }
        RevokeInvitation(id) => {
            let raw_id = id.into_uuid();
            let mut work = TenantTarget::Invitation.lock(db, tx, token, raw_id).await?;
            work.revoke_invitation(id).await?;
            Ok((
                work.tx,
                CommandOutcome::Applied(AppliedCommand {
                    action: "invitation.revoked",
                    resource: "invitation",
                    target_id: raw_id,
                    org: Some(work.organization),
                    reviewed_version: None,
                }),
            ))
        }
    }
}

#[async_trait::async_trait]
impl PlatformWrite for Database {
    async fn change(
        &self,
        token: &str,
        command: PlatformCommand,
        correlation: Uuid,
        reason: &str,
    ) -> Result<Option<OrganizationId>, Error> {
        loop {
            let mut tx = riverqueue::database::begin_postgres(&self.pool)
                .await
                .map_err(storage)?;
            authorize_operator(&mut tx, token).await?;
            let (mut tx, outcome) = apply_command(self, tx, token, command, correlation).await?;
            let applied = match outcome {
                CommandOutcome::Applied(applied) => applied,
                CommandOutcome::Retry => {
                    tx.rollback().await.map_err(storage)?;
                    continue;
                }
            };
            // The audit writer validates database-time session expiry again
            // after all lock waits. Failure rolls back the mutation and jobs.
            append_operator_audit(
                &mut tx,
                token,
                applied.action,
                applied.resource,
                applied.target_id,
                applied.org,
                correlation,
                reason,
                applied.reviewed_version,
            )
            .await?;
            tx.commit().await.map_err(storage)?;
            return Ok(if applied.reviewed_version.is_some() {
                applied.org.map(OrganizationId::from)
            } else {
                None
            });
        }
    }
}
