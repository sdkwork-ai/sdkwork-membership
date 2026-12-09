-- sdkwork:migration
-- id: 0009_membership_angel_program
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Drop the membership program switch table. Per-tier caps live on
--   membership_plan.max_members and are owned by migration 0010.
-- reversible: true
-- rollback: down-migration
-- transactional: true
-- lock: lightweight
-- lock_timeout: 5s
-- statement_timeout: 30s

BEGIN;

DROP TABLE IF EXISTS membership_catalog_program;

COMMIT;
