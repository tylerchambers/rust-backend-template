use crate::{
    captcha::CaptchaResponse,
    cookies::{csrf_cookie, session_cookie, signed_out_response},
    error::{ApiError, ErrorBody},
    extractors::{AuthenticatedActor, CorrelationId, SessionToken},
    state::State,
};
use application::CaptchaAction;
use axum::{
    Json,
    extract::{Path, Query, State as Extract},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LoginRequest {
    email: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(untagged)]
pub enum LoginConfirmationRequest {
    Link(#[schema(inline)] LoginLinkRequest),
    Code(#[schema(inline)] LoginCodeRequest),
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LoginLinkRequest {
    #[schema(pattern = "^[0-9a-f]{64}$")]
    token: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct LoginCodeRequest {
    email: String,
    #[schema(pattern = "^[0-9]{6}$")]
    code: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RequestEmailChangeRequest {
    email: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(untagged, from = "EmailChangeFields")]
pub enum ConfirmEmailChangeRequest {
    Link(#[schema(inline)] EmailChangeLinkRequest),
    Code(#[schema(inline)] EmailChangeCodeRequest),
}

// Serde also accepts positional arrays for newtype-wrapped structs. Named
// untagged variants require the proof field to be present in a JSON object.
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum EmailChangeFields {
    Link { token: String },
    Code { code: String },
}

impl From<EmailChangeFields> for ConfirmEmailChangeRequest {
    fn from(fields: EmailChangeFields) -> Self {
        match fields {
            EmailChangeFields::Link { token } => Self::Link(EmailChangeLinkRequest { token }),
            EmailChangeFields::Code { code } => Self::Code(EmailChangeCodeRequest { code }),
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct EmailChangeLinkRequest {
    #[schema(pattern = "^[0-9a-f]{64}$")]
    token: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct EmailChangeCodeRequest {
    #[schema(pattern = "^[0-9]{6}$")]
    code: String,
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
        (status=200,description="Current account",body=CurrentAccountResponse),
    )
)]
pub(crate) async fn get_me(
    Extract(state): Extract<State>,
    SessionToken(token): SessionToken,
) -> Result<Json<CurrentAccountResponse>, ApiError> {
    let account = state.auth.current_account(&token).await?;
    Ok(Json(CurrentAccountResponse {
        user_id: account.user_id.into_uuid(),
        email: account.email,
    }))
}

#[derive(Serialize, ToSchema)]
pub struct PendingEmailChangeResponse {
    email: String,
    expires_at: Timestamp,
    requested_in_this_session: bool,
}

#[derive(Serialize, ToSchema)]
pub struct EmailChangeStateResponse {
    #[schema(required)]
    pending: Option<PendingEmailChangeResponse>,
}

#[utoipa::path(
    get, path="/v1/me/email", security(("session"=[])),
    responses(
        (status=200,description="Unexpired email change, or null when the account has no pending change",body=EmailChangeStateResponse),
        (status=401,description="Live session required",body=ErrorBody),
    )
)]
pub(crate) async fn email_change_state(
    Extract(state): Extract<State>,
    AuthenticatedActor(actor): AuthenticatedActor,
) -> Result<Json<EmailChangeStateResponse>, ApiError> {
    let pending = state.auth.pending_email_change(&actor).await?;
    Ok(Json(EmailChangeStateResponse {
        pending: pending.map(|change| PendingEmailChangeResponse {
            email: change.email,
            expires_at: change.expires_at,
            requested_in_this_session: change.requested_in_this_session,
        }),
    }))
}

#[utoipa::path(
    post, path="/v1/me/email/request", security(("session"=[])),
    request_body=RequestEmailChangeRequest,
    params(("x-captcha-token"=String,Header,description="Single-use CAPTCHA token for this operation; see GET /v1/captcha")),
    responses(
        (status=202,description="Confirmation link and six-digit code sent to the proposed address"),
        (status=400,description="Invalid input, or a missing, invalid, expired or reused CAPTCHA token (code captcha_failed)",body=ErrorBody),
        (status=401,description="Live session required",body=ErrorBody),
        (status=403,description="Recent passwordless sign-in and valid CSRF proof required",body=ErrorBody),
        (status=409,description="Another email change is pending; its link and code remain valid",body=ErrorBody),
        (status=429,description="Email change request rate limit exceeded",body=ErrorBody),
    )
)]
pub(crate) async fn request_email_change(
    Extract(state): Extract<State>,
    SessionToken(session): SessionToken,
    captcha: CaptchaResponse,
    Json(input): Json<RequestEmailChangeRequest>,
) -> Result<StatusCode, ApiError> {
    let pass = captcha.verify(&state, CaptchaAction::EmailChange).await?;
    state
        .auth
        .request_email_change(&session, &input.email, pass)
        .await?;
    Ok(StatusCode::ACCEPTED)
}

#[utoipa::path(
    post, path="/v1/me/email/confirm", security(("session"=[])),
    request_body=ConfirmEmailChangeRequest,
    responses(
        (status=204,description="Sign-in address changed. All active sessions remain signed in."),
        (status=400,description="Invalid or expired confirmation link or code",body=ErrorBody),
        (status=401,description="Live session that requested the change required",body=ErrorBody),
        (status=409,description="Address unavailable",body=ErrorBody),
        (status=429,description="Confirmation limit of five attempts per account in 15 minutes exceeded",body=ErrorBody),
    )
)]
pub(crate) async fn confirm_email_change(
    Extract(state): Extract<State>,
    SessionToken(session): SessionToken,
    CorrelationId(correlation): CorrelationId,
    Json(input): Json<ConfirmEmailChangeRequest>,
) -> Result<StatusCode, ApiError> {
    use application::authentication::EmailChangeProof;
    let proof = match &input {
        ConfirmEmailChangeRequest::Link(input) => {
            if input.token.len() != 64
                || !input
                    .token
                    .bytes()
                    .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
            {
                return Err(domain::Error::Invalid.into());
            }
            EmailChangeProof::Token(&input.token)
        }
        ConfirmEmailChangeRequest::Code(input) => {
            EmailChangeProof::Code(domain::LoginCode::parse(&input.code)?)
        }
    };
    state
        .auth
        .confirm_email_change(&session, proof, correlation)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
pub struct DeletionBlockerResponse {
    id: Uuid,
    name: String,
    archived: bool,
    only_member: bool,
}

#[utoipa::path(
    get, path="/v1/me/deletion-blockers", security(("session"=[])),
    responses(
        (status=200,description="Organizations where this account is the only active administrator",body=Vec<DeletionBlockerResponse>),
        (status=401,description="Live session required",body=ErrorBody),
    )
)]
pub(crate) async fn deletion_blockers(
    Extract(state): Extract<State>,
    AuthenticatedActor(actor): AuthenticatedActor,
) -> Result<Json<Vec<DeletionBlockerResponse>>, ApiError> {
    Ok(Json(
        state
            .auth
            .deletion_blockers(&actor)
            .await?
            .into_iter()
            .map(|row| DeletionBlockerResponse {
                id: row.id.into_uuid(),
                name: row.name,
                archived: row.archived,
                only_member: row.only_member,
            })
            .collect(),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReviewedArchiveState {
    archived: bool,
}

#[utoipa::path(
    delete, path="/v1/me/deletion-blockers/{organization}", security(("session"=[])),
    params(
        ("organization"=Uuid,Path),
        ("archived"=bool,Query,description="The archive state reviewed before confirmation"),
    ),
    responses(
        (status=204,description="Blocking organization and its projects permanently deleted"),
        (status=401,description="Live session required",body=ErrorBody),
        (status=403,description="Recent passwordless sign-in and valid CSRF proof required",body=ErrorBody),
        (status=404,description="Organization not found or caller is not its administrator",body=ErrorBody),
        (status=409,description="Another member exists or the archive state changed",body=ErrorBody),
    )
)]
pub(crate) async fn delete_blocking_organization(
    Extract(state): Extract<State>,
    Path(org): Path<Uuid>,
    Query(review): Query<ReviewedArchiveState>,
    SessionToken(session): SessionToken,
    CorrelationId(correlation): CorrelationId,
) -> Result<StatusCode, ApiError> {
    state
        .auth
        .delete_blocking_organization(&session, org.into(), review.archived, correlation)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete, path="/v1/me", security(("session"=[])),
    responses(
        (status=204,description="Account deleted and all sessions revoked"),
        (status=401,description="Live session required",body=ErrorBody),
        (status=403,description="Recent passwordless sign-in and valid CSRF proof required",body=ErrorBody),
        (status=409,description="Another active administrator is required before deleting this account",body=ErrorBody),
    )
)]
pub(crate) async fn delete_account(
    Extract(state): Extract<State>,
    SessionToken(session): SessionToken,
    CorrelationId(correlation): CorrelationId,
) -> Result<Response, ApiError> {
    state.auth.delete_account(&session, correlation).await?;
    Ok(signed_out_response())
}

#[utoipa::path(
    post,
    path="/v1/auth/request",
    request_body=LoginRequest,
    params(("x-captcha-token"=String,Header,description="Single-use CAPTCHA token for this operation; see GET /v1/captcha")),
    responses(
        (status=202,description="Login request accepted"),
        (status=400,description="Invalid input, or a missing, invalid, expired or reused CAPTCHA token (code captcha_failed)",body=ErrorBody),
        (status=429,description="Login request rate limit exceeded",body=ErrorBody),
    )
)]
pub(crate) async fn request_login(
    Extract(state): Extract<State>,
    captcha: CaptchaResponse,
    Json(input): Json<LoginRequest>,
) -> Result<StatusCode, ApiError> {
    let pass = captcha.verify(&state, CaptchaAction::SignIn).await?;
    state.auth.request(&input.email, pass).await?;
    Ok(StatusCode::ACCEPTED)
}

#[utoipa::path(
    post,
    path="/v1/auth/confirm",
    request_body=LoginConfirmationRequest,
    responses(
        (status=200,description="Login confirmed and session established",body=IdentityResponse),
        (status=401,description="Login confirmation rejected",body=ErrorBody),
        (status=400,description="Malformed mailbox or sign-in code",body=ErrorBody),
        (status=429,description="Confirmation attempt limit exceeded",body=ErrorBody),
    )
)]
pub(crate) async fn confirm(
    Extract(state): Extract<State>,
    axum::Extension(source): axum::Extension<std::net::IpAddr>,
    headers: HeaderMap,
    Json(input): Json<LoginConfirmationRequest>,
) -> Result<Response, ApiError> {
    let device_label = crate::session_details::device_label(&headers);
    let country_code = state
        .session_countries
        .as_deref()
        .and_then(|lookup| lookup.country_code(source));
    let details = application::authentication::SignInDetails {
        device_label: &device_label,
        country_code: country_code.as_deref(),
    };
    let proof = match &input {
        LoginConfirmationRequest::Link(input) => {
            application::authentication::LoginProof::Token(&input.token)
        }
        LoginConfirmationRequest::Code(input) => {
            application::authentication::LoginProof::code(&input.email, &input.code)?
        }
    };
    let session = state.auth.confirm(proof, details).await?;
    let value = session_cookie(session.token).to_string();
    Ok((
        [(header::SET_COOKIE, value)],
        Json(IdentityResponse {
            user_id: session.user_id.into_uuid(),
        }),
    )
        .into_response())
}

#[utoipa::path(
    get,
    path="/v1/auth/csrf",
    responses(
        (status=204,description="Sets a fresh __Host-csrf cookie for this host; issues no session"),
    )
)]
pub(crate) async fn csrf(Extract(state): Extract<State>) -> Response {
    (
        StatusCode::NO_CONTENT,
        [(
            header::SET_COOKIE,
            csrf_cookie(state.secrets.token()).to_string(),
        )],
    )
        .into_response()
}

#[utoipa::path(
    post,
    path="/v1/auth/logout",
    security(("session"=[])),
    responses(
        (status=204,description="Signed out"),
    )
)]
pub(crate) async fn logout(
    Extract(state): Extract<State>,
    SessionToken(token): SessionToken,
) -> Result<Response, ApiError> {
    state.auth.logout(&token).await?;
    Ok(signed_out_response())
}
