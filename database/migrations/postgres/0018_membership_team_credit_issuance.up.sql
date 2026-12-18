-- sdkwork:migration
-- id: 0018_membership_team_credit_issuance
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Persist monthly team-credit cycle schedules and durable posting
--   obligations for issuance into account-owned Token Bank lots.
-- reversible: true
-- rollback: down-migration
-- transactional: true
-- lock: lightweight
-- lock_timeout: 2s
-- statement_timeout: 30s
-- backfill: none. Credits begin at the first cycle materialized after this
--   migration; lapsed cycles are never backfilled.

BEGIN;

CREATE TABLE IF NOT EXISTS membership_team_credit_schedule (
    id                TEXT NOT NULL,
    tenant_id         TEXT NOT NULL,
    organization_id   TEXT NOT NULL,
    subscription_id   TEXT NOT NULL,
    anchor_at         TIMESTAMPTZ NOT NULL,
    timezone          TEXT NOT NULL DEFAULT 'UTC',
    status            TEXT NOT NULL DEFAULT 'active',
    created_at        TIMESTAMPTZ NOT NULL,
    updated_at        TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_membership_team_credit_schedule PRIMARY KEY (id),
    CONSTRAINT uk_membership_team_credit_schedule_subscription
        UNIQUE (tenant_id, subscription_id),
    CONSTRAINT ck_membership_team_credit_schedule_status
        CHECK (status IN ('active', 'closed'))
);

CREATE INDEX IF NOT EXISTS idx_membership_team_credit_schedule_organization
    ON membership_team_credit_schedule (tenant_id, organization_id, status);

CREATE TABLE IF NOT EXISTS membership_team_credit_cycle (
    id                         TEXT NOT NULL,
    tenant_id                  TEXT NOT NULL,
    organization_id            TEXT NOT NULL,
    subscription_id            TEXT NOT NULL,
    period_id                  TEXT NOT NULL,
    cycle_key                  TEXT NOT NULL,
    cycle_start                TIMESTAMPTZ NOT NULL,
    cycle_end                  TIMESTAMPTZ NOT NULL,
    anchor_at                  TIMESTAMPTZ NOT NULL,
    timezone                   TEXT NOT NULL,
    seats_basis                INTEGER NOT NULL,
    monthly_rate_per_seat      INTEGER NOT NULL,
    base_credit_amount         BIGINT NOT NULL,
    status                     TEXT NOT NULL DEFAULT 'active',
    created_at                 TIMESTAMPTZ NOT NULL,
    updated_at                 TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_membership_team_credit_cycle PRIMARY KEY (id),
    CONSTRAINT uk_membership_team_credit_cycle_window
        UNIQUE (tenant_id, subscription_id, cycle_start),
    CONSTRAINT uk_membership_team_credit_cycle_key
        UNIQUE (tenant_id, subscription_id, cycle_key),
    CONSTRAINT ck_membership_team_credit_cycle_status
        CHECK (status IN ('active', 'closed', 'cancelled')),
    CONSTRAINT ck_membership_team_credit_cycle_window
        CHECK (cycle_start < cycle_end),
    CONSTRAINT ck_membership_team_credit_cycle_amounts CHECK (
        seats_basis >= 0 AND monthly_rate_per_seat >= 0 AND base_credit_amount >= 0
    )
);

CREATE INDEX IF NOT EXISTS idx_membership_team_credit_cycle_subscription
    ON membership_team_credit_cycle (
        tenant_id, subscription_id, cycle_start DESC
    );

CREATE TABLE IF NOT EXISTS membership_team_credit_posting (
    id                            TEXT NOT NULL,
    tenant_id                     TEXT NOT NULL,
    organization_id               TEXT NOT NULL,
    account_organization_id       BIGINT NOT NULL,
    subscription_id               TEXT NOT NULL,
    cycle_id                      TEXT NOT NULL,
    cycle_key                     TEXT NOT NULL,
    posting_key                   TEXT NOT NULL,
    posting_ref                   TEXT NOT NULL,
    kind                          TEXT NOT NULL,
    source_order_id               TEXT,
    amount                        BIGINT NOT NULL,
    expires_at                    TIMESTAMPTZ NOT NULL,
    status                        TEXT NOT NULL DEFAULT 'pending',
    attempts                      INTEGER NOT NULL DEFAULT 0,
    next_attempt_at               TIMESTAMPTZ NOT NULL,
    last_error                    TEXT,
    account_id                    TEXT,
    account_posting_id            TEXT,
    account_posting_uuid          TEXT,
    account_lot_id                TEXT,
    account_lot_uuid              TEXT,
    account_ledger_entry_id       TEXT,
    account_ledger_entry_uuid     TEXT,
    account_receipt_json          JSONB NOT NULL DEFAULT '{}'::JSONB,
    posted_at                     TIMESTAMPTZ,
    expiry_processed_at           TIMESTAMPTZ,
    created_at                    TIMESTAMPTZ NOT NULL,
    updated_at                    TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_membership_team_credit_posting PRIMARY KEY (id),
    CONSTRAINT uk_membership_team_credit_posting_key
        UNIQUE (tenant_id, posting_key),
    CONSTRAINT uk_membership_team_credit_posting_ref
        UNIQUE (tenant_id, posting_ref),
    CONSTRAINT ck_membership_team_credit_posting_kind
        CHECK (kind IN ('monthly_base', 'expansion')),
    CONSTRAINT ck_membership_team_credit_posting_status
        CHECK (status IN ('pending', 'posted', 'failed', 'voided')),
    CONSTRAINT ck_membership_team_credit_posting_amount CHECK (amount > 0),
    CONSTRAINT ck_membership_team_credit_posting_attempts CHECK (attempts >= 0),
    CONSTRAINT ck_membership_team_credit_posting_expansion_order CHECK (
        (kind = 'monthly_base' AND source_order_id IS NULL)
        OR (kind = 'expansion' AND source_order_id IS NOT NULL)
    )
);

CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_team_credit_posting_expansion_order
    ON membership_team_credit_posting (tenant_id, cycle_id, source_order_id)
    WHERE kind = 'expansion';

CREATE INDEX IF NOT EXISTS idx_membership_team_credit_posting_due
    ON membership_team_credit_posting (status, next_attempt_at, created_at);
CREATE INDEX IF NOT EXISTS idx_membership_team_credit_posting_expiry
    ON membership_team_credit_posting (tenant_id, account_organization_id, expires_at)
    WHERE status = 'posted';

COMMIT;
