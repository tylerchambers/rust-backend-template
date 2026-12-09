use crate::{cookies::cookie, error::ApiError, state::State};
use application::Actor;
use axum::{extract::FromRequestParts, http::request::Parts};
use domain::Error;
use std::future::Future;
use uuid::Uuid;

/// Raw customer bearer token extracted from the single `__Host-session` cookie.
pub(crate) struct SessionToken(pub(crate) String);

impl FromRequestParts<State> for SessionToken {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &State,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(
            cookie(&parts.headers, "__Host-session")
                .map(Self)
                .ok_or(ApiError(Error::Unauthenticated)),
        )
    }
}

/// Raw platform operator bearer token extracted from the single `__Host-operator` cookie.
pub(crate) struct OperatorToken(pub(crate) String);

impl FromRequestParts<State> for OperatorToken {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &State,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(
            cookie(&parts.headers, "__Host-operator")
                .map(Self)
                .ok_or(ApiError(Error::Unauthenticated)),
        )
    }
}

/// Server-generated `UUIDv7` correlation ID attached by the outer transport layer.
pub(crate) struct CorrelationId(pub(crate) Uuid);

impl FromRequestParts<State> for CorrelationId {
    type Rejection = ApiError;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &State,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        std::future::ready(
            parts
                .headers
                .get("x-request-id")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok())
                .map(Self)
                .ok_or(ApiError(Error::Unavailable)),
        )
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
