//! Live-PostgreSQL contract for the operator seat-subscription grant.
//!
//! Covers the commercial trial path end to end: the operator opens a team
//! subscription without an order, the grant reuses the paid fulfillment
//! pipeline, a repeated request id is idempotent, an extension continues the
//! same subscription, and the lifecycle sweep expires it at the package term
//! end like a paid purchase.
//!
//! Run with:
//!
//! ```text
//! SDKWORK_DATABASE_TEST_POSTGRES_URL=postgres://... \
//!   cargo test -p sdkwork-membership-repository-sqlx \
//!     --test admin_team_subscription_grant_live_postgres -- --ignored
//! ```

use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use sdkwork_account_repository_sqlx::{PostgresBillingPolicyStore, PostgresCommerceAccountStore};
use sdkwork_contract_service::CommerceServiceErrorKind;
use sdkwork_iam_directory_repository_sqlx::{
    IamDirectoryFuture, IamOrganizationDirectory, IamOrganizationMemberQuery,
    IamOrganizationMemberRecord, IamOrganizationRecord, ManagementScope, ManagementScopeDecision,
};
use sdkwork_membership_repository_sqlx::shared::current_timestamp_string;
use sdkwork_membership_repository_sqlx::{
    AccountEnterpriseServiceAvailability, AdminExpandTeamSubscriptionSeatsCommand,
    AdminGrantTeamSubscriptionCommand, AdminMembershipStore, AdminMembershipSubject,
    AppMembershipStore, AppMembershipTeamScope, AssignTeamSeatCommand,
    PostgresCommerceMembershipStore,
};
use sqlx::postgres::PgPoolOptions;
use sqlx::{postgres::PgConnectOptions, PgPool};

static SCHEMA_SEQUENCE: AtomicU64 = AtomicU64::new(0);

const TENANT: i64 = 9_300_001;
// String-plane IAM organization subject: team rows and their audit trail key
// on this raw value, while the numeric scope is derived by canonical mapping.
const ORGANIZATION: &str = "iamorg-930003-team-grant";
const OWNER_USER: i64 = 42;
const OPERATOR_USER: i64 = 1;
const PACKAGE_EXTERNAL_ID: i64 = 1001;

fn database_url() -> String {
    std::env::var("SDKWORK_DATABASE_TEST_POSTGRES_URL").unwrap_or_else(|_| {
        "postgresql://sdkwork_ai_dev:sdkworkdev123@127.0.0.1:5432/sdkwork_ai_dev".to_owned()
    })
}

/// IAM directory double: the organization and its owner belong to IAM, so the
/// grant reads them through the published port instead of IAM tables.
#[derive(Debug)]
struct FakeDirectory;

impl IamOrganizationDirectory for FakeDirectory {
    fn load_organization<'a>(
        &'a self,
        _tenant_id: &'a str,
        organization_id: &'a str,
    ) -> IamDirectoryFuture<'a, Option<IamOrganizationRecord>> {
        let organization_id = organization_id.to_owned();
        Box::pin(async move {
            Ok(
                (organization_id == ORGANIZATION).then(|| IamOrganizationRecord {
                    organization_id,
                    name: "Acme Trials".to_owned(),
                    code: "acme-trials".to_owned(),
                    organization_kind: "enterprise".to_owned(),
                    status: "active".to_owned(),
                }),
            )
        })
    }

    fn load_organization_owner_user_id<'a>(
        &'a self,
        _tenant_id: &'a str,
        organization_id: &'a str,
    ) -> IamDirectoryFuture<'a, Option<String>> {
        let owner = (organization_id == ORGANIZATION).then(|| OWNER_USER.to_string());
        Box::pin(async move { Ok(owner) })
    }

    fn count_active_members<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
    ) -> IamDirectoryFuture<'a, i64> {
        Box::pin(async move { Ok(1) })
    }

    fn count_active_members_matching<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        _q: Option<String>,
    ) -> IamDirectoryFuture<'a, i64> {
        Box::pin(async move { Ok(1) })
    }

    fn list_active_members<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        query: IamOrganizationMemberQuery,
    ) -> IamDirectoryFuture<'a, Vec<IamOrganizationMemberRecord>> {
        let include = query.offset == 0 && query.limit > 0;
        Box::pin(async move {
            Ok(if include {
                vec![IamOrganizationMemberRecord {
                    membership_id: "membership-owner".to_owned(),
                    user_id: OWNER_USER.to_string(),
                    membership_kind: "owner".to_owned(),
                    display_name: Some("Acme Owner".to_owned()),
                    username: Some("acme-owner".to_owned()),
                    email: None,
                    status: "active".to_owned(),
                    is_primary: true,
                }]
            } else {
                Vec::new()
            })
        })
    }

    fn load_active_member<'a>(
        &'a self,
        _tenant_id: &'a str,
        organization_id: &'a str,
        user_id: &'a str,
    ) -> IamDirectoryFuture<'a, Option<IamOrganizationMemberRecord>> {
        let organization_id = organization_id.to_owned();
        let user_id = user_id.to_owned();
        Box::pin(async move {
            Ok((organization_id == ORGANIZATION && user_id == OWNER_USER.to_string()).then(|| {
                IamOrganizationMemberRecord {
                    membership_id: "membership-owner".to_owned(),
                    user_id,
                    membership_kind: "owner".to_owned(),
                    display_name: Some("Acme Owner".to_owned()),
                    username: Some("acme-owner".to_owned()),
                    email: None,
                    status: "active".to_owned(),
                    is_primary: true,
                }
            }))
        })
    }

    fn filter_active_member_ids<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        user_ids: &'a [String],
    ) -> IamDirectoryFuture<'a, Vec<String>> {
        let active = user_ids
            .iter()
            .filter(|user_id| user_id.parse::<i64>() == Ok(OWNER_USER))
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
        let allowed = matches!(user_id.parse::<i64>(), Ok(OPERATOR_USER) | Ok(OWNER_USER));
        Box::pin(async move { Ok(allowed) })
    }

    fn resolve_organization_management_scope<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        actor_user_id: &'a str,
        _capability: &'a str,
    ) -> IamDirectoryFuture<'a, ManagementScopeDecision> {
        let allowed = matches!(actor_user_id.parse::<i64>(), Ok(OPERATOR_USER) | Ok(OWNER_USER));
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
        let kept = candidate_user_ids
            .iter()
            .filter(|user_id| user_id.parse::<i64>() == Ok(OWNER_USER))
            .cloned()
            .collect();
        Box::pin(async move { Ok(kept) })
    }
}

async fn isolated_store() -> (PgPool, PostgresCommerceMembershipStore) {
    let url = database_url();
    let sequence = SCHEMA_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let schema = format!("membership_admin_grant_{}_{}", std::process::id(), sequence);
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

    let store = PostgresCommerceMembershipStore::with_organization_directory(
        pool.clone(),
        Arc::new(FakeDirectory),
    );
    (pool, store)
}

fn operator() -> AdminMembershipSubject {
    AdminMembershipSubject {
        tenant_id: TENANT,
        organization_id: 0,
        organization_subject_id: String::new(),
        operator_id: OPERATOR_USER,
        operator_type: 1,
    }
}

fn operator_expand_command(
    request_id: &str,
    seats: i64,
) -> AdminExpandTeamSubscriptionSeatsCommand {
    AdminExpandTeamSubscriptionSeatsCommand {
        subject: operator(),
        organization_id: ORGANIZATION.to_owned(),
        seats,
        reason: Some("quota rescue".to_owned()),
        request_id: request_id.to_owned(),
        requested_at: current_timestamp_string(),
    }
}

fn store_with_team_credit_settlement(pool: &PgPool) -> PostgresCommerceMembershipStore {
    let availability = AccountEnterpriseServiceAvailability::new(Arc::new(
        PostgresBillingPolicyStore::new(pool.clone()),
    ));
    PostgresCommerceMembershipStore::with_organization_directory(
        pool.clone(),
        Arc::new(FakeDirectory),
    )
    .with_enterprise_service_availability(Arc::new(availability))
    .with_team_credit_lot_port(Arc::new(PostgresCommerceAccountStore::new(pool.clone())))
}

async fn seed_team_catalog(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO membership_package_group
            (id, tenant_id, organization_id, category, audience, external_id, group_no, name,
             billing_cycle, duration_days, sort_weight, status, created_at, updated_at)
         VALUES ('group-team-month', $1, '0', 'token', 'team', 1, 'group-team-month',
                 'Team Monthly', 'month', 30, 0, 'active', NOW(), NOW())",
    )
    .bind(TENANT.to_string())
    .execute(pool)
    .await
    .expect("insert package group");

    sqlx::query(
        "INSERT INTO membership_plan
            (id, tenant_id, organization_id, category, audience, plan_no, name, rank, status,
             created_at, updated_at)
         VALUES ('plan-team', $1, '0', 'token', 'team', 'team-plan', 'Team Plan', 1, 'active',
                 NOW(), NOW())",
    )
    .bind(TENANT.to_string())
    .execute(pool)
    .await
    .expect("insert team plan");

    sqlx::query(
        "INSERT INTO membership_package
            (id, tenant_id, organization_id, category, audience, external_id, package_no,
            package_group_id, plan_id, name, price_amount, currency_code, price_unit,
            seat_min, seat_max, seat_points_amount, point_amount, discount, duration_days,
            recurrence_cycle, sort_weight, status, created_at, updated_at,
            seat_credit_monthly_amount, seat_credit_policy_version)
         VALUES ('pkg-team-month', $1, '0', 'token', 'team', $2, 'team-month',
                 'group-team-month', 'plan-team', 'Team Monthly', '99.00', 'CNY', 'seat',
                 5, 20, 1000, 0, 100, 30, 'month', 0, 'active', NOW(), NOW(),
                 2000, 'team-credit-v1')",
    )
    .bind(TENANT.to_string())
    .bind(PACKAGE_EXTERNAL_ID)
    .execute(pool)
    .await
    .expect("insert team package");
}

fn grant_command(request_id: &str, seats: i64, extend: bool) -> AdminGrantTeamSubscriptionCommand {
    AdminGrantTeamSubscriptionCommand {
        subject: operator(),
        organization_id: ORGANIZATION.to_owned(),
        package_id: PACKAGE_EXTERNAL_ID,
        seats,
        extend_existing: extend,
        reason: Some("marketing trial".to_owned()),
        request_id: request_id.to_owned(),
        requested_at: current_timestamp_string(),
    }
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn operator_grant_opens_extends_and_expires_a_team_subscription() {
    let (pool, store) = isolated_store().await;
    seed_team_catalog(&pool).await;

    // 1. Open a one-month subscription with 8 seats. The owner must be the customer's
    //    organization owner, not the platform operator.
    let opened = store
        .grant_admin_team_subscription(grant_command("grant-1", 8, false))
        .await
        .expect("grant team subscription");
    assert_eq!(opened.status, "active");
    assert_eq!(opened.seats_purchased, 8);
    assert_eq!(opened.organization_id, ORGANIZATION);
    assert_eq!(opened.plan_name.as_deref(), Some("Team Plan"));

    let row: (String, String, i32, bool) = sqlx::query_as(
        "SELECT status, owner_user_id, seats_purchased, grace_until > expires_at
         FROM membership_subscription
         WHERE id = $1",
    )
    .bind(&opened.subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load granted subscription");
    assert_eq!(row.0, "active");
    assert_eq!(row.1, OWNER_USER.to_string());
    assert_eq!(row.2, 8);
    assert!(
        row.3,
        "an operator grant uses the same paid lifecycle (standard grace window)"
    );

    let audit: (String, String, String, String) = sqlx::query_as(
        "SELECT action, reason, COALESCE(metadata ->> 'mode', ''), organization_id
         FROM membership_change_log
         WHERE subscription_id = $1
         ORDER BY created_at DESC
         LIMIT 1",
    )
    .bind(&opened.subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load grant audit");
    assert_eq!(audit.0, "activate");
    assert_eq!(audit.1, "admin_team_subscription_grant");
    assert_eq!(audit.2, "admin_team_grant");
    assert_eq!(
        audit.3, ORGANIZATION,
        "the grant audit row keeps the raw organization subject"
    );

    // 2. The same request id is a replay, not a second subscription.
    let replayed = store
        .grant_admin_team_subscription(grant_command("grant-1", 8, false))
        .await
        .expect("replay grant");
    assert_eq!(replayed.subscription_id, opened.subscription_id);
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM membership_subscription")
        .fetch_one(&pool)
        .await
        .expect("count subscriptions");
    assert_eq!(rows, 1, "a replayed request must not open a second term");

    // 3. Extending continues the same subscription, keeps the owner, and moves
    //    the expiry forward by the selected package's own term. A renewal never
    //    changes the seat quantity: only the paid add_seats action may expand.
    let extended = store
        .grant_admin_team_subscription(grant_command("grant-2", 8, true))
        .await
        .expect("extend team subscription");
    assert_eq!(extended.subscription_id, opened.subscription_id);
    assert_eq!(extended.seats_purchased, 8);
    assert!(extended.expires_at > opened.expires_at);
    let error = store
        .grant_admin_team_subscription(grant_command("grant-seat-change", 10, true))
        .await
        .expect_err("an extension must not change the seat quantity");
    assert_eq!(error.kind(), &CommerceServiceErrorKind::Validation);
    assert!(error.message().contains("add_seats"));
    let extend_audit: (String, String) = sqlx::query_as(
        "SELECT action, reason FROM membership_change_log
         WHERE subscription_id = $1
         ORDER BY created_at DESC
         LIMIT 1",
    )
    .bind(&extended.subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load extend audit");
    assert_eq!(extend_audit.0, "renew");
    assert_eq!(extend_audit.1, "admin_team_subscription_grant");

    // 4. Past its expiry the lifecycle sweep expires the trial automatically.
    sqlx::query(
        "UPDATE membership_subscription
         SET expires_at = NOW() - INTERVAL '1 day',
             grace_until = NOW() - INTERVAL '1 day'
         WHERE id = $1",
    )
    .bind(&opened.subscription_id)
    .execute(&pool)
    .await
    .expect("move grant into the past");
    let sweep = store
        .expire_due_memberships()
        .await
        .expect("run lifecycle sweep");
    assert!(!sweep.skipped, "the sweep must run in this process");
    let expired_status: String =
        sqlx::query_scalar("SELECT status FROM membership_subscription WHERE id = $1")
            .bind(&opened.subscription_id)
            .fetch_one(&pool)
            .await
            .expect("load expired status");
    assert_eq!(expired_status, "expired");
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn operator_grant_refuses_to_overwrite_a_running_subscription() {
    let (pool, store) = isolated_store().await;
    seed_team_catalog(&pool).await;

    // Unknown organizations fail closed through the IAM directory port.
    let mut unknown = grant_command("grant-unknown", 5, false);
    unknown.organization_id = "999999".to_owned();
    let error = store
        .grant_admin_team_subscription(unknown)
        .await
        .expect_err("an unknown organization cannot be licensed");
    assert!(
        error.message().starts_with("organization_not_found"),
        "{}",
        error.message(),
    );

    // The package's seat range is authoritative.
    let error = store
        .grant_admin_team_subscription(grant_command("grant-range", 4, false))
        .await
        .expect_err("a seat count below the package minimum is refused");
    assert!(
        error.message().starts_with("team_subscription_seat_range"),
        "{}",
        error.message(),
    );

    let opened = store
        .grant_admin_team_subscription(grant_command("grant-a", 5, false))
        .await
        .expect("grant team subscription");
    let error = store
        .grant_admin_team_subscription(grant_command("grant-b", 5, false))
        .await
        .expect_err("a running subscription cannot be overwritten");
    assert!(
        error
            .message()
            .starts_with("team_subscription_already_exists"),
        "{}",
        error.message(),
    );
    let rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM membership_subscription WHERE status = 'active'")
            .fetch_one(&pool)
            .await
            .expect("count active subscriptions");
    assert_eq!(rows, 1);
    assert_eq!(opened.seats_purchased, 5);

    // Extending keeps the running plan; a different plan is a conflict, not a
    // silent plan swap under the customer's existing seats.
    sqlx::query(
        "INSERT INTO membership_plan
            (id, tenant_id, organization_id, category, audience, plan_no, name, rank, status,
             created_at, updated_at)
         VALUES ('plan-team-pro', $1, '0', 'token', 'team', 'team-pro-plan', 'Team Pro', 2,
                 'active', NOW(), NOW())",
    )
    .bind(TENANT.to_string())
    .execute(&pool)
    .await
    .expect("insert second plan");
    sqlx::query(
        "INSERT INTO membership_package
            (id, tenant_id, organization_id, category, audience, external_id, package_no,
            package_group_id, plan_id, name, price_amount, currency_code, price_unit,
            seat_min, seat_max, seat_points_amount, point_amount, discount, duration_days,
            recurrence_cycle, sort_weight, status, created_at, updated_at,
            seat_credit_monthly_amount, seat_credit_policy_version)
         VALUES ('pkg-team-pro', $1, '0', 'token', 'team', 1002, 'team-pro',
                 'group-team-month', 'plan-team-pro', 'Team Pro', '199.00', 'CNY', 'seat',
                 5, 20, 2000, 0, 100, 30, 'month', 1, 'active', NOW(), NOW(),
                 2000, 'team-credit-v1')",
    )
    .bind(TENANT.to_string())
    .execute(&pool)
    .await
    .expect("insert second package");
    let mut different_plan = grant_command("grant-c", 5, true);
    different_plan.package_id = 1002;
    let error = store
        .grant_admin_team_subscription(different_plan)
        .await
        .expect_err("extending keeps the current plan");
    assert!(
        error
            .message()
            .starts_with("team_subscription_plan_mismatch"),
        "{}",
        error.message(),
    );
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn concurrent_identical_grants_open_exactly_one_subscription() {
    let (pool, store) = isolated_store().await;
    seed_team_catalog(&pool).await;

    let command = grant_command("grant-concurrent", 5, false);
    let first = store.clone();
    let second = store.clone();
    let (left, right) = tokio::join!(
        first.grant_admin_team_subscription(command.clone()),
        second.grant_admin_team_subscription(command),
    );
    let left = left.expect("first concurrent grant");
    let right = right.expect("second concurrent grant");
    assert_eq!(left.subscription_id, right.subscription_id);
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM membership_subscription")
        .fetch_one(&pool)
        .await
        .expect("count subscriptions");
    assert_eq!(rows, 1, "one operator action must open one subscription");
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn operator_grant_issues_usable_token_bank_credits_before_the_next_seat_assignment() {
    let (pool, _legacy_store) = isolated_store().await;
    seed_team_catalog(&pool).await;
    sqlx::query(
        "UPDATE membership_package
         SET seat_credit_monthly_amount = 2000,
             seat_credit_policy_version = 'team-credit-v1'
         WHERE id = 'pkg-team-month'",
    )
    .execute(&pool)
    .await
    .expect("configure the team monthly credit policy");
    sqlx::raw_sql(include_str!(
        "../../../../sdkwork-account/database/ddl/baseline/postgres/0001_account_baseline.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply account baseline in the isolated schema");

    let availability = AccountEnterpriseServiceAvailability::new(Arc::new(
        PostgresBillingPolicyStore::new(pool.clone()),
    ));
    let store = PostgresCommerceMembershipStore::with_organization_directory(
        pool.clone(),
        Arc::new(FakeDirectory),
    )
    .with_enterprise_service_availability(Arc::new(availability))
    .with_team_credit_lot_port(Arc::new(PostgresCommerceAccountStore::new(pool.clone())));

    let opened = store
        .grant_admin_team_subscription(grant_command("grant-credit", 8, false))
        .await
        .expect("grant opens the seat subscription");
    assert_eq!(opened.status, "active");

    // The grant must persist and settle the 8 seats x 2000 monthly Credits
    // before returning, without waiting for the periodic lifecycle sweep.
    let posting: (String, i64) = sqlx::query_as(
        "SELECT status, amount
         FROM membership_team_credit_posting
         WHERE tenant_id = CAST($1 AS TEXT) AND subscription_id = $2
           AND kind = 'monthly_base'",
    )
    .bind(TENANT)
    .bind(&opened.subscription_id)
    .fetch_one(&pool)
    .await
    .expect("grant persisted its monthly base obligation");
    assert_eq!(posting.0, "posted");
    assert_eq!(posting.1, 16_000);

    let lot: (i64, i64) = sqlx::query_as(
        "SELECT CAST(granted_amount AS BIGINT), CAST(remaining_amount AS BIGINT)
         FROM acct_token_bank_lot
         WHERE tenant_id = $1 AND source_type = 'team_seat_credit'",
    )
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("account granted the team Credit lot during the grant call");
    assert_eq!(lot, (16_000, 16_000));

    // The exact reported failure: the operator allocates a seat right after
    // opening the subscription. The availability gate must now find the
    // Credits the grant issued and allow the occupancy.
    let assigned = store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: AppMembershipTeamScope {
                tenant_id: TENANT.to_string(),
                organization_id: ORGANIZATION.to_owned(),
                user_id: OPERATOR_USER.to_string(),
            },
            target_user_id: OWNER_USER.to_string(),
            requested_at: current_timestamp_string(),
        })
        .await
        .expect("the seat allocation right after the grant must find usable Credits");
    assert_eq!(assigned.seat_no, 1);
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn operator_seat_expansion_adds_seats_and_prorates_current_cycle_credits() {
    let (pool, _legacy_store) = isolated_store().await;
    seed_team_catalog(&pool).await;
    sqlx::query(
        "UPDATE membership_package
         SET seat_credit_monthly_amount = 2000,
             seat_credit_policy_version = 'team-credit-v1'
         WHERE id = 'pkg-team-month'",
    )
    .execute(&pool)
    .await
    .expect("configure the team monthly credit policy");
    sqlx::raw_sql(include_str!(
        "../../../../sdkwork-account/database/ddl/baseline/postgres/0001_account_baseline.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply account baseline in the isolated schema");
    let store = store_with_team_credit_settlement(&pool);

    let opened = store
        .grant_admin_team_subscription(grant_command("grant-before-expand", 5, false))
        .await
        .expect("grant opens the team subscription");
    let base_lot: i64 = sqlx::query_scalar(
        "SELECT CAST(COALESCE(SUM(granted_amount), 0) AS BIGINT)
         FROM acct_token_bank_lot
         WHERE tenant_id = $1 AND source_type = 'team_seat_credit'",
    )
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("base team credit lot");
    assert_eq!(base_lot, 10_000);

    let expanded = store
        .expand_admin_team_subscription_seats(operator_expand_command("expand-1", 3))
        .await
        .expect("operator expands the running team subscription");
    assert_eq!(expanded.subscription_id, opened.subscription_id);
    assert_eq!(expanded.seats_purchased, 8);
    assert_eq!(expanded.seats_available, 8);

    let expansion: (String, i64) = sqlx::query_as(
        "SELECT status, amount
         FROM membership_team_credit_posting
         WHERE tenant_id = CAST($1 AS TEXT) AND subscription_id = $2
           AND kind = 'expansion'
         ORDER BY created_at DESC, id DESC
         LIMIT 1",
    )
    .bind(TENANT)
    .bind(&expanded.subscription_id)
    .fetch_one(&pool)
    .await
    .expect("expansion credit obligation");
    assert_eq!(expansion.0, "posted");
    assert!(
        expansion.1 > 5_000 && expansion.1 <= 6_000,
        "three added seats must receive a prorated part of 3 x 2000 Credits, got {}",
        expansion.1
    );
    let total_lot: i64 = sqlx::query_scalar(
        "SELECT CAST(COALESCE(SUM(granted_amount), 0) AS BIGINT)
         FROM acct_token_bank_lot
         WHERE tenant_id = $1 AND source_type = 'team_seat_credit'",
    )
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("total team credit lots");
    assert_eq!(total_lot, 10_000 + expansion.1);

    let audit: (String, String, String, String, String) = sqlx::query_as(
        "SELECT action, reason, CAST(metadata AS TEXT), operator_id, user_id
         FROM membership_change_log
         WHERE tenant_id = CAST($1 AS TEXT)
           AND organization_id = CAST($2 AS TEXT)
           AND subscription_id = $3
           AND reason = 'admin_team_seat_expansion'
         ORDER BY created_at DESC, id DESC
         LIMIT 1",
    )
    .bind(TENANT)
    .bind(ORGANIZATION)
    .bind(&expanded.subscription_id)
    .fetch_one(&pool)
    .await
    .expect("admin seat expansion audit");
    assert_eq!(audit.0, "seat_purchase");
    assert_eq!(audit.1, "admin_team_seat_expansion");
    assert_eq!(audit.3, OPERATOR_USER.to_string());
    assert_eq!(audit.4, OWNER_USER.to_string());
    let metadata: serde_json::Value =
        serde_json::from_str(&audit.2).expect("admin seat expansion metadata");
    assert_eq!(metadata["mode"], "admin_team_seat_expansion");
    assert_eq!(metadata["seats"], 3);
    assert_eq!(metadata["previousSeats"], 5);
    assert_eq!(metadata["totalSeats"], 8);
    assert_eq!(metadata["requestId"], "expand-1");

    let replay = store
        .expand_admin_team_subscription_seats(operator_expand_command("expand-1", 3))
        .await
        .expect("idempotent expansion replay");
    assert_eq!(replay.seats_purchased, 8);
    let expansion_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)
         FROM membership_team_credit_posting
         WHERE tenant_id = CAST($1 AS TEXT) AND subscription_id = $2
           AND kind = 'expansion'",
    )
    .bind(TENANT)
    .bind(&expanded.subscription_id)
    .fetch_one(&pool)
    .await
    .expect("expansion posting count after replay");
    assert_eq!(expansion_count, 1, "a replay must not issue a second grant");
    let audit_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)
         FROM membership_change_log
         WHERE tenant_id = CAST($1 AS TEXT) AND subscription_id = $2
           AND reason = 'admin_team_seat_expansion'",
    )
    .bind(TENANT)
    .bind(&expanded.subscription_id)
    .fetch_one(&pool)
    .await
    .expect("expansion audit count after replay");
    assert_eq!(audit_count, 1);

    let conflict = store
        .expand_admin_team_subscription_seats(operator_expand_command("expand-1", 4))
        .await
        .expect_err("reusing the key with another seat count must conflict");
    assert!(
        conflict
            .message()
            .starts_with("admin_seat_expansion_idempotency_conflict"),
        "{}",
        conflict.message()
    );

    let ceiling = store
        .expand_admin_team_subscription_seats(operator_expand_command("expand-too-many", 20))
        .await
        .expect_err("expansion above the term seat ceiling must conflict");
    assert!(
        ceiling.message().starts_with("team_subscription_seat_range"),
        "{}",
        ceiling.message()
    );
    let final_seats: i64 = sqlx::query_scalar(
        "SELECT CAST(seats_purchased AS BIGINT)
         FROM membership_subscription
         WHERE id = $1 AND tenant_id = CAST($2 AS TEXT)",
    )
    .bind(&expanded.subscription_id)
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("final seats_purchased");
    assert_eq!(final_seats, 8);
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn operator_renewal_keeps_live_period_and_allows_immediate_expansion() {
    let (pool, _legacy_store) = isolated_store().await;
    seed_team_catalog(&pool).await;
    sqlx::raw_sql(include_str!(
        "../../../../sdkwork-account/database/ddl/baseline/postgres/0001_account_baseline.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply account baseline in the isolated schema");
    let store = store_with_team_credit_settlement(&pool);

    let opened = store
        .grant_admin_team_subscription(grant_command("renew-open", 5, false))
        .await
        .expect("open the initial team subscription");
    let (original_period_id, original_expires_at): (String, String) = sqlx::query_as(
        "SELECT current_period_id, CAST(expires_at AS TEXT)
         FROM membership_subscription
         WHERE id = $1 AND tenant_id = CAST($2 AS TEXT)",
    )
    .bind(&opened.subscription_id)
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("load the initial subscription period");

    let extended = store
        .grant_admin_team_subscription(grant_command("renew-extend", 5, true))
        .await
        .expect("extend the running team subscription");
    assert_eq!(extended.subscription_id, opened.subscription_id);
    assert!(
        extended.expires_at > original_expires_at,
        "renewal must extend the subscription expiry"
    );

    let current_period_id: String = sqlx::query_scalar(
        "SELECT current_period_id
         FROM membership_subscription
         WHERE id = $1 AND tenant_id = CAST($2 AS TEXT)",
    )
    .bind(&extended.subscription_id)
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("load the renewed subscription pointer");
    assert_eq!(
        current_period_id, original_period_id,
        "a future renewal period must not replace the live licensed period"
    );

    let period_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_period
         WHERE tenant_id = CAST($1 AS TEXT) AND subscription_id = $2",
    )
    .bind(TENANT)
    .bind(&extended.subscription_id)
    .fetch_one(&pool)
    .await
    .expect("count the original and renewed periods");
    assert_eq!(period_count, 2, "renewal must persist its own period");

    let term_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_team_term
         WHERE tenant_id = CAST($1 AS TEXT) AND subscription_id = $2
           AND seat_credit_monthly_amount = 2000
           AND seat_credit_policy_version = 'team-credit-v1'",
    )
    .bind(TENANT)
    .bind(&extended.subscription_id)
    .fetch_one(&pool)
    .await
    .expect("count complete team term snapshots");
    assert_eq!(term_count, 2, "every period must keep its immutable policy snapshot");

    let expanded = store
        .expand_admin_team_subscription_seats(operator_expand_command("renew-expand", 2))
        .await
        .expect("expansion immediately after renewal must target the live period");
    assert_eq!(expanded.seats_purchased, 7);
    let expansion_posting: (String, i64) = sqlx::query_as(
        "SELECT status, amount FROM membership_team_credit_posting
         WHERE tenant_id = CAST($1 AS TEXT) AND subscription_id = $2
           AND kind = 'expansion'",
    )
    .bind(TENANT)
    .bind(&extended.subscription_id)
    .fetch_one(&pool)
    .await
    .expect("post-renewal expansion must persist its credit obligation");
    assert_eq!(expansion_posting.0, "posted");
    assert!(expansion_posting.1 > 0);

    // At the renewal boundary the lifecycle sweep promotes the purchased
    // future period and closes the superseded period.
    let next_period_id: String = sqlx::query_scalar(
        "SELECT id FROM membership_period
         WHERE tenant_id = CAST($1 AS TEXT) AND subscription_id = $2
           AND id <> $3
         ORDER BY starts_at ASC LIMIT 1",
    )
    .bind(TENANT)
    .bind(&extended.subscription_id)
    .bind(&original_period_id)
    .fetch_one(&pool)
    .await
    .expect("load the purchased future period");
    sqlx::query(
        "UPDATE membership_period
         SET ends_at = NOW() - INTERVAL '1 second'
         WHERE tenant_id = CAST($1 AS TEXT) AND id = $2",
    )
    .bind(TENANT)
    .bind(&original_period_id)
    .execute(&pool)
    .await
    .expect("move the superseded period into the past");
    sqlx::query(
        "UPDATE membership_period
         SET starts_at = NOW() - INTERVAL '1 second', ends_at = NOW() + INTERVAL '29 days'
         WHERE tenant_id = CAST($1 AS TEXT) AND id = $2",
    )
    .bind(TENANT)
    .bind(&next_period_id)
    .execute(&pool)
    .await
    .expect("move the purchased period into the live window");
    sqlx::query(
        "UPDATE membership_subscription
         SET expires_at = NOW() + INTERVAL '29 days'
         WHERE tenant_id = CAST($1 AS TEXT) AND id = $2",
    )
    .bind(TENANT)
    .bind(&extended.subscription_id)
    .execute(&pool)
    .await
    .expect("align subscription expiry with the purchased period");

    let sweep = store
        .expire_due_memberships()
        .await
        .expect("run the lifecycle sweep at the renewal boundary");
    assert!(!sweep.skipped);
    let promoted_period_id: String = sqlx::query_scalar(
        "SELECT current_period_id FROM membership_subscription
         WHERE tenant_id = CAST($1 AS TEXT) AND id = $2",
    )
    .bind(TENANT)
    .bind(&extended.subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load the promoted current period");
    assert_eq!(promoted_period_id, next_period_id);
    let superseded_status: String = sqlx::query_scalar(
        "SELECT status FROM membership_period
         WHERE tenant_id = CAST($1 AS TEXT) AND id = $2",
    )
    .bind(TENANT)
    .bind(&original_period_id)
    .fetch_one(&pool)
    .await
    .expect("load the superseded period status");
    assert_eq!(superseded_status, "expired");
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn operator_expansion_recovers_an_exhausted_team_credit_wallet() {
    let (pool, _legacy_store) = isolated_store().await;
    seed_team_catalog(&pool).await;
    sqlx::raw_sql(include_str!(
        "../../../../sdkwork-account/database/ddl/baseline/postgres/0001_account_baseline.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply account baseline in the isolated schema");
    let store = store_with_team_credit_settlement(&pool);
    let opened = store
        .grant_admin_team_subscription(grant_command("exhausted-open", 5, false))
        .await
        .expect("open the funded team subscription");
    sqlx::query(
        "UPDATE acct_token_bank_lot
         SET remaining_amount = 0, reserved_amount = 0
         WHERE tenant_id = $1 AND source_type = 'team_seat_credit'",
    )
    .bind(TENANT)
    .execute(&pool)
    .await
    .expect("exhaust the organization's team Credits");

    let denied = store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: AppMembershipTeamScope {
                tenant_id: TENANT.to_string(),
                organization_id: ORGANIZATION.to_owned(),
                user_id: OPERATOR_USER.to_string(),
            },
            target_user_id: OWNER_USER.to_string(),
            requested_at: current_timestamp_string(),
        })
        .await
        .expect_err("an exhausted wallet must refuse a new seat");
    assert!(
        denied
            .message()
            .contains("enterprise_service_unavailable: no_usable_token_bank_credits"),
        "{}",
        denied.message()
    );

    let expanded = store
        .expand_admin_team_subscription_seats(operator_expand_command("exhausted-expand", 2))
        .await
        .expect("admin expansion must add prorated Credits to an exhausted wallet");
    assert_eq!(expanded.seats_purchased, 7);
    let usable_lot: i64 = sqlx::query_scalar(
        "SELECT CAST(COALESCE(SUM(remaining_amount - reserved_amount), 0) AS BIGINT)
         FROM acct_token_bank_lot
         WHERE tenant_id = $1 AND source_type = 'team_seat_credit'
           AND status = 1
           AND (expires_at IS NULL OR expires_at > NOW())
           AND remaining_amount > reserved_amount",
    )
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("usable Credits after admin expansion");
    assert!(usable_lot > 0, "admin expansion must restore usable Credits");

    let assigned = store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: AppMembershipTeamScope {
                tenant_id: TENANT.to_string(),
                organization_id: ORGANIZATION.to_owned(),
                user_id: OPERATOR_USER.to_string(),
            },
            target_user_id: OWNER_USER.to_string(),
            requested_at: current_timestamp_string(),
        })
        .await
        .expect("seat assignment must succeed after the operator rescues Credits");
    assert_eq!(assigned.seat_no, 1);

    let audit: (String, String) = sqlx::query_as(
        "SELECT action, reason FROM membership_change_log
         WHERE tenant_id = CAST($1 AS TEXT) AND subscription_id = $2
           AND reason = 'admin_team_seat_expansion'
         ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(TENANT)
    .bind(&opened.subscription_id)
    .fetch_one(&pool)
    .await
    .expect("exhausted-wallet rescue audit");
    assert_eq!(audit.0, "seat_purchase");
    assert_eq!(audit.1, "admin_team_seat_expansion");
}
