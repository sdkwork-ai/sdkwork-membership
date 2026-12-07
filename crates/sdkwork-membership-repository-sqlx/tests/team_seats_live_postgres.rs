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

use sdkwork_iam_directory_repository_sqlx::{
    IamDirectoryError, IamDirectoryFuture, IamOrganizationDirectory, IamOrganizationMemberQuery,
    IamOrganizationMemberRecord, IamOrganizationRecord,
};
use sdkwork_membership_repository_sqlx::{
    AllocateTeamSeatsCommand, AppMembershipStore, AppMembershipTeamScope,
    PostgresCommerceMembershipStore, TeamSeatsQuery, TeamSubscriptionQuery,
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
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect("team seat assignments");
    assert_eq!(2, page.items.len());
}

/// Documents what an expired team subscription does to its seat pool.
///
/// The lifecycle sweep expires the subscription, its periods, and its
/// entitlement grants, but it deliberately does not rewrite the seat ledger:
/// the assignment rows stay as the historical record of who was licensed while
/// the subscription was alive. What changes is visibility - every team read is
/// filtered to `pending_activation | active | grace_period`, so an expired
/// subscription stops resolving at all and its seats disappear from the surface
/// instead of being reported as `seats_used` on a dead plan.
///
/// This test pins both halves so a future change to either the sweep or the
/// read filter is a conscious decision rather than a silent billing surprise.
#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn expired_team_subscription_hides_its_seats_without_rewriting_them() {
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

    // Force the subscription past its expiry, then run the lifecycle sweep.
    sqlx::query(
        "UPDATE membership_subscription
            SET expires_at = '2026-01-02T00:00:00Z'
          WHERE tenant_id = $1 AND id = 'sub-app-expired'",
    )
    .bind(TENANT)
    .execute(&pool)
    .await
    .expect("expire the fixture subscription");

    store
        .expire_due_memberships()
        .await
        .expect("lifecycle sweep");

    let status: Option<String> = sqlx::query_scalar(
        "SELECT status FROM membership_subscription
          WHERE tenant_id = $1 AND id = 'sub-app-expired'",
    )
    .bind(TENANT)
    .fetch_optional(&pool)
    .await
    .expect("read subscription status");
    assert_eq!(Some("expired".to_owned()), status);

    // The ledger is untouched: the historical assignments still exist.
    let active_assignments: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_assignment
          WHERE tenant_id = $1 AND subscription_id = 'sub-app-expired' AND state = 'active'",
    )
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("count seat assignments");
    assert_eq!(
        2, active_assignments,
        "the sweep must not rewrite the seat ledger",
    );

    // ... but every read path stops resolving the dead subscription, so the
    // surface never claims 2 of 2 seats under an expired plan.
    let overview = store
        .load_team_subscription(TeamSubscriptionQuery { scope: scope() })
        .await
        .expect("overview after expiry");
    assert!(
        !overview.has_subscription,
        "an expired team subscription must stop resolving",
    );

    let seats = store
        .load_team_seats(TeamSeatsQuery {
            scope: scope(),
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect("seats after expiry");
    assert!(
        seats.items.is_empty(),
        "an expired subscription must not page seat assignments",
    );
}
