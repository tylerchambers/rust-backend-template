use crate::{
    cookies::{cookie, remove_session_cookie, session_cookie},
    error::{ApiError, ErrorBody},
    pagination::UuidCursor,
    state::State,
};
use axum::{
    Json,
    extract::{Path, Query, State as Extract},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use domain::Error;
use jiff::Timestamp;
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Serialize, ToSchema)]
pub struct SessionSummaryResponse {
    id: Uuid,
    is_current: bool,
    /// Browser and platform family inferred from the sign-in request, never the raw user agent.
    device_label: String,
    /// Approximate country at sign-in from a local IP database, if available.
    #[schema(required, min_length = 2, max_length = 2)]
    country_code: Option<String>,
    created_at: Timestamp,
    last_seen_at: Timestamp,
    expires_at: Timestamp,
}

#[utoipa::path(
    get,
    path="/v1/auth/sessions",
    params(
        ("after"=Option<Uuid>,Query,description="Exclusive session ID cursor; at most 50 live owned sessions in ascending ID order. Continue with the last ID until an empty page."),
    ),
    security(("session"=[])),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=200,description="Page of the current account's sessions",body=Vec<SessionSummaryResponse>),
    )
)]
pub(crate) async fn sessions(
    Extract(state): Extract<State>,
    Query(page): Query<UuidCursor>,
    headers: HeaderMap,
) -> Result<Json<Vec<SessionSummaryResponse>>, ApiError> {
    Ok(Json(
        state
            .auth
            .sessions(
                cookie(&headers, "__Host-session")
                    .as_deref()
                    .ok_or(Error::Unauthenticated)?,
                page.after.map(Into::into),
            )
            .await?
            .into_iter()
            .map(|row| SessionSummaryResponse {
                id: row.id.into_uuid(),
                is_current: row.is_current,
                device_label: row.device_label,
                country_code: row.country_code,
                created_at: row.created_at,
                last_seen_at: row.last_seen_at,
                expires_at: row.expires_at,
            })
            .collect(),
    ))
}
#[utoipa::path(
    post,
    path="/v1/auth/sessions/{session}/revoke",
    params(
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
        ("session"=Uuid,Path),
    ),
    security(("session"=[])),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=204,description="Session revoked"),
        (status=404,description="Session not found for this account",body=ErrorBody),
    )
)]
pub(crate) async fn revoke_session(
    Extract(state): Extract<State>,
    Path(session): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let revoked_current = state
        .auth
        .revoke_session(
            cookie(&headers, "__Host-session")
                .as_deref()
                .ok_or(Error::Unauthenticated)?,
            session.into(),
        )
        .await?;
    if revoked_current {
        Ok((
            StatusCode::NO_CONTENT,
            [(header::SET_COOKIE, remove_session_cookie().to_string())],
        )
            .into_response())
    } else {
        Ok(StatusCode::NO_CONTENT.into_response())
    }
}
#[utoipa::path(
    post,
    path="/v1/auth/sessions/revoke-all",
    security(("session"=[])),
    params(
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
    ),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=204,description="All sessions revoked"),
    )
)]
pub(crate) async fn revoke_all(
    Extract(state): Extract<State>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    state
        .auth
        .revoke_all(
            cookie(&headers, "__Host-session")
                .as_deref()
                .ok_or(Error::Unauthenticated)?,
        )
        .await?;
    Ok((
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, remove_session_cookie().to_string())],
    )
        .into_response())
}
#[utoipa::path(
    post,
    path="/v1/auth/sessions/rotate",
    security(("session"=[])),
    params(
        ("Origin"=String,Header,description="Exact configured public origin"),
        ("x-csrf-token"=String,Header,description="Current __Host-csrf cookie value; required with matching __Host-csrf cookie"),
    ),
    responses(
        (status="default",description="Stable JSON error envelope, including transport, authentication, authorization and availability failures",body=ErrorBody),
        (status=204,description="Current session rotated"),
    )
)]
pub(crate) async fn rotate(
    Extract(state): Extract<State>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let session = state
        .auth
        .rotate(
            cookie(&headers, "__Host-session")
                .as_deref()
                .ok_or(Error::Unauthenticated)?,
        )
        .await?;
    Ok((
        StatusCode::NO_CONTENT,
        [(
            header::SET_COOKIE,
            session_cookie(session.token).to_string(),
        )],
    )
        .into_response())
}
