//! Run with SDKWORK_DATABASE_TEST_POSTGRES_URL and --ignored. Each test owns an isolated schema.

use std::sync::atomic::{AtomicU64, Ordering};

use sdkwork_contract_service::CommerceServiceErrorKind;
use sdkwork_membership_repository_sqlx::{
    AppMembershipSubject, CompensateMembershipPurchaseCommand, MembershipPurchaseRefundPort,
    PostgresCommerceMembershipStore,
};
use sqlx::postgres::PgPoolOptions;
use sqlx::{postgres::PgConnectOptions, PgPool};
use std::str::FromStr;

static SCHEMA_SEQUENCE: AtomicU64 = AtomicU64::new(0);

async fn test_pool() -> PgPool {
    let url = std::env::var("SDKWORK_DATABASE_TEST_POSTGRES_URL")
        .expect("SDKWORK_DATABASE_TEST_POSTGRES_URL is required");
    let sequence = SCHEMA_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let schema = format!("membership_refund_{}_{}", std::process::id(), sequence);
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
        "../../../database/migrations/postgres/0006_membership_purchase_refund.up.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply membership refund migration");
    admin.close().await;
    pool
}

fn subject(tenant: i64, organization: i64, user: i64) -> AppMembershipSubject {
    AppMembershipSubject {
        tenant_id: tenant,
        organization_id: organization,
        user_id: user,
    }
}

fn refund_command(order_id: &str) -> CompensateMembershipPurchaseCommand {
    CompensateMembershipPurchaseCommand {
        subject: subject(910001, 910002, 910003),
        refund_id: format!("refund-{order_id}"),
        refund_no: format!("RF-{order_id}"),
        order_id: order_id.to_owned(),
        amount: 6500,
        currency_code: "CNY".to_owned(),
        request_no: format!("request-{order_id}"),
        idempotency_key: format!("membership-refund:refund-{order_id}"),
    }
}

async fn fixture(pool: &PgPool, order_id: &str, action: &str, seats: i64) {
    let tenant = "910001";
    let organization = "910002";
    let user = "910003";
    let now = "2026-07-01T00:00:00Z";
    let later = "2026-08-01T00:00:00Z";
    let subscription_id = format!("subscription-{order_id}");
    let period_id = format!("period-{order_id}");
    sqlx::query(
        "INSERT INTO membership_subscription
            (id, tenant_id, organization_id, subscription_no, subject_type, subject_id,
             owner_user_id, plan_id, package_id, current_period_id, source_order_id, status,
             starts_at, expires_at, seats_purchased, seats_used, created_at, updated_at)
         VALUES ($1, $2, $3, $4, 'user', $5, $5, $6, $7, $8, $9, 'active',
                 CAST($10 AS TIMESTAMPTZ), CAST($11 AS TIMESTAMPTZ), $12, 0,
                 CAST($10 AS TIMESTAMPTZ), CAST($10 AS TIMESTAMPTZ))",
    )
    .bind(&subscription_id)
    .bind(tenant)
    .bind(organization)
    .bind(format!("SUB-{order_id}"))
    .bind(user)
    .bind(format!("plan-{order_id}"))
    .bind(format!("package-{order_id}"))
    .bind(&period_id)
    .bind(order_id)
    .bind(now)
    .bind(later)
    .bind(seats)
    .execute(pool)
    .await
    .expect("insert subscription");
    sqlx::query(
        "INSERT INTO membership_period
            (id, tenant_id, organization_id, period_no, subscription_id, subject_type,
             subject_id, plan_id, starts_at, ends_at, status, source_order_id, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, 'user', $6, $7,
                 CAST($8 AS TIMESTAMPTZ), CAST($9 AS TIMESTAMPTZ), 'active', $10,
                 CAST($8 AS TIMESTAMPTZ), CAST($8 AS TIMESTAMPTZ))",
    )
    .bind(&period_id).bind(tenant).bind(organization).bind(format!("PER-{order_id}"))
    .bind(&subscription_id).bind(user).bind(format!("plan-{order_id}")).bind(now).bind(later)
    .bind(order_id).execute(pool).await.expect("insert period");
    let account_id = format!("account-{order_id}");
    let grant_id = format!("grant-{order_id}");
    sqlx::query(
        "INSERT INTO membership_entitlement_account
            (id, tenant_id, organization_id, account_no, benefit_id, subject_type, subject_id,
             total_granted, total_used, balance, status, expires_at, created_at, updated_at)
         VALUES ($1, $2, $3, $4, 'benefit-points', 'user', $5, '100', '0', '100', 'active', CAST($6 AS TIMESTAMPTZ), CAST($7 AS TIMESTAMPTZ), CAST($7 AS TIMESTAMPTZ))",
    )
    .bind(&account_id).bind(tenant).bind(organization).bind(format!("ACC-{order_id}"))
    .bind(user).bind(later).bind(now).execute(pool).await.expect("insert entitlement account");
    sqlx::query(
        "INSERT INTO membership_entitlement_grant
            (id, tenant_id, organization_id, grant_no, benefit_id, subject_type, subject_id,
             source_type, source_id, period_id, granted_quantity, status, starts_at, expires_at,
             created_at, updated_at)
         VALUES ($1, $2, $3, $4, 'benefit-points', 'user', $5, 'membership_subscription', $6,
                 $7, '100', 'active', CAST($8 AS TIMESTAMPTZ), CAST($9 AS TIMESTAMPTZ),
                 CAST($8 AS TIMESTAMPTZ), CAST($8 AS TIMESTAMPTZ))",
    )
    .bind(&grant_id)
    .bind(tenant)
    .bind(organization)
    .bind(format!("GR-{order_id}"))
    .bind(user)
    .bind(&subscription_id)
    .bind(&period_id)
    .bind(now)
    .bind(later)
    .execute(pool)
    .await
    .expect("insert grant");
    sqlx::query(
        "INSERT INTO membership_entitlement_ledger_entry
            (id, tenant_id, organization_id, ledger_no, account_id, grant_id, benefit_id,
             subject_type, subject_id, direction, amount, balance_after, business_type,
             source_type, source_id, occurred_at, created_at)
         VALUES ($1, $2, $3, $1, $4, $5, 'benefit-points', 'user', $6, 'credit', '100', '100',
                 'membership_purchase', 'membership_subscription', $7,
                 CAST($8 AS TIMESTAMPTZ), CAST($8 AS TIMESTAMPTZ))",
    )
    .bind(format!("credit-{order_id}"))
    .bind(tenant)
    .bind(organization)
    .bind(&account_id)
    .bind(&grant_id)
    .bind(user)
    .bind(&subscription_id)
    .bind(now)
    .execute(pool)
    .await
    .expect("insert credit ledger");
    sqlx::query(
        "INSERT INTO membership_purchase_fulfillment
            (id, tenant_id, organization_id, owner_user_id, order_id, order_no, action,
             package_id, seats, paid_amount, currency_code, subscription_id, period_id,
             grant_ids, request_no, idempotency_key, paid_at, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, 21, $8, 6500, 'CNY', $9, $10,
                 json_build_array($11), $12, $13, CAST($14 AS TIMESTAMPTZ),
                 CAST($14 AS TIMESTAMPTZ), CAST($14 AS TIMESTAMPTZ))",
    )
    .bind(format!("fulfillment-{order_id}"))
    .bind(tenant)
    .bind(organization)
    .bind(user)
    .bind(order_id)
    .bind(format!("ORD-{order_id}"))
    .bind(action)
    .bind(seats)
    .bind(&subscription_id)
    .bind(&period_id)
    .bind(&grant_id)
    .bind(format!("fulfill-request-{order_id}"))
    .bind(format!("membership-purchase:fulfill:{order_id}"))
    .bind(now)
    .execute(pool)
    .await
    .expect("insert fulfillment snapshot");
}

async fn add_second_grant(pool: &PgPool, order_id: &str) {
    sqlx::query(
        "INSERT INTO membership_entitlement_account
            (id, tenant_id, organization_id, account_no, benefit_id, subject_type, subject_id,
             total_granted, total_used, balance, status, expires_at, created_at, updated_at)
         VALUES ($1, '910001', '910002', $1, 'benefit-quota', 'user', '910003',
                 '5', '0', '5', 'active', '2026-08-01T00:00:00Z', NOW(), NOW())",
    )
    .bind(format!("account-extra-{order_id}"))
    .execute(pool)
    .await
    .expect("insert second entitlement account");
    sqlx::query(
        "INSERT INTO membership_entitlement_grant
            (id, tenant_id, organization_id, grant_no, benefit_id, subject_type, subject_id,
             source_type, source_id, period_id, granted_quantity, status, starts_at, expires_at,
             created_at, updated_at)
         VALUES ($1, '910001', '910002', $1, 'benefit-quota', 'user', '910003',
                 'membership_subscription', $2, $3, '5', 'active', NOW(), '2026-08-01T00:00:00Z',
                 NOW(), NOW())",
    )
    .bind(format!("grant-extra-{order_id}"))
    .bind(format!("subscription-{order_id}"))
    .bind(format!("period-{order_id}"))
    .execute(pool)
    .await
    .expect("insert second grant");
    sqlx::query(
        "INSERT INTO membership_entitlement_ledger_entry
            (id, tenant_id, organization_id, ledger_no, account_id, grant_id, benefit_id,
             subject_type, subject_id, direction, amount, balance_after, business_type,
             source_type, source_id, occurred_at, created_at)
         VALUES ($1, '910001', '910002', $1, $2, $3, 'benefit-quota', 'user', '910003',
                 'credit', '5', '5', 'membership_purchase', 'membership_subscription', $4, NOW(), NOW())",
    )
    .bind(format!("credit-extra-{order_id}"))
    .bind(format!("account-extra-{order_id}"))
    .bind(format!("grant-extra-{order_id}"))
    .bind(format!("subscription-{order_id}"))
    .execute(pool)
    .await
    .expect("insert second credit");
    sqlx::query(
        "UPDATE membership_purchase_fulfillment
         SET grant_ids = grant_ids || json_build_array($2)::JSONB WHERE order_id = $1",
    )
    .bind(order_id)
    .bind(format!("grant-extra-{order_id}"))
    .execute(pool)
    .await
    .expect("extend fulfillment grants");
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn full_purchase_refund_compensates_once_under_concurrency() {
    let pool = test_pool().await;
    fixture(&pool, "purchase-concurrent", "purchase", 2).await;
    add_second_grant(&pool, "purchase-concurrent").await;
    let store = PostgresCommerceMembershipStore::new(pool.clone());
    let command = refund_command("purchase-concurrent");
    let (first, second) = tokio::join!(
        store.compensate_paid_purchase(command.clone()),
        store.compensate_paid_purchase(command.clone()),
    );
    let first = first.expect("first refund");
    let second = second.expect("second refund");
    assert!(first.replayed ^ second.replayed);
    assert_eq!(first.compensation_id, second.compensation_id);
    let replay = store
        .compensate_paid_purchase(command.clone())
        .await
        .expect("replay");
    assert!(replay.replayed);
    let mut conflicting_replay = command;
    conflicting_replay.amount = 6499;
    let error = store
        .compensate_paid_purchase(conflicting_replay)
        .await
        .expect_err("refund identity reuse");
    assert_eq!(error.kind(), &CommerceServiceErrorKind::Conflict);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT CAST(balance AS BIGINT) FROM membership_entitlement_account WHERE id = 'account-purchase-concurrent'")
            .fetch_one(&pool).await.expect("balance"), 0,
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT status FROM membership_subscription WHERE id = 'subscription-purchase-concurrent'")
            .fetch_one(&pool).await.expect("subscription"), "cancelled",
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM membership_entitlement_ledger_entry WHERE direction = 'debit' AND source_id = 'refund-purchase-concurrent'")
            .fetch_one(&pool).await.expect("refund debit count"), 2,
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM membership_change_log WHERE action = 'refund_compensation'"
        )
        .fetch_one(&pool)
        .await
        .expect("audit count"),
        1,
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT reversed_ledger_id FROM membership_entitlement_ledger_entry WHERE direction = 'debit'")
            .fetch_one(&pool).await.expect("reversal link"), "credit-purchase-concurrent",
    );
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn refund_rejects_conflicting_facts_consumption_and_cross_tenant_access() {
    let pool = test_pool().await;
    fixture(&pool, "purchase-conflicts", "purchase", 2).await;
    let store = PostgresCommerceMembershipStore::new(pool.clone());
    let mut different_amount = refund_command("purchase-conflicts");
    different_amount.amount = 6499;
    let error = store
        .compensate_paid_purchase(different_amount)
        .await
        .expect_err("partial refund");
    assert_eq!(error.kind(), &CommerceServiceErrorKind::Conflict);
    let mut other_tenant = refund_command("purchase-conflicts");
    other_tenant.subject.tenant_id += 1;
    let error = store
        .compensate_paid_purchase(other_tenant)
        .await
        .expect_err("cross tenant");
    assert_eq!(error.kind(), &CommerceServiceErrorKind::InvalidState);
    sqlx::query(
        "INSERT INTO membership_entitlement_ledger_entry
            (id, tenant_id, organization_id, ledger_no, account_id, grant_id, benefit_id,
             subject_type, subject_id, direction, amount, balance_after, business_type,
             source_type, source_id, occurred_at, created_at)
         VALUES ('debit-consumed', '910001', '910002', 'debit-consumed', 'account-purchase-conflicts',
                 'grant-purchase-conflicts', 'benefit-points', 'user', '910003', 'debit', '1', '99',
                 'consume', 'usage', 'usage-1', NOW(), NOW())",
    ).execute(&pool).await.expect("insert consumption");
    let error = store
        .compensate_paid_purchase(refund_command("purchase-conflicts"))
        .await
        .expect_err("consumed entitlement");
    assert_eq!(error.kind(), &CommerceServiceErrorKind::Conflict);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM membership_purchase_refund_receipt WHERE status = 'compensated'"
        )
        .fetch_one(&pool)
        .await
        .expect("receipt"),
        0,
    );
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn recharge_and_seat_expansion_reverse_only_their_own_effects() {
    let pool = test_pool().await;
    fixture(&pool, "quota-recharge", "recharge", 1).await;
    let seat_pool = test_pool().await;
    fixture(&seat_pool, "seat-expansion", "add_seats", 2).await;
    sqlx::query("UPDATE membership_subscription SET seats_purchased = 4, seats_used = 3 WHERE id = 'subscription-seat-expansion'")
        .execute(&seat_pool).await.expect("prepare occupied seats");
    let store = PostgresCommerceMembershipStore::new(pool.clone());
    store
        .compensate_paid_purchase(refund_command("quota-recharge"))
        .await
        .expect("recharge refund");
    let status: String = sqlx::query_scalar(
        "SELECT status FROM membership_subscription WHERE id = 'subscription-quota-recharge'",
    )
    .fetch_one(&pool)
    .await
    .expect("recharge subscription status");
    assert_eq!(status, "active");
    let seat_store = PostgresCommerceMembershipStore::new(seat_pool.clone());
    let error = seat_store
        .compensate_paid_purchase(refund_command("seat-expansion"))
        .await
        .expect_err("occupied seat refund");
    assert_eq!(error.kind(), &CommerceServiceErrorKind::Conflict);
    assert_eq!(
        sqlx::query_scalar::<_, i32>("SELECT seats_purchased FROM membership_subscription WHERE id = 'subscription-seat-expansion'")
            .fetch_one(&seat_pool).await.expect("seat count"), 4,
    );
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn renewal_restores_previous_projection_but_superseded_upgrades_fail_closed() {
    for action in ["renew", "upgrade"] {
        let pool = test_pool().await;
        let order_id = format!("{action}-restore");
        fixture(&pool, &order_id, action, 1).await;
        let previous_period = format!("period-previous-{action}");
        sqlx::query(
            "INSERT INTO membership_period
                (id, tenant_id, organization_id, period_no, subscription_id, subject_type,
                 subject_id, plan_id, starts_at, ends_at, status, source_order_id, created_at, updated_at)
             VALUES ($1, '910001', '910002', $1, $2, 'user', '910003', 'previous-plan',
                     '2026-05-01T00:00:00Z', '2026-06-01T00:00:00Z', 'expired', 'previous-order',
                     NOW(), NOW())",
        )
        .bind(&previous_period)
        .bind(format!("subscription-{order_id}"))
        .execute(&pool)
        .await
        .expect("insert previous period");
        sqlx::query(
            "UPDATE membership_subscription
             SET plan_id = 'previous-plan', package_id = 'previous-package',
                 current_period_id = $2, source_order_id = 'previous-order',
                 starts_at = '2026-05-01T00:00:00Z', expires_at = '2026-06-01T00:00:00Z',
                 status = 'expired' WHERE id = $1",
        )
        .bind(format!("subscription-{order_id}"))
        .bind(&previous_period)
        .execute(&pool)
        .await
        .expect("prepare previous subscription");
        sqlx::query(
            "UPDATE membership_purchase_fulfillment
             SET previous_subscription_json = (SELECT to_jsonb(ms) FROM membership_subscription ms WHERE ms.id = $2)
             WHERE order_id = $1",
        )
        .bind(&order_id)
        .bind(format!("subscription-{order_id}"))
        .execute(&pool)
        .await
        .expect("save previous projection");
        sqlx::query("UPDATE membership_subscription SET source_order_id = $2 WHERE id = $1")
            .bind(format!("subscription-{order_id}"))
            .bind(&order_id)
            .execute(&pool)
            .await
            .expect("mark renewed order current");
        let store = PostgresCommerceMembershipStore::new(pool.clone());
        if action == "upgrade" {
            sqlx::query(
                "UPDATE membership_subscription SET source_order_id = 'later-order' WHERE id = $1",
            )
            .bind(format!("subscription-{order_id}"))
            .execute(&pool)
            .await
            .expect("supersede upgrade");
            let error = store
                .compensate_paid_purchase(refund_command(&order_id))
                .await
                .expect_err("superseded order");
            assert_eq!(error.kind(), &CommerceServiceErrorKind::Conflict);
        } else {
            store
                .compensate_paid_purchase(refund_command(&order_id))
                .await
                .expect("renewal refund");
            let restored: (String, String, String) = sqlx::query_as(
                "SELECT status, source_order_id, plan_id FROM membership_subscription WHERE id = $1",
            )
            .bind(format!("subscription-{order_id}"))
            .fetch_one(&pool)
            .await
            .expect("restored subscription");
            assert_eq!(
                restored,
                (
                    "expired".to_owned(),
                    "previous-order".to_owned(),
                    "previous-plan".to_owned()
                )
            );
        }
    }
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn refund_rejects_legacy_orders_without_fulfillment_evidence() {
    let pool = test_pool().await;
    let store = PostgresCommerceMembershipStore::new(pool);
    let error = store
        .compensate_paid_purchase(refund_command("legacy-without-snapshot"))
        .await
        .expect_err("missing snapshot");
    assert_eq!(error.kind(), &CommerceServiceErrorKind::InvalidState);
}
