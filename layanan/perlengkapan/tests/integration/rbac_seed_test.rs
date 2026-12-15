//! The first-release menu seed (migration V027) is what non-administrator roles
//! see, so it is held to the code from both ends.
//!
//! * the SQL lists are exactly `PAKAIAN_DINAS_FEATURES` (four roles) and every
//!   non-administration feature (`validator_pusat`, with the dashboard home
//!   added by V034), so adding or removing a screen in code cannot silently
//!   leave the seed behind;
//! * on a freshly migrated database `GET /authz/features` returns those lists
//!   for each seeded role, nothing for a role the seed does not name, and
//!   everything for an administrator.

use crate::common::{setup_test_app, teardown_test_db};
use axum_test::TestServer;
use lib_core::authz::{Feature, PAKAIAN_DINAS_FEATURES};
use serde_json::Value;
use std::collections::BTreeSet;

const SEED_SQL: &str = include_str!("../../migrations/V027__rbac_seed_pakaian_dinas.sql");
/// Adds the dashboard home (`dashboard`) to `validator_pusat`.
const DASHBOARD_SQL: &str = include_str!("../../migrations/V034__rbac_dashboard_menu.sql");
const USER: &str = "00000000-0000-0000-0000-000000000009";
const SATKER: &str = "SKR001";

/// The roles that get the Pakaian Dinas screens only.
const PAKAIAN_ROLES: [&str; 4] = [
    "operator_satker",
    "validator_satker",
    "approver_satker",
    "validator_wilayah",
];
/// The role that gets every business screen, for trying the whole application.
const PUSAT_ROLE: &str = "validator_pusat";

/// The two `INSERT` statements of the seed, in order.
fn inserts() -> Vec<&'static str> {
    SEED_SQL.split("INSERT INTO ").skip(1).collect()
}

/// The quoted words of the `ARRAY[ ... ]` of one statement.
fn array_keys(statement: &str) -> BTreeSet<String> {
    let start = statement
        .find("ARRAY[")
        .expect("the statement lists its features")
        + "ARRAY[".len();
    let end = start + statement[start..].find(']').expect("the array closes");
    statement[start..end]
        .split(',')
        .map(|word| word.trim().trim_matches('\'').to_string())
        .filter(|word| !word.is_empty())
        .collect()
}

/// The role keys of the `VALUES (...)` list of the first statement.
fn pakaian_role_keys(statement: &str) -> BTreeSet<String> {
    let start = statement
        .find("FROM (VALUES")
        .expect("the seed lists its roles");
    let end = start
        + statement[start..]
            .find(") AS r(role_key)")
            .expect("the list closes");
    statement[start..end]
        .split('\'')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

fn keys_of(features: impl Iterator<Item = Feature>) -> BTreeSet<String> {
    features.map(|feature| feature.key().to_string()).collect()
}

#[test]
fn the_sql_seed_is_exactly_the_pakaian_dinas_features_and_every_business_feature_for_pusat() {
    let statements = inserts();
    assert_eq!(statements.len(), 2, "one statement per feature list");

    // Statement 1: Pakaian Dinas for four roles.
    assert_eq!(
        array_keys(statements[0]),
        keys_of(PAKAIAN_DINAS_FEATURES.iter().copied())
    );
    assert_eq!(
        pakaian_role_keys(statements[0]),
        PAKAIAN_ROLES
            .iter()
            .map(|r| r.to_string())
            .collect::<BTreeSet<_>>()
    );

    // Statement 2: every feature that is not an administration page, for validator_pusat.
    assert!(statements[1].contains(&format!("'{PUSAT_ROLE}'")));
    let business = keys_of(
        Feature::ALL
            .iter()
            .copied()
            .filter(|f| !f.is_admin_surface()),
    );
    // V027 predates the dashboard entry; V034 adds it for the central validator.
    let mut seeded = array_keys(statements[1]);
    assert!(
        !seeded.contains("dashboard"),
        "V027 is merged history and must not change"
    );
    assert!(DASHBOARD_SQL.contains(&format!("'{PUSAT_ROLE}'")));
    assert!(DASHBOARD_SQL.contains("array_append(features, 'dashboard')"));
    seeded.insert(Feature::Dashboard.key().to_string());
    assert_eq!(seeded, business);

    for key in array_keys(statements[0]).union(&array_keys(statements[1])) {
        assert!(
            Feature::parse(key).is_some(),
            "'{key}' is not a feature key"
        );
    }
}

async fn features_of(server: &TestServer, role: &str) -> BTreeSet<String> {
    let response = server
        .get("/authz/features")
        .add_header(
            reqwest::header::HeaderName::from_static("authorization"),
            reqwest::header::HeaderValue::from_str(&format!(
                "Bearer mock::{role}::{USER}::{SATKER}"
            ))
            .unwrap(),
        )
        .await;
    assert_eq!(response.status_code(), 200, "{role}: {:?}", response.text());
    response.json::<Value>()["data"]["features"]
        .as_array()
        .expect("features is a list")
        .iter()
        .map(|feature| feature.as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn a_fresh_database_serves_each_seeded_role_its_list_and_nothing_else() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);

    let statements = inserts();
    let pakaian = array_keys(statements[0]);
    for role in PAKAIAN_ROLES {
        assert_eq!(features_of(&server, role).await, pakaian, "{role}");
    }

    // The central validator sees every business screen, the dashboard home included, and no
    // administration page.
    let business = keys_of(
        Feature::ALL
            .iter()
            .copied()
            .filter(|f| !f.is_admin_surface()),
    );
    assert_eq!(features_of(&server, PUSAT_ROLE).await, business);
    assert!(business.contains("dashboard"));

    // Every other seeded role loses the dashboard home: it is granted from the matrix now.
    for role in PAKAIAN_ROLES {
        assert!(
            !features_of(&server, role).await.contains("dashboard"),
            "{role}"
        );
    }

    // A role the seed does not name has no row and no code default: no menu.
    for role in ["operator_lain", "role_yang_belum_dikenal"] {
        assert!(features_of(&server, role).await.is_empty(), "{role}");
    }

    // An administrator is unaffected by the seed and sees every feature.
    assert_eq!(
        features_of(&server, "admin").await.len(),
        Feature::ALL.len()
    );

    teardown_test_db(&db_name).await;
}
