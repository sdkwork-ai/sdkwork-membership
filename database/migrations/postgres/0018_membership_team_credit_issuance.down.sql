-- sdkwork:migration
-- id: 0018_membership_team_credit_issuance
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Reverse the local cycle/posting obligation schema. Posted account
--   Token Bank lots and ledger entries are account-owned and are never removed.
-- reversible: true
-- rollback: up-migration
-- transactional: true
-- lock: lightweight
-- lock_timeout: 2s
-- statement_timeout: 30s

BEGIN;

DROP TABLE IF EXISTS membership_team_credit_posting;
DROP TABLE IF EXISTS membership_team_credit_cycle;
DROP TABLE IF EXISTS membership_team_credit_schedule;

COMMIT;
