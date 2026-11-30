-- sdkwork:migration
-- id: 0007_membership_coupon_subscription_revoke
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Record coupon-granted subscription revocations so order refunds can revoke them idempotently.
-- reversible: false
-- rollback: forward-fix (revocation evidence is never dropped).
-- transactional: true
-- lock: lightweight
-- lock_timeout: 2s
-- statement_timeout: 30s

BEGIN;

-- One row per revoked coupon-granted internal purchase. The coupon
-- subscription itself is a zero-amount order whose only fulfillment evidence
-- is the coupon quota snapshot on its entitlement grants; this receipt records
-- the resolved subscription/period/grant set so a replay (by idempotency key
-- or by tenant+order) returns the recorded outcome instead of re-deriving it.
CREATE TABLE IF NOT EXISTS membership_coupon_subscription_revocation (
    id                  TEXT NOT NULL,
    tenant_id           TEXT NOT NULL,
    organization_id     TEXT NOT NULL DEFAULT '0',
    owner_user_id       TEXT NOT NULL,
    order_id            TEXT NOT NULL,
    subscription_id     TEXT,
    period_id           TEXT,
    grant_ids           JSONB NOT NULL DEFAULT '[]'::JSONB,
    revoked_grant_count BIGINT NOT NULL DEFAULT 0,
    reason              TEXT NOT NULL,
    request_no          TEXT NOT NULL,
    idempotency_key     TEXT NOT NULL,
    request_fingerprint TEXT NOT NULL,
    status              TEXT NOT NULL DEFAULT 'revoking',
    revoked_at          TIMESTAMPTZ,
    created_at          TIMESTAMPTZ NOT NULL,
    updated_at          TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_membership_coupon_subscription_revocation PRIMARY KEY (id),
    CONSTRAINT uk_membership_coupon_subscription_revocation_order
        UNIQUE (tenant_id, order_id),
    CONSTRAINT uk_membership_coupon_subscription_revocation_idempotency
        UNIQUE (tenant_id, idempotency_key),
    CONSTRAINT ck_membership_coupon_subscription_revocation_status
        CHECK (status IN ('revoking', 'revoked')),
    CONSTRAINT ck_membership_coupon_subscription_revocation_completed
        CHECK ((status = 'revoking' AND revoked_at IS NULL)
            OR (status = 'revoked' AND revoked_at IS NOT NULL)),
    CONSTRAINT ck_membership_coupon_subscription_revocation_grants
        CHECK (jsonb_typeof(grant_ids) = 'array'),
    CONSTRAINT ck_membership_coupon_subscription_revocation_scope
        CHECK (tenant_id <> '0' AND owner_user_id <> '0' AND organization_id <> '')
);

CREATE INDEX IF NOT EXISTS idx_membership_coupon_subscription_revocation_order
    ON membership_coupon_subscription_revocation (tenant_id, order_id, status);

-- Exactly one revocation debit per resolved grant: a concurrent or replayed
-- revocation can never debit the same entitlement grant twice.
CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_coupon_revoke_debit_grant
    ON membership_entitlement_ledger_entry (tenant_id, source_id, grant_id)
    WHERE direction = 'debit' AND business_type = 'membership_coupon_revoke';

ALTER TABLE membership_change_log
    DROP CONSTRAINT IF EXISTS chk_change_log_action;
ALTER TABLE membership_change_log
    ADD CONSTRAINT chk_change_log_action CHECK (action IN (
        'activate', 'renew', 'upgrade', 'downgrade',
        'expire', 'cancel', 'grace', 'restore',
        'seat_purchase', 'seat_assign', 'seat_revoke', 'seat_policy',
        'team_org_bind', 'refund_compensation', 'coupon_subscription_revoke'
    ));

COMMIT;
