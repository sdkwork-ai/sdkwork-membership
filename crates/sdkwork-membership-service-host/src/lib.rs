use sdkwork_database_sqlx::DatabasePool;
use sdkwork_account_repository_sqlx::PostgresCommerceAccountStore;
use sdkwork_account_repository_sqlx::PostgresBillingPolicyStore;
use sdkwork_membership_database_host::{
    bootstrap_membership_database_from_env, bootstrap_membership_database_host_with_pool,
    MembershipDatabaseHost,
};
use sdkwork_membership_repository_sqlx::{
    process_due_team_credit_postings, shared::current_timestamp_string,
    AccountEnterpriseServiceAvailability, AppMembershipStore, PostgresCommerceMembershipStore,
};
use std::sync::{Arc, Once};

pub struct MembershipServiceHost {
    database: MembershipDatabaseHost,
}

impl MembershipServiceHost {
    pub async fn new() -> Result<Self, String> {
        Self::from_env().await
    }

    pub async fn from_env() -> Result<Self, String> {
        let database = bootstrap_membership_database_from_env().await?;
        Ok(Self { database })
    }

    pub async fn from_pool(pool: &DatabasePool) -> Result<Self, String> {
        let database = bootstrap_membership_database_host_with_pool(pool).await?;
        Ok(Self { database })
    }

    pub fn database_pool(&self) -> &DatabasePool {
        self.database.pool()
    }

    pub fn postgres_pool(&self) -> &sqlx::PgPool {
        self.database.postgres_pool()
    }

    pub fn database_module(&self) -> std::sync::Arc<sdkwork_database_spi::DefaultDatabaseModule> {
        self.database.module()
    }

    /// Build the PostgreSQL membership store with the account-owned enterprise
    /// service availability gate wired.
    ///
    /// New seat occupancy is refused when the account domain reports no usable
    /// Token Bank Credits and no explicit BYOK policy. The adapter reads the
    /// account-owned availability API on the shared pool; membership never
    /// queries `acct_*` tables itself.
    pub fn membership_store(&self) -> PostgresCommerceMembershipStore {
        membership_store_with_account_availability(self.postgres_pool().clone())
    }

    /// 会员订阅生命周期 worker：定期扫描到期订阅并执行过期处理。
    /// advisory lock 防多实例并发；Once 防同一进程重复 spawn。
    #[allow(irrefutable_let_patterns)]
    pub fn spawn_membership_lifecycle_worker(&self) {
        // 服务端权威持久化仅支持 PostgreSQL（DATABASE_SPEC：authoritative-server）；
        // 在联合工作区（如 cloudrouter）中 Sqlite 变体仍可能因 client-local feature 存在，故保留守卫。
        let DatabasePool::Postgres(pool, _) = self.database_pool() else {
            tracing::warn!("membership lifecycle worker requires a PostgreSQL pool; skipped");
            return;
        };
        let pool = pool.clone();
        let interval_seconds = std::env::var("MEMBERSHIP_LIFECYCLE_SWEEP_INTERVAL_SECONDS")
            .ok()
            .and_then(|value| value.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_LIFECYCLE_SWEEP_INTERVAL_SECONDS);
        static SPAWNED: Once = Once::new();
        SPAWNED.call_once(|| {
            tracing::info!(interval_seconds, "spawning membership lifecycle worker");
            tokio::spawn(async move {
                let store = membership_store_with_account_availability(pool.clone());
                let account_port = PostgresCommerceAccountStore::new(pool.clone());
                loop {
                    if let Err(error) = store.expire_due_memberships().await {
                        tracing::warn!(
                            error = error.message(),
                            "membership lifecycle sweep failed"
                        );
                    }
                    match process_due_team_credit_postings(
                        &pool,
                        &account_port,
                        &current_timestamp_string(),
                        100,
                    )
                    .await
                    {
                        Ok(outcome)
                            if outcome.postings_claimed > 0
                                || outcome.expired_lot_count > 0 =>
                        {
                            tracing::info!(
                                claimed = outcome.postings_claimed,
                                posted = outcome.postings_posted,
                                replayed = outcome.postings_replayed,
                                failed = outcome.postings_failed,
                                expired_lot_count = outcome.expired_lot_count,
                                "membership team-credit issuance sweep completed"
                            );
                        }
                        Ok(_) => {}
                        Err(error) => {
                            tracing::warn!(
                                error = error.message(),
                                "membership team-credit issuance sweep failed"
                            );
                        }
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(interval_seconds)).await;
                }
            });
        });
        // The team-seat sweep is an independent loop: a slow or failing seat
        // reconciliation must not delay expiry/credit processing, and vice
        // versa. It has its own process-wide Once guard.
        self.spawn_team_seat_reconcile_worker();
    }

    /// 商业团队席位系统对账 worker：周期性对存在激活部门策略的 active/grace
    /// 团队订阅复用现有 reconcile 算法（IAM directory 快照、逐订阅 advisory
    /// lock、幂等）。它不经过任何端用户授权，也不会为没有激活部门策略的订阅
    /// 改动席位；过期/取消的池不会被重新激活。
    ///
    /// 独立 tokio 任务运行，失败只记录脱敏上下文（稳定错误类型 + 租户/组织/
    /// 订阅标识，不含写入错误文本、成员姓名或邮箱），不停止生命周期和团队
    /// 额度发放扫描。
    #[allow(irrefutable_let_patterns)]
    pub fn spawn_team_seat_reconcile_worker(&self) {
        let DatabasePool::Postgres(pool, _) = self.database_pool() else {
            tracing::warn!(
                "membership team seat reconcile worker requires a PostgreSQL pool; skipped"
            );
            return;
        };
        let pool = pool.clone();
        let interval_seconds = team_seat_reconcile_interval_seconds(
            std::env::var("MEMBERSHIP_TEAM_SEAT_RECONCILE_INTERVAL_SECONDS")
                .ok()
                .as_deref(),
        );
        static SPAWNED: Once = Once::new();
        SPAWNED.call_once(|| {
            tracing::info!(interval_seconds, "spawning membership team seat reconcile worker");
            tokio::spawn(async move {
                let store = membership_store_with_account_availability(pool);
                loop {
                    match store.reconcile_system_team_seats().await {
                        Ok(outcome) => {
                            if outcome.subscriptions_failed > 0 {
                                for failure in outcome.failures.iter() {
                                    tracing::warn!(
                                        tenant_id = %failure.tenant_id,
                                        organization_id = %failure.organization_id,
                                        subscription_id = %failure.subscription_id,
                                        error_code = failure.error_code,
                                        "membership team seat reconciliation failed for one subscription"
                                    );
                                }
                                tracing::warn!(
                                    scanned = outcome.subscriptions_scanned,
                                    reconciled = outcome.subscriptions_reconciled,
                                    skipped = outcome.subscriptions_skipped,
                                    failed = outcome.subscriptions_failed,
                                    recorded_failures = outcome.failures.len(),
                                    "membership team seat reconciliation sweep completed with failures"
                                );
                            } else if outcome.grants_created > 0
                                || outcome.grants_revoked > 0
                                || outcome.claims_added > 0
                                || outcome.claims_closed > 0
                            {
                                tracing::info!(
                                    scanned = outcome.subscriptions_scanned,
                                    reconciled = outcome.subscriptions_reconciled,
                                    skipped = outcome.subscriptions_skipped,
                                    grants_created = outcome.grants_created,
                                    grants_revoked = outcome.grants_revoked,
                                    claims_added = outcome.claims_added,
                                    claims_closed = outcome.claims_closed,
                                    "membership team seat reconciliation sweep completed"
                                );
                            }
                        }
                        Err(error) => {
                            // `error.code()` is a stable kind only; raw storage
                            // error text is never put in lifecycle logs.
                            tracing::warn!(
                                error_code = error.code(),
                                "membership team seat reconciliation sweep failed"
                            );
                        }
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(interval_seconds)).await;
                }
            });
        });
    }
}

/// Compose the membership store with the real account-owned availability
/// adapter and Token Bank lot port over the same PostgreSQL pool.
///
/// The lot port lets an operator team-subscription grant settle its first
/// monthly team-Credit obligation before the grant returns, so the next seat
/// allocation finds usable Credits instead of waiting for the lifecycle sweep.
fn membership_store_with_account_availability(
    pool: sqlx::PgPool,
) -> PostgresCommerceMembershipStore {
    let availability = AccountEnterpriseServiceAvailability::new(Arc::new(
        PostgresBillingPolicyStore::new(pool.clone()),
    ));
    let team_credit_lot_port = Arc::new(PostgresCommerceAccountStore::new(pool.clone()));
    PostgresCommerceMembershipStore::new(pool)
        .with_enterprise_service_availability(Arc::new(availability))
        .with_team_credit_lot_port(team_credit_lot_port)
}

/// 会员订阅生命周期扫描默认间隔（秒）：300（5 分钟）。
const DEFAULT_LIFECYCLE_SWEEP_INTERVAL_SECONDS: u64 = 300;

/// 商业团队席位系统对账默认间隔（秒）：30（PRD p95 撤销 <= 1 分钟）。
const DEFAULT_TEAM_SEAT_RECONCILE_INTERVAL_SECONDS: u64 = 30;

/// Parse the worker interval from an optional environment value. A missing,
/// malformed or non-positive value falls back to the default so the loop can
/// never busy-spin.
fn team_seat_reconcile_interval_seconds(raw: Option<&str>) -> u64 {
    raw.and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|seconds| *seconds > 0)
        .unwrap_or(DEFAULT_TEAM_SEAT_RECONCILE_INTERVAL_SECONDS)
}

#[cfg(test)]
mod tests {
    use super::{
        team_seat_reconcile_interval_seconds, DEFAULT_TEAM_SEAT_RECONCILE_INTERVAL_SECONDS,
    };

    #[test]
    fn team_seat_reconcile_interval_defaults_to_30_seconds_and_accepts_positive_override() {
        assert_eq!(DEFAULT_TEAM_SEAT_RECONCILE_INTERVAL_SECONDS, 30);
        assert!(
            DEFAULT_TEAM_SEAT_RECONCILE_INTERVAL_SECONDS <= 60,
            "the default seat reconciliation interval must satisfy the PRD p95 <= 1 minute"
        );
        assert_eq!(team_seat_reconcile_interval_seconds(None), 30);
        assert_eq!(team_seat_reconcile_interval_seconds(Some("15")), 15);
        assert_eq!(team_seat_reconcile_interval_seconds(Some(" 45 ")), 45);
        assert_eq!(team_seat_reconcile_interval_seconds(Some("0")), 30);
        assert_eq!(
            team_seat_reconcile_interval_seconds(Some("not-a-number")),
            30
        );
    }
}
