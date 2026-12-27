-- sdkwork:migration
-- id: 0028_membership_team_binding_scope_index
-- engine: postgres
-- module: membership
-- purpose: Revert the organization-bound team-subscription reverse scope index.
-- reversible: true
-- rollback: up-migration
-- transactional: false
-- lock: share-update-exclusive (DROP INDEX CONCURRENTLY does not block reads/writes)
-- lock_timeout: 5s
-- statement_timeout: 60min

SET lock_timeout = '5s';
SET statement_timeout = '60min';

DROP INDEX CONCURRENTLY IF EXISTS idx_membership_subscription_team_binding_scope;
