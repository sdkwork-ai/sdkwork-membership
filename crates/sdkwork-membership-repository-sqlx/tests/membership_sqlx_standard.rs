//! Source-level regression guards for the PostgreSQL membership repository.
//!
//! Live PostgreSQL integration belongs to the database lifecycle/repository gate. These fast
//! checks keep naming, ownership, transaction, and HTTP contract invariants visible in every
//! workspace test run without treating SQLite as authoritative-server evidence.

const POSTGRES_SOURCE: &str = include_str!("../src/postgres.rs");
const LIB_SOURCE: &str = include_str!("../src/lib.rs");
const TYPES_SOURCE: &str = include_str!("../src/types.rs");
const APP_ROUTER_SOURCE: &str =
    include_str!("../../sdkwork-routes-membership-app-api/src/router.rs");
const BACKEND_ROUTER_SOURCE: &str =
    include_str!("../../sdkwork-routes-membership-backend-api/src/admin_router.rs");
const POSTGRES_BASELINE: &str =
    include_str!("../../../database/ddl/baseline/postgres/0001_membership_baseline.sql");
const PACKAGE_DISCOUNT_MIGRATION_UP: &str =
    include_str!("../../../database/migrations/postgres/0002_membership_package_discount.up.sql");
const PACKAGE_DISCOUNT_MIGRATION_DOWN: &str =
    include_str!("../../../database/migrations/postgres/0002_membership_package_discount.down.sql");
const TEAM_SEATS_MIGRATION_UP: &str =
    include_str!("../../../database/migrations/postgres/0004_membership_team_seats.up.sql");
const TEAM_SEATS_MIGRATION_DOWN: &str =
    include_str!("../../../database/migrations/postgres/0004_membership_team_seats.down.sql");
const TEAM_SEAT_SUSPENSION_MIGRATION_UP: &str = include_str!(
    "../../../database/migrations/postgres/0014_membership_team_seat_suspension.up.sql"
);
const TEAM_SEAT_SUSPENSION_MIGRATION_DOWN: &str = include_str!(
    "../../../database/migrations/postgres/0014_membership_team_seat_suspension.down.sql"
);
const TEAM_SEAT_CLAIMS_SOURCE: &str = include_str!("../src/team_seat_claims.rs");
const MEMBERSHIP_SERVICE_HOST_SOURCE: &str =
    include_str!("../../sdkwork-membership-service-host/src/lib.rs");
const TEAM_SEAT_CLAIMS_MIGRATION_UP: &str =
    include_str!("../../../database/migrations/postgres/0015_membership_team_seat_claims.up.sql");
const TEAM_SEAT_CLAIMS_MIGRATION_DOWN: &str =
    include_str!("../../../database/migrations/postgres/0015_membership_team_seat_claims.down.sql");
const TEAM_SEED: &str = include_str!("../../../database/seeds/common/002_team_catalog.sql");
const APP_OPENAPI_SOURCE: &str =
    include_str!("../../../apis/app-api/membership/membership-app-api.openapi.json");
const BACKEND_OPENAPI_SOURCE: &str =
    include_str!("../../../apis/backend-api/membership/membership-backend-api.openapi.json");
const TEAM_SEAT_ASSIGNMENT_SDK_TYPE: &str = include_str!(
    "../../../sdks/sdkwork-membership-app-sdk/sdkwork-membership-app-sdk-typescript/generated/server-openapi/src/types/team-seat-assignment.ts"
);
const TEAM_SEAT_RECONCILIATION_SDK_TYPE: &str = include_str!(
    "../../../sdks/sdkwork-membership-app-sdk/sdkwork-membership-app-sdk-typescript/generated/server-openapi/src/types/team-seat-reconciliation.ts"
);
const ADMIN_TEAM_SEAT_ITEM_SDK_TYPE: &str = include_str!(
    "../../../sdks/sdkwork-membership-backend-sdk/sdkwork-membership-backend-sdk-typescript/generated/server-openapi/src/types/admin-team-seat-item.ts"
);

#[test]
fn repository_exposes_only_the_authoritative_postgres_store() {
    assert!(POSTGRES_SOURCE.contains("pub struct PostgresCommerceMembershipStore"));
    assert!(LIB_SOURCE.contains("pub use postgres::PostgresCommerceMembershipStore"));
    assert!(!LIB_SOURCE.to_ascii_lowercase().contains("sqlite"));

    for banned in [
        "AppVip",
        "AdminVip",
        "SubmitVip",
        "SqliteCommerceMembershipStore",
        "PostgresAppVipStore",
        "vip_membership",
        "seed-product-vip-membership",
    ] {
        for (name, source) in [
            ("lib.rs", LIB_SOURCE),
            ("types.rs", TYPES_SOURCE),
            ("postgres.rs", POSTGRES_SOURCE),
            ("app router", APP_ROUTER_SOURCE),
            ("backend router", BACKEND_ROUTER_SOURCE),
        ] {
            assert!(
                !source.contains(banned),
                "{name} must not contain retired membership fragment {banned}",
            );
        }
    }
}

#[test]
fn routers_keep_canonical_paths_and_http_semantics() {
    for source in [APP_ROUTER_SOURCE, BACKEND_ROUTER_SOURCE] {
        assert!(!source.contains("/vip"));
        assert!(!source.contains("/billing"));
        assert!(!source.contains("alias = \"pageSize\""));
        assert!(!source.contains("alias = \"userId\""));
        assert!(!source.contains("alias = \"membershipId\""));
    }

    assert!(APP_ROUTER_SOURCE.contains("/app/v3/api/memberships/package_groups/{packageGroupId}"));
    assert!(APP_ROUTER_SOURCE.contains("/app/v3/api/memberships/packages/{packageId}"));
    assert!(BACKEND_ROUTER_SOURCE.contains("/backend/v3/api/memberships/plans/{planId}"));
    assert!(
        BACKEND_ROUTER_SOURCE.contains("/backend/v3/api/memberships/members/{membershipId}/status")
    );
    assert!(APP_ROUTER_SOURCE.matches("finish_api_created(").count() >= 3);
    assert!(BACKEND_ROUTER_SOURCE.matches("finish_api_created(").count() >= 3);
    assert!(
        BACKEND_ROUTER_SOURCE
            .matches("finish_api_no_content(")
            .count()
            >= 3
    );
}

#[test]
fn fulfillment_stays_order_led_and_transactionally_idempotent() {
    for forbidden in [
        "INSERT INTO commerce_order",
        "INSERT INTO commerce_payment_intent",
        "method_alias",
        "wechatpay",
    ] {
        assert!(!POSTGRES_SOURCE.contains(forbidden));
    }
    assert!(POSTGRES_SOURCE.contains("FROM membership_subscription ms"));
    assert!(POSTGRES_SOURCE.contains("async fn fulfill_purchase_by_order"));
    assert!(POSTGRES_SOURCE.contains("SELECT pg_advisory_xact_lock($1)"));
    assert!(POSTGRES_SOURCE.contains("AND mp.source_order_id = $4"));
    assert!(!BACKEND_ROUTER_SOURCE.contains("purchases/fulfillments"));
    assert!(!BACKEND_ROUTER_SOURCE.contains("MEMBERSHIP_FULFILL_ALLOW_INSECURE"));
}

#[test]
fn postgres_baseline_covers_membership_tables_only() {
    for table in [
        "membership_plan",
        "membership_plan_version",
        "membership_benefit_definition",
        "membership_plan_benefit",
        "membership_package_group",
        "membership_package",
        "membership_subscription",
        "membership_period",
        "membership_points_account",
        "membership_points_ledger",
        "membership_entitlement_account",
        "membership_entitlement_grant",
        "membership_entitlement_ledger_entry",
        "membership_privilege_usage",
        "membership_daily_reward",
    ] {
        assert!(
            POSTGRES_BASELINE.contains(&format!("CREATE TABLE IF NOT EXISTS {table}")),
            "PostgreSQL baseline must create {table}",
        );
    }

    for table in [
        "commerce_order",
        "commerce_order_item",
        "commerce_order_amount_breakdown",
        "commerce_payment_method",
        "commerce_payment_intent",
        "commerce_payment_attempt",
    ] {
        assert!(
            !POSTGRES_BASELINE.contains(&format!("CREATE TABLE IF NOT EXISTS {table}")),
            "Membership baseline must not create external table {table}",
        );
    }
}

#[test]
fn membership_package_discount_column_is_persisted_and_validated() {
    assert!(
        POSTGRES_BASELINE.contains("discount              BIGINT NOT NULL DEFAULT 100"),
        "membership baseline must declare the package discount column with a 100 default"
    );
    assert!(
        POSTGRES_BASELINE.contains("ck_membership_package_discount_range"),
        "membership baseline must constrain the package discount to 1-100"
    );
    assert!(
        POSTGRES_BASELINE.contains("ADD COLUMN discount BIGINT NOT NULL DEFAULT 100"),
        "membership baseline must backfill the discount column for existing installs"
    );
    assert!(
        POSTGRES_SOURCE.contains("COALESCE(discount, 100)::bigint AS discount"),
        "admin package reads must fall back to no discount (100) for legacy rows"
    );
    assert!(
        PACKAGE_DISCOUNT_MIGRATION_UP.contains("ADD COLUMN IF NOT EXISTS discount"),
        "the 0002 up migration must add the discount column idempotently"
    );
    assert!(
        PACKAGE_DISCOUNT_MIGRATION_DOWN.contains("DROP COLUMN IF EXISTS discount"),
        "the 0002 down migration must remove the discount column"
    );
    assert!(
        PACKAGE_DISCOUNT_MIGRATION_DOWN
            .contains("DROP CONSTRAINT IF EXISTS ck_membership_package_discount_range"),
        "the 0002 down migration must drop the discount range constraint"
    );
}

#[test]
fn seeds_cover_membership_flows_without_order_or_payment_rows() {
    let seeds = format!(
        "{}\n{}",
        include_str!("../../../database/seeds/common/001_catalog.sql"),
        include_str!("../../../database/fixtures/002_dev_demo.sql"),
    );
    for table in [
        "membership_subscription",
        "membership_period",
        "membership_points_account",
        "membership_points_ledger",
        "membership_entitlement_account",
        "membership_entitlement_grant",
        "membership_entitlement_ledger_entry",
        "membership_privilege_usage",
    ] {
        assert!(seeds.contains(&format!("INSERT INTO {table}")));
    }
    for table in [
        "commerce_order",
        "commerce_order_item",
        "commerce_payment_method",
        "commerce_payment_intent",
    ] {
        assert!(!seeds.contains(&format!("INSERT INTO {table}")));
    }
}

#[test]
fn point_queries_use_tenant_scoped_account_tables() {
    let source = POSTGRES_SOURCE.replace("\r\n", "\n");
    assert!(source.contains("FROM membership_points_account\n"));
    assert!(source.contains("FROM membership_points_ledger\n"));
    assert!(source.contains("owner_type = 'USER'"));
    assert!(source.contains("tenant_id = CAST($1 AS BIGINT)"));
    assert!(source.contains("organization_id = CAST($2 AS BIGINT)"));
    assert!(source.contains("owner_id = CAST($3 AS BIGINT)"));
    assert!(!source.contains("membership_points_ledger_entry"));
}

#[test]
fn organization_login_binds_membership_facts_to_its_own_organization() {
    let postgres = POSTGRES_SOURCE.replace("\r\n", "\n");
    let coupon = include_str!("../src/coupon_subscription_revoke.rs").replace("\r\n", "\n");
    let refund = include_str!("../src/purchase_refund.rs").replace("\r\n", "\n");
    // The only tenant-global fallback is the declared read-only product
    // catalog (membership plan/package/package-group, API_SPEC section
    // 10.4.2, specs/organization-global-fallback.json). Strip exactly those
    // catalog predicates before the business-fact widening scan so the scan
    // keeps guarding subscriptions, periods, entitlements, points and usage.
    let postgres_business = postgres
        .replace("OR p.organization_id = '0'", "")
        .replace("OR g.organization_id = '0'", "")
        .replace("OR organization_id = '0'", "");
    assert_eq!(postgres.matches("OR p.organization_id = '0'").count(), 11);
    assert_eq!(postgres.matches("OR g.organization_id = '0'").count(), 5);
    assert_eq!(postgres.matches("OR organization_id = '0'").count(), 4);

    // `organization_id` is the sentinel `0` for a TENANT login and the
    // organization id for an ORGANIZATION login. Subscriptions, periods,
    // points, entitlements and usage rows are business facts, so the resolved
    // scope is bound exactly and an organization login never widens into the
    // tenant-global `0` bucket (API_SPEC §10.4.2).
    for (name, source) in [
        ("coupon_subscription_revoke.rs", coupon.as_str()),
        ("purchase_refund.rs", refund.as_str()),
        ("postgres.rs", postgres_business.as_str()),
    ] {
        for widened in [
            "organization_id = '0' OR",
            "organization_id = 0 OR",
            "OR organization_id = '0'",
            "OR organization_id = 0",
            "!= '0' AND m.organization_id = '0'",
        ] {
            assert!(
                !source.contains(widened),
                "{name} must not widen an organization predicate to the tenant-global sentinel: {widened}",
            );
        }
    }

    for (name, source, exact) in [
        (
            "postgres.rs",
            postgres.as_str(),
            "AND m.organization_id = CAST($2 AS TEXT)",
        ),
        (
            "postgres.rs",
            postgres.as_str(),
            "AND organization_id = CAST($2 AS BIGINT)",
        ),
        (
            "postgres.rs",
            postgres.as_str(),
            "AND p.organization_id = CAST($2 AS TEXT)",
        ),
        (
            "postgres.rs",
            postgres.as_str(),
            "AND organization_id = $4\n",
        ),
        (
            "postgres.rs",
            postgres.as_str(),
            "AND (\n                  organization_id = CAST($14 AS TEXT)\n                  OR subject_id = CAST($15 AS TEXT)\n              )",
        ),
        (
            "coupon_subscription_revoke.rs",
            coupon.as_str(),
            "AND ms.organization_id = CAST($4 AS TEXT)",
        ),
        (
            "purchase_refund.rs",
            refund.as_str(),
            // A team row keys `organization_id` on the raw IAM subject while a
            // personal/legacy row carries the numeric scope. The refund snapshot
            // therefore binds both server-resolved planes; the `ms.id` predicate
            // above still confines the read to the one subscription.
            "AND ms.organization_id IN (CAST($3 AS TEXT), CAST($4 AS TEXT))",
        ),
    ] {
        assert!(
            source.contains(exact),
            "{name} must bind the resolved organization scope exactly: {exact}",
        );
    }
}

#[test]
fn plan_rank_and_storage_id_queries_keep_distinct_bindings() {
    let source = POSTGRES_SOURCE.replace("\r\n", "\n");
    assert!(source.contains("AND CAST(p.rank AS INTEGER) = $3"));
    assert!(source.contains("WHERE p.id = $1"));
    assert!(source.contains(
        "let rows = sqlx::query(LOAD_MEMBERSHIP_PLAN_BY_RANK)\n        .bind(DEFAULT_CATALOG_TENANT_ID)\n        .bind(DEFAULT_CATALOG_ORGANIZATION_ID)\n        .bind(rank)",
    ));
    assert!(source.contains(
        "let rows = sqlx::query(LOAD_MEMBERSHIP_PLAN_BY_STORAGE_ID)\n        .bind(&package.plan_storage_id)",
    ));
}

#[test]
fn team_seat_licensing_is_persisted_and_transactionally_guarded() {
    // Normalized source for the multi-line literals below; a CRLF checkout
    // would otherwise never match a `\n`-joined expectation.
    let normalized = POSTGRES_SOURCE.replace("\r\n", "\n");
    let normalized = normalized.as_str();
    // Seat ledger table: created by the baseline and the 0004 migration,
    // removable by the down migration.
    assert!(POSTGRES_BASELINE.contains("CREATE TABLE IF NOT EXISTS membership_seat_assignment"));
    assert!(
        TEAM_SEATS_MIGRATION_UP.contains("CREATE TABLE IF NOT EXISTS membership_seat_assignment")
    );
    assert!(TEAM_SEATS_MIGRATION_DOWN.contains("DROP TABLE IF EXISTS membership_seat_assignment"));
    assert!(POSTGRES_SOURCE.contains("INSERT INTO membership_seat_assignment"));
    assert!(POSTGRES_SOURCE.contains("UPDATE membership_seat_assignment"));

    // Team fulfillment binds the subscription to the IAM organization subject.
    assert!(POSTGRES_SOURCE.contains("'organization', CAST($5 AS TEXT)"));
    // The grant path supplies `grace_until` explicitly so an operator trial can
    // end at `expires_at` with no renewal grace; the paid path still binds a
    // seven-day grace instant computed by the caller.
    assert!(POSTGRES_SOURCE.contains("$21::timestamptz, 0, $19, 0, 'strict', 1"));
    assert!(POSTGRES_SOURCE.contains("AND ms.subject_type = 'organization'"));
    assert!(POSTGRES_SOURCE.contains("AND ms.subject_id = CAST($2 AS TEXT)"));
    assert!(POSTGRES_SOURCE.contains("seat_purchase"));

    // Seat-capacity guard: every stored policy (including the legacy
    // flex_overflow value) is capped at seats_purchased.
    assert!(POSTGRES_SOURCE.contains("if row.seats_used >= row.seats_purchased"));
    assert!(
        !POSTGRES_SOURCE
            .contains("row.seat_policy == \"strict\" && row.seats_used >= row.seats_purchased"),
        "flex_overflow must not grant an allocation exception"
    );
    assert!(POSTGRES_SOURCE.contains("if row.seats_purchased <= 0 {"));
    assert!(POSTGRES_SOURCE.contains("let max_seat = row.seats_purchased;"));
    assert!(POSTGRES_SOURCE.contains("seat_capacity_exceeded"));
    assert!(
        POSTGRES_SOURCE.contains("seats_used exceeds seats_purchased while switching to strict")
    );
    // Single release is source-claim driven: an AUTO claim blocks it, DIRECT
    // removes only its own claim (another source keeps the grant), and the
    // remaining/closed grant count is recounted from the ledger.
    assert!(POSTGRES_SOURCE.contains("crate::team_seat_claims::release_team_seat_for_user("));
    assert!(TEAM_SEAT_CLAIMS_SOURCE.contains("seat_auto_assigned"));
    assert!(TEAM_SEAT_CLAIMS_SOURCE.contains("SET seats_used = $1"));

    // Policy updates may not enable flex_overflow; the legacy value stays
    // readable for overviews. Renewal/upgrade SQL never assigns a seat total.
    assert!(POSTGRES_SOURCE.contains("validate_membership_seat_policy_update(&seat_policy)?;"));
    assert!(TYPES_SOURCE
        .contains("pub const MEMBERSHIP_SEAT_POLICY_UPDATES: [&str; 1] = [\"strict\"];"));
    assert!(!POSTGRES_SOURCE.contains("WHEN $17 THEN $18"));
    assert!(!POSTGRES_SOURCE.contains("ELSE seats_purchased"));

    // Repeat assign returns the existing active row under the same
    // subscription+user predicate, and a missing active assignment releases
    // idempotently instead of failing.
    assert!(normalized.contains(
        "CAST(sa.id AS TEXT) AS id,\n            sa.user_id,\n            sa.membership_id,\n            CAST(sa.seat_no AS INTEGER) AS seat_no,\n            CAST(sa.assigned_at AS TEXT) AS assigned_at"
    ));
    assert!(POSTGRES_SOURCE.contains("crate::team_seat_claims::assert_direct_claim("));
    assert!(TEAM_SEAT_CLAIMS_SOURCE.contains("let Some(assignment) = assignment else {"));
    assert!(POSTGRES_SOURCE.contains("crate::shared::resolve_renewal_seat_quantity("));

    // Concurrency: one advisory xact lock per subscription id.
    assert!(POSTGRES_SOURCE.contains("pg_advisory_xact_lock"));
    assert!(POSTGRES_SOURCE.contains("membership-team-seat:"));

    // Audit actions written by the seat lifecycle.
    for action in ["seat_assign", "seat_revoke", "seat_policy", "seat_purchase"] {
        assert!(
            POSTGRES_SOURCE.contains(&format!("\"{action}\"")),
            "postgres store must write the {action} change log action",
        );
    }

    // Team entitlement grants multiply the plan quantity by the seat count;
    // subscription points are the package's per-seat amount × seats instead.
    assert!(POSTGRES_SOURCE.contains("benefit.usage_limit.unwrap_or(0).max(0) * seats"));
    assert!(POSTGRES_SOURCE.contains("package.item.seat_points_amount.max(0) * seats"));
    assert!(POSTGRES_SOURCE.contains("SUBSCRIPTION_POINTS_BENEFIT_ID"));
    assert!(POSTGRES_SOURCE
        .contains("benefit_code.eq_ignore_ascii_case(SUBSCRIPTION_POINTS_BENEFIT_CODE)"));

    // Catalog audience filters on plan, package group, and package rows.
    assert!(POSTGRES_SOURCE.contains("AND ($4 IS NULL OR p.audience = $4)"));
    assert!(POSTGRES_SOURCE.contains("AND ($6::text IS NULL OR g.audience = $6)"));
    assert!(POSTGRES_SOURCE.contains("AND p.audience = $"));
    assert!(POSTGRES_SOURCE.contains("AND g.audience = $4"));

    // IAM stays the owner: the store consumes the IAM-owned in-process port and
    // contains no IAM table SQL at all (DOMAIN_SPEC §5, MODULE_SPEC §4.2.1).
    assert!(POSTGRES_SOURCE.contains("organization_directory"));
    assert!(POSTGRES_SOURCE.contains("IamOrganizationDirectory"));
    assert!(POSTGRES_SOURCE.contains("load_active_member("));
    assert!(LIB_SOURCE.contains("IamOrganizationDirectory"));
    // The overview and the seat page return membership-owned facts only: no
    // roster read, count, or organization projection happens in the store.
    // `filter_active_member_ids(` is the one intended exception: the
    // member-removal reconciliation asks IAM which already-assigned users are
    // still active members. It never enumerates the roster.
    //
    // `list_active_members(` is the second intended exception and exists for
    // seat allocation only: filling the free seats of a purchased seat pool
    // requires walking the organization roster, because the members that should
    // be licensed are exactly the ones that hold no seat yet. The store still
    // never reads a count, an organization projection, or a member record type,
    // and it never joins IAM tables — the port owns every roster fact.
    //
    // `load_organization(` is the third intended exception and exists only for
    // the operator seat-subscription grant: an administration command must
    // verify that its target organization belongs to the caller tenant and is
    // active before writing a subscription for it. The read models still never
    // project IAM organization data.
    for removed in [
        "count_active_members(",
        "count_active_members_matching(",
        "IamOrganizationMemberRecord",
    ] {
        assert!(
            !POSTGRES_SOURCE.contains(removed),
            "postgres store must not read the IAM roster/count projection: {removed}",
        );
    }
    assert!(
        POSTGRES_SOURCE.contains("filter_active_member_ids("),
        "member-removal reconciliation must ask the IAM port which assigned users are still members",
    );
    assert!(
        POSTGRES_SOURCE.contains("load_organization("),
        "the operator grant must verify its target organization through the IAM port",
    );
    for forbidden in [
        "iam_organization",
        "iam_user",
        "INSERT INTO iam_",
        "UPDATE iam_",
        "DELETE FROM iam_",
        "membership_organization_directory",
    ] {
        for (name, source) in [("postgres.rs", POSTGRES_SOURCE), ("lib.rs", LIB_SOURCE)] {
            assert!(
                !source.contains(forbidden),
                "{name} must not read or write IAM tables: {forbidden}",
            );
        }
    }

    // Team catalog seed carries audience + per-seat pricing.
    assert!(TEAM_SEED.contains("plan-team-starter"));
    assert!(TEAM_SEED.contains("'seat'"));
    assert!(TEAM_SEED.contains("seat_points_amount"));
    assert!(TEAM_SEED.contains("seat_credit_monthly_amount"));
    assert!(TEAM_SEED.contains("seat_credit_policy_version"));
    assert!(TEAM_SEED.contains("team-credit-v1"));
}

/// Parses every `audience = 'team'` package tuple from the seed:
/// `(package id, price, seat points, monthly seat Credits, policy version,
/// seat minimum, seat maximum)`.
fn team_seed_package_rows() -> Vec<(String, i64, i64, i64, String, i64, i64)> {
    // Scope the scan to the `membership_package` INSERT: package-group rows also
    // carry `package-` ids but never sell points.
    let block = TEAM_SEED
        .split("INSERT INTO membership_package (")
        .nth(1)
        .expect("team seed must insert membership packages")
        .split("ON CONFLICT (id) DO UPDATE SET")
        .next()
        .unwrap_or_default();
    let mut rows = Vec::new();
    for chunk in block.split("('package-").skip(1) {
        if !chunk.contains("', 'team', ") {
            continue;
        }
        let id = chunk.split('\'').next().unwrap_or_default();
        let tuple = chunk.split(')').next().unwrap_or_default();
        let (before_currency, after_currency) = tuple
            .split_once(", 'CNY', 'seat', ")
            .expect("team package seed row must price per seat in CNY");
        let price = before_currency
            .rsplit(", '")
            .nth(1)
            .expect("team package seed row must carry price_amount")
            .trim_end_matches('\'')
            .trim()
            .parse::<i64>()
            .expect("team package price_amount must be a whole CNY amount");
        let mut numbers = after_currency.split(',').map(str::trim);
        let seat_min = numbers
            .next()
            .expect("team package seed row must carry seat_min")
            .parse::<i64>()
            .expect("team package seat_min must be an integer");
        let seat_max = numbers
            .next()
            .expect("team package seed row must carry seat_max")
            .parse::<i64>()
            .expect("team package seat_max must be an integer");
        let seat_points = numbers
            .next()
            .expect("team package seed row must carry seat_points_amount")
            .parse::<i64>()
            .expect("team package seat_points_amount must be an integer");
        let mut tail = tuple.rsplit(", ");
        let policy_literal = tail
            .next()
            .expect("team package seed row must carry seat_credit_policy_version");
        let monthly_credit_literal = tail
            .next()
            .expect("team package seed row must carry seat_credit_monthly_amount");
        let policy_version = policy_literal
            .trim()
            .trim_matches('\'')
            .to_owned();
        let monthly_credit = monthly_credit_literal
            .trim()
            .parse::<i64>()
            .expect("team package seat_credit_monthly_amount must be an integer");
        rows.push((
            format!("package-{id}"),
            price,
            seat_points,
            monthly_credit,
            policy_version,
            seat_min,
            seat_max,
        ));
    }
    rows
}

#[test]
fn team_packages_grant_ten_points_per_cny_of_price() {
    // Product ratio: ¥1 = 10 membership points. Every team package must credit
    // `price_amount × 10` points per seat for its own billing period, otherwise
    // the seed over-credits 5–7.5× and every team purchase loses money.
    let rows = team_seed_package_rows();
    assert_eq!(
        rows.len(),
        12,
        "the team catalog sells 4 billing cycles × 3 plans",
    );
    for (package_id, price, seat_points, _, _, _, _) in &rows {
        assert_eq!(
            *seat_points,
            *price * 10,
            "{package_id}: seat_points_amount must be ten points per CNY of price_amount",
        );
    }
    // Spot-check the per-period ladder so a wrong-but-consistent ratio (for
    // example ×1) cannot satisfy the generic guard above.
    for (package_id, expected) in [
        ("package-team-starter-monthly", 990),
        ("package-team-starter-annual", 9990),
        ("package-team-starter-quarterly", 2910),
        ("package-team-starter-single", 1090),
        ("package-team-growth-monthly", 1990),
        ("package-team-growth-annual", 19990),
        ("package-team-growth-quarterly", 5850),
        ("package-team-growth-single", 2190),
        ("package-team-scale-monthly", 3990),
        ("package-team-scale-annual", 39990),
        ("package-team-scale-quarterly", 11730),
        ("package-team-scale-single", 4390),
    ] {
        let row = rows
            .iter()
            .find(|(id, _, _, _, _, _, _)| id.as_str() == package_id)
            .unwrap_or_else(|| panic!("missing team package {package_id}"));
        assert_eq!(row.2, expected, "{package_id} seat_points_amount");
    }
}

#[test]
fn team_packages_publish_a_monthly_seat_credit_policy() {
    // A team package without both policy columns creates an active seat
    // subscription with no team-Credit cycle/posting. The availability gate
    // then rejects the first seat allocation with
    // `enterprise_service_unavailable: no_usable_token_bank_credits`. Keep the
    // sellable team catalog complete so a fresh seed cannot reproduce that state.
    let rows = team_seed_package_rows();
    assert_eq!(rows.len(), 12, "all sellable team packages must be covered");
    for (package_id, _, _, monthly_credit, policy_version, _, _) in &rows {
        assert_eq!(
            *monthly_credit, 2000,
            "{package_id}: monthly seat Credits must be configured",
        );
        assert_eq!(
            policy_version, "team-credit-v1",
            "{package_id}: seat credit policy version must be configured",
        );
    }
}

#[test]
fn team_packages_start_at_a_single_seat_for_new_purchases() {
    // A new team buyer must be able to start with one seat: the plan's price
    // already scales per seat, so a 3-seat or 5-seat floor is an unnecessary
    // purchase barrier. Renew/upgrade keep the current seat count, so this
    // floor applies to new purchases only.
    let rows = team_seed_package_rows();
    assert_eq!(rows.len(), 12, "all sellable team packages must be covered");
    for (package_id, _, _, _, _, seat_min, seat_max) in &rows {
        assert_eq!(
            *seat_min, 1,
            "{package_id}: a new team purchase must start at one seat",
        );
        assert!(
            *seat_max > *seat_min,
            "{package_id}: the seat ceiling must stay above the one-seat floor",
        );
    }
}

#[test]
fn team_seat_authorization_is_an_iam_owned_capability_decision() {
    // The capability id is IAM-owned and published; membership must reference it
    // instead of encoding the role policy (DOMAIN_SPEC §5, MODULE_SPEC §4.2.1).
    assert_eq!(
        "membership.team.seat.manage",
        sdkwork_iam_directory_repository_sqlx::organization_capability::TEAM_SEAT_MANAGE,
        "membership must consume the IAM-published seat-management capability id",
    );
    assert!(
        POSTGRES_SOURCE.contains("resolve_organization_management_scope("),
        "seat reads and writes must reach the typed IAM management-scope decision",
    );
    assert!(
        POSTGRES_SOURCE.contains("organization_capability::TEAM_SEAT_MANAGE"),
        "the port call must name the IAM capability constant, not a literal role",
    );

    for capability in [
        "organization_capability::TEAM_SEAT_MANAGE",
        "organization_capability::TEAM_SEAT_READ",
        "organization_capability::TEAM_SEAT_EXPORT",
    ] {
        assert!(
            POSTGRES_SOURCE.contains(capability)
                || TEAM_SEAT_CLAIMS_SOURCE.contains(capability),
            "membership must consume the dedicated seat capability {capability}",
        );
    }
    for call in [
        "async fn assign_team_seat_inner(",
        "async fn revoke_team_seat_inner(",
        "async fn update_team_seat_policy(",
        "async fn bind_team_subscription(",
        "async fn reconcile_team_seats(",
        "async fn allocate_seats_for_scope(",
    ] {
        let body = POSTGRES_SOURCE
            .split(call)
            .nth(1)
            .unwrap_or_else(|| panic!("missing {call}"))
            .split("\nasync fn ")
            .next()
            .unwrap_or_default();
        assert!(
            body.contains("authorize_team_seat_management(")
                || body.contains("require_full_organization_team_seat_scope("),
            "{call} must authorize through the IAM capability decision",
        );
        assert!(
            !body.contains("authorize_organization_action("),
            "{call} must not duplicate the port plumbing",
        );
    }

    // An IAM denial keeps the existing 403 reason; a port failure stays storage.
    assert!(
        POSTGRES_SOURCE.contains("CommerceServiceError::unauthorized(")
            && POSTGRES_SOURCE.contains("\"seat_management_forbidden:"),
        "an IAM denial must keep the seat_management_forbidden reason",
    );
    let authorize_block = POSTGRES_SOURCE
        .split("async fn require_team_seat_scope(")
        .nth(1)
        .unwrap_or_default()
        .split("\nasync fn ")
        .next()
        .unwrap_or_default();
    assert!(
        authorize_block.contains(".map_err(|error| {")
            && authorize_block.contains("directory_error("),
        "an IAM port failure must map through the existing directory_error helper",
    );
    assert!(
        authorize_block.contains("resolve_organization_management_scope("),
        "the helper must pass the IAM capability to the typed scope resolver",
    );

    // No role policy is left in membership: no role vocabulary, no role loader,
    // no inline `owner | admin` matrix. `membership_kind` is an IAM column and
    // must not be named by this module any more.
    for (name, source) in [
        ("postgres.rs", POSTGRES_SOURCE),
        ("types.rs", TYPES_SOURCE),
        ("lib.rs", LIB_SOURCE),
    ] {
        for banned in [
            "membership_kind",
            "load_viewer_role",
            "viewer_role",
            "require_team_seat_management",
            "membership_role_can_manage_seats",
            "MEMBERSHIP_TEAM_ROLES",
            "\"owner\" | \"admin\"",
            "owner or admin role",
        ] {
            assert!(
                !source.contains(banned),
                "{name} must not re-encode IAM role policy: {banned}",
            );
        }
    }
}

#[test]
fn app_router_exposes_team_seat_operations() {
    assert!(APP_ROUTER_SOURCE.contains("/app/v3/api/memberships/team/subscription"));
    assert!(APP_ROUTER_SOURCE.contains("/app/v3/api/memberships/team/seats"));
    assert!(APP_ROUTER_SOURCE.contains("/app/v3/api/memberships/team/seats/policy"));
    assert!(APP_ROUTER_SOURCE.contains("/app/v3/api/memberships/team/seats/reconcile"));
    assert!(APP_ROUTER_SOURCE.contains("/app/v3/api/memberships/team/seats/{userId}"));
    assert!(APP_ROUTER_SOURCE.contains("finish_api_no_content("));
    assert!(APP_ROUTER_SOURCE.contains("seat_management_forbidden"));
    assert!(APP_ROUTER_SOURCE.contains("last_seat_owner_required"));
    assert!(APP_ROUTER_SOURCE.contains("not_organization_member"));
    assert!(APP_ROUTER_SOURCE.contains("seat_already_assigned"));
    assert!(APP_ROUTER_SOURCE.contains("team_subscription_inactive"));
    // The member-removal sweep is a bodyless command that answers with the
    // membership-owned counters only.
    assert!(APP_ROUTER_SOURCE.contains("ReconcileTeamSeatsCommand"));
    assert!(APP_ROUTER_SOURCE.contains(".reconcile_team_seats("));
    assert!(APP_ROUTER_SOURCE.contains("post(reconcile_team_seats)"));
    // The organization id comes from the principal, never from a header.
    assert!(!APP_ROUTER_SOURCE.contains("x-sdkwork-organization-id"));
    assert!(!APP_ROUTER_SOURCE.contains("x-organization-id"));
    assert!(APP_ROUTER_SOURCE.contains("principal.organization_id()"));
    // Catalog reads filter by audience with a `personal` default.
    assert!(APP_ROUTER_SOURCE.contains("DEFAULT_CATALOG_AUDIENCE: &str = \"personal\""));
}

#[test]
fn package_read_models_expose_seat_pricing_metadata() {
    for column in [
        "p.audience AS package_audience",
        "p.price_unit AS package_price_unit",
        "CAST(COALESCE(p.seat_min, 1) AS INTEGER) AS seat_min",
        "CAST(COALESCE(p.seat_max, 500) AS INTEGER) AS seat_max",
        "CAST(COALESCE(p.seat_points_amount, 0) AS INTEGER) AS seat_points_amount",
        "p.recurrence_cycle AS recurrence_cycle",
        "g.audience AS audience",
        "g.billing_cycle AS billing_cycle",
        "CAST(COALESCE(g.duration_days, 0) AS INTEGER) AS duration_days",
    ] {
        assert!(
            POSTGRES_SOURCE.contains(column),
            "package reads must select {column}",
        );
    }

    for field in [
        "pub audience: String",
        "pub price_unit: String",
        "pub seat_min: i64",
        "pub seat_max: i64",
        "pub seat_points_amount: i64",
        "pub plan_id: String",
        "pub plan_rank: i64",
        "pub recurrence_cycle: Option<String>",
        "pub billing_cycle: Option<String>",
        "pub duration_days: i64",
    ] {
        assert!(
            TYPES_SOURCE.contains(field),
            "package DTOs must declare {field}",
        );
    }

    // The new int64 catalog fields must stay int64 strings on the wire.
    for field in [
        "pub seat_min: i64",
        "pub seat_max: i64",
        "pub seat_points_amount: i64",
        "pub plan_rank: i64",
    ] {
        let offset = TYPES_SOURCE
            .find(field)
            .unwrap_or_else(|| panic!("missing {field}"));
        let before = &TYPES_SOURCE[..offset];
        let attribute_line = before
            .rfind('\n')
            .map(|index| before[..index].rsplit('\n').next().unwrap_or_default())
            .unwrap_or_default();
        assert!(
            attribute_line.contains("serde_int64") || attribute_line.contains("serde(rename"),
            "{field} must serialize through serde_int64 per API_SPEC 13.6; found attribute line {attribute_line:?}",
        );
    }
}

/// Body of one store function, used to prove the sweep semantics are local to
/// the reconcile path instead of being inferred from the whole file.
fn reconcile_body() -> &'static str {
    POSTGRES_SOURCE
        .split("async fn reconcile_team_seats(")
        .nth(1)
        .expect("postgres store must expose a reconcile_team_seats function")
        .split("\nasync fn ")
        .next()
        .unwrap_or_default()
}

#[test]
fn organization_seat_reconciliation_is_comprehensive_and_idempotent() {
    let body = reconcile_body();

    // Authorization first: reconciliation is an organization-wide operation.
    assert!(body.contains("require_full_organization_team_seat_scope("));
    assert!(body.contains("organization_capability::TEAM_SEAT_MANAGE"));

    // Resolves ONLY an active|grace_period team subscription; no subscription is
    // the 409 `team_subscription_inactive` conflict.
    assert!(POSTGRES_SOURCE.contains("const LOAD_RECONCILABLE_TEAM_SUBSCRIPTION_ROW"));
    assert!(POSTGRES_SOURCE.contains("AND ms.status IN ('active', 'grace_period')"));
    assert!(body.contains("LOAD_RECONCILABLE_TEAM_SUBSCRIPTION_ROW"));
    assert!(body
        .contains("\"team_subscription_inactive: organization has no active team subscription\""));

    // One transaction with the per-subscription advisory xact lock.
    assert!(body.contains("pool.begin().await"));
    assert!(body.contains("tx.commit()"));
    assert!(body.contains("pg_advisory_xact_lock"));
    assert!(body.contains("membership-team-seat:{subscription_id}"));

    // The comprehensive evaluator receives the same transaction and the
    // authorized scope, and is allowed to allocate AUTO seats under capacity.
    assert!(body.contains("evaluate_team_seat_subscription("));
    assert!(body.contains("&scope.user_id,"));

    // The evaluator reads IAM facts only through the directory port.
    for marker in [
        "list_organization_departments(",
        "list_active_department_members(",
        "list_active_members(",
        "load_active_member(",
    ] {
        assert!(
            TEAM_SEAT_CLAIMS_SOURCE.contains(marker),
            "reconcile must use the IAM directory port: {marker}",
        );
    }
    assert!(!TEAM_SEAT_CLAIMS_SOURCE.contains("FROM iam_"));
    assert!(!TEAM_SEAT_CLAIMS_SOURCE.contains("JOIN iam_"));
    assert!(!TEAM_SEAT_CLAIMS_SOURCE.contains("INSERT INTO iam_"));
    assert!(!TEAM_SEAT_CLAIMS_SOURCE.contains("UPDATE iam_"));

    // Claims are validated against the IAM snapshot, invalid claims close as
    // revoked, and a grant with no remaining active support is revoked in the
    // same transaction.
    for marker in [
        "source_type == \"dept_auto\"",
        "source_type == \"dept_login\"",
        "close_claim(",
        "revoke_grant(",
        "SET state = 'revoked'",
        "revoked_reason = $2",
        "member_removed",
        "department_membership_removed",
        "blacklisted",
        "source_lost",
        "policy_deleted",
    ] {
        assert!(
            TEAM_SEAT_CLAIMS_SOURCE.contains(marker),
            "comprehensive reconcile must contain {marker}",
        );
    }

    // seats_used is recounted from the occupied ledger rather than decremented.
    assert!(TEAM_SEAT_CLAIMS_SOURCE.contains("SELECT COUNT(*)"));
    assert!(TEAM_SEAT_CLAIMS_SOURCE.contains("SET seats_used = $1"));

    // AUTO allocation is gated by the caller, follows the deterministic policy
    // order and never creates a LOGIN claim (only the explicit trigger does).
    assert!(
        TEAM_SEAT_CLAIMS_SOURCE.contains("if allow_new_allocations && subscription.allocatable")
    );
    assert!(TEAM_SEAT_CLAIMS_SOURCE.contains("ordered_for_evaluation(policies.clone())"));
    assert!(TEAM_SEAT_CLAIMS_SOURCE.contains("next_free_seat_number("));
    assert!(TEAM_SEAT_CLAIMS_SOURCE.contains("trigger_team_seat_login"));

    // Membership-owned reconciliation response shape is unchanged.
    assert!(TYPES_SOURCE.contains("pub struct ReconcileTeamSeatsCommand"));
    for field in [
        "pub revoked_count: i64",
        "pub seats_used: i64",
        "pub seats_purchased: i64",
    ] {
        assert!(
            TYPES_SOURCE.contains(field),
            "TeamSeatReconciliation must declare {field}",
        );
    }
}

#[test]
fn team_seat_identity_display_is_scoped_and_masked_from_iam_projection() {
    // The legacy membership_seat_assignment.member_email column is still
    // written as NULL: membership never persists an IAM email. The seat list /
    // detail surfaces now publish the IAM-owned scoped projection fields, and
    // email/phone are masked by membership before they reach the wire.
    assert!(
        POSTGRES_SOURCE.contains("membership_id, member_display_name, member_email, state"),
        "the legacy member_email INSERT column must stay NULL-written",
    );
    assert!(
        POSTGRES_SOURCE.contains(".bind(Option::<String>::None)"),
        "the legacy member_email column must be written as NULL",
    );
    for forbidden in [
        "AS member_email",
        "SELECT member_email",
        "member_email =",
        "SET member_email",
        "revoked_email",
    ] {
        assert!(
            !POSTGRES_SOURCE.contains(forbidden),
            "postgres.rs must never persist an email value: {forbidden}",
        );
    }
    assert!(POSTGRES_SOURCE.contains("fn mask_seat_email("));
    assert!(POSTGRES_SOURCE.contains("fn mask_seat_phone("));
    assert!(POSTGRES_SOURCE.contains("project_organization_members_in_management_scope"));
    assert!(POSTGRES_SOURCE.contains("scoped_seat_search_user_ids"));

    // The seat assignment DTOs carry scoped display fields instead of forcing
    // the UI to show raw ids, and explicitly label email/phone as masked.
    for field in [
        "pub assignment_id: String",
        "pub user_id: String",
        "pub membership_id: Option<String>",
        "pub seat_no: i64",
        "pub assigned_at: String",
        "pub first_source: Option<String>",
        "pub member_name: Option<String>",
        "pub member_username: Option<String>",
        "pub member_one_id: Option<String>",
        "pub member_email: Option<String>",
        "pub member_phone: Option<String>",
    ] {
        assert!(
            TYPES_SOURCE.contains(field),
            "TeamSeatAssignment must declare {field}",
        );
    }
    assert!(
        TYPES_SOURCE.to_ascii_lowercase().contains("masked"),
        "scoped email/phone display fields must document masking",
    );

    // The published contract and generated SDK expose the masked identity
    // fields; raw phone/email are never part of the wire vocabulary.
    assert!(APP_OPENAPI_SOURCE.contains("\"memberEmail\""));
    assert!(APP_OPENAPI_SOURCE.contains("\"memberPhone\""));
    assert!(APP_OPENAPI_SOURCE.contains("masked by membership"));
    assert!(TEAM_SEAT_ASSIGNMENT_SDK_TYPE.contains("assignmentId: string;"));
    assert!(TEAM_SEAT_ASSIGNMENT_SDK_TYPE.contains("memberEmail"));
    assert!(TEAM_SEAT_ASSIGNMENT_SDK_TYPE.contains("memberPhone"));
    assert!(TEAM_SEAT_ASSIGNMENT_SDK_TYPE.contains("firstSource"));
    assert!(!TEAM_SEAT_RECONCILIATION_SDK_TYPE
        .to_ascii_lowercase()
        .contains("email"));
    assert!(TEAM_SEAT_RECONCILIATION_SDK_TYPE.contains("revokedCount: number"));
    assert!(TEAM_SEAT_RECONCILIATION_SDK_TYPE.contains("seatsUsed: number"));
    assert!(TEAM_SEAT_RECONCILIATION_SDK_TYPE.contains("seatsPurchased: number"));

    // The reconcile operation is part of the published contract with the
    // membership-owned result schema only.
    assert!(APP_OPENAPI_SOURCE.contains("\"operationId\": \"teamSeats.reconcile\""));
    assert!(APP_OPENAPI_SOURCE.contains("\"TeamSeatReconciliation\""));
    assert!(APP_OPENAPI_SOURCE.contains("\"revokedCount\""));
}
/// Source guard for the admin/ops organization (team) subscription read model.
///
/// Membership owns the subscription and seat counters; organization identity is
/// the subscription `subject_id` (the IAM organization id). The read model must
/// stay tenant-scoped, index-backed, LIKE-escaped, and must never consult the
/// IAM directory port for profiles, roles, or member rows.
#[test]
fn admin_team_subscription_read_model_is_tenant_scoped_and_index_backed() {
    let block = POSTGRES_SOURCE
        .split("async fn list_admin_team_subscriptions(")
        .nth(1)
        .expect("list_admin_team_subscriptions implementation")
        .split("\nasync fn ")
        .next()
        .unwrap_or_default();

    assert!(LIB_SOURCE.contains("pub use types::{"));
    assert!(LIB_SOURCE.contains("ListAdminTeamSubscriptionsQuery"));
    assert!(LIB_SOURCE.contains("AdminTeamSubscriptionItem"));
    assert!(TYPES_SOURCE.contains("pub struct AdminTeamSubscriptionItem"));
    assert!(TYPES_SOURCE.contains("pub struct ListAdminTeamSubscriptionsQuery"));
    assert!(
        TYPES_SOURCE.contains("fn list_admin_team_subscriptions"),
        "the AdminMembershipStore port must declare the team subscription query",
    );

    // The seat counters are int64 on the wire (API_SPEC §13.6): serialized as
    // strings through the shared helper, never as JSON numbers.
    let item_block = TYPES_SOURCE
        .split("pub struct AdminTeamSubscriptionItem {")
        .nth(1)
        .expect("AdminTeamSubscriptionItem DTO")
        .split("\n}")
        .next()
        .unwrap_or_default();
    assert_eq!(
        3,
        item_block
            .matches("#[serde(with = \"sdkwork_utils_rust::serde_int64\")]")
            .count(),
        "seatsPurchased, seatsUsed, and seatsAvailable must serialize as int64 strings",
    );
    for field in [
        "pub subscription_id: String",
        "pub organization_id: String",
        "pub plan_id: String",
        "pub plan_name: Option<String>",
        "pub seat_policy: String",
        "pub auto_assign_seat: bool",
        "pub owner_user_id: String",
    ] {
        assert!(
            item_block.contains(field),
            "AdminTeamSubscriptionItem must declare {field}",
        );
    }

    // Tenant scope comes from the principal; the organization filter narrows by
    // the subscription subject (the IAM organization id), not an ambient header.
    assert!(block.contains("ms.tenant_id = CAST($1 AS TEXT)"));
    assert!(block.contains("AND ms.category = 'token'"));
    assert!(block.contains("AND ms.subject_type = 'organization'"));
    assert!(block.contains("ms.subject_id = CAST($4 AS TEXT)"));

    // The plan name comes from the membership plan join.
    assert!(block.contains("LEFT JOIN membership_plan l ON l.id = ms.plan_id"));
    assert!(block.contains("l.name AS plan_name"));

    // Free-text `q` is escaped before it becomes a LIKE pattern, so `%` and `_`
    // cannot widen the filter into a wildcard query.
    assert!(block.contains("escape_like_pattern(value)"));
    assert_eq!(
        6,
        block.matches("ILIKE $5 ESCAPE '\\'").count(),
        "q must match subscription id, organization id, and plan name with an escaped LIKE in both the count and page queries",
    );
    assert!(
        POSTGRES_SOURCE.contains("OR ms.id ILIKE $5 ESCAPE '\\'"),
        "q must match the subscription id",
    );
    assert!(
        block.contains("COALESCE(l.name, '') ILIKE $5 ESCAPE '\\'"),
        "q must match the plan name",
    );

    // Membership-owned counters and timestamps only.
    for column in [
        "CAST(COALESCE(ms.seats_purchased, 0) AS INTEGER) AS seats_purchased",
        "CAST(COALESCE(ms.seats_used, 0) AS INTEGER) AS seats_used",
        "ms.seat_policy",
        "CAST(COALESCE(ms.auto_assign_seat, 1) AS INTEGER) AS auto_assign_seat",
        "ms.owner_user_id",
        "CAST(ms.created_at AS TEXT) AS created_at",
        "CAST(ms.updated_at AS TEXT) AS updated_at",
    ] {
        assert!(
            block.contains(column),
            "team subscription query must read {column}"
        );
    }

    // No IAM port is called: organization profiles, roles, and member rows stay
    // IAM-owned facts.
    for forbidden in [
        "organization_directory",
        "authorize_organization_action",
        "membership_seat_assignment",
    ] {
        assert!(
            !block.contains(forbidden),
            "the team subscription read model must not consult {forbidden}",
        );
    }

    // The organization scope is the subscription subject, never an ambient header.
    assert!(!block.contains("x-sdkwork-organization-id"));
    assert!(!block.contains("x-organization-id"));
}

#[test]
fn admin_list_pagination_and_like_escaping_keep_the_standard_window() {
    use sdkwork_membership_repository_sqlx::pagination::MembershipListQuery;
    use sdkwork_membership_repository_sqlx::shared::escape_like_pattern;

    // Default window: page 1, page size 20, offset 0.
    let default = MembershipListQuery::default().offset_params();
    assert_eq!(
        (1, 20, 0),
        (default.page, default.page_size, default.offset)
    );

    // page_size is clamped into 1..=200 and page into 1..=10000.
    let oversized = MembershipListQuery {
        page: Some(3),
        page_size: Some(500),
        ..MembershipListQuery::default()
    }
    .offset_params();
    assert_eq!(
        (3, 200, 400),
        (oversized.page, oversized.page_size, oversized.offset)
    );

    let undersized = MembershipListQuery {
        page: Some(0),
        page_size: Some(0),
        ..MembershipListQuery::default()
    }
    .offset_params();
    assert_eq!(
        (1, 1, 0),
        (undersized.page, undersized.page_size, undersized.offset)
    );

    // A numeric offset cursor continues from the requested offset (PAGINATION_SPEC §2.4).
    let cursor = MembershipListQuery {
        cursor: Some("200".to_owned()),
        page_size: Some(20),
        ..MembershipListQuery::default()
    }
    .offset_params();
    assert_eq!(
        (11, 20, 200),
        (cursor.page, cursor.page_size, cursor.offset)
    );

    let malformed_cursor = MembershipListQuery {
        cursor: Some("not-an-offset".to_owned()),
        ..MembershipListQuery::default()
    }
    .offset_params();
    assert_eq!(
        (1, 20, 0),
        (
            malformed_cursor.page,
            malformed_cursor.page_size,
            malformed_cursor.offset
        )
    );

    // LIKE metacharacters are escaped so a literal `%`/`_`/`\` matches itself.
    assert_eq!("plain", escape_like_pattern("plain"));
    assert_eq!("100\\%", escape_like_pattern("100%"));
    assert_eq!("a\\_b", escape_like_pattern("a_b"));
    assert_eq!("c\\\\d", escape_like_pattern("c\\d"));
    assert_eq!(
        "\\%\\_\\\\",
        escape_like_pattern("%_\\"),
        "every LIKE metacharacter must be escaped",
    );
}

#[test]
fn final_expiry_suspends_team_seats_without_freeing_their_capacity() {
    let source = POSTGRES_SOURCE.replace("\r\n", "\n");

    // Grace is not expiry: the sweep's active/within-grace branch is handled
    // before the final-expiry suspension call, so entering grace keeps seats
    // active. Only the subscriptions that actually transitioned to expired
    // (`due_ids`) get suspended.
    let sweep = source
        .split("async fn expire_due_memberships_in_tx(")
        .nth(1)
        .expect("membership lifecycle sweep body")
        .split("\nasync fn insert_membership_change_log(")
        .next()
        .unwrap_or_default();
    let grace_branch = sweep
        .find("if from_status == \"active\" && within_grace {")
        .expect("the grace branch");
    let suspension = sweep
        .find("suspend_active_team_seats(&mut tx, &due_ids, &now).await?;")
        .expect("final expiry must suspend the active seats");
    assert!(grace_branch < suspension);

    let suspend = source
        .split("pub(crate) async fn suspend_active_team_seats(")
        .nth(1)
        .expect("seat suspension helper")
        .split("\n/// Writes a system-driven seat lifecycle audit row")
        .next()
        .unwrap_or_default();
    assert!(suspend.contains("AND state = 'active'"));
    assert!(suspend.contains("SET state = 'suspended'"));
    assert!(suspend.contains("insert_system_seat_change_log("));
    assert!(suspend.contains("\"seat_suspend\""));
    assert!(suspend.contains("\"subscription_expired\""));
    assert!(
        !suspend.contains("seats_used"),
        "suspending a seat must not decrement the occupied counter",
    );
    assert!(
        !suspend.contains("state = 'revoked'"),
        "expiry must retain the assignment as suspended, never revoke/delete it",
    );

    // The forward migration owns the new state, the widened occupancy indexes
    // and the new audit actions. The previous migration is never rewritten.
    assert!(
        TEAM_SEAT_SUSPENSION_MIGRATION_UP.contains("state IN ('active', 'suspended', 'revoked')")
    );
    assert_eq!(
        2,
        TEAM_SEAT_SUSPENSION_MIGRATION_UP
            .matches("WHERE state IN ('active', 'suspended');")
            .count(),
        "both partial unique indexes must cover active + suspended occupancy",
    );
    assert!(TEAM_SEAT_SUSPENSION_MIGRATION_UP.contains("'seat_suspend', 'seat_restore'"));
    assert!(TEAM_SEAT_SUSPENSION_MIGRATION_DOWN.contains("WHERE state = 'active';"));
    assert!(TYPES_SOURCE.contains(
        "pub const MEMBERSHIP_SEAT_ASSIGNMENT_STATES: [&str; 3] = [\"active\", \"suspended\", \"revoked\"];"
    ));
}

#[test]
fn renewal_activation_revalidates_only_suspended_seats_through_the_iam_directory() {
    let source = POSTGRES_SOURCE.replace("\r\n", "\n");
    let revalidation = source
        .split("async fn revalidate_suspended_team_seats(")
        .nth(1)
        .expect("renewal seat revalidation")
        .split("/// Applies the `pending_activation` -> `active` transition")
        .next()
        .unwrap_or_default();

    // Only pre-existing suspended rows are examined; pending candidates are
    // never consumed and no seat row / allocation is created on renewal.
    assert!(revalidation.contains("AND state = 'suspended'"));
    assert!(!revalidation.contains("INSERT INTO membership_seat_assignment"));
    assert!(!revalidation.contains("allocate_seats_for_scope"));
    assert!(!revalidation.contains("assign_team_seat"));

    // Membership is decided by the injected IAM directory port, not by a
    // local identity read; a port failure propagates out of the transaction.
    assert!(revalidation
        .contains("filter_active_member_ids(&tenant_text, &organization_id, &candidates)"));
    assert!(revalidation.contains("directory_error("));
    assert!(!revalidation.contains("iam_organization"));

    // The three revalidation conditions and the restore/close vocabulary.
    for reason in [
        "renewal_organization_invalid",
        "renewal_organization_mismatch",
        "renewal_member_not_active",
        "renewal_capacity_exceeded",
    ] {
        assert!(revalidation.contains(reason), "missing reason {reason}");
    }
    assert!(revalidation.contains("SET state = 'active'"));
    assert!(revalidation.contains("SET state = 'revoked'"));
    assert!(revalidation.contains("revoked_reason = $3"));
    assert!(revalidation.contains("revoke_actor_user_id = NULL"));
    assert!(revalidation.contains("\"seat_restore\""));
    assert!(revalidation.contains("\"seat_revoke\""));
    assert!(revalidation.contains("\"renewal_revalidated\""));

    // The revalidation runs inside the activation transaction before the term
    // is marked active, so service never becomes effective ahead of it.
    let activation = source
        .split("async fn activate_membership_subscription_records(")
        .nth(1)
        .expect("activation transition")
        .split("\nasync fn grant_coupon_subscription(")
        .next()
        .unwrap_or_default();
    let revalidated = activation
        .find("revalidate_suspended_team_seats(")
        .expect("activation must revalidate suspended seats");
    let active = activation
        .find("SET status = 'active'")
        .expect("activation status write");
    assert!(revalidated < active);
    assert!(source.contains("organization_directory: &dyn IamOrganizationDirectory"));

    // Paid fulfilment/restoration resolves a finally-expired team term through
    // the renewal lookup and reuses the same subscription id for activation.
    assert!(source.contains("const LOAD_TEAM_MEMBERSHIP_FOR_RENEWAL"));
    assert!(source.contains("let renewal_after_expiry = plan.audience == \"team\""));
    assert!(source.contains("let current = if plan.audience == \"team\" && is_renewal {"));
    assert!(source
        .contains("AND m.status IN ('pending_activation', 'active', 'grace_period', 'expired')"));
    assert!(source.contains(
        "activate_membership_purchase(&mut tx, organization_directory, &command).await?;"
    ));
    assert!(source.contains(
        "activate_membership_purchase(&mut tx, organization_directory, &fulfillment).await?;"
    ));
    assert!(source.contains("self.organization_directory.as_ref()"));

    // The state is part of the published contract on both surfaces, and the
    // generated SDK was produced from that authority (never hand-edited).
    let assignment_schema = APP_OPENAPI_SOURCE
        .split("\"TeamSeatAssignment\": {")
        .nth(1)
        .expect("app TeamSeatAssignment schema")
        .split("\"TeamSeatAssignmentCommand\"")
        .next()
        .unwrap_or_default();
    assert!(assignment_schema.contains("\"state\": {"));
    assert!(assignment_schema.contains("\"active\""));
    assert!(assignment_schema.contains("\"suspended\""));
    assert!(TEAM_SEAT_ASSIGNMENT_SDK_TYPE.contains("state?: 'active' | 'suspended';"));
    let admin_seat_schema = BACKEND_OPENAPI_SOURCE
        .split("\"AdminTeamSeatItem\": {")
        .nth(1)
        .expect("backend AdminTeamSeatItem schema")
        .split("\"AdminTeamSeatListResponse\"")
        .next()
        .unwrap_or_default();
    assert!(admin_seat_schema.contains("\"assignmentId\": {"));
    assert!(admin_seat_schema.contains("\"state\": {"));
    assert!(admin_seat_schema.contains("\"suspended\""));
    assert!(ADMIN_TEAM_SEAT_ITEM_SDK_TYPE.contains("assignmentId: string;"));
    assert!(ADMIN_TEAM_SEAT_ITEM_SDK_TYPE.contains("state?: 'active' | 'suspended';"));
}

#[test]
fn paid_renewal_never_rewrites_the_live_licensed_seat_pool() {
    let source = POSTGRES_SOURCE.replace("\r\n", "\n");
    let refund = include_str!("../src/purchase_refund.rs").replace("\r\n", "\n");

    // Regression for the paid-renewal race: the renewal/upgrade UPDATE must not
    // assign `seats_purchased` (or `seats_used`) from the order-time/old
    // snapshot, because an `add_seats` between order creation and payment owns
    // the live pool. Only the separate add_seats path may grow it.
    let persist = source
        .split("async fn persist_membership_subscription(")
        .nth(1)
        .expect("subscription persistence")
        .split("\nasync fn insert_entitlements(")
        .next()
        .expect("subscription persistence body");
    let renewal_update = persist
        .split("UPDATE membership_subscription")
        .nth(1)
        .expect("renewal UPDATE statement");
    let set_clause = renewal_update
        .split("WHERE id = $12")
        .next()
        .expect("renewal UPDATE WHERE clause");
    assert!(
        !set_clause.contains("seats_purchased"),
        "renew/upgrade must never overwrite the live licensed seat total",
    );
    assert!(
        !set_clause.contains("seats_used"),
        "renew/upgrade must never overwrite the live occupied counter",
    );
    assert!(!source.contains("seats_purchased = CASE"));
    assert!(!source.contains("WHEN $17 THEN $18"));

    // add_seats is the only paid growth path.
    assert!(source.contains("SET seats_purchased = seats_purchased + $1,"));
    // A refunded renewal must not restore seat counts from its previous
    // snapshot either, or a later add_seats/assignment would be wiped out.
    assert!(!refund.contains("seats_purchased = p.seats_purchased"));
    assert!(!refund.contains("seats_used = p.seats_used"));
    assert!(refund.contains("SET seats_purchased = seats_purchased - $2"));
    // ...and a restored expired previous term re-suspends any active seat.
    assert!(refund.contains("crate::postgres::suspend_active_team_seats(tx, &ids, &now).await?;"));
}

#[test]
fn team_seat_source_claim_policy_blacklist_migration_and_model_contract() {
    // 0015 is an additive, reversible migration: a separate claim ledger, a
    // department policy table and a per-subscription blacklist.
    for table in [
        "membership_seat_policy",
        "membership_seat_blacklist",
        "membership_seat_source_claim",
    ] {
        assert!(
            TEAM_SEAT_CLAIMS_MIGRATION_UP.contains(&format!("CREATE TABLE IF NOT EXISTS {table}")),
            "0015 must create {table}",
        );
        assert!(
            TEAM_SEAT_CLAIMS_MIGRATION_DOWN.contains(&format!("DROP TABLE IF EXISTS {table};")),
            "0015 down must drop {table}",
        );
    }
    assert!(TEAM_SEAT_CLAIMS_MIGRATION_UP
        .contains("source_type IN ('direct', 'dept_auto', 'dept_login', 'external')"));
    assert!(TEAM_SEAT_CLAIMS_MIGRATION_UP.contains("state IN ('active', 'released', 'revoked')"));
    assert!(TEAM_SEAT_CLAIMS_MIGRATION_UP.contains("allocation_type IN ('auto', 'login')"));
    assert!(TEAM_SEAT_CLAIMS_MIGRATION_UP.contains("ck_membership_seat_blacklist_state"));
    assert!(TEAM_SEAT_CLAIMS_MIGRATION_UP.contains("state IN ('active', 'removed')"));

    // One occupied grant per (subscription, member) is still the seat-count
    // authority (0014 indexes stay); a claim is unique per active source and
    // policy and never counts as a seat.
    assert!(TEAM_SEAT_CLAIMS_MIGRATION_UP.contains("uk_membership_seat_source_claim_active"));
    assert!(TEAM_SEAT_CLAIMS_MIGRATION_UP.contains("COALESCE(policy_id, '')"));
    assert!(TEAM_SEAT_CLAIMS_MIGRATION_UP.contains("WHERE a.state IN ('active', 'suspended')"));
    assert!(TEAM_SEAT_SUSPENSION_MIGRATION_UP.contains("uk_membership_seat_assignment_active_user"));
    assert!(TEAM_SEAT_SUSPENSION_MIGRATION_UP.contains("WHERE state IN ('active', 'suspended')"));

    // The backfill creates DIRECT claims only for the existing occupied manual
    // grants. There were no legacy department policies, so no other source is
    // fabricated.
    let backfill = TEAM_SEAT_CLAIMS_MIGRATION_UP
        .split("INSERT INTO membership_seat_source_claim")
        .nth(1)
        .expect("0015 must backfill existing occupied grants");
    assert!(backfill.contains("FROM membership_seat_assignment a"));
    assert!(backfill.contains("WHERE a.state IN ('active', 'suspended')"));
    assert!(backfill.contains("'direct'"));
    assert!(backfill.contains("assigned_at"));
    assert!(backfill.contains("NOT EXISTS"));
    for invented in ["'dept_auto'", "'dept_login'", "'external'"] {
        assert!(
            !backfill.contains(invented),
            "0015 must not fabricate legacy policy claim {invented}",
        );
    }
    assert!(!backfill.contains("'revoked'"));

    // Audit vocabulary covers every new write: policy CRUD, blacklist add/remove,
    // claim transitions and the explicit login trigger.
    for action in [
        "'seat_policy_create'",
        "'seat_policy_update'",
        "'seat_policy_delete'",
        "'seat_blacklist_add'",
        "'seat_blacklist_remove'",
        "'seat_claim'",
        "'seat_login'",
    ] {
        assert!(
            TEAM_SEAT_CLAIMS_MIGRATION_UP.contains(action),
            "0015 must add audit action {action}",
        );
    }

    // Shared vocabulary + exposed source projections.
    assert!(TYPES_SOURCE
        .contains("pub const MEMBERSHIP_SEAT_CLAIM_STATES: [&str; 3] = [\"active\", \"released\", \"revoked\"];"));
    assert!(TYPES_SOURCE.contains("pub const MEMBERSHIP_SEAT_SOURCE_TYPES: [&str; 4] ="));
    assert!(TYPES_SOURCE.contains(
        "pub const MEMBERSHIP_SEAT_ALLOCATION_TYPES: [&str; 2] = [\"auto\", \"login\"];"
    ));
    for name in [
        "TeamSeatPolicy",
        "CreateTeamSeatPolicyCommand",
        "UpdateTeamSeatPolicyAllocationCommand",
        "DeleteTeamSeatPolicyCommand",
        "TeamSeatPolicyDeleteResult",
        "TeamSeatUnmetCandidate",
        "TeamSeatBlacklistEntry",
        "AddTeamSeatBlacklistCommand",
        "RemoveTeamSeatBlacklistCommand",
        "TeamSeatBlacklistResult",
        "TriggerTeamSeatLoginCommand",
    ] {
        assert!(TYPES_SOURCE.contains(&format!("pub struct {name}")));
    }
    assert!(TYPES_SOURCE.contains("pub supporting_sources: Vec<String>"));
    assert!(TYPES_SOURCE.contains("pub supporting_count: i64"));
    assert!(TYPES_SOURCE.contains("pub primary_source: Option<String>"));

    // Source-level model helpers and the trigger seams.
    for symbol in [
        "pub(crate) fn allocation_source_type",
        "pub(crate) fn supporting_sources",
        "pub(crate) fn source_priority",
        "pub(crate) fn next_free_seat_number",
        "fn policy_hierarchy_conflict",
        "fn ordered_for_evaluation",
        "fn ordered_candidates",
        "fn simulate_unmet",
        "pub(crate) async fn evaluate_team_seat_subscription",
        "pub(crate) async fn trigger_team_seat_login",
        "pub(crate) async fn release_team_seat_for_user",
        "pub(crate) async fn add_team_seat_blacklist",
        "pub(crate) async fn remove_team_seat_blacklist",
        "pub(crate) async fn delete_team_seat_policy",
        "pub(crate) async fn update_team_seat_policy_allocation",
        "pub(crate) async fn create_team_seat_policy",
    ] {
        assert!(
            TEAM_SEAT_CLAIMS_SOURCE.contains(symbol),
            "team_seat_claims.rs must define {symbol}",
        );
    }
    for reason in [
        "seat_auto_assigned",
        "seat_source_readonly",
        "seat_blacklisted",
        "seat_policy_ancestor_exists",
        "seat_policy_department_exists",
        "seat_policy_department_invalid",
        "seat_login_policy_not_found",
        "invalid_seat_allocation_type",
    ] {
        assert!(
            TEAM_SEAT_CLAIMS_SOURCE.contains(reason),
            "the claim/policy model must expose {reason}",
        );
    }
    // No IAM table is read or written by membership; the model is port-driven.
    for table in [
        "FROM iam_",
        "JOIN iam_",
        "INSERT INTO iam_",
        "UPDATE iam_",
        "DELETE FROM iam_",
    ] {
        assert!(
            !TEAM_SEAT_CLAIMS_SOURCE.contains(table),
            "membership must not reach the IAM table directly: {table}",
        );
    }
}

#[test]
fn team_seat_policy_blacklist_routes_and_sdk_contracts_are_generated() {
    // App routes (snake_case path segments satisfy the path standard).
    for path in [
        "/app/v3/api/memberships/team/seat_policies",
        "/app/v3/api/memberships/team/seat_policies/unmet",
        "/app/v3/api/memberships/team/seat_policies/{policyId}",
        "/app/v3/api/memberships/team/seat_blacklist",
        "/app/v3/api/memberships/team/seat_blacklist/{userId}",
        "/app/v3/api/memberships/team/seats/login",
    ] {
        assert!(
            APP_ROUTER_SOURCE.contains(path),
            "app router must expose {path}"
        );
        assert!(
            APP_OPENAPI_SOURCE.contains(path),
            "app OpenAPI must expose {path}"
        );
    }
    // Backend routes.
    for path in [
        "/backend/v3/api/memberships/team_seat_policies",
        "/backend/v3/api/memberships/team_seat_policies/unmet",
        "/backend/v3/api/memberships/team_seat_policies/{policyId}",
        "/backend/v3/api/memberships/team_seat_blacklist",
        "/backend/v3/api/memberships/team_seat_blacklist/{userId}",
        "/backend/v3/api/memberships/team_seats/login",
    ] {
        assert!(
            BACKEND_ROUTER_SOURCE.contains(path),
            "backend router must expose {path}",
        );
        assert!(
            BACKEND_OPENAPI_SOURCE.contains(path),
            "backend OpenAPI must expose {path}",
        );
    }
    for handler in [
        "list_team_seat_policies",
        "create_team_seat_policy",
        "update_team_seat_policy_allocation",
        "delete_team_seat_policy",
        "list_team_seat_unmet_candidates",
        "list_team_seat_blacklist",
        "add_team_seat_blacklist",
        "remove_team_seat_blacklist",
        "trigger_team_seat_login",
    ] {
        assert!(
            APP_ROUTER_SOURCE.contains(handler),
            "app router must define {handler}",
        );
        assert!(
            BACKEND_ROUTER_SOURCE.contains(handler),
            "backend router must define {handler}",
        );
    }
    for command in [
        "CreateTeamSeatPolicyCommand",
        "UpdateTeamSeatPolicyAllocationCommand",
        "DeleteTeamSeatPolicyCommand",
        "ListTeamSeatUnmetQuery",
        "AddTeamSeatBlacklistCommand",
        "RemoveTeamSeatBlacklistCommand",
        "TriggerTeamSeatLoginCommand",
    ] {
        assert!(
            APP_ROUTER_SOURCE.contains(command),
            "app router must wire {command} through the store trait",
        );
    }
    for command in [
        "AdminCreateTeamSeatPolicyCommand",
        "AdminUpdateTeamSeatPolicyAllocationCommand",
        "AdminDeleteTeamSeatPolicyCommand",
        "AdminAddTeamSeatBlacklistCommand",
        "AdminRemoveTeamSeatBlacklistCommand",
        "AdminTriggerTeamSeatLoginCommand",
    ] {
        assert!(
            BACKEND_ROUTER_SOURCE.contains(command),
            "backend router must wire {command} through the store trait",
        );
    }

    // Both OpenAPI authorities declare every new operation.
    for operation in [
        "teamSeatPolicies.list",
        "teamSeatPolicies.create",
        "teamSeatPolicies.update",
        "teamSeatPolicies.delete",
        "teamSeatUnmetCandidates.list",
        "teamSeatBlacklist.list",
        "teamSeatBlacklist.create",
        "teamSeatBlacklist.delete",
        "teamSeats.login",
        "teamSeatOverview.retrieve",
        "teamSeats.export",
    ] {
        assert!(
            APP_OPENAPI_SOURCE.contains(&format!("\"operationId\": \"{operation}\"")),
            "app OpenAPI must declare {operation}"
        );
        assert!(
            BACKEND_OPENAPI_SOURCE.contains(&format!("\"operationId\": \"{operation}\"")),
            "backend OpenAPI must declare {operation}"
        );
    }
    assert!(
        APP_OPENAPI_SOURCE.contains("\"operationId\": \"teamSeatOverview.retrieve\""),
        "app OpenAPI must declare the scoped team-seat overview"
    );
    for schema in [
        "TeamSeatPolicy",
        "TeamSeatPolicyCreateCommand",
        "TeamSeatPolicyAllocationCommand",
        "TeamSeatPolicyDeleteResult",
        "TeamSeatUnmetCandidate",
        "TeamSeatBlacklistEntry",
        "TeamSeatBlacklistAddCommand",
        "TeamSeatBlacklistResult",
        "TeamSeatLoginCommand",
        "TeamSeatOverview",
        "TeamSeatExportCommand",
        "TeamSeatExportResult",
    ] {
        assert!(
            APP_OPENAPI_SOURCE.contains(&format!("\"{schema}\"")),
            "app OpenAPI must declare {schema}"
        );
    }
    for schema in [
        "AdminTeamSeatPolicy",
        "AdminTeamSeatPolicyCreateCommand",
        "AdminTeamSeatPolicyAllocationCommand",
        "AdminTeamSeatPolicyDeleteResult",
        "AdminTeamSeatUnmetCandidate",
        "AdminTeamSeatBlacklistEntry",
        "AdminTeamSeatBlacklistAddCommand",
        "AdminTeamSeatBlacklistResult",
        "AdminTeamSeatExportCommand",
        "AdminTeamSeatExportResult",
        "AdminTeamSeatOverview",
    ] {
        assert!(
            BACKEND_OPENAPI_SOURCE.contains(&format!("\"{schema}\"")),
            "backend OpenAPI must declare {schema}"
        );
    }
    // The seat lists expose the effective sources; the backend count remains an
    // int64-string per the backend wire standard.
    assert!(APP_OPENAPI_SOURCE.contains("\"supportingSources\""));
    assert!(APP_OPENAPI_SOURCE.contains("\"supportingCount\""));
    assert!(APP_OPENAPI_SOURCE.contains("\"primarySource\""));
    assert!(BACKEND_OPENAPI_SOURCE.contains("\"supportingCount\""));
    // New operations carry the standard security/permission metadata.
    for permission in [
        "commerce.memberships.seats.read",
        "commerce.memberships.seats.manage",
        "commerce.memberships.seats.export",
    ] {
        assert!(
            BACKEND_OPENAPI_SOURCE.contains(&format!(
                "\"x-sdkwork-permission\": \"{permission}\""
            )),
            "backend OpenAPI must assign {permission}"
        );
    }
    assert!(APP_OPENAPI_SOURCE.contains("\"x-sdkwork-server-request-id\": true"));

    // Canonical generated SDK types (never hand-edited).
    let app_policy = include_str!("../../../sdks/sdkwork-membership-app-sdk/sdkwork-membership-app-sdk-typescript/generated/server-openapi/src/types/team-seat-policy.ts");
    let app_unmet = include_str!("../../../sdks/sdkwork-membership-app-sdk/sdkwork-membership-app-sdk-typescript/generated/server-openapi/src/types/team-seat-unmet-candidate.ts");
    let app_blacklist = include_str!("../../../sdks/sdkwork-membership-app-sdk/sdkwork-membership-app-sdk-typescript/generated/server-openapi/src/types/team-seat-blacklist-entry.ts");
    let app_assignment = include_str!("../../../sdks/sdkwork-membership-app-sdk/sdkwork-membership-app-sdk-typescript/generated/server-openapi/src/types/team-seat-assignment.ts");
    let backend_policy = include_str!("../../../sdks/sdkwork-membership-backend-sdk/sdkwork-membership-backend-sdk-typescript/generated/server-openapi/src/types/admin-team-seat-policy.ts");
    let backend_item = include_str!("../../../sdks/sdkwork-membership-backend-sdk/sdkwork-membership-backend-sdk-typescript/generated/server-openapi/src/types/admin-team-seat-item.ts");
    assert!(app_policy.contains("allocationType: 'auto' | 'login'"));
    assert!(app_policy.contains("allocatedCount: number"));
    assert!(app_policy.contains("unmetCount: number"));
    assert!(app_unmet.contains("reason: 'capacity_exhausted'"));
    assert!(app_blacklist.contains("state: 'active'"));
    assert!(app_assignment.contains("supportingSources?"));
    assert!(app_assignment.contains("supportingCount?: number"));
    assert!(backend_policy.contains("allocatedCount: string"));
    assert!(backend_item.contains("supportingCount?: string"));
}

#[test]
fn commercial_seat_scope_is_enforced_before_counts_policy_access_and_export() {
    // Normalize the source line endings: the export wrapper is located by a
    // multi-line literal split, which a CRLF checkout would never match.
    let source = POSTGRES_SOURCE.replace("\r\n", "\n");
    let source = source.as_str();
    assert!(source.contains("visible_team_seat_user_ids("));
    let list_block = source
        .split("async fn load_team_seats(")
        .nth(1)
        .expect("team seat list implementation")
        .split("const TEAM_SEAT_EXPORT_ROW_LIMIT")
        .next()
        .expect("end of team seat list function");
    assert!(list_block.contains("organization_capability::TEAM_SEAT_READ"));
    assert!(
        list_block.find("visible_team_seat_user_ids(").expect("scope filter")
            < list_block.find("let total: i64").expect("total count"),
        "the candidate scope filter must run before total count and pagination"
    );
    assert!(
        list_block
            .matches("$4::BOOLEAN OR sa.user_id = ANY(CAST($5 AS TEXT[]))")
            .count()
            >= 2,
        "count and page queries must share the same scope predicate"
    );

    let export_block = source
        .split("async fn export_team_seats(\n")
        .nth(1)
        .expect("team seat export wrapper")
        .split("async fn insert_seat_change_log(")
        .next()
        .expect("end of export wrapper");
    assert!(export_block.contains("organization_capability::TEAM_SEAT_EXPORT"));
    assert!(!export_block.contains("organization_capability::TEAM_SEAT_READ"));
    assert!(source.contains("TEAM_SEAT_EXPORT_ROW_LIMIT + 1"));
    assert!(source.contains("\"seat_export\""));
    assert!(source.contains("seat_export_failed"));
    assert!(source.contains("csv_cell("));

    let claims = TEAM_SEAT_CLAIMS_SOURCE;
    for marker in [
        "require_full_organization_team_seat_scope(",
        "team_seat_target_in_scope(",
        "filter_organization_member_ids_in_management_scope(",
    ] {
        assert!(claims.contains(marker), "seat policy/blacklist path missing {marker}");
    }

    // Membership must not cache management-scope decisions between requests.
    assert!(!POSTGRES_SOURCE.contains("cache_management_scope"));
}

#[test]
fn system_team_seat_sync_reuses_the_reconcile_seam_and_is_scheduled_without_actor_auth() {
    let claims = TEAM_SEAT_CLAIMS_SOURCE.replace("\r\n", "\n");
    let types = TYPES_SOURCE.replace("\r\n", "\n");
    let host = MEMBERSHIP_SERVICE_HOST_SOURCE.replace("\r\n", "\n");
    let candidate_sql = claims
        .split("const SYSTEM_TEAM_SEAT_CANDIDATE_PAGE_SQL: &str = r#\"")
        .nth(1)
        .expect("system seat candidate SQL")
        .split("\"#;")
        .next()
        .expect("end of system seat candidate SQL");
    for marker in [
        "ms.subject_type = 'organization'",
        "ms.organization_binding_status = 'bound'",
        "ms.status IN ('active', 'grace_period')",
        "ORDER BY ms.tenant_id ASC, ms.subject_id ASC, ms.id ASC",
    ] {
        assert!(
            candidate_sql.contains(marker),
            "system seat enumeration is missing {marker}"
        );
    }
    assert!(
        !candidate_sql.contains("membership_seat_policy"),
        "DIRECT-only pools without an active department policy must still be swept"
    );
    for forbidden in ["'pending_activation'", "'expired'", "'cancelled'"] {
        assert!(
            !candidate_sql.contains(forbidden),
            "system seat enumeration must not resurrect/enter {forbidden}"
        );
    }

    let sweep = claims
        .split("pub(crate) async fn reconcile_system_team_seats(")
        .nth(1)
        .expect("system seat sweep function")
        .split("async fn reconcile_system_team_seat_subscription(")
        .next()
        .expect("end of system seat sweep function");
    assert!(sweep.contains("reconcile_system_team_seat_subscription("));
    assert!(sweep.contains("outcome.subscriptions_failed += 1"));
    assert!(sweep.contains("outcome.failures.push("));
    assert!(!sweep.contains("authorize_team_seat_management("));
    assert!(!sweep.contains("require_full_organization_team_seat_scope("));

    let per_subscription = claims
        .split("async fn reconcile_system_team_seat_subscription(")
        .nth(1)
        .expect("per-subscription system seat sweep")
        .split("#[cfg(test)]")
        .next()
        .expect("end of system seat sweep helpers");
    for marker in [
        "lock_team_subscription(&mut tx, subscription_id)",
        "SYSTEM_TEAM_SEAT_SUBSCRIPTION_ELIGIBLE_SQL",
        "evaluate_team_seat_subscription(",
        "SYSTEM_TEAM_SEAT_RECONCILE_ACTOR_ID",
    ] {
        assert!(
            per_subscription.contains(marker),
            "system seat sweep is missing {marker}"
        );
    }
    assert!(
        per_subscription.contains("if !eligible {\n        return Ok(None);"),
        "a stale candidate without an active policy must be skipped"
    );

    // Manager LOGIN trigger keeps IAM authorization; the trusted system/self
    // trigger has no manager capability or target-user selector.
    let manager_trigger = claims
        .split("pub(crate) async fn trigger_team_seat_login(")
        .nth(1)
        .expect("manager login trigger")
        .split("pub(crate) async fn trigger_system_team_seat_login(")
        .next()
        .expect("end of manager login trigger");
    assert!(manager_trigger.contains("authorize_team_seat_management("));
    assert!(manager_trigger.contains("team_seat_target_in_scope("));
    let system_trigger = claims
        .split("pub(crate) async fn trigger_system_team_seat_login(")
        .nth(1)
        .expect("system login trigger")
        .split("async fn trigger_team_seat_login_core(")
        .next()
        .expect("end of system login trigger");
    assert!(!system_trigger.contains("authorize_team_seat_management("));
    assert!(!system_trigger.contains("team_seat_target_in_scope("));
    assert!(!system_trigger.contains("command.target_user_id"));
    assert!(system_trigger.contains("ensure_bound_team_scope("));
    assert!(system_trigger.contains("trigger_team_seat_login_core("));
    assert!(system_trigger.contains("user_id: command.user_id.trim().to_owned()"));
    let system_command = types
        .split("pub struct SystemTeamSeatLoginCommand {")
        .nth(1)
        .expect("system login command type")
        .split("}\n")
        .next()
        .expect("end of system login command type");
    assert!(!system_command.contains("target_user_id"));
    assert!(system_command.contains("pub user_id: String"));

    // The trusted system methods are concrete-store methods, never additions
    // to the end-user routed store traits.
    assert!(!types.contains("fn trigger_system_team_seat_login"));
    assert!(!types.contains("fn reconcile_system_team_seats"));
    assert!(POSTGRES_SOURCE.contains("pub async fn trigger_system_team_seat_login("));
    assert!(POSTGRES_SOURCE.contains("pub async fn reconcile_system_team_seats("));
    assert!(LIB_SOURCE.contains("SystemTeamSeatLoginCommand"));
    assert!(LIB_SOURCE.contains("SystemTeamSeatReconcileOutcome"));

    // Worker lifecycle proof: independent process-once loop, 30s default,
    // configurable env, reused store/system method, redacted failure code.
    assert!(host.contains("DEFAULT_LIFECYCLE_SWEEP_INTERVAL_SECONDS: u64 = 300"));
    assert!(host.contains("DEFAULT_TEAM_SEAT_RECONCILE_INTERVAL_SECONDS: u64 = 30"));
    assert!(host.contains("MEMBERSHIP_TEAM_SEAT_RECONCILE_INTERVAL_SECONDS"));
    assert!(host.contains("spawn_team_seat_reconcile_worker();"));
    assert!(host.contains("store.reconcile_system_team_seats().await"));
    assert!(host.contains("error_code = error.code()"));
    let lifecycle = host
        .split("pub fn spawn_membership_lifecycle_worker(")
        .nth(1)
        .expect("lifecycle worker")
        .split("pub fn spawn_team_seat_reconcile_worker(")
        .next()
        .expect("end of lifecycle worker");
    assert!(lifecycle.contains("SPAWNED.call_once(||"));
    assert!(
        lifecycle.contains("self.spawn_team_seat_reconcile_worker();"),
        "the existing lifecycle worker entrypoint must also start the seat sweep"
    );
    let team_worker = host
        .split("pub fn spawn_team_seat_reconcile_worker(")
        .nth(1)
        .expect("team seat reconcile worker")
        .split("#[cfg(test)]")
        .next()
        .expect("end of team seat reconcile worker");
    assert!(team_worker.contains("static SPAWNED: Once = Once::new();"));
    assert!(team_worker.contains("tokio::spawn(async move"));
    assert!(team_worker.contains("loop {"));
    assert!(team_worker.contains("Err(error) => {"));
    assert!(team_worker.contains("tokio::time::sleep("));
    assert!(team_worker.contains("for failure in outcome.failures.iter()"));
    assert!(
        !team_worker.contains("error.message()"),
        "the worker must log only redacted error kinds, never raw storage text"
    );

    // Untrusted model tests also assert the suspend/claim behavior reused by
    // the sweep: valid claims keep a suspended grant, revoked members close it.
    assert!(claims.contains("active_claims_by_assignment"));
    assert!(claims.contains("state IN ('active', 'suspended')"));
}
