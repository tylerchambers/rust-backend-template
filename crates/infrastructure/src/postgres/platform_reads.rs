use super::Database;
use application::platform::{
    AuditLogFilter, PlatformAccount, PlatformAuditEvent, PlatformInvitation, PlatformMembership,
    PlatformOperator, PlatformOrganization, PlatformPage, PlatformProject, PlatformRead,
    TenantResourceFilter,
};
use async_trait::async_trait;
use domain::{
    Error, InvitationId, InvitationStatus, OperatorId, OrganizationId, ProjectId, UserId,
};
use jiff_sqlx::Timestamp;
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

#[derive(sqlx::FromRow)]
struct AccountRow {
    id: Uuid,
    email: String,
    disabled: bool,
    verified_at: Timestamp,
}

impl From<AccountRow> for PlatformAccount {
    fn from(row: AccountRow) -> Self {
        Self {
            id: UserId::from(row.id),
            email: row.email,
            disabled: row.disabled,
            verified_at: row.verified_at.to_jiff(),
        }
    }
}

#[derive(sqlx::FromRow)]
struct OrganizationRow {
    id: Uuid,
    name: String,
    archived: bool,
}

impl From<OrganizationRow> for PlatformOrganization {
    fn from(row: OrganizationRow) -> Self {
        Self {
            id: OrganizationId::from(row.id),
            name: row.name,
            archived: row.archived,
        }
    }
}

#[derive(sqlx::FromRow)]
struct ProjectRow {
    id: Uuid,
    name: String,
    organization_id: Uuid,
    organization_name: String,
    organization_archived: bool,
    archived: bool,
    version: i64,
}

impl From<ProjectRow> for PlatformProject {
    fn from(row: ProjectRow) -> Self {
        Self {
            id: ProjectId::from(row.id),
            name: row.name,
            organization_id: OrganizationId::from(row.organization_id),
            organization_name: row.organization_name,
            organization_archived: row.organization_archived,
            archived: row.archived,
            version: row.version,
        }
    }
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "Mirrors SQL projection flags resolved into InvitationStatus"
)]
#[derive(sqlx::FromRow)]
struct InvitationRow {
    id: Uuid,
    email: String,
    organization_id: Uuid,
    organization_name: String,
    organization_archived: bool,
    is_admin: bool,
    accepted: bool,
    revoked: bool,
    declined: bool,
    expired: bool,
    expires_at: Timestamp,
}

impl TryFrom<InvitationRow> for PlatformInvitation {
    type Error = Error;

    fn try_from(row: InvitationRow) -> Result<Self, Error> {
        Ok(Self {
            id: InvitationId::from(row.id),
            email: row.email,
            organization_id: OrganizationId::from(row.organization_id),
            organization_name: row.organization_name,
            organization_archived: row.organization_archived,
            is_admin: row.is_admin,
            status: InvitationStatus::resolve(
                row.accepted,
                row.revoked,
                row.declined,
                row.expired,
            )?,
            expires_at: row.expires_at.to_jiff(),
        })
    }
}

#[derive(sqlx::FromRow)]
struct OperatorRow {
    id: Uuid,
    email: String,
    revoked: bool,
    created_at: Timestamp,
}

impl From<OperatorRow> for PlatformOperator {
    fn from(row: OperatorRow) -> Self {
        Self {
            id: OperatorId::from(row.id),
            email: row.email,
            revoked: row.revoked,
            created_at: row.created_at.to_jiff(),
        }
    }
}

#[derive(sqlx::FromRow)]
struct MembershipRow {
    account_id: Uuid,
    email: String,
    disabled: bool,
    organization_id: Uuid,
    organization_name: String,
    is_admin: bool,
}

impl From<MembershipRow> for PlatformMembership {
    fn from(row: MembershipRow) -> Self {
        Self {
            account_id: UserId::from(row.account_id),
            email: row.email,
            disabled: row.disabled,
            organization_id: OrganizationId::from(row.organization_id),
            organization_name: row.organization_name,
            is_admin: row.is_admin,
        }
    }
}

#[derive(sqlx::FromRow)]
struct AuditEventRow {
    id: Uuid,
    operator_id: Uuid,
    action: String,
    resource_type: String,
    target_id: Uuid,
    organization_id: Option<Uuid>,
    occurred_at: Timestamp,
    correlation_id: Uuid,
    reason: String,
    reviewed_version: Option<i64>,
}

impl From<AuditEventRow> for PlatformAuditEvent {
    fn from(row: AuditEventRow) -> Self {
        Self {
            id: row.id,
            operator_id: OperatorId::from(row.operator_id),
            action: row.action,
            resource_type: row.resource_type,
            target_id: row.target_id,
            organization_id: row.organization_id.map(OrganizationId::from),
            occurred_at: row.occurred_at.to_jiff(),
            correlation_id: row.correlation_id,
            reason: row.reason,
            reviewed_version: row.reviewed_version,
        }
    }
}

// Each call is a single database transaction: the projection function locks and
// checks the live operator before it reads. Even an empty page requires a bearer.
#[async_trait]
impl PlatformRead for Database {
    async fn accounts(
        &self,
        token: &str,
        page: &PlatformPage,
    ) -> Result<Vec<PlatformAccount>, Error> {
        let rows: Vec<AccountRow> = sqlx::query_as(
            "SELECT id, email, disabled, verified_at
             FROM public.platform_read_accounts($1, NULL, $2, $3) ORDER BY id",
        )
        .bind(token)
        .bind(page.after())
        .bind(page.q())
        .fetch_all(&self.pool)
        .await
        .map_err(storage)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn account(&self, token: &str, id: UserId) -> Result<PlatformAccount, Error> {
        let row: Option<AccountRow> = sqlx::query_as(
            "SELECT id, email, disabled, verified_at
             FROM public.platform_read_accounts($1, $2, NULL, '')",
        )
        .bind(token)
        .bind(id.into_uuid())
        .fetch_optional(&self.pool)
        .await
        .map_err(storage)?;
        row.map(Into::into).ok_or(Error::NotFound)
    }

    async fn organizations(
        &self,
        token: &str,
        page: &PlatformPage,
    ) -> Result<Vec<PlatformOrganization>, Error> {
        let rows: Vec<OrganizationRow> = sqlx::query_as(
            "SELECT id, name, archived
             FROM public.platform_read_organizations($1, NULL, $2, $3) ORDER BY id",
        )
        .bind(token)
        .bind(page.after())
        .bind(page.q())
        .fetch_all(&self.pool)
        .await
        .map_err(storage)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn organization(
        &self,
        token: &str,
        id: OrganizationId,
    ) -> Result<PlatformOrganization, Error> {
        let row: Option<OrganizationRow> = sqlx::query_as(
            "SELECT id, name, archived
             FROM public.platform_read_organizations($1, $2, NULL, '')",
        )
        .bind(token)
        .bind(id.into_uuid())
        .fetch_optional(&self.pool)
        .await
        .map_err(storage)?;
        row.map(Into::into).ok_or(Error::NotFound)
    }

    async fn projects(
        &self,
        token: &str,
        filter: &TenantResourceFilter,
    ) -> Result<Vec<PlatformProject>, Error> {
        let rows: Vec<ProjectRow> = sqlx::query_as(
            "SELECT id, name, organization_id, organization_name, organization_archived, archived, version
             FROM public.platform_read_projects($1, NULL, $2, $3, $4) ORDER BY id",
        )
        .bind(token)
        .bind(filter.after())
        .bind(filter.organization().map(OrganizationId::into_uuid))
        .bind(filter.q())
        .fetch_all(&self.pool)
        .await
        .map_err(storage)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn project(&self, token: &str, id: ProjectId) -> Result<PlatformProject, Error> {
        let row: Option<ProjectRow> = sqlx::query_as(
            "SELECT id, name, organization_id, organization_name, organization_archived, archived, version
             FROM public.platform_read_projects($1, $2, NULL, NULL, '')",
        )
        .bind(token)
        .bind(id.into_uuid())
        .fetch_optional(&self.pool)
        .await
        .map_err(storage)?;
        row.map(Into::into).ok_or(Error::NotFound)
    }

    async fn invitations(
        &self,
        token: &str,
        filter: &TenantResourceFilter,
    ) -> Result<Vec<PlatformInvitation>, Error> {
        let rows: Vec<InvitationRow> = sqlx::query_as(
            "SELECT id, email, organization_id, organization_name, organization_archived, is_admin,
                    accepted, revoked, declined, expired, expires_at
             FROM public.platform_read_invitations($1, NULL, $2, $3, $4) ORDER BY id",
        )
        .bind(token)
        .bind(filter.after())
        .bind(filter.organization().map(OrganizationId::into_uuid))
        .bind(filter.q())
        .fetch_all(&self.pool)
        .await
        .map_err(storage)?;
        rows.into_iter().map(TryInto::try_into).collect()
    }

    async fn invitation(&self, token: &str, id: InvitationId) -> Result<PlatformInvitation, Error> {
        let row: Option<InvitationRow> = sqlx::query_as(
            "SELECT id, email, organization_id, organization_name, organization_archived, is_admin,
                    accepted, revoked, declined, expired, expires_at
             FROM public.platform_read_invitations($1, $2, NULL, NULL, '')",
        )
        .bind(token)
        .bind(id.into_uuid())
        .fetch_optional(&self.pool)
        .await
        .map_err(storage)?;
        row.ok_or(Error::NotFound)?.try_into()
    }

    async fn operators(
        &self,
        token: &str,
        page: &PlatformPage,
    ) -> Result<Vec<PlatformOperator>, Error> {
        let rows: Vec<OperatorRow> = sqlx::query_as(
            "SELECT id, email, revoked, created_at
             FROM public.platform_read_operators($1, NULL, $2, $3) ORDER BY id",
        )
        .bind(token)
        .bind(page.after())
        .bind(page.q())
        .fetch_all(&self.pool)
        .await
        .map_err(storage)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn operator(&self, token: &str, id: OperatorId) -> Result<PlatformOperator, Error> {
        let row: Option<OperatorRow> = sqlx::query_as(
            "SELECT id, email, revoked, created_at
             FROM public.platform_read_operators($1, $2, NULL, '')",
        )
        .bind(token)
        .bind(id.into_uuid())
        .fetch_optional(&self.pool)
        .await
        .map_err(storage)?;
        row.map(Into::into).ok_or(Error::NotFound)
    }

    async fn account_memberships(
        &self,
        token: &str,
        id: UserId,
        page: &PlatformPage,
    ) -> Result<Vec<PlatformMembership>, Error> {
        let rows: Vec<MembershipRow> = sqlx::query_as(
            "SELECT account_id, email, disabled, organization_id, organization_name, is_admin
             FROM public.platform_read_account_memberships($1, $2, $3, $4) ORDER BY organization_id",
        )
        .bind(token)
        .bind(id.into_uuid())
        .bind(page.after())
        .bind(page.q())
        .fetch_all(&self.pool)
        .await
        .map_err(storage)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn organization_members(
        &self,
        token: &str,
        id: OrganizationId,
        page: &PlatformPage,
    ) -> Result<Vec<PlatformMembership>, Error> {
        let rows: Vec<MembershipRow> = sqlx::query_as(
            "SELECT account_id, email, disabled, organization_id, organization_name, is_admin
             FROM public.platform_read_organization_members($1, $2, $3, $4) ORDER BY account_id",
        )
        .bind(token)
        .bind(id.into_uuid())
        .bind(page.after())
        .bind(page.q())
        .fetch_all(&self.pool)
        .await
        .map_err(storage)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    async fn audit_log(
        &self,
        token: &str,
        filter: &AuditLogFilter,
    ) -> Result<Vec<PlatformAuditEvent>, Error> {
        let rows: Vec<AuditEventRow> = sqlx::query_as(
            "SELECT id, operator_id, action, resource_type, target_id, organization_id, occurred_at, correlation_id, reason, reviewed_version
             FROM public.platform_read_audit_log($1, $2, $3, $4, $5, $6, $7, $8) ORDER BY occurred_at DESC, id DESC",
        )
        .bind(token)
        .bind(filter.after())
        .bind(filter.actor().map(OperatorId::into_uuid))
        .bind(filter.action())
        .bind(filter.resource_type())
        .bind(filter.from().map(Timestamp::from))
        .bind(filter.until().map(Timestamp::from))
        .bind(filter.q())
        .fetch_all(&self.pool)
        .await
        .map_err(storage)?;
        Ok(rows.into_iter().map(Into::into).collect())
    }
}
