//! Commercial team-seat source claims, department policies and blacklist.
//!
//! The occupied grant (`membership_seat_assignment`, ACTIVE or SUSPENDED) is the
//! only seat-count authority. A grant is supported by one or more active rows
//! in `membership_seat_source_claim` (DIRECT, DEPT_AUTO, DEPT_LOGIN, EXTERNAL);
//! claims never count as seats. A department policy
//! (`membership_seat_policy`) is a recurring source of DEPT_AUTO / DEPT_LOGIN
//! claims, and `membership_seat_blacklist` blocks every source for one member
//! inside one subscription pool.
//!
//! IAM owns departments, department memberships and users. Every read of those
//! facts goes through the injected [`IamOrganizationDirectory`] port; this
//! module never names an `iam_*` table. Capacity, the ledger and the policy
//! state stay membership-owned and are always checked inside one transaction
//! serialized by the per-subscription advisory lock.
//!
//! Trigger semantics:
//! * policy create/update/delete, direct assign, blacklist add/remove and
//!   explicit reconcile synchronously re-evaluate the membership-owned policy
//!   state against an IAM directory snapshot;
//! * `auto` policy creation allocates covered, eligible members immediately in
//!   the documented deterministic order below;
//! * a `login` policy never allocates on creation. Only the explicit
//!   [`trigger_team_seat_login`] / policy-reconciliation path of a member's
//!   login allocates a DEPT_LOGIN grant, and it refuses an expired/suspended
//!   pool or exhausted capacity;
//! * an IAM-driven continuous event callback is NOT wired. Membership changes
//!   made directly in IAM become effective on the next idempotent
//!   `reconcile_team_seats` call (or any of the synchronous triggers above).
//!
//! Deterministic order (stable across repeated runs and retries):
//! 1. Policies are evaluated deepest department first (`depth DESC`), then
//!    earliest `created_at`, then policy id. `depth` is the distance from the
//!    IAM department root, read from the IAM closure projection.
//! 2. A policy's candidates are its active organization members assigned to the
//!    policy department or a descendant. A member is represented by their
//!    deepest matching department (ties: department id ascending). Candidates
//!    are ordered by that relative depth DESC, then earliest IAM assignment
//!    `effective_from` (`joined_at`, unknown last), then user id ascending.
//! 3. A member already holding an occupied grant only gains a claim; only a
//!    member without a grant consumes free capacity, in that same order.
//!
//! A member may be covered by several departments and by parent and child
//! policies. Each applicable policy contributes its own claim (all `depth`s,
//! not just the closest one), so the parent/child coexistence rule and the
//! "one member, one seat" invariant hold together: every claim points at the
//! same single occupied grant. "Closest" only decides candidate priority.

use std::collections::{HashMap, HashSet};

use sdkwork_contract_service::CommerceServiceError;
use sdkwork_iam_directory_repository_sqlx::{
    IamOrganizationDepartmentRecord, IamOrganizationDirectory, IamOrganizationMemberQuery,
    IamOrganizationMemberRecord, ManagementScope,
};
use sdkwork_utils_rust::SdkWorkPageData;
use sqlx::{PgPool, Postgres, Row, Transaction};

use crate::entity_id::next_snowflake_id;
use crate::enterprise_service_availability::{
    ensure_enterprise_service_available, resolve_enterprise_service_availability,
    EnterpriseServiceAvailability, EnterpriseServiceAvailabilityPort,
};
use crate::pagination::{MembershipListQuery, offset_page};
use crate::postgres::{
    authorize_team_seat_management, directory_error, ensure_bound_team_scope,
    insert_seat_change_log, insert_system_seat_change_log, integer_cell, optional_string_cell,
    require_full_organization_team_seat_scope, require_team_seat_scope, store_error, string_cell,
    team_seat_target_in_scope,
};
use crate::shared::stable_membership_i64_id;
use crate::types::*;

// ── Pure vocabulary / ordering helpers ────────────────────────────────────

/// The claim source type produced by one department allocation policy type.
#[must_use]
pub(crate) fn allocation_source_type(allocation_type: &str) -> Option<&'static str> {
    match allocation_type.trim().to_ascii_lowercase().as_str() {
        "auto" => Some("dept_auto"),
        "login" => Some("dept_login"),
        _ => None,
    }
}

/// Normalize a policy allocation type. `None` for anything but auto/login.
#[must_use]
pub(crate) fn normalize_allocation_type(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "auto" => Some("auto"),
        "login" => Some("login"),
        _ => None,
    }
}

/// Display priority of a source type (PRD 5.2):
/// DIRECT > API > DEPT_AUTO > DEPT_LOGIN > EXTERNAL_SYNC.
#[must_use]
pub(crate) fn source_priority(source_type: &str) -> u8 {
    match source_type {
        "direct" => 0,
        "dept_auto" => 2,
        "dept_login" => 3,
        "external" => 4,
        _ => 5,
    }
}

/// Distinct supporting source types in display-priority order.
///
/// Duplicate claims of the same source type do not add a second "supporting
/// source": the occupied seat is still one seat supported by N source types.
#[must_use]
pub(crate) fn supporting_sources<'a>(sources: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut distinct: HashSet<&str> = HashSet::new();
    for source in sources {
        distinct.insert(source);
    }
    let mut ordered: Vec<&str> = distinct.into_iter().collect();
    ordered.sort_by(|a, b| source_priority(a).cmp(&source_priority(b)).then(a.cmp(b)));
    ordered.into_iter().map(str::to_owned).collect()
}

/// The display-primary source: the first entry of the ordered supporting set.
#[must_use]
pub(crate) fn primary_source(sources: &[String]) -> Option<String> {
    sources.first().cloned()
}

/// Lowest free seat number in `1..=seats_purchased`.
#[must_use]
pub(crate) fn next_free_seat_number(occupied: &HashSet<i64>, seats_purchased: i64) -> Option<i64> {
    if seats_purchased <= 0 {
        return None;
    }
    (1..=seats_purchased).find(|candidate| !occupied.contains(candidate))
}

/// A department ancestor conflict for the official parent-before-child rule.
///
/// Returns the first (nearest) active ancestor policy id of the *same
/// allocation type*. The same department itself is handled by the unique
/// active-policy index. Creating a child while an ancestor of another type
/// exists is allowed, and creating an ancestor after a child is always allowed.
#[must_use]
pub(crate) fn same_type_ancestor_conflict(
    ancestors_nearest_first: &[String],
    allocation_type: &str,
    existing: &HashMap<String, Vec<(String, String)>>, // department_id -> [(allocation_type, policy_id)]
    excluded_policy_id: Option<&str>,
) -> Option<String> {
    for ancestor in ancestors_nearest_first {
        if let Some(policies) = existing.get(ancestor) {
            for (existing_type, policy_id) in policies {
                if existing_type == allocation_type
                    && excluded_policy_id != Some(policy_id.as_str())
                {
                    return Some(policy_id.clone());
                }
            }
        }
    }
    None
}

#[derive(Debug, Clone)]
struct SubscriptionState {
    seats_purchased: i64,
    seats_used: i64,
    allocatable: bool,
}

#[derive(Debug, Clone)]
struct PolicyNode {
    policy_id: String,
    subscription_id: String,
    department_id: String,
    allocation_type: String,
    state: String,
    created_by_user_id: String,
    created_at: String,
    updated_at: String,
    depth: i64,
}

#[derive(Debug, Clone)]
struct GrantNode {
    assignment_id: String,
    user_id: String,
    seat_no: i64,
    state: String,
}

#[derive(Debug, Clone)]
struct ClaimNode {
    claim_id: String,
    assignment_id: String,
    user_id: String,
    source_type: String,
    policy_id: Option<String>,
    department_id: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct CoverageChoice {
    department_id: String,
    depth: i64,
    joined_at: Option<String>,
    membership_id: Option<String>,
    display_name: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct DirectorySnapshot {
    departments: HashMap<String, IamOrganizationDepartmentRecord>,
    active_members: HashMap<String, IamOrganizationMemberRecord>,
    /// policy id -> (user id -> deepest covered department choice)
    coverage: HashMap<String, HashMap<String, CoverageChoice>>,
}

#[derive(Debug, Clone, Default)]
struct PolicyItemReadModel {
    items: Vec<TeamSeatPolicy>,
    unmet: Vec<TeamSeatUnmetCandidate>,
}

/// Per-call result of the idempotent policy evaluation.
#[derive(Debug, Clone, Default)]
pub(crate) struct EvaluationOutcome {
    pub claims_added: i64,
    pub claims_closed: i64,
    pub grants_created: i64,
    pub grant_revoked: i64,
    pub seats_used: i64,
    pub seats_purchased: i64,
}

fn internal_error(reason: &str) -> CommerceServiceError {
    CommerceServiceError::conflict(reason)
}

/// Load one membership subscription by id inside a tenant/organization scope.
async fn load_subscription_state<'e, E>(
    executor: E,
    tenant_id: &str,
    organization_id: &str,
    subscription_id: &str,
) -> AppMembershipResult<Option<SubscriptionState>>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let row = sqlx::query(
        r#"
        SELECT
            ms.id AS subscription_id,
            CAST(ms.owner_user_id AS TEXT) AS owner_user_id,
            CAST(ms.status AS TEXT) AS subscription_status,
            CAST(COALESCE(ms.seats_purchased, 0) AS INTEGER) AS seats_purchased,
            CAST(COALESCE(ms.seats_used, 0) AS INTEGER) AS seats_used,
            CAST((ms.expires_at IS NULL OR ms.expires_at > NOW()
                  OR (ms.grace_until IS NOT NULL AND ms.grace_until > NOW())) AS BOOLEAN)
                AS within_term
        FROM membership_subscription ms
        WHERE ms.id = $1
          AND ms.tenant_id = CAST($2 AS TEXT)
          AND ms.subject_type = 'organization'
          AND ms.subject_id = CAST($3 AS TEXT)
          AND ms.organization_binding_status = 'bound'
        LIMIT 1
        "#,
    )
    .bind(subscription_id)
    .bind(tenant_id)
    .bind(organization_id)
    .fetch_optional(executor)
    .await
    .map_err(|error| {
        store_error(
            "failed to load the team subscription for policy evaluation",
            error,
        )
    })?;
    let Some(row) = row else {
        return Ok(None);
    };
    let status = string_cell(&row, "subscription_status");
    let within_term = row
        .try_get::<Option<bool>, _>("within_term")
        .map_err(|error| store_error("failed to decode the team subscription term", error))?
        .unwrap_or(false);
    Ok(Some(SubscriptionState {
        allocatable: within_term
            && matches!(
                status.as_str(),
                "pending_activation" | "active" | "grace_period"
            ),
        seats_purchased: integer_cell(&row, "seats_purchased").max(0),
        seats_used: integer_cell(&row, "seats_used").max(0),
    }))
}

/// Page the IAM-owned active organization members through the read port.
async fn load_active_member_page(
    directory: &dyn IamOrganizationDirectory,
    tenant_id: &str,
    organization_id: &str,
) -> AppMembershipResult<HashMap<String, IamOrganizationMemberRecord>> {
    let mut members = HashMap::new();
    let mut offset = 0_i64;
    const PAGE_LIMIT: i64 = 200;
    loop {
        let page = directory
            .list_active_members(
                tenant_id,
                organization_id,
                IamOrganizationMemberQuery {
                    q: None,
                    offset,
                    limit: PAGE_LIMIT,
                },
            )
            .await
            .map_err(|error| {
                directory_error(
                    "failed to list active organization members for seat policies",
                    error,
                )
            })?;
        let page_len = page.len() as i64;
        for member in page {
            members.insert(member.user_id.clone(), member);
        }
        if page_len < PAGE_LIMIT || page_len == 0 {
            break;
        }
        offset += PAGE_LIMIT;
    }
    Ok(members)
}

/// Load the IAM directory facts once for one membership policy evaluation.
async fn load_directory_snapshot(
    directory: &dyn IamOrganizationDirectory,
    tenant_id: &str,
    organization_id: &str,
    policies: &[PolicyNode],
) -> AppMembershipResult<DirectorySnapshot> {
    let department_rows = directory
        .list_organization_departments(tenant_id, organization_id)
        .await
        .map_err(|error| {
            directory_error("failed to load the organization department tree", error)
        })?;
    let mut departments = HashMap::with_capacity(department_rows.len());
    for department in department_rows {
        departments.insert(department.department_id.clone(), department);
    }
    let active_members = load_active_member_page(directory, tenant_id, organization_id).await?;
    let mut coverage: HashMap<String, HashMap<String, CoverageChoice>> = HashMap::new();
    for policy in policies {
        let members = directory
            .list_active_department_members(tenant_id, organization_id, &policy.department_id, true)
            .await
            .map_err(|error| {
                directory_error("failed to load department members for seat policy", error)
            })?;
        let mut by_user: HashMap<String, CoverageChoice> = HashMap::new();
        for member in members {
            if !active_members.contains_key(&member.user_id) {
                continue;
            }
            let choice = CoverageChoice {
                department_id: member.department_id.clone(),
                depth: member.depth,
                joined_at: member.joined_at.clone(),
                membership_id: member.membership_id.clone(),
                display_name: member.display_name.clone(),
            };
            let replace = match by_user.get(&member.user_id) {
                Some(current) => {
                    choice.depth > current.depth
                        || (choice.depth == current.depth
                            && choice.department_id < current.department_id)
                }
                None => true,
            };
            if replace {
                by_user.insert(member.user_id, choice);
            }
        }
        coverage.insert(policy.policy_id.clone(), by_user);
    }
    Ok(DirectorySnapshot {
        departments,
        active_members,
        coverage,
    })
}

fn department_depth(
    departments: &HashMap<String, IamOrganizationDepartmentRecord>,
    department_id: &str,
) -> i64 {
    departments
        .get(department_id)
        .map(|department| department.depth)
        .unwrap_or(0)
}

/// Policies in the deterministic evaluation order (deepest department first,
/// then earliest creation, then policy id).
fn ordered_for_evaluation(mut policies: Vec<PolicyNode>) -> Vec<PolicyNode> {
    policies.sort_by(|a, b| {
        b.depth
            .cmp(&a.depth)
            .then_with(|| a.created_at.cmp(&b.created_at))
            .then_with(|| a.policy_id.cmp(&b.policy_id))
    });
    policies
}

/// Covered candidates of one policy in deterministic allocation order.
fn ordered_candidates(coverage: &HashMap<String, CoverageChoice>) -> Vec<(String, CoverageChoice)> {
    let mut candidates: Vec<(String, CoverageChoice)> = coverage
        .iter()
        .map(|(user, choice)| (user.clone(), choice.clone()))
        .collect();
    candidates.sort_by(|(a_user, a), (b_user, b)| {
        b.depth
            .cmp(&a.depth)
            .then_with(|| a.joined_at.is_none().cmp(&b.joined_at.is_none()))
            .then_with(|| a.joined_at.cmp(&b.joined_at))
            .then_with(|| a_user.cmp(b_user))
    });
    candidates
}

/// Read-only simulation of the auto allocation order.
///
/// Never writes and never consumes a seat. `occupied_user_ids` are the current
/// occupied grant holders; a member already occupied (or simulated as allocated
/// by an earlier policy in the same order) is not reported. Only `auto` policies
/// have unmet candidates: a `login` policy waits for its trigger by design.
fn simulate_unmet(
    policies: &[PolicyNode],
    snapshot: &DirectorySnapshot,
    occupied_user_ids: &HashSet<String>,
    blacklisted: &HashSet<String>,
    seats_purchased: i64,
    seats_used: i64,
) -> (Vec<TeamSeatUnmetCandidate>, HashMap<String, i64>) {
    let mut free = (seats_purchased.max(0) - seats_used.max(0)).max(0);
    let mut seated: HashSet<String> = occupied_user_ids.clone();
    let mut unmet = Vec::new();
    let mut counts: HashMap<String, i64> = HashMap::new();
    for policy in policies {
        if policy.allocation_type != "auto" {
            continue;
        }
        let Some(coverage) = snapshot.coverage.get(&policy.policy_id) else {
            continue;
        };
        for (user_id, choice) in ordered_candidates(coverage) {
            if blacklisted.contains(&user_id) || seated.contains(&user_id) {
                continue;
            }
            if free > 0 {
                free -= 1;
                seated.insert(user_id);
                continue;
            }
            counts.entry(policy.policy_id.clone()).or_insert(0);
            *counts.get_mut(&policy.policy_id).expect("just inserted") += 1;
            unmet.push(TeamSeatUnmetCandidate {
                policy_id: policy.policy_id.clone(),
                department_id: policy.department_id.clone(),
                allocation_type: policy.allocation_type.clone(),
                user_id,
                member_department_id: choice.department_id,
                reason: "capacity_exhausted".to_owned(),
            });
        }
    }
    (unmet, counts)
}

fn policy_from_row(row: &sqlx::postgres::PgRow, depth: i64) -> PolicyNode {
    PolicyNode {
        policy_id: string_cell(row, "policy_id"),
        subscription_id: string_cell(row, "subscription_id"),
        department_id: string_cell(row, "department_id"),
        allocation_type: string_cell(row, "allocation_type"),
        state: string_cell(row, "policy_state"),
        created_by_user_id: string_cell(row, "created_by_user_id"),
        created_at: string_cell(row, "created_at"),
        updated_at: string_cell(row, "updated_at"),
        depth,
    }
}

const LOAD_ACTIVE_POLICIES_SQL: &str = r#"
SELECT
    CAST(id AS TEXT) AS policy_id,
    CAST(subscription_id AS TEXT) AS subscription_id,
    CAST(department_id AS TEXT) AS department_id,
    allocation_type,
    CAST(state AS TEXT) AS policy_state,
    CAST(created_by_user_id AS TEXT) AS created_by_user_id,
    CAST(created_at AS TEXT) AS created_at,
    CAST(updated_at AS TEXT) AS updated_at
FROM membership_seat_policy
WHERE tenant_id = CAST($1 AS TEXT)
  AND organization_id = CAST($2 AS TEXT)
  AND subscription_id = $3
  AND state = 'active'
ORDER BY created_at ASC, id ASC
"#;

async fn load_active_policies<'e, E>(
    executor: E,
    tenant_id: &str,
    organization_id: &str,
    subscription_id: &str,
) -> AppMembershipResult<Vec<PolicyNode>>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let rows = sqlx::query(LOAD_ACTIVE_POLICIES_SQL)
        .bind(tenant_id)
        .bind(organization_id)
        .bind(subscription_id)
        .fetch_all(executor)
        .await
        .map_err(|error| store_error("failed to load active team seat policies", error))?;
    Ok(rows.iter().map(|row| policy_from_row(row, 0)).collect())
}

fn apply_policy_depths(
    policies: &mut [PolicyNode],
    departments: &HashMap<String, IamOrganizationDepartmentRecord>,
) {
    for policy in policies {
        policy.depth = department_depth(departments, &policy.department_id);
    }
}

async fn load_occupied_grants<'e, E>(
    executor: E,
    tenant_id: &str,
    organization_id: &str,
    subscription_id: &str,
) -> AppMembershipResult<Vec<GrantNode>>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let rows = sqlx::query(
        r#"
        SELECT
            CAST(id AS TEXT) AS assignment_id,
            CAST(user_id AS TEXT) AS user_id,
            CAST(seat_no AS INTEGER) AS seat_no,
            CAST(state AS TEXT) AS assignment_state
        FROM membership_seat_assignment
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND subscription_id = $3
          AND state IN ('active', 'suspended')
        ORDER BY seat_no ASC, id ASC
        "#,
    )
    .bind(tenant_id)
    .bind(organization_id)
    .bind(subscription_id)
    .fetch_all(executor)
    .await
    .map_err(|error| store_error("failed to load occupied team seat grants", error))?;
    Ok(rows
        .iter()
        .map(|row| GrantNode {
            assignment_id: string_cell(row, "assignment_id"),
            user_id: string_cell(row, "user_id"),
            seat_no: integer_cell(row, "seat_no"),
            state: string_cell(row, "assignment_state"),
        })
        .collect())
}

async fn load_active_claims<'e, E>(
    executor: E,
    tenant_id: &str,
    organization_id: &str,
    subscription_id: &str,
) -> AppMembershipResult<Vec<ClaimNode>>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let rows = sqlx::query(
        r#"
        SELECT
            CAST(id AS TEXT) AS claim_id,
            CAST(assignment_id AS TEXT) AS assignment_id,
            CAST(user_id AS TEXT) AS user_id,
            source_type,
            CAST(policy_id AS TEXT) AS policy_id,
            CAST(department_id AS TEXT) AS department_id
        FROM membership_seat_source_claim
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND subscription_id = $3
          AND state = 'active'
        ORDER BY created_at ASC, id ASC
        "#,
    )
    .bind(tenant_id)
    .bind(organization_id)
    .bind(subscription_id)
    .fetch_all(executor)
    .await
    .map_err(|error| store_error("failed to load active team seat source claims", error))?;
    Ok(rows
        .iter()
        .map(|row| ClaimNode {
            claim_id: string_cell(row, "claim_id"),
            assignment_id: string_cell(row, "assignment_id"),
            user_id: string_cell(row, "user_id"),
            source_type: string_cell(row, "source_type"),
            policy_id: optional_string_cell(row, "policy_id"),
            department_id: optional_string_cell(row, "department_id"),
        })
        .collect())
}

async fn load_blacklisted_user_ids<'e, E>(
    executor: E,
    tenant_id: &str,
    organization_id: &str,
    subscription_id: &str,
) -> AppMembershipResult<HashSet<String>>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let rows = sqlx::query(
        r#"
        SELECT CAST(user_id AS TEXT) AS user_id
        FROM membership_seat_blacklist
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND subscription_id = $3
          AND state = 'active'
        ORDER BY user_id ASC
        "#,
    )
    .bind(tenant_id)
    .bind(organization_id)
    .bind(subscription_id)
    .fetch_all(executor)
    .await
    .map_err(|error| store_error("failed to load active team seat blacklist", error))?;
    Ok(rows.iter().map(|row| string_cell(row, "user_id")).collect())
}

/// Close one active claim, recording its terminal state and one audit row.
async fn close_claim(
    tx: &mut Transaction<'_, Postgres>,
    scope: &AppMembershipTeamScope,
    subscription_id: &str,
    claim: &ClaimNode,
    new_state: &str,
    reason: &str,
    operator_user_id: &str,
    now: &str,
) -> AppMembershipResult<bool> {
    let updated = sqlx::query(
        r#"
        UPDATE membership_seat_source_claim
        SET state = $1,
            closed_at = CAST($2 AS TIMESTAMPTZ),
            close_reason = $3,
            updated_at = CAST($2 AS TIMESTAMPTZ)
        WHERE id = $4
          AND tenant_id = CAST($5 AS TEXT)
          AND subscription_id = $6
          AND state = 'active'
        "#,
    )
    .bind(new_state)
    .bind(now)
    .bind(reason)
    .bind(&claim.claim_id)
    .bind(&scope.tenant_id)
    .bind(subscription_id)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to close a team seat source claim", error))?;
    if updated.rows_affected() != 1 {
        return Ok(false);
    }
    insert_seat_change_log(
        tx,
        &scope.tenant_id,
        &scope.organization_id,
        subscription_id,
        &claim.user_id,
        operator_user_id,
        "seat_claim",
        reason,
        serde_json::json!({
            "claimId": &claim.claim_id,
            "sourceType": &claim.source_type,
            "policyId": claim.policy_id.as_deref(),
            "departmentId": claim.department_id.as_deref(),
            "state": new_state,
            "reason": reason,
        }),
        now,
    )
    .await?;
    Ok(true)
}

/// Insert one active claim. Returns `false` when an identical active claim
/// already exists (the partial unique index makes the retry idempotent).
#[allow(clippy::too_many_arguments)]
async fn insert_claim(
    tx: &mut Transaction<'_, Postgres>,
    scope: &AppMembershipTeamScope,
    subscription_id: &str,
    assignment_id: &str,
    user_id: &str,
    source_type: &str,
    policy_id: Option<&str>,
    department_id: Option<&str>,
    operator_user_id: &str,
    reason: &str,
    now: &str,
) -> AppMembershipResult<bool> {
    let claim_id = next_snowflake_id();
    let inserted = sqlx::query(
        r#"
        INSERT INTO membership_seat_source_claim
            (id, uuid, tenant_id, organization_id, subscription_id, assignment_id,
             user_id, source_type, policy_id, department_id, state, created_at,
             updated_at, closed_at, close_reason)
        VALUES
            ($1, $2, CAST($3 AS TEXT), CAST($4 AS TEXT), $5, CAST($6 AS TEXT),
             CAST($7 AS TEXT), $8, CAST($9 AS TEXT), CAST($10 AS TEXT), 'active',
             CAST($11 AS TIMESTAMPTZ), CAST($11 AS TIMESTAMPTZ), NULL, NULL)
        ON CONFLICT DO NOTHING
        "#,
    )
    .bind(&claim_id)
    .bind(sdkwork_utils_rust::uuid())
    .bind(&scope.tenant_id)
    .bind(&scope.organization_id)
    .bind(subscription_id)
    .bind(assignment_id)
    .bind(user_id)
    .bind(source_type)
    .bind(policy_id)
    .bind(department_id)
    .bind(now)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to insert a team seat source claim", error))?;
    if inserted.rows_affected() != 1 {
        return Ok(false);
    }
    insert_seat_change_log(
        tx,
        &scope.tenant_id,
        &scope.organization_id,
        subscription_id,
        user_id,
        operator_user_id,
        "seat_claim",
        reason,
        serde_json::json!({
            "claimId": &claim_id,
            "sourceType": source_type,
            "policyId": policy_id,
            "departmentId": department_id,
            "state": "active",
            "reason": reason,
        }),
        now,
    )
    .await?;
    Ok(true)
}

/// Assert/insert the DIRECT claim on an occupied grant. Occupies no new seat.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn assert_direct_claim(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: &str,
    organization_id: &str,
    subscription_id: &str,
    assignment_id: &str,
    user_id: &str,
    operator_user_id: &str,
    now: &str,
) -> AppMembershipResult<bool> {
    let scope = AppMembershipTeamScope {
        tenant_id: tenant_id.to_owned(),
        organization_id: organization_id.to_owned(),
        user_id: operator_user_id.to_owned(),
    };
    let exists: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1
            FROM membership_seat_source_claim
            WHERE tenant_id = CAST($1 AS TEXT)
              AND subscription_id = $2
              AND assignment_id = CAST($3 AS TEXT)
              AND source_type = 'direct'
              AND state = 'active'
        )
        "#,
    )
    .bind(tenant_id)
    .bind(subscription_id)
    .bind(assignment_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| store_error("failed to inspect the direct seat claim", error))?;
    if exists {
        return Ok(false);
    }
    insert_claim(
        tx,
        &scope,
        subscription_id,
        assignment_id,
        user_id,
        "direct",
        None,
        None,
        operator_user_id,
        "direct_assign",
        now,
    )
    .await
}

/// Revoke one occupied grant once and write its `seat_revoke` audit row.
async fn revoke_grant(
    tx: &mut Transaction<'_, Postgres>,
    scope: &AppMembershipTeamScope,
    subscription_id: &str,
    grant: &GrantNode,
    reason: &str,
    operator_user_id: &str,
    now: &str,
) -> AppMembershipResult<bool> {
    let updated = sqlx::query(
        r#"
        UPDATE membership_seat_assignment
        SET state = 'revoked',
            revoked_at = CAST($1 AS TIMESTAMPTZ),
            revoked_reason = $2,
            revoke_actor_user_id = CAST($3 AS TEXT),
            version = version + 1,
            updated_at = CAST($1 AS TIMESTAMPTZ)
        WHERE id = $4
          AND tenant_id = CAST($5 AS TEXT)
          AND subscription_id = $6
          AND state IN ('active', 'suspended')
        "#,
    )
    .bind(now)
    .bind(reason)
    .bind(operator_user_id)
    .bind(&grant.assignment_id)
    .bind(&scope.tenant_id)
    .bind(subscription_id)
    .execute(&mut **tx)
    .await
    .map_err(|error| store_error("failed to revoke an unsupported team seat grant", error))?;
    if updated.rows_affected() != 1 {
        return Ok(false);
    }
    insert_seat_change_log(
        tx,
        &scope.tenant_id,
        &scope.organization_id,
        subscription_id,
        &grant.user_id,
        operator_user_id,
        "seat_revoke",
        "seat_revoke",
        serde_json::json!({
            "reason": reason,
            "userId": &grant.user_id,
            "seatNo": grant.seat_no,
            "fromState": &grant.state,
        }),
        now,
    )
    .await?;
    Ok(true)
}

async fn count_occupied_grants(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: &str,
    organization_id: &str,
    subscription_id: &str,
) -> AppMembershipResult<i64> {
    sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM membership_seat_assignment
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND subscription_id = $3
          AND state IN ('active', 'suspended')
        "#,
    )
    .bind(tenant_id)
    .bind(organization_id)
    .bind(subscription_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| store_error("failed to count occupied team seat grants", error))
}

/// Validate the active source claims of every `suspended` grant against the
/// current IAM directory snapshot, department-policy coverage and blacklist.
/// Invalid claims are closed as revoked; the returned assignment ids are the
/// suspended grants that still have at least one valid current source.
///
/// Renewal revalidation calls this before restoring a suspended grant. It does
/// not create claims, consume pending candidates or allocate seats.
pub(crate) async fn validate_suspended_grant_claim_sources(
    tx: &mut Transaction<'_, Postgres>,
    organization_directory: &dyn IamOrganizationDirectory,
    scope: &AppMembershipTeamScope,
    subscription_id: &str,
    requested_at: &str,
) -> AppMembershipResult<HashSet<String>> {
    let tenant_id = scope.tenant_id.as_str();
    let organization_id = scope.organization_id.as_str();
    let mut policies =
        load_active_policies(&mut **tx, tenant_id, organization_id, subscription_id).await?;
    let snapshot = load_directory_snapshot(
        organization_directory,
        tenant_id,
        organization_id,
        &policies,
    )
    .await?;
    apply_policy_depths(&mut policies, &snapshot.departments);
    let policies_by_id: HashMap<String, &PolicyNode> = policies
        .iter()
        .map(|policy| (policy.policy_id.clone(), policy))
        .collect();
    let suspended: HashMap<String, String> = sqlx::query(
        r#"
        SELECT CAST(id AS TEXT) AS id, CAST(user_id AS TEXT) AS user_id
        FROM membership_seat_assignment
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND subscription_id = $3
          AND state = 'suspended'
        "#,
    )
    .bind(tenant_id)
    .bind(organization_id)
    .bind(subscription_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(|error| store_error("failed to load suspended grants for source validation", error))?
    .iter()
    .map(|row| (string_cell(row, "id"), string_cell(row, "user_id")))
    .collect();
    if suspended.is_empty() {
        return Ok(HashSet::new());
    }
    let claims = load_active_claims(&mut **tx, tenant_id, organization_id, subscription_id).await?;
    let blacklisted =
        load_blacklisted_user_ids(&mut **tx, tenant_id, organization_id, subscription_id).await?;
    let mut valid_assignments = HashSet::new();
    for claim in claims {
        let Some(grant_user_id) = suspended.get(&claim.assignment_id) else {
            continue;
        };
        let mut invalid_reason: Option<&'static str> = None;
        if grant_user_id != &claim.user_id {
            invalid_reason = Some("claim_grant_mismatch");
        }
        if invalid_reason.is_none() && !snapshot.active_members.contains_key(&claim.user_id) {
            invalid_reason = Some("member_removed");
        }
        if invalid_reason.is_none() && blacklisted.contains(&claim.user_id) {
            invalid_reason = Some("blacklisted");
        }
        if invalid_reason.is_none() {
            match claim.source_type.as_str() {
                "direct" | "external" => {}
                "dept_auto" | "dept_login" => {
                    let policy = claim
                        .policy_id
                        .as_deref()
                        .and_then(|policy_id| policies_by_id.get(policy_id));
                    match policy {
                        None => invalid_reason = Some("policy_deleted"),
                        Some(policy)
                            if allocation_source_type(&policy.allocation_type)
                                != Some(claim.source_type.as_str()) =>
                        {
                            invalid_reason = Some("policy_type_changed")
                        }
                        Some(policy) => {
                            let covered = snapshot
                                .coverage
                                .get(&policy.policy_id)
                                .is_some_and(|members| members.contains_key(&claim.user_id));
                            if !covered {
                                invalid_reason = Some("department_membership_removed");
                            }
                        }
                    }
                }
                _ => invalid_reason = Some("unknown_source"),
            }
        }
        if let Some(reason) = invalid_reason {
            let updated = sqlx::query(
                r#"
                UPDATE membership_seat_source_claim
                SET state = 'revoked',
                    closed_at = CAST($1 AS TIMESTAMPTZ),
                    close_reason = $2,
                    updated_at = CAST($1 AS TIMESTAMPTZ)
                WHERE id = $3
                  AND tenant_id = CAST($4 AS TEXT)
                  AND subscription_id = $5
                  AND state = 'active'
                "#,
            )
            .bind(requested_at)
            .bind(reason)
            .bind(&claim.claim_id)
            .bind(tenant_id)
            .bind(subscription_id)
            .execute(&mut **tx)
            .await
            .map_err(|error| store_error("failed to close an invalid suspended seat claim", error))?;
            if updated.rows_affected() == 1 {
                insert_system_seat_change_log(
                    tx,
                    tenant_id,
                    organization_id,
                    subscription_id,
                    &claim.user_id,
                    "seat_claim",
                    reason,
                    serde_json::json!({
                        "claimId": &claim.claim_id,
                        "assignmentId": &claim.assignment_id,
                        "sourceType": &claim.source_type,
                        "policyId": claim.policy_id.as_deref(),
                        "departmentId": claim.department_id.as_deref(),
                        "state": "revoked",
                        "reason": reason,
                    }),
                    requested_at,
                )
                .await?;
            }
        } else {
            valid_assignments.insert(claim.assignment_id);
        }
    }
    Ok(valid_assignments)
}

/// Idempotent claim/source reconciliation for one subscription.
///
/// `allow_new_allocations` controls whether uncovered eligible members may
/// consume free capacity under an `auto` policy. Claim validation, source-loss
/// revocation and LOGIN-claim retention always run. Login claim creation is
/// never performed here: only [`trigger_team_seat_login`] does that.
pub(crate) async fn evaluate_team_seat_subscription(
    tx: &mut Transaction<'_, Postgres>,
    organization_directory: &dyn IamOrganizationDirectory,
    scope: &AppMembershipTeamScope,
    subscription_id: &str,
    requested_at: &str,
    operator_user_id: &str,
    allow_new_allocations: bool,
    service_availability: Option<&EnterpriseServiceAvailability>,
) -> AppMembershipResult<EvaluationOutcome> {
    let tenant_id = scope.tenant_id.as_str();
    let organization_id = scope.organization_id.as_str();
    let subscription =
        load_subscription_state(&mut **tx, tenant_id, organization_id, subscription_id)
            .await?
            .ok_or_else(|| {
                internal_error("team_subscription_inactive: organization has no team subscription")
            })?;
    let mut policies =
        load_active_policies(&mut **tx, tenant_id, organization_id, subscription_id).await?;
    let snapshot = load_directory_snapshot(
        organization_directory,
        tenant_id,
        organization_id,
        &policies,
    )
    .await?;
    apply_policy_depths(&mut policies, &snapshot.departments);
    let policies_by_id: HashMap<String, &PolicyNode> = policies
        .iter()
        .map(|policy| (policy.policy_id.clone(), policy))
        .collect();
    let claims = load_active_claims(&mut **tx, tenant_id, organization_id, subscription_id).await?;
    let grants =
        load_occupied_grants(&mut **tx, tenant_id, organization_id, subscription_id).await?;
    let blacklisted =
        load_blacklisted_user_ids(&mut **tx, tenant_id, organization_id, subscription_id).await?;

    let mut outcome = EvaluationOutcome::default();
    let mut grant_by_id: HashMap<String, GrantNode> = grants
        .iter()
        .map(|grant| (grant.assignment_id.clone(), grant.clone()))
        .collect();

    let mut valid_claims: Vec<ClaimNode> = Vec::with_capacity(claims.len());
    for claim in claims {
        let mut invalid_reason: Option<&'static str> = None;
        let grant_for_claim = grant_by_id.get(&claim.assignment_id);
        match grant_for_claim {
            None => invalid_reason = Some("grant_closed"),
            Some(grant) if grant.user_id != claim.user_id => {
                invalid_reason = Some("claim_grant_mismatch")
            }
            Some(_) => {}
        }
        if invalid_reason.is_none() && !snapshot.active_members.contains_key(&claim.user_id) {
            invalid_reason = Some("member_removed");
        }
        if invalid_reason.is_none() && blacklisted.contains(&claim.user_id) {
            invalid_reason = Some("blacklisted");
        }
        if invalid_reason.is_none() {
            match claim.source_type.as_str() {
                "direct" | "external" => {}
                "dept_auto" | "dept_login" => {
                    let policy = claim
                        .policy_id
                        .as_deref()
                        .and_then(|policy_id| policies_by_id.get(policy_id));
                    match policy {
                        None => invalid_reason = Some("policy_deleted"),
                        Some(policy)
                            if allocation_source_type(&policy.allocation_type)
                                != Some(claim.source_type.as_str()) =>
                        {
                            invalid_reason = Some("policy_type_changed")
                        }
                        Some(policy) => {
                            let covered = snapshot
                                .coverage
                                .get(&policy.policy_id)
                                .is_some_and(|members| members.contains_key(&claim.user_id));
                            if !covered {
                                invalid_reason = Some("department_membership_removed");
                            }
                        }
                    }
                }
                _ => invalid_reason = Some("unknown_source"),
            }
        }
        if let Some(reason) = invalid_reason {
            if close_claim(
                tx,
                scope,
                subscription_id,
                &claim,
                "revoked",
                reason,
                operator_user_id,
                requested_at,
            )
            .await?
            {
                outcome.claims_closed += 1;
            }
        } else {
            valid_claims.push(claim);
        }
    }

    let mut active_claims_by_assignment: HashMap<String, Vec<ClaimNode>> = HashMap::new();
    for claim in valid_claims {
        active_claims_by_assignment
            .entry(claim.assignment_id.clone())
            .or_default()
            .push(claim);
    }

    let mut occupied_by_user: HashMap<String, GrantNode> = HashMap::new();
    let mut occupied_seat_numbers: HashSet<i64> = HashSet::new();
    for grant in grants {
        let has_claims = active_claims_by_assignment
            .get(&grant.assignment_id)
            .is_some_and(|claims| !claims.is_empty());
        if !has_claims {
            let reason = if blacklisted.contains(&grant.user_id) {
                "blacklisted"
            } else if !snapshot.active_members.contains_key(&grant.user_id) {
                "member_removed"
            } else {
                "source_lost"
            };
            if revoke_grant(
                tx,
                scope,
                subscription_id,
                &grant,
                reason,
                operator_user_id,
                requested_at,
            )
            .await?
            {
                outcome.grant_revoked += 1;
                active_claims_by_assignment.remove(&grant.assignment_id);
                grant_by_id.remove(&grant.assignment_id);
            }
            continue;
        }
        occupied_seat_numbers.insert(grant.seat_no);
        occupied_by_user.insert(grant.user_id.clone(), grant);
    }

    if allow_new_allocations && subscription.allocatable {
        let mut current_seats_used =
            count_occupied_grants(tx, tenant_id, organization_id, subscription_id).await?;
        for policy in ordered_for_evaluation(policies.clone()) {
            if policy.allocation_type != "auto" {
                continue;
            }
            let Some(coverage) = snapshot.coverage.get(&policy.policy_id) else {
                continue;
            };
            for (user_id, choice) in ordered_candidates(coverage) {
                if blacklisted.contains(&user_id) || !snapshot.active_members.contains_key(&user_id)
                {
                    continue;
                }
                if let Some(grant) = occupied_by_user.get(&user_id).cloned() {
                    let already = active_claims_by_assignment
                        .get(&grant.assignment_id)
                        .is_some_and(|claims| {
                            claims.iter().any(|claim| {
                                claim.policy_id.as_deref() == Some(policy.policy_id.as_str())
                                    && claim.source_type == "dept_auto"
                            })
                        });
                    if !already
                        && insert_claim(
                            tx,
                            scope,
                            subscription_id,
                            &grant.assignment_id,
                            &user_id,
                            "dept_auto",
                            Some(&policy.policy_id),
                            Some(&choice.department_id),
                            operator_user_id,
                            "seat_policy_auto",
                            requested_at,
                        )
                        .await?
                    {
                        outcome.claims_added += 1;
                        active_claims_by_assignment
                            .entry(grant.assignment_id.clone())
                            .or_default()
                            .push(ClaimNode {
                                claim_id: String::new(),
                                assignment_id: grant.assignment_id,
                                user_id,
                                source_type: "dept_auto".to_owned(),
                                policy_id: Some(policy.policy_id.clone()),
                                department_id: Some(choice.department_id),
                            });
                    }
                    continue;
                }
                if current_seats_used >= subscription.seats_purchased {
                    continue;
                }
                let Some(seat_no) =
                    next_free_seat_number(&occupied_seat_numbers, subscription.seats_purchased)
                else {
                    continue;
                };
                let Some(member) = snapshot.active_members.get(&user_id) else {
                    continue;
                };
                if let Some(availability) = service_availability {
                    // This branch is about to create a brand-new occupied
                    // grant. Account service availability must be positive
                    // (usable Credits or explicit BYOK); otherwise the whole
                    // membership write fails with a typed conflict.
                    ensure_enterprise_service_available(availability)?;
                }
                let assignment_id = next_snowflake_id();
                sqlx::query(
                    r#"
                    INSERT INTO membership_seat_assignment
                        (id, uuid, tenant_id, organization_id, subscription_id, seat_no,
                         user_id, membership_id, member_display_name, member_email, state,
                         assigned_by_user_id, assigned_at, revoked_at, revoked_reason,
                         revoke_actor_user_id, version, created_at, updated_at, first_source)
                    VALUES
                        ($1, $2, CAST($3 AS TEXT), CAST($4 AS TEXT), $5, $6,
                         CAST($7 AS TEXT), $8, $9, NULL, 'active', CAST($10 AS TEXT),
                         CAST($11 AS TIMESTAMPTZ), NULL, NULL, NULL, 0,
                         CAST($11 AS TIMESTAMPTZ), CAST($11 AS TIMESTAMPTZ), 'dept_auto')
                    "#,
                )
                .bind(&assignment_id)
                .bind(sdkwork_utils_rust::uuid())
                .bind(tenant_id)
                .bind(organization_id)
                .bind(subscription_id)
                .bind(seat_no)
                .bind(&user_id)
                .bind(choice.membership_id.as_deref().unwrap_or_else(|| {
                    if member.membership_id.is_empty() {
                        ""
                    } else {
                        member.membership_id.as_str()
                    }
                }))
                .bind(
                    choice
                        .display_name
                        .as_deref()
                        .or(member.display_name.as_deref()),
                )
                .bind(operator_user_id)
                .bind(requested_at)
                .execute(&mut **tx)
                .await
                .map_err(|error| {
                    store_error("failed to allocate an auto-policy team seat", error)
                })?;
                if insert_claim(
                    tx,
                    scope,
                    subscription_id,
                    &assignment_id,
                    &user_id,
                    "dept_auto",
                    Some(&policy.policy_id),
                    Some(&choice.department_id),
                    operator_user_id,
                    "seat_policy_auto",
                    requested_at,
                )
                .await?
                {
                    outcome.claims_added += 1;
                }
                insert_seat_change_log(
                    tx,
                    tenant_id,
                    organization_id,
                    subscription_id,
                    &user_id,
                    operator_user_id,
                    "seat_assign",
                    "seat_policy_auto",
                    serde_json::json!({
                        "seatNo": seat_no,
                        "sourceType": "dept_auto",
                        "policyId": &policy.policy_id,
                        "departmentId": &choice.department_id,
                    }),
                    requested_at,
                )
                .await?;
                active_claims_by_assignment.insert(
                    assignment_id.clone(),
                    vec![ClaimNode {
                        claim_id: String::new(),
                        assignment_id: assignment_id.clone(),
                        user_id: user_id.clone(),
                        source_type: "dept_auto".to_owned(),
                        policy_id: Some(policy.policy_id.clone()),
                        department_id: Some(choice.department_id.clone()),
                    }],
                );
                let new_grant = GrantNode {
                    assignment_id,
                    user_id: user_id.clone(),
                    seat_no,
                    state: "active".to_owned(),
                };
                occupied_by_user.insert(user_id, new_grant);
                occupied_seat_numbers.insert(seat_no);
                current_seats_used += 1;
                outcome.grants_created += 1;
            }
        }
    }

    let counted = count_occupied_grants(tx, tenant_id, organization_id, subscription_id).await?;
    if counted != subscription.seats_used || outcome.grants_created > 0 || outcome.grant_revoked > 0
    {
        sqlx::query(
            r#"
            UPDATE membership_subscription
            SET seats_used = $1,
                version = version + 1,
                updated_at = CAST($2 AS TIMESTAMPTZ)
            WHERE id = $3
              AND tenant_id = CAST($4 AS TEXT)
              AND subject_type = 'organization'
              AND subject_id = CAST($5 AS TEXT)
            "#,
        )
        .bind(counted)
        .bind(requested_at)
        .bind(subscription_id)
        .bind(tenant_id)
        .bind(organization_id)
        .execute(&mut **tx)
        .await
        .map_err(|error| store_error("failed to recount team seats used", error))?;
    }
    outcome.seats_used = counted;
    outcome.seats_purchased = subscription.seats_purchased;
    Ok(outcome)
}

/// Latest bound team subscription id of the organization, in the same
/// deterministic order the seat readers use.
async fn latest_bound_subscription_id<'e, E>(
    executor: E,
    tenant_id: &str,
    organization_id: &str,
    allocatable_only: bool,
) -> AppMembershipResult<Option<String>>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let query = if allocatable_only {
        r#"
        SELECT CAST(ms.id AS TEXT) AS subscription_id
        FROM membership_subscription ms
        WHERE ms.tenant_id = CAST($1 AS TEXT)
          AND ms.subject_type = 'organization'
          AND ms.subject_id = CAST($2 AS TEXT)
          AND ms.organization_binding_status = 'bound'
          AND ms.status IN ('pending_activation', 'active', 'grace_period')
          AND (ms.expires_at IS NULL OR ms.expires_at > NOW()
               OR (ms.grace_until IS NOT NULL AND ms.grace_until > NOW()))
        ORDER BY ms.expires_at DESC, ms.created_at DESC, ms.id DESC
        LIMIT 1
        "#
    } else {
        r#"
        SELECT CAST(ms.id AS TEXT) AS subscription_id
        FROM membership_subscription ms
        WHERE ms.tenant_id = CAST($1 AS TEXT)
          AND ms.subject_type = 'organization'
          AND ms.subject_id = CAST($2 AS TEXT)
          AND ms.organization_binding_status = 'bound'
        ORDER BY ms.expires_at DESC, ms.created_at DESC, ms.id DESC
        LIMIT 1
        "#
    };
    sqlx::query_scalar(query)
        .bind(tenant_id)
        .bind(organization_id)
        .fetch_optional(executor)
        .await
        .map_err(|error| {
            store_error(
                "failed to resolve the team subscription for seat policy",
                error,
            )
        })
}

/// Build the policy list plus the read-only unmet candidates of `auto` policies.
async fn load_policy_read_model(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    tenant_id: &str,
    organization_id: &str,
    subscription_id: &str,
) -> AppMembershipResult<PolicyItemReadModel> {
    let Some(subscription) =
        load_subscription_state(pool, tenant_id, organization_id, subscription_id).await?
    else {
        return Ok(PolicyItemReadModel::default());
    };
    let mut policies =
        load_active_policies(pool, tenant_id, organization_id, subscription_id).await?;
    if policies.is_empty() {
        return Ok(PolicyItemReadModel::default());
    }
    let snapshot = load_directory_snapshot(
        organization_directory,
        tenant_id,
        organization_id,
        &policies,
    )
    .await?;
    apply_policy_depths(&mut policies, &snapshot.departments);
    let grants = load_occupied_grants(pool, tenant_id, organization_id, subscription_id).await?;
    let occupied_users: HashSet<String> =
        grants.iter().map(|grant| grant.user_id.clone()).collect();
    let blacklisted =
        load_blacklisted_user_ids(pool, tenant_id, organization_id, subscription_id).await?;
    let allocation_rows = sqlx::query(
        r#"
        SELECT
            CAST(c.policy_id AS TEXT) AS policy_id,
            COUNT(DISTINCT c.assignment_id) AS allocated_count
        FROM membership_seat_source_claim c
        JOIN membership_seat_assignment a
          ON a.id = c.assignment_id
         AND a.tenant_id = c.tenant_id
         AND a.subscription_id = c.subscription_id
        WHERE c.tenant_id = CAST($1 AS TEXT)
          AND c.organization_id = CAST($2 AS TEXT)
          AND c.subscription_id = $3
          AND c.state = 'active'
          AND a.state IN ('active', 'suspended')
          AND c.policy_id IS NOT NULL
        GROUP BY c.policy_id
        "#,
    )
    .bind(tenant_id)
    .bind(organization_id)
    .bind(subscription_id)
    .fetch_all(pool)
    .await
    .map_err(|error| store_error("failed to count policy-supported seat grants", error))?;
    let allocated_counts: HashMap<String, i64> = allocation_rows
        .iter()
        .map(|row| {
            (
                string_cell(row, "policy_id"),
                integer_cell(row, "allocated_count"),
            )
        })
        .collect();
    let ordered = ordered_for_evaluation(policies.clone());
    let (unmet, unmet_counts) = simulate_unmet(
        &ordered,
        &snapshot,
        &occupied_users,
        &blacklisted,
        subscription.seats_purchased,
        subscription.seats_used,
    );
    let items = policies
        .iter()
        .map(|policy| TeamSeatPolicy {
            policy_id: policy.policy_id.clone(),
            department_id: policy.department_id.clone(),
            allocation_type: policy.allocation_type.clone(),
            state: policy.state.clone(),
            created_by_user_id: policy.created_by_user_id.clone(),
            created_at: policy.created_at.clone(),
            updated_at: policy.updated_at.clone(),
            allocated_count: *allocated_counts.get(&policy.policy_id).unwrap_or(&0),
            unmet_count: if policy.allocation_type == "auto" {
                *unmet_counts.get(&policy.policy_id).unwrap_or(&0)
            } else {
                0
            },
        })
        .collect();
    Ok(PolicyItemReadModel { items, unmet })
}

fn page_items<T: Clone>(
    items: &[T],
    query: &MembershipListQuery,
) -> (Vec<T>, usize, sdkwork_utils_rust::OffsetListPageParams) {
    let params = query.offset_params();
    let offset = usize::try_from(params.offset).unwrap_or(usize::MAX);
    let page_size = usize::try_from(params.page_size).unwrap_or(0);
    let slice = items
        .iter()
        .skip(offset)
        .take(page_size)
        .cloned()
        .collect::<Vec<T>>();
    (slice, items.len(), params)
}

/// Page the active policies of the current organization subscription.
pub(crate) async fn list_team_seat_policies(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    query: ListTeamSeatPoliciesQuery,
) -> AppMembershipResult<SdkWorkPageData<TeamSeatPolicy>> {
    let scope = query.scope;
    ensure_bound_team_scope(pool, &scope).await?;
    require_full_organization_team_seat_scope(
        organization_directory,
        &scope,
        sdkwork_iam_directory_repository_sqlx::organization_capability::TEAM_SEAT_READ,
    )
    .await?;
    let Some(subscription_id) =
        latest_bound_subscription_id(pool, &scope.tenant_id, &scope.organization_id, false).await?
    else {
        return Ok(offset_page(
            Vec::new(),
            0,
            MembershipListQuery {
                page: query.page,
                page_size: query.page_size,
                ..Default::default()
            }
            .offset_params(),
        ));
    };
    let model = load_policy_read_model(
        pool,
        organization_directory,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?;
    let list_query = MembershipListQuery {
        page: query.page,
        page_size: query.page_size,
        ..Default::default()
    };
    let (items, total, params) = page_items(&model.items, &list_query);
    Ok(offset_page(items, total as i64, params))
}

/// Page the read-only unmet candidates of `auto` policies.
pub(crate) async fn list_team_seat_unmet_candidates(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    query: ListTeamSeatUnmetQuery,
) -> AppMembershipResult<SdkWorkPageData<TeamSeatUnmetCandidate>> {
    let scope = query.scope;
    ensure_bound_team_scope(pool, &scope).await?;
    require_full_organization_team_seat_scope(
        organization_directory,
        &scope,
        sdkwork_iam_directory_repository_sqlx::organization_capability::TEAM_SEAT_READ,
    )
    .await?;
    let list_query = MembershipListQuery {
        page: query.page,
        page_size: query.page_size,
        ..Default::default()
    };
    let Some(subscription_id) =
        latest_bound_subscription_id(pool, &scope.tenant_id, &scope.organization_id, false).await?
    else {
        return Ok(offset_page(Vec::new(), 0, list_query.offset_params()));
    };
    let model = load_policy_read_model(
        pool,
        organization_directory,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?;
    let filter = query
        .policy_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let items: Vec<TeamSeatUnmetCandidate> = model
        .unmet
        .into_iter()
        .filter(|candidate| filter.is_none_or(|policy_id| candidate.policy_id == policy_id))
        .collect();
    let (page, total, params) = page_items(&items, &list_query);
    Ok(offset_page(page, total as i64, params))
}

async fn lock_team_subscription(
    tx: &mut Transaction<'_, Postgres>,
    subscription_id: &str,
) -> AppMembershipResult<()> {
    let lock_key = stable_membership_i64_id(&format!("membership-team-seat:{subscription_id}"));
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(lock_key)
        .execute(&mut **tx)
        .await
        .map_err(|error| {
            store_error(
                "failed to lock the team subscription for seat policy",
                error,
            )
        })?;
    Ok(())
}

async fn load_policy_by_id<'e, E>(
    executor: E,
    tenant_id: &str,
    organization_id: &str,
    policy_id: &str,
) -> AppMembershipResult<Option<PolicyNode>>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let row = sqlx::query(
        r#"
        SELECT
            CAST(id AS TEXT) AS policy_id,
            CAST(subscription_id AS TEXT) AS subscription_id,
            CAST(department_id AS TEXT) AS department_id,
            allocation_type,
            CAST(state AS TEXT) AS policy_state,
            CAST(created_by_user_id AS TEXT) AS created_by_user_id,
            CAST(created_at AS TEXT) AS created_at,
            CAST(updated_at AS TEXT) AS updated_at
        FROM membership_seat_policy
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND id = CAST($3 AS TEXT)
        LIMIT 1
        "#,
    )
    .bind(tenant_id)
    .bind(organization_id)
    .bind(policy_id)
    .fetch_optional(executor)
    .await
    .map_err(|error| store_error("failed to load a team seat policy", error))?;
    Ok(row.as_ref().map(|row| policy_from_row(row, 0)))
}

/// Decide whether creating/changing a policy would break the official
/// hierarchy rule. Same department + same type is the unique active policy;
/// an existing ancestor of the same type blocks a descendant; a child-first
/// policy never blocks its later ancestor, and a different type is allowed.
fn policy_hierarchy_conflict(
    policies: &[PolicyNode],
    departments: &HashMap<String, IamOrganizationDepartmentRecord>,
    department_id: &str,
    allocation_type: &str,
    excluded_policy_id: Option<&str>,
) -> Option<&'static str> {
    if policies.iter().any(|policy| {
        policy.state == "active"
            && policy.department_id == department_id
            && policy.allocation_type == allocation_type
            && excluded_policy_id != Some(policy.policy_id.as_str())
    }) {
        return Some("seat_policy_department_exists");
    }
    let Some(department) = departments.get(department_id) else {
        return Some("seat_policy_department_invalid");
    };
    let mut by_department: HashMap<String, Vec<(String, String)>> = HashMap::new();
    for policy in policies {
        if policy.state != "active" {
            continue;
        }
        if excluded_policy_id == Some(policy.policy_id.as_str()) {
            continue;
        }
        by_department
            .entry(policy.department_id.clone())
            .or_default()
            .push((policy.allocation_type.clone(), policy.policy_id.clone()));
    }
    same_type_ancestor_conflict(
        &department.ancestor_department_ids,
        allocation_type,
        &by_department,
        excluded_policy_id,
    )
    .map(|_| "seat_policy_ancestor_exists")
}

/// Create one department policy and synchronously reconcile its source claims.
///
/// An `auto` policy allocates covered eligible members immediately; a `login`
/// policy only records the trigger (no claim/grant is created until the
/// explicit login trigger of a covered member).
pub(crate) async fn create_team_seat_policy(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: CreateTeamSeatPolicyCommand,
) -> AppMembershipResult<TeamSeatPolicy> {
    let scope = command.scope;
    ensure_bound_team_scope(pool, &scope).await?;
    require_full_organization_team_seat_scope(
        organization_directory,
        &scope,
        sdkwork_iam_directory_repository_sqlx::organization_capability::TEAM_SEAT_MANAGE,
    )
    .await?;
    let allocation_type = normalize_allocation_type(&command.allocation_type).ok_or_else(|| {
        CommerceServiceError::validation(
            "invalid_seat_allocation_type: allocation type must be auto or login",
        )
    })?;
    let department_id = command.department_id.trim().to_owned();
    if department_id.is_empty() {
        return Err(CommerceServiceError::validation(
            "seat_policy_department_invalid: department id is required",
        ));
    }
    let service_availability_decision = if allocation_type == "auto" {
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
        .map_err(|error| store_error("failed to begin team seat policy creation", error))?;
    let Some(subscription_id) =
        latest_bound_subscription_id(&mut *tx, &scope.tenant_id, &scope.organization_id, true)
            .await?
    else {
        return Err(internal_error(
            "team_subscription_inactive: organization has no active team subscription",
        ));
    };
    lock_team_subscription(&mut tx, &subscription_id).await?;
    let Some(subscription) = load_subscription_state(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?
    else {
        return Err(internal_error(
            "team_subscription_inactive: organization has no active team subscription",
        ));
    };
    if !subscription.allocatable {
        return Err(internal_error(
            "team_subscription_inactive: organization has no active team subscription",
        ));
    }
    let department_rows = organization_directory
        .list_organization_departments(&scope.tenant_id, &scope.organization_id)
        .await
        .map_err(|error| directory_error("failed to load departments for a seat policy", error))?;
    let mut departments = HashMap::with_capacity(department_rows.len());
    for department in department_rows {
        departments.insert(department.department_id.clone(), department);
    }
    let Some(department) = departments.get(&department_id) else {
        return Err(CommerceServiceError::validation(
            "seat_policy_department_invalid: department does not belong to the organization",
        ));
    };
    if department.status != "active" {
        return Err(CommerceServiceError::validation(
            "seat_policy_department_invalid: department is not active",
        ));
    }
    let policies = load_active_policies(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?;
    if let Some(reason) = policy_hierarchy_conflict(
        &policies,
        &departments,
        &department_id,
        allocation_type,
        None,
    ) {
        return Err(internal_error(&format!(
            "{reason}: the department policy conflicts with an existing policy"
        )));
    }
    let policy_id = next_snowflake_id();
    sqlx::query(
        r#"
        INSERT INTO membership_seat_policy
            (id, uuid, tenant_id, organization_id, subscription_id, department_id,
             allocation_type, state, created_by_user_id, created_at, updated_at,
             deleted_at, deleted_by_user_id, version)
        VALUES
            ($1, $2, CAST($3 AS TEXT), CAST($4 AS TEXT), $5, CAST($6 AS TEXT),
             $7, 'active', CAST($8 AS TEXT), CAST($9 AS TIMESTAMPTZ),
             CAST($9 AS TIMESTAMPTZ), NULL, NULL, 0)
        "#,
    )
    .bind(&policy_id)
    .bind(sdkwork_utils_rust::uuid())
    .bind(&scope.tenant_id)
    .bind(&scope.organization_id)
    .bind(&subscription_id)
    .bind(&department_id)
    .bind(allocation_type)
    .bind(&scope.user_id)
    .bind(&command.requested_at)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to insert a team seat policy", error))?;
    insert_seat_change_log(
        &mut tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
        "",
        &scope.user_id,
        "seat_policy_create",
        "seat_policy_create",
        serde_json::json!({
            "policyId": &policy_id,
            "departmentId": &department_id,
            "allocationType": allocation_type,
            "state": "active",
        }),
        &command.requested_at,
    )
    .await?;
    evaluate_team_seat_subscription(
        &mut tx,
        organization_directory,
        &scope,
        &subscription_id,
        &command.requested_at,
        &scope.user_id,
        allocation_type == "auto",
        service_availability_decision.as_ref(),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|error| store_error("failed to commit team seat policy creation", error))?;
    let model = load_policy_read_model(
        pool,
        organization_directory,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?;
    model
        .items
        .into_iter()
        .find(|policy| policy.policy_id == policy_id)
        .ok_or_else(|| {
            CommerceServiceError::not_found("seat_policy_not_found: created policy was not found")
        })
}

/// Change a policy allocation type: claims keep their grant and are converted
/// to the new claim source type; only a change to `auto` evaluates allocation.
pub(crate) async fn update_team_seat_policy_allocation(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: UpdateTeamSeatPolicyAllocationCommand,
) -> AppMembershipResult<TeamSeatPolicy> {
    let scope = command.scope;
    ensure_bound_team_scope(pool, &scope).await?;
    require_full_organization_team_seat_scope(
        organization_directory,
        &scope,
        sdkwork_iam_directory_repository_sqlx::organization_capability::TEAM_SEAT_MANAGE,
    )
    .await?;
    let new_type = normalize_allocation_type(&command.allocation_type).ok_or_else(|| {
        CommerceServiceError::validation(
            "invalid_seat_allocation_type: allocation type must be auto or login",
        )
    })?;
    let policy_id = command.policy_id.trim();
    if policy_id.is_empty() {
        return Err(CommerceServiceError::validation(
            "seat_policy_not_found: policy id is required",
        ));
    }
    let service_availability_decision = if new_type == "auto" {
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
        .map_err(|error| store_error("failed to begin team seat policy update", error))?;
    let Some(mut policy) = load_policy_by_id(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
        policy_id,
    )
    .await?
    else {
        return Err(CommerceServiceError::not_found(
            "seat_policy_not_found: the department policy does not exist",
        ));
    };
    if policy.state != "active" {
        return Err(CommerceServiceError::not_found(
            "seat_policy_not_found: the department policy does not exist",
        ));
    }
    let subscription_id = policy.subscription_id.clone();
    lock_team_subscription(&mut tx, &subscription_id).await?;
    let Some(policy_locked) = load_policy_by_id(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
        policy_id,
    )
    .await?
    else {
        return Err(CommerceServiceError::not_found(
            "seat_policy_not_found: the department policy does not exist",
        ));
    };
    if policy_locked.state != "active" {
        return Err(CommerceServiceError::not_found(
            "seat_policy_not_found: the department policy does not exist",
        ));
    }
    policy = policy_locked;
    if load_subscription_state(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?
    .is_none()
    {
        return Err(internal_error(
            "team_subscription_inactive: organization has no team subscription",
        ));
    }
    let department_rows = organization_directory
        .list_organization_departments(&scope.tenant_id, &scope.organization_id)
        .await
        .map_err(|error| directory_error("failed to load departments for a seat policy", error))?;
    let mut departments = HashMap::with_capacity(department_rows.len());
    for department in department_rows {
        departments.insert(department.department_id.clone(), department);
    }
    let policies = load_active_policies(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?;
    let old_type = policy.allocation_type.clone();
    if old_type != new_type {
        if let Some(reason) = policy_hierarchy_conflict(
            &policies,
            &departments,
            &policy.department_id,
            new_type,
            Some(&policy.policy_id),
        ) {
            return Err(internal_error(&format!(
                "{reason}: the department policy conflicts with an existing policy"
            )));
        }
    }
    let mut converted_claim_count = 0_i64;
    if old_type != new_type {
        let Some(new_source_type) = allocation_source_type(new_type) else {
            return Err(CommerceServiceError::validation(
                "invalid_seat_allocation_type: allocation type must be auto or login",
            ));
        };
        let updated = sqlx::query(
            r#"
            UPDATE membership_seat_source_claim
            SET source_type = $1,
                updated_at = CAST($2 AS TIMESTAMPTZ)
            WHERE tenant_id = CAST($3 AS TEXT)
              AND organization_id = CAST($4 AS TEXT)
              AND subscription_id = $5
              AND policy_id = CAST($6 AS TEXT)
              AND state = 'active'
            "#,
        )
        .bind(new_source_type)
        .bind(&command.requested_at)
        .bind(&scope.tenant_id)
        .bind(&scope.organization_id)
        .bind(&subscription_id)
        .bind(&policy.policy_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to convert policy source claims", error))?
        .rows_affected() as i64;
        converted_claim_count = updated;
        sqlx::query(
            r#"
            UPDATE membership_seat_policy
            SET allocation_type = $1,
                version = version + 1,
                updated_at = CAST($2 AS TIMESTAMPTZ)
            WHERE id = $3
              AND tenant_id = CAST($4 AS TEXT)
              AND state = 'active'
            "#,
        )
        .bind(new_type)
        .bind(&command.requested_at)
        .bind(&policy.policy_id)
        .bind(&scope.tenant_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            store_error(
                "failed to update the team seat policy allocation type",
                error,
            )
        })?;
    }
    insert_seat_change_log(
        &mut tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
        "",
        &scope.user_id,
        "seat_policy_update",
        "seat_policy_update",
        serde_json::json!({
            "policyId": &policy.policy_id,
            "departmentId": &policy.department_id,
            "fromAllocationType": &old_type,
            "allocationType": new_type,
            "convertedClaimCount": converted_claim_count,
        }),
        &command.requested_at,
    )
    .await?;
    evaluate_team_seat_subscription(
        &mut tx,
        organization_directory,
        &scope,
        &subscription_id,
        &command.requested_at,
        &scope.user_id,
        new_type == "auto",
        service_availability_decision.as_ref(),
    )
    .await?;
    tx.commit()
        .await
        .map_err(|error| store_error("failed to commit team seat policy update", error))?;
    let model = load_policy_read_model(
        pool,
        organization_directory,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?;
    model
        .items
        .into_iter()
        .find(|item| item.policy_id == policy.policy_id)
        .ok_or_else(|| {
            CommerceServiceError::not_found("seat_policy_not_found: updated policy was not found")
        })
}

/// Delete one department policy.
///
/// `keep_assigned = false` closes the policy's claims and revokes only the
/// grants that lose their final support. `keep_assigned = true` converts a
/// grant that would lose its final support to a DIRECT claim (other claims are
/// untouched); unallocated members are never converted.
pub(crate) async fn delete_team_seat_policy(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    command: DeleteTeamSeatPolicyCommand,
) -> AppMembershipResult<TeamSeatPolicyDeleteResult> {
    let scope = command.scope;
    ensure_bound_team_scope(pool, &scope).await?;
    require_full_organization_team_seat_scope(
        organization_directory,
        &scope,
        sdkwork_iam_directory_repository_sqlx::organization_capability::TEAM_SEAT_MANAGE,
    )
    .await?;
    let policy_id = command.policy_id.trim().to_owned();
    if policy_id.is_empty() {
        return Err(CommerceServiceError::not_found(
            "seat_policy_not_found: the department policy does not exist",
        ));
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| store_error("failed to begin team seat policy deletion", error))?;
    let Some(policy) = load_policy_by_id(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
        &policy_id,
    )
    .await?
    else {
        return Err(CommerceServiceError::not_found(
            "seat_policy_not_found: the department policy does not exist",
        ));
    };
    if policy.state != "active" {
        return Err(CommerceServiceError::not_found(
            "seat_policy_not_found: the department policy does not exist",
        ));
    }
    let subscription_id = policy.subscription_id.clone();
    lock_team_subscription(&mut tx, &subscription_id).await?;
    let Some(policy) = load_policy_by_id(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
        &policy_id,
    )
    .await?
    else {
        return Err(CommerceServiceError::not_found(
            "seat_policy_not_found: the department policy does not exist",
        ));
    };
    if policy.state != "active" {
        return Err(CommerceServiceError::not_found(
            "seat_policy_not_found: the department policy does not exist",
        ));
    }
    let Some(subscription) = load_subscription_state(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?
    else {
        return Err(internal_error(
            "team_subscription_inactive: organization has no team subscription",
        ));
    };
    let claims = load_active_claims(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?;
    let grants = load_occupied_grants(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?;
    let grant_by_assignment: HashMap<String, GrantNode> = grants
        .iter()
        .map(|grant| (grant.assignment_id.clone(), grant.clone()))
        .collect();
    let mut policy_claims: HashMap<String, Vec<ClaimNode>> = HashMap::new();
    for claim in &claims {
        if claim.policy_id.as_deref() == Some(policy.policy_id.as_str())
            && claim.source_type != "direct"
            && claim.source_type != "external"
        {
            policy_claims
                .entry(claim.assignment_id.clone())
                .or_default()
                .push(claim.clone());
        }
    }
    let mut released_count = 0_i64;
    let mut retained_count = 0_i64;
    let mut converted_to_direct_count = 0_i64;
    let mut affected_assignments: Vec<String> = policy_claims.keys().cloned().collect();
    affected_assignments.sort();
    for assignment_id in affected_assignments {
        let claims_for_policy = policy_claims
            .get(&assignment_id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let other_claim_count = claims
            .iter()
            .filter(|claim| {
                claim.assignment_id == assignment_id
                    && claim.policy_id.as_deref() != Some(policy.policy_id.as_str())
            })
            .count();
        let grant = grant_by_assignment.get(&assignment_id);
        if command.keep_assigned {
            if let Some(grant) = grant {
                if other_claim_count == 0
                    && insert_claim(
                        &mut tx,
                        &scope,
                        &subscription_id,
                        &assignment_id,
                        &grant.user_id,
                        "direct",
                        None,
                        None,
                        &scope.user_id,
                        "policy_deleted_keep",
                        &command.requested_at,
                    )
                    .await?
                {
                    converted_to_direct_count += 1;
                }
                retained_count += 1;
            }
            for claim in claims_for_policy {
                close_claim(
                    &mut tx,
                    &scope,
                    &subscription_id,
                    claim,
                    "revoked",
                    "policy_deleted_keep",
                    &scope.user_id,
                    &command.requested_at,
                )
                .await?;
            }
        } else {
            for claim in claims_for_policy {
                close_claim(
                    &mut tx,
                    &scope,
                    &subscription_id,
                    claim,
                    "revoked",
                    "policy_deleted_release",
                    &scope.user_id,
                    &command.requested_at,
                )
                .await?;
            }
            if let Some(grant) = grant {
                if other_claim_count == 0 {
                    if revoke_grant(
                        &mut tx,
                        &scope,
                        &subscription_id,
                        grant,
                        "policy_deleted",
                        &scope.user_id,
                        &command.requested_at,
                    )
                    .await?
                    {
                        released_count += 1;
                    }
                } else {
                    retained_count += 1;
                }
            }
        }
    }
    let deleted = sqlx::query(
        r#"
        UPDATE membership_seat_policy
        SET state = 'deleted',
            deleted_at = CAST($1 AS TIMESTAMPTZ),
            deleted_by_user_id = CAST($2 AS TEXT),
            updated_at = CAST($1 AS TIMESTAMPTZ),
            version = version + 1
        WHERE id = $3
          AND tenant_id = CAST($4 AS TEXT)
          AND state = 'active'
        "#,
    )
    .bind(&command.requested_at)
    .bind(&scope.user_id)
    .bind(&policy.policy_id)
    .bind(&scope.tenant_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to mark the team seat policy deleted", error))?;
    if deleted.rows_affected() != 1 {
        return Err(CommerceServiceError::not_found(
            "seat_policy_not_found: the department policy does not exist",
        ));
    }
    insert_seat_change_log(
        &mut tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
        "",
        &scope.user_id,
        "seat_policy_delete",
        "seat_policy_delete",
        serde_json::json!({
            "policyId": &policy.policy_id,
            "departmentId": &policy.department_id,
            "allocationType": &policy.allocation_type,
            "keepAssigned": command.keep_assigned,
            "releasedCount": released_count,
            "retainedCount": retained_count,
            "convertedToDirectCount": converted_to_direct_count,
        }),
        &command.requested_at,
    )
    .await?;
    let counted = count_occupied_grants(
        &mut tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?;
    if counted != subscription.seats_used || released_count > 0 {
        sqlx::query(
            r#"
            UPDATE membership_subscription
            SET seats_used = $1,
                version = version + 1,
                updated_at = CAST($2 AS TIMESTAMPTZ)
            WHERE id = $3
              AND tenant_id = CAST($4 AS TEXT)
            "#,
        )
        .bind(counted)
        .bind(&command.requested_at)
        .bind(&subscription_id)
        .bind(&scope.tenant_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| {
            store_error("failed to recount team seats after policy deletion", error)
        })?;
    }
    tx.commit()
        .await
        .map_err(|error| store_error("failed to commit team seat policy deletion", error))?;
    Ok(TeamSeatPolicyDeleteResult {
        policy_id: policy.policy_id,
        released_count,
        retained_count,
        converted_to_direct_count,
        seats_used: counted,
        seats_purchased: subscription.seats_purchased,
    })
}

async fn load_blacklist_entries<'e, E>(
    executor: E,
    tenant_id: &str,
    organization_id: &str,
    subscription_id: &str,
    user_ids: Option<&[String]>,
) -> AppMembershipResult<Vec<TeamSeatBlacklistEntry>>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    let rows = sqlx::query(
        r#"
        SELECT
            CAST(user_id AS TEXT) AS user_id,
            reason,
            CAST(state AS TEXT) AS blacklist_state,
            CAST(added_by_user_id AS TEXT) AS added_by_user_id,
            CAST(added_at AS TEXT) AS added_at
        FROM membership_seat_blacklist
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND subscription_id = $3
          AND state = 'active'
          AND ($4::TEXT[] IS NULL OR CAST(user_id AS TEXT) = ANY($4::TEXT[]))
        ORDER BY added_at DESC, id DESC
        "#,
    )
    .bind(tenant_id)
    .bind(organization_id)
    .bind(subscription_id)
    .bind(user_ids)
    .fetch_all(executor)
    .await
    .map_err(|error| store_error("failed to load the team seat blacklist", error))?;
    Ok(rows
        .iter()
        .map(|row| TeamSeatBlacklistEntry {
            user_id: string_cell(row, "user_id"),
            reason: optional_string_cell(row, "reason"),
            state: string_cell(row, "blacklist_state"),
            added_by_user_id: string_cell(row, "added_by_user_id"),
            added_at: string_cell(row, "added_at"),
        })
        .collect())
}

/// Page the active per-subscription seat blacklist.
pub(crate) async fn list_team_seat_blacklist(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    query: ListTeamSeatBlacklistQuery,
) -> AppMembershipResult<SdkWorkPageData<TeamSeatBlacklistEntry>> {
    let scope = query.scope;
    ensure_bound_team_scope(pool, &scope).await?;
    let resolved = require_team_seat_scope(
        organization_directory,
        &scope,
        sdkwork_iam_directory_repository_sqlx::organization_capability::TEAM_SEAT_READ,
    )
    .await?;
    let list_query = MembershipListQuery {
        page: query.page,
        page_size: query.page_size,
        ..Default::default()
    };
    let Some(subscription_id) =
        latest_bound_subscription_id(pool, &scope.tenant_id, &scope.organization_id, false).await?
    else {
        return Ok(offset_page(Vec::new(), 0, list_query.offset_params()));
    };
    let user_filter = query
        .user_ids
        .filter(|ids| !ids.is_empty());
    let mut items = load_blacklist_entries(
        pool,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
        user_filter.as_deref(),
    )
    .await?;
    if !matches!(resolved, ManagementScope::AllOrganization) {
        let candidates = items
            .iter()
            .map(|item| item.user_id.clone())
            .collect::<Vec<_>>();
        let visible = organization_directory
            .filter_organization_member_ids_in_management_scope(
                &scope.tenant_id,
                &scope.organization_id,
                &resolved,
                &candidates,
            )
            .await
            .map_err(|error| {
                directory_error(
                    "failed to apply management scope to team seat blacklist entries",
                    error,
                )
            })?;
        items.retain(|item| visible.iter().any(|user_id| user_id == &item.user_id));
    }
    let (page, total, params) = page_items(&items, &list_query);
    Ok(offset_page(page, total as i64, params))
}

fn bounded_blacklist_reason(reason: Option<&str>) -> Option<String> {
    reason
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.chars().take(512).collect())
}

/// Add one member to the pool blacklist and immediately revoke all their
/// occupied grants and close all their active claims (any source).
pub(crate) async fn add_team_seat_blacklist(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    command: AddTeamSeatBlacklistCommand,
) -> AppMembershipResult<TeamSeatBlacklistEntry> {
    let scope = command.scope;
    ensure_bound_team_scope(pool, &scope).await?;
    let resolved = authorize_team_seat_management(organization_directory, &scope).await?;
    let target_user_id = command.target_user_id.trim().to_owned();
    if target_user_id.is_empty() {
        return Err(CommerceServiceError::validation(
            "not_organization_member: blacklist target user id is required",
        ));
    }
    if !team_seat_target_in_scope(organization_directory, &scope, &resolved, &target_user_id)
        .await?
    {
        return Err(CommerceServiceError::validation(
            "not_organization_member: blacklist target is not an active organization member",
        ));
    }
    let member = organization_directory
        .load_active_member(&scope.tenant_id, &scope.organization_id, &target_user_id)
        .await
        .map_err(|error| directory_error("failed to load the blacklist target member", error))?;
    if member.is_none() {
        return Err(CommerceServiceError::validation(
            "not_organization_member: blacklist target is not an active organization member",
        ));
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| store_error("failed to begin team seat blacklist add", error))?;
    let Some(subscription_id) =
        latest_bound_subscription_id(&mut *tx, &scope.tenant_id, &scope.organization_id, false)
            .await?
    else {
        return Err(internal_error(
            "team_subscription_inactive: organization has no team subscription",
        ));
    };
    lock_team_subscription(&mut tx, &subscription_id).await?;
    if load_subscription_state(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?
    .is_none()
    {
        return Err(internal_error(
            "team_subscription_inactive: organization has no team subscription",
        ));
    }
    let existing = sqlx::query(
        r#"
        SELECT CAST(id AS TEXT) AS id
        FROM membership_seat_blacklist
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND subscription_id = $3
          AND user_id = CAST($4 AS TEXT)
          AND state = 'active'
        LIMIT 1
        "#,
    )
    .bind(&scope.tenant_id)
    .bind(&scope.organization_id)
    .bind(&subscription_id)
    .bind(&target_user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| store_error("failed to inspect the team seat blacklist", error))?;
    if existing.is_none() {
        let reason = bounded_blacklist_reason(command.reason.as_deref());
        sqlx::query(
            r#"
            INSERT INTO membership_seat_blacklist
                (id, uuid, tenant_id, organization_id, subscription_id, user_id,
                 reason, state, added_by_user_id, added_at, removed_by_user_id,
                 removed_at, created_at, updated_at, version)
            VALUES
                ($1, $2, CAST($3 AS TEXT), CAST($4 AS TEXT), $5, CAST($6 AS TEXT),
                 $7, 'active', CAST($8 AS TEXT), CAST($9 AS TIMESTAMPTZ), NULL,
                 NULL, CAST($9 AS TIMESTAMPTZ), CAST($9 AS TIMESTAMPTZ), 0)
            "#,
        )
        .bind(next_snowflake_id())
        .bind(sdkwork_utils_rust::uuid())
        .bind(&scope.tenant_id)
        .bind(&scope.organization_id)
        .bind(&subscription_id)
        .bind(&target_user_id)
        .bind(reason.as_deref())
        .bind(&scope.user_id)
        .bind(&command.requested_at)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to insert a team seat blacklist entry", error))?;
        insert_seat_change_log(
            &mut tx,
            &scope.tenant_id,
            &scope.organization_id,
            &subscription_id,
            &target_user_id,
            &scope.user_id,
            "seat_blacklist_add",
            "seat_blacklist_add",
            serde_json::json!({
                "userId": &target_user_id,
                "reason": reason,
                "state": "active",
            }),
            &command.requested_at,
        )
        .await?;
    }
    let before = count_user_grants(
        &mut tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
        &target_user_id,
    )
    .await?;
    evaluate_team_seat_subscription(
        &mut tx,
        organization_directory,
        &scope,
        &subscription_id,
        &command.requested_at,
        &scope.user_id,
        false,
        None,
    )
    .await?;
    let after = count_user_grants(
        &mut tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
        &target_user_id,
    )
    .await?;
    let revoked_grant_count = (before - after).max(0);
    if revoked_grant_count > 0 {
        sqlx::query(
            r#"
            UPDATE membership_subscription
            SET version = version + 1
            WHERE id = $1 AND tenant_id = CAST($2 AS TEXT)
            "#,
        )
        .bind(&subscription_id)
        .bind(&scope.tenant_id)
        .execute(&mut *tx)
        .await
        .map_err(|error| store_error("failed to update blacklist seat counters", error))?;
    }
    let entry = sqlx::query(
        r#"
        SELECT
            CAST(user_id AS TEXT) AS user_id,
            reason,
            CAST(state AS TEXT) AS blacklist_state,
            CAST(added_by_user_id AS TEXT) AS added_by_user_id,
            CAST(added_at AS TEXT) AS added_at
        FROM membership_seat_blacklist
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND subscription_id = $3
          AND user_id = CAST($4 AS TEXT)
          AND state = 'active'
        LIMIT 1
        "#,
    )
    .bind(&scope.tenant_id)
    .bind(&scope.organization_id)
    .bind(&subscription_id)
    .bind(&target_user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|error| store_error("failed to load the team seat blacklist entry", error))?;
    let entry = TeamSeatBlacklistEntry {
        user_id: string_cell(&entry, "user_id"),
        reason: optional_string_cell(&entry, "reason"),
        state: string_cell(&entry, "blacklist_state"),
        added_by_user_id: string_cell(&entry, "added_by_user_id"),
        added_at: string_cell(&entry, "added_at"),
    };
    tx.commit()
        .await
        .map_err(|error| store_error("failed to commit team seat blacklist add", error))?;
    Ok(entry)
}

/// Remove one member from the blacklist and re-evaluate AUTO only.
///
/// LOGIN claims are not created here; they wait for the member's next explicit
/// login trigger. A DIRECT claim revoked by the blacklist is never restored.
pub(crate) async fn remove_team_seat_blacklist(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: RemoveTeamSeatBlacklistCommand,
) -> AppMembershipResult<TeamSeatBlacklistResult> {
    let scope = command.scope;
    ensure_bound_team_scope(pool, &scope).await?;
    let resolved = authorize_team_seat_management(organization_directory, &scope).await?;
    let target_user_id = command.target_user_id.trim().to_owned();
    if target_user_id.is_empty() {
        return Err(CommerceServiceError::validation(
            "not_organization_member: blacklist target user id is required",
        ));
    }
    let target_in_scope =
        team_seat_target_in_scope(organization_directory, &scope, &resolved, &target_user_id)
            .await?;
    let service_availability_decision = resolve_enterprise_service_availability(
        service_availability,
        &scope.tenant_id,
        &scope.organization_id,
    )
    .await;
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| store_error("failed to begin team seat blacklist removal", error))?;
    let Some(subscription_id) =
        latest_bound_subscription_id(&mut *tx, &scope.tenant_id, &scope.organization_id, false)
            .await?
    else {
        return Err(internal_error(
            "team_subscription_inactive: organization has no team subscription",
        ));
    };
    lock_team_subscription(&mut tx, &subscription_id).await?;
    let Some(subscription) = load_subscription_state(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?
    else {
        return Err(internal_error(
            "team_subscription_inactive: organization has no team subscription",
        ));
    };
    let existing = sqlx::query(
        r#"
        SELECT CAST(id AS TEXT) AS id
        FROM membership_seat_blacklist
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND subscription_id = $3
          AND user_id = CAST($4 AS TEXT)
          AND state = 'active'
        LIMIT 1
        "#,
    )
    .bind(&scope.tenant_id)
    .bind(&scope.organization_id)
    .bind(&subscription_id)
    .bind(&target_user_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|error| store_error("failed to inspect the team seat blacklist", error))?;
    let existing = if target_in_scope { existing } else { None };
    let Some(existing) = existing else {
        tx.commit().await.map_err(|error| {
            store_error("failed to close an idempotent blacklist removal", error)
        })?;
        return Ok(TeamSeatBlacklistResult {
            user_id: target_user_id,
            removed: false,
            revoked_grant_count: 0,
            allocated_count: 0,
            seats_used: subscription.seats_used,
            seats_purchased: subscription.seats_purchased,
        });
    };
    sqlx::query(
        r#"
        UPDATE membership_seat_blacklist
        SET state = 'removed',
            removed_by_user_id = CAST($1 AS TEXT),
            removed_at = CAST($2 AS TIMESTAMPTZ),
            updated_at = CAST($2 AS TIMESTAMPTZ),
            version = version + 1
        WHERE id = $3
          AND tenant_id = CAST($4 AS TEXT)
          AND state = 'active'
        "#,
    )
    .bind(&scope.user_id)
    .bind(&command.requested_at)
    .bind(string_cell(&existing, "id"))
    .bind(&scope.tenant_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to remove a team seat blacklist entry", error))?;
    insert_seat_change_log(
        &mut tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
        &target_user_id,
        &scope.user_id,
        "seat_blacklist_remove",
        "seat_blacklist_remove",
        serde_json::json!({
            "userId": &target_user_id,
            "state": "removed",
        }),
        &command.requested_at,
    )
    .await?;
    let outcome = evaluate_team_seat_subscription(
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
        .map_err(|error| store_error("failed to commit team seat blacklist removal", error))?;
    Ok(TeamSeatBlacklistResult {
        user_id: target_user_id,
        removed: true,
        revoked_grant_count: 0,
        allocated_count: outcome.grants_created,
        seats_used: outcome.seats_used,
        seats_purchased: outcome.seats_purchased,
    })
}

async fn count_user_grants(
    tx: &mut Transaction<'_, Postgres>,
    tenant_id: &str,
    organization_id: &str,
    subscription_id: &str,
    user_id: &str,
) -> AppMembershipResult<i64> {
    sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM membership_seat_assignment
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND subscription_id = $3
          AND user_id = CAST($4 AS TEXT)
          AND state IN ('active', 'suspended')
        "#,
    )
    .bind(tenant_id)
    .bind(organization_id)
    .bind(subscription_id)
    .bind(user_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(|error| store_error("failed to count the member's occupied seat grants", error))
}

/// Supporting source types for a set of assignment ids, deduplicated and
/// ordered by the display priority.
pub(crate) async fn load_supporting_sources_map(
    pool: &PgPool,
    tenant_id: &str,
    subscription_id: &str,
    assignment_ids: &[String],
) -> AppMembershipResult<HashMap<String, Vec<String>>> {
    if assignment_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(
        r#"
        SELECT
            CAST(assignment_id AS TEXT) AS assignment_id,
            source_type
        FROM membership_seat_source_claim
        WHERE tenant_id = CAST($1 AS TEXT)
          AND subscription_id = $2
          AND state = 'active'
          AND assignment_id = ANY(CAST($3 AS TEXT[]))
        ORDER BY assignment_id ASC, source_type ASC
        "#,
    )
    .bind(tenant_id)
    .bind(subscription_id)
    .bind(assignment_ids.to_vec())
    .fetch_all(pool)
    .await
    .map_err(|error| store_error("failed to load supporting team seat source claims", error))?;
    let mut raw: HashMap<String, Vec<String>> = HashMap::new();
    for row in &rows {
        raw.entry(string_cell(row, "assignment_id"))
            .or_default()
            .push(string_cell(row, "source_type"));
    }
    Ok(raw
        .into_iter()
        .map(|(assignment_id, sources)| {
            let ordered = supporting_sources(sources.iter().map(String::as_str));
            (assignment_id, ordered)
        })
        .collect())
}

/// Load one occupied assignment with its current supporting sources.
pub(crate) async fn load_team_seat_assignment_for_user(
    pool: &PgPool,
    tenant_id: &str,
    organization_id: &str,
    subscription_id: &str,
    user_id: &str,
) -> AppMembershipResult<Option<TeamSeatAssignment>> {
    let row = sqlx::query(
        r#"
        SELECT
            CAST(id AS TEXT) AS id,
            CAST(user_id AS TEXT) AS user_id,
            CAST(membership_id AS TEXT) AS membership_id,
            CAST(seat_no AS INTEGER) AS seat_no,
            CAST(assigned_at AS TEXT) AS assigned_at,
            CAST(state AS TEXT) AS assignment_state,
            member_display_name,
            first_source
        FROM membership_seat_assignment
        WHERE tenant_id = CAST($1 AS TEXT)
          AND organization_id = CAST($2 AS TEXT)
          AND subscription_id = $3
          AND user_id = CAST($4 AS TEXT)
          AND state IN ('active', 'suspended')
        ORDER BY seat_no ASC, id ASC
        LIMIT 1
        "#,
    )
    .bind(tenant_id)
    .bind(organization_id)
    .bind(subscription_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(|error| {
        store_error(
            "failed to load the member's occupied team seat grant",
            error,
        )
    })?;
    let Some(row) = row else {
        return Ok(None);
    };
    let assignment_id = string_cell(&row, "id");
    let sources = load_supporting_sources_map(
        pool,
        tenant_id,
        subscription_id,
        std::slice::from_ref(&assignment_id),
    )
    .await?
    .remove(&assignment_id)
    .unwrap_or_default();
    Ok(Some(TeamSeatAssignment {
        assignment_id,
        user_id: string_cell(&row, "user_id"),
        membership_id: optional_string_cell(&row, "membership_id"),
        seat_no: integer_cell(&row, "seat_no"),
        assigned_at: string_cell(&row, "assigned_at"),
        state: string_cell(&row, "assignment_state"),
        supporting_count: sources.len() as i64,
        primary_source: primary_source(&sources),
        supporting_sources: sources,
        first_source: optional_string_cell(&row, "first_source"),
        member_display_name: optional_string_cell(&row, "member_display_name"),
        member_name: None,
        member_username: None,
        member_one_id: None,
        member_email: None,
        member_phone: None,
    }))
}

/// Explicit manager LOGIN/use trigger for one member.
///
/// It refuses an expired/suspended pool and exhausted capacity, never creates
/// a second grant for an already occupied member, and never allocates through
/// an `auto` policy (that is the reconcile/policy path). A successful trigger
/// creates one grant and one DEPT_LOGIN claim per applicable login policy; the
/// claim stays active while the grant is occupied. A single release closes the
/// claim (state = released) but keeps the policy, so a later login trigger can
/// occupy again while capacity remains.
pub(crate) async fn trigger_team_seat_login(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: TriggerTeamSeatLoginCommand,
) -> AppMembershipResult<TeamSeatAssignment> {
    let scope = command.scope.clone();
    ensure_bound_team_scope(pool, &scope).await?;
    let resolved = authorize_team_seat_management(organization_directory, &scope).await?;
    let target_user_id = command.target_user_id.trim().to_owned();
    if target_user_id.is_empty() {
        return Err(CommerceServiceError::validation(
            "not_organization_member: login trigger target user id is required",
        ));
    }
    if !team_seat_target_in_scope(organization_directory, &scope, &resolved, &target_user_id)
        .await?
    {
        return Err(CommerceServiceError::validation(
            "not_organization_member: login trigger target is not an active organization member",
        ));
    }
    trigger_team_seat_login_core(
        pool,
        organization_directory,
        service_availability,
        command,
    )
    .await
}

/// Trusted system/self LOGIN/use trigger for the authenticated member.
///
/// CloudRouter's organization admission path calls this in-process after the
/// request has been authenticated and the organization billing subject has
/// been resolved. There is deliberately no target-user selector and no
/// manager capability check: the trigger acts only for `command.user_id`,
/// which the caller must have resolved from the verified request context, and
/// it only allocates a DEPT_LOGIN grant under an active `login` policy covering
/// that user. It never allocates through `auto`, never restores a released
/// DIRECT claim, and still refuses a blacklisted member, an expired/suspended
/// pool or exhausted capacity. A repeat call for an occupied member is
/// idempotent.
pub(crate) async fn trigger_system_team_seat_login(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: SystemTeamSeatLoginCommand,
) -> AppMembershipResult<TeamSeatAssignment> {
    let scope = AppMembershipTeamScope {
        tenant_id: command.tenant_id.trim().to_owned(),
        organization_id: command.organization_id.trim().to_owned(),
        user_id: command.user_id.trim().to_owned(),
    };
    if scope.user_id.is_empty() {
        return Err(CommerceServiceError::validation(
            "not_organization_member: login trigger target user id is required",
        ));
    }
    ensure_bound_team_scope(pool, &scope).await?;
    trigger_team_seat_login_core(
        pool,
        organization_directory,
        service_availability,
        TriggerTeamSeatLoginCommand {
            scope,
            target_user_id: command.user_id.trim().to_owned(),
            requested_at: command.requested_at,
        },
    )
    .await
}

/// Shared login-trigger body after the caller-specific authorization checks.
async fn trigger_team_seat_login_core(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: TriggerTeamSeatLoginCommand,
) -> AppMembershipResult<TeamSeatAssignment> {
    let scope = command.scope;
    let target_user_id = command.target_user_id.trim().to_owned();
    if target_user_id.is_empty() {
        return Err(CommerceServiceError::validation(
            "not_organization_member: login trigger target user id is required",
        ));
    }
    let Some(member) = organization_directory
        .load_active_member(&scope.tenant_id, &scope.organization_id, &target_user_id)
        .await
        .map_err(|error| directory_error("failed to load the login trigger member", error))?
    else {
        return Err(CommerceServiceError::validation(
            "not_organization_member: login trigger target is not an active organization member",
        ));
    };
    let service_availability_decision = resolve_enterprise_service_availability(
        service_availability,
        &scope.tenant_id,
        &scope.organization_id,
    )
    .await;
    let mut tx = pool
        .begin()
        .await
        .map_err(|error| store_error("failed to begin team seat login trigger", error))?;
    let Some(subscription_id) =
        latest_bound_subscription_id(&mut *tx, &scope.tenant_id, &scope.organization_id, true)
            .await?
    else {
        return Err(internal_error(
            "team_subscription_inactive: organization has no active team subscription",
        ));
    };
    lock_team_subscription(&mut tx, &subscription_id).await?;
    let Some(subscription) = load_subscription_state(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?
    else {
        return Err(internal_error(
            "team_subscription_inactive: organization has no active team subscription",
        ));
    };
    if !subscription.allocatable {
        return Err(internal_error(
            "team_subscription_inactive: organization has no active team subscription",
        ));
    }
    let policies = load_active_policies(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?;
    let snapshot = load_directory_snapshot(
        organization_directory,
        &scope.tenant_id,
        &scope.organization_id,
        &policies,
    )
    .await?;
    let blacklisted = load_blacklisted_user_ids(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?;
    if blacklisted.contains(&target_user_id) {
        return Err(internal_error(
            "seat_blacklisted: the member is blacklisted from this team seat pool",
        ));
    }
    let grants = load_occupied_grants(
        &mut *tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?;
    if grants.iter().any(|grant| grant.user_id == target_user_id) {
        tx.commit()
            .await
            .map_err(|error| store_error("failed to close an idempotent login trigger", error))?;
        return load_team_seat_assignment_for_user(
            pool,
            &scope.tenant_id,
            &scope.organization_id,
            &subscription_id,
            &target_user_id,
        )
        .await?
        .ok_or_else(|| {
            CommerceServiceError::not_found(
                "seat_assignment_not_found: the member's occupied seat was not found",
            )
        });
    }
    let mut policies = policies;
    apply_policy_depths(&mut policies, &snapshot.departments);
    let ordered = ordered_for_evaluation(policies);
    let applicable: Vec<&PolicyNode> = ordered
        .iter()
        .filter(|policy| {
            policy.allocation_type == "login"
                && snapshot
                    .coverage
                    .get(&policy.policy_id)
                    .is_some_and(|members| members.contains_key(&target_user_id))
        })
        .collect();
    if applicable.is_empty() {
        return Err(CommerceServiceError::not_found(
            "seat_login_policy_not_found: no login policy covers the member",
        ));
    }
    let current_seats_used = count_occupied_grants(
        &mut tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?;
    if current_seats_used >= subscription.seats_purchased {
        return Err(internal_error(
            "seat_capacity_exceeded: seats_used has reached seats_purchased",
        ));
    }
    let occupied_seat_numbers: HashSet<i64> = grants.iter().map(|grant| grant.seat_no).collect();
    let Some(seat_no) = next_free_seat_number(&occupied_seat_numbers, subscription.seats_purchased)
    else {
        return Err(internal_error(
            "seat_capacity_exceeded: no free seat number is available",
        ));
    };
    // Only the new-grant branch reaches here; an already occupied member was
    // returned idempotently above. Refuse new occupancy with a typed reason.
    ensure_enterprise_service_available(&service_availability_decision)?;
    let assignment_id = next_snowflake_id();
    sqlx::query(
        r#"
        INSERT INTO membership_seat_assignment
            (id, uuid, tenant_id, organization_id, subscription_id, seat_no, user_id,
             membership_id, member_display_name, member_email, state,
             assigned_by_user_id, assigned_at, revoked_at, revoked_reason,
             revoke_actor_user_id, version, created_at, updated_at, first_source)
        VALUES
            ($1, $2, CAST($3 AS TEXT), CAST($4 AS TEXT), $5, $6, CAST($7 AS TEXT),
             $8, $9, NULL, 'active', CAST($10 AS TEXT), CAST($11 AS TIMESTAMPTZ),
             NULL, NULL, NULL, 0, CAST($11 AS TIMESTAMPTZ), CAST($11 AS TIMESTAMPTZ),
             'dept_login')
        "#,
    )
    .bind(&assignment_id)
    .bind(sdkwork_utils_rust::uuid())
    .bind(&scope.tenant_id)
    .bind(&scope.organization_id)
    .bind(&subscription_id)
    .bind(seat_no)
    .bind(&target_user_id)
    .bind(if member.membership_id.is_empty() {
        None
    } else {
        Some(member.membership_id.as_str())
    })
    .bind(member.display_name.as_deref())
    .bind(&scope.user_id)
    .bind(&command.requested_at)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to create a login-triggered team seat grant", error))?;
    let mut policy_ids = Vec::new();
    for policy in &applicable {
        let Some(choice) = snapshot
            .coverage
            .get(&policy.policy_id)
            .and_then(|members| members.get(&target_user_id))
        else {
            continue;
        };
        if insert_claim(
            &mut tx,
            &scope,
            &subscription_id,
            &assignment_id,
            &target_user_id,
            "dept_login",
            Some(&policy.policy_id),
            Some(&choice.department_id),
            &scope.user_id,
            "seat_login",
            &command.requested_at,
        )
        .await?
        {
            policy_ids.push(policy.policy_id.clone());
        }
    }
    insert_seat_change_log(
        &mut tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
        &target_user_id,
        &scope.user_id,
        "seat_assign",
        "seat_login",
        serde_json::json!({
            "seatNo": seat_no,
            "sourceType": "dept_login",
            "policyIds": policy_ids,
        }),
        &command.requested_at,
    )
    .await?;
    insert_seat_change_log(
        &mut tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
        &target_user_id,
        &scope.user_id,
        "seat_login",
        "seat_login",
        serde_json::json!({
            "userId": &target_user_id,
            "seatNo": seat_no,
            "policyIds": policy_ids,
        }),
        &command.requested_at,
    )
    .await?;
    let counted = count_occupied_grants(
        &mut tx,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
    )
    .await?;
    sqlx::query(
        r#"
        UPDATE membership_subscription
        SET seats_used = $1,
            version = version + 1,
            updated_at = CAST($2 AS TIMESTAMPTZ)
        WHERE id = $3
          AND tenant_id = CAST($4 AS TEXT)
          AND subject_type = 'organization'
          AND subject_id = CAST($5 AS TEXT)
        "#,
    )
    .bind(counted)
    .bind(&command.requested_at)
    .bind(&subscription_id)
    .bind(&scope.tenant_id)
    .bind(&scope.organization_id)
    .execute(&mut *tx)
    .await
    .map_err(|error| store_error("failed to update seats_used after the login trigger", error))?;
    tx.commit()
        .await
        .map_err(|error| store_error("failed to commit the team seat login trigger", error))?;
    load_team_seat_assignment_for_user(
        pool,
        &scope.tenant_id,
        &scope.organization_id,
        &subscription_id,
        &target_user_id,
    )
    .await?
    .ok_or_else(|| {
        CommerceServiceError::not_found(
            "seat_assignment_not_found: the triggered seat was not found",
        )
    })
}

/// Map one app seat projection onto the backend int64-string projection.
pub(crate) fn admin_team_seat_item_from_assignment(
    assignment: TeamSeatAssignment,
) -> AdminTeamSeatItem {
    AdminTeamSeatItem {
        assignment_id: assignment.assignment_id,
        user_id: assignment.user_id,
        membership_id: assignment.membership_id,
        seat_no: assignment.seat_no,
        assigned_at: assignment.assigned_at,
        state: assignment.state,
        member_display_name: assignment.member_display_name,
        assigned_by_user_id: None,
        supporting_sources: assignment.supporting_sources,
        supporting_count: assignment.supporting_count,
        primary_source: assignment.primary_source,
        first_source: assignment.first_source,
        member_name: assignment.member_name,
        member_username: assignment.member_username,
        member_one_id: assignment.member_one_id,
        member_email: assignment.member_email,
        member_phone: assignment.member_phone,
    }
}

fn map_admin_page<T, U>(page: SdkWorkPageData<T>, map: impl Fn(&T) -> U) -> SdkWorkPageData<U> {
    SdkWorkPageData {
        items: page.items.iter().map(map).collect(),
        page_info: page.page_info,
    }
}

pub(crate) async fn list_admin_team_seat_policies(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    query: ListAdminTeamSeatPoliciesQuery,
) -> AppMembershipResult<SdkWorkPageData<AdminTeamSeatPolicy>> {
    let scope = crate::postgres::admin_team_scope(&query.subject, &query.organization_id)?;
    let page = list_team_seat_policies(
        pool,
        organization_directory,
        ListTeamSeatPoliciesQuery {
            scope,
            page: query.page,
            page_size: query.page_size,
        },
    )
    .await?;
    Ok(map_admin_page(page, |item| AdminTeamSeatPolicy::from(item)))
}

pub(crate) async fn create_admin_team_seat_policy(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: AdminCreateTeamSeatPolicyCommand,
) -> AppMembershipResult<AdminTeamSeatPolicy> {
    let scope = crate::postgres::admin_team_scope(&command.subject, &command.organization_id)?;
    let item = create_team_seat_policy(
        pool,
        organization_directory,
        service_availability,
        CreateTeamSeatPolicyCommand {
            scope,
            department_id: command.department_id,
            allocation_type: command.allocation_type,
            requested_at: command.requested_at,
        },
    )
    .await?;
    Ok(AdminTeamSeatPolicy::from(&item))
}

pub(crate) async fn update_admin_team_seat_policy_allocation(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: AdminUpdateTeamSeatPolicyAllocationCommand,
) -> AppMembershipResult<AdminTeamSeatPolicy> {
    let scope = crate::postgres::admin_team_scope(&command.subject, &command.organization_id)?;
    let item = update_team_seat_policy_allocation(
        pool,
        organization_directory,
        service_availability,
        UpdateTeamSeatPolicyAllocationCommand {
            scope,
            policy_id: command.policy_id,
            allocation_type: command.allocation_type,
            requested_at: command.requested_at,
        },
    )
    .await?;
    Ok(AdminTeamSeatPolicy::from(&item))
}

pub(crate) async fn delete_admin_team_seat_policy(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    command: AdminDeleteTeamSeatPolicyCommand,
) -> AppMembershipResult<AdminTeamSeatPolicyDeleteResult> {
    let scope = crate::postgres::admin_team_scope(&command.subject, &command.organization_id)?;
    let result = delete_team_seat_policy(
        pool,
        organization_directory,
        DeleteTeamSeatPolicyCommand {
            scope,
            policy_id: command.policy_id,
            keep_assigned: command.keep_assigned,
            requested_at: command.requested_at,
        },
    )
    .await?;
    Ok(AdminTeamSeatPolicyDeleteResult::from(&result))
}

pub(crate) async fn list_admin_team_seat_unmet_candidates(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    query: ListAdminTeamSeatUnmetQuery,
) -> AppMembershipResult<SdkWorkPageData<AdminTeamSeatUnmetCandidate>> {
    let scope = crate::postgres::admin_team_scope(&query.subject, &query.organization_id)?;
    let page = list_team_seat_unmet_candidates(
        pool,
        organization_directory,
        ListTeamSeatUnmetQuery {
            scope,
            policy_id: query.policy_id,
            page: query.page,
            page_size: query.page_size,
        },
    )
    .await?;
    Ok(map_admin_page(page, |item| {
        AdminTeamSeatUnmetCandidate::from(item)
    }))
}

pub(crate) async fn list_admin_team_seat_blacklist(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    query: ListAdminTeamSeatBlacklistQuery,
) -> AppMembershipResult<SdkWorkPageData<AdminTeamSeatBlacklistEntry>> {
    let scope = crate::postgres::admin_team_scope(&query.subject, &query.organization_id)?;
    let page = list_team_seat_blacklist(
        pool,
        organization_directory,
        ListTeamSeatBlacklistQuery {
            scope,
            user_ids: None,
            page: query.page,
            page_size: query.page_size,
        },
    )
    .await?;
    Ok(map_admin_page(page, |item| {
        AdminTeamSeatBlacklistEntry::from(item)
    }))
}

pub(crate) async fn add_admin_team_seat_blacklist(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    command: AdminAddTeamSeatBlacklistCommand,
) -> AppMembershipResult<AdminTeamSeatBlacklistEntry> {
    let scope = crate::postgres::admin_team_scope(&command.subject, &command.organization_id)?;
    let entry = add_team_seat_blacklist(
        pool,
        organization_directory,
        AddTeamSeatBlacklistCommand {
            scope,
            target_user_id: command.target_user_id,
            reason: command.reason,
            requested_at: command.requested_at,
        },
    )
    .await?;
    Ok(AdminTeamSeatBlacklistEntry::from(&entry))
}

pub(crate) async fn remove_admin_team_seat_blacklist(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: AdminRemoveTeamSeatBlacklistCommand,
) -> AppMembershipResult<AdminTeamSeatBlacklistResult> {
    let scope = crate::postgres::admin_team_scope(&command.subject, &command.organization_id)?;
    let result = remove_team_seat_blacklist(
        pool,
        organization_directory,
        service_availability,
        RemoveTeamSeatBlacklistCommand {
            scope,
            target_user_id: command.target_user_id,
            requested_at: command.requested_at,
        },
    )
    .await?;
    Ok(AdminTeamSeatBlacklistResult::from(&result))
}

pub(crate) async fn trigger_admin_team_seat_login(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    service_availability: Option<&dyn EnterpriseServiceAvailabilityPort>,
    command: AdminTriggerTeamSeatLoginCommand,
) -> AppMembershipResult<AdminTeamSeatItem> {
    let scope = crate::postgres::admin_team_scope(&command.subject, &command.organization_id)?;
    let assignment = trigger_team_seat_login(
        pool,
        organization_directory,
        service_availability,
        TriggerTeamSeatLoginCommand {
            scope,
            target_user_id: command.target_user_id,
            requested_at: command.requested_at,
        },
    )
    .await?;
    Ok(admin_team_seat_item_from_assignment(assignment))
}

/// Single-seat release rules for one member in one subscription (already
/// locked by the caller).
///
/// * any active DEPT_AUTO claim blocks the release (`seat_auto_assigned`);
/// * DIRECT is released first and only its own claim is removed — if any other
///   active claim (LOGIN/EXTERNAL) remains, the grant stays occupied;
/// * with no DIRECT claim, a LOGIN claim is released (the LOGIN policy stays
///   active so the next explicit trigger may occupy again);
/// * an EXTERNAL-only grant is read-only and cannot be single-released;
/// * when no source remains the grant is closed as `revoked` with reason
///   `manual`, the owner's last occupied seat keeps the existing
///   `last_seat_owner_required` guard, and `seats_used` is recounted.
pub(crate) async fn release_team_seat_for_user(
    tx: &mut Transaction<'_, Postgres>,
    scope: &AppMembershipTeamScope,
    subscription_id: &str,
    owner_user_id: &str,
    target_user_id: &str,
    requested_at: &str,
) -> AppMembershipResult<()> {
    let assignment = sqlx::query(
        r#"
        SELECT
            CAST(id AS TEXT) AS assignment_id,
            CAST(seat_no AS INTEGER) AS seat_no,
            CAST(state AS TEXT) AS assignment_state
        FROM membership_seat_assignment
        WHERE tenant_id = CAST($1 AS TEXT)
          AND subscription_id = $2
          AND user_id = CAST($3 AS TEXT)
          AND state IN ('active', 'suspended')
        ORDER BY seat_no ASC, id ASC
        LIMIT 1
        "#,
    )
    .bind(&scope.tenant_id)
    .bind(subscription_id)
    .bind(target_user_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|error| {
        store_error(
            "failed to load the occupied seat assignment for release",
            error,
        )
    })?;
    let Some(assignment) = assignment else {
        return Ok(());
    };
    let assignment_id = string_cell(&assignment, "assignment_id");
    let seat_no = integer_cell(&assignment, "seat_no");
    let from_state = string_cell(&assignment, "assignment_state");
    let grant = GrantNode {
        assignment_id: assignment_id.clone(),
        user_id: target_user_id.to_owned(),
        seat_no,
        state: from_state.clone(),
    };
    let claims: Vec<ClaimNode> = load_active_claims(
        &mut **tx,
        &scope.tenant_id,
        &scope.organization_id,
        subscription_id,
    )
    .await?
    .into_iter()
    .filter(|claim| claim.assignment_id == assignment_id)
    .collect();
    if claims.iter().any(|claim| claim.source_type == "dept_auto") {
        return Err(internal_error(
            "seat_auto_assigned: this seat is supported by a department auto policy; remove the policy or blacklist the member",
        ));
    }
    let direct_claims: Vec<&ClaimNode> = claims
        .iter()
        .filter(|claim| claim.source_type == "direct")
        .collect();
    let login_claims: Vec<&ClaimNode> = claims
        .iter()
        .filter(|claim| claim.source_type == "dept_login")
        .collect();
    let external_only =
        claims.iter().all(|claim| claim.source_type == "external") && !claims.is_empty();
    if external_only {
        return Err(internal_error(
            "seat_source_readonly: an external seat source cannot be single-released",
        ));
    }
    if !direct_claims.is_empty() {
        for claim in &direct_claims {
            close_claim(
                tx,
                scope,
                subscription_id,
                claim,
                "released",
                "direct_release",
                &scope.user_id,
                requested_at,
            )
            .await?;
        }
        if direct_claims.len() < claims.len() {
            // Other sources (typically DEPT_LOGIN) still support the grant:
            // only the DIRECT claim is gone and the seat stays occupied.
            return Ok(());
        }
    } else if !login_claims.is_empty() {
        for claim in &login_claims {
            close_claim(
                tx,
                scope,
                subscription_id,
                claim,
                "released",
                "login_release",
                &scope.user_id,
                requested_at,
            )
            .await?;
        }
        if login_claims.len() < claims.len() {
            return Ok(());
        }
    }
    let occupied = count_occupied_grants(
        tx,
        &scope.tenant_id,
        &scope.organization_id,
        subscription_id,
    )
    .await?;
    if target_user_id == owner_user_id && occupied <= 1 {
        return Err(internal_error(
            "last_seat_owner_required: the subscription owner keeps the last active seat",
        ));
    }
    if revoke_grant(
        tx,
        scope,
        subscription_id,
        &grant,
        "manual",
        &scope.user_id,
        requested_at,
    )
    .await?
    {
        let counted = count_occupied_grants(
            tx,
            &scope.tenant_id,
            &scope.organization_id,
            subscription_id,
        )
        .await?;
        sqlx::query(
            r#"
            UPDATE membership_subscription
            SET seats_used = $1,
                version = version + 1,
                updated_at = CAST($2 AS TIMESTAMPTZ)
            WHERE id = $3
              AND tenant_id = CAST($4 AS TEXT)
            "#,
        )
        .bind(counted)
        .bind(requested_at)
        .bind(subscription_id)
        .bind(&scope.tenant_id)
        .execute(&mut **tx)
        .await
        .map_err(|error| store_error("failed to recount seats after single release", error))?;
    }
    Ok(())
}

// ── Trusted system reconciliation sweep ───────────────────────────────────

/// Audit actor written for grants/claims created or closed by the system
/// reconciliation worker. It is not an IAM user and is never authorized as
/// one: the worker path intentionally requires no end-user actor.
const SYSTEM_TEAM_SEAT_RECONCILE_ACTOR_ID: &str = "system:membership-team-seat-reconciler";
const SYSTEM_TEAM_SEAT_CANDIDATE_PAGE_LIMIT: i64 = 200;
const SYSTEM_TEAM_SEAT_MAX_RECORDED_FAILURES: usize = 50;

/// Redacted context for one subscription that the system sweep could not
/// reconcile. Only server-resolved identifiers and the stable error kind are
/// kept; SQL/driver text, member names and emails never enter the outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemTeamSeatReconcileFailure {
    pub tenant_id: String,
    pub organization_id: String,
    pub subscription_id: String,
    pub error_code: &'static str,
}

/// Outcome of one trusted worker sweep over active department seat policies.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemTeamSeatReconcileOutcome {
    /// Candidate subscriptions enumerated before per-subscription evaluation.
    pub subscriptions_scanned: i64,
    /// Subscriptions evaluated successfully (including an idempotent no-op).
    pub subscriptions_reconciled: i64,
    /// Candidates that stopped being eligible (for example their last active
    /// policy was deleted) before their lock was taken.
    pub subscriptions_skipped: i64,
    /// Subscriptions whose evaluation failed; the sweep continues with the
    /// next candidate and never touches other pools.
    pub subscriptions_failed: i64,
    pub grants_created: i64,
    pub grants_revoked: i64,
    pub claims_added: i64,
    pub claims_closed: i64,
    /// Bounded, redacted failure context for operators (at most 50 entries).
    pub failures: Vec<SystemTeamSeatReconcileFailure>,
}

/// Enumerate every effective, organization-bound team subscription. No
/// department-policy predicate is applied: a DIRECT-only pool must still be
/// swept so a member removed in IAM loses the DIRECT claim and grant. The
/// evaluator allocates only where an AUTO policy exists and is suppressed for
/// the trusted worker (no auto-backfill), but it always validates claims.
/// Only `active` and `grace_period` pools are candidates: an
/// expired/cancelled/suspended pool is never re-entered.
///
/// The enumeration is keyset-paged on the full `(tenant, organization,
/// subscription)` ordering tuple, so one sweep never holds a transaction or
/// lock across pools and repeated sweeps visit every eligible pool once.
const SYSTEM_TEAM_SEAT_CANDIDATE_PAGE_SQL: &str = r#"
SELECT
    ms.id AS subscription_id,
    ms.tenant_id AS tenant_id,
    ms.subject_id AS organization_id
FROM membership_subscription ms
WHERE ms.subject_type = 'organization'
  AND ms.organization_binding_status = 'bound'
  AND ms.status IN ('active', 'grace_period')
  AND (ms.tenant_id, ms.subject_id, ms.id) > ($1, $2, $3)
ORDER BY ms.tenant_id ASC, ms.subject_id ASC, ms.id ASC
LIMIT $4
"#;

/// Re-check under the per-subscription advisory lock that the candidate is
/// still effective. A pool that expired or was cancelled after enumeration is
/// skipped; a pool without an active department policy is still evaluated so
/// DIRECT-only source loss is swept.
const SYSTEM_TEAM_SEAT_SUBSCRIPTION_ELIGIBLE_SQL: &str = r#"
SELECT EXISTS (
    SELECT 1
    FROM membership_subscription ms
    WHERE ms.id = $3
      AND ms.tenant_id = $1
      AND ms.subject_type = 'organization'
      AND ms.subject_id = $2
      AND ms.organization_binding_status = 'bound'
      AND ms.status IN ('active', 'grace_period')
)
"#;

/// Trusted system reconciliation over effective organization team pools.
///
/// This entry point is intentionally NOT part of [`AppMembershipStore`] or
/// [`crate::AdminMembershipStore`]: no end-user actor authorization is
/// required because it is called only by the in-process lifecycle worker over
/// the server-owned store. Each candidate is re-evaluated inside its own
/// transaction under the same per-subscription advisory lock as the explicit
/// reconcile: the existing IAM-directory snapshot validates active claims (a
/// suspended grant keeps its claims), invalid claims are closed and grants
/// with no remaining source are revoked. Allocation is intentionally disabled
/// for the trusted worker (`allow_new_allocations = false`): the periodic
/// sweep never auto-backfills a Q04 AUTO policy. Policy creation still
/// allocates immediately and the explicit login trigger still creates LOGIN
/// grants; the worker only validates, closes and revokes. LOGIN claims are
/// retained but never created here. Expired/cancelled pools are never
/// enumerated.
///
/// The sweep is idempotent: with no IAM or ledger change a repeated call adds
/// no claim/grant and revokes none. A per-subscription failure is recorded
/// with redacted context and the sweep continues; only a failure to enumerate
/// candidate rows is returned as an error.
pub(crate) async fn reconcile_system_team_seats(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
) -> AppMembershipResult<SystemTeamSeatReconcileOutcome> {
    let mut outcome = SystemTeamSeatReconcileOutcome::default();
    let mut cursor = (String::new(), String::new(), String::new());
    loop {
        let rows = sqlx::query(SYSTEM_TEAM_SEAT_CANDIDATE_PAGE_SQL)
            .bind(&cursor.0)
            .bind(&cursor.1)
            .bind(&cursor.2)
            .bind(SYSTEM_TEAM_SEAT_CANDIDATE_PAGE_LIMIT)
            .fetch_all(pool)
            .await
            .map_err(|error| {
                store_error(
                    "failed to enumerate team subscriptions for system seat reconciliation",
                    error,
                )
            })?;
        let page_len = rows.len();
        for row in &rows {
            let tenant_id = string_cell(row, "tenant_id");
            let organization_id = string_cell(row, "organization_id");
            let subscription_id = string_cell(row, "subscription_id");
            cursor = (
                tenant_id.clone(),
                organization_id.clone(),
                subscription_id.clone(),
            );
            outcome.subscriptions_scanned += 1;
            match reconcile_system_team_seat_subscription(
                pool,
                organization_directory,
                &tenant_id,
                &organization_id,
                &subscription_id,
            )
            .await
            {
                Ok(Some(evaluated)) => {
                    outcome.subscriptions_reconciled += 1;
                    outcome.grants_created += evaluated.grants_created;
                    outcome.grants_revoked += evaluated.grant_revoked;
                    outcome.claims_added += evaluated.claims_added;
                    outcome.claims_closed += evaluated.claims_closed;
                }
                Ok(None) => outcome.subscriptions_skipped += 1,
                Err(error) => {
                    outcome.subscriptions_failed += 1;
                    if outcome.failures.len() < SYSTEM_TEAM_SEAT_MAX_RECORDED_FAILURES {
                        outcome.failures.push(SystemTeamSeatReconcileFailure {
                            tenant_id: tenant_id.clone(),
                            organization_id: organization_id.clone(),
                            subscription_id: subscription_id.clone(),
                            error_code: error.code(),
                        });
                    }
                }
            }
        }
        if page_len < SYSTEM_TEAM_SEAT_CANDIDATE_PAGE_LIMIT as usize {
            break;
        }
    }
    Ok(outcome)
}

async fn reconcile_system_team_seat_subscription(
    pool: &PgPool,
    organization_directory: &dyn IamOrganizationDirectory,
    tenant_id: &str,
    organization_id: &str,
    subscription_id: &str,
) -> AppMembershipResult<Option<EvaluationOutcome>> {
    let mut tx = pool.begin().await.map_err(|error| {
        store_error(
            "failed to begin system team seat reconciliation transaction",
            error,
        )
    })?;
    lock_team_subscription(&mut tx, subscription_id).await?;
    let eligible: bool = sqlx::query_scalar(SYSTEM_TEAM_SEAT_SUBSCRIPTION_ELIGIBLE_SQL)
        .bind(tenant_id)
        .bind(organization_id)
        .bind(subscription_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| {
            store_error(
                "failed to re-check a candidate team subscription for system seat reconciliation",
                error,
            )
        })?;
    if !eligible {
        return Ok(None);
    }
    let requested_at = crate::shared::current_timestamp_string();
    let scope = AppMembershipTeamScope {
        tenant_id: tenant_id.to_owned(),
        organization_id: organization_id.to_owned(),
        user_id: SYSTEM_TEAM_SEAT_RECONCILE_ACTOR_ID.to_owned(),
    };
    let evaluated = evaluate_team_seat_subscription(
        &mut tx,
        organization_directory,
        &scope,
        subscription_id,
        &requested_at,
        SYSTEM_TEAM_SEAT_RECONCILE_ACTOR_ID,
        false,
        None,
    )
    .await?;
    tx.commit()
        .await
        .map_err(|error| store_error("failed to commit system team seat reconciliation", error))?;
    Ok(Some(evaluated))
}

#[cfg(test)]
mod team_seat_claim_model_tests {
    use super::*;

    fn policy(
        policy_id: &str,
        department_id: &str,
        allocation_type: &str,
        depth: i64,
        created_at: &str,
    ) -> PolicyNode {
        PolicyNode {
            policy_id: policy_id.to_owned(),
            subscription_id: "sub-1".to_owned(),
            department_id: department_id.to_owned(),
            allocation_type: allocation_type.to_owned(),
            state: "active".to_owned(),
            created_by_user_id: "1".to_owned(),
            created_at: created_at.to_owned(),
            updated_at: created_at.to_owned(),
            depth,
        }
    }

    fn department(
        department_id: &str,
        ancestors: &[&str],
        depth: i64,
    ) -> IamOrganizationDepartmentRecord {
        IamOrganizationDepartmentRecord {
            department_id: department_id.to_owned(),
            parent_department_id: ancestors.first().map(|value| (*value).to_owned()),
            name: department_id.to_owned(),
            status: "active".to_owned(),
            depth,
            ancestor_department_ids: ancestors.iter().map(|value| (*value).to_owned()).collect(),
        }
    }

    fn choice(department_id: &str, depth: i64, joined_at: Option<&str>) -> CoverageChoice {
        CoverageChoice {
            department_id: department_id.to_owned(),
            depth,
            joined_at: joined_at.map(str::to_owned),
            membership_id: None,
            display_name: None,
        }
    }

    fn member(user_id: &str) -> IamOrganizationMemberRecord {
        IamOrganizationMemberRecord {
            membership_id: format!("membership-{user_id}"),
            user_id: user_id.to_owned(),
            membership_kind: "member".to_owned(),
            display_name: Some(user_id.to_owned()),
            username: None,
            email: None,
            status: "active".to_owned(),
            is_primary: false,
        }
    }

    #[test]
    fn source_vocabulary_is_closed_and_display_priority_is_stable() {
        assert_eq!(allocation_source_type("auto"), Some("dept_auto"));
        assert_eq!(allocation_source_type(" login "), Some("dept_login"));
        assert_eq!(allocation_source_type("external"), None);
        assert_eq!(normalize_allocation_type("AUTO"), Some("auto"));
        assert_eq!(normalize_allocation_type("direct"), None);

        assert_eq!(
            MEMBERSHIP_SEAT_CLAIM_STATES,
            ["active", "released", "revoked"]
        );
        assert_eq!(
            MEMBERSHIP_SEAT_SOURCE_TYPES,
            ["direct", "dept_auto", "dept_login", "external"]
        );
        assert_eq!(
            supporting_sources([
                "external",
                "dept_login",
                "direct",
                "dept_auto",
                "direct",
                "dept_login"
            ]),
            vec!["direct", "dept_auto", "dept_login", "external"]
        );
        let ordered = supporting_sources(["dept_login", "dept_auto"]);
        assert_eq!(primary_source(&ordered).as_deref(), Some("dept_auto"));
        assert_eq!(primary_source(&[]), None);
    }

    #[test]
    fn hierarchy_blocks_ancestor_same_type_but_allows_child_first_and_different_types() {
        let mut departments = HashMap::new();
        departments.insert("root".to_owned(), department("root", &[], 0));
        departments.insert("child".to_owned(), department("child", &["root"], 1));
        departments.insert(
            "grand".to_owned(),
            department("grand", &["child", "root"], 2),
        );

        let root_auto = vec![policy("p-root", "root", "auto", 0, "2026-01-01")];
        assert_eq!(
            policy_hierarchy_conflict(&root_auto, &departments, "child", "auto", None),
            Some("seat_policy_ancestor_exists")
        );
        assert_eq!(
            policy_hierarchy_conflict(&root_auto, &departments, "child", "login", None),
            None,
            "a different allocation type may coexist under an ancestor policy"
        );
        assert_eq!(
            policy_hierarchy_conflict(&root_auto, &departments, "grand", "auto", None),
            Some("seat_policy_ancestor_exists")
        );
        assert_eq!(
            policy_hierarchy_conflict(&root_auto, &departments, "root", "auto", None),
            Some("seat_policy_department_exists")
        );
        assert_eq!(
            policy_hierarchy_conflict(&root_auto, &departments, "root", "login", None),
            None,
            "auto and login may coexist on the same department"
        );

        let child_auto = vec![policy("p-child", "child", "auto", 1, "2026-01-01")];
        assert_eq!(
            policy_hierarchy_conflict(&child_auto, &departments, "root", "auto", None),
            None,
            "a child-first policy never blocks a later ancestor"
        );
        assert_eq!(
            policy_hierarchy_conflict(&child_auto, &departments, "child", "auto", Some("p-child")),
            None,
            "updating the same policy must not conflict with itself"
        );
        assert_eq!(
            policy_hierarchy_conflict(&root_auto, &departments, "missing", "auto", None),
            Some("seat_policy_department_invalid")
        );
    }

    #[test]
    fn policy_evaluation_order_is_deepest_then_earliest_then_policy_id() {
        let policies = vec![
            policy("p-root", "root", "auto", 0, "2026-01-01"),
            policy("p-child-b", "child-b", "auto", 1, "2026-01-02"),
            policy("p-child-a", "child-a", "auto", 1, "2026-01-01"),
            policy("p-child-a2", "child-a", "login", 1, "2026-01-01"),
        ];
        let ordered: Vec<String> = ordered_for_evaluation(policies)
            .into_iter()
            .map(|policy| policy.policy_id)
            .collect();
        assert_eq!(
            ordered,
            vec!["p-child-a", "p-child-a2", "p-child-b", "p-root"]
        );
    }

    #[test]
    fn candidate_order_is_deepest_earliest_joined_then_user_id() {
        let mut coverage = HashMap::new();
        coverage.insert("u1".to_owned(), choice("d1", 1, Some("2026-01-01")));
        coverage.insert("u2".to_owned(), choice("d2", 2, Some("2026-02-01")));
        coverage.insert("u3".to_owned(), choice("d2", 2, Some("2026-01-15")));
        coverage.insert("u4".to_owned(), choice("d2", 2, None));
        coverage.insert("u5".to_owned(), choice("d2", 2, Some("2026-01-15")));
        let ids: Vec<String> = ordered_candidates(&coverage)
            .into_iter()
            .map(|(user_id, _)| user_id)
            .collect();
        assert_eq!(ids, vec!["u3", "u5", "u2", "u4", "u1"]);
    }

    #[test]
    fn read_only_unmet_simulation_is_stable_and_never_oversells() {
        let auto_policy = policy("p-auto", "root", "auto", 0, "2026-01-01");
        let mut coverage = HashMap::new();
        coverage.insert("u1".to_owned(), choice("root", 0, Some("2026-01-03")));
        coverage.insert("u2".to_owned(), choice("root", 0, Some("2026-01-01")));
        coverage.insert("u3".to_owned(), choice("root", 0, Some("2026-01-02")));
        coverage.insert("u4".to_owned(), choice("root", 0, Some("2026-01-04")));
        let mut snapshot = DirectorySnapshot::default();
        snapshot.coverage.insert("p-auto".to_owned(), coverage);
        for user_id in ["u1", "u2", "u3", "u4"] {
            snapshot
                .active_members
                .insert(user_id.to_owned(), member(user_id));
        }
        let occupied: HashSet<String> = ["u1".to_owned()].into_iter().collect();
        let blacklisted = HashSet::new();

        // 2 seats, one occupied: u2 gets the free seat, u3 and u4 are unmet.
        let (unmet, counts) = simulate_unmet(
            std::slice::from_ref(&auto_policy),
            &snapshot,
            &occupied,
            &blacklisted,
            2,
            1,
        );
        assert_eq!(
            unmet
                .iter()
                .map(|candidate| candidate.user_id.as_str())
                .collect::<Vec<_>>(),
            vec!["u3", "u4"]
        );
        assert!(
            unmet
                .iter()
                .all(|candidate| candidate.reason == "capacity_exhausted")
        );
        assert_eq!(counts.get("p-auto"), Some(&2));
        // Repeating the pure read produces exactly the same list and count.
        let (again, again_counts) = simulate_unmet(
            std::slice::from_ref(&auto_policy),
            &snapshot,
            &occupied,
            &blacklisted,
            2,
            1,
        );
        assert_eq!(unmet, again);
        assert_eq!(counts, again_counts);

        // No free capacity: every unseated covered member is unmet; the occupied
        // member is never reported.
        let (full, full_counts) = simulate_unmet(
            std::slice::from_ref(&auto_policy),
            &snapshot,
            &occupied,
            &blacklisted,
            2,
            2,
        );
        assert_eq!(full.len(), 3);
        assert_eq!(full_counts.get("p-auto"), Some(&3));

        // Blacklisted members consume nothing and are not reported as unmet.
        let mut blacklisted = HashSet::new();
        blacklisted.insert("u2".to_owned());
        let (filtered, filtered_counts) = simulate_unmet(
            std::slice::from_ref(&auto_policy),
            &snapshot,
            &occupied,
            &blacklisted,
            2,
            1,
        );
        assert_eq!(
            filtered
                .iter()
                .map(|candidate| candidate.user_id.as_str())
                .collect::<Vec<_>>(),
            vec!["u4"]
        );
        assert_eq!(filtered_counts.get("p-auto"), Some(&1));

        // A login policy never has unmet candidates.
        let login = policy("p-login", "root", "login", 0, "2026-01-01");
        let (login_unmet, login_counts) = simulate_unmet(
            std::slice::from_ref(&login),
            &snapshot,
            &occupied,
            &blacklisted,
            0,
            0,
        );
        assert!(login_unmet.is_empty());
        assert!(login_counts.is_empty());
    }

    #[test]
    fn lowest_free_seat_number_respects_the_licensed_capacity() {
        let occupied: HashSet<i64> = [1_i64, 3_i64].into_iter().collect();
        assert_eq!(next_free_seat_number(&occupied, 3), Some(2));
        let full: HashSet<i64> = [1_i64, 2_i64].into_iter().collect();
        assert_eq!(next_free_seat_number(&full, 2), None);
        assert_eq!(next_free_seat_number(&HashSet::new(), 1), Some(1));
    }
}
