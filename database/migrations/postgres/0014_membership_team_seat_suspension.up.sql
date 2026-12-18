-- sdkwork:migration
-- id: 0014_membership_team_seat_suspension
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Suspend, rather than silently drop, a team subscription's active
--   commercial seat assignments when the subscription finally expires (after
--   its grace window). A SUSPENDED assignment still occupies its seat and
--   therefore stays covered by the per-user/per-seat uniqueness indexes until
--   renewal revalidates it or it is released/closed. Adds the seat_suspend and
--   seat_restore audit actions used by the expiry/renewal lifecycle.
-- reversible: true
-- rollback: down-migration (requires no suspended seat rows)
-- transactional: true
-- lock: lightweight (constraint/index swap on the seat-assignment ledger)
-- lock_timeout: 5s
-- statement_timeout: 60s

BEGIN;

-- 1. Seat assignment lifecycle vocabulary: active + suspended occupy a seat;
--    revoked is the closed history row (manual release or system closure).
ALTER TABLE membership_seat_assignment
    DROP CONSTRAINT IF EXISTS ck_membership_seat_assignment_state;
ALTER TABLE membership_seat_assignment
    ADD CONSTRAINT ck_membership_seat_assignment_state CHECK (
        state IN ('active', 'suspended', 'revoked')
    );

-- 2. Occupancy uniqueness: a suspended row is a retained placeholder, so the
--    same subscription/user or subscription/seat pair cannot be held twice
--    while one of the rows is suspended. Revoked history stays outside both
--    partial indexes so a member can be seated again after a release.
DROP INDEX IF EXISTS uk_membership_seat_assignment_active_user;
DROP INDEX IF EXISTS uk_membership_seat_assignment_active_seat;
CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_seat_assignment_active_user
    ON membership_seat_assignment (subscription_id, user_id)
    WHERE state IN ('active', 'suspended');
CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_seat_assignment_active_seat
    ON membership_seat_assignment (subscription_id, seat_no)
    WHERE state IN ('active', 'suspended');

-- 3. Audit vocabulary for the lifecycle transitions of an existing seat row.
ALTER TABLE membership_change_log
    DROP CONSTRAINT IF EXISTS chk_change_log_action;
ALTER TABLE membership_change_log
    ADD CONSTRAINT chk_change_log_action CHECK (action IN (
        'activate', 'renew', 'upgrade', 'downgrade',
        'expire', 'cancel', 'grace', 'restore',
        'seat_purchase', 'seat_assign', 'seat_revoke', 'seat_policy',
        'seat_suspend', 'seat_restore',
        'team_org_bind', 'refund_compensation', 'coupon_subscription_revoke'
    ));

COMMIT;
