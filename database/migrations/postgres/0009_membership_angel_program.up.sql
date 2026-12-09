-- sdkwork:migration
-- id: 0009_membership_angel_program
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Add the tenant- and audience-scoped membership program switch used
--   by qualification catalogs (angel, private board). Per-tier headcount caps
--   live on `membership_plan.max_members`, so the switch and the caps stay one
--   fact each: the switch gates one program and each tier owns its own cap.
-- reversible: true
-- rollback: down-migration 0009_membership_angel_program.down.sql
-- transactional: true
-- lock: lightweight
-- lock_timeout: 5s
-- statement_timeout: 30s

BEGIN;

CREATE TABLE IF NOT EXISTS membership_catalog_program (
    id              TEXT NOT NULL,
    tenant_id       TEXT NOT NULL,
    organization_id TEXT NOT NULL DEFAULT '0',
    audience        TEXT NOT NULL DEFAULT 'angel',
    enabled         BOOLEAN NOT NULL DEFAULT TRUE,
    wecom_qr_url    TEXT,
    wecom_id        TEXT,
    contact_note    TEXT,
    version         BIGINT NOT NULL DEFAULT 0,
    created_at      TIMESTAMPTZ NOT NULL,
    updated_at      TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_membership_catalog_program PRIMARY KEY (id),
    CONSTRAINT uk_membership_catalog_program_audience UNIQUE (tenant_id, organization_id, audience),
    CONSTRAINT ck_membership_catalog_program_audience CHECK (audience IN ('angel', 'board'))
);

COMMENT ON TABLE membership_catalog_program IS
    'Tenant- and audience-scoped qualification catalog switch; tier caps live on membership_plan.max_members.';
COMMENT ON COLUMN membership_catalog_program.audience IS
    'Qualification audience: angel or board.';
COMMENT ON COLUMN membership_catalog_program.enabled IS
    'When false no package of this audience may be purchased or listed for sale.';

COMMIT;
