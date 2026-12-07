-- sdkwork:migration
-- id: 0008_membership_angel_qualification
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Introduce the angel membership audience and investment plan family,
--   the plan-scoped gifted quota (default 0 = no gift), and the qualification
--   definition / plan binding / subject grant model used by angel investor
--   qualifications and enterprise capabilities.
-- reversible: true
-- rollback: down-migration 0008_membership_angel_qualification.down.sql;
--   refuses while angel/investment rows or qualification grants exist.
-- transactional: true
-- lock: lightweight
-- lock_timeout: 5s
-- statement_timeout: 60s

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Plan-scoped gifted quota.
--
-- The gifted quota is the amount of platform AI quota an operator chooses to
-- include with a plan purchase. It defaults to 0 (no gift), which is the
-- required default for angel membership: buying the plan only buys the
-- investor qualification, never an implicit quota.
-- ---------------------------------------------------------------------------
ALTER TABLE membership_plan
    ADD COLUMN IF NOT EXISTS gift_quota_amount BIGINT NOT NULL DEFAULT 0;

ALTER TABLE membership_plan
    DROP CONSTRAINT IF EXISTS ck_membership_plan_gift_quota;
ALTER TABLE membership_plan
    ADD CONSTRAINT ck_membership_plan_gift_quota
    CHECK (gift_quota_amount >= 0);

-- ---------------------------------------------------------------------------
-- 2. Vocabulary extension.
--
-- `angel` joins the catalog audience vocabulary. `investment` joins the plan
-- family vocabulary so angel plans live in the investment business family
-- instead of being misclassified as a token/compute plan.
--
-- `investment` is also added to subscription and period categories because a
-- paid angel purchase persists a subscription/period snapshot whose category
-- is copied from the plan.
-- ---------------------------------------------------------------------------
ALTER TABLE membership_plan
    DROP CONSTRAINT IF EXISTS ck_membership_plan_audience;
ALTER TABLE membership_plan
    ADD CONSTRAINT ck_membership_plan_audience
    CHECK (audience IN ('personal', 'team', 'angel'));

ALTER TABLE membership_plan
    DROP CONSTRAINT IF EXISTS ck_membership_plan_category;
ALTER TABLE membership_plan
    ADD CONSTRAINT ck_membership_plan_category
    CHECK (category IN ('token', 'community', 'investment'));

ALTER TABLE membership_package_group
    DROP CONSTRAINT IF EXISTS ck_membership_package_group_audience;
ALTER TABLE membership_package_group
    ADD CONSTRAINT ck_membership_package_group_audience
    CHECK (audience IN ('personal', 'team', 'angel'));

ALTER TABLE membership_package_group
    DROP CONSTRAINT IF EXISTS ck_membership_package_group_category;
ALTER TABLE membership_package_group
    ADD CONSTRAINT ck_membership_package_group_category
    CHECK (category IN ('token', 'community', 'investment'));

ALTER TABLE membership_package
    DROP CONSTRAINT IF EXISTS ck_membership_package_audience;
ALTER TABLE membership_package
    ADD CONSTRAINT ck_membership_package_audience
    CHECK (audience IN ('personal', 'team', 'angel'));

ALTER TABLE membership_package
    DROP CONSTRAINT IF EXISTS ck_membership_package_category;
ALTER TABLE membership_package
    ADD CONSTRAINT ck_membership_package_category
    CHECK (category IN ('token', 'community', 'investment'));

ALTER TABLE membership_subscription
    DROP CONSTRAINT IF EXISTS ck_membership_subscription_category;
ALTER TABLE membership_subscription
    ADD CONSTRAINT ck_membership_subscription_category
    CHECK (category IN ('token', 'community', 'investment'));

ALTER TABLE membership_period
    DROP CONSTRAINT IF EXISTS ck_membership_period_category;
ALTER TABLE membership_period
    ADD CONSTRAINT ck_membership_period_category
    CHECK (category IN ('token', 'community', 'investment'));

-- ---------------------------------------------------------------------------
-- 3. Qualification catalog.
--
-- A qualification is a capability or status granted by a plan, as opposed to
-- a consumable benefit balance. `investor` qualifications carry the angel
-- investor qualification; `enterprise` qualifications carry organization
-- capabilities such as SSO, audit-log access, and invoicing.
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS membership_qualification_definition (
    id                 TEXT NOT NULL,
    uuid               VARCHAR(64),
    tenant_id          TEXT NOT NULL,
    organization_id    TEXT NOT NULL DEFAULT '0',
    qualification_code TEXT NOT NULL,
    name               TEXT NOT NULL,
    qualification_type TEXT NOT NULL DEFAULT 'membership',
    description        TEXT,
    status             TEXT NOT NULL DEFAULT 'active',
    version            BIGINT NOT NULL DEFAULT 0,
    created_at         TIMESTAMPTZ NOT NULL,
    updated_at         TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_membership_qualification_definition PRIMARY KEY (id),
    CONSTRAINT uk_membership_qualification_definition_tenant_code
        UNIQUE (tenant_id, organization_id, qualification_code),
    CONSTRAINT ck_membership_qualification_definition_type
        CHECK (qualification_type IN ('investor', 'enterprise', 'membership', 'service')),
    CONSTRAINT ck_membership_qualification_definition_status
        CHECK (status IN ('active', 'inactive'))
);

CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_qualification_definition_uuid
    ON membership_qualification_definition (uuid);
CREATE INDEX IF NOT EXISTS idx_membership_qualification_definition_tenant
    ON membership_qualification_definition (tenant_id, organization_id, qualification_type, status);

-- ---------------------------------------------------------------------------
-- 4. Plan-scoped qualification binding.
--
-- Bindings are version-scoped like plan benefits, so editing a plan version
-- replaces its qualification set without touching grants already issued to
-- members.
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS membership_plan_qualification (
    id                 TEXT NOT NULL,
    tenant_id          TEXT NOT NULL,
    organization_id    TEXT NOT NULL DEFAULT '0',
    plan_id            TEXT NOT NULL,
    plan_version_id    TEXT NOT NULL,
    qualification_id   TEXT NOT NULL,
    qualification_code TEXT NOT NULL,
    sort_weight        INTEGER NOT NULL DEFAULT 0,
    status             TEXT NOT NULL DEFAULT 'active',
    created_at         TIMESTAMPTZ NOT NULL,
    updated_at         TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_membership_plan_qualification PRIMARY KEY (id),
    CONSTRAINT ck_membership_plan_qualification_status
        CHECK (status IN ('active', 'inactive'))
);

CREATE INDEX IF NOT EXISTS idx_membership_plan_qualification_plan
    ON membership_plan_qualification (tenant_id, plan_id, status, sort_weight);

-- ---------------------------------------------------------------------------
-- 5. Qualification grants issued to a subject.
--
-- Fulfillment snapshots the qualification code/type so a later plan edit can
-- never rewrite what a member was actually granted. The grant carries the
-- source subscription id, its validity window, and a lifecycle status that
-- follows the subscription (pending -> active -> expired/revoked).
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS membership_qualification_grant (
    id                 TEXT NOT NULL,
    uuid               VARCHAR(64),
    tenant_id          TEXT NOT NULL,
    organization_id    TEXT NOT NULL DEFAULT '0',
    qualification_code TEXT NOT NULL,
    qualification_type TEXT NOT NULL,
    subject_type       TEXT NOT NULL,
    subject_id         TEXT NOT NULL,
    source_type        TEXT NOT NULL DEFAULT 'membership_subscription',
    source_id          TEXT NOT NULL,
    status             TEXT NOT NULL DEFAULT 'pending',
    granted_at         TIMESTAMPTZ NOT NULL,
    expires_at         TIMESTAMPTZ,
    created_at         TIMESTAMPTZ NOT NULL,
    updated_at         TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_membership_qualification_grant PRIMARY KEY (id),
    CONSTRAINT uk_membership_qualification_grant_subject_source
        UNIQUE (tenant_id, subject_type, subject_id, qualification_code, source_id),
    CONSTRAINT ck_membership_qualification_grant_subject_type
        CHECK (subject_type IN ('user', 'organization')),
    CONSTRAINT ck_membership_qualification_grant_status
        CHECK (status IN ('pending', 'active', 'revoked', 'expired'))
);

CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_qualification_grant_uuid
    ON membership_qualification_grant (uuid);
CREATE INDEX IF NOT EXISTS idx_membership_qualification_grant_subject
    ON membership_qualification_grant (tenant_id, subject_type, subject_id, status, expires_at DESC);
CREATE INDEX IF NOT EXISTS idx_membership_qualification_grant_source
    ON membership_qualification_grant (tenant_id, source_type, source_id);

COMMIT;
