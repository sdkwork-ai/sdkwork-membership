//! App-API HTTP adapters for the membership surface (`/app/v3/api/memberships/*`).
//!
//! Handlers receive the canonical `WebRequestContext` injected by the
//! `sdkwork-web-framework` interceptor chain and emit responses through the
//! standard `SdkWorkApiResponse` / `application/problem+json` envelopes defined
//! in `API_SPEC.md` 搂15鈥撀?6. No handler hand-builds a wire envelope.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use sqlx::PgPool;

use crate::response::{
    finish_api_created, finish_api_json, finish_api_no_content, item_envelope, ApiProblem,
    ApiResult,
};
use crate::subject::{numeric_runtime_subject_from_context, public_tenant_id};
use sdkwork_contract_service::CommerceServiceError;
use sdkwork_database_id::SnowflakeIdGenerator;
use sdkwork_membership_repository_sqlx::shared::{
    current_timestamp_string, normalize_optional_text,
};
use sdkwork_membership_repository_sqlx::{
    is_valid_membership_audience, is_valid_membership_category,
    is_valid_membership_seat_policy_update, AddTeamSeatBlacklistCommand, AllocateTeamSeatsCommand,
    AppMembershipEntityIdGenerator, AppMembershipListQuery, AppMembershipPointsHistoryQuery,
    AppMembershipPurchaseOutcome, AppMembershipResult, AppMembershipStore, AppMembershipSubject,
    AppMembershipTeamScope, AssignTeamSeatCommand, BindTeamSubscriptionCommand,
    BulkReleaseTeamSeatsCommand, CreateTeamSeatPolicyCommand, DeleteTeamSeatPolicyCommand,
    ExportTeamSeatsQuery, FeatureAccessCheckQuery, ListTeamSeatAuditQuery,
    ListTeamSeatBlacklistQuery, ListTeamSeatPoliciesQuery, ListTeamSeatUnmetQuery,
    PostgresCommerceMembershipStore, ReconcileTeamSeatsCommand,
    RemoveTeamSeatBlacklistCommand, RevokeTeamSeatCommand, SubmitMembershipPurchaseCommand,
    TeamSeatDetailQuery, TeamSeatsQuery, TeamSubscriptionQuery, TeamSubscriptionShrinkCommand,
    TeamSubscriptionShrinkFuturePeriod, TriggerTeamSeatLoginCommand,
    UpdateTeamSeatPolicyAllocationCommand, UpdateTeamSeatPolicyCommand,
};
use sdkwork_web_core::WebRequestContext;

/// Default catalog audience for the app catalog reads.
///
/// The personal token-plan page keeps calling the same paths without the
/// `audience` parameter and must keep seeing exactly the personal catalog.
const DEFAULT_CATALOG_AUDIENCE: &str = "personal";

#[derive(Clone)]
struct AppMembershipState {
    store: Arc<dyn AppMembershipStore + Send + Sync>,
    entity_id_generator: Arc<dyn AppMembershipEntityIdGenerator + Send + Sync>,
    require_subject: bool,
}

#[derive(Debug, Deserialize)]
struct MembershipCatalogQuery {
    category: Option<String>,
    status: Option<String>,
    /// Catalog audience filter (`personal` | `team`), default `personal`.
    audience: Option<String>,
    #[serde(default, with = "sdkwork_utils_rust::serde_int64::option")]
    plan_id: Option<i64>,
    recommended_only: Option<bool>,
    page: Option<i64>,
    #[serde(rename = "page_size")]
    page_size: Option<i64>,
    cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MembershipBenefitQuery {
    #[serde(default, with = "sdkwork_utils_rust::serde_int64::option")]
    plan_id: Option<i64>,
    page: Option<i64>,
    #[serde(rename = "page_size")]
    page_size: Option<i64>,
    cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MembershipPackagesQuery {
    category: Option<String>,
    status: Option<String>,
    /// Catalog audience filter (`personal` | `team`), default `personal`.
    audience: Option<String>,
    #[serde(default, with = "sdkwork_utils_rust::serde_int64::option")]
    package_group_id: Option<i64>,
    #[serde(default, with = "sdkwork_utils_rust::serde_int64::option")]
    plan_id: Option<i64>,
    page: Option<i64>,
    #[serde(rename = "page_size")]
    page_size: Option<i64>,
    cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MembershipPointsHistoryQuery {
    page: Option<i64>,
    #[serde(rename = "page_size")]
    page_size: Option<i64>,
    cursor: Option<String>,
}

/// Catalog audience query used by the single-resource catalog reads.
#[derive(Debug, Deserialize)]
struct MembershipAudienceQuery {
    /// Catalog audience filter (`personal` | `team`), default `personal`.
    audience: Option<String>,
}

/// `GET /team/seats` query parameters.
///
/// The endpoint pages membership-owned seat assignments only. Member search is
/// an IAM roster concern and is never forwarded here.
#[derive(Debug, Deserialize)]
struct TeamSeatsListQuery {
    q: Option<String>,
    source: Option<String>,
    state: Option<String>,
    user_ids: Option<String>,
    page: Option<i64>,
    #[serde(rename = "page_size")]
    page_size: Option<i64>,
}

/// `POST /team/seats/export` body. Scope and actor are always server-resolved.
#[derive(Debug, Deserialize)]
struct TeamSeatExportRequest {
    q: Option<String>,
    state: Option<String>,
    source: Option<String>,
}

/// `GET /team/seats/audit` query parameters.
#[derive(Debug, Deserialize)]
struct TeamSeatAuditListQuery {
    page: Option<i64>,
    #[serde(rename = "page_size")]
    page_size: Option<i64>,
}

/// `POST /team/seats/bulk_release` body. Scope and actor are server-resolved.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TeamSeatBulkReleaseRequest {
    #[serde(default)]
    user_ids: Vec<String>,
    /// Idempotency key; `requestId` remains accepted as a legacy alias.
    #[serde(rename = "idempotencyKey", alias = "requestId")]
    request_id: Option<String>,
}

/// `POST /team/seats` body.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TeamSeatAssignmentRequest {
    user_id: String,
}

/// `PATCH /team/seats/policy` body.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TeamSeatPolicyRequest {
    seat_policy: String,
    auto_assign_seat: bool,
}

/// `GET /team/seat-policies` query parameters.
#[derive(Debug, Deserialize)]
struct TeamSeatPoliciesListQuery {
    page: Option<i64>,
    #[serde(rename = "page_size")]
    page_size: Option<i64>,
}

/// `POST /team/seat-policies` body.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TeamSeatPolicyCreateRequest {
    department_id: String,
    allocation_type: String,
}

/// `PATCH /team/seat-policies/{policyId}` body.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TeamSeatPolicyAllocationRequest {
    allocation_type: String,
}

/// `DELETE /team/seat-policies/{policyId}` query. The caller must explicitly
/// choose whether to release or keep the grants that lose this policy support.
#[derive(Debug, Deserialize)]
struct TeamSeatPolicyDeleteQuery {
    keep_assigned: Option<bool>,
}

/// `GET /team/seat-policies/unmet` query parameters.
#[derive(Debug, Deserialize)]
struct TeamSeatUnmetListQuery {
    policy_id: Option<String>,
    page: Option<i64>,
    #[serde(rename = "page_size")]
    page_size: Option<i64>,
}

/// `GET /team/seat-blacklist` query parameters.
#[derive(Debug, Deserialize)]
struct TeamSeatBlacklistListQuery {
    user_ids: Option<String>,
    page: Option<i64>,
    #[serde(rename = "page_size")]
    page_size: Option<i64>,
}

/// `POST /team/seat-blacklist` body.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TeamSeatBlacklistAddRequest {
    user_id: String,
    reason: Option<String>,
}

/// `POST /team/seats/login` body.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TeamSeatLoginRequest {
    user_id: String,
}

/// `POST /team/subscription/bind` body.
///
/// The target organization is an explicit request field (unlike every other
/// team route, where the organization comes from the authenticated principal):
/// binding is exactly the act of choosing an organization for a subscription
/// bought without one.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TeamOrganizationBindRequest {
    organization_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TeamSubscriptionShrinkRequest {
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

/// Parse the optional comma-separated `user_ids` filter used by member-scoped
/// seat projections (the assign picker checks only its current roster page).
fn parse_team_seat_user_ids_filter(
    raw: Option<&str>,
) -> Result<Option<Vec<String>>, ApiProblem> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let mut ids: Vec<String> = Vec::new();
    for part in raw.split(',') {
        let id = part.trim();
        if id.is_empty() {
            return Err(map_team_service_error(CommerceServiceError::validation(
                "invalid_seat_filter: user_ids must not contain empty ids",
            )));
        }
        if !ids.iter().any(|existing| existing.as_str() == id) {
            if ids.len() >= 200 {
                return Err(map_team_service_error(CommerceServiceError::validation(
                    "invalid_seat_filter: user_ids accepts at most 200 ids",
                )));
            }
            ids.push(id.to_owned());
        }
    }
    Ok(Some(ids))
}

/// Raw principal scope for the organization (team) endpoints.
///
/// The organization id is taken verbatim from the authenticated principal
/// (`ctx.principal().organization_id()`), never from a header, because it is
/// both the IAM organization id used by the directory projection and the team
/// subscription `subject_id`.
#[derive(Debug, Clone)]
struct TeamRequestScope {
    tenant_id: String,
    organization_id: String,
    user_id: String,
}

impl TeamRequestScope {
    fn into_scope(self) -> AppMembershipTeamScope {
        AppMembershipTeamScope {
            tenant_id: self.tenant_id,
            organization_id: self.organization_id,
            user_id: self.user_id,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubmitMembershipPurchaseRequest {
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    package_id: i64,
    order_id: String,
    request_no: String,
    coupon_id: Option<String>,
}

/// Mints membership entity ids as snowflake numeric strings
/// (SUBJECT_ID_SPEC); see the repository generator for the rationale.
/// Node id from `SDKWORK_MEMBERSHIP_SNOWFLAKE_NODE_ID` (0..=1023).
pub struct SnowflakeMembershipEntityIdGenerator {
    generator: SnowflakeIdGenerator,
}

impl std::fmt::Debug for SnowflakeMembershipEntityIdGenerator {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SnowflakeMembershipEntityIdGenerator")
            .field("node_id", &self.generator.node_id())
            .finish()
    }
}

impl Default for SnowflakeMembershipEntityIdGenerator {
    fn default() -> Self {
        let node_id = std::env::var("SDKWORK_MEMBERSHIP_SNOWFLAKE_NODE_ID")
            .ok()
            .and_then(|value| value.trim().parse::<u16>().ok())
            .filter(|node_id| *node_id <= 1023)
            .unwrap_or(15);
        Self {
            generator: SnowflakeIdGenerator::new(node_id)
                .expect("membership snowflake node id must be valid (0..=1023)"),
        }
    }
}

impl AppMembershipEntityIdGenerator for SnowflakeMembershipEntityIdGenerator {
    fn generate_entity_id(&self) -> AppMembershipResult<String> {
        loop {
            match self.generator.generate() {
                Ok(id) if id > 0 => return Ok(id.to_string()),
                Ok(_) => continue,
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
        }
    }
}

fn list_query_from_params(
    page: Option<i64>,
    page_size: Option<i64>,
    cursor: Option<String>,
) -> AppMembershipListQuery {
    AppMembershipListQuery {
        page,
        page_size,
        cursor: normalize_optional_text(cursor),
        category: None,
        audience: None,
    }
}

/// Resolve the catalog `audience` query parameter (default `personal`).
fn resolve_catalog_audience(audience: Option<String>) -> Result<String, ApiProblem> {
    match audience {
        None => Ok(DEFAULT_CATALOG_AUDIENCE.to_owned()),
        Some(raw) if raw.trim().is_empty() => Ok(DEFAULT_CATALOG_AUDIENCE.to_owned()),
        Some(raw) => {
            let normalized = raw.trim().to_ascii_lowercase();
            if is_valid_membership_audience(&normalized) {
                Ok(normalized)
            } else {
                Err(
                    ApiProblem::bad_request("membership audience must be personal, team, or angel")
                        .with_reason("invalid_audience"),
                )
            }
        }
    }
}

/// Resolve a qualification program audience (`angel` | `board`).
///
/// Only qualification audiences own a program switch; `personal` and `team`
/// are compute catalogs and must not address this resource.
fn resolve_program_audience(raw: &str) -> Result<String, ApiProblem> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "angel" => Ok("angel".to_owned()),
        "board" => Ok("board".to_owned()),
        _ => Err(
            ApiProblem::bad_request("membership program audience must be angel or board")
                .with_reason("invalid_audience"),
        ),
    }
}

fn list_query_with_category_and_status(
    category: Option<String>,
    audience: String,
    page: Option<i64>,
    page_size: Option<i64>,
    cursor: Option<String>,
) -> Result<AppMembershipListQuery, ApiProblem> {
    let category = match category {
        None => None,
        Some(raw) if raw.trim().is_empty() => None,
        Some(raw) => {
            let normalized = raw.trim().to_ascii_lowercase();
            if is_valid_membership_category(&normalized) {
                Some(normalized)
            } else {
                return Err(ApiProblem::bad_request(
                    "membership category must be token or community",
                ));
            }
        }
    };
    Ok(AppMembershipListQuery {
        page,
        page_size,
        cursor: normalize_optional_text(cursor),
        category,
        audience: Some(audience),
    })
}

#[allow(dead_code)]
pub fn app_membership_router_with_postgres_pool(pool: PgPool) -> Router {
    app_membership_router_with_store(
        Arc::new(PostgresCommerceMembershipStore::new(pool)),
        Arc::new(SnowflakeMembershipEntityIdGenerator::default()),
    )
}

pub fn app_membership_router_with_store(
    store: Arc<dyn AppMembershipStore + Send + Sync>,
    entity_id_generator: Arc<dyn AppMembershipEntityIdGenerator + Send + Sync>,
) -> Router {
    app_membership_router_with_state(store, entity_id_generator, true)
}

fn app_membership_router_with_state(
    store: Arc<dyn AppMembershipStore + Send + Sync>,
    entity_id_generator: Arc<dyn AppMembershipEntityIdGenerator + Send + Sync>,
    require_subject: bool,
) -> Router {
    Router::new()
        .route("/app/v3/api/memberships/current", get(fetch_info))
        .route("/app/v3/api/memberships/current/status", get(fetch_status))
        .route("/app/v3/api/memberships/plans", get(fetch_plans))
        .route("/app/v3/api/memberships/benefits", get(fetch_benefits))
        .route(
            "/app/v3/api/memberships/package_groups",
            get(fetch_package_groups),
        )
        .route(
            "/app/v3/api/memberships/package_groups/{packageGroupId}",
            get(fetch_package_group),
        )
        .route(
            "/app/v3/api/memberships/package_groups/{packageGroupId}/packages",
            get(fetch_package_group_packages),
        )
        .route("/app/v3/api/memberships/packages", get(fetch_packages))
        .route(
            "/app/v3/api/memberships/packages/{packageId}",
            get(fetch_package),
        )
        .route(
            "/app/v3/api/memberships/programs/{audience}",
            get(fetch_membership_program),
        )
        .route("/app/v3/api/memberships/purchases", post(purchase))
        .route("/app/v3/api/memberships/purchases/renew", post(renew))
        .route("/app/v3/api/memberships/purchases/upgrade", post(upgrade))
        .route(
            "/app/v3/api/memberships/points/balance",
            get(fetch_points_balance),
        )
        .route(
            "/app/v3/api/memberships/points/history",
            get(fetch_points_history),
        )
        .route(
            "/app/v3/api/memberships/points/daily_rewards",
            post(claim_daily_reward),
        )
        .route(
            "/app/v3/api/memberships/points/daily_rewards/status",
            get(fetch_daily_reward_status),
        )
        .route(
            "/app/v3/api/memberships/privileges/usage",
            get(fetch_privilege_usage),
        )
        .route(
            "/app/v3/api/memberships/privileges/speed_ups",
            post(create_speed_up),
        )
        .route(
            "/app/v3/api/memberships/access/checks",
            post(check_feature_access),
        )
        .route(
            "/app/v3/api/memberships/team/subscription",
            get(fetch_team_subscription),
        )
        .route(
            "/app/v3/api/memberships/team/subscription/bind",
            post(bind_team_subscription),
        )
        .route(
            "/app/v3/api/memberships/team/subscription/shrink",
            post(shrink_team_subscription),
        )
        .route(
            "/app/v3/api/memberships/team/seats",
            get(fetch_team_seats).post(create_team_seat),
        )
        .route(
            "/app/v3/api/memberships/team/seats/overview",
            get(fetch_team_seat_overview),
        )
        .route(
            "/app/v3/api/memberships/team/seats/export",
            post(export_team_seats),
        )
        .route(
            "/app/v3/api/memberships/team/seats/audit",
            get(list_team_seat_audit),
        )
        .route(
            "/app/v3/api/memberships/team/seats/bulk_release",
            post(bulk_release_team_seats),
        )
        .route(
            "/app/v3/api/memberships/team/seats/reconcile",
            post(reconcile_team_seats),
        )
        .route(
            "/app/v3/api/memberships/team/seats/allocate",
            post(allocate_team_seats),
        )
        .route(
            "/app/v3/api/memberships/team/seats/policy",
            patch(update_team_seat_policy),
        )
        .route(
            "/app/v3/api/memberships/team/seats/{userId}",
            get(fetch_team_seat_detail).delete(revoke_team_seat),
        )
        .route(
            "/app/v3/api/memberships/team/seats/login",
            post(trigger_team_seat_login),
        )
        .route(
            "/app/v3/api/memberships/team/seat_policies",
            get(list_team_seat_policies).post(create_team_seat_policy),
        )
        .route(
            "/app/v3/api/memberships/team/seat_policies/unmet",
            get(list_team_seat_unmet_candidates),
        )
        .route(
            "/app/v3/api/memberships/team/seat_policies/{policyId}",
            patch(update_team_seat_policy_allocation).delete(delete_team_seat_policy),
        )
        .route(
            "/app/v3/api/memberships/team/seat_policies/{policyId}/delete",
            post(delete_team_seat_policy_with_result),
        )
        .route(
            "/app/v3/api/memberships/team/seat_blacklist",
            get(list_team_seat_blacklist).post(add_team_seat_blacklist),
        )
        .route(
            "/app/v3/api/memberships/team/seat_blacklist/{userId}",
            delete(remove_team_seat_blacklist),
        )
        .with_state(AppMembershipState {
            store,
            entity_id_generator,
            require_subject,
        })
}

async fn fetch_info(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = resolve_membership_subject(&state, &ctx)?;
            let data = state.store.load_info(subject).await.map_err(|e| {
                ApiProblem::from_service("membership info read model is unavailable", e)
            })?;
            Ok(item_envelope(data))
        }
        .await,
    )
}

async fn fetch_status(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = resolve_membership_subject(&state, &ctx)?;
            let data = state.store.load_status(subject).await.map_err(|e| {
                ApiProblem::from_service("membership status read model is unavailable", e)
            })?;
            Ok(item_envelope(data))
        }
        .await,
    )
}

async fn fetch_plans(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Query(query): Query<MembershipCatalogQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let catalog_subject = resolve_catalog_subject(&ctx)?;
            let audience = resolve_catalog_audience(query.audience)?;
            let list_query = list_query_with_category_and_status(
                query.category,
                audience,
                query.page,
                query.page_size,
                query.cursor,
            )?;
            let data = state
                .store
                .load_plans(Some(catalog_subject), list_query)
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership plans read model is unavailable", e)
                })?;
            Ok(data)
        }
        .await,
    )
}

async fn fetch_benefits(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Query(query): Query<MembershipBenefitQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = resolve_optional_membership_subject(&ctx);
            let data = state
                .store
                .load_benefits(
                    subject,
                    query.plan_id,
                    list_query_from_params(query.page, query.page_size, query.cursor),
                )
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership benefits read model is unavailable", e)
                })?;
            Ok(data)
        }
        .await,
    )
}

async fn fetch_package_groups(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Query(query): Query<MembershipCatalogQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let catalog_subject = resolve_catalog_subject(&ctx)?;
            let audience = resolve_catalog_audience(query.audience)?;
            let mut list_query = list_query_with_category_and_status(
                query.category.clone(),
                audience,
                query.page,
                query.page_size,
                query.cursor,
            )?;
            let data = state
                .store
                .load_package_groups(
                    Some(catalog_subject),
                    query.plan_id,
                    query.recommended_only.unwrap_or(false),
                    list_query,
                )
                .await
                .map_err(|e| {
                    ApiProblem::from_service(
                        "membership package groups read model is unavailable",
                        e,
                    )
                })?;
            Ok(data)
        }
        .await,
    )
}

async fn fetch_package_group(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Path(package_group_id): Path<i64>,
    Query(query): Query<MembershipAudienceQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let catalog_subject = resolve_catalog_subject(&ctx)?;
            let audience = resolve_catalog_audience(query.audience)?;
            let item = state
                .store
                .load_package_group(Some(catalog_subject), package_group_id, audience)
                .await
                .map_err(|e| {
                    ApiProblem::from_service(
                        "membership package group read model is unavailable",
                        e,
                    )
                })?
                .ok_or_else(|| ApiProblem::not_found("membership package group was not found"))?;
            Ok(item_envelope(item))
        }
        .await,
    )
}

async fn fetch_package_group_packages(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Path(package_group_id): Path<i64>,
    Query(query): Query<MembershipPackagesQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let catalog_subject = resolve_catalog_subject(&ctx)?;
            let audience = resolve_catalog_audience(query.audience)?;
            let mut list_query = list_query_with_category_and_status(
                query.category.clone(),
                audience,
                query.page,
                query.page_size,
                query.cursor,
            )?;
            let data = state
                .store
                .load_packages(
                    Some(catalog_subject),
                    Some(package_group_id),
                    query.plan_id,
                    list_query,
                )
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership package read model is unavailable", e)
                })?;
            Ok(data)
        }
        .await,
    )
}

async fn fetch_packages(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Query(query): Query<MembershipPackagesQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let catalog_subject = resolve_catalog_subject(&ctx)?;
            let audience = resolve_catalog_audience(query.audience)?;
            let mut list_query = list_query_with_category_and_status(
                query.category.clone(),
                audience,
                query.page,
                query.page_size,
                query.cursor,
            )?;
            let data = state
                .store
                .load_packages(
                    Some(catalog_subject),
                    query.package_group_id,
                    query.plan_id,
                    list_query,
                )
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership package read model is unavailable", e)
                })?;
            Ok(data)
        }
        .await,
    )
}

async fn fetch_package(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Path(package_id): Path<i64>,
    Query(query): Query<MembershipAudienceQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let catalog_subject = resolve_catalog_subject(&ctx)?;
            let audience = resolve_catalog_audience(query.audience)?;
            let item = state
                .store
                .load_package(Some(catalog_subject), package_id, audience)
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership package read model is unavailable", e)
                })?
                .ok_or_else(|| ApiProblem::not_found("membership package was not found"))?;
            Ok(item_envelope(item))
        }
        .await,
    )
}

/// Public qualification program read (switch, per-tier caps, places left).
///
/// The purchase surface needs this before sign-in to decide whether the angel
/// or private board tab exists at all, so it resolves the catalog scope exactly
/// like the other anonymous catalog reads.
async fn fetch_membership_program(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Path(audience): Path<String>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let audience = resolve_program_audience(&audience)?;
            let catalog_subject = resolve_catalog_subject(&ctx)?;
            let item = state
                .store
                .load_membership_program(catalog_subject, audience)
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership program read model is unavailable", e)
                })?;
            Ok(item_envelope(item))
        }
        .await,
    )
}

async fn fetch_points_balance(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = resolve_membership_subject(&state, &ctx)?;
            let data = state
                .store
                .load_points_balance(subject)
                .await
                .map_err(|e| {
                    ApiProblem::from_service(
                        "membership points balance read model is unavailable",
                        e,
                    )
                })?;
            Ok(item_envelope(data))
        }
        .await,
    )
}

async fn fetch_points_history(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Query(query): Query<MembershipPointsHistoryQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = resolve_membership_subject(&state, &ctx)?;
            let data = state
                .store
                .load_points_history(
                    subject,
                    AppMembershipPointsHistoryQuery {
                        page: query.page,
                        page_size: query.page_size,
                        cursor: normalize_optional_text(query.cursor),
                    },
                )
                .await
                .map_err(|e| {
                    ApiProblem::from_service(
                        "membership points history read model is unavailable",
                        e,
                    )
                })?;
            Ok(data)
        }
        .await,
    )
}

async fn fetch_daily_reward_status(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = resolve_membership_subject(&state, &ctx)?;
            let data = state
                .store
                .load_daily_reward_status(subject)
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership daily reward status is unavailable", e)
                })?;
            Ok(item_envelope(data))
        }
        .await,
    )
}

async fn fetch_privilege_usage(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let subject = resolve_membership_subject(&state, &ctx)?;
            let data = state
                .store
                .load_privilege_usage(subject)
                .await
                .map_err(|e| {
                    ApiProblem::from_service(
                        "membership privilege usage read model is unavailable",
                        e,
                    )
                })?;
            Ok(item_envelope(data))
        }
        .await,
    )
}

async fn purchase(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Json(request): Json<SubmitMembershipPurchaseRequest>,
) -> axum::response::Response {
    finish_api_created(
        &ctx,
        submit_purchase(&ctx, &state, request, "purchase").await,
    )
}

async fn renew(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Json(request): Json<SubmitMembershipPurchaseRequest>,
) -> axum::response::Response {
    finish_api_json(&ctx, submit_purchase(&ctx, &state, request, "renew").await)
}

async fn upgrade(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Json(request): Json<SubmitMembershipPurchaseRequest>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        submit_purchase(&ctx, &state, request, "upgrade").await,
    )
}

async fn claim_daily_reward(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
) -> axum::response::Response {
    finish_api_created(
        &ctx,
        async {
            let subject = resolve_required_membership_subject(&state, &ctx)?;
            state
                .store
                .claim_daily_reward(subject, current_timestamp_string())
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership daily reward command is unavailable", e)
                })
                .map(item_envelope)
        }
        .await,
    )
}

/// 浼氬憳鍔熻兘绛夌骇闂ㄦ鏍￠獙锛氬姛鑳界爜瑙ｆ瀽鎵€闇€绛夌骇锛堟垨鏄惧紡鎸囧畾锛夛紝涓庡疄鏃朵細鍛樼姸鎬佹瘮瀵广€?
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FeatureAccessCheckRequest {
    feature_code: Option<String>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    required_level: Option<i64>,
}

async fn check_feature_access(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    request: Result<Json<FeatureAccessCheckRequest>, JsonRejection>,
) -> axum::response::Response {
    // Surface the concrete deserialization failure instead of letting the
    // gateway normalize the extractor rejection into an opaque 42201 whose
    // detail collapses to the title text. Callers most often send
    // `requiredLevel` as a JSON number (or an empty string) while the
    // int64-as-string contract requires a decimal string.
    let Json(request) = match request {
        Ok(request) => request,
        Err(rejection) => {
            return ApiProblem::bad_request(format!(
                "membership feature access check request body is invalid: {rejection}"
            ))
            .into_response_for(&ctx);
        }
    };
    finish_api_created(
        &ctx,
        async {
            let subject = resolve_required_membership_subject(&state, &ctx)?;
            state
                .store
                .check_feature_access(FeatureAccessCheckQuery {
                    subject,
                    feature_code: normalize_optional_text(request.feature_code),
                    required_rank: request.required_level,
                })
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership feature access check is unavailable", e)
                })
                .map(item_envelope)
        }
        .await,
    )
}

async fn create_speed_up(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
) -> axum::response::Response {
    finish_api_created(
        &ctx,
        async {
            let subject = resolve_required_membership_subject(&state, &ctx)?;
            state
                .store
                .consume_speed_up(subject, current_timestamp_string())
                .await
                .map_err(|e| {
                    ApiProblem::from_service("membership speed up command is unavailable", e)
                })
                .map(item_envelope)
        }
        .await,
    )
}

async fn submit_purchase(
    ctx: &WebRequestContext,
    state: &AppMembershipState,
    request: SubmitMembershipPurchaseRequest,
    action: &str,
) -> ApiResult<crate::response::ItemEnvelope<AppMembershipPurchaseOutcome>> {
    let subject = resolve_required_membership_subject(state, ctx)?;
    let (package_id, order_id, request_no) = validate_purchase_request(request)?;
    let idempotency_key = ctx.request_id.0.clone();
    let organization_subject_id = ctx
        .principal()
        .and_then(|principal| principal.organization_id())
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != "0")
        .map(str::to_owned);
    let command = build_submit_purchase_command(
        state,
        subject,
        organization_subject_id,
        package_id,
        order_id,
        request_no,
        action,
        idempotency_key,
    )?;
    state
        .store
        .submit_purchase(command)
        .await
        .map_err(|e| {
            ApiProblem::from_service("membership purchase command store is unavailable", e)
        })
        .map(item_envelope)
}

fn resolve_membership_subject(
    state: &AppMembershipState,
    ctx: &WebRequestContext,
) -> Result<Option<AppMembershipSubject>, ApiProblem> {
    match app_membership_subject_from_context(ctx) {
        Ok(subject) => Ok(Some(subject)),
        Err(error) if state.require_subject => Err(error),
        Err(_) => Ok(None),
    }
}

/// Resolve the subject for **public catalog** endpoints (the anonymous
/// `benefits` listing). These endpoints serve public catalog data that must be
/// visible to anonymous visitors browsing the token-plan page.  When no session
/// is present, they return `None` instead of a 401 so the store can serve
/// public rows.
fn resolve_optional_membership_subject(ctx: &WebRequestContext) -> Option<AppMembershipSubject> {
    app_membership_subject_from_context(ctx).ok()
}

/// Resolve the subject for **optional-credential catalog reads** (plans,
/// packages, package_groups): these routes are `dual-token-or-anonymous`, so a
/// signed-in principal keeps its own tenant while an anonymous visitor falls
/// back to the platform public tenant. `user_id` is `0` 鈥?catalog scope only
/// ever reads the tenant/organization pair. A resolved-but-invalid principal
/// still fails closed.
fn resolve_catalog_subject(ctx: &WebRequestContext) -> Result<AppMembershipSubject, ApiProblem> {
    if ctx.principal().is_none() {
        return Ok(AppMembershipSubject {
            tenant_id: public_tenant_id(),
            organization_id: 0,
            user_id: 0,
        });
    }
    app_membership_subject_from_context(ctx)
}

fn resolve_required_membership_subject(
    state: &AppMembershipState,
    ctx: &WebRequestContext,
) -> Result<AppMembershipSubject, ApiProblem> {
    match resolve_membership_subject(state, ctx)? {
        Some(subject) => Ok(subject),
        None => Err(ApiProblem::unauthorized(
            "trusted request subject is required for membership command",
        )),
    }
}

fn app_membership_subject_from_context(
    ctx: &WebRequestContext,
) -> Result<AppMembershipSubject, ApiProblem> {
    let subject = numeric_runtime_subject_from_context(ctx).map_err(ApiProblem::unauthorized)?;
    Ok(AppMembershipSubject {
        tenant_id: subject.tenant_id,
        organization_id: subject.organization_id,
        user_id: subject.user_id,
    })
}

fn validate_purchase_request(
    request: SubmitMembershipPurchaseRequest,
) -> Result<(i64, String, String), ApiProblem> {
    let package_id = request.package_id;
    if package_id <= 0 {
        return Err(ApiProblem::bad_request(
            "membership package id must be greater than zero",
        ));
    }
    let order_id = request.order_id.trim().to_owned();
    if order_id.is_empty() {
        return Err(ApiProblem::bad_request("membership order id is required"));
    }
    let request_no = request.request_no.trim().to_owned();
    if request_no.is_empty() {
        return Err(ApiProblem::bad_request("membership request no is required"));
    }
    if let Some(coupon_id) = request.coupon_id.as_deref() {
        if !coupon_id.trim().is_empty() {
            return Err(ApiProblem::bad_request(
                "membership coupon purchases are not supported",
            ));
        }
    }
    Ok((package_id, order_id, request_no))
}

fn build_submit_purchase_command(
    state: &AppMembershipState,
    subject: AppMembershipSubject,
    organization_subject_id: Option<String>,
    package_id: i64,
    order_id: String,
    request_no: String,
    action: &str,
    idempotency_key: String,
) -> Result<SubmitMembershipPurchaseCommand, ApiProblem> {
    let membership_uuid = state
        .entity_id_generator
        .generate_entity_id()
        .map_err(|e| ApiProblem::from_service("membership purchase id generation failed", e))?;
    let requested_at = current_timestamp_string();

    Ok(SubmitMembershipPurchaseCommand {
        subject,
        package_id,
        order_uuid: order_id,
        membership_uuid,
        order_no: request_no,
        idempotency_key,
        requested_at,
        action: action.to_owned(),
        // The app purchase reservation is a placeholder checkout; the paid
        // order (fulfillment) carries the real seat quantity and organization
        // subject for team plans.
        seats: 1,
        organization_subject_id,
        duration_override: None,
        grace_days_override: None,
        seats_explicit: false,
        team_term: None,
    })
}

// 鈹€鈹€ Organization (team) seat licensing 鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€鈹€

/// Resolve the raw principal scope required by the organization endpoints.
///
/// `organization_id` is taken verbatim from the authenticated principal 鈥?the
/// request never carries it as a header 鈥?and is used both as the IAM
/// organization id for the directory projection and as the team subscription
/// `subject_id`.
///
/// A platform/personal session (no organization claim, or the platform
/// organization `0`) resolves to an **empty** organization id: the store then
/// answers the caller's unbound team subscription instead of rejecting the
/// request. Only a missing trusted subject is `401`; `organization_scope_required`
/// is no longer a route-level rejection for the team surface.
fn resolve_required_team_scope(ctx: &WebRequestContext) -> Result<TeamRequestScope, ApiProblem> {
    let principal = ctx.principal();
    team_scope_from_principal_parts(
        principal.map(|principal| principal.tenant_id()),
        principal.and_then(|principal| principal.organization_id()),
        principal.map(|principal| principal.user_id()),
    )
}

/// Pure core of [`resolve_required_team_scope`]: the organization id comes only
/// from the authenticated principal claims, never from a request header.
fn team_scope_from_principal_parts(
    tenant_id: Option<&str>,
    organization_id: Option<&str>,
    user_id: Option<&str>,
) -> Result<TeamRequestScope, ApiProblem> {
    let (Some(tenant_id), Some(user_id)) = (tenant_id, user_id) else {
        return Err(ApiProblem::unauthorized(
            "trusted request subject is required for membership team operations",
        ));
    };
    let tenant_id = tenant_id.trim().to_owned();
    let user_id = user_id.trim().to_owned();
    if tenant_id.is_empty() || user_id.is_empty() {
        return Err(ApiProblem::unauthorized(
            "trusted request subject is required for membership team operations",
        ));
    }
    // The platform organization sentinel is not a team scope: it resolves to
    // the caller's unbound subscription.
    let organization_id = organization_id.unwrap_or_default().trim().to_owned();
    let organization_id = if organization_id == "0" {
        String::new()
    } else {
        organization_id
    };
    Ok(TeamRequestScope {
        tenant_id,
        organization_id,
        user_id,
    })
}

/// Map team seat domain rejections onto their HTTP semantics.
///
/// `ProblemDetail.code` stays the numeric platform code; the business reason
/// (`seat_management_forbidden`, `seat_capacity_exceeded`, ...) is carried on
/// the problem `reason` field so clients never parse prose.
fn map_team_service_error(error: CommerceServiceError) -> ApiProblem {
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
        | "team_seat_shrink_organization_scope_required"
        | "seat_audit_full_scope_required" => {
            ApiProblem::forbidden(message).with_reason(reason)
        }
        "team_subscription_inactive"
        | "seat_capacity_exceeded"
        | "seat_already_assigned"
        | "last_seat_owner_required"
        | "team_subscription_unbound"
        | "team_subscription_already_unbound"
        | "team_organization_already_subscribed"
        | "seat_policy_department_exists"
        | "seat_policy_ancestor_exists"
        | "seat_blacklisted"
        | "seat_auto_assigned"
        | "seat_source_readonly"
        | "team_seat_shrink_version_conflict"
        | "team_seat_shrink_below_floor"
        | "team_seat_shrink_future_periods_unsupported"
        | "team_seat_shrink_idempotency_conflict"
        | "team_term_price_unavailable"
        | "enterprise_service_unavailable" => {
            ApiProblem::conflict(message).with_reason(reason)
        }
        "seat_assignment_not_found"
        | "team_subscription_not_found"
        | "seat_blacklist_entry_not_found"
        | "seat_policy_not_found"
        | "seat_login_policy_not_found" => ApiProblem::not_found(message).with_reason(reason),
        "not_organization_member"
        | "invalid_seat_policy"
        | "invalid_seat_allocation_type"
        | "seat_policy_department_invalid"
        | "invalid_seat_filter"
        | "invalid_bulk_release"
        | "invalid_seat_export_filter"
        | "team_seat_shrink_target_invalid" => ApiProblem::bad_request(message).with_reason(reason),
        _ => ApiProblem::from_service("membership team seat operation is unavailable", error),
    }
}

async fn fetch_team_subscription(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            let data = state
                .store
                .load_team_subscription(TeamSubscriptionQuery {
                    scope: scope.into_scope(),
                })
                .await
                .map_err(map_team_service_error)?;
            Ok(item_envelope(data))
        }
        .await,
    )
}

/// Scoped commercial seat overview for restricted and full-organization
/// administrators. It intentionally never returns organization-wide policy
/// values; `teamSubscription.retrieve` remains the full subscription contract.
async fn fetch_team_seat_overview(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            let data = state
                .store
                .load_team_seat_overview(TeamSubscriptionQuery {
                    scope: scope.into_scope(),
                })
                .await
                .map_err(map_team_service_error)?;
            Ok(item_envelope(data))
        }
        .await,
    )
}

/// Export the occupied commercial-team-seat roster within the caller's current
/// IAM data scope. The export permission is independent from seat read/manage.
async fn export_team_seats(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    request: Result<Json<TeamSeatExportRequest>, JsonRejection>,
) -> axum::response::Response {
    let Json(request) = match request {
        Ok(request) => request,
        Err(rejection) => {
            return ApiProblem::bad_request(format!(
                "membership team seat export request body is invalid: {rejection}"
            ))
            .with_reason("invalid_request")
            .into_response_for(&ctx);
        }
    };
    finish_api_json(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            let data = state
                .store
                .export_team_seats(ExportTeamSeatsQuery {
                    scope: scope.into_scope(),
                    q: request.q,
                    state: request.state,
                    source: request.source,
                })
                .await
                .map_err(map_team_service_error)?;
            Ok(item_envelope(data))
        }
        .await,
    )
}

/// Bind the caller's unbound team subscription to an organization.
///
/// Business rule: a user may buy a team subscription before owning an
/// organization, so the purchase is fulfilled as an `unbound` subscription and
/// this route is the step that turns it into an organization subscription. The
/// caller must hold the IAM `TEAM_SEAT_MANAGE` capability in the target
/// organization, and the organization may license only one team subscription.
/// Idempotent when the caller's subscription is already bound to that same
/// organization; the bound overview is returned either way.
async fn bind_team_subscription(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    request: Result<Json<TeamOrganizationBindRequest>, JsonRejection>,
) -> axum::response::Response {
    let Json(request) = match request {
        Ok(request) => request,
        Err(rejection) => {
            return ApiProblem::bad_request(format!(
                "membership team organization bind request body is invalid: {rejection}"
            ))
            .with_reason("invalid_request")
            .into_response_for(&ctx);
        }
    };
    finish_api_json(
        &ctx,
        async {
            let caller = resolve_required_team_scope(&ctx)?;
            let organization_id = request.organization_id.trim().to_owned();
            if organization_id.is_empty() || organization_id == "0" {
                return Err(ApiProblem::bad_request(
                    "membership team organization id must name an organization",
                )
                .with_reason("invalid_organization_id"));
            }
            state
                .store
                .bind_team_subscription(BindTeamSubscriptionCommand {
                    scope: TeamRequestScope {
                        tenant_id: caller.tenant_id,
                        organization_id,
                        user_id: caller.user_id,
                    }
                    .into_scope(),
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_team_service_error)
                .map(item_envelope)
        }
        .await,
    )
}

async fn shrink_team_subscription(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    request: Result<Json<TeamSubscriptionShrinkRequest>, JsonRejection>,
) -> axum::response::Response {
    let Json(request) = match request {
        Ok(request) => request,
        Err(rejection) => {
            return ApiProblem::bad_request(format!(
                "membership team subscription shrink request body is invalid: {rejection}"
            ))
            .with_reason("invalid_request")
            .into_response_for(&ctx);
        }
    };
    finish_api_json(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?.into_scope();
            state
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
                .map_err(map_team_service_error)
                .map(item_envelope)
        }
        .await,
    )
}

async fn fetch_team_seats(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Query(query): Query<TeamSeatsListQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            let user_ids = parse_team_seat_user_ids_filter(query.user_ids.as_deref())?;
            let data = state
                .store
                .load_team_seats(TeamSeatsQuery {
                    scope: scope.into_scope(),
                    q: query.q,
                    source: query.source,
                    state: query.state,
                    user_ids,
                    page: query.page,
                    page_size: query.page_size,
                })
                .await
                .map_err(map_team_service_error)?;
            Ok(data)
        }
        .await,
    )
}

async fn fetch_team_seat_detail(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Path(user_id): Path<String>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            let detail = state
                .store
                .load_team_seat_detail(TeamSeatDetailQuery {
                    scope: scope.into_scope(),
                    target_user_id: user_id,
                })
                .await
                .map_err(map_team_service_error)?;
            Ok(item_envelope(detail))
        }
        .await,
    )
}

async fn bulk_release_team_seats(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    request: Result<Json<TeamSeatBulkReleaseRequest>, JsonRejection>,
) -> axum::response::Response {
    let Json(request) = match request {
        Ok(request) => request,
        Err(rejection) => {
            return ApiProblem::bad_request(format!(
                "membership team seat bulk release request body is invalid: {rejection}"
            ))
            .with_reason("invalid_request")
            .into_response_for(&ctx);
        }
    };
    finish_api_json(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            let result = state
                .store
                .bulk_release_team_seats(BulkReleaseTeamSeatsCommand {
                    scope: scope.into_scope(),
                    user_ids: request.user_ids,
                    request_id: request.request_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_team_service_error)?;
            Ok(item_envelope(result))
        }
        .await,
    )
}

async fn list_team_seat_audit(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Query(query): Query<TeamSeatAuditListQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            state
                .store
                .list_team_seat_audit(ListTeamSeatAuditQuery {
                    scope: scope.into_scope(),
                    page: query.page,
                    page_size: query.page_size,
                })
                .await
                .map_err(map_team_service_error)
        }
        .await,
    )
}

async fn create_team_seat(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    request: Result<Json<TeamSeatAssignmentRequest>, JsonRejection>,
) -> axum::response::Response {
    let Json(request) = match request {
        Ok(request) => request,
        Err(rejection) => {
            return ApiProblem::bad_request(format!(
                "membership team seat assignment request body is invalid: {rejection}"
            ))
            .with_reason("invalid_request")
            .into_response_for(&ctx);
        }
    };
    finish_api_created(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            let target_user_id = request.user_id.trim().to_owned();
            if target_user_id.is_empty() {
                return Err(ApiProblem::bad_request(
                    "not_organization_member: membership team seat target user id is required",
                )
                .with_reason("not_organization_member"));
            }
            state
                .store
                .assign_team_seat(AssignTeamSeatCommand {
                    scope: scope.into_scope(),
                    target_user_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_team_service_error)
                .map(item_envelope)
        }
        .await,
    )
}

/// Revoke every seat assignment whose user IAM no longer reports as an active
/// organization member, then return the membership-owned seat counters.
///
/// No request body: the organization scope comes from the authenticated
/// principal and the removed members come from the IAM-owned directory port.
/// Idempotent 鈥?a second call revokes 0 and returns the current counters.
async fn reconcile_team_seats(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            state
                .store
                .reconcile_team_seats(ReconcileTeamSeatsCommand {
                    scope: scope.into_scope(),
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_team_service_error)
                .map(item_envelope)
        }
        .await,
    )
}

/// `POST /app/v3/api/memberships/team/seats/allocate`.
///
/// Fills every free seat from the organization roster, which is what the team
/// surface's "auto assign" policy promises. No request body: the organization
/// scope comes from the authenticated principal.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct TeamSeatAllocationEnvelope<T> {
    items: T,
}

async fn allocate_team_seats(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            let granted = state
                .store
                .allocate_team_seats(AllocateTeamSeatsCommand {
                    scope: scope.into_scope(),
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_team_service_error)?;
            Ok(TeamSeatAllocationEnvelope { items: granted })
        }
        .await,
    )
}

async fn revoke_team_seat(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Path(user_id): Path<String>,
) -> axum::response::Response {
    finish_api_no_content(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            state
                .store
                .revoke_team_seat(RevokeTeamSeatCommand {
                    scope: scope.into_scope(),
                    target_user_id: user_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_team_service_error)
        }
        .await,
    )
}

async fn update_team_seat_policy(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    request: Result<Json<TeamSeatPolicyRequest>, JsonRejection>,
) -> axum::response::Response {
    let Json(request) = match request {
        Ok(request) => request,
        Err(rejection) => {
            return ApiProblem::bad_request(format!(
                "membership team seat policy request body is invalid: {rejection}"
            ))
            .with_reason("invalid_request")
            .into_response_for(&ctx);
        }
    };
    finish_api_json(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            let seat_policy = request.seat_policy.trim().to_ascii_lowercase();
            if !is_valid_membership_seat_policy_update(&seat_policy) {
                return Err(ApiProblem::bad_request(
                    "membership seat policy must be strict; flex_overflow is legacy read-only",
                )
                .with_reason("invalid_seat_policy"));
            }
            state
                .store
                .update_team_seat_policy(UpdateTeamSeatPolicyCommand {
                    scope: scope.into_scope(),
                    seat_policy,
                    auto_assign_seat: request.auto_assign_seat,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_team_service_error)
                .map(item_envelope)
        }
        .await,
    )
}

async fn list_team_seat_policies(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Query(query): Query<TeamSeatPoliciesListQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            state
                .store
                .list_team_seat_policies(ListTeamSeatPoliciesQuery {
                    scope: scope.into_scope(),
                    page: query.page,
                    page_size: query.page_size,
                })
                .await
                .map_err(map_team_service_error)
        }
        .await,
    )
}

async fn create_team_seat_policy(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    request: Result<Json<TeamSeatPolicyCreateRequest>, JsonRejection>,
) -> axum::response::Response {
    let Json(request) = match request {
        Ok(request) => request,
        Err(rejection) => {
            return ApiProblem::bad_request(format!(
                "membership team seat policy request body is invalid: {rejection}"
            ))
            .with_reason("invalid_request")
            .into_response_for(&ctx);
        }
    };
    finish_api_created(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            let department_id = request.department_id.trim().to_owned();
            if department_id.is_empty() {
                return Err(ApiProblem::bad_request(
                    "seat_policy_department_invalid: department id is required",
                )
                .with_reason("seat_policy_department_invalid"));
            }
            state
                .store
                .create_team_seat_policy(CreateTeamSeatPolicyCommand {
                    scope: scope.into_scope(),
                    department_id,
                    allocation_type: request.allocation_type.trim().to_ascii_lowercase(),
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_team_service_error)
                .map(item_envelope)
        }
        .await,
    )
}

async fn update_team_seat_policy_allocation(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Path(policy_id): Path<String>,
    request: Result<Json<TeamSeatPolicyAllocationRequest>, JsonRejection>,
) -> axum::response::Response {
    let Json(request) = match request {
        Ok(request) => request,
        Err(rejection) => {
            return ApiProblem::bad_request(format!(
                "membership team seat policy request body is invalid: {rejection}"
            ))
            .with_reason("invalid_request")
            .into_response_for(&ctx);
        }
    };
    finish_api_json(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            state
                .store
                .update_team_seat_policy_allocation(UpdateTeamSeatPolicyAllocationCommand {
                    scope: scope.into_scope(),
                    policy_id,
                    allocation_type: request.allocation_type.trim().to_ascii_lowercase(),
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_team_service_error)
                .map(item_envelope)
        }
        .await,
    )
}

async fn delete_team_seat_policy(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Path(policy_id): Path<String>,
    Query(query): Query<TeamSeatPolicyDeleteQuery>,
) -> axum::response::Response {
    finish_api_no_content(
        &ctx,
        async {
            let Some(keep_assigned) = query.keep_assigned else {
                return Err(ApiProblem::bad_request(
                    "keep_assigned is required: choose whether to release or keep the members assigned by the policy",
                )
                .with_reason("invalid_request"));
            };
            let scope = resolve_required_team_scope(&ctx)?;
            let _deleted = state
                .store
                .delete_team_seat_policy(DeleteTeamSeatPolicyCommand {
                    scope: scope.into_scope(),
                    policy_id,
                    keep_assigned,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_team_service_error)?;
            Ok(())
        }
        .await,
    )
}

async fn delete_team_seat_policy_with_result(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Path(policy_id): Path<String>,
    Query(query): Query<TeamSeatPolicyDeleteQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let Some(keep_assigned) = query.keep_assigned else {
                return Err(ApiProblem::bad_request(
                    "keep_assigned is required: choose whether to release or keep the members assigned by the policy",
                )
                .with_reason("invalid_request"));
            };
            let scope = resolve_required_team_scope(&ctx)?;
            let deleted = state
                .store
                .delete_team_seat_policy(DeleteTeamSeatPolicyCommand {
                    scope: scope.into_scope(),
                    policy_id,
                    keep_assigned,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_team_service_error)?;
            Ok(item_envelope(deleted))
        }
        .await,
    )
}

async fn list_team_seat_unmet_candidates(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Query(query): Query<TeamSeatUnmetListQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            state
                .store
                .list_team_seat_unmet_candidates(ListTeamSeatUnmetQuery {
                    scope: scope.into_scope(),
                    policy_id: query.policy_id,
                    page: query.page,
                    page_size: query.page_size,
                })
                .await
                .map_err(map_team_service_error)
        }
        .await,
    )
}

async fn list_team_seat_blacklist(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Query(query): Query<TeamSeatBlacklistListQuery>,
) -> axum::response::Response {
    finish_api_json(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            let user_ids = parse_team_seat_user_ids_filter(query.user_ids.as_deref())?;
            state
                .store
                .list_team_seat_blacklist(ListTeamSeatBlacklistQuery {
                    scope: scope.into_scope(),
                    user_ids,
                    page: query.page,
                    page_size: query.page_size,
                })
                .await
                .map_err(map_team_service_error)
        }
        .await,
    )
}

async fn add_team_seat_blacklist(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    request: Result<Json<TeamSeatBlacklistAddRequest>, JsonRejection>,
) -> axum::response::Response {
    let Json(request) = match request {
        Ok(request) => request,
        Err(rejection) => {
            return ApiProblem::bad_request(format!(
                "membership team seat blacklist request body is invalid: {rejection}"
            ))
            .with_reason("invalid_request")
            .into_response_for(&ctx);
        }
    };
    finish_api_created(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            let target_user_id = request.user_id.trim().to_owned();
            if target_user_id.is_empty() {
                return Err(ApiProblem::bad_request(
                    "not_organization_member: blacklist target user id is required",
                )
                .with_reason("not_organization_member"));
            }
            state
                .store
                .add_team_seat_blacklist(AddTeamSeatBlacklistCommand {
                    scope: scope.into_scope(),
                    target_user_id,
                    reason: request.reason,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_team_service_error)
                .map(item_envelope)
        }
        .await,
    )
}

async fn remove_team_seat_blacklist(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    Path(user_id): Path<String>,
) -> axum::response::Response {
    finish_api_no_content(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            let _removed = state
                .store
                .remove_team_seat_blacklist(RemoveTeamSeatBlacklistCommand {
                    scope: scope.into_scope(),
                    target_user_id: user_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_team_service_error)?;
            Ok(())
        }
        .await,
    )
}

async fn trigger_team_seat_login(
    ctx: WebRequestContext,
    State(state): State<AppMembershipState>,
    request: Result<Json<TeamSeatLoginRequest>, JsonRejection>,
) -> axum::response::Response {
    let Json(request) = match request {
        Ok(request) => request,
        Err(rejection) => {
            return ApiProblem::bad_request(format!(
                "membership team seat login trigger request body is invalid: {rejection}"
            ))
            .with_reason("invalid_request")
            .into_response_for(&ctx);
        }
    };
    finish_api_json(
        &ctx,
        async {
            let scope = resolve_required_team_scope(&ctx)?;
            let target_user_id = request.user_id.trim().to_owned();
            if target_user_id.is_empty() {
                return Err(ApiProblem::bad_request(
                    "not_organization_member: login trigger target user id is required",
                )
                .with_reason("not_organization_member"));
            }
            state
                .store
                .trigger_team_seat_login(TriggerTeamSeatLoginCommand {
                    scope: scope.into_scope(),
                    target_user_id,
                    requested_at: current_timestamp_string(),
                })
                .await
                .map_err(map_team_service_error)
                .map(item_envelope)
        }
        .await,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_queries_deserialize_without_optional_int64_filters() {
        let catalog_uri = "/app/v3/api/memberships/plans"
            .parse()
            .expect("catalog URI");
        let Query(catalog) = Query::<MembershipCatalogQuery>::try_from_uri(&catalog_uri)
            .expect("catalog query without plan_id");
        assert_eq!(catalog.plan_id, None);
        assert_eq!(catalog.audience, None);

        let benefits_uri = "/app/v3/api/memberships/benefits"
            .parse()
            .expect("benefits URI");
        let Query(benefits) = Query::<MembershipBenefitQuery>::try_from_uri(&benefits_uri)
            .expect("benefits query without plan_id");
        assert_eq!(benefits.plan_id, None);

        let packages_uri = "/app/v3/api/memberships/packages"
            .parse()
            .expect("packages URI");
        let Query(packages) = Query::<MembershipPackagesQuery>::try_from_uri(&packages_uri)
            .expect("packages query without optional filters");
        assert_eq!(packages.package_group_id, None);
        assert_eq!(packages.plan_id, None);
        assert_eq!(packages.audience, None);

        // The seat page only carries standard pagination; member search is an
        // IAM roster concern and has no membership query parameter.
        let team_seats_uri = "/app/v3/api/memberships/team/seats?page=2&page_size=50";
        let team_seats_uri = team_seats_uri.parse().expect("team seats URI");
        let Query(team_seats) =
            Query::<TeamSeatsListQuery>::try_from_uri(&team_seats_uri).expect("team seats query");
        assert_eq!(team_seats.page, Some(2));
        assert_eq!(team_seats.page_size, Some(50));
        assert!(team_seats.user_ids.is_none());
    }

    #[test]
    fn team_seat_user_ids_filter_parses_csv_and_bounds_input() {
        assert_eq!(
            parse_team_seat_user_ids_filter(Some(" user-1, user-2,user-1 "))
                .expect("valid user ids"),
            Some(vec!["user-1".to_owned(), "user-2".to_owned()])
        );
        assert_eq!(
            parse_team_seat_user_ids_filter(Some("  ")).expect("blank filter"),
            None
        );
        assert!(parse_team_seat_user_ids_filter(Some("user-1,,user-2")).is_err());
        assert!(parse_team_seat_user_ids_filter(Some(
            &(0..=200)
                .map(|index| format!("user-{index}"))
                .collect::<Vec<_>>()
                .join(",")
        ))
        .is_err());
    }

    #[test]
    fn catalog_audience_defaults_to_personal_and_rejects_unknown_values() {
        assert_eq!(
            resolve_catalog_audience(None).expect("default audience"),
            DEFAULT_CATALOG_AUDIENCE
        );
        assert_eq!(
            resolve_catalog_audience(Some("  ".to_owned())).expect("blank audience"),
            DEFAULT_CATALOG_AUDIENCE
        );
        assert_eq!(
            resolve_catalog_audience(Some("TEAM".to_owned())).expect("team audience"),
            "team"
        );
        assert!(resolve_catalog_audience(Some("enterprise".to_owned())).is_err());
    }

    #[test]
    fn program_audience_accepts_only_qualification_audiences() {
        assert_eq!(resolve_program_audience("ANGEL").expect("angel"), "angel");
        assert_eq!(resolve_program_audience(" board ").expect("board"), "board");
        for rejected in ["personal", "team", "investment", ""] {
            assert!(
                resolve_program_audience(rejected).is_err(),
                "{rejected} must not address a qualification program",
            );
        }
    }

    #[test]
    fn team_scope_resolves_a_platform_session_to_an_empty_organization() {
        // A personal/platform session is a valid team reader: the store answers
        // its unbound subscription instead of the route rejecting the request.
        let tenant_level = team_scope_from_principal_parts(Some("100001"), None, Some("42"))
            .expect("tenant-level scope");
        assert_eq!(tenant_level.organization_id, "");
        assert_eq!(tenant_level.tenant_id, "100001");
        assert_eq!(tenant_level.user_id, "42");

        let sentinel_scope = team_scope_from_principal_parts(Some("100001"), Some("0"), Some("42"))
            .expect("platform organization scope");
        assert_eq!(sentinel_scope.organization_id, "");

        let organization_scoped =
            team_scope_from_principal_parts(Some("100001"), Some("601"), Some("42"))
                .expect("organization scope");
        assert_eq!(organization_scoped.organization_id, "601");
        assert_eq!(organization_scoped.tenant_id, "100001");
        assert_eq!(organization_scoped.user_id, "42");

        // Only a missing trusted subject is unauthenticated.
        let unauthenticated = team_scope_from_principal_parts(None, Some("601"), None);
        assert!(unauthenticated.is_err());
    }
}
