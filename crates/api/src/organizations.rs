use crate::{
    error::{ApiError, ErrorBody},
    extractors::AuthenticatedActor,
    state::State,
};
use axum::{
    Json,
    extract::{Path, Query, State as Extract},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Serialize, ToSchema)]
pub struct OrganizationResponse {
    id: Uuid,
}

#[derive(Serialize, ToSchema)]
pub struct OrganizationSummaryResponse {
    id: Uuid,
    name: String,
    is_admin: bool,
}

#[derive(Serialize, ToSchema)]
pub struct OrganizationDetailResponse {
    id: Uuid,
    name: String,
    is_admin: bool,
    can_leave: bool,
}

#[utoipa::path(
    post,
    path="/v1/organizations",
    request_body=CreateOrganizationRequest,
    security(("session"=[])),
    responses(
        (status=201,description="Organization created",body=OrganizationResponse),
    )
)]
pub(crate) async fn create_org(
    Extract(state): Extract<State>,
    AuthenticatedActor(actor): AuthenticatedActor,
    Json(input): Json<CreateOrganizationRequest>,
) -> Result<(StatusCode, Json<OrganizationResponse>), ApiError> {
    let id = state.organizations.create(&actor, input.name).await?;
    Ok((
        StatusCode::CREATED,
        Json(OrganizationResponse { id: id.into_uuid() }),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OrganizationPage {
    after: Option<Uuid>,
    #[serde(default)]
    archived: bool,
}

#[utoipa::path(
    get,
    path="/v1/organizations",
    params(
        ("after"=Option<Uuid>,Query,description="Exclusive organization ID cursor; at most 50 rows"),
        ("archived"=Option<bool>,Query,description="List archived organizations only; defaults to active organizations only"),
    ),
    security(("session"=[])),
    responses(
        (status=200,description="Page of the current account's organizations",body=Vec<OrganizationSummaryResponse>),
    )
)]
pub(crate) async fn list_organizations(
    Extract(state): Extract<State>,
    Query(page): Query<OrganizationPage>,
    AuthenticatedActor(actor): AuthenticatedActor,
) -> Result<Json<Vec<OrganizationSummaryResponse>>, ApiError> {
    Ok(Json(
        state
            .organizations
            .list(&actor, page.after.map(Into::into), page.archived)
            .await?
            .into_iter()
            .map(|row| OrganizationSummaryResponse {
                id: row.id.into_uuid(),
                name: row.name,
                is_admin: row.is_admin,
            })
            .collect(),
    ))
}

#[utoipa::path(
    get,
    path="/v1/organizations/{organization}",
    params(
        ("organization"=Uuid,Path),
    ),
    security(("session"=[])),
    responses(
        (status=200,description="Organization and current member capabilities",body=OrganizationDetailResponse),
    )
)]
pub(crate) async fn get_organization(
    Extract(state): Extract<State>,
    Path(org): Path<Uuid>,
    AuthenticatedActor(actor): AuthenticatedActor,
) -> Result<Json<OrganizationDetailResponse>, ApiError> {
    let summary = state.organizations.get(&actor, org.into()).await?;
    Ok(Json(OrganizationDetailResponse {
        id: summary.id.into_uuid(),
        name: summary.name,
        is_admin: summary.is_admin,
        can_leave: summary.can_leave,
    }))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateOrganizationRequest {
    name: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RenameOrganizationRequest {
    name: String,
}

#[utoipa::path(
    patch, path="/v1/organizations/{organization}",
    request_body=RenameOrganizationRequest,
    params(
        ("organization"=Uuid,Path),
    ),
    security(("session"=[])),
    responses(
        (status=204,description="Organization renamed by a current administrator"),
    )
)]
pub(crate) async fn rename_organization(
    Extract(state): Extract<State>,
    Path(org): Path<Uuid>,
    AuthenticatedActor(actor): AuthenticatedActor,
    Json(input): Json<RenameOrganizationRequest>,
) -> Result<StatusCode, ApiError> {
    state
        .organizations
        .rename(&actor, org.into(), &input.name)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post, path="/v1/organizations/{organization}/archive",
    params(
        ("organization"=Uuid,Path),
    ),
    security(("session"=[])),
    responses(
        (status=204,description="Organization archived by a current administrator"),
        (status=409,description="Organization is already archived",body=ErrorBody),
    )
)]
pub(crate) async fn archive_organization(
    Extract(state): Extract<State>,
    Path(org): Path<Uuid>,
    AuthenticatedActor(actor): AuthenticatedActor,
) -> Result<StatusCode, ApiError> {
    state
        .organizations
        .set_archived(&actor, org.into(), true)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post, path="/v1/organizations/{organization}/restore",
    params(
        ("organization"=Uuid,Path),
    ),
    security(("session"=[])),
    responses(
        (status=204,description="Organization restored by a current administrator"),
        (status=409,description="Organization is already active",body=ErrorBody),
    )
)]
pub(crate) async fn restore_organization(
    Extract(state): Extract<State>,
    Path(org): Path<Uuid>,
    AuthenticatedActor(actor): AuthenticatedActor,
) -> Result<StatusCode, ApiError> {
    state
        .organizations
        .set_archived(&actor, org.into(), false)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
