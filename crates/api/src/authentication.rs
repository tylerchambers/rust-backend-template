use crate::{
    cookies::{cookie, csrf_cookie, remove_session_cookie, session_cookie},
    error::{ApiError, ErrorBody},
    state::State,
};
use application::Actor;
use axum::{
    Json,
    extract::State as Extract,
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
};
use domain::Error;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LoginRequest {
    email: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LoginConfirmationRequest {
    token: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RequestEmailChangeRequest {
    email: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ConfirmEmailChangeRequest {
    token: String,
}

#[derive(Serialize, ToSchema)]
pub struct IdentityResponse {
    user_id: Uuid,
}

#[derive(Serialize, ToSchema)]
pub struct CurrentAccountResponse {
    user_id: Uuid,
    email: String,
}

#[utoipa::path(
    get,
    path="/v1/me",
    security(("session"=[])),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=200,description="Current account",body=CurrentAccountResponse),
    )
)]
pub(crate) async fn get_me(
    Extract(state): Extract<State>,
    headers: HeaderMap,
) -> Result<Json<CurrentAccountResponse>, ApiError> {
    let account = state
        .auth
        .current_account(
            cookie(&headers, "__Host-session")
                .as_deref()
                .ok_or(Error::Unauthenticated)?,
        )
        .await?;
    Ok(Json(CurrentAccountResponse {
        user_id: account.user_id.into_uuid(),
        email: account.email,
    }))
}

#[utoipa::path(
    post, path="/v1/me/email/request", security(("session"=[])),
    request_body=RequestEmailChangeRequest,
    params(
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
    ),
    responses(
        (status=202,description="Confirmation code sent to proposed address"),
        (status=401,description="Live session required",body=ErrorBody),
        (status=403,description="Recent passwordless sign-in and valid CSRF proof required",body=ErrorBody),
        (status=429,description="Email change request rate limit exceeded",body=ErrorBody),
        (status="default",description="Stable JSON error envelope",body=ErrorBody)
    )
)]
pub(crate) async fn request_email_change(
    Extract(state): Extract<State>,
    headers: HeaderMap,
    Json(input): Json<RequestEmailChangeRequest>,
) -> Result<StatusCode, ApiError> {
    let session = cookie(&headers, "__Host-session").ok_or(Error::Unauthenticated)?;
    state
        .auth
        .request_email_change(&session, &input.email)
        .await?;
    Ok(StatusCode::ACCEPTED)
}

#[utoipa::path(
    post, path="/v1/me/email/confirm", security(("session"=[])),
    request_body=ConfirmEmailChangeRequest,
    params(
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
    ),
    responses(
        (status=204,description="Sign-in address changed and all sessions revoked"),
        (status=400,description="Invalid or expired confirmation code",body=ErrorBody),
        (status=401,description="Live session required",body=ErrorBody),
        (status=409,description="Address unavailable",body=ErrorBody),
        (status="default",description="Stable JSON error envelope",body=ErrorBody)
    )
)]
pub(crate) async fn confirm_email_change(
    Extract(state): Extract<State>,
    headers: HeaderMap,
    Json(input): Json<ConfirmEmailChangeRequest>,
) -> Result<Response, ApiError> {
    let session = cookie(&headers, "__Host-session").ok_or(Error::Unauthenticated)?;
    state
        .auth
        .confirm_email_change(&session, &input.token, request_id(&headers)?)
        .await?;
    Ok(signed_out())
}

#[utoipa::path(
    delete, path="/v1/me", security(("session"=[])),
    params(
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
    ),
    responses(
        (status=204,description="Account deleted and all sessions revoked"),
        (status=401,description="Live session required",body=ErrorBody),
        (status=403,description="Recent passwordless sign-in and valid CSRF proof required",body=ErrorBody),
        (status=409,description="Another active administrator is required before deleting this account",body=ErrorBody),
        (status="default",description="Stable JSON error envelope",body=ErrorBody)
    )
)]
pub(crate) async fn delete_account(
    Extract(state): Extract<State>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let session = cookie(&headers, "__Host-session").ok_or(Error::Unauthenticated)?;
    state
        .auth
        .delete_account(&session, request_id(&headers)?)
        .await?;
    Ok(signed_out())
}

#[utoipa::path(
    post,
    path="/v1/auth/request",
    request_body=LoginRequest,
    params(
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
    ),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=202,description="Login request accepted"),
        (status=429,description="Login request rate limit exceeded",body=ErrorBody),
    )
)]
pub(crate) async fn request_login(
    Extract(state): Extract<State>,
    Json(input): Json<LoginRequest>,
) -> Result<StatusCode, ApiError> {
    state.auth.request(&input.email).await?;
    Ok(StatusCode::ACCEPTED)
}

#[utoipa::path(
    post,
    path="/v1/auth/confirm",
    request_body=LoginConfirmationRequest,
    params(
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
    ),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=200,description="Login confirmed and session established",body=IdentityResponse),
        (status=401,description="Login confirmation rejected",body=ErrorBody),
    )
)]
pub(crate) async fn confirm(
    Extract(state): Extract<State>,
    Json(input): Json<LoginConfirmationRequest>,
) -> Result<Response, ApiError> {
    let session = state.auth.confirm(&input.token).await?;
    let value = session_cookie(session.token).to_string();
    Ok((
        [(header::SET_COOKIE, value)],
        Json(IdentityResponse {
            user_id: session.user_id.into_uuid(),
        }),
    )
        .into_response())
}

// Hash-pinned to the literal inline redirect in pages/authentication.html.
const CONFIRMATION_CSP: &str = "default-src 'none'; script-src 'sha256-GWvDRI9iVd1v96j7gJdXiLvhplv/k3iGWsEUWy6C2+E='; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";

#[utoipa::path(
    get,
    path="/v1/auth/confirmation",
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=200,body=String,content_type="text/html",description="Scanner-safe page; use SDK parseAs: text"),
    )
)]
pub(crate) async fn confirmation(Extract(state): Extract<State>) -> Response {
    let csrf = state.secrets.token();
    let html = include_str!("pages/authentication.html");
    (
        [
            (header::SET_COOKIE, csrf_cookie(csrf).to_string()),
            (header::CONTENT_SECURITY_POLICY, CONFIRMATION_CSP.into()),
        ],
        Html(html),
    )
        .into_response()
}

#[utoipa::path(
    post,
    path="/v1/auth/logout",
    security(("session"=[])),
    params(
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
    ),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=204,description="Signed out"),
    )
)]
pub(crate) async fn logout(
    Extract(state): Extract<State>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    state
        .auth
        .logout(
            cookie(&headers, "__Host-session")
                .as_deref()
                .ok_or(Error::Unauthenticated)?,
        )
        .await?;
    Ok(signed_out())
}

fn signed_out() -> Response {
    (
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, remove_session_cookie().to_string())],
    )
        .into_response()
}

pub(crate) async fn actor(state: &State, headers: &HeaderMap) -> Result<Actor, ApiError> {
    let mut actor = state
        .auth
        .authenticate(
            cookie(headers, "__Host-session")
                .as_deref()
                .ok_or(Error::Unauthenticated)?,
        )
        .await?;
    actor.correlation_id = request_id(headers)?;
    Ok(actor)
}

fn request_id(headers: &HeaderMap) -> Result<Uuid, Error> {
    headers
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse().ok())
        .ok_or(Error::Unavailable)
}
