-- sdkwork:migration
-- id: 0012_membership_package_term_guard
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Remove the positive billing-term guards and the audience-aware
--   catalog lookup indexes added by 0012. No data is touched; the wire
--   contract (durationDays on the catalog read models) is unaffected.
-- reversible: true
-- rollback: down-migration
-- transactional: true
-- lock: lightweight
-- lock_timeout: 5s
-- statement_timeout: 30s

BEGIN;

DROP INDEX IF EXISTS idx_membership_package_group_tenant_audience_status_sort;
DROP INDEX IF EXISTS idx_membership_package_tenant_audience_status_sort;

ALTER TABLE membership_package_group
    DROP CONSTRAINT IF EXISTS ck_membership_package_group_duration_positive;

ALTER TABLE membership_package
    DROP CONSTRAINT IF EXISTS ck_membership_package_duration_positive;

COMMIT;
