-- sdkwork:migration
-- id: 0022_membership_bulk_release_idempotency_and_refund_credit_cap
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Persist team-seat bulk-release idempotency receipts (batch id,
--   request fingerprint, per-item results) keyed by tenant/organization/
--   subscription/idempotency key, and let the existing durable team-credit cap
--   posting table carry refund clawback obligations for a cancelled team
--   subscription. Paid top-ups and already-used Credits are never in the
--   source-scoped cap.
-- reversible: true
-- rollback: down-migration (drops the batch receipt and refund cap marker)
-- transactional: true
-- lock: lightweight
-- lock_timeout: 5s
-- statement_timeout: 60s
-- backfill: none

BEGIN;

CREATE TABLE IF NOT EXISTS membership_team_seat_bulk_release (
    id                  TEXT NOT NULL,
    tenant_id           TEXT NOT NULL,
    organization_id     TEXT NOT NULL,
    subscription_id     TEXT NOT NULL,
    idempotency_key     TEXT NOT NULL,
    request_fingerprint TEXT NOT NULL,
    actor_scope         TEXT NOT NULL DEFAULT '',
    items_json          JSONB NOT NULL DEFAULT '[]'::JSONB,
    created_at          TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_membership_team_seat_bulk_release PRIMARY KEY (id),
    CONSTRAINT uk_membership_team_seat_bulk_release_idempotency UNIQUE (
        tenant_id, organization_id, subscription_id, idempotency_key
    ),
    CONSTRAINT ck_membership_team_seat_bulk_release_items CHECK (
        jsonb_typeof(items_json) = 'array'
    )
);

CREATE INDEX IF NOT EXISTS idx_membership_team_seat_bulk_release_subscription
    ON membership_team_seat_bulk_release (
        tenant_id, organization_id, subscription_id, created_at DESC
    );

-- A refund cap is an obligation of the same account cap mechanism as a
-- shrink cap, so it lives in the same posting table. A refund receipt targets
-- whole cycle sources to zero; `shrink_id` stays NULL for those rows.
ALTER TABLE membership_team_credit_cap_posting
    ALTER COLUMN shrink_id DROP NOT NULL;

ALTER TABLE membership_team_credit_cap_posting
    ADD COLUMN IF NOT EXISTS refund_receipt_id TEXT;

CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_team_credit_cap_refund
    ON membership_team_credit_cap_posting (
        tenant_id, refund_receipt_id, cycle_key
    )
    WHERE refund_receipt_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_membership_team_credit_cap_refund
    ON membership_team_credit_cap_posting (tenant_id, refund_receipt_id)
    WHERE refund_receipt_id IS NOT NULL;

COMMIT;
