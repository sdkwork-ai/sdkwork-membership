-- sdkwork:migration
-- id: 0028_membership_team_binding_scope_index
-- engine: postgres
-- module: membership
-- purpose: Serve the reverse organization-scope lookup used by the trusted
--   team-seat LOGIN trigger. That lookup has to project stored raw IAM
--   organization subjects through the numeric scope hash in Rust, so SQL only
--   filters tenant + organization-bound team subscriptions. A covering partial
--   expression index keeps the tenant scan index-only and ordered, instead of
--   reading every team subscription heap row on each cache-miss admission.
-- reversible: true
-- rollback: down-migration
-- transactional: false
-- lock: share-update-exclusive (concurrent build; does not block reads/writes)
-- lock_timeout: 5s
-- statement_timeout: 60min
-- expected_table_size: one team subscription row per licensed organization;
--   index only stores organization-bound team rows.
-- write_traffic_impact: one additional small B-tree entry on team subscription
--   create/bind/status updates; personal subscriptions are excluded by the
--   partial predicate.
-- observability: pg_stat_user_indexes.idx_scan on the new index must grow for
--   team seat admission traffic.
-- cancellation: an interrupted concurrent build can leave an INVALID index;
--   drop that named index and rerun this migration.
-- recovery: resolve lock/statement timeout and rerun the idempotent build.

SET lock_timeout = '5s';
SET statement_timeout = '60min';

CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_membership_subscription_team_binding_scope
    ON membership_subscription (
        tenant_id,
        COALESCE(NULLIF(subject_id, ''), organization_id)
    )
    WHERE subject_type = 'organization'
      AND organization_binding_status = 'bound';
