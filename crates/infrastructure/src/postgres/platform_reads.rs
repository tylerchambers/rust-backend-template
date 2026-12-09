#![expect(
    clippy::needless_pass_by_value,
    reason = "SQLx try_map transfers ownership of each PgRow to its mapping function"
)]

use super::Database;
use application::platform::{
    PlatformAccount, PlatformAuditEvent, PlatformFilter, PlatformInvitation, PlatformMembership,
    PlatformOperator, PlatformOrganization, PlatformProject, PlatformRead,
};
use async_trait::async_trait;
use domain::{Error, InvitationStatus};
use jiff_sqlx::Timestamp;
use sqlx::{Row, postgres::PgRow};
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
    super::errors::unavailable(error, "platform_read")
}

fn account(row: PgRow) -> Result<PlatformAccount, sqlx::Error> {
    Ok(PlatformAccount {
        id: row.try_get("id")?,
        email: row.try_get("email")?,
        disabled: row.try_get("disabled")?,
        verified_at: row.try_get::<Timestamp, _>("verified_at")?.to_jiff(),
    })
}

fn organization(row: PgRow) -> Result<PlatformOrganization, sqlx::Error> {
    Ok(PlatformOrganization {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        archived: row.try_get("archived")?,
    })
}

fn project(row: PgRow) -> Result<PlatformProject, sqlx::Error> {
    Ok(PlatformProject {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        organization_id: row.try_get("organization_id")?,
        organization_name: row.try_get("organization_name")?,
        organization_archived: row.try_get("organization_archived")?,
        archived: row.try_get("archived")?,
        version: row.try_get("version")?,
    })
}

fn invitation(row: PgRow) -> Result<PlatformInvitation, sqlx::Error> {
    Ok(PlatformInvitation {
        id: row.try_get("id")?,
        email: row.try_get("email")?,
        organization_id: row.try_get("organization_id")?,
        organization_name: row.try_get("organization_name")?,
        organization_archived: row.try_get("organization_archived")?,
        is_admin: row.try_get("is_admin")?,
        status: InvitationStatus::resolve(
            row.try_get("accepted")?,
            row.try_get("revoked")?,
            row.try_get("declined")?,
            row.try_get("expired")?,
        )
        .map_err(|error| sqlx::Error::Decode(Box::new(error)))?,
        expires_at: row.try_get::<Timestamp, _>("expires_at")?.to_jiff(),
    })
}

fn operator(row: PgRow) -> Result<PlatformOperator, sqlx::Error> {
    Ok(PlatformOperator {
        id: row.try_get("id")?,
        email: row.try_get("email")?,
        revoked: row.try_get("revoked")?,
        created_at: row.try_get::<Timestamp, _>("created_at")?.to_jiff(),
    })
}

fn membership(row: PgRow) -> Result<PlatformMembership, sqlx::Error> {
    Ok(PlatformMembership {
        account_id: row.try_get("account_id")?,
        email: row.try_get("email")?,
        disabled: row.try_get("disabled")?,
        organization_id: row.try_get("organization_id")?,
        organization_name: row.try_get("organization_name")?,
        is_admin: row.try_get("is_admin")?,
    })
}

fn audit_event(row: PgRow) -> Result<PlatformAuditEvent, sqlx::Error> {
    Ok(PlatformAuditEvent {
        id: row.try_get("id")?,
        operator_id: row.try_get("operator_id")?,
        action: row.try_get("action")?,
        resource_type: row.try_get("resource_type")?,
        target_id: row.try_get("target_id")?,
        organization_id: row.try_get("organization_id")?,
        occurred_at: row.try_get::<Timestamp, _>("occurred_at")?.to_jiff(),
        correlation_id: row.try_get("correlation_id")?,
        reason: row.try_get("reason")?,
        reviewed_version: row.try_get("reviewed_version")?,
    })
}

// Each call is a single database transaction: the projection function locks and
// checks the live operator before it reads. Even an empty page requires a bearer.
#[async_trait]
impl PlatformRead for Database {
    async fn accounts(
        &self,
        token: &str,
        filter: &PlatformFilter,
    ) -> Result<Vec<PlatformAccount>, Error> {
        sqlx::query(
            "SELECT id, email, disabled, verified_at
             FROM public.platform_read_accounts($1, NULL, $2, $3) ORDER BY id",
        )
        .bind(token)
        .bind(filter.after)
        .bind(&filter.q)
        .try_map(account)
        .fetch_all(&self.pool)
        .await
        .map_err(storage)
    }

    async fn account(&self, token: &str, id: Uuid) -> Result<PlatformAccount, Error> {
        sqlx::query(
            "SELECT id, email, disabled, verified_at
             FROM public.platform_read_accounts($1, $2, NULL, '')",
        )
        .bind(token)
        .bind(id)
        .try_map(account)
        .fetch_optional(&self.pool)
        .await
        .map_err(storage)?
        .ok_or(Error::NotFound)
    }

    async fn organizations(
        &self,
        token: &str,
        filter: &PlatformFilter,
    ) -> Result<Vec<PlatformOrganization>, Error> {
        sqlx::query(
            "SELECT id, name, archived
             FROM public.platform_read_organizations($1, NULL, $2, $3) ORDER BY id",
        )
        .bind(token)
        .bind(filter.after)
        .bind(&filter.q)
        .try_map(organization)
        .fetch_all(&self.pool)
        .await
        .map_err(storage)
    }

    async fn organization(&self, token: &str, id: Uuid) -> Result<PlatformOrganization, Error> {
        sqlx::query(
            "SELECT id, name, archived
             FROM public.platform_read_organizations($1, $2, NULL, '')",
        )
        .bind(token)
        .bind(id)
        .try_map(organization)
        .fetch_optional(&self.pool)
        .await
        .map_err(storage)?
        .ok_or(Error::NotFound)
    }

    async fn projects(
        &self,
        token: &str,
        filter: &PlatformFilter,
    ) -> Result<Vec<PlatformProject>, Error> {
        sqlx::query(
            "SELECT id, name, organization_id, organization_name, organization_archived, archived, version
             FROM public.platform_read_projects($1, NULL, $2, $3, $4) ORDER BY id",
        )
        .bind(token)
        .bind(filter.after)
        .bind(filter.organization)
        .bind(&filter.q)
        .try_map(project)
        .fetch_all(&self.pool)
        .await
        .map_err(storage)
    }

    async fn project(&self, token: &str, id: Uuid) -> Result<PlatformProject, Error> {
        sqlx::query(
            "SELECT id, name, organization_id, organization_name, organization_archived, archived, version
             FROM public.platform_read_projects($1, $2, NULL, NULL, '')",
        )
        .bind(token)
        .bind(id)
        .try_map(project)
        .fetch_optional(&self.pool)
        .await
        .map_err(storage)?
        .ok_or(Error::NotFound)
    }

    async fn invitations(
        &self,
        token: &str,
        filter: &PlatformFilter,
    ) -> Result<Vec<PlatformInvitation>, Error> {
        sqlx::query(
            "SELECT id, email, organization_id, organization_name, organization_archived, is_admin,
                    accepted, revoked, declined, expired, expires_at
             FROM public.platform_read_invitations($1, NULL, $2, $3, $4) ORDER BY id",
        )
        .bind(token)
        .bind(filter.after)
        .bind(filter.organization)
        .bind(&filter.q)
        .try_map(invitation)
        .fetch_all(&self.pool)
        .await
        .map_err(storage)
    }

    async fn invitation(&self, token: &str, id: Uuid) -> Result<PlatformInvitation, Error> {
        sqlx::query(
            "SELECT id, email, organization_id, organization_name, organization_archived, is_admin,
                    accepted, revoked, declined, expired, expires_at
             FROM public.platform_read_invitations($1, $2, NULL, NULL, '')",
        )
        .bind(token)
        .bind(id)
        .try_map(invitation)
        .fetch_optional(&self.pool)
        .await
        .map_err(storage)?
        .ok_or(Error::NotFound)
    }

    async fn operators(
        &self,
        token: &str,
        filter: &PlatformFilter,
    ) -> Result<Vec<PlatformOperator>, Error> {
        sqlx::query(
            "SELECT id, email, revoked, created_at
             FROM public.platform_read_operators($1, NULL, $2, $3) ORDER BY id",
        )
        .bind(token)
        .bind(filter.after)
        .bind(&filter.q)
        .try_map(operator)
        .fetch_all(&self.pool)
        .await
        .map_err(storage)
    }

    async fn operator(&self, token: &str, id: Uuid) -> Result<PlatformOperator, Error> {
        sqlx::query(
            "SELECT id, email, revoked, created_at
             FROM public.platform_read_operators($1, $2, NULL, '')",
        )
        .bind(token)
        .bind(id)
        .try_map(operator)
        .fetch_optional(&self.pool)
        .await
        .map_err(storage)?
        .ok_or(Error::NotFound)
    }

    async fn account_memberships(
        &self,
        token: &str,
        id: Uuid,
        filter: &PlatformFilter,
    ) -> Result<Vec<PlatformMembership>, Error> {
        sqlx::query(
            "SELECT account_id, email, disabled, organization_id, organization_name, is_admin
             FROM public.platform_read_account_memberships($1, $2, $3, $4) ORDER BY organization_id",
        )
        .bind(token)
        .bind(id)
        .bind(filter.after)
        .bind(&filter.q)
        .try_map(membership)
        .fetch_all(&self.pool)
        .await
        .map_err(storage)
    }

    async fn organization_members(
        &self,
        token: &str,
        id: Uuid,
        filter: &PlatformFilter,
    ) -> Result<Vec<PlatformMembership>, Error> {
        sqlx::query(
            "SELECT account_id, email, disabled, organization_id, organization_name, is_admin
             FROM public.platform_read_organization_members($1, $2, $3, $4) ORDER BY account_id",
        )
        .bind(token)
        .bind(id)
        .bind(filter.after)
        .bind(&filter.q)
        .try_map(membership)
        .fetch_all(&self.pool)
        .await
        .map_err(storage)
    }

    async fn audit_log(
        &self,
        token: &str,
        filter: &PlatformFilter,
    ) -> Result<Vec<PlatformAuditEvent>, Error> {
        sqlx::query(
            "SELECT id, operator_id, action, resource_type, target_id, organization_id, occurred_at, correlation_id, reason, reviewed_version
             FROM public.platform_read_audit_log($1, $2, $3, $4, $5, $6, $7, $8) ORDER BY occurred_at DESC, id DESC",
        )
        .bind(token)
        .bind(filter.after)
        .bind(filter.actor)
        .bind(filter.action.as_deref())
        .bind(filter.resource_type.as_deref())
        .bind(filter.from.map(Timestamp::from))
        .bind(filter.until.map(Timestamp::from))
        .bind(&filter.q)
        .try_map(audit_event)
        .fetch_all(&self.pool)
        .await
        .map_err(storage)
    }
}
