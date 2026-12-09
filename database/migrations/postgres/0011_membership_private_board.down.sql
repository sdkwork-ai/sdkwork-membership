-- sdkwork:migration
-- id: 0011_membership_private_board
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Remove the private board audience and catalog, and the angel
--   community-access grant. Refuses while a board subscription or a board /
--   community-access grant exists, because those are issued rights.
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
        WHERE id = 'plan-board'
    ) THEN
        RETURN;
    END IF;

    IF EXISTS (
        SELECT 1 FROM membership_subscription
        WHERE plan_id = 'plan-board'
           OR package_id = 'package-board-annual'
    ) THEN
        RAISE EXCEPTION 'cannot roll back 0011: private board memberships have been sold';
    END IF;

    IF EXISTS (
        SELECT 1 FROM membership_qualification_grant
        WHERE qualification_code IN (
            'private_board_member',
            'private_board_community_access'
        )
    ) THEN
        RAISE EXCEPTION 'cannot roll back 0011: private board or community access rights have been granted';
    END IF;
END $$;

DELETE FROM membership_plan_benefit
WHERE id IN (
    'plan-angel-observer-v1-benefit-board-community',
    'plan-angel-lead-v1-benefit-board-community',
    'plan-angel-partner-v1-benefit-board-community'
);

DELETE FROM membership_plan_qualification
WHERE id IN (
    'plan-angel-observer-v1-qualification-board-community',
    'plan-angel-lead-v1-qualification-board-community',
    'plan-angel-partner-v1-qualification-board-community'
);

DELETE FROM membership_plan_benefit WHERE plan_id = 'plan-board';
DELETE FROM membership_plan_qualification WHERE plan_id = 'plan-board';
DELETE FROM membership_plan_version WHERE plan_id = 'plan-board';
DELETE FROM membership_package WHERE id = 'package-board-annual';
DELETE FROM membership_package_group WHERE id = 'package-group-board-annual';
DELETE FROM membership_plan WHERE id = 'plan-board';
DELETE FROM membership_catalog_program WHERE audience = 'board';

DELETE FROM membership_benefit_definition
WHERE id IN (
    'benefit-definition-private-board-community-access',
    'benefit-definition-private-board-closed-door',
    'benefit-definition-private-board-peer-advisory',
    'benefit-definition-private-board-resource-network',
    'benefit-definition-private-board-dedicated-service'
)
AND NOT EXISTS (
    SELECT 1 FROM membership_plan_benefit b
    WHERE b.benefit_id = membership_benefit_definition.id
);

DELETE FROM membership_qualification_definition
WHERE id IN (
    'qualification-definition-private-board-member',
    'qualification-definition-private-board-community-access'
)
AND NOT EXISTS (
    SELECT 1 FROM membership_plan_qualification q
    WHERE q.qualification_id = membership_qualification_definition.id
)
AND NOT EXISTS (
    SELECT 1 FROM membership_qualification_grant g
    WHERE g.qualification_code = membership_qualification_definition.qualification_code
);

ALTER TABLE membership_plan DROP CONSTRAINT IF EXISTS ck_membership_plan_audience;
ALTER TABLE membership_plan
    ADD CONSTRAINT ck_membership_plan_audience
    CHECK (audience IN ('personal', 'team', 'angel'));

ALTER TABLE membership_package_group DROP CONSTRAINT IF EXISTS ck_membership_package_group_audience;
ALTER TABLE membership_package_group
    ADD CONSTRAINT ck_membership_package_group_audience
    CHECK (audience IN ('personal', 'team', 'angel'));

ALTER TABLE membership_package DROP CONSTRAINT IF EXISTS ck_membership_package_audience;
ALTER TABLE membership_package
    ADD CONSTRAINT ck_membership_package_audience
    CHECK (audience IN ('personal', 'team', 'angel'));

COMMIT;
