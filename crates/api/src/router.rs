use crate::{
    audit_events, authentication, invitations, memberships, metrics, middleware, notifications,
    openapi::openapi, organizations, projects, sessions, state::State,
};
use axum::{
    Router,
    http::{StatusCode, header},
    routing::{get, post},
};

pub fn router(state: State) -> Router {
    middleware::layers(routes(), state)
}

/// POST routes admitted through the strict per-source authentication budget
/// (`admit_source`) rather than the general write budget. The security
/// middleware matches this list; keep it in sync with the registrations
/// below. `tests/http.rs` pins the admission behavior of these paths.
pub(crate) const AUTH_ADMISSION_ROUTES: &[&str] = &[
    "/v1/auth/request",
    "/v1/auth/federation/{connection}/start",
    "/v1/auth/federation/{connection}/callback",
    "/v1/auth/confirm",
    "/v1/auth/federation/mailbox",
    "/v1/admin/auth/request",
    "/v1/admin/auth/confirm",
    "/v1/me/email/request",
    "/v1/me/email/confirm",
];

pub(crate) fn routes() -> Router<State> {
    Router::new()
        .route("/health", get(|| async { StatusCode::OK }))
        .route("/metrics/http", get(metrics::http_metrics))
        .route(
            "/openapi.json",
            get(|| async { ([(header::CONTENT_TYPE, "application/json")], openapi()) }),
        )
        .route(
            "/v1/me",
            get(authentication::get_me).delete(authentication::delete_account),
        )
        .route(
            "/v1/me/deletion-blockers",
            get(authentication::deletion_blockers),
        )
        .route(
            "/v1/me/deletion-blockers/{organization}",
            axum::routing::delete(authentication::delete_blocking_organization),
        )
        .route("/v1/me/email", get(authentication::email_change_state))
        .route(
            "/v1/me/email/request",
            post(authentication::request_email_change),
        )
        .route(
            "/v1/me/email/confirm",
            post(authentication::confirm_email_change),
        )
        .route(
            "/v1/me/invitations",
            get(invitations::list_received_invitations),
        )
        .route(
            "/v1/me/invitations/{invitation}/accept",
            post(invitations::accept),
        )
        .route(
            "/v1/me/invitations/{invitation}/decline",
            post(invitations::decline_invitation),
        )
        .route("/v1/auth/request", post(authentication::request_login))
        .route("/v1/auth/confirm", post(authentication::confirm))
        .route("/v1/auth/confirmation", get(authentication::confirmation))
        .route("/v1/auth/logout", post(authentication::logout))
        .route("/v1/auth/sessions", get(sessions::sessions))
        .route(
            "/v1/auth/sessions/{session}/revoke",
            post(sessions::revoke_session),
        )
        .route("/v1/auth/sessions/rotate", post(sessions::rotate))
        .route("/v1/auth/sessions/revoke-all", post(sessions::revoke_all))
        .merge(crate::federation::routes())
        .merge(crate::federation_settings::routes())
        .merge(organization_routes())
        .merge(notification_routes())
        .merge(crate::platform::routes())
        .merge(crate::operator_auth::routes())
}

fn organization_routes() -> Router<State> {
    Router::new()
        .route(
            "/v1/organizations/{organization}/audit-events",
            get(audit_events::list_audit_events),
        )
        .route(
            "/v1/organizations/{organization}/invitations",
            get(invitations::list_invitations).post(invitations::invite),
        )
        .route(
            "/v1/organizations/{organization}/members/{user}/role",
            post(memberships::change_role),
        )
        .route(
            "/v1/organizations/{organization}/invitations/{invitation}/revoke",
            post(invitations::revoke_invitation),
        )
        .route(
            "/v1/organizations/{organization}/members/{user}/remove",
            post(memberships::remove_member),
        )
        .route(
            "/v1/organizations",
            get(organizations::list_organizations).post(organizations::create_org),
        )
        .route(
            "/v1/organizations/{organization}",
            get(organizations::get_organization).patch(organizations::rename_organization),
        )
        .route(
            "/v1/organizations/{organization}/archive",
            post(organizations::archive_organization),
        )
        .route(
            "/v1/organizations/{organization}/restore",
            post(organizations::restore_organization),
        )
        .route(
            "/v1/organizations/{organization}/leave",
            post(memberships::leave_organization),
        )
        .route(
            "/v1/organizations/{organization}/members",
            get(memberships::list_members),
        )
        .route(
            "/v1/organizations/{organization}/member-directory",
            get(memberships::list_member_directory),
        )
        .route(
            "/v1/organizations/{organization}/projects",
            get(projects::list_projects).post(projects::create_project),
        )
        .route(
            "/v1/organizations/{organization}/projects/{project}",
            get(projects::get_project).patch(projects::rename_project),
        )
        .route(
            "/v1/organizations/{organization}/projects/{project}/status",
            axum::routing::patch(projects::set_project_status),
        )
}

fn notification_routes() -> Router<State> {
    Router::new()
        .route(
            "/v1/me/notifications",
            get(notifications::list_notifications),
        )
        .route(
            "/v1/me/notifications/active-count",
            get(notifications::active_notifications),
        )
        .route(
            "/v1/me/notifications/{notification}/read",
            post(notifications::read_notification),
        )
        .route(
            "/v1/me/notifications/{notification}/dismiss",
            post(notifications::dismiss_notification),
        )
}
