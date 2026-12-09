use axum::{
    http::{HeaderMap, StatusCode, header, header::AsHeaderName},
    response::{IntoResponse, Response},
};
use cookie::{Cookie, SameSite, time::Duration};

/// Return the header value only when exactly one valid UTF-8 value is present.
pub(crate) fn single_header<K: AsHeaderName>(headers: &HeaderMap, name: K) -> Option<&str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}

/// Preserve ambiguity until after parsing: a jar would discard duplicate names.
pub(crate) fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let mut value = None;
    for header in headers.get_all(header::COOKIE) {
        for parsed in Cookie::split_parse(header.to_str().ok()?) {
            let parsed = parsed.ok()?;
            if parsed.name() == name {
                if value.is_some() {
                    return None;
                }
                value = Some(parsed.value().to_owned());
            }
        }
    }
    value
}

pub(crate) fn session_cookie(token: String) -> Cookie<'static> {
    Cookie::build(("__Host-session", token))
        .secure(true)
        .http_only(true)
        .same_site(SameSite::Lax)
        .path("/")
        .max_age(Duration::days(7))
        .build()
}

pub(crate) fn remove_session_cookie() -> Cookie<'static> {
    let mut cookie = session_cookie(String::new());
    cookie.set_max_age(Duration::ZERO);
    cookie
}

pub(crate) fn operator_cookie(token: String) -> Cookie<'static> {
    Cookie::build(("__Host-operator", token))
        .secure(true)
        .http_only(true)
        .same_site(SameSite::Strict)
        .path("/")
        .max_age(Duration::hours(8))
        .build()
}

pub(crate) fn remove_operator_cookie() -> Cookie<'static> {
    let mut cookie = operator_cookie(String::new());
    cookie.set_max_age(Duration::ZERO);
    cookie
}

pub(crate) fn csrf_cookie(token: String) -> Cookie<'static> {
    Cookie::build(("__Host-csrf", token))
        .secure(true)
        .same_site(SameSite::Strict)
        .path("/")
        .build()
}

pub(crate) fn signed_out_response() -> Response {
    (
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, remove_session_cookie().to_string())],
    )
        .into_response()
}

pub(crate) fn operator_signed_out_response() -> Response {
    (
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, remove_operator_cookie().to_string())],
    )
        .into_response()
}
