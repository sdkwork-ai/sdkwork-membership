-- sdkwork:migration
-- id: 0015_membership_team_seat_claims
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Split an occupied commercial team-seat grant from the source claims
--   that support it (DIRECT, DEPT_AUTO, DEPT_LOGIN, EXTERNAL), add department
--   allocation policies and a per-subscription member blacklist. One occupied
--   grant per (subscription, member) stays the seat-count authority; claims
--   never count as seats. Backfills exactly the existing active/suspended
--   grants with a DIRECT claim — there are no legacy department policies, so
--   no other claim is invented.
-- reversible: true
-- rollback: down-migration (drops claims, policies and blacklist entries)
-- transactional: true
-- lock: lightweight (new tables + one audit CHECK constraint swap)
-- lock_timeout: 5s
-- statement_timeout: 60s

BEGIN;

-- 1. Department allocation policies bound to one subscription.
--    allocation_type is the policy trigger kind; the claim source type is
--    derived (auto -> dept_auto, login -> dept_login). Deleted policies remain
--    as history so a later reconcile can still attribute old claims.
CREATE TABLE IF NOT EXISTS membership_seat_policy (
    id                   TEXT NOT NULL,
    uuid                 VARCHAR(64),
    tenant_id            TEXT NOT NULL,
    organization_id      TEXT NOT NULL,
    subscription_id      TEXT NOT NULL,
    department_id        TEXT NOT NULL,
    allocation_type      TEXT NOT NULL,
    state                TEXT NOT NULL DEFAULT 'active',
    created_by_user_id   TEXT NOT NULL,
    created_at           TIMESTAMPTZ NOT NULL,
    updated_at           TIMESTAMPTZ NOT NULL,
    deleted_at           TIMESTAMPTZ,
    deleted_by_user_id   TEXT,
    version              BIGINT NOT NULL DEFAULT 0,
    CONSTRAINT pk_membership_seat_policy PRIMARY KEY (id),
    CONSTRAINT ck_membership_seat_policy_allocation_type CHECK (
        allocation_type IN ('auto', 'login')
    ),
    CONSTRAINT ck_membership_seat_policy_state CHECK (state IN ('active', 'deleted'))
);

CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_seat_policy_uuid
    ON membership_seat_policy (uuid);
-- One active policy per (subscription, department, allocation type). A parent
-- and child department may both hold a policy of the same type only when the
-- child was created first (and an ancestor-first creation is rejected by the
-- repository's IAM-closure hierarchy check); a different allocation type may
-- coexist at any level, including the same department.
CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_seat_policy_active_department
    ON membership_seat_policy (tenant_id, subscription_id, department_id, allocation_type)
    WHERE state = 'active';
CREATE INDEX IF NOT EXISTS idx_membership_seat_policy_subscription
    ON membership_seat_policy (tenant_id, subscription_id, state, allocation_type);

-- 2. Per-subscription member blacklist. A blacklisted member may not gain any
--    new DIRECT / department / LOGIN / external claim in this pool. The entry
--    is removed (state = 'removed') rather than deleted, keeping the audit.
CREATE TABLE IF NOT EXISTS membership_seat_blacklist (
    id                  TEXT NOT NULL,
    uuid                VARCHAR(64),
    tenant_id           TEXT NOT NULL,
    organization_id     TEXT NOT NULL,
    subscription_id     TEXT NOT NULL,
    user_id             TEXT NOT NULL,
    reason              TEXT,
    state               TEXT NOT NULL DEFAULT 'active',
    added_by_user_id    TEXT NOT NULL,
    added_at            TIMESTAMPTZ NOT NULL,
    removed_by_user_id  TEXT,
    removed_at          TIMESTAMPTZ,
    created_at          TIMESTAMPTZ NOT NULL,
    updated_at          TIMESTAMPTZ NOT NULL,
    version             BIGINT NOT NULL DEFAULT 0,
    CONSTRAINT pk_membership_seat_blacklist PRIMARY KEY (id),
    CONSTRAINT ck_membership_seat_blacklist_state CHECK (state IN ('active', 'removed'))
);

CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_seat_blacklist_uuid
    ON membership_seat_blacklist (uuid);
CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_seat_blacklist_active_user
    ON membership_seat_blacklist (tenant_id, subscription_id, user_id)
    WHERE state = 'active';
CREATE INDEX IF NOT EXISTS idx_membership_seat_blacklist_subscription
    ON membership_seat_blacklist (tenant_id, subscription_id, state, user_id);

-- 3. Source claims. A claim belongs to exactly one occupied grant and carries
--    only the support-source facts (source type, policy, member department at
--    claim time). Multiple active claims may support one grant; the claims are
--    never counted as seats.
--
--    Lifecycle:
--      active   — currently supports an occupied (active or suspended) grant;
--      released — closed by an explicit single-seat release (only DIRECT, or
--                 the released LOGIN source; the LOGIN policy stays active);
--      revoked  — closed by a system/policy/member/blacklist source loss.
--    Released/revoked rows stay as history so a released LOGIN claim remains
--    recorded and the next login trigger may occupy a new grant.
CREATE TABLE IF NOT EXISTS membership_seat_source_claim (
    id                TEXT NOT NULL,
    uuid              VARCHAR(64),
    tenant_id         TEXT NOT NULL,
    organization_id   TEXT NOT NULL,
    subscription_id   TEXT NOT NULL,
    assignment_id     TEXT NOT NULL,
    user_id           TEXT NOT NULL,
    source_type       TEXT NOT NULL,
    policy_id         TEXT,
    department_id     TEXT,
    state             TEXT NOT NULL DEFAULT 'active',
    created_at        TIMESTAMPTZ NOT NULL,
    updated_at        TIMESTAMPTZ NOT NULL,
    closed_at         TIMESTAMPTZ,
    close_reason      TEXT,
    CONSTRAINT pk_membership_seat_source_claim PRIMARY KEY (id),
    CONSTRAINT ck_membership_seat_source_claim_type CHECK (
        source_type IN ('direct', 'dept_auto', 'dept_login', 'external')
    ),
    CONSTRAINT ck_membership_seat_source_claim_state CHECK (
        state IN ('active', 'released', 'revoked')
    ),
    CONSTRAINT ck_membership_seat_source_claim_policy CHECK (
        (source_type IN ('dept_auto', 'dept_login') AND policy_id IS NOT NULL)
        OR (source_type IN ('direct', 'external') AND policy_id IS NULL)
    ),
    CONSTRAINT ck_membership_seat_source_claim_department CHECK (
        (source_type IN ('dept_auto', 'dept_login') AND department_id IS NOT NULL)
        OR (source_type IN ('direct', 'external') AND department_id IS NULL)
    )
);

CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_seat_source_claim_uuid
    ON membership_seat_source_claim (uuid);
-- Claim identity for an occupied grant: at most one active DIRECT claim, and
-- at most one active claim per (grant, source type, policy). A member with two
-- applicable policies keeps two claims on the same grant and still one seat.
CREATE UNIQUE INDEX IF NOT EXISTS uk_membership_seat_source_claim_active
    ON membership_seat_source_claim (
        tenant_id, subscription_id, assignment_id, source_type, COALESCE(policy_id, '')
    )
    WHERE state = 'active';
CREATE INDEX IF NOT EXISTS idx_membership_seat_source_claim_subscription
    ON membership_seat_source_claim (tenant_id, subscription_id, state, user_id);
CREATE INDEX IF NOT EXISTS idx_membership_seat_source_claim_policy
    ON membership_seat_source_claim (tenant_id, subscription_id, policy_id, state);

-- 4. Audit vocabulary for policy lifecycle, blacklist and source-claim changes.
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

-- 5. Explicit backfill: every occupied grant that exists now was created by a
--    manual/direct assignment (department policies did not exist before this
--    migration). Only those rows receive a DIRECT claim; revoked history and
--    never-assigned members are untouched. Suspended grants keep their claim
--    because they still occupy capacity.
INSERT INTO membership_seat_source_claim
    (id, uuid, tenant_id, organization_id, subscription_id, assignment_id,
     user_id, source_type, policy_id, department_id, state, created_at,
     updated_at, closed_at, close_reason)
SELECT
    a.id || ':direct',
    md5(a.id || ':direct'),
    a.tenant_id,
    a.organization_id,
    a.subscription_id,
    a.id,
    a.user_id,
    'direct',
    NULL,
    NULL,
    'active',
    a.assigned_at,
    a.assigned_at,
    NULL,
    NULL
FROM membership_seat_assignment a
WHERE a.state IN ('active', 'suspended')
  AND NOT EXISTS (
      SELECT 1
      FROM membership_seat_source_claim c
      WHERE c.tenant_id = a.tenant_id
        AND c.subscription_id = a.subscription_id
        AND c.assignment_id = a.id
        AND c.source_type = 'direct'
        AND c.state = 'active'
  );

COMMIT;
