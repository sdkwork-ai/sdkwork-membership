-- sdkwork:migration
-- id: 0010_membership_angel_tiers
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Re-cut the angel membership catalog from annual/single-payment
--   packages into the three product tiers (Standard / Gold / Diamond) whose
--   rights differ by exit round, next-round co-investment, and the company
--   priority repurchase right. Existing plan rows keep their ids so historic
--   subscriptions and qualification grants stay attached.
-- reversible: true
-- rollback: down-migration 0010_membership_angel_tiers.down.sql; refuses while
--   a new tier package has been sold or a new tier right has been granted.
-- transactional: true
-- lock: lightweight
-- lock_timeout: 5s
-- statement_timeout: 60s

BEGIN;

DO $$
BEGIN
    -- Per-tier headcount caps live on the plan. New databases already carry the
    -- column from the baseline; older ones gain it here before the tier rows
    -- are rewritten.
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_name = 'membership_plan'
          AND column_name = 'max_members'
    ) THEN
        ALTER TABLE membership_plan
            ADD COLUMN max_members INTEGER NOT NULL DEFAULT 0;
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ck_membership_plan_max_members'
    ) THEN
        ALTER TABLE membership_plan
            ADD CONSTRAINT ck_membership_plan_max_members CHECK (max_members >= 0);
    END IF;

    -- Only transform an environment that still carries the old angel catalog.
    -- A fresh database seeds the new tiers directly from 003_angel_catalog.sql.
    IF NOT EXISTS (
        SELECT 1 FROM membership_plan
        WHERE id = 'plan-angel-observer'
          AND plan_no = 'angel-observer'
    ) THEN
        RETURN;
    END IF;

    -- -----------------------------------------------------------------------
    -- 1. Tier plans: Standard / Gold / Diamond.
    -- -----------------------------------------------------------------------
    UPDATE membership_plan
    SET plan_no = 'angel-standard',
        plan_code = 'angel_standard',
        name = 'Angel Standard',
        rank = 10,
        gift_quota_amount = 0,
        max_members = 100,
        description = 'Ordinary angel membership: angel-investor qualification, may exit at Series A, no next-round co-investment right.',
        sort_weight = 20,
        status = 'active',
        updated_at = CURRENT_TIMESTAMP
    WHERE id = 'plan-angel-observer';

    UPDATE membership_plan
    SET plan_no = 'angel-gold',
        plan_code = 'angel_gold',
        name = 'Angel Gold',
        rank = 11,
        gift_quota_amount = 20000,
        max_members = 50,
        description = 'Gold angel membership: may exit at Series B, no next-round co-investment right, company priority repurchase right included.',
        sort_weight = 21,
        status = 'active',
        updated_at = CURRENT_TIMESTAMP
    WHERE id = 'plan-angel-lead';

    UPDATE membership_plan
    SET plan_no = 'angel-diamond',
        plan_code = 'angel_diamond',
        name = 'Angel Diamond',
        rank = 12,
        gift_quota_amount = 100000,
        max_members = 20,
        description = 'Diamond angel membership: may exit at Series C, next-round co-investment right and company priority repurchase right included.',
        sort_weight = 22,
        status = 'active',
        updated_at = CURRENT_TIMESTAMP
    WHERE id = 'plan-angel-partner';

    UPDATE membership_plan_version
    SET title = 'Angel Standard',
        description = 'Ordinary angel membership: may exit at Series A, no next-round co-investment right.',
        updated_at = CURRENT_TIMESTAMP
    WHERE id = 'plan-angel-observer-v1';

    UPDATE membership_plan_version
    SET title = 'Angel Gold',
        description = 'Gold angel membership: may exit at Series B, company priority repurchase right, no next-round co-investment right.',
        updated_at = CURRENT_TIMESTAMP
    WHERE id = 'plan-angel-lead-v1';

    UPDATE membership_plan_version
    SET title = 'Angel Diamond',
        description = 'Diamond angel membership: may exit at Series C, next-round co-investment right and company priority repurchase right.',
        updated_at = CURRENT_TIMESTAMP
    WHERE id = 'plan-angel-partner-v1';

    -- -----------------------------------------------------------------------
    -- 2. Right vocabulary.
    -- -----------------------------------------------------------------------
    INSERT INTO membership_qualification_definition (
        id, uuid, tenant_id, organization_id, qualification_code, name,
        qualification_type, description, status, created_at, updated_at
    ) VALUES
        ('qualification-definition-angel-next-round-co-invest-right', NULL, '100001', '0', 'angel_next_round_co_invest_right', 'Next-round co-investment right', 'investor', 'Allows the holder to co-invest in the next financing round of the platform-hosted project. Diamond angel members only.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('qualification-definition-angel-company-priority-repurchase', NULL, '100001', '0', 'angel_company_priority_repurchase', 'Company priority repurchase right', 'investor', 'The company holds a priority repurchase right over the holder''s angel interest at the agreed exit round. Gold and Diamond angel members.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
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
        ('benefit-definition-angel-exit-round', NULL, '100001', '0', 'angel_exit_round', 'Exit option round', 'service', 'round', 'text', 'The financing round at which the holder may exit the angel membership position; exit is an option, not a forced redemption.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('benefit-definition-angel-next-round-co-invest', NULL, '100001', '0', 'angel_next_round_co_invest', 'Next-round co-investment', 'service', 'eligibility', 'text', 'Whether the tier may co-invest in the next financing round.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('benefit-definition-angel-priority-repurchase', NULL, '100001', '0', 'angel_priority_repurchase', 'Company priority repurchase', 'service', 'eligibility', 'text', 'Whether the company holds a priority repurchase right over the angel interest.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
    ON CONFLICT (tenant_id, organization_id, benefit_code) DO UPDATE SET
        name = EXCLUDED.name,
        benefit_type = EXCLUDED.benefit_type,
        value_unit = EXCLUDED.value_unit,
        measurement_type = EXCLUDED.measurement_type,
        description = EXCLUDED.description,
        status = EXCLUDED.status,
        updated_at = EXCLUDED.updated_at;

    -- Replace the version bindings; historic qualification grants are
    -- snapshots and keep the rights they were issued with.
    DELETE FROM membership_plan_qualification
    WHERE plan_id IN ('plan-angel-observer', 'plan-angel-lead', 'plan-angel-partner');

    DELETE FROM membership_plan_benefit
    WHERE plan_id IN ('plan-angel-observer', 'plan-angel-lead', 'plan-angel-partner');

    INSERT INTO membership_plan_qualification (
        id, tenant_id, organization_id, plan_id, plan_version_id, qualification_id,
        qualification_code, sort_weight, status, created_at, updated_at
    ) VALUES
        ('plan-angel-observer-v1-qualification-1', '100001', '0', 'plan-angel-observer', 'plan-angel-observer-v1', 'qualification-definition-angel-investor-qualification', 'angel_investor_qualification', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-lead-v1-qualification-1', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'qualification-definition-angel-investor-qualification', 'angel_investor_qualification', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-lead-v1-qualification-2', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'qualification-definition-angel-company-priority-repurchase', 'angel_company_priority_repurchase', 2, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-partner-v1-qualification-1', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'qualification-definition-angel-investor-qualification', 'angel_investor_qualification', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-partner-v1-qualification-2', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'qualification-definition-angel-next-round-co-invest-right', 'angel_next_round_co_invest_right', 2, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-partner-v1-qualification-3', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'qualification-definition-angel-company-priority-repurchase', 'angel_company_priority_repurchase', 3, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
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
        ('plan-angel-observer-v1-benefit-exit-round', '100001', '0', 'plan-angel-observer', 'plan-angel-observer-v1', 'benefit-definition-angel-exit-round', 'angel_exit_round', 'A', NULL, 'included', 10, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-observer-v1-benefit-next-round-co-invest', '100001', '0', 'plan-angel-observer', 'plan-angel-observer-v1', 'benefit-definition-angel-next-round-co-invest', 'angel_next_round_co_invest', 'none', NULL, 'not_included', 11, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-observer-v1-benefit-priority-repurchase', '100001', '0', 'plan-angel-observer', 'plan-angel-observer-v1', 'benefit-definition-angel-priority-repurchase', 'angel_priority_repurchase', 'none', NULL, 'not_included', 12, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-lead-v1-benefit-exit-round', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'benefit-definition-angel-exit-round', 'angel_exit_round', 'B', NULL, 'included', 10, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-lead-v1-benefit-next-round-co-invest', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'benefit-definition-angel-next-round-co-invest', 'angel_next_round_co_invest', 'none', NULL, 'not_included', 11, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-lead-v1-benefit-priority-repurchase', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'benefit-definition-angel-priority-repurchase', 'angel_priority_repurchase', 'included', NULL, 'included', 12, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-partner-v1-benefit-exit-round', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'benefit-definition-angel-exit-round', 'angel_exit_round', 'C', NULL, 'included', 10, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-partner-v1-benefit-next-round-co-invest', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'benefit-definition-angel-next-round-co-invest', 'angel_next_round_co_invest', 'included', NULL, 'included', 11, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-partner-v1-benefit-priority-repurchase', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'benefit-definition-angel-priority-repurchase', 'angel_priority_repurchase', 'included', NULL, 'included', 12, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
    ON CONFLICT (id) DO UPDATE SET
        benefit_id = EXCLUDED.benefit_id,
        benefit_code = EXCLUDED.benefit_code,
        grant_quantity = EXCLUDED.grant_quantity,
        grant_period = EXCLUDED.grant_period,
        usage_policy = EXCLUDED.usage_policy,
        sort_weight = EXCLUDED.sort_weight,
        status = EXCLUDED.status,
        updated_at = EXCLUDED.updated_at;

    -- -----------------------------------------------------------------------
    -- 3. One-time tier catalog; the annual/single-payment split is retired.
    -- -----------------------------------------------------------------------
    UPDATE membership_package_group
    SET status = 'disabled',
        updated_at = CURRENT_TIMESTAMP
    WHERE id IN ('package-group-angel-annual', 'package-group-angel-once');

    UPDATE membership_package
    SET status = 'disabled',
        updated_at = CURRENT_TIMESTAMP
    WHERE id IN (
        'package-angel-observer-annual',
        'package-angel-observer-once',
        'package-angel-lead-annual',
        'package-angel-lead-once',
        'package-angel-partner-annual',
        'package-angel-partner-once'
    );

    INSERT INTO membership_package_group (
        id, tenant_id, organization_id, category, audience, external_id, group_no, name,
        description, billing_cycle, duration_days, display_channel, sort_weight, status,
        created_at, updated_at
    ) VALUES
        ('package-group-angel-tiers', '100001', '0', 'investment', 'angel', 703, 'angel-tiers', 'Angel membership', 'One-time angel membership by tier', 'once', 1825, 'all', 20, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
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
        ('package-angel-standard', '100001', '0', 'investment', 'angel', 717, 'angel-standard', 'package-group-angel-tiers', 'plan-angel-observer', 'plan-angel-observer-v1', 'sku-angel-standard', 'Angel Standard', 'Ordinary angel membership: may exit at Series A, no next-round co-investment right, no gifted quota.', '12800', '12800', 'CNY', 'package', 1, 1, 0, 0, 1095, 'once', 10, 0, 'active', '["angel","standard","exit-a"]'::jsonb, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('package-angel-gold', '100001', '0', 'investment', 'angel', 718, 'angel-gold', 'package-group-angel-tiers', 'plan-angel-lead', 'plan-angel-lead-v1', 'sku-angel-gold', 'Angel Gold', 'Gold angel membership: may exit at Series B, company priority repurchase right, 20,000 gifted quota.', '49800', '49800', 'CNY', 'package', 1, 1, 0, 0, 1460, 'once', 11, 1, 'active', '["angel","gold","exit-b","repurchase","recommended"]'::jsonb, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('package-angel-diamond', '100001', '0', 'investment', 'angel', 719, 'angel-diamond', 'package-group-angel-tiers', 'plan-angel-partner', 'plan-angel-partner-v1', 'sku-angel-diamond', 'Angel Diamond', 'Diamond angel membership: may exit at Series C, next-round co-investment right, 100,000 gifted quota.', '238000', '238000', 'CNY', 'package', 1, 1, 0, 0, 1825, 'once', 12, 0, 'active', '["angel","diamond","exit-c","co-invest"]'::jsonb, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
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
END $$;

COMMIT;
