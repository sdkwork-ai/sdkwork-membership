//! Live-PostgreSQL contract for the admin/ops organization seat surface.
//!
//! The admin console is a tenant-wide operations view: it must inspect and
//! license seats for any organization in the tenant without an
//! organization-scoped session, while still honoring the subscription's own
//! `seat_policy` and the IAM-owned membership rule (`seats_used` can never
//! point at a user who is not an active member).
//!
//! Run with:
//!
//! ```text
//! SDKWORK_DATABASE_TEST_POSTGRES_URL=postgres://... \
//!   cargo test -p sdkwork-membership-repository-sqlx --test admin_team_seats_live_postgres -- --ignored
//! ```

use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use sdkwork_contract_service::CommerceServiceErrorKind;
use sdkwork_iam_directory_repository_sqlx::{
    IamDirectoryError, IamDirectoryFuture, IamOrganizationDirectory, IamOrganizationMemberQuery,
    IamOrganizationMemberRecord, IamOrganizationRecord, ManagementScope, ManagementScopeDecision,
};
use sdkwork_membership_repository_sqlx::{
    AdminAllocateTeamSeatsCommand, AdminAssignTeamSeatCommand, AdminMembershipStore,
    AdminMembershipSubject, AdminReconcileTeamSeatsCommand, AdminReleaseTeamSeatCommand,
    AdminUpdateTeamSeatPolicyCommand, ListAdminTeamSeatsQuery, PostgresCommerceMembershipStore,
};
use sqlx::postgres::PgPoolOptions;
use sqlx::{postgres::PgConnectOptions, PgPool};

static SCHEMA_SEQUENCE: AtomicU64 = AtomicU64::new(0);

const TENANT: i64 = 9_200_001;
const ORGANIZATION: &str = "920003";
const OTHER_ORGANIZATION: &str = "920004";
const MAX_MEMBERS: usize = 6;

fn database_url() -> String {
    std::env::var("SDKWORK_DATABASE_TEST_POSTGRES_URL").unwrap_or_else(|_| {
        "postgresql://sdkwork_ai_dev:sdkworkdev123@127.0.0.1:5432/sdkwork_ai_dev".to_owned()
    })
}

/// IAM directory double: membership facts are IAM-owned, so the seat surface
/// must never decide them itself. `members` is the active roster; any user id
/// outside it is "not an organization member".
#[derive(Debug, Default)]
struct FakeDirectory {
    members: Mutex<Vec<String>>,
}

impl FakeDirectory {
    fn with_members(members: &[&str]) -> Arc<Self> {
        Arc::new(Self {
            members: Mutex::new(members.iter().map(|value| (*value).to_owned()).collect()),
        })
    }

    fn active(&self, user_id: &str) -> bool {
        self.members
            .lock()
            .expect("directory lock")
            .iter()
            .any(|candidate| candidate == user_id)
    }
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
        let active = self.active(user_id);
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
        let active: Vec<String> = user_ids
            .iter()
            .filter(|user_id| self.active(user_id))
            .cloned()
            .collect();
        Box::pin(async move { Ok(active) })
    }

    fn authorize_organization_action<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        user_id: &'a str,
        _capability: &'a str,
    ) -> IamDirectoryFuture<'a, bool> {
        // Operator `1` is an owner of the organization; anyone else is denied.
        let allowed = user_id == "1";
        Box::pin(async move { Ok(allowed) })
    }

    fn resolve_organization_management_scope<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        actor_user_id: &'a str,
        _capability: &'a str,
    ) -> IamDirectoryFuture<'a, ManagementScopeDecision> {
        let allowed = actor_user_id == "1";
        Box::pin(async move {
            Ok(if allowed {
                ManagementScopeDecision::Allowed(ManagementScope::AllOrganization)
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
    ) -> IamDirectoryFuture<'a, Vec<String>> {
        let active: Vec<String> = candidate_user_ids
            .iter()
            .filter(|user_id| self.active(user_id))
            .cloned()
            .collect();
        Box::pin(async move { Ok(active) })
    }
}

async fn isolated_store(members: &[&str]) -> (PgPool, PostgresCommerceMembershipStore) {
    let url = database_url();
    let sequence = SCHEMA_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let schema = format!("membership_admin_seats_{}_{}", std::process::id(), sequence);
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
    ] {
        sqlx::raw_sql(migration)
            .execute(&pool)
            .await
            .expect("apply team seat migration");
    }
    admin.close().await;

    let store = PostgresCommerceMembershipStore::with_organization_directory(
        pool.clone(),
        FakeDirectory::with_members(members),
    );
    (pool, store)
}

fn operator() -> AdminMembershipSubject {
    AdminMembershipSubject {
        tenant_id: TENANT,
        organization_id: 0,
        organization_subject_id: String::new(),
        operator_id: 1,
        operator_type: 1,
    }
}

/// Seeds one organization team subscription with `seats` purchased seats.
async fn seed_team_subscription(
    pool: &PgPool,
    subscription_id: &str,
    organization_id: &str,
    seats: i64,
    seat_policy: &str,
) {
    let plan_id = format!("plan-{subscription_id}");
    sqlx::query(
        "INSERT INTO membership_plan
            (id, tenant_id, organization_id, category, audience, plan_no, name, rank, status,
             created_at, updated_at)
         VALUES ($1, $2, '0', 'token', 'team', $1, 'Team Plan', 1, 'active', NOW(), NOW())",
    )
    .bind(&plan_id)
    .bind(TENANT.to_string())
    .execute(pool)
    .await
    .expect("insert plan");

    sqlx::query(
        "INSERT INTO membership_subscription
            (id, tenant_id, organization_id, subscription_no, subject_type, subject_id,
             owner_user_id, plan_id, package_id, current_period_id, source_order_id, status,
             starts_at, expires_at, seats_purchased, seats_used, seat_policy, auto_assign_seat,
             organization_binding_status, created_at, updated_at)
         VALUES ($1, CAST($2 AS TEXT), CAST($3 AS BIGINT), $1, 'organization', $3,
                 '1', $4, $5, $6, $7, 'active',
                 '2026-01-01T00:00:00Z', '2099-01-01T00:00:00Z', $8, 0, $9, 1,
                 'bound', NOW(), NOW())",
    )
    .bind(subscription_id)
    .bind(TENANT.to_string())
    .bind(organization_id)
    .bind(&plan_id)
    .bind(format!("package-{subscription_id}"))
    .bind(format!("period-{subscription_id}"))
    .bind(format!("order-{subscription_id}"))
    .bind(seats)
    .bind(seat_policy)
    .execute(pool)
    .await
    .expect("insert team subscription");
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn admin_seat_lifecycle_respects_capacity_and_membership() {
    let members: Vec<String> = (1..=MAX_MEMBERS).map(|index| index.to_string()).collect();
    let member_refs: Vec<&str> = members.iter().map(String::as_str).collect();
    let (pool, store) = isolated_store(&member_refs).await;
    seed_team_subscription(&pool, "sub-admin-seats", ORGANIZATION, 2, "strict").await;

    // An organization with MANY more members than purchased seats is normal:
    // 6 members, 2 seats.
    let empty = store
        .list_admin_team_seats(ListAdminTeamSeatsQuery {
            subject: operator(),
            organization_id: ORGANIZATION.to_owned(),
            q: None,
            source: None,
            state: None,
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect("list admin seats");
    assert!(empty.items.is_empty());

    // Assign up to the purchased capacity.
    for user_id in ["2", "3"] {
        let assigned = store
            .assign_admin_team_seat(AdminAssignTeamSeatCommand {
                subject: operator(),
                organization_id: ORGANIZATION.to_owned(),
                target_user_id: user_id.to_owned(),
                requested_at: "2026-02-01T00:00:00Z".to_owned(),
            })
            .await
            .expect("assign seat inside capacity");
        assert_eq!(user_id, assigned.user_id);
        assert!(
            !assigned.assignment_id.trim().is_empty(),
            "the admin seat item must expose the usage attribution assignment id"
        );
    }

    let page = store
        .list_admin_team_seats(ListAdminTeamSeatsQuery {
            subject: operator(),
            organization_id: ORGANIZATION.to_owned(),
            q: None,
            source: None,
            state: None,
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect("list admin seats after assignment");
    assert_eq!(2, page.items.len());
    let seat_numbers: Vec<i64> = page.items.iter().map(|item| item.seat_no).collect();
    // Seats default to newest-first (created_at DESC, id DESC), not seat_no.
    // Both rows share the requested timestamp, so the higher id leads.
    assert_eq!(vec![2, 1], seat_numbers);

    // Strict policy: the third member cannot receive a seat.
    let over_capacity = store
        .assign_admin_team_seat(AdminAssignTeamSeatCommand {
            subject: operator(),
            organization_id: ORGANIZATION.to_owned(),
            target_user_id: "4".to_owned(),
            requested_at: "2026-02-01T00:00:00Z".to_owned(),
        })
        .await;
    let error = over_capacity.expect_err("strict policy must refuse a seat past capacity");
    assert!(
        error.message().contains("seat_capacity_exceeded"),
        "unexpected error: {}",
        error.message()
    );

    // Releasing frees the seat for another member.
    store
        .release_admin_team_seat(AdminReleaseTeamSeatCommand {
            subject: operator(),
            organization_id: ORGANIZATION.to_owned(),
            target_user_id: "2".to_owned(),
            requested_at: "2026-02-02T00:00:00Z".to_owned(),
        })
        .await
        .expect("release seat");
    store
        .assign_admin_team_seat(AdminAssignTeamSeatCommand {
            subject: operator(),
            organization_id: ORGANIZATION.to_owned(),
            target_user_id: "4".to_owned(),
            requested_at: "2026-02-02T00:00:00Z".to_owned(),
        })
        .await
        .expect("assign the freed seat");
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn admin_seat_assignment_refuses_a_non_member() {
    let (pool, store) = isolated_store(&["2"]).await;
    seed_team_subscription(&pool, "sub-admin-nonmember", ORGANIZATION, 5, "strict").await;

    let error = store
        .assign_admin_team_seat(AdminAssignTeamSeatCommand {
            subject: operator(),
            organization_id: ORGANIZATION.to_owned(),
            // `99` is not in the IAM roster.
            target_user_id: "99".to_owned(),
            requested_at: "2026-02-01T00:00:00Z".to_owned(),
        })
        .await
        .expect_err("a non-member must never consume a seat");
    assert!(
        error.message().contains("not_organization_member"),
        "unexpected error: {}",
        error.message()
    );
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn admin_seat_policy_switch_to_strict_refuses_overflow() {
    let (pool, store) = isolated_store(&["2", "3", "4"]).await;
    seed_team_subscription(&pool, "sub-admin-policy", ORGANIZATION, 1, "flex_overflow").await;

    // A legacy overflow row can already carry more assignments than its
    // purchased seats. Switching it to strict still refuses that state.
    sqlx::query(
        "UPDATE membership_subscription SET seats_used = 2
          WHERE id = 'sub-admin-policy'",
    )
    .execute(&pool)
    .await
    .expect("prepare legacy overflow counters");

    let error = store
        .update_admin_team_seat_policy(AdminUpdateTeamSeatPolicyCommand {
            subject: operator(),
            organization_id: ORGANIZATION.to_owned(),
            seat_policy: "strict".to_owned(),
            auto_assign_seat: true,
            requested_at: "2026-02-03T00:00:00Z".to_owned(),
        })
        .await
        .expect_err("switching to strict while over capacity must be refused");
    assert!(
        error.message().contains("seat_capacity_exceeded"),
        "unexpected error: {}",
        error.message()
    );
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn admin_policy_update_cannot_enable_flex_overflow_and_legacy_rows_never_overflow() {
    let (pool, store) = isolated_store(&["2", "3"]).await;
    seed_team_subscription(&pool, "sub-admin-flex", ORGANIZATION, 1, "strict").await;

    let error = store
        .update_admin_team_seat_policy(AdminUpdateTeamSeatPolicyCommand {
            subject: operator(),
            organization_id: ORGANIZATION.to_owned(),
            seat_policy: "flex_overflow".to_owned(),
            auto_assign_seat: true,
            requested_at: "2026-02-01T00:00:00Z".to_owned(),
        })
        .await
        .expect_err("a policy update must not enable flex_overflow");
    assert_eq!(error.kind(), &CommerceServiceErrorKind::Validation);
    assert!(error.message().contains("invalid_seat_policy"));

    // Even a legacy flex_overflow row now stops at seats_purchased.
    sqlx::query(
        "UPDATE membership_subscription SET seat_policy = 'flex_overflow'
          WHERE id = 'sub-admin-flex'",
    )
    .execute(&pool)
    .await
    .expect("set legacy flex_overflow policy");
    store
        .assign_admin_team_seat(AdminAssignTeamSeatCommand {
            subject: operator(),
            organization_id: ORGANIZATION.to_owned(),
            target_user_id: "2".to_owned(),
            requested_at: "2026-02-01T00:00:00Z".to_owned(),
        })
        .await
        .expect("the first seat fits the purchased capacity");
    let error = store
        .assign_admin_team_seat(AdminAssignTeamSeatCommand {
            subject: operator(),
            organization_id: ORGANIZATION.to_owned(),
            target_user_id: "3".to_owned(),
            requested_at: "2026-02-01T00:00:05Z".to_owned(),
        })
        .await
        .expect_err("legacy flex_overflow must not permit an extra seat");
    assert!(
        error.message().contains("seat_capacity_exceeded"),
        "unexpected error: {}",
        error.message()
    );
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn admin_seat_view_is_scoped_to_the_requested_organization() {
    let (pool, store) = isolated_store(&["2", "3"]).await;
    seed_team_subscription(&pool, "sub-admin-scope-a", ORGANIZATION, 3, "strict").await;
    seed_team_subscription(&pool, "sub-admin-scope-b", OTHER_ORGANIZATION, 3, "strict").await;

    store
        .assign_admin_team_seat(AdminAssignTeamSeatCommand {
            subject: operator(),
            organization_id: ORGANIZATION.to_owned(),
            target_user_id: "2".to_owned(),
            requested_at: "2026-02-01T00:00:00Z".to_owned(),
        })
        .await
        .expect("assign in organization A");

    let page_a = store
        .list_admin_team_seats(ListAdminTeamSeatsQuery {
            subject: operator(),
            organization_id: ORGANIZATION.to_owned(),
            q: None,
            source: None,
            state: None,
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect("list organization A seats");
    assert_eq!(1, page_a.items.len());

    // Organization B is untouched: seats never leak across organizations.
    let page_b = store
        .list_admin_team_seats(ListAdminTeamSeatsQuery {
            subject: operator(),
            organization_id: OTHER_ORGANIZATION.to_owned(),
            q: None,
            source: None,
            state: None,
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect("list organization B seats");
    assert!(page_b.items.is_empty());
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn admin_reconcile_revokes_departed_members() {
    let directory = FakeDirectory::with_members(&["2", "3"]);
    let url = database_url();
    let sequence = SCHEMA_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let schema = format!("membership_admin_seats_{}_{}", std::process::id(), sequence);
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
    ] {
        sqlx::raw_sql(migration)
            .execute(&pool)
            .await
            .expect("apply team seat migration");
    }
    admin.close().await;
    let store = PostgresCommerceMembershipStore::with_organization_directory(
        pool.clone(),
        directory.clone(),
    );

    seed_team_subscription(&pool, "sub-admin-reconcile", ORGANIZATION, 4, "strict").await;
    for user_id in ["2", "3"] {
        store
            .assign_admin_team_seat(AdminAssignTeamSeatCommand {
                subject: operator(),
                organization_id: ORGANIZATION.to_owned(),
                target_user_id: user_id.to_owned(),
                requested_at: "2026-02-01T00:00:00Z".to_owned(),
            })
            .await
            .expect("assign seat");
    }

    // Member `3` leaves the organization in IAM.
    directory
        .members
        .lock()
        .expect("directory lock")
        .retain(|candidate| candidate != "3");

    let outcome = store
        .reconcile_admin_team_seats(AdminReconcileTeamSeatsCommand {
            subject: operator(),
            organization_id: ORGANIZATION.to_owned(),
            requested_at: "2026-02-04T00:00:00Z".to_owned(),
        })
        .await
        .expect("reconcile seats");
    assert_eq!(1, outcome.revoked_count);
    assert_eq!(1, outcome.seats_used);

    // Idempotent: a second sweep revokes nothing.
    let again = store
        .reconcile_admin_team_seats(AdminReconcileTeamSeatsCommand {
            subject: operator(),
            organization_id: ORGANIZATION.to_owned(),
            requested_at: "2026-02-04T00:00:01Z".to_owned(),
        })
        .await
        .expect("reconcile seats again");
    assert_eq!(0, again.revoked_count);
}

/// `auto_assign_seat` was previously stored and never acted on, so an
/// organization that bought seats but never assigned them by hand showed the
/// full entitlement as "available" forever. Allocation fills the free seats
/// from the roster and stops exactly at the purchased count.
#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn admin_seat_allocation_fills_free_seats_and_stops_at_capacity() {
    let members: Vec<String> = (2..=6).map(|index| index.to_string()).collect();
    let member_refs: Vec<&str> = members.iter().map(String::as_str).collect();
    let (pool, store) = isolated_store(&member_refs).await;
    // 5 members, 3 purchased seats: this is the normal commercial shape.
    seed_team_subscription(&pool, "sub-admin-allocate", ORGANIZATION, 3, "strict").await;

    let granted = store
        .allocate_admin_team_seats(AdminAllocateTeamSeatsCommand {
            subject: operator(),
            organization_id: ORGANIZATION.to_owned(),
            requested_at: "2026-02-05T00:00:00Z".to_owned(),
        })
        .await
        .expect("allocate free seats");
    assert_eq!(3, granted.len(), "allocation must stop at seats_purchased");

    // Idempotent: no free seat remains, so a second sweep grants nothing.
    let again = store
        .allocate_admin_team_seats(AdminAllocateTeamSeatsCommand {
            subject: operator(),
            organization_id: ORGANIZATION.to_owned(),
            requested_at: "2026-02-05T00:00:01Z".to_owned(),
        })
        .await
        .expect("allocate free seats again");
    assert!(again.is_empty());

    let page = store
        .list_admin_team_seats(ListAdminTeamSeatsQuery {
            subject: operator(),
            organization_id: ORGANIZATION.to_owned(),
            q: None,
            source: None,
            state: None,
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect("list allocated seats");
    assert_eq!(3, page.items.len());
    // Every licensed member is an actual organization member.
    for item in &page.items {
        assert!(
            members.contains(&item.user_id),
            "unexpected seat holder {}",
            item.user_id
        );
    }
}
