-- sdkwork:migration
-- id: 0022_membership_bulk_release_idempotency_and_refund_credit_cap
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Reverse the bulk-release receipt table and refund cap marker.
--   `shrink_id` stays nullable: older shrink obligations keep their unique
--   key, and narrowing the column again would discard refund rows instead of
--   letting the operator keep an append-only audit trail.
-- reversible: true
-- rollback: forward migration 0022 up re-applies this change
-- transactional: true
-- lock: lightweight
-- lock_timeout: 5s
-- statement_timeout: 60s

BEGIN;

DROP INDEX IF EXISTS uk_membership_team_credit_cap_refund;
DROP INDEX IF EXISTS idx_membership_team_credit_cap_refund;
ALTER TABLE membership_team_credit_cap_posting
    DROP COLUMN IF EXISTS refund_receipt_id;

DROP TABLE IF EXISTS membership_team_seat_bulk_release;

COMMIT;
