use crate::{
    State,
    authentication::request_id,
    cookies::cookie,
    error::{ApiError, ErrorBody},
    invitations::InvitationStatusResponse,
};
use application::platform::{self as model, PlatformCommand, PlatformFilter};
use axum::{
    Json, Router,
    extract::{Path, Query, State as Extract},
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use domain::Error;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

pub(crate) fn operator_token(headers: &HeaderMap) -> Result<String, Error> {
    cookie(headers, "__Host-operator").ok_or(Error::Unauthenticated)
}

// Response fields are allowlists, not serialized database rows. The HTTP schema and
// conversion share one declaration; changes to the source projections are checked here.
macro_rules! projection {
    ($name:ident { $($field:ident: $ty:ty $(=> $convert:ident)?),+ $(,)? }) => {
        #[derive(Serialize, ToSchema)]
        pub(crate) struct $name { $($field: $ty),+ }
        impl From<model::$name> for $name {
            fn from(row: model::$name) -> Self { Self { $($field: row.$field$(.$convert())?),+ } }
        }
    };
}
projection!(PlatformAccount {
    id: Uuid,
    email: String,
    disabled: bool,
    verified_at: Timestamp
});
projection!(PlatformOrganization {
    id: Uuid,
    name: String,
    archived: bool
});
projection!(PlatformProject {
    id: Uuid,
    name: String,
    organization_id: Uuid,
    organization_name: String,
    organization_archived: bool,
    archived: bool,
    version: i64
});
projection!(PlatformInvitation {
    id: Uuid,
    email: String,
    organization_id: Uuid,
    organization_name: String,
    organization_archived: bool,
    is_admin: bool,
    status: InvitationStatusResponse => into,
    expires_at: Timestamp
});
projection!(PlatformOperator {
    id: Uuid,
    email: String,
    revoked: bool,
    created_at: Timestamp
});
projection!(PlatformMembership {
    account_id: Uuid,
    email: String,
    disabled: bool,
    organization_id: Uuid,
    organization_name: String,
    is_admin: bool
});
projection!(PlatformAuditEvent { id: Uuid, operator_id: Uuid, action: String, resource_type: String, target_id: Uuid, organization_id: Option<Uuid>, occurred_at: Timestamp, correlation_id: Uuid, reason: String, reviewed_version: Option<i64> });
fn search_term(q: String) -> Result<String, Error> {
    if q.chars().count() > 200 {
        return Err(Error::Invalid);
    }
    Ok(q)
}

#[derive(Deserialize, IntoParams, Default)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct Page {
    q: Option<String>,
    /// Exclusive ID from the last row of the previous page.
    after: Option<Uuid>,
}
impl Page {
    fn filter(self) -> Result<PlatformFilter, Error> {
        Ok(PlatformFilter {
            q: search_term(self.q.unwrap_or_default())?,
            after: self.after,
            ..PlatformFilter::default()
        })
    }
}

#[derive(Deserialize, IntoParams, Default)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct TenantResourcePage {
    q: Option<String>,
    after: Option<Uuid>,
    organization: Option<Uuid>,
}
impl TenantResourcePage {
    fn filter(self) -> Result<PlatformFilter, Error> {
        Ok(PlatformFilter {
            q: search_term(self.q.unwrap_or_default())?,
            after: self.after,
            organization: self.organization,
            ..PlatformFilter::default()
        })
    }
}

#[derive(Deserialize, IntoParams, Default)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct AuditPage {
    q: Option<String>,
    after: Option<Uuid>,
    actor: Option<Uuid>,
    action: Option<String>,
    resource_type: Option<String>,
    from: Option<Timestamp>,
    until: Option<Timestamp>,
}
impl AuditPage {
    fn filter(self) -> Result<PlatformFilter, Error> {
        if matches!((self.from, self.until), (Some(from), Some(until)) if from >= until) {
            return Err(Error::Invalid);
        }
        Ok(PlatformFilter {
            q: search_term(self.q.unwrap_or_default())?,
            after: self.after,
            actor: self.actor,
            action: self.action.map(search_term).transpose()?,
            resource_type: self.resource_type.map(search_term).transpose()?,
            from: self.from,
            until: self.until,
            organization: None,
        })
    }
}

macro_rules! collection {
    ($handler:ident, $method:ident, $path:literal, $query:ident, $row:ident) => {
        #[utoipa::path(get, path=$path, tag="Platform administration", security(("operator"=[])), params($query),
            responses((status=200, description="Page of up to 50 resources", body=Vec<$row>), (status="default",description="Request rejected or unavailable",body=ErrorBody)))]
        pub(crate) async fn $handler(Extract(state): Extract<State>, headers: HeaderMap, Query(page): Query<$query>) -> Result<Json<Vec<$row>>, ApiError> {
            let token = operator_token(&headers)?;
            let rows = state.platform.reads().$method(&token, &page.filter()?).await?;
            Ok(Json(rows.into_iter().map(Into::into).collect()))
        }
    };
}
collection!(
    platform_accounts,
    accounts,
    "/v1/admin/accounts",
    Page,
    PlatformAccount
);
collection!(
    platform_organizations,
    organizations,
    "/v1/admin/organizations",
    Page,
    PlatformOrganization
);
collection!(
    platform_projects,
    projects,
    "/v1/admin/projects",
    TenantResourcePage,
    PlatformProject
);
collection!(
    platform_invitations,
    invitations,
    "/v1/admin/invitations",
    TenantResourcePage,
    PlatformInvitation
);
collection!(
    platform_operators,
    operators,
    "/v1/admin/operators",
    Page,
    PlatformOperator
);
collection!(
    platform_audit_log,
    audit_log,
    "/v1/admin/audit-log",
    AuditPage,
    PlatformAuditEvent
);

macro_rules! detail {
    ($handler:ident, $method:ident, $path:literal, $row:ident) => {
        #[utoipa::path(get, path=$path, tag="Platform administration", security(("operator"=[])), params(("id"=Uuid, Path)),
            responses((status=200,description="Current resource",body=$row),(status="default",description="Request rejected or unavailable",body=ErrorBody)))]
        pub(crate) async fn $handler(Extract(state): Extract<State>, headers: HeaderMap, Path(id): Path<Uuid>) -> Result<Json<$row>, ApiError> {
            Ok(Json(state.platform.reads().$method(&operator_token(&headers)?, id).await?.into()))
        }
    };
}
detail!(
    platform_account,
    account,
    "/v1/admin/accounts/{id}",
    PlatformAccount
);
detail!(
    platform_organization,
    organization,
    "/v1/admin/organizations/{id}",
    PlatformOrganization
);
detail!(
    platform_project,
    project,
    "/v1/admin/projects/{id}",
    PlatformProject
);
detail!(
    platform_invitation,
    invitation,
    "/v1/admin/invitations/{id}",
    PlatformInvitation
);
detail!(
    platform_operator,
    operator,
    "/v1/admin/operators/{id}",
    PlatformOperator
);

macro_rules! memberships {
    ($method:ident, $path:literal) => {
        #[utoipa::path(get, path=$path, tag="Platform administration", security(("operator"=[])), params(("id"=Uuid,Path), Page),
            responses((status=200,description="Memberships of the specified resource",body=Vec<PlatformMembership>),(status="default",description="Request rejected or unavailable",body=ErrorBody)))]
        pub(crate) async fn $method(Extract(state): Extract<State>, headers: HeaderMap, Path(id): Path<Uuid>, Query(page): Query<Page>) -> Result<Json<Vec<PlatformMembership>>, ApiError> {
            let rows = state.platform.reads().$method(&operator_token(&headers)?, id, &page.filter()?).await?;
            Ok(Json(rows.into_iter().map(Into::into).collect()))
        }
    };
}
memberships!(account_memberships, "/v1/admin/accounts/{id}/memberships");
memberships!(organization_members, "/v1/admin/organizations/{id}/members");

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct LifecycleRequest {
    reason: String,
}
#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProjectLifecycleRequest {
    reason: String,
    /// The version the operator reviewed, not a freshly fetched replacement.
    version: i64,
}
macro_rules! lifecycle {
    ($handler:ident, $path:literal, $body:ident, $command:ident $(, $version:ident)?) => {
        #[utoipa::path(post, path=$path, tag="Platform administration", security(("operator"=[])), params(("id"=Uuid,Path), ("Origin"=String,Header,description="Exact configured admin origin"), ("x-csrf-token"=String,Header,description="Must match the CSRF cookie")), request_body=$body,
            responses((status=204,description="Transition and administrative audit event committed"),(status="default",description="Request rejected or unavailable",body=ErrorBody)))]
        pub(crate) async fn $handler(Extract(state): Extract<State>, Path(id): Path<Uuid>, headers: HeaderMap, Json(body): Json<$body>) -> Result<StatusCode, ApiError> {
            let command = PlatformCommand::$command $({ $version: body.$version })?;
            state.platform.change(&operator_token(&headers)?, command, id, request_id(&headers)?, &body.reason).await?;
            Ok(StatusCode::NO_CONTENT)
        }
    };
}
lifecycle!(
    suspend_platform_account,
    "/v1/admin/accounts/{id}/suspend",
    LifecycleRequest,
    SuspendAccount
);
lifecycle!(
    restore_platform_account,
    "/v1/admin/accounts/{id}/restore",
    LifecycleRequest,
    RestoreAccount
);
lifecycle!(
    archive_platform_organization,
    "/v1/admin/organizations/{id}/archive",
    LifecycleRequest,
    ArchiveOrganization
);
lifecycle!(
    restore_platform_organization,
    "/v1/admin/organizations/{id}/restore",
    LifecycleRequest,
    RestoreOrganization
);
lifecycle!(
    archive_platform_project,
    "/v1/admin/projects/{id}/archive",
    ProjectLifecycleRequest,
    ArchiveProject,
    version
);
lifecycle!(
    restore_platform_project,
    "/v1/admin/projects/{id}/restore",
    ProjectLifecycleRequest,
    RestoreProject,
    version
);
lifecycle!(
    revoke_platform_invitation,
    "/v1/admin/invitations/{id}/revoke",
    LifecycleRequest,
    RevokeInvitation
);

pub(crate) fn routes() -> Router<State> {
    Router::new()
        .route("/v1/admin/accounts", get(platform_accounts))
        .route("/v1/admin/accounts/{id}", get(platform_account))
        .route(
            "/v1/admin/accounts/{id}/memberships",
            get(account_memberships),
        )
        .route(
            "/v1/admin/accounts/{id}/suspend",
            post(suspend_platform_account),
        )
        .route(
            "/v1/admin/accounts/{id}/restore",
            post(restore_platform_account),
        )
        .route("/v1/admin/organizations", get(platform_organizations))
        .route("/v1/admin/organizations/{id}", get(platform_organization))
        .route(
            "/v1/admin/organizations/{id}/members",
            get(organization_members),
        )
        .route(
            "/v1/admin/organizations/{id}/archive",
            post(archive_platform_organization),
        )
        .route(
            "/v1/admin/organizations/{id}/restore",
            post(restore_platform_organization),
        )
        .route("/v1/admin/projects", get(platform_projects))
        .route("/v1/admin/projects/{id}", get(platform_project))
        .route(
            "/v1/admin/projects/{id}/archive",
            post(archive_platform_project),
        )
        .route(
            "/v1/admin/projects/{id}/restore",
            post(restore_platform_project),
        )
        .route("/v1/admin/invitations", get(platform_invitations))
        .route("/v1/admin/invitations/{id}", get(platform_invitation))
        .route(
            "/v1/admin/invitations/{id}/revoke",
            post(revoke_platform_invitation),
        )
        .route("/v1/admin/operators", get(platform_operators))
        .route("/v1/admin/operators/{id}", get(platform_operator))
        .route("/v1/admin/audit-log", get(platform_audit_log))
}
