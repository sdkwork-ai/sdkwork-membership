use std::future::Future;
use std::pin::Pin;

use sdkwork_contract_service::CommerceServiceError;
use sdkwork_utils_rust::{SdkWorkCommandData, SdkWorkPageData};
use serde::{Deserialize, Serialize};

pub use crate::pagination::MembershipListQuery as AppMembershipListQuery;

/// Membership category vocabulary (wire/storage values).
///
/// The catalog is classified into plan families: `token` (Token Plan
/// compute-credit plans), `community` (circle/community membership plans),
/// and `investment` (angel-investor qualification plans). Future categories
/// are added here and in the matching database CHECK constraints via
/// migration.
pub const MEMBERSHIP_CATEGORIES: [&str; 3] = ["token", "community", "investment"];

/// Returns true when `value` is a declared membership category.
pub fn is_valid_membership_category(value: &str) -> bool {
    MEMBERSHIP_CATEGORIES.contains(&value)
}

/// Catalog lifecycle status vocabulary shared by plan, package group, and
/// package rows. `disabled` is the soft-delete marker written by admin
/// delete commands.
pub const MEMBERSHIP_CATALOG_STATUSES: [&str; 3] = ["active", "inactive", "disabled"];

/// Billing / recurrence cycle vocabulary for package groups and packages.
pub const MEMBERSHIP_BILLING_CYCLES: [&str; 6] =
    ["once", "day", "week", "month", "quarter", "year"];

/// Benefit type vocabulary for benefit definitions.
pub const MEMBERSHIP_BENEFIT_TYPES: [&str; 5] = ["points", "feature", "queue", "quota", "service"];

/// Subscription status vocabulary aligned with the domain state machine.
pub const MEMBERSHIP_SUBSCRIPTION_STATUSES: [&str; 6] = [
    "pending",
    "pending_activation",
    "active",
    "grace_period",
    "expired",
    "cancelled",
];

/// Catalog audience vocabulary: `personal` catalog rows serve a single user,
/// `team` rows serve an organization with licensed seats, `angel` rows sell an
/// angel-investor qualification, and `board` rows sell private-board community
/// membership. Angel and board rows never grant a compute membership and are
/// never licensed per seat. The app catalog `audience` query defaults to
/// `personal`.
pub const MEMBERSHIP_AUDIENCES: [&str; 4] = ["personal", "team", "angel", "board"];

/// Qualification type vocabulary: `investor` carries angel-investor rights,
/// `enterprise` carries organization capabilities, `membership` carries a
/// generic membership status, and `service` carries a service entitlement.
pub const MEMBERSHIP_QUALIFICATION_TYPES: [&str; 4] =
    ["investor", "enterprise", "membership", "service"];

/// Returns true when `value` is a declared qualification type.
pub fn is_valid_membership_qualification_type(value: &str) -> bool {
    MEMBERSHIP_QUALIFICATION_TYPES.contains(&value)
}

/// Returns true when `value` is a declared catalog audience.
pub fn is_valid_membership_audience(value: &str) -> bool {
    MEMBERSHIP_AUDIENCES.contains(&value)
}

/// Purchase recurrence cycles that renew without a new buying decision.
///
/// `once` (and the prepaid `day`/`week` passes) model a one-time purchase; the
/// calendar cycles model a subscription. Admin surfaces classify a catalog row
/// by this split, so the two vocabularies must stay aligned with
/// [`MEMBERSHIP_BILLING_CYCLES`].
pub const MEMBERSHIP_SUBSCRIPTION_BILLING_CYCLES: [&str; 3] = ["month", "quarter", "year"];

/// Returns true when `value` is a recurring subscription cycle.
pub fn is_subscription_billing_cycle(value: &str) -> bool {
    MEMBERSHIP_SUBSCRIPTION_BILLING_CYCLES.contains(&value)
}

/// Purchase-model filter vocabulary for admin plan lists.
///
/// `mixed` plans (sold both ways) intentionally match neither constant
/// exclusively: the SQL filter is an existential check per model, so a mixed
/// plan appears in both views.
pub const MEMBERSHIP_PURCHASE_MODELS: [&str; 2] = ["subscription", "one_time"];

/// Returns true when `value` is a declared purchase-model filter.
pub fn is_valid_membership_purchase_model(value: &str) -> bool {
    MEMBERSHIP_PURCHASE_MODELS.contains(&value)
}

/// Returns true when a plan audience change must be refused.
///
/// A plan may only change audience while nothing is selling it: every package
/// inherits its audience from its billing-period group and must match the plan
/// it sells, so flipping the plan while packages remain would leave a catalog
/// that can no longer pass its own package validation.
pub fn plan_audience_change_conflicts(
    current_audience: &str,
    requested_audience: &str,
    sellable_package_count: i64,
) -> bool {
    current_audience != requested_audience && sellable_package_count > 0
}

/// Returns true when `value` is a declared billing / recurrence cycle.
pub fn is_valid_membership_billing_cycle(value: &str) -> bool {
    MEMBERSHIP_BILLING_CYCLES.contains(&value)
}

/// Default recurrence cycle for a package duration when the caller does not
/// declare one explicitly.
///
/// Durations never imply `once`: a one-time purchase is a commercial decision,
/// not a duration, so it must always be sent explicitly.
pub fn default_billing_cycle_for_duration(duration_days: i64) -> &'static str {
    match duration_days {
        365.. => "year",
        90..=364 => "quarter",
        30..=89 => "month",
        7..=29 => "week",
        _ => "day",
    }
}

/// Seat policy vocabulary as stored and read. `strict` refuses assignments
/// beyond `seats_purchased`; `flex_overflow` is a legacy value kept readable so
/// existing rows and overviews stay compatible. New assignments never overflow
/// under either value, and a policy update may only enable `strict`.
pub const MEMBERSHIP_SEAT_POLICIES: [&str; 2] = ["strict", "flex_overflow"];

/// Returns true when `value` is a declared seat policy (including the legacy
/// `flex_overflow` read value).
pub fn is_valid_membership_seat_policy(value: &str) -> bool {
    MEMBERSHIP_SEAT_POLICIES.contains(&value)
}

/// Policies a policy-update command may enable. `flex_overflow` stays readable
/// for legacy rows but can no longer be enabled: team seats are capped at
/// `seats_purchased` and the only expansion action is `add_seats`.
pub const MEMBERSHIP_SEAT_POLICY_UPDATES: [&str; 1] = ["strict"];

/// Returns true when `value` is a seat policy a policy update may enable.
pub fn is_valid_membership_seat_policy_update(value: &str) -> bool {
    MEMBERSHIP_SEAT_POLICY_UPDATES.contains(&value)
}

/// Typed validation for a seat policy update target.
///
/// The rejection keeps the stable `invalid_seat_policy` reason prefix so HTTP
/// adapters can map it to a 400 without parsing prose.
pub fn validate_membership_seat_policy_update(value: &str) -> Result<(), CommerceServiceError> {
    if is_valid_membership_seat_policy_update(value) {
        return Ok(());
    }
    Err(CommerceServiceError::validation(
        "invalid_seat_policy: team seat policy must be strict; flex_overflow cannot be enabled",
    ))
}

/// Seat assignment lifecycle vocabulary.
///
/// `active` and `suspended` both occupy a licensed seat. Suspension is the
/// retained placeholder written when the team subscription finally expires
/// (after grace); renewal revalidates only these rows before restoring them to
/// `active`. `revoked` is the closed history row (manual release or system
/// closure) and no longer occupies capacity.
pub const MEMBERSHIP_SEAT_ASSIGNMENT_STATES: [&str; 3] = ["active", "suspended", "revoked"];

/// Claim lifecycle states. A claim supports an occupied grant while `active`;
/// `released` is an explicit single-seat release and `revoked` a system/source
/// loss. Closed claims stay as history (a released LOGIN claim may be followed
/// by another one on the next login trigger).
pub const MEMBERSHIP_SEAT_CLAIM_STATES: [&str; 3] = ["active", "released", "revoked"];
/// Support-source kinds for an occupied commercial team seat.
pub const MEMBERSHIP_SEAT_SOURCE_TYPES: [&str; 4] =
    ["direct", "dept_auto", "dept_login", "external"];
/// Department allocation policy trigger kinds.
pub const MEMBERSHIP_SEAT_ALLOCATION_TYPES: [&str; 2] = ["auto", "login"];
/// Department allocation policy lifecycle.
pub const MEMBERSHIP_SEAT_POLICY_STATES: [&str; 2] = ["active", "deleted"];
/// Per-subscription blacklist lifecycle.
pub const MEMBERSHIP_SEAT_BLACKLIST_STATES: [&str; 2] = ["active", "removed"];
/// Why a covered, eligible member was not allocated an auto seat.
pub const MEMBERSHIP_SEAT_UNMET_REASONS: [&str; 1] = ["capacity_exhausted"];

/// Paid-order action that expands an existing organization subscription's
/// licensed seat capacity.
///
/// `add_seats` is fulfilled by incrementing
/// `membership_subscription.seats_purchased` for the buyer organization's
/// active current paid subscription of the same plan family. It requires an
/// immutable term snapshot and matching order quote. It never creates
/// a new subscription or period, never touches `starts_at`/`expires_at`/
/// `current_period_id`, and never changes `seats_used`; the audit row is written
/// as `seat_purchase` with metadata `{"seats":N,"mode":"add_seats"}`.
///
/// `renew` remains the period-extension action, so "buy more seats" can no
/// longer reuse it.
pub const MEMBERSHIP_PURCHASE_ACTION_ADD_SEATS: &str = "add_seats";

/// Static catalog enum reference served to admin surfaces as the single
/// source of truth for dropdown options (kept in sync with the database
/// CHECK constraints).
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminMembershipCatalogMeta {
    pub categories: Vec<String>,
    /// Catalog audience vocabulary (`personal` | `team` | `angel`).
    pub audiences: Vec<String>,
    pub plan_statuses: Vec<String>,
    pub package_statuses: Vec<String>,
    pub package_group_statuses: Vec<String>,
    pub billing_cycles: Vec<String>,
    pub benefit_types: Vec<String>,
    /// Qualification type vocabulary (`investor` | `enterprise` |
    /// `membership` | `service`).
    pub qualification_types: Vec<String>,
    pub subscription_statuses: Vec<String>,
}

/// Builds the admin catalog enum reference.
pub fn admin_membership_catalog_meta() -> AdminMembershipCatalogMeta {
    AdminMembershipCatalogMeta {
        categories: MEMBERSHIP_CATEGORIES
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        audiences: MEMBERSHIP_AUDIENCES
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        plan_statuses: MEMBERSHIP_CATALOG_STATUSES
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        package_statuses: MEMBERSHIP_CATALOG_STATUSES
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        package_group_statuses: MEMBERSHIP_CATALOG_STATUSES
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        billing_cycles: MEMBERSHIP_BILLING_CYCLES
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        benefit_types: MEMBERSHIP_BENEFIT_TYPES
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        qualification_types: MEMBERSHIP_QUALIFICATION_TYPES
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        subscription_statuses: MEMBERSHIP_SUBSCRIPTION_STATUSES
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
    }
}

pub type AppMembershipResult<T> = Result<T, CommerceServiceError>;

pub type AppMembershipReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = AppMembershipResult<T>> + Send + 'a>>;
pub type AppMembershipCommandFuture<'a> =
    Pin<Box<dyn Future<Output = AppMembershipResult<AppMembershipPurchaseOutcome>> + Send + 'a>>;
pub type AppMembershipFulfillmentFuture<'a> = Pin<
    Box<dyn Future<Output = AppMembershipResult<FulfillMembershipPurchaseOutcome>> + Send + 'a>,
>;
pub type CouponSubscriptionFulfillmentFuture<'a> = Pin<
    Box<dyn Future<Output = AppMembershipResult<CouponSubscriptionFulfillmentOutcome>> + Send + 'a>,
>;
pub type SubscriptionQuotaConsumptionFuture<'a> = Pin<
    Box<dyn Future<Output = AppMembershipResult<SubscriptionQuotaConsumptionOutcome>> + Send + 'a>,
>;
pub type SubscriptionQuotaRechargeFuture<'a> = Pin<
    Box<dyn Future<Output = AppMembershipResult<SubscriptionQuotaRechargeOutcome>> + Send + 'a>,
>;
pub type AdminMembershipFuture<'a, T> =
    Pin<Box<dyn Future<Output = AppMembershipResult<T>> + Send + 'a>>;

pub trait AppMembershipEntityIdGenerator {
    fn generate_entity_id(&self) -> AppMembershipResult<String>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppMembershipSubject {
    pub tenant_id: i64,
    pub organization_id: i64,
    pub user_id: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppMembershipPointsHistoryQuery {
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub cursor: Option<String>,
}

impl AppMembershipPointsHistoryQuery {
    pub fn limit(&self) -> i64 {
        self.page_size.unwrap_or(20).clamp(1, 200)
    }

    pub fn offset(&self) -> i64 {
        let page = self.page.unwrap_or(1).max(1);
        (page - 1) * self.limit()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminMembershipSubject {
    pub tenant_id: i64,
    /// Numeric organization scope projected from the verified organization
    /// subject. `0` is the tenant-level sentinel.
    pub organization_id: i64,
    /// Raw verified organization subject (`iamorg-<uuid>` or a numeric id).
    /// Empty for a tenant-level operator. Membership team rows key on this
    /// value, never on the numeric projection.
    pub organization_subject_id: String,
    pub operator_id: i64,
    pub operator_type: i32,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppMembershipBenefitItem {
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub id: i64,
    pub name: String,
    pub benefit_key: Option<String>,
    pub r#type: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub claimed: bool,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    pub usage_limit: Option<i64>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    pub used_count: Option<i64>,
    /// Raw text value of the benefit grant quantity. Used for non-numeric
    /// comparison table cells like "2K", "4K/8K", "8折算力积分", "标准生成通道".
    /// When the grant_quantity is a pure number, display_value is None and
    /// usage_limit holds the parsed integer. When it is a text value,
    /// usage_limit is None and display_value holds the raw text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_value: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppMembershipPlanItem {
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub id: i64,
    /// Catalog classification of this plan (`token` | `community`).
    pub category: String,
    pub name: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub rank: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    pub required_points: Option<i64>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub badge: Option<String>,
    pub visible_on_storefront: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppMembershipInfoResponse {
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub plan_rank: i64,
    pub plan_name: String,
    pub membership_status: String,
    pub started_at: Option<String>,
    pub expires_at: Option<String>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    pub remaining_days: Option<i64>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    pub total_days: Option<i64>,
    pub total_spent: Option<String>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    pub points: Option<i64>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    pub growth_value: Option<i64>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    pub upgrade_growth_value: Option<i64>,
    pub benefits: Vec<AppMembershipBenefitItem>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppMembershipStatusResponse {
    pub active: bool,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub plan_rank: i64,
    pub expires_at: Option<String>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    pub point_balance: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppMembershipPackageItem {
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub id: i64,
    /// Catalog package group this package belongs to, as served by
    /// `AppMembershipPackageGroupItem.id` (the group's external id).
    ///
    /// Hosts use it to pick the package that belongs to the billing-cycle group
    /// the buyer selected, instead of inferring the cycle from `recurrence_cycle`.
    pub package_group_id: String,
    /// Catalog classification of this package (`token` | `community`),
    /// snapshotted from its package group.
    pub category: String,
    /// Catalog audience of this package (`personal` | `team`).
    pub audience: String,
    pub name: String,
    pub description: Option<String>,
    pub price: String,
    pub original_price: Option<String>,
    /// Per-seat pricing mode: `package` (one price for the whole package) or
    /// `seat` (price is the unit price of one seat for one billing period).
    pub price_unit: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub point_amount: i64,
    /// Platform AI quota gifted with this purchase, snapshotted from the plan.
    ///
    /// Angel membership uses this to show the tier's gifted quota (Gold 20,000,
    /// Diamond 100,000) on the purchase card; it is separate from
    /// `point_amount`, which is the per-seat points allowance.
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub gift_quota_points: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub duration_days: i64,
    pub plan_name: Option<String>,
    /// Storage id of the plan this package grants.
    pub plan_id: String,
    /// Plan rank as served by `AppMembershipPlanItem.id`.
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub plan_rank: i64,
    /// Billing recurrence of this package (`once` | `day` | `week` | `month` | `quarter` | `year`).
    pub recurrence_cycle: Option<String>,
    /// Minimum purchasable seat quantity for per-seat team packages.
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seat_min: i64,
    /// Maximum purchasable seat quantity for per-seat team packages.
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seat_max: i64,
    /// Membership points every assigned seat receives per billing period.
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seat_points_amount: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub sort_weight: i64,
    pub recommended: bool,
    pub tags: Vec<String>,
    /// Visibility policy for storefront browsing, independent of selling/entitlements.
    pub visible_on_storefront: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppMembershipPackageGroupItem {
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub id: i64,
    /// Catalog classification of this group (`token` | `community`).
    pub category: String,
    /// Catalog audience of this group (`personal` | `team`).
    pub audience: String,
    pub name: String,
    pub description: Option<String>,
    /// Billing cycle of this group (`once` | `day` | `week` | `month` | `quarter` | `year`).
    pub billing_cycle: Option<String>,
    /// Billing duration in days for this group.
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub duration_days: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub sort_weight: i64,
    pub packages: Vec<AppMembershipPackageItem>,
}

/// One tier in the public qualification program projection.
///
/// `max_members == 0` means the tier has no cap; `purchasable` folds the
/// program switch and this tier's cap into the answer the purchase card needs.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppMembershipProgramTier {
    /// Plan rank the tier's packages carry.
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub plan_rank: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub max_members: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub member_count: i64,
    pub purchasable: bool,
}

/// Public qualification program projection used by the purchase surface.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MembershipProgramContact {
    pub wecom_qr_url: Option<String>,
    pub wecom_id: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppMembershipProgramItem {
    /// Qualification audience (`angel` | `board`).
    pub audience: String,
    pub enabled: bool,
    pub tiers: Vec<AppMembershipProgramTier>,
    pub contact: MembershipProgramContact,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppMembershipPointsBalanceResponse {
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub points: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub available_points: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub frozen_points: i64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppMembershipPointsHistoryItem {
    pub id: String,
    pub change_type: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub change_points: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    pub balance_before_points: Option<i64>,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub balance_after_points: i64,
    pub source_type: String,
    pub remark: Option<String>,
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppMembershipDailyRewardStatusResponse {
    pub can_claim: bool,
    pub claimed_today: bool,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub consecutive_days: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub total_days: i64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppMembershipDailyRewardResponse {
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub reward_points: i64,
    pub claimed_at: Option<String>,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub consecutive_days: i64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppMembershipPrivilegeUsageResponse {
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub speed_up_used: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub speed_up_limit: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub priority_queue_used: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub priority_queue_limit: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub exclusive_model_used: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub exclusive_model_limit: i64,
}

/// Calendar length of an operator-issued subscription term.
///
/// The paid purchase path derives its term from the package's
/// `duration_days`; an operator grant may instead name a calendar duration so
/// a one-year trial ends on the same calendar day next year rather than 365
/// fixed days later.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MembershipTermDuration {
    /// `day` | `month` | `year`.
    pub unit: String,
    /// Positive term length in `unit` steps.
    pub value: i64,
}

impl MembershipTermDuration {
    /// Upper bound accepted for a calendar term, in days.
    ///
    /// Ten years keeps a single grant inside a commercially sane window and
    /// guarantees the expiry arithmetic cannot overflow.
    pub const MAX_TERM_DAYS: i64 = 3_650;

    /// Validates the unit vocabulary and the per-unit bounds.
    pub fn validate(&self) -> Result<(), CommerceServiceError> {
        let unit = self.unit.trim().to_ascii_lowercase();
        let max_value = match unit.as_str() {
            "day" => Self::MAX_TERM_DAYS,
            "month" => 120,
            "year" => 10,
            _ => {
                return Err(CommerceServiceError::validation(
                    "membership term unit must be day, month, or year",
                ))
            }
        };
        if self.value < 1 || self.value > max_value {
            return Err(CommerceServiceError::validation(
                "membership term length is outside the accepted range",
            ));
        }
        Ok(())
    }

    /// Normalizes the unit to its storage vocabulary.
    pub fn normalized_unit(&self) -> String {
        self.unit.trim().to_ascii_lowercase()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmitMembershipPurchaseCommand {
    pub subject: AppMembershipSubject,
    pub package_id: i64,
    pub order_uuid: String,
    pub membership_uuid: String,
    pub order_no: String,
    pub idempotency_key: String,
    pub requested_at: String,
    pub action: String,
    /// Purchased seat quantity for a team (organization) plan order; `1` for
    /// every personal purchase. Team fulfillment multiplies the entitlement
    /// grant quantity by this value.
    pub seats: i64,
    /// Raw IAM organization id carried by the order. When absent, the numeric
    /// organization scope of `subject` is used as the subscription
    /// `subject_id`.
    pub organization_subject_id: Option<String>,
    /// Operator-issued term length. `None` keeps the package duration; the
    /// admin "open seat subscription" command sets a calendar duration.
    pub duration_override: Option<MembershipTermDuration>,
    /// Post-expiry grace in days. `None` keeps the standard seven-day grace;
    /// an operator trial passes `Some(0)` so it stops exactly at `expires_at`.
    pub grace_days_override: Option<i64>,
    /// When true, `seats` is always the exact seat total, even when it is `1`.
    /// The paid renewal path keeps it false so an omitted quantity preserves
    /// the existing pool; renew/upgrade reject any other total because only the
    /// `add_seats` action may change the licensed seat quantity.
    pub seats_explicit: bool,
    /// Commercial term facts from the immutable paid-order snapshot. Required
    /// for a paid team purchase/renewal/upgrade; operator/coupon grants may
    /// leave it absent, in which case the term has no price snapshot.
    pub team_term: Option<crate::team_term::MembershipTeamTermCapture>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FulfillMembershipPurchaseCommand {
    pub subject: AppMembershipSubject,
    /// Raw IAM organization subject from the order. Team subscription rows and
    /// their periods key `organization_id`/`subject_id` on this value; the
    /// numeric `subject.organization_id` scope is only the fallback for
    /// personal rows and legacy callers.
    pub organization_subject_id: Option<String>,
    pub order_id: String,
    pub request_no: String,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FulfillPaidMembershipPurchaseCommand {
    pub subject: AppMembershipSubject,
    pub package_id: i64,
    pub order_id: String,
    pub membership_id: String,
    pub order_no: String,
    pub request_no: String,
    pub idempotency_key: String,
    pub paid_at: String,
    pub action: String,
    /// Seat quantity from the paid order (team plans). Must be at least 1 and
    /// is ignored by personal plans, which always license a single seat.
    ///
    /// For `action = "add_seats"` this is the number of seats to ADD to the
    /// organization's existing subscription (`seats_purchased += seats`), not the
    /// resulting seat total.
    pub seats: i64,
    /// Raw IAM organization id from the paid order. Used as the subscription
    /// `subject_id` when the purchased plan audience is `team`.
    pub organization_subject_id: Option<String>,
    /// 订单优惠后的实付金额，单位为该币种的最小货币单位。
    pub paid_amount: i64,
    /// 实付金额的 ISO 4217 币种代码。
    pub currency_code: String,
    /// Paid-order snapshot used to freeze a new team term. Never sourced from
    /// the mutable membership catalog.
    pub team_term: Option<crate::team_term::MembershipTeamTermCapture>,
    /// Immutable order quote proof required for paid `add_seats` fulfillment.
    pub seat_expansion_quote: Option<crate::team_term::MembershipSeatExpansionQuote>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FulfillMembershipPurchaseOutcome {
    pub accepted: bool,
    pub replayed: bool,
    pub fulfillment_status: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppMembershipPurchaseOutcome {
    pub request_no: String,
    pub order_id: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub package_id: i64,
    pub package_name: String,
    pub amount: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub duration_days: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub target_plan_rank: i64,
    pub target_plan_name: String,
    pub status: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
/// One qualification a plan grants (for example the angel-investor
/// qualification or an enterprise organization capability).
///
/// Qualifications are not consumable balances: they describe a status or
/// capability that fulfillment snapshots into `membership_qualification_grant`
/// for the buying subject.
pub struct AdminMembershipQualificationItem {
    /// Stable qualification code referenced by grants and audit rows.
    pub code: String,
    pub name: String,
    /// `investor` | `enterprise` | `membership` | `service`.
    pub qualification_type: String,
    pub description: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminMembershipPlanItem {
    pub id: String,
    /// Catalog classification (`token` | `community` | `investment`).
    pub category: String,
    /// Catalog audience (`personal` | `team` | `angel`).
    ///
    /// A plan sells to exactly one audience: `personal` levels are bought by a
    /// single user, `team` levels are bought by an organization and licensed
    /// per seat.
    pub audience: String,
    pub code: String,
    pub name: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub rank: i64,
    pub benefits: Vec<AppMembershipBenefitItem>,
    /// Qualifications this plan grants to the buying subject.
    pub qualifications: Vec<AdminMembershipQualificationItem>,
    /// Platform AI quota gifted with a purchase; `0` means no gift.
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub gift_quota_points: i64,
    /// Number of non-disabled packages that sell this plan.
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub package_count: i64,
    /// Distinct purchase recurrence cycles (`once` | `day` | `week` | `month` |
    /// `quarter` | `year`) of the packages that sell this plan, in canonical
    /// order.
    ///
    /// Admin surfaces derive the purchase model from this coverage: a plan whose
    /// coverage is limited to `once` is a one-time purchase plan, while any
    /// recurring cycle (`month`/`quarter`/`year`) makes it a subscription plan.
    pub billing_cycles: Vec<String>,
    pub status: String,
    pub visible_on_storefront: bool,
    pub description: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminMembershipPackageItem {
    pub id: String,
    /// Catalog classification (`token` | `community`), consistent with the
    /// package's group and plan.
    pub category: String,
    /// Catalog audience (`personal` | `team`), inherited from the package group.
    pub audience: String,
    /// Purchase recurrence cycle (`once` | `day` | `week` | `month` |
    /// `quarter` | `year`). `once` marks a one-time purchase; the calendar
    /// cycles mark a subscription.
    pub billing_cycle: String,
    /// Backend-assigned package external id (the `packageId` order creation
    /// resolves by external id).
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub external_id: i64,
    pub code: String,
    pub package_group_id: String,
    pub plan_id: String,
    pub name: String,
    pub price_amount: String,
    pub currency_code: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub duration_days: i64,
    /// Minimum purchasable seat quantity for per-seat team packages.
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seat_min: i64,
    /// Maximum purchasable seat quantity for per-seat team packages.
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seat_max: i64,
    /// Membership points every assigned seat receives per billing period.
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seat_points_amount: i64,
    /// Optional monthly team Credits per seat. `None` keeps the legacy
    /// package-period points behavior.
    #[serde(with = "sdkwork_utils_rust::serde_int64::option")]
    #[serde(rename = "seatMonthlyCreditQuantity")]
    pub seat_credit_monthly_amount: Option<i64>,
    pub seat_credit_policy_version: Option<String>,
    pub discount: i64,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminMembershipPackageGroupItem {
    pub id: String,
    /// Catalog classification (`token` | `community`).
    pub category: String,
    /// Catalog audience (`personal` | `team`). Packages in this group inherit it.
    pub audience: String,
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub billing_cycle: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub duration_days: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub sort_weight: i64,
    pub status: String,
}

/// One tier in the operator program read model.
///
/// `max_members == 0` means no cap. `member_count` counts distinct users whose
/// non-expired subscription on this plan reserves a place.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminMembershipProgramTier {
    pub plan_id: String,
    pub plan_code: String,
    pub name: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub rank: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub max_members: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub member_count: i64,
}

/// Tenant-scoped qualification program read model for operators.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminMembershipProgramItem {
    /// Qualification audience (`angel` | `board`).
    pub audience: String,
    pub enabled: bool,
    pub tiers: Vec<AdminMembershipProgramTier>,
    pub contact: MembershipProgramContact,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminMembershipMemberItem {
    pub id: String,
    pub owner_user_id: String,
    pub plan_code: String,
    pub status: String,
    pub started_at: String,
    pub expires_at: String,
}

/// One organization (team) subscription row for the admin/ops read model.
///
/// Membership-owned facts only. The organization identity is the subscription
/// `subject_id` (the IAM organization id licensed by the plan); IAM profiles,
/// organization roles, and member rows are never read or projected here.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminTeamSubscriptionItem {
    /// Membership subscription storage id.
    pub subscription_id: String,
    /// IAM organization id the subscription is licensed to.
    pub organization_id: String,
    /// Membership plan storage id.
    pub plan_id: String,
    /// Display name of the joined plan (absent when the plan row is gone).
    pub plan_name: Option<String>,
    pub status: String,
    pub starts_at: String,
    pub expires_at: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seats_purchased: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seats_used: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seats_available: i64,
    /// `strict`, or the legacy read-only `flex_overflow` (never enables new
    /// allocations above `seats_purchased`).
    pub seat_policy: String,
    pub auto_assign_seat: bool,
    /// IAM user id of the subscription owner; IAM remains the owner of the
    /// user profile.
    pub owner_user_id: String,
    /// `bound` to an organization, or `unbound` (paid, awaiting bind; the
    /// organization_id is empty until binding).
    pub organization_binding_status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminMembershipEntitlementItem {
    pub id: String,
    pub code: String,
    pub plan_id: String,
    pub membership_id: String,
    pub quota: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListAdminMembershipPlansQuery {
    pub subject: AdminMembershipSubject,
    pub category: Option<String>,
    /// Optional catalog audience filter (`personal` | `team`); `None` returns
    /// every audience.
    pub audience: Option<String>,
    /// Optional purchase-model filter (`subscription` | `one_time`).
    ///
    /// The purchase model is derived from the plan's sellable package coverage,
    /// not stored on the plan: `subscription` matches plans with at least one
    /// renewing package cycle, `one_time` matches plans with at least one
    /// non-renewing cycle. A plan sold both ways matches both filters.
    pub purchase_model: Option<String>,
    pub visible_on_storefront: Option<bool>,
    pub status: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListAdminMembershipPackagesQuery {
    pub subject: AdminMembershipSubject,
    pub category: Option<String>,
    /// Optional catalog audience filter (`personal` | `team`).
    pub audience: Option<String>,
    pub package_group_id: Option<String>,
    pub plan_id: Option<String>,
    pub status: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListAdminMembershipPackageGroupsQuery {
    pub subject: AdminMembershipSubject,
    pub category: Option<String>,
    /// Optional catalog audience filter (`personal` | `team`).
    pub audience: Option<String>,
    pub status: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListAdminMembershipMembersQuery {
    pub subject: AdminMembershipSubject,
    pub user_id: Option<String>,
    pub plan_id: Option<String>,
    pub status: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub cursor: Option<String>,
}

/// Query for the admin/ops organization (team) subscription read model.
///
/// `subject` carries the tenant/organization scope resolved from the backend
/// principal, never from an ambient header. Only the tenant scopes the query:
/// this is a tenant-wide ops view, so the caller's own organization is not an
/// implicit filter. `organization_id` narrows explicitly to one IAM
/// organization id, and `q` is a free-text match over the subscription id,
/// organization id, and plan name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListAdminTeamSubscriptionsQuery {
    pub subject: AdminMembershipSubject,
    pub q: Option<String>,
    pub status: Option<String>,
    pub plan_id: Option<String>,
    pub organization_id: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub cursor: Option<String>,
}

/// One active seat assignment in the admin/ops organization seat view.
///
/// Membership owns the assignment row (`seat_no`, lifecycle, audit snapshot).
/// The member display name is the snapshot captured at assignment time; live
/// IAM profile data stays IAM-owned and is composed by the caller.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminTeamSeatItem {
    /// Membership seat-assignment row id; the usage attribution key for this grant.
    pub assignment_id: String,
    /// IAM user id the seat is assigned to.
    pub user_id: String,
    /// IAM organization membership row id snapshotted at assignment time.
    pub membership_id: Option<String>,
    /// Seat number within the subscription (`1..=seats_purchased`).
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seat_no: i64,
    pub assigned_at: String,
    /// Occupied assignment state: `active` (usable entitlement) or `suspended`
    /// (the subscription is inactive; the seat is retained and still counts
    /// against `seats_used` until renewal revalidates or an operator releases it).
    pub state: String,
    /// Display name snapshotted at assignment time.
    pub member_display_name: Option<String>,
    /// IAM user id of the operator that assigned the seat.
    pub assigned_by_user_id: Option<String>,
    /// Current supporting source types (display-priority ordered, distinct).
    #[serde(default)]
    pub supporting_sources: Vec<String>,
    /// Number of distinct current supporting source types.
    #[serde(with = "sdkwork_utils_rust::serde_int64", default)]
    pub supporting_count: i64,
    /// Display-primary supporting source.
    #[serde(default)]
    pub primary_source: Option<String>,
    /// Immutable first acquisition source persisted on the grant (the earliest
    /// source claim, including one that has since closed).
    #[serde(default)]
    pub first_source: Option<String>,
    /// Scoped live IAM display name; never the raw identifier.
    #[serde(default)]
    pub member_name: Option<String>,
    /// Scoped IAM username.
    #[serde(default)]
    pub member_username: Option<String>,
    /// Scoped IAM OneID subject.
    #[serde(default)]
    pub member_one_id: Option<String>,
    /// Scoped IAM email, masked before it leaves the membership domain.
    #[serde(default)]
    pub member_email: Option<String>,
    /// Scoped IAM phone, masked before it leaves the membership domain.
    #[serde(default)]
    pub member_phone: Option<String>,
}

/// Query for the admin/ops organization seat assignment view.
///
/// `subject` carries the tenant scope resolved from the backend principal;
/// `organization_id` is the IAM organization whose subscription is inspected.
/// Unlike the app surface this is a tenant-wide ops view, so the caller does
/// not need an organization-scoped session to inspect another organization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListAdminTeamSeatsQuery {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub q: Option<String>,
    pub source: Option<String>,
    pub state: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

/// Assign a seat inside an organization from the admin/ops surface.
///
/// Capacity is always capped at `seats_purchased`, regardless of the stored
/// `seat_policy`: the legacy `flex_overflow` value grants no allocation
/// exception. The target must be an active member of the organization
/// (validated through the IAM directory port), which is what keeps
/// `seats_used` meaningful when an organization has far more members than
/// purchased seats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminAssignTeamSeatCommand {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub target_user_id: String,
    pub requested_at: String,
}

/// Release an active seat assignment inside an organization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminReleaseTeamSeatCommand {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub target_user_id: String,
    pub requested_at: String,
}

/// Update the seat policy and auto-assign flag of an organization subscription.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminUpdateTeamSeatPolicyCommand {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub seat_policy: String,
    pub auto_assign_seat: bool,
    pub requested_at: String,
}

/// Reconcile the seat ledger of an organization with the IAM-owned roster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminReconcileTeamSeatsCommand {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub requested_at: String,
}

/// Grant every free seat to active organization members that hold none yet.
///
/// This is what makes `auto_assign_seat` observable: an organization that has
/// purchased seats but never assigned them by hand gets its seats filled from
/// the roster, in roster order, stopping exactly at `seats_purchased`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminAllocateTeamSeatsCommand {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantCouponSubscriptionCommand {
    pub subject: AppMembershipSubject,
    pub product_id: String,
    pub sku_id: String,
    pub package_id: i64,
    pub order_id: String,
    pub subscription_id: String,
    pub request_no: String,
    pub idempotency_key: String,
    pub requested_at: String,
    pub period: String,
    pub duration_days: i64,
    pub daily_quota: i64,
    pub total_quota: i64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CouponSubscriptionFulfillmentOutcome {
    pub accepted: bool,
    pub replayed: bool,
    pub subscription_id: String,
    pub starts_at: String,
    pub expires_at: String,
    pub fulfillment_status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumeSubscriptionQuotaCommand {
    pub subject: AppMembershipSubject,
    pub amount: i64,
    pub request_no: String,
    pub idempotency_key: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionQuotaConsumptionOutcome {
    pub accepted: bool,
    pub replayed: bool,
    pub benefit_code: String,
    pub subscription_id: String,
    pub consumed_amount: i64,
    pub daily_quota: i64,
    pub used_daily_quota: i64,
    pub remaining_daily_quota: i64,
    pub total_quota: i64,
    pub remaining_total_quota: i64,
}

/// 会员订阅生命周期扫描结果（到期即过期处理）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MembershipLifecycleSweepOutcome {
    pub expired_subscriptions: i64,
    pub expired_periods: i64,
    pub expired_grants: i64,
    pub expired_accounts: i64,
    /// true 表示本轮被 advisory lock 跳过（另一实例正在执行）。
    pub skipped: bool,
}

/// 订阅期权益额度充值命令（订单结算后由 order 通过端口调用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RechargeSubscriptionQuotaCommand {
    pub subject: AppMembershipSubject,
    pub order_id: String,
    pub quantity: i64,
    pub paid_amount: i64,
    pub currency_code: String,
    pub request_no: String,
    pub idempotency_key: String,
    pub requested_at: String,
}

/// 订阅期权益额度充值结果。
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionQuotaRechargeOutcome {
    pub accepted: bool,
    pub replayed: bool,
    pub subscription_id: String,
    pub benefit_code: String,
    pub recharged_quantity: i64,
    pub balance_after: i64,
    pub expires_at: String,
}

/// 会员功能等级门槛校验查询。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeatureAccessCheckQuery {
    pub subject: AppMembershipSubject,
    /// 功能码；缺省时按显式 required_rank 校验。
    pub feature_code: Option<String>,
    /// 显式所需等级；缺省时按功能码解析。
    pub required_rank: Option<i64>,
}

/// 会员功能等级门槛校验结果。
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FeatureAccessCheckOutcome {
    pub allowed: bool,
    pub active: bool,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub current_rank: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub required_rank: i64,
    pub status: String,
    pub expires_at: Option<String>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetrieveAdminMembershipMemberQuery {
    pub subject: AdminMembershipSubject,
    pub membership_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListAdminMembershipEntitlementsQuery {
    pub subject: AdminMembershipSubject,
    pub plan_id: Option<String>,
    pub membership_id: Option<String>,
    pub status: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminMembershipPlanMutation {
    pub category: String,
    /// Catalog audience (`personal` | `team` | `angel`); decides who can buy
    /// the plan, whether fulfillment creates a user or an organization
    /// subscription, and whether a qualification is issued.
    pub audience: String,
    pub code: String,
    pub name: String,
    pub rank: i64,
    pub benefits: Option<Vec<AppMembershipBenefitItem>>,
    /// Full replacement set of plan qualifications. `None` keeps the current
    /// set; `Some([])` clears it.
    pub qualifications: Option<Vec<AdminMembershipQualificationItem>>,
    /// Gifted platform AI quota; non-negative and `0` by default.
    pub gift_quota_points: i64,
    pub status: String,
    /// `None` preserves the stored storefront visibility on edits.
    pub visible_on_storefront: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminMembershipPackageMutation {
    pub category: String,
    pub code: String,
    pub package_group_id: String,
    pub plan_id: String,
    /// Purchase recurrence cycle. `once` marks a one-time purchase; the
    /// calendar cycles mark a subscription. Callers that omit it get the
    /// duration-derived default ([`default_billing_cycle_for_duration`]).
    pub billing_cycle: String,
    pub name: String,
    pub price_amount: String,
    pub currency_code: String,
    pub duration_days: i64,
    pub discount: i64,
    pub status: String,
    /// Optional new monthly team Credits rate. Both monthly fields must be
    /// supplied together; omitting both preserves an existing setting.
    pub seat_credit_monthly_amount: Option<i64>,
    pub seat_credit_policy_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminMembershipPackageGroupMutation {
    pub category: String,
    /// Catalog audience (`personal` | `team`). Packages created in this group
    /// inherit the value.
    pub audience: String,
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub billing_cycle: String,
    pub duration_days: i64,
    pub sort_weight: i64,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateAdminMembershipPlanCommand {
    pub subject: AdminMembershipSubject,
    pub plan_id: String,
    pub input: AdminMembershipPlanMutation,
    pub request_id: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateAdminMembershipPlanCommand {
    pub subject: AdminMembershipSubject,
    pub plan_id: String,
    pub input: AdminMembershipPlanMutation,
    pub request_id: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteAdminMembershipPlanCommand {
    pub subject: AdminMembershipSubject,
    pub plan_id: String,
    pub request_id: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateAdminMembershipPackageCommand {
    pub subject: AdminMembershipSubject,
    pub package_id: String,
    pub input: AdminMembershipPackageMutation,
    pub request_id: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateAdminMembershipPackageCommand {
    pub subject: AdminMembershipSubject,
    pub package_id: String,
    pub input: AdminMembershipPackageMutation,
    pub request_id: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteAdminMembershipPackageCommand {
    pub subject: AdminMembershipSubject,
    pub package_id: String,
    pub request_id: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateAdminMembershipPackageGroupCommand {
    pub subject: AdminMembershipSubject,
    pub package_group_id: String,
    pub input: AdminMembershipPackageGroupMutation,
    pub request_id: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateAdminMembershipPackageGroupCommand {
    pub subject: AdminMembershipSubject,
    pub package_group_id: String,
    pub input: AdminMembershipPackageGroupMutation,
    pub request_id: String,
    pub requested_at: String,
}

/// Per-tier headcount update carried by the qualification program command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminMembershipProgramTierMutation {
    pub plan_id: String,
    pub max_members: i64,
}

/// Enterprise WeChat contact saved with a qualification program.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdminMembershipProgramContactMutation {
    pub wecom_qr_url: Option<String>,
    pub wecom_id: Option<String>,
    pub note: Option<String>,
}

/// Update one qualification program's switch and per-tier headcount caps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateAdminMembershipProgramCommand {
    pub subject: AdminMembershipSubject,
    pub audience: String,
    pub enabled: bool,
    pub tiers: Vec<AdminMembershipProgramTierMutation>,
    pub contact: Option<AdminMembershipProgramContactMutation>,
    pub requested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteAdminMembershipPackageGroupCommand {
    pub subject: AdminMembershipSubject,
    pub package_group_id: String,
    pub request_id: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateAdminMembershipMemberStatusCommand {
    pub subject: AdminMembershipSubject,
    pub membership_id: String,
    pub status: String,
    pub request_id: String,
    pub requested_at: String,
}

/// Read scope for team (organization) seat operations.
///
/// `tenant_id` / `organization_id` / `user_id` are the **raw** principal
/// strings: the organization id is the IAM organization id and is used both
/// for the IAM directory projection and as the team subscription `subject_id`.
/// IAM remains the owner of organizations and memberships; membership only
/// reads them.
///
/// `organization_id` is **empty** for a platform/personal session (the session
/// runs in the platform organization `0`). Such a session is a valid reader of
/// the team surface: it resolves the caller's unbound team subscription
/// instead of an organization-scoped one, and it can bind that subscription to
/// an organization through [`BindTeamSubscriptionCommand`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppMembershipTeamScope {
    pub tenant_id: String,
    pub organization_id: String,
    pub user_id: String,
}

/// Query for the current organization's team subscription overview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamSubscriptionQuery {
    pub scope: AppMembershipTeamScope,
}

/// Query for the organization seat assignments (one row per active seat).
///
/// The IAM member directory is not read here: the organization roster is an
/// IAM-owned fact and the caller composes it through the IAM app SDK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamSeatsQuery {
    pub scope: AppMembershipTeamScope,
    pub q: Option<String>,
    pub source: Option<String>,
    pub state: Option<String>,
    pub user_ids: Option<Vec<String>>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

/// Team subscription overview for the current organization.
///
/// `has_subscription=false` is a normal 200 response: the organization simply
/// has no active/pending team subscription yet.
///
/// `organization_id` is empty when the answer is the caller's unbound
/// subscription (bought before any organization was chosen); the surface then
/// renders the "bind an organization" step instead of the seat directory.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TeamSubscriptionOverview {
    /// Raw IAM organization id (never a header; resolved from the principal).
    /// Empty on an unbound subscription.
    pub organization_id: String,
    pub has_subscription: bool,
    pub subscription_id: Option<String>,
    /// Catalog plan id as served by `GET /plans` (the plan rank).
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    pub plan_id: Option<i64>,
    pub plan_name: Option<String>,
    #[serde(with = "sdkwork_utils_rust::serde_int64::option", default)]
    pub plan_rank: Option<i64>,
    pub status: Option<String>,
    pub starts_at: Option<String>,
    pub expires_at: Option<String>,
    /// Alias of `status` for the uniform overview read contract.
    pub subscription_status: Option<String>,
    /// Alias of `expires_at` for the uniform overview read contract.
    pub subscription_expires_at: Option<String>,
    /// Account-owned service availability state: `available`, `byok`,
    /// `unavailable` or `unknown`; `null` when no availability port is wired.
    pub service_availability: Option<String>,
    /// Stable reason when `service_availability` is `unavailable`/`unknown`.
    pub service_unavailable_reason: Option<String>,
    pub seats_purchased: i64,
    pub seats_used: i64,
    pub seats_available: i64,
    pub seat_policy: String,
    pub auto_assign_seat: bool,
    /// Organization binding lifecycle of the reported subscription
    /// (`bound` | `unbound`); absent when the caller has no team subscription.
    pub organization_binding_status: Option<String>,
    /// Occupied / licensed ratio; `null` (N/A) when `seats_purchased` is zero.
    pub utilization: Option<f64>,
    /// Last membership-side subscription mutation timestamp.
    pub data_updated_at: Option<String>,
    /// Optimistic-lock version of the underlying team subscription row, for
    /// version-guarded mutations such as seat shrink. Serialized as a decimal
    /// string; `0` when the caller has no team subscription.
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub subscription_version: i64,
    /// True when the licensed total is zero (or below the occupied count), so
    /// seat allocation is blocked until the anomaly is repaired.
    pub allocation_blocked: bool,
    /// Stable anomaly code (`seats_purchased_zero` | `seats_over_capacity`).
    pub anomaly_code: Option<String>,
}

/// Scoped overview for commercial team-seat administration.
///
/// Unlike the full subscription overview, this response never carries
/// organization-wide policy values. A restricted caller sees only the count of
/// occupied seats inside their resolved scope plus the organization-wide
/// remaining capacity allowed by the product rule. `has_organization_policy`
/// is a non-sensitive hint that a policy may be sustaining seats without
/// exposing its department, type, creator, or settings.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TeamSeatOverview {
    pub organization_id: String,
    pub has_subscription: bool,
    /// `all_organization` or `departments`.
    pub management_scope: String,
    pub in_scope_seats_used: i64,
    pub organization_seats_available: i64,
    pub has_organization_policy: bool,
    pub can_manage_policies: bool,
    pub can_export: bool,
    /// Licensed seat total, preserved verbatim (never clamped to one).
    pub seats_purchased: i64,
    /// Organization-wide occupied seats (active + suspended).
    pub seats_used: i64,
    /// Occupied / purchased ratio; `null` (N/A) when `seats_purchased` is zero.
    pub utilization: Option<f64>,
    /// Last membership-side subscription mutation timestamp.
    pub data_updated_at: Option<String>,
    /// Optimistic-lock version of the underlying team subscription row, for
    /// version-guarded mutations such as seat shrink. Serialized as a decimal
    /// string; `0` when the organization has no team subscription.
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub subscription_version: i64,
    /// Lifecycle status of the underlying team subscription row.
    pub subscription_status: Option<String>,
    /// Expiry of the underlying team subscription row, when present.
    pub subscription_expires_at: Option<String>,
    /// Account-owned service availability state: `available`, `byok`,
    /// `unavailable` or `unknown`; `null` when no availability port is wired.
    pub service_availability: Option<String>,
    /// Stable reason when `service_availability` is `unavailable`/`unknown`.
    pub service_unavailable_reason: Option<String>,
    /// True when seats_purchased is zero or below seats_used.
    pub allocation_blocked: bool,
    /// Stable anomaly code (`seats_purchased_zero` | `seats_over_capacity`).
    pub anomaly_code: Option<String>,
}

/// Input for a scoped commercial team-seat export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportTeamSeatsQuery {
    pub scope: AppMembershipTeamScope,
    pub q: Option<String>,
    /// `active`, `suspended`, or empty for both occupied states.
    pub state: Option<String>,
    /// `direct` | `dept_auto` | `dept_login` | `external`.
    pub source: Option<String>,
}

/// Backend-admin variant of the scoped commercial team-seat export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminExportTeamSeatsQuery {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub q: Option<String>,
    pub state: Option<String>,
    pub source: Option<String>,
}

/// CSV export result. `truncated` is explicit when the deterministic row cap
/// prevented exporting every member inside the caller's scope.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TeamSeatExportResult {
    pub file_name: String,
    pub csv: String,
    pub row_count: i64,
    pub truncated: bool,
}

/// Backend-admin wire form with the int64 row count carried as a decimal string.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminTeamSeatExportResult {
    pub file_name: String,
    pub csv: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub row_count: i64,
    pub truncated: bool,
}

/// Query for the org-scoped backend commercial team-seat overview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminTeamSeatOverviewQuery {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
}

/// Backend-admin wire form of [`TeamSeatOverview`] with int64-string counts.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AdminTeamSeatOverview {
    pub organization_id: String,
    pub has_subscription: bool,
    pub management_scope: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub in_scope_seats_used: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub organization_seats_available: i64,
    pub has_organization_policy: bool,
    pub can_manage_policies: bool,
    pub can_export: bool,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seats_purchased: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seats_used: i64,
    pub utilization: Option<f64>,
    pub data_updated_at: Option<String>,
    /// Optimistic-lock version of the underlying team subscription row;
    /// serialized as a decimal string.
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub subscription_version: i64,
    /// Lifecycle status of the underlying team subscription row.
    pub subscription_status: Option<String>,
    /// Expiry of the underlying team subscription row, when present.
    pub subscription_expires_at: Option<String>,
    /// Account-owned service availability state: `available`, `byok`,
    /// `unavailable` or `unknown`; `null` when no availability port is wired.
    pub service_availability: Option<String>,
    /// Stable reason when `service_availability` is `unavailable`/`unknown`.
    pub service_unavailable_reason: Option<String>,
    pub allocation_blocked: bool,
    pub anomaly_code: Option<String>,
}

impl From<TeamSeatOverview> for AdminTeamSeatOverview {
    fn from(value: TeamSeatOverview) -> Self {
        Self {
            organization_id: value.organization_id,
            has_subscription: value.has_subscription,
            management_scope: value.management_scope,
            in_scope_seats_used: value.in_scope_seats_used,
            organization_seats_available: value.organization_seats_available,
            has_organization_policy: value.has_organization_policy,
            can_manage_policies: value.can_manage_policies,
            can_export: value.can_export,
            seats_purchased: value.seats_purchased,
            seats_used: value.seats_used,
            utilization: value.utilization,
            data_updated_at: value.data_updated_at,
            subscription_version: value.subscription_version,
            subscription_status: value.subscription_status,
            subscription_expires_at: value.subscription_expires_at,
            service_availability: value.service_availability,
            service_unavailable_reason: value.service_unavailable_reason,
            allocation_blocked: value.allocation_blocked,
            anomaly_code: value.anomaly_code,
        }
    }
}

/// One occupied (`active` or `suspended`) organization seat assignment.
///
/// Membership owns the assignment row only. Member identity, role, and contact
/// data stay IAM-owned and are composed by the caller from the IAM roster.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TeamSeatAssignment {
    /// Membership seat-assignment row id; the usage attribution key for this grant.
    pub assignment_id: String,
    /// IAM user id the seat is assigned to.
    pub user_id: String,
    /// IAM organization membership row id snapshotted at assignment time.
    pub membership_id: Option<String>,
    pub seat_no: i64,
    pub assigned_at: String,
    /// `active` (usable entitlement) or `suspended` (retained placeholder on an
    /// inactive subscription). Both states occupy a seat and count in
    /// `seats_used`; a suspended row is only restored by renewal revalidation.
    pub state: String,
    /// Current supporting source types (display-priority ordered, distinct):
    /// `direct`, `dept_auto`, `dept_login`, `external`. The claim count never
    /// changes the occupied-seat count.
    #[serde(default)]
    pub supporting_sources: Vec<String>,
    /// Number of distinct current supporting source types.
    #[serde(default)]
    pub supporting_count: i64,
    /// Display-primary source: the first entry of `supporting_sources`.
    #[serde(default)]
    pub primary_source: Option<String>,
    /// Immutable first acquisition source persisted on the grant.
    #[serde(default)]
    pub first_source: Option<String>,
    /// Snapshot display name captured at assignment time.
    #[serde(default)]
    pub member_display_name: Option<String>,
    /// Scoped live IAM display name.
    #[serde(default)]
    pub member_name: Option<String>,
    #[serde(default)]
    pub member_username: Option<String>,
    #[serde(default)]
    pub member_one_id: Option<String>,
    /// Masked scoped IAM email.
    #[serde(default)]
    pub member_email: Option<String>,
    /// Masked scoped IAM phone.
    #[serde(default)]
    pub member_phone: Option<String>,
}

/// One source claim (active or closed) shown in the seat detail history.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TeamSeatSourceClaimHistory {
    pub claim_id: String,
    pub assignment_id: String,
    pub source_type: String,
    pub policy_id: Option<String>,
    pub department_id: Option<String>,
    pub state: String,
    pub created_at: String,
    pub closed_at: Option<String>,
    pub close_reason: Option<String>,
}

/// One grant row (active, suspended, released or revoked) in seat history.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TeamSeatAssignmentHistoryEntry {
    pub assignment_id: String,
    pub seat_no: i64,
    pub state: String,
    pub first_source: Option<String>,
    pub assigned_at: String,
    pub assigned_by_user_id: Option<String>,
    pub revoked_at: Option<String>,
    pub revoked_reason: Option<String>,
}

/// Backend int64-string wire variant of the assignment history row.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminTeamSeatAssignmentHistoryEntry {
    pub assignment_id: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seat_no: i64,
    pub state: String,
    pub first_source: Option<String>,
    pub assigned_at: String,
    pub assigned_by_user_id: Option<String>,
    pub revoked_at: Option<String>,
    pub revoked_reason: Option<String>,
}

/// One audited seat change-log entry. `detail` is already sanitized (raw
/// export search terms and contact fields are omitted).
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TeamSeatChangeLogEntry {
    pub id: String,
    pub action: String,
    /// `success` | `skipped` | `failure` (metadata `outcome`, else action).
    pub outcome: String,
    pub reason: Option<String>,
    pub user_id: Option<String>,
    pub actor_user_id: Option<String>,
    /// Change-log `operator_type` (`user` or `system`).
    pub actor_type: Option<String>,
    pub actor_role: Option<String>,
    pub actor_scope: Option<String>,
    pub batch_id: Option<String>,
    /// Sanitized metadata for the audit surface.
    pub detail: serde_json::Value,
    pub created_at: String,
}

/// Seat detail/history for the app surface: current support plus every
/// assignment, source claim and seat change-log row for one member.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TeamSeatDetail {
    pub user_id: String,
    pub first_source: Option<String>,
    pub supporting_sources: Vec<String>,
    pub supporting_count: i64,
    pub primary_source: Option<String>,
    pub state: Option<String>,
    pub current_assignment: Option<TeamSeatAssignment>,
    pub assignments: Vec<TeamSeatAssignmentHistoryEntry>,
    pub source_claims: Vec<TeamSeatSourceClaimHistory>,
    pub change_log: Vec<TeamSeatChangeLogEntry>,
}

/// Backend int64-string wire variant of [`TeamSeatDetail`].
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminTeamSeatDetail {
    pub user_id: String,
    pub first_source: Option<String>,
    pub supporting_sources: Vec<String>,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub supporting_count: i64,
    pub primary_source: Option<String>,
    pub state: Option<String>,
    pub current_assignment: Option<AdminTeamSeatItem>,
    pub assignments: Vec<AdminTeamSeatAssignmentHistoryEntry>,
    pub source_claims: Vec<TeamSeatSourceClaimHistory>,
    pub change_log: Vec<TeamSeatChangeLogEntry>,
}

/// One audited seat change-log row for the seat audit list surface.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TeamSeatAuditEntry {
    pub id: String,
    pub subscription_id: String,
    pub action: String,
    pub outcome: String,
    pub reason: Option<String>,
    pub user_id: Option<String>,
    pub actor_user_id: Option<String>,
    pub actor_type: Option<String>,
    pub actor_role: Option<String>,
    pub actor_scope: Option<String>,
    pub batch_id: Option<String>,
    pub detail: serde_json::Value,
    pub created_at: String,
}

/// One requested user in a bulk-release batch.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TeamSeatBulkReleaseItem {
    pub user_id: String,
    /// `success` | `skipped` | `failed`.
    pub status: String,
    /// Stable machine-readable reason (null for success).
    pub reason: Option<String>,
}

/// Per-item bulk-release result for the app surface.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TeamSeatBulkReleaseResult {
    pub batch_id: String,
    pub items: Vec<TeamSeatBulkReleaseItem>,
    pub success_count: i64,
    pub skipped_count: i64,
    pub failed_count: i64,
    pub seats_used: i64,
    pub seats_purchased: i64,
}

/// Backend int64-string wire variant of the bulk-release result.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminTeamSeatBulkReleaseResult {
    pub batch_id: String,
    pub items: Vec<TeamSeatBulkReleaseItem>,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub success_count: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub skipped_count: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub failed_count: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seats_used: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seats_purchased: i64,
}

/// Query for one member's seat detail/history (app surface).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeamSeatDetailQuery {
    pub scope: AppMembershipTeamScope,
    pub target_user_id: String,
}

/// Query for one member's seat detail/history (backend surface).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminTeamSeatDetailQuery {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub target_user_id: String,
}

/// Query for the seat audit list (app surface).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListTeamSeatAuditQuery {
    pub scope: AppMembershipTeamScope,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

/// Query for the seat audit list (backend surface).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListAdminTeamSeatAuditQuery {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

/// Bulk release command (app surface).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkReleaseTeamSeatsCommand {
    pub scope: AppMembershipTeamScope,
    pub user_ids: Vec<String>,
    pub request_id: Option<String>,
    pub requested_at: String,
}

/// Bulk release command (backend surface).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminBulkReleaseTeamSeatsCommand {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub user_ids: Vec<String>,
    pub request_id: Option<String>,
    pub requested_at: String,
}

/// Assign a seat to an active organization member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssignTeamSeatCommand {
    pub scope: AppMembershipTeamScope,
    pub target_user_id: String,
    pub requested_at: String,
}

/// Revoke the active seat assignment of an organization member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevokeTeamSeatCommand {
    pub scope: AppMembershipTeamScope,
    pub target_user_id: String,
    pub requested_at: String,
}

/// Update the team subscription seat policy / auto-assign flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateTeamSeatPolicyCommand {
    pub scope: AppMembershipTeamScope,
    pub seat_policy: String,
    pub auto_assign_seat: bool,
    pub requested_at: String,
}

/// Reconcile the organization seat ledger with the IAM-owned roster.
///
/// IAM is the owner of organization membership, so membership never decides on
/// its own whether an assigned user is still an active member: the store asks
/// the injected [`IamOrganizationDirectory`](sdkwork_iam_directory_repository_sqlx::IamOrganizationDirectory)
/// port through `filter_active_member_ids`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconcileTeamSeatsCommand {
    pub scope: AppMembershipTeamScope,
    pub requested_at: String,
}

/// Fill every free seat of the organization subscription from the roster.
///
/// This is the operation behind `autoAssignSeat`. It exists because a purchased
/// seat pool is not the same thing as a member list: an organization with 200
/// members and 10 seats must license exactly 10 of them, and until an operator
/// assigns each one the remaining seats are paid for but unused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllocateTeamSeatsCommand {
    pub scope: AppMembershipTeamScope,
    pub requested_at: String,
}

/// Bind the caller's unbound team subscription to an IAM organization.
///
/// `scope.organization_id` is the **target** organization; `scope.user_id` is
/// the caller that must hold the IAM `TEAM_SEAT_MANAGE` capability there. The
/// subscription is resolved by `owner_user_id = scope.user_id` and
/// `organization_binding_status = 'unbound'`, so a caller can never bind
/// somebody else's unbound purchase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindTeamSubscriptionCommand {
    pub scope: AppMembershipTeamScope,
    pub requested_at: String,
}

/// Outcome of one seat reconciliation sweep.
///
/// Membership-owned facts only. `revoked_count = 0` is the normal answer for a
/// repeat call: reconciliation is idempotent and a second sweep revokes
/// nothing.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TeamSeatReconciliation {
    /// Assignments revoked because their user left the organization.
    pub revoked_count: i64,
    /// Active seat count after the sweep.
    pub seats_used: i64,
    /// Licensed capacity of the current team subscription.
    pub seats_purchased: i64,
}

/// Backend-admin wire form of [`TeamSeatReconciliation`]: the backend
/// contract declares these counters int64-strings, so the admin surface
/// serializes them as decimal strings instead of reusing the app DTO
/// (whose contract declares JSON numbers).
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminTeamSeatReconciliation {
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub revoked_count: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seats_used: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seats_purchased: i64,
}

impl From<&TeamSeatReconciliation> for AdminTeamSeatReconciliation {
    fn from(value: &TeamSeatReconciliation) -> Self {
        Self {
            revoked_count: value.revoked_count,
            seats_used: value.seats_used,
            seats_purchased: value.seats_purchased,
        }
    }
}

/// One department allocation policy bound to the current team subscription.
///
/// `allocation_type` is `auto` (immediately allocate covered members) or
/// `login` (allocate only when an explicit login trigger fires).
/// `allocated_count` is the number of occupied grants with an active claim from
/// this policy; `unmet_count` is the number of covered, eligible members an
/// `auto` policy cannot seat because capacity is exhausted. A `login` policy
/// never reports unmet candidates (not logging in is not an unmet seat).
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TeamSeatPolicy {
    pub policy_id: String,
    pub department_id: String,
    pub allocation_type: String,
    pub state: String,
    pub created_by_user_id: String,
    pub created_at: String,
    pub updated_at: String,
    pub allocated_count: i64,
    pub unmet_count: i64,
}

/// One covered, eligible member an `auto` policy could not seat.
///
/// The list is read-only: querying it never creates a claim, grant, or seat.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TeamSeatUnmetCandidate {
    pub policy_id: String,
    /// The policy's department.
    pub department_id: String,
    pub allocation_type: String,
    pub user_id: String,
    /// The member's deepest assigned department within the policy coverage.
    pub member_department_id: String,
    /// `capacity_exhausted` today.
    pub reason: String,
}

/// One active member blacklist entry inside a team seat pool.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TeamSeatBlacklistEntry {
    pub user_id: String,
    pub reason: Option<String>,
    pub state: String,
    pub added_by_user_id: String,
    pub added_at: String,
}

/// Result of deleting one department policy.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TeamSeatPolicyDeleteResult {
    pub policy_id: String,
    /// Grants closed because the released policy was their last support.
    pub released_count: i64,
    /// Grants kept because another supporting claim remained, or the kept
    /// policy was converted to DIRECT.
    pub retained_count: i64,
    /// Grants whose final policy support was converted to a DIRECT claim.
    pub converted_to_direct_count: i64,
    pub seats_used: i64,
    pub seats_purchased: i64,
}

/// Result of removing a member from the seat blacklist and re-evaluating AUTO
/// policy coverage. LOGIN still waits for the next login trigger and a released
/// DIRECT claim is never restored automatically.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TeamSeatBlacklistResult {
    pub user_id: String,
    pub removed: bool,
    /// Grants revoked by the blacklist change itself.
    pub revoked_grant_count: i64,
    /// New AUTO grants created immediately after the blacklist removal.
    pub allocated_count: i64,
    pub seats_used: i64,
    pub seats_purchased: i64,
}

/// List the active department allocation policies of the current subscription.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListTeamSeatPoliciesQuery {
    pub scope: AppMembershipTeamScope,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

/// Create one department policy (`auto` or `login`) for the current pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateTeamSeatPolicyCommand {
    pub scope: AppMembershipTeamScope,
    pub department_id: String,
    pub allocation_type: String,
    pub requested_at: String,
}

/// Change the allocation type of an existing department policy.
///
/// `auto` -> `login` keeps the occupied grants and turns their claims into
/// retained DEPT_LOGIN supports; future seats wait for a login trigger.
/// `login` -> `auto` converts retained claims and immediately evaluates the
/// covered members for allocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateTeamSeatPolicyAllocationCommand {
    pub scope: AppMembershipTeamScope,
    pub policy_id: String,
    pub allocation_type: String,
    pub requested_at: String,
}

/// Delete one policy. `keep_assigned = true` converts a grant that would lose
/// its final support to a DIRECT claim; `false` releases it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteTeamSeatPolicyCommand {
    pub scope: AppMembershipTeamScope,
    pub policy_id: String,
    pub keep_assigned: bool,
    pub requested_at: String,
}

/// List the read-only unmet candidates of `auto` policies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListTeamSeatUnmetQuery {
    pub scope: AppMembershipTeamScope,
    pub policy_id: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

/// List the active blacklist entries of the current pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListTeamSeatBlacklistQuery {
    pub scope: AppMembershipTeamScope,
    pub user_ids: Option<Vec<String>>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

/// Add one active organization member to the seat blacklist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddTeamSeatBlacklistCommand {
    pub scope: AppMembershipTeamScope,
    pub target_user_id: String,
    pub reason: Option<String>,
    pub requested_at: String,
}

/// Remove one member from the seat blacklist, re-evaluating AUTO only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveTeamSeatBlacklistCommand {
    pub scope: AppMembershipTeamScope,
    pub target_user_id: String,
    pub requested_at: String,
}

/// Explicit LOGIN/use trigger for one organization member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerTeamSeatLoginCommand {
    pub scope: AppMembershipTeamScope,
    pub target_user_id: String,
    pub requested_at: String,
}

/// Trusted system/self login trigger for the authenticated member of a team.
///
/// Unlike [`TriggerTeamSeatLoginCommand`] there is no target-user selector and
/// no manager capability check: an in-process system caller (for example the
/// CloudRouter admission path) acts for the already authenticated user named by
/// `user_id`. All ids are server-resolved from the verified request context;
/// a client never supplies them. The trigger only allocates through a `login`
/// department policy covering that user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemTeamSeatLoginCommand {
    pub tenant_id: String,
    pub organization_id: String,
    pub user_id: String,
    pub requested_at: String,
}

/// Backend-admin projection of [`TeamSeatPolicy`] with int64-string counters.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminTeamSeatPolicy {
    pub policy_id: String,
    pub department_id: String,
    pub allocation_type: String,
    pub state: String,
    pub created_by_user_id: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub allocated_count: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub unmet_count: i64,
}

impl From<&TeamSeatPolicy> for AdminTeamSeatPolicy {
    fn from(value: &TeamSeatPolicy) -> Self {
        Self {
            policy_id: value.policy_id.clone(),
            department_id: value.department_id.clone(),
            allocation_type: value.allocation_type.clone(),
            state: value.state.clone(),
            created_by_user_id: value.created_by_user_id.clone(),
            created_at: value.created_at.clone(),
            updated_at: value.updated_at.clone(),
            allocated_count: value.allocated_count,
            unmet_count: value.unmet_count,
        }
    }
}

/// Backend-admin projection of [`TeamSeatUnmetCandidate`].
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminTeamSeatUnmetCandidate {
    pub policy_id: String,
    pub department_id: String,
    pub allocation_type: String,
    pub user_id: String,
    pub member_department_id: String,
    pub reason: String,
}

impl From<&TeamSeatUnmetCandidate> for AdminTeamSeatUnmetCandidate {
    fn from(value: &TeamSeatUnmetCandidate) -> Self {
        Self {
            policy_id: value.policy_id.clone(),
            department_id: value.department_id.clone(),
            allocation_type: value.allocation_type.clone(),
            user_id: value.user_id.clone(),
            member_department_id: value.member_department_id.clone(),
            reason: value.reason.clone(),
        }
    }
}

/// Backend-admin projection of [`TeamSeatBlacklistEntry`].
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminTeamSeatBlacklistEntry {
    pub user_id: String,
    pub reason: Option<String>,
    pub state: String,
    pub added_by_user_id: String,
    pub added_at: String,
}

impl From<&TeamSeatBlacklistEntry> for AdminTeamSeatBlacklistEntry {
    fn from(value: &TeamSeatBlacklistEntry) -> Self {
        Self {
            user_id: value.user_id.clone(),
            reason: value.reason.clone(),
            state: value.state.clone(),
            added_by_user_id: value.added_by_user_id.clone(),
            added_at: value.added_at.clone(),
        }
    }
}

/// Backend-admin projection of [`TeamSeatPolicyDeleteResult`].
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminTeamSeatPolicyDeleteResult {
    pub policy_id: String,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub released_count: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub retained_count: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub converted_to_direct_count: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seats_used: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seats_purchased: i64,
}

impl From<&TeamSeatPolicyDeleteResult> for AdminTeamSeatPolicyDeleteResult {
    fn from(value: &TeamSeatPolicyDeleteResult) -> Self {
        Self {
            policy_id: value.policy_id.clone(),
            released_count: value.released_count,
            retained_count: value.retained_count,
            converted_to_direct_count: value.converted_to_direct_count,
            seats_used: value.seats_used,
            seats_purchased: value.seats_purchased,
        }
    }
}

/// Backend-admin projection of [`TeamSeatBlacklistResult`].
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminTeamSeatBlacklistResult {
    pub user_id: String,
    pub removed: bool,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub revoked_grant_count: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub allocated_count: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seats_used: i64,
    #[serde(with = "sdkwork_utils_rust::serde_int64")]
    pub seats_purchased: i64,
}

impl From<&TeamSeatBlacklistResult> for AdminTeamSeatBlacklistResult {
    fn from(value: &TeamSeatBlacklistResult) -> Self {
        Self {
            user_id: value.user_id.clone(),
            removed: value.removed,
            revoked_grant_count: value.revoked_grant_count,
            allocated_count: value.allocated_count,
            seats_used: value.seats_used,
            seats_purchased: value.seats_purchased,
        }
    }
}

/// Admin query for department policies of one organization pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListAdminTeamSeatPoliciesQuery {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminCreateTeamSeatPolicyCommand {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub department_id: String,
    pub allocation_type: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminUpdateTeamSeatPolicyAllocationCommand {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub policy_id: String,
    pub allocation_type: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminDeleteTeamSeatPolicyCommand {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub policy_id: String,
    pub keep_assigned: bool,
    pub requested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListAdminTeamSeatUnmetQuery {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub policy_id: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListAdminTeamSeatBlacklistQuery {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminAddTeamSeatBlacklistCommand {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub target_user_id: String,
    pub reason: Option<String>,
    pub requested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminRemoveTeamSeatBlacklistCommand {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub target_user_id: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminTriggerTeamSeatLoginCommand {
    pub subject: AdminMembershipSubject,
    pub organization_id: String,
    pub target_user_id: String,
    pub requested_at: String,
}

pub trait AppMembershipStore {
    fn load_info<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
    ) -> AppMembershipReadFuture<'a, AppMembershipInfoResponse>;

    fn load_status<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
    ) -> AppMembershipReadFuture<'a, AppMembershipStatusResponse>;

    fn load_plans<'a>(
        &'a self,
        catalog_subject: Option<AppMembershipSubject>,
        query: AppMembershipListQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<AppMembershipPlanItem>>;

    fn load_benefits<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
        plan_id: Option<i64>,
        query: AppMembershipListQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<AppMembershipBenefitItem>>;

    fn load_packages<'a>(
        &'a self,
        catalog_subject: Option<AppMembershipSubject>,
        package_group_id: Option<i64>,
        plan_id: Option<i64>,
        query: AppMembershipListQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<AppMembershipPackageItem>>;

    fn load_package<'a>(
        &'a self,
        catalog_subject: Option<AppMembershipSubject>,
        package_id: i64,
        audience: String,
    ) -> AppMembershipReadFuture<'a, Option<AppMembershipPackageItem>>;

    fn load_package_groups<'a>(
        &'a self,
        catalog_subject: Option<AppMembershipSubject>,
        plan_id: Option<i64>,
        recommended_only: bool,
        query: AppMembershipListQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<AppMembershipPackageGroupItem>>;

    fn load_package_group<'a>(
        &'a self,
        catalog_subject: Option<AppMembershipSubject>,
        package_group_id: i64,
        audience: String,
    ) -> AppMembershipReadFuture<'a, Option<AppMembershipPackageGroupItem>>;

    /// Read one qualification program (switch, per-tier caps, headcount).
    ///
    /// A tenant without a program row reads as enabled, matching the
    /// pre-program behavior where the qualification packages were sellable.
    fn load_membership_program<'a>(
        &'a self,
        catalog_subject: AppMembershipSubject,
        audience: String,
    ) -> AppMembershipReadFuture<'a, AppMembershipProgramItem>;

    fn load_points_balance<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
    ) -> AppMembershipReadFuture<'a, AppMembershipPointsBalanceResponse>;

    fn load_points_history<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
        query: AppMembershipPointsHistoryQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<AppMembershipPointsHistoryItem>>;

    fn load_daily_reward_status<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
    ) -> AppMembershipReadFuture<'a, AppMembershipDailyRewardStatusResponse>;

    fn claim_daily_reward<'a>(
        &'a self,
        subject: AppMembershipSubject,
        requested_at: String,
    ) -> AppMembershipReadFuture<'a, AppMembershipDailyRewardResponse>;

    fn load_privilege_usage<'a>(
        &'a self,
        subject: Option<AppMembershipSubject>,
    ) -> AppMembershipReadFuture<'a, AppMembershipPrivilegeUsageResponse>;

    fn consume_speed_up<'a>(
        &'a self,
        subject: AppMembershipSubject,
        requested_at: String,
    ) -> AppMembershipReadFuture<'a, SdkWorkCommandData>;

    fn submit_purchase<'a>(
        &'a self,
        command: SubmitMembershipPurchaseCommand,
    ) -> AppMembershipCommandFuture<'a>;

    fn fulfill_purchase<'a>(
        &'a self,
        command: FulfillMembershipPurchaseCommand,
    ) -> AppMembershipFulfillmentFuture<'a>;

    fn fulfill_paid_purchase<'a>(
        &'a self,
        command: FulfillPaidMembershipPurchaseCommand,
    ) -> AppMembershipFulfillmentFuture<'a>;

    fn grant_coupon_subscription<'a>(
        &'a self,
        command: GrantCouponSubscriptionCommand,
    ) -> CouponSubscriptionFulfillmentFuture<'a>;

    fn consume_subscription_quota<'a>(
        &'a self,
        command: ConsumeSubscriptionQuotaCommand,
    ) -> SubscriptionQuotaConsumptionFuture<'a>;

    fn recharge_subscription_quota<'a>(
        &'a self,
        command: RechargeSubscriptionQuotaCommand,
    ) -> SubscriptionQuotaRechargeFuture<'a>;

    fn expire_due_memberships<'a>(
        &'a self,
    ) -> AppMembershipReadFuture<'a, MembershipLifecycleSweepOutcome>;

    fn check_feature_access<'a>(
        &'a self,
        query: FeatureAccessCheckQuery,
    ) -> AppMembershipReadFuture<'a, FeatureAccessCheckOutcome>;

    /// Team (organization) subscription overview for the current org.
    fn load_team_subscription<'a>(
        &'a self,
        query: TeamSubscriptionQuery,
    ) -> AppMembershipReadFuture<'a, TeamSubscriptionOverview>;

    /// Scoped commercial seat overview with no organization-wide policy values.
    fn load_team_seat_overview<'a>(
        &'a self,
        query: TeamSubscriptionQuery,
    ) -> AppMembershipReadFuture<'a, TeamSeatOverview>;

    /// Export the scoped occupied commercial-team-seat roster as CSV.
    fn export_team_seats<'a>(
        &'a self,
        query: ExportTeamSeatsQuery,
    ) -> AppMembershipReadFuture<'a, TeamSeatExportResult>;

    /// Organization seat assignments: one row per active seat.
    fn load_team_seats<'a>(
        &'a self,
        query: TeamSeatsQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<TeamSeatAssignment>>;

    /// Seat detail/history for one member: current support, immutable
    /// `firstSource`, every assignment, source claim and seat change-log row.
    fn load_team_seat_detail<'a>(
        &'a self,
        query: TeamSeatDetailQuery,
    ) -> AppMembershipReadFuture<'a, TeamSeatDetail>;

    /// Release multiple seats in one batch with per-item results. DIRECT and
    /// LOGIN-only grants are released; AUTO-supported and external-only grants
    /// are reported as skipped instead of aborting the batch.
    fn bulk_release_team_seats<'a>(
        &'a self,
        command: BulkReleaseTeamSeatsCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatBulkReleaseResult>;

    /// Page the append-only seat change log for a full-organization seat-read
    /// grant (failures included; PII/raw export search terms omitted).
    fn list_team_seat_audit<'a>(
        &'a self,
        query: ListTeamSeatAuditQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<TeamSeatAuditEntry>>;

    /// Assign the lowest free seat to an active organization member.
    ///
    /// Idempotent: a repeat call for the same active subscription + user
    /// returns the existing assignment without consuming another seat.
    fn assign_team_seat<'a>(
        &'a self,
        command: AssignTeamSeatCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatAssignment>;

    /// Revoke an active seat assignment.
    ///
    /// Idempotent: releasing a user with no active assignment succeeds
    /// without touching any counter, audit row, or other assignment.
    fn revoke_team_seat<'a>(
        &'a self,
        command: RevokeTeamSeatCommand,
    ) -> AppMembershipReadFuture<'a, ()>;

    /// Update the team subscription seat policy and auto-assign flag.
    ///
    /// Only `strict` may be enabled; the legacy `flex_overflow` value is
    /// readable but rejected as a validation error on update.
    fn update_team_seat_policy<'a>(
        &'a self,
        command: UpdateTeamSeatPolicyCommand,
    ) -> AppMembershipReadFuture<'a, TeamSubscriptionOverview>;

    /// Revoke the seat assignments of users that IAM no longer reports as
    /// active organization members.
    ///
    /// Idempotent: a second call finds no stale assignment and returns
    /// `revoked_count = 0`.
    fn reconcile_team_seats<'a>(
        &'a self,
        command: ReconcileTeamSeatsCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatReconciliation>;

    /// Fills every free seat of the organization subscription from the roster.
    ///
    /// Idempotent: it stops at `seats_purchased` and skips members that already
    /// hold a seat. Returns the members that received a seat.
    fn allocate_team_seats<'a>(
        &'a self,
        command: AllocateTeamSeatsCommand,
    ) -> AppMembershipReadFuture<'a, Vec<TeamSeatAssignment>>;

    /// Bind the caller's unbound team subscription to an organization.
    ///
    /// Idempotent for a caller whose subscription is already bound to the same
    /// organization: the current bound overview is returned unchanged.
    fn bind_team_subscription<'a>(
        &'a self,
        command: BindTeamSubscriptionCommand,
    ) -> AppMembershipReadFuture<'a, TeamSubscriptionOverview>;

    fn shrink_team_subscription<'a>(
        &'a self,
        command: crate::TeamSubscriptionShrinkCommand,
    ) -> AppMembershipReadFuture<'a, crate::TeamSubscriptionShrinkOutcome>;

    /// Page the active department allocation policies of the current pool.
    fn list_team_seat_policies<'a>(
        &'a self,
        query: ListTeamSeatPoliciesQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<TeamSeatPolicy>>;

    /// Create one department policy. An `auto` policy immediately reconciles
    /// and allocates covered members; a `login` policy only records the trigger.
    fn create_team_seat_policy<'a>(
        &'a self,
        command: CreateTeamSeatPolicyCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatPolicy>;

    /// Change an existing policy's allocation type and reconcile its claims.
    fn update_team_seat_policy_allocation<'a>(
        &'a self,
        command: UpdateTeamSeatPolicyAllocationCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatPolicy>;

    /// Delete one policy, releasing lost-support grants or converting their
    /// final support to DIRECT when `keep_assigned` is true.
    fn delete_team_seat_policy<'a>(
        &'a self,
        command: DeleteTeamSeatPolicyCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatPolicyDeleteResult>;

    /// Read-only unmet candidates of `auto` policies (never consumes a seat).
    fn list_team_seat_unmet_candidates<'a>(
        &'a self,
        query: ListTeamSeatUnmetQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<TeamSeatUnmetCandidate>>;

    /// Page the active per-subscription seat blacklist.
    fn list_team_seat_blacklist<'a>(
        &'a self,
        query: ListTeamSeatBlacklistQuery,
    ) -> AppMembershipReadFuture<'a, SdkWorkPageData<TeamSeatBlacklistEntry>>;

    /// Blacklist one member in this pool: revoke every occupied grant and
    /// close every active claim (any source), blocking all future allocation.
    fn add_team_seat_blacklist<'a>(
        &'a self,
        command: AddTeamSeatBlacklistCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatBlacklistEntry>;

    /// Remove one member from the blacklist and re-evaluate AUTO policies only.
    fn remove_team_seat_blacklist<'a>(
        &'a self,
        command: RemoveTeamSeatBlacklistCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatBlacklistResult>;

    /// Explicit login/use trigger for one member's covered DEPT_LOGIN policy.
    fn trigger_team_seat_login<'a>(
        &'a self,
        command: TriggerTeamSeatLoginCommand,
    ) -> AppMembershipReadFuture<'a, TeamSeatAssignment>;
}

/// Operator command that opens or extends an organization (team) seat
/// subscription without an order or payment.
///
/// This is the commercial "open a trial" path used during customer marketing:
/// the operator names the organization being licensed, the sellable team
/// package, the seat count, and a calendar term. Everything below the command
/// reuses the paid team-subscription fulfillment, so benefits, seats, and the
/// expiry sweep behave exactly like a purchase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminGrantTeamSubscriptionCommand {
    /// Tenant/operator scope resolved from the backend principal.
    pub subject: AdminMembershipSubject,
    /// IAM organization id being licensed. The organization must belong to
    /// `subject.tenant_id`; membership verifies it through the IAM directory
    /// port instead of reading IAM tables.
    pub organization_id: String,
    /// Catalog package external id (`membership_package.external_id`).
    pub package_id: i64,
    /// Licensed seat quantity. On an extension this is the new total and must
    /// not drop below the currently assigned seats under the strict policy.
    pub seats: i64,
    /// Extend an existing active term from its current expiry. When false the
    /// command refuses to overwrite an organization that is already licensed.
    pub extend_existing: bool,
    /// Operator note stored in the subscription change log.
    pub reason: Option<String>,
    /// Client-generated idempotency key. A replay with the same key returns
    /// the already granted subscription instead of opening a second term.
    pub request_id: String,
    pub requested_at: String,
}

/// Operator command that expands an organization's running team subscription
/// by additional seats without an order or payment.
///
/// The operator names the organization and the number of seats to add. The
/// command reuses the paid `add_seats` accounting (licensed seat pool plus a
/// prorated current-cycle team-Credit obligation) but has no order/payment
/// rows, exactly like the operator grant path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminExpandTeamSubscriptionSeatsCommand {
    /// Tenant/operator scope resolved from the backend principal.
    pub subject: AdminMembershipSubject,
    /// IAM organization id whose running team subscription is expanded. The
    /// organization must belong to `subject.tenant_id`; membership verifies it
    /// through the IAM directory port.
    pub organization_id: String,
    /// Number of additional seats to license (not the new total).
    pub seats: i64,
    /// Operator note stored in the seat-purchase change log.
    pub reason: Option<String>,
    /// Client-generated idempotency key scoped to the tenant and organization.
    /// A replay returns the already expanded subscription without adding seats
    /// or issuing a second Credit obligation.
    pub request_id: String,
    pub requested_at: String,
}

pub trait AdminMembershipStore {
    fn shrink_team_subscription<'a>(
        &'a self,
        command: crate::TeamSubscriptionShrinkCommand,
    ) -> AdminMembershipFuture<'a, crate::TeamSubscriptionShrinkOutcome>;

    fn list_admin_membership_plans<'a>(
        &'a self,
        query: ListAdminMembershipPlansQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminMembershipPlanItem>>;

    fn create_admin_membership_plan<'a>(
        &'a self,
        command: CreateAdminMembershipPlanCommand,
    ) -> AdminMembershipFuture<'a, AdminMembershipPlanItem>;

    fn update_admin_membership_plan<'a>(
        &'a self,
        command: UpdateAdminMembershipPlanCommand,
    ) -> AdminMembershipFuture<'a, AdminMembershipPlanItem>;

    fn delete_admin_membership_plan<'a>(
        &'a self,
        command: DeleteAdminMembershipPlanCommand,
    ) -> AdminMembershipFuture<'a, bool>;

    fn list_admin_membership_packages<'a>(
        &'a self,
        query: ListAdminMembershipPackagesQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminMembershipPackageItem>>;

    fn list_admin_membership_package_groups<'a>(
        &'a self,
        query: ListAdminMembershipPackageGroupsQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminMembershipPackageGroupItem>>;

    fn create_admin_membership_package_group<'a>(
        &'a self,
        command: CreateAdminMembershipPackageGroupCommand,
    ) -> AdminMembershipFuture<'a, AdminMembershipPackageGroupItem>;

    fn update_admin_membership_package_group<'a>(
        &'a self,
        command: UpdateAdminMembershipPackageGroupCommand,
    ) -> AdminMembershipFuture<'a, AdminMembershipPackageGroupItem>;

    fn delete_admin_membership_package_group<'a>(
        &'a self,
        command: DeleteAdminMembershipPackageGroupCommand,
    ) -> AdminMembershipFuture<'a, bool>;

    fn load_admin_membership_program<'a>(
        &'a self,
        subject: AdminMembershipSubject,
        audience: String,
    ) -> AdminMembershipFuture<'a, AdminMembershipProgramItem>;

    fn update_admin_membership_program<'a>(
        &'a self,
        command: UpdateAdminMembershipProgramCommand,
    ) -> AdminMembershipFuture<'a, AdminMembershipProgramItem>;

    fn create_admin_membership_package<'a>(
        &'a self,
        command: CreateAdminMembershipPackageCommand,
    ) -> AdminMembershipFuture<'a, AdminMembershipPackageItem>;

    fn update_admin_membership_package<'a>(
        &'a self,
        command: UpdateAdminMembershipPackageCommand,
    ) -> AdminMembershipFuture<'a, AdminMembershipPackageItem>;

    fn delete_admin_membership_package<'a>(
        &'a self,
        command: DeleteAdminMembershipPackageCommand,
    ) -> AdminMembershipFuture<'a, bool>;

    fn list_admin_membership_members<'a>(
        &'a self,
        query: ListAdminMembershipMembersQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminMembershipMemberItem>>;

    fn retrieve_admin_membership_member<'a>(
        &'a self,
        query: RetrieveAdminMembershipMemberQuery,
    ) -> AdminMembershipFuture<'a, AdminMembershipMemberItem>;

    fn update_admin_membership_member_status<'a>(
        &'a self,
        command: UpdateAdminMembershipMemberStatusCommand,
    ) -> AdminMembershipFuture<'a, AdminMembershipMemberItem>;

    fn list_admin_membership_entitlements<'a>(
        &'a self,
        query: ListAdminMembershipEntitlementsQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminMembershipEntitlementItem>>;

    /// Organization (team) subscription read model for admin/ops surfaces.
    ///
    /// Projects membership-owned facts only (`membership_subscription` joined to
    /// `membership_plan` for the plan name); the organization roster and caller
    /// roles stay IAM-owned and are composed by the caller.
    fn list_admin_team_subscriptions<'a>(
        &'a self,
        query: ListAdminTeamSubscriptionsQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminTeamSubscriptionItem>>;

    /// Organization seat assignments for the admin/ops surface.
    ///
    /// Membership-owned rows only; `seats_purchased` is not an upper bound here
    /// because a legacy `flex_overflow` subscription may already hold more
    /// active assignments than purchased seats; the ops surface must see them.
    fn list_admin_team_seats<'a>(
        &'a self,
        query: ListAdminTeamSeatsQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminTeamSeatItem>>;

    /// Admin seat detail/history for one member.
    fn load_admin_team_seat_detail<'a>(
        &'a self,
        query: AdminTeamSeatDetailQuery,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatDetail>;

    /// Admin bulk release with per-item results.
    fn bulk_release_admin_team_seats<'a>(
        &'a self,
        command: AdminBulkReleaseTeamSeatsCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatBulkReleaseResult>;

    /// Admin seat change-log audit page.
    fn list_admin_team_seat_audit<'a>(
        &'a self,
        query: ListAdminTeamSeatAuditQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<TeamSeatAuditEntry>>;

    /// Export one organization's occupied commercial-team-seat roster.
    fn export_admin_team_seats<'a>(
        &'a self,
        query: AdminExportTeamSeatsQuery,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatExportResult>;

    /// Read the scoped backend commercial team-seat overview.
    fn load_admin_team_seat_overview<'a>(
        &'a self,
        query: AdminTeamSeatOverviewQuery,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatOverview>;

    /// Assign a seat to an active organization member from the admin surface.
    ///
    /// Enforces the `seats_purchased` cap, returns the existing active
    /// assignment on a repeat call (idempotent), and validates the target
    /// against the IAM directory port.
    fn assign_admin_team_seat<'a>(
        &'a self,
        command: AdminAssignTeamSeatCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatItem>;

    /// Release an active seat assignment from the admin surface.
    fn release_admin_team_seat<'a>(
        &'a self,
        command: AdminReleaseTeamSeatCommand,
    ) -> AdminMembershipFuture<'a, ()>;

    /// Update the subscription seat policy and auto-assign flag.
    fn update_admin_team_seat_policy<'a>(
        &'a self,
        command: AdminUpdateTeamSeatPolicyCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSubscriptionItem>;

    /// Revoke seat assignments whose user IAM no longer reports as an active
    /// organization member. Idempotent: a second call revokes nothing.
    fn reconcile_admin_team_seats<'a>(
        &'a self,
        command: AdminReconcileTeamSeatsCommand,
    ) -> AdminMembershipFuture<'a, TeamSeatReconciliation>;

    /// Fills every free seat from the organization roster.
    ///
    /// Idempotent: it stops at `seats_purchased` and skips members that already
    /// hold a seat. Returns the members that received a seat.
    fn allocate_admin_team_seats<'a>(
        &'a self,
        command: AdminAllocateTeamSeatsCommand,
    ) -> AdminMembershipFuture<'a, Vec<AdminTeamSeatItem>>;

    /// Admin read of the active department seat policies.
    fn list_admin_team_seat_policies<'a>(
        &'a self,
        query: ListAdminTeamSeatPoliciesQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminTeamSeatPolicy>>;

    /// Admin create of a department seat policy.
    fn create_admin_team_seat_policy<'a>(
        &'a self,
        command: AdminCreateTeamSeatPolicyCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatPolicy>;

    /// Admin allocation-type update of a department seat policy.
    fn update_admin_team_seat_policy_allocation<'a>(
        &'a self,
        command: AdminUpdateTeamSeatPolicyAllocationCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatPolicy>;

    /// Admin delete of a department seat policy (release or keep-convert).
    fn delete_admin_team_seat_policy<'a>(
        &'a self,
        command: AdminDeleteTeamSeatPolicyCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatPolicyDeleteResult>;

    /// Admin read of the unmet AUTO-policy candidates (read-only).
    fn list_admin_team_seat_unmet_candidates<'a>(
        &'a self,
        query: ListAdminTeamSeatUnmetQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminTeamSeatUnmetCandidate>>;

    /// Admin read of the active seat blacklist.
    fn list_admin_team_seat_blacklist<'a>(
        &'a self,
        query: ListAdminTeamSeatBlacklistQuery,
    ) -> AdminMembershipFuture<'a, SdkWorkPageData<AdminTeamSeatBlacklistEntry>>;

    /// Admin add of one member to the seat blacklist.
    fn add_admin_team_seat_blacklist<'a>(
        &'a self,
        command: AdminAddTeamSeatBlacklistCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatBlacklistEntry>;

    /// Admin removal of one member from the seat blacklist (AUTO re-evaluated).
    fn remove_admin_team_seat_blacklist<'a>(
        &'a self,
        command: AdminRemoveTeamSeatBlacklistCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatBlacklistResult>;

    /// Admin explicit LOGIN/use trigger for one member.
    fn trigger_admin_team_seat_login<'a>(
        &'a self,
        command: AdminTriggerTeamSeatLoginCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSeatItem>;

    /// Opens or extends an organization (team) seat subscription.
    ///
    /// Reuses the paid fulfillment path (plan/package resolution, seat pool,
    /// entitlement grants, period rows) but skips the order and payment. The
    /// term ends at the requested calendar duration with no post-expiry grace,
    /// so the lifecycle sweep expires the trial at `expires_at`.
    fn grant_admin_team_subscription<'a>(
        &'a self,
        command: AdminGrantTeamSubscriptionCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSubscriptionItem>;

    /// Expands an organization's running team subscription by additional seats
    /// without an order or payment.
    ///
    /// The paid `add_seats` accounting is reused: `seats_purchased` grows and a
    /// prorated team-Credit obligation for the remainder of the current cycle
    /// is recorded for the added seats. `idempotencyKey` makes a replay return
    /// the same subscription without a second expansion or Credit obligation.
    fn expand_admin_team_subscription_seats<'a>(
        &'a self,
        command: AdminExpandTeamSubscriptionSeatsCommand,
    ) -> AdminMembershipFuture<'a, AdminTeamSubscriptionItem>;
}

#[cfg(test)]
mod catalog_classification_tests {
    use super::*;

    #[test]
    fn purchase_model_vocabulary_accepts_only_the_derived_models() {
        assert!(is_valid_membership_purchase_model("subscription"));
        assert!(is_valid_membership_purchase_model("one_time"));
        assert!(!is_valid_membership_purchase_model("mixed"));
        assert!(!is_valid_membership_purchase_model(""));
    }

    #[test]
    fn seat_policy_updates_only_enable_strict_while_flex_stays_readable() {
        assert!(is_valid_membership_seat_policy("strict"));
        assert!(is_valid_membership_seat_policy("flex_overflow"));
        assert!(is_valid_membership_seat_policy_update("strict"));
        assert!(!is_valid_membership_seat_policy_update("flex_overflow"));
        assert!(validate_membership_seat_policy_update("strict").is_ok());
        let error = validate_membership_seat_policy_update("flex_overflow")
            .expect_err("flex_overflow must never be an update target");
        assert_eq!(
            error.kind(),
            &sdkwork_contract_service::CommerceServiceErrorKind::Validation
        );
        assert!(error.message().contains("invalid_seat_policy"));
    }

    #[test]
    fn duration_defaults_never_imply_a_one_time_purchase() {
        for days in [1_i64, 7, 30, 90, 365, 3650] {
            assert_ne!(default_billing_cycle_for_duration(days), "once");
        }
        assert_eq!(default_billing_cycle_for_duration(30), "month");
        assert_eq!(default_billing_cycle_for_duration(90), "quarter");
        assert_eq!(default_billing_cycle_for_duration(365), "year");
    }

    #[test]
    fn audience_change_is_only_refused_while_packages_sell_the_plan() {
        // Same audience: never a conflict, regardless of coverage.
        assert!(!plan_audience_change_conflicts("personal", "personal", 3));
        assert!(!plan_audience_change_conflicts("team", "team", 0));
        // Audience flip with sellable packages: refused.
        assert!(plan_audience_change_conflicts("personal", "team", 1));
        assert!(plan_audience_change_conflicts("team", "personal", 12));
        // Audience flip on an empty plan: allowed.
        assert!(!plan_audience_change_conflicts("personal", "team", 0));
    }

    /// The storefront renders the membership term from the catalog read
    /// models, so both catalog levels must keep serving it as a camelCase
    /// int64 string instead of forcing a hardcoded 365-day fallback.
    #[test]
    fn catalog_read_models_serialize_the_billing_term_for_the_wire() {
        let package = AppMembershipPackageItem {
            id: 811,
            duration_days: 365,
            recurrence_cycle: Some("once".to_owned()),
            ..AppMembershipPackageItem::default()
        };
        let package_json =
            serde_json::to_value(&package).expect("package item must serialize to JSON");
        assert_eq!(
            package_json
                .get("durationDays")
                .and_then(|value| value.as_str()),
            Some("365")
        );
        assert_eq!(
            package_json
                .get("recurrenceCycle")
                .and_then(|value| value.as_str()),
            Some("once")
        );
        assert!(
            package_json.get("duration_days").is_none(),
            "the wire field is camelCase only"
        );

        let group = AppMembershipPackageGroupItem {
            id: 801,
            duration_days: 365,
            billing_cycle: Some("once".to_owned()),
            ..AppMembershipPackageGroupItem::default()
        };
        let group_json =
            serde_json::to_value(&group).expect("package group item must serialize to JSON");
        assert_eq!(
            group_json
                .get("durationDays")
                .and_then(|value| value.as_str()),
            Some("365")
        );
        assert_eq!(
            group_json
                .get("billingCycle")
                .and_then(|value| value.as_str()),
            Some("once")
        );
    }
}
