-- sdkwork:migration
-- id: 0023_membership_catalog_visibility
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Converge the single workspace membership schema with the current
--   storefront catalog contract by adding plan visibility and audience-level
--   catalog visibility controls.
-- reversible: false
-- rollback: forward-fix
-- transactional: true
-- lock: lightweight
-- lock_timeout: 2s
-- statement_timeout: 30s
-- contract_version: 1.6.0
-- backfill: additive defaults only; existing plans remain visible and existing
--   audiences retain their historical visible behaviour.
-- rewrite_expectation: column addition with a constant default and creation of
--   one small configuration table; no business-table rewrite.
-- replication_impact: catalog updates and empty-table creation only.
-- cancellation: rerun the idempotent statements after lock contention.
-- recovery: resolve the reported schema conflict and rerun this migration.

BEGIN;

SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '30s';

ALTER TABLE membership_plan
    ADD COLUMN IF NOT EXISTS visible_on_storefront BOOLEAN NOT NULL DEFAULT TRUE;

CREATE TABLE IF NOT EXISTS membership_catalog_visibility (
    id              TEXT NOT NULL,
    uuid            VARCHAR(64) NOT NULL,
    tenant_id       TEXT NOT NULL,
    organization_id TEXT NOT NULL DEFAULT '0',
    audience        TEXT NOT NULL,
    visible         BOOLEAN NOT NULL DEFAULT TRUE,
    version         BIGINT NOT NULL DEFAULT 0,
    created_at      TIMESTAMPTZ NOT NULL,
    updated_at      TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_membership_catalog_visibility PRIMARY KEY (id),
    CONSTRAINT uk_membership_catalog_visibility_uuid UNIQUE (uuid),
    CONSTRAINT uk_membership_catalog_visibility_scope
        UNIQUE (tenant_id, organization_id, audience),
    CONSTRAINT ck_membership_catalog_visibility_audience
        CHECK (audience IN ('personal', 'team', 'angel', 'board')),
    CONSTRAINT ck_membership_catalog_visibility_scope
        CHECK (tenant_id <> '0' AND organization_id <> '')
);

COMMIT;
