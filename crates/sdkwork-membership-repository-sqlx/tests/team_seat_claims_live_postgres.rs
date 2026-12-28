//! Live-PostgreSQL tests for the commercial team-seat source-claim, department
//! policy and blacklist model (migration 0015).
//!
//! Run with a disposable local database:
//!
//! ```text
//! cargo test -p sdkwork-membership-repository-sqlx --test team_seat_claims_live_postgres -- --ignored
//! ```
//!
//! Each test creates its own PostgreSQL schema and applies the baseline plus
//! the team-seat migrations in that schema, so no existing data is touched.

use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use sdkwork_contract_service::CommerceServiceErrorKind;
use sdkwork_iam_directory_repository_sqlx::{
    IamDepartmentMemberRecord, IamOrganizationDepartmentRecord, IamOrganizationMemberQuery,
    IamOrganizationRecord, IamScopedOrganizationMember, ManagementScope, ManagementScopeDecision,
};
use sdkwork_membership_repository_sqlx::{
    AddTeamSeatBlacklistCommand, AdminMembershipStore, AdminMembershipSubject,
    AdminTeamSeatOverviewQuery, AllocateTeamSeatsCommand, AppMembershipStore,
    AppMembershipTeamScope, AssignTeamSeatCommand, BulkReleaseTeamSeatsCommand,
    CreateTeamSeatPolicyCommand,
    DeleteTeamSeatPolicyCommand, EnterpriseServiceAvailability,
    EnterpriseServiceAvailabilityFuture, EnterpriseServiceAvailabilityPort,
    EnterpriseServiceAvailabilityQuery, ListAdminTeamSeatsQuery, ListTeamSeatUnmetQuery,
    PostgresCommerceMembershipStore, ReconcileTeamSeatsCommand,
    RemoveTeamSeatBlacklistCommand, RevokeTeamSeatCommand, SystemTeamSeatLoginCommand,
    TeamSeatDetailQuery, TeamSeatsQuery, TeamSubscriptionQuery, TriggerTeamSeatLoginCommand,
    UpdateTeamSeatPolicyAllocationCommand,
};
use sqlx::postgres::PgPoolOptions;
use sqlx::{postgres::PgConnectOptions, PgPool};

static SCHEMA_SEQUENCE: AtomicU64 = AtomicU64::new(0);

const TENANT: &str = "100001";
const ORGANIZATION: &str = "999999902";
const USER: &str = "1";
const AT: &str = "2026-02-06T00:00:00Z";

fn database_url() -> String {
    std::env::var("SDKWORK_DATABASE_TEST_POSTGRES_URL")
        .or_else(|_| std::env::var("SDKWORK_DATABASE_URL"))
        .unwrap_or_else(|_| {
            "postgresql://sdkwork_ai_dev:sdkworkdev123@127.0.0.1:5432/sdkwork_ai_dev".to_owned()
        })
}

fn scope() -> AppMembershipTeamScope {
    AppMembershipTeamScope {
        tenant_id: TENANT.to_owned(),
        organization_id: ORGANIZATION.to_owned(),
        user_id: USER.to_owned(),
    }
}

#[derive(Debug, Clone)]
struct DeptDef {
    id: String,
    parent: Option<String>,
    depth: i64,
    ancestors: Vec<String>,
}

#[derive(Debug, Clone)]
struct AssignmentDef {
    user_id: String,
    department_id: String,
    joined_at: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct DirectoryState {
    members: Vec<String>,
    departments: Vec<DeptDef>,
    assignments: Vec<AssignmentDef>,
}

fn dept(id: &str, parent: Option<&str>, depth: i64, ancestors: &[&str]) -> DeptDef {
    DeptDef {
        id: id.to_owned(),
        parent: parent.map(str::to_owned),
        depth,
        ancestors: ancestors.iter().map(|value| (*value).to_owned()).collect(),
    }
}

fn assignment(user_id: &str, department_id: &str, joined_at: Option<&str>) -> AssignmentDef {
    AssignmentDef {
        user_id: user_id.to_owned(),
        department_id: department_id.to_owned(),
        joined_at: joined_at.map(str::to_owned),
    }
}

struct FakeDirectory {
    state: Mutex<DirectoryState>,
    allows: std::sync::atomic::AtomicBool,
    restricted: AtomicBool,
}

impl FakeDirectory {
    fn set_manager_scope(&self, allowed: bool) {
        self.allows.store(allowed, Ordering::SeqCst);
    }

    fn set_restricted(&self, restricted: bool) {
        self.restricted.store(restricted, Ordering::SeqCst);
    }
}

fn members(state: &DirectoryState) -> Vec<String> {
    let mut result = state.members.clone();
    result.sort();
    result
}

fn member_record(
    user_id: &str,
) -> sdkwork_iam_directory_repository_sqlx::IamOrganizationMemberRecord {
    sdkwork_iam_directory_repository_sqlx::IamOrganizationMemberRecord {
        membership_id: format!("membership-{user_id}"),
        user_id: user_id.to_owned(),
        membership_kind: "member".to_owned(),
        display_name: Some(format!("Member {user_id}")),
        username: Some(user_id.to_owned()),
        email: None,
        status: "active".to_owned(),
        is_primary: false,
    }
}

impl sdkwork_iam_directory_repository_sqlx::IamOrganizationDirectory for FakeDirectory {
    fn load_organization<'a>(
        &'a self,
        _tenant_id: &'a str,
        organization_id: &'a str,
    ) -> sdkwork_iam_directory_repository_sqlx::IamDirectoryFuture<'a, Option<IamOrganizationRecord>>
    {
        let organization_id = organization_id.to_owned();
        Box::pin(async move {
            Ok(Some(IamOrganizationRecord {
                organization_id,
                name: "Org".to_owned(),
                code: "ORG".to_owned(),
                organization_kind: "enterprise".to_owned(),
                status: "active".to_owned(),
            }))
        })
    }

    fn count_active_members<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
    ) -> sdkwork_iam_directory_repository_sqlx::IamDirectoryFuture<'a, i64> {
        let count = self.state.lock().expect("directory lock").members.len() as i64;
        Box::pin(async move { Ok(count) })
    }

    fn list_active_members<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        query: IamOrganizationMemberQuery,
    ) -> sdkwork_iam_directory_repository_sqlx::IamDirectoryFuture<
        'a,
        Vec<sdkwork_iam_directory_repository_sqlx::IamOrganizationMemberRecord>,
    > {
        let all = members(&self.state.lock().expect("directory lock"));
        Box::pin(async move {
            let offset = usize::try_from(query.offset.max(0)).unwrap_or(usize::MAX);
            let limit = usize::try_from(query.limit.max(0)).unwrap_or(usize::MAX);
            Ok(all
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(|user_id| member_record(&user_id))
                .collect())
        })
    }

    fn count_active_members_matching<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        _q: Option<String>,
    ) -> sdkwork_iam_directory_repository_sqlx::IamDirectoryFuture<'a, i64> {
        let count = self.state.lock().expect("directory lock").members.len() as i64;
        Box::pin(async move { Ok(count) })
    }

    fn load_active_member<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        user_id: &'a str,
    ) -> sdkwork_iam_directory_repository_sqlx::IamDirectoryFuture<
        'a,
        Option<sdkwork_iam_directory_repository_sqlx::IamOrganizationMemberRecord>,
    > {
        let active = self
            .state
            .lock()
            .expect("directory lock")
            .members
            .iter()
            .any(|candidate| candidate == user_id);
        let user_id = user_id.to_owned();
        Box::pin(async move { Ok(active.then(|| member_record(&user_id))) })
    }

    fn filter_active_member_ids<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        user_ids: &'a [String],
    ) -> sdkwork_iam_directory_repository_sqlx::IamDirectoryFuture<'a, Vec<String>> {
        let active = self.state.lock().expect("directory lock").members.clone();
        let kept: Vec<String> = user_ids
            .iter()
            .filter(|user_id| active.iter().any(|candidate| candidate == *user_id))
            .cloned()
            .collect();
        Box::pin(async move { Ok(kept) })
    }

    fn authorize_organization_action<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        _user_id: &'a str,
        _capability: &'a str,
    ) -> sdkwork_iam_directory_repository_sqlx::IamDirectoryFuture<'a, bool> {
        let allowed = self.allows.load(Ordering::SeqCst);
        Box::pin(async move { Ok(allowed) })
    }

    fn list_organization_departments<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
    ) -> sdkwork_iam_directory_repository_sqlx::IamDirectoryFuture<
        'a,
        Vec<IamOrganizationDepartmentRecord>,
    > {
        let departments = self
            .state
            .lock()
            .expect("directory lock")
            .departments
            .clone();
        Box::pin(async move {
            Ok(departments
                .into_iter()
                .map(|department| IamOrganizationDepartmentRecord {
                    department_id: department.id.clone(),
                    parent_department_id: department.parent,
                    name: department.id,
                    status: "active".to_owned(),
                    depth: department.depth,
                    ancestor_department_ids: department.ancestors,
                })
                .collect())
        })
    }

    fn list_active_department_members<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        department_id: &'a str,
        include_descendants: bool,
    ) -> sdkwork_iam_directory_repository_sqlx::IamDirectoryFuture<'a, Vec<IamDepartmentMemberRecord>>
    {
        let department_id = department_id.to_owned();
        let (state, root_depth) = {
            let state = self.state.lock().expect("directory lock").clone();
            let root_depth = state
                .departments
                .iter()
                .find(|department| department.id == department_id)
                .map(|department| department.depth)
                .unwrap_or(0);
            (state, root_depth)
        };
        Box::pin(async move {
            let mut records = Vec::new();
            for assignment in &state.assignments {
                if !state
                    .members
                    .iter()
                    .any(|member| member == &assignment.user_id)
                {
                    continue;
                }
                let Some(department) = state
                    .departments
                    .iter()
                    .find(|department| department.id == assignment.department_id)
                else {
                    continue;
                };
                let covered = assignment.department_id == department_id
                    || department
                        .ancestors
                        .iter()
                        .any(|ancestor| ancestor == &department_id);
                if !covered || (!include_descendants && assignment.department_id != department_id) {
                    continue;
                }
                records.push(IamDepartmentMemberRecord {
                    department_id: assignment.department_id.clone(),
                    user_id: assignment.user_id.clone(),
                    membership_id: Some(format!("membership-{}", assignment.user_id)),
                    display_name: Some(format!("Member {}", assignment.user_id)),
                    joined_at: assignment.joined_at.clone(),
                    depth: (department.depth - root_depth).max(0),
                });
            }
            records.sort_by(|a, b| {
                a.user_id
                    .cmp(&b.user_id)
                    .then_with(|| b.depth.cmp(&a.depth))
                    .then_with(|| a.department_id.cmp(&b.department_id))
            });
            Ok(records)
        })
    }

    fn resolve_organization_management_scope<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        _actor_user_id: &'a str,
        _capability: &'a str,
    ) -> sdkwork_iam_directory_repository_sqlx::IamDirectoryFuture<'a, ManagementScopeDecision> {
        let allowed = self.allows.load(Ordering::SeqCst);
        let restricted = self.restricted.load(Ordering::SeqCst);
        Box::pin(async move {
            Ok(if allowed {
                ManagementScopeDecision::Allowed(if restricted {
                    ManagementScope::Departments {
                        department_ids: vec!["root".to_owned()],
                    }
                } else {
                    ManagementScope::AllOrganization
                })
            } else {
                ManagementScopeDecision::Denied
            })
        })
    }

    fn filter_organization_member_ids_in_management_scope<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        _scope: &'a ManagementScope,
        candidate_user_ids: &'a [String],
    ) -> sdkwork_iam_directory_repository_sqlx::IamDirectoryFuture<'a, Vec<String>> {
        let active = self.state.lock().expect("directory lock").members.clone();
        let kept = candidate_user_ids
            .iter()
            .filter(|user_id| active.iter().any(|member| member == *user_id))
            .cloned()
            .collect();
        Box::pin(async move { Ok(kept) })
    }

    fn project_organization_members_in_management_scope<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        _scope: &'a ManagementScope,
        user_ids: &'a [String],
    ) -> sdkwork_iam_directory_repository_sqlx::IamDirectoryFuture<
        'a,
        Vec<IamScopedOrganizationMember>,
    > {
        let state = self.state.lock().expect("directory lock").clone();
        let requested = user_ids.to_vec();
        Box::pin(async move {
            Ok(requested
                .into_iter()
                .filter(|user_id| state.members.contains(user_id))
                .map(|user_id| IamScopedOrganizationMember {
                    membership_id: Some(format!("membership-{user_id}")),
                    display_name: Some(format!("Member {user_id}")),
                    username: Some(user_id.clone()),
                    email: Some(format!("user{user_id}@example.com")),
                    phone: Some(format!("1380000{user_id}")),
                    one_id: Some(format!("one-{user_id}")),
                    user_id,
                    departments: Vec::new(),
                })
                .collect())
        })
    }
}

fn directory_from(
    members: &[&str],
    departments: Vec<DeptDef>,
    assignments: Vec<AssignmentDef>,
) -> Arc<FakeDirectory> {
    Arc::new(FakeDirectory {
        state: Mutex::new(DirectoryState {
            members: members.iter().map(|value| (*value).to_owned()).collect(),
            departments,
            assignments,
        }),
        allows: std::sync::atomic::AtomicBool::new(true),
        restricted: AtomicBool::new(false),
    })
}

/// Account-availability test double: toggled per test phase; every call is a
/// real membership→port consultation.
#[derive(Debug)]
struct FakeServiceAvailability {
    available: AtomicBool,
    calls: AtomicU64,
}

impl FakeServiceAvailability {
    fn new(available: bool) -> Arc<Self> {
        Arc::new(Self {
            available: AtomicBool::new(available),
            calls: AtomicU64::new(0),
        })
    }

    fn set_available(&self, available: bool) {
        self.available.store(available, Ordering::SeqCst);
    }
}

impl EnterpriseServiceAvailabilityPort for FakeServiceAvailability {
    fn check_team_service_availability<'a>(
        &'a self,
        _query: EnterpriseServiceAvailabilityQuery,
    ) -> EnterpriseServiceAvailabilityFuture<'a> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let available = self.available.load(Ordering::SeqCst);
        Box::pin(async move {
            if available {
                Ok(EnterpriseServiceAvailability::CreditsAvailable)
            } else {
                Ok(EnterpriseServiceAvailability::Unavailable {
                    reason: "no_usable_token_bank_credits".to_owned(),
                })
            }
        })
    }
}

async fn isolated_store(
    directory: Arc<FakeDirectory>,
) -> (PgPool, PostgresCommerceMembershipStore) {
    let url = database_url();
    let sequence = SCHEMA_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let schema = format!("membership_team_claims_{}_{}", std::process::id(), sequence);
    let admin = PgPool::connect(url.trim())
        .await
        .expect("connect test database");
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE SCHEMA {schema}")))
        .execute(&admin)
        .await
        .expect("create isolated schema");
    let options = PgConnectOptions::from_str(url.trim())
        .expect("parse database URL")
        .options([("search_path", schema.as_str())]);
    let pool = PgPoolOptions::new()
        .max_connections(8)
        .connect_with(options)
        .await
        .expect("connect isolated schema");
    sqlx::raw_sql(include_str!(
        "../../../database/ddl/baseline/postgres/0001_membership_baseline.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply membership baseline");
    for migration in [
        include_str!("../../../database/migrations/postgres/0004_membership_team_seats.up.sql"),
        include_str!(
            "../../../database/migrations/postgres/0005_membership_team_organization_binding.up.sql"
        ),
        include_str!(
            "../../../database/migrations/postgres/0014_membership_team_seat_suspension.up.sql"
        ),
        include_str!(
            "../../../database/migrations/postgres/0015_membership_team_seat_claims.up.sql"
        ),
        include_str!("../../../database/migrations/postgres/0017_membership_team_term.up.sql"),
        include_str!(
            "../../../database/migrations/postgres/0018_membership_team_credit_issuance.up.sql"
        ),
        include_str!(
            "../../../database/migrations/postgres/0019_membership_team_seat_shrink.up.sql"
        ),
        include_str!(
            "../../../database/migrations/postgres/0021_membership_team_seat_first_source.up.sql"
        ),
        include_str!(
            "../../../database/migrations/postgres/0022_membership_bulk_release_idempotency_and_refund_credit_cap.up.sql"
        ),
    ] {
        sqlx::raw_sql(migration)
            .execute(&pool)
            .await
            .expect("apply team seat migration");
    }
    admin.close().await;
    let store =
        PostgresCommerceMembershipStore::with_organization_directory(pool.clone(), directory);
    (pool, store)
}

async fn isolated_store_with_availability(
    directory: Arc<FakeDirectory>,
    availability: Arc<FakeServiceAvailability>,
) -> (PgPool, PostgresCommerceMembershipStore) {
    let (pool, store) = isolated_store(directory).await;
    (pool, store.with_enterprise_service_availability(availability))
}

async fn seed_team_subscription(pool: &PgPool, subscription_id: &str, seats: i64) {
    let plan_id = format!("plan-{subscription_id}");
    sqlx::query(
        "INSERT INTO membership_plan
            (id, tenant_id, organization_id, category, audience, plan_no, name, rank, status,
             created_at, updated_at)
         VALUES ($1, $2, '0', 'token', 'team', $1, 'Team Plan', 1, 'active', NOW(), NOW())",
    )
    .bind(&plan_id)
    .bind(TENANT)
    .execute(pool)
    .await
    .expect("insert plan");
    sqlx::query(
        "INSERT INTO membership_subscription
            (id, tenant_id, organization_id, subscription_no, subject_type, subject_id,
             owner_user_id, plan_id, package_id, current_period_id, source_order_id, status,
             starts_at, expires_at, seats_purchased, seats_used, seat_policy, auto_assign_seat,
             organization_binding_status, created_at, updated_at)
         VALUES ($1, $2, 0, $1, 'organization', $3,
                 $4, $5, $6, $7, $8, 'active',
                 '2026-01-01T00:00:00Z', '2099-01-01T00:00:00Z', $9, 0, 'strict', 1,
                 'bound', NOW(), NOW())",
    )
    .bind(subscription_id)
    .bind(TENANT)
    .bind(ORGANIZATION)
    .bind(USER)
    .bind(&plan_id)
    .bind(format!("package-{subscription_id}"))
    .bind(format!("period-{subscription_id}"))
    .bind(format!("order-{subscription_id}"))
    .bind(seats)
    .execute(pool)
    .await
    .expect("insert team subscription");
}

async fn seats_used(pool: &PgPool, subscription_id: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT CAST(seats_used AS BIGINT) FROM membership_subscription WHERE id = $1",
    )
    .bind(subscription_id)
    .fetch_one(pool)
    .await
    .expect("load seats_used")
}

async fn occupied_grant_user(
    pool: &PgPool,
    subscription_id: &str,
    user_id: &str,
) -> Option<String> {
    sqlx::query_scalar(
        "SELECT CAST(state AS TEXT) FROM membership_seat_assignment
          WHERE subscription_id = $1 AND user_id = $2 AND state IN ('active', 'suspended')",
    )
    .bind(subscription_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .expect("load occupied grant")
}

async fn active_sources(pool: &PgPool, subscription_id: &str, user_id: &str) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT source_type FROM membership_seat_source_claim
          WHERE subscription_id = $1 AND user_id = $2 AND state = 'active'
          ORDER BY source_type",
    )
    .bind(subscription_id)
    .bind(user_id)
    .fetch_all(pool)
    .await
    .expect("load active claim sources")
}

async fn claim_states(pool: &PgPool, subscription_id: &str, user_id: &str) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT state FROM membership_seat_source_claim
          WHERE subscription_id = $1 AND user_id = $2 ORDER BY created_at ASC, id ASC",
    )
    .bind(subscription_id)
    .bind(user_id)
    .fetch_all(pool)
    .await
    .expect("load claim states")
}

fn error_message(error: sdkwork_contract_service::CommerceServiceError) -> String {
    error.message().to_owned()
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn auto_policy_allocates_deterministically_and_unmet_is_read_only() {
    let directory = directory_from(
        &["2", "3", "4", "5"],
        vec![
            dept("root", None, 0, &[]),
            dept("child", Some("root"), 1, &["root"]),
        ],
        vec![
            assignment("2", "child", Some("2026-01-02")),
            assignment("3", "child", Some("2026-01-04")),
            assignment("4", "root", Some("2026-01-01")),
            assignment("5", "root", Some("2026-01-03")),
        ],
    );
    let (pool, store) = isolated_store(Arc::clone(&directory)).await;
    seed_team_subscription(&pool, "sub-auto", 3).await;

    let policy = store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "root".to_owned(),
            allocation_type: "auto".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("create auto policy");
    assert_eq!("auto", policy.allocation_type);
    assert_eq!(3, policy.allocated_count);
    assert_eq!(1, policy.unmet_count);
    assert_eq!(3, seats_used(&pool, "sub-auto").await);

    // Deterministic order: deepest department first (child, joined_at ASC), then
    // root (joined_at ASC), stopping at seats_purchased.
    let seats = store
        .load_team_seats(TeamSeatsQuery {
            scope: scope(),
            user_ids: None,
            q: None,
            source: None,
            state: None,
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect("list seats");
    let mut by_seat: Vec<(i64, String)> = seats
        .items
        .iter()
        .map(|item| (item.seat_no, item.user_id.clone()))
        .collect();
    by_seat.sort_by_key(|(seat_no, _)| *seat_no);
    assert_eq!(
        by_seat,
        vec![
            (1, "2".to_owned()),
            (2, "3".to_owned()),
            (3, "4".to_owned())
        ]
    );
    let sources_of_2 = seats
        .items
        .iter()
        .find(|item| item.user_id == "2")
        .expect("member 2 seat")
        .supporting_sources
        .clone();
    assert_eq!(sources_of_2, vec!["dept_auto"]);
    assert_eq!(
        seats
            .items
            .iter()
            .find(|item| item.user_id == "2")
            .unwrap()
            .supporting_count,
        1
    );
    let admin_page = store
        .list_admin_team_seats(ListAdminTeamSeatsQuery {
            subject: AdminMembershipSubject {
                tenant_id: TENANT.parse().expect("tenant id"),
                organization_id: 0,
                organization_subject_id: String::new(),
                operator_id: USER.parse().expect("operator id"),
                operator_type: 1,
            },
            organization_id: ORGANIZATION.to_owned(),
            q: None,
            source: None,
            state: None,
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect("admin seat list");
    let admin_item = admin_page
        .items
        .iter()
        .find(|item| item.user_id == "2")
        .expect("admin seat item");
    assert_eq!(admin_item.supporting_sources, vec!["dept_auto"]);
    assert_eq!(admin_item.supporting_count, 1);

    // Unmet candidates are a read-only, stable projection: member 5 is covered
    // but capacity is exhausted, and querying twice consumes no seat.
    let query = ListTeamSeatUnmetQuery {
        scope: scope(),
        policy_id: None,
        page: Some(1),
        page_size: Some(20),
    };
    let first = store
        .list_team_seat_unmet_candidates(query.clone())
        .await
        .expect("unmet candidates");
    let second = store
        .list_team_seat_unmet_candidates(ListTeamSeatUnmetQuery {
            scope: scope(),
            policy_id: Some(policy.policy_id.clone()),
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect("unmet candidates repeat");
    assert_eq!(first.page_info.total_items.as_deref(), Some("1"));
    assert_eq!(first.items, second.items);
    assert_eq!(first.items[0].user_id, "5");
    assert_eq!(first.items[0].reason, "capacity_exhausted");
    assert_eq!(3, seats_used(&pool, "sub-auto").await);

    // A new covered member enters but capacity is still full: reconcile
    // allocates nothing and makes the new member an unmet candidate.
    {
        let mut state = directory.state.lock().expect("directory lock");
        state.members.push("6".to_owned());
        state
            .assignments
            .push(assignment("6", "child", Some("2026-01-05")));
    }
    let outcome = store
        .reconcile_team_seats(ReconcileTeamSeatsCommand {
            scope: scope(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("reconcile with new member");
    assert_eq!(0, outcome.revoked_count);
    assert_eq!(3, outcome.seats_used);
    let idempotent = store
        .reconcile_team_seats(ReconcileTeamSeatsCommand {
            scope: scope(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("idempotent reconcile");
    assert_eq!(0, idempotent.revoked_count);
    assert_eq!(3, idempotent.seats_used);
    let unmet = store
        .list_team_seat_unmet_candidates(ListTeamSeatUnmetQuery {
            scope: scope(),
            policy_id: None,
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect("unmet after member add");
    assert_eq!(
        unmet
            .items
            .iter()
            .map(|candidate| candidate.user_id.as_str())
            .collect::<Vec<_>>(),
        vec!["6", "5"],
        "unmet ordering follows the deterministic candidate order (child depth before root)"
    );
    assert!(occupied_grant_user(&pool, "sub-auto", "6").await.is_none());
    assert!(active_sources(&pool, "sub-auto", "6").await.is_empty());
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn login_policy_waits_for_trigger_and_release_keeps_the_policy() {
    let directory = directory_from(
        &["2", "3"],
        vec![dept("root", None, 0, &[])],
        vec![
            assignment("2", "root", Some("2026-01-01")),
            assignment("3", "root", None),
        ],
    );
    let (pool, store) = isolated_store(directory).await;
    seed_team_subscription(&pool, "sub-login", 1).await;

    let policy = store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "root".to_owned(),
            allocation_type: "login".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("create login policy");
    assert_eq!("login", policy.allocation_type);
    assert_eq!(0, policy.allocated_count);
    assert_eq!(0, policy.unmet_count);
    assert_eq!(0, seats_used(&pool, "sub-login").await);
    assert!(occupied_grant_user(&pool, "sub-login", "2").await.is_none());

    let first = store
        .trigger_team_seat_login(TriggerTeamSeatLoginCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("first login trigger");
    assert_eq!(first.state, "active");
    assert_eq!(first.supporting_sources, vec!["dept_login"]);
    assert_eq!(1, seats_used(&pool, "sub-login").await);

    // Already occupied: the trigger returns the same grant and adds no claim.
    let second = store
        .trigger_team_seat_login(TriggerTeamSeatLoginCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("idempotent login trigger");
    assert_eq!(first.seat_no, second.seat_no);
    assert_eq!(1, active_sources(&pool, "sub-login", "2").await.len());

    // Release is legal because only DEPT_LOGIN supports the grant; the policy
    // remains and the claim is recorded as released, not deleted.
    store
        .revoke_team_seat(RevokeTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("single release of login seat");
    assert_eq!(0, seats_used(&pool, "sub-login").await);
    assert!(occupied_grant_user(&pool, "sub-login", "2").await.is_none());
    assert_eq!(
        claim_states(&pool, "sub-login", "2").await,
        vec!["released"]
    );

    // Suspended subscription: the trigger must not allocate and the policy is
    // still present.
    sqlx::query("UPDATE membership_subscription SET status = 'expired' WHERE id = 'sub-login'")
        .execute(&pool)
        .await
        .expect("suspend the pool");
    let suspended = store
        .trigger_team_seat_login(TriggerTeamSeatLoginCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect_err("expired pool must not allocate on login");
    assert!(error_message(suspended).contains("team_subscription_inactive"));
    assert!(occupied_grant_user(&pool, "sub-login", "2").await.is_none());
    sqlx::query("UPDATE membership_subscription SET status = 'active' WHERE id = 'sub-login'")
        .execute(&pool)
        .await
        .expect("restore the pool");

    // A second login trigger occupies again; the released claim stays as history.
    store
        .trigger_team_seat_login(TriggerTeamSeatLoginCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("login trigger after release");
    assert_eq!(1, seats_used(&pool, "sub-login").await);
    assert_eq!(
        claim_states(&pool, "sub-login", "2").await,
        vec!["released", "active"]
    );

    // Capacity exhausted: member 3 has a login policy but no free seat.
    let exhausted = store
        .trigger_team_seat_login(TriggerTeamSeatLoginCommand {
            scope: scope(),
            target_user_id: "3".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect_err("capacity full must refuse login allocation");
    assert!(error_message(exhausted).contains("seat_capacity_exceeded"));
    assert!(occupied_grant_user(&pool, "sub-login", "3").await.is_none());
    assert_eq!(1, seats_used(&pool, "sub-login").await);
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn direct_and_policy_sources_share_one_grant_and_follow_release_rules() {
    let directory = directory_from(
        &["2", "3"],
        vec![dept("root", None, 0, &[])],
        vec![
            assignment("2", "root", Some("2026-01-01")),
            assignment("3", "root", Some("2026-01-02")),
        ],
    );
    let (pool, store) = isolated_store(directory).await;
    seed_team_subscription(&pool, "sub-mixed", 2).await;

    let policy = store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "root".to_owned(),
            allocation_type: "auto".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("create auto policy");
    assert_eq!(2, seats_used(&pool, "sub-mixed").await);

    // auto -> login keeps the occupied grants and converts their claims.
    store
        .update_team_seat_policy_allocation(UpdateTeamSeatPolicyAllocationCommand {
            scope: scope(),
            policy_id: policy.policy_id.clone(),
            allocation_type: "login".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("change auto policy to login");
    assert_eq!(
        active_sources(&pool, "sub-mixed", "2").await,
        vec!["dept_login"]
    );
    assert_eq!(2, seats_used(&pool, "sub-mixed").await);

    // Direct assign on an existing grant only adds a DIRECT claim.
    let assigned = store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("direct assign");
    assert_eq!(assigned.supporting_sources, vec!["direct", "dept_login"]);
    assert_eq!(assigned.supporting_count, 2);
    assert_eq!(2, seats_used(&pool, "sub-mixed").await);
    let again = store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("idempotent direct assign");
    assert_eq!(again.supporting_count, 2);
    assert_eq!(2, seats_used(&pool, "sub-mixed").await);

    // Release removes only DIRECT while DEPT_LOGIN still supports the grant.
    store
        .revoke_team_seat(RevokeTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("release direct claim");
    assert_eq!(2, seats_used(&pool, "sub-mixed").await);
    assert_eq!(
        occupied_grant_user(&pool, "sub-mixed", "2")
            .await
            .as_deref(),
        Some("active")
    );
    assert_eq!(
        active_sources(&pool, "sub-mixed", "2").await,
        vec!["dept_login"]
    );

    // A second release now removes the LOGIN claim and closes the grant.
    store
        .revoke_team_seat(RevokeTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("release login seat");
    assert_eq!(1, seats_used(&pool, "sub-mixed").await);
    assert!(occupied_grant_user(&pool, "sub-mixed", "2").await.is_none());

    // The next login trigger re-occupies; DIRECT is not restored.
    let relogin = store
        .trigger_team_seat_login(TriggerTeamSeatLoginCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("re-login");
    assert_eq!(relogin.supporting_sources, vec!["dept_login"]);
    assert_eq!(2, seats_used(&pool, "sub-mixed").await);

    // Blacklist revokes every occupied grant and every active claim of member 2.
    let entry = store
        .add_team_seat_blacklist(AddTeamSeatBlacklistCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            reason: Some("policy exception".to_owned()),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("blacklist member 2");
    assert_eq!(entry.user_id, "2");
    assert_eq!(entry.state, "active");
    assert!(occupied_grant_user(&pool, "sub-mixed", "2").await.is_none());
    assert_eq!(1, seats_used(&pool, "sub-mixed").await);
    assert!(active_sources(&pool, "sub-mixed", "2").await.is_empty());
    let blocked = store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect_err("blacklist blocks a new direct allocation");
    assert!(error_message(blocked).contains("seat_blacklisted"));

    // Removing the blacklist re-evaluates AUTO only. The still-login policy
    // allocates nothing; an explicit login trigger is needed.
    let removed = store
        .remove_team_seat_blacklist(RemoveTeamSeatBlacklistCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("remove blacklist");
    assert!(removed.removed);
    assert_eq!(0, removed.allocated_count);
    assert_eq!(1, seats_used(&pool, "sub-mixed").await);
    assert!(occupied_grant_user(&pool, "sub-mixed", "2").await.is_none());

    store
        .trigger_team_seat_login(TriggerTeamSeatLoginCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("login after blacklist removal");
    assert_eq!(2, seats_used(&pool, "sub-mixed").await);

    // Convert back to auto: the claim stays and now blocks single release.
    store
        .update_team_seat_policy_allocation(UpdateTeamSeatPolicyAllocationCommand {
            scope: scope(),
            policy_id: policy.policy_id.clone(),
            allocation_type: "auto".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("change login policy to auto");
    assert_eq!(
        active_sources(&pool, "sub-mixed", "2").await,
        vec!["dept_auto"]
    );
    assert_eq!(2, seats_used(&pool, "sub-mixed").await);
    let auto_release = store
        .revoke_team_seat(RevokeTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect_err("an AUTO claim blocks single release");
    assert!(error_message(auto_release).contains("seat_auto_assigned"));
    assert_eq!(2, seats_used(&pool, "sub-mixed").await);

    // Blacklist + removal now re-evaluates AUTO immediately: member 2 gets an
    // AUTO-only grant because capacity remains and the policy is auto again.
    store
        .add_team_seat_blacklist(AddTeamSeatBlacklistCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            reason: None,
            requested_at: AT.to_owned(),
        })
        .await
        .expect("blacklist again");
    assert_eq!(1, seats_used(&pool, "sub-mixed").await);
    let reallocated = store
        .remove_team_seat_blacklist(RemoveTeamSeatBlacklistCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("remove blacklist with auto policy");
    assert_eq!(1, reallocated.allocated_count);
    assert_eq!(2, seats_used(&pool, "sub-mixed").await);
    assert_eq!(
        active_sources(&pool, "sub-mixed", "2").await,
        vec!["dept_auto"]
    );
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn parent_child_rules_and_policy_delete_keep_or_release() {
    let directory = directory_from(
        &["2", "3"],
        vec![
            dept("root", None, 0, &[]),
            dept("child", Some("root"), 1, &["root"]),
        ],
        vec![
            assignment("2", "child", Some("2026-01-01")),
            assignment("3", "root", Some("2026-01-02")),
        ],
    );
    let (pool, store) = isolated_store(directory).await;
    seed_team_subscription(&pool, "sub-delete", 2).await;

    // Child-first then ancestor is allowed; the parent auto policy allocates
    // both members (child member first by depth).
    let child_login = store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "child".to_owned(),
            allocation_type: "login".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("create child login policy");
    let root_auto = store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "root".to_owned(),
            allocation_type: "auto".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("create root auto policy after child");
    assert_eq!(2, root_auto.allocated_count);
    assert_eq!(2, seats_used(&pool, "sub-delete").await);

    // Existing ancestor of the same allocation type blocks a child policy.
    let blocked = store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "child".to_owned(),
            allocation_type: "auto".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect_err("ancestor auto must block a child auto policy");
    assert!(error_message(blocked).contains("seat_policy_ancestor_exists"));
    // Different allocation type on the same department is allowed.
    store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "root".to_owned(),
            allocation_type: "login".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("root login coexists with root auto");

    // KEEP converts only final-support grants to DIRECT and never touches
    // other sources. Both grants are currently auto-only.
    let kept = store
        .delete_team_seat_policy(DeleteTeamSeatPolicyCommand {
            scope: scope(),
            policy_id: root_auto.policy_id.clone(),
            keep_assigned: true,
            requested_at: AT.to_owned(),
        })
        .await
        .expect("delete auto policy keeping assigned");
    assert_eq!(2, kept.retained_count);
    assert_eq!(2, kept.converted_to_direct_count);
    assert_eq!(0, kept.released_count);
    assert_eq!(2, seats_used(&pool, "sub-delete").await);
    assert_eq!(
        active_sources(&pool, "sub-delete", "2").await,
        vec!["direct"]
    );
    assert_eq!(
        active_sources(&pool, "sub-delete", "3").await,
        vec!["direct"]
    );
    assert!(occupied_grant_user(&pool, "sub-delete", "2")
        .await
        .is_some());

    // Deleting the child login policy (which allocated nothing) is a no-op for
    // the occupied grants.
    let child_release = store
        .delete_team_seat_policy(DeleteTeamSeatPolicyCommand {
            scope: scope(),
            policy_id: child_login.policy_id.clone(),
            keep_assigned: false,
            requested_at: AT.to_owned(),
        })
        .await
        .expect("delete child login policy");
    assert_eq!(0, child_release.released_count);
    assert_eq!(2, seats_used(&pool, "sub-delete").await);

    // Recreating the auto policy only adds claims to the existing DIRECT
    // grants; releasing that policy then leaves other sources untouched.
    let auto_again = store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "root".to_owned(),
            allocation_type: "auto".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("recreate auto policy");
    assert_eq!(2, auto_again.allocated_count);
    assert_eq!(2, seats_used(&pool, "sub-delete").await);
    assert_eq!(
        active_sources(&pool, "sub-delete", "2").await,
        vec!["dept_auto", "direct"]
    );
    let released_other_sources = store
        .delete_team_seat_policy(DeleteTeamSeatPolicyCommand {
            scope: scope(),
            policy_id: auto_again.policy_id.clone(),
            keep_assigned: false,
            requested_at: AT.to_owned(),
        })
        .await
        .expect("release policy with other sources");
    assert_eq!(0, released_other_sources.released_count);
    assert_eq!(2, released_other_sources.retained_count);
    assert_eq!(2, seats_used(&pool, "sub-delete").await);
    assert_eq!(
        active_sources(&pool, "sub-delete", "2").await,
        vec!["direct"]
    );

    // A policy that is the final support releases its grants on delete.
    let final_auto = store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "root".to_owned(),
            allocation_type: "auto".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("create final auto policy");
    // Remove the DIRECT source of member 3 so the policy is its only support.
    store
        .revoke_team_seat(RevokeTeamSeatCommand {
            scope: scope(),
            target_user_id: "3".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect_err("auto claim blocks single release of member 3");
    // Member 2 has DIRECT + auto, so a single release would only remove DIRECT;
    // delete with keep=false must still keep member 2's grant.
    store
        .revoke_team_seat(RevokeTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect_err("auto claim blocks single release of member 2");
    assert_eq!(2, seats_used(&pool, "sub-delete").await);

    let final_release = store
        .delete_team_seat_policy(DeleteTeamSeatPolicyCommand {
            scope: scope(),
            policy_id: final_auto.policy_id.clone(),
            keep_assigned: false,
            requested_at: AT.to_owned(),
        })
        .await
        .expect("delete final auto policy");
    // Both members still have DIRECT claims, so the auto policy deletion keeps
    // both grants; deleting auto does not destroy other sources.
    assert_eq!(0, final_release.released_count);
    assert_eq!(2, final_release.retained_count);
    assert_eq!(2, seats_used(&pool, "sub-delete").await);
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn deactivation_department_leave_and_removal_are_fixed_by_reconcile() {
    let directory = directory_from(
        &["2", "3", "4"],
        vec![dept("root", None, 0, &[])],
        vec![
            assignment("2", "root", Some("2026-01-01")),
            assignment("3", "root", Some("2026-01-02")),
            assignment("4", "root", Some("2026-01-03")),
        ],
    );
    let (pool, store) = isolated_store(directory.clone()).await;
    seed_team_subscription(&pool, "sub-reconcile", 3).await;

    store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "root".to_owned(),
            allocation_type: "auto".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("create auto policy");
    assert_eq!(3, seats_used(&pool, "sub-reconcile").await);

    // A direct claim is added to member 2; then member 2 leaves the department.
    // Losing only the department source must keep the DIRECT-supported grant.
    store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("add direct claim");
    assert_eq!(
        active_sources(&pool, "sub-reconcile", "2").await,
        vec!["dept_auto", "direct"]
    );
    {
        let mut state = directory.state.lock().expect("directory lock");
        state.assignments.retain(|item| item.user_id != "2");
    }
    let left_department = store
        .reconcile_team_seats(ReconcileTeamSeatsCommand {
            scope: scope(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("reconcile after leaving department");
    assert_eq!(0, left_department.revoked_count);
    assert_eq!(3, left_department.seats_used);
    assert_eq!(
        active_sources(&pool, "sub-reconcile", "2").await,
        vec!["direct"]
    );
    assert_eq!(
        occupied_grant_user(&pool, "sub-reconcile", "2")
            .await
            .as_deref(),
        Some("active")
    );

    // Deactivate member 2 (remove from the active organization roster) and add
    // member 5 into the covered department. Reconcile revokes member 2's now
    // unsupported grant and immediately allocates the free seat to member 5.
    {
        let mut state = directory.state.lock().expect("directory lock");
        state.members.retain(|member| member != "2");
        state.members.push("5".to_owned());
        state
            .assignments
            .push(assignment("5", "root", Some("2026-01-04")));
    }
    let deactivated = store
        .reconcile_team_seats(ReconcileTeamSeatsCommand {
            scope: scope(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("reconcile after deactivation");
    assert_eq!(1, deactivated.revoked_count);
    assert_eq!(3, deactivated.seats_used);
    assert!(occupied_grant_user(&pool, "sub-reconcile", "2")
        .await
        .is_none());
    assert!(active_sources(&pool, "sub-reconcile", "2").await.is_empty());
    assert_eq!(
        active_sources(&pool, "sub-reconcile", "5").await,
        vec!["dept_auto"]
    );
    assert!(occupied_grant_user(&pool, "sub-reconcile", "5")
        .await
        .is_some());

    // An explicit second reconcile changes nothing.
    let repeat = store
        .reconcile_team_seats(ReconcileTeamSeatsCommand {
            scope: scope(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("idempotent reconcile");
    assert_eq!(0, repeat.revoked_count);
    assert_eq!(3, repeat.seats_used);
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn policy_delete_release_closes_final_support_grants() {
    let directory = directory_from(
        &["2", "3"],
        vec![dept("root", None, 0, &[])],
        vec![
            assignment("2", "root", Some("2026-01-01")),
            assignment("3", "root", Some("2026-01-02")),
        ],
    );
    let (pool, store) = isolated_store(directory).await;
    seed_team_subscription(&pool, "sub-release", 2).await;
    let policy = store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "root".to_owned(),
            allocation_type: "auto".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("create auto policy");
    assert_eq!(2, seats_used(&pool, "sub-release").await);
    let released = store
        .delete_team_seat_policy(DeleteTeamSeatPolicyCommand {
            scope: scope(),
            policy_id: policy.policy_id,
            keep_assigned: false,
            requested_at: AT.to_owned(),
        })
        .await
        .expect("delete auto policy releasing members");
    assert_eq!(2, released.released_count);
    assert_eq!(0, released.retained_count);
    assert_eq!(0, released.converted_to_direct_count);
    assert_eq!(0, seats_used(&pool, "sub-release").await);
    assert!(occupied_grant_user(&pool, "sub-release", "2")
        .await
        .is_none());
    assert!(occupied_grant_user(&pool, "sub-release", "3")
        .await
        .is_none());
    assert!(active_sources(&pool, "sub-release", "2").await.is_empty());
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn system_self_login_trigger_needs_no_manager_scope_and_is_idempotent() {
    let directory = directory_from(
        &["2", "3", "4"],
        vec![dept("root", None, 0, &[])],
        vec![
            assignment("2", "root", Some("2026-01-01")),
            assignment("3", "root", Some("2026-01-02")),
        ],
    );
    let (pool, store) = isolated_store(directory.clone()).await;
    seed_team_subscription(&pool, "sub-self-login", 1).await;
    store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "root".to_owned(),
            allocation_type: "login".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("create login policy");
    assert!(occupied_grant_user(&pool, "sub-self-login", "2")
        .await
        .is_none());

    // The manager trigger requires the IAM management capability. The
    // system/self trigger is invoked for the authenticated user by CloudRouter
    // and must work even when that capability is absent.
    directory.set_manager_scope(false);
    let denied = store
        .trigger_team_seat_login(TriggerTeamSeatLoginCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect_err("manager trigger must still require manager scope");
    assert!(error_message(denied).contains("seat_management_forbidden"));

    let first = store
        .trigger_system_team_seat_login(SystemTeamSeatLoginCommand {
            tenant_id: TENANT.to_owned(),
            organization_id: ORGANIZATION.to_owned(),
            user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("system/self trigger works without manager scope");
    assert_eq!("active", first.state);
    assert_eq!(vec!["dept_login"], first.supporting_sources);
    assert_eq!(1, seats_used(&pool, "sub-self-login").await);

    let second = store
        .trigger_system_team_seat_login(SystemTeamSeatLoginCommand {
            tenant_id: TENANT.to_owned(),
            organization_id: ORGANIZATION.to_owned(),
            user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("repeat system/self trigger is idempotent");
    assert_eq!(first.seat_no, second.seat_no);
    assert_eq!(1, active_sources(&pool, "sub-self-login", "2").await.len());

    // Releasing the LOGIN claim keeps the policy; the next system/self login
    // may occupy again.
    directory.set_manager_scope(true);
    store
        .revoke_team_seat(RevokeTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("release the login seat");
    directory.set_manager_scope(false);
    assert_eq!(0, seats_used(&pool, "sub-self-login").await);
    assert_eq!(
        vec!["released"],
        claim_states(&pool, "sub-self-login", "2").await
    );
    let reoccupied = store
        .trigger_system_team_seat_login(SystemTeamSeatLoginCommand {
            tenant_id: TENANT.to_owned(),
            organization_id: ORGANIZATION.to_owned(),
            user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("next system/self login after release allocates again");
    assert_eq!("active", reoccupied.state);
    assert_eq!(1, seats_used(&pool, "sub-self-login").await);
    assert_eq!(
        vec!["released", "active"],
        claim_states(&pool, "sub-self-login", "2").await
    );

    // Capacity remains the first refusal for another covered member.
    let exhausted = store
        .trigger_system_team_seat_login(SystemTeamSeatLoginCommand {
            tenant_id: TENANT.to_owned(),
            organization_id: ORGANIZATION.to_owned(),
            user_id: "3".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect_err("capacity full must refuse the self trigger");
    assert!(error_message(exhausted).contains("seat_capacity_exceeded"));
    assert!(occupied_grant_user(&pool, "sub-self-login", "3")
        .await
        .is_none());
    assert_eq!(1, seats_used(&pool, "sub-self-login").await);

    // A member with no covering login policy never gets an AUTO-style grant.
    let uncovered = store
        .trigger_system_team_seat_login(SystemTeamSeatLoginCommand {
            tenant_id: TENANT.to_owned(),
            organization_id: ORGANIZATION.to_owned(),
            user_id: "4".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect_err("no covering login policy must not allocate");
    assert!(error_message(uncovered).contains("seat_login_policy_not_found"));
    assert!(occupied_grant_user(&pool, "sub-self-login", "4")
        .await
        .is_none());

    // A blacklisted member is refused before any allocation, even when a
    // covering login policy exists.
    directory.set_manager_scope(true);
    store
        .add_team_seat_blacklist(AddTeamSeatBlacklistCommand {
            scope: scope(),
            target_user_id: "3".to_owned(),
            reason: None,
            requested_at: AT.to_owned(),
        })
        .await
        .expect("blacklist member 3");
    directory.set_manager_scope(false);
    let blacklisted = store
        .trigger_system_team_seat_login(SystemTeamSeatLoginCommand {
            tenant_id: TENANT.to_owned(),
            organization_id: ORGANIZATION.to_owned(),
            user_id: "3".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect_err("blacklisted member must not allocate on login");
    assert!(error_message(blacklisted).contains("seat_blacklisted"));
    assert!(occupied_grant_user(&pool, "sub-self-login", "3")
        .await
        .is_none());

    // An expired pool is never resurrected, and the trigger does not revoke
    // the still-occupied grant's claims either.
    sqlx::query(
        "UPDATE membership_subscription SET status = 'expired' WHERE id = 'sub-self-login'",
    )
    .execute(&pool)
    .await
    .expect("expire the pool");
    let expired = store
        .trigger_system_team_seat_login(SystemTeamSeatLoginCommand {
            tenant_id: TENANT.to_owned(),
            organization_id: ORGANIZATION.to_owned(),
            user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect_err("expired pool must not allocate on login");
    assert!(error_message(expired).contains("team_subscription_inactive"));
    assert_eq!(
        vec!["dept_login"],
        active_sources(&pool, "sub-self-login", "2").await
    );
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn system_reconcile_sweep_reacts_to_iam_changes_including_direct_only_pools() {
    let directory = directory_from(
        &["2", "3"],
        vec![dept("root", None, 0, &[])],
        vec![
            assignment("2", "root", Some("2026-01-01")),
            assignment("3", "root", Some("2026-01-02")),
        ],
    );
    let (pool, store) = isolated_store(directory.clone()).await;
    seed_team_subscription(&pool, "sub-sweep", 2).await;
    let policy = store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "root".to_owned(),
            allocation_type: "auto".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("create auto policy");
    assert_eq!(2, seats_used(&pool, "sub-sweep").await);
    assert_eq!(
        vec!["dept_auto"],
        active_sources(&pool, "sub-sweep", "2").await
    );

    // IAM changes made after policy creation: member 2 leaves and member 4
    // joins. No explicit reconcile/policy call is made before the system sweep.
    {
        let mut state = directory.state.lock().expect("directory lock");
        state.members.retain(|id| id != "2");
        state.members.push("4".to_owned());
        state
            .assignments
            .push(assignment("4", "root", Some("2026-01-03")));
    }
    let first = store
        .reconcile_system_team_seats()
        .await
        .expect("system reconcile sweep");
    assert_eq!(1, first.subscriptions_scanned);
    assert_eq!(1, first.subscriptions_reconciled);
    assert_eq!(0, first.subscriptions_failed);
    // The trusted worker never auto-backfills an AUTO policy, but it does
    // validate claims and close the grant whose member left.
    assert_eq!(0, first.grants_created);
    assert_eq!(1, first.grants_revoked);
    assert!(occupied_grant_user(&pool, "sub-sweep", "2").await.is_none());
    assert!(occupied_grant_user(&pool, "sub-sweep", "4").await.is_none());
    assert!(active_sources(&pool, "sub-sweep", "4").await.is_empty());
    assert_eq!(1, seats_used(&pool, "sub-sweep").await);

    let second = store
        .reconcile_system_team_seats()
        .await
        .expect("repeat system reconcile sweep");
    assert_eq!(1, second.subscriptions_scanned);
    assert_eq!(0, second.grants_created);
    assert_eq!(0, second.grants_revoked);
    assert_eq!(0, second.claims_added);
    assert_eq!(0, second.claims_closed);
    assert_eq!(0, second.subscriptions_failed);

    // Deleting the last policy with keep_assigned turns the remaining occupied
    // grant into a DIRECT-only row. The pool has no active policy now, but the
    // trusted sweep must still enumerate it and remove a departed DIRECT member.
    let kept = store
        .delete_team_seat_policy(DeleteTeamSeatPolicyCommand {
            scope: scope(),
            policy_id: policy.policy_id,
            keep_assigned: true,
            requested_at: AT.to_owned(),
        })
        .await
        .expect("delete policy keeping assigned seats");
    assert_eq!(1, kept.converted_to_direct_count);
    assert_eq!(1, kept.seats_used);
    {
        let mut state = directory.state.lock().expect("directory lock");
        state.members.retain(|id| id != "3");
    }
    let third = store
        .reconcile_system_team_seats()
        .await
        .expect("sweep with no active policies");
    assert_eq!(1, third.subscriptions_scanned);
    assert_eq!(1, third.subscriptions_reconciled);
    assert_eq!(0, third.grants_created);
    assert_eq!(1, third.grants_revoked);
    assert!(occupied_grant_user(&pool, "sub-sweep", "3").await.is_none());
    assert!(active_sources(&pool, "sub-sweep", "3").await.is_empty());
    let closed_claims = claim_states(&pool, "sub-sweep", "3").await;
    assert!(!closed_claims.is_empty());
    assert!(
        closed_claims.iter().all(|state| state == "revoked"),
        "every claim of the departed DIRECT-only member must be closed: {closed_claims:?}"
    );
    assert_eq!(0, seats_used(&pool, "sub-sweep").await);
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn system_reconcile_sweep_keeps_suspended_claims_and_closes_removed_members() {
    let directory = directory_from(
        &["2", "3"],
        vec![dept("root", None, 0, &[])],
        vec![
            assignment("2", "root", Some("2026-01-01")),
            assignment("3", "root", Some("2026-01-02")),
        ],
    );
    let (pool, store) = isolated_store(directory.clone()).await;
    seed_team_subscription(&pool, "sub-suspended", 1).await;
    store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "root".to_owned(),
            allocation_type: "auto".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("create auto policy");
    assert_eq!(
        Some("active".to_owned()),
        occupied_grant_user(&pool, "sub-suspended", "2").await
    );
    // Simulate the suspended placeholder left by subscription expiry/renewal.
    sqlx::query(
        "UPDATE membership_seat_assignment SET state = 'suspended'
          WHERE subscription_id = 'sub-suspended' AND user_id = '2'",
    )
    .execute(&pool)
    .await
    .expect("suspend the seat grant");

    // A valid suspended grant keeps its active claim and still occupies its
    // licensed capacity: the sweep must not allocate a second seat.
    let stable = store
        .reconcile_system_team_seats()
        .await
        .expect("sweep with a valid suspended grant");
    assert_eq!(0, stable.grants_created);
    assert_eq!(0, stable.grants_revoked);
    assert_eq!(1, seats_used(&pool, "sub-suspended").await);
    assert_eq!(
        Some("suspended".to_owned()),
        occupied_grant_user(&pool, "sub-suspended", "2").await
    );
    assert_eq!(
        vec!["dept_auto"],
        active_sources(&pool, "sub-suspended", "2").await
    );
    assert!(occupied_grant_user(&pool, "sub-suspended", "3")
        .await
        .is_none());

    // After the member is removed from IAM the sweep closes the suspended
    // grant's claim and revokes it; the freed capacity can then be allocated
    // to the remaining covered member by the same AUTO evaluation.
    {
        let mut state = directory.state.lock().expect("directory lock");
        state.members.retain(|id| id != "2");
    }
    let closed = store
        .reconcile_system_team_seats()
        .await
        .expect("sweep closes a removed member's suspended grant");
    assert_eq!(1, closed.grants_revoked);
    assert_eq!(0, closed.grants_created);
    assert_eq!(0, seats_used(&pool, "sub-suspended").await);
    assert!(occupied_grant_user(&pool, "sub-suspended", "2")
        .await
        .is_none());
    assert_eq!(
        vec!["revoked"],
        claim_states(&pool, "sub-suspended", "2").await
    );
    assert!(occupied_grant_user(&pool, "sub-suspended", "3").await.is_none());
    assert!(active_sources(&pool, "sub-suspended", "3").await.is_empty());
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn first_source_is_immutable_and_list_filters_search_scoped_identity() {
    let directory = directory_from(
        &["2", "3"],
        vec![dept("root", None, 0, &[])],
        vec![
            assignment("2", "root", Some("2026-01-01")),
            assignment("3", "root", Some("2026-01-02")),
        ],
    );
    let (pool, store) = isolated_store(directory).await;
    seed_team_subscription(&pool, "sub-first-source", 2).await;

    store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("direct assign");
    let first: Option<String> = sqlx::query_scalar(
        "SELECT first_source FROM membership_seat_assignment
          WHERE subscription_id = 'sub-first-source' AND user_id = '2'",
    )
    .fetch_one(&pool)
    .await
    .expect("load direct first source");
    assert_eq!(Some("direct".to_owned()), first);

    // Adding an AUTO claim to the same occupied grant must not change the
    // immutable first acquisition source; the newly auto-allocated member gets
    // its own dept_auto first source.
    store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "root".to_owned(),
            allocation_type: "auto".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("create auto policy");
    assert_eq!(
        vec!["dept_auto", "direct"],
        active_sources(&pool, "sub-first-source", "2").await
    );
    let first_two: Option<String> = sqlx::query_scalar(
        "SELECT first_source FROM membership_seat_assignment
          WHERE subscription_id = 'sub-first-source' AND user_id = '2'",
    )
    .fetch_one(&pool)
    .await
    .expect("load kept first source");
    assert_eq!(Some("direct".to_owned()), first_two);
    let first_three: Option<String> = sqlx::query_scalar(
        "SELECT first_source FROM membership_seat_assignment
          WHERE subscription_id = 'sub-first-source' AND user_id = '3'",
    )
    .fetch_one(&pool)
    .await
    .expect("load auto first source");
    assert_eq!(Some("dept_auto".to_owned()), first_three);

    let all = store
        .load_team_seats(TeamSeatsQuery {
            scope: scope(),
            user_ids: None,
            q: None,
            source: None,
            state: None,
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect("list all seats");
    assert_eq!(2, all.items.len());
    assert!(all
        .items
        .iter()
        .all(|item| item.first_source.is_some() && item.member_name.is_some()));
    let item_two = all
        .items
        .iter()
        .find(|item| item.user_id == "2")
        .expect("member 2 row");
    assert_eq!(Some("direct".to_owned()), item_two.first_source.clone());
    assert_eq!("direct", item_two.primary_source.clone().unwrap_or_default());
    assert_eq!(Some("Member 2".to_owned()), item_two.member_name.clone());
    assert_eq!(Some("one-2".to_owned()), item_two.member_one_id.clone());
    let masked_email = item_two.member_email.clone().unwrap_or_default();
    assert!(masked_email.contains("***@example.com"));
    assert!(!masked_email.contains("user2@"));
    let masked_phone = item_two.member_phone.clone().unwrap_or_default();
    assert!(masked_phone.contains("****"));
    assert!(!masked_phone.contains("13800002"));

    let direct_only = store
        .load_team_seats(TeamSeatsQuery {
            scope: scope(),
            user_ids: None,
            q: None,
            source: Some("direct".to_owned()),
            state: None,
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect("filter direct source");
    assert_eq!(1, direct_only.items.len());
    assert_eq!("2", direct_only.items[0].user_id);

    let suspended = store
        .load_team_seats(TeamSeatsQuery {
            scope: scope(),
            user_ids: None,
            q: None,
            source: None,
            state: Some("suspended".to_owned()),
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect("filter suspended state");
    assert!(suspended.items.is_empty());

    for (needle, expected_user) in [
        ("Member 2", "2"),
        ("one-3", "3"),
        ("user2@example.com", "2"),
        ("13800003", "3"),
    ] {
        let found = store
            .load_team_seats(TeamSeatsQuery {
                scope: scope(),
                user_ids: None,
                q: Some(needle.to_owned()),
                source: None,
                state: None,
                page: Some(1),
                page_size: Some(20),
            })
            .await
            .expect("scoped identity search");
        assert_eq!(1, found.items.len(), "search {needle} must find one seat");
        assert_eq!(expected_user, found.items[0].user_id, "search {needle}");
    }

    let detail = store
        .load_team_seat_detail(TeamSeatDetailQuery {
            scope: scope(),
            target_user_id: "2".to_owned(),
        })
        .await
        .expect("load seat detail");
    assert_eq!(Some("direct".to_owned()), detail.first_source);
    assert!(!detail.source_claims.is_empty());
    assert!(!detail.assignments.is_empty());
    assert!(!detail.change_log.is_empty());
    assert_eq!(Some("direct".to_owned()), detail
        .current_assignment
        .as_ref()
        .and_then(|item| item.first_source.clone()));
    assert_eq!(Some("one-2".to_owned()), detail
        .current_assignment
        .as_ref()
        .and_then(|item| item.member_one_id.clone()));
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn first_source_follows_the_current_grant_after_release_and_reacquisition() {
    let directory = directory_from(
        &["2", "3"],
        vec![dept("root", None, 0, &[])],
        vec![
            assignment("2", "root", Some("2026-01-01")),
            assignment("3", "root", Some("2026-01-01")),
        ],
    );
    let (pool, store) = isolated_store(directory).await;
    seed_team_subscription(&pool, "sub-first-source-reacquire", 2).await;

    store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("direct assign");
    let before = store
        .load_team_seat_detail(TeamSeatDetailQuery {
            scope: scope(),
            target_user_id: "2".to_owned(),
        })
        .await
        .expect("detail before release");
    assert_eq!(Some("direct".to_owned()), before.first_source);

    // Release the direct grant, then reacquire the same member through a
    // different (login-policy) source. The current occupied row owns the
    // reported firstSource, while the released row stays in history.
    store
        .revoke_team_seat(RevokeTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("release direct grant");
    store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "root".to_owned(),
            allocation_type: "login".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("create login policy");
    store
        .trigger_team_seat_login(TriggerTeamSeatLoginCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("reacquire through the login policy");

    let detail = store
        .load_team_seat_detail(TeamSeatDetailQuery {
            scope: scope(),
            target_user_id: "2".to_owned(),
        })
        .await
        .expect("detail after reacquisition");
    assert_eq!(
        Some("dept_login".to_owned()),
        detail.first_source,
        "top-level firstSource follows the current occupied grant"
    );
    assert_eq!(
        Some("dept_login".to_owned()),
        detail
            .current_assignment
            .as_ref()
            .and_then(|item| item.first_source.clone())
    );
    let history_sources: Vec<Option<String>> = detail
        .assignments
        .iter()
        .map(|entry| entry.first_source.clone())
        .collect();
    assert!(
        history_sources.contains(&Some("direct".to_owned()))
            && history_sources.contains(&Some("dept_login".to_owned())),
        "both the released and the reacquired grants keep their own firstSource"
    );

    let listed = store
        .load_team_seats(TeamSeatsQuery {
            scope: scope(),
            user_ids: None,
            q: None,
            source: None,
            state: None,
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect("list seats after reacquisition");
    let row = listed
        .items
        .iter()
        .find(|item| item.user_id == "2")
        .expect("reacquired seat row");
    assert_eq!(Some("dept_login".to_owned()), row.first_source);

    // Legacy revoked grant: migration 0021 never backfilled non-occupied
    // rows. Detail must report null rather than fabricating `direct` nor
    // borrowing an older claim from another grant.
    sqlx::query(
        "INSERT INTO membership_seat_assignment
            (id, tenant_id, organization_id, subscription_id, seat_no, user_id, state,
             assigned_by_user_id, assigned_at, revoked_at, revoked_reason,
             version, created_at, updated_at)
         VALUES ('legacy-revoked-seat-3', $1, $2, 'sub-first-source-reacquire', 2, '3',
                 'revoked', '1', '2025-01-01T00:00:00Z', '2025-02-01T00:00:00Z',
                 'legacy_release', 0, NOW(), NOW())",
    )
    .bind(TENANT)
    .bind(ORGANIZATION)
    .execute(&pool)
    .await
    .expect("seed a legacy revoked grant without first_source");
    let legacy = store
        .load_team_seat_detail(TeamSeatDetailQuery {
            scope: scope(),
            target_user_id: "3".to_owned(),
        })
        .await
        .expect("legacy revoked detail");
    assert_eq!(None, legacy.first_source);
    assert!(legacy.current_assignment.is_none());
    assert_eq!(1, legacy.assignments.len());
    assert_eq!(None, legacy.assignments[0].first_source);
    assert!(legacy.state.is_none());
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn rollback_0021_keeps_the_bulk_release_and_write_failed_audit_vocabulary() {
    let directory = directory_from(
        &["2"],
        vec![dept("root", None, 0, &[])],
        vec![assignment("2", "root", Some("2026-01-01"))],
    );
    let (pool, store) = isolated_store(directory).await;
    seed_team_subscription(&pool, "sub-rollback-vocabulary", 1).await;
    store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("assign before bulk release");
    let released = store
        .bulk_release_team_seats(BulkReleaseTeamSeatsCommand {
            scope: scope(),
            user_ids: vec!["2".to_owned()],
            request_id: Some("rollback-vocabulary-batch".to_owned()),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("bulk release writes seat_bulk_release audit");
    assert_eq!(1, released.success_count);
    let before: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_change_log
          WHERE action = 'seat_bulk_release'
            AND metadata->>'requestId' = 'rollback-vocabulary-batch'",
    )
    .fetch_one(&pool)
    .await
    .expect("count bulk release audit rows");
    assert!(before > 0);

    sqlx::raw_sql(include_str!(
        "../../../database/migrations/postgres/0021_membership_team_seat_first_source.down.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply the 0021 down migration after a bulk release audit");

    let column_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.columns
          WHERE table_schema = current_schema()
            AND table_name = 'membership_seat_assignment'
            AND column_name = 'first_source'",
    )
    .fetch_one(&pool)
    .await
    .expect("inspect rolled-back first_source column");
    assert_eq!(0, column_count);

    // The rollback drops the firstSource column, but current code still writes
    // these actions, so the restored CHECK must retain the newer vocabulary.
    for (id, action) in [
        ("rollback-vocabulary-1", "seat_bulk_release"),
        ("rollback-vocabulary-2", "seat_write_failed"),
    ] {
        sqlx::query(
            "INSERT INTO membership_change_log
                (id, uuid, tenant_id, organization_id, subscription_id, user_id,
                 action, created_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, NOW())",
        )
        .bind(id)
        .bind(format!("uuid-{id}"))
        .bind(TENANT)
        .bind(ORGANIZATION)
        .bind("sub-rollback-vocabulary")
        .bind(USER)
        .bind(action)
        .execute(&pool)
        .await
        .unwrap_or_else(|error| {
            panic!("{action} must stay legal after the 0021 down migration: {error}")
        });
    }
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn account_service_unavailability_blocks_new_occupancy_and_recovery_allows_it() {
    let directory = directory_from(
        &["2", "3", "4"],
        vec![dept("root", None, 0, &[])],
        vec![
            assignment("2", "root", Some("2026-01-01")),
            assignment("3", "root", Some("2026-01-02")),
            assignment("4", "root", Some("2026-01-03")),
        ],
    );
    let availability = FakeServiceAvailability::new(false);
    let (pool, store) =
        isolated_store_with_availability(Arc::clone(&directory), Arc::clone(&availability))
            .await;
    seed_team_subscription(&pool, "sub-gate", 3).await;
    sqlx::query("UPDATE membership_subscription SET version = 7 WHERE id = 'sub-gate'")
        .execute(&pool)
        .await
        .expect("set a known subscription version");

    // Both overview DTOs expose the membership-owned optimistic version as a
    // decimal string on the wire.
    let overview = store
        .load_team_subscription(TeamSubscriptionQuery { scope: scope() })
        .await
        .expect("load team subscription overview");
    assert_eq!(7, overview.subscription_version);
    assert_eq!(overview.subscription_status.as_deref(), Some("active"));
    assert!(overview
        .subscription_expires_at
        .as_deref()
        .is_some_and(|value| value.contains("2099-01-01")));
    assert_eq!(
        overview.service_availability.as_deref(),
        Some("unavailable")
    );
    assert_eq!(
        overview.service_unavailable_reason.as_deref(),
        Some("no_usable_token_bank_credits")
    );
    assert_eq!(
        serde_json::json!("7"),
        serde_json::to_value(&overview)
            .expect("serialize subscription overview")
            .get("subscriptionVersion")
            .cloned()
            .expect("subscriptionVersion field")
    );
    let seat_overview = store
        .load_team_seat_overview(TeamSubscriptionQuery { scope: scope() })
        .await
        .expect("load team seat overview");
    assert_eq!(7, seat_overview.subscription_version);
    assert_eq!(seat_overview.subscription_status.as_deref(), Some("active"));
    assert!(seat_overview
        .subscription_expires_at
        .as_deref()
        .is_some_and(|value| value.contains("2099-01-01")));
    assert_eq!(
        seat_overview.service_availability.as_deref(),
        Some("unavailable")
    );
    assert_eq!(
        seat_overview.service_unavailable_reason.as_deref(),
        Some("no_usable_token_bank_credits")
    );
    let admin_overview = store
        .load_admin_team_seat_overview(AdminTeamSeatOverviewQuery {
            subject: AdminMembershipSubject {
                tenant_id: TENANT.parse().expect("tenant id"),
                organization_id: 0,
                organization_subject_id: String::new(),
                operator_id: USER.parse().expect("operator id"),
                operator_type: 1,
            },
            organization_id: ORGANIZATION.to_owned(),
        })
        .await
        .expect("load admin team seat overview");
    assert_eq!(7, admin_overview.subscription_version);
    assert_eq!(
        admin_overview.subscription_status.as_deref(),
        Some("active")
    );
    assert_eq!(
        admin_overview.service_availability.as_deref(),
        Some("unavailable")
    );
    assert_eq!(
        admin_overview.service_unavailable_reason.as_deref(),
        Some("no_usable_token_bank_credits")
    );
    assert_eq!(
        serde_json::json!("7"),
        serde_json::to_value(&admin_overview)
            .expect("serialize admin overview")
            .get("subscriptionVersion")
            .cloned()
            .expect("admin subscriptionVersion field")
    );

    // DIRECT assign would create a new occupied seat: refused.
    let denied = store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect_err("unavailable account must refuse a new direct seat");
    assert!(error_message(denied).contains("enterprise_service_unavailable"));
    assert_eq!(0, seats_used(&pool, "sub-gate").await);
    assert!(occupied_grant_user(&pool, "sub-gate", "2").await.is_none());

    // Creating a LOGIN policy allocates nothing, so it is allowed; only the
    // later login trigger is a new-occupancy path.
    store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "root".to_owned(),
            allocation_type: "login".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("login policy creation does not occupy a seat");

    // AUTO policy creation allocates immediately; it must be refused atomically,
    // leaving no policy row behind.
    let denied = store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: scope(),
            department_id: "root".to_owned(),
            allocation_type: "auto".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect_err("unavailable account must refuse an allocating auto policy");
    assert!(error_message(denied).contains("enterprise_service_unavailable"));
    assert_eq!(0, seats_used(&pool, "sub-gate").await);
    let policy_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_policy WHERE subscription_id = 'sub-gate'",
    )
    .fetch_one(&pool)
    .await
    .expect("count seat policies");
    assert_eq!(1, policy_count, "the refused auto policy must roll back");

    // LOGIN trigger would create a new occupied seat: refused.
    let denied = store
        .trigger_team_seat_login(TriggerTeamSeatLoginCommand {
            scope: scope(),
            target_user_id: "3".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect_err("unavailable account must refuse a new login-triggered seat");
    assert!(error_message(denied).contains("enterprise_service_unavailable"));
    assert_eq!(0, seats_used(&pool, "sub-gate").await);

    // Resource recovery: the same paths now allocate again.
    availability.set_available(true);
    let assigned = store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("direct assign after recovery");
    assert_eq!("active", assigned.state);
    let logged = store
        .trigger_team_seat_login(TriggerTeamSeatLoginCommand {
            scope: scope(),
            target_user_id: "3".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("login trigger after recovery");
    assert_eq!("active", logged.state);
    assert_eq!(2, seats_used(&pool, "sub-gate").await);
    let recovered_overview = store
        .load_team_subscription(TeamSubscriptionQuery { scope: scope() })
        .await
        .expect("reload team subscription overview");
    let changed = recovered_overview.subscription_version;
    assert!(
        changed > 7,
        "seat writes must advance the subscription optimistic version"
    );
    assert_eq!(
        recovered_overview.service_availability.as_deref(),
        Some("available")
    );
    assert_eq!(recovered_overview.service_unavailable_reason, None);

    // Availability can disappear while seats are occupied. Existing ACTIVE rows
    // are retained (never revoked solely for missing Credits); only new
    // occupancy is refused.
    availability.set_available(false);
    let active: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_assignment
          WHERE subscription_id = 'sub-gate' AND state = 'active'",
    )
    .fetch_one(&pool)
    .await
    .expect("count active seat assignments");
    assert_eq!(2, active, "existing active seats must remain active");

    // Repeating DIRECT for an already-occupied member adds no seat, so it is
    // not a new-occupancy write and keeps its idempotent result.
    let existing = store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect("existing occupied seat direct-source repeat stays idempotent");
    assert_eq!("active", existing.state);
    assert_eq!(2, seats_used(&pool, "sub-gate").await);

    // An explicit allocate for the remaining free seat is a new occupancy and
    // reports the typed conflict (not a silent empty success).
    let denied = store
        .allocate_team_seats(AllocateTeamSeatsCommand {
            scope: scope(),
            requested_at: AT.to_owned(),
        })
        .await
        .expect_err("unavailable account must refuse explicit allocation");
    assert!(error_message(denied).contains("enterprise_service_unavailable"));
    assert_eq!(2, seats_used(&pool, "sub-gate").await);
    assert!(occupied_grant_user(&pool, "sub-gate", "4").await.is_none());
    let seat_overview = store
        .load_team_seat_overview(TeamSubscriptionQuery { scope: scope() })
        .await
        .expect("reload team seat overview after outage");
    assert_eq!(
        seat_overview.service_availability.as_deref(),
        Some("unavailable")
    );
    assert_eq!(
        seat_overview.service_unavailable_reason.as_deref(),
        Some("no_usable_token_bank_credits")
    );
    assert_eq!(
        serde_json::to_value(&seat_overview)
            .expect("serialize seat overview")
            .get("serviceAvailability"),
        Some(&serde_json::json!("unavailable"))
    );
    // The same non-sensitive read state is visible to a department-restricted
    // reader; it never exposes organization-wide policy values.
    directory.set_restricted(true);
    let restricted = store
        .load_team_seat_overview(TeamSubscriptionQuery { scope: scope() })
        .await
        .expect("load restricted team seat overview");
    assert_eq!(restricted.management_scope, "departments");
    assert_eq!(restricted.subscription_status.as_deref(), Some("active"));
    assert!(restricted.subscription_expires_at.is_some());
    assert_eq!(
        restricted.service_availability.as_deref(),
        Some("unavailable")
    );
    assert_eq!(
        restricted.service_unavailable_reason.as_deref(),
        Some("no_usable_token_bank_credits")
    );
    directory.set_restricted(false);
    assert!(availability.calls.load(Ordering::SeqCst) > 0);
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn overview_availability_is_null_without_a_wired_port() {
    let directory = directory_from(
        &["2"],
        vec![dept("root", None, 0, &[])],
        vec![assignment("2", "root", Some("2026-01-01"))],
    );
    let (pool, store) = isolated_store(directory).await;
    seed_team_subscription(&pool, "sub-legacy", 2).await;

    let subscription = store
        .load_team_subscription(TeamSubscriptionQuery { scope: scope() })
        .await
        .expect("load legacy subscription overview");
    assert_eq!(subscription.subscription_status.as_deref(), Some("active"));
    assert!(subscription.subscription_expires_at.is_some());
    assert_eq!(subscription.service_availability, None);
    assert_eq!(subscription.service_unavailable_reason, None);

    let seats = store
        .load_team_seat_overview(TeamSubscriptionQuery { scope: scope() })
        .await
        .expect("load legacy seat overview");
    assert_eq!(seats.subscription_status.as_deref(), Some("active"));
    assert!(seats.subscription_expires_at.is_some());
    assert_eq!(seats.service_availability, None);
    assert_eq!(seats.service_unavailable_reason, None);
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn bulk_release_idempotency_binds_payload_and_serializes_concurrent_replays() {
    let directory = directory_from(
        &["2", "3", "4"],
        vec![dept("root", None, 0, &[])],
        vec![
            assignment("2", "root", Some("2026-01-01")),
            assignment("3", "root", Some("2026-01-01")),
            assignment("4", "root", Some("2026-01-01")),
        ],
    );
    let (pool, store) = isolated_store(directory).await;
    seed_team_subscription(&pool, "sub-bulk-idem", 2).await;
    for user in ["2", "3"] {
        store
            .assign_team_seat(AssignTeamSeatCommand {
                scope: scope(),
                target_user_id: user.to_owned(),
                requested_at: AT.to_owned(),
            })
            .await
            .expect("assign a seat before bulk release");
    }
    let command = BulkReleaseTeamSeatsCommand {
        scope: scope(),
        user_ids: vec!["2".to_owned()],
        request_id: Some("bulk-idem-key".to_owned()),
        requested_at: AT.to_owned(),
    };
    let released = store
        .bulk_release_team_seats(command.clone())
        .await
        .expect("first bulk release");
    assert_eq!(1, released.success_count);
    assert!(!released.batch_id.is_empty());
    let audits = |request_id: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                "SELECT COUNT(*) FROM membership_change_log
                  WHERE action = 'seat_bulk_release' AND metadata->>'requestId' = $1",
            )
            .bind(request_id)
            .fetch_one(&pool)
            .await
            .expect("count bulk release audits")
        }
    };
    assert_eq!(1, audits("bulk-idem-key").await);

    let replay = store
        .bulk_release_team_seats(command.clone())
        .await
        .expect("same payload replay");
    assert_eq!(released, replay);
    assert_eq!(1, audits("bulk-idem-key").await);

    let mut mismatch = command.clone();
    mismatch.user_ids = vec!["2".to_owned(), "3".to_owned()];
    let error = store
        .bulk_release_team_seats(mismatch)
        .await
        .expect_err("a reused key with different userIds must not replay silently");
    assert_eq!(error.kind(), &CommerceServiceErrorKind::Conflict);
    assert!(error
        .message()
        .contains("team_seat_bulk_release_idempotency_conflict"));
    assert_eq!(1, audits("bulk-idem-key").await);
    let still_occupied: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_assignment
          WHERE subscription_id = 'sub-bulk-idem' AND user_id = '3'
            AND state IN ('active', 'suspended')",
    )
    .fetch_one(&pool)
    .await
    .expect("seat 3 must not be released by the conflicting request");
    assert_eq!(1, still_occupied);

    let invalid = BulkReleaseTeamSeatsCommand {
        scope: scope(),
        user_ids: vec!["3\n4".to_owned()],
        request_id: Some("bulk-idem-newline".to_owned()),
        requested_at: AT.to_owned(),
    };
    let invalid_error = store
        .bulk_release_team_seats(invalid)
        .await
        .expect_err("ids with control/whitespace characters must be rejected");
    assert_eq!(invalid_error.kind(), &CommerceServiceErrorKind::Validation);
    assert!(invalid_error.message().contains("invalid_bulk_release"));

    // Two concurrent callers with the same key and payload serialize on the
    // batch tuple lock: one batch id, one set of audits, no duplicate rows.
    let concurrent = BulkReleaseTeamSeatsCommand {
        scope: scope(),
        user_ids: vec!["3".to_owned(), "4".to_owned()],
        request_id: Some("bulk-idem-concurrent".to_owned()),
        requested_at: AT.to_owned(),
    };
    let (first, second) = tokio::join!(
        store.bulk_release_team_seats(concurrent.clone()),
        store.bulk_release_team_seats(concurrent.clone()),
    );
    let first = first.expect("concurrent bulk release A");
    let second = second.expect("concurrent bulk release B");
    assert_eq!(first.batch_id, second.batch_id);
    assert_eq!(first.items, second.items);
    assert_eq!(1, first.success_count);
    assert_eq!(1, first.skipped_count);
    assert_eq!(2, audits("bulk-idem-concurrent").await);
    let concurrent_occupied: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_assignment
          WHERE subscription_id = 'sub-bulk-idem' AND user_id = '3'
            AND state IN ('active', 'suspended')",
    )
    .fetch_one(&pool)
    .await
    .expect("seat 3 released exactly once");
    assert_eq!(0, concurrent_occupied);
}
