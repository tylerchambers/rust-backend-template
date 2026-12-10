use crate::{
    audit_events,
    authentication::{self, IdentityResponse, LoginConfirmationRequest, LoginRequest},
    error::ErrorBody,
    federation_settings, invitations, memberships, notifications, operator_auth,
    organizations::{self, CreateOrganizationRequest, OrganizationResponse},
    platform,
    projects::{self, CreateProjectRequest, ProjectResponse, RenameProjectRequest},
    sessions,
};
use utoipa::OpenApi;

#[derive(OpenApi)]
#[openapi(
    paths(
        operator_auth::operator_request,
        operator_auth::operator_confirm,
        operator_auth::operator_confirmation,
        operator_auth::operator_logout,
        operator_auth::operator_me,
        operator_auth::provision_operator,
        operator_auth::revoke_operator,
        federation_settings::organization_sso,
        federation_settings::sign_in_methods,
        federation_settings::disconnect_method,
        federation_settings::pending_federation,
        federation_settings::confirm_pending_federation,
        federation_settings::request_federation_mailbox,
        federation_settings::require_work_sso,
        federation_settings::disable_work_sso,
        federation_settings::reset_work_binding,
        federation_settings::recover_work_sso,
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
        crate::federation::public_connections,
        crate::federation::start_federation,
        crate::federation::finish_federation,
        crate::federation::federation_landing,
        authentication::request_login,
        authentication::confirm,
        authentication::confirmation,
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
    modifiers(&ContractSecurity),
    components(schemas(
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
                SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new("__Host-session"))),
            );
            components.add_security_scheme(
                "operator",
                SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new("__Host-operator"))),
            );
        }
    }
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
