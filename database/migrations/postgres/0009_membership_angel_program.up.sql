-- sdkwork:migration
-- id: 0009_membership_angel_program
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Add the tenant-scoped angel membership program switch and headcount
--   cap. The program row is a singleton per tenant: `enabled` decides whether
--   angel packages may be sold at all, and `max_members` caps how many distinct
--   users may hold an active angel subscription (0 = unlimited).
-- reversible: true
-- rollback: down-migration 0009_membership_angel_program.down.sql
-- transactional: true
-- lock: lightweight
-- lock_timeout: 5s
-- statement_timeout: 30s

BEGIN;

CREATE TABLE IF NOT EXISTS membership_angel_program (
    id              TEXT NOT NULL,
    tenant_id       TEXT NOT NULL,
    organization_id TEXT NOT NULL DEFAULT '0',
    enabled         BOOLEAN NOT NULL DEFAULT TRUE,
    max_members     INTEGER NOT NULL DEFAULT 0,
    version         BIGINT NOT NULL DEFAULT 0,
    created_at      TIMESTAMPTZ NOT NULL,
    updated_at      TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_membership_angel_program PRIMARY KEY (id),
    CONSTRAINT uk_membership_angel_program_tenant UNIQUE (tenant_id, organization_id),
    CONSTRAINT ck_membership_angel_program_max_members CHECK (max_members >= 0)
);

COMMENT ON TABLE membership_angel_program IS
    'Tenant-scoped angel membership program: sale switch and active headcount cap.';
COMMENT ON COLUMN membership_angel_program.enabled IS
    'When false no angel package may be purchased or listed for sale.';
COMMENT ON COLUMN membership_angel_program.max_members IS
    'Maximum distinct active angel members; 0 means unlimited.';

COMMIT;
