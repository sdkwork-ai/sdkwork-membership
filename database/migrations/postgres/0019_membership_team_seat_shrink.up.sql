-- sdkwork:migration
-- id: 0019_membership_team_seat_shrink
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Persist irreversible team-seat shrink receipts and idempotent
--   source-scoped Token Bank Credit cap obligations.
-- reversible: true
-- rollback: down-migration
-- transactional: true
-- lock: lightweight
-- lock_timeout: 2s
-- statement_timeout: 30s
-- backfill: none.

BEGIN;

CREATE TABLE IF NOT EXISTS membership_team_seat_shrink (
    id                    TEXT NOT NULL,
    uuid                  VARCHAR(64),
    tenant_id             TEXT NOT NULL,
    organization_id       TEXT NOT NULL,
    subscription_id       TEXT NOT NULL,
    period_id             TEXT NOT NULL,
    previous_seats        INTEGER NOT NULL,
    occupied_seats        INTEGER NOT NULL,
    floor_seats           INTEGER NOT NULL,
    target_seats          INTEGER NOT NULL,
    expected_version      BIGINT NOT NULL,
    idempotency_key       TEXT NOT NULL,
    request_fingerprint   TEXT NOT NULL,
    accepted_at           TIMESTAMPTZ NOT NULL,
    status                TEXT NOT NULL DEFAULT 'committed',
    credit_cap_required   BOOLEAN NOT NULL DEFAULT FALSE,
    created_at            TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_membership_team_seat_shrink PRIMARY KEY (id),
    CONSTRAINT uk_membership_team_shrink_idempotency
        UNIQUE (tenant_id, organization_id, idempotency_key),
    CONSTRAINT ck_membership_team_shrink_status CHECK (status = 'committed'),
    CONSTRAINT ck_membership_team_shrink_seats CHECK (
        previous_seats >= 0
        AND occupied_seats >= 0
        AND floor_seats >= 1
        AND floor_seats <= target_seats
        AND target_seats < previous_seats
    ),
    CONSTRAINT ck_membership_team_shrink_version CHECK (expected_version >= 0)
);

CREATE INDEX IF NOT EXISTS idx_membership_team_shrink_subscription
    ON membership_team_seat_shrink (
        tenant_id, subscription_id, accepted_at DESC
    );

CREATE TABLE IF NOT EXISTS membership_team_credit_cap_posting (
    id                            TEXT NOT NULL,
    tenant_id                     TEXT NOT NULL,
    organization_id               TEXT NOT NULL,
    account_organization_id       BIGINT NOT NULL,
    subscription_id               TEXT NOT NULL,
    cycle_id                      TEXT NOT NULL,
    cycle_key                     TEXT NOT NULL,
    source_type                   TEXT NOT NULL,
    source_id                     TEXT NOT NULL,
    shrink_id                     TEXT NOT NULL,
    target_remaining_amount       BIGINT NOT NULL,
    status                        TEXT NOT NULL DEFAULT 'pending',
    attempts                      INTEGER NOT NULL DEFAULT 0,
    next_attempt_at               TIMESTAMPTZ NOT NULL,
    last_error                    TEXT,
    account_receipt_json          JSONB NOT NULL DEFAULT '{}'::JSONB,
    account_ledger_entry_id       TEXT,
    account_ledger_entry_uuid     TEXT,
    posted_at                     TIMESTAMPTZ,
    created_at                    TIMESTAMPTZ NOT NULL,
    updated_at                    TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_membership_team_credit_cap_posting PRIMARY KEY (id),
    CONSTRAINT uk_membership_team_credit_cap_posting_shrink
        UNIQUE (tenant_id, shrink_id),
    CONSTRAINT ck_membership_team_credit_cap_posting_state
        CHECK (status IN ('pending', 'posted', 'failed', 'voided')),
    CONSTRAINT ck_membership_team_credit_cap_posting_target CHECK (
        target_remaining_amount >= 0
    ),
    CONSTRAINT ck_membership_team_credit_cap_posting_source CHECK (
        source_type = 'team_seat_credit' AND source_id = subscription_id || ':' || cycle_key
    )
);

CREATE INDEX IF NOT EXISTS idx_membership_team_credit_cap_due
    ON membership_team_credit_cap_posting (status, next_attempt_at, created_at);

ALTER TABLE membership_change_log
    DROP CONSTRAINT IF EXISTS chk_change_log_action;
ALTER TABLE membership_change_log
    ADD CONSTRAINT chk_change_log_action CHECK (action IN (
        'activate', 'renew', 'upgrade', 'downgrade',
        'expire', 'cancel', 'grace', 'restore',
        'seat_purchase', 'seat_assign', 'seat_revoke', 'seat_policy',
        'seat_suspend', 'seat_restore', 'seat_shrink',
        'seat_policy_create', 'seat_policy_update', 'seat_policy_delete',
        'seat_blacklist_add', 'seat_blacklist_remove',
        'seat_claim', 'seat_login', 'seat_export', 'seat_export_failed',
        'team_org_bind', 'refund_compensation', 'coupon_subscription_revoke'
    ));

COMMIT;
