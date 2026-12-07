-- sdkwork:migration
-- id: 0008_membership_angel_qualification
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Reverse 0008 only when no angel/investment catalog rows exist.
--   Qualification grants are evidence of issued rights and are never dropped
--   by a schema rollback; the migration refuses instead.
-- reversible: true
-- rollback: down-migration
-- transactional: true
-- lock: lightweight
-- lock_timeout: 5s
-- statement_timeout: 30s

BEGIN;

DO $$
BEGIN
    IF EXISTS (
        SELECT 1
        FROM membership_qualification_grant
        LIMIT 1
    ) THEN
        RAISE EXCEPTION
            'cannot roll back 0008: qualification grants have already been issued';
    END IF;

    IF EXISTS (
        SELECT 1
        FROM membership_plan
        WHERE audience = 'angel' OR category = 'investment'
        LIMIT 1
    ) OR EXISTS (
        SELECT 1
        FROM membership_package_group
        WHERE audience = 'angel' OR category = 'investment'
        LIMIT 1
    ) OR EXISTS (
        SELECT 1
        FROM membership_package
        WHERE audience = 'angel' OR category = 'investment'
        LIMIT 1
    ) THEN
        RAISE EXCEPTION
            'cannot roll back 0008: angel/investment catalog rows still exist';
    END IF;
END $$;

DROP TABLE IF EXISTS membership_qualification_grant;
DROP TABLE IF EXISTS membership_plan_qualification;
DROP TABLE IF EXISTS membership_qualification_definition;

ALTER TABLE membership_plan
    DROP CONSTRAINT IF EXISTS ck_membership_plan_gift_quota;
ALTER TABLE membership_plan
    DROP COLUMN IF EXISTS gift_quota_amount;

ALTER TABLE membership_plan
    DROP CONSTRAINT IF EXISTS ck_membership_plan_audience;
ALTER TABLE membership_plan
    ADD CONSTRAINT ck_membership_plan_audience
    CHECK (audience IN ('personal', 'team'));

ALTER TABLE membership_plan
    DROP CONSTRAINT IF EXISTS ck_membership_plan_category;
ALTER TABLE membership_plan
    ADD CONSTRAINT ck_membership_plan_category
    CHECK (category IN ('token', 'community'));

ALTER TABLE membership_package_group
    DROP CONSTRAINT IF EXISTS ck_membership_package_group_audience;
ALTER TABLE membership_package_group
    ADD CONSTRAINT ck_membership_package_group_audience
    CHECK (audience IN ('personal', 'team'));

ALTER TABLE membership_package_group
    DROP CONSTRAINT IF EXISTS ck_membership_package_group_category;
ALTER TABLE membership_package_group
    ADD CONSTRAINT ck_membership_package_group_category
    CHECK (category IN ('token', 'community'));

ALTER TABLE membership_package
    DROP CONSTRAINT IF EXISTS ck_membership_package_audience;
ALTER TABLE membership_package
    ADD CONSTRAINT ck_membership_package_audience
    CHECK (audience IN ('personal', 'team'));

ALTER TABLE membership_package
    DROP CONSTRAINT IF EXISTS ck_membership_package_category;
ALTER TABLE membership_package
    ADD CONSTRAINT ck_membership_package_category
    CHECK (category IN ('token', 'community'));

ALTER TABLE membership_subscription
    DROP CONSTRAINT IF EXISTS ck_membership_subscription_category;
ALTER TABLE membership_subscription
    ADD CONSTRAINT ck_membership_subscription_category
    CHECK (category IN ('token', 'community'));

ALTER TABLE membership_period
    DROP CONSTRAINT IF EXISTS ck_membership_period_category;
ALTER TABLE membership_period
    ADD CONSTRAINT ck_membership_period_category
    CHECK (category IN ('token', 'community'));

COMMIT;
