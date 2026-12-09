-- sdkwork:migration
-- id: 0010_membership_angel_tiers
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Restore the annual/single-payment angel catalog and the old
--   qualification vocabulary. Refuses while a new tier package has been sold
--   or a new tier right has been granted, because those are issued rights and
--   are never rewritten by a schema rollback.
-- reversible: true
-- rollback: down-migration
-- transactional: true
-- lock: lightweight
-- lock_timeout: 5s
-- statement_timeout: 30s

BEGIN;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM membership_plan
        WHERE id = 'plan-angel-observer'
          AND plan_no = 'angel-standard'
    ) THEN
        RETURN;
    END IF;

    IF EXISTS (
        SELECT 1 FROM membership_subscription
        WHERE package_id IN (
            'package-angel-standard',
            'package-angel-gold',
            'package-angel-diamond'
        )
    ) THEN
        RAISE EXCEPTION 'cannot roll back 0010: angel tier packages have been sold';
    END IF;

    IF EXISTS (
        SELECT 1 FROM membership_qualification_grant
        WHERE qualification_code IN (
            'angel_next_round_co_invest_right',
            'angel_company_priority_repurchase'
        )
    ) THEN
        RAISE EXCEPTION 'cannot roll back 0010: angel tier rights have been granted';
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM membership_qualification_definition
        WHERE qualification_code = 'angel_co_invest_right'
    ) THEN
        RAISE EXCEPTION 'cannot roll back 0010: legacy angel qualification definitions are absent';
    END IF;

    -- Remove the tier bindings before restoring the legacy ones.
    DELETE FROM membership_plan_benefit
    WHERE plan_version_id IN (
        'plan-angel-observer-v1',
        'plan-angel-lead-v1',
        'plan-angel-partner-v1'
    );

    DELETE FROM membership_plan_qualification
    WHERE plan_version_id IN (
        'plan-angel-observer-v1',
        'plan-angel-lead-v1',
        'plan-angel-partner-v1'
    );

    INSERT INTO membership_plan_qualification (
        id, tenant_id, organization_id, plan_id, plan_version_id, qualification_id,
        qualification_code, sort_weight, status, created_at, updated_at
    ) VALUES
        ('plan-angel-observer-v1-qualification-1', '100001', '0', 'plan-angel-observer', 'plan-angel-observer-v1', 'qualification-definition-angel-investor-qualification', 'angel_investor_qualification', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-lead-v1-qualification-1', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'qualification-definition-angel-investor-qualification', 'angel_investor_qualification', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-lead-v1-qualification-2', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'qualification-definition-angel-co-invest-right', 'angel_co_invest_right', 2, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-partner-v1-qualification-1', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'qualification-definition-angel-investor-qualification', 'angel_investor_qualification', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-partner-v1-qualification-2', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'qualification-definition-angel-co-invest-right', 'angel_co_invest_right', 2, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
        ('plan-angel-partner-v1-qualification-3', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'qualification-definition-angel-lead-invest-right', 'angel_lead_invest_right', 3, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
    ON CONFLICT (id) DO UPDATE SET
        qualification_id = EXCLUDED.qualification_id,
        qualification_code = EXCLUDED.qualification_code,
        sort_weight = EXCLUDED.sort_weight,
        status = EXCLUDED.status,
        updated_at = EXCLUDED.updated_at;

    -- Drop the tier catalog and restore the legacy one-time/annual packages.
    DELETE FROM membership_package
    WHERE id IN (
        'package-angel-standard',
        'package-angel-gold',
        'package-angel-diamond'
    );

    DELETE FROM membership_package_group
    WHERE id = 'package-group-angel-tiers';

    UPDATE membership_package_group
    SET status = 'active',
        updated_at = CURRENT_TIMESTAMP
    WHERE id IN ('package-group-angel-annual', 'package-group-angel-once');

    UPDATE membership_package
    SET status = 'active',
        updated_at = CURRENT_TIMESTAMP
    WHERE id IN (
        'package-angel-observer-annual',
        'package-angel-observer-once',
        'package-angel-lead-annual',
        'package-angel-lead-once',
        'package-angel-partner-annual',
        'package-angel-partner-once'
    );

    -- Restore the legacy plan names, terms, and gift quotas.
    UPDATE membership_plan
    SET plan_no = 'angel-observer',
        plan_code = 'angel_observer',
        name = 'Angel Observer',
        rank = 10,
        gift_quota_amount = 0,
        description = 'Entry angel membership. Purchases the angel-investor qualification only; no gift quota is included by default.',
        sort_weight = 20,
        status = 'active',
        updated_at = CURRENT_TIMESTAMP
    WHERE id = 'plan-angel-observer';

    UPDATE membership_plan
    SET plan_no = 'angel-lead',
        plan_code = 'angel_lead',
        name = 'Angel Lead',
        rank = 11,
        gift_quota_amount = 20000,
        description = 'Angel membership with co-investment rights and a configurable 20,000 platform quota gift.',
        sort_weight = 21,
        status = 'active',
        updated_at = CURRENT_TIMESTAMP
    WHERE id = 'plan-angel-lead';

    UPDATE membership_plan
    SET plan_no = 'angel-partner',
        plan_code = 'angel_partner',
        name = 'Angel Partner',
        rank = 12,
        gift_quota_amount = 100000,
        description = 'Top angel membership with lead-investment rights and a configurable 100,000 platform quota gift.',
        sort_weight = 22,
        status = 'active',
        updated_at = CURRENT_TIMESTAMP
    WHERE id = 'plan-angel-partner';

    UPDATE membership_plan_version
    SET title = 'Angel Observer',
        description = 'Entry angel membership: investor qualification only, no gift quota.',
        updated_at = CURRENT_TIMESTAMP
    WHERE id = 'plan-angel-observer-v1';

    UPDATE membership_plan_version
    SET title = 'Angel Lead',
        description = 'Angel membership with co-investment rights and a quota gift.',
        updated_at = CURRENT_TIMESTAMP
    WHERE id = 'plan-angel-lead-v1';

    UPDATE membership_plan_version
    SET title = 'Angel Partner',
        description = 'Angel membership with lead-investment rights and a quota gift.',
        updated_at = CURRENT_TIMESTAMP
    WHERE id = 'plan-angel-partner-v1';
END $$;

COMMIT;
