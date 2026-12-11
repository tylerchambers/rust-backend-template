use crate::{
    audit_events,
    authentication::{self, IdentityResponse, LoginConfirmationRequest, LoginRequest},
    captcha,
    error::ErrorBody,
    invitations, memberships, notifications, operator_auth,
    organizations::{self, CreateOrganizationRequest, OrganizationResponse},
    platform,
    projects::{self, CreateProjectRequest, ProjectResponse, RenameProjectRequest},
    sessions,
};
use crate::{
    cookies::{CSRF_COOKIE, OPERATOR_COOKIE, SESSION_COOKIE},
    transport::{CSRF_HEADER, Surface, is_protected_write},
};
use axum::http::Method;
use utoipa::{
    OpenApi,
    openapi::{
        ContentBuilder, Ref, RefOr, Required, Response, ResponseBuilder,
        path::{Parameter, ParameterBuilder, ParameterIn},
        schema::{ObjectBuilder, Type},
    },
};

#[derive(OpenApi)]
#[openapi(
    paths(
        operator_auth::operator_request,
        operator_auth::operator_confirm,
        operator_auth::operator_csrf,
        operator_auth::operator_logout,
        operator_auth::operator_me,
        operator_auth::provision_operator,
        operator_auth::revoke_operator,
        platform::platform_accounts,
        platform::platform_account,
        platform::account_memberships,
        platform::platform_organizations,
        platform::platform_organization,
        platform::organization_members,
        platform::platform_projects,
        platform::platform_project,
        platform::platform_invitations,
        platform::platform_invitation,
        platform::platform_operators,
        platform::platform_operator,
        platform::platform_audit_log,
        platform::suspend_platform_account,
        platform::restore_platform_account,
        platform::archive_platform_organization,
        platform::restore_platform_organization,
        platform::archive_platform_project,
        platform::restore_platform_project,
        platform::revoke_platform_invitation,
        captcha::captcha_config,
        authentication::request_login,
        authentication::confirm,
        authentication::csrf,
        authentication::logout,
        authentication::get_me,
        authentication::email_change_state,
        authentication::request_email_change,
        authentication::confirm_email_change,
        authentication::delete_account,
        authentication::deletion_blockers,
        authentication::delete_blocking_organization,
        organizations::create_org,
        organizations::list_organizations,
        organizations::get_organization,
        organizations::rename_organization,
        organizations::archive_organization,
        organizations::restore_organization,
        audit_events::list_audit_events,
        memberships::list_members,
        memberships::list_member_directory,
        memberships::leave_organization,
        projects::create_project,
        projects::list_projects,
        projects::get_project,
        projects::rename_project,
        projects::set_project_status,
        notifications::list_notifications,
        notifications::active_notifications,
        notifications::read_notification,
        notifications::dismiss_notification,
        invitations::list_received_invitations,
        invitations::decline_invitation,
        invitations::revoke_invitation,
        memberships::remove_member,
        invitations::list_invitations,
        invitations::invite,
        invitations::accept,
        memberships::change_role,
        sessions::sessions,
        sessions::rotate,
        sessions::revoke_all,
        sessions::revoke_session
    ),
    modifiers(&ContractSecurity, &ContractTransport),
    components(schemas(
        captcha::CaptchaConfigResponse,
        LoginRequest,
        LoginConfirmationRequest,
        CreateOrganizationRequest,
        CreateProjectRequest,
        RenameProjectRequest,
        IdentityResponse,
        OrganizationResponse,
        ProjectResponse,
        ErrorBody
    ))
)]
pub struct Contract;
struct ContractSecurity;
impl utoipa::Modify for ContractSecurity {
    fn modify(&self, contract: &mut utoipa::openapi::OpenApi) {
        use utoipa::openapi::security::{ApiKey, ApiKeyValue, SecurityScheme};
        if let Some(components) = &mut contract.components {
            components.add_security_scheme(
                "session",
                SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new(SESSION_COOKIE))),
            );
            components.add_security_scheme(
                "operator",
                SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new(OPERATOR_COOKIE))),
            );
        }
    }
}

/// Documents the transport rules the security middleware enforces on every
/// operation, so handlers never restate them: protected writes require the
/// surface's exact `Origin` and the double-submit CSRF header, and every
/// failure uses the [`ErrorBody`] envelope.
struct ContractTransport;
impl utoipa::Modify for ContractTransport {
    fn modify(&self, contract: &mut utoipa::openapi::OpenApi) {
        for (path, item) in &mut contract.paths.paths {
            let surface = Surface::of_route(path);
            for (method, operation) in [
                (Method::GET, &mut item.get),
                (Method::PUT, &mut item.put),
                (Method::POST, &mut item.post),
                (Method::DELETE, &mut item.delete),
                (Method::OPTIONS, &mut item.options),
                (Method::HEAD, &mut item.head),
                (Method::PATCH, &mut item.patch),
                (Method::TRACE, &mut item.trace),
            ] {
                let Some(operation) = operation else {
                    continue;
                };
                if is_protected_write(&method) {
                    let parameters = operation.parameters.get_or_insert_with(Vec::new);
                    parameters.splice(0..0, write_proof_parameters(surface));
                }
                operation
                    .responses
                    .responses
                    .insert("default".to_owned(), error_envelope().into());
            }
        }
    }
}

fn write_proof_parameters(surface: Surface) -> [RefOr<Parameter>; 2] {
    let origin = match surface {
        Surface::Customer => "Exact configured public origin",
        Surface::Admin => "Exact configured admin origin",
    };
    [
        header_parameter("Origin", origin),
        header_parameter(
            CSRF_HEADER,
            &format!(
                "Current {CSRF_COOKIE} cookie value; required with matching {CSRF_COOKIE} cookie"
            ),
        ),
    ]
}

fn header_parameter(name: &str, description: &str) -> RefOr<Parameter> {
    ParameterBuilder::new()
        .name(name)
        .parameter_in(ParameterIn::Header)
        .required(Required::True)
        .description(Some(description))
        .schema(Some(ObjectBuilder::new().schema_type(Type::String)))
        .build()
        .into()
}

fn error_envelope() -> Response {
    ResponseBuilder::new()
        .description(
            "Stable JSON error envelope for transport, validation, authentication, authorization, conflict and availability failures",
        )
        .content(
            "application/json",
            ContentBuilder::new()
                .schema(Some(Ref::from_schema_name("ErrorBody")))
                .build(),
        )
        .build()
}

#[must_use]
/// Serialize the statically derived API contract.
///
/// # Panics
/// Panics if the derived contract cannot be serialized, indicating a schema defect.
#[expect(
    clippy::expect_used,
    reason = "Serialization failure of the static contract is a programmer defect"
)]
pub fn openapi() -> String {
    Contract::openapi()
        .to_pretty_json()
        .expect("serializable contract")
}
