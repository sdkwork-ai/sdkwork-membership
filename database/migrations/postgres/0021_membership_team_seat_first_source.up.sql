-- sdkwork:migration
-- id: 0021_membership_team_seat_first_source
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Persist the immutable first acquisition source of an occupied team
--   seat grant (firstSource) so the official "获取席位方式" column stays stable
--   even after the current supporting sources change. Backfill existing
--   active/suspended grants from their earliest source claim (active, released
--   or revoked); a legacy grant without a claim falls back to DIRECT, matching
--   the pre-policy direct-assign behavior. Extend the append-only seat change
--   log vocabulary for bulk release and failed seat writes.
-- reversible: true
-- rollback: down-migration (drops first_source and narrows the action CHECK)
-- transactional: true
-- lock: lightweight (one nullable column + CHECK constraint swap)
-- lock_timeout: 5s
-- statement_timeout: 60s

BEGIN;

ALTER TABLE membership_seat_assignment
    ADD COLUMN IF NOT EXISTS first_source TEXT;

-- Earliest claim wins, including a claim that has since been released or
-- revoked: the first acquisition source never changes after the first claim.
UPDATE membership_seat_assignment a
SET first_source = COALESCE(
    (
        SELECT c.source_type
        FROM membership_seat_source_claim c
        WHERE c.tenant_id = a.tenant_id
          AND c.organization_id = a.organization_id
          AND c.subscription_id = a.subscription_id
          AND c.assignment_id = a.id
        ORDER BY c.created_at ASC, c.id ASC
        LIMIT 1
    ),
    'direct'
)
WHERE a.state IN ('active', 'suspended')
  AND a.first_source IS NULL;

ALTER TABLE membership_seat_assignment
    DROP CONSTRAINT IF EXISTS ck_membership_seat_assignment_first_source;
ALTER TABLE membership_seat_assignment
    ADD CONSTRAINT ck_membership_seat_assignment_first_source CHECK (
        first_source IS NULL
        OR first_source IN ('direct', 'dept_auto', 'dept_login', 'external')
    );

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
    ));

COMMIT;
