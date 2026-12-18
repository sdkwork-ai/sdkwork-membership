-- sdkwork:migration
-- id: 0017_membership_team_term
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Freeze commercial team-term pricing and monthly seat-credit policy
--   facts captured from the paid order snapshot.
-- reversible: true
-- rollback: down-migration
-- transactional: true
-- lock: lightweight
-- lock_timeout: 2s
-- statement_timeout: 30s
-- backfill: none; legacy terms without an unambiguous order snapshot stay
--   absent and are reported as team_term_price_unavailable.

BEGIN;

ALTER TABLE membership_package
    ADD COLUMN IF NOT EXISTS seat_credit_monthly_amount INTEGER;
ALTER TABLE membership_package
    ADD COLUMN IF NOT EXISTS seat_credit_policy_version TEXT;

ALTER TABLE membership_package
    DROP CONSTRAINT IF EXISTS ck_membership_package_seat_credit_monthly_amount;
ALTER TABLE membership_package
    ADD CONSTRAINT ck_membership_package_seat_credit_monthly_amount
    CHECK (seat_credit_monthly_amount IS NULL OR seat_credit_monthly_amount >= 0);

ALTER TABLE membership_package
    DROP CONSTRAINT IF EXISTS ck_membership_package_seat_credit_policy_pair;
ALTER TABLE membership_package
    ADD CONSTRAINT ck_membership_package_seat_credit_policy_pair
    CHECK ((seat_credit_monthly_amount IS NULL) = (seat_credit_policy_version IS NULL));

CREATE TABLE IF NOT EXISTS membership_team_term (
    id                             TEXT NOT NULL,
    uuid                           VARCHAR(64),
    tenant_id                      TEXT NOT NULL,
    organization_id                TEXT NOT NULL,
    subscription_id                TEXT NOT NULL,
    period_id                      TEXT NOT NULL,
    source_order_id                TEXT NOT NULL,
    source_order_line_id           TEXT NOT NULL,
    source_requested_at            TIMESTAMPTZ NOT NULL,
    seat_unit_price_minor          BIGINT NOT NULL,
    currency_code                  VARCHAR(3) NOT NULL,
    seat_floor                     INTEGER NOT NULL,
    seat_ceiling                   INTEGER NOT NULL,
    seat_credit_monthly_amount     INTEGER,
    seat_credit_policy_version     TEXT,
    pricing_source                 TEXT NOT NULL,
    captured_at                    TIMESTAMPTZ NOT NULL,
    version                        BIGINT NOT NULL DEFAULT 1,
    created_at                     TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_membership_team_term PRIMARY KEY (id),
    CONSTRAINT uk_membership_team_term_period UNIQUE (tenant_id, period_id),
    CONSTRAINT uk_membership_team_term_source_line
        UNIQUE (tenant_id, source_order_id, source_order_line_id),
    CONSTRAINT ck_membership_team_term_price CHECK (seat_unit_price_minor >= 0),
    CONSTRAINT ck_membership_team_term_currency CHECK (currency_code ~ '^[A-Z]{3}$'),
    CONSTRAINT ck_membership_team_term_seats CHECK (
        seat_floor >= 1 AND seat_ceiling >= seat_floor
    ),
    CONSTRAINT ck_membership_team_term_credit CHECK (
        seat_credit_monthly_amount IS NULL OR seat_credit_monthly_amount >= 0
    ),
    CONSTRAINT ck_membership_team_term_credit_pair CHECK (
        (seat_credit_monthly_amount IS NULL) = (seat_credit_policy_version IS NULL)
    ),
    CONSTRAINT ck_membership_team_term_provenance CHECK (
        length(trim(pricing_source)) > 0
        AND length(trim(source_order_line_id)) > 0
    ),
    CONSTRAINT ck_membership_team_term_version CHECK (version >= 1)
);

CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_team_term_uuid
    ON membership_team_term (uuid);
CREATE INDEX IF NOT EXISTS idx_membership_team_term_subscription
    ON membership_team_term (tenant_id, subscription_id, captured_at DESC);

COMMIT;
