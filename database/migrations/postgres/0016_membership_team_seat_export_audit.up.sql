-- sdkwork:migration
-- id: 0016_membership_team_seat_export_audit
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Record successful and failed commercial team-seat CSV exports in
--   the existing append-only membership change log.
-- reversible: true
-- rollback: down-migration
-- transactional: true
-- lock: lightweight
-- lock_timeout: 2s
-- statement_timeout: 30s

BEGIN;

ALTER TABLE membership_change_log
    DROP CONSTRAINT IF EXISTS chk_change_log_action;
ALTER TABLE membership_change_log
    ADD CONSTRAINT chk_change_log_action CHECK (action IN (
        'activate', 'renew', 'upgrade', 'downgrade',
        'expire', 'cancel', 'grace', 'restore',
        'seat_purchase', 'seat_assign', 'seat_revoke', 'seat_policy',
        'seat_suspend', 'seat_restore',
        'seat_policy_create', 'seat_policy_update', 'seat_policy_delete',
        'seat_blacklist_add', 'seat_blacklist_remove',
        'seat_claim', 'seat_login', 'seat_export', 'seat_export_failed',
        'team_org_bind', 'refund_compensation', 'coupon_subscription_revoke'
    ));

COMMIT;
