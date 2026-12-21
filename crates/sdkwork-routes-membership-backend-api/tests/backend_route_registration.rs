//! Backend route registration guard for the membership management surface.
//!
//! Follows the existing backend route tests: the axum router, the generated
//! route manifest (built from `apis/backend-api/membership`), and the authored
//! OpenAPI contract must all expose the same operation, permission, and
//! membership-owned scope. A route registered without a contract (or a contract
//! without a route) fails here instead of at runtime.

const ADMIN_ROUTER_SOURCE: &str = include_str!("../src/admin_router.rs");
const PATHS_SOURCE: &str = include_str!("../src/paths.rs");
const OPENAPI_SOURCE: &str =
    include_str!("../../../apis/backend-api/membership/membership-backend-api.openapi.json");

use sdkwork_routes_membership_backend_api::backend_route_manifest;

#[test]
fn team_subscriptions_operation_is_registered_in_the_backend_route_manifest() {
    let manifest = backend_route_manifest();
    let route = manifest
        .match_route("GET", "/backend/v3/api/memberships/team_subscriptions")
        .expect("GET team_subscriptions must be registered in the backend route manifest");

    assert_eq!("teamSubscriptions.list", route.operation_id);
    assert_eq!(
        Some("commerce.memberships.read"),
        route.required_permission,
        "the admin read model is a commerce.memberships.read operation",
    );
}

#[test]
fn team_subscriptions_route_is_mounted_on_the_admin_router() {
    assert!(
        ADMIN_ROUTER_SOURCE.contains("/backend/v3/api/memberships/team_subscriptions"),
        "the admin router must mount the team subscriptions route",
    );
    assert!(
        ADMIN_ROUTER_SOURCE.contains("get(list_team_subscriptions)"),
        "the team subscriptions route must be a GET handler",
    );
    assert_eq!(
        "/team_subscriptions",
        sdkwork_routes_membership_backend_api::paths::TEAM_SUBSCRIPTIONS,
    );
    assert!(
        PATHS_SOURCE.contains("pub const TEAM_SUBSCRIPTIONS"),
        "the backend path constants must name the team subscriptions route",
    );
}

#[test]
fn team_subscriptions_handler_projects_membership_owned_facts_only() {
    let handler = ADMIN_ROUTER_SOURCE
        .split("async fn list_team_subscriptions(")
        .nth(1)
        .expect("list_team_subscriptions handler")
        .split("\nasync fn ")
        .next()
        .unwrap_or_default();

    // Tenant scope comes from the backend principal, never from a header.
    assert!(handler.contains("admin_membership_subject_from_context(&ctx)"));
    assert!(!handler.contains("x-sdkwork-organization-id"));
    assert!(!handler.contains("x-organization-id"));

    // No IAM port: organization profiles, roles, and member rows are IAM-owned.
    for forbidden in ["organization_directory", "authorize_organization_action"] {
        assert!(
            !handler.contains(forbidden),
            "the team subscription read model must not call {forbidden}",
        );
    }

    // The list query exposes the standard management window and filters.
    for query_field in [
        "q",
        "status",
        "plan_id",
        "organization_id",
        "page",
        "page_size",
        "cursor",
    ] {
        assert!(
            ADMIN_ROUTER_SOURCE.contains(&format!("{query_field}: Option")),
            "AdminTeamSubscriptionsQuery must expose {query_field}",
        );
    }
    assert!(handler.contains("list_admin_team_subscriptions"));
}

#[test]
fn team_subscriptions_contract_declares_the_standard_envelope_and_permission() {
    let contract: serde_json::Value =
        serde_json::from_str(OPENAPI_SOURCE).expect("backend OpenAPI must be valid JSON");
    let operation = &contract["paths"]["/backend/v3/api/memberships/team_subscriptions"]["get"];

    assert_eq!("teamSubscriptions.list", operation["operationId"]);
    assert_eq!(
        "commerce.memberships.read",
        operation["x-sdkwork-permission"]
    );
    assert_eq!("backend-api", operation["x-sdkwork-api-surface"]);
    assert_eq!(
        "memberships.teamSubscriptions",
        operation["x-sdkwork-resource"]
    );
    assert_eq!(
        "#/components/schemas/AdminTeamSubscriptionListResponse",
        operation["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
    );

    for parameter in [
        "q",
        "status",
        "plan_id",
        "organization_id",
        "page",
        "page_size",
        "cursor",
    ] {
        assert!(
            operation["parameters"]
                .as_array()
                .expect("parameters")
                .iter()
                .any(|item| item["name"] == parameter),
            "the operation must declare the {parameter} query parameter",
        );
    }
    let page_size = operation["parameters"]
        .as_array()
        .expect("parameters")
        .iter()
        .find(|item| item["name"] == "page_size")
        .expect("page_size parameter");
    assert_eq!(1, page_size["schema"]["minimum"]);
    assert_eq!(200, page_size["schema"]["maximum"]);

    let item = &contract["components"]["schemas"]["AdminTeamSubscriptionItem"]["properties"];
    for field in ["seatsPurchased", "seatsUsed", "seatsAvailable"] {
        assert_eq!("string", item[field]["type"], "{field} must be a string");
        assert_eq!("int64", item[field]["format"], "{field} must be int64");
        assert_eq!(
            true, item[field]["x-sdkwork-int64-string"],
            "{field} must declare x-sdkwork-int64-string",
        );
    }
    for field in ["subscriptionId", "organizationId", "planId", "ownerUserId"] {
        assert_eq!("string", item[field]["type"], "{field} must be a string id");
    }
}

/// The admin console must be able to license organizations, not only read
/// their subscription rows: seat assignment, release, policy, and reconciliation
/// are the operations that make a purchased seat usable.
#[test]
fn admin_team_seat_operations_are_mounted_on_the_admin_router() {
    for (route, handler) in [
        (
            "/backend/v3/api/memberships/team_seats",
            "get(list_team_seats).post(assign_team_seat)",
        ),
        (
            "/backend/v3/api/memberships/team_seats/{userId}",
            "delete(release_team_seat)",
        ),
        (
            "/backend/v3/api/memberships/team_seats/policy",
            "patch(update_team_seat_policy)",
        ),
        (
            "/backend/v3/api/memberships/team_seats/reconcile",
            "post(reconcile_team_seats)",
        ),
    ] {
        assert!(
            ADMIN_ROUTER_SOURCE.contains(route),
            "the admin router must mount {route}",
        );
        assert!(
            ADMIN_ROUTER_SOURCE.contains(handler),
            "{route} must be handled by {handler}",
        );
    }
}

/// Admin seat handlers resolve the organization from the explicit request
/// value and keep the tenant on the backend principal; they must never read an
/// identity projection header.
#[test]
fn admin_team_seat_handlers_scope_by_request_and_principal() {
    for handler_name in [
        "async fn list_team_seats(",
        "async fn assign_team_seat(",
        "async fn release_team_seat(",
        "async fn update_team_seat_policy(",
        "async fn reconcile_team_seats(",
    ] {
        let handler = ADMIN_ROUTER_SOURCE
            .split(handler_name)
            .nth(1)
            .unwrap_or_else(|| panic!("{handler_name} must exist"))
            .split("\nasync fn ")
            .next()
            .unwrap_or_default();
        assert!(
            handler.contains("admin_membership_subject_from_context(&ctx)"),
            "{handler_name} must take the tenant from the backend principal",
        );
        // Handlers resolve the target through `resolve_admin_organization_target`,
        // which validates the requested organization against the principal's
        // server-resolved scope and then delegates to `require_admin_organization_id`.
        // Asserting on the stricter helper keeps the explicit-organization rule
        // while allowing the scope check the handlers now perform.
        assert!(
            handler.contains("resolve_admin_organization_target("),
            "{handler_name} must require an explicit organization id",
        );
        for forbidden in [
            "x-sdkwork-organization-id",
            "x-organization-id",
            "x-tenant-id",
        ] {
            assert!(
                !handler.contains(forbidden),
                "{handler_name} must not read the {forbidden} header",
            );
        }
    }
    assert!(
        ADMIN_ROUTER_SOURCE.contains("fn resolve_admin_organization_target("),
        "the router must keep the organization-scope resolver",
    );
    let resolver = ADMIN_ROUTER_SOURCE
        .split("fn resolve_admin_organization_target(")
        .nth(1)
        .unwrap_or_default();
    assert!(
        resolver.contains("require_admin_organization_id("),
        "the organization-scope resolver must still require an explicit organization id",
    );
}

/// The angel membership switch and headcount cap are managed from
/// `/admin/memberships/packages`, so the read route must require the read
/// permission and the write route the management permission.
#[test]
fn angel_program_operations_are_registered_with_read_and_manage_permissions() {
    let manifest = backend_route_manifest();

    let read = manifest
        .match_route("GET", "/backend/v3/api/memberships/programs/{audience}")
        .expect("GET angel_program must be registered in the backend route manifest");
    assert_eq!("programs.retrieve", read.operation_id);
    assert_eq!(Some("commerce.memberships.read"), read.required_permission);

    let update = manifest
        .match_route("PATCH", "/backend/v3/api/memberships/programs/{audience}")
        .expect("PATCH angel_program must be registered in the backend route manifest");
    assert_eq!("programs.update", update.operation_id);
    assert_eq!(
        Some("commerce.memberships.manage"),
        update.required_permission
    );

    assert!(
        ADMIN_ROUTER_SOURCE.contains("/backend/v3/api/memberships/programs/{audience}"),
        "the admin router must mount the angel program route",
    );
    assert!(
        ADMIN_ROUTER_SOURCE
            .contains("get(retrieve_membership_program).patch(update_membership_program)"),
        "the angel program route must combine the read and update handlers",
    );
}

/// The program exposes one tier entry per angel plan, and every headcount stays
/// a decimal string so a large cap or count never rounds in the browser.
#[test]
fn angel_program_contract_keeps_int64_headcounts_as_strings() {
    let contract: serde_json::Value =
        serde_json::from_str(OPENAPI_SOURCE).expect("backend OpenAPI must be valid JSON");

    let update = &contract["paths"]["/backend/v3/api/memberships/programs/{audience}"]["patch"];
    assert_eq!("programs.update", update["operationId"]);
    assert_eq!(
        "commerce.memberships.manage",
        update["x-sdkwork-permission"]
    );
    assert_eq!(
        "#/components/schemas/AdminMembershipProgramMutation",
        update["requestBody"]["content"]["application/json"]["schema"]["$ref"],
    );
    let mutation = &contract["components"]["schemas"]["AdminMembershipProgramMutation"];
    assert_eq!("boolean", mutation["properties"]["enabled"]["type"]);
    assert_eq!(
        "array", mutation["properties"]["tiers"]["type"],
        "tiers must be an array",
    );
    assert_eq!(
        "#/components/schemas/AdminMembershipProgramTierMutation",
        mutation["properties"]["tiers"]["items"]["$ref"],
    );
    assert_eq!(
        "#/components/schemas/MembershipProgramContactMutation",
        mutation["properties"]["contact"]["$ref"],
        "the program mutation must carry the enterprise WeChat contact",
    );

    let item = &contract["components"]["schemas"]["AdminMembershipProgramItem"];
    let required = item["required"]
        .as_array()
        .expect("angel program item required fields");
    for field in ["audience", "enabled", "tiers", "contact", "updatedAt"] {
        assert!(
            required.iter().any(|value| value == field),
            "{field} must be required",
        );
    }
    assert_eq!(
        "#/components/schemas/AdminMembershipProgramTier",
        item["properties"]["tiers"]["items"]["$ref"],
    );
    assert_eq!(
        "#/components/schemas/MembershipProgramContact", item["properties"]["contact"]["$ref"],
        "the program read model must carry the enterprise WeChat contact",
    );

    let tier = &contract["components"]["schemas"]["AdminMembershipProgramTier"];
    let tier_required = tier["required"].as_array().expect("tier required fields");
    for field in [
        "planId",
        "planCode",
        "name",
        "rank",
        "maxMembers",
        "memberCount",
    ] {
        assert!(
            tier_required.iter().any(|value| value == field),
            "tier {field} must be required",
        );
    }
    for field in ["rank", "maxMembers", "memberCount"] {
        assert_eq!("string", tier["properties"][field]["type"], "{field}");
        assert_eq!("int64", tier["properties"][field]["format"], "{field}");
        assert_eq!(
            true, tier["properties"][field]["x-sdkwork-int64-string"],
            "{field} must declare x-sdkwork-int64-string",
        );
    }
}

/// The operator "open a seat subscription" command must be mounted, contracted,
/// and int64-safe: it is the trial provisioning path used by customer marketing.
#[test]
fn team_subscription_grant_is_registered_with_manage_permission() {
    let manifest = backend_route_manifest();
    let route = manifest
        .match_route(
            "POST",
            "/backend/v3/api/memberships/team_subscriptions/grant",
        )
        .expect("POST team_subscriptions/grant must be registered");
    assert_eq!("teamSubscriptions.grant", route.operation_id);
    assert_eq!(
        Some("commerce.memberships.manage"),
        route.required_permission,
        "opening a subscription is an operator management command",
    );

    assert!(
        ADMIN_ROUTER_SOURCE.contains("/backend/v3/api/memberships/team_subscriptions/grant"),
        "the admin router must mount the grant route",
    );
    assert!(ADMIN_ROUTER_SOURCE.contains("post(grant_team_subscription)"));

    let contract: serde_json::Value =
        serde_json::from_str(OPENAPI_SOURCE).expect("backend OpenAPI must be valid JSON");
    let operation =
        &contract["paths"]["/backend/v3/api/memberships/team_subscriptions/grant"]["post"];
    assert_eq!("teamSubscriptions.grant", operation["operationId"]);
    assert_eq!(
        "commerce.memberships.manage",
        operation["x-sdkwork-permission"]
    );
    assert_eq!(
        "#/components/schemas/AdminTeamSubscriptionGrantRequest",
        operation["requestBody"]["content"]["application/json"]["schema"]["$ref"],
    );
    assert_eq!(
        "#/components/schemas/AdminTeamSubscriptionResponse",
        operation["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
    );

    let request =
        &contract["components"]["schemas"]["AdminTeamSubscriptionGrantRequest"]["properties"];
    for field in ["packageId", "seats"] {
        assert_eq!("string", request[field]["type"], "{field} must be a string");
        assert_eq!("int64", request[field]["format"], "{field} must be int64");
        assert_eq!(
            true, request[field]["x-sdkwork-int64-string"],
            "{field} must declare x-sdkwork-int64-string",
        );
    }
    assert!(
        request.get("durationUnit").is_none() && request.get("durationValue").is_none(),
        "the operator grant uses the package's own term, not a free calendar term",
    );
    assert_eq!(true, request["extendExisting"]["default"]);
}

#[test]
fn team_subscription_expand_seats_is_registered_with_manage_permission() {
    let manifest = backend_route_manifest();
    let route = manifest
        .match_route(
            "POST",
            "/backend/v3/api/memberships/team_subscriptions/expand_seats",
        )
        .expect("POST team_subscriptions/expand_seats must be registered");
    assert_eq!("teamSubscriptions.expandSeats", route.operation_id);
    assert_eq!(
        Some("commerce.memberships.manage"),
        route.required_permission,
        "expanding a subscription is an operator management command",
    );

    assert!(
        ADMIN_ROUTER_SOURCE
            .contains("/backend/v3/api/memberships/team_subscriptions/expand_seats"),
        "the admin router must mount the expand_seats route",
    );
    assert!(ADMIN_ROUTER_SOURCE.contains("post(expand_team_subscription_seats)"));

    let contract: serde_json::Value =
        serde_json::from_str(OPENAPI_SOURCE).expect("backend OpenAPI must be valid JSON");
    let operation =
        &contract["paths"]["/backend/v3/api/memberships/team_subscriptions/expand_seats"]["post"];
    assert_eq!("teamSubscriptions.expandSeats", operation["operationId"]);
    assert_eq!(
        "commerce.memberships.manage",
        operation["x-sdkwork-permission"]
    );
    assert_eq!(
        "#/components/schemas/AdminTeamSubscriptionExpandSeatsRequest",
        operation["requestBody"]["content"]["application/json"]["schema"]["$ref"],
    );
    assert_eq!(
        "#/components/schemas/AdminTeamSubscriptionResponse",
        operation["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
    );

    let request = &contract["components"]["schemas"]
        ["AdminTeamSubscriptionExpandSeatsRequest"];
    let required = request["required"].as_array().expect("required fields");
    for field in ["organizationId", "seats", "idempotencyKey"] {
        assert!(
            required.iter().any(|value| value == field),
            "{field} must be required",
        );
    }
    let seats = &request["properties"]["seats"];
    assert_eq!("string", seats["type"], "seats must be a string");
    assert_eq!("int64", seats["format"], "seats must be int64");
    assert_eq!(
        true, seats["x-sdkwork-int64-string"],
        "seats must declare x-sdkwork-int64-string",
    );
}

#[test]
fn admin_package_read_model_exposes_the_team_seat_range() {
    let contract: serde_json::Value =
        serde_json::from_str(OPENAPI_SOURCE).expect("backend OpenAPI must be valid JSON");
    let item = &contract["components"]["schemas"]["AdminMembershipPackageItem"];
    let required = item["required"].as_array().expect("required fields");
    for field in ["seatMin", "seatMax", "seatPointsAmount"] {
        assert!(
            required.iter().any(|value| value == field),
            "{field} must be required",
        );
        assert_eq!("string", item["properties"][field]["type"], "{field}");
        assert_eq!("int64", item["properties"][field]["format"], "{field}");
        assert_eq!(
            true, item["properties"][field]["x-sdkwork-int64-string"],
            "{field} must declare x-sdkwork-int64-string",
        );
    }
}

#[test]
fn admin_package_contract_exposes_optional_monthly_team_credit_policy() {
    let contract: serde_json::Value =
        serde_json::from_str(OPENAPI_SOURCE).expect("backend OpenAPI must be valid JSON");
    let item = &contract["components"]["schemas"]["AdminMembershipPackageItem"];
    assert_eq!(
        true, item["properties"]["seatMonthlyCreditQuantity"]["x-sdkwork-int64-string"],
        "admin package read model must keep the monthly rate as an int64 string",
    );
    assert_eq!(
        "int64",
        item["properties"]["seatMonthlyCreditQuantity"]["format"]
    );
    let mutation = &contract["components"]["schemas"]["AdminMembershipPackageMutation"];
    let properties = mutation["properties"].as_object().expect("mutation properties");
    assert!(properties.contains_key("seatMonthlyCreditQuantity"));
    assert!(properties.contains_key("seatCreditPolicyVersion"));
    let required = mutation["required"].as_array().expect("required fields");
    assert!(
        !required.iter().any(|value| value == "seatMonthlyCreditQuantity"),
        "omitting the policy must preserve the existing setting"
    );
}
