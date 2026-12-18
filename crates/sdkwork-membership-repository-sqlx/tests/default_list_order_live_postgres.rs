//! Default list order contracts for the membership console read models.
//!
//! The enterprise console calls `teamSeats.list`, `packages.list`,
//! `packageGroups.list`, `plans.list` and `teamSubscriptions.list` without a
//! sort parameter. Membership catalog lists keep an operator-configured order
//! (`sortWeight`, `rank`) first and fall back to the newest row on ties; record
//! lists (seats, points history) are newest-first on `(created_at, id)`.
//!
//! Run with:
//!
//! ```text
//! SDKWORK_DATABASE_TEST_POSTGRES_URL=postgres://... \
//!   cargo test -p sdkwork-membership-repository-sqlx --test default_list_order_live_postgres -- --ignored
//! ```

use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};

use sdkwork_membership_repository_sqlx::{
    AdminMembershipStore, AdminMembershipSubject, AppMembershipListQuery,
    AppMembershipPointsHistoryQuery, AppMembershipStore, AppMembershipSubject,
    AppMembershipTeamScope, ListAdminMembershipPackageGroupsQuery,
    ListAdminMembershipPackagesQuery, ListAdminMembershipPlansQuery, ListAdminTeamSeatsQuery,
    PostgresCommerceMembershipStore, TeamSeatsQuery,
};
use sqlx::postgres::PgConnectOptions;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;

static SCHEMA_SEQUENCE: AtomicU64 = AtomicU64::new(0);

const TENANT: i64 = 100_001;
const ORGANIZATION: &str = "920003";
const POINTS_USER: i64 = 42;

fn database_url() -> String {
    std::env::var("SDKWORK_DATABASE_TEST_POSTGRES_URL")
        .or_else(|_| std::env::var("SDKWORK_DATABASE_URL"))
        .expect("SDKWORK_DATABASE_TEST_POSTGRES_URL is required")
}

fn operator() -> AdminMembershipSubject {
    AdminMembershipSubject {
        tenant_id: TENANT,
        organization_id: 0,
        operator_id: 1,
        operator_type: 1,
    }
}

async fn isolated_store() -> (PgPool, PostgresCommerceMembershipStore) {
    let url = database_url();
    let sequence = SCHEMA_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let schema = format!("membership_list_order_{}_{}", std::process::id(), sequence);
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
            .expect("apply membership migration");
    }
    // The repository's checked-in DDL baseline predates the storefront
    // visibility columns/tables that the production queries already reference
    // (a pre-existing schema-parity gap outside this list-order change). Add
    // them to the isolated test schema so the real list queries can execute.
    sqlx::raw_sql(
        "ALTER TABLE membership_plan ADD COLUMN IF NOT EXISTS visible_on_storefront BOOLEAN NOT NULL DEFAULT TRUE; \
         CREATE TABLE IF NOT EXISTS membership_catalog_visibility (\
             tenant_id TEXT NOT NULL, \
             organization_id TEXT NOT NULL DEFAULT '0', \
             audience TEXT NOT NULL, \
             visible BOOLEAN NOT NULL DEFAULT TRUE\
         );",
    )
    .execute(&pool)
    .await
    .expect("add the current catalog visibility schema to the test schema");
    admin.close().await;
    let store = PostgresCommerceMembershipStore::new(pool.clone());
    (pool, store)
}

async fn seed_plan(pool: &PgPool, id: &str, name: &str, rank: i32, created_at: &str) {
    sqlx::query(
        "INSERT INTO membership_plan \
             (id, tenant_id, organization_id, category, audience, plan_no, plan_code, name, \
              rank, sort_weight, status, created_at, updated_at) \
         VALUES ($1, '100001', '0', 'token', 'team', $1, $1, $2, $3, 0, 'active', \
                 CAST($4 AS TIMESTAMPTZ), CAST($4 AS TIMESTAMPTZ))",
    )
    .bind(id)
    .bind(name)
    .bind(rank)
    .bind(created_at)
    .execute(pool)
    .await
    .expect("insert membership plan");
}

async fn seed_plan_version(pool: &PgPool, id: &str, plan_id: &str, created_at: &str) {
    sqlx::query(
        "INSERT INTO membership_plan_version \
             (id, tenant_id, organization_id, plan_id, version_no, title, description, \
              lifecycle_status, effective_from, published_at, created_at, updated_at) \
         VALUES ($1, '100001', '0', $2, 'v1', 'Plan version', NULL, 'published', \
                 CAST($3 AS TIMESTAMPTZ), CAST($3 AS TIMESTAMPTZ), \
                 CAST($3 AS TIMESTAMPTZ), CAST($3 AS TIMESTAMPTZ))",
    )
    .bind(id)
    .bind(plan_id)
    .bind(created_at)
    .execute(pool)
    .await
    .expect("insert membership plan version");
}

async fn seed_benefit(
    pool: &PgPool,
    id: &str,
    plan_id: &str,
    plan_version_id: &str,
    name: &str,
    created_at: &str,
) {
    sqlx::query(
        "INSERT INTO membership_benefit_definition \
             (id, tenant_id, organization_id, benefit_code, name, benefit_type, status, \
              created_at, updated_at) \
         VALUES ($1, '100001', '0', $1, $2, 'feature', 'active', \
                 CAST($3 AS TIMESTAMPTZ), CAST($3 AS TIMESTAMPTZ))",
    )
    .bind(id)
    .bind(name)
    .bind(created_at)
    .execute(pool)
    .await
    .expect("insert benefit definition");
    sqlx::query(
        "INSERT INTO membership_plan_benefit \
             (id, tenant_id, organization_id, plan_id, plan_version_id, benefit_id, \
              benefit_code, grant_quantity, sort_weight, status, created_at, updated_at) \
         VALUES ($1, '100001', '0', $2, $3, $1, $1, '1', 3, 'active', \
                 CAST($4 AS TIMESTAMPTZ), CAST($4 AS TIMESTAMPTZ))",
    )
    .bind(id)
    .bind(plan_id)
    .bind(plan_version_id)
    .bind(created_at)
    .execute(pool)
    .await
    .expect("insert plan benefit");
}

async fn seed_group(
    pool: &PgPool,
    id: &str,
    external_id: i32,
    name: &str,
    sort_weight: i32,
    created_at: &str,
) {
    sqlx::query(
        "INSERT INTO membership_package_group \
             (id, tenant_id, organization_id, category, audience, external_id, group_no, \
              name, description, billing_cycle, duration_days, display_channel, sort_weight, \
              status, created_at, updated_at) \
         VALUES ($1, '100001', '0', 'token', 'team', $2, $1, $3, NULL, 'month', 30, 'all', \
                 $4, 'active', CAST($5 AS TIMESTAMPTZ), CAST($5 AS TIMESTAMPTZ))",
    )
    .bind(id)
    .bind(external_id)
    .bind(name)
    .bind(sort_weight)
    .bind(created_at)
    .execute(pool)
    .await
    .expect("insert membership package group");
}

async fn seed_package(
    pool: &PgPool,
    id: &str,
    external_id: i32,
    group_id: &str,
    name: &str,
    sort_weight: i32,
    created_at: &str,
) {
    sqlx::query(
        "INSERT INTO membership_package \
             (id, tenant_id, organization_id, category, audience, external_id, package_no, \
              package_group_id, plan_id, name, price_amount, currency_code, price_unit, \
              duration_days, recurrence_cycle, sort_weight, recommended, status, tags, \
              created_at, updated_at) \
         VALUES ($1, '100001', '0', 'token', 'team', $2, $1, $3, 'plan-order', $4, '99', \
                 'CNY', 'seat', 30, 'month', $5, 0, 'active', '[]'::jsonb, \
                 CAST($6 AS TIMESTAMPTZ), CAST($6 AS TIMESTAMPTZ))",
    )
    .bind(id)
    .bind(external_id)
    .bind(group_id)
    .bind(name)
    .bind(sort_weight)
    .bind(created_at)
    .execute(pool)
    .await
    .expect("insert membership package");
}

async fn seed_seat(pool: &PgPool, id: &str, seat_no: i32, user_id: &str, created_at: &str) {
    sqlx::query(
        "INSERT INTO membership_seat_assignment \
             (id, uuid, tenant_id, organization_id, subscription_id, seat_no, user_id, \
              membership_id, state, assigned_by_user_id, assigned_at, created_at, updated_at) \
         VALUES ($1, NULL, '100001', '920003', 'order-subscription', $2, $3, NULL, \
                 'active', '1', CAST($4 AS TIMESTAMPTZ), CAST($4 AS TIMESTAMPTZ), \
                 CAST($4 AS TIMESTAMPTZ))",
    )
    .bind(id)
    .bind(seat_no)
    .bind(user_id)
    .bind(created_at)
    .execute(pool)
    .await
    .expect("insert seat assignment");
}

async fn seed_point_entry(pool: &PgPool, id: i64, created_at: &str) {
    let uuid = format!("order-uuid-{id}");
    let business_no = format!("order-business-{id}");
    let idempotency_key = format!("order-idempotency-{id}");
    sqlx::query(
        "INSERT INTO membership_points_ledger \
             (id, uuid, tenant_id, organization_id, account_id, owner_type, owner_id, \
              asset_code, currency_code, entry_type, direction, amount, balance_before, \
              balance_after, business_type, business_no, request_no, idempotency_key, \
              source_type, trace_id, created_at) \
         VALUES ($1, $2, 100001, 0, 999, 'USER', 42, 'points', 'POINT', 'EARN', 'credit', \
                 10, 0, 10, 'adjust', $3, $3, $4, 'manual', 'test-trace', \
                 CAST($5 AS TIMESTAMPTZ))",
    )
    .bind(id)
    .bind(uuid)
    .bind(business_no)
    .bind(idempotency_key)
    .bind(created_at)
    .execute(pool)
    .await
    .expect("insert points ledger entry");
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn catalog_list_defaults_keep_configured_order_and_fall_back_to_newest() {
    let (pool, store) = isolated_store().await;

    // Plans: configured tier rank stays primary; tied ranks fall back to newest.
    seed_plan(
        &pool,
        "plan-benefit",
        "Benefit plan",
        9,
        "2026-01-01T00:00:00Z",
    )
    .await;
    seed_plan_version(
        &pool,
        "plan-benefit-v1",
        "plan-benefit",
        "2026-01-01T00:00:00Z",
    )
    .await;
    seed_plan(
        &pool,
        "plan-order",
        "Configured rank",
        1,
        "2026-01-01T00:00:00Z",
    )
    .await;
    seed_plan(
        &pool,
        "plan-rank-old",
        "Older tied rank",
        2,
        "2026-01-01T00:00:00Z",
    )
    .await;
    seed_plan(
        &pool,
        "plan-rank-new",
        "Newer tied rank",
        2,
        "2026-02-01T00:00:00Z",
    )
    .await;

    // Groups: configured sortWeight stays primary; equal weights pick the newer.
    seed_group(
        &pool,
        "group-weight-1",
        601,
        "Configured first",
        1,
        "2026-01-01T00:00:00Z",
    )
    .await;
    seed_group(
        &pool,
        "group-weight-2-old",
        602,
        "Older tied weight",
        2,
        "2026-01-01T00:00:00Z",
    )
    .await;
    seed_group(
        &pool,
        "group-weight-2-new",
        603,
        "Newer tied weight",
        2,
        "2026-02-01T00:00:00Z",
    )
    .await;

    // Packages: group weight, then package weight, then newest tie-break.
    seed_package(
        &pool,
        "pkg-group-low",
        1001,
        "group-weight-1",
        "Low package weight",
        1,
        "2026-01-01T00:00:00Z",
    )
    .await;
    seed_package(
        &pool,
        "pkg-tie-new",
        1002,
        "group-weight-1",
        "Newer tied package weight",
        2,
        "2026-02-01T00:00:00Z",
    )
    .await;
    seed_package(
        &pool,
        "pkg-tie-old",
        1003,
        "group-weight-1",
        "Older tied package weight",
        2,
        "2026-01-01T00:00:00Z",
    )
    .await;
    seed_package(
        &pool,
        "pkg-group-2-new",
        1004,
        "group-weight-2-new",
        "Newer group package",
        1,
        "2026-01-03T00:00:00Z",
    )
    .await;
    seed_package(
        &pool,
        "pkg-group-2-old",
        1005,
        "group-weight-2-old",
        "Older group package",
        1,
        "2026-01-02T00:00:00Z",
    )
    .await;

    // Benefits list: same configured sortWeight, newest first.
    seed_benefit(
        &pool,
        "benefit-older",
        "plan-benefit",
        "plan-benefit-v1",
        "Older benefit",
        "2026-01-01T00:00:00Z",
    )
    .await;
    seed_benefit(
        &pool,
        "benefit-newer",
        "plan-benefit",
        "plan-benefit-v1",
        "Newer benefit",
        "2026-02-01T00:00:00Z",
    )
    .await;

    let catalog_query = || AppMembershipListQuery {
        page: Some(1),
        page_size: Some(20),
        cursor: None,
        category: Some("token".to_owned()),
        audience: Some("team".to_owned()),
    };

    let app_plans = store
        .load_plans(None, catalog_query())
        .await
        .expect("load app plans");
    assert_eq!(
        vec![
            "Configured rank",
            "Newer tied rank",
            "Older tied rank",
            "Benefit plan"
        ],
        app_plans
            .items
            .iter()
            .map(|plan| plan.name.as_str())
            .collect::<Vec<_>>()
    );

    let admin_plans = store
        .list_admin_membership_plans(ListAdminMembershipPlansQuery {
            subject: operator(),
            category: Some("token".to_owned()),
            audience: Some("team".to_owned()),
            purchase_model: None,
            visible_on_storefront: None,
            status: None,
            page: Some(1),
            page_size: Some(20),
            cursor: None,
        })
        .await
        .expect("load admin plans");
    assert_eq!(
        vec![
            "Configured rank",
            "Newer tied rank",
            "Older tied rank",
            "Benefit plan"
        ],
        admin_plans
            .items
            .iter()
            .map(|plan| plan.name.as_str())
            .collect::<Vec<_>>()
    );

    let app_groups = store
        .load_package_groups(None, None, false, catalog_query())
        .await
        .expect("load app package groups");
    assert_eq!(
        vec!["Configured first", "Newer tied weight", "Older tied weight"],
        app_groups
            .items
            .iter()
            .map(|group| group.name.as_str())
            .collect::<Vec<_>>()
    );

    let admin_groups = store
        .list_admin_membership_package_groups(ListAdminMembershipPackageGroupsQuery {
            subject: operator(),
            category: Some("token".to_owned()),
            audience: Some("team".to_owned()),
            status: None,
            page: Some(1),
            page_size: Some(20),
            cursor: None,
        })
        .await
        .expect("load admin package groups");
    assert_eq!(
        vec!["Configured first", "Newer tied weight", "Older tied weight"],
        admin_groups
            .items
            .iter()
            .map(|group| group.name.as_str())
            .collect::<Vec<_>>()
    );

    let app_packages = store
        .load_packages(None, None, None, catalog_query())
        .await
        .expect("load app packages");
    assert_eq!(
        vec![
            "Low package weight",
            "Newer tied package weight",
            "Older tied package weight",
            "Newer group package",
            "Older group package",
        ],
        app_packages
            .items
            .iter()
            .map(|package| package.name.as_str())
            .collect::<Vec<_>>()
    );

    let admin_packages = store
        .list_admin_membership_packages(ListAdminMembershipPackagesQuery {
            subject: operator(),
            category: Some("token".to_owned()),
            audience: Some("team".to_owned()),
            package_group_id: None,
            plan_id: None,
            status: None,
            page: Some(1),
            page_size: Some(20),
            cursor: None,
        })
        .await
        .expect("load admin packages");
    // The admin package list has no group-weight prefix: weight first, then
    // newest created_at, then descending id.
    assert_eq!(
        vec![
            "Newer group package",
            "Older group package",
            "Low package weight",
            "Newer tied package weight",
            "Older tied package weight",
        ],
        admin_packages
            .items
            .iter()
            .map(|package| package.name.as_str())
            .collect::<Vec<_>>()
    );

    let benefits = store
        .load_benefits(None, Some(9), catalog_query())
        .await
        .expect("load benefits");
    assert_eq!(
        vec!["Newer benefit", "Older benefit"],
        benefits
            .items
            .iter()
            .map(|benefit| benefit.name.as_str())
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database with the membership schema migrated"]
async fn seat_lists_and_points_keyset_default_to_newest() {
    let (pool, store) = isolated_store().await;

    seed_plan(&pool, "plan-order", "Order plan", 1, "2026-01-01T00:00:00Z").await;
    sqlx::query(
        "INSERT INTO membership_subscription \
             (id, tenant_id, organization_id, subscription_no, subject_type, subject_id, \
              owner_user_id, plan_id, package_id, current_period_id, source_order_id, status, \
              starts_at, expires_at, seats_purchased, seats_used, seat_policy, \
              auto_assign_seat, organization_binding_status, created_at, updated_at) \
         VALUES ('order-subscription', '100001', '920003', 'order-subscription', \
                 'organization', '920003', '1', 'plan-order', 'pkg-subscription', \
                 'period-subscription', 'order-subscription', 'active', \
                 '2026-01-01T00:00:00Z', '2099-01-01T00:00:00Z', 5, 2, 'strict', 1, \
                 'bound', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
    )
    .execute(&pool)
    .await
    .expect("insert team subscription");
    seed_seat(
        &pool,
        "order-seat-old",
        1,
        "user-old",
        "2026-01-01T00:00:00Z",
    )
    .await;
    seed_seat(
        &pool,
        "order-seat-new",
        2,
        "user-new",
        "2026-02-01T00:00:00Z",
    )
    .await;

    let app_scope = AppMembershipTeamScope {
        tenant_id: "100001".to_owned(),
        organization_id: ORGANIZATION.to_owned(),
        user_id: "1".to_owned(),
    };
    let app_seats = store
        .load_team_seats(TeamSeatsQuery {
            scope: app_scope,
            q: None,
            source: None,
            state: None,
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect("load app seats");
    assert_eq!(
        vec!["user-new", "user-old"],
        app_seats
            .items
            .iter()
            .map(|seat| seat.user_id.as_str())
            .collect::<Vec<_>>()
    );

    let admin_seats = store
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
        .expect("load admin seats");
    assert_eq!(
        vec!["user-new", "user-old"],
        admin_seats
            .items
            .iter()
            .map(|seat| seat.user_id.as_str())
            .collect::<Vec<_>>()
    );

    // Deliberately make the ledger id order differ from created_at order: an
    // id-only cursor would skip rows. The keyset must resume on the
    // (created_at DESC, id DESC) tuple while the cursor stays the row id.
    seed_point_entry(&pool, 100, "2026-01-03T00:00:00Z").await;
    seed_point_entry(&pool, 300, "2026-01-02T00:00:00Z").await;
    seed_point_entry(&pool, 200, "2026-01-01T00:00:00Z").await;
    let subject = AppMembershipSubject {
        tenant_id: TENANT,
        organization_id: 0,
        user_id: POINTS_USER,
    };

    let first_page = store
        .load_points_history(
            Some(subject),
            AppMembershipPointsHistoryQuery {
                page: Some(1),
                page_size: Some(3),
                cursor: None,
            },
        )
        .await
        .expect("load first points page");
    assert_eq!(
        vec!["100", "300", "200"],
        first_page
            .items
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>()
    );

    let after_first = store
        .load_points_history(
            Some(subject),
            AppMembershipPointsHistoryQuery {
                page: None,
                page_size: Some(1),
                cursor: Some("100".to_owned()),
            },
        )
        .await
        .expect("load points page after id cursor 100");
    assert_eq!(
        vec!["300"],
        after_first
            .items
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>()
    );

    let after_second = store
        .load_points_history(
            Some(subject),
            AppMembershipPointsHistoryQuery {
                page: None,
                page_size: Some(1),
                cursor: Some("300".to_owned()),
            },
        )
        .await
        .expect("load points page after id cursor 300");
    assert_eq!(
        vec!["200"],
        after_second
            .items
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>()
    );
}
