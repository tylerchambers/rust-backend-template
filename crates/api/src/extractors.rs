use crate::{
    cookies::{OPERATOR_COOKIE, SESSION_COOKIE, cookie},
    error::ApiError,
    state::State,
};
use application::Actor;
use axum::{
    extract::FromRequestParts,
    http::{HeaderMap, request::Parts},
};
use domain::Error;
use std::future::Future;
use uuid::Uuid;

/// Raw customer bearer token extracted from the single `__Host-session` cookie.
pub(crate) struct SessionToken(pub(crate) String);

impl SessionToken {
    fn from_headers(headers: &HeaderMap) -> Result<Self, ApiError> {
        cookie(headers, SESSION_COOKIE)
            .map(Self)
            .ok_or(ApiError(Error::Unauthenticated))
    }
}

impl FromRequestParts<State> for SessionToken {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &State,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(Self::from_headers(&parts.headers))
    }
}

/// Raw platform operator bearer token extracted from the single `__Host-operator` cookie.
pub(crate) struct OperatorToken(pub(crate) String);

impl OperatorToken {
    fn from_headers(headers: &HeaderMap) -> Result<Self, ApiError> {
        cookie(headers, OPERATOR_COOKIE)
            .map(Self)
            .ok_or(ApiError(Error::Unauthenticated))
    }
}

impl FromRequestParts<State> for OperatorToken {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &State,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(Self::from_headers(&parts.headers))
    }
}

/// Server-generated `UUIDv7` correlation ID attached by the outer transport layer.
pub(crate) struct CorrelationId(pub(crate) Uuid);

impl CorrelationId {
    fn from_headers(headers: &HeaderMap) -> Result<Self, ApiError> {
        headers
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok())
            .map(Self)
            .ok_or(ApiError(Error::Unavailable))
    }
}

impl FromRequestParts<State> for CorrelationId {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &State,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(Self::from_headers(&parts.headers))
    }
}

/// Authenticated customer actor with server-generated correlation ID attached.
pub(crate) struct AuthenticatedActor(pub(crate) Actor);

impl FromRequestParts<State> for AuthenticatedActor {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &State) -> Result<Self, Self::Rejection> {
        let SessionToken(token) = SessionToken::from_request_parts(parts, state).await?;
        let mut actor = state.auth.authenticate(&token).await?;
        let CorrelationId(correlation_id) = CorrelationId::from_request_parts(parts, state).await?;
        actor.correlation_id = correlation_id;
        Ok(Self(actor))
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "Test assertions must fail immediately on unexpected results"
)]
mod tests {
    use super::*;
    use axum::{
        http::{HeaderValue, StatusCode, header},
        response::IntoResponse,
    };

    #[test]
    fn operator_and_session_token_extractors_enforce_single_cookie() {
        let empty = HeaderMap::new();
        assert_eq!(
            SessionToken::from_headers(&empty)
                .err()
                .unwrap()
                .into_response()
                .status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            OperatorToken::from_headers(&empty)
                .err()
                .unwrap()
                .into_response()
                .status(),
            StatusCode::UNAUTHORIZED
        );

        let mut valid = HeaderMap::new();
        valid.insert(
            header::COOKIE,
            HeaderValue::from_static("__Host-operator=tok-op; __Host-session=tok-sess"),
        );
        assert_eq!(
            OperatorToken::from_headers(&valid).ok().unwrap().0,
            "tok-op"
        );
        assert_eq!(
            SessionToken::from_headers(&valid).ok().unwrap().0,
            "tok-sess"
        );

        valid.append(
            header::COOKIE,
            HeaderValue::from_static("__Host-operator=dup"),
        );
        assert_eq!(
            OperatorToken::from_headers(&valid)
                .err()
                .unwrap()
                .into_response()
                .status(),
            StatusCode::UNAUTHORIZED
        );
    }

    #[test]
    fn correlation_id_extractor_returns_503_when_missing_or_invalid() {
        let empty = HeaderMap::new();
        assert_eq!(
            CorrelationId::from_headers(&empty)
                .err()
                .unwrap()
                .into_response()
                .status(),
            StatusCode::SERVICE_UNAVAILABLE
        );

        let mut invalid = HeaderMap::new();
        invalid.insert("x-request-id", HeaderValue::from_static("not-a-uuid"));
        assert_eq!(
            CorrelationId::from_headers(&invalid)
                .err()
                .unwrap()
                .into_response()
                .status(),
            StatusCode::SERVICE_UNAVAILABLE
        );

        let id = Uuid::now_v7();
        let mut valid = HeaderMap::new();
        valid.insert(
            "x-request-id",
            HeaderValue::from_str(&id.to_string()).unwrap(),
        );
        assert_eq!(CorrelationId::from_headers(&valid).ok().unwrap().0, id);
    }
}
