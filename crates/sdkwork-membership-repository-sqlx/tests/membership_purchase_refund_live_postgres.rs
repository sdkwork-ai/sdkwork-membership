//! Run with SDKWORK_DATABASE_TEST_POSTGRES_URL and --ignored. Each test owns an isolated schema.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use sdkwork_account_repository_sqlx::PostgresCommerceAccountStore;
use sdkwork_account_service::{
    AccountTokenBankLotPort, CapTokenBankLotSourceCommand, ExpireTokenBankLotsCommand,
    GrantTokenBankLotCommand, TokenBankLotCapFuture, TokenBankLotExpireFuture,
    TokenBankLotGrantFuture,
};
use sdkwork_contract_service::{
    CommerceMoney, CommerceRequestHash, CommerceServiceErrorKind,
};
use sdkwork_membership_repository_sqlx::{
    process_due_team_credit_postings, AppMembershipSubject, CompensateMembershipPurchaseCommand,
    MembershipPurchaseRefundPort, PostgresCommerceMembershipStore,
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
    sqlx::raw_sql(include_str!(
        "../../../database/migrations/postgres/0022_membership_bulk_release_idempotency_and_refund_credit_cap.up.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply bulk release and refund credit cap migration");
    sqlx::raw_sql(include_str!(
        "../../../../sdkwork-account/database/ddl/baseline/postgres/0001_account_baseline.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply account baseline for the refund-credit account cap port");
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

async fn seed_team_credit_cycle(
    pool: &PgPool,
    tenant: &str,
    organization: &str,
    subscription_id: &str,
    period_id: &str,
    cycle_key: &str,
    cycle_start: &str,
    cycle_end: &str,
    base_credit_amount: i64,
) -> String {
    let cycle_id = format!("cycle-{subscription_id}-{cycle_key}");
    let now = chrono::Utc::now().to_rfc3339();
    sqlx::query(
        "INSERT INTO membership_team_credit_cycle
            (id, tenant_id, organization_id, subscription_id, period_id, cycle_key,
             cycle_start, cycle_end, anchor_at, timezone, seats_basis,
             monthly_rate_per_seat, base_credit_amount, status, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, CAST($7 AS TIMESTAMPTZ),
                 CAST($8 AS TIMESTAMPTZ), CAST($7 AS TIMESTAMPTZ), 'UTC', 2, 1000,
                 $9, 'active', CAST($10 AS TIMESTAMPTZ), CAST($10 AS TIMESTAMPTZ))",
    )
    .bind(&cycle_id)
    .bind(tenant)
    .bind(organization)
    .bind(subscription_id)
    .bind(period_id)
    .bind(cycle_key)
    .bind(cycle_start)
    .bind(cycle_end)
    .bind(base_credit_amount)
    .bind(&now)
    .execute(pool)
    .await
    .expect("seed team credit cycle");
    cycle_id
}

#[allow(clippy::too_many_arguments)]
async fn seed_team_credit_posting(
    pool: &PgPool,
    tenant: &str,
    organization: &str,
    subscription_id: &str,
    cycle_id: &str,
    cycle_key: &str,
    posting_suffix: &str,
    kind: &str,
    source_order_id: Option<&str>,
    amount: i64,
    expires_at: &str,
) {
    let now = chrono::Utc::now().to_rfc3339();
    let account_organization_id = organization.parse::<i64>().expect("numeric organization");
    sqlx::query(
        "INSERT INTO membership_team_credit_posting
            (id, tenant_id, organization_id, account_organization_id, subscription_id,
             cycle_id, cycle_key, posting_key, posting_ref, kind, source_order_id,
             amount, expires_at, status, attempts, next_attempt_at, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11,
                 $12, CAST($13 AS TIMESTAMPTZ), 'posted', 0, CAST($14 AS TIMESTAMPTZ),
                 CAST($14 AS TIMESTAMPTZ), CAST($14 AS TIMESTAMPTZ))",
    )
    .bind(format!("posting-{posting_suffix}"))
    .bind(tenant)
    .bind(organization)
    .bind(account_organization_id)
    .bind(subscription_id)
    .bind(cycle_id)
    .bind(cycle_key)
    .bind(format!("posting-key-{posting_suffix}"))
    .bind(format!("posting-ref-{posting_suffix}"))
    .bind(kind)
    .bind(source_order_id)
    .bind(amount)
    .bind(expires_at)
    .bind(&now)
    .execute(pool)
    .await
    .expect("seed team credit posting");
}

#[allow(clippy::too_many_arguments)]
async fn grant_account_lot(
    account_store: &PostgresCommerceAccountStore,
    tenant: &str,
    organization: &str,
    source_type: &str,
    source_id: &str,
    posting_ref: &str,
    amount: &str,
    expires_at: Option<&str>,
    idempotency_key: &str,
) {
    let command = GrantTokenBankLotCommand::new(
        tenant,
        Some(organization),
        "",
        organization,
        CommerceMoney::new(amount).expect("lot amount"),
        source_type,
        source_id,
        posting_ref,
        expires_at,
        &format!("tx:{idempotency_key}"),
        &format!("req:{idempotency_key}"),
        idempotency_key,
    )
    .expect("account lot grant command")
    .with_cap_eligible(true)
    .with_account_subject("ORGANIZATION", "GENERAL");
    let hash = CommerceRequestHash::new(&sdkwork_utils_rust::sha256_hash(
        format!("lot-hash:{idempotency_key}").as_bytes(),
    ))
    .expect("account lot hash");
    account_store
        .grant_token_bank_lot(command, hash)
        .await
        .expect("grant account lot");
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

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn team_subscription_refund_caps_unspent_team_credits_and_preserves_topup() {
    let pool = test_pool().await;
    let order_id = "team-refund-credit";
    fixture(&pool, order_id, "purchase", 2).await;
    let tenant = "910001";
    let organization = "910002";
    let subscription_id = format!("subscription-{order_id}");
    let period_id = format!("period-{order_id}");
    sqlx::query(
        "UPDATE membership_subscription
         SET subject_type = 'organization', subject_id = $2
         WHERE id = $1",
    )
    .bind(&subscription_id)
    .bind(organization)
    .execute(&pool)
    .await
    .expect("turn the fixture subscription into a team subscription");

    let now = chrono::Utc::now();
    let cycle_start = (now - chrono::Duration::days(1)).to_rfc3339();
    let cycle_end = (now + chrono::Duration::days(1)).to_rfc3339();
    let expires_at = (now + chrono::Duration::days(10)).to_rfc3339();
    let now_text = now.to_rfc3339();
    let cycle_id = format!("cycle-{order_id}");
    let cycle_key = "2026-12";
    let source_id = format!("{subscription_id}:{cycle_key}");
    sqlx::query(
        "INSERT INTO membership_team_credit_cycle
            (id, tenant_id, organization_id, subscription_id, period_id, cycle_key,
             cycle_start, cycle_end, anchor_at, timezone, seats_basis,
             monthly_rate_per_seat, base_credit_amount, status, created_at, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, CAST($7 AS TIMESTAMPTZ),
                 CAST($8 AS TIMESTAMPTZ), CAST($7 AS TIMESTAMPTZ), 'UTC', 2, 1000,
                 2000, 'active', CAST($9 AS TIMESTAMPTZ), CAST($9 AS TIMESTAMPTZ))",
    )
    .bind(&cycle_id)
    .bind(tenant)
    .bind(organization)
    .bind(&subscription_id)
    .bind(&period_id)
    .bind(cycle_key)
    .bind(&cycle_start)
    .bind(&cycle_end)
    .bind(&now_text)
    .execute(&pool)
    .await
    .expect("seed the team credit cycle");
    sqlx::query(
        "INSERT INTO membership_team_credit_posting
            (id, tenant_id, organization_id, account_organization_id, subscription_id,
             cycle_id, cycle_key, posting_key, posting_ref, kind, source_order_id,
             amount, expires_at, status, attempts, next_attempt_at, created_at, updated_at)
         VALUES ($1, $2, $3, 910002, $4, $5, $6, $7, $8, 'monthly_base', NULL,
                 2000, CAST($9 AS TIMESTAMPTZ), 'posted', 0, CAST($10 AS TIMESTAMPTZ),
                 CAST($10 AS TIMESTAMPTZ), CAST($10 AS TIMESTAMPTZ))",
    )
    .bind(format!("posting-{order_id}"))
    .bind(tenant)
    .bind(organization)
    .bind(&subscription_id)
    .bind(&cycle_id)
    .bind(cycle_key)
    .bind(format!("posting-key-{order_id}"))
    .bind(format!("posting-ref-{order_id}"))
    .bind(&expires_at)
    .bind(&now_text)
    .execute(&pool)
    .await
    .expect("seed the posted team credit obligation");

    let account_store = PostgresCommerceAccountStore::new(pool.clone());
    let team_lot = account_store
        .grant_token_bank_lot(
            GrantTokenBankLotCommand::new(
                tenant,
                Some(organization),
                "",
                organization,
                CommerceMoney::new("2000").expect("team credit amount"),
                "team_seat_credit",
                &source_id,
                "refund-team-credit-posting",
                Some(&expires_at),
                "refund-team-credit-tx",
                "refund-team-credit-req",
                "refund-team-credit-idem",
            )
            .expect("team lot grant command")
            .with_cap_eligible(true)
            .with_account_subject("ORGANIZATION", "GENERAL"),
            CommerceRequestHash::new(&sdkwork_utils_rust::sha256_hash(
                b"refund-team-credit-team-lot",
            ))
            .expect("team lot hash"),
        )
        .await
        .expect("grant the real team seat-credit lot");
    assert_eq!(team_lot.lot.remaining_amount, "2000");
    let topup_lot = account_store
        .grant_token_bank_lot(
            GrantTokenBankLotCommand::new(
                tenant,
                Some(organization),
                "",
                organization,
                CommerceMoney::new("700").expect("topup amount"),
                "paid_token_bank_topup",
                "topup:refund-team",
                "refund-team-topup-posting",
                None,
                "refund-team-topup-tx",
                "refund-team-topup-req",
                "refund-team-topup-idem",
            )
            .expect("topup grant command")
            .with_cap_eligible(true)
            .with_account_subject("ORGANIZATION", "GENERAL"),
            CommerceRequestHash::new(&sdkwork_utils_rust::sha256_hash(
                b"refund-team-credit-topup",
            ))
            .expect("topup hash"),
        )
        .await
        .expect("grant the paid topup into the same team wallet");
    assert_eq!(topup_lot.lot.remaining_amount, "700");

    let store = PostgresCommerceMembershipStore::new(pool.clone());
    let command = refund_command(order_id);
    let refunded = store
        .compensate_paid_purchase(command.clone())
        .await
        .expect("refund the team subscription");
    assert!(!refunded.replayed);
    let cap: (i64, String, String, Option<String>, String) = sqlx::query_as(
        "SELECT target_remaining_amount, source_type, source_id, refund_receipt_id, status
         FROM membership_team_credit_cap_posting
         WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(tenant)
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("queued refund clawback obligation");
    assert_eq!(cap.0, 0);
    assert_eq!(cap.1, "team_seat_credit");
    assert_eq!(cap.2, source_id);
    assert!(cap.3.is_some());
    assert_eq!(cap.4, "pending");

    let replay = store
        .compensate_paid_purchase(command.clone())
        .await
        .expect("refund replay");
    assert!(replay.replayed);
    let cap_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_team_credit_cap_posting
         WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(tenant)
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("refund replay cap count");
    assert_eq!(1, cap_count, "refund replay must not enqueue a second cap");

    let process_at = chrono::Utc::now().to_rfc3339();
    let processed = process_due_team_credit_postings(&pool, &account_store, &process_at, 10)
        .await
        .expect("apply the refund clawback through the real account cap port");
    assert_eq!(1, processed.credit_caps_posted);
    let (granted, remaining): (i64, i64) = sqlx::query_as(
        "SELECT granted_amount, remaining_amount FROM acct_token_bank_lot
         WHERE tenant_id = $1 AND source_type = 'team_seat_credit'",
    )
    .bind(tenant.parse::<i64>().expect("numeric tenant"))
    .fetch_one(&pool)
    .await
    .expect("team credit lot after refund cap");
    assert_eq!(
        (granted, remaining),
        (2000, 0),
        "unspent team Credits are forfeited without rewriting the original grant"
    );
    let topup: (i64, i64) = sqlx::query_as(
        "SELECT granted_amount, remaining_amount FROM acct_token_bank_lot
         WHERE tenant_id = $1 AND source_type = 'paid_token_bank_topup'",
    )
    .bind(tenant.parse::<i64>().expect("numeric tenant"))
    .fetch_one(&pool)
    .await
    .expect("paid topup lot after refund cap");
    assert_eq!(
        topup,
        (700, 700),
        "the paid topup source is not part of the team seat-credit clawback"
    );
    let available: i64 = sqlx::query_scalar(
        "SELECT CAST(available_amount AS BIGINT) FROM acct_account
         WHERE tenant_id = $1 AND organization_id = $2 AND asset_code = 'token_bank'",
    )
    .bind(tenant.parse::<i64>().expect("numeric tenant"))
    .bind(organization.parse::<i64>().expect("numeric organization"))
    .fetch_one(&pool)
    .await
    .expect("team wallet aggregate after refund cap");
    assert_eq!(700, available, "only the paid topup remains spendable");
    let forfeit_ledger_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM acct_ledger_entry
         WHERE tenant_id = $1 AND business_type = 'token_bank_cap_forfeit'",
    )
    .bind(tenant.parse::<i64>().expect("numeric tenant"))
    .fetch_one(&pool)
    .await
    .expect("count refund forfeit ledger entries");
    assert_eq!(1, forfeit_ledger_count);

    let replay_at = chrono::Utc::now().to_rfc3339();
    let after_replay = process_due_team_credit_postings(&pool, &account_store, &replay_at, 10)
        .await
        .expect("second credit processing pass after refund");
    assert_eq!(0, after_replay.credit_caps_posted);
    let forfeit_ledger_after: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM acct_ledger_entry
         WHERE tenant_id = $1 AND business_type = 'token_bank_cap_forfeit'",
    )
    .bind(tenant.parse::<i64>().expect("numeric tenant"))
    .fetch_one(&pool)
    .await
    .expect("count refund forfeit ledger entries after replay");
    assert_eq!(forfeit_ledger_count, forfeit_ledger_after);
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn add_seats_refund_caps_only_removed_seat_expansion_credits() {
    let pool = test_pool().await;
    let order_id = "team-add-seats-refund";
    let tenant = "910001";
    let organization = "910002";
    let tenant_numeric = tenant.parse::<i64>().expect("numeric tenant");
    let organization_numeric = organization.parse::<i64>().expect("numeric organization");
    let subscription_id = format!("subscription-{order_id}");
    let period_id = format!("period-{order_id}");
    fixture(&pool, order_id, "add_seats", 2).await;
    sqlx::query(
        "UPDATE membership_subscription
         SET subject_type = 'organization', subject_id = $2, seats_purchased = 4
         WHERE id = $1",
    )
    .bind(&subscription_id)
    .bind(organization)
    .execute(&pool)
    .await
    .expect("turn the add_seats fixture into a team subscription with expanded seats");

    let now = chrono::Utc::now();
    let starts = (now - chrono::Duration::days(1)).to_rfc3339();
    let ends = (now + chrono::Duration::days(30)).to_rfc3339();
    let expires_at = (now + chrono::Duration::days(10)).to_rfc3339();
    let cycle_key = "2026-12";
    let cycle_id = seed_team_credit_cycle(
        &pool,
        tenant,
        organization,
        &subscription_id,
        &period_id,
        cycle_key,
        &starts,
        &ends,
        2000,
    )
    .await;
    seed_team_credit_posting(
        &pool,
        tenant,
        organization,
        &subscription_id,
        &cycle_id,
        cycle_key,
        "add-seats-base",
        "monthly_base",
        None,
        2000,
        &expires_at,
    )
    .await;
    seed_team_credit_posting(
        &pool,
        tenant,
        organization,
        &subscription_id,
        &cycle_id,
        cycle_key,
        "add-seats-expansion",
        "expansion",
        Some(order_id),
        1000,
        &expires_at,
    )
    .await;

    let account_store = PostgresCommerceAccountStore::new(pool.clone());
    let source_id = format!("{subscription_id}:{cycle_key}");
    grant_account_lot(
        &account_store,
        tenant,
        organization,
        "team_seat_credit",
        &source_id,
        "add-seats-base-ref",
        "2000",
        Some(&expires_at),
        "add-seats-base-lot",
    )
    .await;
    grant_account_lot(
        &account_store,
        tenant,
        organization,
        "team_seat_credit",
        &source_id,
        "add-seats-expansion-ref",
        "1000",
        Some(&expires_at),
        "add-seats-expansion-lot",
    )
    .await;
    grant_account_lot(
        &account_store,
        tenant,
        organization,
        "paid_token_bank_topup",
        "topup:add-seats-refund",
        "add-seats-topup-ref",
        "700",
        None,
        "add-seats-topup-lot",
    )
    .await;
    let available_before: i64 = sqlx::query_scalar(
        "SELECT CAST(available_amount AS BIGINT) FROM acct_account
         WHERE tenant_id = $1 AND organization_id = $2 AND asset_code = 'token_bank'",
    )
    .bind(tenant_numeric)
    .bind(organization_numeric)
    .fetch_one(&pool)
    .await
    .expect("team wallet before add_seats refund");
    assert_eq!(3700, available_before);

    let store = PostgresCommerceMembershipStore::new(pool.clone());
    let command = refund_command(order_id);
    let first = store
        .compensate_paid_purchase(command.clone())
        .await
        .expect("refund the add_seats order");
    assert!(!first.replayed);
    let seats: i32 =
        sqlx::query_scalar("SELECT seats_purchased FROM membership_subscription WHERE id = $1")
            .bind(&subscription_id)
            .fetch_one(&pool)
            .await
            .expect("seats after add_seats refund");
    assert_eq!(2, seats, "the refund removes only the paid seat expansion");
    let base_status: String = sqlx::query_scalar(
        "SELECT status FROM membership_team_credit_posting WHERE id = 'posting-add-seats-base'",
    )
    .fetch_one(&pool)
    .await
    .expect("base posting status");
    assert_eq!("posted", base_status, "base purchase credits stay granted");
    let expansion_status: String = sqlx::query_scalar(
        "SELECT status FROM membership_team_credit_posting
         WHERE id = 'posting-add-seats-expansion'",
    )
    .fetch_one(&pool)
    .await
    .expect("expansion posting status");
    assert_eq!("voided", expansion_status);
    let cap: (i64, String, String) = sqlx::query_as(
        "SELECT target_remaining_amount, cycle_key, status
         FROM membership_team_credit_cap_posting
         WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(tenant)
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("add_seats refund cap target");
    assert_eq!((2000, cycle_key.to_owned(), "pending".to_owned()), cap);

    let process_at = chrono::Utc::now().to_rfc3339();
    let processed = process_due_team_credit_postings(&pool, &account_store, &process_at, 10)
        .await
        .expect("apply add_seats refund cap through the real account port");
    assert_eq!(1, processed.credit_caps_posted);
    let (granted, remaining): (i64, i64) = sqlx::query_as(
        "SELECT granted_amount, remaining_amount FROM acct_token_bank_lot
         WHERE tenant_id = $1 AND source_type = 'team_seat_credit'",
    )
    .bind(tenant_numeric)
    .fetch_one(&pool)
    .await
    .expect("team credit lot after add_seats refund");
    assert_eq!(
        (granted, remaining),
        (3000, 2000),
        "only the unspent removed-seat expansion is capped; base stays spendable"
    );
    let topup: (i64, i64) = sqlx::query_as(
        "SELECT granted_amount, remaining_amount FROM acct_token_bank_lot
         WHERE tenant_id = $1 AND source_type = 'paid_token_bank_topup'",
    )
    .bind(tenant_numeric)
    .fetch_one(&pool)
    .await
    .expect("paid topup after add_seats refund");
    assert_eq!((700, 700), topup);
    let available: i64 = sqlx::query_scalar(
        "SELECT CAST(available_amount AS BIGINT) FROM acct_account
         WHERE tenant_id = $1 AND organization_id = $2 AND asset_code = 'token_bank'",
    )
    .bind(tenant_numeric)
    .bind(organization_numeric)
    .fetch_one(&pool)
    .await
    .expect("team wallet after add_seats refund cap");
    assert_eq!(2700, available);

    let replay = store
        .compensate_paid_purchase(command.clone())
        .await
        .expect("same refund retry");
    assert!(replay.replayed);
    assert_eq!(first.compensation_id, replay.compensation_id);
    let mut new_refund_id = refund_command(order_id);
    new_refund_id.refund_id = format!("other-refund-{order_id}");
    new_refund_id.refund_no = format!("RF-OTHER-{order_id}");
    new_refund_id.idempotency_key = format!("other-idempotency-{order_id}");
    let order_replay = store
        .compensate_paid_purchase(new_refund_id)
        .await
        .expect("same order under a new refund identity is idempotent");
    assert!(order_replay.replayed);
    assert_eq!(first.compensation_id, order_replay.compensation_id);
    let seats_after_replay: i32 =
        sqlx::query_scalar("SELECT seats_purchased FROM membership_subscription WHERE id = $1")
            .bind(&subscription_id)
            .fetch_one(&pool)
            .await
            .expect("seats after refund replay");
    assert_eq!(2, seats_after_replay, "the expansion must not be subtracted twice");
    let cap_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_team_credit_cap_posting
         WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(tenant)
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("cap count after add_seats refund replay");
    assert_eq!(1, cap_count);
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn renewal_and_upgrade_refunds_cap_only_the_refunded_period_credits() {
    for action in ["renew", "upgrade"] {
        let pool = test_pool().await;
        let order_id = format!("team-{action}-credit-refund");
        let tenant = "910001";
        let organization = "910002";
        let tenant_numeric = tenant.parse::<i64>().expect("numeric tenant");
        let organization_numeric = organization.parse::<i64>().expect("numeric organization");
        let subscription_id = format!("subscription-{order_id}");
        let refunded_period = format!("period-{order_id}");
        let previous_period = format!("period-previous-{order_id}");
        fixture(&pool, &order_id, action, 2).await;
        sqlx::query(
            "UPDATE membership_subscription
             SET subject_type = 'organization', subject_id = $2
             WHERE id = $1",
        )
        .bind(&subscription_id)
        .bind(organization)
        .execute(&pool)
        .await
        .expect("turn the renewal fixture into a team subscription");
        sqlx::query(
            "INSERT INTO membership_period
                (id, tenant_id, organization_id, period_no, subscription_id, subject_type,
                 subject_id, plan_id, starts_at, ends_at, status, source_order_id,
                 created_at, updated_at)
             VALUES ($1, $2, $3, $1, $4, 'organization', $3, 'previous-plan',
                     '2026-05-01T00:00:00Z', '2026-06-01T00:00:00Z', 'expired',
                     'previous-order', NOW(), NOW())",
        )
        .bind(&previous_period)
        .bind(tenant)
        .bind(organization)
        .bind(&subscription_id)
        .execute(&pool)
        .await
        .expect("insert previous team period");
        sqlx::query(
            "UPDATE membership_subscription
             SET plan_id = 'previous-plan', package_id = 'previous-package',
                 current_period_id = $2, source_order_id = 'previous-order',
                 starts_at = '2026-05-01T00:00:00Z', expires_at = '2026-06-01T00:00:00Z',
                 status = 'expired'
             WHERE id = $1",
        )
        .bind(&subscription_id)
        .bind(&previous_period)
        .execute(&pool)
        .await
        .expect("set previous team term");
        sqlx::query(
            "UPDATE membership_purchase_fulfillment
             SET previous_subscription_json = (
                 SELECT to_jsonb(ms) FROM membership_subscription ms WHERE ms.id = $2
             )
             WHERE order_id = $1",
        )
        .bind(&order_id)
        .bind(&subscription_id)
        .execute(&pool)
        .await
        .expect("capture previous subscription projection");
        sqlx::query("UPDATE membership_subscription SET source_order_id = $2 WHERE id = $1")
            .bind(&subscription_id)
            .bind(&order_id)
            .execute(&pool)
            .await
            .expect("mark the refunded renewal order current");

        let now = chrono::Utc::now();
        let old_start = (now - chrono::Duration::days(60)).to_rfc3339();
        let old_end = (now - chrono::Duration::days(30)).to_rfc3339();
        let new_a_start = (now - chrono::Duration::days(1)).to_rfc3339();
        let new_a_end = (now + chrono::Duration::days(29)).to_rfc3339();
        let new_b_start = (now + chrono::Duration::days(29)).to_rfc3339();
        let new_b_end = (now + chrono::Duration::days(59)).to_rfc3339();
        let old_expires = (now + chrono::Duration::days(90)).to_rfc3339();
        let new_a_expires = (now + chrono::Duration::days(60)).to_rfc3339();
        let new_b_expires = (now + chrono::Duration::days(90)).to_rfc3339();
        let old_cycle = seed_team_credit_cycle(
            &pool,
            tenant,
            organization,
            &subscription_id,
            &previous_period,
            "2026-09",
            &old_start,
            &old_end,
            1000,
        )
        .await;
        let new_a_cycle = seed_team_credit_cycle(
            &pool,
            tenant,
            organization,
            &subscription_id,
            &refunded_period,
            "2026-12",
            &new_a_start,
            &new_a_end,
            600,
        )
        .await;
        let new_b_cycle = seed_team_credit_cycle(
            &pool,
            tenant,
            organization,
            &subscription_id,
            &refunded_period,
            "2027-01",
            &new_b_start,
            &new_b_end,
            500,
        )
        .await;
        let old_suffix = format!("{action}-old-cycle");
        seed_team_credit_posting(
            &pool,
            tenant,
            organization,
            &subscription_id,
            &old_cycle,
            "2026-09",
            &old_suffix,
            "monthly_base",
            None,
            1000,
            &old_expires,
        )
        .await;
        let new_a_suffix = format!("{action}-new-a");
        seed_team_credit_posting(
            &pool,
            tenant,
            organization,
            &subscription_id,
            &new_a_cycle,
            "2026-12",
            &new_a_suffix,
            "monthly_base",
            None,
            600,
            &new_a_expires,
        )
        .await;
        let new_b_suffix = format!("{action}-new-b");
        seed_team_credit_posting(
            &pool,
            tenant,
            organization,
            &subscription_id,
            &new_b_cycle,
            "2027-01",
            &new_b_suffix,
            "monthly_base",
            None,
            500,
            &new_b_expires,
        )
        .await;
        sqlx::query("UPDATE membership_team_credit_posting SET status = 'pending' WHERE id = $1")
            .bind(format!("posting-{new_b_suffix}"))
            .execute(&pool)
            .await
            .expect("leave one future renewal obligation pending");

        let account_store = PostgresCommerceAccountStore::new(pool.clone());
        grant_account_lot(
            &account_store,
            tenant,
            organization,
            "team_seat_credit",
            &format!("{subscription_id}:2026-09"),
            &format!("{action}-old-ref"),
            "1000",
            Some(&old_expires),
            &format!("{action}-old-lot"),
        )
        .await;
        grant_account_lot(
            &account_store,
            tenant,
            organization,
            "team_seat_credit",
            &format!("{subscription_id}:2026-12"),
            &format!("{action}-new-a-ref"),
            "600",
            Some(&new_a_expires),
            &format!("{action}-new-a-lot"),
        )
        .await;
        grant_account_lot(
            &account_store,
            tenant,
            organization,
            "paid_token_bank_topup",
            &format!("topup:{action}-refund"),
            &format!("{action}-topup-ref"),
            "700",
            None,
            &format!("{action}-topup-lot"),
        )
        .await;
        let available_before: i64 = sqlx::query_scalar(
            "SELECT CAST(available_amount AS BIGINT) FROM acct_account
             WHERE tenant_id = $1 AND organization_id = $2 AND asset_code = 'token_bank'",
        )
        .bind(tenant_numeric)
        .bind(organization_numeric)
        .fetch_one(&pool)
        .await
        .expect("team wallet before renewal refund");
        assert_eq!(2300, available_before);

        let store = PostgresCommerceMembershipStore::new(pool.clone());
        let command = refund_command(&order_id);
        let refunded = store
            .compensate_paid_purchase(command.clone())
            .await
            .unwrap_or_else(|error| panic!("refund the {action} order: {error:?}"));
        assert!(!refunded.replayed);
        let restored: (String, String, String, String) = sqlx::query_as(
            "SELECT plan_id, source_order_id, current_period_id, status
             FROM membership_subscription WHERE id = $1",
        )
        .bind(&subscription_id)
        .fetch_one(&pool)
        .await
        .expect("restored previous team subscription");
        assert_eq!(
            restored,
            (
                "previous-plan".to_owned(),
                "previous-order".to_owned(),
                previous_period.clone(),
                "expired".to_owned()
            )
        );
        let old_status: (String, String) = sqlx::query_as(
            "SELECT cycle.status, posting.status
             FROM membership_team_credit_cycle cycle
             JOIN membership_team_credit_posting posting
               ON posting.tenant_id = cycle.tenant_id AND posting.cycle_id = cycle.id
             WHERE cycle.id = $1",
        )
        .bind(&old_cycle)
        .fetch_one(&pool)
        .await
        .expect("previous period credit state");
        assert_eq!(("active".to_owned(), "posted".to_owned()), old_status);
        let new_a_status: (String, String) = sqlx::query_as(
            "SELECT cycle.status, posting.status
             FROM membership_team_credit_cycle cycle
             JOIN membership_team_credit_posting posting
               ON posting.tenant_id = cycle.tenant_id AND posting.cycle_id = cycle.id
             WHERE cycle.id = $1",
        )
        .bind(&new_a_cycle)
        .fetch_one(&pool)
        .await
        .expect("refunded period posted credit state");
        assert_eq!(("cancelled".to_owned(), "voided".to_owned()), new_a_status);
        let new_b_posting: String = sqlx::query_scalar(
            "SELECT status FROM membership_team_credit_posting WHERE id = $1",
        )
        .bind(format!("posting-{new_b_suffix}"))
        .fetch_one(&pool)
        .await
        .expect("refunded period pending credit state");
        assert_eq!("voided", new_b_posting);
        let cap_rows: Vec<(String, i64)> = sqlx::query_as(
            "SELECT cycle_key, target_remaining_amount
             FROM membership_team_credit_cap_posting
             WHERE tenant_id = $1 AND subscription_id = $2
             ORDER BY cycle_key",
        )
        .bind(tenant)
        .bind(&subscription_id)
        .fetch_all(&pool)
        .await
        .expect("renewal refund cap obligations");
        assert_eq!(
            vec![
                ("2026-12".to_owned(), 0),
                ("2027-01".to_owned(), 0)
            ],
            cap_rows
        );

        let process_at = chrono::Utc::now().to_rfc3339();
        let processed = process_due_team_credit_postings(&pool, &account_store, &process_at, 10)
            .await
            .expect("apply renewal refund caps through the real account port");
        assert_eq!(1, processed.credit_caps_posted);
        let old_remaining: i64 = sqlx::query_scalar(
            "SELECT remaining_amount FROM acct_token_bank_lot
             WHERE tenant_id = $1 AND source_type = 'team_seat_credit' AND source_id = $2",
        )
        .bind(tenant_numeric)
        .bind(format!("{subscription_id}:2026-09"))
        .fetch_one(&pool)
        .await
        .expect("previous period credit lot after renewal refund");
        assert_eq!(1000, old_remaining, "previous term credits stay spendable");
        let new_remaining: i64 = sqlx::query_scalar(
            "SELECT remaining_amount FROM acct_token_bank_lot
             WHERE tenant_id = $1 AND source_type = 'team_seat_credit' AND source_id = $2",
        )
        .bind(tenant_numeric)
        .bind(format!("{subscription_id}:2026-12"))
        .fetch_one(&pool)
        .await
        .expect("refunded renewal credit lot");
        assert_eq!(0, new_remaining, "refunded renewal credits are forfeited");
        let available: i64 = sqlx::query_scalar(
            "SELECT CAST(available_amount AS BIGINT) FROM acct_account
             WHERE tenant_id = $1 AND organization_id = $2 AND asset_code = 'token_bank'",
        )
        .bind(tenant_numeric)
        .bind(organization_numeric)
        .fetch_one(&pool)
        .await
        .expect("team wallet after renewal refund caps");
        assert_eq!(1700, available);

        let replay = store
            .compensate_paid_purchase(command.clone())
            .await
            .expect("renewal refund retry");
        assert!(replay.replayed);
        let mut new_refund_id = refund_command(&order_id);
        new_refund_id.refund_id = format!("other-refund-{order_id}");
        new_refund_id.refund_no = format!("RF-OTHER-{order_id}");
        new_refund_id.idempotency_key = format!("other-idempotency-{order_id}");
        let order_replay = store
            .compensate_paid_purchase(new_refund_id)
            .await
            .expect("renewal order refund with new refund id");
        assert!(order_replay.replayed);
        assert_eq!(refunded.compensation_id, order_replay.compensation_id);
        let cap_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM membership_team_credit_cap_posting
             WHERE tenant_id = $1 AND subscription_id = $2",
        )
        .bind(tenant)
        .bind(&subscription_id)
        .fetch_one(&pool)
        .await
        .expect("cap count after renewal refund retries");
        assert_eq!(2, cap_count);
    }
}

struct DelayedGrantPort {
    pool: PgPool,
    grant_started: tokio::sync::Notify,
    release_grant: tokio::sync::Notify,
}

impl std::fmt::Debug for DelayedGrantPort {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("DelayedGrantPort")
    }
}

impl DelayedGrantPort {
    fn new(pool: PgPool) -> Self {
        Self {
            pool,
            grant_started: tokio::sync::Notify::new(),
            release_grant: tokio::sync::Notify::new(),
        }
    }

    fn account_store(&self) -> PostgresCommerceAccountStore {
        PostgresCommerceAccountStore::new(self.pool.clone())
    }
}

impl AccountTokenBankLotPort for DelayedGrantPort {
    fn grant_token_bank_lot<'a>(
        &'a self,
        command: GrantTokenBankLotCommand,
        request_hash: CommerceRequestHash,
    ) -> TokenBankLotGrantFuture<'a> {
        Box::pin(async move {
            self.grant_started.notify_one();
            self.release_grant.notified().await;
            self.account_store()
                .grant_token_bank_lot(command, request_hash)
                .await
        })
    }

    fn cap_token_bank_lot_source<'a>(
        &'a self,
        command: CapTokenBankLotSourceCommand,
        request_hash: CommerceRequestHash,
    ) -> TokenBankLotCapFuture<'a> {
        Box::pin(async move {
            self.account_store()
                .cap_token_bank_lot_source(command, request_hash)
                .await
        })
    }

    fn expire_token_bank_lots<'a>(
        &'a self,
        command: ExpireTokenBankLotsCommand,
        request_hash: CommerceRequestHash,
    ) -> TokenBankLotExpireFuture<'a> {
        Box::pin(async move {
            self.account_store()
                .expire_token_bank_lots(command, request_hash)
                .await
        })
    }
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn refund_waits_for_in_flight_team_credit_grant_and_caps_the_late_lot() {
    let pool = test_pool().await;
    let order_id = "team-refund-race";
    let tenant = "910001";
    let organization = "910002";
    let tenant_numeric = tenant.parse::<i64>().expect("numeric tenant");
    let organization_numeric = organization.parse::<i64>().expect("numeric organization");
    let subscription_id = format!("subscription-{order_id}");
    let period_id = format!("period-{order_id}");
    fixture(&pool, order_id, "purchase", 2).await;
    sqlx::query(
        "UPDATE membership_subscription
         SET subject_type = 'organization', subject_id = $2
         WHERE id = $1",
    )
    .bind(&subscription_id)
    .bind(organization)
    .execute(&pool)
    .await
    .expect("turn the race fixture into a team subscription");
    let now = chrono::Utc::now();
    let starts = (now - chrono::Duration::days(1)).to_rfc3339();
    let ends = (now + chrono::Duration::days(30)).to_rfc3339();
    let expires_at = (now + chrono::Duration::days(20)).to_rfc3339();
    let cycle_key = "2026-12";
    let cycle_id = seed_team_credit_cycle(
        &pool,
        tenant,
        organization,
        &subscription_id,
        &period_id,
        cycle_key,
        &starts,
        &ends,
        2000,
    )
    .await;
    seed_team_credit_posting(
        &pool,
        tenant,
        organization,
        &subscription_id,
        &cycle_id,
        cycle_key,
        "race-base",
        "monthly_base",
        None,
        2000,
        &expires_at,
    )
    .await;
    let claim_at = chrono::Utc::now().to_rfc3339();
    sqlx::query(
        "UPDATE membership_team_credit_posting
         SET status = 'pending', next_attempt_at = CAST($1 AS TIMESTAMPTZ)
         WHERE id = 'posting-race-base'",
    )
    .bind(&claim_at)
    .execute(&pool)
    .await
    .expect("leave the team credit obligation claimable");
    let account_store = PostgresCommerceAccountStore::new(pool.clone());
    grant_account_lot(
        &account_store,
        tenant,
        organization,
        "paid_token_bank_topup",
        "topup:team-refund-race",
        "race-topup-ref",
        "700",
        None,
        "race-topup-lot",
    )
    .await;

    let port = Arc::new(DelayedGrantPort::new(pool.clone()));
    let worker_port = Arc::clone(&port);
    let worker_pool = pool.clone();
    let worker_now = chrono::Utc::now().to_rfc3339();
    let worker = tokio::spawn(async move {
        process_due_team_credit_postings(&worker_pool, worker_port.as_ref(), &worker_now, 10).await
    });
    port.grant_started.notified().await;

    let refund_store = PostgresCommerceMembershipStore::new(pool.clone());
    let refund_command_value = refund_command(order_id);
    let refund = tokio::spawn(async move {
        refund_store
            .compensate_paid_purchase(refund_command_value)
            .await
    });
    let mut finished_while_grant_was_blocked = false;
    for _ in 0..20 {
        if refund.is_finished() {
            finished_while_grant_was_blocked = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(
        !finished_while_grant_was_blocked,
        "refund must wait on the same subscription/team-credit fence as the in-flight grant"
    );
    port.release_grant.notify_one();
    let worker_result = worker
        .await
        .expect("join the credit worker")
        .expect("credit worker result");
    let refund_result = refund
        .await
        .expect("join the refund task")
        .expect("refund result");
    assert_eq!(1, worker_result.postings_posted);
    assert!(!refund_result.replayed);

    let later = chrono::Utc::now().to_rfc3339();
    process_due_team_credit_postings(&pool, &account_store, &later, 10)
        .await
        .expect("apply the refund cap after the racing worker completes");
    let posting_status: String = sqlx::query_scalar(
        "SELECT status FROM membership_team_credit_posting WHERE id = 'posting-race-base'",
    )
    .fetch_one(&pool)
    .await
    .expect("posting status after racing refund");
    assert_eq!("voided", posting_status);
    let cap_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_team_credit_cap_posting
         WHERE tenant_id = $1 AND subscription_id = $2 AND target_remaining_amount = 0",
    )
    .bind(tenant)
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("refund cap after racing grant");
    assert_eq!(1, cap_count);
    let (granted, remaining): (i64, i64) = sqlx::query_as(
        "SELECT granted_amount, remaining_amount FROM acct_token_bank_lot
         WHERE tenant_id = $1 AND source_type = 'team_seat_credit'",
    )
    .bind(tenant_numeric)
    .fetch_one(&pool)
    .await
    .expect("late team credit lot after refund cap");
    assert_eq!(
        (granted, remaining),
        (2000, 0),
        "the late grant must be forfeited, not left spendable"
    );
    let topup_remaining: i64 = sqlx::query_scalar(
        "SELECT remaining_amount FROM acct_token_bank_lot
         WHERE tenant_id = $1 AND source_type = 'paid_token_bank_topup'",
    )
    .bind(tenant_numeric)
    .fetch_one(&pool)
    .await
    .expect("paid topup after racing refund");
    assert_eq!(700, topup_remaining);
    let available: i64 = sqlx::query_scalar(
        "SELECT CAST(available_amount AS BIGINT) FROM acct_account
         WHERE tenant_id = $1 AND organization_id = $2 AND asset_code = 'token_bank'",
    )
    .bind(tenant_numeric)
    .bind(organization_numeric)
    .fetch_one(&pool)
    .await
    .expect("team wallet after racing refund");
    assert_eq!(700, available);
}
