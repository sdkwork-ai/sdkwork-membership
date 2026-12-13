-- sdkwork:migration
-- id: 0013_membership_organization_id_canonical
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Canonicalize the organization column on team subscription rows.
--   Purchase-born bound rows stored the numeric projection of an
--   `iamorg-<uuid>` organization in `organization_id` while `subject_id`
--   carried the raw string; bind-rewritten rows store the string in both.
--   Cross-table joins/filters on organization_id therefore disagreed
--   depending on how a row was born. Bound organization rows now keep the
--   raw subject string in both columns (the numeric projection remains a
--   lossy subject-struct concern, never a stored key).
-- reversible: false
-- rollback: forward-fix (the numeric projection is not recoverable from the
--   canonical string by SQL alone; restoring it would reintroduce the split)
-- transactional: true
-- lock: lightweight (row updates on bound organization subscriptions only)
-- lock_timeout: 5s
-- statement_timeout: 60s

BEGIN;

UPDATE membership_subscription
SET organization_id = subject_id,
    updated_at = NOW()
WHERE subject_type = 'organization'
  AND subject_id <> ''
  AND organization_id <> subject_id;

UPDATE membership_period
SET organization_id = subject_id,
    updated_at = NOW()
WHERE subject_type = 'organization'
  AND subject_id <> ''
  AND organization_id <> subject_id;

COMMIT;
