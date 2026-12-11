//! Browser-write transport rules.
//!
//! The single authority for which requests must prove same-origin intent
//! (`Origin` + double-submit CSRF token) and which origin they must prove.
//! The security middleware enforces these rules and the `OpenAPI` contract
//! derives every operation's transport parameters from them, so the
//! documented contract cannot drift from the enforced one.

use axum::http::Method;

/// Request header carrying the double-submit CSRF token.
pub(crate) const CSRF_HEADER: &str = "x-csrf-token";

/// Which browser application a route serves, and therefore which configured
/// origin its writes must come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Surface {
    Customer,
    Admin,
}

impl Surface {
    /// Classify a matched route template or concrete path.
    pub(crate) fn of_route(route: &str) -> Self {
        if route == "/v1/admin" || route.starts_with("/v1/admin/") {
            Self::Admin
        } else {
            Self::Customer
        }
    }
}

/// Every method except the safe read methods must carry `Origin` and CSRF proof.
pub(crate) fn is_protected_write(method: &Method) -> bool {
    !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_surface_is_the_exact_admin_prefix() {
        assert_eq!(Surface::of_route("/v1/admin"), Surface::Admin);
        assert_eq!(Surface::of_route("/v1/admin/me"), Surface::Admin);
        assert_eq!(Surface::of_route("/v1/administrators"), Surface::Customer);
        assert_eq!(Surface::of_route("/v1/me"), Surface::Customer);
        assert_eq!(Surface::of_route("unmatched"), Surface::Customer);
    }

    #[test]
    fn only_safe_methods_skip_write_protection() {
        for method in [Method::GET, Method::HEAD, Method::OPTIONS] {
            assert!(!is_protected_write(&method));
        }
        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            assert!(is_protected_write(&method));
        }
    }
}
