//! Run with SDKWORK_DATABASE_TEST_POSTGRES_URL and --ignored. Each test owns an isolated schema.

use std::sync::atomic::{AtomicU64, Ordering};

use sdkwork_account_repository_sqlx::PostgresCommerceAccountStore;
use sdkwork_account_service::GrantTokenBankLotCommand;
use sdkwork_contract_service::{CommerceMoney, CommerceRequestHash, CommerceServiceErrorKind};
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
