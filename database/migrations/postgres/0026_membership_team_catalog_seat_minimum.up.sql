-- sdkwork:migration
-- id: 0026_membership_team_catalog_seat_minimum
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Lower the new-purchase minimum seat count of the twelve canonical
--   team packages from 3/5 to one seat so a buyer can start a team plan with
--   a single seat. Existing subscription terms keep their captured seat_floor;
--   only the catalog floor used by new purchases moves.
-- reversible: false
-- rollback: forward-fix (set seat_min to the desired floor per plan)
-- transactional: true
-- lock: lightweight
-- lock_timeout: 2s
-- statement_timeout: 30s
-- backfill: lowers only canonical team package ids that still carry the seeded
--   3/5 seat minimum; custom packages and other tenants are untouched.
-- rewrite_expectation: updates at most 12 catalog rows.
-- replication_impact: catalog seat_min column only.
-- cancellation: rerun the idempotent UPDATE after lock contention.
-- recovery: resolve the reported lock/statement timeout and rerun.

BEGIN;

SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '30s';

UPDATE membership_package
SET seat_min = 1,
    updated_at = CURRENT_TIMESTAMP
WHERE tenant_id = '100001'
  AND audience = 'team'
  AND seat_min IN (3, 5)
  AND id IN (
    'package-team-starter-monthly','package-team-starter-annual',
    'package-team-growth-monthly','package-team-growth-annual',
    'package-team-scale-monthly','package-team-scale-annual',
    'package-team-starter-quarterly','package-team-growth-quarterly','package-team-scale-quarterly',
    'package-team-starter-single','package-team-growth-single','package-team-scale-single'
  );

COMMIT;
