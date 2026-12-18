-- sdkwork:migration
-- id: 0016_membership_team_seat_export_audit
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Drop export audit rows and restore the action vocabulary without
--   the commercial team-seat export actions.
-- reversible: true
-- rollback: up-migration
-- transactional: true

BEGIN;

DELETE FROM membership_change_log
WHERE action IN ('seat_export', 'seat_export_failed');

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
        'seat_claim', 'seat_login',
        'team_org_bind', 'refund_compensation', 'coupon_subscription_revoke'
    ));

COMMIT;
