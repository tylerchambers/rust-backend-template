use crate::{
    audit_events,
    authentication::{self, IdentityResponse, LoginConfirmationRequest, LoginRequest},
    error::ErrorBody,
    invitations, memberships, notifications,
    organizations::{self, CreateOrganizationRequest, OrganizationResponse},
    projects::{self, CreateProjectRequest, ProjectResponse, RenameProjectRequest},
    sessions,
};
use utoipa::OpenApi;

#[derive(OpenApi)]
#[openapi(
    paths(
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
