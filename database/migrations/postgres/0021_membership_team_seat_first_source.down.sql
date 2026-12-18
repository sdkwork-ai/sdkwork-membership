-- sdkwork:migration
-- id: 0021_membership_team_seat_first_source
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Reverse the firstSource column and restore the prior seat change
--   log action vocabulary.
-- reversible: true
-- rollback: forward migration 0021 up re-applies this change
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
        'seat_suspend', 'seat_restore', 'seat_shrink',
        'seat_policy_create', 'seat_policy_update', 'seat_policy_delete',
        'seat_blacklist_add', 'seat_blacklist_remove',
        'seat_claim', 'seat_login', 'seat_export', 'seat_export_failed',
        'seat_bulk_release', 'seat_write_failed',
        'team_org_bind', 'refund_compensation', 'coupon_subscription_revoke'
        -- Rolling back the column must not narrow the append-only action
        -- vocabulary: up/current code still writes seat_bulk_release and
        -- seat_write_failed after the rollback.
    ));

ALTER TABLE membership_seat_assignment
    DROP CONSTRAINT IF EXISTS ck_membership_seat_assignment_first_source;
ALTER TABLE membership_seat_assignment
    DROP COLUMN IF EXISTS first_source;

COMMIT;
