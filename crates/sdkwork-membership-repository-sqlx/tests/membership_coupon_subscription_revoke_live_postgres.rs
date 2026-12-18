//! Run with SDKWORK_DATABASE_TEST_POSTGRES_URL and --ignored. Each test owns an isolated schema.

use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};

use sdkwork_contract_service::CommerceServiceErrorKind;
use sdkwork_membership_repository_sqlx::{
    AppMembershipSubject, MembershipCouponSubscriptionRevokePort, PostgresCommerceMembershipStore,
    RevokeCouponSubscriptionCommand,
};
use sqlx::postgres::PgPoolOptions;
use sqlx::{postgres::PgConnectOptions, PgPool};

static SCHEMA_SEQUENCE: AtomicU64 = AtomicU64::new(0);

const TENANT: &str = "920001";
const ORGANIZATION: &str = "920002";
const USER: &str = "920003";

async fn test_pool() -> PgPool {
    let url = std::env::var("SDKWORK_DATABASE_TEST_POSTGRES_URL")
        .expect("SDKWORK_DATABASE_TEST_POSTGRES_URL is required");
    let sequence = SCHEMA_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let schema = format!(
        "membership_coupon_revoke_{}_{}",
        std::process::id(),
        sequence
    );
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
    sqlx::raw_sql(include_str!(
        "../../../database/migrations/postgres/0007_membership_coupon_subscription_revoke.up.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply membership coupon revoke migration");
    sqlx::raw_sql(include_str!(
        "../../../database/migrations/postgres/0014_membership_team_seat_suspension.up.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply team seat suspension migration");
    sqlx::raw_sql(include_str!(
        "../../../database/migrations/postgres/0015_membership_team_seat_claims.up.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply team seat claims migration");
    sqlx::raw_sql(include_str!(
        "../../../database/migrations/postgres/0017_membership_team_term.up.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply team term migration");
    sqlx::raw_sql(include_str!(
        "../../../database/migrations/postgres/0018_membership_team_credit_issuance.up.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply team credit issuance migration");
    sqlx::raw_sql(include_str!(
        "../../../database/migrations/postgres/0019_membership_team_seat_shrink.up.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply team seat shrink migration");
    sqlx::raw_sql(include_str!(
        "../../../database/migrations/postgres/0021_membership_team_seat_first_source.up.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply team seat first source migration");
    admin.close().await;
    pool
}

fn subject() -> AppMembershipSubject {
    AppMembershipSubject {
        tenant_id: TENANT.parse().expect("tenant"),
        organization_id: ORGANIZATION.parse().expect("organization"),
        user_id: USER.parse().expect("user"),
    }
}

fn revoke_command(order_id: &str) -> RevokeCouponSubscriptionCommand {
    RevokeCouponSubscriptionCommand {
        subject: subject(),
        order_id: order_id.to_owned(),
        request_no: format!("request-{order_id}"),
        idempotency_key: format!("membership-coupon-revoke:{order_id}"),
        reason: "coupon order refunded".to_owned(),
    }
}

async fn insert_subscription(
    pool: &PgPool,
    subscription_id: &str,
    order_id: &str,
    subject_type: &str,
    subject_id: &str,
    seats_purchased: i64,
    seats_used: i64,
) {
    sqlx::query(
        "INSERT INTO membership_subscription
            (id, tenant_id, organization_id, subscription_no, subject_type, subject_id,
             owner_user_id, plan_id, package_id, current_period_id, source_order_id, status,
             starts_at, expires_at, seats_purchased, seats_used, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 'active',
                 '2099-07-01T00:00:00Z', '2099-08-01T00:00:00Z', $12, $13, NOW(), NOW())",
    )
    .bind(subscription_id)
    .bind(TENANT)
    .bind(ORGANIZATION)
    .bind(format!("SUB-{subscription_id}"))
    .bind(subject_type)
    .bind(subject_id)
    .bind(USER)
    .bind(format!("plan-{subscription_id}"))
    .bind(format!("package-{subscription_id}"))
    .bind(format!("period-{subscription_id}"))
    .bind(order_id)
    .bind(seats_purchased)
    .bind(seats_used)
    .execute(pool)
    .await
    .expect("insert subscription");
}

async fn insert_period(pool: &PgPool, subscription_id: &str, period_id: &str, order_id: &str) {
    sqlx::query(
        "INSERT INTO membership_period
            (id, tenant_id, organization_id, period_no, subscription_id, subject_type,
             subject_id, plan_id, starts_at, ends_at, status, source_order_id, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, 'user', $6, $7,
                 '2099-07-01T00:00:00Z', '2099-08-01T00:00:00Z', 'active', $8, NOW(), NOW())",
    )
    .bind(period_id)
    .bind(TENANT)
    .bind(ORGANIZATION)
    .bind(format!("PER-{period_id}"))
    .bind(subscription_id)
    .bind(USER)
    .bind(format!("plan-{subscription_id}"))
    .bind(order_id)
    .execute(pool)
    .await
    .expect("insert period");
}

#[allow(clippy::too_many_arguments)]
async fn insert_grant(
    pool: &PgPool,
    grant_id: &str,
    subscription_id: &str,
    period_id: &str,
    benefit_id: &str,
    quantity: i64,
    policy: &str,
    balance: i64,
) {
    let account_id = format!("account-{grant_id}");
    sqlx::query(
        "INSERT INTO membership_entitlement_account
            (id, tenant_id, organization_id, account_no, benefit_id, subject_type, subject_id,
             total_granted, total_used, balance, status, expires_at, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, 'user', $6, CAST($7 AS TEXT), '0', CAST($7 AS TEXT),
                 'active', '2099-08-01T00:00:00Z', NOW(), NOW())",
    )
    .bind(&account_id)
    .bind(TENANT)
    .bind(ORGANIZATION)
    .bind(format!("ACC-{grant_id}"))
    .bind(benefit_id)
    .bind(USER)
    .bind(balance)
    .execute(pool)
    .await
    .expect("insert entitlement account");
    sqlx::query(
        "INSERT INTO membership_entitlement_grant
            (id, tenant_id, organization_id, grant_no, benefit_id, subject_type, subject_id,
             source_type, source_id, period_id, grant_policy, granted_quantity, status,
             starts_at, expires_at, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, 'user', $6, 'membership_subscription', $7, $8, $9,
                 CAST($10 AS TEXT), 'active', '2099-07-01T00:00:00Z', '2099-08-01T00:00:00Z',
                 NOW(), NOW())",
    )
    .bind(grant_id)
    .bind(TENANT)
    .bind(ORGANIZATION)
    .bind(format!("GR-{grant_id}"))
    .bind(benefit_id)
    .bind(USER)
    .bind(subscription_id)
    .bind(period_id)
    .bind(policy)
    .bind(quantity)
    .execute(pool)
    .await
    .expect("insert entitlement grant");
    sqlx::query(
        "INSERT INTO membership_entitlement_ledger_entry
            (id, tenant_id, organization_id, ledger_no, account_id, grant_id, benefit_id,
             subject_type, subject_id, direction, amount, balance_after, business_type,
             source_type, source_id, occurred_at, created_at)
         VALUES ($1, $2, $3, $1, $4, $5, $6, 'user', $7, 'credit', CAST($8 AS TEXT),
                 CAST($8 AS TEXT), 'membership_grant', 'membership_subscription', $9, NOW(), NOW())",
    )
    .bind(format!("credit-{grant_id}"))
    .bind(TENANT)
    .bind(ORGANIZATION)
    .bind(&account_id)
    .bind(grant_id)
    .bind(benefit_id)
    .bind(USER)
    .bind(quantity)
    .bind(subscription_id)
    .execute(pool)
    .await
    .expect("insert grant credit ledger");
}

fn coupon_policy(order_id: &str) -> String {
    serde_json::json!({
        "kind": "coupon_subscription_quota",
        "couponOrderId": order_id,
        "period": "month",
        "dailyQuota": 10,
        "totalQuota": 100,
    })
    .to_string()
}

/// A separately purchased quota recharge on the same subscription/benefit
/// account. It is not an entitlement grant the coupon created, so revocation
/// must leave it (and its share of the account balance) intact.
async fn insert_paid_quota_recharge(
    pool: &PgPool,
    order_id: &str,
    subscription_id: &str,
    account_id: &str,
    benefit_id: &str,
    quantity: i64,
) {
    let grant_id = format!("grant-recharge-{order_id}");
    sqlx::query(
        "INSERT INTO membership_entitlement_grant
            (id, tenant_id, organization_id, grant_no, benefit_id, subject_type, subject_id,
             source_type, source_id, grant_policy, granted_quantity, status,
             starts_at, expires_at, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, 'user', $6, 'membership_quota_recharge', $7, $8,
                 CAST($9 AS TEXT), 'active', '2099-07-01T00:00:00Z', '2099-08-01T00:00:00Z',
                 NOW(), NOW())",
    )
    .bind(&grant_id)
    .bind(TENANT)
    .bind(ORGANIZATION)
    .bind(format!("GR-{grant_id}"))
    .bind(benefit_id)
    .bind(USER)
    .bind(subscription_id)
    .bind(
        serde_json::json!({
            "kind": "quota_recharge",
            "orderId": format!("recharge-{order_id}"),
            "quantity": quantity,
        })
        .to_string(),
    )
    .bind(quantity)
    .execute(pool)
    .await
    .expect("insert paid quota recharge grant");
    sqlx::query(
        "UPDATE membership_entitlement_account
         SET total_granted = CAST(CAST(total_granted AS BIGINT) + $1 AS TEXT),
             balance = CAST(CAST(balance AS BIGINT) + $1 AS TEXT),
             updated_at = NOW()
         WHERE id = $2 AND tenant_id = $3",
    )
    .bind(quantity)
    .bind(account_id)
    .bind(TENANT)
    .execute(pool)
    .await
    .expect("credit paid quota recharge account");
    sqlx::query(
        "INSERT INTO membership_entitlement_ledger_entry
            (id, tenant_id, organization_id, ledger_no, account_id, grant_id, benefit_id,
             subject_type, subject_id, direction, amount, balance_after, business_type,
             source_type, source_id, occurred_at, created_at)
         VALUES ($1, $2, $3, $1, $4, $5, $6, 'user', $7, 'credit', CAST($8 AS TEXT),
                 CAST($9 AS TEXT), 'quota_recharge', 'membership_quota_recharge', $10, NOW(), NOW())",
    )
    .bind(format!("credit-{grant_id}"))
    .bind(TENANT)
    .bind(ORGANIZATION)
    .bind(account_id)
    .bind(&grant_id)
    .bind(benefit_id)
    .bind(USER)
    .bind(quantity)
    .bind(quantity + 100)
    .bind(subscription_id)
    .execute(pool)
    .await
    .expect("insert paid quota recharge credit");
}

/// Coupon-granted internal purchase: one zero-amount subscription, two grants
/// (the coupon quota grant plus a plan benefit), and the coupon snapshot in the
/// quota grant's `grant_policy`.
async fn coupon_fixture(pool: &PgPool, order_id: &str) {
    let subscription_id = format!("subscription-{order_id}");
    let period_id = format!("period-{order_id}");
    insert_subscription(pool, &subscription_id, order_id, "user", USER, 1, 0).await;
    insert_period(pool, &subscription_id, &period_id, order_id).await;
    insert_grant(
        pool,
        &format!("grant-quota-{order_id}"),
        &subscription_id,
        &period_id,
        &format!("benefit-ai-quota-{order_id}"),
        100,
        &coupon_policy(order_id),
        100,
    )
    .await;
    insert_grant(
        pool,
        &format!("grant-points-{order_id}"),
        &subscription_id,
        &period_id,
        &format!("benefit-daily-points-{order_id}"),
        5,
        "membership_plan",
        5,
    )
    .await;
}

/// A separately purchased team seat subscription in the same tenant/organization.
async fn paid_seat_fixture(pool: &PgPool) {
    insert_subscription(
        pool,
        "subscription-paid-seats",
        "paid-seat-order",
        "organization",
        ORGANIZATION,
        5,
        2,
    )
    .await;
    sqlx::query(
        "INSERT INTO membership_seat_assignment
            (id, tenant_id, organization_id, subscription_id, seat_no, user_id,
             state, assigned_by_user_id, assigned_at, created_at, updated_at)
         VALUES ('seat-paid-1', $1, $2, 'subscription-paid-seats', 1, '920009',
                 'active', $3, NOW(), NOW(), NOW())",
    )
    .bind(TENANT)
    .bind(ORGANIZATION)
    .bind(USER)
    .execute(pool)
    .await
    .expect("insert paid seat");
    insert_grant(
        pool,
        "grant-paid-seats",
        "subscription-paid-seats",
        "period-paid-seats",
        "benefit-seat-points",
        50,
        "membership_plan",
        50,
    )
    .await;
}

/// A paid membership purchase: same order shape but no coupon snapshot and a
/// positive captured amount.
async fn paid_fixture(pool: &PgPool, order_id: &str) {
    let subscription_id = format!("subscription-{order_id}");
    let period_id = format!("period-{order_id}");
    insert_subscription(pool, &subscription_id, order_id, "user", USER, 1, 0).await;
    insert_period(pool, &subscription_id, &period_id, order_id).await;
    insert_grant(
        pool,
        &format!("grant-paid-{order_id}"),
        &subscription_id,
        &period_id,
        "benefit-points",
        100,
        "membership_plan",
        100,
    )
    .await;
    sqlx::query(
        "INSERT INTO membership_purchase_fulfillment
            (id, tenant_id, organization_id, owner_user_id, order_id, order_no, action,
             package_id, seats, paid_amount, currency_code, subscription_id, period_id,
             grant_ids, request_no, idempotency_key, paid_at, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, 'purchase', 21, 1, 6500, 'CNY', $7, $8,
                 json_build_array($9), $10, $11, NOW(), NOW(), NOW())",
    )
    .bind(format!("fulfillment-{order_id}"))
    .bind(TENANT)
    .bind(ORGANIZATION)
    .bind(USER)
    .bind(order_id)
    .bind(format!("ORD-{order_id}"))
    .bind(&subscription_id)
    .bind(&period_id)
    .bind(format!("grant-paid-{order_id}"))
    .bind(format!("fulfill-request-{order_id}"))
    .bind(format!("membership-purchase:fulfill:{order_id}"))
    .execute(pool)
    .await
    .expect("insert fulfillment snapshot");
}

async fn status(pool: &PgPool, table: &str, id: &str) -> String {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT status FROM {table} WHERE id = $1"
    )))
    .bind(id)
    .fetch_one(pool)
    .await
    .expect("status cell")
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn coupon_subscription_revoke_removes_its_grants_and_keeps_paid_seats() {
    let pool = test_pool().await;
    let order_id = "coupon-order";
    coupon_fixture(&pool, order_id).await;
    paid_seat_fixture(&pool).await;
    // A later paid period on the same subscription must survive: revocation is
    // scoped to the coupon order's own period, not the whole subscription id.
    insert_grant(
        &pool,
        &format!("grant-later-{order_id}"),
        &format!("subscription-{order_id}"),
        &format!("period-later-{order_id}"),
        "benefit-points",
        7,
        "membership_plan",
        7,
    )
    .await;
    // A paid quota recharge shares the coupon quota account. Revocation removes
    // only the coupon grant's quantity and keeps the recharge grant + balance.
    insert_paid_quota_recharge(
        &pool,
        order_id,
        &format!("subscription-{order_id}"),
        &format!("account-grant-quota-{order_id}"),
        &format!("benefit-ai-quota-{order_id}"),
        50,
    )
    .await;

    let store = PostgresCommerceMembershipStore::new(pool.clone());
    let outcome = store
        .revoke_coupon_subscription(revoke_command(order_id))
        .await
        .expect("coupon subscription revoke");

    assert!(outcome.accepted);
    assert!(!outcome.replayed);
    assert_eq!(outcome.fulfillment_status, "revoked");
    assert_eq!(outcome.subscription_id, format!("subscription-{order_id}"));
    assert_eq!(outcome.revoked_grant_count, 2);

    assert_eq!(
        status(
            &pool,
            "membership_subscription",
            &format!("subscription-{order_id}")
        )
        .await,
        "cancelled"
    );
    assert_eq!(
        status(&pool, "membership_period", &format!("period-{order_id}")).await,
        "cancelled"
    );
    for grant in [
        format!("grant-quota-{order_id}"),
        format!("grant-points-{order_id}"),
    ] {
        assert_eq!(
            status(&pool, "membership_entitlement_grant", &grant).await,
            "cancelled"
        );
    }
    assert_eq!(
        status(
            &pool,
            "membership_entitlement_grant",
            &format!("grant-later-{order_id}")
        )
        .await,
        "active"
    );
    let points_account: (String, String) = sqlx::query_as(
        "SELECT total_granted, balance FROM membership_entitlement_account WHERE id = $1",
    )
    .bind(format!("account-grant-points-{order_id}"))
    .fetch_one(&pool)
    .await
    .expect("revoked points account");
    assert_eq!(points_account, ("0".to_owned(), "0".to_owned()));
    let quota_account: (String, String, String) = sqlx::query_as(
        "SELECT total_granted, balance, status FROM membership_entitlement_account WHERE id = $1",
    )
    .bind(format!("account-grant-quota-{order_id}"))
    .fetch_one(&pool)
    .await
    .expect("quota account");
    assert_eq!(
        quota_account,
        ("50".to_owned(), "50".to_owned(), "active".to_owned())
    );
    assert_eq!(
        status(
            &pool,
            "membership_entitlement_grant",
            &format!("grant-recharge-{order_id}")
        )
        .await,
        "active"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM membership_entitlement_ledger_entry
             WHERE direction = 'debit' AND business_type = 'membership_coupon_revoke' AND source_id = $1"
        )
        .bind(&outcome.revocation_id)
        .fetch_one(&pool)
        .await
        .expect("revocation debits"),
        2
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM membership_change_log WHERE action = 'coupon_subscription_revoke'"
        )
        .fetch_one(&pool)
        .await
        .expect("audit rows"),
        1
    );

    // Paid seats and their subscription are untouched.
    assert_eq!(
        status(&pool, "membership_subscription", "subscription-paid-seats").await,
        "active"
    );
    let (seats_purchased, seats_used): (i32, i32) = sqlx::query_as(
        "SELECT seats_purchased, seats_used FROM membership_subscription WHERE id = 'subscription-paid-seats'",
    )
    .fetch_one(&pool)
    .await
    .expect("paid seat counters");
    assert_eq!((seats_purchased, seats_used), (5, 2));
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT state FROM membership_seat_assignment WHERE id = 'seat-paid-1'",
        )
        .fetch_one(&pool)
        .await
        .expect("paid seat state"),
        "active"
    );
    assert_eq!(
        status(&pool, "membership_entitlement_grant", "grant-paid-seats").await,
        "active"
    );
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn double_revoke_is_a_recorded_no_op() {
    let pool = test_pool().await;
    let order_id = "coupon-double";
    coupon_fixture(&pool, order_id).await;
    let store = PostgresCommerceMembershipStore::new(pool.clone());
    let first = store
        .revoke_coupon_subscription(revoke_command(order_id))
        .await
        .expect("first revoke");
    let second = store
        .revoke_coupon_subscription(revoke_command(order_id))
        .await
        .expect("second revoke");
    assert!(second.replayed);
    assert_eq!(first.revocation_id, second.revocation_id);
    assert_eq!(first.revoked_grant_count, second.revoked_grant_count);

    // A replayed caller with a fresh idempotency key still gets the recorded
    // outcome because idempotency is also keyed on (tenant, order).
    let mut new_key = revoke_command(order_id);
    new_key.idempotency_key = "membership-coupon-revoke:retry-with-new-key".to_owned();
    let third = store
        .revoke_coupon_subscription(new_key)
        .await
        .expect("order-scoped replay");
    assert!(third.replayed);
    assert_eq!(first.revocation_id, third.revocation_id);

    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM membership_entitlement_ledger_entry
             WHERE direction = 'debit' AND business_type = 'membership_coupon_revoke'"
        )
        .fetch_one(&pool)
        .await
        .expect("revocation debits"),
        2
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM membership_change_log WHERE action = 'coupon_subscription_revoke'"
        )
        .fetch_one(&pool)
        .await
        .expect("audit rows"),
        1
    );

    // The same idempotency key may never be repurposed for another order.
    let mut reused = revoke_command("coupon-other");
    reused.idempotency_key = revoke_command(order_id).idempotency_key;
    let error = store
        .revoke_coupon_subscription(reused)
        .await
        .expect_err("idempotency key reuse");
    assert_eq!(error.kind(), &CommerceServiceErrorKind::Conflict);
    assert!(
        error.message().contains("idempotency key"),
        "unexpected conflict: {}",
        error.message()
    );
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn revoking_a_paid_subscription_fails_closed() {
    let pool = test_pool().await;
    let order_id = "paid-order";
    paid_fixture(&pool, order_id).await;
    let store = PostgresCommerceMembershipStore::new(pool.clone());
    let error = store
        .revoke_coupon_subscription(revoke_command(order_id))
        .await
        .expect_err("paid subscription revoke");
    assert_eq!(error.kind(), &CommerceServiceErrorKind::Conflict);
    assert_eq!(
        status(
            &pool,
            "membership_subscription",
            &format!("subscription-{order_id}")
        )
        .await,
        "active"
    );
    assert_eq!(
        status(
            &pool,
            "membership_entitlement_grant",
            &format!("grant-paid-{order_id}")
        )
        .await,
        "active"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM membership_coupon_subscription_revocation"
        )
        .fetch_one(&pool)
        .await
        .expect("receipts"),
        0
    );
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn consumed_coupon_grant_fails_closed() {
    let pool = test_pool().await;
    let order_id = "coupon-consumed";
    coupon_fixture(&pool, order_id).await;
    sqlx::query(
        "INSERT INTO membership_entitlement_ledger_entry
            (id, tenant_id, organization_id, ledger_no, account_id, grant_id, benefit_id,
             subject_type, subject_id, direction, amount, balance_after, business_type,
             source_type, source_id, occurred_at, created_at)
         VALUES ('usage-1', $1, $2, 'usage-1', $3, $4, 'benefit-ai-quota', 'user', $5,
                 'debit', '1', '99', 'coupon_subscription_quota_usage', 'usage', 'usage-1',
                 NOW(), NOW())",
    )
    .bind(TENANT)
    .bind(ORGANIZATION)
    .bind(format!("account-grant-quota-{order_id}"))
    .bind(format!("grant-quota-{order_id}"))
    .bind(USER)
    .execute(&pool)
    .await
    .expect("insert consumption");
    let store = PostgresCommerceMembershipStore::new(pool.clone());
    let error = store
        .revoke_coupon_subscription(revoke_command(order_id))
        .await
        .expect_err("consumed coupon grant");
    assert_eq!(error.kind(), &CommerceServiceErrorKind::Conflict);
    assert_eq!(
        status(
            &pool,
            "membership_subscription",
            &format!("subscription-{order_id}")
        )
        .await,
        "active"
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM membership_coupon_subscription_revocation"
        )
        .fetch_one(&pool)
        .await
        .expect("receipts"),
        0
    );
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn revoke_requires_an_order_scoped_subscription() {
    let pool = test_pool().await;
    let store = PostgresCommerceMembershipStore::new(pool.clone());
    let error = store
        .revoke_coupon_subscription(revoke_command("missing-coupon-order"))
        .await
        .expect_err("missing subscription");
    assert_eq!(error.kind(), &CommerceServiceErrorKind::Conflict);
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn concurrent_coupon_revoke_is_claimed_once() {
    let pool = test_pool().await;
    let order_id = "coupon-concurrent";
    coupon_fixture(&pool, order_id).await;
    let store = PostgresCommerceMembershipStore::new(pool.clone());
    let (first, second) = tokio::join!(
        store.revoke_coupon_subscription(revoke_command(order_id)),
        store.revoke_coupon_subscription(revoke_command(order_id)),
    );
    let first = first.expect("first revoke");
    let second = second.expect("second revoke");
    assert!(first.replayed ^ second.replayed);
    assert_eq!(first.revocation_id, second.revocation_id);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM membership_entitlement_ledger_entry
             WHERE direction = 'debit' AND business_type = 'membership_coupon_revoke'"
        )
        .fetch_one(&pool)
        .await
        .expect("revocation debits"),
        2
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM membership_change_log WHERE action = 'coupon_subscription_revoke'"
        )
        .fetch_one(&pool)
        .await
        .expect("audit rows"),
        1
    );
}
