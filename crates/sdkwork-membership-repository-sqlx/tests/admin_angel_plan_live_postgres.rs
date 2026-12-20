//! Live-PostgreSQL round trip for angel membership plan maintenance.
//!
//! The fast repository tests prove the SQL shape; this ignored test proves the
//! new `investment`/`angel` vocabulary, the qualification binding, and the
//! gifted quota column actually read and write against a real schema.
//!
//! ```text
//! SDKWORK_DATABASE_TEST_POSTGRES_URL=... \
//!   cargo test -p sdkwork-membership-repository-sqlx --test admin_angel_plan_live_postgres -- --ignored
//! ```

use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};

use sdkwork_membership_repository_sqlx::{
    AdminMembershipPlanMutation, AdminMembershipQualificationItem, AdminMembershipStore,
    AdminMembershipSubject, AppMembershipStore, AppMembershipSubject,
    CreateAdminMembershipPlanCommand, FulfillMembershipPurchaseCommand,
    ListAdminMembershipPlansQuery, PostgresCommerceMembershipStore,
    SubmitMembershipPurchaseCommand, UpdateAdminMembershipPlanCommand,
};
use sqlx::postgres::PgConnectOptions;
use sqlx::{postgres::PgPoolOptions, PgPool};

static SCHEMA_SEQUENCE: AtomicU64 = AtomicU64::new(0);

const TENANT: i64 = 100001;

fn database_url() -> String {
    std::env::var("SDKWORK_DATABASE_TEST_POSTGRES_URL")
        .or_else(|_| std::env::var("SDKWORK_DATABASE_URL"))
        .expect("SDKWORK_DATABASE_TEST_POSTGRES_URL is required")
}

fn subject() -> AdminMembershipSubject {
    AdminMembershipSubject {
        tenant_id: TENANT,
        organization_id: 0,
        organization_subject_id: String::new(),
        operator_id: 1,
        operator_type: 1,
    }
}

fn qualification() -> AdminMembershipQualificationItem {
    AdminMembershipQualificationItem {
        code: "angel_investor_qualification".to_owned(),
        name: "Angel investor qualification".to_owned(),
        qualification_type: "investor".to_owned(),
        description: Some("Right to participate as an angel investor.".to_owned()),
        status: "active".to_owned(),
    }
}

async fn isolated_store() -> (PgPool, PostgresCommerceMembershipStore) {
    let url = database_url();
    let sequence = SCHEMA_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let schema = format!("membership_angel_plan_{}_{}", std::process::id(), sequence);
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
        .max_connections(4)
        .connect_with(options)
        .await
        .expect("connect isolated schema");
    sqlx::raw_sql(include_str!(
        "../../../database/ddl/baseline/postgres/0001_membership_baseline.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply membership baseline");
    admin.close().await;
    let store = PostgresCommerceMembershipStore::new(pool.clone());
    (pool, store)
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database; run with --ignored"]
async fn angel_plan_round_trips_qualifications_and_gift_quota() {
    let (_pool, store) = isolated_store().await;

    let created = store
        .create_admin_membership_plan(CreateAdminMembershipPlanCommand {
            subject: subject(),
            plan_id: "plan-angel-verify".to_owned(),
            input: AdminMembershipPlanMutation {
                category: "investment".to_owned(),
                audience: "angel".to_owned(),
                code: "angel-verify".to_owned(),
                name: "Angel verify".to_owned(),
                rank: 10,
                benefits: None,
                qualifications: Some(vec![qualification()]),
                gift_quota_points: 20_000,
                visible_on_storefront: None,
                status: "active".to_owned(),
            },
            request_id: "angel-plan-create".to_owned(),
            requested_at: "2026-12-08 00:00:00".to_owned(),
        })
        .await
        .expect("create angel plan");

    assert_eq!(created.audience, "angel");
    assert_eq!(created.category, "investment");
    assert_eq!(created.gift_quota_points, 20_000);
    assert_eq!(created.qualifications.len(), 1);
    assert_eq!(
        created.qualifications[0].code,
        "angel_investor_qualification"
    );
    assert_eq!(created.qualifications[0].qualification_type, "investor");

    let updated = store
        .update_admin_membership_plan(UpdateAdminMembershipPlanCommand {
            subject: subject(),
            plan_id: "plan-angel-verify".to_owned(),
            input: AdminMembershipPlanMutation {
                category: "investment".to_owned(),
                audience: "angel".to_owned(),
                code: "angel-verify".to_owned(),
                name: "Angel verify updated".to_owned(),
                rank: 11,
                benefits: None,
                qualifications: Some(vec![
                    qualification(),
                    AdminMembershipQualificationItem {
                        code: "angel_co_invest_right".to_owned(),
                        name: "Co-investment right".to_owned(),
                        qualification_type: "investor".to_owned(),
                        description: None,
                        status: "active".to_owned(),
                    },
                ]),
                gift_quota_points: 0,
                visible_on_storefront: None,
                status: "active".to_owned(),
            },
            request_id: "angel-plan-update".to_owned(),
            requested_at: "2026-12-08 00:05:00".to_owned(),
        })
        .await
        .expect("update angel plan");

    assert_eq!(updated.rank, 11);
    assert_eq!(updated.gift_quota_points, 0);
    assert_eq!(updated.qualifications.len(), 2);
    assert_eq!(
        updated.qualifications[0].code,
        "angel_investor_qualification"
    );
    assert_eq!(updated.qualifications[1].code, "angel_co_invest_right");

    let listed = store
        .list_admin_membership_plans(ListAdminMembershipPlansQuery {
            subject: subject(),
            category: Some("investment".to_owned()),
            audience: Some("angel".to_owned()),
            purchase_model: None,
            visible_on_storefront: None,
            status: None,
            page: Some(1),
            page_size: Some(20),
            cursor: None,
        })
        .await
        .expect("list angel plans");

    assert_eq!(listed.items.len(), 1);
    assert_eq!(listed.items[0].id, "plan-angel-verify");
    assert_eq!(listed.items[0].qualifications.len(), 2);
}

#[tokio::test]
#[ignore = "requires a local PostgreSQL database; run with --ignored"]
async fn angel_purchase_grants_its_qualification_and_gift_quota() {
    let (pool, store) = isolated_store().await;
    let tenant = TENANT.to_string();
    let user = "777";

    sqlx::query(
        r#"
        INSERT INTO membership_plan
            (id, tenant_id, organization_id, category, audience, plan_no, plan_code,
             name, rank, gift_quota_amount, description, status, created_at, updated_at)
        VALUES
            ('plan-angel-buy', $1, '0', 'investment', 'angel', 'angel-buy', 'angel_buy',
             'Angel buy', 10, 5000, NULL, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
        "#,
    )
    .bind(&tenant)
    .execute(&pool)
    .await
    .expect("insert angel plan");

    sqlx::query(
        r#"
        INSERT INTO membership_plan_version
            (id, tenant_id, organization_id, plan_id, version_no, title, description,
             lifecycle_status, effective_from, published_at, created_at, updated_at)
        VALUES
            ('plan-angel-buy-v1', $1, '0', 'plan-angel-buy', 'v1', 'Angel buy', NULL,
             'published', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
        "#,
    )
    .bind(&tenant)
    .execute(&pool)
    .await
    .expect("insert angel plan version");

    sqlx::query(
        r#"
        INSERT INTO membership_qualification_definition
            (id, tenant_id, organization_id, qualification_code, name,
             qualification_type, description, status, created_at, updated_at)
        VALUES
            ('qualification-definition-angel-investor', $1, '0',
             'angel_investor_qualification', 'Angel investor qualification',
             'investor', NULL, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
        "#,
    )
    .bind(&tenant)
    .execute(&pool)
    .await
    .expect("insert qualification definition");

    sqlx::query(
        r#"
        INSERT INTO membership_plan_qualification
            (id, tenant_id, organization_id, plan_id, plan_version_id,
             qualification_id, qualification_code, sort_weight, status, created_at, updated_at)
        VALUES
            ('plan-angel-buy-v1-qualification-1', $1, '0', 'plan-angel-buy',
             'plan-angel-buy-v1', 'qualification-definition-angel-investor',
             'angel_investor_qualification', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
        "#,
    )
    .bind(&tenant)
    .execute(&pool)
    .await
    .expect("bind plan qualification");

    sqlx::query(
        r#"
        INSERT INTO membership_package_group
            (id, tenant_id, organization_id, category, audience, external_id, group_no,
             name, description, billing_cycle, duration_days, display_channel,
             sort_weight, status, created_at, updated_at)
        VALUES
            ('group-angel-buy', $1, '0', 'investment', 'angel', 801, 'angel-buy',
             'Angel buy', NULL, 'once', 365, 'all', 1, 'active',
             CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
        "#,
    )
    .bind(&tenant)
    .execute(&pool)
    .await
    .expect("insert angel package group");

    sqlx::query(
        r#"
        INSERT INTO membership_package
            (id, tenant_id, organization_id, category, audience, external_id, package_no,
             package_group_id, plan_id, plan_version_id, sku_id, name, description,
             price_amount, original_price_amount, currency_code, price_unit, seat_min,
             seat_max, seat_points_amount, point_amount, duration_days, recurrence_cycle,
             sort_weight, recommended, status, tags, created_at, updated_at)
        VALUES
            ('package-angel-buy', $1, '0', 'investment', 'angel', 811, 'angel-buy',
             'group-angel-buy', 'plan-angel-buy', 'plan-angel-buy-v1', 'sku-angel-buy',
             'Angel buy', NULL, '9800', NULL, 'CNY', 'package', 1, 1, 0, 0, 365,
             'once', 1, 0, 'active', '[]'::jsonb, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
        "#,
    )
    .bind(&tenant)
    .execute(&pool)
    .await
    .expect("insert angel package");

    let subject = AppMembershipSubject {
        tenant_id: TENANT,
        organization_id: 0,
        user_id: user.parse().expect("numeric user id"),
    };
    let outcome = store
        .submit_purchase(SubmitMembershipPurchaseCommand {
            subject,
            package_id: 811,
            order_uuid: "order-angel-buy".to_owned(),
            membership_uuid: "membership-angel-buy".to_owned(),
            order_no: "ON-ANGEL-BUY".to_owned(),
            idempotency_key: "idem-angel-buy".to_owned(),
            requested_at: "2026-12-08 00:00:00".to_owned(),
            action: "purchase".to_owned(),
            seats: 1,
            organization_subject_id: None,
            duration_override: None,
            grace_days_override: None,
            seats_explicit: false,
            team_term: None,
        })
        .await
        .expect("submit angel purchase");
    assert_eq!(outcome.status, "pending");

    let qualification: (String, String, String, String) = sqlx::query_as(
        r#"
        SELECT qualification_code, qualification_type, subject_type, status
        FROM membership_qualification_grant
        WHERE tenant_id = $1
          AND source_id = 'membership-angel-buy'
        "#,
    )
    .bind(&tenant)
    .fetch_one(&pool)
    .await
    .expect("load qualification grant");
    assert_eq!(qualification.0, "angel_investor_qualification");
    assert_eq!(qualification.1, "investor");
    assert_eq!(qualification.2, "user");
    assert_eq!(qualification.3, "pending");

    let gift_quota: i64 = sqlx::query_scalar(
        r#"
        SELECT CAST(granted_quantity AS BIGINT)
        FROM membership_entitlement_grant
        WHERE tenant_id = $1
          AND source_id = 'membership-angel-buy'
          AND benefit_id = 'seed-benefit-ai-quota'
        "#,
    )
    .bind(&tenant)
    .fetch_one(&pool)
    .await
    .expect("load gift quota grant");
    assert_eq!(gift_quota, 5000);

    store
        .fulfill_purchase(FulfillMembershipPurchaseCommand {
            subject,
            organization_subject_id: None,
            order_id: "order-angel-buy".to_owned(),
            request_no: "REQ-ANGEL-BUY".to_owned(),
            idempotency_key: "idem-angel-buy-activate".to_owned(),
        })
        .await
        .expect("activate angel purchase");

    let status: String = sqlx::query_scalar(
        r#"
        SELECT status
        FROM membership_qualification_grant
        WHERE tenant_id = $1
          AND source_id = 'membership-angel-buy'
        "#,
    )
    .bind(&tenant)
    .fetch_one(&pool)
    .await
    .expect("load activated qualification grant");
    assert_eq!(status, "active");
}
