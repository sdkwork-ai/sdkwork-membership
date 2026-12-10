-- sdkwork:migration
-- id: 0012_membership_package_term_guard
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Guard the sellable membership term: every catalog package and
--   package group must declare a positive duration, and the storefront
--   catalog lookup gets an audience-aware index over the columns its query
--   filters (tenant, organization, audience, status, category) plus the
--   sort_weight/external_id ordering it applies.
-- reversible: true
-- rollback: down-migration 0012_membership_package_term_guard.down.sql
-- transactional: true
-- lock: lightweight
-- lock_timeout: 5s
-- statement_timeout: 60s

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Positive billing term on both catalog levels.
--    duration_days is what the storefront renders as "1 年 / N 年"; a zero or
--    negative term would sell a package that grants nothing, so reject it at
--    the storage boundary instead of only in the admin request validator.
-- ---------------------------------------------------------------------------
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ck_membership_package_duration_positive'
    ) THEN
        ALTER TABLE membership_package
            ADD CONSTRAINT ck_membership_package_duration_positive
            CHECK (duration_days > 0);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ck_membership_package_group_duration_positive'
    ) THEN
        ALTER TABLE membership_package_group
            ADD CONSTRAINT ck_membership_package_group_duration_positive
            CHECK (duration_days > 0);
    END IF;
END $$;

-- ---------------------------------------------------------------------------
-- 2. Storefront catalog lookup: audience/status/category filter + sort order.
--    The storefront reads the catalog by tenant, organization, audience,
--    status, and category, ordered by sort_weight then external_id. The
--    pre-existing indexes lead with tenant+status or tenant+category and do
--    not carry organization, audience, or the sort order.
-- ---------------------------------------------------------------------------
CREATE INDEX IF NOT EXISTS idx_membership_package_tenant_audience_status_sort
    ON membership_package (
        tenant_id,
        organization_id,
        audience,
        status,
        category,
        sort_weight,
        external_id
    );

CREATE INDEX IF NOT EXISTS idx_membership_package_group_tenant_audience_status_sort
    ON membership_package_group (
        tenant_id,
        organization_id,
        audience,
        status,
        category,
        sort_weight,
        external_id
    );

COMMIT;
