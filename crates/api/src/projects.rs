use crate::{
    authentication::actor,
    error::{ApiError, ErrorBody},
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

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RenameProjectRequest {
    name: String,
    version: i64,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectStatusRequest {
    archived: bool,
    version: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DeleteProjectQuery {
    version: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ProjectPage {
    after: Option<Uuid>,
    q: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct ProjectResponse {
    id: Uuid,
    organization_id: Uuid,
    name: String,
    version: i64,
    archived: bool,
}
impl From<domain::Project> for ProjectResponse {
    fn from(p: domain::Project) -> Self {
        Self {
            id: p.id.into_uuid(),
            organization_id: p.organization_id.into_uuid(),
            name: p.name,
            version: p.version,
            archived: p.archived,
        }
    }
}

#[utoipa::path(
    post,
    path="/v1/organizations/{organization}/projects",
    params(
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
        ("organization"=Uuid,Path),
    ),
    request_body=CreateProjectRequest,
    security(("session"=[])),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=201,description="Project created",body=ProjectResponse),
    )
)]
pub(crate) async fn create_project(
    Extract(state): Extract<State>,
    Path(org): Path<Uuid>,
    headers: HeaderMap,
    Json(input): Json<CreateProjectRequest>,
) -> Result<(StatusCode, Json<ProjectResponse>), ApiError> {
    let actor = actor(&state, &headers).await?;
    Ok((
        StatusCode::CREATED,
        Json(
            state
                .projects
                .create(&actor, org.into(), input.name)
                .await?
                .into(),
        ),
    ))
}

#[utoipa::path(
    get,
    path="/v1/organizations/{organization}/projects",
    params(
        ("organization"=Uuid,Path),
        ("after"=Option<Uuid>,Query,description="Exclusive project ID cursor; at most 50 rows"),
        ("q"=Option<String>,Query,description="Case-insensitive literal name prefix (1–120 characters). Searches the asynchronous index; omit to list current projects."),
    ),
    security(("session"=[])),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=200,description="Page of organization projects",body=Vec<ProjectResponse>),
    )
)]
pub(crate) async fn list_projects(
    Extract(state): Extract<State>,
    Path(org): Path<Uuid>,
    Query(page): Query<ProjectPage>,
    headers: HeaderMap,
) -> Result<Json<Vec<ProjectResponse>>, ApiError> {
    let actor = actor(&state, &headers).await?;
    let after = page.after.map(Into::into);
    let projects = if let Some(prefix) = page.q {
        state
            .projects
            .search(&actor, org.into(), &prefix, after)
            .await?
    } else {
        state.projects.list(&actor, org.into(), after).await?
    };
    Ok(Json(projects.into_iter().map(Into::into).collect()))
}

#[utoipa::path(
    get,
    path="/v1/organizations/{organization}/projects/{project}",
    params(
        ("organization"=Uuid,Path),
        ("project"=Uuid,Path),
    ),
    security(("session"=[])),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=200,description="Project details",body=ProjectResponse),
    )
)]
pub(crate) async fn get_project(
    Extract(state): Extract<State>,
    Path((org, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
) -> Result<Json<ProjectResponse>, ApiError> {
    let actor = actor(&state, &headers).await?;
    let project = state.projects.get(&actor, org.into(), id.into()).await?;
    Ok(Json(project.into()))
}

#[utoipa::path(
    patch,
    path="/v1/organizations/{organization}/projects/{project}",
    params(
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
        ("organization"=Uuid,Path),
        ("project"=Uuid,Path),
    ),
    request_body=RenameProjectRequest,
    security(("session"=[])),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=200,description="Renamed project",body=ProjectResponse),
        (status=409,description="Project is archived or the version is stale",body=ErrorBody),
    )
)]
pub(crate) async fn rename_project(
    Extract(state): Extract<State>,
    Path((org, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<RenameProjectRequest>,
) -> Result<Json<ProjectResponse>, ApiError> {
    let actor = actor(&state, &headers).await?;
    Ok(Json(
        state
            .projects
            .rename(&actor, org.into(), id.into(), input.version, input.name)
            .await?
            .into(),
    ))
}

#[utoipa::path(
    patch,
    path="/v1/organizations/{organization}/projects/{project}/status",
    params(
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
        ("organization"=Uuid,Path),
        ("project"=Uuid,Path),
    ),
    request_body=ProjectStatusRequest,
    security(("session"=[])),
    responses(
        (status="default",description="Stable JSON error envelope",body=ErrorBody),
        (status=200,description="Project archived or restored",body=ProjectResponse),
        (status=409,description="Project version or status conflict",body=ErrorBody),
    )
)]
pub(crate) async fn set_project_status(
    Extract(state): Extract<State>,
    Path((org, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Json(input): Json<ProjectStatusRequest>,
) -> Result<Json<ProjectResponse>, ApiError> {
    let actor = actor(&state, &headers).await?;
    let project = state
        .projects
        .set_archived(&actor, org.into(), id.into(), input.version, input.archived)
        .await?;
    Ok(Json(project.into()))
}

#[utoipa::path(
    delete,
    path="/v1/organizations/{organization}/projects/{project}",
    params(
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
        ("organization"=Uuid,Path),
        ("project"=Uuid,Path),
        ("version"=i64,Query,description="Project version reviewed before deletion"),
    ),
    security(("session"=[])),
    responses(
        (status="default",description="Stable JSON error envelope",body=ErrorBody),
        (status=204,description="Project permanently deleted"),
        (status=400,description="Missing or invalid version query parameter",body=ErrorBody),
        (status=403,description="Current organization admin required",body=ErrorBody),
        (status=409,description="Project version conflict",body=ErrorBody),
    )
)]
pub(crate) async fn delete_project(
    Extract(state): Extract<State>,
    Path((org, id)): Path<(Uuid, Uuid)>,
    headers: HeaderMap,
    Query(DeleteProjectQuery { version }): Query<DeleteProjectQuery>,
) -> Result<StatusCode, ApiError> {
    let actor = actor(&state, &headers).await?;
    state
        .projects
        .delete(&actor, org.into(), id.into(), version)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateProjectRequest {
    name: String,
}
