-- sdkwork:migration
-- id: 0025_membership_team_catalog_credit_policy
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Backfill the monthly seat-credit policy on the twelve canonical
--   team packages and on current team-term snapshots captured from those
--   packages. Without the pair, ensure_team_credit_cycle_in_tx returns early,
--   no membership_team_credit_posting or account Token Bank lot is created,
--   and seat assignment fails with enterprise_service_unavailable:
--   no_usable_token_bank_credits.
-- reversible: true
-- rollback: down-migration
--   The down migration clears only the catalog policy rows that still carry the
--   exact migrated pair and never removes membership_team_term snapshots or
--   account-owned Credits that may already have been posted from them.
-- transactional: true
-- lock: lightweight
-- lock_timeout: 2s
-- statement_timeout: 30s
-- backfill: fills only missing (NULL, NULL) pairs on the canonical team
--   package ids and their current team terms; custom packages and configured
--   policies are untouched.
-- rewrite_expectation: updates at most 12 catalog rows and the matching
--   current team terms.
-- replication_impact: catalog and immutable-term policy columns only.
-- cancellation: rerun the idempotent UPDATEs after lock contention.
-- recovery: resolve the reported lock/statement timeout and rerun.

BEGIN;

SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '30s';

UPDATE membership_package
SET seat_credit_monthly_amount = 2000,
    seat_credit_policy_version = 'team-credit-v1',
    updated_at = CURRENT_TIMESTAMP
WHERE tenant_id = '100001'
  AND audience = 'team'
  AND seat_credit_monthly_amount IS NULL
  AND seat_credit_policy_version IS NULL
  AND id IN (
    'package-team-starter-monthly','package-team-starter-annual',
    'package-team-growth-monthly','package-team-growth-annual',
    'package-team-scale-monthly','package-team-scale-annual',
    'package-team-starter-quarterly','package-team-growth-quarterly','package-team-scale-quarterly',
    'package-team-starter-single','package-team-growth-single','package-team-scale-single'
  );

UPDATE membership_team_term mt
SET seat_credit_monthly_amount = p.seat_credit_monthly_amount,
    seat_credit_policy_version = p.seat_credit_policy_version
FROM membership_subscription ms
JOIN membership_period mp
  ON mp.tenant_id = ms.tenant_id
 AND mp.subscription_id = ms.id
 AND mp.id = ms.current_period_id
JOIN membership_package p
  ON p.id = ms.package_id
WHERE mt.tenant_id = ms.tenant_id
  AND mt.subscription_id = ms.id
  AND mt.period_id = mp.id
  AND mt.organization_id = ms.organization_id
  AND mt.seat_credit_monthly_amount IS NULL
  AND mt.seat_credit_policy_version IS NULL
  AND p.seat_credit_monthly_amount IS NOT NULL
  AND p.seat_credit_policy_version IS NOT NULL;

COMMIT;
