//! Source-level guards that WorkBuddy Enterprise stays capability reference
//! material and is not seeded into the Membership sellable catalog.
//!
//! The family was removed from `database/seeds/seed.manifest.json`; migration
//! 0024 removes rows already seeded in existing workspaces. These tests read
//! production assets and do not require a PostgreSQL server.

use std::path::PathBuf;

const SEED_MANIFEST: &str = include_str!("../../../database/seeds/seed.manifest.json");
const REMOVAL_MIGRATION: &str = include_str!(
    "../../../database/migrations/postgres/0024_membership_remove_workbuddy_enterprise_catalog.up.sql"
);

const WORKBUDDY_SEED: &str = "004_workbuddy_enterprise_catalog.sql";
const PLAN_IDS: [&str; 2] = [
    "plan-workbuddy-enterprise-flagship",
    "plan-workbuddy-enterprise-dedicated",
];
const PLAN_VERSION_IDS: [&str; 2] = [
    "plan-workbuddy-enterprise-flagship-v1",
    "plan-workbuddy-enterprise-dedicated-v1",
];
const PACKAGE_GROUP_IDS: [&str; 3] = [
    "package-group-workbuddy-enterprise-monthly",
    "package-group-workbuddy-enterprise-annual",
    "package-group-workbuddy-enterprise-single",
];
const PACKAGE_IDS: [&str; 5] = [
    "package-workbuddy-enterprise-flagship-monthly",
    "package-workbuddy-enterprise-flagship-annual",
    "package-workbuddy-enterprise-flagship-single",
    "package-workbuddy-enterprise-dedicated-monthly",
    "package-workbuddy-enterprise-dedicated-annual",
];

#[test]
fn standard_seed_profile_no_longer_registers_the_workbuddy_catalog() {
    let manifest: serde_json::Value =
        serde_json::from_str(SEED_MANIFEST).expect("seed manifest must be valid JSON");
    let common = manifest["profiles"]["standard"]["common"]
        .as_array()
        .expect("standard seed profile must declare common files");
    let names: Vec<&str> = common.iter().filter_map(|value| value.as_str()).collect();

    assert!(
        !names.contains(&WORKBUDDY_SEED),
        "the WorkBuddy Enterprise reference catalog must not be a standard seed"
    );
    for retained in [
        "001_catalog.sql",
        "002_team_catalog.sql",
        "003_angel_catalog.sql",
    ] {
        assert!(
            names.contains(&retained),
            "the standard seed profile must keep {retained}"
        );
    }
    assert!(
        !SEED_MANIFEST.to_ascii_lowercase().contains("workbuddy"),
        "no WorkBuddy Enterprise seed may be registered"
    );

    let removed_seed = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../database/seeds/common")
        .join(WORKBUDDY_SEED);
    assert!(
        !removed_seed.exists(),
        "the WorkBuddy Enterprise reference catalog seed file must be removed"
    );
}

#[test]
fn removal_migration_deletes_the_complete_seeded_workbuddy_catalog() {
    for table in [
        "membership_plan_benefit",
        "membership_plan_qualification",
        "membership_package",
        "membership_package_group",
        "membership_plan_version",
        "membership_plan",
    ] {
        assert!(
            REMOVAL_MIGRATION.contains(&format!("DELETE FROM {table}")),
            "the removal migration must delete the WorkBuddy rows from {table}"
        );
    }
    for id in PLAN_IDS
        .iter()
        .chain(PLAN_VERSION_IDS.iter())
        .chain(PACKAGE_GROUP_IDS.iter())
        .chain(PACKAGE_IDS.iter())
    {
        assert!(
            REMOVAL_MIGRATION.contains(&format!("'{id}'")),
            "the removal migration must name the seeded row {id}"
        );
    }
    assert!(REMOVAL_MIGRATION.contains("BEGIN;"));
    assert!(REMOVAL_MIGRATION.contains("COMMIT;"));
}

#[test]
fn removal_migration_is_scoped_to_the_workbuddy_reference_catalog() {
    for retained in [
        "plan-team-starter",
        "plan-team-growth",
        "plan-team-scale",
        "package-team-",
        "package-group-team-",
    ] {
        assert!(
            !REMOVAL_MIGRATION.contains(retained),
            "the removal migration must not touch the CloudRouter team catalog: {retained}"
        );
    }
}
