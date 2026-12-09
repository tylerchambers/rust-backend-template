#![allow(clippy::unwrap_used, reason = "Contract assertions fail immediately")]

const OPERATIONS: &[(&str, &str, &str)] = &[
    ("post", "/v1/auth/request", "request_login"),
    ("post", "/v1/auth/confirm", "confirm"),
    ("get", "/v1/auth/confirmation", "confirmation"),
    ("post", "/v1/auth/logout", "logout"),
    ("get", "/v1/me", "get_me"),
    ("delete", "/v1/me", "delete_account"),
    ("post", "/v1/me/email/request", "request_email_change"),
    ("post", "/v1/me/email/confirm", "confirm_email_change"),
    ("get", "/v1/me/invitations", "list_received_invitations"),
    (
        "post",
        "/v1/me/invitations/{invitation}/decline",
        "decline_invitation",
    ),
    ("get", "/v1/auth/sessions", "sessions"),
    (
        "post",
        "/v1/auth/sessions/{session}/revoke",
        "revoke_session",
    ),
    ("post", "/v1/auth/sessions/revoke-all", "revoke_all"),
    ("post", "/v1/auth/sessions/rotate", "rotate"),
    ("get", "/v1/organizations", "list_organizations"),
    ("post", "/v1/organizations", "create_org"),
    (
        "get",
        "/v1/organizations/{organization}",
        "get_organization",
    ),
    (
        "patch",
        "/v1/organizations/{organization}",
        "rename_organization",
    ),
    (
        "delete",
        "/v1/organizations/{organization}",
        "delete_organization",
    ),
    (
        "post",
        "/v1/organizations/{organization}/leave",
        "leave_organization",
    ),
    (
        "get",
        "/v1/organizations/{organization}/members",
        "list_members",
    ),
    (
        "post",
        "/v1/organizations/{organization}/members/{user}/remove",
        "remove_member",
    ),
    (
        "post",
        "/v1/organizations/{organization}/members/{user}/role",
        "change_role",
    ),
    (
        "get",
        "/v1/organizations/{organization}/member-directory",
        "list_member_directory",
    ),
    (
        "get",
        "/v1/organizations/{organization}/audit-events",
        "list_audit_events",
    ),
    (
        "get",
        "/v1/organizations/{organization}/invitations",
        "list_invitations",
    ),
    (
        "post",
        "/v1/organizations/{organization}/invitations",
        "invite",
    ),
    (
        "post",
        "/v1/organizations/{organization}/invitations/{invitation}/accept",
        "accept",
    ),
    (
        "post",
        "/v1/organizations/{organization}/invitations/{invitation}/revoke",
        "revoke_invitation",
    ),
    ("get", "/v1/me/notifications", "list_notifications"),
    (
        "get",
        "/v1/me/notifications/active-count",
        "active_notifications",
    ),
    (
        "post",
        "/v1/me/notifications/{notification}/read",
        "read_notification",
    ),
    (
        "post",
        "/v1/me/notifications/{notification}/dismiss",
        "dismiss_notification",
    ),
    (
        "get",
        "/v1/organizations/{organization}/projects",
        "list_projects",
    ),
    (
        "post",
        "/v1/organizations/{organization}/projects",
        "create_project",
    ),
    (
        "get",
        "/v1/organizations/{organization}/projects/{project}",
        "get_project",
    ),
    (
        "patch",
        "/v1/organizations/{organization}/projects/{project}",
        "rename_project",
    ),
    (
        "patch",
        "/v1/organizations/{organization}/projects/{project}/status",
        "set_project_status",
    ),
    (
        "delete",
        "/v1/organizations/{organization}/projects/{project}",
        "delete_project",
    ),
];

#[test]
fn resource_operations_keep_their_routes_and_operation_ids() {
    let contract: serde_json::Value = serde_json::from_str(&api::openapi()).unwrap();
    let actual_count: usize = contract["paths"]
        .as_object()
        .unwrap()
        .values()
        .map(|item| item.as_object().unwrap().len())
        .sum();
    assert_eq!(actual_count, OPERATIONS.len());
    for &(method, path, operation_id) in OPERATIONS {
        assert_eq!(
            contract["paths"][path][method]["operationId"], operation_id,
            "{method} {path}"
        );
    }
}

#[test]
fn semantically_distinct_commands_have_resource_owned_schemas() {
    let contract: serde_json::Value = serde_json::from_str(&api::openapi()).unwrap();
    for (path, schema) in [
        ("/v1/auth/confirm", "LoginConfirmationRequest"),
        ("/v1/me/email/request", "RequestEmailChangeRequest"),
        ("/v1/me/email/confirm", "ConfirmEmailChangeRequest"),
        ("/v1/organizations", "CreateOrganizationRequest"),
        (
            "/v1/organizations/{organization}/projects",
            "CreateProjectRequest",
        ),
        (
            "/v1/organizations/{organization}/invitations/{invitation}/accept",
            "AcceptInvitationRequest",
        ),
        (
            "/v1/organizations/{organization}/invitations",
            "InvitationRequest",
        ),
        (
            "/v1/organizations/{organization}/members/{user}/role",
            "ChangeMemberRoleRequest",
        ),
    ] {
        assert_eq!(
            contract["paths"][path]["post"]["requestBody"]["content"]["application/json"]["schema"]
                ["$ref"],
            format!("#/components/schemas/{schema}")
        );
        assert_eq!(
            contract["components"]["schemas"][schema]["additionalProperties"], false,
            "{schema}"
        );
    }
    for path in [
        "/v1/organizations/{organization}/invitations/{invitation}/revoke",
        "/v1/organizations/{organization}/members/{user}/remove",
        "/v1/me/invitations/{invitation}/decline",
        "/v1/organizations/{organization}/leave",
    ] {
        assert!(
            contract["paths"][path]["post"].get("requestBody").is_none(),
            "{path}"
        );
    }
    for schema in [
        "ChangeMemberRoleRequest",
        "InvitationRequest",
        "InvitationSummaryResponse",
        "MemberSummaryResponse",
        "DirectoryMemberResponse",
        "OrganizationSummaryResponse",
    ] {
        let schema = &contract["components"]["schemas"][schema];
        assert_eq!(schema["properties"]["is_admin"]["type"], "boolean");
        assert!(
            schema["required"]
                .as_array()
                .unwrap()
                .iter()
                .any(|key| key == "is_admin")
        );
    }
    assert_eq!(
        contract["paths"]["/v1/organizations/{organization}/invitations"]["post"]["responses"]["201"]
            ["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/InvitationResponse"
    );
}

#[test]
fn project_deletion_requires_the_reviewed_version_in_the_query_without_a_body() {
    let contract: serde_json::Value = serde_json::from_str(&api::openapi()).unwrap();
    let delete =
        &contract["paths"]["/v1/organizations/{organization}/projects/{project}"]["delete"];
    assert!(delete.get("requestBody").is_none());
    let version = delete["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|param| param["name"] == "version")
        .unwrap();
    assert_eq!(version["in"], "query");
    assert_eq!(version["required"], true);
    assert_eq!(version["schema"]["type"], "integer");
    assert_eq!(version["schema"]["format"], "int64");
}

#[test]
fn every_operation_describes_errors_and_html_pages_describe_text() {
    let contract: serde_json::Value = serde_json::from_str(&api::openapi()).unwrap();
    for (path, item) in contract["paths"].as_object().unwrap() {
        for operation in item.as_object().unwrap().values() {
            for (status, response) in operation["responses"].as_object().unwrap() {
                assert!(
                    response["description"]
                        .as_str()
                        .is_some_and(|text| !text.trim().is_empty()),
                    "{path} {status}: missing response description"
                );
            }
            assert_eq!(
                operation["responses"]["default"]["content"]["application/json"]["schema"]["$ref"],
                "#/components/schemas/ErrorBody",
                "{path}"
            );
            if path.ends_with("confirmation") {
                assert_eq!(
                    operation["responses"]["200"]["content"]["text/html"]["schema"]["type"],
                    "string",
                    "{path}"
                );
            }
        }
    }
    assert_eq!(
        contract["components"]["securitySchemes"]["session"]["name"],
        "__Host-session"
    );
}
