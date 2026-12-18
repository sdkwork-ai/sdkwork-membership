-- sdkwork:migration
-- id: 0020_membership_team_seat_shrink_periods
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Record the authorized future paid-period handling of a seat shrink
--   (period, paid source order, previous/target seats, order handling reference)
--   in the same transaction and immutable receipt as the subscription shrink.
-- reversible: true
-- rollback: down-migration
-- transactional: true
-- lock: lightweight
-- lock_timeout: 2s
-- statement_timeout: 30s
-- backfill: none. Seat capacity is subscription-wide (seats_purchased);
--   legacy shrinks without future period rows simply had no future paid period.

BEGIN;

CREATE TABLE IF NOT EXISTS membership_team_seat_shrink_period (
    id                TEXT NOT NULL,
    uuid              VARCHAR(64),
    tenant_id         TEXT NOT NULL,
    organization_id   TEXT NOT NULL,
    subscription_id   TEXT NOT NULL,
    shrink_id         TEXT NOT NULL,
    period_id         TEXT NOT NULL,
    source_order_id   TEXT NOT NULL,
    previous_seats    INTEGER NOT NULL,
    target_seats      INTEGER NOT NULL,
    handling_ref      TEXT NOT NULL,
    accepted_at       TIMESTAMPTZ NOT NULL,
    created_at        TIMESTAMPTZ NOT NULL,
    CONSTRAINT pk_membership_team_seat_shrink_period PRIMARY KEY (id),
    CONSTRAINT uk_membership_team_seat_shrink_period UNIQUE (
        tenant_id, shrink_id, period_id
    ),
    CONSTRAINT fk_membership_team_seat_shrink_period_shrink
        FOREIGN KEY (shrink_id) REFERENCES membership_team_seat_shrink(id)
        ON DELETE RESTRICT,
    CONSTRAINT ck_membership_team_seat_shrink_period_seats CHECK (
        previous_seats >= 0
        AND target_seats >= 1
        AND target_seats < previous_seats
    ),
    CONSTRAINT ck_membership_team_seat_shrink_period_handling CHECK (
        length(trim(handling_ref)) > 0
        AND length(trim(source_order_id)) > 0
    )
);

CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_team_seat_shrink_period_uuid
    ON membership_team_seat_shrink_period (uuid);
CREATE INDEX IF NOT EXISTS idx_membership_team_seat_shrink_period_subscription
    ON membership_team_seat_shrink_period (
        tenant_id, subscription_id, period_id
    );

COMMIT;
