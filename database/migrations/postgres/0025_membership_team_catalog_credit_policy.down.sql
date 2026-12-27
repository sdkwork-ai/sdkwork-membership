-- sdkwork:migration
-- id: 0025_membership_team_catalog_credit_policy
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Remove the migrated catalog credit policy only where it still
--   carries the exact migrated pair. Team-term snapshots and account-owned
--   Token Bank Credits are intentionally retained because they may already
--   have settled seat allocations.
-- reversible: true
-- rollback: down-migration
-- transactional: true
-- lock: lightweight
-- lock_timeout: 2s
-- statement_timeout: 30s

BEGIN;

SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '30s';

UPDATE membership_package
SET seat_credit_monthly_amount = NULL,
    seat_credit_policy_version = NULL,
    updated_at = CURRENT_TIMESTAMP
WHERE tenant_id = '100001'
  AND audience = 'team'
  AND seat_credit_monthly_amount = 2000
  AND seat_credit_policy_version = 'team-credit-v1'
  AND id IN (
    'package-team-starter-monthly','package-team-starter-annual',
    'package-team-growth-monthly','package-team-growth-annual',
    'package-team-scale-monthly','package-team-scale-annual',
    'package-team-starter-quarterly','package-team-growth-quarterly','package-team-scale-quarterly',
    'package-team-starter-single','package-team-growth-single','package-team-scale-single'
  );

COMMIT;
