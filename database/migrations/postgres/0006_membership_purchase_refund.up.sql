-- sdkwork:migration
-- id: 0006_membership_purchase_refund
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Preserve paid-order fulfillment snapshots and atomic full-refund entitlement compensation evidence.
-- reversible: false
-- rollback: forward-fix (financial fulfillment and refund evidence is never dropped).
-- transactional: true
-- lock: lightweight
-- lock_timeout: 2s
-- statement_timeout: 30s

BEGIN;

ALTER TABLE membership_entitlement_grant
    ADD COLUMN IF NOT EXISTS period_id TEXT;

UPDATE membership_entitlement_grant g
SET period_id = split_part(g.id, '-entitlement-grant-', 1)
WHERE g.period_id IS NULL
  AND g.source_type = 'membership_subscription'
  AND EXISTS (
      SELECT 1 FROM membership_period p
      WHERE p.tenant_id = g.tenant_id
        AND p.id = split_part(g.id, '-entitlement-grant-', 1)
  );

CREATE INDEX IF NOT EXISTS idx_membership_entitlement_grant_period
    ON membership_entitlement_grant (tenant_id, period_id, status);

ALTER TABLE membership_entitlement_ledger_entry
    ADD COLUMN IF NOT EXISTS reversed_ledger_id TEXT;

CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_refund_debit_grant
    ON membership_entitlement_ledger_entry (tenant_id, source_id, grant_id)
    WHERE direction = 'debit' AND business_type = 'membership_refund';

CREATE TABLE IF NOT EXISTS membership_purchase_fulfillment (
    id                       TEXT NOT NULL,
    tenant_id                TEXT NOT NULL,
    organization_id          TEXT NOT NULL DEFAULT '0',
    owner_user_id            TEXT NOT NULL,
    order_id                 TEXT NOT NULL,
    order_no                 TEXT NOT NULL,
    action                   TEXT NOT NULL,
    package_id               BIGINT NOT NULL,
    seats                    BIGINT NOT NULL,
    paid_amount              BIGINT NOT NULL,
    currency_code            VARCHAR(3) NOT NULL,
    subscription_id          TEXT,
    period_id                TEXT,
    grant_ids                JSONB NOT NULL DEFAULT '[]'::JSONB,
    previous_subscription_json JSONB,
    request_no               TEXT NOT NULL,
    idempotency_key          TEXT NOT NULL,
    paid_at                  TIMESTAMPTZ NOT NULL,
    created_at               TIMESTAMPTZ NOT NULL,
    updated_at               TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_membership_purchase_fulfillment PRIMARY KEY (id),
    CONSTRAINT uk_membership_purchase_fulfillment_order UNIQUE (tenant_id, order_id),
    CONSTRAINT ck_membership_purchase_fulfillment_action
        CHECK (action IN ('purchase', 'renew', 'upgrade', 'add_seats', 'recharge')),
    CONSTRAINT ck_membership_purchase_fulfillment_amount CHECK (paid_amount > 0 AND seats > 0),
    CONSTRAINT ck_membership_purchase_fulfillment_currency
        CHECK (currency_code ~ '^[A-Z]{3}$'),
    CONSTRAINT ck_membership_purchase_fulfillment_grants
        CHECK (jsonb_typeof(grant_ids) = 'array'),
    CONSTRAINT ck_membership_purchase_fulfillment_scope
        CHECK (tenant_id <> '0' AND owner_user_id <> '0' AND organization_id <> '')
);

CREATE INDEX IF NOT EXISTS idx_membership_purchase_fulfillment_subject
    ON membership_purchase_fulfillment (tenant_id, owner_user_id, order_no);

CREATE TABLE IF NOT EXISTS membership_purchase_refund_receipt (
    id                       TEXT NOT NULL,
    tenant_id                TEXT NOT NULL,
    organization_id          TEXT NOT NULL DEFAULT '0',
    refund_id                TEXT NOT NULL,
    refund_no                TEXT NOT NULL,
    order_id                 TEXT NOT NULL,
    amount                   BIGINT NOT NULL,
    currency_code            VARCHAR(3) NOT NULL,
    request_fingerprint      TEXT NOT NULL,
    request_no               TEXT NOT NULL,
    idempotency_key          TEXT NOT NULL,
    status                   TEXT NOT NULL DEFAULT 'compensating',
    compensated_at           TIMESTAMPTZ,
    created_at               TIMESTAMPTZ NOT NULL,
    updated_at               TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_membership_purchase_refund_receipt PRIMARY KEY (id),
    CONSTRAINT uk_membership_purchase_refund_receipt UNIQUE (tenant_id, refund_id),
    CONSTRAINT uk_membership_purchase_refund_idempotency UNIQUE (tenant_id, idempotency_key),
    CONSTRAINT ck_membership_purchase_refund_receipt_status
        CHECK (status IN ('compensating', 'compensated')),
    CONSTRAINT ck_membership_purchase_refund_receipt_amount CHECK (amount > 0),
    CONSTRAINT ck_membership_purchase_refund_receipt_currency
        CHECK (currency_code ~ '^[A-Z]{3}$'),
    CONSTRAINT ck_membership_purchase_refund_receipt_completed
        CHECK ((status = 'compensating' AND compensated_at IS NULL)
            OR (status = 'compensated' AND compensated_at IS NOT NULL))
);

CREATE INDEX IF NOT EXISTS idx_membership_purchase_refund_receipt_order
    ON membership_purchase_refund_receipt (tenant_id, order_id, status);

ALTER TABLE membership_change_log
    DROP CONSTRAINT IF EXISTS chk_change_log_action;
ALTER TABLE membership_change_log
    ADD CONSTRAINT chk_change_log_action CHECK (action IN (
        'activate', 'renew', 'upgrade', 'downgrade',
        'expire', 'cancel', 'grace', 'restore',
        'seat_purchase', 'seat_assign', 'seat_revoke', 'seat_policy',
        'team_org_bind', 'refund_compensation'
    ));

COMMIT;
