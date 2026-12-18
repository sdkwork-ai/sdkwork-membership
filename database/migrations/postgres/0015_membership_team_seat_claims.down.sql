-- sdkwork:migration
-- id: 0015_membership_team_seat_claims
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Revert the commercial team-seat source-claim, department-policy and
--   blacklist model. Rollback drops the claim/policy/blacklist tables and
--   restores the 0014 audit action vocabulary. Occupied seat assignments are
--   untouched (they remain the seat-count authority).
-- reversible: true
-- rollback: down-migration
-- transactional: true
-- lock: lightweight
-- lock_timeout: 5s
-- statement_timeout: 60s

BEGIN;

DROP TABLE IF EXISTS membership_seat_source_claim;
DROP TABLE IF EXISTS membership_seat_policy;
DROP TABLE IF EXISTS membership_seat_blacklist;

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
