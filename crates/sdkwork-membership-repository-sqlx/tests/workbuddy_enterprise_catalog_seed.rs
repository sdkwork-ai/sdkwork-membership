//! Source-level guards for the WorkBuddy Enterprise team catalog seed.
//!
//! These tests read the production seed SQL and the schema contract source; they
//! do not require a PostgreSQL server. They keep the PRD prices, seat bounds,
//! monthly seat-Credit policy, package/plan/group references, uniqueness and
//! the untouched legacy Team Starter/Growth/Scale points visible in every
//! workspace test run.

use std::collections::HashSet;

use sdkwork_membership_repository_sqlx::{
    is_subscription_billing_cycle, is_valid_membership_audience, is_valid_membership_billing_cycle,
    is_valid_membership_category,
};

const CATALOG_SEED: &str = include_str!("../../../database/seeds/common/001_catalog.sql");
const TEAM_SEED: &str = include_str!("../../../database/seeds/common/002_team_catalog.sql");
const ANGEL_SEED: &str = include_str!("../../../database/seeds/common/003_angel_catalog.sql");
const WORKBUDDY_SEED: &str =
    include_str!("../../../database/seeds/common/004_workbuddy_enterprise_catalog.sql");
const SEED_MANIFEST: &str = include_str!("../../../database/seeds/seed.manifest.json");
const POSTGRES_BASELINE: &str =
    include_str!("../../../database/ddl/baseline/postgres/0001_membership_baseline.sql");
const TEAM_TERM_MIGRATION: &str =
    include_str!("../../../database/migrations/postgres/0017_membership_team_term.up.sql");
const POSTGRES_SOURCE: &str = include_str!("../src/postgres.rs");

const WORKBUDDY_TENANT: &str = "100001";
const WORKBUDDY_ORGANIZATION: &str = "0";
const CREDIT_POLICY_VERSION: &str = "workbuddy-enterprise-2026-12";
const CREDIT_MONTHLY_PER_SEAT: i64 = 2000;
const MAX_SEATS: i64 = 10000;

fn split_sql_values(raw: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut current = String::new();
    let mut in_quote = false;
    let mut depth = 0u32;
    let mut chars = raw.chars().peekable();
    while let Some(character) = chars.next() {
        if in_quote {
            current.push(character);
            if character == '\'' {
                if chars.peek() == Some(&'\'') {
                    current.push(chars.next().expect("escaped quote pair"));
                } else {
                    in_quote = false;
                }
            }
            continue;
        }
        match character {
            '\'' => {
                in_quote = true;
                current.push(character);
            }
            '(' | '[' => {
                depth += 1;
                current.push(character);
            }
            ')' | ']' => {
                depth = depth.saturating_sub(1);
                current.push(character);
            }
            ',' if depth == 0 => {
                values.push(current.trim().to_owned());
                current.clear();
            }
            _ => current.push(character),
        }
    }
    values.push(current.trim().to_owned());
    values
}

fn parse_sql_tuples(body: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut chars = body.chars().peekable();
    while let Some(&character) = chars.peek() {
        if character != '(' {
            chars.next();
            continue;
        }
        chars.next();
        let mut raw = String::new();
        let mut depth = 1u32;
        let mut in_quote = false;
        while let Some(current) = chars.next() {
            if in_quote {
                raw.push(current);
                if current == '\'' {
                    if chars.peek() == Some(&'\'') {
                        raw.push(chars.next().expect("escaped quote pair"));
                    } else {
                        in_quote = false;
                    }
                }
                continue;
            }
            match current {
                '\'' => {
                    in_quote = true;
                    raw.push(current);
                }
                '(' => {
                    depth += 1;
                    raw.push(current);
                }
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    raw.push(current);
                }
                _ => raw.push(current),
            }
        }
        rows.push(split_sql_values(&raw));
    }
    rows
}

fn insert_statements(sql: &str, table: &str) -> Vec<(Vec<String>, Vec<Vec<String>>)> {
    let marker = format!("INSERT INTO {table} (");
    let mut statements = Vec::new();
    let mut remaining = sql;
    while let Some(position) = remaining.find(&marker) {
        let after_marker = &remaining[position + marker.len()..];
        let header_end = after_marker
            .find(')')
            .unwrap_or_else(|| panic!("{table} INSERT must close its column list"));
        let columns: Vec<String> = after_marker[..header_end]
            .split(',')
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
            .collect();
        let after_header = &after_marker[header_end + 1..];
        let values_marker = after_header
            .find("VALUES")
            .unwrap_or_else(|| panic!("{table} INSERT must have a VALUES clause"));
        let after_values = &after_header[values_marker + "VALUES".len()..];
        let body_end = after_values
            .find("ON CONFLICT")
            .unwrap_or(after_values.len());
        let rows = parse_sql_tuples(&after_values[..body_end]);
        assert!(
            !rows.is_empty(),
            "{table} INSERT must contain at least one row"
        );
        for row in &rows {
            assert_eq!(
                row.len(),
                columns.len(),
                "every {table} INSERT row must provide one value per declared column"
            );
        }
        statements.push((columns, rows));
        remaining = &after_values[body_end..];
    }
    statements
}

fn statement_rows(sql: &str, table: &str) -> (Vec<String>, Vec<Vec<String>>) {
    let mut statements = insert_statements(sql, table);
    assert_eq!(
        statements.len(),
        1,
        "expected exactly one INSERT INTO {table} statement"
    );
    statements.remove(0)
}

fn column_index(columns: &[String], column: &str) -> usize {
    columns
        .iter()
        .position(|value| value == column)
        .unwrap_or_else(|| panic!("missing seed column {column}"))
}

fn text<'a>(row: &'a [String], columns: &[String], column: &str) -> &'a str {
    let raw = row[column_index(columns, column)].as_str();
    raw.strip_prefix('\'')
        .and_then(|value| value.strip_suffix('\''))
        .unwrap_or(raw)
}

fn integer(row: &[String], columns: &[String], column: &str) -> i64 {
    let raw = text(row, columns, column);
    raw.parse::<i64>()
        .unwrap_or_else(|_| panic!("seed column {column} must be an integer, got {raw}"))
}

fn find_row<'a>(rows: &'a [Vec<String>], columns: &[String], id: &str) -> &'a [String] {
    let id_index = column_index(columns, "id");
    rows.iter()
        .find(|row| {
            row[id_index]
                .strip_prefix('\'')
                .and_then(|value| value.strip_suffix('\''))
                == Some(id)
        })
        .unwrap_or_else(|| panic!("missing seed row with id {id}"))
}

#[test]
fn seed_manifest_registers_the_workbuddy_catalog_after_the_existing_seeds() {
    let manifest: serde_json::Value =
        serde_json::from_str(SEED_MANIFEST).expect("seed manifest must be valid JSON");
    let common = manifest["profiles"]["standard"]["common"]
        .as_array()
        .expect("standard seed profile must declare common files");
    let names: Vec<&str> = common.iter().filter_map(|value| value.as_str()).collect();
    let workbuddy = names
        .iter()
        .position(|name| *name == "004_workbuddy_enterprise_catalog.sql")
        .expect("the standard seed profile must register the WorkBuddy catalog");
    let team = names
        .iter()
        .position(|name| *name == "002_team_catalog.sql")
        .expect("the standard seed profile must register the Team catalog");
    assert!(
        workbuddy > team,
        "WorkBuddy must seed after the separate Team catalog"
    );
}

#[test]
fn workbuddy_seed_is_idempotent_and_never_updates_existing_team_rows() {
    for table in [
        "membership_plan",
        "membership_plan_version",
        "membership_package_group",
        "membership_package",
    ] {
        let statements = insert_statements(WORKBUDDY_SEED, table);
        assert_eq!(
            statements.len(),
            1,
            "WorkBuddy must have exactly one idempotent INSERT for {table}"
        );
    }
    assert_eq!(
        WORKBUDDY_SEED
            .matches("ON CONFLICT (id) DO UPDATE SET")
            .count(),
        4,
        "each WorkBuddy catalog INSERT must upsert by its stable id"
    );
    assert!(!WORKBUDDY_SEED.contains("ON CONFLICT DO NOTHING"));
    assert!(!WORKBUDDY_SEED.contains("DELETE FROM"));
    for legacy_identifier in ["plan-team-", "package-team-", "package-group-team-"] {
        assert!(
            !WORKBUDDY_SEED.contains(legacy_identifier),
            "WorkBuddy seed must not reference existing Team rows: {legacy_identifier}"
        );
    }
    assert!(
        !WORKBUDDY_SEED.contains("UPDATE membership_"),
        "WorkBuddy seed must only upsert its own new rows"
    );
}

#[test]
fn workbuddy_packages_match_prd_prices_seats_and_monthly_credit_policy() {
    let (columns, rows) = statement_rows(WORKBUDDY_SEED, "membership_package");
    assert_eq!(rows.len(), 5, "WorkBuddy sells five team packages");

    struct ExpectedPackage {
        id: &'static str,
        external_id: i64,
        package_group_id: &'static str,
        plan_id: &'static str,
        price: &'static str,
        seat_min: i64,
        duration_days: i64,
        recurrence_cycle: &'static str,
    }

    let expected = [
        ExpectedPackage {
            id: "package-workbuddy-enterprise-flagship-monthly",
            external_id: 911,
            package_group_id: "package-group-workbuddy-enterprise-monthly",
            plan_id: "plan-workbuddy-enterprise-flagship",
            price: "198",
            seat_min: 1,
            duration_days: 30,
            recurrence_cycle: "month",
        },
        ExpectedPackage {
            id: "package-workbuddy-enterprise-flagship-annual",
            external_id: 912,
            package_group_id: "package-group-workbuddy-enterprise-annual",
            plan_id: "plan-workbuddy-enterprise-flagship",
            price: "2376",
            seat_min: 1,
            duration_days: 365,
            recurrence_cycle: "year",
        },
        ExpectedPackage {
            id: "package-workbuddy-enterprise-flagship-single",
            external_id: 913,
            package_group_id: "package-group-workbuddy-enterprise-single",
            plan_id: "plan-workbuddy-enterprise-flagship",
            price: "198",
            seat_min: 1,
            duration_days: 30,
            recurrence_cycle: "once",
        },
        ExpectedPackage {
            id: "package-workbuddy-enterprise-dedicated-monthly",
            external_id: 914,
            package_group_id: "package-group-workbuddy-enterprise-monthly",
            plan_id: "plan-workbuddy-enterprise-dedicated",
            price: "316",
            seat_min: 100,
            duration_days: 30,
            recurrence_cycle: "month",
        },
        ExpectedPackage {
            id: "package-workbuddy-enterprise-dedicated-annual",
            external_id: 915,
            package_group_id: "package-group-workbuddy-enterprise-annual",
            plan_id: "plan-workbuddy-enterprise-dedicated",
            price: "3792",
            seat_min: 100,
            duration_days: 365,
            recurrence_cycle: "year",
        },
    ];

    for expected in &expected {
        let row = find_row(&rows, &columns, expected.id);
        assert_eq!(text(row, &columns, "tenant_id"), WORKBUDDY_TENANT);
        assert_eq!(
            text(row, &columns, "organization_id"),
            WORKBUDDY_ORGANIZATION
        );
        assert_eq!(text(row, &columns, "category"), "token");
        assert_eq!(text(row, &columns, "audience"), "team");
        assert_eq!(integer(row, &columns, "external_id"), expected.external_id);
        assert_eq!(
            text(row, &columns, "package_group_id"),
            expected.package_group_id
        );
        assert_eq!(text(row, &columns, "plan_id"), expected.plan_id);
        assert_eq!(text(row, &columns, "price_amount"), expected.price);
        assert_eq!(text(row, &columns, "original_price_amount"), "NULL");
        assert_eq!(text(row, &columns, "currency_code"), "CNY");
        assert_eq!(text(row, &columns, "price_unit"), "seat");
        assert_eq!(integer(row, &columns, "seat_min"), expected.seat_min);
        assert_eq!(integer(row, &columns, "seat_max"), MAX_SEATS);
        assert_eq!(
            integer(row, &columns, "seat_points_amount"),
            0,
            "WorkBuddy packages must not use legacy seat_points_amount issuance"
        );
        assert_eq!(integer(row, &columns, "point_amount"), 0);
        assert_eq!(
            integer(row, &columns, "duration_days"),
            expected.duration_days
        );
        assert_eq!(
            text(row, &columns, "recurrence_cycle"),
            expected.recurrence_cycle
        );
        assert_eq!(
            text(row, &columns, "sort_weight"),
            if expected.seat_min == 100 { "22" } else { "21" }
        );
        assert_eq!(text(row, &columns, "status"), "active");
        assert!(text(row, &columns, "tags").contains("workbuddy"));
        assert_eq!(
            integer(row, &columns, "seat_credit_monthly_amount"),
            CREDIT_MONTHLY_PER_SEAT
        );
        assert_eq!(
            text(row, &columns, "seat_credit_policy_version"),
            CREDIT_POLICY_VERSION
        );
        assert!(is_valid_membership_billing_cycle(expected.recurrence_cycle));
        assert_eq!(
            is_subscription_billing_cycle(expected.recurrence_cycle),
            expected.recurrence_cycle != "once"
        );
    }

    let flagship_monthly = find_row(
        &rows,
        &columns,
        "package-workbuddy-enterprise-flagship-monthly",
    );
    let flagship_annual = find_row(
        &rows,
        &columns,
        "package-workbuddy-enterprise-flagship-annual",
    );
    let flagship_single = find_row(
        &rows,
        &columns,
        "package-workbuddy-enterprise-flagship-single",
    );
    let dedicated_monthly = find_row(
        &rows,
        &columns,
        "package-workbuddy-enterprise-dedicated-monthly",
    );
    let dedicated_annual = find_row(
        &rows,
        &columns,
        "package-workbuddy-enterprise-dedicated-annual",
    );

    assert_eq!(
        integer(flagship_monthly, &columns, "price_amount") * 12,
        integer(flagship_annual, &columns, "price_amount")
    );
    assert_eq!(
        integer(dedicated_monthly, &columns, "price_amount") * 12,
        integer(dedicated_annual, &columns, "price_amount")
    );
    assert_eq!(
        integer(flagship_single, &columns, "price_amount"),
        integer(flagship_monthly, &columns, "price_amount")
    );
    assert!(integer(dedicated_monthly, &columns, "seat_min") >= 100);
    assert_eq!(integer(flagship_monthly, &columns, "seat_min"), 1);
}

#[test]
fn workbuddy_plan_group_package_and_version_references_are_valid_and_unique() {
    let (plan_columns, plan_rows) = statement_rows(WORKBUDDY_SEED, "membership_plan");
    let (version_columns, version_rows) = statement_rows(WORKBUDDY_SEED, "membership_plan_version");
    let (group_columns, group_rows) = statement_rows(WORKBUDDY_SEED, "membership_package_group");
    let (package_columns, package_rows) = statement_rows(WORKBUDDY_SEED, "membership_package");

    assert_eq!(plan_rows.len(), 2);
    assert_eq!(version_rows.len(), 2);
    assert_eq!(group_rows.len(), 3);

    let plan_ids: HashSet<&str> = plan_rows
        .iter()
        .map(|row| text(row, &plan_columns, "id"))
        .collect();
    let mut ranks = HashSet::new();
    let mut plan_nos = HashSet::new();
    let mut plan_codes = HashSet::new();
    for (plan_id, plan_no, plan_code, rank) in [
        (
            "plan-workbuddy-enterprise-flagship",
            "workbuddy-enterprise-flagship",
            "workbuddy_enterprise_flagship",
            21i64,
        ),
        (
            "plan-workbuddy-enterprise-dedicated",
            "workbuddy-enterprise-dedicated",
            "workbuddy_enterprise_dedicated",
            22i64,
        ),
    ] {
        let row = find_row(&plan_rows, &plan_columns, plan_id);
        assert_eq!(text(row, &plan_columns, "tenant_id"), WORKBUDDY_TENANT);
        assert_eq!(
            text(row, &plan_columns, "organization_id"),
            WORKBUDDY_ORGANIZATION
        );
        assert_eq!(text(row, &plan_columns, "category"), "token");
        assert_eq!(text(row, &plan_columns, "audience"), "team");
        assert_eq!(text(row, &plan_columns, "plan_no"), plan_no);
        assert_eq!(text(row, &plan_columns, "plan_code"), plan_code);
        assert_eq!(integer(row, &plan_columns, "rank"), rank);
        assert_eq!(integer(row, &plan_columns, "sort_weight"), rank);
        assert_eq!(text(row, &plan_columns, "status"), "active");
        assert!(ranks.insert(rank));
        assert!(plan_nos.insert(plan_no));
        assert!(plan_codes.insert(plan_code));
    }
    assert_eq!(ranks.len(), 2);
    assert_eq!(plan_nos.len(), 2);
    assert_eq!(plan_codes.len(), 2);

    // New plan ranks must not collide with the existing team ranks 11/12/13.
    let (old_plan_columns, old_plan_rows) = statement_rows(TEAM_SEED, "membership_plan");
    for row in &old_plan_rows {
        let old_rank = integer(row, &old_plan_columns, "rank");
        assert!(
            !ranks.contains(&old_rank),
            "WorkBuddy plan rank {old_rank} collides with an existing team plan"
        );
    }

    let mut version_ids = HashSet::new();
    for row in &version_rows {
        let version_id = text(row, &version_columns, "id");
        let plan_id = text(row, &version_columns, "plan_id");
        assert!(plan_ids.contains(plan_id));
        assert_eq!(text(row, &version_columns, "lifecycle_status"), "published");
        assert_eq!(text(row, &version_columns, "version_no"), "v1");
        assert!(version_ids.insert(version_id));
    }

    let expected_groups = [
        (
            "package-group-workbuddy-enterprise-monthly",
            901i64,
            "workbuddy-enterprise-monthly",
            "month",
            30i64,
        ),
        (
            "package-group-workbuddy-enterprise-annual",
            902i64,
            "workbuddy-enterprise-annual",
            "year",
            365i64,
        ),
        (
            "package-group-workbuddy-enterprise-single",
            903i64,
            "workbuddy-enterprise-single",
            "once",
            30i64,
        ),
    ];

    let mut group_external_ids = HashSet::<i64>::new();
    for seed in [CATALOG_SEED, TEAM_SEED, ANGEL_SEED] {
        for (columns, rows) in insert_statements(seed, "membership_package_group") {
            for row in &rows {
                group_external_ids.insert(integer(row, &columns, "external_id"));
            }
        }
    }

    let mut group_ids = HashSet::new();
    let mut group_nos = HashSet::new();
    for (group_id, external_id, group_no, billing_cycle, duration_days) in &expected_groups {
        let row = find_row(&group_rows, &group_columns, group_id);
        assert_eq!(text(row, &group_columns, "tenant_id"), WORKBUDDY_TENANT);
        assert_eq!(
            text(row, &group_columns, "organization_id"),
            WORKBUDDY_ORGANIZATION
        );
        assert_eq!(text(row, &group_columns, "category"), "token");
        assert_eq!(text(row, &group_columns, "audience"), "team");
        assert_eq!(integer(row, &group_columns, "external_id"), *external_id);
        assert_eq!(text(row, &group_columns, "group_no"), *group_no);
        assert_eq!(text(row, &group_columns, "billing_cycle"), *billing_cycle);
        assert_eq!(
            integer(row, &group_columns, "duration_days"),
            *duration_days
        );
        assert_eq!(text(row, &group_columns, "display_channel"), "all");
        assert_eq!(text(row, &group_columns, "status"), "active");
        assert!(
            group_external_ids.insert(*external_id),
            "WorkBuddy group external id {external_id} collides with an existing catalog group"
        );
        assert!(group_ids.insert(*group_id));
        assert!(group_nos.insert(*group_no));
    }
    assert_eq!(group_ids.len(), 3);
    assert_eq!(group_nos.len(), 3);

    let mut package_external_ids = HashSet::<i64>::new();
    for seed in [CATALOG_SEED, TEAM_SEED, ANGEL_SEED] {
        for (columns, rows) in insert_statements(seed, "membership_package") {
            for row in &rows {
                package_external_ids.insert(integer(row, &columns, "external_id"));
            }
        }
    }

    let mut package_ids = HashSet::new();
    let mut package_nos = HashSet::new();
    let mut sku_ids = HashSet::new();
    let mut referenced_groups = HashSet::new();
    let mut referenced_plans = HashSet::new();
    let mut referenced_versions = HashSet::new();
    for row in &package_rows {
        let package_id = text(row, &package_columns, "id");
        let package_no = text(row, &package_columns, "package_no");
        let sku_id = text(row, &package_columns, "sku_id");
        let external_id = integer(row, &package_columns, "external_id");
        let group_id = text(row, &package_columns, "package_group_id");
        let plan_id = text(row, &package_columns, "plan_id");
        let plan_version_id = text(row, &package_columns, "plan_version_id");
        let recurrence_cycle = text(row, &package_columns, "recurrence_cycle");
        let duration_days = integer(row, &package_columns, "duration_days");

        assert!(package_ids.insert(package_id));
        assert!(package_nos.insert(package_no));
        assert!(sku_ids.insert(sku_id));
        assert!(
            package_external_ids.insert(external_id),
            "WorkBuddy package external id {external_id} collides with an existing catalog package"
        );

        let group_row = find_row(&group_rows, &group_columns, group_id);
        assert_eq!(
            text(group_row, &group_columns, "category"),
            text(row, &package_columns, "category")
        );
        assert_eq!(
            text(group_row, &group_columns, "audience"),
            text(row, &package_columns, "audience")
        );
        assert_eq!(
            text(group_row, &group_columns, "billing_cycle"),
            recurrence_cycle
        );
        assert_eq!(
            integer(group_row, &group_columns, "duration_days"),
            duration_days
        );
        referenced_groups.insert(group_id);

        let plan_row = find_row(&plan_rows, &plan_columns, plan_id);
        assert_eq!(
            text(plan_row, &plan_columns, "category"),
            text(row, &package_columns, "category")
        );
        assert_eq!(
            text(plan_row, &plan_columns, "audience"),
            text(row, &package_columns, "audience")
        );
        referenced_plans.insert(plan_id);

        let version_row = find_row(&version_rows, &version_columns, plan_version_id);
        assert_eq!(
            text(version_row, &version_columns, "plan_id"),
            plan_id,
            "{package_id} must reference a plan version of its own plan"
        );
        assert_eq!(
            text(version_row, &version_columns, "lifecycle_status"),
            "published"
        );
        referenced_versions.insert(plan_version_id);
    }
    assert_eq!(package_ids.len(), 5);
    assert_eq!(package_nos.len(), 5);
    assert_eq!(sku_ids.len(), 5);
    assert_eq!(referenced_groups.len(), 3);
    assert_eq!(referenced_plans.len(), 2);
    assert_eq!(referenced_versions.len(), 2);

    // Every newly inserted plan/group row is referenced by a sellable package.
    for row in &plan_rows {
        assert!(referenced_plans.contains(text(row, &plan_columns, "id")));
    }
    for row in &group_rows {
        assert!(referenced_groups.contains(text(row, &group_columns, "id")));
    }
    for row in &version_rows {
        assert!(referenced_versions.contains(text(row, &version_columns, "id")));
    }
}

#[test]
fn existing_team_plans_prices_and_legacy_points_are_unchanged() {
    let (package_columns, package_rows) = statement_rows(TEAM_SEED, "membership_package");
    assert_eq!(package_rows.len(), 12);
    for (package_id, price, seat_min, seat_max, seat_points) in [
        ("package-team-starter-monthly", "99", 3, 200, 990),
        ("package-team-starter-annual", "999", 3, 200, 9990),
        ("package-team-growth-monthly", "199", 3, 500, 1990),
        ("package-team-growth-annual", "1999", 3, 500, 19990),
        ("package-team-scale-monthly", "399", 5, 1000, 3990),
        ("package-team-scale-annual", "3999", 5, 1000, 39990),
        ("package-team-starter-quarterly", "291", 3, 200, 2910),
        ("package-team-growth-quarterly", "585", 3, 500, 5850),
        ("package-team-scale-quarterly", "1173", 5, 1000, 11730),
        ("package-team-starter-single", "109", 3, 200, 1090),
        ("package-team-growth-single", "219", 3, 500, 2190),
        ("package-team-scale-single", "439", 5, 1000, 4390),
    ] {
        let row = find_row(&package_rows, &package_columns, package_id);
        assert_eq!(text(row, &package_columns, "price_amount"), price);
        assert_eq!(integer(row, &package_columns, "seat_min"), seat_min);
        assert_eq!(integer(row, &package_columns, "seat_max"), seat_max);
        assert_eq!(
            integer(row, &package_columns, "seat_points_amount"),
            seat_points
        );
        assert_eq!(
            integer(row, &package_columns, "seat_points_amount"),
            integer(row, &package_columns, "price_amount") * 10
        );
    }
    assert!(
        !TEAM_SEED.contains("seat_credit_monthly_amount"),
        "the legacy Team packages must keep their original points-only configuration"
    );
    assert!(!TEAM_SEED.contains("seat_credit_policy_version"));
    assert!(!TEAM_SEED.contains("workbuddy"));

    let (plan_columns, plan_rows) = statement_rows(TEAM_SEED, "membership_plan");
    for (plan_id, name, plan_no, plan_code, rank) in [
        (
            "plan-team-starter",
            "Team Starter",
            "team-starter",
            "team_starter",
            11,
        ),
        (
            "plan-team-growth",
            "Team Growth",
            "team-growth",
            "team_growth",
            12,
        ),
        (
            "plan-team-scale",
            "Team Scale",
            "team-scale",
            "team_scale",
            13,
        ),
    ] {
        let row = find_row(&plan_rows, &plan_columns, plan_id);
        assert_eq!(text(row, &plan_columns, "name"), name);
        assert_eq!(text(row, &plan_columns, "plan_no"), plan_no);
        assert_eq!(text(row, &plan_columns, "plan_code"), plan_code);
        assert_eq!(integer(row, &plan_columns, "rank"), rank);
        assert_eq!(text(row, &plan_columns, "audience"), "team");
        assert_eq!(text(row, &plan_columns, "category"), "token");
    }
}

#[test]
fn workbuddy_rows_satisfy_the_package_credit_schema_constraints() {
    for constraint in [
        "CONSTRAINT ck_membership_package_category",
        "CONSTRAINT ck_membership_package_audience",
        "CONSTRAINT ck_membership_package_price_unit",
        "CONSTRAINT ck_membership_package_seat_bounds",
        "CONSTRAINT ck_membership_package_team_seat_price",
        "CONSTRAINT ck_membership_package_status",
        "CONSTRAINT ck_membership_package_duration_positive",
        "CONSTRAINT ck_membership_package_recurrence_cycle",
        "CONSTRAINT ck_membership_package_group_duration_positive",
        "CONSTRAINT ck_membership_package_group_billing_cycle",
    ] {
        assert!(
            POSTGRES_BASELINE.contains(constraint),
            "the PostgreSQL baseline must declare {constraint}"
        );
    }
    assert!(POSTGRES_BASELINE.contains("seat_max <= 10000"));
    assert!(POSTGRES_BASELINE.contains("price_unit <> 'seat' OR audience = 'team'"));
    assert!(
        TEAM_TERM_MIGRATION.contains("ADD COLUMN IF NOT EXISTS seat_credit_monthly_amount INTEGER")
    );
    assert!(
        TEAM_TERM_MIGRATION.contains("ADD COLUMN IF NOT EXISTS seat_credit_policy_version TEXT")
    );
    assert!(TEAM_TERM_MIGRATION.contains("ck_membership_package_seat_credit_monthly_amount"));
    assert!(TEAM_TERM_MIGRATION.contains("ck_membership_package_seat_credit_policy_pair"));
    assert!(TEAM_TERM_MIGRATION.contains(
        "CHECK ((seat_credit_monthly_amount IS NULL) = (seat_credit_policy_version IS NULL))"
    ));

    let (package_columns, package_rows) = statement_rows(WORKBUDDY_SEED, "membership_package");
    for row in &package_rows {
        let category = text(row, &package_columns, "category");
        let audience = text(row, &package_columns, "audience");
        let price_unit = text(row, &package_columns, "price_unit");
        let recurrence_cycle = text(row, &package_columns, "recurrence_cycle");
        let status = text(row, &package_columns, "status");
        let seat_min = integer(row, &package_columns, "seat_min");
        let seat_max = integer(row, &package_columns, "seat_max");
        let duration_days = integer(row, &package_columns, "duration_days");
        let monthly_amount = integer(row, &package_columns, "seat_credit_monthly_amount");
        let policy_version = text(row, &package_columns, "seat_credit_policy_version");

        assert!(is_valid_membership_category(category));
        assert!(is_valid_membership_audience(audience));
        assert!(is_valid_membership_billing_cycle(recurrence_cycle));
        assert_eq!(category, "token");
        assert_eq!(audience, "team");
        assert_eq!(price_unit, "seat");
        assert_eq!(status, "active");
        assert!(seat_min >= 1);
        assert!(seat_max >= seat_min);
        assert!(seat_max <= MAX_SEATS);
        assert!(duration_days > 0);
        assert!(monthly_amount >= 0);
        assert!(!policy_version.trim().is_empty());
        assert!(policy_version.chars().count() <= 128);
        assert_ne!(policy_version, "NULL");
        assert_eq!(monthly_amount, CREDIT_MONTHLY_PER_SEAT);
        assert_eq!(policy_version, CREDIT_POLICY_VERSION);
    }

    let (group_columns, group_rows) = statement_rows(WORKBUDDY_SEED, "membership_package_group");
    for row in &group_rows {
        assert!(is_valid_membership_billing_cycle(text(
            row,
            &group_columns,
            "billing_cycle"
        )));
        assert!(integer(row, &group_columns, "duration_days") > 0);
        assert_eq!(text(row, &group_columns, "category"), "token");
        assert_eq!(text(row, &group_columns, "audience"), "team");
    }

    let (plan_columns, plan_rows) = statement_rows(WORKBUDDY_SEED, "membership_plan");
    for row in &plan_rows {
        assert!(is_valid_membership_category(text(
            row,
            &plan_columns,
            "category"
        )));
        assert!(is_valid_membership_audience(text(
            row,
            &plan_columns,
            "audience"
        )));
        assert_eq!(text(row, &plan_columns, "category"), "token");
        assert_eq!(text(row, &plan_columns, "audience"), "team");
    }
}

#[test]
fn workbuddy_monthly_policy_uses_the_existing_fulfillment_suppression_path() {
    assert!(
        POSTGRES_SOURCE.contains("let team_monthly_policy_configured = team"),
        "team fulfillment must read the captured monthly policy from the immutable team term"
    );
    assert!(POSTGRES_SOURCE.contains(".and_then(|term| term.seat_credit_monthly_amount)"));
    assert!(
        POSTGRES_SOURCE.contains("if team_monthly_policy_configured && is_points_benefit {"),
        "a captured monthly policy must suppress the plan-declared legacy points grant"
    );
    assert!(
        POSTGRES_SOURCE.contains(
            "if team && !team_monthly_policy_configured && !plan_grants_points && team_seat_points > 0 {"
        ),
        "a captured monthly policy must suppress the synthesized legacy seat_points grant"
    );
    assert!(
        POSTGRES_SOURCE.contains("seat_credit_monthly_amount: package.seat_credit_monthly_amount,"),
        "a catalog package with a monthly policy must capture that policy on the team term"
    );
    assert!(
        POSTGRES_SOURCE
            .contains("seat_credit_policy_version: package.seat_credit_policy_version.clone(),"),
        "the captured team term must freeze the monthly policy version with its rate"
    );
}
