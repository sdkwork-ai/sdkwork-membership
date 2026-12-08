-- sdkwork:migration
-- id: 0009_membership_angel_program
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Drop the angel membership program switch and headcount cap.
-- reversible: true
-- rollback: down-migration
-- transactional: true
-- lock: lightweight
-- lock_timeout: 5s
-- statement_timeout: 30s

BEGIN;

DROP TABLE IF EXISTS membership_angel_program;

COMMIT;
