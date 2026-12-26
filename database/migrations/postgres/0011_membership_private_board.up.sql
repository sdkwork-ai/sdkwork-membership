-- sdkwork:migration
-- id: 0011_membership_private_board
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Add the private board membership audience (`board`) and its catalog:
--   one annual package, the private-board member qualification, the community
--   access capability shared with angel members, and the board program switch.
--   Also extends the audience CHECK vocabulary and folds the earlier
--   angel-only program table into the generic tenant+audience table.
-- reversible: true
-- rollback: down-migration 0011_membership_private_board.down.sql; refuses
--   while a board subscription or a board/community grant exists.
-- transactional: true
-- lock: lightweight
-- lock_timeout: 5s
-- statement_timeout: 60s

BEGIN;

-- ---------------------------------------------------------------------------
-- 1. Program table: generic (tenant, audience) switch.
-- ---------------------------------------------------------------------------
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.tables
        WHERE table_schema = current_schema()
          AND table_name = 'membership_catalog_program'
    ) THEN
        CREATE TABLE membership_catalog_program (
            id              TEXT NOT NULL,
            tenant_id       TEXT NOT NULL,
            organization_id TEXT NOT NULL DEFAULT '0',
            audience        TEXT NOT NULL DEFAULT 'angel',
            enabled         BOOLEAN NOT NULL DEFAULT TRUE,
            version         BIGINT NOT NULL DEFAULT 0,
            created_at      TIMESTAMPTZ NOT NULL,
            updated_at      TIMESTAMPTZ NOT NULL,
            CONSTRAINT pk_membership_catalog_program PRIMARY KEY (id),
            CONSTRAINT uk_membership_catalog_program_audience UNIQUE (tenant_id, organization_id, audience),
            CONSTRAINT ck_membership_catalog_program_audience CHECK (audience IN ('angel', 'board'))
        );
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        JOIN pg_class t ON t.oid = c.conrelid
        JOIN pg_namespace n ON n.oid = t.relnamespace
        WHERE n.nspname = current_schema()
          AND t.relname = 'membership_catalog_program'
          AND c.conname = 'uk_membership_catalog_program_audience'
    ) THEN
        ALTER TABLE membership_catalog_program
            DROP CONSTRAINT IF EXISTS uk_membership_angel_program_tenant;
        ALTER TABLE membership_catalog_program
            ADD CONSTRAINT uk_membership_catalog_program_audience
            UNIQUE (tenant_id, organization_id, audience);
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = current_schema()
          AND table_name = 'membership_catalog_program'
          AND column_name = 'wecom_qr_url'
    ) THEN
        ALTER TABLE membership_catalog_program
            ADD COLUMN wecom_qr_url TEXT;
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = current_schema()
          AND table_name = 'membership_catalog_program'
          AND column_name = 'wecom_id'
    ) THEN
        ALTER TABLE membership_catalog_program
            ADD COLUMN wecom_id TEXT;
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = current_schema()
          AND table_name = 'membership_catalog_program'
          AND column_name = 'contact_note'
    ) THEN
        ALTER TABLE membership_catalog_program
            ADD COLUMN contact_note TEXT;
    END IF;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        JOIN pg_class t ON t.oid = c.conrelid
        JOIN pg_namespace n ON n.oid = t.relnamespace
        WHERE n.nspname = current_schema()
          AND t.relname = 'membership_catalog_program'
          AND c.conname = 'ck_membership_catalog_program_audience'
    ) THEN
        ALTER TABLE membership_catalog_program
            ADD CONSTRAINT ck_membership_catalog_program_audience
            CHECK (audience IN ('angel', 'board'));
    END IF;

    -- Fold an environment that applied the earlier angel-only table into the
    -- generic table before the board rows are inserted.
    IF EXISTS (
        SELECT 1 FROM information_schema.tables
        WHERE table_schema = current_schema()
          AND table_name = 'membership_angel_program'
    ) THEN
        IF NOT EXISTS (
            SELECT 1 FROM information_schema.columns
            WHERE table_schema = current_schema()
              AND table_name = 'membership_angel_program'
              AND column_name = 'audience'
        ) THEN
            ALTER TABLE membership_angel_program
                ADD COLUMN audience TEXT NOT NULL DEFAULT 'angel';
        END IF;
        INSERT INTO membership_catalog_program (
            id, tenant_id, organization_id, audience, enabled, version,
            created_at, updated_at
        )
        SELECT id, tenant_id, organization_id, 'angel', enabled, version,
               created_at, updated_at
        FROM membership_angel_program
        ON CONFLICT (tenant_id, organization_id, audience) DO UPDATE SET
            enabled = EXCLUDED.enabled,
            version = EXCLUDED.version,
            updated_at = EXCLUDED.updated_at;
        DROP TABLE membership_angel_program;
    END IF;
END $$;

-- ---------------------------------------------------------------------------
-- 2. Audience vocabulary: `board` joins the catalog audience.
-- ---------------------------------------------------------------------------
ALTER TABLE membership_plan DROP CONSTRAINT IF EXISTS ck_membership_plan_audience;
ALTER TABLE membership_plan
    ADD CONSTRAINT ck_membership_plan_audience
    CHECK (audience IN ('personal', 'team', 'angel', 'board'));

ALTER TABLE membership_package_group DROP CONSTRAINT IF EXISTS ck_membership_package_group_audience;
ALTER TABLE membership_package_group
    ADD CONSTRAINT ck_membership_package_group_audience
    CHECK (audience IN ('personal', 'team', 'angel', 'board'));

ALTER TABLE membership_package DROP CONSTRAINT IF EXISTS ck_membership_package_audience;
ALTER TABLE membership_package
    ADD CONSTRAINT ck_membership_package_audience
    CHECK (audience IN ('personal', 'team', 'angel', 'board'));

-- ---------------------------------------------------------------------------
-- 3. Private board qualification and benefit vocabulary.
-- ---------------------------------------------------------------------------
INSERT INTO membership_qualification_definition (
    id, uuid, tenant_id, organization_id, qualification_code, name,
    qualification_type, description, status, created_at, updated_at
) VALUES
    ('qualification-definition-private-board-member', NULL, '100001', '0', 'private_board_member', 'Private board member', 'membership', 'Private board membership: the holder is a verified member of the private board community.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
    ('qualification-definition-private-board-community-access', NULL, '100001', '0', 'private_board_community_access', 'Private board community access', 'service', 'Allows the holder to join the private board community. Granted to board members and every angel tier.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (tenant_id, organization_id, qualification_code) DO UPDATE SET
    name = EXCLUDED.name,
    qualification_type = EXCLUDED.qualification_type,
    description = EXCLUDED.description,
    status = EXCLUDED.status,
    updated_at = EXCLUDED.updated_at;

INSERT INTO membership_benefit_definition (
    id, uuid, tenant_id, organization_id, benefit_code, name, benefit_type,
    value_unit, measurement_type, description, status, created_at, updated_at
) VALUES
    ('benefit-definition-private-board-community-access', NULL, '100001', '0', 'private_board_community_access', 'Private board community access', 'service', 'access', 'eligibility', 'Join the private board community and its verified member network.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
    ('benefit-definition-private-board-closed-door', NULL, '100001', '0', 'private_board_closed_door', 'Private board closed-door sessions', 'service', 'session', 'text', 'Quarterly closed-door private board sessions.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
    ('benefit-definition-private-board-peer-advisory', NULL, '100001', '0', 'private_board_peer_advisory', 'Peer advisory', 'service', 'session', 'text', 'Monthly peer advisory with other private board members.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
    ('benefit-definition-private-board-resource-network', NULL, '100001', '0', 'private_board_resource_network', 'Resource network', 'service', 'network', 'text', 'Investment, supply-chain, and talent introductions inside the private board network.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
    ('benefit-definition-private-board-dedicated-service', NULL, '100001', '0', 'private_board_dedicated_service', 'Dedicated member service', 'service', 'service', 'text', 'A named membership manager for the private board account.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (tenant_id, organization_id, benefit_code) DO UPDATE SET
    name = EXCLUDED.name,
    benefit_type = EXCLUDED.benefit_type,
    value_unit = EXCLUDED.value_unit,
    measurement_type = EXCLUDED.measurement_type,
    description = EXCLUDED.description,
    status = EXCLUDED.status,
    updated_at = EXCLUDED.updated_at;

-- ---------------------------------------------------------------------------
-- 4. Private board plan, version, rights, and sellable package.
-- ---------------------------------------------------------------------------
INSERT INTO membership_plan (
    id, tenant_id, organization_id, category, audience, plan_no, plan_code, name,
    rank, gift_quota_amount, max_members, description, sort_weight, status,
    created_at, updated_at
) VALUES
    ('plan-board', '100001', '0', 'community', 'board', 'board-member', 'board_member', 'Private Board Member', 20, 0, 50, 'Private board membership: join the private board community, quarterly closed-door sessions, peer advisory, and resource introductions.', 30, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
    category = EXCLUDED.category,
    audience = EXCLUDED.audience,
    plan_no = EXCLUDED.plan_no,
    plan_code = EXCLUDED.plan_code,
    name = EXCLUDED.name,
    rank = EXCLUDED.rank,
    gift_quota_amount = EXCLUDED.gift_quota_amount,
    max_members = EXCLUDED.max_members,
    description = EXCLUDED.description,
    sort_weight = EXCLUDED.sort_weight,
    status = EXCLUDED.status,
    updated_at = EXCLUDED.updated_at;

INSERT INTO membership_plan_version (
    id, tenant_id, organization_id, plan_id, version_no, title, description,
    lifecycle_status, effective_from, published_at, created_at, updated_at
) VALUES
    ('plan-board-v1', '100001', '0', 'plan-board', 'v1', 'Private Board Member', 'Private board membership: community access, closed-door sessions, peer advisory, and resource introductions.', 'published', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
    title = EXCLUDED.title,
    description = EXCLUDED.description,
    lifecycle_status = EXCLUDED.lifecycle_status,
    updated_at = EXCLUDED.updated_at;

DELETE FROM membership_plan_qualification WHERE plan_id = 'plan-board';
DELETE FROM membership_plan_benefit WHERE plan_id = 'plan-board';

INSERT INTO membership_plan_qualification (
    id, tenant_id, organization_id, plan_id, plan_version_id, qualification_id,
    qualification_code, sort_weight, status, created_at, updated_at
) VALUES
    ('plan-board-v1-qualification-1', '100001', '0', 'plan-board', 'plan-board-v1', 'qualification-definition-private-board-member', 'private_board_member', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
    ('plan-board-v1-qualification-2', '100001', '0', 'plan-board', 'plan-board-v1', 'qualification-definition-private-board-community-access', 'private_board_community_access', 2, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
    qualification_id = EXCLUDED.qualification_id,
    qualification_code = EXCLUDED.qualification_code,
    sort_weight = EXCLUDED.sort_weight,
    status = EXCLUDED.status,
    updated_at = EXCLUDED.updated_at;

INSERT INTO membership_plan_benefit (
    id, tenant_id, organization_id, plan_id, plan_version_id, benefit_id, benefit_code,
    grant_quantity, grant_period, usage_policy, sort_weight, status, created_at, updated_at
) VALUES
    ('plan-board-v1-benefit-community', '100001', '0', 'plan-board', 'plan-board-v1', 'benefit-definition-private-board-community-access', 'private_board_community_access', 'included', NULL, 'included', 10, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
    ('plan-board-v1-benefit-closed-door', '100001', '0', 'plan-board', 'plan-board-v1', 'benefit-definition-private-board-closed-door', 'private_board_closed_door', 'included', NULL, 'included', 11, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
    ('plan-board-v1-benefit-peer-advisory', '100001', '0', 'plan-board', 'plan-board-v1', 'benefit-definition-private-board-peer-advisory', 'private_board_peer_advisory', 'included', NULL, 'included', 12, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
    ('plan-board-v1-benefit-resource-network', '100001', '0', 'plan-board', 'plan-board-v1', 'benefit-definition-private-board-resource-network', 'private_board_resource_network', 'included', NULL, 'included', 13, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
    ('plan-board-v1-benefit-dedicated-service', '100001', '0', 'plan-board', 'plan-board-v1', 'benefit-definition-private-board-dedicated-service', 'private_board_dedicated_service', 'included', NULL, 'included', 14, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
    benefit_id = EXCLUDED.benefit_id,
    benefit_code = EXCLUDED.benefit_code,
    grant_quantity = EXCLUDED.grant_quantity,
    grant_period = EXCLUDED.grant_period,
    usage_policy = EXCLUDED.usage_policy,
    sort_weight = EXCLUDED.sort_weight,
    status = EXCLUDED.status,
    updated_at = EXCLUDED.updated_at;

INSERT INTO membership_package_group (
    id, tenant_id, organization_id, category, audience, external_id, group_no, name,
    description, billing_cycle, duration_days, display_channel, sort_weight, status,
    created_at, updated_at
) VALUES
    ('package-group-board-annual', '100001', '0', 'community', 'board', 801, 'board-annual', 'Private board membership', 'One-year private board community membership', 'once', 365, 'all', 30, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
    category = EXCLUDED.category,
    audience = EXCLUDED.audience,
    external_id = EXCLUDED.external_id,
    group_no = EXCLUDED.group_no,
    name = EXCLUDED.name,
    description = EXCLUDED.description,
    billing_cycle = EXCLUDED.billing_cycle,
    duration_days = EXCLUDED.duration_days,
    display_channel = EXCLUDED.display_channel,
    sort_weight = EXCLUDED.sort_weight,
    status = EXCLUDED.status,
    updated_at = EXCLUDED.updated_at;

INSERT INTO membership_package (
    id, tenant_id, organization_id, category, audience, external_id, package_no,
    package_group_id, plan_id, plan_version_id, sku_id, name, description,
    price_amount, original_price_amount, currency_code, price_unit, seat_min, seat_max,
    seat_points_amount, point_amount, duration_days, recurrence_cycle, sort_weight,
    recommended, status, tags, created_at, updated_at
) VALUES
    ('package-board-annual', '100001', '0', 'community', 'board', 811, 'board-annual', 'package-group-board-annual', 'plan-board', 'plan-board-v1', 'sku-board-annual', 'Private Board Membership', 'One-year private board membership: community access, closed-door sessions, peer advisory, and resource introductions.', '29800', '29800', 'CNY', 'package', 1, 1, 0, 0, 365, 'once', 20, 1, 'active', '["board","community","annual"]'::jsonb, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
    category = EXCLUDED.category,
    audience = EXCLUDED.audience,
    external_id = EXCLUDED.external_id,
    package_no = EXCLUDED.package_no,
    package_group_id = EXCLUDED.package_group_id,
    plan_id = EXCLUDED.plan_id,
    plan_version_id = EXCLUDED.plan_version_id,
    sku_id = EXCLUDED.sku_id,
    name = EXCLUDED.name,
    description = EXCLUDED.description,
    price_amount = EXCLUDED.price_amount,
    original_price_amount = EXCLUDED.original_price_amount,
    currency_code = EXCLUDED.currency_code,
    price_unit = EXCLUDED.price_unit,
    duration_days = EXCLUDED.duration_days,
    recurrence_cycle = EXCLUDED.recurrence_cycle,
    sort_weight = EXCLUDED.sort_weight,
    recommended = EXCLUDED.recommended,
    status = EXCLUDED.status,
    tags = EXCLUDED.tags,
    updated_at = EXCLUDED.updated_at;

-- Program switches: the board program is on by default; the angel row is only
-- created when a tenant already saved a setting.
INSERT INTO membership_catalog_program (
    id, tenant_id, organization_id, audience, enabled, version, created_at, updated_at
) VALUES
    ('membership-catalog-program-board-100001', '100001', '0', 'board', TRUE, 0, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (tenant_id, organization_id, audience) DO NOTHING;

-- ---------------------------------------------------------------------------
-- 5. Angel members may join the private board community.
-- ---------------------------------------------------------------------------
INSERT INTO membership_plan_qualification (
    id, tenant_id, organization_id, plan_id, plan_version_id, qualification_id,
    qualification_code, sort_weight, status, created_at, updated_at
) VALUES
    ('plan-angel-observer-v1-qualification-board-community', '100001', '0', 'plan-angel-observer', 'plan-angel-observer-v1', 'qualification-definition-private-board-community-access', 'private_board_community_access', 4, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
    ('plan-angel-lead-v1-qualification-board-community', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'qualification-definition-private-board-community-access', 'private_board_community_access', 4, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
    ('plan-angel-partner-v1-qualification-board-community', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'qualification-definition-private-board-community-access', 'private_board_community_access', 4, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
    qualification_id = EXCLUDED.qualification_id,
    qualification_code = EXCLUDED.qualification_code,
    sort_weight = EXCLUDED.sort_weight,
    status = EXCLUDED.status,
    updated_at = EXCLUDED.updated_at;

INSERT INTO membership_plan_benefit (
    id, tenant_id, organization_id, plan_id, plan_version_id, benefit_id, benefit_code,
    grant_quantity, grant_period, usage_policy, sort_weight, status, created_at, updated_at
) VALUES
    ('plan-angel-observer-v1-benefit-board-community', '100001', '0', 'plan-angel-observer', 'plan-angel-observer-v1', 'benefit-definition-private-board-community-access', 'private_board_community_access', 'included', NULL, 'included', 13, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
    ('plan-angel-lead-v1-benefit-board-community', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'benefit-definition-private-board-community-access', 'private_board_community_access', 'included', NULL, 'included', 13, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
    ('plan-angel-partner-v1-benefit-board-community', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'benefit-definition-private-board-community-access', 'private_board_community_access', 'included', NULL, 'included', 13, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
    benefit_id = EXCLUDED.benefit_id,
    benefit_code = EXCLUDED.benefit_code,
    grant_quantity = EXCLUDED.grant_quantity,
    usage_policy = EXCLUDED.usage_policy,
    sort_weight = EXCLUDED.sort_weight,
    status = EXCLUDED.status,
    updated_at = EXCLUDED.updated_at;

COMMIT;
