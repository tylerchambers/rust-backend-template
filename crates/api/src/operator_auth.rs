use crate::{
    cookies::{operator_cookie, operator_signed_out_response},
    error::{ApiError, ErrorBody},
    extractors::{CorrelationId, OperatorToken},
    platform::PlatformOperator,
    state::State,
};
use axum::{
    Json, Router,
    extract::{Path, State as Extract},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use domain::OperatorId;
use serde::Deserialize;
use utoipa::ToSchema;
use uuid::Uuid;

pub(crate) fn routes() -> Router<State> {
    Router::new()
        .route("/v1/admin/auth/request", post(operator_request))
        .route("/v1/admin/auth/confirm", post(operator_confirm))
        .route("/v1/admin/auth/confirmation", get(operator_confirmation))
        .route("/v1/admin/auth/logout", post(operator_logout))
        .route("/v1/admin/me", get(operator_me))
        .route("/v1/admin/operators", post(provision_operator))
        .route("/v1/admin/operators/{id}/revoke", post(revoke_operator))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct OperatorLoginRequest {
    email: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct OperatorLoginConfirmation {
    email: String,
    #[schema(pattern = "^[0-9]{6}$")]
    code: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct OperatorProvisionRequest {
    email: String,
    #[schema(min_length = 1, max_length = 500)]
    reason: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct OperatorRevokeRequest {
    #[schema(min_length = 1, max_length = 500)]
    reason: String,
}

#[utoipa::path(
    get, path="/v1/admin/auth/confirmation",
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=200,body=String,content_type="text/html",description="Sets the operator host's CSRF cookie without issuing a session; use SDK parseAs: text"),
    )
)]
pub(crate) async fn operator_confirmation(state: Extract<State>) -> Response {
    crate::authentication::confirmation(state).await
}

#[utoipa::path(
    post, path="/v1/admin/auth/request", request_body=OperatorLoginRequest,
    params(
        ("Origin"=String,Header,description="Exact configured admin origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
    ),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=202,description="Accepted without waiting for email; delivery is attempted only for active operators"),
        (status=429,description="Sign-in budget exhausted",body=ErrorBody),
        (status=503,description="Request could not be admitted or stored",body=ErrorBody),
    )
)]
pub(crate) async fn operator_request(
    Extract(state): Extract<State>,
    Json(input): Json<OperatorLoginRequest>,
) -> Result<StatusCode, ApiError> {
    state.operator_auth.request(&input.email).await?;
    Ok(StatusCode::ACCEPTED)
}

#[utoipa::path(
    post, path="/v1/admin/auth/confirm", request_body=OperatorLoginConfirmation,
    params(
        ("Origin"=String,Header,description="Exact configured admin origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
    ),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=204,description="Mailbox verified and __Host-operator cookie issued"),
        (status=401,description="Invalid, expired or used operator code",body=ErrorBody),
        (status=429,description="Confirmation budget exhausted",body=ErrorBody),
    )
)]
pub(crate) async fn operator_confirm(
    Extract(state): Extract<State>,
    Json(input): Json<OperatorLoginConfirmation>,
) -> Result<Response, ApiError> {
    let token = state
        .operator_auth
        .confirm(&input.email, &input.code)
        .await?;
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, operator_cookie(token).to_string())],
    )
        .into_response())
}

#[utoipa::path(
    post, path="/v1/admin/auth/logout", security(("operator"=[])),
    params(
        ("Origin"=String,Header,description="Exact configured admin origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
    ),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=204,description="Operator session ended; customer sessions are unchanged"),
    )
)]
pub(crate) async fn operator_logout(
    Extract(state): Extract<State>,
    OperatorToken(token): OperatorToken,
) -> Result<Response, ApiError> {
    state.operator_auth.logout(&token).await?;
    Ok(operator_signed_out_response())
}

#[utoipa::path(
    get, path="/v1/admin/me", security(("operator"=[])),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=200,description="Current platform operator",body=PlatformOperator),
    )
)]
pub(crate) async fn operator_me(
    Extract(state): Extract<State>,
    OperatorToken(token): OperatorToken,
) -> Result<Json<PlatformOperator>, ApiError> {
    Ok(Json(state.operator_auth.me(&token).await?.into()))
}

#[utoipa::path(
    post, path="/v1/admin/operators", security(("operator"=[])), request_body=OperatorProvisionRequest,
    params(
        ("Origin"=String,Header,description="Exact configured admin origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
    ),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=204,description="Operator provisioned"),
        (status=409,description="Operator is already active",body=ErrorBody),
    )
)]
pub(crate) async fn provision_operator(
    Extract(state): Extract<State>,
    OperatorToken(token): OperatorToken,
    CorrelationId(correlation): CorrelationId,
    Json(input): Json<OperatorProvisionRequest>,
) -> Result<StatusCode, ApiError> {
    state
        .operator_auth
        .provision(&token, &input.email, correlation, &input.reason)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post, path="/v1/admin/operators/{id}/revoke", security(("operator"=[])), request_body=OperatorRevokeRequest,
    params(
        ("id"=Uuid,Path),
        ("Origin"=String,Header,description="Exact configured admin origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
    ),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=204,description="Access revoked, including outstanding codes and sessions"),
        (status=404,description="Operator not found",body=ErrorBody),
        (status=409,description="Final active operator or operator already revoked",body=ErrorBody),
    )
)]
pub(crate) async fn revoke_operator(
    Extract(state): Extract<State>,
    Path(id): Path<Uuid>,
    OperatorToken(token): OperatorToken,
    CorrelationId(correlation): CorrelationId,
    Json(input): Json<OperatorRevokeRequest>,
) -> Result<StatusCode, ApiError> {
    state
        .operator_auth
        .revoke(&token, OperatorId::from(id), correlation, &input.reason)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
