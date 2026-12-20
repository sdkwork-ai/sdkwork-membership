-- sdkwork:migration
-- id: 0024_membership_remove_workbuddy_enterprise_catalog
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Remove the WorkBuddy Enterprise reference catalog that was seeded
--   for capability reference only: its two plans, plan versions, three
--   package groups, five team packages, and any plan benefits/qualifications
--   attached to those plans. The standard seed no longer publishes this
--   family, and existing workspaces must converge to the same catalog.
-- reversible: false
-- rollback: forward-fix (the reference catalog is removed from the seed
--   manifest and is not restored)
-- transactional: true
-- lock: lightweight
-- lock_timeout: 2s
-- statement_timeout: 30s
-- backfill: none
-- rewrite_expectation: deletes only the WorkBuddy Enterprise seed rows and
--   their plan benefit/qualification children; all other catalog rows remain.
-- replication_impact: catalog row deletions only.
-- cancellation: rerun the idempotent DELETEs after lock contention.
-- recovery: resolve the reported lock/statement timeout and rerun.

BEGIN;

SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '30s';

-- Delete children before the plan/version rows they reference.
DELETE FROM membership_plan_benefit
WHERE plan_id IN (
        'plan-workbuddy-enterprise-flagship',
        'plan-workbuddy-enterprise-dedicated'
    )
   OR plan_version_id IN (
        'plan-workbuddy-enterprise-flagship-v1',
        'plan-workbuddy-enterprise-dedicated-v1'
    );

DELETE FROM membership_plan_qualification
WHERE plan_id IN (
        'plan-workbuddy-enterprise-flagship',
        'plan-workbuddy-enterprise-dedicated'
    )
   OR plan_version_id IN (
        'plan-workbuddy-enterprise-flagship-v1',
        'plan-workbuddy-enterprise-dedicated-v1'
    );

DELETE FROM membership_package
WHERE plan_id IN (
        'plan-workbuddy-enterprise-flagship',
        'plan-workbuddy-enterprise-dedicated'
    )
   OR id IN (
        'package-workbuddy-enterprise-flagship-monthly',
        'package-workbuddy-enterprise-flagship-annual',
        'package-workbuddy-enterprise-flagship-single',
        'package-workbuddy-enterprise-dedicated-monthly',
        'package-workbuddy-enterprise-dedicated-annual'
    );

DELETE FROM membership_package_group
WHERE id IN (
        'package-group-workbuddy-enterprise-monthly',
        'package-group-workbuddy-enterprise-annual',
        'package-group-workbuddy-enterprise-single'
    );

DELETE FROM membership_plan_version
WHERE plan_id IN (
        'plan-workbuddy-enterprise-flagship',
        'plan-workbuddy-enterprise-dedicated'
    )
   OR id IN (
        'plan-workbuddy-enterprise-flagship-v1',
        'plan-workbuddy-enterprise-dedicated-v1'
    );

DELETE FROM membership_plan
WHERE id IN (
        'plan-workbuddy-enterprise-flagship',
        'plan-workbuddy-enterprise-dedicated'
    );

COMMIT;
