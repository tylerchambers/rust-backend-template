#![allow(clippy::unwrap_used, reason = "Contract assertions fail immediately")]

/// Operations that require a CAPTCHA token. Pinned so adding or removing one is
/// a reviewed contract change; the reasoning lives in `docs/captcha.md`.
const CAPTCHA_PROTECTED: &[(&str, &str)] = &[
    ("post", "/v1/auth/request"),
    ("post", "/v1/me/email/request"),
    ("post", "/v1/organizations/{organization}/invitations"),
];

const OPERATIONS: &[(&str, &str, &str)] = &[
    ("get", "/v1/captcha", "captcha_config"),
    ("post", "/v1/auth/request", "request_login"),
    ("post", "/v1/auth/confirm", "confirm"),
    ("get", "/v1/auth/csrf", "csrf"),
    ("post", "/v1/auth/logout", "logout"),
    ("post", "/v1/admin/auth/request", "operator_request"),
    ("post", "/v1/admin/auth/confirm", "operator_confirm"),
    ("get", "/v1/admin/auth/csrf", "operator_csrf"),
    ("post", "/v1/admin/auth/logout", "operator_logout"),
    ("get", "/v1/admin/me", "operator_me"),
    ("post", "/v1/admin/operators", "provision_operator"),
    ("get", "/v1/admin/operators", "platform_operators"),
    ("get", "/v1/admin/operators/{id}", "platform_operator"),
    ("post", "/v1/admin/operators/{id}/revoke", "revoke_operator"),
    ("get", "/v1/admin/accounts", "platform_accounts"),
    ("get", "/v1/admin/accounts/{id}", "platform_account"),
    (
        "get",
        "/v1/admin/accounts/{id}/memberships",
        "account_memberships",
    ),
    (
        "post",
        "/v1/admin/accounts/{id}/suspend",
        "suspend_platform_account",
    ),
    (
        "post",
        "/v1/admin/accounts/{id}/restore",
        "restore_platform_account",
    ),
    ("get", "/v1/admin/organizations", "platform_organizations"),
    (
        "get",
        "/v1/admin/organizations/{id}",
        "platform_organization",
    ),
    (
        "get",
        "/v1/admin/organizations/{id}/members",
        "organization_members",
    ),
    (
        "post",
        "/v1/admin/organizations/{id}/archive",
        "archive_platform_organization",
    ),
    (
        "post",
        "/v1/admin/organizations/{id}/restore",
        "restore_platform_organization",
    ),
    ("get", "/v1/admin/projects", "platform_projects"),
    ("get", "/v1/admin/projects/{id}", "platform_project"),
    (
        "post",
        "/v1/admin/projects/{id}/archive",
        "archive_platform_project",
    ),
    (
        "post",
        "/v1/admin/projects/{id}/restore",
        "restore_platform_project",
    ),
    ("get", "/v1/admin/invitations", "platform_invitations"),
    ("get", "/v1/admin/invitations/{id}", "platform_invitation"),
    (
        "post",
        "/v1/admin/invitations/{id}/revoke",
        "revoke_platform_invitation",
    ),
    ("get", "/v1/admin/audit-log", "platform_audit_log"),
    ("get", "/v1/me", "get_me"),
    ("delete", "/v1/me", "delete_account"),
    ("get", "/v1/me/deletion-blockers", "deletion_blockers"),
    (
        "delete",
        "/v1/me/deletion-blockers/{organization}",
        "delete_blocking_organization",
    ),
    ("get", "/v1/me/email", "email_change_state"),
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
        "post",
        "/v1/organizations/{organization}/archive",
        "archive_organization",
    ),
    (
        "post",
        "/v1/organizations/{organization}/restore",
        "restore_organization",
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
    ("post", "/v1/me/invitations/{invitation}/accept", "accept"),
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
];

#[test]
fn resource_operations_keep_their_routes_and_operation_ids() {
    let contract: serde_json::Value = serde_json::from_str(&api::openapi()).unwrap();
    let total_operations: usize = contract["paths"]
        .as_object()
        .unwrap()
        .values()
        .map(|item| item.as_object().unwrap().len())
        .sum();
    assert_eq!(
        total_operations,
        OPERATIONS.len(),
        "Every documented OpenAPI operation must be pinned in OPERATIONS"
    );
    for &(method, path, operation_id) in OPERATIONS {
        assert_eq!(
            contract["paths"][path][method]["operationId"], operation_id,
            "{method} {path}"
        );
    }
}

#[test]
fn every_request_body_schema_forbids_unknown_fields() {
    let contract: serde_json::Value = serde_json::from_str(&api::openapi()).unwrap();
    for (path, item) in contract["paths"].as_object().unwrap() {
        for (method, operation) in item.as_object().unwrap() {
            let Some(request_body) = operation.get("requestBody") else {
                continue;
            };
            let schema_value = &request_body["content"]["application/json"]["schema"];
            assert!(
                schema_value.is_object(),
                "{method} {path}: requestBody must define an application/json schema"
            );
            let (label, schema) = if let Some(reference) = schema_value["$ref"].as_str() {
                let name = reference
                    .strip_prefix("#/components/schemas/")
                    .unwrap_or_else(|| panic!("{method} {path}: unexpected $ref {reference}"));
                (name, &contract["components"]["schemas"][name])
            } else {
                ("inline schema", schema_value)
            };
            if let Some(variants) = schema["oneOf"].as_array() {
                for variant in variants {
                    assert_eq!(
                        variant["additionalProperties"], false,
                        "{method} {path}: {label} variant must forbid unknown fields"
                    );
                }
            } else {
                assert_eq!(
                    schema["additionalProperties"], false,
                    "{method} {path}: {label} must forbid unknown fields"
                );
            }
        }
    }
}

#[test]
fn semantically_distinct_commands_have_resource_owned_schemas() {
    let contract: serde_json::Value = serde_json::from_str(&api::openapi()).unwrap();
    for (path, schema) in [
        ("/v1/me/email/request", "RequestEmailChangeRequest"),
        ("/v1/organizations", "CreateOrganizationRequest"),
        (
            "/v1/organizations/{organization}/projects",
            "CreateProjectRequest",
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
    for (path, schema) in [
        ("/v1/auth/confirm", "LoginConfirmationRequest"),
        ("/v1/me/email/confirm", "ConfirmEmailChangeRequest"),
    ] {
        let operation = &contract["paths"][path]["post"];
        assert_eq!(
            operation["requestBody"]["content"]["application/json"]["schema"]["$ref"],
            format!("#/components/schemas/{schema}")
        );
        assert_eq!(
            operation["responses"]["429"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/ErrorBody"
        );
        let variants = contract["components"]["schemas"][schema]["oneOf"]
            .as_array()
            .unwrap();
        assert_eq!(variants.len(), 2);
        for variant in variants {
            assert_eq!(variant["additionalProperties"], false);
        }
    }
    for path in [
        "/v1/me/invitations/{invitation}/accept",
        "/v1/organizations/{organization}/invitations/{invitation}/revoke",
        "/v1/organizations/{organization}/members/{user}/remove",
        "/v1/me/invitations/{invitation}/decline",
        "/v1/organizations/{organization}/leave",
        "/v1/organizations/{organization}/archive",
        "/v1/organizations/{organization}/restore",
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
fn email_change_accepts_only_a_link_token_or_a_six_digit_code() {
    let contract: serde_json::Value = serde_json::from_str(&api::openapi()).unwrap();
    let variants = contract["components"]["schemas"]["ConfirmEmailChangeRequest"]["oneOf"]
        .as_array()
        .unwrap();
    for (field, pattern) in [("token", "^[0-9a-f]{64}$"), ("code", "^[0-9]{6}$")] {
        let variant = variants
            .iter()
            .find(|variant| variant["properties"].get(field).is_some())
            .unwrap();
        assert_eq!(variant["required"], serde_json::json!([field]));
        assert_eq!(variant["properties"].as_object().unwrap().len(), 1);
        assert_eq!(variant["properties"][field]["type"], "string");
        assert_eq!(variant["properties"][field]["pattern"], pattern);
    }
}

#[test]
fn every_write_documents_its_enforced_proofs_and_reads_do_not() {
    let contract: serde_json::Value = serde_json::from_str(&api::openapi()).unwrap();
    for (path, item) in contract["paths"].as_object().unwrap() {
        let admin = path == "/v1/admin" || path.starts_with("/v1/admin/");
        for (method, operation) in item.as_object().unwrap() {
            let headers: Vec<(&str, &str)> = operation["parameters"]
                .as_array()
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .filter(|parameter| parameter["in"] == "header")
                .map(|parameter| {
                    assert_eq!(parameter["required"], true, "{method} {path}");
                    (
                        parameter["name"].as_str().unwrap(),
                        parameter["description"].as_str().unwrap(),
                    )
                })
                .collect();
            if matches!(method.as_str(), "get" | "head" | "options") {
                assert!(headers.is_empty(), "{method} {path}: {headers:?}");
                continue;
            }
            let origin = if admin {
                "Exact configured admin origin"
            } else {
                "Exact configured public origin"
            };
            let mut expected = vec![
                ("Origin", origin),
                (
                    "x-csrf-token",
                    "Current __Host-csrf cookie value; required with matching __Host-csrf cookie",
                ),
            ];
            if CAPTCHA_PROTECTED.contains(&(method.as_str(), path.as_str())) {
                expected.push((
                    "x-captcha-token",
                    "Single-use CAPTCHA token for this operation; see GET /v1/captcha",
                ));
                assert!(
                    operation["responses"]["400"]["description"]
                        .as_str()
                        .is_some_and(|text| text.contains("captcha_failed")),
                    "{method} {path}"
                );
            }
            assert_eq!(headers, expected, "{method} {path}");
        }
    }
}

#[test]
fn every_operation_describes_errors_and_csrf_bootstraps_have_no_body() {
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
            if path.ends_with("/auth/csrf") {
                assert!(
                    operation["responses"]["204"]["content"].is_null(),
                    "{path}: the CSRF bootstrap has no body"
                );
            }
        }
    }
    assert_eq!(
        contract["components"]["securitySchemes"]["session"]["name"],
        "__Host-session"
    );
    assert_eq!(
        contract["components"]["securitySchemes"]["operator"]["name"],
        "__Host-operator"
    );
}
