-- sdkwork:migration
-- id: 0014_membership_team_seat_suspension
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Revert the suspended seat-assignment state, the occupancy unique
--   index predicates and the seat_suspend/seat_restore audit vocabulary.
--   This down migration is only valid after every suspended assignment has
--   been revalidated back to active/revoked; it never converts a suspended row
--   into an active grant by itself.
-- reversible: true
-- rollback: down-migration
-- transactional: true
-- lock: lightweight
-- lock_timeout: 5s
-- statement_timeout: 60s

BEGIN;

ALTER TABLE membership_change_log
    DROP CONSTRAINT IF EXISTS chk_change_log_action;
ALTER TABLE membership_change_log
    ADD CONSTRAINT chk_change_log_action CHECK (action IN (
        'activate', 'renew', 'upgrade', 'downgrade',
        'expire', 'cancel', 'grace', 'restore',
        'seat_purchase', 'seat_assign', 'seat_revoke', 'seat_policy',
        'team_org_bind', 'refund_compensation', 'coupon_subscription_revoke'
    ));

DROP INDEX IF EXISTS uk_membership_seat_assignment_active_user;
DROP INDEX IF EXISTS uk_membership_seat_assignment_active_seat;
CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_seat_assignment_active_user
    ON membership_seat_assignment (subscription_id, user_id)
    WHERE state = 'active';
CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_seat_assignment_active_seat
    ON membership_seat_assignment (subscription_id, seat_no)
    WHERE state = 'active';

ALTER TABLE membership_seat_assignment
    DROP CONSTRAINT IF EXISTS ck_membership_seat_assignment_state;
ALTER TABLE membership_seat_assignment
    ADD CONSTRAINT ck_membership_seat_assignment_state CHECK (
        state IN ('active', 'revoked')
    );

COMMIT;
