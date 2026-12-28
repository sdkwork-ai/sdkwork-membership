//! Live-PostgreSQL contract for team-seat expiry suspension and renewal
//! revalidation (WorkBuddy PRD FR-14 / INV-08).
//!
//! Covers:
//! - final expiry (after grace) suspends active commercial seats while keeping
//!   the rows and `seats_used` counter occupied;
//! - the overview/seat list expose the expired term and the suspended state;
//! - renewal/restoration revalidates only the existing suspended assignments
//!   (organization, IAM active member, capacity), restores the valid ones,
//!   closes the invalid ones with a reason, never creates a new seat and never
//!   consumes a pending/unassigned member;
//! - an IAM directory failure fails the activation transaction closed;
//! - an admin release accepts a suspended row and decrements `seats_used`
//!   exactly once.
//!
//! Run with:
//!
//! ```text
//! SDKWORK_DATABASE_TEST_POSTGRES_URL=postgres://... \
//!   cargo test -p sdkwork-membership-repository-sqlx \
//!     --test team_seat_renewal_live_postgres -- --ignored
//! ```

use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use sdkwork_account_repository_sqlx::PostgresCommerceAccountStore;
use sdkwork_account_service::{
    AccountTokenBankLotPort, CapTokenBankLotSourceCommand, CapTokenBankLotSourceOutcome,
    ExpireTokenBankLotsOutcome, GrantTokenBankLotCommand, GrantTokenBankLotOutcome,
    TokenBankLotCapFuture, TokenBankLotExpireFuture, TokenBankLotGrantFuture, TokenBankLotItem,
    TokenBankLotPostingReceipt, WalletAccountItem, WalletTransactionItem,
};
use sdkwork_contract_service::{
    CommerceAccountAssetType, CommerceLedgerDirection, CommerceMoney, CommerceRequestHash,
    CommerceServiceError,
};
use sdkwork_iam_directory_repository_sqlx::{
    IamDepartmentMemberRecord, IamDirectoryError, IamDirectoryFuture, IamOrganizationDepartmentRecord,
    IamOrganizationDirectory, IamOrganizationMemberQuery, IamOrganizationMemberRecord,
    IamOrganizationRecord, ManagementScope, ManagementScopeDecision,
};
use sdkwork_membership_repository_sqlx::shared::current_timestamp_string;
use sdkwork_membership_repository_sqlx::{
    ensure_due_team_credit_cycles, load_current_team_term, parse_team_term_timestamp,
    process_due_team_credit_postings, AdminGrantTeamSubscriptionCommand, AdminMembershipStore,
    AdminMembershipSubject, AdminReleaseTeamSeatCommand, AppMembershipStore, AppMembershipSubject,
    AppMembershipTeamScope, AssignTeamSeatCommand, CreateTeamSeatPolicyCommand,
    FulfillPaidMembershipPurchaseCommand,
    ListAdminTeamSeatsQuery, MembershipSeatExpansionQuote, MembershipTeamTermCapture,
    PostgresCommerceMembershipStore, TeamSeatsQuery, TeamSubscriptionQuery,
    TeamSubscriptionShrinkCommand, TeamSubscriptionShrinkFuturePeriod,
};
use sqlx::postgres::PgPoolOptions;
use sqlx::{postgres::PgConnectOptions, PgPool};

static SCHEMA_SEQUENCE: AtomicU64 = AtomicU64::new(0);
/// `expire_due_memberships` takes one database-wide advisory lock, so the
/// in-process tests that run the sweep serialize instead of skipping each
/// other's sweep under the default parallel test runner.
static EXPIRY_SERIAL: std::sync::LazyLock<tokio::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(()));

const TENANT: i64 = 9_400_001;
const ORGANIZATION: &str = "940003";
const OWNER_USER: i64 = 42;
const OPERATOR_USER: i64 = 1;
const PACKAGE_EXTERNAL_ID: i64 = 1001;

fn database_url() -> String {
    std::env::var("SDKWORK_DATABASE_TEST_POSTGRES_URL").unwrap_or_else(|_| {
        "postgresql://sdkwork_ai_dev:sdkworkdev123@127.0.0.1:5432/sdkwork_ai_dev".to_owned()
    })
}

/// Minimal IAM directory double. Membership is an IAM-owned fact, so tests
/// change the roster only through this port's active-member answer.
#[derive(Debug, Default)]
struct FakeDirectory {
    members: Mutex<Vec<String>>,
    fail_filter: Mutex<bool>,
    /// (user_id, department_id) for the single root department the renewal
    /// source-revalidation test uses.
    department_members: Mutex<Vec<(String, String)>>,
}

impl FakeDirectory {
    fn with_members(members: &[&str]) -> Arc<Self> {
        Arc::new(Self {
            members: Mutex::new(members.iter().map(|value| (*value).to_owned()).collect()),
            fail_filter: Mutex::new(false),
            department_members: Mutex::new(Vec::new()),
        })
    }

    fn set_members(&self, members: &[&str]) {
        *self.members.lock().expect("directory lock") =
            members.iter().map(|value| (*value).to_owned()).collect();
    }

    fn set_filter_failure(&self, fail: bool) {
        *self.fail_filter.lock().expect("directory lock") = fail;
    }

    fn set_department_members(&self, members: &[(&str, &str)]) {
        *self.department_members.lock().expect("directory lock") = members
            .iter()
            .map(|(user_id, department_id)| ((*user_id).to_owned(), (*department_id).to_owned()))
            .collect();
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
        organization_id: &'a str,
    ) -> IamDirectoryFuture<'a, Option<IamOrganizationRecord>> {
        let organization_id = organization_id.to_owned();
        Box::pin(async move {
            Ok(
                (organization_id == ORGANIZATION).then(|| IamOrganizationRecord {
                    organization_id,
                    name: "Acme Seats".to_owned(),
                    code: "acme-seats".to_owned(),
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
        if *self.fail_filter.lock().expect("directory lock") {
            return not_supported();
        }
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
        user_id: &'a str,
        _capability: &'a str,
    ) -> IamDirectoryFuture<'a, bool> {
        let allowed = user_id == OPERATOR_USER.to_string() || user_id == OWNER_USER.to_string();
        Box::pin(async move { Ok(allowed) })
    }

    fn resolve_organization_management_scope<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        actor_user_id: &'a str,
        _capability: &'a str,
    ) -> IamDirectoryFuture<'a, ManagementScopeDecision> {
        let allowed =
            actor_user_id == OPERATOR_USER.to_string() || actor_user_id == OWNER_USER.to_string();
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
        scope: &'a ManagementScope,
        candidate_user_ids: &'a [String],
    ) -> IamDirectoryFuture<'a, Vec<String>> {
        let all = matches!(scope, ManagementScope::AllOrganization);
        let candidates = candidate_user_ids.to_vec();
        Box::pin(async move { Ok(if all { candidates } else { Vec::new() }) })
    }

    fn list_organization_departments<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
    ) -> IamDirectoryFuture<'a, Vec<IamOrganizationDepartmentRecord>> {
        Box::pin(async move {
            Ok(vec![IamOrganizationDepartmentRecord {
                department_id: "dept-root".to_owned(),
                parent_department_id: None,
                name: "Root".to_owned(),
                status: "active".to_owned(),
                depth: 0,
                ancestor_department_ids: Vec::new(),
            }])
        })
    }

    fn list_active_department_members<'a>(
        &'a self,
        _tenant_id: &'a str,
        _organization_id: &'a str,
        department_id: &'a str,
        _include_descendants: bool,
    ) -> IamDirectoryFuture<'a, Vec<IamDepartmentMemberRecord>> {
        let members = self.members.lock().expect("directory lock").clone();
        let department_id = department_id.to_owned();
        let assigned = self.department_members.lock().expect("directory lock").clone();
        Box::pin(async move {
            Ok(assigned
                .into_iter()
                .filter(|(user_id, assigned_department)| {
                    assigned_department == &department_id
                        && members.iter().any(|member| member == user_id)
                })
                .map(|(user_id, department_id)| IamDepartmentMemberRecord {
                    membership_id: Some(format!("membership-{user_id}")),
                    display_name: Some(format!("Member {user_id}")),
                    user_id,
                    department_id,
                    depth: 0,
                    joined_at: None,
                })
                .collect())
        })
    }
}

async fn isolated_store(
    members: &[&str],
) -> (PgPool, PostgresCommerceMembershipStore, Arc<FakeDirectory>) {
    let url = database_url();
    let sequence = SCHEMA_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let schema = format!(
        "membership_team_lifecycle_{}_{}_{}",
        std::process::id(),
        sequence,
        chrono::Utc::now().timestamp_micros()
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
        "../../../database/migrations/postgres/0020_membership_team_seat_shrink_periods.up.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply team seat shrink future period migration");
    admin.close().await;

    let directory = FakeDirectory::with_members(members);
    let store = PostgresCommerceMembershipStore::with_organization_directory(
        pool.clone(),
        directory.clone(),
    );
    (pool, store, directory)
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

fn team_scope() -> AppMembershipTeamScope {
    AppMembershipTeamScope {
        tenant_id: TENANT.to_string(),
        organization_id: ORGANIZATION.to_owned(),
        user_id: OPERATOR_USER.to_string(),
    }
}

fn grant_command(request_id: &str, seats: i64, extend: bool) -> AdminGrantTeamSubscriptionCommand {
    AdminGrantTeamSubscriptionCommand {
        subject: operator(),
        organization_id: ORGANIZATION.to_owned(),
        package_id: PACKAGE_EXTERNAL_ID,
        seats,
        extend_existing: extend,
        reason: Some("lifecycle test".to_owned()),
        request_id: request_id.to_owned(),
        requested_at: current_timestamp_string(),
    }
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
             recurrence_cycle, sort_weight, status, created_at, updated_at)
         VALUES ('pkg-team-month', $1, '0', 'token', 'team', $2, 'team-month',
                 'group-team-month', 'plan-team', 'Team Monthly', '99.00', 'CNY', 'seat',
                 5, 20, 1000, 0, 100, 30, 'month', 0, 'active', NOW(), NOW())",
    )
    .bind(TENANT.to_string())
    .bind(PACKAGE_EXTERNAL_ID)
    .execute(pool)
    .await
    .expect("insert team package");
}

async fn assign(pool: &PgPool, store: &PostgresCommerceMembershipStore, user_id: &str) {
    store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: team_scope(),
            target_user_id: user_id.to_owned(),
            requested_at: "2026-02-01T00:00:00Z".to_owned(),
        })
        .await
        .unwrap_or_else(|error| panic!("assign seat {user_id}: {error:?}"));
    let _ = pool;
}

async fn expire_now(pool: &PgPool, subscription_id: &str) {
    sqlx::query(
        "UPDATE membership_subscription
            SET expires_at = NOW() - INTERVAL '2 days',
                grace_until = NOW() - INTERVAL '1 day'
          WHERE id = $1",
    )
    .bind(subscription_id)
    .execute(pool)
    .await
    .expect("move team subscription past grace");
}

async fn count_seats(pool: &PgPool, subscription_id: &str, state: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_assignment
          WHERE subscription_id = $1 AND state = $2",
    )
    .bind(subscription_id)
    .bind(state)
    .fetch_one(pool)
    .await
    .expect("count seat assignments by state")
}

#[derive(Debug)]
struct FakeTeamCreditLotPort {
    grants: Mutex<Vec<GrantTokenBankLotCommand>>,
    fail_next: Mutex<bool>,
    expire_calls: Mutex<usize>,
    caps: Mutex<Vec<CapTokenBankLotSourceCommand>>,
    fail_next_cap: Mutex<bool>,
}

impl FakeTeamCreditLotPort {
    fn new() -> Self {
        Self {
            grants: Mutex::new(Vec::new()),
            fail_next: Mutex::new(false),
            expire_calls: Mutex::new(0),
            caps: Mutex::new(Vec::new()),
            fail_next_cap: Mutex::new(false),
        }
    }
}

impl AccountTokenBankLotPort for FakeTeamCreditLotPort {
    fn grant_token_bank_lot<'a>(
        &'a self,
        command: GrantTokenBankLotCommand,
        _request_hash: CommerceRequestHash,
    ) -> TokenBankLotGrantFuture<'a> {
        Box::pin(async move {
            if std::mem::replace(
                &mut *self.fail_next.lock().expect("fake failure lock"),
                false,
            ) {
                return Err(CommerceServiceError::storage(
                    "simulated team-credit account outage",
                ));
            }
            let replayed = {
                let mut grants = self.grants.lock().expect("fake grants lock");
                let replayed = grants
                    .iter()
                    .any(|previous| previous.posting_ref == command.posting_ref);
                grants.push(command.clone());
                replayed
            };
            let zero = CommerceMoney::new("0").expect("zero money");
            let account = WalletAccountItem {
                id: "account-1".to_owned(),
                uuid: "account-uuid-1".to_owned(),
                tenant_id: command.tenant_id.clone(),
                organization_id: command.organization_id.clone(),
                owner_user_id: command.owner_user_id.clone(),
                asset_type: CommerceAccountAssetType::TokenBank,
                currency_code: Some("TOKEN_BANK".to_owned()),
                available_amount: command.amount.clone(),
                frozen_amount: zero.clone(),
                pending_amount: zero,
                status: "active".to_owned(),
                version: 1,
            };
            let ledger = WalletTransactionItem {
                id: "ledger-1".to_owned(),
                uuid: "ledger-uuid-1".to_owned(),
                account_id: account.id.clone(),
                tenant_id: command.tenant_id.clone(),
                organization_id: command.organization_id.clone(),
                owner_user_id: command.owner_user_id.clone(),
                asset_type: CommerceAccountAssetType::TokenBank,
                direction: CommerceLedgerDirection::Credit,
                amount: command.amount.clone(),
                balance_before: CommerceMoney::new("0").expect("zero money"),
                balance_after: command.amount.clone(),
                business_type: command.business_type.clone(),
                transaction_no: command.transaction_no.clone(),
                request_no: command.request_no.clone(),
                idempotency_key: command.idempotency_key.clone(),
                created_at: current_timestamp_string(),
            };
            let lot = TokenBankLotItem {
                id: "lot-1".to_owned(),
                uuid: "lot-uuid-1".to_owned(),
                tenant_id: command.tenant_id.clone(),
                organization_id: command.organization_id.clone(),
                account_id: account.id.clone(),
                owner_type: command
                    .owner_type
                    .clone()
                    .unwrap_or_else(|| "ORGANIZATION".to_owned()),
                owner_id: command.owner_user_id.clone(),
                granted_amount: command.amount.as_str().to_owned(),
                remaining_amount: command.amount.as_str().to_owned(),
                reserved_amount: "0".to_owned(),
                source_type: command.source_type.clone(),
                source_id: command.source_id.clone(),
                expires_at: command.expires_at.clone(),
                status: "active".to_owned(),
                cap_eligible: command.cap_eligible,
                cap_target_remaining: None,
                original_ledger_id: Some(ledger.id.clone()),
                created_at: current_timestamp_string(),
                updated_at: current_timestamp_string(),
            };
            let receipt = TokenBankLotPostingReceipt {
                posting_id: "posting-1".to_owned(),
                posting_uuid: "posting-uuid-1".to_owned(),
                posting_ref: command.posting_ref.clone(),
                lot_id: lot.id.clone(),
                lot_uuid: lot.uuid.clone(),
                account_id: account.id.clone(),
                ledger_entry_id: ledger.id.clone(),
                ledger_entry_uuid: ledger.uuid.clone(),
                granted_amount: lot.granted_amount.clone(),
                remaining_after: lot.remaining_amount.clone(),
                reserved_after: lot.reserved_amount.clone(),
            };
            Ok(GrantTokenBankLotOutcome {
                replayed,
                account,
                ledger_entry: ledger,
                lot,
                receipt,
            })
        })
    }

    fn cap_token_bank_lot_source<'a>(
        &'a self,
        command: CapTokenBankLotSourceCommand,
        _request_hash: CommerceRequestHash,
    ) -> TokenBankLotCapFuture<'a> {
        Box::pin(async move {
            if std::mem::replace(
                &mut *self.fail_next_cap.lock().expect("fake cap failure lock"),
                false,
            ) {
                return Err(CommerceServiceError::storage(
                    "simulated team-credit cap outage",
                ));
            }
            let replayed = {
                let mut caps = self.caps.lock().expect("fake caps lock");
                let replayed = caps
                    .iter()
                    .any(|previous| previous.idempotency_key == command.idempotency_key);
                caps.push(command.clone());
                replayed
            };
            Ok(CapTokenBankLotSourceOutcome {
                accepted: true,
                replayed,
                source_type: command.source_type.clone(),
                source_id: command.source_id.clone(),
                previous_remaining_total: "100".to_owned(),
                target_remaining_amount: command.target_remaining_amount.as_str().to_owned(),
                remaining_total: command.target_remaining_amount.as_str().to_owned(),
                forfeited_amount: "0".to_owned(),
                ledger_entry_id: None,
                ledger_entry_uuid: None,
                affected_lots: Vec::new(),
            })
        })
    }

    fn expire_token_bank_lots<'a>(
        &'a self,
        _command: sdkwork_account_service::ExpireTokenBankLotsCommand,
        _request_hash: CommerceRequestHash,
    ) -> TokenBankLotExpireFuture<'a> {
        Box::pin(async move {
            *self.expire_calls.lock().expect("fake expiry lock") += 1;
            Ok(ExpireTokenBankLotsOutcome {
                accepted: true,
                replayed: false,
                expired_lot_count: 1,
                expired_amount_total: "1".to_owned(),
            })
        })
    }
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn expiry_suspends_seats_and_restoration_revalidates_only_existing_rows() {
    let _expiry_guard = EXPIRY_SERIAL.lock().await;
    let (pool, store, directory) = isolated_store(&["2", "3"]).await;
    seed_team_catalog(&pool).await;

    let opened = store
        .grant_admin_team_subscription(grant_command("open", 8, false))
        .await
        .expect("open team subscription");
    assert_eq!(opened.status, "active");
    let subscription_id = opened.subscription_id.clone();

    assign(&pool, &store, "2").await;
    assign(&pool, &store, "3").await;
    assert_eq!(2, count_seats(&pool, &subscription_id, "active").await);

    expire_now(&pool, &subscription_id).await;
    store
        .expire_due_memberships()
        .await
        .expect("final expiry sweep");

    let status: String =
        sqlx::query_scalar("SELECT status FROM membership_subscription WHERE id = $1")
            .bind(&subscription_id)
            .fetch_one(&pool)
            .await
            .expect("load subscription status");
    assert_eq!("expired", status);
    assert_eq!(0, count_seats(&pool, &subscription_id, "active").await);
    assert_eq!(2, count_seats(&pool, &subscription_id, "suspended").await);
    let seats_used: i64 = sqlx::query_scalar(
        "SELECT CAST(seats_used AS BIGINT) FROM membership_subscription WHERE id = $1",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load seats_used");
    assert_eq!(2, seats_used, "suspended seats still occupy capacity");

    // Reads expose the expired term and suspended rows, never free capacity.
    let overview = store
        .load_team_subscription(TeamSubscriptionQuery {
            scope: team_scope(),
        })
        .await
        .expect("overview after expiry");
    assert!(overview.has_subscription);
    assert_eq!(overview.status.as_deref(), Some("expired"));
    assert_eq!(overview.seats_used, 2);
    assert_eq!(overview.seats_available, 6);
    let listed = store
        .load_team_seats(TeamSeatsQuery {
            scope: team_scope(),
            user_ids: None,
            q: None,
            source: None,
            state: None,
            page: Some(1),
            page_size: Some(20),
        })
        .await
        .expect("seat list after expiry");
    assert_eq!(2, listed.items.len());
    assert!(listed.items.iter().all(|item| item.state == "suspended"));

    // Before renewal, member 3 leaves and member 4 is a new active member who
    // is NOT an existing suspended assignment: it must not receive a seat.
    directory.set_members(&["2", "4"]);
    let restored = store
        .grant_admin_team_subscription(grant_command("restore", 8, true))
        .await
        .expect("restore expired team subscription");
    assert_eq!(
        subscription_id, restored.subscription_id,
        "same term restored"
    );
    assert_eq!("active", restored.status);
    assert_eq!(
        8, restored.seats_purchased,
        "renewal keeps the seat quantity"
    );
    assert_eq!(1, restored.seats_used);

    let member2: String = sqlx::query_scalar(
        "SELECT state FROM membership_seat_assignment WHERE subscription_id = $1 AND user_id = '2'",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load member 2 seat");
    assert_eq!("active", member2, "still-active member is restored");
    let member3: (String, Option<String>) = sqlx::query_as(
        "SELECT state, revoked_reason FROM membership_seat_assignment
          WHERE subscription_id = $1 AND user_id = '3'",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load member 3 seat");
    assert_eq!("revoked", member3.0, "invalid suspended seat is closed");
    assert_eq!(Some("renewal_member_not_active".to_owned()), member3.1);
    let member4: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_assignment
          WHERE subscription_id = $1 AND user_id = '4'",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("count member 4 seat");
    assert_eq!(
        0, member4,
        "renewal must not create a seat for a new member"
    );
    assert_eq!(1, count_seats(&pool, &subscription_id, "active").await);
    assert_eq!(0, count_seats(&pool, &subscription_id, "suspended").await);
    assert_eq!(1, count_seats(&pool, &subscription_id, "revoked").await);

    let restore_audit: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_change_log
          WHERE subscription_id = $1 AND action = 'seat_restore'",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("count seat_restore audits");
    assert_eq!(1, restore_audit);
    let close_audit: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_change_log
          WHERE subscription_id = $1 AND action = 'seat_revoke'
            AND reason = 'renewal_member_not_active'",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("count revalidation close audits");
    assert_eq!(1, close_audit);
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn restoration_revalidation_enforces_capacity_without_creating_seats() {
    let _expiry_guard = EXPIRY_SERIAL.lock().await;
    let (pool, store, _directory) = isolated_store(&["2", "3", "4", "5", "6", "7", "8"]).await;
    seed_team_catalog(&pool).await;

    let opened = store
        .grant_admin_team_subscription(grant_command("open", 8, false))
        .await
        .expect("open team subscription");
    let subscription_id = opened.subscription_id.clone();
    for user_id in ["2", "3", "4", "5", "6", "7"] {
        assign(&pool, &store, user_id).await;
    }
    expire_now(&pool, &subscription_id).await;
    store
        .expire_due_memberships()
        .await
        .expect("final expiry sweep");
    assert_eq!(6, count_seats(&pool, &subscription_id, "suspended").await);

    // Legacy inconsistent capacity: 6 suspended seats under 5 licensed seats.
    // The fixture is allowed to carry that state only under the legacy
    // flex_overflow policy value; the restoration below must not resurrect all
    // six seats.
    sqlx::query(
        "UPDATE membership_subscription
            SET seat_policy = 'flex_overflow', seats_purchased = 5
          WHERE id = $1",
    )
    .bind(&subscription_id)
    .execute(&pool)
    .await
    .expect("seed legacy over-capacity subscription");

    let restored = store
        .grant_admin_team_subscription(grant_command("restore-capacity", 5, true))
        .await
        .expect("restore over-capacity subscription");
    assert_eq!(subscription_id, restored.subscription_id);
    assert_eq!("active", restored.status);
    assert_eq!(5, restored.seats_purchased);
    assert_eq!(5, restored.seats_used, "restored seats stop at capacity");
    assert_eq!(5, count_seats(&pool, &subscription_id, "active").await);
    assert_eq!(1, count_seats(&pool, &subscription_id, "revoked").await);
    assert_eq!(0, count_seats(&pool, &subscription_id, "suspended").await);
    let capacity_reason: Option<String> = sqlx::query_scalar(
        "SELECT revoked_reason FROM membership_seat_assignment
          WHERE subscription_id = $1 AND state = 'revoked'",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load closed seat reason");
    assert_eq!(
        Some("renewal_capacity_exceeded".to_owned()),
        capacity_reason
    );
    let member8: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_assignment
          WHERE subscription_id = $1 AND user_id = '8'",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("count pending member seat");
    assert_eq!(0, member8, "renewal never consumes an unassigned member");
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn restoration_fails_closed_when_the_iam_directory_is_unavailable() {
    let _expiry_guard = EXPIRY_SERIAL.lock().await;
    let (pool, store, directory) = isolated_store(&["2"]).await;
    seed_team_catalog(&pool).await;

    let opened = store
        .grant_admin_team_subscription(grant_command("open", 8, false))
        .await
        .expect("open team subscription");
    let subscription_id = opened.subscription_id.clone();
    assign(&pool, &store, "2").await;
    expire_now(&pool, &subscription_id).await;
    store
        .expire_due_memberships()
        .await
        .expect("final expiry sweep");

    directory.set_filter_failure(true);
    let error = store
        .grant_admin_team_subscription(grant_command("restore-fail", 8, true))
        .await
        .expect_err("directory failure must fail restoration closed");
    assert!(
        error
            .message()
            .contains("revalidate suspended organization seat memberships"),
        "unexpected error: {}",
        error.message()
    );

    let status: String =
        sqlx::query_scalar("SELECT status FROM membership_subscription WHERE id = $1")
            .bind(&subscription_id)
            .fetch_one(&pool)
            .await
            .expect("load subscription status after failed restore");
    assert_eq!("expired", status, "the term must not become active");
    assert_eq!(0, count_seats(&pool, &subscription_id, "active").await);
    assert_eq!(1, count_seats(&pool, &subscription_id, "suspended").await);
    let seats_used: i64 = sqlx::query_scalar(
        "SELECT CAST(seats_used AS BIGINT) FROM membership_subscription WHERE id = $1",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load seats_used after failed restore");
    assert_eq!(1, seats_used);
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn admin_release_handles_suspended_seats_and_decrements_once() {
    let _expiry_guard = EXPIRY_SERIAL.lock().await;
    let (pool, store, _directory) = isolated_store(&["2", "3"]).await;
    seed_team_catalog(&pool).await;

    let opened = store
        .grant_admin_team_subscription(grant_command("open", 8, false))
        .await
        .expect("open team subscription");
    let subscription_id = opened.subscription_id.clone();
    assign(&pool, &store, "2").await;
    assign(&pool, &store, "3").await;
    expire_now(&pool, &subscription_id).await;
    store
        .expire_due_memberships()
        .await
        .expect("final expiry sweep");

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
        .expect("admin seat list after expiry");
    assert_eq!(2, page.items.len());
    assert!(page.items.iter().all(|item| item.state == "suspended"));

    let release = |user_id: &'static str| {
        let store = store.clone();
        async move {
            store
                .release_admin_team_seat(AdminReleaseTeamSeatCommand {
                    subject: operator(),
                    organization_id: ORGANIZATION.to_owned(),
                    target_user_id: user_id.to_owned(),
                    requested_at: "2026-02-02T00:00:00Z".to_owned(),
                })
                .await
        }
    };
    release("3").await.expect("admin releases a suspended seat");
    let row: (String, Option<String>) = sqlx::query_as(
        "SELECT state, revoked_reason FROM membership_seat_assignment
          WHERE subscription_id = $1 AND user_id = '3'",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load released seat");
    assert_eq!("revoked", row.0);
    assert_eq!(Some("manual".to_owned()), row.1);
    let after_first: i64 = sqlx::query_scalar(
        "SELECT CAST(seats_used AS BIGINT) FROM membership_subscription WHERE id = $1",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load seats_used after release");
    assert_eq!(1, after_first);

    // Releasing the same suspended/revoked user again is idempotent and must
    // not decrement the counter a second time.
    release("3").await.expect("repeat release is idempotent");
    let after_repeat: i64 = sqlx::query_scalar(
        "SELECT CAST(seats_used AS BIGINT) FROM membership_subscription WHERE id = $1",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load seats_used after repeat release");
    assert_eq!(1, after_repeat);

    release("2")
        .await
        .expect("release the remaining suspended seat");
    let after_all: i64 = sqlx::query_scalar(
        "SELECT CAST(seats_used AS BIGINT) FROM membership_subscription WHERE id = $1",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load seats_used after all releases");
    assert_eq!(0, after_all);
    assert_eq!(0, count_seats(&pool, &subscription_id, "suspended").await);

    // Releasing an absent user stays a no-op.
    release("9").await.expect("absent release is idempotent");
    let after_absent: i64 = sqlx::query_scalar(
        "SELECT CAST(seats_used AS BIGINT) FROM membership_subscription WHERE id = $1",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load seats_used after absent release");
    assert_eq!(0, after_absent);
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn paid_renewal_after_add_seats_rejects_the_stale_paid_seat_snapshot() {
    let (pool, store, _directory) = isolated_store(&["2"]).await;
    seed_team_catalog(&pool).await;

    let opened = store
        .grant_admin_team_subscription(grant_command("open-race", 8, false))
        .await
        .expect("open team subscription");
    let subscription_id = opened.subscription_id.clone();
    assert_eq!(8, opened.seats_purchased);
    let legacy_team_points: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM membership_entitlement_grant
        WHERE tenant_id = $1 AND source_id = $2 AND benefit_id = 'benefit-daily-points'
        "#,
    )
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("legacy monthly policy absence");
    assert!(
        legacy_team_points > 0,
        "plans without a configured monthly policy keep legacy owner-user points"
    );
    let expansion_at = current_timestamp_string();
    let mut connection = pool.acquire().await.expect("acquire term reader");
    let current_term = load_current_team_term(
        &mut connection,
        TENANT,
        ORGANIZATION,
        ORGANIZATION.parse::<i64>().expect("numeric org"),
        &expansion_at,
    )
    .await
    .expect("load current term")
    .expect("active term");
    drop(connection);
    let term = current_term.term.as_ref().expect("frozen term");
    let starts = parse_team_term_timestamp(&term.period_starts_at).expect("term start");
    let ends = parse_team_term_timestamp(&term.period_ends_at).expect("term end");
    let requested = parse_team_term_timestamp(&expansion_at).expect("request time");
    let expansion_quote = MembershipSeatExpansionQuote {
        quote_id: "quote-order-add-seats".to_owned(),
        subscription_id: subscription_id.clone(),
        period_id: current_term.period_id.clone(),
        subscription_version: current_term.subscription_version,
        term_version: term.version,
        period_starts_at: current_term.period_starts_at.clone(),
        period_ends_at: current_term.period_ends_at.clone(),
        requested_at: expansion_at.clone(),
        valid_until: term.period_ends_at.clone(),
        seat_unit_price_minor: term.seat_unit_price_minor,
        currency_code: term.currency_code.clone(),
        added_seats: 2,
        total_time_micros: (ends - starts)
            .num_microseconds()
            .expect("term microseconds"),
        remaining_time_micros: (ends - requested)
            .num_microseconds()
            .expect("remaining microseconds"),
        formula_version: "seat-proration-v1".to_owned(),
        quoted_amount_minor: 0,
    };
    let paid_command =
        |action: &str,
         seats: i64,
         order_id: &str,
         membership_id: &str,
         paid_at: &str,
         seat_expansion_quote: Option<MembershipSeatExpansionQuote>| {
            FulfillPaidMembershipPurchaseCommand {
                subject: AppMembershipSubject {
                    tenant_id: TENANT,
                    organization_id: ORGANIZATION.parse::<i64>().expect("numeric org"),
                    user_id: OWNER_USER,
                },
                package_id: PACKAGE_EXTERNAL_ID,
                order_id: order_id.to_owned(),
                membership_id: membership_id.to_owned(),
                order_no: format!("NO-{order_id}"),
                request_no: format!("REQ-{order_id}"),
                idempotency_key: format!("KEY-{order_id}"),
                paid_at: paid_at.to_owned(),
                action: action.to_owned(),
                seats,
                organization_subject_id: Some(ORGANIZATION.to_owned()),
                paid_amount: 19800,
                currency_code: "CNY".to_owned(),
                team_term: None,
                seat_expansion_quote,
            }
        };

    // The renewal order was priced with the then-current 8 seats. Before its
    // payment arrives, a separate paid add_seats order raises the live pool to
    // 10. Paying the old 8-seat renewal must not activate the unpaid 10-seat
    // pool; it is rejected for repricing and leaves the existing pool untouched.
    store
        .fulfill_paid_purchase(paid_command(
            "add_seats",
            2,
            "order-add-seats",
            "membership-order-add-seats",
            &expansion_at,
            Some(expansion_quote),
        ))
        .await
        .expect("add_seats paid fulfillment");
    let seats_after_add: i64 = sqlx::query_scalar(
        "SELECT CAST(seats_purchased AS BIGINT) FROM membership_subscription WHERE id = $1",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load seats after add_seats");
    assert_eq!(10, seats_after_add);

    let stale_renewal = store
        .fulfill_paid_purchase(paid_command(
            "renew",
            8,
            "order-renew-race",
            "membership-order-renew-race",
            &current_timestamp_string(),
            None,
        ))
        .await
        .expect_err("the old 8-seat renewal must not adopt the live 10-seat pool");
    assert!(
        stale_renewal.message().contains("seat_quantity_locked")
            || stale_renewal.message().contains("seat_quantity"),
        "unexpected rejection: {}",
        stale_renewal.message()
    );
    let (status, seats, seats_used): (String, i64, i64) = sqlx::query_as(
        "SELECT status, CAST(seats_purchased AS BIGINT), CAST(seats_used AS BIGINT)
           FROM membership_subscription WHERE id = $1",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load renewed subscription");
    assert_eq!("active", status);
    assert_eq!(10, seats, "the live add_seats increment must survive rejection");
    assert_eq!(0, seats_used);
    let seat_rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_assignment WHERE subscription_id = $1",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("count seat rows");
    assert_eq!(0, seat_rows, "renewal must not create seat assignments");
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn paid_team_term_capture_and_expansion_quote_are_idempotent_and_versioned() {
    let (pool, store, _directory) = isolated_store(&["2"]).await;
    seed_team_catalog(&pool).await;
    let paid_at = current_timestamp_string();
    let purchase = FulfillPaidMembershipPurchaseCommand {
        subject: AppMembershipSubject {
            tenant_id: TENANT,
            organization_id: ORGANIZATION.parse::<i64>().expect("numeric org"),
            user_id: OWNER_USER,
        },
        package_id: PACKAGE_EXTERNAL_ID,
        order_id: "term-purchase-order".to_owned(),
        membership_id: "term-purchase-membership".to_owned(),
        order_no: "NO-TERM-PURCHASE".to_owned(),
        request_no: "REQ-TERM-PURCHASE".to_owned(),
        idempotency_key: "KEY-TERM-PURCHASE".to_owned(),
        paid_at: paid_at.clone(),
        action: "purchase".to_owned(),
        seats: 8,
        organization_subject_id: Some(ORGANIZATION.to_owned()),
        paid_amount: 79_200,
        currency_code: "CNY".to_owned(),
        team_term: Some(MembershipTeamTermCapture {
            order_item_id: "term-purchase-line".to_owned(),
            requested_at: paid_at.clone(),
            seat_unit_price_minor: 9900,
            currency_code: "CNY".to_owned(),
            seat_floor: 5,
            seat_ceiling: 20,
            seat_credit_monthly_amount: Some(2000),
            seat_credit_policy_version: Some("test-policy".to_owned()),
            pricing_source: "order_catalog_capture".to_owned(),
        }),
        seat_expansion_quote: None,
    };
    store
        .fulfill_paid_purchase(purchase)
        .await
        .expect("capture paid team term");

    let (subscription_id, stored_price, stored_currency, stored_floor, stored_ceiling, monthly): (
        String,
        i64,
        String,
        i64,
        i64,
        Option<i32>,
    ) = sqlx::query_as(
        r#"
        SELECT ms.id, mt.seat_unit_price_minor, mt.currency_code,
               CAST(mt.seat_floor AS BIGINT), CAST(mt.seat_ceiling AS BIGINT),
               mt.seat_credit_monthly_amount
        FROM membership_subscription ms
        JOIN membership_team_term mt ON mt.tenant_id = ms.tenant_id
          AND mt.period_id = ms.current_period_id
        WHERE ms.source_order_id = 'term-purchase-order'
        "#,
    )
    .fetch_one(&pool)
    .await
    .expect("load captured term");
    assert_eq!(stored_price, 9900);
    assert_eq!(stored_currency, "CNY");
    assert_eq!(stored_floor, 5);
    assert_eq!(stored_ceiling, 20);
    assert_eq!(monthly, Some(2000));

    let expansion_at = current_timestamp_string();
    let mut connection = pool.acquire().await.expect("acquire term reader");
    let current = load_current_team_term(
        &mut connection,
        TENANT,
        ORGANIZATION,
        ORGANIZATION.parse::<i64>().expect("numeric org"),
        &expansion_at,
    )
    .await
    .expect("load current term")
    .expect("active term");
    drop(connection);
    let term = current.term.as_ref().expect("frozen term");
    let starts = parse_team_term_timestamp(&term.period_starts_at).expect("term start");
    let ends = parse_team_term_timestamp(&term.period_ends_at).expect("term end");
    let requested = parse_team_term_timestamp(&expansion_at).expect("request time");
    let quote = MembershipSeatExpansionQuote {
        quote_id: "quote-term-expansion".to_owned(),
        subscription_id: subscription_id.clone(),
        period_id: current.period_id.clone(),
        subscription_version: current.subscription_version,
        term_version: term.version,
        period_starts_at: current.period_starts_at.clone(),
        period_ends_at: current.period_ends_at.clone(),
        requested_at: expansion_at.clone(),
        valid_until: term.period_ends_at.clone(),
        seat_unit_price_minor: 9900,
        currency_code: "CNY".to_owned(),
        added_seats: 2,
        total_time_micros: (ends - starts)
            .num_microseconds()
            .expect("term microseconds"),
        remaining_time_micros: (ends - requested)
            .num_microseconds()
            .expect("remaining microseconds"),
        formula_version: "seat-proration-v1".to_owned(),
        quoted_amount_minor: 0,
    };
    let expansion = FulfillPaidMembershipPurchaseCommand {
        subject: AppMembershipSubject {
            tenant_id: TENANT,
            organization_id: ORGANIZATION.parse::<i64>().expect("numeric org"),
            user_id: OWNER_USER,
        },
        package_id: PACKAGE_EXTERNAL_ID,
        order_id: "term-expansion-order".to_owned(),
        membership_id: "term-expansion-membership".to_owned(),
        order_no: "NO-TERM-EXPANSION".to_owned(),
        request_no: "REQ-TERM-EXPANSION".to_owned(),
        idempotency_key: "KEY-TERM-EXPANSION".to_owned(),
        paid_at: expansion_at.clone(),
        action: "add_seats".to_owned(),
        seats: 2,
        organization_subject_id: Some(ORGANIZATION.to_owned()),
        paid_amount: 100,
        currency_code: "CNY".to_owned(),
        team_term: None,
        seat_expansion_quote: Some(quote.clone()),
    };
    store
        .fulfill_paid_purchase(expansion.clone())
        .await
        .expect("first paid expansion");
    store
        .fulfill_paid_purchase(expansion)
        .await
        .expect("replayed paid expansion");
    let seats: i64 = sqlx::query_scalar(
        "SELECT CAST(seats_purchased AS BIGINT) FROM membership_subscription WHERE id = $1",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("seats after replayed expansion");
    assert_eq!(10, seats, "an order replay increments seats exactly once");

    let mut stale = quote;
    stale.quote_id = "quote-stale-version".to_owned();
    let stale_command = FulfillPaidMembershipPurchaseCommand {
        order_id: "term-stale-order".to_owned(),
        membership_id: "term-stale-membership".to_owned(),
        order_no: "NO-TERM-STALE".to_owned(),
        request_no: "REQ-TERM-STALE".to_owned(),
        idempotency_key: "KEY-TERM-STALE".to_owned(),
        seat_expansion_quote: Some(stale),
        ..FulfillPaidMembershipPurchaseCommand {
            subject: AppMembershipSubject {
                tenant_id: TENANT,
                organization_id: ORGANIZATION.parse::<i64>().expect("numeric org"),
                user_id: OWNER_USER,
            },
            package_id: PACKAGE_EXTERNAL_ID,
            order_id: String::new(),
            membership_id: String::new(),
            order_no: String::new(),
            request_no: String::new(),
            idempotency_key: String::new(),
            paid_at: current_timestamp_string(),
            action: "add_seats".to_owned(),
            seats: 2,
            organization_subject_id: Some(ORGANIZATION.to_owned()),
            paid_amount: 100,
            currency_code: "CNY".to_owned(),
            team_term: None,
            seat_expansion_quote: None,
        }
    };
    let error = store
        .fulfill_paid_purchase(stale_command)
        .await
        .expect_err("stale version must not increment seats");
    assert!(error.message().contains("seat_expansion_quote_stale"));
    let seats_after_stale: i64 = sqlx::query_scalar(
        "SELECT CAST(seats_purchased AS BIGINT) FROM membership_subscription WHERE id = $1",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("seats after stale quote");
    assert_eq!(10, seats_after_stale);

    let cycle_state: (String, String, String, i64, i64) = sqlx::query_as(
        r#"
        SELECT cycle_key,
               TO_CHAR(cycle_start AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
               TO_CHAR(cycle_end AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
               CAST(monthly_rate_per_seat AS BIGINT), base_credit_amount
        FROM membership_team_credit_cycle
        WHERE tenant_id = $1 AND subscription_id = $2
        "#,
    )
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("expansion credit cycle");
    let cycle_start = parse_team_term_timestamp(&cycle_state.1).expect("credit cycle start");
    let cycle_end = parse_team_term_timestamp(&cycle_state.2).expect("credit cycle end");
    let expansion_requested =
        parse_team_term_timestamp(&expansion_at).expect("expansion request time");
    let cycle_micros = (cycle_end - cycle_start)
        .num_microseconds()
        .expect("cycle micros");
    let expected_expansion = i64::try_from(
        i128::from(2)
            * i128::from(cycle_state.3)
            * i128::from(
                (cycle_end - expansion_requested)
                    .num_microseconds()
                    .expect("remaining credit micros"),
            )
            / i128::from(cycle_micros),
    )
    .expect("expected expansion credits");
    let (base_count, expansion_count, expansion_amount, cycle_count): (i64, i64, i64, i64) =
        sqlx::query_as(
            r#"
            SELECT COUNT(*) FILTER (WHERE kind = 'monthly_base'),
                   COUNT(*) FILTER (WHERE kind = 'expansion'),
                   COALESCE(MAX(amount) FILTER (WHERE kind = 'expansion'), 0),
                   COUNT(DISTINCT cycle_id)
            FROM membership_team_credit_posting
            WHERE tenant_id = $1 AND subscription_id = $2
            "#,
        )
        .bind(TENANT.to_string())
        .bind(&subscription_id)
        .fetch_one(&pool)
        .await
        .expect("base and expansion credit postings");
    assert_eq!((base_count, expansion_count, cycle_count), (1, 1, 1));
    assert_eq!(expansion_amount, expected_expansion);
    assert!(expansion_amount > 0);

    let fake = FakeTeamCreditLotPort::new();
    let processed_at = current_timestamp_string();
    let posted = process_due_team_credit_postings(&pool, &fake, &processed_at, 10)
        .await
        .expect("post base and expansion credits");
    assert_eq!(posted.postings_posted, 2);
    {
        let grants = fake.grants.lock().expect("fake grants lock");
        assert_eq!(grants.len(), 2);
        assert_eq!(
            grants[0].source_id, grants[1].source_id,
            "base and expansion aggregate into the same credit pool"
        );
        let expected_source = format!("{subscription_id}:{}", cycle_state.0);
        assert!(grants
            .iter()
            .all(|grant| grant.source_id == expected_source));
        assert!(grants.iter().all(|grant| grant.cap_eligible));
        assert!(grants.iter().any(|grant| grant.amount.as_str() == "16000"));
        assert!(grants
            .iter()
            .any(|grant| grant.amount.as_str() == expansion_amount.to_string()));
    }
    let processed_again = process_due_team_credit_postings(&pool, &fake, &processed_at, 10)
        .await
        .expect("posting replay");
    assert_eq!(processed_again.postings_posted, 0);
    assert_eq!(fake.grants.lock().expect("fake grants lock").len(), 2);
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn monthly_team_credit_base_posting_retries_and_is_not_duplicated_by_renewal() {
    let (pool, store, _directory) = isolated_store(&["2"]).await;
    seed_team_catalog(&pool).await;
    let paid_at = current_timestamp_string();
    let subscription_id = "membership-credit-base";
    let purchase = FulfillPaidMembershipPurchaseCommand {
        subject: AppMembershipSubject {
            tenant_id: TENANT,
            organization_id: ORGANIZATION.parse::<i64>().expect("numeric org"),
            user_id: OWNER_USER,
        },
        package_id: PACKAGE_EXTERNAL_ID,
        order_id: "credit-base-order".to_owned(),
        membership_id: subscription_id.to_owned(),
        order_no: "NO-CREDIT-BASE".to_owned(),
        request_no: "REQ-CREDIT-BASE".to_owned(),
        idempotency_key: "KEY-CREDIT-BASE".to_owned(),
        paid_at: paid_at.clone(),
        action: "purchase".to_owned(),
        seats: 8,
        organization_subject_id: Some(ORGANIZATION.to_owned()),
        paid_amount: 79_200,
        currency_code: "CNY".to_owned(),
        team_term: Some(MembershipTeamTermCapture {
            order_item_id: "credit-base-line".to_owned(),
            requested_at: paid_at.clone(),
            seat_unit_price_minor: 9900,
            currency_code: "CNY".to_owned(),
            seat_floor: 5,
            seat_ceiling: 20,
            seat_credit_monthly_amount: Some(2000),
            seat_credit_policy_version: Some("team-credit-v1".to_owned()),
            pricing_source: "order_catalog_capture".to_owned(),
        }),
        seat_expansion_quote: None,
    };
    store
        .fulfill_paid_purchase(purchase)
        .await
        .expect("activate monthly team term");

    let diagnostics: (i64, i64, i64, i64, Option<i32>, Option<String>) = sqlx::query_as(
        r#"
        SELECT
            (SELECT COUNT(*) FROM membership_team_credit_schedule WHERE tenant_id = $1 AND subscription_id = $2),
            (SELECT COUNT(*) FROM membership_team_credit_cycle WHERE tenant_id = $1 AND subscription_id = $2),
            (SELECT COUNT(*) FROM membership_team_term WHERE tenant_id = $1 AND subscription_id = $2),
            (SELECT COUNT(*) FROM membership_team_credit_posting WHERE tenant_id = $1 AND subscription_id = $2),
            (SELECT seat_credit_monthly_amount FROM membership_team_term WHERE tenant_id = $1 AND subscription_id = $2 LIMIT 1),
            (SELECT seat_credit_policy_version FROM membership_team_term WHERE tenant_id = $1 AND subscription_id = $2 LIMIT 1)
        "#,
    )
    .bind(TENANT.to_string())
    .bind(subscription_id)
    .fetch_one(&pool)
    .await
    .expect("team credit diagnostics");
    assert_eq!(
        diagnostics,
        (1, 1, 1, 1, Some(2000), Some("team-credit-v1".to_owned())),
        "activation must materialize one configured cycle and base posting"
    );
    let (cycle_key, cycle_start, cycle_end, seats_basis, rate, base_amount): (
        String,
        String,
        String,
        i64,
        i64,
        i64,
    ) = sqlx::query_as(
        r#"
        SELECT cycle_key,
               TO_CHAR(cycle_start AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
               TO_CHAR(cycle_end AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
               CAST(seats_basis AS BIGINT), CAST(monthly_rate_per_seat AS BIGINT),
               base_credit_amount
        FROM membership_team_credit_cycle
        WHERE tenant_id = $1 AND subscription_id = $2
        "#,
    )
    .bind(TENANT.to_string())
    .bind(subscription_id)
    .fetch_one(&pool)
    .await
    .expect("monthly team credit cycle");
    assert_eq!(seats_basis, 8);
    assert_eq!(rate, 2000);
    assert_eq!(base_amount, 16_000);
    let (posting_key, posting_ref, amount, status): (String, String, i64, String) = sqlx::query_as(
        r#"
            SELECT posting_key, posting_ref, amount, status
            FROM membership_team_credit_posting
            WHERE tenant_id = $1 AND subscription_id = $2
            "#,
    )
    .bind(TENANT.to_string())
    .bind(subscription_id)
    .fetch_one(&pool)
    .await
    .expect("monthly base posting");
    assert_eq!(amount, 16_000);
    assert_eq!(status, "pending");
    let legacy_points: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM membership_entitlement_grant
        WHERE tenant_id = $1 AND source_id = $2 AND benefit_id = 'benefit-daily-points'
        "#,
    )
    .bind(TENANT.to_string())
    .bind(subscription_id)
    .fetch_one(&pool)
    .await
    .expect("legacy team points");
    assert_eq!(
        legacy_points, 0,
        "new monthly policy must not double-credit"
    );

    let fake = FakeTeamCreditLotPort::new();
    *fake.fail_next.lock().expect("fake failure lock") = true;
    let first = process_due_team_credit_postings(&pool, &fake, &paid_at, 10)
        .await
        .expect("process posting failure");
    assert_eq!(first.postings_failed, 1);
    assert_eq!(first.postings_posted, 0);
    let failed: (String, i32, Option<String>) = sqlx::query_as(
        "SELECT status, attempts, last_error FROM membership_team_credit_posting WHERE posting_key = $1",
    )
    .bind(&posting_key)
    .fetch_one(&pool)
    .await
    .expect("failed posting state");
    assert_eq!(failed.0, "failed");
    assert_eq!(failed.1, 1);
    assert!(failed
        .2
        .unwrap_or_default()
        .contains("simulated team-credit"));

    let retry_at = (chrono::Utc::now() + chrono::Duration::minutes(10))
        .to_rfc3339_opts(chrono::SecondsFormat::Micros, true);
    let retried = process_due_team_credit_postings(&pool, &fake, &retry_at, 10)
        .await
        .expect("retry posting");
    assert_eq!(retried.postings_posted, 1);
    let receipt: (String, Option<String>, Option<String>, Option<String>) = sqlx::query_as(
        r#"
        SELECT status, account_lot_uuid, account_posting_uuid, account_ledger_entry_uuid
        FROM membership_team_credit_posting
        WHERE posting_key = $1
        "#,
    )
    .bind(&posting_key)
    .fetch_one(&pool)
    .await
    .expect("posted receipt");
    assert_eq!(receipt.0, "posted");
    assert!(receipt.1.is_some() && receipt.2.is_some() && receipt.3.is_some());
    {
        let grants = fake.grants.lock().expect("fake grants lock");
        assert_eq!(grants.len(), 1);
        assert_eq!(
            grants[0].source_id,
            format!("{subscription_id}:{cycle_key}"),
            "base and expansion share the source pool"
        );
        assert_eq!(grants[0].posting_ref, posting_ref);
        assert!(grants[0].cap_eligible);
        assert!(grants[0].expires_at.is_some());
    }

    let repeated = process_due_team_credit_postings(&pool, &fake, &retry_at, 10)
        .await
        .expect("posting replay check");
    assert_eq!(repeated.postings_posted, 0);
    assert_eq!(fake.grants.lock().expect("fake grants lock").len(), 1);

    let renewal_at = (chrono::Utc::now() + chrono::Duration::minutes(15))
        .to_rfc3339_opts(chrono::SecondsFormat::Micros, true);
    store
        .fulfill_paid_purchase(FulfillPaidMembershipPurchaseCommand {
            subject: AppMembershipSubject {
                tenant_id: TENANT,
                organization_id: ORGANIZATION.parse::<i64>().expect("numeric org"),
                user_id: OWNER_USER,
            },
            package_id: PACKAGE_EXTERNAL_ID,
            order_id: "credit-renewal-order".to_owned(),
            membership_id: subscription_id.to_owned(),
            order_no: "NO-CREDIT-RENEWAL".to_owned(),
            request_no: "REQ-CREDIT-RENEWAL".to_owned(),
            idempotency_key: "KEY-CREDIT-RENEWAL".to_owned(),
            paid_at: renewal_at.clone(),
            action: "renew".to_owned(),
            seats: 8,
            organization_subject_id: Some(ORGANIZATION.to_owned()),
            paid_amount: 79_200,
            currency_code: "CNY".to_owned(),
            team_term: Some(MembershipTeamTermCapture {
                order_item_id: "credit-renewal-line".to_owned(),
                requested_at: renewal_at.clone(),
                seat_unit_price_minor: 9900,
                currency_code: "CNY".to_owned(),
                seat_floor: 5,
                seat_ceiling: 20,
                seat_credit_monthly_amount: Some(2000),
                seat_credit_policy_version: Some("team-credit-v1".to_owned()),
                pricing_source: "order_catalog_capture".to_owned(),
            }),
            seat_expansion_quote: None,
        })
        .await
        .expect("renew monthly team term");
    let cycle_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_team_credit_cycle WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(TENANT.to_string())
    .bind(subscription_id)
    .fetch_one(&pool)
    .await
    .expect("cycle count after renewal");
    let posting_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_team_credit_posting WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(TENANT.to_string())
    .bind(subscription_id)
    .fetch_one(&pool)
    .await
    .expect("posting count after renewal");
    assert_eq!(cycle_count, 1);
    assert_eq!(posting_count, 1, "renewal never duplicates the base grant");

    let after_cycle = (parse_team_term_timestamp(&cycle_end).expect("cycle end")
        + chrono::Duration::seconds(1))
    .to_rfc3339_opts(chrono::SecondsFormat::Micros, true);
    let expiring = process_due_team_credit_postings(&pool, &fake, &after_cycle, 10)
        .await
        .expect("expire prior cycle credits");
    assert!(expiring.expired_lot_count >= 1);
    assert!(*fake.expire_calls.lock().expect("fake expiry lock") >= 1);
    assert!(cycle_start < cycle_end);
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn team_credit_cycle_materialization_does_not_backfill_missed_cycles() {
    let (pool, store, _directory) = isolated_store(&["2"]).await;
    seed_team_catalog(&pool).await;
    let paid_at = current_timestamp_string();
    store
        .fulfill_paid_purchase(FulfillPaidMembershipPurchaseCommand {
            subject: AppMembershipSubject {
                tenant_id: TENANT,
                organization_id: ORGANIZATION.parse::<i64>().expect("numeric org"),
                user_id: OWNER_USER,
            },
            package_id: PACKAGE_EXTERNAL_ID,
            order_id: "credit-backfill-order".to_owned(),
            membership_id: "membership-credit-backfill".to_owned(),
            order_no: "NO-CREDIT-BACKFILL".to_owned(),
            request_no: "REQ-CREDIT-BACKFILL".to_owned(),
            idempotency_key: "KEY-CREDIT-BACKFILL".to_owned(),
            paid_at: paid_at.clone(),
            action: "purchase".to_owned(),
            seats: 5,
            organization_subject_id: Some(ORGANIZATION.to_owned()),
            paid_amount: 49_500,
            currency_code: "CNY".to_owned(),
            team_term: Some(MembershipTeamTermCapture {
                order_item_id: "credit-backfill-line".to_owned(),
                requested_at: paid_at.clone(),
                seat_unit_price_minor: 9900,
                currency_code: "CNY".to_owned(),
                seat_floor: 5,
                seat_ceiling: 20,
                seat_credit_monthly_amount: Some(2000),
                seat_credit_policy_version: Some("team-credit-v1".to_owned()),
                pricing_source: "order_catalog_capture".to_owned(),
            }),
            seat_expansion_quote: None,
        })
        .await
        .expect("activate term for no-backfill test");
    let subscription_id = "membership-credit-backfill";
    sqlx::query(
        "UPDATE membership_team_credit_schedule SET anchor_at = NOW() - INTERVAL '3 months' WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(TENANT.to_string())
    .bind(subscription_id)
    .execute(&pool)
    .await
    .expect("age schedule anchor");
    sqlx::query(
        "DELETE FROM membership_team_credit_posting WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(TENANT.to_string())
    .bind(subscription_id)
    .execute(&pool)
    .await
    .expect("clear postings for scan test");
    sqlx::query(
        "DELETE FROM membership_team_credit_cycle WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(TENANT.to_string())
    .bind(subscription_id)
    .execute(&pool)
    .await
    .expect("clear cycles for scan test");
    sdkwork_membership_repository_sqlx::ensure_due_team_credit_cycles(
        &pool,
        &current_timestamp_string(),
    )
    .await
    .expect("materialize current cycle only");
    let cycles: (i64, i64) = sqlx::query_as(
        r#"
        SELECT COUNT(*),
               COUNT(*) FILTER (WHERE cycle_start > NOW() - INTERVAL '32 days')
        FROM membership_team_credit_cycle
        WHERE tenant_id = $1 AND subscription_id = $2
        "#,
    )
    .bind(TENANT.to_string())
    .bind(subscription_id)
    .fetch_one(&pool)
    .await
    .expect("count materialized cycles");
    assert_eq!(cycles.0, 1, "only the current cycle is materialized");
    assert_eq!(cycles.1, 1, "no historical cycles were backfilled");
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn real_account_token_bank_lot_port_receives_one_team_cycle_grant() {
    let (pool, store, _directory) = isolated_store(&["2"]).await;
    seed_team_catalog(&pool).await;
    sqlx::query(
        "UPDATE membership_package SET seat_credit_monthly_amount = 2000, seat_credit_policy_version = 'team-credit-v1' WHERE id = 'pkg-team-month'",
    )
    .execute(&pool)
    .await
    .expect("configure monthly policy for real account test");
    sqlx::raw_sql(include_str!(
        "../../../../sdkwork-account/database/ddl/baseline/postgres/0001_account_baseline.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply account baseline in isolated schema");
    let opened = store
        .grant_admin_team_subscription(grant_command("credit-real-port", 8, false))
        .await
        .expect("activate configured team term");
    let subscription_id = opened.subscription_id.clone();
    let now = current_timestamp_string();
    let account_store = PostgresCommerceAccountStore::new(pool.clone());
    let outcome = process_due_team_credit_postings(&pool, &account_store, &now, 10)
        .await
        .expect("grant team credits through account port");
    assert_eq!(outcome.postings_posted, 1);

    let lot: (String, i64, String, String, i64, i64, bool, bool, i64) = sqlx::query_as(
        r#"
        SELECT lot.owner_type, lot.owner_id, lot.source_type, lot.source_id,
               lot.granted_amount, lot.remaining_amount, lot.cap_eligible,
               lot.expires_at IS NOT NULL, CAST(account.available_amount AS BIGINT)
        FROM acct_token_bank_lot lot
        JOIN acct_account account ON account.id = lot.account_id
        WHERE lot.tenant_id = $1 AND lot.source_type = 'team_seat_credit'
        "#,
    )
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("real account token bank lot");
    assert_eq!(lot.0, "ORGANIZATION");
    assert_eq!(lot.1, ORGANIZATION.parse::<i64>().expect("numeric org"));
    assert_eq!(lot.2, "team_seat_credit");
    let cycle_key: String = sqlx::query_scalar(
        "SELECT cycle_key FROM membership_team_credit_cycle WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("team credit cycle key");
    assert_eq!(lot.3, format!("{subscription_id}:{cycle_key}"));
    assert_eq!((lot.4, lot.5), (16_000, 16_000));
    assert!(lot.6 && lot.7);
    assert_eq!(
        lot.8, 16_000,
        "the organization Token Bank balance reflects the lot"
    );

    let (status, lot_id, account_id): (String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT status, account_lot_id, account_id FROM membership_team_credit_posting WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("membership posted receipt");
    assert_eq!(status, "posted");
    let account_lot_uuid: String = sqlx::query_scalar(
        "SELECT uuid FROM acct_token_bank_lot WHERE tenant_id = $1 AND source_type = 'team_seat_credit'",
    )
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("account lot uuid");
    assert!(lot_id.is_some() && account_id.is_some());
    let local_uuid: String = sqlx::query_scalar(
        "SELECT COALESCE(account_lot_uuid, '') FROM membership_team_credit_posting WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("membership lot receipt uuid");
    assert_eq!(local_uuid, account_lot_uuid);

    let again = process_due_team_credit_postings(&pool, &account_store, &now, 10)
        .await
        .expect("idempotent posting replay");
    assert_eq!(again.postings_posted, 0);
    let lot_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM acct_token_bank_lot WHERE tenant_id = $1 AND source_type = 'team_seat_credit'",
    )
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("real lot count after replay");
    assert_eq!(lot_count, 1);

    sqlx::query(
        "UPDATE acct_token_bank_lot SET expires_at = NOW() - INTERVAL '1 second' WHERE tenant_id = $1 AND source_type = 'team_seat_credit'",
    )
    .bind(TENANT)
    .execute(&pool)
    .await
    .expect("make real token bank lot due for test expiry");
    sqlx::query(
        "UPDATE membership_team_credit_posting SET expires_at = NOW() - INTERVAL '1 second' WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .execute(&pool)
    .await
    .expect("make team credit posting due for expiry");
    let expired = process_due_team_credit_postings(&pool, &account_store, &now, 10)
        .await
        .expect("expire real team credit lot through account port");
    assert!(expired.expired_lot_count >= 1);
    let remaining: i64 = sqlx::query_scalar(
        "SELECT remaining_amount FROM acct_token_bank_lot WHERE tenant_id = $1 AND source_type = 'team_seat_credit'",
    )
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("remaining after real lot expiry");
    assert_eq!(remaining, 0);
    let expiry_marked: bool = sqlx::query_scalar(
        "SELECT expiry_processed_at IS NOT NULL FROM membership_team_credit_posting WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("local expiry processed marker");
    assert!(expiry_marked);
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn real_account_cap_reduces_only_unused_seat_credit_lot_and_leaves_paid_topup_untouched() {
    let (pool, store, _directory) = isolated_store(&["2"]).await;
    seed_team_catalog(&pool).await;
    sqlx::query(
        "UPDATE membership_package SET seat_credit_monthly_amount = 2000, seat_credit_policy_version = 'team-credit-v1' WHERE id = 'pkg-team-month'",
    )
    .execute(&pool)
    .await
    .expect("configure monthly credit policy");
    sqlx::raw_sql(include_str!(
        "../../../../sdkwork-account/database/ddl/baseline/postgres/0001_account_baseline.sql"
    ))
    .execute(&pool)
    .await
    .expect("apply account baseline in isolated schema");
    let opened = store
        .grant_admin_team_subscription(grant_command("real-cap-shrink", 8, false))
        .await
        .expect("activate configured team term");
    let subscription_id = opened.subscription_id.clone();
    let now = current_timestamp_string();
    let tenant_text = TENANT.to_string();
    let account_store = PostgresCommerceAccountStore::new(pool.clone());
    let issued = process_due_team_credit_postings(&pool, &account_store, &now, 10)
        .await
        .expect("grant base team credits through the real account port");
    assert_eq!(issued.postings_posted, 1);

    // A paid top-up is a different source. Even when its lot is cap-eligible,
    // the shrink cap must be scoped strictly to team_seat_credit source ids.
    let topup = GrantTokenBankLotCommand::new(
        &tenant_text,
        Some(ORGANIZATION),
        "",
        ORGANIZATION,
        CommerceMoney::new("7000").expect("top-up minor amount"),
        "paid_token_bank_topup",
        "topup:paid-order-1",
        "topup-posting-ref-1",
        None,
        "topup-transaction-1",
        "topup-request-1",
        "topup-idempotency-key-1",
    )
    .expect("build paid top-up grant")
    .with_cap_eligible(true)
    .with_account_subject("ORGANIZATION", "GENERAL");
    let topup_hash = CommerceRequestHash::new(&sdkwork_utils_rust::sha256_hash(
        b"paid topup request fixture",
    ))
    .expect("paid topup request hash");
    let topup_grant = account_store
        .grant_token_bank_lot(topup, topup_hash)
        .await
        .expect("grant a paid top-up lot into the same account");
    assert_eq!(topup_grant.lot.remaining_amount, "7000");

    let version: i64 =
        sqlx::query_scalar("SELECT version FROM membership_subscription WHERE id = $1")
            .bind(&subscription_id)
            .fetch_one(&pool)
            .await
            .expect("subscription version before shrink");
    let accepted_at = current_timestamp_string();
    let shrink = AppMembershipStore::shrink_team_subscription(
        &store,
        TeamSubscriptionShrinkCommand {
            scope: AppMembershipTeamScope {
                tenant_id: tenant_text.clone(),
                organization_id: ORGANIZATION.to_owned(),
                user_id: OPERATOR_USER.to_string(),
            },
            subscription_id: subscription_id.clone(),
            expected_version: version,
            target_seats: 5,
            idempotency_key: "real-cap-shrink-five".to_owned(),
            accepted_at: accepted_at.clone(),
            handling_ref: None,
            future_periods: Vec::new(),
        },
    )
    .await
    .expect("commit team shrink with pending cap");
    assert_eq!(shrink.target_seats, 5);
    assert!(shrink.credit_cap_posting_id.is_some());

    let capped = process_due_team_credit_postings(&pool, &account_store, &accepted_at, 10)
        .await
        .expect("apply team credit cap through the real account port");
    assert_eq!(capped.credit_caps_posted, 1);
    let cap: (i64, String, String) = sqlx::query_as(
        "SELECT target_remaining_amount, source_type, status FROM membership_team_credit_cap_posting WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(&tenant_text)
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("local cap posting");
    assert_eq!(cap.1, "team_seat_credit");
    assert_eq!(cap.2, "posted");
    assert!(
        cap.0 > 0 && cap.0 < 16_000,
        "target is below granted, so unused credits are capped"
    );

    let (granted, remaining): (i64, i64) = sqlx::query_as(
        "SELECT granted_amount, remaining_amount FROM acct_token_bank_lot WHERE tenant_id = $1 AND source_type = 'team_seat_credit' ORDER BY id LIMIT 1",
    )
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("seat credit lot after real cap");
    assert_eq!(
        remaining, cap.0,
        "only the unreserved seat-lot remainder is capped to the absolute target"
    );
    assert_eq!(
        granted, 16_000,
        "cap never rewrites the original grant or claws back already-used Credits"
    );

    let (topup_granted, topup_remaining): (i64, i64) = sqlx::query_as(
        "SELECT granted_amount, remaining_amount FROM acct_token_bank_lot WHERE tenant_id = $1 AND source_type = 'paid_token_bank_topup'",
    )
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("paid top-up lot after real cap");
    assert_eq!(
        (topup_granted, topup_remaining),
        (7_000, 7_000),
        "a paid top-up (even cap-eligible) is a different source and stays untouched"
    );
    let available: i64 = sqlx::query_scalar(
        "SELECT CAST(available_amount AS BIGINT) FROM acct_account WHERE tenant_id = $1 AND organization_id = $2 AND asset_code = 'token_bank'",
    )
    .bind(TENANT)
    .bind(ORGANIZATION.parse::<i64>().expect("numeric organization"))
    .fetch_one(&pool)
    .await
    .expect("account available after cap");
    assert_eq!(available, cap.0 + 7_000);

    let replay = process_due_team_credit_postings(&pool, &account_store, &accepted_at, 10)
        .await
        .expect("cap replay is a no-op");
    assert_eq!(replay.credit_caps_posted, 0);
    let (granted_again, remaining_again): (i64, i64) = sqlx::query_as(
        "SELECT granted_amount, remaining_amount FROM acct_token_bank_lot WHERE tenant_id = $1 AND source_type = 'team_seat_credit' ORDER BY id LIMIT 1",
    )
    .bind(TENANT)
    .fetch_one(&pool)
    .await
    .expect("seat credit lot after cap replay");
    assert_eq!((granted_again, remaining_again), (granted, remaining));
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn team_shrink_respects_occupied_suspended_floor_and_retries_only_the_credit_cap() {
    let (pool, store, _directory) = isolated_store(&["2", "3", "4", "5", "6", "7"]).await;
    seed_team_catalog(&pool).await;
    sqlx::query(
        "UPDATE membership_package SET seat_credit_monthly_amount = 2000, seat_credit_policy_version = 'team-credit-v1' WHERE id = 'pkg-team-month'",
    )
    .execute(&pool)
    .await
    .expect("configure monthly credit policy");
    let opened = store
        .grant_admin_team_subscription(grant_command("shrink-credit", 8, false))
        .await
        .expect("open configured team subscription");
    let subscription_id = opened.subscription_id.clone();
    assign(&pool, &store, "2").await;
    assign(&pool, &store, "3").await;
    sqlx::query(
        "UPDATE membership_seat_assignment SET state = 'suspended' WHERE subscription_id = $1 AND user_id = '3'",
    )
    .bind(&subscription_id)
    .execute(&pool)
    .await
    .expect("retain one suspended occupied seat");
    let fake = FakeTeamCreditLotPort::new();
    let opened_at = current_timestamp_string();
    let initial = process_due_team_credit_postings(&pool, &fake, &opened_at, 10)
        .await
        .expect("post base seat credits");
    assert_eq!(initial.postings_posted, 1);
    let version: i64 =
        sqlx::query_scalar("SELECT version FROM membership_subscription WHERE id = $1")
            .bind(&subscription_id)
            .fetch_one(&pool)
            .await
            .expect("subscription version");
    let scope = || AppMembershipTeamScope {
        tenant_id: TENANT.to_string(),
        organization_id: ORGANIZATION.to_owned(),
        user_id: OPERATOR_USER.to_string(),
    };
    let no_op = AppMembershipStore::shrink_team_subscription(
        &store,
        TeamSubscriptionShrinkCommand {
            scope: scope(),
            subscription_id: subscription_id.clone(),
            expected_version: version,
            target_seats: 8,
            idempotency_key: "shrink-no-op".to_owned(),
            accepted_at: current_timestamp_string(),
            handling_ref: None,
            future_periods: Vec::new(),
        },
    )
    .await
    .expect("equal target is an idempotent no-op");
    assert!(no_op.no_op);
    let no_op_state: (i64, i64) = sqlx::query_as(
        "SELECT CAST(version AS BIGINT), (SELECT COUNT(*) FROM membership_team_credit_cap_posting WHERE tenant_id = $2 AND subscription_id = $1) FROM membership_subscription WHERE id = $1",
    )
    .bind(&subscription_id)
    .bind(TENANT.to_string())
    .fetch_one(&pool)
    .await
    .expect("equal-target no-op leaves version and cap obligations unchanged");
    assert_eq!(no_op_state, (version, 0));
    let lower = AppMembershipStore::shrink_team_subscription(
        &store,
        TeamSubscriptionShrinkCommand {
            scope: scope(),
            subscription_id: subscription_id.clone(),
            expected_version: version,
            target_seats: 4,
            idempotency_key: "shrink-below-floor".to_owned(),
            accepted_at: current_timestamp_string(),
            handling_ref: None,
            future_periods: Vec::new(),
        },
    )
    .await
    .expect_err("below floor must reject");
    assert!(lower.message().contains("team_seat_shrink_below_floor"));
    let accepted_at = current_timestamp_string();
    let shrink = AppMembershipStore::shrink_team_subscription(
        &store,
        TeamSubscriptionShrinkCommand {
            scope: scope(),
            subscription_id: subscription_id.clone(),
            expected_version: version,
            target_seats: 5,
            idempotency_key: "shrink-five".to_owned(),
            accepted_at: accepted_at.clone(),
            handling_ref: None,
            future_periods: Vec::new(),
        },
    )
    .await
    .expect("shrink to term floor");
    assert_eq!(
        (
            shrink.floor_seats,
            shrink.target_seats,
            shrink.occupied_seats
        ),
        (5, 5, 2)
    );
    let replay = AppMembershipStore::shrink_team_subscription(
        &store,
        TeamSubscriptionShrinkCommand {
            scope: scope(),
            subscription_id: subscription_id.clone(),
            expected_version: version,
            target_seats: 5,
            idempotency_key: "shrink-five".to_owned(),
            accepted_at: current_timestamp_string(),
            handling_ref: None,
            future_periods: Vec::new(),
        },
    )
    .await
    .expect("shrink idempotency replay");
    assert!(replay.replayed && replay.version == shrink.version);
    let (seats_after, used_after): (i64, i64) = sqlx::query_as(
        "SELECT CAST(seats_purchased AS BIGINT), CAST(seats_used AS BIGINT) FROM membership_subscription WHERE id = $1",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("seats after shrink");
    assert_eq!((seats_after, used_after), (5, 2));
    let assignments: (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*) FILTER (WHERE state = 'active'), COUNT(*) FILTER (WHERE state = 'suspended') FROM membership_seat_assignment WHERE subscription_id = $1",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("seat allocations after shrink");
    assert_eq!(
        assignments,
        (1, 1),
        "shrink must never release or recycle seats"
    );
    let receipt_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_team_seat_shrink WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("shrink receipt count");
    assert_eq!(receipt_count, 1);

    // Read the cap target computed by the committed obligation and compare it
    // with the cycle math based on the stored receipt timestamp.
    let (cap_target, cap_source): (i64, String) = sqlx::query_as(
        "SELECT target_remaining_amount, source_id FROM membership_team_credit_cap_posting WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("team shrink credit cap obligation");
    let cycle_row: (String, String, chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>) =
        sqlx::query_as(
            "SELECT cycle_key, CAST(monthly_rate_per_seat AS TEXT), cycle_start, cycle_end FROM membership_team_credit_cycle WHERE tenant_id = $1 AND subscription_id = $2 LIMIT 1",
        )
        .bind(TENANT.to_string())
        .bind(&subscription_id)
        .fetch_one(&pool)
        .await
        .expect("credit cycle for cap math");
    let accepted = parse_team_term_timestamp(&accepted_at).expect("accepted timestamp");
    let remaining = (cycle_row.3 - accepted)
        .num_microseconds()
        .unwrap_or(0)
        .max(0);
    let total = (cycle_row.3 - cycle_row.2)
        .num_microseconds()
        .expect("cycle microseconds");
    let expected_cap = i64::try_from(
        (i128::from(5) * i128::from(2000) * i128::from(remaining)) / i128::from(total),
    )
    .expect("expected cap fits i64");
    assert_eq!(cap_target, expected_cap);
    assert_eq!(cap_source, format!("{subscription_id}:{}", cycle_row.0));

    *fake.fail_next_cap.lock().expect("fake cap failure lock") = true;
    let failed_cap = process_due_team_credit_postings(&pool, &fake, &accepted_at, 10)
        .await
        .expect("first cap attempt");
    assert_eq!(failed_cap.credit_caps_failed, 1);
    let cap_state: (String, i32) = sqlx::query_as(
        "SELECT status, attempts FROM membership_team_credit_cap_posting WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("failed cap is durable");
    assert_eq!(cap_state, ("failed".to_owned(), 1));
    let seats_still: i64 = sqlx::query_scalar(
        "SELECT CAST(seats_purchased AS BIGINT) FROM membership_subscription WHERE id = $1",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("seats after failed cap");
    assert_eq!(
        seats_still, 5,
        "cap failure never reverses a committed shrink"
    );

    let retry_at = (chrono::Utc::now() + chrono::Duration::minutes(10))
        .to_rfc3339_opts(chrono::SecondsFormat::Micros, true);
    let retried = process_due_team_credit_postings(&pool, &fake, &retry_at, 10)
        .await
        .expect("retry team credit cap");
    assert_eq!(retried.credit_caps_posted, 1);
    {
        let caps = fake.caps.lock().expect("fake caps lock");
        assert_eq!(
            caps.len(),
            1,
            "the simulated failure is rejected before the port records a command; only the retry is accepted"
        );
        assert!(caps.iter().all(|cap| cap.source_type == "team_seat_credit"));
        assert!(caps
            .iter()
            .all(|cap| cap.target_remaining_amount.as_str() == cap_target.to_string()));
    }
    let retried_again = process_due_team_credit_postings(&pool, &fake, &retry_at, 10)
        .await
        .expect("cap posting replay is a no-op");
    assert_eq!(retried_again.credit_caps_posted, 0);
    assert_eq!(fake.caps.lock().expect("fake caps lock").len(), 1);
    let receipt: (String, Option<String>) = sqlx::query_as(
        "SELECT status, account_receipt_json::TEXT FROM membership_team_credit_cap_posting WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("cap receipt");
    assert_eq!(receipt.0, "posted");
    assert!(receipt
        .1
        .unwrap_or_default()
        .contains("targetRemainingAmount"));

    // The shrink and assignment paths share the same subscription advisory
    // lock key. After the committed shrink, capacity enforcement must use the
    // new seats_purchased (5) and never recycle existing allocations.
    assign(&pool, &store, "4").await;
    assign(&pool, &store, "5").await;
    assign(&pool, &store, "6").await;
    let exhausted = store
        .assign_team_seat(AssignTeamSeatCommand {
            scope: team_scope(),
            target_user_id: "7".to_owned(),
            requested_at: "2026-02-01T00:00:00Z".to_owned(),
        })
        .await
        .expect_err("the sixth occupied seat must not be assignable to a five-seat pool");
    assert!(exhausted.message().contains("seat_capacity_exceeded"));

    // Extend only the paid coverage evidence to the next anchored cycle. The
    // next monthly cycle must use the shrunk 5-seat basis, not the old 8 seats.
    let extended_expiry = cycle_row.3 + chrono::Duration::days(40);
    sqlx::query("UPDATE membership_subscription SET expires_at = $2 WHERE id = $1")
        .bind(&subscription_id)
        .bind(extended_expiry)
        .execute(&pool)
        .await
        .expect("extend subscription for next cycle test");
    sqlx::query(
        "UPDATE membership_period SET ends_at = $2 WHERE tenant_id = $3 AND subscription_id = $1 AND id = (SELECT current_period_id FROM membership_subscription WHERE id = $1 AND tenant_id = $3)",
    )
    .bind(&subscription_id)
    .bind(extended_expiry)
    .bind(TENANT.to_string())
    .execute(&pool)
    .await
    .expect("extend current paid period for next cycle test");
    let next_cycle_at = (cycle_row.3 + chrono::Duration::seconds(1))
        .to_rfc3339_opts(chrono::SecondsFormat::Micros, true);
    ensure_due_team_credit_cycles(&pool, &next_cycle_at)
        .await
        .expect("ensure next anchored cycle");
    let next_cycle: (String, i64, i64) = sqlx::query_as(
        r#"
        SELECT cycle_key, CAST(seats_basis AS BIGINT), base_credit_amount
        FROM membership_team_credit_cycle
        WHERE tenant_id = $1 AND subscription_id = $2
          AND cycle_start = $3::TIMESTAMPTZ
        "#,
    )
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .bind(cycle_row.3)
    .fetch_one(&pool)
    .await
    .expect("next cycle materialized from shrunk seats");
    assert_eq!(
        (next_cycle.1, next_cycle.2),
        (5, 10_000),
        "new future cycle uses target seats 5 * frozen monthly rate 2000"
    );
    let next_base: i64 = sqlx::query_scalar(
        "SELECT amount FROM membership_team_credit_posting WHERE tenant_id = $1 AND subscription_id = $2 AND cycle_key = $3 AND kind = 'monthly_base'",
    )
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .bind(&next_cycle.0)
    .fetch_one(&pool)
    .await
    .expect("next cycle monthly base posting");
    assert_eq!(next_base, 10_000);

    sqlx::query(
        r#"
        INSERT INTO membership_period
            (id, tenant_id, organization_id, category, period_no, subscription_id,
             subject_type, subject_id, plan_id, starts_at, ends_at, status,
             source_order_id, created_at, updated_at)
        SELECT 'shrink-future-period', ms.tenant_id, ms.organization_id, ms.category,
               'shrink-future-period', ms.id, ms.subject_type, ms.subject_id, ms.plan_id,
               ms.expires_at + INTERVAL '1 day', ms.expires_at + INTERVAL '31 days',
               'pending_activation', ms.source_order_id, NOW(), NOW()
        FROM membership_subscription ms
        WHERE ms.id = $1
        "#,
    )
    .bind(&subscription_id)
    .execute(&pool)
    .await
    .expect("create a pending future paid period");
    let version_now: i64 =
        sqlx::query_scalar("SELECT version FROM membership_subscription WHERE id = $1")
            .bind(&subscription_id)
            .fetch_one(&pool)
            .await
            .expect("current version after post-shrink assignments");
    let future = AppMembershipStore::shrink_team_subscription(
        &store,
        TeamSubscriptionShrinkCommand {
            scope: scope(),
            subscription_id: subscription_id.clone(),
            expected_version: version_now,
            target_seats: 5,
            idempotency_key: "shrink-while-future-period".to_owned(),
            accepted_at: current_timestamp_string(),
            handling_ref: Some("order-shrink-future-handling".to_owned()),
            future_periods: vec![TeamSubscriptionShrinkFuturePeriod {
                period_id: "shrink-future-period".to_owned(),
                source_order_id: sqlx::query_scalar::<_, String>(
                    "SELECT source_order_id FROM membership_subscription WHERE id = $1",
                )
                .bind(&subscription_id)
                .fetch_one(&pool)
                .await
                .expect("subscription source order"),
                target_seats: 5,
            }],
        },
    )
    .await
    .expect("an equal-target request is a no-op even when a future period exists");
    assert!(future.no_op);
    assert!(
        future.future_periods.is_empty(),
        "a no-op must not claim to have handled future paid periods"
    );
    assert!(future.handling_ref.is_none());
    let handled_future_rows: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_team_seat_shrink_period WHERE tenant_id = $1 AND subscription_id = $2",
    )
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("no future handling rows for a no-op");
    assert_eq!(handled_future_rows, 0);
    let final_version: i64 =
        sqlx::query_scalar("SELECT version FROM membership_subscription WHERE id = $1")
            .bind(&subscription_id)
            .fetch_one(&pool)
            .await
            .expect("version unchanged by rejected future-period shrink");
    assert_eq!(final_version, version_now);
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn shrink_confirms_and_records_future_paid_period_handling_with_idempotent_receipt() {
    let (pool, store, _directory) = isolated_store(&["2"]).await;
    seed_team_catalog(&pool).await;
    let opened = store
        .grant_admin_team_subscription(grant_command("future-handling-open", 8, false))
        .await
        .expect("activate a paid team term");
    let subscription_id = opened.subscription_id.clone();
    let (expires_at, current_period_id): (chrono::DateTime<chrono::Utc>, String) = sqlx::query_as(
        "SELECT expires_at, current_period_id FROM membership_subscription WHERE id = $1 AND tenant_id = $2",
    )
    .bind(&subscription_id)
    .bind(TENANT.to_string())
    .fetch_one(&pool)
    .await
    .expect("load current team subscription");
    let future_period_id = format!("{current_period_id}-future-handling");
    let future_start = expires_at;
    let future_end = future_start + chrono::Duration::days(30);
    let renewal_order = "future-handling-renewal-order";
    sqlx::query("UPDATE membership_subscription SET expires_at = $2 WHERE id = $1")
        .bind(&subscription_id)
        .bind(future_end)
        .execute(&pool)
        .await
        .expect("extend the subscription through the future paid period");
    sqlx::query(
        r#"
        INSERT INTO membership_period
            (id, tenant_id, organization_id, category, period_no, subscription_id,
             subject_type, subject_id, plan_id, starts_at, ends_at, status,
             source_order_id, created_at, updated_at)
        SELECT $1, ms.tenant_id, ms.organization_id, ms.category, $1, ms.id,
               ms.subject_type, ms.subject_id, ms.plan_id, $2, $3, 'pending_activation',
               $4, NOW(), NOW()
        FROM membership_subscription ms
        WHERE ms.id = $5
        "#,
    )
    .bind(&future_period_id)
    .bind(future_start)
    .bind(future_end)
    .bind(renewal_order)
    .bind(&subscription_id)
    .execute(&pool)
    .await
    .expect("seed the paid future renewal period");
    sqlx::query(
        r#"
        INSERT INTO membership_team_term
            (id, uuid, tenant_id, organization_id, subscription_id, period_id,
             source_order_id, source_order_line_id, source_requested_at,
             seat_unit_price_minor, currency_code, seat_floor, seat_ceiling,
             pricing_source, captured_at, version, created_at)
        SELECT $1, $2, ms.tenant_id, ms.organization_id, ms.id, $3,
               $4, $5, $6, 9900, 'CNY', 5, 20,
               'test_snapshot', $6, 1, NOW()
        FROM membership_subscription ms
        WHERE ms.id = $7
        "#,
    )
    .bind(format!("term-{future_period_id}"))
    .bind("future-term-uuid-1")
    .bind(&future_period_id)
    .bind(renewal_order)
    .bind("future-handling-renewal-line")
    .bind(future_start)
    .bind(&subscription_id)
    .execute(&pool)
    .await
    .expect("seed the frozen future team term");
    let version: i64 =
        sqlx::query_scalar("SELECT version FROM membership_subscription WHERE id = $1")
            .bind(&subscription_id)
            .fetch_one(&pool)
            .await
            .expect("subscription version before shrink");

    let without_plan = AppMembershipStore::shrink_team_subscription(
        &store,
        TeamSubscriptionShrinkCommand {
            scope: team_scope(),
            subscription_id: subscription_id.clone(),
            expected_version: version,
            target_seats: 6,
            idempotency_key: "future-handling-missing-plan".to_owned(),
            accepted_at: current_timestamp_string(),
            handling_ref: None,
            future_periods: Vec::new(),
        },
    )
    .await
    .expect_err("a shrink spanning future paid periods must confirm every period");
    assert!(
        without_plan
            .message()
            .contains("team_seat_shrink_future_periods_mismatch"),
        "unexpected missing-plan error: {without_plan:?}"
    );
    let unchanged: (i64, i64) = sqlx::query_as(
        "SELECT CAST(seats_purchased AS BIGINT), CAST(version AS BIGINT) FROM membership_subscription WHERE id = $1",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("subscription unchanged by rejected plan");
    assert_eq!(unchanged, (8, version));

    let handling_ref = "order-frozen-shrink-handling-1";
    let planned = vec![TeamSubscriptionShrinkFuturePeriod {
        period_id: future_period_id.clone(),
        source_order_id: renewal_order.to_owned(),
        target_seats: 6,
    }];
    let shrunk = AppMembershipStore::shrink_team_subscription(
        &store,
        TeamSubscriptionShrinkCommand {
            scope: team_scope(),
            subscription_id: subscription_id.clone(),
            expected_version: version,
            target_seats: 6,
            idempotency_key: "future-handling-confirmed".to_owned(),
            accepted_at: current_timestamp_string(),
            handling_ref: Some(handling_ref.to_owned()),
            future_periods: planned.clone(),
        },
    )
    .await
    .expect("commit shrink with confirmed future period handling");
    assert_eq!(shrunk.previous_seats, 8);
    assert_eq!(shrunk.target_seats, 6);
    assert_eq!(shrunk.version, version + 1);
    assert_eq!(shrunk.handling_ref.as_deref(), Some(handling_ref));
    assert_eq!(shrunk.future_periods, planned);
    let shrink_id = shrunk.shrink_id.clone().expect("shrink receipt id");
    let handled: (String, String, i32, i32, String) = sqlx::query_as(
        r#"
        SELECT period_id, source_order_id, previous_seats, target_seats, handling_ref
        FROM membership_team_seat_shrink_period
        WHERE tenant_id = $1 AND shrink_id = $2
        "#,
    )
    .bind(TENANT.to_string())
    .bind(&shrink_id)
    .fetch_one(&pool)
    .await
    .expect("immutable future period handling row");
    assert_eq!(
        handled,
        (
            future_period_id.clone(),
            renewal_order.to_owned(),
            8,
            6,
            handling_ref.to_owned(),
        )
    );
    let seats_after: i64 = sqlx::query_scalar(
        "SELECT CAST(seats_purchased AS BIGINT) FROM membership_subscription WHERE id = $1",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("subscription capacity after shrink");
    assert_eq!(seats_after, 6);
    let replay = AppMembershipStore::shrink_team_subscription(
        &store,
        TeamSubscriptionShrinkCommand {
            scope: team_scope(),
            subscription_id: subscription_id.clone(),
            expected_version: version,
            target_seats: 6,
            idempotency_key: "future-handling-confirmed".to_owned(),
            accepted_at: current_timestamp_string(),
            handling_ref: Some(handling_ref.to_owned()),
            future_periods: planned.clone(),
        },
    )
    .await
    .expect("idempotent receipt replay");
    assert!(replay.replayed);
    assert_eq!(replay.future_periods, planned);
    assert_eq!(replay.handling_ref.as_deref(), Some(handling_ref));
    let row_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_team_seat_shrink_period WHERE tenant_id = $1 AND shrink_id = $2",
    )
    .bind(TENANT.to_string())
    .bind(&shrink_id)
    .fetch_one(&pool)
    .await
    .expect("no duplicate future handling rows on replay");
    assert_eq!(row_count, 1);
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn renewal_closes_suspended_grant_when_member_left_department() {
    let _expiry_guard = EXPIRY_SERIAL.lock().await;
    let (pool, store, directory) = isolated_store(&["2", "3"]).await;
    directory.set_department_members(&[("2", "dept-root"), ("3", "dept-root")]);
    seed_team_catalog(&pool).await;
    let opened = store
        .grant_admin_team_subscription(grant_command("open-dept", 8, false))
        .await
        .expect("open team subscription");
    let subscription_id = opened.subscription_id.clone();
    store
        .create_team_seat_policy(CreateTeamSeatPolicyCommand {
            scope: team_scope(),
            department_id: "dept-root".to_owned(),
            allocation_type: "auto".to_owned(),
            requested_at: current_timestamp_string(),
        })
        .await
        .expect("create auto department policy");
    assert_eq!(2, count_seats(&pool, &subscription_id, "active").await);

    // Member 2 is still an active organization member, but has been moved out
    // of the policy department. Member 3 remains covered.
    directory.set_department_members(&[("3", "dept-root")]);
    expire_now(&pool, &subscription_id).await;
    store
        .expire_due_memberships()
        .await
        .expect("final expiry sweep");
    assert_eq!(2, count_seats(&pool, &subscription_id, "suspended").await);

    let restored = store
        .grant_admin_team_subscription(grant_command("restore-dept", 8, true))
        .await
        .expect("renew team subscription");
    assert_eq!(subscription_id, restored.subscription_id);
    let member2: (String, Option<String>) = sqlx::query_as(
        "SELECT state, revoked_reason FROM membership_seat_assignment
          WHERE subscription_id = $1 AND user_id = '2'",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load member 2 suspended seat");
    assert_eq!("revoked", member2.0, "lost department source closes the grant");
    assert_eq!(Some("renewal_source_lost".to_owned()), member2.1);
    let member3: String = sqlx::query_scalar(
        "SELECT state FROM membership_seat_assignment
          WHERE subscription_id = $1 AND user_id = '3'",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("load member 3 suspended seat");
    assert_eq!("active", member3, "covered member is restored");
    assert_eq!(1, restored.seats_used);
    assert_eq!(1, count_seats(&pool, &subscription_id, "active").await);
    assert_eq!(0, count_seats(&pool, &subscription_id, "suspended").await);
    let introduced: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM membership_seat_assignment
          WHERE subscription_id = $1 AND user_id NOT IN ('2', '3')",
    )
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("count renewal-created seats");
    assert_eq!(0, introduced, "renewal must not allocate a new seat");
}

#[tokio::test]
#[ignore = "requires SDKWORK_DATABASE_TEST_POSTGRES_URL"]
async fn shrink_uses_the_covering_period_before_lifecycle_promotion() {
    let (pool, store, _directory) = isolated_store(&["2"]).await;
    seed_team_catalog(&pool).await;
    let opened = store
        .grant_admin_team_subscription(grant_command("boundary-shrink-open", 8, false))
        .await
        .expect("open the team subscription");
    let subscription_id = opened.subscription_id.clone();
    store
        .grant_admin_team_subscription(grant_command("boundary-shrink-renew", 8, true))
        .await
        .expect("renew into a future period");
    let periods: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, status
         FROM membership_period
         WHERE tenant_id = $1 AND subscription_id = $2
         ORDER BY starts_at ASC, id ASC",
    )
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .fetch_all(&pool)
    .await
    .expect("load the two renewal periods");
    assert_eq!(periods.len(), 2);
    let live_period = periods[0].0.clone();
    let next_period = periods[1].0.clone();
    let accepted_at = current_timestamp_string();
    // Simulate the renewal boundary before the lifecycle sweep runs: the new
    // period covers `accepted_at`, while the pointer still names the old one.
    sqlx::query(
        "UPDATE membership_period
         SET starts_at = CAST($1 AS TIMESTAMPTZ) - INTERVAL '30 days',
             ends_at = CAST($1 AS TIMESTAMPTZ) - INTERVAL '1 hour'
         WHERE tenant_id = $2 AND subscription_id = $3 AND id = $4",
    )
    .bind(&accepted_at)
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .bind(&live_period)
    .execute(&pool)
    .await
    .expect("move the old period behind the boundary");
    sqlx::query(
        "UPDATE membership_period
         SET starts_at = CAST($1 AS TIMESTAMPTZ) - INTERVAL '1 hour',
             ends_at = CAST($1 AS TIMESTAMPTZ) + INTERVAL '29 days'
         WHERE tenant_id = $2 AND subscription_id = $3 AND id = $4",
    )
    .bind(&accepted_at)
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .bind(&next_period)
    .execute(&pool)
    .await
    .expect("move the next period across the boundary");
    sqlx::query(
        "UPDATE membership_subscription
         SET expires_at = CAST($1 AS TIMESTAMPTZ) + INTERVAL '29 days',
             version = version + 1
         WHERE tenant_id = $2 AND id = $3",
    )
    .bind(&accepted_at)
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .execute(&pool)
    .await
    .expect("extend the subscription through the next period");
    let pointer: String = sqlx::query_scalar(
        "SELECT current_period_id FROM membership_subscription
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("read the not-yet-promoted pointer");
    assert_eq!(pointer, live_period);
    let version: i64 = sqlx::query_scalar(
        "SELECT version FROM membership_subscription
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(TENANT.to_string())
    .bind(&subscription_id)
    .fetch_one(&pool)
    .await
    .expect("read the version at the boundary");

    let shrunk = AppMembershipStore::shrink_team_subscription(
        &store,
        TeamSubscriptionShrinkCommand {
            scope: team_scope(),
            subscription_id: subscription_id.clone(),
            expected_version: version,
            target_seats: 5,
            idempotency_key: "boundary-shrink".to_owned(),
            accepted_at: accepted_at.clone(),
            handling_ref: None,
            future_periods: Vec::new(),
        },
    )
    .await
    .expect("shrink must resolve the period covering accepted_at, not the stale pointer");
    assert_eq!(shrunk.target_seats, 5);
    let shrink_id = shrunk.shrink_id.expect("committed shrink receipt");
    let receipt_period: String = sqlx::query_scalar(
        "SELECT period_id FROM membership_team_seat_shrink
         WHERE tenant_id = $1 AND id = $2",
    )
    .bind(TENANT.to_string())
    .bind(&shrink_id)
    .fetch_one(&pool)
    .await
    .expect("load the shrink receipt period");
    assert_eq!(receipt_period, next_period);
}
