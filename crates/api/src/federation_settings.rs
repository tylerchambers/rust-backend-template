//! Browser-bound mailbox and linking actions, tenant policy, and operator recovery.
use crate::{
    cookies::{cookie, federation_cookie},
    error::{ApiError, ErrorBody},
    extractors::{AuthenticatedActor, CorrelationId, OperatorToken, SessionToken},
    state::State,
};
use application::{
    Actor,
    federation::MailboxIntent,
    federation_flow::{Connection, FederationFlow},
};
use axum::{
    Json, Router,
    extract::{Path, State as Extract},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use domain::{AuditReason, Error, OrganizationId};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

const BROWSER: &str = "__Host-federation";
const PENDING: &str = "__Host-federation-pending";

pub(crate) fn routes() -> Router<State> {
    Router::new()
        .route(
            "/v1/organizations/{organization}/sso",
            get(organization_sso),
        )
        .route("/v1/account/sign-in-methods", get(sign_in_methods))
        .route(
            "/v1/account/sign-in-methods/{connection}/disconnect",
            post(disconnect_method),
        )
        .route(
            "/v1/auth/federation/pending",
            get(pending_federation).post(confirm_pending_federation),
        )
        .route(
            "/v1/auth/federation/mailbox",
            post(request_federation_mailbox),
        )
        .route(
            "/v1/organizations/{organization}/sso/require",
            post(require_work_sso),
        )
        .route(
            "/v1/organizations/{organization}/sso/disable",
            post(disable_work_sso),
        )
        .route(
            "/v1/organizations/{organization}/sso/reset",
            post(reset_work_binding),
        )
        .route(
            "/v1/admin/organizations/{organization}/sso/recover",
            post(recover_work_sso),
        )
}

fn flow(state: &State) -> Result<&FederationFlow, Error> {
    state.federation.as_deref().ok_or(Error::Unavailable)
}

#[derive(Serialize, ToSchema)]
pub(crate) struct SignInConnection {
    id: String,
    label: String,
}

impl From<Connection> for SignInConnection {
    fn from(c: Connection) -> Self {
        Self {
            id: c.id,
            label: c.label,
        }
    }
}

fn connection(flow: &FederationFlow, id: &str) -> Result<Connection, Error> {
    flow.providers
        .connections()
        .into_iter()
        .find(|c| c.id == id)
        .ok_or(Error::NotFound)
}

#[derive(Serialize, ToSchema)]
pub(crate) struct OrganizationSsoResponse {
    connections: Vec<SignInConnection>,
    #[schema(required)]
    required: Option<String>,
}

#[utoipa::path(
    get,
    path="/v1/organizations/{organization}/sso",
    params(("organization"=Uuid,Path)),
    responses(
        (status=200,description="Configured work sign-in choices for this organization and its current required connection",body=OrganizationSsoResponse),
        (status="default",description="Request rejected or unavailable",body=ErrorBody)
    )
)]
pub(crate) async fn organization_sso(
    Extract(state): Extract<State>,
    Path(id): Path<Uuid>,
) -> Result<Json<OrganizationSsoResponse>, ApiError> {
    let flow = flow(&state)?;
    let organization = OrganizationId::from(id);
    let required = flow.repository.required_connection(organization).await?;
    let connections = flow
        .providers
        .connections()
        .into_iter()
        .filter(|c| c.organization == Some(organization))
        .map(Into::into)
        .collect();
    Ok(Json(OrganizationSsoResponse {
        connections,
        required,
    }))
}

#[derive(Serialize, ToSchema)]
pub(crate) struct SignInMethodsResponse {
    email: String,
    linked: Vec<SignInConnection>,
}

#[utoipa::path(
    get,
    path="/v1/account/sign-in-methods",
    security(("session"=[])),
    responses(
        (status=200,description="Verified local mailbox and linked public sign-in methods",body=SignInMethodsResponse),
        (status="default",description="Request rejected or unavailable",body=ErrorBody)
    )
)]
pub(crate) async fn sign_in_methods(
    Extract(state): Extract<State>,
    AuthenticatedActor(actor): AuthenticatedActor,
    SessionToken(token): SessionToken,
) -> Result<Json<SignInMethodsResponse>, ApiError> {
    let flow = flow(&state)?;
    let links = flow.repository.methods(&actor).await?;
    let account = state.auth.current_account(&token).await?;
    let catalog = flow.providers.connections();
    let linked = links
        .into_iter()
        .map(|link| {
            // Retired connections can still be disconnected.
            let label = catalog
                .iter()
                .find(|c| c.id == link.connection_id)
                .map_or_else(|| link.connection_id.clone(), |c| c.label.clone());
            SignInConnection {
                id: link.connection_id,
                label,
            }
        })
        .collect();
    Ok(Json(SignInMethodsResponse {
        email: account.email,
        linked,
    }))
}

async fn linked_id(flow: &FederationFlow, actor: &Actor, connection: &str) -> Result<Uuid, Error> {
    // The database permits exactly one public link per account and connection.
    flow.repository
        .methods(actor)
        .await?
        .into_iter()
        .find(|link| link.connection_id == connection)
        .map(|link| link.id)
        .ok_or(Error::NotFound)
}

#[utoipa::path(
    post,
    path="/v1/account/sign-in-methods/{connection}/disconnect",
    security(("session"=[])),
    params(("connection"=String,Path,description="Registered connection ID, not the internal link UUID"), ("Origin"=String,Header,description="Exact configured customer origin"), ("x-csrf-token"=String,Header,description="Must match the __Host-csrf cookie")),
    responses(
        (status=204,description="Link disconnected and its issued sessions retired"),
        (status="default",description="Request rejected or unavailable",body=ErrorBody)
    )
)]
pub(crate) async fn disconnect_method(
    Extract(state): Extract<State>,
    AuthenticatedActor(actor): AuthenticatedActor,
    Path(connection): Path<String>,
) -> Result<StatusCode, ApiError> {
    let flow = flow(&state)?;
    let id = linked_id(flow, &actor, &connection).await?;
    flow.repository.disconnect(&actor, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
pub(crate) struct PendingFederationResponse {
    connection: SignInConnection,
    #[schema(required)]
    account_label: Option<String>,
}

fn browser_binding(headers: &HeaderMap) -> Option<String> {
    cookie(headers, BROWSER).filter(|b| b.len() == 64 && b.bytes().all(|c| c.is_ascii_hexdigit()))
}

fn pending_cookies(headers: &HeaderMap) -> Option<(Uuid, String)> {
    Some((
        cookie(headers, PENDING)?.parse().ok()?,
        browser_binding(headers)?,
    ))
}

#[utoipa::path(
    get,
    path="/v1/auth/federation/pending",
    responses(
        (status=200,description="Provider and account label pending confirmation in this browser",body=PendingFederationResponse),
        (status=204,description="No pending identity in this browser"),
        (status="default",description="Request rejected or unavailable",body=ErrorBody)
    )
)]
pub(crate) async fn pending_federation(
    Extract(state): Extract<State>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let Some((id, browser)) = pending_cookies(&headers) else {
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    let flow = flow(&state)?;
    let pending = match flow.repository.pending(id, &browser).await {
        Ok(pending) => pending,
        Err(Error::NotFound) => return Ok(StatusCode::NO_CONTENT.into_response()),
        Err(error) => return Err(error.into()),
    };
    let connection = connection(flow, &pending.connection_id)?.into();
    Ok(Json(PendingFederationResponse {
        connection,
        account_label: pending.label,
    })
    .into_response())
}

#[utoipa::path(
    post,
    path="/v1/auth/federation/pending",
    security(("session"=[])),
    params(("Origin"=String,Header,description="Exact configured customer origin"), ("x-csrf-token"=String,Header,description="Must match the __Host-csrf cookie")),
    responses(
        (status=204,description="Pending binding confirmed by its mailbox-authenticated browser"),
        (status="default",description="Request rejected or unavailable",body=ErrorBody)
    )
)]
pub(crate) async fn confirm_pending_federation(
    Extract(state): Extract<State>,
    AuthenticatedActor(actor): AuthenticatedActor,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let (id, browser) = pending_cookies(&headers).ok_or(Error::NotFound)?;
    let flow = flow(&state)?;
    let pending = flow.repository.pending(id, &browser).await?;
    connection(flow, &pending.connection_id)?;
    flow.repository
        .confirm_pending(id, &browser, &actor)
        .await?;
    let mut expired = federation_cookie(PENDING, String::new());
    expired.make_removal();
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, expired.to_string())],
    )
        .into_response())
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FederationMailboxPurpose {
    Pending,
    Link,
    Disconnect,
    Enroll,
    Test,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FederationMailboxRequest {
    email: String,
    purpose: FederationMailboxPurpose,
    /// Required for every purpose except pending, which uses this browser's pending cookie.
    connection_id: Option<String>,
}

impl FederationMailboxRequest {
    async fn intent<'a>(
        &'a self,
        flow: &FederationFlow,
        actor: Option<&Actor>,
        headers: &HeaderMap,
    ) -> Result<MailboxIntent<'a>, Error> {
        use FederationMailboxPurpose as P;
        if matches!(self.purpose, P::Pending) {
            if self.connection_id.is_some() {
                return Err(Error::Invalid);
            }
            let (pending, _) = pending_cookies(headers).ok_or(Error::NotFound)?;
            return Ok(MailboxIntent::Pending(pending));
        }
        let actor = actor.ok_or(Error::Unauthenticated)?;
        let id = self.connection_id.as_deref().ok_or(Error::Invalid)?;
        if matches!(self.purpose, P::Disconnect) {
            return Ok(MailboxIntent::Disconnect(linked_id(flow, actor, id).await?));
        }
        match (&self.purpose, connection(flow, id)?.organization) {
            (P::Link, None) => Ok(MailboxIntent::Link(id)),
            (P::Enroll, Some(_)) => Ok(MailboxIntent::Enroll(id)),
            (P::Test, Some(_)) => Ok(MailboxIntent::Test(id)),
            _ => Err(Error::NotFound),
        }
    }
}

#[utoipa::path(
    post,
    path="/v1/auth/federation/mailbox",
    request_body=FederationMailboxRequest,
    params(("Origin"=String,Header,description="Exact configured customer origin"), ("x-csrf-token"=String,Header,description="Must match the __Host-csrf cookie")),
    responses(
        (status=202,description="Mailbox challenge accepted; confirm using the existing customer email flow"),
        (status="default",description="Request rejected or unavailable",body=ErrorBody)
    )
)]
pub(crate) async fn request_federation_mailbox(
    Extract(state): Extract<State>,
    authenticated: Result<AuthenticatedActor, ApiError>,
    headers: HeaderMap,
    Json(body): Json<FederationMailboxRequest>,
) -> Result<Response, ApiError> {
    let flow = flow(&state)?;
    let actor = match authenticated {
        Ok(AuthenticatedActor(actor)) => Some(actor),
        // A stale mailbox session must not strand an otherwise anonymous first use.
        Err(ApiError(Error::Unauthenticated))
            if matches!(body.purpose, FederationMailboxPurpose::Pending) =>
        {
            None
        }
        Err(error) => return Err(error),
    };
    let intent = body.intent(flow, actor.as_ref(), &headers).await?;
    let browser = browser_binding(&headers).unwrap_or_else(|| state.secrets.token());
    flow.mailbox
        .request(actor.as_ref(), intent, &body.email, &browser)
        .await?;
    // Refresh the same binding for a full challenge window, including for existing cookies.
    Ok((
        StatusCode::ACCEPTED,
        [(
            header::SET_COOKIE,
            federation_cookie(BROWSER, browser).to_string(),
        )],
    )
        .into_response())
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RequireWorkSsoRequest {
    connection_id: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResetWorkBindingRequest {
    connection_id: String,
    user_id: Uuid,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecoverWorkSsoRequest {
    #[schema(min_length = 1, max_length = 500)]
    reason: String,
}

#[utoipa::path(
    post,
    path="/v1/organizations/{organization}/sso/require",
    security(("session"=[])),
    request_body=RequireWorkSsoRequest,
    params(("organization"=Uuid,Path), ("Origin"=String,Header,description="Exact configured customer origin"), ("x-csrf-token"=String,Header,description="Must match the __Host-csrf cookie")),
    responses(
        (status=204,description="Tested connection now required for workspace access"),
        (status="default",description="Request rejected or unavailable",body=ErrorBody)
    )
)]
pub(crate) async fn require_work_sso(
    Extract(state): Extract<State>,
    AuthenticatedActor(actor): AuthenticatedActor,
    Path(id): Path<Uuid>,
    Json(body): Json<RequireWorkSsoRequest>,
) -> Result<StatusCode, ApiError> {
    let flow = flow(&state)?;
    let org = id.into();
    if connection(flow, &body.connection_id)?.organization != Some(org) {
        return Err(Error::NotFound.into());
    }
    flow.repository
        .set_policy(&actor, org, Some(&body.connection_id))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path="/v1/organizations/{organization}/sso/disable",
    security(("session"=[])),
    params(("organization"=Uuid,Path), ("Origin"=String,Header,description="Exact configured customer origin"), ("x-csrf-token"=String,Header,description="Must match the __Host-csrf cookie")),
    responses(
        (status=204,description="Requirement disabled by an authorized administrator"),
        (status="default",description="Request rejected or unavailable",body=ErrorBody)
    )
)]
pub(crate) async fn disable_work_sso(
    Extract(state): Extract<State>,
    AuthenticatedActor(actor): AuthenticatedActor,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    flow(&state)?
        .repository
        .set_policy(&actor, id.into(), None)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path="/v1/organizations/{organization}/sso/reset",
    security(("session"=[])),
    request_body=ResetWorkBindingRequest,
    params(("organization"=Uuid,Path), ("Origin"=String,Header,description="Exact configured customer origin"), ("x-csrf-token"=String,Header,description="Must match the __Host-csrf cookie")),
    responses(
        (status=204,description="Member work binding and its proofs reset"),
        (status="default",description="Request rejected or unavailable",body=ErrorBody)
    )
)]
pub(crate) async fn reset_work_binding(
    Extract(state): Extract<State>,
    AuthenticatedActor(actor): AuthenticatedActor,
    Path(org): Path<Uuid>,
    Json(body): Json<ResetWorkBindingRequest>,
) -> Result<StatusCode, ApiError> {
    flow(&state)?
        .repository
        .reset_binding(&actor, org.into(), body.user_id.into(), &body.connection_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path="/v1/admin/organizations/{organization}/sso/recover",
    security(("operator"=[])),
    request_body=RecoverWorkSsoRequest,
    params(("organization"=Uuid,Path), ("Origin"=String,Header,description="Exact configured operator origin"), ("x-csrf-token"=String,Header,description="Must match the __Host-csrf cookie")),
    responses(
        (status=204,description="Work SSO disabled with a recorded operator reason"),
        (status="default",description="Request rejected or unavailable",body=ErrorBody)
    )
)]
pub(crate) async fn recover_work_sso(
    Extract(state): Extract<State>,
    OperatorToken(token): OperatorToken,
    CorrelationId(correlation): CorrelationId,
    Path(org): Path<Uuid>,
    Json(body): Json<RecoverWorkSsoRequest>,
) -> Result<StatusCode, ApiError> {
    let reason = AuditReason::parse(&body.reason)?;
    flow(&state)?
        .repository
        .recover_policy(&token, org.into(), reason.as_str(), correlation)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
