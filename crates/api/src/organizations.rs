use crate::{
    authentication::actor,
    error::{ApiError, ErrorBody},
    pagination::UuidCursor,
    state::State,
};
use axum::{
    Json,
    extract::{Path, Query, State as Extract},
    http::{HeaderMap, StatusCode},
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

#[utoipa::path(
    post,
    path="/v1/organizations",
    request_body=CreateOrganizationRequest,
    security(("session"=[])),
    params(
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
    ),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=201,description="Organization created",body=OrganizationResponse),
    )
)]
pub(crate) async fn create_org(
    Extract(state): Extract<State>,
    headers: HeaderMap,
    Json(input): Json<CreateOrganizationRequest>,
) -> Result<(StatusCode, Json<OrganizationResponse>), ApiError> {
    let actor = actor(&state, &headers).await?;
    let id = state.organizations.create(&actor, input.name).await?;
    Ok((
        StatusCode::CREATED,
        Json(OrganizationResponse { id: id.into_uuid() }),
    ))
}

#[utoipa::path(
    get,
    path="/v1/organizations",
    params(
        ("after"=Option<Uuid>,Query,description="Exclusive organization ID cursor; at most 50 rows"),
    ),
    security(("session"=[])),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=200,description="Page of the current account's organizations",body=Vec<OrganizationSummaryResponse>),
    )
)]
pub(crate) async fn list_organizations(
    Extract(state): Extract<State>,
    Query(page): Query<UuidCursor>,
    headers: HeaderMap,
) -> Result<Json<Vec<OrganizationSummaryResponse>>, ApiError> {
    let actor = actor(&state, &headers).await?;
    Ok(Json(
        state
            .organizations
            .list(&actor, page.after.map(Into::into))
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
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=200,description="Organization summary",body=OrganizationSummaryResponse),
    )
)]
pub(crate) async fn get_organization(
    Extract(state): Extract<State>,
    Path(org): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<OrganizationSummaryResponse>, ApiError> {
    let actor = actor(&state, &headers).await?;
    let summary = state.organizations.get(&actor, org.into()).await?;
    Ok(Json(OrganizationSummaryResponse {
        id: summary.id.into_uuid(),
        name: summary.name,
        is_admin: summary.is_admin,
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
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
    ),
    security(("session"=[])),
    responses(
        (status=204,description="Organization renamed by a current administrator"),
        (status="default",description="Stable JSON error envelope, including validation, authentication, authorization and availability failures",body=ErrorBody),
    )
)]
pub(crate) async fn rename_organization(
    Extract(state): Extract<State>,
    Path(org): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<RenameOrganizationRequest>,
) -> Result<StatusCode, ApiError> {
    let actor = actor(&state, &headers).await?;
    state
        .organizations
        .rename(&actor, org.into(), &input.name)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete, path="/v1/organizations/{organization}",
    params(
        ("organization"=Uuid,Path),
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
    ),
    security(("session"=[])),
    responses(
        (status=204,description="Organization and its contents deleted by a current administrator"),
        (status="default",description="Stable JSON error envelope, including authentication, authorization and availability failures",body=ErrorBody),
    )
)]
pub(crate) async fn delete_organization(
    Extract(state): Extract<State>,
    Path(org): Path<Uuid>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let actor = actor(&state, &headers).await?;
    state.organizations.delete(&actor, org.into()).await?;
    Ok(StatusCode::NO_CONTENT)
}
