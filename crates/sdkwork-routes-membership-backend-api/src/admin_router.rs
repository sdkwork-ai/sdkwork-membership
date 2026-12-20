//! Backend-API HTTP adapters for the membership surface (`/backend/v3/api/memberships/*`).
//!
//! Handlers receive the canonical `WebRequestContext` injected by the
//! `sdkwork-web-framework` interceptor chain and emit responses through the
//! standard `SdkWorkApiResponse` / `application/problem+json` envelopes defined
//! in `API_SPEC.md` §15–§16. No handler hand-builds a wire envelope.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::routing::{delete, get, patch, post, put};
use axum::Router;
use serde::Deserialize;
use sqlx::PgPool;

use crate::response::{
    finish_api_created, finish_api_json, finish_api_no_content, ApiProblem, ItemEnvelope,
};
use crate::subject::numeric_runtime_subject_from_context;
use sdkwork_contract_service::CommerceServiceError;
use sdkwork_membership_repository_sqlx::shared::{
    current_timestamp_string, normalize_optional_text,
};
use sdkwork_membership_repository_sqlx::{
    admin_membership_catalog_meta, default_billing_cycle_for_duration,
    is_valid_membership_audience, is_valid_membership_billing_cycle, is_valid_membership_category,
    is_valid_membership_purchase_model, is_valid_membership_qualification_type,
    is_valid_membership_seat_policy_update, AdminAddTeamSeatBlacklistCommand,
    AdminAllocateTeamSeatsCommand, AdminAssignTeamSeatCommand, AdminBulkReleaseTeamSeatsCommand,
    AdminCreateTeamSeatPolicyCommand,
    AdminDeleteTeamSeatPolicyCommand, AdminExpandTeamSubscriptionSeatsCommand,
    AdminExportTeamSeatsQuery, AdminGrantTeamSubscriptionCommand,
    AdminMembershipPackageGroupMutation, AdminMembershipPackageMutation,
    AdminMembershipPlanMutation, AdminMembershipProgramContactMutation,
    AdminMembershipProgramTierMutation, AdminMembershipQualificationItem, AdminMembershipStore,
    AdminMembershipSubject, AdminReconcileTeamSeatsCommand, AdminReleaseTeamSeatCommand,
    AdminRemoveTeamSeatBlacklistCommand, AdminTeamSeatDetailQuery, AdminTeamSeatOverviewQuery,
    AdminTeamSeatReconciliation,
    AdminTriggerTeamSeatLoginCommand, AdminUpdateTeamSeatPolicyAllocationCommand,
    AdminUpdateTeamSeatPolicyCommand, AppMembershipBenefitItem, AppMembershipEntityIdGenerator,
    AppMembershipTeamScope, CreateAdminMembershipPackageCommand,
    CreateAdminMembershipPackageGroupCommand, CreateAdminMembershipPlanCommand,
    DeleteAdminMembershipPackageCommand, DeleteAdminMembershipPackageGroupCommand,
    DeleteAdminMembershipPlanCommand, ListAdminMembershipEntitlementsQuery,
    ListAdminMembershipMembersQuery, ListAdminMembershipPackageGroupsQuery,
    ListAdminMembershipPackagesQuery, ListAdminMembershipPlansQuery,
    ListAdminTeamSeatAuditQuery, ListAdminTeamSeatBlacklistQuery, ListAdminTeamSeatPoliciesQuery,
    ListAdminTeamSeatUnmetQuery,
    ListAdminTeamSeatsQuery, ListAdminTeamSubscriptionsQuery, PostgresCommerceMembershipStore,
    RetrieveAdminMembershipMemberQuery, SnowflakeMembershipEntityIdGenerator,
    TeamSubscriptionShrinkCommand, TeamSubscriptionShrinkFuturePeriod,
    UpdateAdminMembershipMemberStatusCommand, UpdateAdminMembershipPackageCommand,
    UpdateAdminMembershipPackageGroupCommand, UpdateAdminMembershipPlanCommand,
    UpdateAdminMembershipProgramCommand,
};
use sdkwork_utils_rust::{MAX_LIST_PAGE, MAX_LIST_PAGE_SIZE};
use sdkwork_web_core::WebRequestContext;

const MAX_CODE_LEN: usize = 128;
const MAX_NAME_LEN: usize = 128;
const DEFAULT_OPERATOR_TYPE: i32 = 1;

#[derive(Clone)]
struct AdminMembershipState {
    store: Arc<dyn AdminMembershipStore + Send + Sync>,
    entity_id_generator: Arc<dyn AppMembershipEntityIdGenerator + Send + Sync>,
}

#[derive(Debug, Deserialize)]
struct AdminMembershipStatusQuery {
    category: Option<String>,
    visible_on_storefront: Option<bool>,
    audience: Option<String>,
    /// Purchase-model filter (`subscription` | `one_time`); plans sold both ways
    /// match both values.
    purchase_model: Option<String>,
    status: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
    cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AdminMembershipPackagesQuery {
    category: Option<String>,
    audience: Option<String>,
    package_group_id: Option<String>,
    plan_id: Option<String>,
    status: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
    cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AdminMembershipMembershipsQuery {
    user_id: Option<String>,
    plan_id: Option<String>,
    status: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
    cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AdminMembershipEntitlementsQuery {
    plan_id: Option<String>,
    membership_id: Option<String>,
    status: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
    cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AdminTeamSubscriptionsQuery {
    q: Option<String>,
    status: Option<String>,
    plan_id: Option<String>,
    organization_id: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
    cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminTeamSubscriptionGrantRequest {
    organization_id: Option<String>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    package_id: Option<i64>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    seats: Option<i64>,
    extend_existing: Option<bool>,
    reason: Option<String>,
    idempotency_key: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminTeamSubscriptionExpandSeatsRequest {
    organization_id: Option<String>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    seats: Option<i64>,
    reason: Option<String>,
    idempotency_key: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminTeamSubscriptionShrinkRequest {
    organization_id: Option<String>,
    subscription_id: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    expected_version: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    target_seats: i64,
    idempotency_key: String,
    #[serde(default)]
    handling_ref: Option<String>,
    #[serde(default)]
    future_periods: Vec<TeamSubscriptionShrinkFuturePeriod>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminMembershipPlanMutationRequest {
    category: Option<String>,
    audience: Option<String>,
    code: Option<String>,
    name: Option<String>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    rank: Option<i64>,
    benefits: Option<Vec<AdminMembershipBenefitMutationRequest>>,
    qualifications: Option<Vec<AdminMembershipQualificationMutationRequest>>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    gift_quota: Option<i64>,
    status: Option<String>,
    visible_on_storefront: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminMembershipQualificationMutationRequest {
    code: Option<String>,
    name: Option<String>,
    qualification_type: Option<String>,
    description: Option<String>,
    status: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminMembershipBenefitMutationRequest {
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    id: Option<i64>,
    name: Option<String>,
    benefit_key: Option<String>,
    r#type: Option<String>,
    description: Option<String>,
    icon: Option<String>,
    claimed: Option<bool>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    usage_limit: Option<i64>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    used_count: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminMembershipPackageMutationRequest {
    category: Option<String>,
    code: Option<String>,
    package_group_id: Option<String>,
    plan_id: Option<String>,
    billing_cycle: Option<String>,
    name: Option<String>,
    price_amount: Option<String>,
    currency_code: Option<String>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    duration_days: Option<i64>,
    discount: Option<i64>,
    status: Option<String>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    #[serde(rename = "seatMonthlyCreditQuantity")]
    seat_credit_monthly_amount: Option<i64>,
    seat_credit_policy_version: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminMembershipPackageGroupMutationRequest {
    category: Option<String>,
    audience: Option<String>,
    code: Option<String>,
    name: Option<String>,
    description: Option<String>,
    billing_cycle: Option<String>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    duration_days: Option<i64>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    sort_weight: Option<i64>,
    status: Option<String>,
}

/// Body of `PATCH /backend/v3/api/memberships/programs/{audience}`.
///
/// `enabled` is required: the operator is making an explicit on/off decision,
/// and a missing switch must not be read as "leave it on". Each tier carries its
/// own `maxMembers` (`0` = no cap); omitting `tiers` changes only the switch.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminMembershipProgramRequest {
    enabled: Option<bool>,
    tiers: Option<Vec<AdminMembershipProgramTierRequest>>,
    contact: Option<AdminMembershipProgramContactRequest>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminMembershipProgramTierRequest {
    plan_id: Option<String>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    max_members: Option<i64>,
}

/// Optional enterprise WeChat contact stored on the program.
///
/// Empty strings clear the field; omitting `contact` keeps the saved contact.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminMembershipProgramContactRequest {
    wecom_qr_url: Option<String>,
    wecom_id: Option<String>,
    note: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminMembershipMembershipStatusRequest {
    status: Option<String>,
}

/// Query for the admin/ops organization seat assignment page.
///
/// `organization_id` selects the licensed organization; it is an explicit
/// request parameter on this ops surface (never an identity header), so an
/// operator inspects any organization in their tenant without switching the
/// session into that organization.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminTeamSeatsQuery {
    #[serde(alias = "organization_id")]
    organization_id: Option<String>,
    q: Option<String>,
    source: Option<String>,
    state: Option<String>,
    page: Option<i64>,
    #[serde(alias = "page_size")]
    page_size: Option<i64>,
}

/// Body of `POST /backend/v3/api/memberships/team_seats`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminTeamSeatAssignRequest {
    organization_id: Option<String>,
    user_id: Option<String>,
}

/// Body of `PATCH /backend/v3/api/memberships/team_seats/policy`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminTeamSeatPolicyRequest {
    organization_id: Option<String>,
    seat_policy: Option<String>,
    auto_assign_seat: Option<bool>,
}

/// Body of `POST /backend/v3/api/memberships/team_seats/reconcile`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminTeamSeatsReconcileRequest {
    organization_id: Option<String>,
}

/// Query for the admin department-policy page.
#[derive(Debug, Deserialize)]
struct AdminTeamSeatPoliciesQuery {
    organization_id: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
}

/// Body of `POST /backend/v3/api/memberships/team_seat_policies`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminTeamSeatPolicyCreateRequest {
    organization_id: Option<String>,
    department_id: Option<String>,
    allocation_type: Option<String>,
}

/// Body of `PATCH /backend/v3/api/memberships/team_seat_policies/{policyId}`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminTeamSeatPolicyAllocationRequest {
    organization_id: Option<String>,
    allocation_type: Option<String>,
}

/// Query of `DELETE /backend/v3/api/memberships/team_seat_policies/{policyId}`.
#[derive(Debug, Deserialize)]
struct AdminTeamSeatPolicyDeleteQuery {
    organization_id: Option<String>,
    keep_assigned: Option<bool>,
}

/// Query for the admin unmet-candidates page.
#[derive(Debug, Deserialize)]
struct AdminTeamSeatUnmetQuery {
    organization_id: Option<String>,
    policy_id: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
}

/// Query for the admin seat-blacklist page.
#[derive(Debug, Deserialize)]
struct AdminTeamSeatBlacklistQuery {
    organization_id: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
}

/// Body of `POST /backend/v3/api/memberships/team_seat_blacklist`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminTeamSeatBlacklistAddRequest {
    organization_id: Option<String>,
    user_id: Option<String>,
    reason: Option<String>,
}

/// Body of `POST /backend/v3/api/memberships/team_seats/login`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminTeamSeatLoginRequest {
    organization_id: Option<String>,
    user_id: Option<String>,
}

/// Body of `POST /backend/v3/api/memberships/team_seats/export`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminTeamSeatExportRequest {
    organization_id: Option<String>,
    q: Option<String>,
    state: Option<String>,
    source: Option<String>,
}

/// Query for the scoped backend team-seat overview.
#[derive(Debug, Deserialize)]
struct AdminTeamSeatOverviewRequest {
    organization_id: Option<String>,
}

/// Query for the seat change-log audit page.
#[derive(Debug, Deserialize)]
struct AdminTeamSeatAuditQuery {
    organization_id: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
}

/// Body of `POST /backend/v3/api/memberships/team_seats/bulk_release`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminTeamSeatBulkReleaseRequest {
    organization_id: Option<String>,
    user_ids: Vec<String>,
    /// Idempotency key; `requestId` remains accepted as a legacy alias.
    #[serde(rename = "idempotencyKey", alias = "requestId")]
    request_id: Option<String>,
}

pub fn admin_membership_router_with_postgres_pool(pool: PgPool) -> Router {
    let store = Arc::new(PostgresCommerceMembershipStore::new(pool));
    admin_membership_router_with_store(
        store,
        Arc::new(SnowflakeMembershipEntityIdGenerator::default()),
    )
}

pub fn admin_membership_router_with_store(
    store: Arc<dyn AdminMembershipStore + Send + Sync>,
    entity_id_generator: Arc<dyn AppMembershipEntityIdGenerator + Send + Sync>,
) -> Router {
    Router::new()
        .route(
            "/backend/v3/api/memberships/plans",
            get(list_plans).post(create_plan),
        )
        .route(
            "/backend/v3/api/memberships/plans/{planId}",
            put(update_plan_by_id).delete(delete_plan),
        )
        .route(
            "/backend/v3/api/memberships/packages",
            get(list_packages).post(create_package),
        )
        .route(
            "/backend/v3/api/memberships/package_groups",
            get(list_package_groups).post(create_package_group),
        )
        .route(
            "/backend/v3/api/memberships/package_groups/{packageGroupId}",
            put(update_package_group).delete(delete_package_group),
        )
        .route(
            "/backend/v3/api/memberships/packages/{packageId}",
            put(update_package).delete(delete_package),
        )
        .route(
            "/backend/v3/api/memberships/programs/{audience}",
            get(retrieve_membership_program).patch(update_membership_program),
        )
        .route("/backend/v3/api/memberships/members", get(list_memberships))
        .route(
            "/backend/v3/api/memberships/members/{membershipId}",
            get(retrieve_membership),
        )
        .route(
            "/backend/v3/api/memberships/members/{membershipId}/status",
            patch(update_membership_status),
        )
        .route(
            "/backend/v3/api/memberships/entitlements",
            get(list_entitlements),
        )
        .route(
            "/backend/v3/api/memberships/team_subscriptions",
            get(list_team_subscriptions),
        )
        .route(
            "/backend/v3/api/memberships/team_subscriptions/grant",
            post(grant_team_subscription),
        )
        .route(
            "/backend/v3/api/memberships/team_subscriptions/expand_seats",
            post(expand_team_subscription_seats),
        )
        .route(
            "/backend/v3/api/memberships/team_subscriptions/shrink",
            post(shrink_team_subscription),
        )
        .route(
            "/backend/v3/api/memberships/team_seats",
            get(list_team_seats).post(assign_team_seat),
        )
        .route(
            "/backend/v3/api/memberships/team_seats/overview",
            get(load_team_seat_overview),
        )
        .route(
            "/backend/v3/api/memberships/team_seats/audit",
            get(list_team_seat_audit),
        )
        .route(
            "/backend/v3/api/memberships/team_seats/bulk_release",
            post(bulk_release_team_seats),
        )
        .route(
            "/backend/v3/api/memberships/team_seats/{userId}",
            get(retrieve_team_seat).delete(release_team_seat),
        )
        .route(
            "/backend/v3/api/memberships/team_seats/policy",
            patch(update_team_seat_policy),
        )
        .route(
            "/backend/v3/api/memberships/team_seats/reconcile",
            post(reconcile_team_seats),
        )
        .route(
            "/backend/v3/api/memberships/team_seats/export",
            post(export_team_seats),
        )
        .route(
            "/backend/v3/api/memberships/team_seats/allocate",
            post(allocate_team_seats),
        )
        .route(
            "/backend/v3/api/memberships/team_seats/login",
            post(trigger_team_seat_login),
        )
        .route(
            "/backend/v3/api/memberships/team_seat_policies",
            get(list_team_seat_policies).post(create_team_seat_policy),
        )
        .route(
            "/backend/v3/api/memberships/team_seat_policies/unmet",
            get(list_team_seat_unmet_candidates),
        )
        .route(
            "/backend/v3/api/memberships/team_seat_policies/{policyId}",
            patch(update_team_seat_policy_allocation).delete(delete_team_seat_policy),
        )
        .route(
            "/backend/v3/api/memberships/team_seat_policies/{policyId}/delete",
            post(delete_team_seat_policy_with_result),
        )
        .route(
            "/backend/v3/api/memberships/team_seat_blacklist",
            get(list_team_seat_blacklist).post(add_team_seat_blacklist),
        )
        .route(
            "/backend/v3/api/memberships/team_seat_blacklist/{userId}",
            delete(remove_team_seat_blacklist),
        )
        .route(
            "/backend/v3/api/memberships/meta/catalog",
            get(retrieve_catalog_meta),
        )
        .with_state(AdminMembershipState {
            store,
            entity_id_generator,
        })
}

/// Serves the catalog enum reference (categories, statuses, billing cycles,
/// benefit types) as the single source of truth for admin surface options.
async fn retrieve_catalog_meta(
    ctx: WebRequestContext,
    State(_state): State<AdminMembershipState>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            Ok(ItemEnvelope {
                item: admin_membership_catalog_meta(),
            })
        }
        .await,
    )
}

async fn list_plans(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Query(params): Query<AdminMembershipStatusQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let items = state
                .store
                .list_admin_membership_plans(ListAdminMembershipPlansQuery {
                    subject,
                    category: normalize_optional_category_filter(params.category)?,
                    audience: normalize_optional_audience_filter(params.audience)?,
                    purchase_model: normalize_optional_purchase_model_filter(
                        params.purchase_model,
                    )?,
                    visible_on_storefront: params.visible_on_storefront,
                    status: normalize_optional_status_filter(params.status)?,
                    page: params.page,
                    page_size: params.page_size,
                    cursor: normalize_optional_text(params.cursor),
                })
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership plan read model is unavailable", e)
                })?;
            Ok(items)
        }
        .await,
    )
}

async fn create_plan(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    headers: HeaderMap,
    body: Bytes,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let request =
                parse_body::<AdminMembershipPlanMutationRequest>(&body, "membership plan")?;
            let input = normalize_plan_mutation(request)?;
            let request_id = request_id(&headers)?;
            let plan_id = state
                .entity_id_generator
                .generate_entity_id()
                .map_err(|e| ApiProblem::from_service("membership plan id generation failed", e))?;
            let item = state
                .store
                .create_admin_membership_plan(CreateAdminMembershipPlanCommand {
                    subject,
                    plan_id,
                    input,
                    request_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership plan command store is unavailable", e)
                })?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

async fn update_plan_by_id(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    headers: HeaderMap,
    Path(plan_id): Path<String>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let plan_id = normalize_path_id(&plan_id, "membership plan id")?;
            let request =
                parse_body::<AdminMembershipPlanMutationRequest>(&body, "membership plan")?;
            let input = normalize_plan_mutation(request)?;
            let request_id = request_id(&headers)?;
            let command = UpdateAdminMembershipPlanCommand {
                subject,
                plan_id,
                input,
                request_id,
                requested_at: current_timestamp_string(),
            };
            let item = state
                .store
                .update_admin_membership_plan(command)
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership plan command store is unavailable", e)
                })?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

async fn delete_plan(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    headers: HeaderMap,
    Path(plan_id): Path<String>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let plan_id = normalize_path_id(&plan_id, "membership plan id")?;
            let request_id = request_id(&headers)?;
            let command = DeleteAdminMembershipPlanCommand {
                subject,
                plan_id: plan_id.clone(),
                request_id,
                requested_at: current_timestamp_string(),
            };
            match state
                .store
                .delete_admin_membership_plan(command)
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership plan command store is unavailable", e)
                })? {
                true => Ok(()),
                false => Err(ApiProblem::not_found("membership plan was not found")),
            }
        }
        .await,
    )
}

async fn list_packages(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Query(params): Query<AdminMembershipPackagesQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let items = state
                .store
                .list_admin_membership_packages(ListAdminMembershipPackagesQuery {
                    subject,
                    category: normalize_optional_category_filter(params.category)?,
                    audience: normalize_optional_audience_filter(params.audience)?,
                    package_group_id: normalize_optional_text(params.package_group_id),
                    plan_id: normalize_optional_text(params.plan_id),
                    status: normalize_optional_status_filter(params.status)?,
                    page: params.page,
                    page_size: params.page_size,
                    cursor: normalize_optional_text(params.cursor),
                })
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership package read model is unavailable", e)
                })?;
            Ok(items)
        }
        .await,
    )
}

async fn create_package(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    headers: HeaderMap,
    body: Bytes,
) -> axum::response::Response {
    finish_api_created(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let request =
                parse_body::<AdminMembershipPackageMutationRequest>(&body, "membership package")?;
            let input = normalize_package_mutation(request)?;
            let request_id = request_id(&headers)?;
            let package_id = state
                .entity_id_generator
                .generate_entity_id()
                .map_err(|e| {
                    ApiProblem::from_service("membership package id generation failed", e)
                })?;
            let item = state
                .store
                .create_admin_membership_package(CreateAdminMembershipPackageCommand {
                    subject,
                    package_id,
                    input,
                    request_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership package command store is unavailable", e)
                })?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

async fn update_package(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    headers: HeaderMap,
    Path(package_id): Path<String>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let package_id = normalize_path_id(&package_id, "membership package id")?;
            let request =
                parse_body::<AdminMembershipPackageMutationRequest>(&body, "membership package")?;
            let input = normalize_package_mutation(request)?;
            let request_id = request_id(&headers)?;
            let item = state
                .store
                .update_admin_membership_package(UpdateAdminMembershipPackageCommand {
                    subject,
                    package_id,
                    input,
                    request_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership package command store is unavailable", e)
                })?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

async fn delete_package(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    headers: HeaderMap,
    Path(package_id): Path<String>,
) -> axum::response::Response {
    finish_api_no_content(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let package_id = normalize_path_id(&package_id, "membership package id")?;
            let request_id = request_id(&headers)?;
            let command = DeleteAdminMembershipPackageCommand {
                subject,
                package_id: package_id.clone(),
                request_id,
                requested_at: current_timestamp_string(),
            };
            match state
                .store
                .delete_admin_membership_package(command)
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership package command store is unavailable", e)
                })? {
                true => Ok(()),
                false => Err(ApiProblem::not_found("membership package was not found")),
            }
        }
        .await,
    )
}

async fn list_package_groups(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Query(params): Query<AdminMembershipStatusQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let items = state
                .store
                .list_admin_membership_package_groups(ListAdminMembershipPackageGroupsQuery {
                    subject,
                    category: normalize_optional_category_filter(params.category)?,
                    audience: normalize_optional_audience_filter(params.audience)?,
                    status: normalize_optional_status_filter(params.status)?,
                    page: params.page,
                    page_size: params.page_size,
                    cursor: normalize_optional_text(params.cursor),
                })
                .await
                .map_err(|e| {
                    ApiProblem::from_service(
                        "membership package group read model is unavailable",
                        e,
                    )
                })?;
            Ok(items)
        }
        .await,
    )
}

async fn create_package_group(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    headers: HeaderMap,
    body: Bytes,
) -> axum::response::Response {
    finish_api_created(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let request = parse_body::<AdminMembershipPackageGroupMutationRequest>(
                &body,
                "membership package group",
            )?;
            let input = normalize_package_group_mutation(request)?;
            let request_id = request_id(&headers)?;
            let package_group_id = state
                .entity_id_generator
                .generate_entity_id()
                .map_err(|e| {
                    ApiProblem::from_service("membership package group id generation failed", e)
                })?;
            let item = state
                .store
                .create_admin_membership_package_group(CreateAdminMembershipPackageGroupCommand {
                    subject,
                    package_group_id,
                    input,
                    request_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(|e| {
                    ApiProblem::from_service(
                        "membership package group command store is unavailable",
                        e,
                    )
                })?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

async fn update_package_group(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    headers: HeaderMap,
    Path(package_group_id): Path<String>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let package_group_id =
                normalize_path_id(&package_group_id, "membership package group id")?;
            let request = parse_body::<AdminMembershipPackageGroupMutationRequest>(
                &body,
                "membership package group",
            )?;
            let input = normalize_package_group_mutation(request)?;
            let request_id = request_id(&headers)?;
            let item = state
                .store
                .update_admin_membership_package_group(UpdateAdminMembershipPackageGroupCommand {
                    subject,
                    package_group_id,
                    input,
                    request_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(|e| {
                    ApiProblem::from_service(
                        "membership package group command store is unavailable",
                        e,
                    )
                })?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

async fn delete_package_group(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    headers: HeaderMap,
    Path(package_group_id): Path<String>,
) -> axum::response::Response {
    finish_api_no_content(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let package_group_id =
                normalize_path_id(&package_group_id, "membership package group id")?;
            let request_id = request_id(&headers)?;
            let command = DeleteAdminMembershipPackageGroupCommand {
                subject,
                package_group_id: package_group_id.clone(),
                request_id,
                requested_at: current_timestamp_string(),
            };
            match state
                .store
                .delete_admin_membership_package_group(command)
                .await
                .map_err(|e| {
                    ApiProblem::from_service(
                        "membership package group command store is unavailable",
                        e,
                    )
                })? {
                true => Ok(()),
                false => Err(ApiProblem::not_found(
                    "membership package group was not found",
                )),
            }
        }
        .await,
    )
}

async fn retrieve_membership_program(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Path(audience): Path<String>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let audience = normalize_program_audience(&audience)?;
            let subject = admin_membership_subject_from_context(&ctx)?;
            let item = state
                .store
                .load_admin_membership_program(subject, audience)
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership program read model is unavailable", e)
                })?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

async fn update_membership_program(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Path(audience): Path<String>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let audience = normalize_program_audience(&audience)?;
            let subject = admin_membership_subject_from_context(&ctx)?;
            let request = parse_body::<AdminMembershipProgramRequest>(&body, "membership program")?;
            let (enabled, tiers, contact) = normalize_membership_program_mutation(request)?;
            let item = state
                .store
                .update_admin_membership_program(UpdateAdminMembershipProgramCommand {
                    subject,
                    audience,
                    enabled,
                    tiers,
                    contact,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership program command store is unavailable", e)
                })?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

/// Normalize the membership program switch and per-tier headcount caps.
///
/// `maxMembers = 0` is the explicit "no cap" value. A negative cap is rejected
/// rather than clamped so an operator typo cannot silently change the policy,
/// and duplicate plan ids are rejected so one save cannot apply two caps.
fn normalize_membership_program_mutation(
    request: AdminMembershipProgramRequest,
) -> Result<
    (
        bool,
        Vec<AdminMembershipProgramTierMutation>,
        Option<AdminMembershipProgramContactMutation>,
    ),
    ApiProblem,
> {
    let enabled = request
        .enabled
        .ok_or_else(|| ApiProblem::bad_request("membership angel program enabled is required"))?;
    let mut tiers = Vec::new();
    for tier in request.tiers.unwrap_or_default() {
        let plan_id = tier.plan_id.unwrap_or_default().trim().to_owned();
        if plan_id.is_empty() {
            return Err(ApiProblem::bad_request(
                "membership angel program tier planId is required",
            ));
        }
        if tiers
            .iter()
            .any(|existing: &AdminMembershipProgramTierMutation| existing.plan_id == plan_id)
        {
            return Err(ApiProblem::bad_request(format!(
                "membership angel program tier {plan_id} is duplicated"
            )));
        }
        let max_members = tier.max_members.unwrap_or(0);
        if max_members < 0 {
            return Err(ApiProblem::bad_request(
                "membership angel program maxMembers must be a non-negative integer",
            ));
        }
        tiers.push(AdminMembershipProgramTierMutation {
            plan_id,
            max_members,
        });
    }
    let contact = request
        .contact
        .map(|contact| AdminMembershipProgramContactMutation {
            wecom_qr_url: normalize_optional_contact_text(contact.wecom_qr_url),
            wecom_id: normalize_optional_contact_text(contact.wecom_id),
            note: normalize_optional_contact_text(contact.note),
        });
    Ok((enabled, tiers, contact))
}

fn normalize_optional_contact_text(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

/// Resolve a qualification program audience (`angel` | `board`).
fn normalize_program_audience(raw: &str) -> Result<String, ApiProblem> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "angel" => Ok("angel".to_owned()),
        "board" => Ok("board".to_owned()),
        _ => Err(ApiProblem::bad_request(
            "membership program audience must be angel or board",
        )),
    }
}

async fn list_memberships(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Query(params): Query<AdminMembershipMembershipsQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let items = state
                .store
                .list_admin_membership_members(ListAdminMembershipMembersQuery {
                    subject,
                    user_id: normalize_optional_text(params.user_id),
                    plan_id: normalize_optional_text(params.plan_id),
                    status: normalize_optional_membership_status_filter(params.status)?,
                    page: params.page,
                    page_size: params.page_size,
                    cursor: normalize_optional_text(params.cursor),
                })
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership membership read model is unavailable", e)
                })?;
            Ok(items)
        }
        .await,
    )
}

async fn retrieve_membership(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Path(membership_id): Path<String>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let membership_id = normalize_path_id(&membership_id, "membership membership id")?;
            let item = state
                .store
                .retrieve_admin_membership_member(RetrieveAdminMembershipMemberQuery {
                    subject,
                    membership_id,
                })
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership membership read model is unavailable", e)
                })?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

async fn update_membership_status(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    headers: HeaderMap,
    Path(membership_id): Path<String>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let membership_id = normalize_path_id(&membership_id, "membership membership id")?;
            let request = parse_body::<AdminMembershipMembershipStatusRequest>(
                &body,
                "membership membership",
            )?;
            let status = normalize_membership_status(request.status.as_deref())?;
            let request_id = request_id(&headers)?;
            let item = state
                .store
                .update_admin_membership_member_status(UpdateAdminMembershipMemberStatusCommand {
                    subject,
                    membership_id,
                    status,
                    request_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(|e| {
                    ApiProblem::from_service(
                        "membership membership command store is unavailable",
                        e,
                    )
                })?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

async fn list_entitlements(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Query(params): Query<AdminMembershipEntitlementsQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let items = state
                .store
                .list_admin_membership_entitlements(ListAdminMembershipEntitlementsQuery {
                    subject,
                    plan_id: normalize_optional_text(params.plan_id),
                    membership_id: normalize_optional_text(params.membership_id),
                    status: normalize_optional_entitlement_status_filter(params.status)?,
                    page: params.page,
                    page_size: params.page_size,
                    cursor: normalize_optional_text(params.cursor),
                })
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership entitlement read model is unavailable", e)
                })?;
            Ok(items)
        }
        .await,
    )
}

/// Admin/ops organization (team) subscription list.
///
/// Membership-owned facts only: the tenant scope comes from the backend
/// principal and the optional organization filter narrows by IAM organization
/// id. No IAM port is called — profiles, organization roles, and member rows
/// stay IAM-owned and are composed by the caller.
async fn list_team_subscriptions(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Query(params): Query<AdminTeamSubscriptionsQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let organization_id =
                resolve_admin_organization_filter(&subject, params.organization_id.as_deref())?;
            let items = state
                .store
                .list_admin_team_subscriptions(ListAdminTeamSubscriptionsQuery {
                    subject,
                    q: normalize_optional_bounded_text(
                        params.q.as_deref(),
                        "team subscription q",
                        MAX_CODE_LEN,
                    )?,
                    status: normalize_optional_team_subscription_status_filter(params.status)?,
                    plan_id: normalize_optional_text(params.plan_id),
                    organization_id,
                    page: normalize_list_page(params.page)?,
                    page_size: normalize_list_page_size(params.page_size)?,
                    cursor: normalize_optional_text(params.cursor),
                })
                .await
                .map_err(|e| {
                    ApiProblem::from_service("team subscription read model is unavailable", e)
                })?;
            Ok(items)
        }
        .await,
    )
}

/// `POST /backend/v3/api/memberships/team_subscriptions/grant`.
///
/// Opens (or extends) an organization seat subscription without an order or
/// payment: the operator picks a sellable team token package and a seat count.
/// The package's own billing term is used, exactly like a paid team purchase.
/// The command is idempotent by `requestId`.
async fn grant_team_subscription(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_created(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let request =
                parse_body::<AdminTeamSubscriptionGrantRequest>(&body, "team subscription grant")?;
            let organization_id =
                resolve_admin_organization_target(&subject, request.organization_id.as_deref())?;
            let package_id = request
                .package_id
                .filter(|value| *value > 0)
                .ok_or_else(|| {
                    ApiProblem::bad_request("packageId must be a positive int64 value")
                })?;
            let seats = request
                .seats
                .filter(|value| *value > 0)
                .ok_or_else(|| ApiProblem::bad_request("seats must be a positive int64 value"))?;
            let idempotency_key = normalize_required_text(
                request.idempotency_key.as_deref(),
                "idempotencyKey",
                MAX_CODE_LEN,
            )?;
            let reason = normalize_optional_bounded_text(request.reason.as_deref(), "reason", 200)?;
            let item = state
                .store
                .grant_admin_team_subscription(AdminGrantTeamSubscriptionCommand {
                    subject,
                    organization_id,
                    package_id,
                    seats,
                    extend_existing: request.extend_existing.unwrap_or(true),
                    reason,
                    request_id: idempotency_key,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

/// `POST /backend/v3/api/memberships/team_subscriptions/expand_seats`.
///
/// Expands an organization's running team subscription by additional seats
/// without an order or payment. The added seats contribute the same prorated
/// current-cycle team-Credit obligation as the paid `add_seats` action.
async fn expand_team_subscription_seats(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_created(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let request = parse_body::<AdminTeamSubscriptionExpandSeatsRequest>(
                &body,
                "team subscription seat expansion",
            )?;
            let organization_id =
                resolve_admin_organization_target(&subject, request.organization_id.as_deref())?;
            let seats = request
                .seats
                .filter(|value| *value > 0)
                .ok_or_else(|| {
                    ApiProblem::bad_request(
                        "seats must be a positive int64 value (additional seats)",
                    )
                })?;
            let idempotency_key = normalize_required_text(
                request.idempotency_key.as_deref(),
                "idempotencyKey",
                MAX_CODE_LEN,
            )?;
            let reason = normalize_optional_bounded_text(request.reason.as_deref(), "reason", 200)?;
            let item = state
                .store
                .expand_admin_team_subscription_seats(AdminExpandTeamSubscriptionSeatsCommand {
                        subject,
                        organization_id,
                        seats,
                        reason,
                        request_id: idempotency_key,
                        requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

async fn shrink_team_subscription(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let request = parse_body::<AdminTeamSubscriptionShrinkRequest>(
                &body,
                "team subscription shrink",
            )?;
            let organization_id =
                resolve_admin_organization_target(&subject, request.organization_id.as_deref())?;
            let scope = AppMembershipTeamScope {
                tenant_id: subject.tenant_id.to_string(),
                organization_id,
                user_id: subject.operator_id.to_string(),
            };
            let item = state
                .store
                .shrink_team_subscription(TeamSubscriptionShrinkCommand {
                    scope,
                    subscription_id: request.subscription_id,
                    expected_version: request.expected_version,
                    target_seats: request.target_seats,
                    idempotency_key: request.idempotency_key,
                    accepted_at: current_timestamp_string(),
                    handling_ref: request.handling_ref,
                    future_periods: request.future_periods,
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

fn admin_membership_subject_from_context(
    ctx: &WebRequestContext,
) -> Result<AdminMembershipSubject, ApiProblem> {
    let subject = numeric_runtime_subject_from_context(ctx).map_err(ApiProblem::unauthorized)?;
    let organization_subject_id = ctx
        .principal()
        .and_then(|principal| principal.organization_id())
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != "0")
        .unwrap_or_default()
        .to_owned();
    Ok(AdminMembershipSubject {
        tenant_id: subject.tenant_id,
        organization_id: subject.organization_id,
        organization_subject_id,
        operator_id: subject.user_id,
        operator_type: DEFAULT_OPERATOR_TYPE,
    })
}

/// `GET /backend/v3/api/memberships/team_seats`.
async fn list_team_seats(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Query(params): Query<AdminTeamSeatsQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let organization_id =
                resolve_admin_organization_target(&subject, params.organization_id.as_deref())?;
            let items = state
                .store
                .list_admin_team_seats(ListAdminTeamSeatsQuery {
                    subject,
                    organization_id,
                    q: normalize_optional_bounded_text(
                        params.q.as_deref(),
                        "seat q",
                        MAX_CODE_LEN,
                    )?,
                    source: params.source,
                    state: params.state,
                    page: normalize_list_page(params.page)?,
                    page_size: normalize_list_page_size(params.page_size)?,
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(items)
        }
        .await,
    )
}

/// `GET /backend/v3/api/memberships/team_seats/overview`.
async fn load_team_seat_overview(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Query(params): Query<AdminTeamSeatOverviewRequest>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let organization_id =
                resolve_admin_organization_target(&subject, params.organization_id.as_deref())?;
            let item = state
                .store
                .load_admin_team_seat_overview(AdminTeamSeatOverviewQuery {
                    subject,
                    organization_id,
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

/// `POST /backend/v3/api/memberships/team_seats`.
async fn assign_team_seat(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_created(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let request = parse_body::<AdminTeamSeatAssignRequest>(&body, "membership team seat")?;
            let organization_id =
                resolve_admin_organization_target(&subject, request.organization_id.as_deref())?;
            let user_id = normalize_path_id(
                request.user_id.as_deref().unwrap_or_default(),
                "membership team seat user id",
            )?;
            let item = state
                .store
                .assign_admin_team_seat(AdminAssignTeamSeatCommand {
                    subject,
                    organization_id,
                    target_user_id: user_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

/// `DELETE /backend/v3/api/memberships/team_seats/{userId}`.
async fn release_team_seat(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Path(user_id): Path<String>,
    Query(params): Query<AdminTeamSeatsQuery>,
) -> axum::response::Response {
    finish_api_no_content(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let organization_id =
                resolve_admin_organization_target(&subject, params.organization_id.as_deref())?;
            let user_id = normalize_path_id(&user_id, "membership team seat user id")?;
            state
                .store
                .release_admin_team_seat(AdminReleaseTeamSeatCommand {
                    subject,
                    organization_id,
                    target_user_id: user_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(())
        }
        .await,
    )
}

/// `GET /backend/v3/api/memberships/team_seats/{userId}`.
async fn retrieve_team_seat(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Path(user_id): Path<String>,
    Query(params): Query<AdminTeamSeatOverviewRequest>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let organization_id =
                resolve_admin_organization_target(&subject, params.organization_id.as_deref())?;
            let user_id = normalize_path_id(&user_id, "membership team seat user id")?;
            let detail = state
                .store
                .load_admin_team_seat_detail(AdminTeamSeatDetailQuery {
                    subject,
                    organization_id,
                    target_user_id: user_id,
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(ItemEnvelope { item: detail })
        }
        .await,
    )
}

/// `POST /backend/v3/api/memberships/team_seats/bulk_release`.
async fn bulk_release_team_seats(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let request = parse_body::<AdminTeamSeatBulkReleaseRequest>(
                &body,
                "membership team seat bulk release",
            )?;
            let organization_id =
                resolve_admin_organization_target(&subject, request.organization_id.as_deref())?;
            let result = state
                .store
                .bulk_release_admin_team_seats(AdminBulkReleaseTeamSeatsCommand {
                    subject,
                    organization_id,
                    user_ids: request.user_ids,
                    request_id: request.request_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(ItemEnvelope { item: result })
        }
        .await,
    )
}

/// `GET /backend/v3/api/memberships/team_seats/audit`.
async fn list_team_seat_audit(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Query(params): Query<AdminTeamSeatAuditQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let organization_id =
                resolve_admin_organization_target(&subject, params.organization_id.as_deref())?;
            state
                .store
                .list_admin_team_seat_audit(ListAdminTeamSeatAuditQuery {
                    subject,
                    organization_id,
                    page: normalize_list_page(params.page)?,
                    page_size: normalize_list_page_size(params.page_size)?,
                })
                .await
                .map_err(map_admin_team_seat_error)
        }
        .await,
    )
}

/// `PATCH /backend/v3/api/memberships/team_seats/policy`.
async fn update_team_seat_policy(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let request =
                parse_body::<AdminTeamSeatPolicyRequest>(&body, "membership team seat policy")?;
            let organization_id =
                resolve_admin_organization_target(&subject, request.organization_id.as_deref())?;
            let seat_policy = normalize_seat_policy(request.seat_policy.as_deref())?;
            let item = state
                .store
                .update_admin_team_seat_policy(AdminUpdateTeamSeatPolicyCommand {
                    subject,
                    organization_id,
                    seat_policy,
                    auto_assign_seat: request.auto_assign_seat.unwrap_or(true),
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

/// `POST /backend/v3/api/memberships/team_seats/reconcile`.
async fn reconcile_team_seats(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let request = parse_body::<AdminTeamSeatsReconcileRequest>(
                &body,
                "membership team seat reconcile",
            )?;
            let organization_id =
                resolve_admin_organization_target(&subject, request.organization_id.as_deref())?;
            let outcome = state
                .store
                .reconcile_admin_team_seats(AdminReconcileTeamSeatsCommand {
                    subject,
                    organization_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(AdminTeamSeatReconciliation::from(&outcome))
        }
        .await,
    )
}

/// `POST /backend/v3/api/memberships/team_seats/export`.
///
/// The independent export capability is checked by the membership store; this
/// route only supplies the server-resolved admin subject and optional filters.
async fn export_team_seats(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let request =
                parse_body::<AdminTeamSeatExportRequest>(&body, "membership team seat export")?;
            let organization_id =
                resolve_admin_organization_target(&subject, request.organization_id.as_deref())?;
            let result = state
                .store
                .export_admin_team_seats(AdminExportTeamSeatsQuery {
                    subject,
                    organization_id,
                    q: request.q,
                    state: request.state,
                    source: request.source,
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(ItemEnvelope { item: result })
        }
        .await,
    )
}

/// `POST /backend/v3/api/memberships/team_seats/allocate`.
async fn allocate_team_seats(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let request = parse_body::<AdminTeamSeatsReconcileRequest>(
                &body,
                "membership team seat allocate",
            )?;
            let organization_id =
                resolve_admin_organization_target(&subject, request.organization_id.as_deref())?;
            let granted = state
                .store
                .allocate_admin_team_seats(AdminAllocateTeamSeatsCommand {
                    subject,
                    organization_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(granted)
        }
        .await,
    )
}

/// `GET /backend/v3/api/memberships/team_seat_policies`.
async fn list_team_seat_policies(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Query(params): Query<AdminTeamSeatPoliciesQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let organization_id =
                resolve_admin_organization_target(&subject, params.organization_id.as_deref())?;
            state
                .store
                .list_admin_team_seat_policies(ListAdminTeamSeatPoliciesQuery {
                    subject,
                    organization_id,
                    page: normalize_list_page(params.page)?,
                    page_size: normalize_list_page_size(params.page_size)?,
                })
                .await
                .map_err(map_admin_team_seat_error)
        }
        .await,
    )
}

/// `POST /backend/v3/api/memberships/team_seat_policies`.
async fn create_team_seat_policy(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_created(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let request = parse_body::<AdminTeamSeatPolicyCreateRequest>(
                &body,
                "membership team seat policy",
            )?;
            let organization_id =
                resolve_admin_organization_target(&subject, request.organization_id.as_deref())?;
            let department_id = normalize_required_text(
                request.department_id.as_deref(),
                "membership team seat policy department id",
                MAX_CODE_LEN,
            )?;
            let allocation_type = normalize_required_text(
                request.allocation_type.as_deref(),
                "membership team seat policy allocation type",
                16,
            )?;
            let item = state
                .store
                .create_admin_team_seat_policy(AdminCreateTeamSeatPolicyCommand {
                    subject,
                    organization_id,
                    department_id,
                    allocation_type,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

/// `PATCH /backend/v3/api/memberships/team_seat_policies/{policyId}`.
async fn update_team_seat_policy_allocation(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Path(policy_id): Path<String>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let request = parse_body::<AdminTeamSeatPolicyAllocationRequest>(
                &body,
                "membership team seat policy allocation",
            )?;
            let organization_id =
                resolve_admin_organization_target(&subject, request.organization_id.as_deref())?;
            let policy_id = normalize_path_id(&policy_id, "membership team seat policy id")?;
            let allocation_type = normalize_required_text(
                request.allocation_type.as_deref(),
                "membership team seat policy allocation type",
                16,
            )?;
            let item = state
                .store
                .update_admin_team_seat_policy_allocation(
                    AdminUpdateTeamSeatPolicyAllocationCommand {
                        subject,
                        organization_id,
                        policy_id,
                        allocation_type,
                        requested_at: current_timestamp_string(),
                    },
                )
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

/// `DELETE /backend/v3/api/memberships/team_seat_policies/{policyId}`.
async fn delete_team_seat_policy(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Path(policy_id): Path<String>,
    Query(params): Query<AdminTeamSeatPolicyDeleteQuery>,
) -> axum::response::Response {
    finish_api_no_content(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let organization_id =
                resolve_admin_organization_target(&subject, params.organization_id.as_deref())?;
            let Some(keep_assigned) = params.keep_assigned else {
                return Err(ApiProblem::bad_request(
                    "keepAssigned is required: choose whether to release or keep the members assigned by the policy",
                ));
            };
            let policy_id = normalize_path_id(&policy_id, "membership team seat policy id")?;
            let _deleted = state
                .store
                .delete_admin_team_seat_policy(AdminDeleteTeamSeatPolicyCommand {
                    subject,
                    organization_id,
                    policy_id,
                    keep_assigned,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(())
        }
        .await,
    )
}

async fn delete_team_seat_policy_with_result(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Path(policy_id): Path<String>,
    Query(params): Query<AdminTeamSeatPolicyDeleteQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let organization_id =
                resolve_admin_organization_target(&subject, params.organization_id.as_deref())?;
            let Some(keep_assigned) = params.keep_assigned else {
                return Err(ApiProblem::bad_request(
                    "keepAssigned is required: choose whether to release or keep the members assigned by the policy",
                ));
            };
            let policy_id = normalize_path_id(&policy_id, "membership team seat policy id")?;
            let deleted = state
                .store
                .delete_admin_team_seat_policy(AdminDeleteTeamSeatPolicyCommand {
                    subject,
                    organization_id,
                    policy_id,
                    keep_assigned,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(ItemEnvelope { item: deleted })
        }
        .await,
    )
}

/// `GET /backend/v3/api/memberships/team_seat_policies/unmet`.
async fn list_team_seat_unmet_candidates(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Query(params): Query<AdminTeamSeatUnmetQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let organization_id =
                resolve_admin_organization_target(&subject, params.organization_id.as_deref())?;
            state
                .store
                .list_admin_team_seat_unmet_candidates(ListAdminTeamSeatUnmetQuery {
                    subject,
                    organization_id,
                    policy_id: normalize_optional_bounded_text(
                        params.policy_id.as_deref(),
                        "membership team seat policy id",
                        MAX_CODE_LEN,
                    )?,
                    page: normalize_list_page(params.page)?,
                    page_size: normalize_list_page_size(params.page_size)?,
                })
                .await
                .map_err(map_admin_team_seat_error)
        }
        .await,
    )
}

/// `GET /backend/v3/api/memberships/team_seat_blacklist`.
async fn list_team_seat_blacklist(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Query(params): Query<AdminTeamSeatBlacklistQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let organization_id =
                resolve_admin_organization_target(&subject, params.organization_id.as_deref())?;
            state
                .store
                .list_admin_team_seat_blacklist(ListAdminTeamSeatBlacklistQuery {
                    subject,
                    organization_id,
                    page: normalize_list_page(params.page)?,
                    page_size: normalize_list_page_size(params.page_size)?,
                })
                .await
                .map_err(map_admin_team_seat_error)
        }
        .await,
    )
}

/// `POST /backend/v3/api/memberships/team_seat_blacklist`.
async fn add_team_seat_blacklist(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_created(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let request = parse_body::<AdminTeamSeatBlacklistAddRequest>(
                &body,
                "membership team seat blacklist",
            )?;
            let organization_id =
                resolve_admin_organization_target(&subject, request.organization_id.as_deref())?;
            let target_user_id = normalize_path_id(
                request.user_id.as_deref().unwrap_or_default(),
                "membership team seat blacklist user id",
            )?;
            let reason = normalize_optional_bounded_text(
                request.reason.as_deref(),
                "membership team seat blacklist reason",
                512,
            )?;
            let item = state
                .store
                .add_admin_team_seat_blacklist(AdminAddTeamSeatBlacklistCommand {
                    subject,
                    organization_id,
                    target_user_id,
                    reason,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

/// `DELETE /backend/v3/api/memberships/team_seat_blacklist/{userId}`.
async fn remove_team_seat_blacklist(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    Path(user_id): Path<String>,
    Query(params): Query<AdminTeamSeatBlacklistQuery>,
) -> axum::response::Response {
    finish_api_no_content(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let organization_id =
                resolve_admin_organization_target(&subject, params.organization_id.as_deref())?;
            let target_user_id =
                normalize_path_id(&user_id, "membership team seat blacklist user id")?;
            let _removed = state
                .store
                .remove_admin_team_seat_blacklist(AdminRemoveTeamSeatBlacklistCommand {
                    subject,
                    organization_id,
                    target_user_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(())
        }
        .await,
    )
}

/// `POST /backend/v3/api/memberships/team_seats/login`.
async fn trigger_team_seat_login(
    ctx: WebRequestContext,
    State(state): State<AdminMembershipState>,
    body: Bytes,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = admin_membership_subject_from_context(&ctx)?;
            let request = parse_body::<AdminTeamSeatLoginRequest>(
                &body,
                "membership team seat login trigger",
            )?;
            let organization_id =
                resolve_admin_organization_target(&subject, request.organization_id.as_deref())?;
            let target_user_id = normalize_path_id(
                request.user_id.as_deref().unwrap_or_default(),
                "membership team seat login trigger user id",
            )?;
            let item = state
                .store
                .trigger_admin_team_seat_login(AdminTriggerTeamSeatLoginCommand {
                    subject,
                    organization_id,
                    target_user_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_admin_team_seat_error)?;
            Ok(ItemEnvelope { item })
        }
        .await,
    )
}

/// The license target is always an explicit request value on the ops surface.
fn require_admin_organization_id(value: Option<&str>) -> Result<String, ApiProblem> {
    let organization_id = value.unwrap_or_default().trim();
    if organization_id.is_empty() {
        return Err(ApiProblem::bad_request(
            "organizationId is required for organization team seat operations",
        ));
    }
    Ok(organization_id.to_owned())
}

/// Resolves the target organization for an organization team-seat operation.
///
/// An `ORGANIZATION` login is pinned to its own organization: omitting the
/// target uses the caller's organization and naming another organization is a
/// scope mismatch, never a cross-organization write. A tenant-level (`0`)
/// login must still name an explicit target because these are the tenant/ops
/// organization seat operations (`API_SPEC` §10.4).
fn resolve_admin_organization_target(
    subject: &AdminMembershipSubject,
    requested: Option<&str>,
) -> Result<String, ApiProblem> {
    if subject.organization_id > 0 {
        let own = admin_organization_subject_id(subject);
        if let Some(target) = requested.map(str::trim).filter(|value| !value.is_empty()) {
            if target != own {
                return Err(ApiProblem::forbidden(
                    "organizationId does not match the authenticated organization scope",
                ));
            }
        }
        return Ok(own);
    }
    require_admin_organization_id(requested)
}

/// Optional list filter for the team subscription read model. An
/// `ORGANIZATION` login always reads only its own organization; a tenant-level
/// login keeps the explicit tenant/ops target filter.
fn resolve_admin_organization_filter(
    subject: &AdminMembershipSubject,
    requested: Option<&str>,
) -> Result<Option<String>, ApiProblem> {
    if subject.organization_id > 0 {
        let own = admin_organization_subject_id(subject);
        if let Some(target) = requested.map(str::trim).filter(|value| !value.is_empty()) {
            if target != own {
                return Err(ApiProblem::forbidden(
                    "organizationId does not match the authenticated organization scope",
                ));
            }
        }
        return Ok(Some(own));
    }
    Ok(requested
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned))
}

/// The organization id team-seat rows and IAM authorization key on.
///
/// An organization login is identified by the raw server-resolved subject
/// (`iamorg-<uuid>` for string-plane organizations). The numeric
/// `organization_id` field is only its scope projection and must never be used
/// as the team resource id. Numeric-only test/legacy subjects fall back to the
/// numeric value when no raw subject was captured.
fn admin_organization_subject_id(subject: &AdminMembershipSubject) -> String {
    let raw = subject.organization_subject_id.trim();
    if raw.is_empty() {
        subject.organization_id.to_string()
    } else {
        raw.to_owned()
    }
}

fn normalize_seat_policy(value: Option<&str>) -> Result<String, ApiProblem> {
    let policy = value.unwrap_or_default().trim().to_ascii_lowercase();
    if !is_valid_membership_seat_policy_update(&policy) {
        return Err(ApiProblem::bad_request(
            "membership team seat policy must be strict; flex_overflow is legacy read-only",
        ));
    }
    Ok(policy)
}

/// Maps seat domain rejections onto their HTTP semantics.
///
/// The business reason (`seat_capacity_exceeded`, `not_organization_member`,
/// `seat_management_forbidden`, ...) stays in the problem message prefix, which
/// is what the backend consoles already surface for catalog failures.
fn map_admin_team_seat_error(error: CommerceServiceError) -> ApiProblem {
    // Mirror the app surface: the business reason prefix carried on the
    // problem `reason` field so clients never parse prose, with the HTTP
    // kind selected by reason rather than the generic service mapping.
    let message = error.message().to_owned();
    let reason = message
        .split(':')
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned();
    match reason.as_str() {
        "seat_management_forbidden"
        | "organization_scope_required"
        | "team_seat_shrink_organization_scope_required" => {
            ApiProblem::forbidden(message).with_reason(reason)
        }
        "team_subscription_inactive"
        | "seat_capacity_exceeded"
        | "seat_already_assigned"
        | "last_seat_owner_required"
        | "team_subscription_unbound"
        | "team_subscription_already_unbound"
        | "team_organization_already_subscribed"
        | "team_subscription_already_exists"
        | "seat_count_below_assigned"
        | "organization_inactive"
        | "team_subscription_package_required"
        | "team_subscription_seat_range"
        | "team_subscription_plan_mismatch"
        | "team_subscription_pending_activation"
        | "seat_policy_department_exists"
        | "seat_policy_ancestor_exists"
        | "seat_blacklisted"
        | "seat_auto_assigned"
        | "seat_source_readonly"
        | "team_seat_shrink_version_conflict"
        | "team_seat_shrink_below_floor"
        | "team_seat_shrink_future_periods_unsupported"
        | "team_seat_shrink_idempotency_conflict"
        | "admin_seat_expansion_idempotency_conflict"
        | "admin_seat_expansion_stale"
        | "team_term_price_unavailable" => ApiProblem::conflict(message).with_reason(reason),
        "seat_assignment_not_found"
        | "team_subscription_not_found"
        | "seat_blacklist_entry_not_found"
        | "organization_not_found"
        | "seat_policy_not_found"
        | "seat_login_policy_not_found" => ApiProblem::not_found(message).with_reason(reason),
        "not_organization_member"
        | "invalid_seat_policy"
        | "invalid_seat_allocation_type"
        | "seat_policy_department_invalid"
        | "invalid_seat_export_filter"
        | "team_seat_shrink_target_invalid" => ApiProblem::bad_request(message).with_reason(reason),
        _ => ApiProblem::from_service(
            "membership organization seat operation is unavailable",
            error,
        ),
    }
}

fn parse_body<T>(body: &[u8], entity_name: &str) -> Result<T, ApiProblem>
where
    T: for<'de> Deserialize<'de>,
{
    if body.iter().all(u8::is_ascii_whitespace) {
        return Err(ApiProblem::bad_request(format!(
            "{entity_name} request body is required"
        )));
    }
    serde_json::from_slice(body).map_err(|error| {
        ApiProblem::bad_request(format!("invalid {entity_name} request body: {error}"))
    })
}

fn normalize_plan_mutation(
    request: AdminMembershipPlanMutationRequest,
) -> Result<AdminMembershipPlanMutation, ApiProblem> {
    if request.visible_on_storefront.is_some() && request.status.is_none() {
        return Err(ApiProblem::bad_request(
            "status is required when changing storefront visibility",
        ));
    }
    let code = normalize_code(request.code.as_deref(), "membership plan code")?;
    let benefits = normalize_plan_benefits(request.benefits)?;
    let qualifications = normalize_plan_qualifications(request.qualifications)?;
    let gift_quota = request.gift_quota.unwrap_or(0);
    if gift_quota < 0 {
        return Err(ApiProblem::bad_request(
            "membership plan giftQuota must be a non-negative integer",
        ));
    }
    Ok(AdminMembershipPlanMutation {
        category: normalize_membership_category(
            request.category.as_deref(),
            "membership plan category",
        )?,
        audience: normalize_membership_audience(
            request.audience.as_deref(),
            "membership plan audience",
        )?,
        name: normalize_required_text(
            request.name.as_deref(),
            "membership plan name",
            MAX_NAME_LEN,
        )?,
        rank: request.rank.unwrap_or_else(|| rank_from_plan_code(&code)),
        benefits,
        qualifications,
        gift_quota_points: gift_quota,
        status: normalize_status(request.status.as_deref())?,
        visible_on_storefront: request.visible_on_storefront,
        code,
    })
}

fn normalize_plan_benefits(
    request: Option<Vec<AdminMembershipBenefitMutationRequest>>,
) -> Result<Option<Vec<AppMembershipBenefitItem>>, ApiProblem> {
    let Some(items) = request else {
        return Ok(None);
    };

    let mut benefits = Vec::with_capacity(items.len());
    for (index, item) in items.into_iter().enumerate() {
        let id = item.id.unwrap_or((index + 1) as i64);
        if id < 0 {
            return Err(ApiProblem::bad_request(
                "membership benefit id must be a non-negative integer",
            ));
        }
        let usage_limit = item.usage_limit;
        if matches!(usage_limit, Some(value) if value < 0) {
            return Err(ApiProblem::bad_request(
                "membership benefit usageLimit must be a non-negative integer",
            ));
        }
        let used_count = item.used_count;
        if matches!(used_count, Some(value) if value < 0) {
            return Err(ApiProblem::bad_request(
                "membership benefit usedCount must be a non-negative integer",
            ));
        }
        benefits.push(AppMembershipBenefitItem {
            id,
            name: normalize_required_text(
                item.name.as_deref(),
                "membership benefit name",
                MAX_NAME_LEN,
            )?,
            benefit_key: normalize_optional_bounded_text(
                item.benefit_key.as_deref(),
                "membership benefit benefitKey",
                MAX_CODE_LEN,
            )?,
            r#type: normalize_benefit_type(item.r#type.as_deref())?,
            description: normalize_optional_bounded_text(
                item.description.as_deref(),
                "membership benefit description",
                512,
            )?,
            icon: normalize_optional_bounded_text(
                item.icon.as_deref(),
                "membership benefit icon",
                512,
            )?,
            claimed: item.claimed.unwrap_or(false),
            usage_limit,
            display_value: None,
            used_count,
        });
    }

    Ok(Some(benefits))
}

fn normalize_plan_qualifications(
    request: Option<Vec<AdminMembershipQualificationMutationRequest>>,
) -> Result<Option<Vec<AdminMembershipQualificationItem>>, ApiProblem> {
    let Some(items) = request else {
        return Ok(None);
    };

    let mut qualifications = Vec::with_capacity(items.len());
    for item in items {
        let code = normalize_code(item.code.as_deref(), "membership qualification code")?;
        let name = normalize_required_text(
            item.name.as_deref(),
            "membership qualification name",
            MAX_NAME_LEN,
        )?;
        let qualification_type = item
            .qualification_type
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("membership")
            .to_ascii_lowercase();
        if !is_valid_membership_qualification_type(&qualification_type) {
            return Err(ApiProblem::bad_request(
                "membership qualification type must be investor, enterprise, membership, or service",
            ));
        }
        let status = item
            .status
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("active")
            .to_ascii_lowercase();
        if !matches!(status.as_str(), "active" | "inactive") {
            return Err(ApiProblem::bad_request(
                "membership qualification status must be active or inactive",
            ));
        }
        qualifications.push(AdminMembershipQualificationItem {
            code,
            name,
            qualification_type,
            description: normalize_optional_bounded_text(
                item.description.as_deref(),
                "membership qualification description",
                512,
            )?,
            status,
        });
    }

    Ok(Some(qualifications))
}

fn normalize_package_mutation(
    request: AdminMembershipPackageMutationRequest,
) -> Result<AdminMembershipPackageMutation, ApiProblem> {
    let duration_days = request.duration_days.unwrap_or(0);
    if duration_days <= 0 {
        return Err(ApiProblem::bad_request(
            "membership package durationDays must be a positive integer",
        ));
    }
    let currency_code = request
        .currency_code
        .as_deref()
        .unwrap_or("CNY")
        .trim()
        .to_ascii_uppercase();
    if currency_code.is_empty()
        || currency_code.chars().count() > 16
        || !currency_code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(ApiProblem::bad_request(
            "membership package currencyCode is invalid",
        ));
    }
    let seat_credit_policy_version = request
        .seat_credit_policy_version
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if request.seat_credit_monthly_amount.is_some() != seat_credit_policy_version.is_some() {
        return Err(ApiProblem::bad_request(
            "membership package seatMonthlyCreditQuantity and seatCreditPolicyVersion must be supplied together",
        ));
    }
    if request
        .seat_credit_monthly_amount
        .map(|value| value < 0)
        .unwrap_or(false)
        || seat_credit_policy_version
            .as_deref()
            .map(str::len)
            .unwrap_or(0)
            > 128
    {
        return Err(ApiProblem::bad_request(
            "membership package seat credit policy is invalid",
        ));
    }
    Ok(AdminMembershipPackageMutation {
        category: normalize_membership_category(
            request.category.as_deref(),
            "membership package category",
        )?,
        code: normalize_code(request.code.as_deref(), "membership package code")?,
        package_group_id: normalize_required_text(
            request.package_group_id.as_deref(),
            "membership package packageGroupId",
            128,
        )?,
        plan_id: normalize_required_text(
            request.plan_id.as_deref(),
            "membership package planId",
            128,
        )?,
        billing_cycle: normalize_billing_cycle(request.billing_cycle.as_deref(), duration_days)?,
        name: normalize_required_text(
            request.name.as_deref(),
            "membership package name",
            MAX_NAME_LEN,
        )?,
        price_amount: normalize_money(
            request.price_amount.as_deref(),
            "membership package priceAmount",
        )?,
        currency_code,
        duration_days,
        discount: normalize_package_discount(request.discount, "membership package discount")?,
        status: normalize_status(request.status.as_deref())?,
        seat_credit_monthly_amount: request.seat_credit_monthly_amount,
        seat_credit_policy_version,
    })
}

fn normalize_package_discount(value: Option<i64>, field_name: &str) -> Result<i64, ApiProblem> {
    let discount =
        value.ok_or_else(|| ApiProblem::bad_request(format!("{field_name} is required")))?;
    if !(1..=100).contains(&discount) {
        return Err(ApiProblem::bad_request(format!(
            "{field_name} must be an integer between 1 and 100"
        )));
    }
    Ok(discount)
}

fn normalize_package_group_mutation(
    request: AdminMembershipPackageGroupMutationRequest,
) -> Result<AdminMembershipPackageGroupMutation, ApiProblem> {
    let duration_days = request.duration_days.unwrap_or(0);
    if duration_days <= 0 {
        return Err(ApiProblem::bad_request(
            "membership package group durationDays must be a positive integer",
        ));
    }
    let sort_weight = request.sort_weight.unwrap_or(0);
    if sort_weight < 0 {
        return Err(ApiProblem::bad_request(
            "membership package group sortWeight must be a non-negative integer",
        ));
    }
    Ok(AdminMembershipPackageGroupMutation {
        category: normalize_membership_category(
            request.category.as_deref(),
            "membership package group category",
        )?,
        audience: normalize_membership_audience(
            request.audience.as_deref(),
            "membership package group audience",
        )?,
        code: normalize_code(request.code.as_deref(), "membership package group code")?,
        name: normalize_required_text(
            request.name.as_deref(),
            "membership package group name",
            MAX_NAME_LEN,
        )?,
        description: normalize_optional_bounded_text(
            request.description.as_deref(),
            "membership package group description",
            512,
        )?,
        billing_cycle: normalize_billing_cycle(request.billing_cycle.as_deref(), duration_days)?,
        duration_days,
        sort_weight,
        status: normalize_status(request.status.as_deref())?,
    })
}

fn normalize_code(value: Option<&str>, field_name: &str) -> Result<String, ApiProblem> {
    let value = normalize_required_text(value, field_name, MAX_CODE_LEN)?;
    if !value
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(ApiProblem::bad_request(format!(
            "{field_name} may only contain letters, numbers, -, and _"
        )));
    }
    Ok(value)
}

fn normalize_required_text(
    value: Option<&str>,
    field_name: &str,
    max_len: usize,
) -> Result<String, ApiProblem> {
    let value = value.map(str::trim).unwrap_or("");
    if value.is_empty() {
        return Err(ApiProblem::bad_request(format!("{field_name} is required")));
    }
    if value.chars().count() > max_len {
        return Err(ApiProblem::bad_request(format!(
            "{field_name} must be at most {max_len} characters"
        )));
    }
    Ok(value.to_owned())
}

fn normalize_optional_bounded_text(
    value: Option<&str>,
    field_name: &str,
    max_len: usize,
) -> Result<Option<String>, ApiProblem> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if value.chars().count() > max_len {
        return Err(ApiProblem::bad_request(format!(
            "{field_name} must be at most {max_len} characters"
        )));
    }
    Ok(Some(value.to_owned()))
}

/// Benefit type vocabulary shared with the database CHECK constraint and the
/// admin form options: points | feature | queue | quota | service.
///
/// `discount` was offered by older admin forms but is not part of the
/// vocabulary; it is normalised to `service` so legacy rows keep saving
/// instead of failing the CHECK constraint (which used to surface as a
/// misleading 50301 SERVICE_UNAVAILABLE).
fn normalize_benefit_type(value: Option<&str>) -> Result<Option<String>, ApiProblem> {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let normalized = value.to_ascii_lowercase();
    match normalized.as_str() {
        "points" | "feature" | "queue" | "quota" | "service" => Ok(Some(normalized)),
        "discount" => Ok(Some("service".to_owned())),
        _ => Err(ApiProblem::bad_request(format!(
            "membership benefit type must be points, feature, queue, quota, or service"
        ))),
    }
}

fn normalize_money(value: Option<&str>, field_name: &str) -> Result<String, ApiProblem> {
    let value = normalize_required_text(value, field_name, 64)?;
    if value.starts_with('-') || value.starts_with('+') {
        return Err(ApiProblem::bad_request(format!(
            "{field_name} must be a non-negative money amount"
        )));
    }
    let parts = value.split('.').collect::<Vec<_>>();
    if parts.len() > 2 || parts[0].is_empty() || !parts[0].chars().all(|ch| ch.is_ascii_digit()) {
        return Err(ApiProblem::bad_request(format!(
            "{field_name} must be a valid money amount"
        )));
    }
    if let Some(fraction) = parts.get(1) {
        if fraction.len() > 2 || !fraction.chars().all(|ch| ch.is_ascii_digit()) {
            return Err(ApiProblem::bad_request(format!(
                "{field_name} must have at most 2 decimal places"
            )));
        }
    }
    let cents = parts
        .first()
        .and_then(|value| value.parse::<i64>().ok())
        .and_then(|whole| whole.checked_mul(100))
        .and_then(|whole_cents| {
            let fraction = parts.get(1).copied().unwrap_or("");
            let mut fraction = fraction.to_owned();
            while fraction.len() < 2 {
                fraction.push('0');
            }
            whole_cents.checked_add(fraction.parse::<i64>().unwrap_or(0))
        })
        .ok_or_else(|| ApiProblem::bad_request(format!("{field_name} is too large")))?;
    Ok(format!("{}.{:02}", cents / 100, cents.rem_euclid(100)))
}

fn normalize_membership_category(
    value: Option<&str>,
    field_name: &str,
) -> Result<String, ApiProblem> {
    let value = normalize_required_text(value, field_name, 32)?;
    let normalized = value.trim().to_ascii_lowercase();
    if is_valid_membership_category(&normalized) {
        Ok(normalized)
    } else {
        Err(ApiProblem::bad_request(format!(
            "{field_name} must be token, community, or investment"
        )))
    }
}

fn normalize_optional_category_filter(value: Option<String>) -> Result<Option<String>, ApiProblem> {
    match value {
        None => Ok(None),
        Some(raw) if raw.trim().is_empty() => Ok(None),
        Some(raw) => normalize_membership_category(Some(&raw), "membership category").map(Some),
    }
}

/// Normalizes a catalog audience (`personal` | `team` | `angel`), defaulting
/// to `personal` so existing clients that never sent the field keep working.
fn normalize_membership_audience(
    value: Option<&str>,
    field_name: &str,
) -> Result<String, ApiProblem> {
    let normalized = value.unwrap_or("personal").trim().to_ascii_lowercase();
    if is_valid_membership_audience(&normalized) {
        Ok(normalized)
    } else {
        Err(ApiProblem::bad_request(format!(
            "{field_name} must be personal, team, or angel"
        )))
    }
}

fn normalize_optional_audience_filter(value: Option<String>) -> Result<Option<String>, ApiProblem> {
    match value {
        None => Ok(None),
        Some(raw) if raw.trim().is_empty() => Ok(None),
        Some(raw) => normalize_membership_audience(Some(&raw), "membership audience").map(Some),
    }
}

/// Normalizes the derived purchase-model filter (`subscription` | `one_time`).
fn normalize_optional_purchase_model_filter(
    value: Option<String>,
) -> Result<Option<String>, ApiProblem> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let normalized = raw.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return Ok(None);
    }
    if is_valid_membership_purchase_model(&normalized) {
        Ok(Some(normalized))
    } else {
        Err(ApiProblem::bad_request(
            "membership plan purchase model must be subscription or one_time",
        ))
    }
}

/// Normalizes a package purchase recurrence cycle.
///
/// `once` marks a one-time purchase; `day`/`week` are prepaid passes; the
/// calendar cycles are subscriptions. Callers that omit the field keep the
/// historical duration-derived default, which never implies `once` — a one-time
/// product must be declared explicitly.
fn normalize_billing_cycle(value: Option<&str>, duration_days: i64) -> Result<String, ApiProblem> {
    let Some(raw) = value else {
        return Ok(default_billing_cycle_for_duration(duration_days).to_owned());
    };
    let normalized = raw.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return Ok(default_billing_cycle_for_duration(duration_days).to_owned());
    }
    if is_valid_membership_billing_cycle(&normalized) {
        Ok(normalized)
    } else {
        Err(ApiProblem::bad_request(
            "membership package billingCycle must be once, day, week, month, quarter, or year",
        ))
    }
}

fn normalize_status(value: Option<&str>) -> Result<String, ApiProblem> {
    match value
        .unwrap_or("active")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "active" | "enabled" | "normal" => Ok("active".to_owned()),
        "inactive" => Ok("inactive".to_owned()),
        "disabled" => Ok("disabled".to_owned()),
        _ => Err(ApiProblem::bad_request(
            "membership status must be active, inactive, or disabled",
        )),
    }
}

fn normalize_membership_status(value: Option<&str>) -> Result<String, ApiProblem> {
    let normalized = value.unwrap_or("").trim().to_ascii_lowercase();
    match normalized.as_str() {
        "active" | "inactive" | "expired" | "suspended" | "cancelled" => Ok(normalized),
        _ => Err(ApiProblem::bad_request(
            "membership status must be active, inactive, expired, suspended, or cancelled",
        )),
    }
}

fn normalize_optional_status_filter(value: Option<String>) -> Result<Option<String>, ApiProblem> {
    match value {
        None => Ok(None),
        Some(raw) if raw.trim().is_empty() => Ok(None),
        Some(raw) => normalize_status(Some(&raw)).map(Some),
    }
}

fn normalize_optional_membership_status_filter(
    value: Option<String>,
) -> Result<Option<String>, ApiProblem> {
    match value {
        None => Ok(None),
        Some(raw) if raw.trim().is_empty() => Ok(None),
        Some(raw) => normalize_membership_status(Some(&raw)).map(Some),
    }
}

fn normalize_optional_entitlement_status_filter(
    value: Option<String>,
) -> Result<Option<String>, ApiProblem> {
    match value {
        None => Ok(None),
        Some(raw) if raw.trim().is_empty() => Ok(None),
        Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
            "active" | "inactive" | "disabled" | "exhausted" => {
                Ok(Some(raw.trim().to_ascii_lowercase()))
            }
            _ => Err(ApiProblem::bad_request(
                "entitlement status must be active, inactive, disabled, or exhausted",
            )),
        },
    }
}

/// Team subscription lifecycle filter vocabulary.
///
/// The admin read model exposes the four post-activation states plus
/// `pending_activation`; bare `pending` is an internal pre-order state and is
/// deliberately not filterable.
fn normalize_optional_team_subscription_status_filter(
    value: Option<String>,
) -> Result<Option<String>, ApiProblem> {
    match value {
        None => Ok(None),
        Some(raw) if raw.trim().is_empty() => Ok(None),
        Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
            "pending_activation" | "active" | "grace_period" | "expired" | "cancelled" => {
                Ok(Some(raw.trim().to_ascii_lowercase()))
            }
            _ => Err(ApiProblem::bad_request(
                "team subscription status must be pending_activation, active, grace_period, expired, or cancelled",
            )),
        },
    }
}

/// Validate the `page` query parameter (1-based, bounded per PAGINATION_SPEC).
fn normalize_list_page(value: Option<i64>) -> Result<Option<i64>, ApiProblem> {
    match value {
        None => Ok(None),
        Some(page) if (1..=MAX_LIST_PAGE).contains(&page) => Ok(Some(page)),
        Some(_) => Err(ApiProblem::bad_request(
            "page must be an integer between 1 and 10000",
        )),
    }
}

/// Validate the `page_size` query parameter (1..=200 per PAGINATION_SPEC).
fn normalize_list_page_size(value: Option<i64>) -> Result<Option<i64>, ApiProblem> {
    match value {
        None => Ok(None),
        Some(page_size) if (1..=i64::from(MAX_LIST_PAGE_SIZE)).contains(&page_size) => {
            Ok(Some(page_size))
        }
        Some(_) => Err(ApiProblem::bad_request(
            "page_size must be an integer between 1 and 200",
        )),
    }
}

fn normalize_path_id(value: &str, field_name: &str) -> Result<String, ApiProblem> {
    normalize_required_text(Some(value), field_name, 128)
}

fn rank_from_plan_code(code: &str) -> i64 {
    match code.trim().to_ascii_lowercase().as_str() {
        "pro" => 1,
        "max" => 2,
        "vip" => 3,
        _ => 0,
    }
}

fn request_id(headers: &HeaderMap) -> Result<String, ApiProblem> {
    sdkwork_web_core::resolve_request_id(headers)
        .map_err(|e| ApiProblem::bad_request(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sdkwork_utils_rust::validation::is_uuid;
    use sdkwork_web_core::REQUEST_ID_HEADER;

    #[tokio::test]
    async fn request_id_generates_canonical_uuid_when_upstream_header_is_absent() {
        let headers = HeaderMap::new();

        let request_id = request_id(&headers).expect("request id");

        assert!(is_uuid(&request_id), "{request_id}");
    }

    #[tokio::test]
    async fn request_id_overwrites_malformed_upstream_header() {
        let mut headers = HeaderMap::new();
        headers.insert(REQUEST_ID_HEADER, "browser-generated-id".parse().unwrap());

        let request_id = request_id(&headers).expect("request id");

        assert!(is_uuid(&request_id), "{request_id}");
        assert_ne!("browser-generated-id", request_id);
    }

    #[test]
    fn team_subscription_status_filter_accepts_the_declared_lifecycle_vocabulary() {
        for status in [
            "pending_activation",
            "active",
            "grace_period",
            "expired",
            "cancelled",
        ] {
            assert_eq!(
                Some(status.to_owned()),
                normalize_optional_team_subscription_status_filter(Some(
                    status.to_ascii_uppercase()
                ))
                .expect("declared lifecycle status"),
                "{status}",
            );
        }

        assert_eq!(
            None,
            normalize_optional_team_subscription_status_filter(None).expect("absent filter")
        );
        assert_eq!(
            None,
            normalize_optional_team_subscription_status_filter(Some("  ".to_owned()))
                .expect("blank filter")
        );
        for rejected in ["pending", "suspended", "active; DROP TABLE", "unknown"] {
            assert!(
                normalize_optional_team_subscription_status_filter(Some(rejected.to_owned()))
                    .is_err(),
                "{rejected} must be rejected",
            );
        }
    }

    #[test]
    fn angel_program_switch_requires_an_explicit_decision_and_caps_each_tier() {
        fn tier(plan_id: &str, max_members: Option<i64>) -> AdminMembershipProgramTierRequest {
            AdminMembershipProgramTierRequest {
                plan_id: Some(plan_id.to_owned()),
                max_members,
            }
        }

        let (enabled, tiers, contact) =
            normalize_membership_program_mutation(AdminMembershipProgramRequest {
                enabled: Some(true),
                tiers: Some(vec![
                    tier("plan-angel-observer", Some(100)),
                    tier("plan-angel-lead", Some(50)),
                    tier("plan-angel-partner", None),
                ]),
                contact: None,
            })
            .expect("enabled with per-tier caps");
        assert!(enabled);
        assert_eq!(tiers.len(), 3);
        assert_eq!(tiers[0].max_members, 100);
        assert_eq!(tiers[2].max_members, 0);
        assert!(contact.is_none());

        // Omitting tiers and contact changes only the switch.
        assert_eq!(
            (false, Vec::new(), None),
            normalize_membership_program_mutation(AdminMembershipProgramRequest {
                enabled: Some(false),
                tiers: None,
                contact: None,
            })
            .expect("switch only"),
        );

        // The enterprise WeChat contact is trimmed; a blank channel clears it.
        let (_, _, contact) =
            normalize_membership_program_mutation(AdminMembershipProgramRequest {
                enabled: Some(true),
                tiers: None,
                contact: Some(AdminMembershipProgramContactRequest {
                    wecom_qr_url: Some("  https://example.com/qr  ".to_owned()),
                    wecom_id: Some("   ".to_owned()),
                    note: Some(" Add the advisor ".to_owned()),
                }),
            })
            .expect("contact update");
        let contact = contact.expect("contact mutation");
        assert_eq!(
            contact.wecom_qr_url.as_deref(),
            Some("https://example.com/qr")
        );
        assert_eq!(contact.wecom_id, None);
        assert_eq!(contact.note.as_deref(), Some("Add the advisor"));

        assert!(
            normalize_membership_program_mutation(AdminMembershipProgramRequest {
                enabled: None,
                tiers: None,
                contact: None,
            })
            .is_err(),
            "a missing switch must not silently leave the program enabled",
        );
        assert!(
            normalize_membership_program_mutation(AdminMembershipProgramRequest {
                enabled: Some(true),
                tiers: Some(vec![tier("plan-angel-observer", Some(-1))]),
                contact: None,
            })
            .is_err(),
            "a negative cap must be rejected instead of clamped",
        );
        assert!(
            normalize_membership_program_mutation(AdminMembershipProgramRequest {
                enabled: Some(true),
                tiers: Some(vec![tier("  ", Some(10))]),
                contact: None,
            })
            .is_err(),
            "a blank tier plan id must be rejected",
        );
        assert!(
            normalize_membership_program_mutation(AdminMembershipProgramRequest {
                enabled: Some(true),
                tiers: Some(vec![
                    tier("plan-angel-observer", Some(10)),
                    tier("plan-angel-observer", Some(20)),
                ]),
                contact: None,
            })
            .is_err(),
            "one plan id must not receive two caps in one save",
        );
    }

    #[test]
    fn team_subscription_pagination_rejects_out_of_range_window() {
        assert_eq!(None, normalize_list_page(None).expect("absent page"));
        assert_eq!(Some(1), normalize_list_page(Some(1)).expect("first page"));
        assert_eq!(
            Some(MAX_LIST_PAGE),
            normalize_list_page(Some(MAX_LIST_PAGE)).expect("last page")
        );
        assert!(normalize_list_page(Some(0)).is_err());
        assert!(normalize_list_page(Some(-1)).is_err());
        assert!(normalize_list_page(Some(MAX_LIST_PAGE + 1)).is_err());

        assert_eq!(None, normalize_list_page_size(None).expect("absent size"));
        assert_eq!(
            Some(1),
            normalize_list_page_size(Some(1)).expect("minimum page size")
        );
        assert_eq!(
            Some(200),
            normalize_list_page_size(Some(200)).expect("maximum page size")
        );
        assert!(normalize_list_page_size(Some(0)).is_err());
        assert!(normalize_list_page_size(Some(201)).is_err());
        assert!(normalize_list_page_size(Some(-20)).is_err());
    }

    /// A seat operation must always name its organization: this is a
    /// tenant-wide ops surface, so "the caller's organization" is not a
    /// meaningful default and silently guessing it would license the wrong
    /// customer.
    #[test]
    fn seat_operations_require_a_non_blank_organization_id() {
        assert_eq!(
            "org-1",
            require_admin_organization_id(Some("  org-1  ")).expect("trimmed organization")
        );
        for rejected in [None, Some(""), Some("   ")] {
            assert!(
                require_admin_organization_id(rejected).is_err(),
                "{rejected:?} must be rejected",
            );
        }
    }

    /// An ORGANIZATION login is pinned to its own organization for team
    /// subscription reads and team seat operations. A tenant-level login keeps
    /// the explicit target semantics of the tenant/ops surface.
    #[test]
    fn organization_login_cannot_read_or_write_another_organizations_team_seats() {
        let organization_session = AdminMembershipSubject {
            tenant_id: 100001,
            organization_id: 17,
            organization_subject_id: "17".to_owned(),
            operator_id: 9001,
            operator_type: DEFAULT_OPERATOR_TYPE,
        };
        assert_eq!(
            "17",
            resolve_admin_organization_target(&organization_session, None)
                .expect("omitted target resolves to the session organization")
        );
        assert_eq!(
            "17",
            resolve_admin_organization_target(&organization_session, Some("17"))
                .expect("matching target")
        );
        assert!(resolve_admin_organization_target(&organization_session, Some("18")).is_err());
        assert_eq!(
            Some("17".to_owned()),
            resolve_admin_organization_filter(&organization_session, None)
                .expect("organization list filter is pinned")
        );
        assert_eq!(
            Some("17".to_owned()),
            resolve_admin_organization_filter(&organization_session, Some("17"))
                .expect("matching list filter")
        );
        assert!(resolve_admin_organization_filter(&organization_session, Some("18")).is_err());

        let tenant_session = AdminMembershipSubject {
            tenant_id: 100001,
            organization_id: 0,
            organization_subject_id: String::new(),
            operator_id: 9001,
            operator_type: DEFAULT_OPERATOR_TYPE,
        };
        assert_eq!(
            "18",
            resolve_admin_organization_target(&tenant_session, Some(" 18 "))
                .expect("tenant ops must name an explicit target")
        );
        assert!(resolve_admin_organization_target(&tenant_session, None).is_err());
        assert_eq!(
            None,
            resolve_admin_organization_filter(&tenant_session, None)
                .expect("tenant ops may omit the list filter")
        );
    }

    #[test]
    fn organization_login_uses_the_raw_iam_organization_subject_for_team_seats() {
        let organization_subject = "iamorg-500e6f87-aca2-4731-b4e3-087f9ecb0249";
        let organization_session = AdminMembershipSubject {
            tenant_id: 100001,
            organization_id: 2904049576270590581,
            organization_subject_id: organization_subject.to_owned(),
            operator_id: 9001,
            operator_type: DEFAULT_OPERATOR_TYPE,
        };
        assert_eq!(
            organization_subject,
            resolve_admin_organization_target(&organization_session, None)
                .expect("omitted target resolves to the raw organization subject")
        );
        assert_eq!(
            organization_subject,
            resolve_admin_organization_target(&organization_session, Some(organization_subject))
                .expect("matching raw organization subject")
        );
        assert!(
            resolve_admin_organization_target(
                &organization_session,
                Some("2904049576270590581")
            )
            .is_err(),
            "the numeric projection is not an organization resource id"
        );
        assert_eq!(
            Some(organization_subject.to_owned()),
            resolve_admin_organization_filter(&organization_session, None)
                .expect("organization list filter is pinned to the raw subject")
        );
        assert!(
            resolve_admin_organization_filter(&organization_session, Some("2904049576270590581"))
                .is_err()
        );
    }

    #[test]
    fn seat_policy_accepts_only_the_declared_vocabulary() {
        assert_eq!(
            "strict",
            normalize_seat_policy(Some("STRICT")).expect("strict policy")
        );
        for rejected in [
            None,
            Some(""),
            Some(" flex_overflow "),
            Some("unlimited"),
            Some("strict; DROP TABLE"),
        ] {
            assert!(
                normalize_seat_policy(rejected).is_err(),
                "{rejected:?} must be rejected",
            );
        }
    }
}
