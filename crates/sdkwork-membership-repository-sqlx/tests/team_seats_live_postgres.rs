//! Live-PostgreSQL smoke test for the organization (team) seat projection.
//!
//! The fast source guards in `membership_sqlx_standard.rs` keep the SQL shape
//! visible without a database. This ignored test is the cheap runtime check
//! that the team subscription lookup and the seat assignment page parse against
//! a real schema. Run with:
//!
//! ```text
//! cargo test -p sdkwork-membership-repository-sqlx --test team_seats_live_postgres -- --ignored
//! ```

use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use sdkwork_contract_service::CommerceServiceErrorKind;
use sdkwork_iam_directory_repository_sqlx::{
    IamDirectoryError, IamDirectoryFuture, IamOrganizationDirectory, IamOrganizationMemberQuery,
    IamOrganizationMemberRecord, IamOrganizationRecord, IamScopedOrganizationDepartment,
    IamScopedOrganizationMember, ManagementScope, ManagementScopeDecision,
};
use sdkwork_membership_repository_sqlx::{
    AllocateTeamSeatsCommand, AppMembershipStore, AppMembershipTeamScope, AssignTeamSeatCommand,
    ExportTeamSeatsQuery, ListTeamSeatPoliciesQuery, PostgresCommerceMembershipStore,
    RevokeTeamSeatCommand, TeamSeatsQuery, TeamSubscriptionQuery,
    UpdateTeamSeatPolicyCommand,
};
use sqlx::postgres::PgPoolOptions;
use sqlx::{postgres::PgConnectOptions, PgPool};

static SCHEMA_SEQUENCE: AtomicU64 = AtomicU64::new(0);

const TENANT: &str = "100001";
/// An organization id that never holds seeded seats, so the assertions stay
/// valid on a seeded development database.
const ORGANIZATION: &str = "999999901";
const USER: &str = "1";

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

/// Minimal IAM directory double: the seat surface never decides membership.
#[derive(Debug, Default)]
struct FakeDirectory {
    members: Mutex<Vec<String>>,
    allows: bool,
    scope: Option<ManagementScope>,
    scoped_members: Vec<String>,
    allowed_capabilities: Option<Vec<String>>,
}

fn not_supported<T: 'static + Send>() -> IamDirectoryFuture<'static, T> {
    Box::pin(async move {
        Err(IamDirectoryError::new(
            "not supported by the test directory",
        ))
    })
}

impl IamOrganizationDirectory for FakeDirectory {
    fn load_organization<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
    ) -> IamDirectoryFuture<'a, Option<IamOrganizationRecord>> {
        not_supported()
    }

    fn count_active_members<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
    ) -> IamDirectoryFuture<'a, i64> {
        let count = self.members.lock().expect("directory lock").len() as i64;
        Box::pin(async move { Ok(count) })
    }

    fn list_active_members<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        query: IamOrganizationMemberQuery,
    ) -> IamDirectoryFuture<'a, Vec<IamOrganizationMemberRecord>> {
        let members = self.members.lock().expect("directory lock").clone();
        Box::pin(async move {
            let offset = usize::try_from(query.offset.max(0)).unwrap_or(usize::MAX);
            let limit = usize::try_from(query.limit.max(0)).unwrap_or(usize::MAX);
            Ok(members
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(|user_id| IamOrganizationMemberRecord {
                    membership_id: format!("membership-{user_id}"),
                    user_id: user_id.clone(),
                    membership_kind: "member".to_owned(),
                    display_name: Some(format!("Member {user_id}")),
                    username: Some(user_id.clone()),
                    email: None,
                    status: "active".to_owned(),
                    is_primary: false,
                })
                .collect())
        })
    }

    fn count_active_members_matching<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        _q: Option<String>,
    ) -> IamDirectoryFuture<'a, i64> {
        let count = self.members.lock().expect("directory lock").len() as i64;
        Box::pin(async move { Ok(count) })
    }

    fn load_active_member<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        user_id: &'a str,
    ) -> IamDirectoryFuture<'a, Option<IamOrganizationMemberRecord>> {
        let active = self
            .members
            .lock()
            .expect("directory lock")
            .iter()
            .any(|candidate| candidate == user_id);
        let user_id = user_id.to_owned();
        Box::pin(async move {
            Ok(active.then(|| IamOrganizationMemberRecord {
                membership_id: format!("membership-{user_id}"),
                user_id: user_id.clone(),
                membership_kind: "member".to_owned(),
                display_name: Some(format!("Member {user_id}")),
                username: Some(user_id.clone()),
                email: None,
                status: "active".to_owned(),
                is_primary: false,
            }))
        })
    }

    fn filter_active_member_ids<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        user_ids: &'a [String],
    ) -> IamDirectoryFuture<'a, Vec<String>> {
        let members = self.members.lock().expect("directory lock").clone();
        let active: Vec<String> = user_ids
            .iter()
            .filter(|user_id| members.iter().any(|candidate| candidate == *user_id))
            .cloned()
            .collect();
        Box::pin(async move { Ok(active) })
    }

    fn authorize_organization_action<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        _user_id: &'a str,
        _capability: &'a str,
    ) -> IamDirectoryFuture<'a, bool> {
        let allowed = self.allows;
        Box::pin(async move { Ok(allowed) })
    }

    fn resolve_organization_management_scope<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        _actor_user_id: &'a str,
        capability: &'a str,
    ) -> IamDirectoryFuture<'a, ManagementScopeDecision> {
        let allowed = self
            .allowed_capabilities
            .as_ref()
            .map_or(self.allows, |capabilities| {
                capabilities.iter().any(|allowed| allowed == capability)
            });
        let scope = self.scope.clone();
        Box::pin(async move {
            Ok(if allowed {
                ManagementScopeDecision::Allowed(
                    scope.unwrap_or(ManagementScope::AllOrganization),
                )
            } else {
                ManagementScopeDecision::Denied
            })
        })
    }

    fn filter_organization_member_ids_in_management_scope<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        scope: &'a ManagementScope,
        candidate_user_ids: &'a [String],
    ) -> IamDirectoryFuture<'a, Vec<String>> {
        let scoped_members = self.scoped_members.clone();
        let visible = match scope {
            ManagementScope::AllOrganization => candidate_user_ids.to_vec(),
            ManagementScope::Departments { .. } => candidate_user_ids
                .iter()
                .filter(|user_id| scoped_members.iter().any(|member| member == *user_id))
                .cloned()
                .collect(),
            ManagementScope::SelfOnly => Vec::new(),
        };
        Box::pin(async move { Ok(visible) })
    }

    fn project_organization_members_in_management_scope<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        scope: &'a ManagementScope,
        user_ids: &'a [String],
    ) -> IamDirectoryFuture<'a, Vec<IamScopedOrganizationMember>> {
        let members = self.members.lock().expect("directory lock").clone();
        let scoped = self.scoped_members.clone();
        let visible = match scope {
            ManagementScope::AllOrganization => user_ids.to_vec(),
            ManagementScope::Departments { .. } => user_ids
                .iter()
                .filter(|user_id| scoped.contains(user_id))
                .cloned()
                .collect(),
            ManagementScope::SelfOnly => Vec::new(),
        };
        Box::pin(async move {
            Ok(visible
                .into_iter()
                .filter(|user_id| members.contains(user_id))
                .map(|user_id| IamScopedOrganizationMember {
                    membership_id: Some(format!("membership-{user_id}")),
                    display_name: Some(format!("Member {user_id}")),
                    username: Some(user_id.clone()),
                    email: None,
                    phone: None,
                    one_id: Some(format!("one-{user_id}")),
                    departments: vec![IamScopedOrganizationDepartment {
                        department_id: "dept-sales".to_owned(),
                        name: "Sales".to_owned(),
                    }],
                    user_id,
                })
                .collect())
        })
    }
}

async fn isolated_store(
    members: &[&str],
    allows: bool,
) -> (PgPool, PostgresCommerceMembershipStore) {
    let url = database_url();
    let sequence = SCHEMA_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let schema = format!("membership_team_app_{}_{}", std::process::id(), sequence);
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
        include_str!(
            "../../../database/migrations/postgres/0016_membership_team_seat_export_audit.up.sql"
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
    ] {
        sqlx::raw_sql(migration)
            .execute(&pool)
            .await
            .expect("apply team seat migration");
    }
    admin.close().await;

    let directory = Arc::new(FakeDirectory {
        members: Mutex::new(members.iter().map(|value| (*value).to_owned()).collect()),
        allows,
        scope: None,
        scoped_members: Vec::new(),
        allowed_capabilities: None,
    });
    let store =
        PostgresCommerceMembershipStore::with_organization_directory(pool.clone(), directory);
    (pool, store)
}

async fn seed_team_subscription(pool: &PgPool, subscription_id: &str, seats: i64) {
    let tenant_id = TENANT.to_owned();
    let plan_id = format!("plan-{subscription_id}");
    sqlx::query(
        "INSERT INTO membership_plan
            (id, tenant_id, organization_id, category, audience, plan_no, name, rank, status,
             created_at, updated_at)
         VALUES ($1, $2, '0', 'token', 'team', $1, 'Team Plan', 1, 'active', NOW(), NOW())",
    )
    .bind(&plan_id)
    .bind(&tenant_id)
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
    .bind(&tenant_id)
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

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn team_subscription_overview_parses_against_live_schema() {
    let (pool, store) = isolated_store(&["2"], true).await;

    let overview = store
        .load_team_subscription(TeamSubscriptionQuery { scope: scope() })
        .await
        .expect("team subscription overview");
    // Membership-owned facts only: the response never carries IAM identity,
    // the viewer role, or member license counts.
    assert_eq!(overview.organization_id, ORGANIZATION);
    assert!(overview.seats_purchased >= 0);
    assert!(overview.seats_used >= 0);
    assert!(overview.seats_available >= 0);

    let seats = store
        .load_team_seats(TeamSeatsQuery {
            scope: scope(),
            user_ids: None,
            q: None,
            source: None,
            state: None,
            page: Some(1),
            page_size: Some(5),
        })
        .await
        .expect("team seat assignments");
    assert!(seats.items.len() <= 5);
}

/// The app surface must be able to fill its own free seats: the team surface's
/// "auto assign" policy is meaningless without an operation that acts on it,
/// and the organization scope comes from the authenticated principal instead of
/// a request parameter.
#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn app_seat_allocation_fills_free_seats_from_the_principal_scope() {
    let (pool, store) = isolated_store(&["2", "3", "4"], true).await;
    // 3 members, 2 purchased seats.
    seed_team_subscription(&pool, "sub-app-allocate", 2).await;

    let granted = store
        .allocate_team_seats(AllocateTeamSeatsCommand {
            scope: scope(),
            requested_at: "2026-02-06T00:00:00Z".to_owned(),
        })
        .await
        .expect("app seat allocation");
    assert_eq!(2, granted.len(), "allocation must stop at seats_purchased");

    // Idempotent: no free seat remains.
    let again = store
        .allocate_team_seats(AllocateTeamSeatsCommand {
            scope: scope(),
            requested_at: "2026-02-06T00:00:01Z".to_owned(),
        })
        .await
        .expect("app seat allocation again");
    assert!(again.is_empty());

    let page = store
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
        .expect("team seat assignments");
    assert_eq!(2, page.items.len());
}

/// A team subscription that merely enters grace keeps its active seats; only
/// the final expiry (after the grace deadline) suspends them. The suspended
/// rows stay in place and still occupy their licensed capacity, so the
/// overview/list cannot present them as free seats.
#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn team_seat_lifecycle_suspends_only_at_final_expiry() {
    let (pool, store) = isolated_store(&["2", "3"], true).await;
    seed_team_subscription(&pool, "sub-app-expired", 2).await;

    // License both seats while the subscription is alive.
    let granted = store
        .allocate_team_seats(AllocateTeamSeatsCommand {
            scope: scope(),
            requested_at: "2026-02-06T00:00:00Z".to_owned(),
        })
        .await
        .expect("allocate while active");
    assert_eq!(2, granted.len());

    // Past expiry but still inside grace: the subscription moves to
    // `grace_period` and its seats stay usable/active.
    sqlx::query(
        "UPDATE membership_subscription
            SET expires_at = '2026-01-02T00:00:00Z',
                grace_until = '2099-01-01T00:00:00Z'
          WHERE tenant_id = $1 AND id = 'sub-app-expired'",
    )
    .bind(TENANT)
    .execute(&pool)
    .await
    .expect("move subscription into grace");

    store
        .expire_due_memberships()
        .await
        .expect("grace lifecycle sweep");

    let status: Option<String> = sqlx::query_scalar(
        "SELECT status FROM membership_subscription
          WHERE tenant_id = $1 AND id = 'sub-app-expired'",
    )
    .bind(TENANT)
    .fetch_optional(&pool)
    .await
    .expect("read subscription status");
    assert_eq!(Some("grace_period".to_owned()), status);

    let active_after_grace: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_assignment
          WHERE tenant_id = $1 AND subscription_id = 'sub-app-expired' AND state = 'active'",
    )
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("count active seats during grace");
    assert_eq!(
        2, active_after_grace,
        "entering grace must not suspend seats"
    );

    // Now the grace deadline passes: the term finally expires and every active
    // assignment becomes a retained suspended placeholder.
    sqlx::query(
        "UPDATE membership_subscription
            SET grace_until = '2026-01-03T00:00:00Z'
          WHERE tenant_id = $1 AND id = 'sub-app-expired'",
    )
    .bind(TENANT)
    .execute(&pool)
    .await
    .expect("move grace deadline into the past");
    store
        .expire_due_memberships()
        .await
        .expect("final expiry sweep");

    let status: Option<String> = sqlx::query_scalar(
        "SELECT status FROM membership_subscription
          WHERE tenant_id = $1 AND id = 'sub-app-expired'",
    )
    .bind(TENANT)
    .fetch_optional(&pool)
    .await
    .expect("read subscription status");
    assert_eq!(Some("expired".to_owned()), status);

    let active_assignments: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_assignment
          WHERE tenant_id = $1 AND subscription_id = 'sub-app-expired' AND state = 'active'",
    )
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("count active seat assignments");
    assert_eq!(
        0, active_assignments,
        "final expiry must suspend active seats"
    );
    let suspended_assignments: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_assignment
          WHERE tenant_id = $1 AND subscription_id = 'sub-app-expired' AND state = 'suspended'",
    )
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("count suspended seat assignments");
    assert_eq!(2, suspended_assignments);
    let seats_used: i64 = sqlx::query_scalar(
        "SELECT CAST(seats_used AS BIGINT) FROM membership_subscription WHERE id = 'sub-app-expired'",
    )
    .fetch_one(&pool)
    .await
    .expect("read seats_used");
    assert_eq!(
        2, seats_used,
        "suspended seats still occupy licensed capacity"
    );
    let suspend_audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_change_log
          WHERE subscription_id = 'sub-app-expired' AND action = 'seat_suspend'",
    )
    .fetch_one(&pool)
    .await
    .expect("count seat_suspend audits");
    assert_eq!(2, suspend_audits);

    // Reads keep reporting the expired term with its retained capacity instead
    // of hiding the subscription or showing the suspended seats as free.
    let overview = store
        .load_team_subscription(TeamSubscriptionQuery { scope: scope() })
        .await
        .expect("overview after expiry");
    assert!(overview.has_subscription, "the expired term stays visible");
    assert_eq!(overview.status.as_deref(), Some("expired"));
    assert_eq!(overview.seats_used, 2);
    assert_eq!(overview.seats_available, 0);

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
        .expect("seats after expiry");
    assert_eq!(2, seats.items.len());
    assert!(
        seats.items.iter().all(|item| item.state == "suspended"),
        "expired seats are listed as suspended, not omitted or shown as active",
    );

    // No new assignment is possible while the subscription is inactive.
    let error = store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: "2026-02-06T00:01:00Z".to_owned(),
        })
        .await
        .expect_err("an expired team subscription must refuse new seats");
    assert_eq!(error.kind(), &CommerceServiceErrorKind::Conflict);
    assert!(error.message().contains("team_subscription_inactive"));
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn app_seat_capacity_is_capped_and_direct_seat_changes_are_idempotent() {
    let (pool, store) = isolated_store(&["2", "3"], true).await;
    seed_team_subscription(&pool, "sub-app-capacity", 1).await;

    // A policy update can never enable the legacy overflow exception.
    let error = store
        .update_team_seat_policy(UpdateTeamSeatPolicyCommand {
            scope: scope(),
            seat_policy: "flex_overflow".to_owned(),
            auto_assign_seat: true,
            requested_at: "2026-02-06T00:00:00Z".to_owned(),
        })
        .await
        .expect_err("flex_overflow must be rejected as an update target");
    assert_eq!(error.kind(), &CommerceServiceErrorKind::Validation);
    assert!(error.message().contains("invalid_seat_policy"));

    // Even a legacy flex_overflow row grants no allocation exception: the
    // second seat is refused at seats_purchased = 1.
    sqlx::query(
        "UPDATE membership_subscription SET seat_policy = 'flex_overflow'
          WHERE id = 'sub-app-capacity'",
    )
    .execute(&pool)
    .await
    .expect("set legacy flex_overflow policy");
    let first = store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: "2026-02-06T00:00:10Z".to_owned(),
        })
        .await
        .expect("first seat assignment");
    let repeated = store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: "2026-02-06T00:00:15Z".to_owned(),
        })
        .await
        .expect("repeat assign returns the existing assignment");
    assert_eq!(first, repeated, "repeat assign returns the existing row");

    let error = store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "3".to_owned(),
            requested_at: "2026-02-06T00:00:20Z".to_owned(),
        })
        .await
        .expect_err("legacy flex_overflow must not allow a second seat");
    assert_eq!(error.kind(), &CommerceServiceErrorKind::Conflict);
    assert!(error.message().contains("seat_capacity_exceeded"));

    let seats_used: i64 = sqlx::query_scalar(
        "SELECT CAST(seats_used AS BIGINT) FROM membership_subscription WHERE id = 'sub-app-capacity'",
    )
    .fetch_one(&pool)
    .await
    .expect("read seats_used");
    assert_eq!(seats_used, 1, "repeat assign must not consume another seat");
    let active: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_assignment
          WHERE subscription_id = 'sub-app-capacity' AND state = 'active'",
    )
    .fetch_one(&pool)
    .await
    .expect("count active seats");
    assert_eq!(active, 1);

    // Releasing twice succeeds; the repeat writes no counter or audit change.
    store
        .revoke_team_seat(RevokeTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: "2026-02-06T00:00:30Z".to_owned(),
        })
        .await
        .expect("release the seat");
    let revoke_logs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_change_log
          WHERE subscription_id = 'sub-app-capacity' AND action = 'seat_revoke'",
    )
    .fetch_one(&pool)
    .await
    .expect("count revoke audit rows");
    store
        .revoke_team_seat(RevokeTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: "2026-02-06T00:00:35Z".to_owned(),
        })
        .await
        .expect("releasing an already revoked seat is idempotent");
    let seats_used: i64 = sqlx::query_scalar(
        "SELECT CAST(seats_used AS BIGINT) FROM membership_subscription WHERE id = 'sub-app-capacity'",
    )
    .fetch_one(&pool)
    .await
    .expect("read seats_used after release");
    assert_eq!(seats_used, 0);
    let revoke_logs_after: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_change_log
          WHERE subscription_id = 'sub-app-capacity' AND action = 'seat_revoke'",
    )
    .fetch_one(&pool)
    .await
    .expect("count revoke audit rows after repeat");
    assert_eq!(
        revoke_logs_after, revoke_logs,
        "repeat release adds no audit"
    );

    // A repeat release of an absent user must not touch another member's seat.
    store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "3".to_owned(),
            requested_at: "2026-02-06T00:00:40Z".to_owned(),
        })
        .await
        .expect("assign the freed seat to another member");
    store
        .revoke_team_seat(RevokeTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: "2026-02-06T00:00:45Z".to_owned(),
        })
        .await
        .expect("absent user release succeeds");
    let other_active: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_assignment
          WHERE subscription_id = 'sub-app-capacity' AND user_id = '3' AND state = 'active'",
    )
    .fetch_one(&pool)
    .await
    .expect("count the other member's seat");
    assert_eq!(other_active, 1, "another member's assignment stays intact");
    let seats_used: i64 = sqlx::query_scalar(
        "SELECT CAST(seats_used AS BIGINT) FROM membership_subscription WHERE id = 'sub-app-capacity'",
    )
    .fetch_one(&pool)
    .await
    .expect("read seats_used after absent release");
    assert_eq!(
        seats_used, 1,
        "absent release must not decrement the counter"
    );
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn restricted_seat_scope_filters_count_and_writes_and_export_is_independent() {
    let (pool, separator_store) = isolated_store(&["2", "3", "4", "5"], true).await;
    seed_team_subscription(&pool, "sub-scope-export", 4).await;
    for (user_id, requested_at) in [
        ("2", "2026-02-06T00:00:10Z"),
        ("3", "2026-02-06T00:00:11Z"),
        ("4", "2026-02-06T00:00:12Z"),
    ] {
        separator_store
            .assign_team_seat(AssignTeamSeatCommand {
                scope: scope(),
                target_user_id: user_id.to_owned(),
                requested_at: requested_at.to_owned(),
            })
            .await
            .expect("seed occupied seat");
    }
    sqlx::query(
        "UPDATE membership_seat_assignment
         SET state = 'suspended'
         WHERE subscription_id = 'sub-scope-export' AND user_id = '4'",
    )
    .execute(&pool)
    .await
    .expect("suspend one in-scope seat");

    let all_members = vec!["2".to_owned(), "3".to_owned(), "4".to_owned(), "5".to_owned()];
    let restricted_directory = Arc::new(FakeDirectory {
        members: Mutex::new(all_members.clone()),
        allows: true,
        scope: Some(ManagementScope::Departments {
            department_ids: vec!["dept-sales".to_owned()],
        }),
        scoped_members: vec!["2".to_owned(), "4".to_owned()],
        allowed_capabilities: None,
    });
    let restricted = PostgresCommerceMembershipStore::with_organization_directory(
        pool.clone(),
        restricted_directory,
    );

    let page = restricted
        .load_team_seats(TeamSeatsQuery {
            scope: scope(),
            user_ids: None,
            q: None,
            source: None,
            state: None,
            page: Some(1),
            page_size: Some(1),
        })
        .await
        .expect("restricted seat page");
    assert_eq!(page.items.len(), 1, "one visible row on this page");
    assert_eq!(
        page.page_info.total_items.as_deref(),
        Some("2"),
        "total is counted after scope filtering and before pagination; suspended seats obey the same scope"
    );
    assert!(page
        .items
        .iter()
        .all(|item| matches!(item.user_id.as_str(), "2" | "4")));

    let overview = restricted
        .load_team_seat_overview(TeamSubscriptionQuery { scope: scope() })
        .await
        .expect("scoped team seat overview");
    assert_eq!(overview.management_scope, "departments");
    assert_eq!(overview.in_scope_seats_used, 2);
    assert_eq!(overview.organization_seats_available, 1);
    assert!(overview.has_organization_policy);
    assert!(!overview.can_manage_policies);

    let policy_access_error = restricted
        .list_team_seat_policies(ListTeamSeatPoliciesQuery {
            scope: scope(),
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect_err("restricted caller must not list department policies");
    assert!(policy_access_error
        .message()
        .contains("requires full-organization scope"));

    let full_page = separator_store
        .load_team_seats(TeamSeatsQuery {
            scope: scope(),
            user_ids: None,
            q: None,
            source: None,
            state: None,
            page: Some(1),
            page_size: Some(1),
        })
        .await
        .expect("full seat page");
    assert_eq!(
        full_page.page_info.total_items.as_deref(),
        Some("3"),
        "the full-organization caller still sees all occupied seats"
    );

    let out_of_scope = restricted
        .revoke_team_seat(RevokeTeamSeatCommand {
            scope: scope(),
            target_user_id: "3".to_owned(),
            requested_at: "2026-02-06T00:01:00Z".to_owned(),
        })
        .await
        .expect_err("out-of-scope release is refused");
    let nonexistent = restricted
        .revoke_team_seat(RevokeTeamSeatCommand {
            scope: scope(),
            target_user_id: "999".to_owned(),
            requested_at: "2026-02-06T00:01:01Z".to_owned(),
        })
        .await
        .expect_err("nonexistent release is refused");
    assert_eq!(
        out_of_scope.message(),
        nonexistent.message(),
        "out-of-scope and nonexistent targets must be indistinguishable"
    );
    assert_eq!(out_of_scope.kind(), nonexistent.kind());

    let out_of_scope_assign = restricted
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "3".to_owned(),
            requested_at: "2026-02-06T00:01:02Z".to_owned(),
        })
        .await
        .expect_err("out-of-scope assignment is refused");
    let nonexistent_assign = restricted
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "999".to_owned(),
            requested_at: "2026-02-06T00:01:03Z".to_owned(),
        })
        .await
        .expect_err("nonexistent assignment is refused");
    assert_eq!(out_of_scope_assign.message(), nonexistent_assign.message());
    assert_eq!(out_of_scope_assign.kind(), nonexistent_assign.kind());

    let export_directory = Arc::new(FakeDirectory {
        members: Mutex::new(all_members),
        allows: false,
        scope: Some(ManagementScope::AllOrganization),
        scoped_members: Vec::new(),
        allowed_capabilities: Some(vec![
            "membership.team.seat.export".to_owned(),
        ]),
    });
    let export_only = PostgresCommerceMembershipStore::with_organization_directory(
        pool.clone(),
        export_directory,
    );
    let read_denied = export_only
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
        .expect_err("export permission must not authorize the seat list");
    assert!(read_denied
        .message()
        .starts_with("seat_management_forbidden:"));

    let exported = export_only
        .export_team_seats(ExportTeamSeatsQuery {
            scope: scope(),
            q: None,
            state: None,
            source: None,
        })
        .await
        .expect("export-only permission exports");
    assert_eq!(exported.row_count, 3);
    assert!(!exported.truncated);
    assert!(exported.csv.starts_with("姓名,部门,OneID ID,获取席位方式,分配席位名称,分配时间,当前有效来源\n"));
    assert!(exported.csv.contains("Member 2"));
    assert!(exported.csv.contains("one-2"));
    assert!(exported.csv.contains("指定成员"));

    let export_audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_change_log
          WHERE subscription_id = 'sub-scope-export' AND action = 'seat_export'",
    )
    .fetch_one(&pool)
    .await
    .expect("count export audit");
    assert_eq!(export_audits, 1);

    let failed = export_only
        .export_team_seats(ExportTeamSeatsQuery {
            scope: scope(),
            q: None,
            state: Some("invalid".to_owned()),
            source: None,
        })
        .await
        .expect_err("invalid export filter is rejected");
    assert!(failed.message().starts_with("invalid_seat_export_filter:"));
    let failed_audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_change_log
          WHERE subscription_id = 'sub-scope-export' AND action = 'seat_export_failed'",
    )
    .fetch_one(&pool)
    .await
    .expect("count failed export audit");
    assert_eq!(failed_audits, 1);
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn export_audit_uses_the_same_canonical_subscription_as_the_exported_rows() {
    let (pool, store) = isolated_store(&["2"], true).await;
    seed_team_subscription(&pool, "sub-export-canonical", 1).await;
    seed_team_subscription(&pool, "sub-export-created-later", 1).await;
    // Canonical resolves by expiry first. Make the later-created historical row
    // expire earlier so the old `created_at DESC` audit query would disagree.
    sqlx::query(
        "UPDATE membership_subscription
            SET expires_at = '2099-01-01T00:00:00Z', created_at = '2026-01-01T00:00:00Z'
          WHERE id = 'sub-export-canonical'",
    )
    .execute(&pool)
    .await
    .expect("set canonical term timestamps");
    sqlx::query(
        "UPDATE membership_subscription
            SET expires_at = '2098-01-01T00:00:00Z', created_at = '2026-02-01T00:00:00Z'
          WHERE id = 'sub-export-created-later'",
    )
    .execute(&pool)
    .await
    .expect("set later-created term timestamps");
    store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: scope(),
            target_user_id: "2".to_owned(),
            requested_at: "2026-02-06T00:00:00Z".to_owned(),
        })
        .await
        .expect("assign into the canonical subscription");

    let exported = store
        .export_team_seats(ExportTeamSeatsQuery {
            scope: scope(),
            q: None,
            state: None,
            source: None,
        })
        .await
        .expect("export canonical team seats");
    assert_eq!(exported.row_count, 1);

    let audits: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_change_log
          WHERE tenant_id = $1 AND organization_id = $2
            AND subscription_id = 'sub-export-canonical'
            AND action = 'seat_export'",
    )
    .bind(TENANT)
    .bind(ORGANIZATION)
    .fetch_one(&pool)
    .await
    .expect("count canonical export audit");
    assert_eq!(1, audits, "export audit must bind the exported subscription");
    let mismatched: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_change_log
          WHERE subscription_id = 'sub-export-created-later' AND action = 'seat_export'",
    )
    .fetch_one(&pool)
    .await
    .expect("count historical export audit");
    assert_eq!(0, mismatched);
}
