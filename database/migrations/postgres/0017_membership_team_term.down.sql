-- sdkwork:migration
-- id: 0017_membership_team_term
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Reverse the additive team-term snapshot schema.
-- reversible: true
-- rollback: up-migration
-- transactional: true
-- lock: lightweight
-- lock_timeout: 2s
-- statement_timeout: 30s

BEGIN;

DROP TABLE IF EXISTS membership_team_term;

ALTER TABLE membership_package
    DROP CONSTRAINT IF EXISTS ck_membership_package_seat_credit_policy_pair;
ALTER TABLE membership_package
    DROP CONSTRAINT IF EXISTS ck_membership_package_seat_credit_monthly_amount;
ALTER TABLE membership_package
    DROP COLUMN IF EXISTS seat_credit_policy_version;
ALTER TABLE membership_package
    DROP COLUMN IF EXISTS seat_credit_monthly_amount;

COMMIT;
