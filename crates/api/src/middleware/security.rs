use crate::{
    cookies::{CSRF_COOKIE, cookie, single_header},
    error::{ApiError, ErrorBody},
    state::State,
    transport::{CSRF_HEADER, Surface, is_protected_write},
};
use axum::{
    Json,
    extract::{Request, State as Extract},
    http::{StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use domain::Error;

fn source_address(request: &Request, state: &State) -> Result<std::net::IpAddr, Error> {
    let peer = request
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .ok_or(Error::Unavailable)?
        .ip();
    if state
        .trusted_proxies
        .iter()
        .any(|proxy| proxy.contains(peer))
    {
        single_header(request.headers(), "x-client-ip")
            .and_then(|value| value.parse().ok())
            .ok_or(Error::Unavailable)
    } else {
        Ok(peer)
    }
}
pub(super) async fn security(
    Extract(state): Extract<State>,
    mut request: Request,
    next: Next,
) -> Response {
    let is_mutation = is_protected_write(request.method());
    let route = request
        .extensions()
        .get::<axum::extract::MatchedPath>()
        .map_or("unmatched", axum::extract::MatchedPath::as_str);
    let mut csrf_denied = false;
    if is_mutation {
        let expected_origin = match Surface::of_route(route) {
            Surface::Admin => &state.admin_origin,
            Surface::Customer => &state.origin,
        };
        let headers = request.headers();
        let csrf = single_header(headers, CSRF_HEADER);
        if single_header(headers, "origin") != Some(expected_origin.as_ref())
            || csrf.is_none()
            || csrf.map(str::len) != Some(64)
            || csrf != cookie(headers, CSRF_COOKIE).as_deref()
        {
            csrf_denied = true;
        }
    }
    let start = std::time::Instant::now();
    let admission = if !csrf_denied && is_mutation && route != "unmatched" {
        match source_address(&request, &state) {
            Ok(source) => {
                let authentication = request.method() == axum::http::Method::POST
                    && crate::router::AUTH_ADMISSION_ROUTES.contains(&route);
                // Handlers read the admitted source (session country, CAPTCHA remote IP).
                request.extensions_mut().insert(source);
                if authentication {
                    state.auth.admit_source(&source.to_string()).await
                } else {
                    state.auth.admit_write_source(&source.to_string()).await
                }
            }
            Err(error) => Err(error),
        }
    } else {
        Ok(())
    };
    let mut response = if csrf_denied {
        ApiError(Error::Forbidden).into_response()
    } else if let Err(error) = admission {
        ApiError(error).into_response()
    } else {
        match tokio::time::timeout(std::time::Duration::from_secs(15), next.run(request)).await {
            Ok(response) => response,
            Err(_) => ApiError(Error::Unavailable).into_response(),
        }
    };
    if response.status().is_client_error()
        && response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            != Some("application/json")
    {
        let status = response.status();
        response = (
            status,
            Json(ErrorBody {
                code: if status == StatusCode::NOT_FOUND {
                    "not_found"
                } else {
                    "invalid_input"
                }
                .into(),
            }),
        )
            .into_response();
    }
    state.metrics.requests.inc();
    state
        .metrics
        .duration
        .observe(start.elapsed().as_secs_f64());
    if response.status() == StatusCode::TOO_MANY_REQUESTS {
        state.metrics.rate_limited.inc();
    }
    if response.status() == StatusCode::UNAUTHORIZED {
        state.metrics.authentication_denials.inc();
    }
    if response.status() == StatusCode::FORBIDDEN {
        state.metrics.authorization_denials.inc();
    }

    response
}
