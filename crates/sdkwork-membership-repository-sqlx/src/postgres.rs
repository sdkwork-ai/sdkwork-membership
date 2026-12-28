use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use chrono::{Months, NaiveDateTime};
use sdkwork_account_service::AccountTokenBankLotPort;
use sdkwork_contract_service::CommerceServiceError;
use sdkwork_iam_directory_repository_sqlx::{
    organization_capability, IamDirectoryError, IamOrganizationDirectory,
    IamOrganizationMemberQuery, IamScopedOrganizationMember, ManagementScope,
    ManagementScopeDecision,
    SqlxIamOrganizationDirectory,
};
use sdkwork_utils_rust::{SdkWorkCommandData, SdkWorkPageData};
use sqlx::{PgPool, Postgres, Row, Transaction};

use crate::pagination::{
    bounded_sql_page, cursor_page, offset_page, organization_id_text, tenant_id_text,
    MembershipListQuery,
};
use crate::purchase_refund::{
    load_fulfillment_grant_ids, load_previous_subscription, load_seat_expansion_subscription_id,
    record_fulfillment_snapshot,
};

use crate::read_model::is_missing_postgres_read_model;
use crate::shared::{
    build_package_group_from_packages, current_timestamp_string, decimal_string,
    escape_like_pattern, map_membership_package_record, normalize_catalog_audience,
    paid_membership_purchase_submit_command, parse_coupon_subscription_quota_policy,
    parse_points_amount, plan_code_from_rank, plan_rank_from_code, privilege_usage_from_benefits,
    resolve_catalog_scope, resolve_membership_purchase_binding, stable_membership_i64_id,
    subscription_quota_day_bounds, validate_coupon_subscription_quota_contract,
    validate_membership_purchase_action, CurrentMembershipSnapshot, MembershipPurchaseBinding,
    MembershipPurchasePersistenceMode, ParsedMembershipPackage, StoredMembershipPlan,
    DEFAULT_CATALOG_ORGANIZATION_ID, DEFAULT_CATALOG_TENANT_ID, POINTS_ASSET_CODE,
    POINTS_CURRENCY_CODE,
};
use crate::{
    default_billing_cycle_for_duration, is_valid_membership_billing_cycle,
    plan_audience_change_conflicts, validate_membership_seat_policy_update,
    AdminAllocateTeamSeatsCommand, AdminAssignTeamSeatCommand,
    AdminExpandTeamSubscriptionSeatsCommand, AdminExportTeamSeatsQuery,
    AdminGrantTeamSubscriptionCommand, AdminMembershipEntitlementItem, AdminMembershipFuture,
    AdminMembershipMemberItem, AdminMembershipPackageGroupItem, AdminMembershipPackageItem,
    AdminMembershipPlanItem, AdminMembershipProgramItem, AdminMembershipProgramTier,
    AdminMembershipQualificationItem, AdminMembershipStore, AdminMembershipSubject,
    AdminReconcileTeamSeatsCommand, AdminReleaseTeamSeatCommand, AdminTeamSeatExportResult,
    AdminTeamSeatItem, AdminTeamSeatOverview, AdminTeamSeatOverviewQuery,
    AdminTeamSubscriptionItem, AdminUpdateTeamSeatPolicyCommand, AllocateTeamSeatsCommand,
    AppMembershipBenefitItem, AppMembershipCommandFuture, AppMembershipDailyRewardResponse,
    AppMembershipDailyRewardStatusResponse, AppMembershipInfoResponse, AppMembershipListQuery,
    AppMembershipPackageGroupItem, AppMembershipPackageItem, AppMembershipPlanItem,
    AppMembershipPointsBalanceResponse, AppMembershipPointsHistoryItem,
    AppMembershipPointsHistoryQuery, AppMembershipPrivilegeUsageResponse, AppMembershipProgramItem,
    AppMembershipProgramTier, AppMembershipPurchaseOutcome, AppMembershipReadFuture,
    AppMembershipResult, AppMembershipStatusResponse, AppMembershipStore, AppMembershipSubject,
    AppMembershipTeamScope, AssignTeamSeatCommand, BindTeamSubscriptionCommand,
    ConsumeSubscriptionQuotaCommand, CouponSubscriptionFulfillmentOutcome,
    CreateAdminMembershipPackageCommand, CreateAdminMembershipPackageGroupCommand,
    CreateAdminMembershipPlanCommand, DeleteAdminMembershipPackageCommand,
    DeleteAdminMembershipPackageGroupCommand, DeleteAdminMembershipPlanCommand,
    ExportTeamSeatsQuery, FeatureAccessCheckOutcome, FeatureAccessCheckQuery,
    FulfillMembershipPurchaseCommand, FulfillMembershipPurchaseOutcome,
    FulfillPaidMembershipPurchaseCommand, GrantCouponSubscriptionCommand,
    ListAdminMembershipEntitlementsQuery, ListAdminMembershipMembersQuery,
    ListAdminMembershipPackageGroupsQuery, ListAdminMembershipPackagesQuery,
    ListAdminMembershipPlansQuery, ListAdminTeamSeatsQuery, ListAdminTeamSubscriptionsQuery,
    MembershipLifecycleSweepOutcome, MembershipProgramContact, MembershipTermDuration,
    RechargeSubscriptionQuotaCommand, ReconcileTeamSeatsCommand,
    RetrieveAdminMembershipMemberQuery, RevokeTeamSeatCommand, SubmitMembershipPurchaseCommand,
    SubscriptionQuotaConsumptionOutcome, SubscriptionQuotaRechargeFuture,
    SubscriptionQuotaRechargeOutcome, TeamSeatAssignment, TeamSeatExportResult, TeamSeatOverview,
    TeamSeatReconciliation, TeamSeatsQuery, TeamSubscriptionOverview, TeamSubscriptionQuery,
    UpdateAdminMembershipMemberStatusCommand, UpdateAdminMembershipPackageCommand,
    UpdateAdminMembershipPackageGroupCommand, UpdateAdminMembershipPlanCommand,
    UpdateAdminMembershipProgramCommand, UpdateTeamSeatPolicyCommand,
    AdminBulkReleaseTeamSeatsCommand, AdminTeamSeatAssignmentHistoryEntry,
    AdminTeamSeatBulkReleaseResult, AdminTeamSeatDetail, AdminTeamSeatDetailQuery,
    BulkReleaseTeamSeatsCommand, ListAdminTeamSeatAuditQuery, ListTeamSeatAuditQuery,
    TeamSeatAssignmentHistoryEntry, TeamSeatAuditEntry, TeamSeatBulkReleaseItem,
    TeamSeatBulkReleaseResult, TeamSeatChangeLogEntry, TeamSeatDetail, TeamSeatDetailQuery,
    TeamSeatSourceClaimHistory, MEMBERSHIP_PURCHASE_ACTION_ADD_SEATS,
};
use crate::{
    AddTeamSeatBlacklistCommand, AdminAddTeamSeatBlacklistCommand,
    AdminCreateTeamSeatPolicyCommand, AdminDeleteTeamSeatPolicyCommand,
    AdminRemoveTeamSeatBlacklistCommand, AdminTeamSeatBlacklistEntry, AdminTeamSeatBlacklistResult,
    AdminTeamSeatPolicy, AdminTeamSeatPolicyDeleteResult, AdminTeamSeatUnmetCandidate,
    AdminTriggerTeamSeatLoginCommand, AdminUpdateTeamSeatPolicyAllocationCommand,
    CreateTeamSeatPolicyCommand, DeleteTeamSeatPolicyCommand, ListAdminTeamSeatBlacklistQuery,
    ListAdminTeamSeatPoliciesQuery, ListAdminTeamSeatUnmetQuery, ListTeamSeatBlacklistQuery,
    ListTeamSeatPoliciesQuery, ListTeamSeatUnmetQuery, RemoveTeamSeatBlacklistCommand,
    TeamSeatBlacklistEntry, TeamSeatBlacklistResult, TeamSeatPolicy, TeamSeatPolicyDeleteResult,
    TeamSeatUnmetCandidate, TriggerTeamSeatLoginCommand, UpdateTeamSeatPolicyAllocationCommand,
};
use crate::enterprise_service_availability::{
    ensure_enterprise_service_available, resolve_enterprise_service_availability,
    service_availability_state, EnterpriseServiceAvailabilityPort,
};

/// Benefit code the personal token plan uses for subscription points.
const SUBSCRIPTION_POINTS_BENEFIT_CODE: &str = "daily_points";
/// Seeded `daily_points` benefit definition (`001_catalog.sql`). Team plans do
/// not declare this benefit statically: the per-seat amount lives on the package
/// (`seat_points_amount`) and varies by period, so fulfillment grants it
/// directly with the purchased seat count.
const SUBSCRIPTION_POINTS_BENEFIT_ID: &str = "benefit-daily-points";

const LOAD_MEMBERSHIP_PACKAGES_BASE: &str = r#"
SELECT
    CAST(p.external_id AS INTEGER) AS external_id,
    p.name,
    p.description,
    CAST(p.price_amount AS TEXT) AS price_amount,
    CAST(COALESCE(p.original_price_amount, '') AS TEXT) AS original_price_amount,
    CAST(COALESCE(p.point_amount, 0) AS INTEGER) AS point_amount,
    CAST(COALESCE(l.gift_quota_amount, 0) AS INTEGER) AS gift_quota_amount,
    CAST(p.duration_days AS INTEGER) AS duration_days,
    CAST(COALESCE(p.sort_weight, 0) AS INTEGER) AS sort_weight,
    CAST(COALESCE(p.recommended, 0) AS INTEGER) AS recommended,
    CAST(p.tags AS TEXT) AS tags_json,
    p.id AS package_storage_id,
    p.package_group_id AS package_group_storage_id,
    p.plan_id AS plan_storage_id,
    l.visible_on_storefront,
    p.audience AS package_audience,
    p.price_unit AS package_price_unit,
    CAST(COALESCE(p.seat_min, 1) AS INTEGER) AS seat_min,
    CAST(COALESCE(p.seat_max, 500) AS INTEGER) AS seat_max,
    CAST(COALESCE(p.seat_points_amount, 0) AS INTEGER) AS seat_points_amount,
    p.seat_credit_monthly_amount,
    p.seat_credit_policy_version,
    p.currency_code AS package_currency_code,
    CAST(ROUND(CAST(p.price_amount AS NUMERIC) * 100) AS BIGINT) AS price_minor,
    p.recurrence_cycle AS recurrence_cycle,
    p.sku_id,
    g.external_id AS group_external_id,
    g.name AS group_name,
    g.description AS group_description,
    CAST(COALESCE(g.sort_weight, 0) AS INTEGER) AS group_sort_weight,
    l.plan_no AS plan_no,
    l.name AS plan_name,
    COALESCE(l.audience, 'personal') AS audience,
    CAST(l.rank AS INTEGER) AS rank,
    p.category AS package_category
FROM membership_package p
JOIN membership_package_group g
    ON g.id = p.package_group_id
LEFT JOIN membership_plan l
    ON l.id = p.plan_id
WHERE (p.tenant_id = CAST($1 AS TEXT))
  AND (p.organization_id = CAST($2 AS TEXT) OR p.organization_id = '0')
  AND (g.tenant_id = CAST($1 AS TEXT))
  AND (g.organization_id = CAST($2 AS TEXT) OR g.organization_id = '0')
  AND p.status = 'active'
  AND g.status = 'active'
"#;

const LOAD_MEMBERSHIP_PACKAGE_BY_ID: &str = r#"
SELECT
    CAST(p.external_id AS INTEGER) AS external_id,
    p.name,
    p.description,
    CAST(p.price_amount AS TEXT) AS price_amount,
    CAST(COALESCE(p.original_price_amount, '') AS TEXT) AS original_price_amount,
    CAST(COALESCE(p.point_amount, 0) AS INTEGER) AS point_amount,
    CAST(COALESCE(l.gift_quota_amount, 0) AS INTEGER) AS gift_quota_amount,
    CAST(p.duration_days AS INTEGER) AS duration_days,
    CAST(COALESCE(p.sort_weight, 0) AS INTEGER) AS sort_weight,
    CAST(COALESCE(p.recommended, 0) AS INTEGER) AS recommended,
    CAST(p.tags AS TEXT) AS tags_json,
    p.id AS package_storage_id,
    p.package_group_id AS package_group_storage_id,
    p.plan_id AS plan_storage_id,
    l.visible_on_storefront,
    p.audience AS package_audience,
    p.price_unit AS package_price_unit,
    CAST(COALESCE(p.seat_min, 1) AS INTEGER) AS seat_min,
    CAST(COALESCE(p.seat_max, 500) AS INTEGER) AS seat_max,
    CAST(COALESCE(p.seat_points_amount, 0) AS INTEGER) AS seat_points_amount,
    p.seat_credit_monthly_amount,
    p.seat_credit_policy_version,
    p.currency_code AS package_currency_code,
    CAST(ROUND(CAST(p.price_amount AS NUMERIC) * 100) AS BIGINT) AS price_minor,
    p.recurrence_cycle AS recurrence_cycle,
    p.sku_id,
    g.external_id AS group_external_id,
    g.name AS group_name,
    g.description AS group_description,
    CAST(COALESCE(g.sort_weight, 0) AS INTEGER) AS group_sort_weight,
    l.plan_no AS plan_no,
    l.name AS plan_name,
    COALESCE(l.audience, 'personal') AS audience,
    l.visible_on_storefront,
    CAST(l.rank AS INTEGER) AS rank,
    p.category AS package_category
FROM membership_package p
JOIN membership_package_group g
    ON g.id = p.package_group_id
LEFT JOIN membership_plan l
    ON l.id = p.plan_id
WHERE (p.tenant_id = CAST($1 AS TEXT) OR p.tenant_id = CAST($4 AS TEXT))
  AND (p.organization_id = CAST($2 AS TEXT) OR p.organization_id = '0' OR p.organization_id = CAST($5 AS TEXT))
  AND (g.tenant_id = CAST($1 AS TEXT) OR g.tenant_id = CAST($4 AS TEXT))
  AND (g.organization_id = CAST($2 AS TEXT) OR g.organization_id = '0' OR g.organization_id = CAST($5 AS TEXT))
  AND p.external_id = $3
  AND p.status = 'active'
  AND g.status = 'active'
ORDER BY
    CASE
        WHEN p.tenant_id = CAST($1 AS TEXT) AND p.organization_id = CAST($2 AS TEXT) THEN 0
        WHEN p.tenant_id = CAST($1 AS TEXT) THEN 1
        WHEN p.tenant_id = CAST($4 AS TEXT) AND p.organization_id = CAST($5 AS TEXT) THEN 2
        WHEN p.tenant_id = CAST($4 AS TEXT) THEN 3
        ELSE 4
    END,
    p.id
LIMIT 1
"#;

const LOAD_MEMBERSHIP_PLAN_BY_RANK: &str = r#"
SELECT
    p.id,
    p.plan_no AS plan_no,
    p.name,
    CAST(p.rank AS INTEGER) AS rank,
    CAST(p.created_at AS TEXT) AS created_at,
    p.description,
    p.category AS category,
    p.audience AS audience,
    CAST(COALESCE(p.gift_quota_amount, 0) AS INTEGER) AS gift_quota_amount,
    CAST(COALESCE(p.max_members, 0) AS INTEGER) AS max_members,
    b.id AS plan_benefit_id,
    b.benefit_code,
    CAST(b.grant_quantity AS TEXT) AS grant_quantity,
    b.usage_policy,
    d.name AS benefit_name,
    d.benefit_type,
    d.description AS benefit_description,
    q.qualification_code,
    q.sort_weight AS qualification_sort_weight,
    qd.name AS qualification_name,
    qd.qualification_type AS qualification_type,
    qd.description AS qualification_description,
    q.status AS qualification_status
FROM membership_plan p
LEFT JOIN membership_plan_version v
    ON v.plan_id = p.id
   AND v.tenant_id = p.tenant_id
   AND v.lifecycle_status = 'published'
LEFT JOIN membership_plan_benefit b
    ON b.plan_version_id = v.id
   AND b.tenant_id = p.tenant_id
   AND b.status = 'active'
LEFT JOIN membership_benefit_definition d
    ON d.id = b.benefit_id
   AND d.tenant_id = b.tenant_id
LEFT JOIN membership_plan_qualification q
    ON q.plan_version_id = v.id
   AND q.tenant_id = p.tenant_id
   AND q.status = 'active'
LEFT JOIN membership_qualification_definition qd
    ON qd.id = q.qualification_id
   AND qd.tenant_id = q.tenant_id
WHERE (p.tenant_id = CAST($1 AS TEXT))
  AND (p.organization_id = CAST($2 AS TEXT) OR p.organization_id = '0')
  AND p.status = 'active'
  AND CAST(p.rank AS INTEGER) = $3
ORDER BY b.sort_weight ASC, b.id ASC, q.sort_weight ASC, q.qualification_code ASC
"#;

const LOAD_MEMBERSHIP_PLAN_BY_STORAGE_ID: &str = r#"
SELECT
    p.id,
    p.plan_no AS plan_no,
    p.name,
    CAST(p.rank AS INTEGER) AS rank,
    CAST(p.created_at AS TEXT) AS created_at,
    p.description,
    p.category AS category,
    p.audience AS audience,
    CAST(COALESCE(p.gift_quota_amount, 0) AS INTEGER) AS gift_quota_amount,
    CAST(COALESCE(p.max_members, 0) AS INTEGER) AS max_members,
    b.id AS plan_benefit_id,
    b.benefit_code,
    CAST(b.grant_quantity AS TEXT) AS grant_quantity,
    b.usage_policy,
    d.name AS benefit_name,
    d.benefit_type,
    d.description AS benefit_description,
    q.qualification_code,
    q.sort_weight AS qualification_sort_weight,
    qd.name AS qualification_name,
    qd.qualification_type AS qualification_type,
    qd.description AS qualification_description,
    q.status AS qualification_status
FROM membership_plan p
LEFT JOIN membership_plan_version v
    ON v.plan_id = p.id
   AND v.tenant_id = p.tenant_id
   AND v.lifecycle_status = 'published'
LEFT JOIN membership_plan_benefit b
    ON b.plan_version_id = v.id
   AND b.tenant_id = p.tenant_id
   AND b.status = 'active'
LEFT JOIN membership_benefit_definition d
    ON d.id = b.benefit_id
   AND d.tenant_id = b.tenant_id
LEFT JOIN membership_plan_qualification q
    ON q.plan_version_id = v.id
   AND q.tenant_id = p.tenant_id
   AND q.status = 'active'
LEFT JOIN membership_qualification_definition qd
    ON qd.id = q.qualification_id
   AND qd.tenant_id = q.tenant_id
WHERE p.id = $1
  AND p.status = 'active'
ORDER BY b.sort_weight ASC, b.id ASC, q.sort_weight ASC, q.qualification_code ASC
"#;

const LOAD_MEMBERSHIP: &str = r#"
SELECT
    m.id AS membership_id,
    m.plan_id AS plan_storage_id,
    m.status,
    CAST(m.starts_at AS TEXT) AS starts_at,
    CAST(m.expires_at AS TEXT) AS expires_at,
    l.plan_no AS plan_no,
    l.name AS plan_name,
    CAST(l.rank AS INTEGER) AS rank,
    CAST(COALESCE(pkg.price_amount, '0') AS TEXT) AS total_spent
FROM membership_subscription m
LEFT JOIN membership_plan l
    ON l.id = m.plan_id
LEFT JOIN membership_package pkg
    ON pkg.id = m.package_id
WHERE m.tenant_id = CAST($1 AS TEXT)
  AND m.organization_id = CAST($2 AS TEXT)
  AND m.subject_type = 'user'
  AND m.subject_id = CAST($3 AS TEXT)
  AND COALESCE(l.audience, 'personal') NOT IN ('angel', 'board')
ORDER BY m.created_at DESC, m.id DESC
LIMIT 1
"#;

/// Audience-scoped current-membership lookup used only by purchase validation.
///
/// `LOAD_MEMBERSHIP` is the compute-membership projection and deliberately
/// excludes the angel audience. Renew/upgrade still need to find the caller's
/// angel subscription when the target package is an angel plan, so this query
/// keeps the same ordering but narrows to the target audience.
const LOAD_MEMBERSHIP_FOR_AUDIENCE: &str = r#"
SELECT
    m.id AS membership_id,
    m.plan_id AS plan_storage_id,
    m.status,
    CAST(m.starts_at AS TEXT) AS starts_at,
    CAST(m.expires_at AS TEXT) AS expires_at,
    l.plan_no AS plan_no,
    l.name AS plan_name,
    COALESCE(l.audience, 'personal') AS audience,
    CAST(l.rank AS INTEGER) AS rank,
    CAST(COALESCE(pkg.price_amount, '0') AS TEXT) AS total_spent
FROM membership_subscription m
LEFT JOIN membership_plan l
    ON l.id = m.plan_id
LEFT JOIN membership_package pkg
    ON pkg.id = m.package_id
WHERE m.tenant_id = CAST($1 AS TEXT)
  AND m.organization_id = CAST($2 AS TEXT)
  AND m.subject_type = 'user'
  AND m.subject_id = CAST($3 AS TEXT)
  AND COALESCE(l.audience, 'personal') = $4
ORDER BY m.created_at DESC, m.id DESC
LIMIT 1
"#;

/// Team subscriptions are organization-subject rows, so purchase validation
/// for the team audience must look them up by organization subject — the
/// user-scoped query above can never find them, which made every team
/// renew/upgrade fail validation after payment.
const LOAD_TEAM_MEMBERSHIP_FOR_VALIDATION: &str = r#"
SELECT
    m.id AS membership_id,
    m.plan_id AS plan_storage_id,
    m.status,
    CAST(m.starts_at AS TEXT) AS starts_at,
    CAST(m.expires_at AS TEXT) AS expires_at,
    l.plan_no AS plan_no,
    l.name AS plan_name,
    COALESCE(l.audience, 'personal') AS audience,
    CAST(l.rank AS INTEGER) AS rank,
    CAST(COALESCE(pkg.price_amount, '0') AS TEXT) AS total_spent,
    CAST(COALESCE(m.seats_used, 0) AS INTEGER) AS seats_used,
    CAST(COALESCE(m.seats_purchased, 0) AS INTEGER) AS seats_purchased,
    COALESCE(m.seat_policy, 'strict') AS seat_policy
FROM membership_subscription m
LEFT JOIN membership_plan l
    ON l.id = m.plan_id
LEFT JOIN membership_package pkg
    ON pkg.id = m.package_id
WHERE m.tenant_id = CAST($1 AS TEXT)
  AND m.subject_type = 'organization'
  AND m.organization_binding_status = 'bound'
  AND (m.subject_id = CAST($2 AS TEXT) OR m.organization_id = CAST($3 AS TEXT))
  AND m.status IN ('pending_activation', 'active', 'grace_period')
  AND COALESCE(l.audience, 'personal') = 'team'
ORDER BY m.expires_at DESC, m.created_at DESC, m.id DESC
LIMIT 1
"#;

/// Team renewal/upgrade validation lookup that also finds a finally-expired
/// subscription. A paid team order created while the term was active may be
/// paid after the grace deadline and the expiry sweep; that payment is the
/// restoration path, so it must resolve the same subscription (and its
/// retained suspended seats) instead of failing validation or opening a
/// parallel term. Only `renew`/`upgrade` use this lookup — a fresh `purchase`
/// keeps the active-term lookup above and can still start a new subscription
/// for an organization whose old term has ended.
const LOAD_TEAM_MEMBERSHIP_FOR_RENEWAL: &str = r#"
SELECT
    m.id AS membership_id,
    m.plan_id AS plan_storage_id,
    m.status,
    CAST(m.starts_at AS TEXT) AS starts_at,
    CAST(m.expires_at AS TEXT) AS expires_at,
    l.plan_no AS plan_no,
    l.name AS plan_name,
    COALESCE(l.audience, 'personal') AS audience,
    CAST(l.rank AS INTEGER) AS rank,
    CAST(COALESCE(pkg.price_amount, '0') AS TEXT) AS total_spent,
    CAST(COALESCE(m.seats_used, 0) AS INTEGER) AS seats_used,
    CAST(COALESCE(m.seats_purchased, 0) AS INTEGER) AS seats_purchased,
    COALESCE(m.seat_policy, 'strict') AS seat_policy
FROM membership_subscription m
LEFT JOIN membership_plan l
    ON l.id = m.plan_id
LEFT JOIN membership_package pkg
    ON pkg.id = m.package_id
WHERE m.tenant_id = CAST($1 AS TEXT)
  AND m.subject_type = 'organization'
  AND m.organization_binding_status = 'bound'
  AND (m.subject_id = CAST($2 AS TEXT) OR m.organization_id = CAST($3 AS TEXT))
  AND m.status IN ('pending_activation', 'active', 'grace_period', 'expired')
  AND COALESCE(l.audience, 'personal') = 'team'
ORDER BY m.expires_at DESC, m.created_at DESC, m.id DESC
LIMIT 1
"#;

const LOAD_POINTS_BALANCE: &str = r#"
SELECT
    CAST(available_amount AS TEXT) AS available_amount,
    CAST(frozen_amount AS TEXT) AS frozen_amount
FROM membership_points_account
WHERE tenant_id = CAST($1 AS BIGINT)
  AND organization_id = CAST($2 AS BIGINT)
  AND owner_type = 'USER'
  AND owner_id = CAST($3 AS BIGINT)
  AND asset_code = $4
  AND (currency_code = $5 OR currency_code IS NULL)
  AND status = 1
ORDER BY updated_at DESC, id DESC
LIMIT 1
"#;

const LOAD_POINTS_HISTORY: &str = r#"
SELECT
    CAST(id AS TEXT) AS id,
    direction,
    CAST(amount AS TEXT) AS amount,
    CAST(balance_after AS TEXT) AS balance_after,
    business_type,
    source_type,
    remark,
    CAST(created_at AS TEXT) AS created_at
FROM membership_points_ledger
WHERE tenant_id = CAST($1 AS BIGINT)
  AND organization_id = CAST($2 AS BIGINT)
  AND owner_type = 'USER'
  AND owner_id = CAST($3 AS BIGINT)
  AND asset_code = $4
ORDER BY created_at DESC, id DESC
LIMIT $5 OFFSET $6
"#;

const LOAD_POINTS_HISTORY_CURSOR: &str = r#"
SELECT
    CAST(id AS TEXT) AS id,
    direction,
    CAST(amount AS TEXT) AS amount,
    CAST(balance_after AS TEXT) AS balance_after,
    business_type,
    source_type,
    remark,
    CAST(created_at AS TEXT) AS created_at
FROM membership_points_ledger
WHERE tenant_id = CAST($1 AS BIGINT)
  AND organization_id = CAST($2 AS BIGINT)
  AND owner_type = 'USER'
  AND owner_id = CAST($3 AS BIGINT)
  AND asset_code = $4
  -- The page is ordered newest-first on (created_at, id), so resume strictly
  -- after the cursor row's full ordering tuple. Resolving the cursor row in
  -- SQL keeps the cursor opaque (it carries only the ledger id).
  AND (
    created_at < (
      SELECT c.created_at
      FROM membership_points_ledger c
      WHERE c.id = CAST($5 AS BIGINT)
        AND c.tenant_id = CAST($1 AS BIGINT)
        AND c.organization_id = CAST($2 AS BIGINT)
        AND c.owner_type = 'USER'
        AND c.owner_id = CAST($3 AS BIGINT)
        AND c.asset_code = $4
    )
    OR (
      created_at = (
        SELECT c.created_at
        FROM membership_points_ledger c
        WHERE c.id = CAST($5 AS BIGINT)
          AND c.tenant_id = CAST($1 AS BIGINT)
          AND c.organization_id = CAST($2 AS BIGINT)
          AND c.owner_type = 'USER'
          AND c.owner_id = CAST($3 AS BIGINT)
          AND c.asset_code = $4
      )
      AND id < CAST($5 AS BIGINT)
    )
  )
  ORDER BY created_at DESC, id DESC
  LIMIT $6
"#;

#[derive(Clone)]
pub struct PostgresCommerceMembershipStore {
    pub(crate) pool: PgPool,
    /// IAM-owned organization directory, consumed in-process on the same pool.
    organization_directory: Arc<dyn IamOrganizationDirectory>,
    /// Account-owned enterprise service availability for new seat occupancy.
    service_availability: Option<Arc<dyn EnterpriseServiceAvailabilityPort>>,
    /// Account-owned Token Bank lot port used to settle the team-Credit
    /// obligation an operator grant has just persisted before the grant
    /// response lets the operator allocate a seat.
    team_credit_lot_port: Option<Arc<dyn AccountTokenBankLotPort>>,
}

impl std::fmt::Debug for PostgresCommerceMembershipStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PostgresCommerceMembershipStore")
            .finish_non_exhaustive()
    }
}

impl PostgresCommerceMembershipStore {
    pub fn new(pool: PgPool) -> Self {
        let organization_directory: Arc<dyn IamOrganizationDirectory> =
            Arc::new(SqlxIamOrganizationDirectory::new(pool.clone()));
        Self {
            pool,
            organization_directory,
            service_availability: None,
            team_credit_lot_port: None,
        }
    }

    /// Build the store with an explicit IAM organization directory.
    ///
    /// Test seam: a fake directory replaces the sqlx implementation without a
    /// database. Production wiring keeps using
    /// [`PostgresCommerceMembershipStore::new`], which owns one shared pool.
    pub fn with_organization_directory(
        pool: PgPool,
        organization_directory: Arc<dyn IamOrganizationDirectory>,
    ) -> Self {
        Self {
            pool,
            organization_directory,
            service_availability: None,
            team_credit_lot_port: None,
        }
    }

    /// Wire the account-owned service availability port.
    ///
    /// An unwired store keeps the legacy behavior for existing tests and
    /// non-production callers. Production membership composition wires
    /// [`crate::AccountEnterpriseServiceAvailability`] here so new seat
    /// occupancy is refused when the organization has neither usable Token
    /// Bank Credits nor an explicit BYOK account policy.
    pub fn with_enterprise_service_availability(
        mut self,
        service_availability: Arc<dyn EnterpriseServiceAvailabilityPort>,
    ) -> Self {
        self.service_availability = Some(service_availability);
        self
    }

    /// Wire the account-owned Token Bank lot port.
    ///
    /// When present, an operator team-subscription grant settles its current
    /// monthly team-Credit obligation through this port before returning, so
    /// the subscription's Credits are usable for the next seat allocation
    /// instead of waiting for the periodic lifecycle sweep. An unwired store
    /// keeps the sweep-only behavior for existing tests and legacy callers.
    pub fn with_team_credit_lot_port(
        mut self,
        team_credit_lot_port: Arc<dyn AccountTokenBankLotPort>,
    ) -> Self {
        self.team_credit_lot_port = Some(team_credit_lot_port);
        self
    }

    pub fn load_info<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
    ) -> AppMembershipReadFuture<'a, AppMembershipInfoResponse> {
        <Self as AppMembershipStore>::load_info(self, subject)
    }

    pub fn load_status<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
    ) -> AppMembershipReadFuture<'a, AppMembershipStatusResponse> {
        <Self as AppMembershipStore>::load_status(self, subject)
    }

    pub fn load_plans<'a>(
        &'a self,
        catalog_subject: Option<AppMembershipSubject>,
        query: AppMembershipListQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<AppMembershipPlanItem>> {
        <Self as AppMembershipStore>::load_plans(self, catalog_subject, query)
    }

    pub fn load_benefits<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
        plan_id: Option<i64>,
        query: AppMembershipListQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<AppMembershipBenefitItem>> {
        <Self as AppMembershipStore>::load_benefits(self, subject, plan_id, query)
    }

    pub fn load_packages<'a>(
        &'a self,
        catalog_subject: Option<AppMembershipSubject>,
        package_group_id: Option<i64>,
        plan_id: Option<i64>,
        query: AppMembershipListQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<AppMembershipPackageItem>> {
        <Self as AppMembershipStore>::load_packages(
            self,
            catalog_subject,
            package_group_id,
            plan_id,
            query,
        )
    }

    pub fn load_package<'a>(
        &'a self,
        catalog_subject: Option<AppMembershipSubject>,
        package_id: i64,
        audience: String,
    ) -> AppMembershipReadFuture<'a, Option<AppMembershipPackageItem>> {
        <Self as AppMembershipStore>::load_package(self, catalog_subject, package_id, audience)
    }

    pub fn load_package_groups<'a>(
        &'a self,
        catalog_subject: Option<AppMembershipSubject>,
        plan_id: Option<i64>,
        recommended_only: bool,
        query: AppMembershipListQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<AppMembershipPackageGroupItem>> {
        <Self as AppMembershipStore>::load_package_groups(
            self,
            catalog_subject,
            plan_id,
            recommended_only,
            query,
        )
    }

    pub fn load_package_group<'a>(
        &'a self,
        catalog_subject: Option<AppMembershipSubject>,
        package_group_id: i64,
        audience: String,
    ) -> AppMembershipReadFuture<'a, Option<AppMembershipPackageGroupItem>> {
        <Self as AppMembershipStore>::load_package_group(
            self,
            catalog_subject,
            package_group_id,
            audience,
        )
    }

    pub fn load_points_balance<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
    ) -> AppMembershipReadFuture<'a, AppMembershipPointsBalanceResponse> {
        <Self as AppMembershipStore>::load_points_balance(self, subject)
    }

    pub fn load_points_history<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
        query: AppMembershipPointsHistoryQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<AppMembershipPointsHistoryItem>> {
        <Self as AppMembershipStore>::load_points_history(self, subject, query)
    }

    pub fn load_daily_reward_status<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
    ) -> AppMembershipReadFuture<'a, AppMembershipDailyRewardStatusResponse> {
        <Self as AppMembershipStore>::load_daily_reward_status(self, subject)
    }

    pub fn claim_daily_reward<'a>(
        &'a self,
        subject: AppMembershipSubject,
        requested_at: String,
    ) -> AppMembershipReadFuture<'a, AppMembershipDailyRewardResponse> {
        <Self as AppMembershipStore>::claim_daily_reward(self, subject, requested_at)
    }

    pub fn load_privilege_usage<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
    ) -> AppMembershipReadFuture<'a, AppMembershipPrivilegeUsageResponse> {
        <Self as AppMembershipStore>::load_privilege_usage(self, subject)
    }

    pub fn submit_purchase<'a>(
        &'a self,
        command: SubmitMembershipPurchaseCommand,
    ) -> AppMembershipCommandFuture<'a> {
        <Self as AppMembershipStore>::submit_purchase(self, command)
    }

    /// Trusted system reconciliation sweep over effective team subscriptions
    /// that own at least one active department seat policy.
    ///
    /// This is intentionally not part of [`AppMembershipStore`] or
    /// [`AdminMembershipStore`]: the lifecycle worker is an in-process system
    /// actor and needs no end-user authorization. Each subscription is
    /// evaluated in its own transaction under the normal per-subscription
    /// advisory lock, with the store's IAM-owned organization directory. A
    /// repeated sweep is idempotent; per-subscription failures are returned as
    /// redacted context in the outcome so the caller can log them and continue.
    pub async fn reconcile_system_team_seats(
        &self,
    ) -> AppMembershipResult<crate::SystemTeamSeatReconcileOutcome> {
        crate::team_seat_claims::reconcile_system_team_seats(
            &self.pool,
            self.organization_directory.as_ref(),
        )
        .await
    }

    /// Trusted system/self login trigger for the authenticated team member.
    ///
    /// Used in-process by CloudRouter after it has authenticated the request
    /// and resolved the organization billing subject. It requires no manager
    /// capability and accepts no target-user selector: it can only allocate a
    /// DEPT_LOGIN grant for the named authenticated user from an active
    /// `login` policy covering that user. See
    /// [`SystemTeamSeatLoginCommand`] for the verified-context contract.
    pub async fn trigger_system_team_seat_login(
        &self,
        command: crate::SystemTeamSeatLoginCommand,
    ) -> AppMembershipResult<TeamSeatAssignment> {
        crate::team_seat_claims::trigger_system_team_seat_login(
            &self.pool,
            self.organization_directory.as_ref(),
            self.service_availability.as_deref(),
            command,
        )
        .await
    }
}

impl AppMembershipStore for PostgresCommerceMembershipStore {
    fn load_info<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
    ) -> AppMembershipReadFuture<'a, AppMembershipInfoResponse> {
        Box::pin(async move { load_info(&self.pool, subject).await })
    }

    fn load_status<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
    ) -> AppMembershipReadFuture<'a, AppMembershipStatusResponse> {
        Box::pin(async move { load_status(&self.pool, subject).await })
    }

    fn load_plans<'a>(
        &'a self,
        catalog_subject: Option<AppMembershipSubject>,
        query: AppMembershipListQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<AppMembershipPlanItem>> {
        Box::pin(async move {
            let (tenant_id, organization_id) = resolve_catalog_scope(catalog_subject);
            load_plans_page(&self.pool, tenant_id, organization_id, query).await
        })
    }

    fn load_benefits<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
        plan_id: Option<i64>,
        query: AppMembershipListQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<AppMembershipBenefitItem>> {
        Box::pin(async move { load_benefits_page(&self.pool, subject, plan_id, query).await })
    }

    fn load_packages<'a>(
        &'a self,
        catalog_subject: Option<AppMembershipSubject>,
        package_group_id: Option<i64>,
        plan_id: Option<i64>,
        query: AppMembershipListQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<AppMembershipPackageItem>> {
        Box::pin(async move {
            let (tenant_id, organization_id) = resolve_catalog_scope(catalog_subject);
            load_package_rows(
                &self.pool,
                tenant_id,
                organization_id,
                package_group_id,
                plan_id,
                query,
                false,
            )
            .await
        })
    }

    fn load_package<'a>(
        &'a self,
        catalog_subject: Option<AppMembershipSubject>,
        package_id: i64,
        audience: String,
    ) -> AppMembershipReadFuture<'a, Option<AppMembershipPackageItem>> {
        Box::pin(async move {
            let (tenant_id, organization_id) = resolve_catalog_scope(catalog_subject);
            load_package_by_id(
                &self.pool,
                tenant_id,
                organization_id,
                package_id,
                &audience,
            )
            .await
        })
    }

    fn load_package_groups<'a>(
        &'a self,
        catalog_subject: Option<AppMembershipSubject>,
        plan_id: Option<i64>,
        recommended_only: bool,
        query: AppMembershipListQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<AppMembershipPackageGroupItem>> {
        Box::pin(async move {
            let (tenant_id, organization_id) = resolve_catalog_scope(catalog_subject);
            load_package_groups_page(
                &self.pool,
                tenant_id,
                organization_id,
                plan_id,
                recommended_only,
                query,
            )
            .await
        })
    }

    fn load_package_group<'a>(
        &'a self,
        catalog_subject: Option<AppMembershipSubject>,
        package_group_id: i64,
        audience: String,
    ) -> AppMembershipReadFuture<'a, Option<AppMembershipPackageGroupItem>> {
        Box::pin(async move {
            let (tenant_id, organization_id) = resolve_catalog_scope(catalog_subject);
            load_package_group_by_id(
                &self.pool,
                tenant_id,
                organization_id,
                package_group_id,
                &audience,
            )
            .await
        })
    }

    fn load_membership_program<'a>(
        &'a self,
        catalog_subject: AppMembershipSubject,
        audience: String,
    ) -> AppMembershipReadFuture<'a, AppMembershipProgramItem> {
        Box::pin(
            async move { load_membership_program(&self.pool, catalog_subject, audience).await },
        )
    }

    fn load_points_balance<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
    ) -> AppMembershipReadFuture<'a, AppMembershipPointsBalanceResponse> {
        Box::pin(async move { load_points_balance(&self.pool, subject).await })
    }

    fn load_points_history<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
        query: AppMembershipPointsHistoryQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<AppMembershipPointsHistoryItem>> {
        Box::pin(async move { load_points_history(&self.pool, subject, query).await })
    }

    fn load_daily_reward_status<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
    ) -> AppMembershipReadFuture<'a, AppMembershipDailyRewardStatusResponse> {
        Box::pin(async move {
            let Some(subject) = subject else {
                return Ok(AppMembershipDailyRewardStatusResponse {
                    can_claim: false,
                    claimed_today: false,
                    consecutive_days: 0,
                    total_days: 0,
                });
            };
            load_daily_reward_status_postgres(&self.pool, subject).await
        })
    }

    fn claim_daily_reward<'a>(
        &'a self,
        subject: AppMembershipSubject,
        requested_at: String,
    ) -> AppMembershipReadFuture<'a, AppMembershipDailyRewardResponse> {
        Box::pin(
            async move { claim_daily_reward_postgres(&self.pool, subject, requested_at).await },
        )
    }

    fn load_privilege_usage<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
    ) -> AppMembershipReadFuture<'a, AppMembershipPrivilegeUsageResponse> {
        Box::pin(async move {
            let benefits = load_benefits_page(
                &self.pool,
                subject,
                None,
                AppMembershipListQuery {
                    page_size: Some(200),
                    ..Default::default()
                },
            )
            .await?
            .items;
            let mut usage = privilege_usage_from_benefits(&benefits);
            if let Some(subject) = subject {
                if let Ok(actual) = load_privilege_usage_postgres(&self.pool, subject).await {
                    usage.speed_up_used = actual.speed_up_used;
                    usage.priority_queue_used = actual.priority_queue_used;
                    usage.exclusive_model_used = actual.exclusive_model_used;
                }
                if let Ok(entitlement) =
                    load_membership_entitlement_account_usage_postgres(&self.pool, subject).await
                {
                    usage.speed_up_used = usage.speed_up_used.max(entitlement.speed_up_used);
                    usage.priority_queue_used = usage
                        .priority_queue_used
                        .max(entitlement.priority_queue_used);
                    usage.exclusive_model_used = usage
                        .exclusive_model_used
                        .max(entitlement.exclusive_model_used);
                }
            }
            Ok(usage)
        })
    }

    fn consume_speed_up<'a>(
        &'a self,
        subject: AppMembershipSubject,
        requested_at: String,
    ) -> AppMembershipReadFuture<'a, SdkWorkCommandData> {
        Box::pin(async move { consume_speed_up(&self.pool, subject, requested_at).await })
    }

    fn submit_purchase<'a>(
        &'a self,
        command: SubmitMembershipPurchaseCommand,
    ) -> AppMembershipCommandFuture<'a> {
        Box::pin(async move { submit_purchase(&self.pool, command).await })
    }

    fn fulfill_purchase<'a>(
        &'a self,
        command: FulfillMembershipPurchaseCommand,
    ) -> crate::AppMembershipFulfillmentFuture<'a> {
        Box::pin(async move {
            fulfill_purchase_by_order(&self.pool, self.organization_directory.as_ref(), command)
                .await
        })
    }

    fn fulfill_paid_purchase<'a>(
        &'a self,
        command: FulfillPaidMembershipPurchaseCommand,
    ) -> crate::AppMembershipFulfillmentFuture<'a> {
        Box::pin(async move {
            fulfill_paid_purchase_by_order(
                &self.pool,
                self.organization_directory.as_ref(),
                command,
            )
            .await
        })
    }

    fn grant_coupon_subscription<'a>(
        &'a self,
        command: GrantCouponSubscriptionCommand,
    ) -> crate::CouponSubscriptionFulfillmentFuture<'a> {
        Box::pin(async move {
            grant_coupon_subscription(&self.pool, self.organization_directory.as_ref(), command)
                .await
        })
    }

    fn consume_subscription_quota<'a>(
        &'a self,
        command: ConsumeSubscriptionQuotaCommand,
    ) -> crate::SubscriptionQuotaConsumptionFuture<'a> {
        Box::pin(async move { consume_subscription_quota(&self.pool, command).await })
    }

    fn recharge_subscription_quota<'a>(
        &'a self,
        command: RechargeSubscriptionQuotaCommand,
    ) -> SubscriptionQuotaRechargeFuture<'a> {
        Box::pin(async move { recharge_subscription_quota(&self.pool, command).await })
    }

    fn expire_due_memberships<'a>(
        &'a self,
    ) -> AppMembershipReadFuture<'a, MembershipLifecycleSweepOutcome> {
        Box::pin(async move { expire_due_memberships(&self.pool).await })
    }

    fn check_feature_access<'a>(
        &'a self,
        query: FeatureAccessCheckQuery,
    ) -> AppMembershipReadFuture<'a, FeatureAccessCheckOutcome> {
        Box::pin(async move { check_feature_access(&self.pool, query).await })
    }

    fn load_team_subscription<'a>(
        &'a self,
        query: TeamSubscriptionQuery,
    ) -> AppMembershipReadFuture<'a, TeamSubscriptionOverview> {
        Box::pin(async move {
            if is_team_organization_scope(&query.scope.organization_id) {
                require_full_organization_team_seat_scope(
                    self.organization_directory.as_ref(),
                    &query.scope,
                    organization_capability::TEAM_SEAT_READ,
                )
                .await?;
            }
            load_team_subscription(&self.pool, self.service_availability.as_deref(), query).await
        })
    }

    fn load_team_seat_overview<'a>(
        &'a self,
        query: TeamSubscriptionQuery,
    ) -> AppMembershipReadFuture<'a, TeamSeatOverview> {
        Box::pin(async move {
            load_team_seat_overview(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                query,
            )
            .await
        })
    }

    fn export_team_seats<'a>(
        &'a self,
        query: ExportTeamSeatsQuery,
    ) -> AppMembershipReadFuture<'a, TeamSeatExportResult> {
        Box::pin(async move {
            export_team_seats(&self.pool, self.organization_directory.as_ref(), query).await
        })
    }

    fn load_team_seats<'a>(
        &'a self,
        query: TeamSeatsQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<TeamSeatAssignment>> {
        Box::pin(async move {
            load_team_seats(&self.pool, self.organization_directory.as_ref(), query).await
        })
    }

    fn load_team_seat_detail<'a>(
        &'a self,
        query: TeamSeatDetailQuery,
    ) -> AppMembershipReadFuture<'a, TeamSeatDetail> {
        Box::pin(async move {
            load_team_seat_detail(&self.pool, self.organization_directory.as_ref(), query).await
        })
    }

    fn bulk_release_team_seats<'a>(
        &'a self,
        command: BulkReleaseTeamSeatsCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatBulkReleaseResult> {
        Box::pin(async move {
            bulk_release_team_seats(&self.pool, self.organization_directory.as_ref(), command).await
        })
    }

    fn list_team_seat_audit<'a>(
        &'a self,
        query: ListTeamSeatAuditQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<TeamSeatAuditEntry>> {
        Box::pin(async move {
            list_team_seat_audit(&self.pool, self.organization_directory.as_ref(), query).await
        })
    }

    fn assign_team_seat<'a>(
        &'a self,
        command: AssignTeamSeatCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatAssignment> {
        Box::pin(async move {
            assign_team_seat(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                command,
            )
            .await
        })
    }

    fn revoke_team_seat<'a>(
        &'a self,
        command: RevokeTeamSeatCommand,
    ) -> AppMembershipReadFuture<'a, ()> {
        Box::pin(async move {
            revoke_team_seat(&self.pool, self.organization_directory.as_ref(), command).await
        })
    }

    fn update_team_seat_policy<'a>(
        &'a self,
        command: UpdateTeamSeatPolicyCommand,
    ) -> AppMembershipReadFuture<'a, TeamSubscriptionOverview> {
        Box::pin(async move {
            update_team_seat_policy(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                command,
            )
            .await
        })
    }

    fn reconcile_team_seats<'a>(
        &'a self,
        command: ReconcileTeamSeatsCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatReconciliation> {
        Box::pin(async move {
            reconcile_team_seats(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                command,
            )
            .await
        })
    }

    fn allocate_team_seats<'a>(
        &'a self,
        command: AllocateTeamSeatsCommand,
    ) -> AppMembershipReadFuture<'a, Vec<TeamSeatAssignment>> {
        Box::pin(async move {
            allocate_team_seats(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                command,
            )
            .await
        })
    }

    fn bind_team_subscription<'a>(
        &'a self,
        command: BindTeamSubscriptionCommand,
    ) -> AppMembershipReadFuture<'a, TeamSubscriptionOverview> {
        Box::pin(async move {
            bind_team_subscription(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                command,
            )
            .await
        })
    }

    fn shrink_team_subscription<'a>(
        &'a self,
        command: crate::TeamSubscriptionShrinkCommand,
    ) -> AppMembershipReadFuture<'a, crate::TeamSubscriptionShrinkOutcome> {
        Box::pin(async move {
            crate::team_shrink::shrink_team_subscription(
                &self.pool,
                self.organization_directory.as_ref(),
                command,
            )
            .await
        })
    }

    fn list_team_seat_policies<'a>(
        &'a self,
        query: ListTeamSeatPoliciesQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<TeamSeatPolicy>> {
        Box::pin(async move {
            crate::team_seat_claims::list_team_seat_policies(
                &self.pool,
                self.organization_directory.as_ref(),
                query,
            )
            .await
        })
    }

    fn create_team_seat_policy<'a>(
        &'a self,
        command: CreateTeamSeatPolicyCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatPolicy> {
        Box::pin(async move {
            crate::team_seat_claims::create_team_seat_policy(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                command,
            )
            .await
        })
    }

    fn update_team_seat_policy_allocation<'a>(
        &'a self,
        command: UpdateTeamSeatPolicyAllocationCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatPolicy> {
        Box::pin(async move {
            crate::team_seat_claims::update_team_seat_policy_allocation(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                command,
            )
            .await
        })
    }

    fn delete_team_seat_policy<'a>(
        &'a self,
        command: DeleteTeamSeatPolicyCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatPolicyDeleteResult> {
        Box::pin(async move {
            crate::team_seat_claims::delete_team_seat_policy(
                &self.pool,
                self.organization_directory.as_ref(),
                command,
            )
            .await
        })
    }

    fn list_team_seat_unmet_candidates<'a>(
        &'a self,
        query: ListTeamSeatUnmetQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<TeamSeatUnmetCandidate>> {
        Box::pin(async move {
            crate::team_seat_claims::list_team_seat_unmet_candidates(
                &self.pool,
                self.organization_directory.as_ref(),
                query,
            )
            .await
        })
    }

    fn list_team_seat_blacklist<'a>(
        &'a self,
        query: ListTeamSeatBlacklistQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<TeamSeatBlacklistEntry>> {
        Box::pin(async move {
            crate::team_seat_claims::list_team_seat_blacklist(
                &self.pool,
                self.organization_directory.as_ref(),
                query,
            )
            .await
        })
    }

    fn add_team_seat_blacklist<'a>(
        &'a self,
        command: AddTeamSeatBlacklistCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatBlacklistEntry> {
        Box::pin(async move {
            crate::team_seat_claims::add_team_seat_blacklist(
                &self.pool,
                self.organization_directory.as_ref(),
                command,
            )
            .await
        })
    }

    fn remove_team_seat_blacklist<'a>(
        &'a self,
        command: RemoveTeamSeatBlacklistCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatBlacklistResult> {
        Box::pin(async move {
            crate::team_seat_claims::remove_team_seat_blacklist(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                command,
            )
            .await
        })
    }

    fn trigger_team_seat_login<'a>(
        &'a self,
        command: TriggerTeamSeatLoginCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatAssignment> {
        Box::pin(async move {
            crate::team_seat_claims::trigger_team_seat_login(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                command,
            )
            .await
        })
    }
}

impl AdminMembershipStore for PostgresCommerceMembershipStore {
    fn shrink_team_subscription<'a>(
        &'a self,
        command: crate::TeamSubscriptionShrinkCommand,
    ) -> AdminMembershipFuture<'a, crate::TeamSubscriptionShrinkOutcome> {
        Box::pin(async move {
            crate::team_shrink::shrink_team_subscription(
                &self.pool,
                self.organization_directory.as_ref(),
                command,
            )
            .await
        })
    }

    fn list_admin_membership_plans<'a>(
        &'a self,
        query: ListAdminMembershipPlansQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminMembershipPlanItem>> {
        Box::pin(async move { list_admin_membership_plans(&self.pool, query).await })
    }

    fn create_admin_membership_plan<'a>(
        &'a self,
        command: CreateAdminMembershipPlanCommand,
    ) -> AdminMembershipFuture<'a, AdminMembershipPlanItem> {
        Box::pin(async move { create_admin_membership_plan(&self.pool, command).await })
    }

    fn update_admin_membership_plan<'a>(
        &'a self,
        command: UpdateAdminMembershipPlanCommand,
    ) -> AdminMembershipFuture<'a, AdminMembershipPlanItem> {
        Box::pin(async move { update_admin_membership_plan(&self.pool, command).await })
    }

    fn delete_admin_membership_plan<'a>(
        &'a self,
        command: DeleteAdminMembershipPlanCommand,
    ) -> AdminMembershipFuture<'a, bool> {
        Box::pin(async move { delete_admin_membership_plan(&self.pool, command).await })
    }

    fn list_admin_membership_packages<'a>(
        &'a self,
        query: ListAdminMembershipPackagesQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminMembershipPackageItem>> {
        Box::pin(async move { list_admin_membership_packages(&self.pool, query).await })
    }

    fn list_admin_membership_package_groups<'a>(
        &'a self,
        query: ListAdminMembershipPackageGroupsQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminMembershipPackageGroupItem>> {
        Box::pin(async move { list_admin_membership_package_groups(&self.pool, query).await })
    }

    fn create_admin_membership_package_group<'a>(
        &'a self,
        command: CreateAdminMembershipPackageGroupCommand,
    ) -> AdminMembershipFuture<'a, AdminMembershipPackageGroupItem> {
        Box::pin(async move { create_admin_membership_package_group(&self.pool, command).await })
    }

    fn update_admin_membership_package_group<'a>(
        &'a self,
        command: UpdateAdminMembershipPackageGroupCommand,
    ) -> AdminMembershipFuture<'a, AdminMembershipPackageGroupItem> {
        Box::pin(async move { update_admin_membership_package_group(&self.pool, command).await })
    }

    fn delete_admin_membership_package_group<'a>(
        &'a self,
        command: DeleteAdminMembershipPackageGroupCommand,
    ) -> AdminMembershipFuture<'a, bool> {
        Box::pin(async move { delete_admin_membership_package_group(&self.pool, command).await })
    }

    fn load_admin_membership_program<'a>(
        &'a self,
        subject: AdminMembershipSubject,
        audience: String,
    ) -> AdminMembershipFuture<'a, AdminMembershipProgramItem> {
        Box::pin(async move { load_admin_membership_program(&self.pool, subject, audience).await })
    }

    fn update_admin_membership_program<'a>(
        &'a self,
        command: UpdateAdminMembershipProgramCommand,
    ) -> AdminMembershipFuture<'a, AdminMembershipProgramItem> {
        Box::pin(async move { update_admin_membership_program(&self.pool, command).await })
    }

    fn create_admin_membership_package<'a>(
        &'a self,
        command: CreateAdminMembershipPackageCommand,
    ) -> AdminMembershipFuture<'a, AdminMembershipPackageItem> {
        Box::pin(async move { create_admin_membership_package(&self.pool, command).await })
    }

    fn update_admin_membership_package<'a>(
        &'a self,
        command: UpdateAdminMembershipPackageCommand,
    ) -> AdminMembershipFuture<'a, AdminMembershipPackageItem> {
        Box::pin(async move { update_admin_membership_package(&self.pool, command).await })
    }

    fn delete_admin_membership_package<'a>(
        &'a self,
        command: DeleteAdminMembershipPackageCommand,
    ) -> AdminMembershipFuture<'a, bool> {
        Box::pin(async move { delete_admin_membership_package(&self.pool, command).await })
    }

    fn list_admin_membership_members<'a>(
        &'a self,
        query: ListAdminMembershipMembersQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminMembershipMemberItem>> {
        Box::pin(async move { list_admin_membership_members(&self.pool, query).await })
    }

    fn retrieve_admin_membership_member<'a>(
        &'a self,
        query: RetrieveAdminMembershipMemberQuery,
    ) -> AdminMembershipFuture<'a, AdminMembershipMemberItem> {
        Box::pin(async move { load_admin_membership(&self.pool, &query).await })
    }

    fn update_admin_membership_member_status<'a>(
        &'a self,
        command: UpdateAdminMembershipMemberStatusCommand,
    ) -> AdminMembershipFuture<'a, AdminMembershipMemberItem> {
        Box::pin(async move { update_admin_membership_member_status(&self.pool, command).await })
    }

    fn list_admin_membership_entitlements<'a>(
        &'a self,
        query: ListAdminMembershipEntitlementsQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminMembershipEntitlementItem>> {
        Box::pin(async move { list_admin_membership_entitlements(&self.pool, query).await })
    }

    fn list_admin_team_subscriptions<'a>(
        &'a self,
        query: ListAdminTeamSubscriptionsQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminTeamSubscriptionItem>> {
        Box::pin(async move { list_admin_team_subscriptions(&self.pool, query).await })
    }

    fn list_admin_team_seats<'a>(
        &'a self,
        query: ListAdminTeamSeatsQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminTeamSeatItem>> {
        Box::pin(async move {
            list_admin_team_seats(&self.pool, self.organization_directory.as_ref(), query).await
        })
    }

    fn load_admin_team_seat_detail<'a>(
        &'a self,
        query: AdminTeamSeatDetailQuery,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatDetail> {
        Box::pin(async move {
            let scope = admin_team_scope(&query.subject, &query.organization_id)?;
            let detail = load_team_seat_detail(
                &self.pool,
                self.organization_directory.as_ref(),
                TeamSeatDetailQuery {
                    scope,
                    target_user_id: query.target_user_id,
                },
            )
            .await?;
            Ok(admin_team_seat_detail_from_detail(detail))
        })
    }

    fn bulk_release_admin_team_seats<'a>(
        &'a self,
        command: AdminBulkReleaseTeamSeatsCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatBulkReleaseResult> {
        Box::pin(async move {
            let scope = admin_team_scope(&command.subject, &command.organization_id)?;
            let result = bulk_release_team_seats(
                &self.pool,
                self.organization_directory.as_ref(),
                BulkReleaseTeamSeatsCommand {
                    scope,
                    user_ids: command.user_ids,
                    request_id: command.request_id,
                    requested_at: command.requested_at,
                },
            )
            .await?;
            Ok(AdminTeamSeatBulkReleaseResult {
                batch_id: result.batch_id,
                items: result.items,
                success_count: result.success_count,
                skipped_count: result.skipped_count,
                failed_count: result.failed_count,
                seats_used: result.seats_used,
                seats_purchased: result.seats_purchased,
            })
        })
    }

    fn list_admin_team_seat_audit<'a>(
        &'a self,
        query: ListAdminTeamSeatAuditQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<TeamSeatAuditEntry>> {
        Box::pin(async move {
            let scope = admin_team_scope(&query.subject, &query.organization_id)?;
            list_team_seat_audit(
                &self.pool,
                self.organization_directory.as_ref(),
                ListTeamSeatAuditQuery {
                    scope,
                    page: query.page,
                    page_size: query.page_size,
                },
            )
            .await
        })
    }

    fn export_admin_team_seats<'a>(
        &'a self,
        query: AdminExportTeamSeatsQuery,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatExportResult> {
        Box::pin(async move {
            let scope = admin_team_scope(&query.subject, &query.organization_id)?;
            let result = export_team_seats(
                &self.pool,
                self.organization_directory.as_ref(),
                ExportTeamSeatsQuery {
                    scope,
                    q: query.q,
                    state: query.state,
                    source: query.source,
                },
            )
            .await?;
            Ok(AdminTeamSeatExportResult {
                file_name: result.file_name,
                csv: result.csv,
                row_count: result.row_count,
                truncated: result.truncated,
            })
        })
    }

    fn load_admin_team_seat_overview<'a>(
        &'a self,
        query: AdminTeamSeatOverviewQuery,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatOverview> {
        Box::pin(async move {
            let team_scope = admin_team_scope(&query.subject, &query.organization_id)?;
            let overview = load_team_seat_overview(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                TeamSubscriptionQuery { scope: team_scope },
            )
            .await?;
            Ok(AdminTeamSeatOverview::from(overview))
        })
    }

    fn assign_admin_team_seat<'a>(
        &'a self,
        command: AdminAssignTeamSeatCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatItem> {
        Box::pin(async move {
            assign_admin_team_seat(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                command,
            )
            .await
        })
    }

    fn release_admin_team_seat<'a>(
        &'a self,
        command: AdminReleaseTeamSeatCommand,
    ) -> AdminMembershipFuture<'a, ()> {
        Box::pin(async move {
            release_admin_team_seat(&self.pool, self.organization_directory.as_ref(), command).await
        })
    }

    fn update_admin_team_seat_policy<'a>(
        &'a self,
        command: AdminUpdateTeamSeatPolicyCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSubscriptionItem> {
        Box::pin(async move {
            update_admin_team_seat_policy(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                command,
            )
            .await
        })
    }

    fn reconcile_admin_team_seats<'a>(
        &'a self,
        command: AdminReconcileTeamSeatsCommand,
    ) -> AdminMembershipFuture<'a, TeamSeatReconciliation> {
        Box::pin(async move {
            reconcile_admin_team_seats(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                command,
            )
            .await
        })
    }

    fn allocate_admin_team_seats<'a>(
        &'a self,
        command: AdminAllocateTeamSeatsCommand,
    ) -> AdminMembershipFuture<'a, Vec<AdminTeamSeatItem>> {
        Box::pin(async move {
            allocate_admin_team_seats(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                command,
            )
            .await
        })
    }

    fn list_admin_team_seat_policies<'a>(
        &'a self,
        query: ListAdminTeamSeatPoliciesQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminTeamSeatPolicy>> {
        Box::pin(async move {
            crate::team_seat_claims::list_admin_team_seat_policies(
                &self.pool,
                self.organization_directory.as_ref(),
                query,
            )
            .await
        })
    }

    fn create_admin_team_seat_policy<'a>(
        &'a self,
        command: AdminCreateTeamSeatPolicyCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatPolicy> {
        Box::pin(async move {
            crate::team_seat_claims::create_admin_team_seat_policy(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                command,
            )
            .await
        })
    }

    fn update_admin_team_seat_policy_allocation<'a>(
        &'a self,
        command: AdminUpdateTeamSeatPolicyAllocationCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatPolicy> {
        Box::pin(async move {
            crate::team_seat_claims::update_admin_team_seat_policy_allocation(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                command,
            )
            .await
        })
    }

    fn delete_admin_team_seat_policy<'a>(
        &'a self,
        command: AdminDeleteTeamSeatPolicyCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatPolicyDeleteResult> {
        Box::pin(async move {
            crate::team_seat_claims::delete_admin_team_seat_policy(
                &self.pool,
                self.organization_directory.as_ref(),
                command,
            )
            .await
        })
    }

    fn list_admin_team_seat_unmet_candidates<'a>(
        &'a self,
        query: ListAdminTeamSeatUnmetQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminTeamSeatUnmetCandidate>> {
        Box::pin(async move {
            crate::team_seat_claims::list_admin_team_seat_unmet_candidates(
                &self.pool,
                self.organization_directory.as_ref(),
                query,
            )
            .await
        })
    }

    fn list_admin_team_seat_blacklist<'a>(
        &'a self,
        query: ListAdminTeamSeatBlacklistQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminTeamSeatBlacklistEntry>> {
        Box::pin(async move {
            crate::team_seat_claims::list_admin_team_seat_blacklist(
                &self.pool,
                self.organization_directory.as_ref(),
                query,
            )
            .await
        })
    }

    fn add_admin_team_seat_blacklist<'a>(
        &'a self,
        command: AdminAddTeamSeatBlacklistCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatBlacklistEntry> {
        Box::pin(async move {
            crate::team_seat_claims::add_admin_team_seat_blacklist(
                &self.pool,
                self.organization_directory.as_ref(),
                command,
            )
            .await
        })
    }

    fn remove_admin_team_seat_blacklist<'a>(
        &'a self,
        command: AdminRemoveTeamSeatBlacklistCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatBlacklistResult> {
        Box::pin(async move {
            crate::team_seat_claims::remove_admin_team_seat_blacklist(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                command,
            )
            .await
        })
    }

    fn trigger_admin_team_seat_login<'a>(
        &'a self,
        command: AdminTriggerTeamSeatLoginCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatItem> {
        Box::pin(async move {
            crate::team_seat_claims::trigger_admin_team_seat_login(
                &self.pool,
                self.organization_directory.as_ref(),
                self.service_availability.as_deref(),
                command,
            )
            .await
        })
    }

    fn grant_admin_team_subscription<'a>(
        &'a self,
        command: AdminGrantTeamSubscriptionCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSubscriptionItem> {
        Box::pin(async move {
            grant_admin_team_subscription(
                &self.pool,
                self.organization_directory.as_ref(),
                self.team_credit_lot_port.as_deref(),
                command,
            )
            .await
        })
    }

    fn expand_admin_team_subscription_seats<'a>(
        &'a self,
        command: AdminExpandTeamSubscriptionSeatsCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSubscriptionItem> {
        Box::pin(async move {
            expand_admin_team_subscription_seats(
                &self.pool,
                self.organization_directory.as_ref(),
                self.team_credit_lot_port.as_deref(),
                command,
            )
            .await
        })
    }
}

async fn list_admin_membership_plans(
    pool: &PgPool,
    query: ListAdminMembershipPlansQuery,
) -> AppMembershipResult<SdkWorkPageData<AdminMembershipPlanItem>> {
    let total_sql = r#"
        SELECT COUNT(*)
        FROM membership_plan p
        WHERE p.tenant_id = $1
          AND (p.organization_id = $2 OR p.organization_id = '0')
          AND ($3 IS NULL OR p.category = $3)
          AND ($4 IS NULL OR p.status = $4)
          AND ($5 IS NULL OR p.audience = $5)
          AND ($6 IS NULL OR EXISTS (
              SELECT 1
              FROM membership_package mp
              JOIN membership_package_group g
                ON g.id = mp.package_group_id
               AND g.tenant_id = mp.tenant_id
              WHERE mp.plan_id = p.id
                AND mp.tenant_id = p.tenant_id
                AND mp.status <> 'disabled'
                AND CASE
                      WHEN $6 = 'one_time'
                        THEN COALESCE(NULLIF(mp.recurrence_cycle, ''), g.billing_cycle)
                             IN ('once', 'day', 'week')
                      ELSE COALESCE(NULLIF(mp.recurrence_cycle, ''), g.billing_cycle)
                             NOT IN ('once', 'day', 'week')
                    END
          ))
          AND ($7::boolean IS NULL OR p.visible_on_storefront = $7)
        "#;
    let mut ids_sql = total_sql.replacen("SELECT COUNT(*)", "SELECT p.id", 1);
    // Admin-configured plan rank stays primary; equal ranks fall back to the
    // newest plan instead of the plan code.
    ids_sql.push_str(" ORDER BY p.rank ASC, p.created_at DESC, p.id DESC LIMIT $8 OFFSET $9");
    let params = MembershipListQuery {
        page: query.page,
        page_size: query.page_size,
        cursor: query.cursor.clone(),
        category: query.category.clone(),
        audience: None,
    }
    .offset_params();
    let page_size = params.page_size;
    let offset = params.offset;
    let tenant_id = tenant_id_text(query.subject.tenant_id);
    let organization_id = organization_id_text(query.subject.organization_id);

    let total_query = sqlx::query_scalar(sqlx::AssertSqlSafe(total_sql))
        .bind(&tenant_id)
        .bind(&organization_id)
        .bind(query.category.as_deref())
        .bind(query.status.as_deref())
        .bind(query.audience.as_deref())
        .bind(query.purchase_model.as_deref())
        .bind(query.visible_on_storefront);
    let ids_query = sqlx::query_scalar(sqlx::AssertSqlSafe(ids_sql.as_str()))
        .bind(&tenant_id)
        .bind(&organization_id)
        .bind(query.category.as_deref())
        .bind(query.status.as_deref())
        .bind(query.audience.as_deref())
        .bind(query.purchase_model.as_deref())
        .bind(query.visible_on_storefront);
    let total: i64 = total_query.fetch_one(pool).await.map_err(sql_error)?;
    let plan_ids: Vec<String> = ids_query
        .bind(page_size)
        .bind(offset)
        .fetch_all(pool)
        .await
        .map_err(sql_error)?;

    if plan_ids.is_empty() {
        return Ok(offset_page(Vec::new(), total, params));
    }

    let placeholders = plan_ids
        .iter()
        .enumerate()
        .map(|(index, _)| format!("${}", index + 2))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        r#"
        SELECT
            p.id,
            p.plan_no AS plan_no,
            p.name,
            CAST(p.rank AS INTEGER) AS rank,
            p.status,
            p.visible_on_storefront,
            p.category AS category,
            p.audience AS audience,
            CAST(COALESCE(p.gift_quota_amount, 0) AS INTEGER) AS gift_quota_amount,
            p.description AS description,
            CAST((
                SELECT COUNT(*)
                FROM membership_package mp
                WHERE mp.plan_id = p.id
                  AND mp.tenant_id = p.tenant_id
                  AND mp.status <> 'disabled'
            ) AS INTEGER) AS package_count,
            COALESCE((
                SELECT array_agg(DISTINCT COALESCE(NULLIF(mp.recurrence_cycle, ''), g.billing_cycle))
                FROM membership_package mp
                JOIN membership_package_group g
                  ON g.id = mp.package_group_id
                 AND g.tenant_id = mp.tenant_id
                WHERE mp.plan_id = p.id
                  AND mp.tenant_id = p.tenant_id
                  AND mp.status <> 'disabled'
            ), ARRAY[]::text[]) AS billing_cycles,
            CAST(p.created_at AS TEXT) AS created_at,
            CAST(p.updated_at AS TEXT) AS updated_at,
            b.id AS plan_benefit_id,
            b.benefit_code,
            CAST(b.grant_quantity AS TEXT) AS grant_quantity,
            b.usage_policy,
            d.name AS benefit_name,
            d.benefit_type,
            d.description AS benefit_description,
            q.qualification_code,
            q.sort_weight AS qualification_sort_weight,
            qd.name AS qualification_name,
            qd.qualification_type AS qualification_type,
            qd.description AS qualification_description,
            q.status AS qualification_status
        FROM membership_plan p
        LEFT JOIN membership_plan_version v
            ON v.plan_id = p.id
           AND v.tenant_id = p.tenant_id
           AND v.lifecycle_status = 'published'
        LEFT JOIN membership_plan_benefit b
            ON b.plan_version_id = v.id
           AND b.tenant_id = p.tenant_id
           AND b.status = 'active'
        LEFT JOIN membership_benefit_definition d
            ON d.id = b.benefit_id
           AND d.tenant_id = b.tenant_id
        LEFT JOIN membership_plan_qualification q
            ON q.plan_version_id = v.id
           AND q.tenant_id = p.tenant_id
           AND q.status = 'active'
        LEFT JOIN membership_qualification_definition qd
            ON qd.id = q.qualification_id
           AND qd.tenant_id = q.tenant_id
        WHERE p.tenant_id = $1
          AND (p.organization_id = $2 OR p.organization_id = '0')
          AND p.id IN ({placeholders})
        ORDER BY p.rank ASC, p.created_at DESC, p.id DESC,
                 b.sort_weight ASC, b.id ASC,
                 q.sort_weight ASC, q.qualification_code ASC
        "#
    );
    let mut db_query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str())).bind(&tenant_id);
    for plan_id in &plan_ids {
        db_query = db_query.bind(plan_id);
    }
    let rows = db_query.fetch_all(pool).await.map_err(sql_error)?;
    Ok(offset_page(admin_plans_from_rows(&rows), total, params))
}

async fn create_admin_membership_plan(
    pool: &PgPool,
    command: CreateAdminMembershipPlanCommand,
) -> AppMembershipResult<AdminMembershipPlanItem> {
    let plan_version_id = admin_plan_version_id(&command.plan_id);
    let tenant_id = tenant_id_text(command.subject.tenant_id);
    let organization_id = organization_id_text(command.subject.organization_id);
    sqlx::query(
        r#"
        INSERT INTO membership_plan
            (id, tenant_id, organization_id, category, audience, plan_no, plan_code, name, rank, gift_quota_amount, description, status, created_at, updated_at)
        VALUES
            ($1, $2, $3, $4, $10, $5, $5, $6, $7, $11, NULL, $8, $12, $9::timestamptz, $9::timestamptz)
        "#,
    )
    .bind(&command.plan_id)
    .bind(&tenant_id)
    .bind(&organization_id)
    .bind(&command.input.category)
    .bind(&command.input.code)
    .bind(&command.input.name)
    .bind(command.input.rank)
    .bind(&command.input.status)
    .bind(&command.requested_at)
    .bind(&command.input.audience)
    .bind(command.input.visible_on_storefront.unwrap_or(true))
    .bind(command.input.gift_quota_points)
    .execute(pool)
    .await
    .map_err(|error| store_error("failed to create membership plan", error))?;
    upsert_admin_membership_plan_version(
        pool,
        &tenant_id,
        &organization_id,
        &command.plan_id,
        &plan_version_id,
        &command.input.name,
        &command.requested_at,
    )
    .await?;
    replace_admin_plan_benefits(
        pool,
        &tenant_id,
        &organization_id,
        &command.plan_id,
        &plan_version_id,
        command.input.benefits.as_deref().unwrap_or(&[]),
        &command.requested_at,
    )
    .await?;
    replace_admin_plan_qualifications(
        pool,
        &tenant_id,
        &organization_id,
        &command.plan_id,
        &plan_version_id,
        command.input.qualifications.as_deref().unwrap_or(&[]),
        &command.requested_at,
    )
    .await?;
    load_admin_membership_plan(pool, command.subject.tenant_id, &command.plan_id).await
}

/// Rejects an audience change on a plan that still has sellable packages.
///
/// A package inherits its audience from its billing-period group and must match
/// the audience of the plan it sells (enforced by
/// [`validate_package_catalog_consistency`]). Flipping the plan audience while
/// packages remain would leave a catalog that can no longer be edited without
/// failing validation, so the change is refused with an actionable message
/// instead of silently desynchronising the price list.
async fn guard_plan_audience_change(
    pool: &PgPool,
    tenant_id: &str,
    plan_id: &str,
    requested_audience: &str,
) -> AppMembershipResult<()> {
    let row = sqlx::query(
        r#"
        SELECT COALESCE(audience, 'personal') AS audience,
               (
                 SELECT COUNT(*)
                 FROM membership_package mp
                 WHERE mp.plan_id = p.id
                   AND mp.tenant_id = p.tenant_id
                   AND mp.status <> 'disabled'
               ) AS package_count
        FROM membership_plan p
        WHERE p.tenant_id = $1
          AND p.id = $2
        "#,
    )
    .bind(tenant_id)
    .bind(plan_id)
    .fetch_optional(pool)
    .await
    .map_err(sql_error)?;
    let Some(row) = row else {
        return Ok(());
    };
    let current_audience = string_cell(&row, "audience");
    let package_count = integer_cell(&row, "package_count");
    if plan_audience_change_conflicts(&current_audience, requested_audience, package_count) {
        return Err(CommerceServiceError::validation(format!(
            "membership plan audience cannot change from `{current_audience}` to `{requested_audience}` while {package_count} package(s) still sell it; move or disable those packages first"
        )));
    }
    Ok(())
}

async fn update_admin_membership_plan(
    pool: &PgPool,
    command: UpdateAdminMembershipPlanCommand,
) -> AppMembershipResult<AdminMembershipPlanItem> {
    let tenant_id = tenant_id_text(command.subject.tenant_id);
    let organization_id = organization_id_text(command.subject.organization_id);
    let row = sqlx::query(
        r#"
        SELECT id
        FROM membership_plan
        WHERE tenant_id = $1
          AND (id = $2 OR plan_no = $3)
          AND organization_id = $4
        ORDER BY CASE WHEN id = $2 THEN 0 ELSE 1 END
        LIMIT 1
        "#,
    )
    .bind(&tenant_id)
    .bind(&command.plan_id)
    .bind(&command.input.code)
    .bind(&organization_id)
    .fetch_optional(pool)
    .await
    .map_err(sql_error)?
    .ok_or_else(|| CommerceServiceError::not_found("membership plan was not found"))?;
    let plan_id = string_cell(&row, "id");
    guard_plan_audience_change(pool, &tenant_id, &plan_id, &command.input.audience).await?;
    let plan_version_id = ensure_admin_membership_plan_version(
        pool,
        &tenant_id,
        &organization_id_text(command.subject.organization_id),
        &plan_id,
        &command.input.name,
        &command.requested_at,
    )
    .await?;
    sqlx::query(
        r#"
        UPDATE membership_plan
        SET plan_no = $1,
            plan_code = $1,
            name = $2,
            rank = $3,
            gift_quota_amount = $11,
            status = $4,
            visible_on_storefront = COALESCE($12, visible_on_storefront),
            category = $5,
            audience = $9,
            updated_at = $6::timestamptz
        WHERE id = $7
          AND tenant_id = $8
          AND organization_id = $10
        "#,
    )
    .bind(&command.input.code)
    .bind(&command.input.name)
    .bind(command.input.rank)
    .bind(&command.input.status)
    .bind(&command.input.category)
    .bind(&command.requested_at)
    .bind(&plan_id)
    .bind(&tenant_id)
    .bind(&command.input.audience)
    .bind(&organization_id)
    .bind(command.input.gift_quota_points)
    .bind(command.input.visible_on_storefront)
    .execute(pool)
    .await
    .map_err(|error| store_error("failed to update membership plan", error))?;
    if let Some(benefits) = command.input.benefits.as_deref() {
        replace_admin_plan_benefits(
            pool,
            &tenant_id,
            &organization_id_text(command.subject.organization_id),
            &plan_id,
            &plan_version_id,
            benefits,
            &command.requested_at,
        )
        .await?;
    }
    if let Some(qualifications) = command.input.qualifications.as_deref() {
        replace_admin_plan_qualifications(
            pool,
            &tenant_id,
            &organization_id_text(command.subject.organization_id),
            &plan_id,
            &plan_version_id,
            qualifications,
            &command.requested_at,
        )
        .await?;
    }
    load_admin_membership_plan(pool, command.subject.tenant_id, &plan_id).await
}

async fn delete_admin_membership_plan(
    pool: &PgPool,
    command: DeleteAdminMembershipPlanCommand,
) -> AppMembershipResult<bool> {
    let tenant_id = tenant_id_text(command.subject.tenant_id);
    let result = sqlx::query(
        r#"
        UPDATE membership_plan
        SET status = 'disabled',
            updated_at = $2::timestamptz
        WHERE tenant_id = $3
          AND (id = $1 OR plan_no = $1)
        "#,
    )
    .bind(&command.plan_id)
    .bind(&command.requested_at)
    .bind(&tenant_id)
    .execute(pool)
    .await
    .map_err(|error| store_error("failed to delete membership plan", error))?;
    Ok(result.rows_affected() > 0)
}

async fn list_admin_membership_packages(
    pool: &PgPool,
    query: ListAdminMembershipPackagesQuery,
) -> AppMembershipResult<SdkWorkPageData<AdminMembershipPackageItem>> {
    let params = MembershipListQuery {
        page: query.page,
        page_size: query.page_size,
        cursor: query.cursor.clone(),
        category: query.category.clone(),
        audience: None,
    }
    .offset_params();
    let tenant_id = tenant_id_text(query.subject.tenant_id);
    let organization_id = organization_id_text(query.subject.organization_id);

    let total: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM membership_package
        WHERE tenant_id = $1
          AND (organization_id = $2 OR organization_id = '0')
          AND ($3 IS NULL OR category = $3)
          AND ($4 IS NULL OR package_group_id = $4)
          AND ($5 IS NULL OR plan_id = $5)
          AND ($6 IS NULL OR status = $6)
          AND ($7 IS NULL OR audience = $7)
        "#,
    )
    .bind(&tenant_id)
    .bind(&organization_id)
    .bind(query.category.as_deref())
    .bind(query.package_group_id.as_deref())
    .bind(query.plan_id.as_deref())
    .bind(query.status.as_deref())
    .bind(query.audience.as_deref())
    .fetch_one(pool)
    .await
    .map_err(sql_error)?;

    let rows = sqlx::query(
        r#"
        SELECT id, category, audience, package_no, external_id AS external_id, package_group_id AS package_group_id, plan_id AS plan_id, name, CAST(price_amount AS TEXT) AS price_amount,
               currency_code, duration_days AS duration_days,
               CAST(COALESCE(seat_min, 1) AS INTEGER) AS seat_min,
               CAST(COALESCE(seat_max, 500) AS INTEGER) AS seat_max,
               CAST(COALESCE(seat_points_amount, 0) AS INTEGER) AS seat_points_amount,
               seat_credit_monthly_amount, seat_credit_policy_version,
               recurrence_cycle AS billing_cycle, COALESCE(discount, 100)::bigint AS discount, status,
               CAST(created_at AS TEXT) AS created_at, CAST(updated_at AS TEXT) AS updated_at
        FROM membership_package
        WHERE tenant_id = $1
          AND (organization_id = $2 OR organization_id = '0')
          AND ($3 IS NULL OR category = $3)
          AND ($4 IS NULL OR package_group_id = $4)
          AND ($5 IS NULL OR plan_id = $5)
          AND ($6 IS NULL OR status = $6)
          AND ($7 IS NULL OR audience = $7)
        ORDER BY sort_weight ASC, created_at DESC, id DESC
        LIMIT $8 OFFSET $9
        "#,
    )
    .bind(&tenant_id)
        .bind(&organization_id)
    .bind(query.category.as_deref())
    .bind(query.package_group_id.as_deref())
    .bind(query.plan_id.as_deref())
    .bind(query.status.as_deref())
    .bind(query.audience.as_deref())
    .bind(params.page_size)
    .bind(params.offset)
    .fetch_all(pool)
    .await
    .map_err(sql_error)?;
    Ok(offset_page(
        rows.iter().map(map_admin_package).collect(),
        total,
        params,
    ))
}

async fn list_admin_membership_package_groups(
    pool: &PgPool,
    query: ListAdminMembershipPackageGroupsQuery,
) -> AppMembershipResult<SdkWorkPageData<AdminMembershipPackageGroupItem>> {
    let params = MembershipListQuery {
        page: query.page,
        page_size: query.page_size,
        cursor: query.cursor.clone(),
        category: query.category.clone(),
        audience: None,
    }
    .offset_params();
    let tenant_id = tenant_id_text(query.subject.tenant_id);
    let organization_id = organization_id_text(query.subject.organization_id);

    let total: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM membership_package_group
        WHERE tenant_id = $1
          AND (organization_id = $2 OR organization_id = '0')
          AND ($3 IS NULL OR category = $3)
          AND ($4 IS NULL OR status = $4)
          AND ($5 IS NULL OR audience = $5)
        "#,
    )
    .bind(&tenant_id)
    .bind(&organization_id)
    .bind(query.category.as_deref())
    .bind(query.status.as_deref())
    .bind(query.audience.as_deref())
    .fetch_one(pool)
    .await
    .map_err(sql_error)?;

    let rows = sqlx::query(
        r#"
        SELECT id, category, audience, group_no, name, description, billing_cycle, duration_days,
               sort_weight, status
        FROM membership_package_group
        WHERE tenant_id = $1
          AND (organization_id = $2 OR organization_id = '0')
          AND ($3 IS NULL OR category = $3)
          AND ($4 IS NULL OR status = $4)
          AND ($5 IS NULL OR audience = $5)
        ORDER BY sort_weight ASC, created_at DESC, id DESC
        LIMIT $6 OFFSET $7
        "#,
    )
    .bind(&tenant_id)
    .bind(&organization_id)
    .bind(query.category.as_deref())
    .bind(query.status.as_deref())
    .bind(query.audience.as_deref())
    .bind(params.page_size)
    .bind(params.offset)
    .fetch_all(pool)
    .await
    .map_err(sql_error)?;
    Ok(offset_page(
        rows.iter().map(map_admin_package_group).collect(),
        total,
        params,
    ))
}

async fn create_admin_membership_package_group(
    pool: &PgPool,
    command: CreateAdminMembershipPackageGroupCommand,
) -> AppMembershipResult<AdminMembershipPackageGroupItem> {
    let external_id = next_admin_package_group_external_id(pool).await?;
    let tenant_id = tenant_id_text(command.subject.tenant_id);
    let organization_id = organization_id_text(command.subject.organization_id);
    sqlx::query(
        r#"
        INSERT INTO membership_package_group
            (id, tenant_id, organization_id, category, audience, external_id, group_no, name, description, billing_cycle, duration_days, display_channel, sort_weight, status, created_at, updated_at)
        VALUES
            ($1, $2, $3, $4, $14, $5, $6, $7, $8, $9, $10, 'app', $11, $12, $13::timestamptz, $13::timestamptz)
        "#,
    )
    .bind(&command.package_group_id)
    .bind(&tenant_id)
    .bind(&organization_id)
    .bind(&command.input.category)
    .bind(external_id)
    .bind(&command.input.code)
    .bind(&command.input.name)
    .bind(command.input.description.as_deref())
    .bind(&command.input.billing_cycle)
    .bind(command.input.duration_days)
    .bind(command.input.sort_weight)
    .bind(&command.input.status)
    .bind(&command.requested_at)
    .bind(&command.input.audience)
    .execute(pool)
    .await
    .map_err(|error| store_error("failed to create membership package group", error))?;
    load_admin_membership_package_group(pool, command.subject.tenant_id, &command.package_group_id)
        .await
}

async fn update_admin_membership_package_group(
    pool: &PgPool,
    command: UpdateAdminMembershipPackageGroupCommand,
) -> AppMembershipResult<AdminMembershipPackageGroupItem> {
    let tenant_id = tenant_id_text(command.subject.tenant_id);
    let package_group_id =
        package_group_external_id_for_update(pool, &tenant_id, &command.package_group_id).await?;
    sqlx::query(
        r#"
        UPDATE membership_package_group
        SET group_no = $1,
            name = $2,
            description = $3,
            billing_cycle = $4,
            duration_days = $5,
            sort_weight = $6,
            status = $7,
            category = $8,
            audience = $12,
            updated_at = $9::timestamptz
        WHERE id = $10
          AND tenant_id = $11
        "#,
    )
    .bind(&command.input.code)
    .bind(&command.input.name)
    .bind(command.input.description.as_deref())
    .bind(&command.input.billing_cycle)
    .bind(command.input.duration_days)
    .bind(command.input.sort_weight)
    .bind(&command.input.status)
    .bind(&command.input.category)
    .bind(&command.requested_at)
    .bind(&package_group_id)
    .bind(&tenant_id)
    .bind(&command.input.audience)
    .execute(pool)
    .await
    .map_err(|error| store_error("failed to update membership package group", error))?;
    load_admin_membership_package_group(pool, command.subject.tenant_id, &package_group_id).await
}

async fn delete_admin_membership_package_group(
    pool: &PgPool,
    command: DeleteAdminMembershipPackageGroupCommand,
) -> AppMembershipResult<bool> {
    let tenant_id = tenant_id_text(command.subject.tenant_id);
    let organization_id = organization_id_text(command.subject.organization_id);
    let result = sqlx::query(
        r#"
        UPDATE membership_package_group
        SET status = 'disabled',
            updated_at = $2::timestamptz
        WHERE tenant_id = $3
          AND (id = $1 OR group_no = $1)
          AND organization_id = $4
        "#,
    )
    .bind(&command.package_group_id)
    .bind(&command.requested_at)
    .bind(&tenant_id)
    .bind(&organization_id)
    .execute(pool)
    .await
    .map_err(|error| store_error("failed to delete membership package group", error))?;
    Ok(result.rows_affected() > 0)
}

async fn create_admin_membership_package(
    pool: &PgPool,
    command: CreateAdminMembershipPackageCommand,
) -> AppMembershipResult<AdminMembershipPackageItem> {
    let tenant_id = tenant_id_text(command.subject.tenant_id);
    let organization_id = organization_id_text(command.subject.organization_id);
    ensure_admin_plan_exists(
        pool,
        &tenant_id,
        &organization_id,
        &command.input.plan_id,
        &command.input.category,
        &command.requested_at,
    )
    .await?;
    // A package inherits its audience from the plan it sells: an auto-created
    // package group must carry the same audience so the catalog stays coherent.
    let plan_audience = admin_plan_audience(pool, &tenant_id, &command.input.plan_id).await?;
    ensure_admin_package_group_exists(
        pool,
        &tenant_id,
        &organization_id,
        &command.input.package_group_id,
        &command.input.category,
        &plan_audience,
        command.input.duration_days,
        &command.requested_at,
    )
    .await?;
    let package_audience = validate_package_catalog_consistency(
        pool,
        &tenant_id,
        &command.input.package_group_id,
        &command.input.plan_id,
        &command.input.category,
    )
    .await?;
    validate_admin_package_seat_credit_mutation(&command.input, &package_audience)?;
    let external_id = next_admin_package_external_id(pool).await?;
    let sku_id = format!("{}-sku", command.package_id);
    let plan_version_id = ensure_admin_membership_plan_version(
        pool,
        &tenant_id,
        &organization_id,
        &command.input.plan_id,
        &command.input.name,
        &command.requested_at,
    )
    .await?;
    // The membership package no longer projects a SKU row into the
    // merchandise-owned `commerce_product_sku` table. That projection was a
    // cross-owner write against a schema this repository does not own, and
    // sdkwork-merchandise v2 renamed the columns it relied on
    // (`price_amount` -> `list_price_minor` / `sale_price_minor`, and
    // `spec_json` -> `metadata`), so it cannot be expressed any more.
    // `membership_package` is the authority for a package's price, currency,
    // and tags.
    sqlx::query(
        r#"
        INSERT INTO membership_package
            (id, tenant_id, organization_id, category, audience, external_id, package_no, package_group_id, plan_id, plan_version_id, sku_id, name, description, price_amount, original_price_amount, currency_code, point_amount, discount, duration_days, recurrence_cycle, sort_weight, recommended, status, starts_at, ends_at, created_at, updated_at, seat_credit_monthly_amount, seat_credit_policy_version)
        VALUES
            ($1, $2, $3, $18, $19, $4, $5, $6, $7, $16, $8, $9, NULL, $10, NULL, $11, 0, $17, $12, $15, $4, 0, $13, NULL, NULL, $14::timestamptz, $14::timestamptz, $20, $21)
        ON CONFLICT (tenant_id, organization_id, package_no) DO UPDATE SET
            category = excluded.category,
            audience = excluded.audience,
            package_group_id = excluded.package_group_id,
            plan_id = excluded.plan_id,
            plan_version_id = excluded.plan_version_id,
            sku_id = excluded.sku_id,
            name = excluded.name,
            price_amount = excluded.price_amount,
            currency_code = excluded.currency_code,
            point_amount = excluded.point_amount,
            discount = excluded.discount,
            duration_days = excluded.duration_days,
            recurrence_cycle = excluded.recurrence_cycle,
            sort_weight = excluded.sort_weight,
            recommended = excluded.recommended,
            status = excluded.status,
            seat_credit_monthly_amount = COALESCE(
                excluded.seat_credit_monthly_amount, membership_package.seat_credit_monthly_amount
            ),
            seat_credit_policy_version = COALESCE(
                excluded.seat_credit_policy_version, membership_package.seat_credit_policy_version
            ),
            updated_at = excluded.updated_at
        "#,
    )
    .bind(&command.package_id)
    .bind(&tenant_id)
    .bind(&organization_id)
    .bind(external_id)
    .bind(&command.input.code)
    .bind(&command.input.package_group_id)
    .bind(&command.input.plan_id)
    .bind(&sku_id)
    .bind(&command.input.name)
    .bind(&command.input.price_amount)
    .bind(&command.input.currency_code)
    .bind(command.input.duration_days)
    .bind(&command.input.status)
    .bind(&command.requested_at)
    .bind(&command.input.billing_cycle)
    .bind(plan_version_id)
    .bind(command.input.discount)
    .bind(&command.input.category)
    .bind(&package_audience)
    .bind(command.input.seat_credit_monthly_amount)
    .bind(command.input.seat_credit_policy_version.as_deref())
    .execute(pool)
    .await
    .map_err(|error| store_error("failed to create membership package", error))?;
    // The upsert keeps the existing row id on conflict, so resolve the stored
    // id by package code before loading the persisted item.
    let stored_id: String = sqlx::query_scalar(
        "SELECT id FROM membership_package WHERE tenant_id = $1 AND package_no = $2",
    )
    .bind(&tenant_id)
    .bind(&command.input.code)
    .fetch_one(pool)
    .await
    .map_err(sql_error)?;
    load_admin_membership_package(pool, command.subject.tenant_id, &stored_id).await
}

async fn update_admin_membership_package(
    pool: &PgPool,
    command: UpdateAdminMembershipPackageCommand,
) -> AppMembershipResult<AdminMembershipPackageItem> {
    let tenant_id = tenant_id_text(command.subject.tenant_id);
    let organization_id = organization_id_text(command.subject.organization_id);
    ensure_admin_plan_exists(
        pool,
        &tenant_id,
        &organization_id,
        &command.input.plan_id,
        &command.input.category,
        &command.requested_at,
    )
    .await?;
    let plan_audience = admin_plan_audience(pool, &tenant_id, &command.input.plan_id).await?;
    ensure_admin_package_group_exists(
        pool,
        &tenant_id,
        &organization_id,
        &command.input.package_group_id,
        &command.input.category,
        &plan_audience,
        command.input.duration_days,
        &command.requested_at,
    )
    .await?;
    let package_audience = validate_package_catalog_consistency(
        pool,
        &tenant_id,
        &command.input.package_group_id,
        &command.input.plan_id,
        &command.input.category,
    )
    .await?;
    validate_admin_package_seat_credit_mutation(&command.input, &package_audience)?;
    let current = sqlx::query(
        r#"
        SELECT sku_id
        FROM membership_package
        WHERE tenant_id = $1
          AND (id = $2 OR package_no = $2)
          AND organization_id = $3
        LIMIT 1
        "#,
    )
    .bind(&tenant_id)
    .bind(&command.package_id)
    .bind(&organization_id)
    .fetch_optional(pool)
    .await
    .map_err(sql_error)?
    .ok_or_else(|| CommerceServiceError::not_found("membership package was not found"))?;
    let package_id = package_id_for_update(pool, &tenant_id, &command.package_id).await?;
    let sku_id = optional_string_cell(&current, "sku_id")
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| format!("{package_id}-sku"));
    let plan_version_id = ensure_admin_membership_plan_version(
        pool,
        &tenant_id,
        &organization_id,
        &command.input.plan_id,
        &command.input.name,
        &command.requested_at,
    )
    .await?;
    // Retired with the create path: no SKU row is projected into the
    // merchandise-owned `commerce_product_sku` table. `membership_package`
    // owns the package price, currency, status, and tags.
    sqlx::query(
        r#"
        UPDATE membership_package
        SET package_no = $1,
            package_group_id = $2,
            plan_id = $3,
            plan_version_id = $4,
            sku_id = $5,
            name = $6,
            price_amount = $7,
            currency_code = $8,
            duration_days = $9,
            recurrence_cycle = $18,
            discount = $10,
            status = $11,
             category = $12,
             audience = $17,
             seat_credit_monthly_amount = COALESCE($19, seat_credit_monthly_amount),
             seat_credit_policy_version = COALESCE($20, seat_credit_policy_version),
             updated_at = $13::timestamptz
        WHERE id = $14
          AND tenant_id = $15
          AND organization_id = $16
        "#,
    )
    .bind(&command.input.code)
    .bind(&command.input.package_group_id)
    .bind(&command.input.plan_id)
    .bind(&plan_version_id)
    .bind(&sku_id)
    .bind(&command.input.name)
    .bind(&command.input.price_amount)
    .bind(&command.input.currency_code)
    .bind(command.input.duration_days)
    .bind(command.input.discount)
    .bind(&command.input.status)
    .bind(&command.input.category)
    .bind(&command.requested_at)
    .bind(&package_id)
    .bind(&tenant_id)
    .bind(&organization_id)
    .bind(&package_audience)
    .bind(&command.input.billing_cycle)
    .bind(command.input.seat_credit_monthly_amount)
    .bind(command.input.seat_credit_policy_version.as_deref())
    .execute(pool)
    .await
    .map_err(|error| store_error("failed to update membership package", error))?;
    load_admin_membership_package(pool, command.subject.tenant_id, &package_id).await
}

async fn delete_admin_membership_package(
    pool: &PgPool,
    command: DeleteAdminMembershipPackageCommand,
) -> AppMembershipResult<bool> {
    let tenant_id = tenant_id_text(command.subject.tenant_id);
    let organization_id = organization_id_text(command.subject.organization_id);
    let result = sqlx::query(
        r#"
        UPDATE membership_package
        SET status = 'disabled',
            updated_at = $2::timestamptz
        WHERE tenant_id = $3
          AND (id = $1 OR package_no = $1)
          AND organization_id = $4
        "#,
    )
    .bind(&command.package_id)
    .bind(&command.requested_at)
    .bind(&tenant_id)
    .bind(&organization_id)
    .execute(pool)
    .await
    .map_err(|error| store_error("failed to delete membership package", error))?;
    Ok(result.rows_affected() > 0)
}

async fn list_admin_membership_members(
    pool: &PgPool,
    query: ListAdminMembershipMembersQuery,
) -> AppMembershipResult<SdkWorkPageData<AdminMembershipMemberItem>> {
    let params = MembershipListQuery {
        page: query.page,
        page_size: query.page_size,
        cursor: query.cursor.clone(),
        category: None,
        audience: None,
    }
    .offset_params();

    let total: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM membership_subscription m
        LEFT JOIN membership_plan l ON l.id = m.plan_id
        WHERE m.tenant_id = CAST($1 AS TEXT)
          AND m.organization_id = CAST($2 AS TEXT)
          AND ($3 IS NULL OR m.owner_user_id = $3 OR m.subject_id = $3)
          AND ($4 IS NULL OR m.plan_id = $4 OR l.plan_no = $4)
          AND ($5 IS NULL OR m.status = $5)
        "#,
    )
    .bind(query.subject.tenant_id)
    .bind(query.subject.organization_id)
    .bind(query.user_id.as_deref())
    .bind(query.plan_id.as_deref())
    .bind(query.status.as_deref())
    .fetch_one(pool)
    .await
    .map_err(sql_error)?;

    let rows = sqlx::query(
        r#"
        SELECT m.id, m.owner_user_id, m.status, CAST(m.starts_at AS TEXT) AS starts_at,
               CAST(m.expires_at AS TEXT) AS expires_at, l.plan_no AS plan_no, m.plan_id AS plan_id
        FROM membership_subscription m
        LEFT JOIN membership_plan l ON l.id = m.plan_id
        WHERE m.tenant_id = CAST($1 AS TEXT)
          AND m.organization_id = CAST($2 AS TEXT)
          AND ($3 IS NULL OR m.owner_user_id = $3 OR m.subject_id = $3)
          AND ($4 IS NULL OR m.plan_id = $4 OR l.plan_no = $4)
          AND ($5 IS NULL OR m.status = $5)
        ORDER BY m.created_at DESC, m.id DESC
        LIMIT $6 OFFSET $7
        "#,
    )
    .bind(query.subject.tenant_id)
    .bind(query.subject.organization_id)
    .bind(query.user_id.as_deref())
    .bind(query.plan_id.as_deref())
    .bind(query.status.as_deref())
    .bind(params.page_size)
    .bind(params.offset)
    .fetch_all(pool)
    .await
    .map_err(sql_error)?;
    Ok(offset_page(
        rows.iter().map(map_admin_membership).collect(),
        total,
        params,
    ))
}

async fn update_admin_membership_member_status(
    pool: &PgPool,
    command: UpdateAdminMembershipMemberStatusCommand,
) -> AppMembershipResult<AdminMembershipMemberItem> {
    let result = sqlx::query(
        r#"
        UPDATE membership_subscription
        SET status = $1,
            updated_at = $2::timestamptz
        WHERE tenant_id = CAST($3 AS TEXT)
          AND organization_id = CAST($4 AS TEXT)
          AND id = $5
        "#,
    )
    .bind(&command.status)
    .bind(&command.requested_at)
    .bind(command.subject.tenant_id)
    .bind(command.subject.organization_id)
    .bind(&command.membership_id)
    .execute(pool)
    .await
    .map_err(|error| store_error("failed to update membership membership status", error))?;
    if result.rows_affected() == 0 {
        return Err(CommerceServiceError::not_found(
            "membership membership was not found",
        ));
    }
    load_admin_membership(
        pool,
        &RetrieveAdminMembershipMemberQuery {
            subject: command.subject,
            membership_id: command.membership_id,
        },
    )
    .await
}

async fn list_admin_membership_entitlements(
    pool: &PgPool,
    query: ListAdminMembershipEntitlementsQuery,
) -> AppMembershipResult<SdkWorkPageData<AdminMembershipEntitlementItem>> {
    let params = MembershipListQuery {
        page: query.page,
        page_size: query.page_size,
        cursor: query.cursor.clone(),
        category: None,
        audience: None,
    }
    .offset_params();
    let status_filter = query.status.as_deref();

    let total: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM membership_entitlement_account a
        JOIN membership_benefit_definition d
          ON d.id = a.benefit_id
        LEFT JOIN membership_entitlement_grant g
          ON g.benefit_id = a.benefit_id
         AND g.subject_type = a.subject_type
         AND g.subject_id = a.subject_id
         AND g.source_type = 'membership_subscription'
         AND g.tenant_id = a.tenant_id
        LEFT JOIN membership_subscription m
          ON m.id = g.source_id
         AND m.tenant_id = a.tenant_id
        WHERE a.tenant_id = CAST($1 AS TEXT)
          AND ($2 IS NULL OR m.plan_id = $2)
          AND ($3 IS NULL OR g.source_id = $3)
          AND ($4 IS NULL OR (
            CASE
              WHEN CAST(a.total_granted AS REAL) > 0
               AND CAST(a.total_used AS REAL) >= CAST(a.total_granted AS REAL) THEN 'exhausted'
              ELSE 'active'
            END
          ) = $4)
        "#,
    )
    .bind(query.subject.tenant_id)
    .bind(query.plan_id.as_deref())
    .bind(query.membership_id.as_deref())
    .bind(status_filter)
    .fetch_one(pool)
    .await
    .map_err(sql_error)?;

    let rows = sqlx::query(
        r#"
        SELECT a.id, d.benefit_code AS entitlement_code, g.source_id AS membership_id,
               a.total_granted AS granted_quantity, a.total_used AS used_quantity,
               m.plan_id AS plan_id
        FROM membership_entitlement_account a
        JOIN membership_benefit_definition d
          ON d.id = a.benefit_id
        LEFT JOIN membership_entitlement_grant g
          ON g.benefit_id = a.benefit_id
         AND g.subject_type = a.subject_type
         AND g.subject_id = a.subject_id
         AND g.source_type = 'membership_subscription'
         AND g.tenant_id = a.tenant_id
        LEFT JOIN membership_subscription m
          ON m.id = g.source_id
         AND m.tenant_id = a.tenant_id
        WHERE a.tenant_id = CAST($1 AS TEXT)
          AND ($2 IS NULL OR m.plan_id = $2)
          AND ($3 IS NULL OR g.source_id = $3)
          AND ($4 IS NULL OR (
            CASE
              WHEN CAST(a.total_granted AS REAL) > 0
               AND CAST(a.total_used AS REAL) >= CAST(a.total_granted AS REAL) THEN 'exhausted'
              ELSE 'active'
            END
          ) = $4)
        ORDER BY a.created_at DESC, a.id DESC
        LIMIT $5 OFFSET $6
        "#,
    )
    .bind(query.subject.tenant_id)
    .bind(query.plan_id.as_deref())
    .bind(query.membership_id.as_deref())
    .bind(status_filter)
    .bind(params.page_size)
    .bind(params.offset)
    .fetch_all(pool)
    .await
    .map_err(sql_error)?;
    Ok(offset_page(
        rows.iter().map(map_admin_entitlement).collect(),
        total,
        params,
    ))
}

/// Admin/ops read model for organization (team) subscriptions.
///
/// Projects membership-owned facts only. The organization identity is the
/// subscription `subject_id` (the IAM organization id licensed by the plan);
/// IAM profiles, organization roles, and member rows are never read here.
///
/// The tenant/subject-type/subject-id/category/status predicate is served by
/// `idx_membership_subscription_subject` (migration `0004_membership_team_seats`),
/// so the organization filter and the tenant scope stay index-backed. `q` is a
/// free-text match over the subscription id, organization id, and plan name; the
/// term is LIKE-escaped so `%` / `_` match literally.
async fn list_admin_team_subscriptions(
    pool: &PgPool,
    query: ListAdminTeamSubscriptionsQuery,
) -> AppMembershipResult<SdkWorkPageData<AdminTeamSubscriptionItem>> {
    let params = MembershipListQuery {
        page: query.page,
        page_size: query.page_size,
        cursor: query.cursor.clone(),
        category: None,
        audience: None,
    }
    .offset_params();
    let tenant_id = tenant_id_text(query.subject.tenant_id);
    let plan_id = query.plan_id.as_deref();
    let organization_id = query.organization_id.as_deref();
    let status = query.status.as_deref();
    let search_pattern = query
        .q
        .as_deref()
        .map(|value| format!("%{}%", escape_like_pattern(value)));

    let total: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM membership_subscription ms
        LEFT JOIN membership_plan l ON l.id = ms.plan_id
        WHERE ms.tenant_id = CAST($1 AS TEXT)
          AND ms.category = 'token'
          AND ms.subject_type = 'organization'
          AND ($2 IS NULL OR ms.status = $2)
          AND ($3 IS NULL OR ms.plan_id = $3 OR l.plan_no = $3)
          AND ($4 IS NULL OR ms.subject_id = CAST($4 AS TEXT))
          AND (
            $5 IS NULL
            OR ms.id ILIKE $5 ESCAPE '\'
            OR ms.subject_id ILIKE $5 ESCAPE '\'
            OR COALESCE(l.name, '') ILIKE $5 ESCAPE '\'
          )
        "#,
    )
    .bind(&tenant_id)
    .bind(status)
    .bind(plan_id)
    .bind(organization_id)
    .bind(search_pattern.as_deref())
    .fetch_one(pool)
    .await
    .map_err(sql_error)?;

    let rows = sqlx::query(
        r#"
        SELECT
            ms.id AS subscription_id,
            ms.subject_id AS organization_id,
            ms.plan_id AS plan_id,
            l.name AS plan_name,
            ms.status,
            CAST(ms.starts_at AS TEXT) AS starts_at,
            CAST(ms.expires_at AS TEXT) AS expires_at,
    CAST(ms.updated_at AS TEXT) AS updated_at,
            CAST(COALESCE(ms.seats_purchased, 0) AS INTEGER) AS seats_purchased,
            CAST(COALESCE(ms.seats_used, 0) AS INTEGER) AS seats_used,
            ms.seat_policy,
            CAST(COALESCE(ms.auto_assign_seat, 1) AS INTEGER) AS auto_assign_seat,
            ms.owner_user_id,
            COALESCE(ms.organization_binding_status, 'bound') AS organization_binding_status,
            CAST(ms.created_at AS TEXT) AS created_at,
            CAST(ms.updated_at AS TEXT) AS updated_at
        FROM membership_subscription ms
        LEFT JOIN membership_plan l ON l.id = ms.plan_id
        WHERE ms.tenant_id = CAST($1 AS TEXT)
          AND ms.category = 'token'
          AND ms.subject_type = 'organization'
          AND ($2 IS NULL OR ms.status = $2)
          AND ($3 IS NULL OR ms.plan_id = $3 OR l.plan_no = $3)
          AND ($4 IS NULL OR ms.subject_id = CAST($4 AS TEXT))
          AND (
            $5 IS NULL
            OR ms.id ILIKE $5 ESCAPE '\'
            OR ms.subject_id ILIKE $5 ESCAPE '\'
            OR COALESCE(l.name, '') ILIKE $5 ESCAPE '\'
          )
        ORDER BY ms.created_at DESC, ms.id DESC
        LIMIT $6 OFFSET $7
        "#,
    )
    .bind(&tenant_id)
    .bind(status)
    .bind(plan_id)
    .bind(organization_id)
    .bind(search_pattern.as_deref())
    .bind(params.page_size)
    .bind(params.offset)
    .fetch_all(pool)
    .await
    .map_err(sql_error)?;

    let items = rows
        .iter()
        .map(|row| {
            let seats_purchased = integer_cell(row, "seats_purchased").max(1);
            let seats_used = integer_cell(row, "seats_used").max(0);
            AdminTeamSubscriptionItem {
                subscription_id: string_cell(row, "subscription_id"),
                organization_id: string_cell(row, "organization_id"),
                plan_id: string_cell(row, "plan_id"),
                plan_name: optional_string_cell(row, "plan_name")
                    .filter(|value| !value.trim().is_empty()),
                status: string_cell(row, "status"),
                starts_at: string_cell(row, "starts_at"),
                expires_at: string_cell(row, "expires_at"),
                seats_purchased,
                seats_used,
                seats_available: (seats_purchased - seats_used).max(0),
                seat_policy: match string_cell(row, "seat_policy").as_str() {
                    "flex_overflow" => "flex_overflow".to_owned(),
                    _ => "strict".to_owned(),
                },
                auto_assign_seat: integer_cell(row, "auto_assign_seat") != 0,
                owner_user_id: string_cell(row, "owner_user_id"),
                organization_binding_status: string_cell(row, "organization_binding_status"),
                created_at: string_cell(row, "created_at"),
                updated_at: string_cell(row, "updated_at"),
            }
        })
        .collect();
    Ok(offset_page(items, total, params))
}

/// Admin/ops organization seat assignment page.
///
/// Unlike the app-surface read this is not bounded by `seats_purchased`: a
/// `flex_overflow` subscription may hold more active assignments than purchased
/// seats, and the ops surface must be able to see (and repair) them.
async fn list_admin_team_seats(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    query: ListAdminTeamSeatsQuery,
) -> AppMembershipResult<SdkWorkPageData<AdminTeamSeatItem>> {
    let params = MembershipListQuery {
        page: query.page,
        page_size: query.page_size,
        cursor: None,
        category: None,
        audience: None,
    }
    .offset_params();
    let tenant_id = tenant_id_text(query.subject.tenant_id);
    let organization_id = query.organization_id.trim();
    if organization_id.is_empty() {
        return Err(CommerceServiceError::validation(
            "team_subscription_inactive: organization id is required",
        ));
    }
    let team_scope = admin_team_scope(&query.subject, organization_id)?;
    let resolved = require_team_seat_scope(
        organization_directory,
        &team_scope,
        organization_capability::TEAM_SEAT_READ,
    )
    .await?;
    let q = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let state_filter = validate_seat_state_filter(query.state.as_deref())?;
    let source_filter = validate_seat_source_filter(query.source.as_deref())?;

    let subscription_id = sqlx::query_scalar::<_, String>(
        r#"
        SELECT id
        FROM membership_subscription
        WHERE tenant_id = CAST($1 AS TEXT)
          AND category = 'token'
          AND subject_type = 'organization'
          AND subject_id = CAST($2 AS TEXT)
        ORDER BY created_at DESC, id DESC
        LIMIT 1
        "#,
    )
    .bind(&tenant_id)
    .bind(organization_id)
    .fetch_optional(pool)
    .await
    .map_err(sql_error)?;
    let Some(subscription_id) = subscription_id else {
        return Ok(offset_page(Vec::new(), 0, params));
    };
    let (all_organization, visible_users) = visible_team_seat_user_ids(
        pool,
        organization_directory,
        &team_scope,
        &resolved,
        &subscription_id,
    )
    .await?;
    let search_ids = match q {
        Some(needle) => {
            let candidates = if all_organization {
                occupied_seat_user_ids(pool, &tenant_id, &subscription_id).await?
            } else {
                visible_users.clone()
            };
            Some(
                scoped_seat_search_user_ids(
                    organization_directory,
                    &tenant_id,
                    organization_id,
                    &resolved,
                    &candidates,
                    needle,
                )
                .await?,
            )
        }
        None => None,
    };
    let restrict_users: Vec<String> = search_ids
        .clone()
        .unwrap_or_else(|| visible_users.clone());
    let unrestricted = all_organization && search_ids.is_none();

    let total: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM membership_seat_assignment sa
        WHERE sa.tenant_id = CAST($1 AS TEXT)
          AND sa.subscription_id = $2
          AND sa.state IN ('active', 'suspended')
          AND ($3::BOOLEAN OR sa.user_id = ANY(CAST($4 AS TEXT[])))
          AND ($5::TEXT IS NULL OR sa.state = $5)
          AND (
              $6::TEXT IS NULL
              OR EXISTS (
                  SELECT 1
                  FROM membership_seat_source_claim c
                  WHERE c.tenant_id = sa.tenant_id
                    AND c.subscription_id = sa.subscription_id
                    AND c.assignment_id = sa.id
                    AND c.state = 'active'
                    AND c.source_type = $6
              )
          )
        "#,
    )
    .bind(&tenant_id)
    .bind(&subscription_id)
    .bind(unrestricted)
    .bind(restrict_users.as_slice())
    .bind(state_filter.as_deref())
    .bind(source_filter.as_deref())
    .fetch_one(pool)
    .await
    .map_err(sql_error)?;

    let rows = sqlx::query(
        r#"
        SELECT
            CAST(sa.id AS TEXT) AS id,
            sa.user_id,
            sa.membership_id,
            CAST(sa.seat_no AS INTEGER) AS seat_no,
            CAST(sa.assigned_at AS TEXT) AS assigned_at,
            sa.state,
            sa.member_display_name,
            sa.assigned_by_user_id,
            sa.first_source AS first_source
        FROM membership_seat_assignment sa
        WHERE sa.tenant_id = CAST($1 AS TEXT)
          AND sa.subscription_id = $2
          AND sa.state IN ('active', 'suspended')
          AND ($3::BOOLEAN OR sa.user_id = ANY(CAST($4 AS TEXT[])))
          AND ($5::TEXT IS NULL OR sa.state = $5)
          AND (
              $6::TEXT IS NULL
              OR EXISTS (
                  SELECT 1
                  FROM membership_seat_source_claim c
                  WHERE c.tenant_id = sa.tenant_id
                    AND c.subscription_id = sa.subscription_id
                    AND c.assignment_id = sa.id
                    AND c.state = 'active'
                    AND c.source_type = $6
              )
          )
        ORDER BY sa.created_at DESC, sa.id DESC
        LIMIT $7 OFFSET $8
        "#,
    )
    .bind(&tenant_id)
    .bind(&subscription_id)
    .bind(unrestricted)
    .bind(restrict_users.as_slice())
    .bind(state_filter.as_deref())
    .bind(source_filter.as_deref())
    .bind(params.page_size)
    .bind(params.offset)
    .fetch_all(pool)
    .await
    .map_err(sql_error)?;

    let assignment_ids = rows
        .iter()
        .map(|row| string_cell(row, "id"))
        .collect::<Vec<_>>();
    let sources = crate::team_seat_claims::load_supporting_sources_map(
        pool,
        &tenant_id,
        &subscription_id,
        &assignment_ids,
    )
    .await?;
    let page_user_ids: Vec<String> = rows
        .iter()
        .map(|row| string_cell(row, "user_id"))
        .collect();
    let identities = project_scoped_seat_identities(
        organization_directory,
        &tenant_id,
        organization_id,
        &resolved,
        &page_user_ids,
    )
    .await?;
    let items = rows
        .iter()
        .map(|row| {
            let assignment_id = string_cell(row, "id");
            let supporting = sources.get(&assignment_id).cloned().unwrap_or_default();
            let user_id = string_cell(row, "user_id");
            let snapshot = optional_string_cell(row, "member_display_name")
                .filter(|value| !value.trim().is_empty());
            let identity = seat_identity_display(identities.get(&user_id), snapshot.as_deref());
            AdminTeamSeatItem {
                assignment_id,
                user_id,
                membership_id: optional_string_cell(row, "membership_id"),
                seat_no: integer_cell(row, "seat_no") as i64,
                assigned_at: string_cell(row, "assigned_at"),
                state: string_cell(row, "state"),
                member_display_name: snapshot.or(identity.name.clone()),
                assigned_by_user_id: optional_string_cell(row, "assigned_by_user_id")
                    .filter(|value| !value.trim().is_empty()),
                supporting_count: supporting.len() as i64,
                primary_source: crate::team_seat_claims::primary_source(&supporting),
                supporting_sources: supporting,
                first_source: optional_string_cell(row, "first_source"),
                member_name: identity.name,
                member_username: identity.username,
                member_one_id: identity.one_id,
                member_email: identity.email,
                member_phone: identity.phone,
            }
        })
        .collect();
    Ok(offset_page(items, total, params))
}

/// Loads one organization (team) subscription ops row.
///
/// Mirrors the projection used by [`list_admin_team_subscriptions`] so the
/// policy mutation returns exactly what the following list read would show.
async fn load_admin_team_subscription(
    pool: &PgPool,
    tenant_id: i64,
    organization_id: &str,
) -> AppMembershipResult<Option<AdminTeamSubscriptionItem>> {
    let tenant_id = tenant_id_text(tenant_id);
    let row = sqlx::query(
        r#"
        SELECT
            ms.id AS subscription_id,
            ms.subject_id AS organization_id,
            ms.plan_id AS plan_id,
            l.name AS plan_name,
            ms.status,
            CAST(ms.starts_at AS TEXT) AS starts_at,
            CAST(ms.expires_at AS TEXT) AS expires_at,
    CAST(ms.updated_at AS TEXT) AS updated_at,
            CAST(COALESCE(ms.seats_purchased, 0) AS INTEGER) AS seats_purchased,
            CAST(COALESCE(ms.seats_used, 0) AS INTEGER) AS seats_used,
            ms.seat_policy,
            CAST(COALESCE(ms.auto_assign_seat, 1) AS INTEGER) AS auto_assign_seat,
            ms.owner_user_id,
            COALESCE(ms.organization_binding_status, 'bound') AS organization_binding_status,
            CAST(ms.created_at AS TEXT) AS created_at,
            CAST(ms.updated_at AS TEXT) AS updated_at
        FROM membership_subscription ms
        LEFT JOIN membership_plan l ON l.id = ms.plan_id
        WHERE ms.tenant_id = CAST($1 AS TEXT)
          AND ms.category = 'token'
          AND ms.subject_type = 'organization'
          AND ms.subject_id = CAST($2 AS TEXT)
        -- Current-subscription resolution shared with the app readers:
        -- latest expiry wins, then latest creation. (The paginated admin
        -- list above keeps creation order; this LIMIT 1 read must name
        -- the same subscription the app surface licenses seats against.)
        ORDER BY ms.expires_at DESC, ms.created_at DESC, ms.id DESC
        LIMIT 1
        "#,
    )
    .bind(&tenant_id)
    .bind(organization_id.trim())
    .fetch_optional(pool)
    .await
    .map_err(sql_error)?;
    Ok(row.as_ref().map(|row| {
        let seats_purchased = integer_cell(row, "seats_purchased").max(0);
        let seats_used = integer_cell(row, "seats_used").max(0);
        AdminTeamSubscriptionItem {
            subscription_id: string_cell(row, "subscription_id"),
            organization_id: string_cell(row, "organization_id"),
            plan_id: string_cell(row, "plan_id"),
            plan_name: optional_string_cell(row, "plan_name")
                .filter(|value| !value.trim().is_empty()),
            status: string_cell(row, "status"),
            starts_at: string_cell(row, "starts_at"),
            expires_at: string_cell(row, "expires_at"),
            seats_purchased,
            seats_used,
            seats_available: (seats_purchased - seats_used).max(0),
            seat_policy: match string_cell(row, "seat_policy").as_str() {
                "flex_overflow" => "flex_overflow".to_owned(),
                _ => "strict".to_owned(),
            },
            auto_assign_seat: integer_cell(row, "auto_assign_seat") != 0,
            owner_user_id: string_cell(row, "owner_user_id"),
            organization_binding_status: string_cell(row, "organization_binding_status"),
            created_at: string_cell(row, "created_at"),
            updated_at: string_cell(row, "updated_at"),
        }
    }))
}

async fn load_admin_membership_plan(
    pool: &PgPool,
    tenant_id: i64,
    plan_id: &str,
) -> AppMembershipResult<AdminMembershipPlanItem> {
    let tenant_id = tenant_id_text(tenant_id);
    let rows = sqlx::query(
        r#"
        SELECT
            p.id,
            p.plan_no AS plan_no,
            p.name,
            CAST(p.rank AS INTEGER) AS rank,
            p.status,
            p.category AS category,
            p.audience AS audience,
            CAST(COALESCE(p.gift_quota_amount, 0) AS INTEGER) AS gift_quota_amount,
            p.description AS description,
            CAST((
                SELECT COUNT(*)
                FROM membership_package mp
                WHERE mp.plan_id = p.id
                  AND mp.tenant_id = p.tenant_id
                  AND mp.status <> 'disabled'
            ) AS INTEGER) AS package_count,
            COALESCE((
                SELECT array_agg(DISTINCT COALESCE(NULLIF(mp.recurrence_cycle, ''), g.billing_cycle))
                FROM membership_package mp
                JOIN membership_package_group g
                  ON g.id = mp.package_group_id
                 AND g.tenant_id = mp.tenant_id
                WHERE mp.plan_id = p.id
                  AND mp.tenant_id = p.tenant_id
                  AND mp.status <> 'disabled'
            ), ARRAY[]::text[]) AS billing_cycles,
            CAST(p.created_at AS TEXT) AS created_at,
            CAST(p.updated_at AS TEXT) AS updated_at,
            b.id AS plan_benefit_id,
            b.benefit_code,
            CAST(b.grant_quantity AS TEXT) AS grant_quantity,
            b.usage_policy,
            d.name AS benefit_name,
            d.benefit_type,
            d.description AS benefit_description,
            q.qualification_code,
            q.sort_weight AS qualification_sort_weight,
            qd.name AS qualification_name,
            qd.qualification_type AS qualification_type,
            qd.description AS qualification_description,
            q.status AS qualification_status
        FROM membership_plan p
        LEFT JOIN membership_plan_version v
            ON v.plan_id = p.id
           AND v.tenant_id = p.tenant_id
           AND v.lifecycle_status = 'published'
        LEFT JOIN membership_plan_benefit b
            ON b.plan_version_id = v.id
           AND b.tenant_id = p.tenant_id
           AND b.status = 'active'
        LEFT JOIN membership_benefit_definition d
            ON d.id = b.benefit_id
           AND d.tenant_id = b.tenant_id
        LEFT JOIN membership_plan_qualification q
            ON q.plan_version_id = v.id
           AND q.tenant_id = p.tenant_id
           AND q.status = 'active'
        LEFT JOIN membership_qualification_definition qd
            ON qd.id = q.qualification_id
           AND qd.tenant_id = q.tenant_id
        WHERE p.tenant_id = $1
          AND (p.id = $2 OR p.plan_no = $2)
        ORDER BY b.sort_weight ASC, b.id ASC, q.sort_weight ASC, q.qualification_code ASC
        "#,
    )
    .bind(&tenant_id)
    .bind(plan_id)
    .fetch_all(pool)
    .await
    .map_err(sql_error)?;
    admin_plans_from_rows(&rows)
        .into_iter()
        .next()
        .ok_or_else(|| CommerceServiceError::not_found("membership plan was not found"))
}

async fn load_admin_membership_package(
    pool: &PgPool,
    tenant_id: i64,
    package_id: &str,
) -> AppMembershipResult<AdminMembershipPackageItem> {
    let tenant_id = tenant_id_text(tenant_id);
    let row = sqlx::query(
        r#"
        SELECT id, category, audience, package_no, external_id AS external_id, package_group_id AS package_group_id, plan_id AS plan_id, name, CAST(price_amount AS TEXT) AS price_amount,
               currency_code, duration_days AS duration_days,
               CAST(COALESCE(seat_min, 1) AS INTEGER) AS seat_min,
               CAST(COALESCE(seat_max, 500) AS INTEGER) AS seat_max,
               CAST(COALESCE(seat_points_amount, 0) AS INTEGER) AS seat_points_amount,
               seat_credit_monthly_amount, seat_credit_policy_version,
               recurrence_cycle AS billing_cycle, COALESCE(discount, 100)::bigint AS discount, status,
               CAST(created_at AS TEXT) AS created_at, CAST(updated_at AS TEXT) AS updated_at
        FROM membership_package
        WHERE tenant_id = $1
          AND (id = $2 OR package_no = $2)
        LIMIT 1
        "#,
    )
    .bind(&tenant_id)
    .bind(package_id)
    .fetch_optional(pool)
    .await
    .map_err(sql_error)?
    .ok_or_else(|| CommerceServiceError::not_found("membership package was not found"))?;
    Ok(map_admin_package(&row))
}

async fn load_admin_membership_package_group(
    pool: &PgPool,
    tenant_id: i64,
    package_group_id: &str,
) -> AppMembershipResult<AdminMembershipPackageGroupItem> {
    let tenant_id = tenant_id_text(tenant_id);
    let row = sqlx::query(
        r#"
        SELECT id, category, audience, group_no, name, description, billing_cycle, duration_days,
               sort_weight, status
        FROM membership_package_group
        WHERE tenant_id = $1
          AND (id = $2 OR group_no = $2)
        LIMIT 1
        "#,
    )
    .bind(&tenant_id)
    .bind(package_group_id)
    .fetch_optional(pool)
    .await
    .map_err(sql_error)?
    .ok_or_else(|| CommerceServiceError::not_found("membership package group was not found"))?;
    Ok(map_admin_package_group(&row))
}
async fn load_admin_membership(
    pool: &PgPool,
    query: &RetrieveAdminMembershipMemberQuery,
) -> AppMembershipResult<AdminMembershipMemberItem> {
    let row = sqlx::query(
        r#"
        SELECT m.id, m.owner_user_id, m.status, CAST(m.starts_at AS TEXT) AS starts_at,
               CAST(m.expires_at AS TEXT) AS expires_at, l.plan_no AS plan_no, m.plan_id AS plan_id
        FROM membership_subscription m
        LEFT JOIN membership_plan l ON l.id = m.plan_id
        WHERE m.tenant_id = CAST($1 AS TEXT)
          AND m.organization_id = CAST($2 AS TEXT)
          AND m.id = $3
        LIMIT 1
        "#,
    )
    .bind(query.subject.tenant_id)
    .bind(query.subject.organization_id)
    .bind(&query.membership_id)
    .fetch_optional(pool)
    .await
    .or_else(none_when_read_model_is_missing)?
    .ok_or_else(|| CommerceServiceError::not_found("membership membership was not found"))?;
    Ok(map_admin_membership(&row))
}

/// Ensures the membership plan referenced by an admin package mutation
/// Ensures the referenced plan exists before a package write, provisioning it
/// when an external integration identifies plans by their own stable code
/// (e.g. circle tier publishing). Provisioned placeholders get a readable
/// display name derived from the stable code and the package's category, and
/// carry an auto-provisioned description so operators can rename them in the
/// admin console.
async fn ensure_admin_plan_exists(
    pool: &PgPool,
    tenant_id: &str,
    organization_id: &str,
    plan_id: &str,
    category: &str,
    requested_at: &str,
) -> AppMembershipResult<()> {
    let exists: Option<i32> =
        sqlx::query_scalar("SELECT 1 FROM membership_plan WHERE id = $1 OR plan_no = $1 LIMIT 1")
            .bind(plan_id)
            .fetch_optional(pool)
            .await
            .map_err(sql_error)?;
    if exists.is_some() {
        return Ok(());
    }
    let display_name = humanize_provision_name(plan_id);
    sqlx::query(
        r#"
        INSERT INTO membership_plan
            (id, tenant_id, organization_id, category, plan_no, plan_code, name, rank, description, status, created_at, updated_at)
        VALUES
            ($1, $2, $3, $4, $5, $5, $6, 0, $7, 'inactive', $8::timestamptz, $8::timestamptz)
        ON CONFLICT (id) DO NOTHING
        "#,
    )
    .bind(plan_id)
    .bind(tenant_id)
    .bind(organization_id)
    .bind(category)
    .bind(plan_id)
    .bind(&display_name)
    .bind(AUTO_PROVISIONED_DESCRIPTION)
    .bind(requested_at)
    .execute(pool)
    .await
    .map_err(|error| store_error("failed to provision membership plan", error))?;
    upsert_admin_membership_plan_version(
        pool,
        tenant_id,
        organization_id,
        plan_id,
        &admin_plan_version_id(plan_id),
        plan_id,
        requested_at,
    )
    .await
}

async fn ensure_admin_membership_plan_version(
    pool: &PgPool,
    tenant_id: &str,
    organization_id: &str,
    plan_id_or_no: &str,
    title: &str,
    requested_at: &str,
) -> AppMembershipResult<String> {
    let row = sqlx::query(
        r#"
        SELECT id
        FROM membership_plan
        WHERE tenant_id = $1
          AND (id = $2 OR plan_no = $2)
        ORDER BY CASE WHEN id = $2 THEN 0 ELSE 1 END
        LIMIT 1
        "#,
    )
    .bind(tenant_id)
    .bind(plan_id_or_no)
    .fetch_optional(pool)
    .await
    .map_err(sql_error)?
    .ok_or_else(|| CommerceServiceError::not_found("membership target plan was not found"))?;
    let plan_id = string_cell(&row, "id");
    let existing: Option<String> = sqlx::query_scalar(
        r#"
        SELECT id
        FROM membership_plan_version
        WHERE plan_id = $1
          AND lifecycle_status = 'published'
        ORDER BY version_no DESC, id DESC
        LIMIT 1
        "#,
    )
    .bind(&plan_id)
    .fetch_optional(pool)
    .await
    .map_err(sql_error)?;
    if let Some(version_id) = existing {
        return Ok(version_id);
    }
    let version_id = admin_plan_version_id(&plan_id);
    upsert_admin_membership_plan_version(
        pool,
        tenant_id,
        organization_id,
        &plan_id,
        &version_id,
        title,
        requested_at,
    )
    .await?;
    Ok(version_id)
}

async fn upsert_admin_membership_plan_version(
    pool: &PgPool,
    tenant_id: &str,
    organization_id: &str,
    plan_id: &str,
    plan_version_id: &str,
    title: &str,
    requested_at: &str,
) -> AppMembershipResult<()> {
    sqlx::query(
        r#"
        INSERT INTO membership_plan_version
            (id, tenant_id, organization_id, plan_id, version_no, title, description, lifecycle_status, effective_from, effective_to, published_at, created_at, updated_at)
        VALUES
            ($1, $2, $3, $4, 'v1', $5, NULL, 'published', $6::timestamptz, NULL, $6::timestamptz, $6::timestamptz, $6::timestamptz)
        ON CONFLICT(tenant_id, plan_id, version_no) DO UPDATE SET
            id = excluded.id,
            title = excluded.title,
            lifecycle_status = excluded.lifecycle_status,
            published_at = excluded.published_at,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(plan_version_id)
    .bind(tenant_id)
    .bind(organization_id)
    .bind(plan_id)
    .bind(title)
    .bind(requested_at)
    .execute(pool)
    .await
    .map_err(|error| store_error("failed to upsert membership plan version", error))?;
    Ok(())
}

async fn replace_admin_plan_benefits(
    pool: &PgPool,
    tenant_id: &str,
    organization_id: &str,
    plan_id: &str,
    plan_version_id: &str,
    benefits: &[AppMembershipBenefitItem],
    requested_at: &str,
) -> AppMembershipResult<()> {
    sqlx::query(
        "DELETE FROM membership_plan_benefit \
         WHERE plan_version_id = $1 AND tenant_id = $2 AND organization_id = $3",
    )
    .bind(plan_version_id)
    .bind(tenant_id)
    .bind(organization_id)
    .execute(pool)
    .await
    .map_err(|error| store_error("failed to clear membership plan benefits", error))?;
    for (index, benefit) in benefits.iter().enumerate() {
        let benefit_code = admin_benefit_code(benefit, index + 1);
        let benefit_id = membership_benefit_definition_id_for_code(&benefit_code);
        let benefit_type = benefit
            .r#type
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .map(normalize_benefit_type_storage)
            .unwrap_or("quota");
        sqlx::query(
            r#"
            INSERT INTO membership_benefit_definition
                (id, tenant_id, organization_id, benefit_code, name, benefit_type, value_unit, measurement_type, description, status, created_at, updated_at)
            VALUES
                ($1, $2, $3, $4, $5, $6, 'count', 'counter', $7, 'active', $8::timestamptz, $8::timestamptz)
            ON CONFLICT(tenant_id, organization_id, benefit_code) DO UPDATE SET
                id = excluded.id,
                name = excluded.name,
                benefit_type = excluded.benefit_type,
                description = excluded.description,
                status = excluded.status,
                updated_at = excluded.updated_at
            "#,
        )
        .bind(&benefit_id)
        .bind(tenant_id)
        .bind(organization_id)
        .bind(&benefit_code)
        .bind(&benefit.name)
        .bind(benefit_type)
        .bind(benefit.description.as_deref())
        .bind(requested_at)
        .execute(pool)
        .await
        .map_err(|error| store_error("failed to upsert benefit definition", error))?;

        let plan_benefit_id = format!("{plan_version_id}-benefit-{}", index + 1);
        let grant_quantity = benefit.usage_limit.unwrap_or(0).max(0).to_string();
        sqlx::query(
            r#"
            INSERT INTO membership_plan_benefit
                (id, tenant_id, organization_id, plan_id, plan_version_id, benefit_id, benefit_code, grant_quantity, grant_period, reset_policy, usage_policy, sort_weight, status, created_at, updated_at)
            VALUES
                ($1, $2, $3, $4, $5, $6, $7, $8, 'membership_period', NULL, $9, $10, 'active', $11::timestamptz, $11::timestamptz)
            "#,
        )
        .bind(&plan_benefit_id)
        .bind(tenant_id)
        .bind(organization_id)
        .bind(plan_id)
        .bind(plan_version_id)
        .bind(&benefit_id)
        .bind(&benefit_code)
        .bind(grant_quantity)
        .bind(benefit_type)
        .bind((index + 1) as i64)
        .bind(requested_at)
        .execute(pool)
        .await
        .map_err(|error| store_error("failed to upsert membership plan benefit", error))?;
    }
    Ok(())
}

/// Replaces the qualification set of one plan version.
///
/// Qualifications are catalog definitions plus a version-scoped binding. The
/// definition is upserted by stable code so re-saving a plan never forks a
/// qualification identity, and existing grants keep pointing at the code they
/// were issued with.
async fn replace_admin_plan_qualifications(
    pool: &PgPool,
    tenant_id: &str,
    organization_id: &str,
    plan_id: &str,
    plan_version_id: &str,
    qualifications: &[AdminMembershipQualificationItem],
    requested_at: &str,
) -> AppMembershipResult<()> {
    sqlx::query(
        "DELETE FROM membership_plan_qualification \
         WHERE plan_version_id = $1 AND tenant_id = $2 AND organization_id = $3",
    )
    .bind(plan_version_id)
    .bind(tenant_id)
    .bind(organization_id)
    .execute(pool)
    .await
    .map_err(|error| store_error("failed to clear membership plan qualifications", error))?;

    for (index, qualification) in qualifications.iter().enumerate() {
        let qualification_code = admin_qualification_code(qualification, index + 1);
        let qualification_id = format!(
            "qualification-definition-{}",
            storage_key(&qualification_code)
        );
        let qualification_type = qualification.qualification_type.trim().to_ascii_lowercase();
        let qualification_type = if matches!(
            qualification_type.as_str(),
            "investor" | "enterprise" | "membership" | "service"
        ) {
            qualification_type
        } else {
            "membership".to_owned()
        };
        let status = if qualification.status.trim().eq_ignore_ascii_case("inactive") {
            "inactive"
        } else {
            "active"
        };
        sqlx::query(
            r#"
            INSERT INTO membership_qualification_definition
                (id, tenant_id, organization_id, qualification_code, name,
                 qualification_type, description, status, created_at, updated_at)
            VALUES
                ($1, $2, $3, $4, $5, $6, $7, $8, $9::timestamptz, $9::timestamptz)
            ON CONFLICT(tenant_id, organization_id, qualification_code) DO UPDATE SET
                id = excluded.id,
                name = excluded.name,
                qualification_type = excluded.qualification_type,
                description = excluded.description,
                status = excluded.status,
                updated_at = excluded.updated_at
            "#,
        )
        .bind(&qualification_id)
        .bind(tenant_id)
        .bind(organization_id)
        .bind(&qualification_code)
        .bind(qualification.name.trim())
        .bind(&qualification_type)
        .bind(qualification.description.as_deref())
        .bind(status)
        .bind(requested_at)
        .execute(pool)
        .await
        .map_err(|error| store_error("failed to upsert qualification definition", error))?;

        let plan_qualification_id = format!("{plan_version_id}-qualification-{}", index + 1);
        sqlx::query(
            r#"
            INSERT INTO membership_plan_qualification
                (id, tenant_id, organization_id, plan_id, plan_version_id,
                 qualification_id, qualification_code, sort_weight, status,
                 created_at, updated_at)
            VALUES
                ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10::timestamptz, $10::timestamptz)
            "#,
        )
        .bind(&plan_qualification_id)
        .bind(tenant_id)
        .bind(organization_id)
        .bind(plan_id)
        .bind(plan_version_id)
        .bind(&qualification_id)
        .bind(&qualification_code)
        .bind((index + 1) as i64)
        .bind(status)
        .bind(requested_at)
        .execute(pool)
        .await
        .map_err(|error| store_error("failed to insert membership plan qualification", error))?;
    }
    Ok(())
}

/// Ensures the membership package group referenced by an admin package
/// mutation exists, creating it on first use (idempotent), so external
/// integrations can register packages under their own group code.
async fn ensure_admin_package_group_exists(
    pool: &PgPool,
    tenant_id: &str,
    organization_id: &str,
    package_group_id: &str,
    category: &str,
    audience: &str,
    duration_days: i64,
    requested_at: &str,
) -> AppMembershipResult<()> {
    let exists: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM membership_package_group WHERE id = $1 OR group_no = $1 LIMIT 1",
    )
    .bind(package_group_id)
    .fetch_optional(pool)
    .await
    .map_err(sql_error)?;
    if exists.is_some() {
        return Ok(());
    }
    let external_id = next_admin_package_group_external_id(pool).await?;
    let display_name = humanize_provision_name(package_group_id);
    sqlx::query(
        r#"
        INSERT INTO membership_package_group
            (id, tenant_id, organization_id, category, audience, external_id, group_no, name, description, billing_cycle, duration_days, display_channel, sort_weight, status, created_at, updated_at)
        VALUES
            ($1, $2, $3, $4, $12, $5, $6, $7, $8, $9, $10, 'app', 0, 'inactive', $11::timestamptz, $11::timestamptz)
        ON CONFLICT (id) DO NOTHING
        "#,
    )
    .bind(package_group_id)
    .bind(tenant_id)
    .bind(organization_id)
    .bind(category)
    .bind(external_id)
    .bind(package_group_id)
    .bind(&display_name)
    .bind(AUTO_PROVISIONED_DESCRIPTION)
    .bind(recurrence_cycle_from_duration(duration_days))
    .bind(duration_days)
    .bind(requested_at)
    .bind(audience)
    .execute(pool)
    .await
    .map_err(|error| store_error("failed to provision membership package group", error))?;
    Ok(())
}

/// Validates that a package's category and audience are consistent with its
/// package group and plan, and returns the package audience.
///
/// Catalog classification must stay coherent within a plan family, so a
/// category mismatch is rejected. Audience coherence matters just as much: a
/// package binds "who can buy" (the plan audience) to "how it is sold" (the
/// group billing cycle and audience), so a `team` plan sold through a
/// `personal` group would be unbuyable. The package group owns the audience for
/// the packages it contains, so the group value is the one returned.
async fn validate_package_catalog_consistency(
    pool: &PgPool,
    tenant_id: &str,
    package_group_id: &str,
    plan_id: &str,
    category: &str,
) -> AppMembershipResult<String> {
    let row = sqlx::query(
        r#"
        SELECT g.category AS group_category,
               COALESCE(g.audience, 'personal') AS group_audience,
               p.category AS plan_category,
               COALESCE(p.audience, 'personal') AS plan_audience
        FROM membership_package_group g
        CROSS JOIN membership_plan p
        WHERE g.tenant_id = $1
          AND (g.id = $2 OR g.group_no = $2)
          AND p.tenant_id = $1
          AND (p.id = $3 OR p.plan_no = $3)
        LIMIT 1
        "#,
    )
    .bind(tenant_id)
    .bind(package_group_id)
    .bind(plan_id)
    .fetch_optional(pool)
    .await
    .map_err(sql_error)?;
    let Some(row) = row else {
        return Ok("personal".to_owned());
    };
    let group_category = string_cell(&row, "group_category");
    let plan_category = string_cell(&row, "plan_category");
    if group_category != category || plan_category != category {
        return Err(CommerceServiceError::validation(format!(
            "membership package category `{category}` must match its package group (`{group_category}`) and plan (`{plan_category}`)"
        )));
    }
    let group_audience = string_cell(&row, "group_audience");
    let plan_audience = string_cell(&row, "plan_audience");
    if group_audience != plan_audience {
        return Err(CommerceServiceError::validation(format!(
            "membership package audience must match its package group (`{group_audience}`) and plan (`{plan_audience}`)"
        )));
    }
    Ok(group_audience)
}

/// Reads the catalog audience of a plan (`personal` when the plan is missing).
async fn admin_plan_audience(
    pool: &PgPool,
    tenant_id: &str,
    plan_id: &str,
) -> AppMembershipResult<String> {
    let audience: Option<String> = sqlx::query_scalar(
        r#"
        SELECT COALESCE(audience, 'personal')
        FROM membership_plan
        WHERE tenant_id = $1
          AND (id = $2 OR plan_no = $2)
        ORDER BY CASE WHEN id = $2 THEN 0 ELSE 1 END
        LIMIT 1
        "#,
    )
    .bind(tenant_id)
    .bind(plan_id)
    .fetch_optional(pool)
    .await
    .map_err(sql_error)?;
    Ok(audience.unwrap_or_else(|| "personal".to_owned()))
}

// The `external_id` columns are INT4: decode the MAX() result as i32 and
// keep the value i32 so the INSERT bind stays INT4-compatible.
async fn next_admin_package_external_id(pool: &PgPool) -> AppMembershipResult<i32> {
    let max_id: Option<i32> = sqlx::query_scalar("SELECT MAX(external_id) FROM membership_package")
        .fetch_one(pool)
        .await
        .map_err(sql_error)?;
    Ok(max_id.unwrap_or(0) + 1)
}

async fn next_admin_package_group_external_id(pool: &PgPool) -> AppMembershipResult<i32> {
    let max_id: Option<i32> =
        sqlx::query_scalar("SELECT MAX(external_id) FROM membership_package_group")
            .fetch_one(pool)
            .await
            .map_err(sql_error)?;
    Ok(max_id.unwrap_or(0) + 1)
}

async fn package_id_for_update(
    pool: &PgPool,
    tenant_id: &str,
    value: &str,
) -> AppMembershipResult<String> {
    let row = sqlx::query(
        r#"
        SELECT id
        FROM membership_package
        WHERE tenant_id = $1
          AND (id = $2 OR package_no = $2)
        LIMIT 1
        "#,
    )
    .bind(tenant_id)
    .bind(value)
    .fetch_optional(pool)
    .await
    .map_err(sql_error)?
    .ok_or_else(|| CommerceServiceError::not_found("membership package was not found"))?;
    Ok(string_cell(&row, "id"))
}

async fn package_group_external_id_for_update(
    pool: &PgPool,
    tenant_id: &str,
    value: &str,
) -> AppMembershipResult<String> {
    let row = sqlx::query(
        r#"
        SELECT id
        FROM membership_package_group
        WHERE tenant_id = $1
          AND (id = $2 OR group_no = $2)
        LIMIT 1
        "#,
    )
    .bind(tenant_id)
    .bind(value)
    .fetch_optional(pool)
    .await
    .map_err(sql_error)?
    .ok_or_else(|| CommerceServiceError::not_found("membership package group was not found"))?;
    Ok(string_cell(&row, "id"))
}

fn admin_plans_from_rows(rows: &[sqlx::postgres::PgRow]) -> Vec<AdminMembershipPlanItem> {
    let mut grouped = BTreeMap::<String, AdminMembershipPlanItem>::new();
    for row in rows.iter() {
        let id = string_cell(row, "id");
        let code = string_cell(row, "plan_no");
        let rank = integer_cell(row, "rank");
        let plan = grouped
            .entry(id.clone())
            .or_insert_with(|| AdminMembershipPlanItem {
                id,
                category: string_cell(row, "category"),
                audience: catalog_audience_cell(row, "audience"),
                code: code.clone(),
                name: string_cell(row, "name"),
                rank: if rank == 0 {
                    plan_rank_from_code(&code)
                } else {
                    rank
                },
                benefits: Vec::new(),
                qualifications: Vec::new(),
                gift_quota_points: integer_cell(row, "gift_quota_amount").max(0),
                package_count: integer_cell(row, "package_count"),
                billing_cycles: canonical_billing_cycles_cell(row, "billing_cycles"),
                description: optional_string_cell(row, "description"),
                status: string_cell(row, "status"),
                visible_on_storefront: row.try_get("visible_on_storefront").unwrap_or(true),
                created_at: string_cell(row, "created_at"),
                updated_at: string_cell(row, "updated_at"),
            });
        if let Some(benefit) = plan_benefit_from_row(row, (plan.benefits.len() + 1) as i64) {
            if !plan
                .benefits
                .iter()
                .any(|item| item.benefit_key.as_deref() == benefit.benefit_key.as_deref())
            {
                plan.benefits.push(benefit);
            }
        }
        if let Some(qualification) = plan_qualification_from_row(row) {
            if !plan
                .qualifications
                .iter()
                .any(|item| item.code == qualification.code)
            {
                plan.qualifications.push(qualification);
            }
        }
    }
    let mut plans = grouped.into_values().collect::<Vec<_>>();
    // Keep the configured tier rank first; tied ranks fall back to newest.
    plans.sort_by(|left, right| {
        left.rank
            .cmp(&right.rank)
            .then_with(|| right.created_at.cmp(&left.created_at))
            .then_with(|| right.id.cmp(&left.id))
    });
    plans
}

fn map_admin_package(row: &sqlx::postgres::PgRow) -> AdminMembershipPackageItem {
    let discount = integer_cell(row, "discount");
    let duration_days = integer_cell(row, "duration_days");
    AdminMembershipPackageItem {
        id: string_cell(row, "id"),
        category: string_cell(row, "category"),
        audience: catalog_audience_cell(row, "audience"),
        billing_cycle: canonical_billing_cycle_cell(row, "billing_cycle", duration_days),
        external_id: integer_cell(row, "external_id"),
        code: string_cell(row, "package_no"),
        package_group_id: string_cell(row, "package_group_id"),
        plan_id: string_cell(row, "plan_id"),
        name: string_cell(row, "name"),
        price_amount: decimal_string(
            &string_cell(row, "price_amount"),
            "membership package price",
        )
        .unwrap_or_else(|_| string_cell(row, "price_amount")),
        currency_code: string_cell(row, "currency_code"),
        duration_days,
        seat_min: integer_cell(row, "seat_min").max(1),
        seat_max: integer_cell(row, "seat_max").max(integer_cell(row, "seat_min").max(1)),
        seat_points_amount: integer_cell(row, "seat_points_amount").max(0),
        seat_credit_monthly_amount: row
            .try_get::<Option<i32>, _>("seat_credit_monthly_amount")
            .ok()
            .flatten()
            .map(i64::from),
        seat_credit_policy_version: optional_string_cell(row, "seat_credit_policy_version"),
        // Reads fall back to no discount (100) whenever the column is missing
        // or carries an out-of-range value; clamping to the range would
        // silently turn bad data into a 1% price.
        discount: if (1..=100).contains(&discount) {
            discount
        } else {
            100
        },
        status: string_cell(row, "status"),
        created_at: string_cell(row, "created_at"),
        updated_at: string_cell(row, "updated_at"),
    }
}

fn validate_admin_package_seat_credit_mutation(
    input: &crate::AdminMembershipPackageMutation,
    audience: &str,
) -> AppMembershipResult<()> {
    if input.seat_credit_monthly_amount.is_some() != input.seat_credit_policy_version.is_some() {
        return Err(CommerceServiceError::validation(
            "membership seat credit monthly amount and policy version must be supplied together",
        ));
    }
    if let Some(amount) = input.seat_credit_monthly_amount {
        if amount < 0 || audience != "team" {
            return Err(CommerceServiceError::validation(
                "membership monthly seat credit policy must be non-negative and applies only to team packages",
            ));
        }
        if input
            .seat_credit_policy_version
            .as_deref()
            .map(|value| value.trim().is_empty() || value.chars().count() > 128)
            .unwrap_or(true)
        {
            return Err(CommerceServiceError::validation(
                "membership seat credit policy version must be 1..128 characters",
            ));
        }
    }
    Ok(())
}

fn map_admin_package_group(row: &sqlx::postgres::PgRow) -> AdminMembershipPackageGroupItem {
    AdminMembershipPackageGroupItem {
        id: string_cell(row, "id"),
        category: string_cell(row, "category"),
        audience: catalog_audience_cell(row, "audience"),
        code: string_cell(row, "group_no"),
        name: string_cell(row, "name"),
        description: optional_string_cell(row, "description"),
        billing_cycle: string_cell(row, "billing_cycle"),
        duration_days: integer_cell(row, "duration_days"),
        sort_weight: integer_cell(row, "sort_weight"),
        status: string_cell(row, "status"),
    }
}

fn map_admin_membership(row: &sqlx::postgres::PgRow) -> AdminMembershipMemberItem {
    AdminMembershipMemberItem {
        id: string_cell(row, "id"),
        owner_user_id: string_cell(row, "owner_user_id"),
        plan_code: optional_string_cell(row, "plan_no")
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| string_cell(row, "plan_id")),
        status: admin_membership_status(&string_cell(row, "status")).to_owned(),
        started_at: string_cell(row, "starts_at"),
        expires_at: string_cell(row, "expires_at"),
    }
}

fn map_admin_entitlement(row: &sqlx::postgres::PgRow) -> AdminMembershipEntitlementItem {
    let granted = parse_points_amount(&string_cell(row, "granted_quantity"));
    let used = parse_points_amount(&string_cell(row, "used_quantity"));
    AdminMembershipEntitlementItem {
        id: string_cell(row, "id"),
        code: string_cell(row, "entitlement_code"),
        plan_id: string_cell(row, "plan_id"),
        membership_id: string_cell(row, "membership_id"),
        quota: granted.to_string(),
        status: if granted > 0 && used >= granted {
            "exhausted".to_owned()
        } else {
            "active".to_owned()
        },
    }
}

fn admin_membership_status(status: &str) -> &'static str {
    match status.trim().to_ascii_lowercase().as_str() {
        "active" => "active",
        "expired" => "expired",
        "suspended" => "suspended",
        "cancelled" => "cancelled",
        _ => "inactive",
    }
}

fn recurrence_cycle_from_duration(duration_days: i64) -> &'static str {
    match duration_days {
        365.. => "year",
        30..=364 => "month",
        7..=29 => "week",
        _ => "day",
    }
}

/// Description stamped on auto-provisioned plan/group placeholders so
/// operators can recognise and rename them in the admin console.
const AUTO_PROVISIONED_DESCRIPTION: &str =
    "Auto-provisioned by an external integration; rename in the admin console.";

/// Normalises a benefit type into the database CHECK vocabulary
/// (`points | feature | queue | quota | service`). Legacy `discount` values
/// map to `service` so rows from older admin forms keep persisting instead of
/// failing the CHECK constraint.
fn normalize_benefit_type_storage(value: &str) -> &'static str {
    match value.trim().to_ascii_lowercase().as_str() {
        "points" => "points",
        "feature" => "feature",
        "queue" => "queue",
        "service" | "discount" => "service",
        _ => "quota",
    }
}

/// Turns a stable integration code (kebab-case, snake_case, or bare words)
/// into a readable display name for auto-provisioned placeholders:
/// `plan-circle-membership` -> `Plan Circle Membership`.
fn humanize_provision_name(code: &str) -> String {
    let mut words = Vec::new();
    for part in code.split(['-', '_', ' ']) {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut chars = trimmed.chars();
        let head = chars.next().unwrap_or_default().to_ascii_uppercase();
        words.push(format!("{head}{}", chars.as_str()));
    }
    if words.is_empty() {
        return code.to_owned();
    }
    words.join(" ")
}

async fn load_info(
    pool: &PgPool,
    subject: Option<AppMembershipSubject>,
) -> AppMembershipResult<AppMembershipInfoResponse> {
    let membership = match subject {
        Some(subject) => load_current_membership(pool, subject).await?,
        None => None,
    };
    let points = load_points_balance(pool, subject).await?;
    match membership {
        Some(membership) => {
            // 实时到期降级：行状态仍为 active 但已过到期时间 → 按 expired 呈现。
            // 生命周期扫描已经写入的 grace_period 必须原样呈现：宽限期是
            // 续费的合法窗口，客户端据此下 renew/upgrade 而不是新购。
            let membership_status = if membership.status == "grace_period" {
                "grace_period".to_owned()
            } else if membership_expired(&membership.expires_at) {
                "expired".to_owned()
            } else {
                membership.status.clone()
            };
            Ok(AppMembershipInfoResponse {
                plan_rank: membership.rank,
                plan_name: membership.plan_name,
                membership_status,
                started_at: Some(membership.starts_at),
                expires_at: Some(membership.expires_at.clone()),
                remaining_days: remaining_days(&membership.expires_at),
                total_days: None,
                total_spent: Some(membership.total_spent),
                points: Some(points.available_points),
                growth_value: Some(points.available_points),
                upgrade_growth_value: None,
                benefits: membership.benefits,
            })
        }
        None => {
            let benefits = load_benefits_list(pool, subject, Some(0))
                .await
                .unwrap_or_default();
            Ok(AppMembershipInfoResponse {
                plan_rank: 0,
                plan_name: "Free".to_owned(),
                membership_status: "free".to_owned(),
                started_at: None,
                expires_at: None,
                remaining_days: None,
                total_days: None,
                total_spent: Some("0.00".to_owned()),
                points: Some(points.available_points),
                growth_value: Some(points.available_points),
                upgrade_growth_value: None,
                benefits,
            })
        }
    }
}

async fn load_status(
    pool: &PgPool,
    subject: Option<AppMembershipSubject>,
) -> AppMembershipResult<AppMembershipStatusResponse> {
    let membership = match subject {
        Some(subject) => load_current_membership(pool, subject).await?,
        None => None,
    };
    let points = load_points_balance(pool, subject).await?;
    Ok(AppMembershipStatusResponse {
        active: membership
            .as_ref()
            .map(|item| {
                item.rank > 0
                    && (item.status == "grace_period"
                        || (item.status != "expired" && !membership_expired(&item.expires_at)))
            })
            .unwrap_or(false),
        plan_rank: membership.as_ref().map(|item| item.rank).unwrap_or(0),
        expires_at: membership.map(|item| item.expires_at),
        point_balance: Some(points.available_points),
    })
}

/// 功能→所需会员等级映射（对齐 seed 计划 rank：free=0/basic=1/standard=2/premium=3/super=4）。
fn required_rank_for_feature(feature_code: &str) -> Option<i64> {
    let rank = match feature_code.trim().to_ascii_lowercase().as_str() {
        "ai_chat" => 1,
        "image_generation" => 2,
        "priority_speed_up" => 2,
        "priority_queue" => 3,
        "exclusive_model" => 3,
        _ => return None,
    };
    Some(rank)
}

/// 会员功能等级门槛校验：功能码解析所需等级（或请求显式指定），
/// 与实时会员状态比对，返回是否放行。
async fn check_feature_access(
    pool: &PgPool,
    query: FeatureAccessCheckQuery,
) -> AppMembershipResult<FeatureAccessCheckOutcome> {
    if query.subject.tenant_id <= 0 || query.subject.user_id <= 0 {
        return Err(CommerceServiceError::validation(
            "feature access check subject is invalid",
        ));
    }
    let required_rank = match (query.feature_code.as_deref(), query.required_rank) {
        (Some(feature), None) => required_rank_for_feature(feature).ok_or_else(|| {
            CommerceServiceError::validation("feature access check feature is not registered")
        })?,
        (_, Some(rank)) if rank >= 0 => rank,
        _ => {
            return Err(CommerceServiceError::validation(
                "feature access check requires a registered feature or a required level",
            ))
        }
    };
    let info = load_info(pool, Some(query.subject)).await?;
    let current_rank = info.plan_rank;
    let active = info.membership_status == "active" && current_rank > 0;
    let allowed = active && current_rank >= required_rank;
    Ok(FeatureAccessCheckOutcome {
        allowed,
        active,
        current_rank,
        required_rank,
        status: info.membership_status,
        expires_at: info.expires_at,
        reason: if allowed {
            None
        } else if !active {
            Some("membership is not active".to_owned())
        } else {
            Some("current membership level is below the required level".to_owned())
        },
    })
}

async fn load_benefits_list(
    pool: &PgPool,
    subject: Option<AppMembershipSubject>,
    plan_id: Option<i64>,
) -> AppMembershipResult<Vec<AppMembershipBenefitItem>> {
    let rank = resolve_plan_rank(pool, subject, plan_id).await?;
    Ok(load_stored_plan_by_rank(pool, rank)
        .await?
        .map(|plan| plan.benefits)
        .unwrap_or_default())
}

async fn load_benefits_page(
    pool: &PgPool,
    subject: Option<AppMembershipSubject>,
    plan_id: Option<i64>,
    query: MembershipListQuery,
) -> AppMembershipResult<SdkWorkPageData<AppMembershipBenefitItem>> {
    let rank = resolve_plan_rank(pool, subject, plan_id).await?;
    let params = query.offset_params();
    let page_size = params.page_size;
    let offset = params.offset;
    let (tenant_id, organization_id) = subject
        .map(|s| (s.tenant_id, s.organization_id))
        .unwrap_or((DEFAULT_CATALOG_TENANT_ID, DEFAULT_CATALOG_ORGANIZATION_ID));
    let total: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM membership_plan p
        JOIN membership_plan_version v
            ON v.plan_id = p.id
           AND v.tenant_id = p.tenant_id
           AND v.lifecycle_status = 'published'
        JOIN membership_plan_benefit b
            ON b.plan_version_id = v.id
           AND b.tenant_id = p.tenant_id
           AND b.status = 'active'
        WHERE (p.tenant_id = CAST($1 AS TEXT))
          AND (p.organization_id = CAST($2 AS TEXT) OR p.organization_id = '0')
          AND p.status = 'active'
          AND CAST(p.rank AS INTEGER) = $3
        "#,
    )
    .bind(tenant_id)
    .bind(organization_id)
    .bind(rank)
    .fetch_one(pool)
    .await
    .map_err(sql_error)?;

    let rows = sqlx::query(
        r#"
        SELECT
            b.id AS plan_benefit_id,
            b.benefit_code,
            CAST(b.grant_quantity AS TEXT) AS grant_quantity,
            b.usage_policy,
            d.name AS benefit_name,
            d.benefit_type,
            d.description AS benefit_description
        FROM membership_plan p
        JOIN membership_plan_version v
            ON v.plan_id = p.id
           AND v.tenant_id = p.tenant_id
           AND v.lifecycle_status = 'published'
        JOIN membership_plan_benefit b
            ON b.plan_version_id = v.id
           AND b.tenant_id = p.tenant_id
           AND b.status = 'active'
        LEFT JOIN membership_benefit_definition d
            ON d.id = b.benefit_id
           AND d.tenant_id = b.tenant_id
        WHERE (p.tenant_id = CAST($1 AS TEXT))
          AND (p.organization_id = CAST($2 AS TEXT) OR p.organization_id = '0')
          AND p.status = 'active'
          AND CAST(p.rank AS INTEGER) = $3
        ORDER BY b.sort_weight ASC, b.created_at DESC, b.id DESC
        LIMIT $4 OFFSET $5
        "#,
    )
    .bind(tenant_id)
    .bind(organization_id)
    .bind(rank)
    .bind(page_size)
    .bind(offset)
    .fetch_all(pool)
    .await
    .map_err(sql_error)?;
    let items = rows
        .iter()
        .enumerate()
        .filter_map(|(index, row)| plan_benefit_from_row(row, (index + 1) as i64))
        .collect();
    Ok(offset_page(items, total, params))
}

/// Resolves the plan rank filter for catalog queries.
/// App API `plan_id` maps to `AppMembershipPlanItem.id`, which is the plan rank.
async fn resolve_plan_rank(
    pool: &PgPool,
    subject: Option<AppMembershipSubject>,
    plan_id: Option<i64>,
) -> AppMembershipResult<i64> {
    match plan_id {
        Some(value) => Ok(value),
        None => match subject {
            Some(subject) => Ok(load_current_membership(pool, subject)
                .await?
                .map(|membership| membership.rank)
                .unwrap_or(0)),
            None => Ok(0),
        },
    }
}

async fn load_plans_page(
    pool: &PgPool,
    tenant_id: i64,
    organization_id: i64,
    query: MembershipListQuery,
) -> AppMembershipResult<SdkWorkPageData<AppMembershipPlanItem>> {
    let params = query.offset_params();
    let page_size = params.page_size;
    let offset = params.offset;

    let total_sql = r#"
        SELECT COUNT(*)
        FROM membership_plan p
        WHERE p.tenant_id = CAST($1 AS TEXT)
          AND (p.organization_id = CAST($2 AS TEXT) OR p.organization_id = '0')
          AND p.status = 'active'
          AND ($3 IS NULL OR p.category = $3)
          AND ($4 IS NULL OR p.audience = $4)
          AND p.visible_on_storefront
        "#;
    let total_query = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(total_sql))
        .bind(tenant_id)
        .bind(organization_id)
        .bind(query.category.as_deref())
        .bind(query.audience.as_deref());
    let total = total_query.fetch_one(pool).await.map_err(sql_error)?;
    // Select the plan ids from the same filtered relation: COUNT(*) cannot be
    // combined with the pagination ORDER BY columns.
    let ids_sql = total_sql.replacen("SELECT COUNT(*)", "SELECT p.id", 1);
    let ids_sql =
        format!("{ids_sql} ORDER BY p.rank ASC, p.created_at DESC, p.id DESC LIMIT $5 OFFSET $6");
    let ids_query = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(ids_sql.as_str()))
        .bind(tenant_id)
        .bind(organization_id)
        .bind(query.category.as_deref())
        .bind(query.audience.as_deref());

    let plan_ids: Vec<String> = ids_query
        .bind(page_size)
        .bind(offset)
        .fetch_all(pool)
        .await
        .map_err(sql_error)?;

    if plan_ids.is_empty() {
        return Ok(offset_page(Vec::new(), total, params));
    }

    let placeholders = plan_ids
        .iter()
        .enumerate()
        .map(|(index, _)| format!("${}", index + 1))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        r#"
        SELECT
            p.id,
            p.plan_no AS plan_no,
            p.name,
            CAST(p.rank AS INTEGER) AS rank,
            CAST(p.created_at AS TEXT) AS created_at,
            p.status,
            p.visible_on_storefront,
            p.description,
            p.category AS category,
            p.audience AS audience,
            CAST(COALESCE(p.gift_quota_amount, 0) AS INTEGER) AS gift_quota_amount,
            CAST(COALESCE(p.max_members, 0) AS INTEGER) AS max_members,
            b.id AS plan_benefit_id,
            b.benefit_code,
            CAST(b.grant_quantity AS TEXT) AS grant_quantity,
            b.usage_policy,
            d.name AS benefit_name,
            d.benefit_type,
            d.description AS benefit_description
        FROM membership_plan p
        LEFT JOIN membership_plan_version v
            ON v.plan_id = p.id
           AND v.tenant_id = p.tenant_id
           AND v.lifecycle_status = 'published'
        LEFT JOIN membership_plan_benefit b
            ON b.plan_version_id = v.id
           AND b.tenant_id = p.tenant_id
           AND b.status = 'active'
        LEFT JOIN membership_benefit_definition d
            ON d.id = b.benefit_id
           AND d.tenant_id = b.tenant_id
        WHERE p.id IN ({placeholders})
        ORDER BY p.rank ASC, p.created_at DESC, p.id DESC, b.sort_weight ASC, b.id ASC
        "#
    );
    let mut db_query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
    for plan_id in &plan_ids {
        db_query = db_query.bind(plan_id);
    }
    let rows = db_query.fetch_all(pool).await.map_err(sql_error)?;
    Ok(offset_page(
        plan_items(stored_plans_from_rows(&rows)),
        total,
        params,
    ))
}

async fn load_stored_plan_by_rank(
    pool: &PgPool,
    rank: i64,
) -> AppMembershipResult<Option<StoredMembershipPlan>> {
    let rows = sqlx::query(LOAD_MEMBERSHIP_PLAN_BY_RANK)
        .bind(DEFAULT_CATALOG_TENANT_ID)
        .bind(DEFAULT_CATALOG_ORGANIZATION_ID)
        .bind(rank)
        .fetch_all(pool)
        .await
        .map_err(sql_error)?;
    Ok(stored_plans_from_rows(&rows).into_iter().next())
}

fn stored_plans_from_rows(rows: &[sqlx::postgres::PgRow]) -> Vec<StoredMembershipPlan> {
    let mut grouped = BTreeMap::<String, StoredMembershipPlan>::new();
    for row in rows.iter() {
        let id_text = string_cell(row, "id");
        let plan_no = string_cell(row, "plan_no");
        let rank = integer_cell(row, "rank");
        // Catalog audience decides purchase binding: `team` plans create an
        // organization subscription with licensed seats; `angel` plans create
        // a user subscription that issues an investor qualification.
        let audience = normalize_catalog_audience(Some(&string_cell(row, "audience")));
        let gift_quota_points = integer_cell(row, "gift_quota_amount").max(0);
        let max_members = integer_cell(row, "max_members").max(0);
        let plan = grouped
            .entry(id_text.clone())
            .or_insert_with(|| StoredMembershipPlan {
                id: rank,
                storage_id: id_text,
                plan_no: plan_no.clone(),
                created_at: string_cell(row, "created_at"),
                audience: audience.clone(),
                item: AppMembershipPlanItem {
                    id: rank,
                    category: string_cell(row, "category"),
                    name: string_cell(row, "name"),
                    rank,
                    required_points: Some(plan_required_points(&plan_no)),
                    description: optional_string_cell(row, "description"),
                    icon: None,
                    badge: Some(plan_badge(&plan_no).to_owned()),
                    visible_on_storefront: row.try_get("visible_on_storefront").unwrap_or(true),
                },
                benefits: Vec::new(),
                qualifications: Vec::new(),
                gift_quota_points,
                max_members,
                rank,
            });
        if let Some(benefit) = plan_benefit_from_row(row, (plan.benefits.len() + 1) as i64) {
            if !plan
                .benefits
                .iter()
                .any(|item| item.benefit_key.as_deref() == benefit.benefit_key.as_deref())
            {
                plan.benefits.push(benefit);
            }
        }
        if let Some(qualification) = plan_qualification_from_row(row) {
            if !plan
                .qualifications
                .iter()
                .any(|item| item.code == qualification.code)
            {
                plan.qualifications.push(qualification);
            }
        }
    }
    let mut plans = grouped.into_values().collect::<Vec<_>>();
    // The configured tier rank stays primary; equal ranks (including plans
    // that have not been assigned a tier order) read newest-first.
    plans.sort_by(|left, right| {
        left.rank
            .cmp(&right.rank)
            .then_with(|| right.created_at.cmp(&left.created_at))
            .then_with(|| right.id.cmp(&left.id))
    });
    plans
}

fn plan_benefit_from_row(
    row: &sqlx::postgres::PgRow,
    fallback_id: i64,
) -> Option<AppMembershipBenefitItem> {
    let benefit_code = optional_string_cell(row, "benefit_code")?;
    let raw_grant_quantity = optional_string_cell(row, "grant_quantity");
    let (usage_limit, display_value) = match &raw_grant_quantity {
        Some(value) => {
            let parsed = parse_points_amount(value);
            if parsed > 0 {
                (Some(parsed), None)
            } else {
                (None, Some(value.clone()))
            }
        }
        None => (None, None),
    };
    Some(AppMembershipBenefitItem {
        id: numeric_suffix(&string_cell(row, "plan_benefit_id")).unwrap_or(fallback_id),
        name: optional_string_cell(row, "benefit_name").unwrap_or_else(|| benefit_code.clone()),
        benefit_key: Some(benefit_code),
        r#type: optional_string_cell(row, "benefit_type")
            .or_else(|| optional_string_cell(row, "usage_policy")),
        description: optional_string_cell(row, "benefit_description"),
        icon: None,
        claimed: false,
        usage_limit,
        display_value,
        used_count: Some(0),
    })
}

/// Reads one plan qualification from a joined admin/read-model row.
///
/// Plan benefit and qualification joins multiply rows; callers de-duplicate by
/// qualification code, so this only reports the qualification when the row
/// actually carries one.
fn plan_qualification_from_row(
    row: &sqlx::postgres::PgRow,
) -> Option<AdminMembershipQualificationItem> {
    let code = optional_string_cell(row, "qualification_code")?;
    let qualification_type = optional_string_cell(row, "qualification_type")
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "membership".to_owned());
    Some(AdminMembershipQualificationItem {
        code: code.clone(),
        name: optional_string_cell(row, "qualification_name").unwrap_or(code),
        qualification_type,
        description: optional_string_cell(row, "qualification_description"),
        status: optional_string_cell(row, "qualification_status")
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "active".to_owned()),
    })
}

fn plan_required_points(plan_no: &str) -> i64 {
    match plan_no {
        "pro" => 5_000,
        "max" => 12_000,
        "vip" => 20_000,
        _ => 0,
    }
}

fn plan_badge(plan_no: &str) -> &'static str {
    match plan_no.trim().to_ascii_lowercase().as_str() {
        "pro" => "Pro",
        "max" => "Max",
        "vip" => "VIP",
        // Community (circle) plan family badges; token plans fall back to Free.
        "community-basic" | "community_basic" => "Community",
        "community-plus" | "community_plus" => "Community Plus",
        value if value.starts_with("angel") => "Angel",
        value if value.starts_with("board") => "Board",
        _ => "Free",
    }
}

async fn load_package_rows(
    pool: &PgPool,
    tenant_id: i64,
    organization_id: i64,
    package_group_id: Option<i64>,
    plan_id: Option<i64>,
    query: MembershipListQuery,
    recommended_only: bool,
) -> AppMembershipResult<SdkWorkPageData<AppMembershipPackageItem>> {
    let params = query.offset_params();
    let page_size = params.page_size as usize;
    let offset = params.offset as usize;
    let limit = (page_size + 1) as i64;

    let mut sql = String::from(LOAD_MEMBERSHIP_PACKAGES_BASE);
    sql.push_str("  AND l.status = 'active' AND l.visible_on_storefront\n");
    let mut next_param = 3;
    // Catalog audience filter (`personal` | `team`). `None` keeps the admin /
    // legacy behaviour of returning every audience.
    if query.audience.is_some() {
        sql.push_str(&format!("  AND p.audience = ${next_param}\n"));
        next_param += 1;
    }
    if query.category.is_some() {
        sql.push_str(&format!("  AND p.category = ${next_param}\n"));
        next_param += 1;
    }
    if package_group_id.is_some() {
        sql.push_str(&format!("  AND g.external_id = ${next_param}\n"));
        next_param += 1;
    }
    if plan_id.is_some() {
        sql.push_str(&format!("  AND l.rank = ${next_param}\n"));
        next_param += 1;
    }
    if recommended_only {
        sql.push_str("  AND p.recommended != 0\n");
    }
    // Group/package sort weights configured by an operator stay primary; ties
    // (including the default weight of zero) fall back to the newest row.
    sql.push_str("ORDER BY g.sort_weight ASC, p.sort_weight ASC, p.created_at DESC, p.id DESC\n");
    sql.push_str(&format!("LIMIT ${next_param} OFFSET ${}\n", next_param + 1));

    let mut db_query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(tenant_id)
        .bind(organization_id);
    if let Some(audience) = query.audience.as_deref() {
        db_query = db_query.bind(audience);
    }
    if let Some(category) = query.category.as_deref() {
        db_query = db_query.bind(category);
    }
    if let Some(group_id) = package_group_id {
        db_query = db_query.bind(group_id);
    }
    if let Some(rank) = plan_id {
        db_query = db_query.bind(rank);
    }
    db_query = db_query.bind(limit).bind(offset as i64);
    let rows = db_query.fetch_all(pool).await.map_err(sql_error)?;
    let packages: Vec<AppMembershipPackageItem> = rows
        .iter()
        .filter_map(map_package)
        .map(|package| package.item)
        .collect();
    Ok(bounded_sql_page(packages, page_size, offset))
}

async fn load_package_by_id(
    pool: &PgPool,
    tenant_id: i64,
    organization_id: i64,
    package_id: i64,
    audience: &str,
) -> AppMembershipResult<Option<AppMembershipPackageItem>> {
    let mut sql = String::from(LOAD_MEMBERSHIP_PACKAGE_BY_ID);
    sql.push_str("  AND (COALESCE(l.audience, 'personal') = $6)");
    sql.push_str("  AND (l.status = 'active' AND l.visible_on_storefront OR l.id IS NULL)\n");
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(tenant_id)
        .bind(organization_id)
        .bind(package_id)
        .bind(DEFAULT_CATALOG_TENANT_ID)
        .bind(DEFAULT_CATALOG_ORGANIZATION_ID)
        .bind(audience)
        .fetch_optional(pool)
        .await
        .map_err(sql_error)?;
    let Some(package) = row.as_ref().and_then(map_package) else {
        return Ok(None);
    };
    Ok(Some(package.item))
}

fn map_package(row: &sqlx::postgres::PgRow) -> Option<ParsedMembershipPackage> {
    let id = integer_cell(row, "external_id");
    let price = decimal_string(
        &string_cell(row, "price_amount"),
        "membership package price",
    )
    .ok()?;
    let original_price = optional_string_cell(row, "original_price_amount")
        .filter(|value| !value.trim().is_empty())
        .and_then(|value| decimal_string(&value, "membership package original price").ok());
    let mut package = map_membership_package_record(
        id,
        string_cell(row, "package_storage_id"),
        string_cell(row, "plan_storage_id"),
        string_cell(row, "name"),
        optional_string_cell(row, "description"),
        price,
        original_price,
        integer_cell(row, "point_amount"),
        integer_cell(row, "gift_quota_amount"),
        integer_cell(row, "duration_days"),
        optional_string_cell(row, "plan_name"),
        integer_cell(row, "sort_weight"),
        integer_cell(row, "recommended") != 0,
        row.try_get::<bool, _>("visible_on_storefront")
            .unwrap_or(true),
        &string_cell(row, "tags_json"),
        integer_cell(row, "group_external_id"),
        string_cell(row, "group_name"),
        optional_string_cell(row, "group_description"),
        integer_cell(row, "group_sort_weight"),
        optional_string_cell(row, "plan_no"),
        integer_cell(row, "rank"),
        optional_string_cell(row, "sku_id"),
        string_cell(row, "package_category"),
        optional_string_cell(row, "package_audience"),
        optional_string_cell(row, "package_price_unit"),
        integer_cell(row, "seat_min"),
        integer_cell(row, "seat_max"),
        integer_cell(row, "seat_points_amount"),
        optional_string_cell(row, "recurrence_cycle"),
    )?;
    package.seat_credit_monthly_amount = row
        .try_get::<Option<i32>, _>("seat_credit_monthly_amount")
        .ok()
        .flatten()
        .map(i64::from);
    package.seat_credit_policy_version = optional_string_cell(row, "seat_credit_policy_version");
    package.seat_unit_price_minor = row.try_get::<i64, _>("price_minor").unwrap_or(0);
    package.currency_code =
        optional_string_cell(row, "package_currency_code").unwrap_or_else(|| "CNY".to_owned());
    Some(package)
}

fn plan_items(plans: Vec<StoredMembershipPlan>) -> Vec<AppMembershipPlanItem> {
    plans.into_iter().map(|plan| plan.item).collect()
}

async fn load_package_groups_page(
    pool: &PgPool,
    tenant_id: i64,
    organization_id: i64,
    plan_id: Option<i64>,
    recommended_only: bool,
    query: MembershipListQuery,
) -> AppMembershipResult<SdkWorkPageData<AppMembershipPackageGroupItem>> {
    let total_sql = r#"
        SELECT COUNT(g.id)
        FROM membership_package_group g
        WHERE (g.tenant_id = CAST($1 AS TEXT))
          AND (g.organization_id = CAST($2 AS TEXT) OR g.organization_id = '0')
          AND g.status = 'active'
          AND COALESCE((
              SELECT pv.visible
              FROM membership_catalog_visibility pv
              WHERE pv.tenant_id = g.tenant_id
                AND pv.organization_id = '0'
                AND pv.audience = g.audience
          ), true)
          AND ($5::text IS NULL OR g.category = $5)
          AND ($6::text IS NULL OR g.audience = $6)
          AND EXISTS (
            SELECT 1
            FROM membership_package p
            LEFT JOIN membership_plan l ON l.id = p.plan_id
            WHERE p.package_group_id = g.id
              AND (p.tenant_id = CAST($1 AS TEXT))
              AND (p.organization_id = CAST($2 AS TEXT) OR p.organization_id = '0')
              AND p.status = 'active'
              AND COALESCE(l.status, 'active') = 'active'
              AND COALESCE(l.visible_on_storefront, true)
              AND ($3 = false OR p.recommended != 0)
              AND ($4::bigint IS NULL OR l.rank = $4)
          )
        "#;
    let group_sql = r#"
        SELECT
            CAST(g.external_id AS INTEGER) AS external_id,
            g.name,
            g.description,
            CAST(COALESCE(g.sort_weight, 0) AS INTEGER) AS sort_weight,
            CAST(COALESCE(g.duration_days, 0) AS INTEGER) AS duration_days,
            g.category AS category,
            g.audience AS audience,
            g.billing_cycle AS billing_cycle
        FROM membership_package_group g
        WHERE (g.tenant_id = CAST($1 AS TEXT))
          AND (g.organization_id = CAST($2 AS TEXT) OR g.organization_id = '0')
          AND g.status = 'active'
          AND ($7::text IS NULL OR g.category = $7)
          AND ($8::text IS NULL OR g.audience = $8)
          AND EXISTS (
            SELECT 1 FROM membership_package p
            LEFT JOIN membership_plan l ON l.id = p.plan_id
            WHERE p.package_group_id = g.id
              AND (p.tenant_id = CAST($1 AS TEXT))
              AND (p.organization_id = CAST($2 AS TEXT) OR p.organization_id = '0')
              AND p.status = 'active'
              AND COALESCE(l.status, 'active') = 'active'
              AND COALESCE(l.visible_on_storefront, true)
              AND ($5 = false OR p.recommended != 0)
              AND ($6::bigint IS NULL OR l.rank = $6)
          )
        ORDER BY g.sort_weight ASC, g.created_at DESC, g.id DESC
        LIMIT $3 OFFSET $4
        "#;
    let params = query.offset_params();
    let page_size = params.page_size;
    let offset = params.offset;

    let total_query = sqlx::query_scalar(sqlx::AssertSqlSafe(total_sql))
        .bind(tenant_id)
        .bind(organization_id)
        .bind(recommended_only)
        .bind(plan_id)
        .bind(query.category.as_deref())
        .bind(query.audience.as_deref());
    let total: i64 = total_query.fetch_one(pool).await.map_err(sql_error)?;

    let group_query = sqlx::query(sqlx::AssertSqlSafe(group_sql))
        .bind(tenant_id)
        .bind(organization_id)
        .bind(page_size)
        .bind(offset)
        .bind(recommended_only)
        .bind(plan_id)
        .bind(query.category.as_deref())
        .bind(query.audience.as_deref());
    let group_rows = group_query.fetch_all(pool).await.map_err(sql_error)?;

    let mut groups = Vec::new();
    for row in group_rows {
        let group_external_id = integer_cell(&row, "external_id");
        let packages = load_package_rows(
            pool,
            tenant_id,
            organization_id,
            Some(group_external_id),
            plan_id,
            MembershipListQuery {
                page: Some(1),
                page_size: Some(200),
                cursor: None,
                category: query.category.clone(),
                audience: query.audience.clone(),
            },
            recommended_only,
        )
        .await?
        .items;
        groups.push(build_package_group_from_packages(
            group_external_id,
            string_cell(&row, "name"),
            optional_string_cell(&row, "description"),
            integer_cell(&row, "sort_weight"),
            packages,
            string_cell(&row, "category"),
            optional_string_cell(&row, "audience"),
            optional_string_cell(&row, "billing_cycle"),
            integer_cell(&row, "duration_days"),
        ));
    }
    Ok(offset_page(groups, total, params))
}

async fn load_package_group_by_id(
    pool: &PgPool,
    tenant_id: i64,
    organization_id: i64,
    package_group_id: i64,
    audience: &str,
) -> AppMembershipResult<Option<AppMembershipPackageGroupItem>> {
    let row = sqlx::query(
        r#"
        SELECT
            CAST(g.external_id AS INTEGER) AS external_id,
            g.name,
            g.description,
            CAST(COALESCE(g.sort_weight, 0) AS INTEGER) AS sort_weight,
            CAST(COALESCE(g.duration_days, 0) AS INTEGER) AS duration_days,
            g.category AS category,
            g.audience AS audience,
            g.billing_cycle AS billing_cycle
        FROM membership_package_group g
        WHERE (g.tenant_id = CAST($1 AS TEXT))
          AND (g.organization_id = CAST($2 AS TEXT) OR g.organization_id = '0')
          AND g.external_id = $3
          AND g.status = 'active'
          AND g.audience = $4
        LIMIT 1
        "#,
    )
    .bind(tenant_id)
    .bind(organization_id)
    .bind(package_group_id)
    .bind(audience)
    .fetch_optional(pool)
    .await
    .map_err(sql_error)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let group_external_id = integer_cell(&row, "external_id");
    let packages = load_package_rows(
        pool,
        tenant_id,
        organization_id,
        Some(group_external_id),
        None,
        MembershipListQuery {
            page: Some(1),
            page_size: Some(200),
            cursor: None,
            category: Some(string_cell(&row, "category")),
            audience: Some(audience.to_owned()),
        },
        false,
    )
    .await?
    .items;
    Ok(Some(build_package_group_from_packages(
        group_external_id,
        string_cell(&row, "name"),
        optional_string_cell(&row, "description"),
        integer_cell(&row, "sort_weight"),
        packages,
        string_cell(&row, "category"),
        optional_string_cell(&row, "audience"),
        optional_string_cell(&row, "billing_cycle"),
        integer_cell(&row, "duration_days"),
    )))
}

/// Stored angel-membership program settings for one tenant.
///
/// A tenant without a row reads as enabled so the angel catalog keeps its
/// pre-program behavior until an operator saves a setting. The per-tier
/// headcount caps live on `membership_plan.max_members`.
#[derive(Debug, Clone)]
struct MembershipProgramSettings {
    enabled: bool,
    updated_at: String,
    contact: MembershipProgramContact,
}

impl Default for MembershipProgramSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            updated_at: String::new(),
            contact: MembershipProgramContact::default(),
        }
    }
}

async fn load_membership_program_settings<'e, E>(
    executor: E,
    tenant_id: i64,
    audience: &str,
) -> AppMembershipResult<MembershipProgramSettings>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let row = sqlx::query(
        r#"
        SELECT
            enabled,
            wecom_qr_url,
            wecom_id,
            contact_note,
            CAST(updated_at AS TEXT) AS updated_at
        FROM membership_catalog_program
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = '0'
          AND audience = $2
        LIMIT 1
        "#,
    )
    .bind(tenant_id)
    .bind(audience)
    .fetch_optional(executor)
    .await
    .map_err(sql_error)?;
    let Some(row) = row else {
        return Ok(MembershipProgramSettings::default());
    };
    Ok(MembershipProgramSettings {
        enabled: row.try_get::<bool, _>("enabled").unwrap_or(true),
        updated_at: string_cell(&row, "updated_at"),
        contact: MembershipProgramContact {
            wecom_qr_url: optional_string_cell(&row, "wecom_qr_url")
                .filter(|value| !value.trim().is_empty()),
            wecom_id: optional_string_cell(&row, "wecom_id")
                .filter(|value| !value.trim().is_empty()),
            note: optional_string_cell(&row, "contact_note")
                .filter(|value| !value.trim().is_empty()),
        },
    })
}

/// One qualification tier with its cap and current joined-member count.
#[derive(Debug, Clone)]
struct MembershipProgramTierRow {
    plan_id: String,
    plan_code: String,
    name: String,
    rank: i64,
    visible_on_storefront: bool,
    max_members: i64,
    member_count: i64,
}

/// Read one qualification program's tiers with their active headcount.
///
/// `exclude_user_id` lets a renewal or upgrade by an existing member through
/// when the tier is otherwise full: the member already holds a place, so the
/// purchase does not increase that tier's headcount.
async fn load_membership_program_tiers<'e, E>(
    executor: E,
    tenant_id: i64,
    audience: &str,
    exclude_user_id: Option<i64>,
) -> AppMembershipResult<Vec<MembershipProgramTierRow>>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let visible_only = if exclude_user_id.is_none() {
        " AND p.visible_on_storefront AND EXISTS (SELECT 1 FROM membership_package pkg WHERE pkg.plan_id = p.id AND pkg.status = 'active')"
    } else {
        ""
    };
    let sql = format!(
        r#"
        SELECT
            p.id,
            COALESCE(p.plan_no, '') AS plan_code,
            p.name,
            CAST(p.rank AS INTEGER) AS rank,
            p.visible_on_storefront,
            CAST(COALESCE(p.max_members, 0) AS INTEGER) AS max_members,
            (
                SELECT COUNT(DISTINCT ms.subject_id)
                FROM membership_subscription ms
                WHERE ms.tenant_id = p.tenant_id
                  AND ms.plan_id = p.id
                  AND ms.status IN ('pending', 'pending_activation', 'active', 'grace_period')
                  AND ms.expires_at > CURRENT_TIMESTAMP
                  AND ($2::BIGINT IS NULL OR ms.subject_id <> CAST($2 AS TEXT))
            ) AS member_count
        FROM membership_plan p
        WHERE p.tenant_id = CAST($1 AS TEXT)
          AND p.audience = $3
          AND p.deleted_at IS NULL
          AND p.status = 'active'
          {visible_only}
        ORDER BY p.rank ASC, p.id ASC
        "#
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(tenant_id)
        .bind(exclude_user_id)
        .bind(audience)
        .fetch_all(executor)
        .await
        .map_err(sql_error)?;
    Ok(rows
        .iter()
        .map(|row| MembershipProgramTierRow {
            plan_id: string_cell(row, "id"),
            plan_code: string_cell(row, "plan_code"),
            name: string_cell(row, "name"),
            rank: integer_cell(row, "rank"),
            visible_on_storefront: row.try_get("visible_on_storefront").unwrap_or(true),
            max_members: integer_cell(row, "max_members").max(0),
            member_count: integer_cell(row, "member_count").max(0),
        })
        .collect())
}

fn build_app_membership_program_item(
    audience: &str,
    settings: &MembershipProgramSettings,
    tiers: &[MembershipProgramTierRow],
) -> AppMembershipProgramItem {
    AppMembershipProgramItem {
        audience: audience.to_owned(),
        enabled: settings.enabled,
        tiers: tiers
            .iter()
            .map(|tier| AppMembershipProgramTier {
                plan_rank: tier.rank,
                max_members: tier.max_members,
                member_count: tier.member_count,
                purchasable: settings.enabled
                    && tier.visible_on_storefront
                    && (tier.max_members == 0 || tier.member_count < tier.max_members),
            })
            .collect(),
        contact: settings.contact.clone(),
    }
}

fn build_admin_membership_program_item(
    audience: &str,
    settings: &MembershipProgramSettings,
    tiers: Vec<MembershipProgramTierRow>,
) -> AdminMembershipProgramItem {
    AdminMembershipProgramItem {
        audience: audience.to_owned(),
        enabled: settings.enabled,
        tiers: tiers
            .into_iter()
            .map(|tier| AdminMembershipProgramTier {
                plan_id: tier.plan_id,
                plan_code: tier.plan_code,
                name: tier.name,
                rank: tier.rank,
                max_members: tier.max_members,
                member_count: tier.member_count,
            })
            .collect(),
        contact: settings.contact.clone(),
        updated_at: settings.updated_at.clone(),
    }
}

async fn load_membership_program(
    pool: &PgPool,
    subject: AppMembershipSubject,
    audience: String,
) -> AppMembershipResult<AppMembershipProgramItem> {
    let settings = load_membership_program_settings(pool, subject.tenant_id, &audience).await?;
    let tiers = load_membership_program_tiers(pool, subject.tenant_id, &audience, None).await?;
    Ok(build_app_membership_program_item(
        &audience, &settings, &tiers,
    ))
}

async fn load_admin_membership_program(
    pool: &PgPool,
    subject: AdminMembershipSubject,
    audience: String,
) -> AppMembershipResult<AdminMembershipProgramItem> {
    let settings = load_membership_program_settings(pool, subject.tenant_id, &audience).await?;
    let tiers = load_membership_program_tiers(pool, subject.tenant_id, &audience, None).await?;
    Ok(build_admin_membership_program_item(
        &audience, &settings, tiers,
    ))
}

async fn update_admin_membership_program(
    pool: &PgPool,
    command: UpdateAdminMembershipProgramCommand,
) -> AppMembershipResult<AdminMembershipProgramItem> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| store_error("failed to begin membership program transaction", error))?;

    sqlx::query("SELECT pg_advisory_xact_lock(hashtext(CAST($1 AS TEXT)))")
        .bind(command.subject.tenant_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to lock membership program", error))?;

    let contact = command.contact.as_ref();
    sqlx::query(
        r#"
        INSERT INTO membership_catalog_program (
            id, tenant_id, organization_id, audience, enabled,
            wecom_qr_url, wecom_id, contact_note, version, created_at, updated_at
        )
        VALUES (
            $1, CAST($2 AS TEXT), '0', $3, $4,
            $5, $6, $7, 0, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP
        )
        ON CONFLICT (tenant_id, organization_id, audience) DO UPDATE
        SET enabled = EXCLUDED.enabled,
            wecom_qr_url = CASE WHEN $8
                THEN EXCLUDED.wecom_qr_url ELSE membership_catalog_program.wecom_qr_url END,
            wecom_id = CASE WHEN $8
                THEN EXCLUDED.wecom_id ELSE membership_catalog_program.wecom_id END,
            contact_note = CASE WHEN $8
                THEN EXCLUDED.contact_note ELSE membership_catalog_program.contact_note END,
            version = membership_catalog_program.version + 1,
            updated_at = CURRENT_TIMESTAMP
        "#,
    )
    .bind(format!(
        "membership-catalog-program-{}-{}",
        command.audience, command.subject.tenant_id
    ))
    .bind(command.subject.tenant_id)
    .bind(&command.audience)
    .bind(command.enabled)
    .bind(contact.and_then(|value| value.wecom_qr_url.as_deref()))
    .bind(contact.and_then(|value| value.wecom_id.as_deref()))
    .bind(contact.and_then(|value| value.note.as_deref()))
    .bind(contact.is_some())
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to save membership program", error))?;

    for tier in &command.tiers {
        let result = sqlx::query(
            r#"
            UPDATE membership_plan
            SET max_members = $3,
                updated_at = CURRENT_TIMESTAMP
            WHERE id = $1
              AND tenant_id = CAST($2 AS TEXT)
              AND audience = $4
              AND deleted_at IS NULL
            "#,
        )
        .bind(&tier.plan_id)
        .bind(command.subject.tenant_id)
        .bind(tier.max_members)
        .bind(&command.audience)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to save membership tier cap", error))?;
        if result.rows_affected() == 0 {
            return Err(CommerceServiceError::validation(
                "membership program tier plan is unavailable",
            ));
        }
    }

    tx.commit()
        .await
        .map_err(|error| store_error("failed to commit membership program transaction", error))?;
    load_admin_membership_program(pool, command.subject, command.audience).await
}

/// Enforce the target audience's program switch and the tier's headcount cap.
///
/// Locks the tenant+tier pair so two concurrent purchases of the same tier
/// cannot both pass the cap check, while other tiers stay independent.
async fn enforce_membership_program(
    tx: &mut Transaction<'_, Postgres>,
    subject: AppMembershipSubject,
    plan: &StoredMembershipPlan,
) -> AppMembershipResult<()> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext(CAST($1 AS TEXT)))")
        .bind(format!("{}:{}", subject.tenant_id, plan.storage_id))
        .execute(&mut **tx)
        .await
        .map_err(|error| store_error("failed to lock membership program", error))?;
    let settings =
        load_membership_program_settings(&mut **tx, subject.tenant_id, &plan.audience).await?;
    if !settings.enabled {
        return Err(CommerceServiceError::conflict(
            "membership_program_disabled",
        ));
    }
    if plan.max_members > 0 {
        let reserved = count_reserved_program_tier_members(
            &mut **tx,
            subject.tenant_id,
            &plan.storage_id,
            subject.user_id,
        )
        .await?;
        if reserved >= plan.max_members {
            return Err(CommerceServiceError::conflict("membership_tier_full"));
        }
    }
    Ok(())
}

async fn count_reserved_program_tier_members<'e, E>(
    executor: E,
    tenant_id: i64,
    plan_storage_id: &str,
    exclude_user_id: i64,
) -> AppMembershipResult<i64>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let row = sqlx::query(
        r#"
        SELECT COUNT(DISTINCT ms.subject_id) AS member_count
        FROM membership_subscription ms
        WHERE ms.tenant_id = CAST($1 AS TEXT)
          AND ms.plan_id = $2
          AND ms.status IN ('pending', 'pending_activation', 'active', 'grace_period')
          AND ms.expires_at > CURRENT_TIMESTAMP
          AND ms.subject_id <> CAST($3 AS TEXT)
        "#,
    )
    .bind(tenant_id)
    .bind(plan_storage_id)
    .bind(exclude_user_id)
    .fetch_one(executor)
    .await
    .map_err(sql_error)?;
    Ok(integer_cell(&row, "member_count").max(0))
}

async fn load_points_balance(
    pool: &PgPool,
    subject: Option<AppMembershipSubject>,
) -> AppMembershipResult<AppMembershipPointsBalanceResponse> {
    let Some(subject) = subject else {
        return Ok(AppMembershipPointsBalanceResponse::default());
    };
    let row = sqlx::query(LOAD_POINTS_BALANCE)
        .bind(subject.tenant_id)
        .bind(subject.organization_id)
        .bind(subject.user_id)
        .bind(POINTS_ASSET_CODE)
        .bind(POINTS_CURRENCY_CODE)
        .fetch_optional(pool)
        .await
        .map_err(sql_error)?;
    let available_points = row
        .as_ref()
        .map(|row| parse_points_amount(&string_cell(row, "available_amount")))
        .unwrap_or(0);
    let frozen_points = row
        .as_ref()
        .map(|row| parse_points_amount(&string_cell(row, "frozen_amount")))
        .unwrap_or(0);
    Ok(AppMembershipPointsBalanceResponse {
        points: available_points + frozen_points,
        available_points,
        frozen_points,
    })
}

async fn load_points_history(
    pool: &PgPool,
    subject: Option<AppMembershipSubject>,
    query: AppMembershipPointsHistoryQuery,
) -> AppMembershipResult<SdkWorkPageData<AppMembershipPointsHistoryItem>> {
    let Some(subject) = subject else {
        return Err(CommerceServiceError::unauthenticated(
            "membership points history requires an authenticated subject",
        ));
    };
    let page_size = query.limit() as usize;
    let fetch_limit = page_size.saturating_add(1) as i64;
    let rows = if let Some(cursor) = query
        .cursor
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        sqlx::query(LOAD_POINTS_HISTORY_CURSOR)
            .bind(subject.tenant_id)
            .bind(subject.organization_id)
            .bind(subject.user_id)
            .bind(POINTS_ASSET_CODE)
            .bind(cursor)
            .bind(fetch_limit)
            .fetch_all(pool)
            .await
    } else {
        let offset = query.offset();
        sqlx::query(LOAD_POINTS_HISTORY)
            .bind(subject.tenant_id)
            .bind(subject.organization_id)
            .bind(subject.user_id)
            .bind(POINTS_ASSET_CODE)
            .bind(fetch_limit)
            .bind(offset)
            .fetch_all(pool)
            .await
    }
    .map_err(sql_error)?;
    let items: Vec<_> = rows.iter().map(map_points_history_item).collect();
    if query
        .cursor
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_some()
    {
        let has_more = items.len() > page_size;
        let page_items: Vec<_> = items.into_iter().take(page_size).collect();
        let next_cursor = has_more
            .then(|| page_items.last().map(|item| item.id.clone()))
            .flatten();
        return Ok(cursor_page(page_items, page_size, next_cursor, has_more));
    }

    let offset = query.offset() as usize;
    Ok(bounded_sql_page(items, page_size, offset))
}

fn map_points_history_item(row: &sqlx::postgres::PgRow) -> AppMembershipPointsHistoryItem {
    let amount = parse_points_amount(&string_cell(row, "amount"));
    let balance_after_points = parse_points_amount(&string_cell(row, "balance_after"));
    let direction = string_cell(row, "direction").to_ascii_lowercase();
    let signed_amount = if direction == "debit" || direction == "out" {
        -amount
    } else {
        amount
    };
    AppMembershipPointsHistoryItem {
        id: string_cell(row, "id"),
        change_type: string_cell(row, "business_type"),
        change_points: signed_amount,
        balance_before_points: Some(balance_after_points - signed_amount),
        balance_after_points,
        source_type: string_cell(row, "source_type"),
        remark: optional_string_cell(row, "remark"),
        created_at: optional_string_cell(row, "created_at"),
    }
}

#[derive(Debug, Clone)]
struct CurrentMembership {
    membership_id: String,
    rank: i64,
    /// Catalog audience (`personal` | `team` | `angel`) of the plan behind
    /// this subscription. Renew/upgrade stay inside one audience so an angel
    /// qualification can never be renewed or upgraded into a compute plan.
    audience: String,
    plan_name: String,
    status: String,
    starts_at: String,
    expires_at: String,
    total_spent: String,
    seats_used: i64,
    seats_purchased: i64,
    seat_policy: String,
    benefits: Vec<AppMembershipBenefitItem>,
}

impl CurrentMembership {
    fn snapshot(&self) -> CurrentMembershipSnapshot {
        CurrentMembershipSnapshot {
            membership_id: self.membership_id.clone(),
            _rank: self.rank,
            _status: self.status.clone(),
            expires_at: self.expires_at.clone(),
        }
    }
}

async fn load_current_membership(
    pool: &PgPool,
    subject: AppMembershipSubject,
) -> AppMembershipResult<Option<CurrentMembership>> {
    let row = sqlx::query(LOAD_MEMBERSHIP)
        .bind(subject.tenant_id)
        .bind(subject.organization_id)
        .bind(subject.user_id)
        .fetch_optional(pool)
        .await
        .or_else(none_when_read_model_is_missing)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let mut membership = map_membership(&row);
    membership.benefits = load_stored_plan_by_rank(pool, membership.rank)
        .await?
        .map(|plan| plan.benefits)
        .unwrap_or_default();
    Ok(Some(membership))
}

fn map_membership(row: &sqlx::postgres::PgRow) -> CurrentMembership {
    let plan_no = string_cell(row, "plan_no");
    let rank = integer_cell(row, "rank").max(plan_rank_from_code(&plan_no));
    CurrentMembership {
        membership_id: string_cell(row, "membership_id"),
        rank,
        audience: normalize_catalog_audience(optional_string_cell(row, "audience").as_deref()),
        plan_name: string_cell(row, "plan_name"),
        status: membership_status_label(&string_cell(row, "status")).to_owned(),
        starts_at: string_cell(row, "starts_at"),
        expires_at: string_cell(row, "expires_at"),
        total_spent: decimal_string(
            &string_cell(row, "total_spent"),
            "membership membership total spent",
        )
        .unwrap_or_else(|_| "0.00".to_owned()),
        seats_used: integer_cell(row, "seats_used"),
        seats_purchased: integer_cell(row, "seats_purchased"),
        seat_policy: optional_string_cell(row, "seat_policy")
            .unwrap_or_else(|| "strict".to_owned()),
        benefits: Vec::new(),
    }
}

async fn submit_purchase(
    pool: &PgPool,
    command: SubmitMembershipPurchaseCommand,
) -> AppMembershipResult<AppMembershipPurchaseOutcome> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| store_error("failed to begin membership purchase transaction", error))?;

    if let Some(outcome) = load_purchase_outcome_by_idempotency(&mut tx, &command).await? {
        tx.rollback().await.map_err(|error| {
            store_error("failed to rollback membership purchase transaction", error)
        })?;
        return Ok(outcome);
    }

    let outcome = reserve_membership_purchase(&mut tx, &command).await?;
    tx.commit()
        .await
        .map_err(|error| store_error("failed to commit membership purchase transaction", error))?;

    Ok(outcome)
}

async fn reserve_membership_purchase(
    tx: &mut Transaction<'_, Postgres>,
    command: &SubmitMembershipPurchaseCommand,
) -> AppMembershipResult<AppMembershipPurchaseOutcome> {
    let tenant_id = command.subject.tenant_id;
    let organization_id = command.subject.organization_id;
    let package =
        load_package_for_purchase(tx, tenant_id, organization_id, command.package_id).await?;
    let plan = load_plan_for_package(tx, &package).await?;
    if matches!(plan.audience.as_str(), "angel" | "board") {
        enforce_membership_program(tx, command.subject, &plan).await?;
    }
    // Renew/upgrade never change the licensed seat quantity. An omitted
    // quantity arrives as 1 (the order router default and the direct app
    // surface both hardcode it), so a non-explicit 1 keeps the current pool;
    // any other total must equal the current seats_purchased. Expanding seats
    // is the separate `add_seats` paid action, never a renewal side effect.
    let is_renewal = command.action.eq_ignore_ascii_case("renew")
        || command.action.eq_ignore_ascii_case("upgrade");
    // A paid team renewal/upgrade order may be paid after its term finally
    // expired (and the sweep suspended the seats): the payment is the
    // restoration path, so resolve the expired subscription itself instead of
    // treating the organization as having no current team term.
    let current = if plan.audience == "team" && is_renewal {
        load_team_membership_for_renewal(
            &mut **tx,
            command.subject,
            command.organization_subject_id.as_deref(),
        )
        .await?
    } else {
        load_current_membership_for_validation(
            &mut **tx,
            command.subject,
            Some(&plan.audience),
            command.organization_subject_id.as_deref(),
        )
        .await?
    };
    let membership_active = current
        .as_ref()
        .map(|item| {
            item.rank > 0
                && item.status != "expired"
                && (item.status == "grace_period" || !membership_expired(&item.expires_at))
        })
        .unwrap_or(false);
    // A finally-expired team subscription (active rows were suspended by the
    // lifecycle sweep) is renewable: the restoration path still validates the
    // audience/rank below and revalidates each suspended seat during
    // activation before the term becomes effective.
    let renewal_after_expiry = plan.audience == "team"
        && is_renewal
        && current
            .as_ref()
            .map(|item| item.status == "expired")
            .unwrap_or(false);
    let membership_active = membership_active || renewal_after_expiry;
    let effective_seats = if plan.audience == "team" && is_renewal {
        match current.as_ref() {
            Some(item) => crate::shared::resolve_renewal_seat_quantity(
                command.seats_explicit,
                command.seats,
                item.seats_purchased,
            )?,
            None => command.seats,
        }
    } else {
        command.seats
    };
    // One bound team subscription per organization: a fresh `purchase`
    // against an organization that already holds one would silently orphan
    // the existing seat pool (reads pick a single current row). Renew or
    // add seats instead. The unbound-per-buyer guard lives in persist.
    if plan.audience == "team"
        && command.action.eq_ignore_ascii_case("purchase")
        && current.is_some()
    {
        return Err(CommerceServiceError::conflict(
            "team_subscription_already_exists: the organization already has an active team subscription; use renew or add_seats",
        ));
    }
    // A legacy strict subscription whose seat ledger already exceeds
    // seats_purchased cannot be renewed until the excess is released; the
    // renewal itself never changes the licensed seat total.
    if plan.audience == "team" && is_renewal {
        if let Some(item) = current.as_ref() {
            if item.seat_policy == "strict" && effective_seats < item.seats_used {
                return Err(CommerceServiceError::conflict(
                    "seat_count_below_assigned: the licensed seat count is below the currently assigned seats; release seats first",
                ));
            }
        }
    }
    let current_rank = current.as_ref().map(|item| item.rank).unwrap_or(0);
    validate_membership_purchase_action(
        &command.action,
        membership_active,
        current_rank,
        current.as_ref().map(|item| item.audience.as_str()),
        plan.rank,
        &plan.audience,
    )?;
    let mut effective_command = command.clone();
    effective_command.seats = effective_seats;
    let command = &effective_command;
    let binding = resolve_membership_purchase_binding(
        command,
        current.as_ref().map(|item| item.snapshot()),
        membership_active,
    );
    // The paid path uses the package's fixed day count. An operator grant may
    // name a calendar term, which is resolved here so every downstream row
    // (subscription, period, entitlement grants) shares one expiry instant.
    let membership_expires_at = resolve_membership_term_end(
        &binding.period_starts_at,
        package.item.duration_days,
        command.duration_override.as_ref(),
    )?;
    // A trial has no post-expiry grace: once `expires_at` passes the lifecycle
    // sweep expires it at the next tick. Paid terms keep the standard seven
    // days of grace that renewal relies on.
    let grace_days = command.grace_days_override.unwrap_or(7);
    if !(0..=365).contains(&grace_days) {
        return Err(CommerceServiceError::validation(
            "membership term grace days are outside the accepted range",
        ));
    }
    let grace_until = add_days_to_timestamp(&membership_expires_at, grace_days);

    persist_membership_subscription(
        tx,
        command,
        &package,
        &plan,
        &binding,
        &membership_expires_at,
        &grace_until,
    )
    .await?;
    insert_entitlements(
        tx,
        command,
        &package,
        &plan,
        &binding,
        &membership_expires_at,
    )
    .await?;
    Ok(build_purchase_outcome(command, &package, &plan, "pending"))
}

fn build_purchase_outcome(
    command: &SubmitMembershipPurchaseCommand,
    package: &ParsedMembershipPackage,
    plan: &StoredMembershipPlan,
    status: &str,
) -> AppMembershipPurchaseOutcome {
    AppMembershipPurchaseOutcome {
        request_no: command.order_no.clone(),
        order_id: command.order_uuid.clone(),
        package_id: package.item.id,
        package_name: package.item.name.clone(),
        amount: package.item.price.clone(),
        duration_days: package.item.duration_days,
        target_plan_rank: plan.rank,
        target_plan_name: plan.item.name.clone(),
        status: status.to_owned(),
    }
}

fn purchase_status_from_subscription_status(subscription_status: &str) -> String {
    match subscription_status {
        "active" => "completed".to_owned(),
        "pending_activation" | "pending" => "pending".to_owned(),
        "cancelled" | "expired" | "failed" => "failed".to_owned(),
        other => other.to_owned(),
    }
}

async fn load_current_membership_for_validation<'e, E>(
    executor: E,
    subject: AppMembershipSubject,
    target_audience: Option<&str>,
    organization_subject_id: Option<&str>,
) -> AppMembershipResult<Option<CurrentMembership>>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let row = match target_audience {
        Some("team") => {
            sqlx::query(LOAD_TEAM_MEMBERSHIP_FOR_VALIDATION)
                .bind(subject.tenant_id)
                .bind(organization_subject_id.unwrap_or_default())
                .bind(subject.organization_id)
                .fetch_optional(executor)
                .await
        }
        Some(audience) => {
            sqlx::query(LOAD_MEMBERSHIP_FOR_AUDIENCE)
                .bind(subject.tenant_id)
                .bind(subject.organization_id)
                .bind(subject.user_id)
                .bind(audience)
                .fetch_optional(executor)
                .await
        }
        None => {
            sqlx::query(LOAD_MEMBERSHIP)
                .bind(subject.tenant_id)
                .bind(subject.organization_id)
                .bind(subject.user_id)
                .fetch_optional(executor)
                .await
        }
    }
    .or_else(none_when_read_model_is_missing)?;
    Ok(row.as_ref().map(map_membership))
}

/// Team renewal/upgrade lookup that includes a finally-expired subscription.
/// Mirrors the active-term validation lookup's subject triple so a suspended
/// term is restored in place rather than duplicated.
async fn load_team_membership_for_renewal<'e, E>(
    executor: E,
    subject: AppMembershipSubject,
    organization_subject_id: Option<&str>,
) -> AppMembershipResult<Option<CurrentMembership>>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let row = sqlx::query(LOAD_TEAM_MEMBERSHIP_FOR_RENEWAL)
        .bind(subject.tenant_id)
        .bind(organization_subject_id.unwrap_or_default())
        .bind(subject.organization_id)
        .fetch_optional(executor)
        .await
        .or_else(none_when_read_model_is_missing)?;
    Ok(row.as_ref().map(map_membership))
}

async fn load_purchase_outcome_by_idempotency(
    tx: &mut Transaction<'_, Postgres>,
    command: &SubmitMembershipPurchaseCommand,
) -> AppMembershipResult<Option<AppMembershipPurchaseOutcome>> {
    let organization_text = membership_organization_subject_text(
        command.organization_subject_id.as_deref(),
        command.subject.organization_id,
    );
    let row = sqlx::query(
        r#"
        SELECT
            ms.request_no,
            ms.source_order_id AS order_uuid,
            ms.status AS subscription_status
        FROM membership_subscription ms
        WHERE ms.tenant_id = CAST($1 AS TEXT)
          AND ms.organization_id IN (CAST($2 AS TEXT), CAST($5 AS TEXT))
          AND ms.owner_user_id = CAST($3 AS TEXT)
          AND ms.idempotency_key = $4
        ORDER BY ms.created_at DESC
        LIMIT 1
        "#,
    )
    .bind(command.subject.tenant_id)
    .bind(&organization_text)
    .bind(command.subject.user_id)
    .bind(&command.idempotency_key)
    .bind(command.subject.organization_id.to_string())
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        store_error(
            "failed to load membership purchase idempotency record",
            error,
        )
    })?;

    let Some(row) = row else {
        return Ok(None);
    };

    let tenant_id = command.subject.tenant_id;
    let organization_id = command.subject.organization_id;
    let package = load_package_for_purchase_executor(
        &mut **tx,
        tenant_id,
        organization_id,
        command.package_id,
    )
    .await?;
    let plan = load_plan_for_package_executor(&mut **tx, &package).await?;
    let subscription_status = string_cell(&row, "subscription_status");
    let status = purchase_status_from_subscription_status(&subscription_status);

    Ok(Some(build_purchase_outcome(
        &SubmitMembershipPurchaseCommand {
            order_no: string_cell(&row, "request_no"),
            order_uuid: string_cell(&row, "order_uuid"),
            ..command.clone()
        },
        &package,
        &plan,
        &status,
    )))
}

async fn load_package_for_purchase_executor<'e, E>(
    executor: E,
    tenant_id: i64,
    organization_id: i64,
    package_id: i64,
) -> AppMembershipResult<ParsedMembershipPackage>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let row = sqlx::query(LOAD_MEMBERSHIP_PACKAGE_BY_ID)
        .bind(tenant_id)
        .bind(organization_id)
        .bind(package_id)
        .bind(DEFAULT_CATALOG_TENANT_ID)
        .bind(DEFAULT_CATALOG_ORGANIZATION_ID)
        .fetch_optional(executor)
        .await
        .map_err(|error| store_error("failed to load membership packages", error))?;
    row.as_ref()
        .and_then(map_package)
        .ok_or_else(|| CommerceServiceError::conflict("membership package is unavailable"))
}

async fn load_plan_for_package_executor<'e, E>(
    executor: E,
    package: &ParsedMembershipPackage,
) -> AppMembershipResult<StoredMembershipPlan>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let rows = sqlx::query(LOAD_MEMBERSHIP_PLAN_BY_STORAGE_ID)
        .bind(&package.plan_storage_id)
        .fetch_all(executor)
        .await
        .map_err(|error| store_error("failed to load membership plans for purchase", error))?;
    stored_plans_from_rows(&rows)
        .into_iter()
        .find(|plan| plan.plan_no == package.plan_no || plan.rank == package.rank)
        .ok_or_else(|| CommerceServiceError::conflict("membership target plan is unavailable"))
}

async fn load_package_for_purchase(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: i64,
    organization_id: i64,
    package_id: i64,
) -> AppMembershipResult<ParsedMembershipPackage> {
    load_package_for_purchase_executor(&mut **tx, tenant_id, organization_id, package_id).await
}

async fn load_plan_for_package(
    tx: &mut Transaction<'_, Postgres>,
    package: &ParsedMembershipPackage,
) -> AppMembershipResult<StoredMembershipPlan> {
    load_plan_for_package_executor(&mut **tx, package).await
}

async fn fulfill_paid_purchase_by_order(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    command: FulfillPaidMembershipPurchaseCommand,
) -> AppMembershipResult<FulfillMembershipPurchaseOutcome> {
    // 席位扩容（`add_seats`）在"新建/续费/升级订阅"路径之前分流：它只把追加的
    // 席位并入买方组织当前有效的组织订阅，绝不新建订阅或周期，也不延长有效期。
    if command
        .action
        .trim()
        .eq_ignore_ascii_case(MEMBERSHIP_PURCHASE_ACTION_ADD_SEATS)
    {
        return add_purchased_seats_by_order(pool, command).await;
    }
    let purchase = paid_membership_purchase_submit_command(&command)?;
    let fulfillment = FulfillMembershipPurchaseCommand {
        subject: command.subject,
        organization_subject_id: command.organization_subject_id.clone(),
        order_id: command.order_id.trim().to_owned(),
        request_no: command.request_no.trim().to_owned(),
        idempotency_key: command.idempotency_key.trim().to_owned(),
    };
    let mut tx = pool.begin().await.map_err(|error| {
        store_error(
            "failed to begin paid membership fulfillment transaction",
            error,
        )
    })?;
    let lock_key = stable_membership_i64_id(&format!(
        "membership-paid-fulfillment:{}:{}:{}",
        command.subject.tenant_id, command.subject.organization_id, command.subject.user_id
    ));
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(lock_key)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to lock paid membership fulfillment", error))?;

    let fulfillment_organization_text = membership_organization_subject_text(
        command.organization_subject_id.as_deref(),
        command.subject.organization_id,
    );
    let previous_subscription_json = if matches!(command.action.as_str(), "renew" | "upgrade") {
        load_previous_subscription(
            &mut tx,
            command.subject.tenant_id,
            &fulfillment_organization_text,
            command.subject.organization_id,
            &purchase.membership_uuid,
        )
        .await?
    } else {
        None
    };
    if let Some(outcome) = load_fulfillment_outcome_by_idempotency(&mut tx, &fulfillment).await? {
        tx.rollback().await.map_err(|error| {
            store_error(
                "failed to rollback replayed paid membership fulfillment transaction",
                error,
            )
        })?;
        return Ok(outcome);
    }
    let period_exists: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1
            FROM membership_period mp
            JOIN membership_subscription ms
              ON ms.tenant_id = mp.tenant_id
             AND ms.id = mp.subscription_id
            WHERE ms.tenant_id = CAST($1 AS TEXT)
              AND ms.organization_id IN (CAST($2 AS TEXT), CAST($5 AS TEXT))
              AND ms.owner_user_id = CAST($3 AS TEXT)
              AND mp.source_order_id = $4
        )
        "#,
    )
    .bind(command.subject.tenant_id)
    .bind(&fulfillment_organization_text)
    .bind(command.subject.user_id)
    .bind(command.order_id.trim())
    .bind(command.subject.organization_id.to_string())
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| store_error("failed to inspect paid membership reservation", error))?;
    if !period_exists {
        reserve_membership_purchase(&mut tx, &purchase).await?;
    } else {
        let snapshot_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM membership_purchase_fulfillment WHERE tenant_id = CAST($1 AS TEXT) AND order_id = $2)",
        )
        .bind(command.subject.tenant_id)
        .bind(command.order_id.trim())
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| store_error("failed to inspect membership fulfillment snapshot", error))?;
        if !snapshot_exists {
            return Err(CommerceServiceError::invalid_state(
                "legacy paid membership order has no refund-safe fulfillment snapshot",
            ));
        }
    }
    let target_period_id = membership_period_id(&purchase.membership_uuid, &purchase.order_no);
    let grant_ids =
        load_fulfillment_grant_ids(&mut tx, command.subject.tenant_id, &target_period_id).await?;
    record_fulfillment_snapshot(
        &mut tx,
        &command,
        Some(&purchase.membership_uuid),
        Some(&target_period_id),
        grant_ids,
        previous_subscription_json,
    )
    .await?;
    let outcome =
        activate_membership_purchase(&mut tx, organization_directory, &fulfillment).await?;
    tx.commit().await.map_err(|error| {
        store_error(
            "failed to commit paid membership fulfillment transaction",
            error,
        )
    })?;
    Ok(outcome)
}

/// 已支付订单的席位扩容结果。
#[derive(Debug, Clone)]
struct PaidSeatExpansion {
    /// 要追加的席位数（不是扩容后的席位总数）。
    seats: i64,
    /// 组织订阅的 `subject_id`（IAM 组织主体原始字符串）。
    organization_subject_id: String,
    /// 审计行 `reason`：带订单号，用于同一订单的重放识别。
    ///
    /// `metadata` 保持契约要求的 `{"seats":N,"mode":"add_seats"}` 形状，因此订单
    /// 身份放在 `reason` 而不是 metadata 里。
    audit_reason: String,
    /// Order-owned immutable remaining-period price proof for this expansion.
    quote: crate::team_term::MembershipSeatExpansionQuote,
}

/// 校验收到的扩容命令并挑出组织主体。
fn validate_paid_seat_expansion_command(
    command: &FulfillPaidMembershipPurchaseCommand,
) -> AppMembershipResult<PaidSeatExpansion> {
    if command.subject.tenant_id <= 0 || command.subject.user_id <= 0 {
        return Err(CommerceServiceError::validation(
            "membership seat expansion subject identifiers are invalid",
        ));
    }
    if command.package_id <= 0 {
        return Err(CommerceServiceError::validation(
            "membership seat expansion package id must be greater than zero",
        ));
    }
    for (value, name) in [
        (&command.order_id, "order id"),
        (&command.order_no, "order number"),
        (&command.request_no, "request number"),
        (&command.idempotency_key, "idempotency key"),
    ] {
        if value.trim().is_empty() {
            return Err(CommerceServiceError::validation(format!(
                "membership seat expansion {name} is required"
            )));
        }
    }
    if command.seats < 1 {
        return Err(CommerceServiceError::validation(
            "membership seat expansion seat quantity must be at least one",
        ));
    }
    let order_id = command.order_id.trim();
    let organization_subject_id = command
        .organization_subject_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != "0")
        .map(str::to_owned)
        .unwrap_or_else(|| command.subject.organization_id.to_string());
    if organization_subject_id == "0" {
        return Err(CommerceServiceError::conflict(
            "team_subscription_inactive: seat expansion requires an organization scope",
        ));
    }
    let quote = command
        .seat_expansion_quote
        .as_ref()
        .ok_or_else(|| {
            CommerceServiceError::conflict(
                "team_term_price_unavailable: paid seat expansion has no immutable quote",
            )
        })?
        .clone();
    validate_seat_expansion_quote(command, &quote)?;
    Ok(PaidSeatExpansion {
        seats: command.seats,
        organization_subject_id,
        audit_reason: format!("seat_purchase:order:{order_id}"),
        quote,
    })
}

fn validate_seat_expansion_quote(
    command: &FulfillPaidMembershipPurchaseCommand,
    quote: &crate::team_term::MembershipSeatExpansionQuote,
) -> AppMembershipResult<()> {
    if quote.quote_id.trim().is_empty()
        || quote.subscription_id.trim().is_empty()
        || quote.period_id.trim().is_empty()
        || quote.formula_version.trim().is_empty()
    {
        return Err(CommerceServiceError::validation(
            "seat expansion quote identity is incomplete",
        ));
    }
    if quote.added_seats != command.seats
        || quote.subscription_version < 0
        || quote.term_version < 1
        || quote.seat_unit_price_minor < 0
        || quote.total_time_micros <= 0
        || quote.remaining_time_micros <= 0
        || quote.remaining_time_micros > quote.total_time_micros
        || quote.quoted_amount_minor < 0
    {
        return Err(CommerceServiceError::validation(
            "seat expansion quote has invalid quantities or pricing facts",
        ));
    }
    if !quote
        .currency_code
        .trim()
        .eq_ignore_ascii_case(command.currency_code.trim())
    {
        return Err(CommerceServiceError::conflict(
            "seat_expansion_quote_currency_mismatch: quote currency does not match the paid order",
        ));
    }
    let start =
        crate::team_term::parse_team_term_timestamp(&quote.period_starts_at).ok_or_else(|| {
            CommerceServiceError::validation("seat expansion quote period start is invalid")
        })?;
    let end =
        crate::team_term::parse_team_term_timestamp(&quote.period_ends_at).ok_or_else(|| {
            CommerceServiceError::validation("seat expansion quote period end is invalid")
        })?;
    let requested =
        crate::team_term::parse_team_term_timestamp(&quote.requested_at).ok_or_else(|| {
            CommerceServiceError::validation("seat expansion quote request time is invalid")
        })?;
    let valid_until =
        crate::team_term::parse_team_term_timestamp(&quote.valid_until).ok_or_else(|| {
            CommerceServiceError::validation("seat expansion quote validity is invalid")
        })?;
    let paid_at = crate::team_term::parse_team_term_timestamp(&command.paid_at)
        .ok_or_else(|| CommerceServiceError::validation("paid expansion time is invalid"))?;
    let expected_total = (end - start).num_microseconds().ok_or_else(|| {
        CommerceServiceError::validation("seat expansion term duration overflows")
    })?;
    let expected_remaining = (end - requested).num_microseconds().ok_or_else(|| {
        CommerceServiceError::validation("seat expansion remaining time overflows")
    })?;
    if expected_total != quote.total_time_micros
        || expected_remaining != quote.remaining_time_micros
        || requested < start
        || requested >= end
        || valid_until <= requested
        || valid_until > end
    {
        return Err(CommerceServiceError::conflict(
            "seat_expansion_quote_window_invalid: quote does not describe this paid term",
        ));
    }
    if paid_at < requested || paid_at >= valid_until || paid_at >= end {
        return Err(CommerceServiceError::conflict(
            "seat_expansion_quote_expired: payment completed after the quoted term window",
        ));
    }
    Ok(())
}

fn seat_expansion_term_is_current(
    term: &crate::team_term::CurrentMembershipTeamTerm,
    quote: &crate::team_term::MembershipSeatExpansionQuote,
) -> bool {
    let Some(frozen) = term.term.as_ref() else {
        return false;
    };
    term.subscription_id == quote.subscription_id
        && term.period_id == quote.period_id
        && term.subscription_version == quote.subscription_version
        && frozen.version == quote.term_version
        && frozen.seat_unit_price_minor == quote.seat_unit_price_minor
        && frozen
            .currency_code
            .eq_ignore_ascii_case(&quote.currency_code)
}

/// 席位扩容（`action = "add_seats"`）的已支付履约。
///
/// 语义：把订单追加的席位数并入买方组织当前有效（仅 `active`）的
/// 组织订阅——`membership_subscription.seats_purchased += seats`，并要求冻结
/// 团队条款与不可变扩容报价的版本与有效期均匹配。绝不新建订阅或
/// 周期，不改 `starts_at` / `expires_at` / `current_period_id`，也不改
/// `seats_used`；只写一条 `seat_purchase` 审计（metadata
/// `{"seats":N,"mode":"add_seats"}`）。同一订单号重放返回相同结果且绝不重复累加。
async fn add_purchased_seats_by_order(
    pool: &PgPool,
    command: FulfillPaidMembershipPurchaseCommand,
) -> AppMembershipResult<FulfillMembershipPurchaseOutcome> {
    let expansion = validate_paid_seat_expansion_command(&command)?;
    let applied_at = current_timestamp_string();
    let mut tx = pool.begin().await.map_err(|error| {
        store_error(
            "failed to begin membership seat expansion transaction",
            error,
        )
    })?;
    // 与"按订单新建/续费"共用同一把主体级 advisory 事务锁：同一买方主体的已支付
    // 履约互斥，并发扩容与并发续费不会交错。
    let lock_key = stable_membership_i64_id(&format!(
        "membership-paid-fulfillment:{}:{}:{}",
        command.subject.tenant_id, command.subject.organization_id, command.subject.user_id
    ));
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(lock_key)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to lock membership seat expansion", error))?;

    if seat_expansion_already_applied(&mut tx, command.subject.tenant_id, &expansion.audit_reason)
        .await?
    {
        tx.rollback().await.map_err(|error| {
            store_error(
                "failed to rollback replayed membership seat expansion transaction",
                error,
            )
        })?;
        return Ok(FulfillMembershipPurchaseOutcome {
            accepted: true,
            replayed: true,
            fulfillment_status: "active".to_owned(),
        });
    }

    let package = load_package_for_purchase(
        &mut tx,
        command.subject.tenant_id,
        command.subject.organization_id,
        command.package_id,
    )
    .await?;
    let plan = load_plan_for_package(&mut tx, &package).await?;
    if plan.audience != "team" {
        return Err(CommerceServiceError::conflict(
            "seat_expansion_personal_plan: seat expansion requires an organization (team) plan",
        ));
    }
    let plan_storage_id = plan_id_for_storage(&plan);
    let subscription = load_seat_expansion_subscription(
        &mut tx,
        command.subject.tenant_id,
        &expansion.organization_subject_id,
        &plan_storage_id,
        &package.storage_id,
        &command.paid_at,
    )
    .await?;
    let current_term = crate::team_term::load_current_team_term(
        &mut *tx,
        command.subject.tenant_id,
        &expansion.organization_subject_id,
        command.subject.organization_id,
        &command.paid_at,
    )
    .await?
    .ok_or_else(|| {
        CommerceServiceError::conflict(
            "seat_expansion_quote_stale: the quoted paid team term is no longer current",
        )
    })?;
    if current_term.term.is_none() {
        return Err(CommerceServiceError::conflict(
            "team_term_price_unavailable: the current team term has no immutable price snapshot",
        ));
    }
    if current_term.subscription_id != subscription.subscription_id
        || subscription.version != expansion.quote.subscription_version
        || subscription.current_period_id != expansion.quote.period_id
        || !seat_expansion_term_is_current(&current_term, &expansion.quote)
    {
        return Err(CommerceServiceError::conflict(
            "seat_expansion_quote_stale: the subscription, period, term, or version changed",
        ));
    }
    crate::team_credit::ensure_team_credit_cycle_in_tx(
        &mut tx,
        command.subject.tenant_id,
        &subscription.subscription_id,
        &applied_at,
        true,
    )
    .await?;
    let snapshot_subscription_id = load_seat_expansion_subscription_id(
        &mut tx,
        command.subject.tenant_id,
        &expansion.organization_subject_id,
        &plan_storage_id,
        &package.storage_id,
    )
    .await?;
    record_fulfillment_snapshot(
        &mut tx,
        &command,
        Some(&snapshot_subscription_id),
        None,
        Vec::new(),
        None,
    )
    .await?;

    let updated = sqlx::query(
        r#"
        UPDATE membership_subscription
        SET seats_purchased = seats_purchased + $1,
            version = version + 1,
            updated_at = CAST($2 AS TIMESTAMPTZ)
        WHERE id = $3
          AND tenant_id = CAST($4 AS TEXT)
          AND subject_type = 'organization'
          AND status = 'active'
          AND version = $5
        "#,
    )
    .bind(expansion.seats)
    .bind(&applied_at)
    .bind(&subscription.subscription_id)
    .bind(command.subject.tenant_id)
    .bind(expansion.quote.subscription_version)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to expand membership subscription seats", error))?;
    if updated.rows_affected() != 1 {
        return Err(CommerceServiceError::conflict(
            "team_subscription_inactive: team subscription is no longer eligible for seat expansion",
        ));
    }

    crate::team_credit::record_team_expansion_credit_in_tx(
        &mut tx,
        command.subject.tenant_id,
        &subscription.subscription_id,
        &command.order_id,
        &expansion.quote.period_id,
        expansion.quote.term_version,
        &expansion.quote.requested_at,
        &expansion.quote.period_ends_at,
        expansion.seats,
        &applied_at,
    )
    .await?;

    insert_seat_expansion_change_log(
        &mut tx,
        &command,
        &expansion,
        &subscription.subscription_id,
        &applied_at,
    )
    .await?;

    tx.commit().await.map_err(|error| {
        store_error(
            "failed to commit membership seat expansion transaction",
            error,
        )
    })?;
    Ok(FulfillMembershipPurchaseOutcome {
        accepted: true,
        replayed: false,
        fulfillment_status: "active".to_owned(),
    })
}

#[derive(Debug, Clone)]
struct SeatExpansionSubscription {
    subscription_id: String,
    version: i64,
    current_period_id: String,
}

/// 定位买方组织在 `(tenant, subject_id=组织, plan_id)` 上的有效组织订阅。
///
/// 只接受 `active` | `grace_period` 的组织订阅，并且要求订单套餐属于该订阅的
/// 当前计划族（`plan_id` 相同，或套餐存储 id 与订阅当前套餐一致）；否则按冲突
/// 拒绝，绝不会把席位扩到别的计划上。
async fn load_seat_expansion_subscription(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: i64,
    organization_subject_id: &str,
    plan_storage_id: &str,
    package_storage_id: &str,
    at: &str,
) -> AppMembershipResult<SeatExpansionSubscription> {
    let row = sqlx::query(
        r#"
        SELECT
            ms.id AS subscription_id,
            ms.version AS subscription_version,
            COALESCE((
                SELECT mp.id
                FROM membership_period mp
                WHERE mp.tenant_id = ms.tenant_id
                  AND mp.subscription_id = ms.id
                  AND mp.status = 'active'
                  AND mp.starts_at <= CAST($5 AS TIMESTAMPTZ)
                  AND mp.ends_at > CAST($5 AS TIMESTAMPTZ)
                ORDER BY mp.starts_at DESC, mp.id DESC
                LIMIT 1
            ), '') AS current_period_id,
            ms.plan_id AS plan_storage_id,
            COALESCE(ms.package_id, '') AS package_storage_id,
            CAST(COALESCE(ms.seats_purchased, 0) AS INTEGER) AS seats_purchased
        FROM membership_subscription ms
        WHERE ms.tenant_id = CAST($1 AS TEXT)
          AND ms.subject_type = 'organization'
          AND ms.subject_id = CAST($2 AS TEXT)
          AND ms.status = 'active'
          AND (ms.plan_id = CAST($3 AS TEXT) OR ms.package_id = CAST($4 AS TEXT))
        ORDER BY ms.expires_at DESC, ms.created_at DESC, ms.id DESC
        LIMIT 1
        FOR UPDATE OF ms
        "#,
    )
    .bind(tenant_id)
    .bind(organization_subject_id)
    .bind(plan_storage_id)
    .bind(package_storage_id)
    .bind(at.trim())
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        store_error(
            "failed to load organization subscription for seat expansion",
            error,
        )
    })?
    .ok_or_else(|| {
        CommerceServiceError::conflict(
            "team_subscription_inactive: organization has no active team subscription",
        )
    })?;

    let subscription_plan_id = string_cell(&row, "plan_storage_id");
    let subscription_package_id = string_cell(&row, "package_storage_id");
    if subscription_plan_id != plan_storage_id && subscription_package_id != package_storage_id {
        return Err(CommerceServiceError::conflict(
            "seat_expansion_plan_mismatch: the package is not the organization's active team plan",
        ));
    }

    Ok(SeatExpansionSubscription {
        subscription_id: string_cell(&row, "subscription_id"),
        version: integer_cell(&row, "subscription_version"),
        current_period_id: string_cell(&row, "current_period_id"),
    })
}

/// 同一订单的扩容审计是否已经写入（幂等重放判据）。
async fn seat_expansion_already_applied(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: i64,
    audit_reason: &str,
) -> AppMembershipResult<bool> {
    sqlx::query_scalar::<_, bool>(
        r#"
        SELECT EXISTS(
            SELECT 1
            FROM membership_change_log
            WHERE tenant_id = CAST($1 AS TEXT)
              AND action = 'seat_purchase'
              AND reason = $2
              AND COALESCE(metadata ->> 'mode', '') = $3
        )
        "#,
    )
    .bind(tenant_id)
    .bind(audit_reason)
    .bind(MEMBERSHIP_PURCHASE_ACTION_ADD_SEATS)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| store_error("failed to inspect membership seat expansion replay", error))
}

/// 写席位扩容审计行：`seat_purchase` + `{"seats":N,"mode":"add_seats"}`。
async fn insert_seat_expansion_change_log(
    tx: &mut Transaction<'_, Postgres>,
    command: &FulfillPaidMembershipPurchaseCommand,
    expansion: &PaidSeatExpansion,
    subscription_id: &str,
    created_at: &str,
) -> AppMembershipResult<()> {
    sqlx::query(
        r#"
        INSERT INTO membership_change_log
            (id, uuid, tenant_id, organization_id, subscription_id, user_id, action,
             from_status, to_status, from_plan_id, operator_id, operator_type, reason,
             metadata, created_at)
        VALUES
            ($1, $2, $3, $4, $5, $6, 'seat_purchase', NULL, NULL, NULL,
             $7, 'user', $8, $9::JSONB, CAST($10 AS TIMESTAMPTZ))
        "#,
    )
    .bind(crate::entity_id::next_snowflake_i64())
    .bind(sdkwork_utils_rust::uuid())
    .bind(command.subject.tenant_id.to_string())
    .bind(&expansion.organization_subject_id)
    .bind(subscription_id)
    .bind(command.subject.user_id.to_string())
    .bind(command.subject.user_id.to_string())
    .bind(&expansion.audit_reason)
    .bind(
        serde_json::json!({
            "seats": expansion.seats,
            "mode": MEMBERSHIP_PURCHASE_ACTION_ADD_SEATS,
        })
        .to_string(),
    )
    .bind(created_at)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to insert membership seat expansion audit", error))?;
    Ok(())
}

async fn fulfill_purchase_by_order(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    command: FulfillMembershipPurchaseCommand,
) -> AppMembershipResult<FulfillMembershipPurchaseOutcome> {
    let mut tx = pool.begin().await.map_err(|error| {
        store_error("failed to begin membership fulfillment transaction", error)
    })?;
    let outcome = activate_membership_purchase(&mut tx, organization_directory, &command).await?;
    if outcome.replayed {
        tx.rollback().await.map_err(|error| {
            store_error(
                "failed to rollback replayed membership fulfillment transaction",
                error,
            )
        })?;
    } else {
        tx.commit().await.map_err(|error| {
            store_error("failed to commit membership fulfillment transaction", error)
        })?;
    }
    Ok(outcome)
}

async fn activate_membership_purchase(
    tx: &mut Transaction<'_, Postgres>,
    organization_directory: &dyn IamOrganizationDirectory,
    command: &FulfillMembershipPurchaseCommand,
) -> AppMembershipResult<FulfillMembershipPurchaseOutcome> {
    if let Some(outcome) = load_fulfillment_outcome_by_idempotency(tx, command).await? {
        return Ok(outcome);
    }

    let organization_text = membership_organization_subject_text(
        command.organization_subject_id.as_deref(),
        command.subject.organization_id,
    );
    let row = sqlx::query(
        r#"
        SELECT ms.id, ms.status, mp.status AS period_status
        FROM membership_period mp
        JOIN membership_subscription ms
          ON ms.tenant_id = mp.tenant_id
         AND ms.id = mp.subscription_id
        WHERE ms.tenant_id = CAST($1 AS TEXT)
          AND ms.organization_id IN (CAST($2 AS TEXT), CAST($5 AS TEXT))
          AND ms.owner_user_id = CAST($3 AS TEXT)
          AND mp.source_order_id = $4
        ORDER BY mp.created_at DESC
        LIMIT 1
        "#,
    )
    .bind(command.subject.tenant_id)
    .bind(&organization_text)
    .bind(command.subject.user_id)
    .bind(&command.order_id)
    .bind(command.subject.organization_id.to_string())
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        store_error(
            "failed to load membership subscription for fulfillment",
            error,
        )
    })?;

    let Some(row) = row else {
        return Err(CommerceServiceError::not_found(
            "membership subscription pending activation was not found for order",
        ));
    };

    let subscription_id = string_cell(&row, "id");
    let subscription_status = string_cell(&row, "status");
    let period_status = string_cell(&row, "period_status");
    if subscription_status == "active" && period_status == "active" {
        return Ok(FulfillMembershipPurchaseOutcome {
            accepted: true,
            replayed: true,
            fulfillment_status: "active".to_owned(),
        });
    }
    if !matches!(
        subscription_status.as_str(),
        "pending_activation" | "active"
    ) || !matches!(period_status.as_str(), "pending_activation" | "active")
    {
        return Err(CommerceServiceError::conflict(
            "membership subscription is not eligible for fulfillment",
        ));
    }

    let updated_at = format_unix_timestamp(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or(0),
    );
    activate_membership_subscription_records(
        tx,
        organization_directory,
        &subscription_id,
        &command.order_id,
        command.subject.tenant_id,
        command.subject.user_id,
        &command.request_no,
        &command.idempotency_key,
        &updated_at,
    )
    .await?;

    Ok(FulfillMembershipPurchaseOutcome {
        accepted: true,
        replayed: false,
        fulfillment_status: "active".to_owned(),
    })
}

/// Revalidates the retained `suspended` seat assignments of one team
/// subscription before a renewal/restoration makes the term effective.
///
/// Only rows already in `state = 'suspended'` are considered: no pending
/// candidate is consumed and no seat row is created. Each candidate must still
/// belong to the subscription's bound organization, still be an active member
/// according to the IAM-owned directory port (`filter_active_member_ids`), and
/// still fit the licensed `seats_purchased` capacity. Valid rows go back to
/// `active`; invalid rows are closed as `revoked` with a machine-readable
/// `revoked_reason` and a `seat_revoke` audit row. Any directory error fails
/// the activation transaction closed, so a term never becomes active on
/// unvalidated memberships.
async fn revalidate_suspended_team_seats(
    tx: &mut Transaction<'_, Postgres>,
    organization_directory: &dyn IamOrganizationDirectory,
    subscription_id: &str,
    tenant_id: i64,
    updated_at: &str,
) -> AppMembershipResult<()> {
    let subscription = sqlx::query(
        r#"
        SELECT ms.subject_type,
               ms.organization_binding_status,
               COALESCE(ms.subject_id, '') AS subject_id,
               CAST(COALESCE(ms.seats_purchased, 0) AS INTEGER) AS seats_purchased
        FROM membership_subscription ms
        WHERE ms.id = $1
          AND ms.tenant_id = CAST($2 AS TEXT)
        "#,
    )
    .bind(subscription_id)
    .bind(tenant_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        store_error(
            "failed to load team subscription for seat revalidation",
            error,
        )
    })?;
    let Some(subscription) = subscription else {
        return Ok(());
    };
    if string_cell(&subscription, "subject_type") != "organization" {
        return Ok(());
    }

    // Lock the suspended rows so a concurrent assign/release cannot change
    // them while capacity is being revalidated. Selecting only suspended rows
    // makes this a pure restore/close pass over existing assignments.
    let seat_rows = sqlx::query(
        r#"
        SELECT CAST(id AS TEXT) AS id,
               CAST(user_id AS TEXT) AS user_id,
               CAST(organization_id AS TEXT) AS organization_id,
               CAST(seat_no AS INTEGER) AS seat_no
        FROM membership_seat_assignment
        WHERE tenant_id = CAST($1 AS TEXT)
          AND subscription_id = $2
          AND state = 'suspended'
        ORDER BY seat_no ASC, id ASC
        FOR UPDATE
        "#,
    )
    .bind(tenant_id)
    .bind(subscription_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| store_error("failed to load suspended seat assignments", error))?;
    if seat_rows.is_empty() {
        return Ok(());
    }

    let tenant_text = tenant_id.to_string();
    let bound_organization = string_cell(&subscription, "organization_binding_status") == "bound";
    let organization_id = string_cell(&subscription, "subject_id").trim().to_owned();
    let valid_organization =
        bound_organization && !organization_id.is_empty() && organization_id != "0";
    let capacity = integer_cell(&subscription, "seats_purchased").max(0);

    // One set-based IAM directory query decides membership for every row
    // whose organization still matches. A directory failure is propagated so
    // the activation transaction rolls back (fail closed).
    let mut candidates: Vec<String> = Vec::new();
    if valid_organization {
        for row in &seat_rows {
            if string_cell(row, "organization_id") == organization_id {
                candidates.push(string_cell(row, "user_id"));
            }
        }
    }
    candidates.sort();
    candidates.dedup();
    let active_member_ids = if candidates.is_empty() {
        Vec::new()
    } else {
        organization_directory
            .filter_active_member_ids(&tenant_text, &organization_id, &candidates)
            .await
            .map_err(|error| {
                directory_error(
                    "failed to revalidate suspended organization seat memberships",
                    error,
                )
            })?
    };
    let active_members: HashSet<String> = active_member_ids.into_iter().collect();

    // Renewal must not resurrect a grant whose acquisition source is no longer
    // valid. Reuse the same claims evaluator semantics (current department
    // policies, IAM directory snapshot, blacklist): close invalid claims and
    // keep only grants with at least one valid current source. No new
    // allocation, claim or pending-candidate consumption happens here.
    let valid_source_assignments = if valid_organization {
        let claim_scope = AppMembershipTeamScope {
            tenant_id: tenant_text.clone(),
            organization_id: organization_id.clone(),
            user_id: "system:membership-team-seat-renewal".to_owned(),
        };
        crate::team_seat_claims::validate_suspended_grant_claim_sources(
            tx,
            organization_directory,
            &claim_scope,
            subscription_id,
            updated_at,
        )
        .await?
    } else {
        HashSet::new()
    };

    let active_count: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM membership_seat_assignment
        WHERE tenant_id = CAST($1 AS TEXT)
          AND subscription_id = $2
          AND state = 'active'
        "#,
    )
    .bind(tenant_id)
    .bind(subscription_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| store_error("failed to count active seats before revalidation", error))?;
    let mut occupied = active_count.max(0);

    for row in &seat_rows {
        let assignment_id = string_cell(row, "id");
        let user_id = string_cell(row, "user_id");
        let assignment_organization = string_cell(row, "organization_id");
        let seat_no = integer_cell(row, "seat_no");
        let invalid_reason = if !valid_organization {
            Some("renewal_organization_invalid")
        } else if assignment_organization != organization_id {
            Some("renewal_organization_mismatch")
        } else if !active_members.contains(&user_id) {
            Some("renewal_member_not_active")
        } else if !valid_source_assignments.contains(&assignment_id) {
            Some("renewal_source_lost")
        } else if seat_no < 1 || seat_no > capacity || occupied >= capacity {
            Some("renewal_capacity_exceeded")
        } else {
            None
        };

        if let Some(reason) = invalid_reason {
            let revoked = sqlx::query(
                r#"
                UPDATE membership_seat_assignment
                SET state = 'revoked',
                    revoked_at = CAST($1 AS TIMESTAMPTZ),
                    revoked_reason = $3,
                    revoke_actor_user_id = NULL,
                    version = version + 1,
                    updated_at = CAST($1 AS TIMESTAMPTZ)
                WHERE id = $2
                  AND tenant_id = CAST($4 AS TEXT)
                  AND state = 'suspended'
                "#,
            )
            .bind(updated_at)
            .bind(&assignment_id)
            .bind(reason)
            .bind(tenant_id)
            .execute(&mut **tx)
            .await
            .map_err(|error| store_error("failed to close invalid suspended seat", error))?;
            if revoked.rows_affected() == 1 {
                // A closed grant must not leave active source claims behind
                // (INV-02). The claims stay as revoked history; a future
                // renewal (or AUTO/LOGIN trigger) creates new ones.
                let closed_claims = sqlx::query(
                    r#"
                    UPDATE membership_seat_source_claim
                    SET state = 'revoked',
                        closed_at = CAST($1 AS TIMESTAMPTZ),
                        close_reason = $2,
                        updated_at = CAST($1 AS TIMESTAMPTZ)
                    WHERE tenant_id = CAST($3 AS TEXT)
                      AND subscription_id = $4
                      AND assignment_id = CAST($5 AS TEXT)
                      AND state = 'active'
                    "#,
                )
                .bind(updated_at)
                .bind(reason)
                .bind(tenant_id)
                .bind(subscription_id)
                .bind(&assignment_id)
                .execute(&mut **tx)
                .await
                .map_err(|error| {
                    store_error(
                        "failed to close source claims of an invalid suspended seat",
                        error,
                    )
                })?
                .rows_affected();
                insert_system_seat_change_log(
                    tx,
                    &tenant_text,
                    &string_cell(&subscription, "subject_id"),
                    subscription_id,
                    &user_id,
                    "seat_revoke",
                    reason,
                    serde_json::json!({
                        "reason": reason,
                        "seatNo": seat_no,
                        "userId": user_id,
                    }),
                    updated_at,
                )
                .await?;
                if closed_claims > 0 {
                    insert_system_seat_change_log(
                        tx,
                        &tenant_text,
                        &string_cell(&subscription, "subject_id"),
                        subscription_id,
                        &user_id,
                        "seat_claim",
                        reason,
                        serde_json::json!({
                            "reason": reason,
                            "assignmentId": assignment_id,
                            "state": "revoked",
                            "closedClaimCount": closed_claims,
                        }),
                        updated_at,
                    )
                    .await?;
                }
            }
            continue;
        }

        let restored = sqlx::query(
            r#"
            UPDATE membership_seat_assignment
            SET state = 'active',
                version = version + 1,
                updated_at = CAST($1 AS TIMESTAMPTZ)
            WHERE id = $2
              AND tenant_id = CAST($3 AS TEXT)
              AND state = 'suspended'
            "#,
        )
        .bind(updated_at)
        .bind(&assignment_id)
        .bind(tenant_id)
        .execute(&mut **tx)
        .await
        .map_err(|error| store_error("failed to restore validated suspended seat", error))?;
        if restored.rows_affected() == 1 {
            occupied += 1;
            insert_system_seat_change_log(
                tx,
                &tenant_text,
                &string_cell(&subscription, "subject_id"),
                subscription_id,
                &user_id,
                "seat_restore",
                "renewal_revalidated",
                serde_json::json!({
                    "seatNo": seat_no,
                    "userId": user_id,
                }),
                updated_at,
            )
            .await?;
        }
    }

    // Recount occupied seats from the ledger (active + any still suspended) so
    // closed invalid rows free capacity while restored rows keep theirs.
    sqlx::query(
        r#"
        UPDATE membership_subscription
        SET seats_used = (
                SELECT COUNT(*) FROM membership_seat_assignment a
                 WHERE a.tenant_id = CAST($3 AS TEXT) AND a.subscription_id = $2
                   AND a.state IN ('active', 'suspended')
            ),
            version = version + 1,
            updated_at = CAST($1 AS TIMESTAMPTZ)
        WHERE id = $2
          AND tenant_id = CAST($3 AS TEXT)
        "#,
    )
    .bind(updated_at)
    .bind(subscription_id)
    .bind(tenant_id)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to recount seats after renewal revalidation", error))?;
    Ok(())
}

/// Applies the `pending_activation` -> `active` transition to one
/// subscription and every row issued with it.
///
/// The paid flow resolves the subscription by order first; the operator grant
/// already knows the subscription id, so both callers share this transition
/// instead of duplicating five statements.
#[allow(clippy::too_many_arguments)]
async fn activate_membership_subscription_records(
    tx: &mut Transaction<'_, Postgres>,
    organization_directory: &dyn IamOrganizationDirectory,
    subscription_id: &str,
    order_id: &str,
    tenant_id: i64,
    owner_user_id: i64,
    request_no: &str,
    idempotency_key: &str,
    updated_at: &str,
) -> AppMembershipResult<()> {
    // Restoration happens before the term is made effective. Only existing
    // `suspended` rows are considered: pending candidates are never consumed
    // and no new seat row is created. IAM-dependent validation fails the whole
    // transaction closed (the subscription stays pending_activation).
    revalidate_suspended_team_seats(
        tx,
        organization_directory,
        subscription_id,
        tenant_id,
        updated_at,
    )
    .await?;

    sqlx::query(
        r#"
        UPDATE membership_subscription
        SET status = 'active',
            request_no = $1,
            idempotency_key = $2,
            updated_at = $3::timestamptz
        WHERE id = $4
          AND tenant_id = CAST($5 AS TEXT)
          AND status = 'pending_activation'
        "#,
    )
    .bind(request_no)
    .bind(idempotency_key)
    .bind(updated_at)
    .bind(subscription_id)
    .bind(tenant_id)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to activate membership subscription", error))?;

    sqlx::query(
        r#"
        UPDATE membership_period
        SET status = 'active',
            updated_at = $1::timestamptz
        WHERE subscription_id = $2
          AND tenant_id = CAST($3 AS TEXT)
          AND source_order_id = $4
          AND status = 'pending_activation'
        "#,
    )
    .bind(updated_at)
    .bind(subscription_id)
    .bind(tenant_id)
    .bind(order_id)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to activate membership period", error))?;

    sqlx::query(
        r#"
        UPDATE membership_entitlement_grant
        SET status = 'active',
            updated_at = $1::timestamptz
        WHERE source_type = 'membership_subscription'
          AND source_id = $2
          AND tenant_id = CAST($3 AS TEXT)
          AND status = 'pending'
        "#,
    )
    .bind(updated_at)
    .bind(subscription_id)
    .bind(tenant_id)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to activate entitlement grants", error))?;

    sqlx::query(
        r#"
        UPDATE membership_entitlement_account
        SET status = 'active',
            updated_at = $1::timestamptz
        WHERE tenant_id = CAST($2 AS TEXT)
          AND subject_type = 'user'
          AND subject_id = CAST($3 AS TEXT)
          AND status = 'pending'
          AND benefit_id IN (
              SELECT benefit_id
              FROM membership_entitlement_grant
              WHERE source_type = 'membership_subscription'
                AND source_id = $4
                AND tenant_id = CAST($5 AS TEXT)
          )
        "#,
    )
    .bind(updated_at)
    .bind(tenant_id)
    .bind(owner_user_id)
    .bind(subscription_id)
    .bind(tenant_id)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to activate entitlement accounts", error))?;

    // Qualification grants follow the same pending -> active lifecycle as the
    // subscription they were issued with.
    sqlx::query(
        r#"
        UPDATE membership_qualification_grant
        SET status = 'active',
            updated_at = $1::timestamptz
        WHERE source_type = 'membership_subscription'
          AND source_id = $2
          AND tenant_id = CAST($3 AS TEXT)
          AND status = 'pending'
        "#,
    )
    .bind(updated_at)
    .bind(subscription_id)
    .bind(tenant_id)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to activate membership qualification grants", error))?;
    crate::team_credit::ensure_team_credit_cycle_in_tx(
        tx,
        tenant_id,
        subscription_id,
        updated_at,
        true,
    )
    .await?;
    Ok(())
}

async fn grant_coupon_subscription(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    command: GrantCouponSubscriptionCommand,
) -> AppMembershipResult<CouponSubscriptionFulfillmentOutcome> {
    validate_coupon_subscription_command(&command)?;
    validate_coupon_package_postgres(pool, &command).await?;

    let purchase = SubmitMembershipPurchaseCommand {
        subject: command.subject,
        package_id: command.package_id,
        order_uuid: command.order_id.clone(),
        membership_uuid: command.subscription_id.clone(),
        order_no: command.request_no.clone(),
        idempotency_key: format!("{}:subscription", command.idempotency_key),
        requested_at: command.requested_at.clone(),
        action: "purchase".to_owned(),
        // Coupon subscriptions are personal grants; team seat licensing is
        // bound only by paid organization orders.
        seats: 1,
        organization_subject_id: None,
        duration_override: None,
        grace_days_override: None,
        seats_explicit: false,
        team_term: None,
    };
    submit_purchase(pool, purchase).await?;
    apply_coupon_subscription_quota_postgres(pool, &command).await?;
    let fulfillment = fulfill_purchase_by_order(
        pool,
        organization_directory,
        FulfillMembershipPurchaseCommand {
            subject: command.subject,
            organization_subject_id: None,
            order_id: command.order_id.clone(),
            request_no: command.request_no.clone(),
            idempotency_key: command.idempotency_key.clone(),
        },
    )
    .await?;

    let row = sqlx::query(
        r#"
        SELECT id, CAST(starts_at AS TEXT) AS starts_at, CAST(expires_at AS TEXT) AS expires_at
        FROM membership_subscription
        WHERE tenant_id = CAST($1 AS TEXT)
          AND owner_user_id = CAST($2 AS TEXT)
          AND source_order_id = $3
        ORDER BY created_at DESC
        LIMIT 1
        "#,
    )
    .bind(command.subject.tenant_id)
    .bind(command.subject.user_id)
    .bind(&command.order_id)
    .fetch_one(pool)
    .await
    .map_err(|error| store_error("failed to load coupon subscription outcome", error))?;

    Ok(CouponSubscriptionFulfillmentOutcome {
        accepted: fulfillment.accepted,
        replayed: fulfillment.replayed,
        subscription_id: string_cell(&row, "id"),
        starts_at: string_cell(&row, "starts_at"),
        expires_at: string_cell(&row, "expires_at"),
        fulfillment_status: fulfillment.fulfillment_status,
    })
}

fn validate_coupon_subscription_command(
    command: &GrantCouponSubscriptionCommand,
) -> AppMembershipResult<()> {
    if command.product_id.trim().is_empty()
        || command.sku_id.trim().is_empty()
        || command.order_id.trim().is_empty()
        || command.subscription_id.trim().is_empty()
        || command.request_no.trim().is_empty()
        || command.idempotency_key.trim().is_empty()
    {
        return Err(CommerceServiceError::validation(
            "coupon subscription identity fields are required",
        ));
    }
    if command.package_id <= 0 {
        return Err(CommerceServiceError::validation(
            "coupon subscription package is invalid",
        ));
    }
    validate_coupon_subscription_quota_contract(
        &command.period,
        command.duration_days,
        command.daily_quota,
        command.total_quota,
    )?;
    Ok(())
}

async fn validate_coupon_package_postgres(
    pool: &PgPool,
    command: &GrantCouponSubscriptionCommand,
) -> AppMembershipResult<()> {
    // Validated against the membership-owned `membership_package` row alone.
    // This used to cross-check `commerce_product_sku` / `commerce_product_spu`,
    // but a membership package no longer projects a SKU row into the
    // merchandise-owned catalog, so the declared SKU must match the package's
    // own `sku_id`. `product_id` stays a required correlation field carried by
    // the order line; membership owns no product identity to check it against.
    let matched = sqlx::query_scalar::<_, i64>(
        r#"
        SELECT COUNT(1)
        FROM membership_package p
        WHERE (p.tenant_id = CAST($1 AS TEXT))
          AND (p.organization_id = CAST($2 AS TEXT) OR p.organization_id = '0')
          AND p.external_id = $3
          AND p.duration_days = $4
          AND p.status = 'active'
          AND p.sku_id = CAST($5 AS TEXT)
        "#,
    )
    .bind(command.subject.tenant_id)
    .bind(command.subject.organization_id)
    .bind(command.package_id)
    .bind(command.duration_days)
    .bind(command.sku_id.trim())
    .fetch_one(pool)
    .await
    .map_err(|error| store_error("failed to validate coupon subscription SKU", error))?;
    if matched != 1 {
        return Err(CommerceServiceError::conflict(
            "coupon subscription package does not match the declared SKU",
        ));
    }
    Ok(())
}

async fn apply_coupon_subscription_quota_postgres(
    pool: &PgPool,
    command: &GrantCouponSubscriptionCommand,
) -> AppMembershipResult<()> {
    let mut tx = pool.begin().await.map_err(|error| {
        store_error(
            "failed to begin coupon subscription quota transaction",
            error,
        )
    })?;
    let row = sqlx::query(
        r#"
        SELECT g.id AS grant_id, g.benefit_id, CAST(g.granted_quantity AS BIGINT) AS granted_quantity,
               COALESCE(g.grant_policy, '') AS grant_policy
        FROM membership_entitlement_grant g
        JOIN membership_benefit_definition d
          ON d.tenant_id = g.tenant_id AND d.id = g.benefit_id
        WHERE g.tenant_id = CAST($1 AS TEXT)
          AND g.subject_type = 'user'
          AND g.subject_id = CAST($2 AS TEXT)
          AND g.source_type = 'membership_subscription'
          AND g.source_id = $3
          AND d.benefit_code IN ('ai_quota', 'exclusive_model')
        ORDER BY g.created_at ASC
        LIMIT 1
        FOR UPDATE OF g
        "#,
    )
    .bind(command.subject.tenant_id)
    .bind(command.subject.user_id)
    .bind(&command.subscription_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| store_error("failed to load coupon quota entitlement grant", error))?
    .ok_or_else(|| {
        CommerceServiceError::conflict("subscription SKU does not provide an AI quota benefit")
    })?;
    let grant_id = string_cell(&row, "grant_id");
    let benefit_id = string_cell(&row, "benefit_id");
    let old_quantity = integer_cell(&row, "granted_quantity").max(0);
    let old_policy = string_cell(&row, "grant_policy");
    let policy = serde_json::json!({
        "kind": "coupon_subscription_quota",
        "couponOrderId": command.order_id,
        "period": command.period,
        "dailyQuota": command.daily_quota,
        "totalQuota": command.total_quota,
    })
    .to_string();
    if old_policy == policy && old_quantity == command.total_quota {
        tx.rollback().await.map_err(|error| {
            store_error(
                "failed to rollback replayed coupon quota transaction",
                error,
            )
        })?;
        return Ok(());
    }

    let delta = command.total_quota - old_quantity;
    let updated = sqlx::query(
        r#"
        UPDATE membership_entitlement_account
        SET total_granted = CAST(CAST(total_granted AS BIGINT) + $1 AS TEXT),
            balance = CAST(CAST(balance AS BIGINT) + $1 AS TEXT),
            version = version + 1,
            updated_at = $2::timestamptz
        WHERE tenant_id = CAST($3 AS TEXT)
          AND subject_type = 'user'
          AND subject_id = CAST($4 AS TEXT)
          AND benefit_id = $5
          AND CAST(balance AS BIGINT) + $1 >= 0
        "#,
    )
    .bind(delta)
    .bind(&command.requested_at)
    .bind(command.subject.tenant_id)
    .bind(command.subject.user_id)
    .bind(&benefit_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to apply coupon quota to entitlement account", error))?;
    if updated.rows_affected() != 1 {
        return Err(CommerceServiceError::conflict(
            "coupon subscription entitlement account is unavailable",
        ));
    }
    sqlx::query(
        r#"
        UPDATE membership_entitlement_grant
        SET granted_quantity = CAST($1 AS TEXT), grant_policy = $2, updated_at = $3::timestamptz
        WHERE id = $4 AND tenant_id = CAST($5 AS TEXT)
        "#,
    )
    .bind(command.total_quota)
    .bind(policy)
    .bind(&command.requested_at)
    .bind(&grant_id)
    .bind(command.subject.tenant_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to persist coupon quota grant policy", error))?;
    tx.commit().await.map_err(|error| {
        store_error(
            "failed to commit coupon subscription quota transaction",
            error,
        )
    })?;
    Ok(())
}

async fn load_fulfillment_outcome_by_idempotency(
    tx: &mut Transaction<'_, Postgres>,
    command: &FulfillMembershipPurchaseCommand,
) -> AppMembershipResult<Option<FulfillMembershipPurchaseOutcome>> {
    let organization_text = membership_organization_subject_text(
        command.organization_subject_id.as_deref(),
        command.subject.organization_id,
    );
    let row = sqlx::query(
        r#"
        SELECT ms.status
        FROM membership_period mp
        JOIN membership_subscription ms
          ON ms.tenant_id = mp.tenant_id
         AND ms.id = mp.subscription_id
        WHERE ms.tenant_id = CAST($1 AS TEXT)
          AND ms.organization_id IN (CAST($2 AS TEXT), CAST($5 AS TEXT))
          AND ms.owner_user_id = CAST($3 AS TEXT)
          AND mp.source_order_id = $4
          AND mp.status = 'active'
          AND ms.status = 'active'
        ORDER BY mp.updated_at DESC
        LIMIT 1
        "#,
    )
    .bind(command.subject.tenant_id)
    .bind(&organization_text)
    .bind(command.subject.user_id)
    .bind(&command.order_id)
    .bind(command.subject.organization_id.to_string())
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        store_error(
            "failed to load membership fulfillment idempotency record",
            error,
        )
    })?;

    Ok(row.map(|_| FulfillMembershipPurchaseOutcome {
        accepted: true,
        replayed: true,
        fulfillment_status: "active".to_owned(),
    }))
}

async fn persist_membership_subscription(
    tx: &mut Transaction<'_, Postgres>,
    command: &SubmitMembershipPurchaseCommand,
    package: &ParsedMembershipPackage,
    plan: &StoredMembershipPlan,
    binding: &MembershipPurchaseBinding,
    expires_at: &str,
    grace_until: &str,
) -> AppMembershipResult<()> {
    let period_id = membership_period_id(&binding.membership_uuid, &command.order_no);
    let package_id = package.storage_id.clone();
    let plan_storage_id = plan_id_for_storage(plan);
    let plan_version_storage_id = plan_version_id_for_storage(plan);

    // Organization (team) plans always bind the subscription to the IAM
    // organization and license seats; personal plans keep subject_type='user'
    // and a single implicit seat.
    let team = plan.audience == "team";
    let seats = command.seats.max(1);
    let organization_subject_id = command
        .organization_subject_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| command.subject.organization_id.to_string());
    // A team order placed from a session without a real organization is
    // fulfilled as an *unbound* subscription: the buyer may pay for team seats
    // first and bind an organization afterwards. It keeps
    // subject_type='organization' with an empty subject_id (never the platform
    // sentinel '0'), so no organization-scoped read can ever match it.
    let unbound = team && !is_team_organization_scope(&organization_subject_id);
    let subscription_subject_type = if team { "organization" } else { "user" };
    let subscription_subject_id = if unbound {
        String::new()
    } else if team {
        organization_subject_id.clone()
    } else {
        command.subject.user_id.to_string()
    };
    // Binding writes the real organization scope; an unbound row keeps the
    // platform scope until POST /team/subscription/bind consumes it.
    // Bound team rows store the canonical organization subject string in
    // both subject_id and organization_id, so every later join/filter on
    // either column agrees regardless of how the row was born. (The numeric
    // projection of an `iamorg-` id is a subject-struct concern only.)
    let subscription_organization_id = if unbound {
        "0".to_owned()
    } else if team {
        organization_subject_id.clone()
    } else {
        command.subject.organization_id.to_string()
    };

    if binding.persistence_mode == MembershipPurchasePersistenceMode::New {
        if unbound {
            // At most one active unbound team subscription per buyer: a second
            // unbound purchase would leave two paid seat pools with no owner.
            let existing_unbound: bool = sqlx::query_scalar(
                r#"
                SELECT EXISTS(
                    SELECT 1
                    FROM membership_subscription ms
                    WHERE ms.tenant_id = CAST($1 AS TEXT)
                      AND ms.owner_user_id = CAST($2 AS TEXT)
                      AND ms.subject_type = 'organization'
                      AND ms.organization_binding_status = 'unbound'
                      AND ms.status IN ('pending_activation', 'active', 'grace_period')
                )
                "#,
            )
            .bind(command.subject.tenant_id)
            .bind(command.subject.user_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(|error| {
                store_error("failed to inspect active unbound team subscription", error)
            })?;
            if existing_unbound {
                return Err(CommerceServiceError::conflict(
                    "team_subscription_already_unbound: the caller already owns an unbound team subscription",
                ));
            }
        }
        if team {
            sqlx::query(
                r#"
                INSERT INTO membership_subscription
                    (id, tenant_id, organization_id, category, subscription_no, subject_type, subject_id,
                     owner_user_id, plan_id, plan_version_id, package_id, current_period_id,
                     source_order_id, status, starts_at, expires_at,
                     grace_until, cancel_at_period_end, seats_purchased, seats_used, seat_policy,
                     auto_assign_seat, organization_binding_status, request_no, idempotency_key,
                     created_at, updated_at)
                VALUES
                    ($1, CAST($2 AS TEXT), CAST($3 AS TEXT), $18, $4, 'organization', CAST($5 AS TEXT),
                     CAST($6 AS TEXT), $7, $8, $9, $10, $11, 'pending_activation', $12::timestamptz, $13::timestamptz,
                     $21::timestamptz, 0, $19, 0, 'strict', 1, $20, $14, $15, $16::timestamptz, $17::timestamptz)
                "#,
            )
            .bind(&binding.membership_uuid)
            .bind(command.subject.tenant_id)
            .bind(&subscription_organization_id)
            .bind(&binding.membership_uuid)
            .bind(&subscription_subject_id)
            .bind(command.subject.user_id)
            .bind(&plan_storage_id)
            .bind(&plan_version_storage_id)
            .bind(&package_id)
            .bind(&period_id)
            .bind(&command.order_uuid)
            .bind(&binding.period_starts_at)
            .bind(expires_at)
            .bind(&command.order_no)
            .bind(&command.idempotency_key)
            .bind(&command.requested_at)
            .bind(&command.requested_at)
            .bind(&plan.item.category)
            .bind(seats)
            .bind(if unbound { "unbound" } else { "bound" })
            .bind(grace_until)
            .execute(&mut **tx)
            .await
            .map_err(|error| store_error("failed to insert membership subscription", error))?;
        } else {
            sqlx::query(
                r#"
                INSERT INTO membership_subscription
                    (id, tenant_id, organization_id, category, subscription_no, subject_type, subject_id,
                     owner_user_id, plan_id, plan_version_id, package_id, current_period_id,
                     source_order_id, status, starts_at, expires_at,
                     grace_until, cancel_at_period_end, request_no, idempotency_key, created_at, updated_at)
                VALUES
                    ($1, CAST($2 AS TEXT), CAST($3 AS TEXT), $18, $4, 'user', CAST($5 AS TEXT),
                     CAST($6 AS TEXT), $7, $8, $9, $10, $11, 'pending_activation', $12::timestamptz, $13::timestamptz,
                     NULL, 0, $14, $15, $16::timestamptz, $17::timestamptz)
                "#,
            )
            .bind(&binding.membership_uuid)
            .bind(command.subject.tenant_id)
            .bind(command.subject.organization_id)
            .bind(&binding.membership_uuid)
            .bind(command.subject.user_id)
            .bind(command.subject.user_id)
            .bind(&plan_storage_id)
            .bind(&plan_version_storage_id)
            .bind(&package_id)
            .bind(&period_id)
            .bind(&command.order_uuid)
            .bind(&binding.period_starts_at)
            .bind(expires_at)
            .bind(&command.order_no)
            .bind(&command.idempotency_key)
            .bind(&command.requested_at)
            .bind(&command.requested_at)
            .bind(&plan.item.category)
            .execute(&mut **tx)
            .await
            .map_err(|error| store_error("failed to insert membership subscription", error))?;
        }
    } else {
        sqlx::query(
            r#"
            UPDATE membership_subscription
            SET plan_id = $1,
                plan_version_id = $2,
                package_id = $3,
                -- A running-term renewal buys a future period: keep pointing
                -- at the period that currently licenses seats until the new
                -- period actually starts. The lifecycle sweep promotes it at
                -- the boundary. A renewal after expiry starts now and switches
                -- immediately.
                current_period_id = CASE
                    WHEN $6 AND CAST($7 AS TIMESTAMPTZ) > CAST($11 AS TIMESTAMPTZ)
                        THEN current_period_id
                    ELSE $4
                END,
                source_order_id = $5,
                status = 'pending_activation',
                starts_at = CASE WHEN $6 THEN starts_at ELSE $7::timestamptz END,
                expires_at = $8::timestamptz,
                grace_until = $18::timestamptz,
                request_no = $9,
                idempotency_key = $10,
                category = $16,
                -- Renew/upgrade keep the licensed seat pool untouched: the
                -- only seat-quantity expansion is the separate add_seats
                -- fulfilment path. No seat total is assigned here.
                updated_at = $11::timestamptz
            WHERE id = $12
              AND tenant_id = CAST($13 AS TEXT)
              AND (
                  organization_id = CAST($14 AS TEXT)
                  OR subject_id = CAST($15 AS TEXT)
              )
              AND subject_type = $17
              AND subject_id = CAST($15 AS TEXT)
              AND organization_binding_status = 'bound'
            "#,
        )
        .bind(&plan_storage_id)
        .bind(&plan_version_storage_id)
        .bind(&package_id)
        .bind(&period_id)
        .bind(&command.order_uuid)
        .bind(binding.persistence_mode == MembershipPurchasePersistenceMode::Renew)
        .bind(&binding.period_starts_at)
        .bind(expires_at)
        .bind(&command.order_no)
        .bind(&command.idempotency_key)
        .bind(&command.requested_at)
        .bind(&binding.membership_uuid)
        .bind(command.subject.tenant_id)
        .bind(command.subject.organization_id)
        .bind(&subscription_subject_id)
        .bind(&plan.item.category)
        .bind(subscription_subject_type)
        .bind(grace_until)
        .execute(&mut **tx)
        .await
        .map_err(|error| store_error("failed to update membership subscription", error))?;
    }

    sqlx::query(
        r#"
        INSERT INTO membership_period
            (id, tenant_id, organization_id, category, period_no, subscription_id, subject_type,
             subject_id, plan_id, plan_version_id, starts_at, ends_at, status,
             source_order_id, request_no, idempotency_key,
             created_at, updated_at)
        VALUES
            ($1, CAST($2 AS TEXT), CAST($3 AS TEXT), $16, $4, $5, $17,
             CAST($6 AS TEXT), $7, $8, $9::timestamptz, $10::timestamptz, 'pending_activation',
             $11, $12, $13, $14::timestamptz, $15::timestamptz)
        "#,
    )
    .bind(&period_id)
    .bind(command.subject.tenant_id)
    .bind(&subscription_organization_id)
    .bind(&period_id)
    .bind(&binding.membership_uuid)
    .bind(&subscription_subject_id)
    .bind(&plan_storage_id)
    .bind(&plan_version_storage_id)
    .bind(&binding.period_starts_at)
    .bind(expires_at)
    .bind(&command.order_uuid)
    .bind(&command.order_no)
    .bind(format!("{}-period", command.idempotency_key))
    .bind(&command.requested_at)
    .bind(&command.requested_at)
    .bind(&plan.item.category)
    .bind(subscription_subject_type)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to insert membership period", error))?;

    if team {
        if let Some(team_term) = command.team_term.as_ref() {
            validate_team_term_capture(team_term)?;
            sqlx::query(
                r#"
                INSERT INTO membership_team_term
                    (id, uuid, tenant_id, organization_id, subscription_id, period_id,
                     source_order_id, source_order_line_id, source_requested_at,
                     seat_unit_price_minor, currency_code, seat_floor, seat_ceiling,
                     seat_credit_monthly_amount, seat_credit_policy_version,
                     pricing_source, captured_at, version, created_at)
                VALUES
                    ($1, $2, CAST($3 AS TEXT), CAST($4 AS TEXT), $5, $6,
                     $7, $8, CAST($9 AS TIMESTAMPTZ),
                     $10, $11, $12, $13,
                     $14, $15,
                     $16, CAST($17 AS TIMESTAMPTZ), 1, CAST($17 AS TIMESTAMPTZ))
                "#,
            )
            .bind(&period_id)
            .bind(sdkwork_utils_rust::uuid())
            .bind(command.subject.tenant_id)
            .bind(&subscription_organization_id)
            .bind(&binding.membership_uuid)
            .bind(&period_id)
            .bind(&command.order_uuid)
            .bind(team_term.order_item_id.trim())
            .bind(team_term.requested_at.trim())
            .bind(team_term.seat_unit_price_minor)
            .bind(team_term.currency_code.trim().to_ascii_uppercase())
            .bind(team_term.seat_floor)
            .bind(team_term.seat_ceiling)
            .bind(team_term.seat_credit_monthly_amount)
            .bind(team_term.seat_credit_policy_version.as_deref())
            .bind(team_term.pricing_source.trim())
            .bind(&command.requested_at)
            .execute(&mut **tx)
            .await
            .map_err(|error| {
                store_error("failed to insert immutable membership team term", error)
            })?;
        }
    }

    if team {
        // Audit metadata names the fulfillment mode: `unbound` seats have no
        // organization yet, and `bound` seats license the buying organization.
        let audit_metadata = if unbound {
            serde_json::json!({ "seats": seats, "mode": "unbound" })
        } else {
            serde_json::json!({ "seats": seats })
        };
        insert_seat_change_log(
            tx,
            &command.subject.tenant_id.to_string(),
            &subscription_organization_id,
            &binding.membership_uuid,
            &command.subject.user_id.to_string(),
            &command.subject.user_id.to_string(),
            "seat_purchase",
            "seat_purchase",
            audit_metadata,
            &command.requested_at,
        )
        .await?;
    }
    Ok(())
}

fn validate_team_term_capture(
    capture: &crate::team_term::MembershipTeamTermCapture,
) -> AppMembershipResult<()> {
    if capture.order_item_id.trim().is_empty()
        || capture.requested_at.trim().is_empty()
        || capture.pricing_source.trim().is_empty()
    {
        return Err(CommerceServiceError::validation(
            "team term capture is missing its order line, request time, or provenance",
        ));
    }
    let currency = capture.currency_code.trim();
    if currency.len() != 3 || !currency.bytes().all(|value| value.is_ascii_alphabetic()) {
        return Err(CommerceServiceError::validation(
            "team term capture currency must be an ISO 4217 code",
        ));
    }
    if capture.seat_unit_price_minor < 0
        || capture.seat_floor < 1
        || capture.seat_ceiling < capture.seat_floor
    {
        return Err(CommerceServiceError::validation(
            "team term capture has an invalid price or seat bound",
        ));
    }
    if capture
        .seat_credit_monthly_amount
        .map(|amount| amount < 0)
        .unwrap_or(false)
        || capture.seat_credit_monthly_amount.is_some()
            != capture.seat_credit_policy_version.is_some()
    {
        return Err(CommerceServiceError::validation(
            "team term capture has an invalid monthly credit policy",
        ));
    }
    if crate::team_term::parse_team_term_timestamp(&capture.requested_at).is_none() {
        return Err(CommerceServiceError::validation(
            "team term capture requested_at must be a valid timestamp",
        ));
    }
    Ok(())
}

async fn insert_entitlements(
    tx: &mut Transaction<'_, Postgres>,
    command: &SubmitMembershipPurchaseCommand,
    package: &ParsedMembershipPackage,
    plan: &StoredMembershipPlan,
    binding: &MembershipPurchaseBinding,
    expires_at: &str,
) -> AppMembershipResult<()> {
    // Team plans license `seats` pooled seats, so every granted entitlement
    // quantity (points) is multiplied by the purchased seat quantity.
    let team = plan.audience == "team";
    let seats = if team { command.seats.max(1) } else { 1 };
    // A configured monthly policy is issued as account Token Bank lots by the
    // separate obligation ledger. Keep the historical owner-user entitlement
    // grant only for plans with no monthly policy configured, otherwise both
    // ledgers would grant the same seat allowance.
    // The captured immutable term is the authority. A legacy pending order
    // without that snapshot must not suppress owner-user points merely because
    // an operator later configures the mutable catalog package.
    let team_monthly_policy_configured = team
        && command
            .team_term
            .as_ref()
            .and_then(|term| term.seat_credit_monthly_amount)
            .is_some();
    // `seat_points_amount` is the per-seat subscription points for this
    // package's own period (month / quarter / year / single month), so one
    // purchase grants exactly `seat_points_amount × seats` points for that
    // period — the same amount the catalog card displays.
    let team_seat_points = if team {
        package.item.seat_points_amount.max(0) * seats
    } else {
        0
    };
    let mut plan_grants_points = false;
    for (index, benefit) in plan.benefits.iter().enumerate() {
        let benefit_code = benefit
            .benefit_key
            .clone()
            .unwrap_or_else(|| format!("membership-benefit-{}", benefit.id));
        let mut benefit_id = membership_benefit_definition_id_for_code(&benefit_code);
        let is_points_benefit = benefit_code.eq_ignore_ascii_case(SUBSCRIPTION_POINTS_BENEFIT_CODE);
        if team_monthly_policy_configured && is_points_benefit {
            plan_grants_points = true;
            continue;
        }
        // Team subscription points always resolve to the seeded `daily_points`
        // definition, so a plan-declared benefit and the synthesized per-seat
        // grant land in the same account instead of two dangling identities.
        if team && is_points_benefit {
            benefit_id = SUBSCRIPTION_POINTS_BENEFIT_ID.to_owned();
        }
        plan_grants_points = plan_grants_points || is_points_benefit;
        // A team plan that already declares the `daily_points` benefit must not
        // receive a second, synthesized grant. Its stored quantity is replaced
        // by the package's per-seat amount so display and credit agree; the
        // plan benefit's own quantity remains authoritative only when the
        // catalog publishes no per-seat amount.
        let quantity = if team && is_points_benefit && team_seat_points > 0 {
            team_seat_points
        } else {
            benefit.usage_limit.unwrap_or(0).max(0) * seats
        };
        insert_entitlement_grant_record(
            tx,
            command,
            binding,
            &(index + 1).to_string(),
            &benefit_id,
            &quantity.to_string(),
            expires_at,
        )
        .await?;
    }
    // No team plan benefit carries subscription points today, so fulfill the
    // catalog's `seat_points_amount` as one points grant per purchase. The
    // `points` slot keeps the derived ids distinct from the plan-benefit slots.
    if team && !team_monthly_policy_configured && !plan_grants_points && team_seat_points > 0 {
        insert_entitlement_grant_record(
            tx,
            command,
            binding,
            "points",
            SUBSCRIPTION_POINTS_BENEFIT_ID,
            &team_seat_points.to_string(),
            expires_at,
        )
        .await?;
    }
    // Angel plans may include a gifted platform quota. The default is 0 (no
    // gift): buying the plan then only buys the investor qualification. When
    // an operator does configure a gift, it lands in the same `ai_quota`
    // account as any plan-declared quota benefit, through its own slot so the
    // two grants can never collide.
    if matches!(plan.audience.as_str(), "angel" | "board") && plan.gift_quota_points > 0 {
        insert_entitlement_grant_record(
            tx,
            command,
            binding,
            "gift_quota",
            &membership_benefit_definition_id_for_code("ai_quota"),
            &plan.gift_quota_points.to_string(),
            expires_at,
        )
        .await?;
    }
    // Qualifications are status/capability grants rather than consumable
    // balances. Personal and angel plans grant to the buyer user; team plans
    // grant to the licensed organization when the purchase is bound to a real
    // organization (an unbound team purchase grants nothing yet).
    let qualification_subject = if plan.audience == "team" {
        command
            .organization_subject_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty() && *value != "0")
            .map(str::to_owned)
            .or_else(|| {
                (command.subject.organization_id > 0)
                    .then(|| command.subject.organization_id.to_string())
            })
            .map(|subject_id| ("organization", subject_id))
    } else {
        Some(("user", command.subject.user_id.to_string()))
    };
    if let Some((subject_type, subject_id)) = qualification_subject {
        for (index, qualification) in plan.qualifications.iter().enumerate() {
            insert_qualification_grant_record(
                tx,
                command,
                binding,
                &(index + 1).to_string(),
                qualification,
                subject_type,
                &subject_id,
                expires_at,
            )
            .await?;
        }
    }
    Ok(())
}

/// Inserts one qualification grant for a subject.
///
/// The grant snapshots the qualification code and type at fulfillment time, so
/// later plan edits cannot rewrite what the member was granted. It starts
/// `pending` and is activated together with the subscription's entitlement
/// grants; the unique subject/source key keeps a replay idempotent.
#[allow(clippy::too_many_arguments)]
async fn insert_qualification_grant_record(
    tx: &mut Transaction<'_, Postgres>,
    command: &SubmitMembershipPurchaseCommand,
    binding: &MembershipPurchaseBinding,
    slot: &str,
    qualification: &AdminMembershipQualificationItem,
    subject_type: &str,
    subject_id: &str,
    expires_at: &str,
) -> AppMembershipResult<()> {
    let period_id = membership_period_id(&binding.membership_uuid, &command.order_no);
    let grant_id = format!("{period_id}-qualification-grant-{slot}");
    sqlx::query(
        r#"
        INSERT INTO membership_qualification_grant
            (id, uuid, tenant_id, organization_id, qualification_code,
             qualification_type, subject_type, subject_id, source_type, source_id,
             status, granted_at, expires_at, created_at, updated_at)
        VALUES
            ($1, $2, CAST($3 AS TEXT), CAST($4 AS TEXT), $5, $6, $7, CAST($8 AS TEXT),
             'membership_subscription', $9, 'pending', $10::timestamptz, $11::timestamptz,
             $12::timestamptz, $13::timestamptz)
        ON CONFLICT (tenant_id, subject_type, subject_id, qualification_code, source_id)
        DO NOTHING
        "#,
    )
    .bind(&grant_id)
    .bind(sdkwork_utils_rust::uuid())
    .bind(command.subject.tenant_id)
    .bind(command.subject.organization_id)
    .bind(&qualification.code)
    .bind(&qualification.qualification_type)
    .bind(subject_type)
    .bind(subject_id)
    .bind(&binding.membership_uuid)
    .bind(&command.requested_at)
    .bind(expires_at)
    .bind(&command.requested_at)
    .bind(&command.requested_at)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to insert membership qualification grant", error))?;
    Ok(())
}

/// Inserts one period-scoped entitlement grant, extends its benefit account,
/// and appends the credit ledger entry.
///
/// `slot` participates in every derived id. Plan-benefit slots stay the 1-based
/// benefit index (the historical ids), while the team points grant uses the
/// dedicated `points` slot so it can never collide with a plan benefit.
#[allow(clippy::too_many_arguments)]
async fn insert_entitlement_grant_record(
    tx: &mut Transaction<'_, Postgres>,
    command: &SubmitMembershipPurchaseCommand,
    binding: &MembershipPurchaseBinding,
    slot: &str,
    benefit_id: &str,
    quantity: &str,
    expires_at: &str,
) -> AppMembershipResult<()> {
    let period_id = membership_period_id(&binding.membership_uuid, &command.order_no);
    let account_id = format!(
        "{}-entitlement-account-{}",
        binding.membership_uuid, benefit_id
    );
    let grant_id = format!("{period_id}-entitlement-grant-{slot}");
    let ledger_id = format!("{period_id}-entitlement-ledger-{slot}");
    sqlx::query(
        r#"
        INSERT INTO membership_entitlement_grant
            (id, tenant_id, organization_id, grant_no, benefit_id, subject_type, subject_id,
             source_type, source_id, period_id, grant_policy, granted_quantity, status, starts_at,
             expires_at, request_no, idempotency_key, created_at, updated_at)
        VALUES
            ($1, CAST($2 AS TEXT), CAST($3 AS TEXT), $4, $5, 'user', CAST($6 AS TEXT),
             'membership_subscription', $7, $15, 'membership_plan', $8, 'pending', $9::timestamptz, $10::timestamptz,
             $11, $12, $13::timestamptz, $14::timestamptz)
        "#,
    )
    .bind(&grant_id)
    .bind(command.subject.tenant_id)
    .bind(command.subject.organization_id)
    .bind(&grant_id)
    .bind(benefit_id)
    .bind(command.subject.user_id)
    .bind(&binding.membership_uuid)
    .bind(quantity)
    .bind(&command.requested_at)
    .bind(expires_at)
    .bind(format!("{}-grant-{}", command.order_no, slot))
    .bind(format!("{}-grant-{}", command.idempotency_key, slot))
    .bind(&command.requested_at)
    .bind(&command.requested_at)
    .bind(&period_id)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to insert entitlement grant", error))?;

    let account = upsert_membership_entitlement_account(
        tx,
        command,
        &account_id,
        benefit_id,
        quantity,
        expires_at,
    )
    .await?;

    sqlx::query(
        r#"
        INSERT INTO membership_entitlement_ledger_entry
            (id, tenant_id, organization_id, ledger_no, account_id, grant_id, benefit_id,
             subject_type, subject_id, direction, amount, balance_after, business_type,
             source_type, source_id, request_no, idempotency_key, occurred_at, created_at)
        VALUES
            ($1, CAST($2 AS TEXT), CAST($3 AS TEXT), $4, $5, $6, $7,
             'user', CAST($8 AS TEXT), 'credit', $9, $10, 'membership_grant',
             'membership_subscription', $11, $12, $13, $14::timestamptz, $15::timestamptz)
        "#,
    )
    .bind(&ledger_id)
    .bind(command.subject.tenant_id)
    .bind(command.subject.organization_id)
    .bind(&ledger_id)
    .bind(&account.account_id)
    .bind(&grant_id)
    .bind(benefit_id)
    .bind(command.subject.user_id)
    .bind(quantity)
    .bind(&account.balance_after)
    .bind(&binding.membership_uuid)
    .bind(format!("{}-ledger-{}", command.order_no, slot))
    .bind(format!("{}-ledger-{}", command.idempotency_key, slot))
    .bind(&command.requested_at)
    .bind(&command.requested_at)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to insert entitlement ledger", error))?;
    Ok(())
}

#[derive(Debug, Clone)]
struct EntitlementAccountBalance {
    account_id: String,
    balance_after: String,
}

async fn upsert_membership_entitlement_account(
    tx: &mut Transaction<'_, Postgres>,
    command: &SubmitMembershipPurchaseCommand,
    account_id: &str,
    benefit_id: &str,
    quantity: &str,
    expires_at: &str,
) -> AppMembershipResult<EntitlementAccountBalance> {
    sqlx::query(
        r#"
        INSERT INTO membership_entitlement_account
            (id, tenant_id, organization_id, account_no, benefit_id, subject_type,
             subject_id, total_granted, total_used, balance, status, expires_at,
             version, created_at, updated_at)
        VALUES
            ($1, CAST($2 AS TEXT), CAST($3 AS TEXT), $4, $5, 'user',
             CAST($6 AS TEXT), $7, '0', $8, 'pending', $9::timestamptz, 0, $10::timestamptz, $11::timestamptz)
        ON CONFLICT(tenant_id, subject_type, subject_id, benefit_id) DO UPDATE SET
            total_granted = CAST((CAST(membership_entitlement_account.total_granted AS INTEGER) + CAST(excluded.total_granted AS INTEGER)) AS TEXT),
            balance = CAST((CAST(membership_entitlement_account.balance AS INTEGER) + CAST(excluded.balance AS INTEGER)) AS TEXT),
            status = CASE
                WHEN membership_entitlement_account.status = 'active' THEN 'active'
                ELSE 'pending'
            END,
            expires_at = CASE
                WHEN membership_entitlement_account.expires_at IS NULL OR excluded.expires_at > membership_entitlement_account.expires_at THEN excluded.expires_at
                ELSE membership_entitlement_account.expires_at
            END,
            version = membership_entitlement_account.version + 1,
            updated_at = excluded.updated_at
        "#,
    )
    .bind(account_id)
    .bind(command.subject.tenant_id)
    .bind(command.subject.organization_id)
    .bind(account_id)
    .bind(benefit_id)
    .bind(command.subject.user_id)
    .bind(quantity)
    .bind(quantity)
    .bind(expires_at)
    .bind(&command.requested_at)
    .bind(&command.requested_at)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to insert entitlement account", error))?;

    let row = sqlx::query(
        r#"
        SELECT id, balance
        FROM membership_entitlement_account
        WHERE tenant_id = CAST($1 AS TEXT)
          AND subject_type = 'user'
          AND subject_id = CAST($2 AS TEXT)
          AND benefit_id = $3
        "#,
    )
    .bind(command.subject.tenant_id)
    .bind(command.subject.user_id)
    .bind(benefit_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| store_error("failed to load entitlement account", error))?;

    Ok(EntitlementAccountBalance {
        account_id: string_cell(&row, "id"),
        balance_after: string_cell(&row, "balance"),
    })
}

/// advisory lock 键：会员订阅生命周期扫描（防多实例并发）。
const MEMBERSHIP_LIFECYCLE_SWEEP_LOCK_KEY: i64 = 71_091_238_411;

/// 会员订阅生命周期扫描（advisory lock 保护，防多实例并发）：
/// 到期订阅/周期/权益发放/权益账户 → expired，并写会员变更日志。
pub async fn expire_due_memberships(
    pool: &PgPool,
) -> AppMembershipResult<MembershipLifecycleSweepOutcome> {
    let mut conn = pool.acquire().await.map_err(|error| {
        store_error(
            "failed to acquire connection for membership lifecycle sweep",
            error,
        )
    })?;
    let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(MEMBERSHIP_LIFECYCLE_SWEEP_LOCK_KEY)
        .fetch_one(&mut *conn)
        .await
        .map_err(|error| store_error("failed to acquire membership lifecycle sweep lock", error))?;
    if !locked {
        // 另一实例正在执行本轮扫描
        return Ok(MembershipLifecycleSweepOutcome {
            skipped: true,
            ..MembershipLifecycleSweepOutcome::default()
        });
    }
    let result = expire_due_memberships_in_tx(pool).await;
    let _ = sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(MEMBERSHIP_LIFECYCLE_SWEEP_LOCK_KEY)
        .execute(&mut *conn)
        .await;
    result
}

async fn expire_due_memberships_in_tx(
    pool: &PgPool,
) -> AppMembershipResult<MembershipLifecycleSweepOutcome> {
    let mut tx = pool.begin().await.map_err(|error| {
        store_error(
            "failed to begin membership lifecycle sweep transaction",
            error,
        )
    })?;
    let now = current_timestamp_string();
    // Renewals purchase the next period while the current one is still
    // running. Promote the subscription pointer only when that next period
    // actually starts, so current-term readers (expansion, shrink, credits)
    // never observe a future period as the active licensed term.
    sqlx::query(
        r#"
        WITH promotable AS (
            SELECT ms.id, ms.tenant_id, ms.version, p.id AS next_period_id
            FROM membership_subscription ms
            JOIN membership_period p
              ON p.tenant_id = ms.tenant_id
             AND p.subscription_id = ms.id
             AND p.status = 'active'
             AND p.starts_at <= CAST($1 AS TIMESTAMPTZ)
             AND p.ends_at > CAST($1 AS TIMESTAMPTZ)
            WHERE ms.status = 'active'
              AND p.id IS DISTINCT FROM ms.current_period_id
        )
        UPDATE membership_subscription ms
        SET current_period_id = promotable.next_period_id,
            version = ms.version + 1,
            updated_at = CAST($1 AS TIMESTAMPTZ)
        FROM promotable
        WHERE ms.id = promotable.id
          AND ms.tenant_id = promotable.tenant_id
          AND ms.version = promotable.version
        "#,
    )
    .bind(&now)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to promote due membership period", error))?;
    // Once the next period is current, the superseded active period has
    // ended; close it so period reads reflect the single licensed term.
    sqlx::query(
        r#"
        UPDATE membership_period p
        SET status = 'expired', updated_at = CAST($1 AS TIMESTAMPTZ)
        WHERE p.status = 'active'
          AND p.ends_at <= CAST($1 AS TIMESTAMPTZ)
          AND EXISTS (
              SELECT 1
              FROM membership_subscription ms
              JOIN membership_period current_period
                ON current_period.tenant_id = ms.tenant_id
               AND current_period.id = ms.current_period_id
              WHERE ms.tenant_id = p.tenant_id
                AND ms.id = p.subscription_id
                AND ms.status = 'active'
                AND current_period.id <> p.id
                AND current_period.status = 'active'
                AND current_period.starts_at <= CAST($1 AS TIMESTAMPTZ)
                AND current_period.ends_at > CAST($1 AS TIMESTAMPTZ)
          )
        "#,
    )
    .bind(&now)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to expire superseded membership period", error))?;
    let due_rows = sqlx::query(
        r#"
        SELECT m.id, m.tenant_id, m.organization_id, m.owner_user_id, m.plan_id,
               m.status, m.source_order_id, CAST(m.expires_at AS TEXT) AS expires_at,
               CAST(COALESCE(m.grace_until, m.expires_at + INTERVAL '7 days') AS TEXT) AS grace_until,
               (COALESCE(m.grace_until, m.expires_at + INTERVAL '7 days') > CAST($1 AS TIMESTAMPTZ)) AS within_grace
        FROM membership_subscription m
        WHERE m.status IN ('active', 'grace_period')
          AND m.expires_at < CAST($1 AS TIMESTAMPTZ)
        ORDER BY m.expires_at ASC
        FOR UPDATE
        "#,
    )
    .bind(&now)
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| store_error("failed to load due membership subscriptions", error))?;

    let mut expired_subscriptions = 0i64;
    let mut due_ids: Vec<String> = Vec::new();
    for row in &due_rows {
        let subscription_id = string_cell(row, "id");
        let from_status = string_cell(row, "status");
        if !matches!(from_status.as_str(), "active" | "grace_period") {
            continue;
        }
        // Seven-day grace: an active subscription enters `grace_period`
        // at expiry (seats stay licensed, renewal stays possible) and only
        // expires once the grace deadline passes.
        let grace_until = string_cell(row, "grace_until");
        let within_grace = row.try_get::<bool, _>("within_grace").unwrap_or(false);
        if from_status == "active" && within_grace {
            let updated = sqlx::query(
                r#"
                UPDATE membership_subscription
                SET status = 'grace_period', grace_until = CAST($4 AS TIMESTAMPTZ),
                    version = version + 1, updated_at = CAST($1 AS TIMESTAMPTZ)
                WHERE id = $2 AND status = $3
                "#,
            )
            .bind(&now)
            .bind(&subscription_id)
            .bind(&from_status)
            .bind(&grace_until)
            .execute(&mut *tx)
            .await
            .map_err(|error| {
                store_error(
                    "failed to move membership subscription to grace period",
                    error,
                )
            })?
            .rows_affected();
            if updated == 0 {
                continue;
            }
            insert_membership_change_log(
                &mut tx,
                &now,
                row,
                "grace",
                Some(&from_status),
                "grace_period",
                "subscription_grace_started",
            )
            .await?;
            continue;
        }
        if from_status == "grace_period" && within_grace {
            continue;
        }
        let updated = sqlx::query(
            r#"
            UPDATE membership_subscription
            SET status = 'expired', version = version + 1,
                updated_at = CAST($1 AS TIMESTAMPTZ)
            WHERE id = $2
              AND status = $3
            "#,
        )
        .bind(&now)
        .bind(&subscription_id)
        .bind(&from_status)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to expire membership subscription", error))?
        .rows_affected();
        if updated == 0 {
            continue;
        }
        expired_subscriptions += 1;
        due_ids.push(subscription_id.clone());
        insert_membership_change_log(
            &mut tx,
            &now,
            row,
            "expire",
            Some(&from_status),
            "expired",
            "subscription_expired",
        )
        .await?;
    }

    // The grace deadline has passed: every commercial seat still `active` on a
    // subscription that is finally expiring becomes a retained `suspended`
    // placeholder. Records, seat numbers and history stay; `seats_used` is
    // deliberately not decremented because a suspended row still occupies its
    // licensed seat until renewal revalidates it or an operator releases it.
    // A subscription that merely entered grace was handled above and keeps its
    // active assignments.
    suspend_active_team_seats(&mut tx, &due_ids, &now).await?;

    // 到期订阅对应的周期、权益发放与独立到期的权益发放一并作废
    let expired_periods = sqlx::query(
        r#"
        UPDATE membership_period
        SET status = 'expired', updated_at = CAST($1 AS TIMESTAMPTZ)
        WHERE subscription_id = ANY($2)
          AND status = 'active'
        "#,
    )
    .bind(&now)
    .bind(&due_ids)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to expire membership periods", error))?
    .rows_affected() as i64;

    let expired_grants = sqlx::query(
        r#"
        UPDATE membership_entitlement_grant
        SET status = 'expired', updated_at = CAST($1 AS TIMESTAMPTZ)
        WHERE status = 'active'
          AND (source_type = 'membership_subscription' AND source_id = ANY($2)
               OR expires_at IS NOT NULL AND expires_at < CAST($1 AS TIMESTAMPTZ))
        "#,
    )
    .bind(&now)
    .bind(&due_ids)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to expire membership entitlement grants", error))?
    .rows_affected() as i64;

    sqlx::query(
        r#"
        UPDATE membership_qualification_grant
        SET status = 'expired', updated_at = CAST($1 AS TIMESTAMPTZ)
        WHERE status = 'active'
          AND (source_type = 'membership_subscription' AND source_id = ANY($2)
               OR expires_at IS NOT NULL AND expires_at < CAST($1 AS TIMESTAMPTZ))
        "#,
    )
    .bind(&now)
    .bind(&due_ids)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to expire membership qualification grants", error))?;

    let expired_accounts = sqlx::query(
        r#"
        UPDATE membership_entitlement_account
        SET status = 'expired', updated_at = CAST($1 AS TIMESTAMPTZ)
        WHERE status = 'active'
          AND expires_at IS NOT NULL
          AND expires_at < CAST($1 AS TIMESTAMPTZ)
        "#,
    )
    .bind(&now)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to expire membership entitlement accounts", error))?
    .rows_affected() as i64;

    tx.commit().await.map_err(|error| {
        store_error(
            "failed to commit membership lifecycle sweep transaction",
            error,
        )
    })?;
    Ok(MembershipLifecycleSweepOutcome {
        expired_subscriptions,
        expired_periods,
        expired_grants,
        expired_accounts,
        skipped: false,
    })
}

/// 写入会员变更日志（audit）：订阅状态流转事件。
#[allow(clippy::too_many_arguments)]
async fn insert_membership_change_log(
    tx: &mut Transaction<'_, Postgres>,
    now: &str,
    row: &sqlx::postgres::PgRow,
    action: &str,
    from_status: Option<&str>,
    to_status: &str,
    reason: &str,
) -> AppMembershipResult<()> {
    let metadata = serde_json::json!({
        "sourceOrderId": string_cell(row, "source_order_id"),
        "expiresAt": string_cell(row, "expires_at"),
    });
    sqlx::query(
        r#"
        INSERT INTO membership_change_log
            (id, uuid, tenant_id, organization_id, subscription_id, user_id, action,
             from_status, to_status, from_plan_id, reason, metadata, created_at)
        VALUES
            ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12::JSONB,
             CAST($13 AS TIMESTAMPTZ))
        ON CONFLICT (id) DO NOTHING
        "#,
    )
    .bind(crate::entity_id::next_snowflake_i64())
    .bind(sdkwork_utils_rust::uuid())
    .bind(string_cell(row, "tenant_id"))
    .bind(string_cell(row, "organization_id"))
    .bind(string_cell(row, "id"))
    .bind(string_cell(row, "owner_user_id"))
    .bind(action)
    .bind(from_status)
    .bind(to_status)
    .bind(string_cell(row, "plan_id"))
    .bind(reason)
    .bind(metadata.to_string())
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to insert membership change log", error))?;
    Ok(())
}

// ── Organization (team) seat licensing ─────────────────────────────────────
//
// IAM is the owner of the organization directory: organizations, organization
// memberships, and users. Membership never reads or writes those tables.
//
// Every organization/member read goes through the IAM-owned in-process port
// `sdkwork_iam_directory_repository_sqlx::IamOrganizationDirectory`, which is
// injected into this store and shares the same `PgPool` (`MODULE_SPEC.md`
// §4.2.1 in-process first; `DOMAIN_SPEC.md` §5 no cross-module table ownership
// leakage).
//
// The only SQL left in this section is membership-owned
// (`membership_subscription`, `membership_seat_assignment`,
// `membership_change_log`). IAM table names do not appear in this module.
//
// Seat authorization is an IAM decision as well. Assign, revoke, and seat-policy
// update ask the port `authorize_organization_action` for the IAM capability
// `organization_capability::TEAM_SEAT_MANAGE`. Membership carries no role
// vocabulary and never re-derives which organization role may manage seats: a
// denial is IAM's `false`, surfaced as `seat_management_forbidden`.

/// Map an IAM directory failure onto the membership storage error kind.
///
/// The port is in-process, so a failure is a storage failure; the message keeps
/// the operation context and the underlying database cause for the log.
pub(crate) fn directory_error(context: &str, error: IamDirectoryError) -> CommerceServiceError {
    eprintln!("membership IAM directory error ({context}): {error}");
    CommerceServiceError::storage(format!("{context}: {error}"))
}

const LOAD_TEAM_SUBSCRIPTION_ROW: &str = r#"
SELECT
    ms.id AS subscription_id,
    ms.plan_id AS plan_storage_id,
    ms.owner_user_id,
    ms.organization_id AS organization_scope,
    ms.organization_binding_status,
    ms.status,
    CAST(ms.starts_at AS TEXT) AS starts_at,
    CAST(ms.expires_at AS TEXT) AS expires_at,
    CAST(ms.updated_at AS TEXT) AS updated_at,
    CAST(ms.version AS BIGINT) AS subscription_version,
    CAST(COALESCE(ms.seats_purchased, 0) AS INTEGER) AS seats_purchased,
    CAST(COALESCE(ms.seats_used, 0) AS INTEGER) AS seats_used,
    ms.seat_policy,
    CAST(COALESCE(ms.auto_assign_seat, 1) AS INTEGER) AS auto_assign_seat,
    l.name AS plan_name,
    CAST(COALESCE(l.rank, 0) AS INTEGER) AS plan_rank
FROM membership_subscription ms
LEFT JOIN membership_plan l ON l.id = ms.plan_id
WHERE ms.tenant_id = CAST($1 AS TEXT)
  AND ms.subject_type = 'organization'
  AND ms.subject_id = CAST($2 AS TEXT)
  AND ms.organization_binding_status = 'bound'
  AND ms.status IN ('pending_activation', 'active', 'grace_period')
  AND (ms.expires_at IS NULL OR ms.expires_at > NOW()
       OR (ms.grace_until IS NOT NULL AND ms.grace_until > NOW()))
ORDER BY ms.expires_at DESC, ms.created_at DESC, ms.id DESC
LIMIT 1
"#;

/// The buyer's newest team subscription that has not been bound to an
/// organization yet.
///
/// An unbound team subscription is created by a paid team order that carried no
/// organization (`organization_subject_id` absent, empty, or `0`). It keeps
/// `subject_type = 'organization'` with an **empty** `subject_id`, so it never
/// matches an organization-scoped seat read, and it is resolved by
/// `owner_user_id` instead.
const LOAD_UNBOUND_TEAM_SUBSCRIPTION_ROW: &str = r#"
SELECT
    ms.id AS subscription_id,
    ms.plan_id AS plan_storage_id,
    ms.owner_user_id,
    ms.organization_id AS organization_scope,
    ms.organization_binding_status,
    ms.status,
    CAST(ms.starts_at AS TEXT) AS starts_at,
    CAST(ms.expires_at AS TEXT) AS expires_at,
    CAST(ms.updated_at AS TEXT) AS updated_at,
    CAST(ms.version AS BIGINT) AS subscription_version,
    CAST(COALESCE(ms.seats_purchased, 0) AS INTEGER) AS seats_purchased,
    CAST(COALESCE(ms.seats_used, 0) AS INTEGER) AS seats_used,
    ms.seat_policy,
    CAST(COALESCE(ms.auto_assign_seat, 1) AS INTEGER) AS auto_assign_seat,
    l.name AS plan_name,
    CAST(COALESCE(l.rank, 0) AS INTEGER) AS plan_rank
FROM membership_subscription ms
LEFT JOIN membership_plan l ON l.id = ms.plan_id
WHERE ms.tenant_id = CAST($1 AS TEXT)
  AND ms.owner_user_id = CAST($2 AS TEXT)
  AND ms.subject_type = 'organization'
  AND ms.organization_binding_status = 'unbound'
  AND ms.status IN ('pending_activation', 'active', 'grace_period')
-- Same current-subscription resolution as the bound readers: latest
-- expiry wins, then latest creation.
ORDER BY ms.expires_at DESC, ms.created_at DESC, ms.id DESC
LIMIT 1
"#;

/// Same projection as [`LOAD_TEAM_SUBSCRIPTION_ROW`] without the active-term
/// filter. Used only by the read surfaces (overview / seat list) and by the
/// manual release path so an expired subscription can still report its
/// suspended seats with the expiry reason instead of hiding them as if the
/// licensed capacity had been freed.
const LOAD_TEAM_SUBSCRIPTION_ROW_ANY_STATUS: &str = r#"
SELECT
    ms.id AS subscription_id,
    ms.plan_id AS plan_storage_id,
    ms.owner_user_id,
    ms.organization_id AS organization_scope,
    ms.organization_binding_status,
    ms.status,
    CAST(ms.starts_at AS TEXT) AS starts_at,
    CAST(ms.expires_at AS TEXT) AS expires_at,
    CAST(ms.updated_at AS TEXT) AS updated_at,
    CAST(ms.version AS BIGINT) AS subscription_version,
    CAST(COALESCE(ms.seats_purchased, 0) AS INTEGER) AS seats_purchased,
    CAST(COALESCE(ms.seats_used, 0) AS INTEGER) AS seats_used,
    ms.seat_policy,
    CAST(COALESCE(ms.auto_assign_seat, 1) AS INTEGER) AS auto_assign_seat,
    l.name AS plan_name,
    CAST(COALESCE(l.rank, 0) AS INTEGER) AS plan_rank
FROM membership_subscription ms
LEFT JOIN membership_plan l ON l.id = ms.plan_id
WHERE ms.tenant_id = CAST($1 AS TEXT)
  AND ms.subject_type = 'organization'
  AND ms.subject_id = CAST($2 AS TEXT)
  AND ms.organization_binding_status = 'bound'
ORDER BY ms.expires_at DESC, ms.created_at DESC, ms.id DESC
LIMIT 1
"#;

/// Same projection as [`LOAD_UNBOUND_TEAM_SUBSCRIPTION_ROW`] without the
/// active-term filter, for the buyer-facing overview read only.
const LOAD_UNBOUND_TEAM_SUBSCRIPTION_ROW_ANY_STATUS: &str = r#"
SELECT
    ms.id AS subscription_id,
    ms.plan_id AS plan_storage_id,
    ms.owner_user_id,
    ms.organization_id AS organization_scope,
    ms.organization_binding_status,
    ms.status,
    CAST(ms.starts_at AS TEXT) AS starts_at,
    CAST(ms.expires_at AS TEXT) AS expires_at,
    CAST(ms.updated_at AS TEXT) AS updated_at,
    CAST(ms.version AS BIGINT) AS subscription_version,
    CAST(COALESCE(ms.seats_purchased, 0) AS INTEGER) AS seats_purchased,
    CAST(COALESCE(ms.seats_used, 0) AS INTEGER) AS seats_used,
    ms.seat_policy,
    CAST(COALESCE(ms.auto_assign_seat, 1) AS INTEGER) AS auto_assign_seat,
    l.name AS plan_name,
    CAST(COALESCE(l.rank, 0) AS INTEGER) AS plan_rank
FROM membership_subscription ms
LEFT JOIN membership_plan l ON l.id = ms.plan_id
WHERE ms.tenant_id = CAST($1 AS TEXT)
  AND ms.owner_user_id = CAST($2 AS TEXT)
  AND ms.subject_type = 'organization'
  AND ms.organization_binding_status = 'unbound'
ORDER BY ms.expires_at DESC, ms.created_at DESC, ms.id DESC
LIMIT 1
"#;

#[derive(Debug, Clone)]
struct TeamSubscriptionRow {
    subscription_id: String,
    plan_storage_id: String,
    owner_user_id: String,
    /// `bound` | `unbound` organization binding lifecycle.
    organization_binding_status: String,
    status: String,
    starts_at: Option<String>,
    expires_at: Option<String>,
    updated_at: Option<String>,
    /// Optimistic-lock version of `membership_subscription`.
    subscription_version: i64,
    seats_purchased: i64,
    seats_used: i64,
    seat_policy: String,
    auto_assign_seat: bool,
    plan_name: Option<String>,
    plan_rank: i64,
}

impl TeamSubscriptionRow {
    fn from_row(row: &sqlx::postgres::PgRow) -> Self {
        Self {
            subscription_id: string_cell(row, "subscription_id"),
            plan_storage_id: string_cell(row, "plan_storage_id"),
            owner_user_id: string_cell(row, "owner_user_id"),
            organization_binding_status: match string_cell(row, "organization_binding_status")
                .as_str()
            {
                "unbound" => "unbound".to_owned(),
                _ => "bound".to_owned(),
            },
            status: string_cell(row, "status"),
            starts_at: optional_string_cell(row, "starts_at"),
            expires_at: optional_string_cell(row, "expires_at"),
            updated_at: optional_string_cell(row, "updated_at"),
            subscription_version: integer_cell(row, "subscription_version").max(0),
            seats_purchased: integer_cell(row, "seats_purchased").max(0),
            seats_used: integer_cell(row, "seats_used").max(0),
            seat_policy: match string_cell(row, "seat_policy").as_str() {
                "flex_overflow" => "flex_overflow".to_owned(),
                _ => "strict".to_owned(),
            },
            auto_assign_seat: integer_cell(row, "auto_assign_seat") != 0,
            plan_name: optional_string_cell(row, "plan_name"),
            plan_rank: integer_cell(row, "plan_rank"),
        }
    }
}

/// True when the scope names a real IAM team organization.
///
/// The platform organization (`0`) and the empty string are not a team scope:
/// a session in either resolves the caller's unbound subscription instead.
fn is_team_organization_scope(organization_id: &str) -> bool {
    let organization_id = organization_id.trim();
    !organization_id.is_empty() && organization_id != "0"
}

/// Ask IAM whether the caller may manage this organization's team seats.
///
/// The authorization policy is IAM-owned: membership names the IAM capability
/// (`organization_capability::TEAM_SEAT_MANAGE`) and never inspects the caller's
/// IAM organization role (`DOMAIN_SPEC.md` §5, `MODULE_SPEC.md` §4.2.1). IAM
/// applies its own role matrix and reports the decision as a bool; a non-member
/// or a plain member is a denial, not a port error.
pub(crate) async fn require_team_seat_scope(
    organization_directory: &dyn IamOrganizationDirectory,
    scope: &AppMembershipTeamScope,
    capability: &str,
) -> AppMembershipResult<ManagementScope> {
    let decision = organization_directory
        .resolve_organization_management_scope(
            &scope.tenant_id,
            &scope.organization_id,
            &scope.user_id,
            capability,
        )
        .await
        .map_err(|error| {
            directory_error(
                "failed to resolve organization team seat management scope",
                error,
            )
        })?;
    match decision {
        ManagementScopeDecision::Allowed(ManagementScope::SelfOnly) => {
            Err(CommerceServiceError::unauthorized(
                "seat_management_forbidden: self-only scope cannot manage the team seat roster",
            ))
        }
        ManagementScopeDecision::Allowed(scope) => Ok(scope),
        ManagementScopeDecision::Denied => Err(CommerceServiceError::unauthorized(
            "seat_management_forbidden: IAM denied the team seat capability or organization scope to the caller",
        )),
    }
}

pub(crate) async fn authorize_team_seat_management(
    organization_directory: &dyn IamOrganizationDirectory,
    scope: &AppMembershipTeamScope,
) -> AppMembershipResult<ManagementScope> {
    require_team_seat_scope(
        organization_directory,
        scope,
        organization_capability::TEAM_SEAT_MANAGE,
    )
    .await
}

pub(crate) async fn require_full_organization_team_seat_scope(
    organization_directory: &dyn IamOrganizationDirectory,
    scope: &AppMembershipTeamScope,
    capability: &str,
) -> AppMembershipResult<()> {
    let resolved = require_team_seat_scope(organization_directory, scope, capability).await?;
    if !matches!(resolved, ManagementScope::AllOrganization) {
        return Err(CommerceServiceError::unauthorized(
            "seat_management_forbidden: this team seat operation requires full-organization scope",
        ));
    }
    Ok(())
}

pub(crate) async fn team_seat_target_in_scope(
    organization_directory: &dyn IamOrganizationDirectory,
    scope: &AppMembershipTeamScope,
    resolved: &ManagementScope,
    target_user_id: &str,
) -> AppMembershipResult<bool> {
    let candidates = vec![target_user_id.to_owned()];
    let visible = organization_directory
        .filter_organization_member_ids_in_management_scope(
            &scope.tenant_id,
            &scope.organization_id,
            resolved,
            &candidates,
        )
        .await
        .map_err(|error| {
            directory_error(
                "failed to resolve the team seat target inside management scope",
                error,
            )
        })?;
    Ok(visible.iter().any(|user_id| user_id == target_user_id))
}

async fn load_team_subscription_row<'e, E>(
    executor: E,
    tenant_id: &str,
    organization_id: &str,
) -> AppMembershipResult<Option<TeamSubscriptionRow>>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let row = sqlx::query(LOAD_TEAM_SUBSCRIPTION_ROW)
        .bind(tenant_id)
        .bind(organization_id)
        .fetch_optional(executor)
        .await
        .map_err(|error| store_error("failed to load team membership subscription", error))?;
    Ok(row.as_ref().map(TeamSubscriptionRow::from_row))
}

async fn load_unbound_team_subscription_row<'e, E>(
    executor: E,
    tenant_id: &str,
    owner_user_id: &str,
) -> AppMembershipResult<Option<TeamSubscriptionRow>>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let row = sqlx::query(LOAD_UNBOUND_TEAM_SUBSCRIPTION_ROW)
        .bind(tenant_id)
        .bind(owner_user_id)
        .fetch_optional(executor)
        .await
        .map_err(|error| store_error("failed to load unbound team subscription", error))?;
    Ok(row.as_ref().map(TeamSubscriptionRow::from_row))
}

/// Latest bound team subscription regardless of lifecycle status.
///
/// This is the read/release view: an expired subscription keeps its suspended
/// seats visible (and releasable) with `status = 'expired'` instead of
/// disappearing and making the retained capacity look free.
async fn load_team_subscription_row_any_status<'e, E>(
    executor: E,
    tenant_id: &str,
    organization_id: &str,
) -> AppMembershipResult<Option<TeamSubscriptionRow>>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let row = sqlx::query(LOAD_TEAM_SUBSCRIPTION_ROW_ANY_STATUS)
        .bind(tenant_id)
        .bind(organization_id)
        .fetch_optional(executor)
        .await
        .map_err(|error| store_error("failed to load team membership subscription", error))?;
    Ok(row.as_ref().map(TeamSubscriptionRow::from_row))
}

async fn load_unbound_team_subscription_row_any_status<'e, E>(
    executor: E,
    tenant_id: &str,
    owner_user_id: &str,
) -> AppMembershipResult<Option<TeamSubscriptionRow>>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let row = sqlx::query(LOAD_UNBOUND_TEAM_SUBSCRIPTION_ROW_ANY_STATUS)
        .bind(tenant_id)
        .bind(owner_user_id)
        .fetch_optional(executor)
        .await
        .map_err(|error| store_error("failed to load unbound team subscription", error))?;
    Ok(row.as_ref().map(TeamSubscriptionRow::from_row))
}

/// Compose the team subscription overview from membership-owned rows only.
///
/// Organization identity, the viewer's role, and member license counts are IAM
/// facts: they are never read or projected here. The caller composes them from
/// the IAM app SDK roster.
///
/// `organization_id` is the id the overview reports: the session's organization
/// for a bound subscription, and the empty string for an unbound one.
async fn compose_team_subscription_overview(
    organization_id: &str,
    subscription: Option<&TeamSubscriptionRow>,
    tenant_id: &str,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
) -> AppMembershipResult<TeamSubscriptionOverview> {
    let mut overview = TeamSubscriptionOverview {
        organization_id: organization_id.to_owned(),
        has_subscription: subscription.is_some(),
        seats_purchased: 0,
        seats_used: 0,
        seats_available: 0,
        seat_policy: "strict".to_owned(),
        auto_assign_seat: true,
        ..TeamSubscriptionOverview::default()
    };

    if let Some(subscription) = subscription {
        let has_plan_row = !subscription.plan_storage_id.trim().is_empty();
        overview.subscription_id = Some(subscription.subscription_id.clone());
        overview.plan_id = has_plan_row.then_some(subscription.plan_rank);
        overview.plan_name = subscription.plan_name.clone();
        overview.plan_rank = has_plan_row.then_some(subscription.plan_rank);
        overview.status = Some(subscription.status.clone());
        overview.starts_at = subscription.starts_at.clone();
        overview.expires_at = subscription.expires_at.clone();
        overview.subscription_status = overview.status.clone();
        overview.subscription_expires_at = overview.expires_at.clone();
        overview.seats_purchased = subscription.seats_purchased;
        overview.seats_used = subscription.seats_used;
        overview.seats_available = (subscription.seats_purchased - subscription.seats_used).max(0);
        overview.utilization = (subscription.seats_purchased > 0).then(|| {
            subscription.seats_used as f64 / subscription.seats_purchased as f64
        });
        overview.data_updated_at = subscription.updated_at.clone();
        overview.subscription_version = subscription.subscription_version;
        overview.allocation_blocked =
            subscription.seats_purchased <= 0 || subscription.seats_used > subscription.seats_purchased;
        overview.anomaly_code = if subscription.seats_purchased <= 0 {
            Some("seats_purchased_zero".to_owned())
        } else if subscription.seats_used > subscription.seats_purchased {
            Some("seats_over_capacity".to_owned())
        } else {
            None
        };
        overview.seat_policy = subscription.seat_policy.clone();
        overview.auto_assign_seat = subscription.auto_assign_seat;
        overview.organization_binding_status =
            Some(subscription.organization_binding_status.clone());
    }
    if subscription.is_some()
        && is_team_organization_scope(organization_id)
        && service_availability.is_some()
    {
        let decision = resolve_enterprise_service_availability(
            service_availability,
            tenant_id,
            organization_id,
        )
        .await;
        let (state, reason) = service_availability_state(&decision);
        overview.service_availability = Some(state.to_owned());
        overview.service_unavailable_reason = reason.map(str::to_owned);
    }
    Ok(overview)
}

/// Load the team subscription overview for the session's organization scope.
///
/// A real team organization resolves that organization's bound subscription. A
/// platform/personal session (empty or `0` organization) resolves the caller's
/// newest unbound subscription, so a team purchase made before any organization
/// existed is still visible to its buyer. Neither case is an error: an empty
/// overview is a normal answer.
async fn load_team_subscription(
    pool: &PgPool,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    query: TeamSubscriptionQuery,
) -> AppMembershipResult<TeamSubscriptionOverview> {
    let scope = &query.scope;
    if is_team_organization_scope(&scope.organization_id) {
        let organization_id = scope.organization_id.trim();
        let subscription =
            load_team_subscription_row_any_status(pool, &scope.tenant_id, organization_id).await?;
        return compose_team_subscription_overview(
            organization_id,
            subscription.as_ref(),
            &scope.tenant_id,
            service_availability,
        )
        .await;
    }
    let subscription =
        load_unbound_team_subscription_row_any_status(pool, &scope.tenant_id, &scope.user_id)
            .await?;
    // An unbound subscription has no organization yet, so the overview reports
    // an empty organizationId instead of the stored platform scope.
    compose_team_subscription_overview(
        "",
        subscription.as_ref(),
        &scope.tenant_id,
        service_availability,
    )
    .await
}

/// Load the scoped overview used by commercial team-seat administrators.
///
/// The response intentionally does not reuse the full subscription overview:
/// restricted callers must not receive organization-wide policy values or the
/// out-of-scope occupied count. Only the in-scope occupied count and the
/// organization-wide remaining capacity are returned.
async fn load_team_seat_overview(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    query: TeamSubscriptionQuery,
) -> AppMembershipResult<TeamSeatOverview> {
    let scope = &query.scope;
    if !is_team_organization_scope(&scope.organization_id) {
        return Err(CommerceServiceError::unauthorized(
            "organization_scope_required: team seat overview requires an organization-scoped session",
        ));
    }
    let resolved = require_team_seat_scope(
        organization_directory,
        scope,
        organization_capability::TEAM_SEAT_READ,
    )
    .await?;
    let all_organization = matches!(resolved, ManagementScope::AllOrganization);
    let management_scope = if all_organization {
        "all_organization"
    } else {
        "departments"
    };

    let mut overview = TeamSeatOverview {
        organization_id: scope.organization_id.clone(),
        management_scope: management_scope.to_owned(),
        ..TeamSeatOverview::default()
    };
    let Some(subscription) =
        load_team_subscription_row_any_status(pool, &scope.tenant_id, &scope.organization_id)
            .await?
    else {
        return Ok(overview);
    };
    overview.has_subscription = true;
    overview.seats_purchased = subscription.seats_purchased;
    overview.seats_used = subscription.seats_used;
    overview.subscription_version = subscription.subscription_version;
    overview.subscription_status = Some(subscription.status.clone());
    overview.subscription_expires_at = subscription.expires_at.clone();
    overview.utilization = (subscription.seats_purchased > 0)
        .then(|| subscription.seats_used as f64 / subscription.seats_purchased as f64);
    overview.data_updated_at = subscription.updated_at.clone();
    overview.allocation_blocked =
        subscription.seats_purchased <= 0 || subscription.seats_used > subscription.seats_purchased;
    overview.anomaly_code = if subscription.seats_purchased <= 0 {
        Some("seats_purchased_zero".to_owned())
    } else if subscription.seats_used > subscription.seats_purchased {
        Some("seats_over_capacity".to_owned())
    } else {
        None
    };
    overview.organization_seats_available =
        (subscription.seats_purchased - subscription.seats_used).max(0);
    if all_organization {
        overview.in_scope_seats_used = subscription.seats_used;
    } else {
        let (_, visible_users) = visible_team_seat_user_ids(
            pool,
            organization_directory,
            scope,
            &resolved,
            &subscription.subscription_id,
        )
        .await?;
        overview.in_scope_seats_used = sqlx::query_scalar(
            r#"
            SELECT COUNT(*)
            FROM membership_seat_assignment
            WHERE tenant_id = CAST($1 AS TEXT)
              AND organization_id = CAST($2 AS TEXT)
              AND subscription_id = $3
              AND state IN ('active', 'suspended')
              AND user_id = ANY(CAST($4 AS TEXT[]))
            "#,
        )
        .bind(&scope.tenant_id)
        .bind(&scope.organization_id)
        .bind(&subscription.subscription_id)
        .bind(visible_users)
        .fetch_one(pool)
        .await
        .map_err(|error| store_error("failed to count in-scope team seats", error))?;
    }
    let active_department_policy: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS (
            SELECT 1 FROM membership_seat_policy
            WHERE tenant_id = CAST($1 AS TEXT)
              AND organization_id = CAST($2 AS TEXT)
              AND subscription_id = $3
              AND state = 'active'
        )
        "#,
    )
    .bind(&scope.tenant_id)
    .bind(&scope.organization_id)
    .bind(&subscription.subscription_id)
    .fetch_one(pool)
    .await
    .map_err(|error| store_error("failed to inspect organization seat policy presence", error))?;
    overview.has_organization_policy = active_department_policy
        || subscription.auto_assign_seat
        || subscription.seat_policy != "strict";

    let manage_decision = organization_directory
        .resolve_organization_management_scope(
            &scope.tenant_id,
            &scope.organization_id,
            &scope.user_id,
            organization_capability::TEAM_SEAT_MANAGE,
        )
        .await
        .map_err(|error| {
            directory_error(
                "failed to resolve organization policy-management capability",
                error,
            )
        })?;
    overview.can_manage_policies = matches!(
        manage_decision,
        ManagementScopeDecision::Allowed(ManagementScope::AllOrganization)
    );
    let export_decision = organization_directory
        .resolve_organization_management_scope(
            &scope.tenant_id,
            &scope.organization_id,
            &scope.user_id,
            organization_capability::TEAM_SEAT_EXPORT,
        )
        .await
        .map_err(|error| directory_error("failed to resolve team seat export capability", error))?;
    overview.can_export = matches!(
        export_decision,
        ManagementScopeDecision::Allowed(ManagementScope::AllOrganization)
            | ManagementScopeDecision::Allowed(ManagementScope::Departments { .. })
    );
    if service_availability.is_some() {
        let decision = resolve_enterprise_service_availability(
            service_availability,
            &scope.tenant_id,
            &scope.organization_id,
        )
        .await;
        let (state, reason) = service_availability_state(&decision);
        overview.service_availability = Some(state.to_owned());
        overview.service_unavailable_reason = reason.map(str::to_owned);
    }
    Ok(overview)
}

/// Resolve the membership-owned candidate users through the IAM scope port.
///
/// A full-organization grant needs no candidate query; restricted grants resolve
/// every occupied member before count, pagination or search so the total stays
/// truthful and a page can never be filled with later-invisible rows.
async fn visible_team_seat_user_ids(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    scope: &AppMembershipTeamScope,
    resolved: &ManagementScope,
    subscription_id: &str,
) -> AppMembershipResult<(bool, Vec<String>)> {
    if matches!(resolved, ManagementScope::AllOrganization) {
        return Ok((true, Vec::new()));
    }
    let candidates: Vec<String> = sqlx::query_scalar(
        r#"
        SELECT DISTINCT user_id
        FROM membership_seat_assignment
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND subscription_id = $3
          AND state IN ('active', 'suspended')
        ORDER BY user_id
        "#,
    )
    .bind(&scope.tenant_id)
    .bind(&scope.organization_id)
    .bind(subscription_id)
    .fetch_all(pool)
    .await
    .map_err(|error| store_error("failed to list candidate team seat members", error))?;
    let visible = organization_directory
        .filter_organization_member_ids_in_management_scope(
            &scope.tenant_id,
            &scope.organization_id,
            resolved,
            &candidates,
        )
        .await
        .map_err(|error| {
            directory_error(
                "failed to apply management scope to team seat members",
                error,
            )
        })?;
    Ok((false, visible))
}

/// Reject organization-scoped seat management from a session without one.
///
/// Two distinct answers, because the surface renders them differently:
///
/// - the caller owns an unbound team subscription → `team_subscription_unbound`:
///   the purchase exists, but seats cannot be licensed until it is bound;
/// - the caller owns no team subscription at all → `organization_scope_required`,
///   today's answer for a platform-scoped session.
///
/// A real team organization always passes.
pub(crate) async fn ensure_bound_team_scope(
    pool: &PgPool,
    scope: &AppMembershipTeamScope,
) -> AppMembershipResult<()> {
    if is_team_organization_scope(&scope.organization_id) {
        return Ok(());
    }
    if load_unbound_team_subscription_row(pool, &scope.tenant_id, &scope.user_id)
        .await?
        .is_some()
    {
        return Err(CommerceServiceError::conflict(
            "team_subscription_unbound: bind an organization to the team subscription before managing seats",
        ));
    }
    Err(CommerceServiceError::unauthorized(
        "organization_scope_required: team seat operations require an organization-scoped session",
    ))
}

/// Bind the caller's unbound team subscription to an IAM organization.
///
/// Authorization is IAM-owned: the caller must hold
/// `organization_capability::TEAM_SEAT_MANAGE` in the target organization, which
/// implies an active membership there. Membership never reads IAM roles.
///
/// The bind is transactional and idempotent for the same organization: a second
/// call with the same target returns the same bound overview without writing a
/// second audit row. An organization that already licenses another team
/// subscription is a `409 team_organization_already_subscribed`; the one-unbound
/// -per-owner rule is enforced at purchase time, so binding consumes exactly one
/// purchase.
async fn bind_team_subscription(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: BindTeamSubscriptionCommand,
) -> AppMembershipResult<TeamSubscriptionOverview> {
    let scope = command.scope;
    let organization_id = scope.organization_id.trim().to_owned();
    if !is_team_organization_scope(&organization_id) {
        return Err(CommerceServiceError::validation(
            "membership team organization id must name an organization",
        ));
    }
    require_full_organization_team_seat_scope(
        organization_directory,
        &scope,
        organization_capability::TEAM_SEAT_MANAGE,
    )
    .await?;

    let mut tx = pool.begin().await.map_err(|error| {
        store_error("failed to begin team organization bind transaction", error)
    })?;
    // Owner-scoped advisory lock: two concurrent binds of the same buyer's
    // unbound purchase serialize instead of creating two bound subscriptions.
    let lock_key = stable_membership_i64_id(&format!(
        "membership-team-organization-bind:{}:{}",
        scope.tenant_id, scope.user_id
    ));
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(lock_key)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to lock team organization bind", error))?;
    // Organization-keyed lock: two different buyers binding unbound
    // subscriptions to the same organization must also serialize, or both
    // can pass the already-subscribed check and create parallel bound pools.
    let organization_lock_key = stable_membership_i64_id(&format!(
        "membership-team-organization-bind-org:{}:{}",
        scope.tenant_id, organization_id
    ));
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(organization_lock_key)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to lock team organization bind target", error))?;

    if let Some(bound) =
        load_team_subscription_row(&mut *tx, &scope.tenant_id, &organization_id).await?
    {
        // Idempotent: the caller's own subscription is already bound here.
        if bound.owner_user_id == scope.user_id {
            tx.rollback().await.map_err(|error| {
                store_error(
                    "failed to rollback idempotent team organization bind transaction",
                    error,
                )
            })?;
            return compose_team_subscription_overview(
                &organization_id,
                Some(&bound),
                &scope.tenant_id,
                service_availability,
            )
            .await;
        }
        return Err(CommerceServiceError::conflict(
            "team_organization_already_subscribed: the organization already has an active team subscription",
        ));
    }

    // An organization may license exactly one team subscription at a time.
    let organization_subscribed: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1
            FROM membership_subscription ms
            WHERE ms.tenant_id = CAST($1 AS TEXT)
              AND ms.subject_type = 'organization'
              AND ms.organization_binding_status = 'bound'
              AND (ms.subject_id = CAST($2 AS TEXT) OR ms.organization_id = CAST($2 AS TEXT))
              AND ms.status IN ('pending_activation', 'active', 'grace_period')
        )
        "#,
    )
    .bind(&scope.tenant_id)
    .bind(&organization_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| store_error("failed to inspect organization team subscription", error))?;
    if organization_subscribed {
        return Err(CommerceServiceError::conflict(
            "team_organization_already_subscribed: the organization already has an active team subscription",
        ));
    }

    let Some(unbound) =
        load_unbound_team_subscription_row(&mut *tx, &scope.tenant_id, &scope.user_id).await?
    else {
        tx.rollback().await.map_err(|error| {
            store_error(
                "failed to rollback team organization bind without an unbound subscription",
                error,
            )
        })?;
        return Err(CommerceServiceError::not_found(
            "team_subscription_not_found: the caller has no unbound team subscription to bind",
        ));
    };

    sqlx::query(
        r#"
        UPDATE membership_subscription
        SET subject_id = CAST($1 AS TEXT),
            organization_id = CAST($1 AS TEXT),
            organization_binding_status = 'bound',
            bound_at = $2::timestamptz,
            bound_by_user_id = CAST($3 AS TEXT),
            updated_at = $2::timestamptz
        WHERE id = $4
          AND tenant_id = CAST($5 AS TEXT)
          AND organization_binding_status = 'unbound'
        "#,
    )
    .bind(&organization_id)
    .bind(&command.requested_at)
    .bind(&scope.user_id)
    .bind(&unbound.subscription_id)
    .bind(&scope.tenant_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to bind team subscription to organization", error))?;

    // The billing period carries the same subject projection so the admin read
    // model and the seat ledger agree on the organization after binding.
    sqlx::query(
        r#"
        UPDATE membership_period
        SET subject_id = CAST($1 AS TEXT),
            organization_id = CAST($1 AS TEXT),
            updated_at = $2::timestamptz
        WHERE subscription_id = $3
          AND tenant_id = CAST($4 AS TEXT)
          AND subject_type = 'organization'
          AND subject_id = ''
        "#,
    )
    .bind(&organization_id)
    .bind(&command.requested_at)
    .bind(&unbound.subscription_id)
    .bind(&scope.tenant_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to bind team subscription period", error))?;

    insert_seat_change_log(
        &mut tx,
        &scope.tenant_id,
        &organization_id,
        &unbound.subscription_id,
        &scope.user_id,
        &scope.user_id,
        "team_org_bind",
        "team_org_bind",
        serde_json::json!({
            "organizationId": organization_id,
            "seats": unbound.seats_purchased,
        }),
        &command.requested_at,
    )
    .await?;

    crate::team_credit::ensure_team_credit_cycle_in_tx(
        &mut tx,
        scope
            .tenant_id
            .parse::<i64>()
            .map_err(|_| CommerceServiceError::validation("team credit tenant id is invalid"))?,
        &unbound.subscription_id,
        &command.requested_at,
        true,
    )
    .await?;

    let bound = load_team_subscription_row(&mut *tx, &scope.tenant_id, &organization_id).await?;
    tx.commit().await.map_err(|error| {
        store_error("failed to commit team organization bind transaction", error)
    })?;
    // The stored auto-assign flag must do something: a bound subscription
    // with auto-assign enabled fills its free seats from the roster (owner
    // first) right after binding. Best-effort here — the bind itself has
    // already committed, and a later manual allocate converges the same way.
    if unbound.auto_assign_seat {
        let _ = allocate_seats_for_scope(
            pool,
            organization_directory,
            service_availability,
            scope.clone(),
            &command.requested_at,
        )
        .await;
        let bound = load_team_subscription_row(pool, &scope.tenant_id, &organization_id).await?;
        return compose_team_subscription_overview(
            &organization_id,
            bound.as_ref(),
            &scope.tenant_id,
            service_availability,
        )
        .await;
    }
    compose_team_subscription_overview(
        &organization_id,
        bound.as_ref(),
        &scope.tenant_id,
        service_availability,
    )
    .await
}

/// Mask an IAM email address for the seat list/detail display fields.
fn mask_seat_email(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    match trimmed.split_once('@') {
        Some((local, domain)) if !local.is_empty() && !domain.is_empty() => {
            let first = local.chars().next().unwrap_or('*');
            format!("{first}***@{domain}")
        }
        _ => "***".to_owned(),
    }
}

/// Mask an IAM phone number without ever revealing every digit.
///
/// A number long enough for the usual `3 + 4` display keeps that shape. Short
/// numbers (5-7 digits) would overlap their prefix and suffix and leak every
/// digit, so they keep one digit on each side and leave a non-empty hidden
/// middle portion.
fn mask_seat_phone(value: &str) -> String {
    let digits: Vec<char> = value.chars().filter(|ch| ch.is_ascii_digit()).collect();
    if digits.is_empty() {
        return String::new();
    }
    if digits.len() <= 4 {
        return "****".to_owned();
    }
    let (prefix_len, suffix_len) = if digits.len() >= 8 { (3, 4) } else { (1, 1) };
    let prefix: String = digits.iter().take(prefix_len).collect();
    let suffix: String = digits
        .iter()
        .skip(digits.len().saturating_sub(suffix_len))
        .collect();
    format!("{prefix}****{suffix}")
}

/// Scoped identity display fields for a seat row. IAM is the owner of the
/// facts; membership only masks contact fields before they reach the wire.
#[derive(Debug, Clone, Default)]
struct SeatIdentityDisplay {
    name: Option<String>,
    username: Option<String>,
    one_id: Option<String>,
    email: Option<String>,
    phone: Option<String>,
}

fn seat_identity_display(
    member: Option<&IamScopedOrganizationMember>,
    snapshot_name: Option<&str>,
) -> SeatIdentityDisplay {
    let name = member
        .and_then(|value| value.display_name.clone())
        .filter(|value| !value.trim().is_empty())
        .or_else(|| snapshot_name.map(str::to_owned));
    SeatIdentityDisplay {
        name,
        username: member.and_then(|value| value.username.clone()),
        one_id: member.and_then(|value| value.one_id.clone()),
        email: member
            .and_then(|value| value.email.as_deref())
            .map(mask_seat_email)
            .filter(|value| !value.is_empty()),
        phone: member
            .and_then(|value| value.phone.as_deref())
            .map(mask_seat_phone)
            .filter(|value| !value.is_empty()),
    }
}

async fn project_scoped_seat_identities(
    organization_directory: &dyn IamOrganizationDirectory,
    tenant_id: &str,
    organization_id: &str,
    resolved: &ManagementScope,
    user_ids: &[String],
) -> AppMembershipResult<HashMap<String, IamScopedOrganizationMember>> {
    if user_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let projected = organization_directory
        .project_organization_members_in_management_scope(
            tenant_id,
            organization_id,
            resolved,
            user_ids,
        )
        .await
        .map_err(|error| {
            directory_error(
                "failed to project IAM member display data for team seats",
                error,
            )
        })?;
    Ok(projected
        .into_iter()
        .map(|member| (member.user_id.clone(), member))
        .collect())
}

fn validate_seat_state_filter(value: Option<&str>) -> AppMembershipResult<Option<String>> {
    let trimmed = value.unwrap_or("").trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if matches!(trimmed, "active" | "suspended") {
        Ok(Some(trimmed.to_owned()))
    } else {
        Err(CommerceServiceError::validation(
            "invalid_seat_filter: state must be active or suspended",
        ))
    }
}

fn validate_seat_source_filter(value: Option<&str>) -> AppMembershipResult<Option<String>> {
    let trimmed = value.unwrap_or("").trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if matches!(
        trimmed,
        "direct" | "dept_auto" | "dept_login" | "external"
    ) {
        Ok(Some(trimmed.to_owned()))
    } else {
        Err(CommerceServiceError::validation(
            "invalid_seat_filter: source must be one of direct, dept_auto, dept_login, external",
        ))
    }
}

async fn occupied_seat_user_ids(
    pool: &PgPool,
    tenant_id: &str,
    subscription_id: &str,
) -> AppMembershipResult<Vec<String>> {
    sqlx::query_scalar(
        r#"
        SELECT DISTINCT CAST(user_id AS TEXT)
        FROM membership_seat_assignment
        WHERE tenant_id = CAST($1 AS TEXT)
          AND subscription_id = $2
          AND state IN ('active', 'suspended')
        ORDER BY 1
        "#,
    )
    .bind(tenant_id)
    .bind(subscription_id)
    .fetch_all(pool)
    .await
    .map_err(|error| store_error("failed to list occupied team seat members", error))
}

/// Resolve `q` through the IAM-owned scoped projection (name, username, email,
/// phone and OneID). Raw contact fields never leave this function.
async fn scoped_seat_search_user_ids(
    organization_directory: &dyn IamOrganizationDirectory,
    tenant_id: &str,
    organization_id: &str,
    resolved: &ManagementScope,
    candidate_user_ids: &[String],
    q: &str,
) -> AppMembershipResult<Vec<String>> {
    if candidate_user_ids.is_empty() {
        return Ok(Vec::new());
    }
    let needle = q.trim().to_lowercase();
    if needle.is_empty() {
        return Ok(candidate_user_ids.to_vec());
    }
    let projected = organization_directory
        .project_organization_members_in_management_scope(
            tenant_id,
            organization_id,
            resolved,
            candidate_user_ids,
        )
        .await
        .map_err(|error| {
            directory_error(
                "failed to search IAM member display data for team seats",
                error,
            )
        })?;
    Ok(projected
        .into_iter()
        .filter(|member| {
            [
                member.display_name.as_deref(),
                member.username.as_deref(),
                member.email.as_deref(),
                member.phone.as_deref(),
                member.one_id.as_deref(),
            ]
            .into_iter()
            .flatten()
            .any(|value| value.to_lowercase().contains(&needle))
        })
        .map(|member| member.user_id)
        .collect())
}

/// Page the active seat assignments of the organization's current team
/// subscription.
///
/// Only membership-owned assignment facts are projected. The organization
/// roster (member identity, role, contact data) is IAM-owned and is composed by
/// the caller through the IAM app SDK.
async fn load_team_seats(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    query: TeamSeatsQuery,
) -> AppMembershipResult<SdkWorkPageData<TeamSeatAssignment>> {
    // The seat ledger is organization-scoped: an unbound team subscription has
    // no organization to page seats for.
    ensure_bound_team_scope(pool, &query.scope).await?;
    let resolved = require_team_seat_scope(
        organization_directory,
        &query.scope,
        organization_capability::TEAM_SEAT_READ,
    )
    .await?;
    let state_filter = validate_seat_state_filter(query.state.as_deref())?;
    let source_filter = validate_seat_source_filter(query.source.as_deref())?;
    let q = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let params = MembershipListQuery {
        page: query.page,
        page_size: query.page_size,
        ..Default::default()
    }
    .offset_params();
    // The seat ledger is readable even after the subscription expires: the
    // retained `suspended` rows are the capacity the organization still holds
    // (and may get back after a revalidated renewal), so the list must show
    // them with their state instead of claiming the pool is empty/free.
    let Some(subscription) = load_team_subscription_row_any_status(
        pool,
        &query.scope.tenant_id,
        &query.scope.organization_id,
    )
    .await?
    else {
        return Ok(offset_page(Vec::new(), 0, params));
    };
    let subscription_id = subscription.subscription_id;
    let (all_organization, visible_users) = visible_team_seat_user_ids(
        pool,
        organization_directory,
        &query.scope,
        &resolved,
        &subscription_id,
    )
    .await?;
    let search_ids = match q {
        Some(needle) => {
            let candidates = if all_organization {
                occupied_seat_user_ids(pool, &query.scope.tenant_id, &subscription_id).await?
            } else {
                visible_users.clone()
            };
            Some(
                scoped_seat_search_user_ids(
                    organization_directory,
                    &query.scope.tenant_id,
                    &query.scope.organization_id,
                    &resolved,
                    &candidates,
                    needle,
                )
                .await?,
            )
        }
        None => None,
    };
    let has_search = search_ids.is_some();
    let requested_filter = query.user_ids.filter(|ids| !ids.is_empty());
    let restrict_users: Vec<String> = match (search_ids, requested_filter.as_ref()) {
        (Some(search), Some(requested)) => search
            .into_iter()
            .filter(|user_id| requested.iter().any(|requested_id| requested_id == user_id))
            .collect(),
        (Some(search), None) => search,
        (None, Some(requested)) => {
            if all_organization {
                requested.clone()
            } else {
                requested
                    .iter()
                    .filter(|user_id| visible_users.iter().any(|visible| visible == *user_id))
                    .cloned()
                    .collect()
            }
        }
        (None, None) => visible_users.clone(),
    };
    let unrestricted = all_organization && !has_search && requested_filter.is_none();

    let total: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM membership_seat_assignment sa
        WHERE sa.tenant_id = CAST($1 AS TEXT)
          AND sa.organization_id = CAST($2 AS TEXT)
          AND sa.subscription_id = $3
          AND sa.state IN ('active', 'suspended')
          AND ($4::BOOLEAN OR sa.user_id = ANY(CAST($5 AS TEXT[])))
          AND ($6::TEXT IS NULL OR sa.state = $6)
          AND (
              $7::TEXT IS NULL
              OR EXISTS (
                  SELECT 1
                  FROM membership_seat_source_claim c
                  WHERE c.tenant_id = sa.tenant_id
                    AND c.subscription_id = sa.subscription_id
                    AND c.assignment_id = sa.id
                    AND c.state = 'active'
                    AND c.source_type = $7
              )
          )
        "#,
    )
    .bind(&query.scope.tenant_id)
    .bind(&query.scope.organization_id)
    .bind(&subscription_id)
    .bind(unrestricted)
    .bind(restrict_users.as_slice())
    .bind(state_filter.as_deref())
    .bind(source_filter.as_deref())
    .fetch_one(pool)
    .await
    .map_err(|error| store_error("failed to count team seat assignments", error))?;

    let rows = sqlx::query(
        r#"
        SELECT
            CAST(sa.id AS TEXT) AS id,
            CAST(sa.user_id AS TEXT) AS user_id,
            CAST(sa.membership_id AS TEXT) AS membership_id,
            CAST(sa.seat_no AS BIGINT) AS seat_no,
            CAST(sa.assigned_at AS TEXT) AS assigned_at,
            sa.state,
            sa.member_display_name,
            sa.first_source AS first_source
        FROM membership_seat_assignment sa
        WHERE sa.tenant_id = CAST($1 AS TEXT)
          AND sa.organization_id = CAST($2 AS TEXT)
          AND sa.subscription_id = $3
          AND sa.state IN ('active', 'suspended')
          AND ($4::BOOLEAN OR sa.user_id = ANY(CAST($5 AS TEXT[])))
          AND ($6::TEXT IS NULL OR sa.state = $6)
          AND (
              $7::TEXT IS NULL
              OR EXISTS (
                  SELECT 1
                  FROM membership_seat_source_claim c
                  WHERE c.tenant_id = sa.tenant_id
                    AND c.subscription_id = sa.subscription_id
                    AND c.assignment_id = sa.id
                    AND c.state = 'active'
                    AND c.source_type = $7
              )
          )
        ORDER BY sa.created_at DESC, sa.id DESC
        LIMIT $8 OFFSET $9
        "#,
    )
    .bind(&query.scope.tenant_id)
    .bind(&query.scope.organization_id)
    .bind(&subscription_id)
    .bind(unrestricted)
    .bind(restrict_users.as_slice())
    .bind(state_filter.as_deref())
    .bind(source_filter.as_deref())
    .bind(params.page_size)
    .bind(params.offset)
    .fetch_all(pool)
    .await
    .map_err(|error| store_error("failed to load team seat assignments", error))?;

    let assignment_ids = rows
        .iter()
        .map(|row| string_cell(row, "id"))
        .collect::<Vec<_>>();
    let sources = crate::team_seat_claims::load_supporting_sources_map(
        pool,
        &query.scope.tenant_id,
        &subscription_id,
        &assignment_ids,
    )
    .await?;
    let page_user_ids: Vec<String> = rows
        .iter()
        .map(|row| string_cell(row, "user_id"))
        .collect();
    let identities = project_scoped_seat_identities(
        organization_directory,
        &query.scope.tenant_id,
        &query.scope.organization_id,
        &resolved,
        &page_user_ids,
    )
    .await?;
    let items = rows
        .iter()
        .map(|row| {
            let assignment_id = string_cell(row, "id");
            let supporting = sources.get(&assignment_id).cloned().unwrap_or_default();
            let user_id = string_cell(row, "user_id");
            let snapshot = optional_string_cell(row, "member_display_name");
            let identity = seat_identity_display(identities.get(&user_id), snapshot.as_deref());
            TeamSeatAssignment {
                assignment_id,
                user_id,
                membership_id: optional_string_cell(row, "membership_id"),
                seat_no: integer_cell(row, "seat_no"),
                assigned_at: optional_string_cell(row, "assigned_at").unwrap_or_default(),
                state: string_cell(row, "state"),
                primary_source: crate::team_seat_claims::primary_source(&supporting),
                supporting_count: supporting.len() as i64,
                supporting_sources: supporting,
                first_source: optional_string_cell(row, "first_source"),
                member_display_name: snapshot.or(identity.name.clone()),
                member_name: identity.name,
                member_username: identity.username,
                member_one_id: identity.one_id,
                member_email: identity.email,
                member_phone: identity.phone,
            }
        })
        .collect::<Vec<_>>();
    Ok(offset_page(items, total, params))
}

/// Audit detail keys that may carry PII or a raw export search term. They are
/// omitted from every seat audit/detail response (new export audit rows only
/// persist `qHash`).
fn sanitize_seat_audit_metadata(value: &serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => {
            let mut sanitized = serde_json::Map::new();
            for (key, entry) in map {
                let lowered = key.to_ascii_lowercase();
                if matches!(
                    lowered.as_str(),
                    "q" | "query" | "email" | "phone" | "memberemail" | "memberphone"
                        | "requestid"
                ) {
                    continue;
                }
                sanitized.insert(key.clone(), sanitize_seat_audit_metadata(entry));
            }
            serde_json::Value::Object(sanitized)
        }
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.iter().map(sanitize_seat_audit_metadata).collect())
        }
        other => other.clone(),
    }
}

fn metadata_string(metadata: &serde_json::Value, key: &str) -> Option<String> {
    metadata
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn canonical_seat_audit_outcome(action: &str, metadata: &serde_json::Value) -> String {
    if let Some(outcome) = metadata_string(metadata, "outcome") {
        return match outcome.to_ascii_lowercase().as_str() {
            "failed" | "failure" | "error" => "failure".to_owned(),
            "skipped" => "skipped".to_owned(),
            _ => "success".to_owned(),
        };
    }
    if action.ends_with("_failed") || action == "seat_write_failed" {
        "failure".to_owned()
    } else {
        "success".to_owned()
    }
}

fn team_seat_change_log_entry_from_row(row: &sqlx::postgres::PgRow) -> TeamSeatChangeLogEntry {
    let metadata_text = string_cell(row, "metadata");
    let metadata: serde_json::Value =
        serde_json::from_str(&metadata_text).unwrap_or(serde_json::Value::Null);
    let sanitized = sanitize_seat_audit_metadata(&metadata);
    let action = string_cell(row, "action");
    let user_id = optional_string_cell(row, "user_id").filter(|value| !value.trim().is_empty());
    TeamSeatChangeLogEntry {
        id: string_cell(row, "id"),
        action: action.clone(),
        outcome: canonical_seat_audit_outcome(&action, &metadata),
        reason: optional_string_cell(row, "reason").filter(|value| !value.trim().is_empty()),
        user_id,
        actor_user_id: optional_string_cell(row, "actor_user_id")
            .filter(|value| !value.trim().is_empty()),
        actor_type: optional_string_cell(row, "actor_type")
            .filter(|value| !value.trim().is_empty()),
        actor_role: metadata_string(&sanitized, "actorRole"),
        actor_scope: metadata_string(&sanitized, "actorScope"),
        batch_id: metadata_string(&sanitized, "batchId"),
        detail: sanitized,
        created_at: string_cell(row, "created_at"),
    }
}

const TEAM_SEAT_CHANGE_LOG_SELECT: &str = r#"
    SELECT
        CAST(id AS TEXT) AS id,
        CAST(subscription_id AS TEXT) AS subscription_id,
        action,
        reason,
        CAST(user_id AS TEXT) AS user_id,
        CAST(operator_id AS TEXT) AS actor_user_id,
        operator_type AS actor_type,
        CAST(metadata AS TEXT) AS metadata,
        CAST(created_at AS TEXT) AS created_at
    FROM membership_change_log
"#;

async fn load_team_seat_change_log_for_user(
    pool: &PgPool,
    tenant_id: &str,
    organization_id: &str,
    subscription_id: &str,
    user_id: &str,
) -> AppMembershipResult<Vec<TeamSeatChangeLogEntry>> {
    let sql = format!(
        "{TEAM_SEAT_CHANGE_LOG_SELECT}
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND subscription_id = $3
          AND user_id = CAST($4 AS TEXT)
          AND action LIKE 'seat_%'
        ORDER BY created_at DESC, id DESC
        LIMIT 200"
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(tenant_id)
        .bind(organization_id)
        .bind(subscription_id)
        .bind(user_id)
        .fetch_all(pool)
        .await
        .map_err(|error| store_error("failed to load a member's seat change log", error))?;
    Ok(rows
        .iter()
        .map(team_seat_change_log_entry_from_row)
        .collect())
}

/// Seat detail/history for one member inside the caller's management scope.
async fn load_team_seat_detail(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    query: TeamSeatDetailQuery,
) -> AppMembershipResult<TeamSeatDetail> {
    ensure_bound_team_scope(pool, &query.scope).await?;
    let resolved = require_team_seat_scope(
        organization_directory,
        &query.scope,
        organization_capability::TEAM_SEAT_READ,
    )
    .await?;
    let target_user_id = query.target_user_id.trim().to_owned();
    if target_user_id.is_empty() {
        return Err(CommerceServiceError::not_found(
            "seat_assignment_not_found: seat detail target user id is required",
        ));
    }
    if !matches!(resolved, ManagementScope::AllOrganization) {
        let visible = organization_directory
            .filter_organization_member_ids_in_management_scope(
                &query.scope.tenant_id,
                &query.scope.organization_id,
                &resolved,
                std::slice::from_ref(&target_user_id),
            )
            .await
            .map_err(|error| {
                directory_error(
                    "failed to apply management scope to the team seat detail",
                    error,
                )
            })?;
        if !visible.iter().any(|value| value == &target_user_id) {
            return Err(CommerceServiceError::not_found(
                "seat_assignment_not_found: seat target is not in the caller's management scope",
            ));
        }
    }
    let Some(subscription) = load_team_subscription_row_any_status(
        pool,
        &query.scope.tenant_id,
        &query.scope.organization_id,
    )
    .await?
    else {
        return Err(CommerceServiceError::not_found(
            "seat_assignment_not_found: organization has no team subscription",
        ));
    };
    let rows = sqlx::query(
        r#"
        SELECT
            CAST(id AS TEXT) AS id,
            CAST(user_id AS TEXT) AS user_id,
            CAST(membership_id AS TEXT) AS membership_id,
            CAST(seat_no AS INTEGER) AS seat_no,
            CAST(assigned_at AS TEXT) AS assigned_at,
            state,
            member_display_name,
            assigned_by_user_id,
            CAST(revoked_at AS TEXT) AS revoked_at,
            revoked_reason,
            first_source
        FROM membership_seat_assignment
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND subscription_id = $3
          AND user_id = CAST($4 AS TEXT)
        ORDER BY seat_no ASC, id ASC
        "#,
    )
    .bind(&query.scope.tenant_id)
    .bind(&query.scope.organization_id)
    .bind(&subscription.subscription_id)
    .bind(&target_user_id)
    .fetch_all(pool)
    .await
    .map_err(|error| store_error("failed to load team seat detail assignments", error))?;
    if rows.is_empty() {
        return Err(CommerceServiceError::not_found(
            "seat_assignment_not_found: no seat history exists for the member",
        ));
    }
    let assignment_ids: Vec<String> = rows.iter().map(|row| string_cell(row, "id")).collect();
    let current_row = rows
        .iter()
        .find(|row| matches!(string_cell(row, "state").as_str(), "active" | "suspended"));
    let current_sources = if let Some(current) = current_row {
        let current_id = string_cell(current, "id");
        crate::team_seat_claims::load_supporting_sources_map(
            pool,
            &query.scope.tenant_id,
            &subscription.subscription_id,
            std::slice::from_ref(&current_id),
        )
        .await?
        .remove(&current_id)
        .unwrap_or_default()
    } else {
        Vec::new()
    };
    let identities = project_scoped_seat_identities(
        organization_directory,
        &query.scope.tenant_id,
        &query.scope.organization_id,
        &resolved,
        std::slice::from_ref(&target_user_id),
    )
    .await?;
    let identity = identities.get(&target_user_id);
    let current_assignment = current_row.map(|row| {
        let snapshot = optional_string_cell(row, "member_display_name");
        let display = seat_identity_display(identity, snapshot.as_deref());
        TeamSeatAssignment {
            assignment_id: string_cell(row, "id"),
            user_id: string_cell(row, "user_id"),
            membership_id: optional_string_cell(row, "membership_id"),
            seat_no: integer_cell(row, "seat_no"),
            assigned_at: string_cell(row, "assigned_at"),
            state: string_cell(row, "state"),
            supporting_count: current_sources.len() as i64,
            primary_source: crate::team_seat_claims::primary_source(&current_sources),
            supporting_sources: current_sources.clone(),
            first_source: optional_string_cell(row, "first_source"),
            member_display_name: snapshot.or(display.name.clone()),
            member_name: display.name,
            member_username: display.username,
            member_one_id: display.one_id,
            member_email: display.email,
            member_phone: display.phone,
        }
    });
    // The immutable first source belongs to the grant that is actually
    // occupied today. A legacy revoked grant (no occupied row) has no known
    // first source unless its own latest history row recorded one: never
    // invent `direct` for it.
    let mut first_source = current_row.and_then(|row| optional_string_cell(row, "first_source"));
    if first_source.is_none() {
        first_source = rows
            .iter()
            .max_by(|a, b| {
                string_cell(a, "assigned_at")
                    .cmp(&string_cell(b, "assigned_at"))
                    .then_with(|| string_cell(a, "id").cmp(&string_cell(b, "id")))
            })
            .and_then(|row| optional_string_cell(row, "first_source"));
    }
    let claim_rows = sqlx::query(
        r#"
        SELECT
            CAST(id AS TEXT) AS claim_id,
            CAST(assignment_id AS TEXT) AS assignment_id,
            source_type,
            CAST(policy_id AS TEXT) AS policy_id,
            CAST(department_id AS TEXT) AS department_id,
            state,
            CAST(created_at AS TEXT) AS created_at,
            CAST(closed_at AS TEXT) AS closed_at,
            close_reason
        FROM membership_seat_source_claim
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND subscription_id = $3
          AND assignment_id = ANY(CAST($4 AS TEXT[]))
        ORDER BY created_at ASC, id ASC
        "#,
    )
    .bind(&query.scope.tenant_id)
    .bind(&query.scope.organization_id)
    .bind(&subscription.subscription_id)
    .bind(&assignment_ids)
    .fetch_all(pool)
    .await
    .map_err(|error| store_error("failed to load team seat source claim history", error))?;
    let source_claims = claim_rows
        .iter()
        .map(|row| TeamSeatSourceClaimHistory {
            claim_id: string_cell(row, "claim_id"),
            assignment_id: string_cell(row, "assignment_id"),
            source_type: string_cell(row, "source_type"),
            policy_id: optional_string_cell(row, "policy_id"),
            department_id: optional_string_cell(row, "department_id"),
            state: string_cell(row, "state"),
            created_at: string_cell(row, "created_at"),
            closed_at: optional_string_cell(row, "closed_at"),
            close_reason: optional_string_cell(row, "close_reason"),
        })
        .collect();
    let assignments = rows
        .iter()
        .map(|row| TeamSeatAssignmentHistoryEntry {
            assignment_id: string_cell(row, "id"),
            seat_no: integer_cell(row, "seat_no"),
            state: string_cell(row, "state"),
            first_source: optional_string_cell(row, "first_source"),
            assigned_at: string_cell(row, "assigned_at"),
            assigned_by_user_id: optional_string_cell(row, "assigned_by_user_id")
                .filter(|value| !value.trim().is_empty()),
            revoked_at: optional_string_cell(row, "revoked_at"),
            revoked_reason: optional_string_cell(row, "revoked_reason"),
        })
        .collect();
    let change_log = load_team_seat_change_log_for_user(
        pool,
        &query.scope.tenant_id,
        &query.scope.organization_id,
        &subscription.subscription_id,
        &target_user_id,
    )
    .await?;
    Ok(TeamSeatDetail {
        user_id: target_user_id,
        first_source,
        supporting_count: current_sources.len() as i64,
        primary_source: crate::team_seat_claims::primary_source(&current_sources),
        supporting_sources: current_sources,
        state: current_assignment.as_ref().map(|item| item.state.clone()),
        current_assignment,
        assignments,
        source_claims,
        change_log,
    })
}

fn admin_team_seat_detail_from_detail(detail: TeamSeatDetail) -> AdminTeamSeatDetail {
    AdminTeamSeatDetail {
        user_id: detail.user_id,
        first_source: detail.first_source,
        supporting_sources: detail.supporting_sources,
        supporting_count: detail.supporting_count,
        primary_source: detail.primary_source,
        state: detail.state,
        current_assignment: detail
            .current_assignment
            .map(crate::team_seat_claims::admin_team_seat_item_from_assignment),
        assignments: detail
            .assignments
            .into_iter()
            .map(|entry| AdminTeamSeatAssignmentHistoryEntry {
                assignment_id: entry.assignment_id,
                seat_no: entry.seat_no,
                state: entry.state,
                first_source: entry.first_source,
                assigned_at: entry.assigned_at,
                assigned_by_user_id: entry.assigned_by_user_id,
                revoked_at: entry.revoked_at,
                revoked_reason: entry.revoked_reason,
            })
            .collect(),
        source_claims: detail.source_claims,
        change_log: detail.change_log,
    }
}

/// Page the append-only seat change log for a full-organization seat reader.
async fn list_team_seat_audit(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    query: ListTeamSeatAuditQuery,
) -> AppMembershipResult<SdkWorkPageData<TeamSeatAuditEntry>> {
    ensure_bound_team_scope(pool, &query.scope).await?;
    let resolved = require_team_seat_scope(
        organization_directory,
        &query.scope,
        organization_capability::TEAM_SEAT_READ,
    )
    .await?;
    if !matches!(resolved, ManagementScope::AllOrganization) {
        return Err(CommerceServiceError::unauthorized(
            "seat_audit_full_scope_required: the seat audit read requires organization-wide seat read scope",
        ));
    }
    let params = MembershipListQuery {
        page: query.page,
        page_size: query.page_size,
        ..Default::default()
    }
    .offset_params();
    let Some(subscription) = load_team_subscription_row_any_status(
        pool,
        &query.scope.tenant_id,
        &query.scope.organization_id,
    )
    .await?
    else {
        return Ok(offset_page(Vec::new(), 0, params));
    };
    let total: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM membership_change_log
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND subscription_id = $3
          AND action LIKE 'seat_%'
        "#,
    )
    .bind(&query.scope.tenant_id)
    .bind(&query.scope.organization_id)
    .bind(&subscription.subscription_id)
    .fetch_one(pool)
    .await
    .map_err(|error| store_error("failed to count team seat audit rows", error))?;
    let sql = format!(
        "{TEAM_SEAT_CHANGE_LOG_SELECT}
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND subscription_id = $3
          AND action LIKE 'seat_%'
        ORDER BY created_at DESC, id DESC
        LIMIT $4 OFFSET $5"
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(&query.scope.tenant_id)
        .bind(&query.scope.organization_id)
        .bind(&subscription.subscription_id)
        .bind(params.page_size)
        .bind(params.offset)
        .fetch_all(pool)
        .await
        .map_err(|error| store_error("failed to load team seat audit rows", error))?;
    let items = rows
        .iter()
        .map(|row| {
            let entry = team_seat_change_log_entry_from_row(row);
            TeamSeatAuditEntry {
                id: entry.id,
                subscription_id: string_cell(row, "subscription_id"),
                action: entry.action,
                outcome: entry.outcome,
                reason: entry.reason,
                user_id: entry.user_id,
                actor_user_id: entry.actor_user_id,
                actor_type: entry.actor_type,
                actor_role: entry.actor_role,
                actor_scope: entry.actor_scope,
                batch_id: entry.batch_id,
                detail: entry.detail,
                created_at: entry.created_at,
            }
        })
        .collect();
    Ok(offset_page(items, total, params))
}

fn seat_error_code(error: &CommerceServiceError) -> String {
    error
        .message()
        .split(':')
        .next()
        .unwrap_or("seat_write_failed")
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
        .take(64)
        .collect()
}

fn management_scope_kind(scope: &ManagementScope) -> &'static str {
    match scope {
        ManagementScope::AllOrganization => "all_organization",
        ManagementScope::Departments { .. } => "departments",
        ManagementScope::SelfOnly => "self_only",
    }
}

fn bulk_release_failure_outcome(code: &str) -> (&'static str, Option<String>) {
    match code {
        "seat_auto_assigned" => ("skipped", Some("auto_assigned".to_owned())),
        "seat_source_readonly" => ("skipped", Some("external_source_readonly".to_owned())),
        "last_seat_owner_required" => ("skipped", Some("last_seat_owner_required".to_owned())),
        "seat_assignment_not_found" => ("skipped", Some("not_assigned".to_owned())),
        _ => ("failed", Some(code.to_owned())),
    }
}

/// SHA-256 fingerprint binding a bulk-release idempotency key to the ordered
/// (already de-duplicated) userIds payload. Scope and subscription are part
/// of both the storage key and the digest.
fn bulk_release_fingerprint(
    scope: &AppMembershipTeamScope,
    subscription_id: &str,
    requested: &[String],
) -> String {
    // Length-prefix every variable-width field (including the item count) so
    // arbitrary identifiers can never shift a boundary and produce the same
    // canonical request digest as a different payload.
    let mut payload = String::new();
    for field in [
        scope.tenant_id.trim(),
        scope.organization_id.trim(),
        subscription_id,
    ] {
        payload.push_str(&field.len().to_string());
        payload.push(':');
        payload.push_str(field);
        payload.push('|');
    }
    payload.push_str(&requested.len().to_string());
    payload.push('|');
    for user_id in requested {
        payload.push_str(&user_id.len().to_string());
        payload.push(':');
        payload.push_str(user_id);
        payload.push('|');
    }
    sdkwork_utils_rust::sha256_hash(payload.as_bytes())
}

/// Release many seats in one batch with per-item outcomes.
///
/// The batch shares one transaction guarded by a transaction-scoped advisory
/// lock keyed by `(tenant, organization, subscription, requestId)`. Each item
/// runs inside a savepoint, so one refused item (AUTO, external source, last
/// owner seat, out-of-scope target) never aborts the others. The request
/// fingerprint and per-item results are persisted with the batch; a repeated
/// key replays them, and a reused key with a different payload is rejected as
/// a conflict. Concurrent calls with the same key serialize on the lock and
/// observe the same committed batch id.
async fn bulk_release_team_seats(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    command: BulkReleaseTeamSeatsCommand,
) -> AppMembershipResult<TeamSeatBulkReleaseResult> {
    let scope = command.scope;
    ensure_bound_team_scope(pool, &scope).await?;
    let grant_scope = authorize_team_seat_management(organization_directory, &scope).await?;
    if command.user_ids.is_empty() {
        return Err(CommerceServiceError::validation(
            "invalid_bulk_release: userIds must contain at least one user id",
        ));
    }
    if command.user_ids.len() > 200 {
        return Err(CommerceServiceError::validation(
            "invalid_bulk_release: userIds must contain at most 200 user ids",
        ));
    }
    let mut requested: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for raw in &command.user_ids {
        let user_id = raw.trim().to_owned();
        if user_id.is_empty() {
            return Err(CommerceServiceError::validation(
                "invalid_bulk_release: every user id must be non-empty",
            ));
        }
        if user_id.chars().count() > 256
            || user_id
                .chars()
                .any(|character| character.is_control() || character.is_whitespace())
        {
            return Err(CommerceServiceError::validation(
                "invalid_bulk_release: every user id must be a bounded identifier without whitespace or control characters",
            ));
        }
        if seen.insert(user_id.clone()) {
            requested.push(user_id);
        }
    }
    let Some(subscription) = load_team_subscription_row_any_status(
        pool,
        &scope.tenant_id,
        &scope.organization_id,
    )
    .await?
    else {
        return Err(CommerceServiceError::not_found(
            "seat_assignment_not_found: organization has no team subscription",
        ));
    };
    let request_id = command
        .request_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let actor_scope = management_scope_kind(&grant_scope);

    let mut tx = pool.begin().await.map_err(|error| {
        store_error("failed to begin bulk team seat release batch", error)
    })?;

    let mut request_fingerprint = None;
    if let Some(request_id) = request_id.as_deref() {
        let lock_key = stable_membership_i64_id(&format!(
            "membership-team-seat-bulk-release:{}:{}:{}:{}",
            scope.tenant_id,
            scope.organization_id,
            subscription.subscription_id,
            request_id
        ));
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(lock_key)
            .execute(&mut *tx)
            .await
            .map_err(|error| store_error("failed to lock bulk team seat release batch", error))?;
        let fingerprint =
            bulk_release_fingerprint(&scope, &subscription.subscription_id, &requested);
        let receipt = sqlx::query(
            r#"
            SELECT id, request_fingerprint, items_json::TEXT AS items_json
            FROM membership_team_seat_bulk_release
            WHERE tenant_id = CAST($1 AS TEXT)
              AND organization_id = CAST($2 AS TEXT)
              AND subscription_id = $3
              AND idempotency_key = $4
            LIMIT 1
            "#,
        )
        .bind(&scope.tenant_id)
        .bind(&scope.organization_id)
        .bind(&subscription.subscription_id)
        .bind(request_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| store_error("failed to load a bulk seat release receipt", error))?;
        if let Some(row) = receipt {
            if string_cell(&row, "request_fingerprint") != fingerprint {
                return Err(CommerceServiceError::conflict(
                    "team_seat_bulk_release_idempotency_conflict: the idempotency key was used for a different bulk release payload",
                ));
            }
            let items: Vec<TeamSeatBulkReleaseItem> =
                serde_json::from_str(&string_cell(&row, "items_json")).map_err(|error| {
                    CommerceServiceError::storage(format!(
                        "failed to decode a stored bulk seat release batch: {error}"
                    ))
                })?;
            let current = load_team_subscription_row_any_status(
                &mut *tx,
                &scope.tenant_id,
                &scope.organization_id,
            )
            .await?
            .unwrap_or_else(|| subscription.clone());
            let batch_id = string_cell(&row, "id");
            tx.commit().await.map_err(|error| {
                store_error("failed to commit bulk seat release replay", error)
            })?;
            return Ok(summarize_bulk_release(
                batch_id,
                items,
                current.seats_used,
                current.seats_purchased,
            ));
        }
        request_fingerprint = Some(fingerprint);
    }

    let batch_id = crate::entity_id::next_snowflake_id();
    let mut items: Vec<TeamSeatBulkReleaseItem> = Vec::with_capacity(requested.len());
    for (index, user_id) in requested.iter().enumerate() {
        let savepoint = format!("bulk_release_item_{index}");
        sqlx::query(sqlx::AssertSqlSafe(format!("SAVEPOINT {savepoint}")))
            .execute(&mut *tx)
            .await
            .map_err(|error| {
                store_error("failed to begin bulk team seat release item", error)
            })?;
        let mut outcome = ("success", None::<String>);
        if !team_seat_target_in_scope(organization_directory, &scope, &grant_scope, user_id).await? {
            outcome = ("failed", Some("not_in_scope".to_owned()));
        } else {
            let lock_key = stable_membership_i64_id(&format!(
                "membership-team-seat:{}",
                subscription.subscription_id
            ));
            sqlx::query("SELECT pg_advisory_xact_lock($1)")
                .bind(lock_key)
                .execute(&mut *tx)
                .await
                .map_err(|error| {
                    store_error("failed to lock bulk team seat release item", error)
                })?;
            let exists: bool = sqlx::query_scalar(
                r#"
                SELECT EXISTS(
                    SELECT 1
                    FROM membership_seat_assignment
                    WHERE tenant_id = CAST($1 AS TEXT)
                      AND subscription_id = $2
                      AND user_id = CAST($3 AS TEXT)
                      AND state IN ('active', 'suspended')
                )
                "#,
            )
            .bind(&scope.tenant_id)
            .bind(&subscription.subscription_id)
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|error| store_error("failed to inspect a bulk release seat", error))?;
            if !exists {
                outcome = ("skipped", Some("not_assigned".to_owned()));
            } else {
                match crate::team_seat_claims::release_team_seat_for_user(
                    &mut tx,
                    &scope,
                    &subscription.subscription_id,
                    &subscription.owner_user_id,
                    user_id,
                    &command.requested_at,
                )
                .await
                {
                    Ok(()) => {}
                    Err(error) => {
                        let code = seat_error_code(&error);
                        outcome = bulk_release_failure_outcome(&code);
                    }
                }
            }
        }
        if outcome.0 != "success" {
            // A refused item leaves no seat/claim mutation behind; its audit
            // row still commits with the rest of the batch.
            sqlx::query(sqlx::AssertSqlSafe(format!("ROLLBACK TO SAVEPOINT {savepoint}")))
                .execute(&mut *tx)
                .await
                .map_err(|error| {
                    store_error("failed to roll back a refused bulk seat release item", error)
                })?;
        }
        let audit_outcome = match outcome.0 {
            "success" => "success",
            "skipped" => "skipped",
            _ => "failure",
        };
        let metadata = serde_json::json!({
            "outcome": audit_outcome,
            "reason": outcome.1,
            "batchId": &batch_id,
            "requestId": request_id.as_deref(),
            "index": index,
            "actorScope": actor_scope,
            "operation": "bulk_release",
        });
        insert_seat_change_log(
            &mut tx,
            &scope.tenant_id,
            &scope.organization_id,
            &subscription.subscription_id,
            user_id,
            &scope.user_id,
            "seat_bulk_release",
            "seat_bulk_release",
            metadata,
            &command.requested_at,
        )
        .await?;
        sqlx::query(sqlx::AssertSqlSafe(format!("RELEASE SAVEPOINT {savepoint}")))
            .execute(&mut *tx)
            .await
            .map_err(|error| {
                store_error("failed to release a bulk team seat release item savepoint", error)
            })?;
        items.push(TeamSeatBulkReleaseItem {
            user_id: user_id.clone(),
            status: outcome.0.to_owned(),
            reason: outcome.1,
        });
    }

    let current = load_team_subscription_row_any_status(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
    )
    .await?
    .unwrap_or_else(|| subscription.clone());
    if let Some(request_id) = request_id.as_deref() {
        let fingerprint = request_fingerprint.expect("bulk release fingerprint was computed");
        let items_json = serde_json::to_string(&items).map_err(|error| {
            CommerceServiceError::storage(format!(
                "failed to encode bulk seat release batch items: {error}"
            ))
        })?;
        sqlx::query(
            r#"
            INSERT INTO membership_team_seat_bulk_release
                (id, tenant_id, organization_id, subscription_id, idempotency_key,
                 request_fingerprint, actor_scope, items_json, created_at)
            VALUES
                ($1, CAST($2 AS TEXT), CAST($3 AS TEXT), $4, $5, $6, $7,
                 CAST($8 AS JSONB), CAST($9 AS TIMESTAMPTZ))
            "#,
        )
        .bind(&batch_id)
        .bind(&scope.tenant_id)
        .bind(&scope.organization_id)
        .bind(&subscription.subscription_id)
        .bind(request_id)
        .bind(&fingerprint)
        .bind(actor_scope)
        .bind(&items_json)
        .bind(&command.requested_at)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            store_error("failed to persist bulk team seat release idempotency receipt", error)
        })?;
    }
    tx.commit().await.map_err(|error| {
        store_error("failed to commit bulk team seat release batch", error)
    })?;
    Ok(summarize_bulk_release(
        batch_id,
        items,
        current.seats_used,
        current.seats_purchased,
    ))
}

fn summarize_bulk_release(
    batch_id: String,
    items: Vec<TeamSeatBulkReleaseItem>,
    seats_used: i64,
    seats_purchased: i64,
) -> TeamSeatBulkReleaseResult {
    let success_count = items.iter().filter(|item| item.status == "success").count() as i64;
    let skipped_count = items.iter().filter(|item| item.status == "skipped").count() as i64;
    let failed_count = items.iter().filter(|item| item.status == "failed").count() as i64;
    TeamSeatBulkReleaseResult {
        batch_id,
        items,
        success_count,
        skipped_count,
        failed_count,
        seats_used,
        seats_purchased,
    }
}

const TEAM_SEAT_EXPORT_ROW_LIMIT: i64 = 10_000;

fn team_seat_source_label(source: &str) -> &'static str {
    match source {
        "direct" => "指定成员",
        "dept_auto" => "部门自动分配",
        "dept_login" => "部门登录分配",
        "external" => "外部同步",
        _ => "未知来源",
    }
}

fn csv_cell(value: &str) -> String {
    let safe = if value.starts_with(['=', '+', '-', '@', '\t', '\r', '\n'])
        || value.trim_start().starts_with(['=', '+', '-', '@'])
    {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    format!("\"{}\"", safe.replace('"', "\"\""))
}

fn sanitize_export_failure(error: &str) -> String {
    error
        .split(':')
        .next()
        .unwrap_or("team_seat_export_failed")
        .chars()
        .take(64)
        .collect()
}

async fn record_team_seat_export_audit(
    pool: &PgPool,
    scope: &AppMembershipTeamScope,
    scope_kind: &str,
    query: &ExportTeamSeatsQuery,
    outcome: &str,
    row_count: i64,
    truncated: bool,
    failure_reason: Option<&str>,
) -> AppMembershipResult<()> {
    // Resolve the audit subject with the same canonical team subscription
    // resolver the seat list and export use. A second historical subscription
    // must never make the audit row point at a different term than the rows
    // that were exported.
    let subscription_id = load_team_subscription_row_any_status(
        pool,
        &scope.tenant_id,
        &scope.organization_id,
    )
    .await?
    .map(|subscription| subscription.subscription_id)
    .unwrap_or_else(|| "0".to_owned());
    let action = if outcome == "success" {
        "seat_export"
    } else {
        "seat_export_failed"
    };
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| store_error("failed to begin team seat export audit", error))?;
    insert_seat_change_log(
        &mut tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
        "0",
        &scope.user_id,
        action,
        action,
        {
            // Export search terms can be a member's name, phone, email or
            // OneID: never persist the raw term. Only its hash is auditable.
            let q_hash = query
                .q
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| sdkwork_utils_rust::sha256_hash(value.as_bytes()))
                .unwrap_or_default();
            serde_json::json!({
                "outcome": outcome,
                "scopeKind": scope_kind,
                "qHash": q_hash,
                "state": query.state.as_deref().unwrap_or(""),
                "source": query.source.as_deref().unwrap_or(""),
                "rowCount": row_count,
                "truncated": truncated,
                "failureReason": failure_reason,
            })
        },
        &current_timestamp_string(),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|error| store_error("failed to commit team seat export audit", error))?;
    Ok(())
}

async fn export_team_seats_inner(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    query: &ExportTeamSeatsQuery,
    resolved: &ManagementScope,
) -> AppMembershipResult<TeamSeatExportResult> {
    let q = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if q.is_some_and(|value| value.chars().count() > 256) {
        return Err(CommerceServiceError::validation(
            "invalid_seat_export_filter: q must be at most 256 characters",
        ));
    }
    let state = query.state.as_deref().map(str::trim).unwrap_or("");
    if !state.is_empty() && !matches!(state, "active" | "suspended") {
        return Err(CommerceServiceError::validation(
            "invalid_seat_export_filter: state must be active or suspended",
        ));
    }
    let state_option = (!state.is_empty()).then_some(state);
    let source_filter = validate_seat_source_filter(query.source.as_deref())?;
    let Some(subscription) = load_team_subscription_row_any_status(
        pool,
        &query.scope.tenant_id,
        &query.scope.organization_id,
    )
    .await?
    else {
        return Ok(TeamSeatExportResult {
            file_name: "team-seats.csv".to_owned(),
            csv: team_seat_csv_header(),
            row_count: 0,
            truncated: false,
        });
    };
    let (all_organization, visible_users) = visible_team_seat_user_ids(
        pool,
        organization_directory,
        &query.scope,
        resolved,
        &subscription.subscription_id,
    )
    .await?;
    let search_ids = match q {
        Some(needle) => {
            let candidates = if all_organization {
                occupied_seat_user_ids(pool, &query.scope.tenant_id, &subscription.subscription_id)
                    .await?
            } else {
                visible_users.clone()
            };
            Some(
                scoped_seat_search_user_ids(
                    organization_directory,
                    &query.scope.tenant_id,
                    &query.scope.organization_id,
                    resolved,
                    &candidates,
                    needle,
                )
                .await?,
            )
        }
        None => None,
    };
    let restrict_users: Vec<String> = search_ids
        .clone()
        .unwrap_or_else(|| visible_users.clone());
    let unrestricted = all_organization && search_ids.is_none();
    let rows = sqlx::query(
        r#"
        SELECT
            CAST(sa.id AS TEXT) AS id,
            CAST(sa.user_id AS TEXT) AS user_id,
            sa.member_display_name,
            CAST(sa.seat_no AS BIGINT) AS seat_no,
            CAST(sa.assigned_at AS TEXT) AS assigned_at,
            sa.state,
            sa.first_source AS first_source
        FROM membership_seat_assignment sa
        WHERE sa.tenant_id = CAST($1 AS TEXT)
          AND sa.organization_id = CAST($2 AS TEXT)
          AND sa.subscription_id = $3
          AND sa.state IN ('active', 'suspended')
          AND ($4::TEXT IS NULL OR sa.state = $4)
          AND (
              $5::TEXT IS NULL
              OR EXISTS (
                  SELECT 1
                  FROM membership_seat_source_claim c
                  WHERE c.tenant_id = sa.tenant_id
                    AND c.subscription_id = sa.subscription_id
                    AND c.assignment_id = sa.id
                    AND c.state = 'active'
                    AND c.source_type = $5
              )
          )
          AND ($6::BOOLEAN OR sa.user_id = ANY(CAST($7 AS TEXT[])))
        ORDER BY sa.assigned_at ASC, sa.id ASC
        LIMIT $8
        "#,
    )
    .bind(&query.scope.tenant_id)
    .bind(&query.scope.organization_id)
    .bind(&subscription.subscription_id)
    .bind(state_option)
    .bind(source_filter.as_deref())
    .bind(unrestricted)
    .bind(restrict_users.as_slice())
    .bind(TEAM_SEAT_EXPORT_ROW_LIMIT + 1)
    .fetch_all(pool)
    .await
    .map_err(|error| store_error("failed to load rows for team seat export", error))?;
    let truncated = rows.len() as i64 > TEAM_SEAT_EXPORT_ROW_LIMIT;
    let rows = rows
        .into_iter()
        .take(TEAM_SEAT_EXPORT_ROW_LIMIT as usize)
        .collect::<Vec<_>>();
    let user_ids: Vec<String> = rows.iter().map(|row| string_cell(row, "user_id")).collect();
    let projections = organization_directory
        .project_organization_members_in_management_scope(
            &query.scope.tenant_id,
            &query.scope.organization_id,
            resolved,
            &user_ids,
        )
        .await
        .map_err(|error| {
            directory_error(
                "failed to project IAM member display data for team seat export",
                error,
            )
        })?;
    let projections = projections
        .into_iter()
        .map(|member| (member.user_id.clone(), member))
        .collect::<std::collections::HashMap<_, _>>();
    let assignment_ids = rows
        .iter()
        .map(|row| string_cell(row, "id"))
        .collect::<Vec<_>>();
    let sources = crate::team_seat_claims::load_supporting_sources_map(
        pool,
        &query.scope.tenant_id,
        &subscription.subscription_id,
        &assignment_ids,
    )
    .await?;
    let mut csv = team_seat_csv_header();
    for row in &rows {
        let user_id = string_cell(row, "user_id");
        let projected = projections.get(&user_id);
        let member_snapshot = optional_string_cell(row, "member_display_name");
        let name = projected
            .and_then(|member| member.display_name.as_deref())
            .filter(|value| !value.trim().is_empty())
            .or_else(|| member_snapshot.as_deref())
            .unwrap_or("");
        let departments = projected
            .map(|member| {
                member
                    .departments
                    .iter()
                    .map(|department| department.name.as_str())
                    .collect::<Vec<_>>()
                    .join("、")
            })
            .unwrap_or_default();
        let one_id = projected
            .and_then(|member| member.one_id.as_deref())
            .unwrap_or("");
        let supporting = sources
            .get(&string_cell(row, "id"))
            .cloned()
            .unwrap_or_default();
        let first_source = optional_string_cell(row, "first_source")
            .unwrap_or_else(|| "direct".to_owned());
        let first_label = team_seat_source_label(&first_source);
        let supporting_text = supporting
            .iter()
            .map(|source| team_seat_source_label(source))
            .collect::<Vec<_>>()
            .join("、");
        let assigned_at = string_cell(row, "assigned_at");
        let seat_name = subscription.plan_name.as_deref().unwrap_or("");
        csv.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            csv_cell(name),
            csv_cell(&departments),
            csv_cell(one_id),
            csv_cell(first_label),
            csv_cell(seat_name),
            csv_cell(&assigned_at),
            csv_cell(&supporting_text),
        ));
    }
    Ok(TeamSeatExportResult {
        file_name: "team-seats.csv".to_owned(),
        csv,
        row_count: rows.len() as i64,
        truncated,
    })
}

fn team_seat_csv_header() -> String {
    "姓名,部门,OneID ID,获取席位方式,分配席位名称,分配时间,当前有效来源\n".to_owned()
}

async fn export_team_seats(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    query: ExportTeamSeatsQuery,
) -> AppMembershipResult<TeamSeatExportResult> {
    let resolved = match require_team_seat_scope(
        organization_directory,
        &query.scope,
        organization_capability::TEAM_SEAT_EXPORT,
    )
    .await
    {
        Ok(resolved) => resolved,
        Err(error) => {
            let _ = record_team_seat_export_audit(
                pool,
                &query.scope,
                "denied",
                &query,
                "failure",
                0,
                false,
                Some("permission_denied"),
            )
            .await;
            return Err(error);
        }
    };
    let scope_kind = match &resolved {
        ManagementScope::AllOrganization => "all_organization",
        ManagementScope::Departments { .. } => "departments",
        ManagementScope::SelfOnly => "self_only",
    };
    let result = export_team_seats_inner(pool, organization_directory, &query, &resolved).await;
    match &result {
        Ok(exported) => {
            record_team_seat_export_audit(
                pool,
                &query.scope,
                scope_kind,
                &query,
                "success",
                exported.row_count,
                exported.truncated,
                None,
            )
            .await?;
        }
        Err(error) => {
            let reason = sanitize_export_failure(error.message());
            let _ = record_team_seat_export_audit(
                pool,
                &query.scope,
                scope_kind,
                &query,
                "failure",
                0,
                false,
                Some(&reason),
            )
            .await;
        }
    }
    result
}

/// Writes a seat lifecycle audit row (`seat_purchase` | `seat_assign` |
/// `seat_revoke` | `seat_policy`).
#[allow(clippy::too_many_arguments)]
pub(crate) async fn insert_seat_change_log(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: &str,
    organization_id: &str,
    subscription_id: &str,
    user_id: &str,
    operator_user_id: &str,
    action: &str,
    reason: &str,
    metadata: serde_json::Value,
    created_at: &str,
) -> AppMembershipResult<()> {
    sqlx::query(
        r#"
        INSERT INTO membership_change_log
            (id, uuid, tenant_id, organization_id, subscription_id, user_id, action,
             from_status, to_status, from_plan_id, operator_id, operator_type, reason,
             metadata, created_at)
        VALUES
            ($1, $2, $3, $4, $5, $6, $7, NULL, NULL, NULL, $8, 'user', $9, $10::JSONB,
             CAST($11 AS TIMESTAMPTZ))
        "#,
    )
    .bind(crate::entity_id::next_snowflake_i64())
    .bind(sdkwork_utils_rust::uuid())
    .bind(tenant_id)
    .bind(organization_id)
    .bind(subscription_id)
    .bind(user_id)
    .bind(action)
    .bind(operator_user_id)
    .bind(reason)
    .bind(metadata.to_string())
    .bind(created_at)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to insert seat change log", error))?;
    Ok(())
}

/// Moves every still-active commercial seat assignment of the given
/// subscriptions to the retained `suspended` state and writes one
/// `seat_suspend` audit row per row. `seats_used` is intentionally untouched:
/// a suspended assignment still occupies its licensed seat.
pub(crate) async fn suspend_active_team_seats(
    tx: &mut Transaction<'_, Postgres>,
    subscription_ids: &[String],
    now: &str,
) -> AppMembershipResult<()> {
    if subscription_ids.is_empty() {
        return Ok(());
    }
    let suspended_assignments = sqlx::query(
        r#"
        SELECT CAST(id AS TEXT) AS id,
               CAST(tenant_id AS TEXT) AS tenant_id,
               CAST(organization_id AS TEXT) AS organization_id,
               CAST(subscription_id AS TEXT) AS subscription_id,
               CAST(user_id AS TEXT) AS user_id,
               CAST(seat_no AS INTEGER) AS seat_no
        FROM membership_seat_assignment
        WHERE subscription_id = ANY($1)
          AND state = 'active'
        ORDER BY subscription_id, seat_no, id
        FOR UPDATE
        "#,
    )
    .bind(subscription_ids)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| store_error("failed to load active seats for expiry suspension", error))?;

    for assignment in &suspended_assignments {
        let assignment_id = string_cell(assignment, "id");
        let tenant_id = string_cell(assignment, "tenant_id");
        let updated = sqlx::query(
            r#"
            UPDATE membership_seat_assignment
            SET state = 'suspended',
                version = version + 1,
                updated_at = CAST($1 AS TIMESTAMPTZ)
            WHERE id = $2
              AND tenant_id = CAST($3 AS TEXT)
              AND state = 'active'
            "#,
        )
        .bind(now)
        .bind(&assignment_id)
        .bind(&tenant_id)
        .execute(&mut **tx)
        .await
        .map_err(|error| store_error("failed to suspend expired team seat assignment", error))?;
        if updated.rows_affected() != 1 {
            continue;
        }
        let subscription_id = string_cell(assignment, "subscription_id");
        insert_system_seat_change_log(
            tx,
            &tenant_id,
            &string_cell(assignment, "organization_id"),
            &subscription_id,
            &string_cell(assignment, "user_id"),
            "seat_suspend",
            "subscription_expired",
            serde_json::json!({
                "seatNo": integer_cell(assignment, "seat_no"),
                "subscriptionId": &subscription_id,
            }),
            now,
        )
        .await?;
    }
    Ok(())
}

/// Writes a system-driven seat lifecycle audit row (`seat_suspend`,
/// `seat_restore`, or the renewal revalidation's `seat_revoke`). The actor is
/// the lifecycle process, not a user, so `operator_id` stays NULL and
/// `operator_type` is `system`.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn insert_system_seat_change_log(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: &str,
    organization_id: &str,
    subscription_id: &str,
    user_id: &str,
    action: &str,
    reason: &str,
    metadata: serde_json::Value,
    created_at: &str,
) -> AppMembershipResult<()> {
    sqlx::query(
        r#"
        INSERT INTO membership_change_log
            (id, uuid, tenant_id, organization_id, subscription_id, user_id, action,
             from_status, to_status, from_plan_id, operator_id, operator_type, reason,
             metadata, created_at)
        VALUES
            ($1, $2, $3, $4, $5, $6, $7, NULL, NULL, NULL, NULL, 'system', $8, $9::JSONB,
             CAST($10 AS TIMESTAMPTZ))
        "#,
    )
    .bind(crate::entity_id::next_snowflake_i64())
    .bind(sdkwork_utils_rust::uuid())
    .bind(tenant_id)
    .bind(organization_id)
    .bind(subscription_id)
    .bind(user_id)
    .bind(action)
    .bind(reason)
    .bind(metadata.to_string())
    .bind(created_at)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to insert system seat change log", error))?;
    Ok(())
}

/// Append-only failure audit for a denied/refused seat write. Uses an
/// independent transaction so a rolled-back mutation still leaves the visible
/// failure record. Only stable error codes and actor/target identifiers are
/// stored; error text and member contact data never enter the audit row.
async fn record_team_seat_write_failure(
    pool: &PgPool,
    scope: &AppMembershipTeamScope,
    operation: &str,
    target_user_id: Option<&str>,
    error: &CommerceServiceError,
) {
    let subscription_id: Option<String> = sqlx::query_scalar(
        r#"
        SELECT CAST(id AS TEXT)
        FROM membership_subscription
        WHERE tenant_id = CAST($1 AS TEXT)
          AND subject_type = 'organization'
          AND subject_id = CAST($2 AS TEXT)
          AND organization_binding_status = 'bound'
        ORDER BY expires_at DESC, created_at DESC, id DESC
        LIMIT 1
        "#,
    )
    .bind(&scope.tenant_id)
    .bind(&scope.organization_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();
    let subscription_id = subscription_id.unwrap_or_else(|| "0".to_owned());
    let code = seat_error_code(error);
    let metadata = serde_json::json!({
        "operation": operation,
        "outcome": "failure",
        "errorCode": code,
        "reason": code,
        "actorScope": "organization",
    });
    let Ok(mut tx) = pool.begin().await else {
        return;
    };
    if insert_seat_change_log(
        &mut tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
        target_user_id.unwrap_or(""),
        &scope.user_id,
        "seat_write_failed",
        "seat_write_failed",
        metadata,
        &current_timestamp_string(),
    )
    .await
    .is_ok()
    {
        let _ = tx.commit().await;
    }
}

async fn assign_team_seat(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: AssignTeamSeatCommand,
) -> AppMembershipResult<TeamSeatAssignment> {
    let scope = command.scope.clone();
    let target_user_id = command.target_user_id.trim().to_owned();
    let result = assign_team_seat_inner(
        pool,
        organization_directory,
        service_availability,
        command,
    )
    .await;
    if let Err(error) = &result {
        record_team_seat_write_failure(pool, &scope, "assign", Some(&target_user_id), error).await;
    }
    result
}

async fn assign_team_seat_inner(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: AssignTeamSeatCommand,
) -> AppMembershipResult<TeamSeatAssignment> {
    let scope = command.scope;
    // An unbound subscription cannot license seats yet; a session without any
    // team scope keeps answering `organization_scope_required`.
    ensure_bound_team_scope(pool, &scope).await?;
    let grant_scope = authorize_team_seat_management(organization_directory, &scope).await?;
    // Resolve the account-owned decision before starting the membership
    // transaction (and its advisory lock): the port may use its own connection
    // on the shared pool. It is only enforced when this call would actually
    // create a new occupied seat below.
    let service_availability = resolve_enterprise_service_availability(
        service_availability,
        &scope.tenant_id,
        &scope.organization_id,
    )
    .await;

    let mut tx = pool
        .begin()
        .await
        .map_err(|error| store_error("failed to begin team seat assignment transaction", error))?;

    let subscription_id: Option<String> = sqlx::query_scalar(
        r#"
        SELECT ms.id
        FROM membership_subscription ms
        WHERE ms.tenant_id = CAST($1 AS TEXT)
          AND ms.subject_type = 'organization'
          AND ms.subject_id = CAST($2 AS TEXT)
          AND ms.organization_binding_status = 'bound'
          AND ms.status IN ('pending_activation', 'active', 'grace_period')
        ORDER BY ms.expires_at DESC, ms.created_at DESC, ms.id DESC
        LIMIT 1
        "#,
    )
    .bind(&scope.tenant_id)
    .bind(&scope.organization_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| {
        store_error(
            "failed to load team subscription for seat assignment",
            error,
        )
    })?;
    let Some(subscription_id) = subscription_id else {
        return Err(CommerceServiceError::conflict(
            "team_subscription_inactive: organization has no active team subscription",
        ));
    };

    // Serialize concurrent seat mutations for one subscription. The advisory
    // xact lock is keyed by the subscription id so capacity checks, seat
    // allocation, and the seats_used counter stay consistent.
    let lock_key = stable_membership_i64_id(&format!("membership-team-seat:{subscription_id}"));
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(lock_key)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to lock team seat assignment", error))?;

    let row = sqlx::query(LOAD_TEAM_SUBSCRIPTION_ROW)
        .bind(&scope.tenant_id)
        .bind(&scope.organization_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| {
            store_error(
                "failed to reload team subscription for seat assignment",
                error,
            )
        })?;
    let Some(row) = row.as_ref().map(TeamSubscriptionRow::from_row) else {
        return Err(CommerceServiceError::conflict(
            "team_subscription_inactive: organization has no active team subscription",
        ));
    };
    if !matches!(
        row.status.as_str(),
        "active" | "pending_activation" | "grace_period"
    ) {
        return Err(CommerceServiceError::conflict(
            "team_subscription_inactive: team subscription is not active",
        ));
    }

    let target_user_id = command.target_user_id.trim();
    if target_user_id.is_empty() {
        return Err(CommerceServiceError::validation(
            "not_organization_member: seat target user id is required",
        ));
    }
    if !team_seat_target_in_scope(organization_directory, &scope, &grant_scope, target_user_id)
        .await?
    {
        return Err(CommerceServiceError::validation(
            "not_organization_member: seat target is not an active organization member",
        ));
    }
    // Validate the seat target through the IAM-owned port. The snapshot of
    // `membership_id` and `display_name` is stored with the assignment so the
    // membership domain never has to re-read IAM for the audit trail.
    let member = organization_directory
        .load_active_member(&scope.tenant_id, &scope.organization_id, target_user_id)
        .await
        .map_err(|error| {
            directory_error("failed to load the seat target organization member", error)
        })?;
    let Some(member) = member else {
        return Err(CommerceServiceError::validation(
            "not_organization_member: seat target is not an active organization member",
        ));
    };
    // A blacklist entry blocks every source (DIRECT, API-style direct assign and
    // department/LOGIN allocation) for this member in this pool. Check the
    // authoritative table inside the same advisory-locked transaction, even when
    // the member already holds an occupied grant.
    let blacklisted: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1
            FROM membership_seat_blacklist
            WHERE tenant_id = CAST($1 AS TEXT)
              AND subscription_id = $2
              AND user_id = CAST($3 AS TEXT)
              AND state = 'active'
        )
        "#,
    )
    .bind(&scope.tenant_id)
    .bind(&row.subscription_id)
    .bind(&member.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| {
        store_error(
            "failed to inspect the team seat blacklist for assignment",
            error,
        )
    })?;
    if blacklisted {
        return Err(CommerceServiceError::conflict(
            "seat_blacklisted: the member is blacklisted from this team seat pool",
        ));
    }

    // Idempotent repeat assign: one occupied row already holds this
    // subscription + user. A repeated call for the active row returns it
    // unchanged. A suspended row still occupies the seat: never treat it as
    // free (which would create a second row for the same user), and never
    // resurrect it from an ordinary assign — only renewal revalidation may
    // move a suspended assignment back to active.
    let existing = sqlx::query(
        r#"
        SELECT CAST(id AS TEXT) AS id, user_id, membership_id, CAST(seat_no AS INTEGER) AS seat_no,
               CAST(assigned_at AS TEXT) AS assigned_at, state
        FROM membership_seat_assignment
        WHERE tenant_id = CAST($1 AS TEXT)
          AND subscription_id = $2
          AND user_id = CAST($3 AS TEXT)
          AND state IN ('active', 'suspended')
        LIMIT 1
        "#,
    )
    .bind(&scope.tenant_id)
    .bind(&row.subscription_id)
    .bind(&member.user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| store_error("failed to inspect existing seat assignment", error))?;
    if let Some(existing) = existing.as_ref() {
        // Direct assign on a member that already holds an occupied grant (active
        // or suspended) only asserts the DIRECT source claim: it never creates a
        // second grant or consumes another seat. A suspended grant is never
        // resurrected here; only renewal revalidation may do that.
        crate::team_seat_claims::assert_direct_claim(
            &mut tx,
            &scope.tenant_id,
            &scope.organization_id,
            &row.subscription_id,
            &string_cell(existing, "id"),
            &member.user_id,
            &scope.user_id,
            &command.requested_at,
        )
        .await?;
        tx.commit().await.map_err(|error| {
            store_error("failed to commit idempotent team seat assignment", error)
        })?;
        return crate::team_seat_claims::load_team_seat_assignment_for_user(
            pool,
            &scope.tenant_id,
            &scope.organization_id,
            &row.subscription_id,
            &member.user_id,
        )
        .await?
        .ok_or_else(|| {
            CommerceServiceError::not_found(
                "seat_assignment_not_found: the existing seat assignment was not found",
            )
        });
    }

    // Capacity is always seats_purchased. `flex_overflow` is a legacy,
    // read-only value: it grants no allocation exception, so an assignment at
    // or above the licensed capacity is refused under the advisory lock.
    if row.seats_used >= row.seats_purchased {
        return Err(CommerceServiceError::conflict(
            "seat_capacity_exceeded: seats_used has reached seats_purchased",
        ));
    }

    if row.seats_purchased <= 0 {
        return Err(CommerceServiceError::conflict(
            "seat_capacity_exceeded: seats_purchased is zero; seat allocation is blocked",
        ));
    }
    // The organization still has a positive licensed capacity, but account
    // service availability is false: refuse the new occupancy with the reason.
    // Existing active/suspended rows above are never revoked by this check.
    ensure_enterprise_service_available(&service_availability)?;
    let max_seat = row.seats_purchased;
    let seat_no: Option<i32> = sqlx::query_scalar(
        r#"
        SELECT CAST(candidate AS INTEGER) AS candidate
        FROM generate_series(1, $2) AS candidate
        WHERE NOT EXISTS (
            SELECT 1
            FROM membership_seat_assignment
            WHERE tenant_id = CAST($3 AS TEXT)
              AND subscription_id = $1
              AND state IN ('active', 'suspended')
              AND seat_no = candidate
        )
        ORDER BY candidate ASC
        LIMIT 1
        "#,
    )
    .bind(&row.subscription_id)
    .bind(max_seat)
    .bind(&scope.tenant_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| store_error("failed to allocate team seat number", error))?;
    let Some(seat_no) = seat_no else {
        return Err(CommerceServiceError::conflict(
            "seat_capacity_exceeded: no free seat number is available",
        ));
    };
    let seat_no = i64::from(seat_no);

    let assignment_id = crate::entity_id::next_snowflake_id();
    let _inserted = sqlx::query(
        r#"
        INSERT INTO membership_seat_assignment
            (id, uuid, tenant_id, organization_id, subscription_id, seat_no, user_id,
             membership_id, member_display_name, member_email, state, assigned_by_user_id,
             assigned_at, revoked_at, revoked_reason, revoke_actor_user_id, version,
             created_at, updated_at, first_source)
        VALUES
            ($1, $2, CAST($3 AS TEXT), CAST($4 AS TEXT), $5, $6, CAST($7 AS TEXT),
             $8, $9, $10, 'active', CAST($11 AS TEXT), CAST($12 AS TIMESTAMPTZ),
             NULL, NULL, NULL, 0, CAST($12 AS TIMESTAMPTZ), CAST($12 AS TIMESTAMPTZ), 'direct')
        RETURNING user_id, membership_id, CAST(seat_no AS INTEGER) AS seat_no,
                  CAST(assigned_at AS TEXT) AS assigned_at
        "#,
    )
    .bind(&assignment_id)
    .bind(sdkwork_utils_rust::uuid())
    .bind(&scope.tenant_id)
    .bind(&scope.organization_id)
    .bind(&row.subscription_id)
    .bind(seat_no)
    .bind(&member.user_id)
    .bind(&member.membership_id)
    .bind(member.display_name.as_deref())
    // Privacy: the membership domain never persists an IAM email address.
    .bind(Option::<String>::None)
    .bind(&scope.user_id)
    .bind(&command.requested_at)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| store_error("failed to insert seat assignment", error))?;
    sqlx::query(
        r#"
        UPDATE membership_subscription
        SET seats_used = seats_used + 1,
            version = version + 1,
            updated_at = CAST($1 AS TIMESTAMPTZ)
        WHERE id = $2
          AND tenant_id = CAST($3 AS TEXT)
        "#,
    )
    .bind(&command.requested_at)
    .bind(&row.subscription_id)
    .bind(&scope.tenant_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to increment team seats used", error))?;

    insert_seat_change_log(
        &mut tx,
        &scope.tenant_id,
        &scope.organization_id,
        &row.subscription_id,
        &member.user_id,
        &scope.user_id,
        "seat_assign",
        "seat_assign",
        serde_json::json!({ "seatNo": seat_no }),
        &command.requested_at,
    )
    .await?;

    crate::team_seat_claims::assert_direct_claim(
        &mut tx,
        &scope.tenant_id,
        &scope.organization_id,
        &row.subscription_id,
        &assignment_id,
        &member.user_id,
        &scope.user_id,
        &command.requested_at,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|error| store_error("failed to commit team seat assignment", error))?;

    crate::team_seat_claims::load_team_seat_assignment_for_user(
        pool,
        &scope.tenant_id,
        &scope.organization_id,
        &row.subscription_id,
        &member.user_id,
    )
    .await?
    .ok_or_else(|| {
        CommerceServiceError::not_found(
            "seat_assignment_not_found: the created seat assignment was not found",
        )
    })
}

async fn revoke_team_seat(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    command: RevokeTeamSeatCommand,
) -> AppMembershipResult<()> {
    let scope = command.scope.clone();
    let target_user_id = command.target_user_id.trim().to_owned();
    let result = revoke_team_seat_inner(pool, organization_directory, command).await;
    if let Err(error) = &result {
        record_team_seat_write_failure(pool, &scope, "release", Some(&target_user_id), error).await;
    }
    result
}

async fn revoke_team_seat_inner(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    command: RevokeTeamSeatCommand,
) -> AppMembershipResult<()> {
    let scope = command.scope;
    ensure_bound_team_scope(pool, &scope).await?;
    let grant_scope = authorize_team_seat_management(organization_directory, &scope).await?;

    let target_user_id = command.target_user_id.trim().to_owned();
    if target_user_id.is_empty() {
        return Err(CommerceServiceError::not_found(
            "seat_assignment_not_found: seat target user id is required",
        ));
    }
    if !team_seat_target_in_scope(
        organization_directory,
        &scope,
        &grant_scope,
        &target_user_id,
    )
    .await?
    {
        return Err(CommerceServiceError::not_found(
            "seat_assignment_not_found: seat target is not in the caller's management scope",
        ));
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|error| store_error("failed to begin team seat revocation transaction", error))?;

    // Release is also the escape hatch for retained capacity on an inactive
    // subscription: a suspended row still occupies `seats_used` and an admin
    // may release it on an expired term. An organization with no team
    // subscription at all keeps the existing not-found answer.
    let subscription =
        load_team_subscription_row_any_status(&mut *tx, &scope.tenant_id, &scope.organization_id)
            .await?;
    let Some(subscription) = subscription else {
        return Err(CommerceServiceError::not_found(
            "seat_assignment_not_found: organization has no active team subscription",
        ));
    };

    let lock_key = stable_membership_i64_id(&format!(
        "membership-team-seat:{}",
        subscription.subscription_id
    ));
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(lock_key)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to lock team seat revocation", error))?;

    // Single-seat release follows the source-claim rules: an AUTO claim blocks
    // the release; DIRECT is released first and only its own claim removed
    // (another remaining source keeps the grant); a LOGIN-only grant is closed
    // while its LOGIN policy stays for the next trigger.
    crate::team_seat_claims::release_team_seat_for_user(
        &mut tx,
        &scope,
        &subscription.subscription_id,
        &subscription.owner_user_id,
        &target_user_id,
        &command.requested_at,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|error| store_error("failed to commit team seat revocation", error))?;
    Ok(())
}

/// Admin/ops variant of [`assign_team_seat`].
///
/// The tenant comes from the backend principal and the organization from the
/// request, so an operator can license an organization without holding an
/// organization-scoped session. Authorization stays IAM-owned: the caller must
/// hold `TEAM_SEAT_MANAGE` in that organization, exactly like the app surface.
async fn assign_admin_team_seat(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: AdminAssignTeamSeatCommand,
) -> AppMembershipResult<AdminTeamSeatItem> {
    let scope = admin_team_scope(&command.subject, &command.organization_id)?;
    let assigned = assign_team_seat(
        pool,
        organization_directory,
        service_availability,
        AssignTeamSeatCommand {
            scope,
            target_user_id: command.target_user_id,
            requested_at: command.requested_at.clone(),
        },
    )
    .await?;
    Ok(crate::team_seat_claims::admin_team_seat_item_from_assignment(assigned))
}

/// Admin/ops variant of [`revoke_team_seat`].
async fn release_admin_team_seat(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    command: AdminReleaseTeamSeatCommand,
) -> AppMembershipResult<()> {
    let scope = admin_team_scope(&command.subject, &command.organization_id)?;
    revoke_team_seat(
        pool,
        organization_directory,
        RevokeTeamSeatCommand {
            scope,
            target_user_id: command.target_user_id,
            requested_at: command.requested_at,
        },
    )
    .await
}

/// Admin/ops variant of [`update_team_seat_policy`] returning the ops row.
async fn update_admin_team_seat_policy(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: AdminUpdateTeamSeatPolicyCommand,
) -> AppMembershipResult<AdminTeamSubscriptionItem> {
    let scope = admin_team_scope(&command.subject, &command.organization_id)?;
    update_team_seat_policy(
        pool,
        organization_directory,
        service_availability,
        UpdateTeamSeatPolicyCommand {
            scope,
            seat_policy: command.seat_policy,
            auto_assign_seat: command.auto_assign_seat,
            requested_at: command.requested_at,
        },
    )
    .await?;
    load_admin_team_subscription(pool, command.subject.tenant_id, &command.organization_id)
        .await?
        .ok_or_else(|| {
            CommerceServiceError::not_found(
                "team_subscription_not_found: organization has no team subscription",
            )
        })
}

/// Admin/ops variant of [`reconcile_team_seats`].
async fn reconcile_admin_team_seats(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: AdminReconcileTeamSeatsCommand,
) -> AppMembershipResult<TeamSeatReconciliation> {
    let scope = admin_team_scope(&command.subject, &command.organization_id)?;
    reconcile_team_seats(
        pool,
        organization_directory,
        service_availability,
        ReconcileTeamSeatsCommand {
            scope,
            requested_at: command.requested_at,
        },
    )
    .await
}

/// Grants every free seat to active members that do not hold one yet.
///
/// This is the operation that makes `auto_assign_seat` real. The flag alone was
/// previously stored and never acted on, so an organization that bought seats
/// and kept the flag on still displayed "Available N" indefinitely until an
/// administrator assigned each seat by hand. Running it is idempotent: it stops
/// as soon as `seats_used` reaches `seats_purchased`, and members that already
/// hold a seat are skipped by the assignment command itself.
///
/// Returns the members that received a seat.
async fn allocate_admin_team_seats(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: AdminAllocateTeamSeatsCommand,
) -> AppMembershipResult<Vec<AdminTeamSeatItem>> {
    let scope = admin_team_scope(&command.subject, &command.organization_id)?;
    let granted = allocate_seats_for_scope(
        pool,
        organization_directory,
        service_availability,
        scope,
        &command.requested_at,
    )
    .await?;
    Ok(granted
        .into_iter()
        .map(|(assignment, display_name)| {
            let mut item =
                crate::team_seat_claims::admin_team_seat_item_from_assignment(assignment);
            item.member_display_name = display_name;
            item
        })
        .collect())
}

/// Opens or extends one organization seat subscription from the admin console.
///
/// The commercial intent is an operator-opened subscription with no order or
/// payment, and the command deliberately reuses the paid fulfillment pipeline
/// unchanged apart from the missing payment:
///
/// - the package must be a sellable `team` + `token` package, resolved with the
///   same catalog query the buyer path uses;
/// - a new term is reserved exactly like a purchase (`pending_activation`,
///   seat pool, period, entitlement grants) and then activated in the same
///   transaction because there is no payment step to wait for;
/// - an existing active term is extended from its current expiry, keeping the
///   same owner so the seat pool and credit account stay coherent;
/// - the billing term is the selected package's own term (the same fixed day
///   count a paid team purchase uses) and the standard paid lifecycle/grace
///   applies, so an operator grant and a paid purchase of the same package are
///   the same subscription.
///
/// The `request_id` is the idempotency key: a retry after a timeout returns the
/// already granted subscription instead of opening a second term.
async fn grant_admin_team_subscription(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    team_credit_lot_port: Option<&dyn AccountTokenBankLotPort>,
    command: AdminGrantTeamSubscriptionCommand,
) -> AppMembershipResult<AdminTeamSubscriptionItem> {
    validate_admin_team_grant(&command)?;
    let tenant_id = command.subject.tenant_id;
    let tenant_text = tenant_id_text(tenant_id);
    let organization_id = command.organization_id.trim().to_owned();

    // IAM owns organizations. Verify the target belongs to this tenant and is
    // active before writing any membership-owned row for it.
    let organization = organization_directory
        .load_organization(&tenant_text, &organization_id)
        .await
        .map_err(|error| directory_error("load organization for team grant", error))?
        .ok_or_else(|| {
            CommerceServiceError::not_found(
                "organization_not_found: the target organization does not exist in this tenant",
            )
        })?;
    if !organization.status.eq_ignore_ascii_case("active") {
        return Err(CommerceServiceError::conflict(
            "organization_inactive: the target organization is not active",
        ));
    }

    let request_id = command.request_id.trim();
    let grant_order_id = format!("admin-grant:{request_id}");
    let order_no = format!("ADMIN-GRANT-{request_id}");
    let idempotency_key = format!("admin-team-grant:{request_id}");
    let numeric_organization_id = parse_membership_numeric_organization_scope(&organization_id);
    let requested_at = command.requested_at.trim().to_owned();

    let mut tx = pool.begin().await.map_err(|error| {
        store_error("failed to begin team subscription grant transaction", error)
    })?;

    // Serialize retries of the same idempotency key. Without this lock two
    // concurrent retries can both pass the replay check before either inserts,
    // producing two subscriptions for one operator action.
    let grant_lock_key = format!("membership-admin-grant:{tenant_id}:{request_id}");
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(&grant_lock_key)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to lock admin team subscription grant", error))?;

    let replayed_subscription_id: Option<String> = sqlx::query_scalar(
        r#"
        SELECT id
        FROM membership_subscription
        WHERE tenant_id = CAST($1 AS TEXT)
          AND source_order_id = $2
        ORDER BY created_at DESC, id DESC
        LIMIT 1
        "#,
    )
    .bind(tenant_id)
    .bind(&grant_order_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| store_error("failed to inspect team subscription grant replay", error))?;
    if let Some(replayed_subscription_id) = replayed_subscription_id {
        tx.rollback().await.map_err(|error| {
            store_error("failed to rollback replayed team subscription grant", error)
        })?;
        // A retry uses the same idempotency key, so it is the natural recovery
        // path when the first call committed the subscription but its inline
        // credit settlement failed. Re-settling before the replay response
        // makes the next seat allocation find the Credits.
        settle_team_credit_obligation(
            pool,
            team_credit_lot_port,
            tenant_id,
            &replayed_subscription_id,
        )
        .await?;
        return load_admin_team_subscription(pool, tenant_id, &organization_id)
            .await?
            .ok_or_else(|| {
                CommerceServiceError::not_found(
                    "team_subscription_not_found: the granted subscription could not be reloaded",
                )
            });
    }

    let package = load_package_for_purchase(
        &mut tx,
        tenant_id,
        numeric_organization_id,
        command.package_id,
    )
    .await?;
    let plan = load_plan_for_package(&mut tx, &package).await?;
    if plan.audience != "team"
        || package.item.audience != "team"
        || package.item.category != "token"
    {
        return Err(CommerceServiceError::conflict(
            "team_subscription_package_required: the selected package is not a sellable team token plan",
        ));
    }
    let seat_min = package.item.seat_min.max(1);
    let seat_max = package.item.seat_max.max(seat_min);
    if command.seats < seat_min || command.seats > seat_max {
        return Err(CommerceServiceError::conflict(format!(
            "team_subscription_seat_range: seats must be between {seat_min} and {seat_max}"
        )));
    }

    let current = sqlx::query(
        r#"
        SELECT ms.id,
               ms.owner_user_id,
               ms.status,
               CAST(ms.expires_at AS TEXT) AS expires_at,
               CAST(COALESCE(ms.seats_used, 0) AS INTEGER) AS seats_used,
               COALESCE(ms.seat_policy, 'strict') AS seat_policy,
               CAST(COALESCE(l.rank, 0) AS INTEGER) AS plan_rank
        FROM membership_subscription ms
        LEFT JOIN membership_plan l ON l.id = ms.plan_id
        WHERE ms.tenant_id = CAST($1 AS TEXT)
          AND ms.subject_type = 'organization'
          AND ms.subject_id = CAST($2 AS TEXT)
          AND ms.organization_binding_status = 'bound'
          AND ms.status IN ('pending_activation', 'active', 'grace_period', 'expired')
        ORDER BY ms.expires_at DESC, ms.created_at DESC, ms.id DESC
        LIMIT 1
        FOR UPDATE OF ms
        "#,
    )
    .bind(tenant_id)
    .bind(&organization_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| store_error("failed to load organization team subscription", error))?;

    let mut action = "purchase".to_owned();
    let mut subscription_id = crate::entity_id::next_snowflake_id();
    let mut owner_user_id = 0_i64;
    let mut from_status = "pending".to_owned();
    let mut audit_action = "activate".to_owned();

    if let Some(row) = current.as_ref() {
        let current_id = string_cell(row, "id");
        let current_status = string_cell(row, "status");
        let current_expires_at = string_cell(row, "expires_at");
        let current_plan_rank = integer_cell(row, "plan_rank");
        let current_seats_used = integer_cell(row, "seats_used");
        let current_seat_policy = string_cell(row, "seat_policy");
        owner_user_id = string_cell(row, "owner_user_id")
            .trim()
            .parse::<i64>()
            .unwrap_or(0);
        if current_status == "pending_activation" {
            return Err(CommerceServiceError::conflict(
                "team_subscription_pending_activation: the organization already has a paid subscription awaiting activation",
            ));
        }
        // Compare canonical instants, not text: `CAST(timestamptz AS TEXT)`
        // carries a short offset while command timestamps may be second-
        // precision UTC without one. Text ordering can misclassify the exact
        // expiry second and enter the fresh-grant branch for a live term.
        let still_running = match (
            crate::team_term::parse_team_term_timestamp(&current_expires_at),
            crate::team_term::parse_team_term_timestamp(&requested_at),
        ) {
            (Some(expires_at), Some(requested_at)) => expires_at > requested_at,
            _ => current_expires_at.as_str() > requested_at.as_str(),
        };
        // `extend_existing` on a term that already passed its grace deadline is
        // the operator restoration path: reuse the same subscription (and its
        // suspended seat ledger) instead of opening a parallel term. A fresh
        // grant without `extend_existing` still starts a new term.
        if still_running || command.extend_existing {
            if !command.extend_existing {
                return Err(CommerceServiceError::conflict(
                    "team_subscription_already_exists: the organization already has an active team subscription; extend it instead",
                ));
            }
            if current_plan_rank > 0 && current_plan_rank != plan.rank {
                return Err(CommerceServiceError::conflict(
                    "team_subscription_plan_mismatch: extending a team subscription keeps its current plan",
                ));
            }
            if current_seat_policy == "strict" && command.seats < current_seats_used {
                return Err(CommerceServiceError::conflict(
                    "seat_count_below_assigned: the new seat count is below the currently assigned seats",
                ));
            }
            action = "renew".to_owned();
            subscription_id = current_id;
            from_status = current_status;
            audit_action = "renew".to_owned();
        } else {
            // The sweep has not reached this row yet (or it is already
            // expired). Close it here so the new grant is the single current
            // subscription for the organization, and suspend any seat that is
            // still active on the closed term so retained capacity is never
            // presented as usable.
            sqlx::query(
                r#"
                UPDATE membership_subscription
                SET status = 'expired',
                    version = version + 1,
                    updated_at = CAST($1 AS TIMESTAMPTZ)
                WHERE id = $2
                  AND tenant_id = CAST($3 AS TEXT)
                  AND status IN ('active', 'grace_period')
                "#,
            )
            .bind(&requested_at)
            .bind(&current_id)
            .bind(tenant_id)
            .execute(&mut *tx)
            .await
            .map_err(|error| {
                store_error(
                    "failed to close expired team subscription before grant",
                    error,
                )
            })?;
            suspend_active_team_seats(&mut tx, std::slice::from_ref(&current_id), &requested_at)
                .await?;
        }
    }

    if action == "purchase" {
        owner_user_id = resolve_organization_owner_user_id(
            organization_directory,
            &tenant_text,
            &organization_id,
            command.subject.operator_id,
        )
        .await;
    }
    if owner_user_id <= 0 {
        owner_user_id = command.subject.operator_id;
    }

    let submit = SubmitMembershipPurchaseCommand {
        subject: AppMembershipSubject {
            tenant_id,
            organization_id: numeric_organization_id,
            user_id: owner_user_id,
        },
        package_id: command.package_id,
        order_uuid: grant_order_id.clone(),
        membership_uuid: subscription_id.clone(),
        order_no: order_no.clone(),
        idempotency_key: idempotency_key.clone(),
        requested_at: requested_at.clone(),
        action: action.clone(),
        seats: command.seats,
        organization_subject_id: Some(organization_id.clone()),
        // An operator grant is the same subscription a paid order would buy:
        // the package's own term and the standard paid lifecycle, only without
        // an order or payment.
        duration_override: None,
        grace_days_override: None,
        seats_explicit: true,
        team_term: if package.item.audience == "team" {
            Some(crate::team_term::MembershipTeamTermCapture {
                order_item_id: format!("admin-grant-line:{}", command.request_id),
                requested_at: requested_at.clone(),
                seat_unit_price_minor: package.seat_unit_price_minor,
                currency_code: package.currency_code.clone(),
                seat_floor: package.item.seat_min,
                seat_ceiling: package.item.seat_max,
                seat_credit_monthly_amount: package.seat_credit_monthly_amount,
                seat_credit_policy_version: package.seat_credit_policy_version.clone(),
                pricing_source: "admin_grant_catalog_capture".to_owned(),
            })
        } else {
            None
        },
    };
    reserve_membership_purchase(&mut tx, &submit).await?;
    let activated_at = current_timestamp_string();
    activate_membership_subscription_records(
        &mut tx,
        organization_directory,
        &subscription_id,
        &grant_order_id,
        tenant_id,
        owner_user_id,
        &order_no,
        &idempotency_key,
        &activated_at,
    )
    .await?;
    insert_admin_team_grant_change_log(
        &mut tx,
        &command,
        &organization_id,
        &subscription_id,
        owner_user_id,
        &audit_action,
        &from_status,
        package.item.duration_days,
        package.item.recurrence_cycle.as_deref(),
        &activated_at,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|error| store_error("failed to commit team subscription grant", error))?;

    // The grant is now durably active. Settle its first monthly team-Credit
    // obligation through the account-owned Token Bank port before returning:
    // the very next operator action is normally a seat allocation, which the
    // service-availability gate refuses while no usable Credits exist.
    settle_team_credit_obligation(
        pool,
        team_credit_lot_port,
        tenant_id,
        &subscription_id,
    )
    .await?;

    load_admin_team_subscription(pool, tenant_id, &organization_id)
        .await?
        .ok_or_else(|| {
            CommerceServiceError::not_found(
                "team_subscription_not_found: the granted subscription could not be reloaded",
            )
        })
}

/// Settles the team-Credit obligation of a just-granted subscription through
/// the account-owned Token Bank lot port when production composition wires it.
///
/// The grant transaction has already committed. A settlement failure is
/// recorded on the posting and retried by the lifecycle sweep; the grant is
/// idempotent by `requestId`, and the replay path re-runs this settlement, so
/// a retry recovers without creating a second subscription. Without a port the
/// periodic lifecycle sweep remains the only issuer (legacy/test wiring).
async fn settle_team_credit_obligation(
    pool: &PgPool,
    team_credit_lot_port: Option<&dyn AccountTokenBankLotPort>,
    tenant_id: i64,
    subscription_id: &str,
) -> AppMembershipResult<()> {
    let Some(account_port) = team_credit_lot_port else {
        return Ok(());
    };
    let now = current_timestamp_string();
    crate::team_credit::settle_team_credit_postings_for_subscription(
        pool,
        account_port,
        tenant_id,
        subscription_id,
        &now,
    )
    .await?;
    Ok(())
}

/// Expands an organization's running team subscription without an order.
///
/// This is the operator counterpart of the paid `add_seats` action: the
/// licensed pool grows and the added seats receive the same prorated
/// current-cycle team-Credit obligation the paid expansion records. There is no
/// order or payment row. `request_id` is the idempotency key; a replay returns
/// the already expanded subscription and re-settles its pending Credits.
async fn expand_admin_team_subscription_seats(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    team_credit_lot_port: Option<&dyn AccountTokenBankLotPort>,
    command: AdminExpandTeamSubscriptionSeatsCommand,
) -> AppMembershipResult<AdminTeamSubscriptionItem> {
    validate_admin_team_seat_expansion(&command)?;
    let tenant_id = command.subject.tenant_id;
    let tenant_text = tenant_id_text(tenant_id);
    let organization_id = command.organization_id.trim().to_owned();
    let request_id = command.request_id.trim().to_owned();
    let requested_at = command.requested_at.trim().to_owned();
    let numeric_organization_id = parse_membership_numeric_organization_scope(&organization_id);

    let organization = organization_directory
        .load_organization(&tenant_text, &organization_id)
        .await
        .map_err(|error| directory_error("load organization for team seat expansion", error))?
        .ok_or_else(|| {
            CommerceServiceError::not_found(
                "organization_not_found: the target organization does not exist in this tenant",
            )
        })?;
    if !organization.status.eq_ignore_ascii_case("active") {
        return Err(CommerceServiceError::conflict(
            "organization_inactive: the target organization is not active",
        ));
    }

    let mut tx = pool.begin().await.map_err(|error| {
        store_error(
            "failed to begin admin team seat expansion transaction",
            error,
        )
    })?;
    let lock_key =
        format!("membership-admin-seat-expansion:{tenant_id}:{organization_id}:{request_id}");
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(&lock_key)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to lock admin team seat expansion", error))?;

    let replayed = sqlx::query(
        r#"
        SELECT subscription_id, CAST(COALESCE(metadata, '{}'::jsonb) AS TEXT) AS metadata
        FROM membership_change_log
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND action = 'seat_purchase'
          AND reason = 'admin_team_seat_expansion'
          AND COALESCE(metadata ->> 'requestId', '') = $3
        ORDER BY created_at DESC, id DESC
        LIMIT 1
        "#,
    )
    .bind(tenant_id)
    .bind(&organization_id)
    .bind(&request_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| {
        store_error(
            "failed to inspect admin team seat expansion replay",
            error,
        )
    })?;
    if let Some(replayed) = replayed.as_ref() {
        let replayed_subscription_id = string_cell(replayed, "subscription_id");
        let metadata =
            serde_json::from_str::<serde_json::Value>(&string_cell(replayed, "metadata"))
                .unwrap_or(serde_json::Value::Null);
        if metadata.get("seats").and_then(serde_json::Value::as_i64) != Some(command.seats) {
            return Err(CommerceServiceError::conflict(
                "admin_seat_expansion_idempotency_conflict: the idempotency key was already used with a different seat count",
            ));
        }
        tx.rollback().await.map_err(|error| {
            store_error(
                "failed to rollback replayed admin team seat expansion",
                error,
            )
        })?;
        settle_team_credit_obligation(
            pool,
            team_credit_lot_port,
            tenant_id,
            &replayed_subscription_id,
        )
        .await?;
        return load_admin_team_subscription(pool, tenant_id, &organization_id)
            .await?
            .ok_or_else(|| {
                CommerceServiceError::not_found(
                    "team_subscription_not_found: the expanded subscription could not be reloaded",
                )
            });
    }

    let current_term = crate::team_term::load_current_team_term(
        &mut *tx,
        tenant_id,
        &organization_id,
        numeric_organization_id,
        &requested_at,
    )
    .await?
    .ok_or_else(|| {
        CommerceServiceError::conflict(
            "team_subscription_inactive: organization has no active team subscription for seat expansion",
        )
    })?;
    let Some(term) = current_term.term.as_ref() else {
        return Err(CommerceServiceError::conflict(
            "team_term_price_unavailable: the current team term has no immutable price snapshot",
        ));
    };

    // Lock the subscription row so concurrent seat mutations cannot both read
    // the same purchased-seat total. The term snapshot above is compared under
    // the lock to reject a stale race with a retryable conflict.
    let locked = sqlx::query(
        r#"
        SELECT CAST(seats_purchased AS BIGINT) AS seats_purchased,
               CAST(version AS BIGINT) AS version,
               CAST(owner_user_id AS TEXT) AS owner_user_id
        FROM membership_subscription
        WHERE id = $1
          AND tenant_id = CAST($2 AS TEXT)
          AND status = 'active'
        FOR UPDATE
        "#,
    )
    .bind(&current_term.subscription_id)
    .bind(tenant_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| store_error("failed to lock team subscription for seat expansion", error))?
    .ok_or_else(|| {
        CommerceServiceError::conflict(
            "team_subscription_inactive: organization has no active team subscription for seat expansion",
        )
    })?;
    let seats_purchased = integer_cell(&locked, "seats_purchased");
    let version = integer_cell(&locked, "version");
    if seats_purchased != current_term.seats_purchased
        || version != current_term.subscription_version
    {
        return Err(CommerceServiceError::conflict(
            "admin_seat_expansion_stale: the team subscription changed while expanding seats",
        ));
    }
    let new_total = seats_purchased.checked_add(command.seats).ok_or_else(|| {
        CommerceServiceError::conflict("team_subscription_seat_range: seat total overflows")
    })?;
    if new_total > term.seat_ceiling {
        return Err(CommerceServiceError::conflict(format!(
            "team_subscription_seat_range: seats must not exceed the team term ceiling {}",
            term.seat_ceiling
        )));
    }
    let owner_user_id = string_cell(&locked, "owner_user_id");

    crate::team_credit::ensure_team_credit_cycle_in_tx(
        &mut tx,
        tenant_id,
        &current_term.subscription_id,
        &requested_at,
        true,
    )
    .await?;
    let updated = sqlx::query(
        r#"
        UPDATE membership_subscription
        SET seats_purchased = seats_purchased + $1,
            version = version + 1,
            updated_at = CAST($2 AS TIMESTAMPTZ)
        WHERE id = $3
          AND tenant_id = CAST($4 AS TEXT)
          AND status = 'active'
          AND version = $5
        "#,
    )
    .bind(command.seats)
    .bind(&requested_at)
    .bind(&current_term.subscription_id)
    .bind(tenant_id)
    .bind(version)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to expand membership subscription seats", error))?;
    if updated.rows_affected() != 1 {
        return Err(CommerceServiceError::conflict(
            "admin_seat_expansion_stale: the team subscription changed while expanding seats",
        ));
    }

    let admin_order_id = format!("admin-seat-expansion:{request_id}");
    crate::team_credit::record_team_expansion_credit_in_tx(
        &mut tx,
        tenant_id,
        &current_term.subscription_id,
        &admin_order_id,
        &current_term.period_id,
        term.version,
        &requested_at,
        &current_term.period_ends_at,
        command.seats,
        &requested_at,
    )
    .await?;

    insert_admin_team_seat_expansion_change_log(
        &mut tx,
        &command,
        &organization_id,
        &current_term.subscription_id,
        &owner_user_id,
        seats_purchased,
        new_total,
        &requested_at,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|error| store_error("failed to commit admin team seat expansion", error))?;

    settle_team_credit_obligation(
        pool,
        team_credit_lot_port,
        tenant_id,
        &current_term.subscription_id,
    )
    .await?;

    load_admin_team_subscription(pool, tenant_id, &organization_id)
        .await?
        .ok_or_else(|| {
            CommerceServiceError::not_found(
                "team_subscription_not_found: the expanded subscription could not be reloaded",
            )
        })
}

#[allow(clippy::too_many_arguments)]
async fn insert_admin_team_seat_expansion_change_log(
    tx: &mut Transaction<'_, Postgres>,
    command: &AdminExpandTeamSubscriptionSeatsCommand,
    organization_id: &str,
    subscription_id: &str,
    owner_user_id: &str,
    previous_seats: i64,
    total_seats: i64,
    created_at: &str,
) -> AppMembershipResult<()> {
    let metadata = serde_json::json!({
        "mode": "admin_team_seat_expansion",
        "seats": command.seats,
        "previousSeats": previous_seats,
        "totalSeats": total_seats,
        "requestId": command.request_id.trim(),
        "organizationId": organization_id.trim(),
        "operatorNote": command.reason.as_deref().unwrap_or("").trim(),
    });
    sqlx::query(
        r#"
        INSERT INTO membership_change_log
            (id, uuid, tenant_id, organization_id, subscription_id, user_id, action,
             from_status, to_status, from_plan_id, operator_id, operator_type, reason,
             metadata, created_at)
        VALUES
            ($1, $2, CAST($3 AS TEXT), $4, $5, $6, 'seat_purchase', NULL, NULL, NULL,
             $7, 'user', 'admin_team_seat_expansion', $8::JSONB, CAST($9 AS TIMESTAMPTZ))
        "#,
    )
    .bind(crate::entity_id::next_snowflake_i64())
    .bind(sdkwork_utils_rust::uuid())
    .bind(command.subject.tenant_id.to_string())
    .bind(organization_id.trim())
    .bind(subscription_id)
    .bind(owner_user_id)
    .bind(command.subject.operator_id.to_string())
    .bind(metadata.to_string())
    .bind(created_at)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to insert admin team seat expansion audit", error))?;
    Ok(())
}

fn validate_admin_team_seat_expansion(
    command: &AdminExpandTeamSubscriptionSeatsCommand,
) -> AppMembershipResult<()> {
    if command.organization_id.trim().is_empty() {
        return Err(CommerceServiceError::validation(
            "team_seat_expansion_organization_required: organization id is required",
        ));
    }
    if !(1..=10_000).contains(&command.seats) {
        return Err(CommerceServiceError::validation(
            "team_subscription_seat_range: seats to add must be between 1 and 10000",
        ));
    }
    let request_id = command.request_id.trim();
    if request_id.is_empty() || request_id.len() > 128 {
        return Err(CommerceServiceError::validation(
            "team_seat_expansion_request_id_invalid: requestId is required and must be at most 128 characters",
        ));
    }
    if request_id.chars().any(char::is_whitespace) {
        return Err(CommerceServiceError::validation(
            "team_seat_expansion_request_id_invalid: requestId must not contain whitespace",
        ));
    }
    if let Some(reason) = command.reason.as_deref() {
        if reason.trim().chars().count() > 200 {
            return Err(CommerceServiceError::validation(
                "team_seat_expansion_reason_too_long: the operator note must be at most 200 characters",
            ));
        }
    }
    Ok(())
}

fn validate_admin_team_grant(
    command: &AdminGrantTeamSubscriptionCommand,
) -> AppMembershipResult<()> {
    if command.organization_id.trim().is_empty() {
        return Err(CommerceServiceError::validation(
            "team_subscription_grant_organization_required: organization id is required",
        ));
    }
    if command.package_id <= 0 {
        return Err(CommerceServiceError::validation(
            "team_subscription_grant_package_required: a team package is required",
        ));
    }
    if !(1..=10_000).contains(&command.seats) {
        return Err(CommerceServiceError::validation(
            "team_subscription_grant_seats_invalid: seats must be between 1 and 10000",
        ));
    }
    let request_id = command.request_id.trim();
    if request_id.is_empty() || request_id.len() > 128 {
        return Err(CommerceServiceError::validation(
            "team_subscription_grant_request_id_invalid: requestId is required and must be at most 128 characters",
        ));
    }
    if request_id.chars().any(char::is_whitespace) {
        return Err(CommerceServiceError::validation(
            "team_subscription_grant_request_id_invalid: requestId must not contain whitespace",
        ));
    }
    if let Some(reason) = command.reason.as_deref() {
        if reason.trim().chars().count() > 200 {
            return Err(CommerceServiceError::validation(
                "team_subscription_grant_reason_too_long: the grant note must be at most 200 characters",
            ));
        }
    }
    Ok(())
}

/// Resolves the organization owner as the grant beneficiary.
///
/// A trial must belong to the customer, not to the platform operator who
/// opened it: the subscription owner holds the seat pool and the credit
/// account. IAM owns the role vocabulary, so the owner fact comes from the IAM
/// directory port; when it cannot be resolved the operator becomes the owner so
/// provisioning never fails for a directory read.
async fn resolve_organization_owner_user_id(
    organization_directory: &dyn IamOrganizationDirectory,
    tenant_id: &str,
    organization_id: &str,
    fallback_user_id: i64,
) -> i64 {
    match organization_directory
        .load_organization_owner_user_id(tenant_id, organization_id)
        .await
    {
        Ok(Some(user_id)) => user_id
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|user_id| *user_id > 0)
            .unwrap_or(fallback_user_id),
        _ => fallback_user_id,
    }
}

fn parse_membership_numeric_organization_scope(value: &str) -> i64 {
    // The verified organization subject may be a string-plane IAM id
    // (`iamorg-<uuid>`). Project it through the canonical organization scope
    // mapping instead of parsing the raw text: a raw parse silently turns every
    // enterprise organization into the tenant sentinel `0`, which loses the
    // organization scope of the grant and its audit row.
    sdkwork_utils_rust::organization_scope_id(Some(value))
        .and_then(|mapped| i64::try_from(mapped).ok())
        .unwrap_or(0)
        .max(0)
}

/// The organization text a membership row keys `organization_id`/`subject_id` on.
///
/// Team rows carry the raw IAM organization subject (`iamorg-<uuid>`); personal
/// rows carry the numeric scope. Prefer the verified raw subject when the
/// caller has it and fall back to the numeric scope for personal/legacy rows.
fn membership_organization_subject_text(
    organization_subject_id: Option<&str>,
    organization_scope: i64,
) -> String {
    organization_subject_id
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| organization_scope.to_string())
}

fn organization_subject_matches_scope(candidate: &str, organization_scope: i64) -> bool {
    organization_scope > 0
        && sdkwork_utils_rust::organization_scope_id(Some(candidate.trim()))
            == u64::try_from(organization_scope).ok()
}

/// Resolve the raw IAM organization subject (`iamorg-<uuid>` or a legacy
/// numeric id) whose canonical numeric scope equals `organization_scope`.
///
/// Runtime adapters such as the Cloud Router gateway hold only the numeric
/// scope from their membership projection, while membership-owned team rows
/// key on the verified raw IAM subject. This read lets a trusted adapter find
/// the raw subject without guessing or inverting the one-way projection.
pub async fn resolve_team_organization_subject_by_scope(
    pool: &PgPool,
    tenant_id: i64,
    organization_scope: i64,
) -> AppMembershipResult<Option<String>> {
    if tenant_id <= 0 || organization_scope <= 0 {
        return Ok(None);
    }
    let candidates: Vec<String> = sqlx::query_scalar(
        r#"
        SELECT DISTINCT COALESCE(NULLIF(ms.subject_id, ''), ms.organization_id)
        FROM membership_subscription ms
        WHERE ms.tenant_id = CAST($1 AS TEXT)
          AND ms.subject_type = 'organization'
          AND ms.organization_binding_status = 'bound'
          AND COALESCE(NULLIF(ms.subject_id, ''), ms.organization_id) <> ''
        ORDER BY 1
        "#,
    )
    .bind(tenant_id)
    .fetch_all(pool)
    .await
    .map_err(|error| {
        store_error(
            "failed to resolve team organization subject by scope",
            error,
        )
    })?;
    Ok(candidates
        .into_iter()
        .find(|candidate| organization_subject_matches_scope(candidate, organization_scope)))
}

/// Writes the operator grant to the subscription change log.
///
/// `action` is `activate` for a new term and `renew` for an extension, both of
/// which the change-log CHECK constraint already allows. The operator note is
/// kept in metadata so the `reason` column stays a stable machine marker.
#[allow(clippy::too_many_arguments)]
async fn insert_admin_team_grant_change_log(
    tx: &mut Transaction<'_, Postgres>,
    command: &AdminGrantTeamSubscriptionCommand,
    organization_id: &str,
    subscription_id: &str,
    owner_user_id: i64,
    action: &str,
    from_status: &str,
    duration_days: i64,
    recurrence_cycle: Option<&str>,
    created_at: &str,
) -> AppMembershipResult<()> {
    let metadata = serde_json::json!({
        "mode": "admin_team_grant",
        "seats": command.seats,
        "durationDays": duration_days,
        "recurrenceCycle": recurrence_cycle.unwrap_or(""),
        "packageId": command.package_id,
        "requestId": command.request_id.trim(),
        "organizationId": organization_id,
        "grantNote": command.reason.as_deref().unwrap_or("").trim(),
    });
    let tenant_text = command.subject.tenant_id.to_string();
    // Team audit rows are read by the raw organization subject the team
    // surface carries (`iamorg-<uuid>`). The numeric projection is a separate
    // scope-plane identifier and must never replace it in this row.
    let organization_text = organization_id.trim().to_owned();
    let owner_text = owner_user_id.to_string();
    let operator_text = command.subject.operator_id.to_string();
    sqlx::query(
        r#"
        INSERT INTO membership_change_log
            (id, uuid, tenant_id, organization_id, subscription_id, user_id, action,
             from_status, to_status, from_plan_id, operator_id, operator_type, reason,
             metadata, created_at)
        VALUES
            ($1, $2, CAST($3 AS TEXT), $4, $5, $6, $7, $8, 'active', NULL, $9, 'user',
             'admin_team_subscription_grant', $10::JSONB, CAST($11 AS TIMESTAMPTZ))
        "#,
    )
    .bind(crate::entity_id::next_snowflake_i64())
    .bind(sdkwork_utils_rust::uuid())
    .bind(&tenant_text)
    .bind(&organization_text)
    .bind(subscription_id)
    .bind(&owner_text)
    .bind(action)
    .bind(from_status)
    .bind(&operator_text)
    .bind(metadata.to_string())
    .bind(created_at)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to insert team subscription grant audit", error))?;
    Ok(())
}

/// App-surface variant of [`allocate_admin_team_seats`].
///
/// The organization comes from the authenticated organization-scoped principal,
/// so a team owner can fill their own seat pool without naming the organization.
async fn allocate_team_seats(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: AllocateTeamSeatsCommand,
) -> AppMembershipResult<Vec<TeamSeatAssignment>> {
    let granted = allocate_seats_for_scope(
        pool,
        organization_directory,
        service_availability,
        command.scope,
        &command.requested_at,
    )
    .await?;
    Ok(granted
        .into_iter()
        .map(|(assignment, _display_name)| assignment)
        .collect())
}

/// Shared seat-allocation core: fills free seats from the IAM roster.
///
/// Returns the granted assignments paired with the roster display name captured
/// at allocation time.
async fn allocate_seats_for_scope(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    scope: AppMembershipTeamScope,
    requested_at: &str,
) -> AppMembershipResult<Vec<(TeamSeatAssignment, Option<String>)>> {
    ensure_bound_team_scope(pool, &scope).await?;
    require_full_organization_team_seat_scope(
        organization_directory,
        &scope,
        organization_capability::TEAM_SEAT_MANAGE,
    )
    .await?;

    let subscription = load_team_subscription_row(pool, &scope.tenant_id, &scope.organization_id)
        .await?
        .ok_or_else(|| {
            CommerceServiceError::conflict(
                "team_subscription_inactive: organization has no active team subscription",
            )
        })?;
    if !matches!(
        subscription.status.as_str(),
        "active" | "pending_activation" | "grace_period"
    ) {
        return Err(CommerceServiceError::conflict(
            "team_subscription_inactive: team subscription is not active",
        ));
    }

    let free_seats = (subscription.seats_purchased - subscription.seats_used).max(0);
    if free_seats == 0 {
        return Ok(Vec::new());
    }

    // Members already holding a seat are skipped instead of relearned from the
    // directory: the seat table is the authoritative ledger of who is licensed.
    let assigned_user_ids: std::collections::HashSet<String> = sqlx::query_scalar::<_, String>(
        r#"
        SELECT user_id
        FROM membership_seat_assignment
        WHERE tenant_id = CAST($1 AS TEXT)
          AND subscription_id = $2
          AND state IN ('active', 'suspended')
        "#,
    )
    .bind(&scope.tenant_id)
    .bind(&subscription.subscription_id)
    .fetch_all(pool)
    .await
    .map_err(|error| store_error("failed to load active seat holders", error))?
    .into_iter()
    .collect();

    // Collect candidates first so the subscription owner can be seated
    // before the roster order spends the free pool (the directory returns
    // members alphabetically, which would otherwise starve the buyer).
    let mut candidates: Vec<(String, Option<String>)> = Vec::new();
    let mut offset: i64 = 0;
    const PAGE_LIMIT: i64 = 200;
    loop {
        let members = organization_directory
            .list_active_members(
                &scope.tenant_id,
                &scope.organization_id,
                sqlx_iam_member_query(offset, PAGE_LIMIT),
            )
            .await
            .map_err(|error| {
                directory_error(
                    "failed to list active organization members for seat allocation",
                    error,
                )
            })?;
        if members.is_empty() {
            break;
        }
        let page_len = members.len();
        for member in members {
            if !assigned_user_ids.contains(&member.user_id) {
                candidates.push((member.user_id, member.display_name));
            }
        }
        if page_len < PAGE_LIMIT as usize {
            break;
        }
        offset += PAGE_LIMIT;
    }
    let owner_user_id = subscription.owner_user_id.clone();
    candidates.sort_by(|a, b| {
        let a_owner = a.0 == owner_user_id;
        let b_owner = b.0 == owner_user_id;
        b_owner.cmp(&a_owner)
    });
    if !candidates.is_empty() {
        // An explicit allocate command must report the typed conflict instead
        // of the per-member loop below swallowing it as a skippable refusal.
        let availability = resolve_enterprise_service_availability(
            service_availability,
            &scope.tenant_id,
            &scope.organization_id,
        )
        .await;
        ensure_enterprise_service_available(&availability)?;
    }

    let mut remaining = free_seats;
    let mut granted = Vec::new();
    for (user_id, display_name) in candidates {
        if remaining == 0 {
            break;
        }
        // One member departing between the roster read and the assignment
        // must not abort the whole allocation: skip per-member conflicts
        // and validation refusals, propagate infrastructure failures.
        match assign_team_seat(
            pool,
            organization_directory,
            service_availability,
            AssignTeamSeatCommand {
                scope: scope.clone(),
                target_user_id: user_id,
                requested_at: requested_at.to_owned(),
            },
        )
        .await
        {
            Ok(assigned) => {
                remaining -= 1;
                granted.push((assigned, display_name));
            }
            Err(error)
                if error
                    .message()
                    .starts_with("enterprise_service_unavailable:") =>
            {
                return Err(error);
            }
            Err(error)
                if matches!(
                    error.kind(),
                    sdkwork_contract_service::CommerceServiceErrorKind::Conflict
                        | sdkwork_contract_service::CommerceServiceErrorKind::Validation
                ) =>
            {
                continue;
            }
            Err(error) => return Err(error),
        }
    }

    Ok(granted)
}

/// Builds the IAM directory member page query used by seat allocation.
fn sqlx_iam_member_query(offset: i64, limit: i64) -> IamOrganizationMemberQuery {
    IamOrganizationMemberQuery {
        q: None,
        offset,
        limit,
    }
}

/// Projects an admin subject plus an explicit organization id onto the app
/// team scope the seat operations already implement.
///
/// The operator is the acting principal: IAM evaluates `TEAM_SEAT_MANAGE` for
/// that operator inside `organization_id`, so an operator without the
/// capability is refused exactly as on the app surface.
pub(crate) fn admin_team_scope(
    subject: &AdminMembershipSubject,
    organization_id: &str,
) -> AppMembershipResult<AppMembershipTeamScope> {
    let organization_id = organization_id.trim();
    if organization_id.is_empty() {
        return Err(CommerceServiceError::validation(
            "team_subscription_inactive: organization id is required",
        ));
    }
    Ok(AppMembershipTeamScope {
        tenant_id: tenant_id_text(subject.tenant_id),
        organization_id: organization_id.to_owned(),
        user_id: subject.operator_id.to_string(),
    })
}

async fn update_team_seat_policy(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: UpdateTeamSeatPolicyCommand,
) -> AppMembershipResult<TeamSubscriptionOverview> {
    let scope = command.scope;
    let seat_policy = command.seat_policy.trim().to_ascii_lowercase();
    validate_membership_seat_policy_update(&seat_policy)?;
    ensure_bound_team_scope(pool, &scope).await?;
    require_full_organization_team_seat_scope(
        organization_directory,
        &scope,
        organization_capability::TEAM_SEAT_MANAGE,
    )
    .await?;
    let service_availability_decision = if command.auto_assign_seat {
        Some(
            resolve_enterprise_service_availability(
                service_availability,
                &scope.tenant_id,
                &scope.organization_id,
            )
            .await,
        )
    } else {
        None
    };

    let mut tx = pool
        .begin()
        .await
        .map_err(|error| store_error("failed to begin team seat policy transaction", error))?;

    let subscription =
        load_team_subscription_row(&mut *tx, &scope.tenant_id, &scope.organization_id).await?;
    let Some(subscription) = subscription else {
        return Err(CommerceServiceError::conflict(
            "team_subscription_inactive: organization has no active team subscription",
        ));
    };

    let lock_key = stable_membership_i64_id(&format!(
        "membership-team-seat:{}",
        subscription.subscription_id
    ));
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(lock_key)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to lock team seat policy", error))?;

    let locked = sqlx::query(
        r#"
        SELECT CAST(COALESCE(seats_purchased, 0) AS INTEGER) AS seats_purchased,
               CAST(COALESCE(seats_used, 0) AS INTEGER) AS seats_used,
               seat_policy
        FROM membership_subscription
        WHERE id = $1
          AND tenant_id = CAST($2 AS TEXT)
        FOR UPDATE
        "#,
    )
    .bind(&subscription.subscription_id)
    .bind(&scope.tenant_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| store_error("failed to lock team subscription policy row", error))?;
    let Some(locked) = locked else {
        return Err(CommerceServiceError::conflict(
            "team_subscription_inactive: organization has no active team subscription",
        ));
    };
    let seats_purchased = integer_cell(&locked, "seats_purchased").max(0);
    let seats_used = integer_cell(&locked, "seats_used").max(0);
    let from_policy = string_cell(&locked, "seat_policy");
    if seat_policy == "strict" && seats_used > seats_purchased {
        return Err(CommerceServiceError::conflict(
            "seat_capacity_exceeded: seats_used exceeds seats_purchased while switching to strict",
        ));
    }
    if let Some(availability) = service_availability_decision.as_ref() {
        if seats_used < seats_purchased {
            // Enabling auto-assign is a policy update that requests immediate
            // new occupancy. Refuse it before mutating when account service is
            // unavailable; no free seat means no new occupancy to gate.
            ensure_enterprise_service_available(availability)?;
        }
    }

    sqlx::query(
        r#"
        UPDATE membership_subscription
        SET seat_policy = $1,
            auto_assign_seat = $2,
            version = version + 1,
            updated_at = CAST($3 AS TIMESTAMPTZ)
        WHERE id = $4
          AND tenant_id = CAST($5 AS TEXT)
        "#,
    )
    .bind(&seat_policy)
    .bind(i32::from(command.auto_assign_seat))
    .bind(&command.requested_at)
    .bind(&subscription.subscription_id)
    .bind(&scope.tenant_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to update team seat policy", error))?;

    insert_seat_change_log(
        &mut tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription.subscription_id,
        "",
        &scope.user_id,
        "seat_policy",
        "seat_policy",
        serde_json::json!({
            "fromSeatPolicy": from_policy,
            "seatPolicy": seat_policy,
            "autoAssignSeat": command.auto_assign_seat,
        }),
        &command.requested_at,
    )
    .await?;

    tx.commit()
        .await
        .map_err(|error| store_error("failed to commit team seat policy", error))?;

    // Enabling auto-assign takes effect immediately: fill free seats from
    // the roster (owner first) instead of leaving the flag stored-only.
    // Best-effort after commit — a manual allocate converges the same way.
    if command.auto_assign_seat {
        let _ = allocate_seats_for_scope(
            pool,
            organization_directory,
            service_availability,
            scope.clone(),
            &command.requested_at,
        )
        .await;
    }

    load_team_subscription(
        pool,
        service_availability,
        TeamSubscriptionQuery {
            scope: AppMembershipTeamScope {
                tenant_id: scope.tenant_id,
                organization_id: scope.organization_id,
                user_id: scope.user_id,
            },
        },
    )
    .await
}

/// Locates the team subscription a reconciliation sweep may run against.
///
/// Only an `active` or `grace_period` subscription is reconcilable: a
/// `pending_activation` subscription has not started, so a member-removal sweep
/// must report `team_subscription_inactive` instead of revoking seat rows for a
/// subscription that never became effective.
const LOAD_RECONCILABLE_TEAM_SUBSCRIPTION_ROW: &str = r#"
SELECT
    ms.id AS subscription_id,
    CAST(COALESCE(ms.seats_purchased, 0) AS INTEGER) AS seats_purchased,
    CAST(COALESCE(ms.seats_used, 0) AS INTEGER) AS seats_used
FROM membership_subscription ms
WHERE ms.tenant_id = CAST($1 AS TEXT)
  AND ms.subject_type = 'organization'
  AND ms.subject_id = CAST($2 AS TEXT)
  AND ms.organization_binding_status = 'bound'
  AND ms.status IN ('active', 'grace_period')
ORDER BY ms.expires_at DESC, ms.created_at DESC, ms.id DESC
LIMIT 1
"#;

/// Pure member-removal selector kept as a unit-tested helper: a seat is stale
/// exactly when IAM no longer reports the assigned user as an active member.
#[allow(dead_code)]
fn departed_seat_assignments(
    assignments: &[(String, String)],
    active_member_ids: &[String],
) -> Vec<(String, String)> {
    let active: HashSet<&str> = active_member_ids.iter().map(String::as_str).collect();
    assignments
        .iter()
        .filter(|(_, user_id)| !active.contains(user_id.as_str()))
        .cloned()
        .collect()
}

/// Comprehensive, idempotent organization seat reconciliation.
///
/// Authorizes through IAM, then inside one transaction serialized by the
/// per-subscription advisory lock validates every active source claim against
/// the IAM directory snapshot (through the injected port, never IAM tables):
/// claims of removed/inactive members, blacklisted members, deleted policies
/// or lost department coverage are closed with a recorded reason; occupied
/// grants with no remaining source are revoked; then every auto policy is
/// evaluated deepest-department-first in the deterministic candidate order up
/// to `seats_purchased`. Login claims are retained but never created without
/// the explicit [`crate::team_seat_claims::trigger_team_seat_login`].
///
/// `seats_used` is recounted from the ledger, so a repeat call writes no
/// grant/claim and reports `revoked_count = 0`.
async fn reconcile_team_seats(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: ReconcileTeamSeatsCommand,
) -> AppMembershipResult<TeamSeatReconciliation> {
    let scope = command.scope;
    ensure_bound_team_scope(pool, &scope).await?;
    require_full_organization_team_seat_scope(
        organization_directory,
        &scope,
        organization_capability::TEAM_SEAT_MANAGE,
    )
    .await?;
    let service_availability_decision = resolve_enterprise_service_availability(
        service_availability,
        &scope.tenant_id,
        &scope.organization_id,
    )
    .await;

    let mut tx = pool.begin().await.map_err(|error| {
        store_error(
            "failed to begin team seat reconciliation transaction",
            error,
        )
    })?;

    // Reconcile resolves the active/grace team subscription by the
    // organization's IAM scope; a suspended/expired subscription is not
    // reconcilable, so an organization without an active term answers
    // `team_subscription_inactive`.
    let subscription = sqlx::query(LOAD_RECONCILABLE_TEAM_SUBSCRIPTION_ROW)
        .bind(&scope.tenant_id)
        .bind(&scope.organization_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| {
            store_error(
                "failed to load team subscription for seat reconciliation",
                error,
            )
        })?;
    let Some(subscription) = subscription else {
        return Err(CommerceServiceError::conflict(
            "team_subscription_inactive: organization has no active team subscription",
        ));
    };
    let subscription_id = string_cell(&subscription, "subscription_id");

    // One transaction serialized by the same per-subscription advisory lock the
    // assign/revoke/policy paths use: capacity checks and ledger writes cannot
    // interleave with another seat mutation of this subscription.
    let lock_key = stable_membership_i64_id(&format!("membership-team-seat:{subscription_id}"));
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(lock_key)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to lock team seat reconciliation", error))?;

    // Comprehensive idempotent reconcile: validate every active claim against
    // the IAM directory snapshot (active member, covered department), revoke
    // grants with no remaining source, retain LOGIN claims (never create new
    // LOGIN grants without a trigger), then allocate covered members under
    // every AUTO policy in deterministic order up to seats_purchased. The
    // evaluator recounts seats_used from the ledger; a repeat call writes no
    // grant/claim and reports revokedCount = 0.
    let outcome = crate::team_seat_claims::evaluate_team_seat_subscription(
        &mut tx,
        organization_directory,
        &scope,
        &subscription_id,
        &command.requested_at,
        &scope.user_id,
        true,
        Some(&service_availability_decision),
    )
    .await?;

    tx.commit()
        .await
        .map_err(|error| store_error("failed to commit team seat reconciliation", error))?;

    Ok(TeamSeatReconciliation {
        revoked_count: outcome.grant_revoked,
        seats_used: outcome.seats_used,
        seats_purchased: outcome.seats_purchased,
    })
}

/// 权益额度消耗限额解析：coupon 政策按日/总双限；plan 发放与订阅期充值发放按
/// granted_quantity 为总额度（日限同总额度，检查天然不阻塞，即无独立日限）。
fn resolve_consumption_limits(
    grant_policy: &str,
    granted_quantity: i64,
) -> AppMembershipResult<(i64, i64)> {
    let is_coupon_policy = serde_json::from_str::<serde_json::Value>(grant_policy)
        .ok()
        .and_then(|value| {
            value
                .get("kind")
                .and_then(|kind| kind.as_str())
                .map(str::to_owned)
        })
        .as_deref()
        == Some("coupon_subscription_quota");
    if is_coupon_policy {
        let policy = parse_coupon_subscription_quota_policy(grant_policy)?;
        Ok((policy.daily_quota, policy.total_quota.min(granted_quantity)))
    } else {
        Ok((granted_quantity, granted_quantity))
    }
}

/// 订阅期权益额度充值：向当前有效订阅的权益账户（ai_quota）追加额度。
/// 幂等：同一 idempotency_key 重放返回既有结果；追加额度有效期不超出订阅到期日。
fn paid_recharge_fulfillment_command(
    command: &RechargeSubscriptionQuotaCommand,
) -> FulfillPaidMembershipPurchaseCommand {
    FulfillPaidMembershipPurchaseCommand {
        subject: command.subject,
        package_id: 0,
        order_id: command.order_id.clone(),
        membership_id: String::new(),
        order_no: command.request_no.clone(),
        request_no: command.request_no.clone(),
        idempotency_key: command.idempotency_key.clone(),
        paid_at: command.requested_at.clone(),
        action: "recharge".to_owned(),
        seats: 1,
        organization_subject_id: None,
        paid_amount: command.paid_amount,
        currency_code: command.currency_code.clone(),
        team_term: None,
        seat_expansion_quote: None,
    }
}

async fn recharge_subscription_quota(
    pool: &PgPool,
    command: RechargeSubscriptionQuotaCommand,
) -> AppMembershipResult<SubscriptionQuotaRechargeOutcome> {
    if command.subject.tenant_id <= 0
        || command.subject.user_id <= 0
        || command.quantity <= 0
        || command.order_id.trim().is_empty()
        || command.request_no.trim().is_empty()
        || command.idempotency_key.trim().is_empty()
        || command.idempotency_key.len() > 160
    {
        return Err(CommerceServiceError::validation(
            "subscription quota recharge command is invalid",
        ));
    }
    let grant_id = format!(
        "quota-recharge-{}-{}-{}",
        command.subject.tenant_id,
        command.subject.user_id,
        command.idempotency_key.trim()
    );
    let mut tx = pool.begin().await.map_err(|error| {
        store_error(
            "failed to begin subscription quota recharge transaction",
            error,
        )
    })?;
    let lock_key = stable_membership_i64_id(&format!(
        "membership-paid-fulfillment:{}:{}:{}",
        command.subject.tenant_id, command.subject.organization_id, command.subject.user_id
    ));
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(lock_key)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to lock subscription quota recharge", error))?;

    // 幂等重放：同一充值订单已入账
    if let Some(row) = sqlx::query(
        r#"
        SELECT g.source_id, CAST(g.granted_quantity AS BIGINT) AS granted_quantity,
               a.balance, CAST(a.expires_at AS TEXT) AS account_expires_at,
               d.benefit_code
        FROM membership_entitlement_grant g
        JOIN membership_entitlement_account a
          ON a.tenant_id = g.tenant_id AND a.subject_type = g.subject_type
         AND a.subject_id = g.subject_id AND a.benefit_id = g.benefit_id
        JOIN membership_benefit_definition d ON d.tenant_id = g.tenant_id AND d.id = g.benefit_id
        WHERE g.id = $1
          AND g.tenant_id = CAST($2 AS TEXT)
          AND g.subject_type = 'user'
          AND g.subject_id = CAST($3 AS TEXT)
          AND g.source_type = 'membership_quota_recharge'
        LIMIT 1
        "#,
    )
    .bind(&grant_id)
    .bind(command.subject.tenant_id)
    .bind(command.subject.user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| store_error("failed to load quota recharge replay", error))?
    {
        let recharged_quantity = integer_cell(&row, "granted_quantity").max(0);
        if recharged_quantity != command.quantity {
            return Err(CommerceServiceError::conflict(
                "idempotency key was already used with a different recharge quantity",
            ));
        }
        let outcome = SubscriptionQuotaRechargeOutcome {
            accepted: true,
            replayed: true,
            subscription_id: string_cell(&row, "source_id"),
            benefit_code: string_cell(&row, "benefit_code"),
            recharged_quantity,
            balance_after: parse_points_amount(&string_cell(&row, "balance")).max(0),
            expires_at: string_cell(&row, "account_expires_at"),
        };
        record_fulfillment_snapshot(
            &mut tx,
            &paid_recharge_fulfillment_command(&command),
            Some(&outcome.subscription_id),
            None,
            vec![grant_id.clone()],
            None,
        )
        .await?;
        tx.commit().await.map_err(|error| {
            store_error("failed to commit quota recharge replay transaction", error)
        })?;
        return Ok(outcome);
    }

    // 仅对当前有效订阅开放充值（status='active' 且未到期）
    let membership =
        load_current_membership_for_validation(&mut *tx, command.subject, None, None).await?;
    let Some(membership) = membership else {
        return Err(CommerceServiceError::conflict(
            "membership quota recharge requires an active membership subscription",
        ));
    };
    if membership.rank <= 0
        || membership.status != "active"
        || membership_expired(&membership.expires_at)
    {
        return Err(CommerceServiceError::conflict(
            "membership quota recharge requires an active membership subscription",
        ));
    }
    let subscription_id = membership.membership_id;

    // 定位可充值权益账户（ai_quota）
    let account_row = sqlx::query(
        r#"
        SELECT a.id AS account_id, a.benefit_id, a.balance,
               CAST(a.expires_at AS TEXT) AS account_expires_at,
               d.benefit_code
        FROM membership_entitlement_account a
        JOIN membership_benefit_definition d ON d.tenant_id = a.tenant_id AND d.id = a.benefit_id
        WHERE a.tenant_id = CAST($1 AS TEXT)
          AND a.organization_id = CAST($2 AS TEXT)
          AND a.subject_type = 'user'
          AND a.subject_id = CAST($3 AS TEXT)
          AND a.status = 'active'
          AND d.benefit_code = 'ai_quota'
        LIMIT 1
        FOR UPDATE OF a
        "#,
    )
    .bind(command.subject.tenant_id)
    .bind(command.subject.organization_id)
    .bind(command.subject.user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| store_error("failed to load rechargeable entitlement account", error))?;
    let Some(account_row) = account_row else {
        return Err(CommerceServiceError::conflict(
            "membership quota recharge requires an active ai_quota entitlement",
        ));
    };
    let account_id = string_cell(&account_row, "account_id");
    let benefit_id = string_cell(&account_row, "benefit_id");
    let account_expires_at = string_cell(&account_row, "account_expires_at");
    let balance_after = parse_points_amount(&string_cell(&account_row, "balance"))
        .max(0)
        .checked_add(command.quantity)
        .ok_or_else(|| {
            CommerceServiceError::validation(
                "subscription quota recharge exceeds the supported range",
            )
        })?;
    // 追加额度有效期不超出订阅到期日（账户到期时间一并顺延到订阅到期日）
    let grant_expires_at = if account_expires_at.as_str() < membership.expires_at.as_str() {
        membership.expires_at.clone()
    } else {
        account_expires_at.clone()
    };
    let grant_policy = serde_json::json!({
        "kind": "quota_recharge",
        "orderId": command.order_id.trim(),
        "quantity": command.quantity,
    })
    .to_string();
    let now = current_timestamp_string();
    let grant_no = sdkwork_utils_rust::uuid();
    sqlx::query(
        r#"
        INSERT INTO membership_entitlement_grant
            (id, uuid, tenant_id, organization_id, grant_no, benefit_id, subject_type,
             subject_id, source_type, source_id, grant_policy, granted_quantity, status,
             starts_at, expires_at, request_no, idempotency_key, created_at, updated_at)
        VALUES
            ($1, $2, $3, $4, $5, $6, 'user', $7, 'membership_quota_recharge', $8, $9,
             CAST($10 AS TEXT), 'active', $11::timestamptz, $12::timestamptz, $13, $14, $15::timestamptz, $15::timestamptz)
        "#,
    )
    .bind(&grant_id)
    .bind(sdkwork_utils_rust::uuid())
    .bind(command.subject.tenant_id)
    .bind(command.subject.organization_id)
    .bind(&grant_no)
    .bind(&benefit_id)
    .bind(command.subject.user_id)
    .bind(&subscription_id)
    .bind(&grant_policy)
    .bind(command.quantity)
    .bind(&command.requested_at)
    .bind(&grant_expires_at)
    .bind(command.request_no.trim())
    .bind(command.idempotency_key.trim())
    .bind(&now)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to insert quota recharge grant", error))?;

    sqlx::query(
        r#"
        UPDATE membership_entitlement_account
        SET total_granted = CAST(CAST(total_granted AS BIGINT) + $1 AS TEXT),
            balance = CAST(CAST(balance AS BIGINT) + $1 AS TEXT),
            expires_at = GREATEST(COALESCE(expires_at, CAST($2 AS TIMESTAMPTZ)),
                                  CAST($2 AS TIMESTAMPTZ)),
            status = 'active',
            version = version + 1,
            updated_at = CAST($3 AS TIMESTAMPTZ)
        WHERE id = $4
          AND tenant_id = CAST($5 AS TEXT)
        "#,
    )
    .bind(command.quantity)
    .bind(&grant_expires_at)
    .bind(&now)
    .bind(&account_id)
    .bind(command.subject.tenant_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to credit quota recharge account", error))?;

    sqlx::query(
        r#"
        INSERT INTO membership_entitlement_ledger_entry
            (id, tenant_id, organization_id, ledger_no, account_id, grant_id, benefit_id,
             subject_type, subject_id, direction, amount, balance_after, business_type,
             source_type, source_id, request_no, idempotency_key, occurred_at, created_at)
        VALUES
            ($1, $2, $3, $4, $5, $6, $7, 'user', $8, 'credit', $9, $10, 'quota_recharge',
             'membership_quota_recharge', $11, $12, $13, $14::timestamptz, $14::timestamptz)
        "#,
    )
    .bind(&grant_id)
    .bind(command.subject.tenant_id)
    .bind(command.subject.organization_id)
    .bind(&grant_id)
    .bind(&account_id)
    .bind(&grant_id)
    .bind(&benefit_id)
    .bind(command.subject.user_id)
    .bind(command.quantity)
    .bind(balance_after)
    .bind(&subscription_id)
    .bind(command.request_no.trim())
    .bind(command.idempotency_key.trim())
    .bind(&now)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to insert quota recharge ledger entry", error))?;

    record_fulfillment_snapshot(
        &mut tx,
        &paid_recharge_fulfillment_command(&command),
        Some(&subscription_id),
        None,
        vec![grant_id],
        None,
    )
    .await?;

    tx.commit().await.map_err(|error| {
        store_error(
            "failed to commit subscription quota recharge transaction",
            error,
        )
    })?;
    Ok(SubscriptionQuotaRechargeOutcome {
        accepted: true,
        replayed: false,
        subscription_id,
        benefit_code: string_cell(&account_row, "benefit_code"),
        recharged_quantity: command.quantity,
        balance_after,
        expires_at: grant_expires_at,
    })
}

async fn consume_subscription_quota(
    pool: &PgPool,
    command: ConsumeSubscriptionQuotaCommand,
) -> AppMembershipResult<SubscriptionQuotaConsumptionOutcome> {
    if command.subject.tenant_id <= 0
        || command.subject.user_id <= 0
        || command.amount <= 0
        || command.request_no.trim().is_empty()
        || command.idempotency_key.trim().is_empty()
        || command.idempotency_key.len() > 160
    {
        return Err(CommerceServiceError::validation(
            "subscription quota consumption command is invalid",
        ));
    }
    let (usage_date, day_start, day_end) = subscription_quota_day_bounds(&command.requested_at)?;
    let ledger_id = format!(
        "coupon-quota-{}-{}-{}",
        command.subject.tenant_id,
        command.subject.user_id,
        command.idempotency_key.trim()
    );
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| store_error("failed to begin subscription quota transaction", error))?;

    if let Some(row) = sqlx::query(
        r#"
        SELECT l.amount, l.grant_id, l.source_id, l.balance_after,
               d.benefit_code, g.grant_policy,
               CAST(g.granted_quantity AS BIGINT) AS granted_quantity
        FROM membership_entitlement_ledger_entry l
        JOIN membership_entitlement_grant g ON g.id = l.grant_id AND g.tenant_id = l.tenant_id
        JOIN membership_benefit_definition d ON d.id = l.benefit_id AND d.tenant_id = l.tenant_id
        WHERE l.id = $1
          AND l.tenant_id = CAST($2 AS TEXT)
          AND l.subject_type = 'user'
          AND l.subject_id = CAST($3 AS TEXT)
          AND l.business_type IN ('coupon_subscription_quota_usage', 'subscription_quota_usage')
        LIMIT 1
        "#,
    )
    .bind(&ledger_id)
    .bind(command.subject.tenant_id)
    .bind(command.subject.user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| store_error("failed to load quota consumption replay", error))?
    {
        let consumed_amount = parse_points_amount(&string_cell(&row, "amount")).max(0);
        if consumed_amount != command.amount {
            return Err(CommerceServiceError::conflict(
                "idempotency key was already used with a different quota amount",
            ));
        }
        let grant_id = string_cell(&row, "grant_id");
        let granted_quantity = integer_cell(&row, "granted_quantity").max(0);
        let (daily_quota, total_quota) =
            resolve_consumption_limits(&string_cell(&row, "grant_policy"), granted_quantity)?;
        let usage = sqlx::query(
            r#"
            SELECT
                COALESCE(SUM(CAST(amount AS BIGINT)), 0) AS total_used,
                COALESCE(SUM(CASE
                    WHEN occurred_at >= CAST($2 AS TIMESTAMPTZ)
                     AND occurred_at < CAST($3 AS TIMESTAMPTZ)
                    THEN CAST(amount AS BIGINT) ELSE 0 END), 0) AS daily_used
            FROM membership_entitlement_ledger_entry
            WHERE grant_id = $1
              AND direction = 'debit'
              AND business_type IN ('coupon_subscription_quota_usage', 'subscription_quota_usage')
            "#,
        )
        .bind(&grant_id)
        .bind(&day_start)
        .bind(&day_end)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| store_error("failed to load replayed coupon quota usage", error))?;
        let total_used = integer_cell(&usage, "total_used").max(0);
        let daily_used = integer_cell(&usage, "daily_used").max(0);
        tx.commit()
            .await
            .map_err(|error| store_error("failed to finish quota replay transaction", error))?;
        return Ok(SubscriptionQuotaConsumptionOutcome {
            accepted: true,
            replayed: true,
            benefit_code: string_cell(&row, "benefit_code"),
            subscription_id: string_cell(&row, "source_id"),
            consumed_amount,
            daily_quota,
            used_daily_quota: daily_used,
            remaining_daily_quota: (daily_quota - daily_used).max(0),
            total_quota,
            remaining_total_quota: (total_quota - total_used).max(0),
        });
    }

    let grants = sqlx::query(
        r#"
        SELECT a.id AS account_id, a.balance, g.id AS grant_id, g.source_id,
               g.grant_policy, CAST(g.granted_quantity AS BIGINT) AS granted_quantity,
               d.benefit_code
        FROM membership_entitlement_grant g
        JOIN membership_entitlement_account a
          ON a.tenant_id = g.tenant_id
         AND a.subject_type = g.subject_type
         AND a.subject_id = g.subject_id
         AND a.benefit_id = g.benefit_id
        JOIN membership_benefit_definition d ON d.tenant_id = g.tenant_id AND d.id = g.benefit_id
        JOIN membership_subscription m ON m.tenant_id = g.tenant_id AND m.id = g.source_id
        WHERE g.tenant_id = CAST($1 AS TEXT)
          AND g.organization_id = CAST($2 AS TEXT)
          AND g.subject_type = 'user'
          AND g.subject_id = CAST($3 AS TEXT)
          AND g.source_type IN ('membership_subscription', 'membership_quota_recharge')
          AND g.status = 'active'
          AND a.status = 'active'
          AND m.status = 'active'
          AND d.benefit_code IN ('ai_quota', 'exclusive_model')
          AND COALESCE(g.grant_policy, '') <> ''
          AND (g.starts_at IS NULL OR g.starts_at <= CAST($4 AS TIMESTAMPTZ))
          AND (g.expires_at IS NULL OR g.expires_at > CAST($4 AS TIMESTAMPTZ))
          AND (a.expires_at IS NULL OR a.expires_at > CAST($4 AS TIMESTAMPTZ))
        ORDER BY COALESCE(g.expires_at, a.expires_at, m.expires_at) ASC, g.created_at ASC, g.id ASC
        FOR UPDATE OF g, a
        "#,
    )
    .bind(command.subject.tenant_id)
    .bind(command.subject.organization_id)
    .bind(command.subject.user_id)
    .bind(&command.requested_at)
    .fetch_all(&mut *tx)
    .await
    .map_err(|error| store_error("failed to load active coupon quota grants", error))?;

    for row in grants {
        let policy_json = string_cell(&row, "grant_policy");
        let is_coupon_policy = serde_json::from_str::<serde_json::Value>(&policy_json)
            .ok()
            .and_then(|value| {
                value
                    .get("kind")
                    .and_then(|kind| kind.as_str())
                    .map(str::to_owned)
            })
            .as_deref()
            == Some("coupon_subscription_quota");
        let granted_quantity = integer_cell(&row, "granted_quantity").max(0);
        let (daily_quota, total_quota) =
            resolve_consumption_limits(&policy_json, granted_quantity)?;
        let usage_business_type = if is_coupon_policy {
            "coupon_subscription_quota_usage"
        } else {
            "subscription_quota_usage"
        };
        let grant_id = string_cell(&row, "grant_id");
        let usage = sqlx::query(
            r#"
            SELECT
                COALESCE(SUM(CAST(amount AS BIGINT)), 0) AS total_used,
                COALESCE(SUM(CASE
                    WHEN occurred_at >= CAST($2 AS TIMESTAMPTZ)
                     AND occurred_at < CAST($3 AS TIMESTAMPTZ)
                    THEN CAST(amount AS BIGINT) ELSE 0 END), 0) AS daily_used
            FROM membership_entitlement_ledger_entry
            WHERE grant_id = $1
              AND direction = 'debit'
              AND business_type IN ('coupon_subscription_quota_usage', 'subscription_quota_usage')
            "#,
        )
        .bind(&grant_id)
        .bind(&day_start)
        .bind(&day_end)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| store_error("failed to calculate coupon quota usage", error))?;
        let total_used = integer_cell(&usage, "total_used").max(0);
        let daily_used = integer_cell(&usage, "daily_used").max(0);
        let account_balance = parse_points_amount(&string_cell(&row, "balance")).max(0);
        if total_used.saturating_add(command.amount) > total_quota
            || daily_used.saturating_add(command.amount) > daily_quota
            || account_balance < command.amount
        {
            continue;
        }

        let account_id = string_cell(&row, "account_id");
        let updated = sqlx::query(
            r#"
            UPDATE membership_entitlement_account
            SET total_used = CAST(CAST(total_used AS BIGINT) + $1 AS TEXT),
                balance = CAST(CAST(balance AS BIGINT) - $1 AS TEXT),
                version = version + 1,
                updated_at = CAST($2 AS TIMESTAMPTZ)
            WHERE id = $3
              AND tenant_id = CAST($4 AS TEXT)
              AND CAST(balance AS BIGINT) >= $1
            "#,
        )
        .bind(command.amount)
        .bind(&command.requested_at)
        .bind(&account_id)
        .bind(command.subject.tenant_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to debit subscription quota account", error))?;
        if updated.rows_affected() != 1 {
            continue;
        }

        let balance_after = account_balance - command.amount;
        let subscription_id = string_cell(&row, "source_id");
        let benefit_code = string_cell(&row, "benefit_code");
        sqlx::query(
            r#"
            INSERT INTO membership_entitlement_ledger_entry
                (id, tenant_id, organization_id, ledger_no, account_id, grant_id, benefit_id,
                 subject_type, subject_id, direction, amount, balance_after, business_type,
                 source_type, source_id, request_no, idempotency_key, occurred_at, created_at)
            SELECT
                $1, CAST($2 AS TEXT), CAST($3 AS TEXT), $1, a.id, $4, a.benefit_id,
                'user', CAST($5 AS TEXT), 'debit', CAST($6 AS TEXT), CAST($7 AS TEXT),
                $8, 'membership_subscription', $9, $10,
                CAST($11 AS TIMESTAMPTZ), CAST($11 AS TIMESTAMPTZ)
            FROM membership_entitlement_account a
            WHERE a.id = $12
            "#,
        )
        .bind(&ledger_id)
        .bind(command.subject.tenant_id)
        .bind(command.subject.organization_id)
        .bind(&grant_id)
        .bind(command.subject.user_id)
        .bind(command.amount)
        .bind(balance_after)
        .bind(usage_business_type)
        .bind(&subscription_id)
        .bind(command.request_no.trim())
        .bind(command.idempotency_key.trim())
        .bind(&command.requested_at)
        .bind(&account_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to insert subscription quota ledger entry", error))?;

        let usage_key = format!(
            "{}:{}:{}:{}",
            command.subject.tenant_id, command.subject.user_id, benefit_code, usage_date
        );
        let usage_id = stable_membership_i64_id(&usage_key);
        let usage_uuid = format!("coupon-quota-usage-{usage_id}");
        sqlx::query(
            r#"
            INSERT INTO membership_privilege_usage
                (id, uuid, tenant_id, organization_id, user_id, benefit_code,
                 period_start, period_end, used_count, usage_limit, last_used_at, created_at, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6, CAST($7 AS TIMESTAMPTZ), CAST($8 AS TIMESTAMPTZ),
                    $9, $10, CAST($11 AS TIMESTAMPTZ), CAST($11 AS TIMESTAMPTZ), CAST($11 AS TIMESTAMPTZ))
            ON CONFLICT (tenant_id, user_id, benefit_code, period_start) DO UPDATE SET
                used_count = membership_privilege_usage.used_count + excluded.used_count,
                usage_limit = GREATEST(membership_privilege_usage.usage_limit, excluded.usage_limit),
                last_used_at = excluded.last_used_at,
                version = membership_privilege_usage.version + 1,
                updated_at = excluded.updated_at
            "#,
        )
        .bind(usage_id)
        .bind(&usage_uuid)
        .bind(command.subject.tenant_id)
        .bind(command.subject.organization_id)
        .bind(command.subject.user_id)
        .bind(&benefit_code)
        .bind(&day_start)
        .bind(&day_end)
        .bind(command.amount)
        .bind(daily_quota)
        .bind(&command.requested_at)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to update daily subscription quota usage", error))?;

        let used_daily_quota = daily_used + command.amount;
        let used_total_quota = total_used + command.amount;
        tx.commit().await.map_err(|error| {
            store_error("failed to commit subscription quota transaction", error)
        })?;
        return Ok(SubscriptionQuotaConsumptionOutcome {
            accepted: true,
            replayed: false,
            benefit_code,
            subscription_id,
            consumed_amount: command.amount,
            daily_quota,
            used_daily_quota,
            remaining_daily_quota: daily_quota - used_daily_quota,
            total_quota,
            remaining_total_quota: total_quota - used_total_quota,
        });
    }

    Err(CommerceServiceError::conflict(
        "subscription coupon daily or total quota is exhausted",
    ))
}

async fn consume_speed_up(
    pool: &PgPool,
    subject: AppMembershipSubject,
    requested_at: String,
) -> AppMembershipResult<SdkWorkCommandData> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| store_error("failed to begin membership speed up transaction", error))?;
    let row = sqlx::query(
        r#"
        SELECT
            a.id,
            d.benefit_code AS entitlement_code,
            COALESCE(g.source_id, '') AS membership_id,
            g.id AS grant_id,
            a.total_granted AS granted_quantity,
            a.total_used AS used_quantity,
            a.balance AS balance
        FROM membership_entitlement_account a
        JOIN membership_benefit_definition d
          ON d.id = a.benefit_id
        LEFT JOIN membership_entitlement_grant g
          ON g.benefit_id = a.benefit_id
         AND g.subject_type = a.subject_type
         AND g.subject_id = a.subject_id
         AND g.source_type = 'membership_subscription'
         AND g.tenant_id = a.tenant_id
        LEFT JOIN membership_subscription m
          ON m.id = g.source_id
         AND m.tenant_id = a.tenant_id
        WHERE a.tenant_id = CAST($1 AS TEXT)
          AND a.organization_id = CAST($2 AS TEXT)
          AND a.subject_type = 'user'
          AND a.subject_id = CAST($3 AS TEXT)
          AND a.status = 'active'
          AND d.benefit_code = 'priority_speed_up'
          AND CAST(a.balance AS INTEGER) > 0
        ORDER BY a.expires_at DESC, a.updated_at ASC, a.created_at ASC, a.id ASC
        LIMIT 1
        "#,
    )
    .bind(subject.tenant_id)
    .bind(subject.organization_id)
    .bind(subject.user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| store_error("failed to load membership speed up entitlement", error))?
    .ok_or_else(|| {
        CommerceServiceError::conflict("membership speed up privilege is unavailable")
    })?;

    let account_id = string_cell(&row, "id");
    let membership_id = string_cell(&row, "membership_id");
    let grant_id = optional_string_cell(&row, "grant_id");
    let granted_quantity = parse_points_amount(&string_cell(&row, "granted_quantity")).max(0);
    let used_quantity = parse_points_amount(&string_cell(&row, "used_quantity")).max(0);
    let balance = parse_points_amount(&string_cell(&row, "balance")).max(0);
    if balance <= 0 || used_quantity >= granted_quantity || granted_quantity <= 0 {
        return Err(CommerceServiceError::conflict(
            "membership speed up privilege is exhausted",
        ));
    }

    let updated_rows = sqlx::query(
        r#"
        UPDATE membership_entitlement_account
        SET total_used = CAST(CAST(total_used AS INTEGER) + 1 AS TEXT),
            balance = CAST(CAST(balance AS INTEGER) - 1 AS TEXT),
            version = version + 1,
            updated_at = $2::timestamptz
        WHERE id = $1
          AND CAST(balance AS INTEGER) > 0
        "#,
    )
    .bind(&account_id)
    .bind(&requested_at)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to update membership speed up entitlement", error))?
    .rows_affected();
    if updated_rows == 0 {
        return Err(CommerceServiceError::conflict(
            "membership speed up privilege is exhausted",
        ));
    }

    let usage_id = format!("{account_id}-ledger-debit-{}", used_quantity + 1);
    let request_no = format!(
        "membership-speed-up-{}-{}",
        subject.user_id,
        used_quantity + 1
    );
    sqlx::query(
        r#"
        INSERT INTO membership_entitlement_ledger_entry
            (id, tenant_id, organization_id, ledger_no, account_id, grant_id, benefit_id,
             subject_type, subject_id, direction, amount, balance_after, business_type,
             source_type, source_id, request_no, idempotency_key, occurred_at, created_at)
        SELECT
            $1, CAST($2 AS TEXT), CAST($3 AS TEXT), $1, a.id, $4, a.benefit_id,
            'user', CAST($5 AS TEXT), 'debit', '1', CAST($6 AS TEXT), 'membership_speed_up',
            'membership_subscription', $7, $8, $8, $9, $9
        FROM membership_entitlement_account a
        WHERE a.id = $10
        "#,
    )
    .bind(&usage_id)
    .bind(subject.tenant_id)
    .bind(subject.organization_id)
    .bind(grant_id.as_deref())
    .bind(subject.user_id)
    .bind((balance - 1).max(0).to_string())
    .bind(if membership_id.trim().is_empty() {
        "membership-speed-up"
    } else {
        membership_id.as_str()
    })
    .bind(&request_no)
    .bind(&requested_at)
    .bind(&account_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to insert membership speed up usage", error))?;

    tx.commit()
        .await
        .map_err(|error| store_error("failed to commit membership speed up transaction", error))?;
    Ok(SdkWorkCommandData::accepted())
}

fn plan_id_for_storage(plan: &StoredMembershipPlan) -> String {
    if !plan.storage_id.trim().is_empty() {
        plan.storage_id.clone()
    } else if plan.plan_no.trim().is_empty() {
        format!("membership-plan-{}", plan_code_from_rank(plan.rank))
    } else {
        format!("membership-plan-{}", plan.plan_no.trim())
    }
}

fn plan_version_id_for_storage(plan: &StoredMembershipPlan) -> String {
    match plan.plan_no.as_str() {
        "free" => "seed-membership-plan-version-free-v1".to_owned(),
        "pro" => "seed-membership-plan-version-pro-v1".to_owned(),
        "max" => "seed-membership-plan-version-max-v1".to_owned(),
        "vip" => "seed-membership-plan-version-vip-v1".to_owned(),
        _ => format!("{}-version-v1", plan_id_for_storage(plan)),
    }
}

fn membership_period_id(membership_uuid: &str, order_no: &str) -> String {
    format!("{membership_uuid}-period-{order_no}")
}

fn admin_plan_version_id(plan_id: &str) -> String {
    format!("{}-version-v1", storage_key(plan_id))
}

fn admin_benefit_code(benefit: &AppMembershipBenefitItem, fallback_index: usize) -> String {
    benefit
        .benefit_key
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .map(|value| value.trim().to_ascii_lowercase())
        .unwrap_or_else(|| format!("membership_benefit_{fallback_index}"))
}

fn admin_qualification_code(
    qualification: &AdminMembershipQualificationItem,
    fallback_index: usize,
) -> String {
    let code = qualification.code.trim().to_ascii_lowercase();
    if code.is_empty() {
        format!("membership_qualification_{fallback_index}")
    } else {
        code
    }
}

fn membership_benefit_definition_id_for_code(benefit_code: &str) -> String {
    match benefit_code {
        "ai_quota" => "seed-benefit-ai-quota".to_owned(),
        "priority_speed_up" => "seed-benefit-priority-speed-up".to_owned(),
        "member_discount" => "seed-benefit-member-discount".to_owned(),
        "monthly_coupon_grant" => "seed-benefit-monthly-coupon-grant".to_owned(),
        value => format!("benefit-definition-{}", storage_key(value)),
    }
}

fn storage_key(value: &str) -> String {
    let key = value
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '-'
            }
        })
        .collect::<String>();
    let key = key.trim_matches('-').to_owned();
    if key.is_empty() {
        "standard".to_owned()
    } else {
        key
    }
}

fn membership_status_label(status: &str) -> &'static str {
    match status.trim().to_ascii_lowercase().as_str() {
        "active" => "active",
        "pending_activation" | "pending" => "pending",
        // Grace is the renewal window after `expires_at` (a row the lifecycle
        // sweep has moved to grace_period). Collapsing it into `free` made
        // renewal validation (`item.status == "grace_period"`) unreachable and
        // hid the window from the client, which then sent `purchase`.
        "grace_period" => "grace_period",
        "expired" => "expired",
        _ => "free",
    }
}

/// 实时到期判断：订阅行状态仍为 active 但已过到期时间时按已过期处理。
fn membership_expired(expires_at: &str) -> bool {
    let Some(expires_seconds) = parse_timestamp(expires_at) else {
        return false;
    };
    let now_seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    expires_seconds <= now_seconds
}

fn remaining_days(expires_at: &str) -> Option<i64> {
    let expires_seconds = parse_timestamp(expires_at)?;
    let now_seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .ok()?;
    if expires_seconds <= now_seconds {
        return Some(0);
    }
    let diff = expires_seconds - now_seconds;
    Some((diff + 86_399) / 86_400)
}

fn add_days_to_timestamp(timestamp: &str, days: i64) -> String {
    let Some(seconds) = parse_timestamp(timestamp) else {
        return timestamp.to_owned();
    };
    format_unix_timestamp(seconds + days.max(0) * 86_400)
}

/// Resolves the exclusive end instant of one subscription term.
///
/// A paid purchase keeps the package's fixed day count (`duration_override` is
/// `None`). An operator grant names a calendar unit, so a one-month term ends
/// on the same day of the next month and a one-year term on the same calendar
/// day next year instead of drifting by 30/365 fixed days.
fn resolve_membership_term_end(
    start: &str,
    package_days: i64,
    duration: Option<&crate::MembershipTermDuration>,
) -> AppMembershipResult<String> {
    let Some(duration) = duration else {
        return Ok(add_days_to_timestamp(start, package_days));
    };
    duration.validate()?;
    match duration.normalized_unit().as_str() {
        "day" => {
            let seconds = parse_timestamp(start).ok_or_else(|| {
                CommerceServiceError::validation("membership term start is not a valid timestamp")
            })?;
            Ok(format_unix_timestamp(seconds + duration.value * 86_400))
        }
        "month" => add_calendar_months_to_timestamp(start, duration.value),
        "year" => add_calendar_months_to_timestamp(start, duration.value * 12),
        _ => Err(CommerceServiceError::validation(
            "membership term unit must be day, month, or year",
        )),
    }
}

fn add_calendar_months_to_timestamp(timestamp: &str, months: i64) -> AppMembershipResult<String> {
    let naive =
        NaiveDateTime::parse_from_str(timestamp.trim(), "%Y-%m-%d %H:%M:%S").map_err(|_| {
            CommerceServiceError::validation("membership term start is not a valid timestamp")
        })?;
    let months = u32::try_from(months).map_err(|_| {
        CommerceServiceError::validation("membership term length is outside the accepted range")
    })?;
    let next = naive
        .checked_add_months(Months::new(months))
        .ok_or_else(|| {
            CommerceServiceError::validation("membership term end is outside the accepted range")
        })?;
    Ok(next.format("%Y-%m-%d %H:%M:%S").to_string())
}

fn parse_timestamp(timestamp: &str) -> Option<i64> {
    let (date, time) = timestamp.trim().split_once(' ')?;
    let mut date_parts = date.split('-');
    let year = date_parts.next()?.parse::<i64>().ok()?;
    let month = date_parts.next()?.parse::<i64>().ok()?;
    let day = date_parts.next()?.parse::<i64>().ok()?;
    let mut time_parts = time.split(':');
    let hour = time_parts.next()?.parse::<i64>().ok()?;
    let minute = time_parts.next()?.parse::<i64>().ok()?;
    let second = time_parts.next()?.parse::<i64>().ok()?;
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - if month <= 2 { 1 } else { 0 };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let month = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * month + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn format_unix_timestamp(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let seconds_of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3_600;
    let minute = (seconds_of_day % 3_600) / 60;
    let second = seconds_of_day % 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    (year, month, day)
}

fn numeric_suffix(value: &str) -> Option<i64> {
    value.rsplit('-').next()?.parse::<i64>().ok()
}

pub(crate) fn optional_string_cell(row: &sqlx::postgres::PgRow, column: &str) -> Option<String> {
    row.try_get::<Option<String>, _>(column).ok().flatten()
}

pub(crate) fn string_cell(row: &sqlx::postgres::PgRow, column: &str) -> String {
    optional_string_cell(row, column).unwrap_or_default()
}

/// Reads a catalog audience column, defaulting to `personal` for rows written
/// before the audience vocabulary existed.
fn catalog_audience_cell(row: &sqlx::postgres::PgRow, column: &str) -> String {
    normalize_catalog_audience(Some(&string_cell(row, column)))
}

/// Reads a single billing cycle, falling back to the cycle implied by the
/// package duration when the column is missing or outside the vocabulary.
fn canonical_billing_cycle_cell(
    row: &sqlx::postgres::PgRow,
    column: &str,
    duration_days: i64,
) -> String {
    let value = string_cell(row, column).trim().to_ascii_lowercase();
    if is_valid_membership_billing_cycle(&value) {
        return value;
    }
    default_billing_cycle_for_duration(duration_days).to_owned()
}

/// Reads a `text[]` billing-cycle aggregate and returns it in canonical order
/// (`once`, `day`, `week`, `month`, `quarter`, `year`) with unknown cycles last.
fn canonical_billing_cycles_cell(row: &sqlx::postgres::PgRow, column: &str) -> Vec<String> {
    let mut cycles = row
        .try_get::<Vec<String>, _>(column)
        .unwrap_or_default()
        .into_iter()
        .map(|cycle| cycle.trim().to_ascii_lowercase())
        .filter(|cycle| !cycle.is_empty())
        .collect::<Vec<_>>();
    cycles.sort_by_key(|cycle| billing_cycle_order(cycle));
    cycles.dedup();
    cycles
}

/// Canonical ordering weight for a billing cycle.
fn billing_cycle_order(cycle: &str) -> u8 {
    match cycle {
        "once" => 0,
        "day" => 1,
        "week" => 2,
        "month" => 3,
        "quarter" => 4,
        "year" => 5,
        _ => 6,
    }
}

pub(crate) fn integer_cell(row: &sqlx::postgres::PgRow, column: &str) -> i64 {
    row.try_get::<i64, _>(column)
        .or_else(|_| row.try_get::<i32, _>(column).map(i64::from))
        .unwrap_or(0)
}

fn sql_error(error: sqlx::Error) -> CommerceServiceError {
    eprintln!("membership storage error: {error}");
    classify_sql_error("database operation failed", &error)
}

pub(crate) fn store_error(context: &str, error: sqlx::Error) -> CommerceServiceError {
    eprintln!("membership storage error ({context}): {error}");
    classify_sql_error(context, &error)
}

/// Maps PostgreSQL constraint failures to their real semantics instead of
/// masking them as SERVICE_UNAVAILABLE (50301): unique violations are
/// conflicts (409), CHECK/NOT NULL violations are validation errors (400),
/// and everything else stays a storage/transport failure (503).
fn classify_sql_error(context: &str, error: &sqlx::Error) -> CommerceServiceError {
    use sqlx::error::Error as SqlxError;
    use sqlx::postgres::PgDatabaseError;
    if let SqlxError::Database(database_error) = error {
        if let Some(pg_error) = database_error.try_downcast_ref::<PgDatabaseError>() {
            match pg_error.code() {
                "23505" => {
                    return CommerceServiceError::conflict(format!(
                        "{context}: unique constraint violation"
                    ))
                }
                "23514" => {
                    return CommerceServiceError::validation(format!(
                        "{context}: check constraint violation"
                    ))
                }
                "23502" => {
                    return CommerceServiceError::validation(format!(
                        "{context}: not-null constraint violation"
                    ))
                }
                _ => {}
            }
        }
    }
    CommerceServiceError::storage(context)
}

fn empty_rows_when_read_model_is_missing(
    error: sqlx::Error,
) -> Result<Vec<sqlx::postgres::PgRow>, CommerceServiceError> {
    if is_missing_postgres_read_model(&error) {
        eprintln!("membership read model error: {error}");
        Err(CommerceServiceError::storage(
            "membership read model not initialized; run database migrations",
        ))
    } else {
        Err(sql_error(error))
    }
}

fn none_when_read_model_is_missing(
    error: sqlx::Error,
) -> Result<Option<sqlx::postgres::PgRow>, CommerceServiceError> {
    if is_missing_postgres_read_model(&error) {
        eprintln!("membership read model error: {error}");
        Err(CommerceServiceError::storage(
            "membership read model not initialized; run database migrations",
        ))
    } else {
        Err(sql_error(error))
    }
}

// ── Daily reward helpers ──

const DAILY_REWARD_BASE_POINTS: i64 = 10;
const DAILY_REWARD_WEEKLY_BONUS: i64 = 50;
const DAILY_REWARD_BIWEEKLY_BONUS: i64 = 100;
const DAILY_REWARD_MONTHLY_BONUS: i64 = 500;

fn daily_reward_points(consecutive_days: i64) -> i64 {
    let day = consecutive_days.max(1);
    if day % 30 == 0 {
        DAILY_REWARD_MONTHLY_BONUS
    } else if day % 14 == 0 {
        DAILY_REWARD_BIWEEKLY_BONUS
    } else if day % 7 == 0 {
        DAILY_REWARD_WEEKLY_BONUS
    } else {
        DAILY_REWARD_BASE_POINTS
    }
}

async fn load_daily_reward_status_postgres(
    pool: &PgPool,
    subject: AppMembershipSubject,
) -> AppMembershipResult<AppMembershipDailyRewardStatusResponse> {
    let row = sqlx::query(
        r#"
        SELECT
            reward_date::text AS reward_date,
            consecutive_days::bigint AS consecutive_days,
            total_days::bigint AS total_days,
            TO_CHAR(CURRENT_DATE, 'YYYY-MM-DD') AS today,
            CASE WHEN reward_date = CURRENT_DATE THEN 1 ELSE 0 END AS is_today
        FROM membership_daily_reward
        WHERE tenant_id = $1
          AND organization_id = $2
          AND user_id = $3
          AND reward_date >= CURRENT_DATE - INTERVAL '2 days'
        ORDER BY reward_date DESC
        LIMIT 1
        "#,
    )
    .bind(subject.tenant_id)
    .bind(subject.organization_id)
    .bind(subject.user_id)
    .fetch_optional(pool)
    .await
    .or_else(none_when_read_model_is_missing)?;

    let Some(row) = row else {
        return Ok(AppMembershipDailyRewardStatusResponse {
            can_claim: true,
            claimed_today: false,
            consecutive_days: 0,
            total_days: 0,
        });
    };

    let is_today: i64 = row.try_get("is_today").unwrap_or(0);
    let consecutive_days = integer_cell(&row, "consecutive_days");
    let total_days = integer_cell(&row, "total_days");

    Ok(AppMembershipDailyRewardStatusResponse {
        can_claim: is_today == 0,
        claimed_today: is_today != 0,
        consecutive_days,
        total_days,
    })
}

async fn claim_daily_reward_postgres(
    pool: &PgPool,
    subject: AppMembershipSubject,
    requested_at: String,
) -> AppMembershipResult<AppMembershipDailyRewardResponse> {
    let today = current_date_postgres(pool).await;
    let yesterday = yesterday_date_postgres(pool).await;

    let mut tx = pool
        .begin()
        .await
        .map_err(|error| store_error("failed to begin daily reward transaction", error))?;

    let last_row = sqlx::query(
        r#"
        SELECT
            reward_date::text AS reward_date,
            consecutive_days::bigint AS consecutive_days,
            total_days::bigint AS total_days
        FROM membership_daily_reward
        WHERE tenant_id = $1
          AND organization_id = $2
          AND user_id = $3
          AND reward_date >= CURRENT_DATE - INTERVAL '1 day'
        ORDER BY reward_date DESC
        LIMIT 1
        FOR UPDATE
        "#,
    )
    .bind(subject.tenant_id)
    .bind(subject.organization_id)
    .bind(subject.user_id)
    .fetch_optional(&mut *tx)
    .await
    .or_else(none_when_read_model_is_missing)?;

    let (prev_consecutive, prev_total, prev_date) = last_row
        .as_ref()
        .map(|row| {
            (
                integer_cell(row, "consecutive_days"),
                integer_cell(row, "total_days"),
                string_cell(row, "reward_date"),
            )
        })
        .unwrap_or((0, 0, String::new()));

    if prev_date == today {
        return Err(CommerceServiceError::conflict(
            "membership daily reward has already been claimed today",
        ));
    }

    let new_consecutive = if prev_date == yesterday {
        prev_consecutive + 1
    } else {
        1
    };
    let new_total = prev_total + 1;
    let reward_points = daily_reward_points(new_consecutive);
    let reward_id = stable_membership_i64_id(&format!(
        "daily-reward-{}-{}-{}",
        subject.tenant_id, subject.user_id, today
    ));
    let reward_uuid = format!("dr-{}-{}-{}", subject.tenant_id, subject.user_id, today);
    let idempotency_key = format!(
        "daily-reward-{}-{}-{}",
        subject.tenant_id, subject.user_id, today
    );

    let result = sqlx::query(
        r#"
        INSERT INTO membership_daily_reward
            (id, uuid, tenant_id, organization_id, user_id, reward_date,
             reward_points, consecutive_days, total_days, status, idempotency_key, created_at)
        VALUES ($1, $2, $3, $4, $5, CAST($6 AS DATE), $7, $8, $9, 'claimed', $10::timestamptz, $11::timestamptz)
        ON CONFLICT (tenant_id, user_id, reward_date) DO NOTHING
        "#,
    )
    .bind(reward_id)
    .bind(&reward_uuid)
    .bind(subject.tenant_id)
    .bind(subject.organization_id)
    .bind(subject.user_id)
    .bind(&today)
    .bind(reward_points)
    .bind(new_consecutive)
    .bind(new_total)
    .bind(&idempotency_key)
    .bind(&requested_at)
    .execute(&mut *tx)
    .await
    .map_err(|error| {
        if is_missing_postgres_read_model(&error) {
            CommerceServiceError::conflict(
                "membership daily reward is unavailable without reward table migration",
            )
        } else {
            store_error("failed to insert daily reward", error)
        }
    })?;

    if result.rows_affected() == 0 {
        return Err(CommerceServiceError::conflict(
            "membership daily reward has already been claimed today",
        ));
    }

    tx.commit()
        .await
        .map_err(|error| store_error("failed to commit daily reward transaction", error))?;

    Ok(AppMembershipDailyRewardResponse {
        reward_points,
        claimed_at: Some(requested_at),
        consecutive_days: new_consecutive,
    })
}

async fn current_date_postgres(pool: &PgPool) -> String {
    sqlx::query_scalar::<_, String>("SELECT TO_CHAR(CURRENT_DATE, 'YYYY-MM-DD')")
        .fetch_one(pool)
        .await
        .unwrap_or_else(|_| format_timestamp_date(std::time::SystemTime::now()))
}

async fn yesterday_date_postgres(pool: &PgPool) -> String {
    sqlx::query_scalar::<_, String>("SELECT TO_CHAR(CURRENT_DATE - INTERVAL '1 day', 'YYYY-MM-DD')")
        .fetch_one(pool)
        .await
        .unwrap_or_default()
}

fn format_timestamp_date(time: std::time::SystemTime) -> String {
    let secs = time
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = secs / 86400;
    let (year, month, day) = epoch_days_to_ymd(days as i64);
    format!("{year:04}-{month:02}-{day:02}")
}

fn epoch_days_to_ymd(days_since_epoch: i64) -> (i64, u32, u32) {
    let mut days = days_since_epoch;
    let mut year = 1970i64;
    loop {
        let leap = is_leap_year(year);
        let year_days = if leap { 366 } else { 365 };
        if days >= year_days {
            days -= year_days;
            year += 1;
        } else {
            break;
        }
    }
    let leap = is_leap_year(year);
    let month_days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut month = 0u32;
    let mut day = days as u32;
    while (month as usize) < 12 && day >= month_days[month as usize] {
        day -= month_days[month as usize];
        month += 1;
    }
    (year, month + 1, day + 1)
}

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

// ── Privilege usage helpers ──

async fn load_membership_entitlement_account_usage_postgres(
    pool: &PgPool,
    subject: AppMembershipSubject,
) -> AppMembershipResult<AppMembershipPrivilegeUsageResponse> {
    let rows = sqlx::query(
        r#"
        SELECT
            d.benefit_code,
            CAST(COALESCE(a.total_used, '0') AS BIGINT) AS used_count
        FROM membership_entitlement_account a
        JOIN membership_benefit_definition d
          ON d.id = a.benefit_id
        WHERE a.tenant_id = CAST($1 AS TEXT)
          AND a.organization_id = CAST($2 AS TEXT)
          AND a.subject_type = 'user'
          AND a.subject_id = CAST($3 AS TEXT)
          AND a.status = 'active'
          AND d.benefit_code IN ('priority_speed_up', 'priority_queue', 'ai_quota', 'exclusive_model')
        "#,
    )
    .bind(subject.tenant_id)
    .bind(subject.organization_id)
    .bind(subject.user_id)
    .fetch_all(pool)
    .await
    .map_err(sql_error)?;

    let mut response = AppMembershipPrivilegeUsageResponse::default();
    for row in &rows {
        let benefit_code = string_cell(row, "benefit_code");
        let used = integer_cell(row, "used_count");
        match benefit_code.as_str() {
            "priority_speed_up" => response.speed_up_used = used,
            "priority_queue" => response.priority_queue_used = used,
            "ai_quota" | "exclusive_model" => response.exclusive_model_used = used,
            _ => {}
        }
    }
    Ok(response)
}

async fn load_privilege_usage_postgres(
    pool: &PgPool,
    subject: AppMembershipSubject,
) -> AppMembershipResult<AppMembershipPrivilegeUsageResponse> {
    let rows = sqlx::query(
        r#"
        SELECT
            benefit_code,
            used_count::bigint AS used_count,
            usage_limit::bigint AS usage_limit
        FROM membership_privilege_usage
        WHERE tenant_id = $1
          AND organization_id = $2
          AND user_id = $3
          AND period_end >= CURRENT_DATE
        LIMIT 100
        "#,
    )
    .bind(subject.tenant_id)
    .bind(subject.organization_id)
    .bind(subject.user_id)
    .fetch_all(pool)
    .await
    .or_else(empty_rows_when_read_model_is_missing)?;

    let mut response = AppMembershipPrivilegeUsageResponse::default();
    for row in &rows {
        let benefit_code = string_cell(row, "benefit_code");
        let used = integer_cell(row, "used_count");
        match benefit_code.as_str() {
            "priority_speed_up" => {
                response.speed_up_used = used;
            }
            "priority_queue" => {
                response.priority_queue_used = used;
            }
            "ai_quota" | "exclusive_model" => {
                response.exclusive_model_used = used;
            }
            _ => {}
        }
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now_seconds() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or(0)
    }

    #[test]
    fn organization_subject_matches_scope_accepts_raw_and_numeric_subjects() {
        let raw = "iamorg-930003-team-grant";
        let scope = sdkwork_utils_rust::organization_scope_id(Some(raw))
            .and_then(|value| i64::try_from(value).ok())
            .expect("canonical organization scope");
        assert!(organization_subject_matches_scope(raw, scope));
        assert!(organization_subject_matches_scope(&scope.to_string(), scope));
        assert!(!organization_subject_matches_scope(
            "iamorg-00000000-0000-4000-8000-000000000001",
            scope
        ));
        assert!(!organization_subject_matches_scope("", scope));
        assert!(!organization_subject_matches_scope(raw, 0));
    }

    #[test]
    fn bulk_release_fingerprint_is_length_prefixed_and_unambiguous() {
        let scope = AppMembershipTeamScope {
            tenant_id: "100001".to_owned(),
            organization_id: "999999901".to_owned(),
            user_id: "1".to_owned(),
        };
        let left = vec!["a\nb".to_owned(), "c".to_owned()];
        let right = vec!["a".to_owned(), "b\nc".to_owned()];
        assert_ne!(
            bulk_release_fingerprint(&scope, "sub", &left),
            bulk_release_fingerprint(&scope, "sub", &right),
            "newline-delimited payloads must not collide after length-prefixing"
        );
        assert_eq!(
            bulk_release_fingerprint(&scope, "sub", &left),
            bulk_release_fingerprint(&scope, "sub", &left.clone())
        );
    }

    #[test]
    fn phone_mask_never_reveals_every_digit_of_short_numbers() {
        for value in ["12345", "1234567", "12345678", "13800138000"] {
            let masked = mask_seat_phone(value);
            assert!(masked.contains("****"), "{value} mask keeps the hidden marker");
            let visible: String = masked.chars().filter(|ch| ch.is_ascii_digit()).collect();
            assert!(
                visible.len() < value.len(),
                "{value} must hide at least one digit, got {masked}"
            );
        }
        assert_eq!("1****5", mask_seat_phone("12345"));
        assert_eq!("1****7", mask_seat_phone("1234567"));
        assert_eq!("123****5678", mask_seat_phone("12345678"));
        assert_eq!("138****8000", mask_seat_phone("13800138000"));
        assert_eq!("****", mask_seat_phone("1234"));
        assert_eq!("", mask_seat_phone("not-a-phone"));
    }

    #[test]
    fn consumption_limits_resolve_coupon_plan_and_recharge_policies() {
        let coupon = r#"{"kind":"coupon_subscription_quota","couponOrderId":"o1","period":"month","dailyQuota":100,"totalQuota":3000}"#;
        let (daily, total) = resolve_consumption_limits(coupon, 5000).expect("coupon policy");
        assert_eq!((daily, total), (100, 3000));
        let (daily, total) =
            resolve_consumption_limits("membership_plan", 500).expect("plan policy");
        assert_eq!((daily, total), (500, 500));
        let recharge = r#"{"kind":"quota_recharge","orderId":"o1","quantity":1000}"#;
        let (daily, total) = resolve_consumption_limits(recharge, 1000).expect("recharge policy");
        assert_eq!((daily, total), (1000, 1000));
    }

    #[test]
    fn feature_access_rank_map_covers_registered_features() {
        assert_eq!(required_rank_for_feature("ai_chat"), Some(1));
        assert_eq!(required_rank_for_feature("image_generation"), Some(2));
        assert_eq!(required_rank_for_feature("priority_speed_up"), Some(2));
        assert_eq!(required_rank_for_feature("priority_queue"), Some(3));
        assert_eq!(required_rank_for_feature("exclusive_model"), Some(3));
        assert_eq!(required_rank_for_feature("unknown_feature"), None);
    }

    #[test]
    fn membership_expired_compares_expiry_to_now() {
        let past = format_unix_timestamp(now_seconds() - 3600);
        let future = format_unix_timestamp(now_seconds() + 3600);
        assert!(membership_expired(&past));
        assert!(!membership_expired(&future));
        assert!(!membership_expired("not-a-timestamp"));
    }

    #[test]
    fn lifecycle_sweep_uses_advisory_lock_and_writes_change_log() {
        let source = include_str!("postgres.rs");
        assert!(source.contains("pg_try_advisory_lock"));
        assert!(source.contains("pg_advisory_unlock"));
        assert!(source.contains("INSERT INTO membership_change_log"));
        assert!(source.contains("subscription_expired"));
        assert!(source.contains("status = 'expired'"));
        assert!(source.contains("expire_due_memberships"));
    }

    #[test]
    fn quota_recharge_is_idempotent_and_requires_active_subscription() {
        let source = include_str!("postgres.rs");
        assert!(source.contains("membership_quota_recharge"));
        assert!(
            source.contains("business_type = 'quota_recharge'")
                || source.contains("'quota_recharge'")
        );
        assert!(source.contains("requires an active membership subscription"));
        assert!(source.contains("failed to load quota recharge replay"));
        assert!(source.contains("failed to begin subscription quota recharge transaction"));
    }

    #[test]
    fn realtime_expiry_guard_is_used_by_status_reads() {
        let source = include_str!("postgres.rs");
        assert!(source.contains("fn membership_expired"));
        assert!(source.contains("!membership_expired(&item.expires_at)"));
        assert!(source.contains("item.rank > 0"));
    }

    #[test]
    fn grace_period_is_preserved_and_reports_active_for_renewal() {
        assert_eq!("grace_period", membership_status_label("grace_period"));
        assert_eq!("active", membership_status_label("active"));
        // A grace row is the renewal window after `expires_at`: the info
        // projection must keep that status instead of masking it as expired,
        // and the status projection must report it active so checkout clients
        // send renew/upgrade rather than a fresh purchase.
        let source = include_str!("postgres.rs");
        assert!(source.contains("if membership.status == \"grace_period\""));
        assert!(source.contains("item.status == \"grace_period\""));
    }

    fn paid_seat_expansion_command(
        seats: i64,
        organization_subject_id: Option<&str>,
        organization_id: i64,
    ) -> FulfillPaidMembershipPurchaseCommand {
        let term_micros: i64 = 30 * 24 * 60 * 60 * 1_000_000;
        FulfillPaidMembershipPurchaseCommand {
            subject: AppMembershipSubject {
                tenant_id: 100001,
                organization_id,
                user_id: 42,
            },
            package_id: 21,
            order_id: "order-1".to_owned(),
            membership_id: "membership-order-1".to_owned(),
            order_no: "MB1".to_owned(),
            request_no: "REQUEST1".to_owned(),
            idempotency_key: "membership-purchase:fulfill:order-1".to_owned(),
            paid_at: "2026-07-26T00:30:00Z".to_owned(),
            action: MEMBERSHIP_PURCHASE_ACTION_ADD_SEATS.to_owned(),
            seats,
            paid_amount: 6500,
            currency_code: "CNY".to_owned(),
            organization_subject_id: organization_subject_id.map(str::to_owned),
            team_term: None,
            seat_expansion_quote: Some(crate::team_term::MembershipSeatExpansionQuote {
                quote_id: "quote-order-1".to_owned(),
                subscription_id: "membership-order-1".to_owned(),
                period_id: "membership-order-1-period".to_owned(),
                subscription_version: 3,
                term_version: 1,
                period_starts_at: "2026-07-26T00:00:00.000000Z".to_owned(),
                period_ends_at: "2026-08-25T00:00:00.000000Z".to_owned(),
                requested_at: "2026-07-26T00:00:00.000000Z".to_owned(),
                valid_until: "2026-07-26T01:00:00.000000Z".to_owned(),
                seat_unit_price_minor: 6500,
                currency_code: "CNY".to_owned(),
                added_seats: seats,
                total_time_micros: term_micros,
                remaining_time_micros: term_micros,
                formula_version: "seat-proration-v1".to_owned(),
                quoted_amount_minor: 32500,
            }),
        }
    }

    #[test]
    fn seat_expansion_command_reads_the_added_seats_and_the_order_identity() {
        let expansion =
            validate_paid_seat_expansion_command(&paid_seat_expansion_command(5, Some("org-1"), 0))
                .expect("valid seat expansion command");

        // `seats` is the number of seats to ADD, and the audit reason carries the
        // order id so a replayed order is recognised without changing the
        // contract metadata shape.
        assert_eq!(expansion.seats, 5);
        assert_eq!(expansion.organization_subject_id, "org-1");
        assert_eq!(expansion.audit_reason, "seat_purchase:order:order-1");

        // The raw organization subject wins; the numeric scope is the fallback.
        let numeric =
            validate_paid_seat_expansion_command(&paid_seat_expansion_command(1, None, 77))
                .expect("numeric organization scope");
        assert_eq!(numeric.organization_subject_id, "77");
    }

    #[test]
    fn seat_expansion_quote_rejects_payment_at_the_quote_boundary() {
        let mut command = paid_seat_expansion_command(5, Some("org-1"), 0);
        command.paid_at = "2026-07-26T01:00:00Z".to_owned();
        let error = validate_paid_seat_expansion_command(&command)
            .expect_err("payment after quote validity must be rejected");
        assert!(error.message().contains("seat_expansion_quote_expired"));
    }

    #[test]
    fn seat_expansion_quote_rejects_a_changed_added_seat_count() {
        let mut command = paid_seat_expansion_command(5, Some("org-1"), 0);
        command
            .seat_expansion_quote
            .as_mut()
            .expect("test quote")
            .added_seats = 6;
        assert!(validate_paid_seat_expansion_command(&command).is_err());
    }

    #[test]
    fn seat_expansion_term_version_change_is_stale() {
        let command = paid_seat_expansion_command(5, Some("org-1"), 0);
        let quote = command.seat_expansion_quote.as_ref().expect("test quote");
        let current = crate::team_term::CurrentMembershipTeamTerm {
            subscription_id: quote.subscription_id.clone(),
            period_id: quote.period_id.clone(),
            subscription_version: quote.subscription_version,
            seats_purchased: 10,
            seats_allocated: 3,
            period_starts_at: quote.period_starts_at.clone(),
            period_ends_at: quote.period_ends_at.clone(),
            term: Some(crate::team_term::MembershipTeamTerm {
                subscription_id: quote.subscription_id.clone(),
                period_id: quote.period_id.clone(),
                version: quote.term_version,
                period_starts_at: quote.period_starts_at.clone(),
                period_ends_at: quote.period_ends_at.clone(),
                seat_unit_price_minor: quote.seat_unit_price_minor,
                currency_code: quote.currency_code.clone(),
                seat_floor: 1,
                seat_ceiling: 100,
                seat_credit_monthly_amount: None,
                seat_credit_policy_version: None,
                source_order_id: "order-source".to_owned(),
                source_order_line_id: "line-source".to_owned(),
                source_requested_at: quote.requested_at.clone(),
                pricing_source: "test".to_owned(),
                captured_at: quote.requested_at.clone(),
            }),
        };
        assert!(seat_expansion_term_is_current(&current, quote));
        let mut newer = current.clone();
        newer.term.as_mut().expect("test term snapshot").version += 1;
        assert!(!seat_expansion_term_is_current(&newer, quote));
    }

    #[test]
    fn seat_expansion_command_rejects_non_positive_seats_and_personal_scope() {
        for seats in [0, -1] {
            assert!(
                validate_paid_seat_expansion_command(&paid_seat_expansion_command(
                    seats,
                    Some("org-1"),
                    0,
                ))
                .is_err(),
                "add_seats must reject a seat quantity of {seats}"
            );
        }
        // No organization subject at all: seat expansion cannot target a
        // personal subscription.
        let personal =
            validate_paid_seat_expansion_command(&paid_seat_expansion_command(3, None, 0));
        let error = personal.expect_err("personal scope must be rejected");
        assert_eq!(
            *error.kind(),
            sdkwork_contract_service::CommerceServiceErrorKind::Conflict
        );
        assert!(error
            .message()
            .contains("team_subscription_inactive: seat expansion requires an organization scope"));
    }

    #[test]
    fn seat_expansion_increment_keeps_the_period_and_writes_the_contract_audit() {
        let source = include_str!("postgres.rs");

        // Branching happens before the new-subscription path so `renew` and
        // `purchase` stay untouched.
        let branch = source
            .find("eq_ignore_ascii_case(MEMBERSHIP_PURCHASE_ACTION_ADD_SEATS)")
            .expect("add_seats branch");
        let subscription_path = source
            .find("let purchase = paid_membership_purchase_submit_command(&command)?;")
            .expect("new-subscription fulfilment path");
        assert!(branch < subscription_path);

        // The increment only grows `seats_purchased`; the period, the pointer
        // column and `seats_used` are never rewritten. The licensed period is
        // derived by time at the paid instant and matched to the immutable
        // current-term quote, so a renewal-boundary promotion cannot make a
        // valid paid expansion fail on the not-yet-promoted pointer column.
        assert!(source.contains("SET seats_purchased = seats_purchased + $1,"));
        let increment = source
            .find("SET seats_purchased = seats_purchased + $1,")
            .expect("seat increment");
        let update_tail = &source[increment..(increment + 500).min(source.len())];
        let update_set = &update_tail[..update_tail
            .find("WHERE id = $3")
            .expect("seat expansion update predicate")];
        assert!(!update_tail.contains("starts_at"));
        assert!(!update_tail.contains("expires_at ="));
        assert!(!update_set.contains("current_period_id"));
        assert!(!update_set.contains("seats_used"));

        // Only an active, current, paid organization term is expanded. Grace is
        // not a valid period for a new commercial quote or fulfillment.
        assert!(source.contains("AND subject_type = 'organization'"));
        assert!(update_tail.contains("AND status = 'active'"));
        assert!(update_tail.contains("AND version = $5"));
        assert!(!update_tail.contains("current_period_id"));
        assert!(source.contains("subscription.current_period_id != expansion.quote.period_id"));
        assert!(source.contains("mp.starts_at <= CAST($5 AS TIMESTAMPTZ)"));
        // Plan/package compatibility is verified before the increment.
        assert!(source.contains(
            "subscription_plan_id != plan_storage_id && subscription_package_id != package_storage_id"
        ));
        // The audit row is `seat_purchase` with the contract metadata.
        assert!(source.contains("'seat_purchase', NULL, NULL, NULL,"));
        assert!(source.contains("\"mode\": MEMBERSHIP_PURCHASE_ACTION_ADD_SEATS"));
        // Replay never double-adds: the audit reason is checked before the update.
        let replay_guard = source
            .find("seat_expansion_already_applied(")
            .expect("seat expansion replay guard");
        assert!(replay_guard < increment);
        assert!(source.contains("if updated.rows_affected() != 1 {"));
    }

    fn seat(row_id: &str, user_id: &str) -> (String, String) {
        (row_id.to_owned(), user_id.to_owned())
    }

    #[test]
    fn departed_seat_selector_keeps_only_users_iam_no_longer_reports() {
        let assignments = vec![seat("a1", "u-1"), seat("a2", "u-2"), seat("a3", "u-3")];
        // u-2 left the organization: exactly one assignment is stale.
        let active = vec!["u-1".to_owned(), "u-3".to_owned()];
        assert_eq!(
            departed_seat_assignments(&assignments, &active),
            vec![seat("a2", "u-2")],
        );
    }

    #[test]
    fn departed_seat_selector_is_empty_when_every_member_is_active() {
        let assignments = vec![seat("a1", "u-1"), seat("a2", "u-2")];
        let active = vec!["u-1".to_owned(), "u-2".to_owned()];
        // This is the idempotent second sweep: nothing is stale, so the caller
        // writes no revocation and answers `revokedCount = 0`.
        assert!(departed_seat_assignments(&assignments, &active).is_empty());
    }

    #[test]
    fn departed_seat_selector_revokes_everything_when_iam_reports_no_members() {
        let assignments = vec![seat("a1", "u-1"), seat("a2", "u-2")];
        assert_eq!(
            departed_seat_assignments(&assignments, &[]),
            assignments,
            "an empty active-member answer means every assigned user departed",
        );
        // An empty ledger is the other idempotent case: no rows, no work.
        assert!(departed_seat_assignments(&[], &["u-1".to_owned()]).is_empty());
    }

    #[test]
    fn paid_purchase_term_end_keeps_the_package_day_count() {
        let end =
            resolve_membership_term_end("2026-01-01 00:00:00", 30, None).expect("package duration");
        assert_eq!(end, "2026-01-31 00:00:00");
    }

    #[test]
    fn operator_term_end_uses_calendar_months_and_years() {
        // A one-month trial opened on Jan 31 must not roll into March.
        let month = resolve_membership_term_end(
            "2026-01-31 00:00:00",
            30,
            Some(&MembershipTermDuration {
                unit: "month".to_owned(),
                value: 1,
            }),
        )
        .expect("month term");
        assert_eq!(month, "2026-02-28 00:00:00");

        // A leap-day yearly term clamps to the next year's last day of February.
        let year = resolve_membership_term_end(
            "2024-02-29 00:00:00",
            365,
            Some(&MembershipTermDuration {
                unit: "year".to_owned(),
                value: 1,
            }),
        )
        .expect("year term");
        assert_eq!(year, "2025-02-28 00:00:00");

        let days = resolve_membership_term_end(
            "2026-01-01 00:00:00",
            30,
            Some(&MembershipTermDuration {
                unit: "day".to_owned(),
                value: 7,
            }),
        )
        .expect("day term");
        assert_eq!(days, "2026-01-08 00:00:00");
    }

    #[test]
    fn operator_term_validation_rejects_units_and_lengths_outside_the_contract() {
        let invalid = MembershipTermDuration {
            unit: "week".to_owned(),
            value: 1,
        };
        assert!(invalid.validate().is_err());
        assert!(MembershipTermDuration {
            unit: "month".to_owned(),
            value: 0,
        }
        .validate()
        .is_err());
        assert!(MembershipTermDuration {
            unit: "year".to_owned(),
            value: 11,
        }
        .validate()
        .is_err());
        assert!(MembershipTermDuration {
            unit: "day".to_owned(),
            value: MembershipTermDuration::MAX_TERM_DAYS + 1,
        }
        .validate()
        .is_err());
    }

    #[test]
    fn operator_grant_rejects_missing_identity_and_oversized_notes() {
        let command = AdminGrantTeamSubscriptionCommand {
            subject: AdminMembershipSubject {
                tenant_id: 100001,
                organization_id: 0,
                organization_subject_id: String::new(),
                operator_id: 7,
                operator_type: 1,
            },
            organization_id: " ".to_owned(),
            package_id: 1,
            seats: 1,
            extend_existing: true,
            reason: None,
            request_id: "req-1".to_owned(),
            requested_at: "2026-01-01 00:00:00".to_owned(),
        };
        assert!(validate_admin_team_grant(&command).is_err());

        let mut command = AdminGrantTeamSubscriptionCommand {
            organization_id: "1001".to_owned(),
            request_id: "req with space".to_owned(),
            ..command
        };
        assert!(validate_admin_team_grant(&command).is_err());
        command.request_id = "req-1".to_owned();
        command.reason = Some("x".repeat(201));
        assert!(validate_admin_team_grant(&command).is_err());
    }

    #[test]
    fn admin_monthly_team_credit_policy_requires_a_team_and_a_version() {
        let mutation =
            |amount: Option<i64>, version: Option<&str>| crate::AdminMembershipPackageMutation {
                category: "token".to_owned(),
                code: "team-package".to_owned(),
                package_group_id: "group".to_owned(),
                plan_id: "plan".to_owned(),
                billing_cycle: "month".to_owned(),
                name: "Team".to_owned(),
                price_amount: "99.00".to_owned(),
                currency_code: "CNY".to_owned(),
                duration_days: 30,
                discount: 100,
                status: "active".to_owned(),
                seat_credit_monthly_amount: amount,
                seat_credit_policy_version: version.map(str::to_owned),
            };
        assert!(validate_admin_package_seat_credit_mutation(
            &mutation(Some(2000), Some("policy-v1")),
            "team"
        )
        .is_ok());
        assert!(
            validate_admin_package_seat_credit_mutation(&mutation(Some(2000), None), "team")
                .is_err()
        );
        assert!(validate_admin_package_seat_credit_mutation(
            &mutation(Some(2000), Some("policy-v1")),
            "personal"
        )
        .is_err());
        assert!(validate_admin_package_seat_credit_mutation(
            &mutation(Some(-1), Some("policy-v1")),
            "team"
        )
        .is_err());
        assert!(validate_admin_package_seat_credit_mutation(&mutation(None, None), "team").is_ok());
    }

    #[test]
    fn admin_team_grant_projects_string_plane_organization_subject_to_numeric_scope() {
        let organization = "iamorg-500e6f87-aca2-4731-b4e3-087f9ecb0249";
        assert_eq!(
            parse_membership_numeric_organization_scope(organization),
            2904049576270590581
        );
        assert_eq!(parse_membership_numeric_organization_scope("200001"), 200001);
        assert_eq!(parse_membership_numeric_organization_scope("0"), 0);
        assert_eq!(parse_membership_numeric_organization_scope("  "), 0);
    }

    #[test]
    fn fulfillment_organization_text_prefers_the_raw_organization_subject() {
        assert_eq!(
            membership_organization_subject_text(
                Some("iamorg-500e6f87-aca2-4731-b4e3-087f9ecb0249"),
                2904049576270590581
            ),
            "iamorg-500e6f87-aca2-4731-b4e3-087f9ecb0249"
        );
        assert_eq!(membership_organization_subject_text(None, 200001), "200001");
        assert_eq!(membership_organization_subject_text(Some("  "), 0), "0");
    }
}
