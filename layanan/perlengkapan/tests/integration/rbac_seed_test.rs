//! The first-release menu seed (migration V027) is what non-administrator roles
//! see, so it is held to the code from both ends.
//!
//! * the SQL list is exactly `PAKAIAN_DINAS_FEATURES`, so adding or removing a
//!   Pakaian Dinas screen in code cannot silently leave the seed behind;
//! * on a freshly migrated database `GET /authz/features` returns those four
//!   screens for each seeded role, nothing for a role the seed does not name,
//!   and everything for an administrator.

use crate::common::{setup_test_app, teardown_test_db};
use axum_test::TestServer;
use lib_core::authz::{Feature, PAKAIAN_DINAS_FEATURES};
use serde_json::Value;
use std::collections::BTreeSet;

const SEED_SQL: &str = include_str!("../../migrations/V027__rbac_seed_pakaian_dinas.sql");
const USER: &str = "00000000-0000-0000-0000-000000000009";
const SATKER: &str = "SKR001";

const SEEDED_ROLES: [&str; 5] = [
    "operator_satker",
    "validator_satker",
    "approver_satker",
    "validator_wilayah",
    "validator_pusat",
];

/// The quoted words of the first `ARRAY[ ... ]` in the seed.
fn seeded_feature_keys() -> BTreeSet<String> {
    let start = SEED_SQL
        .find("ARRAY[")
        .expect("the seed lists its features")
        + "ARRAY[".len();
    let end = start + SEED_SQL[start..].find(']').expect("the array closes");
    SEED_SQL[start..end]
        .split(',')
        .map(|word| word.trim().trim_matches('\'').to_string())
        .filter(|word| !word.is_empty())
        .collect()
}

/// The role keys of the seed's `VALUES (...)` list.
fn seeded_role_keys() -> BTreeSet<String> {
    let start = SEED_SQL
        .find("FROM (VALUES")
        .expect("the seed lists its roles");
    let end = start
        + SEED_SQL[start..]
            .find(") AS r(role_key)")
            .expect("the list closes");
    SEED_SQL[start..end]
        .split('\'')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

#[test]
fn the_sql_seed_is_exactly_the_pakaian_dinas_features_and_the_five_roles() {
    let in_code: BTreeSet<String> = PAKAIAN_DINAS_FEATURES
        .iter()
        .map(|feature| feature.key().to_string())
        .collect();
    assert_eq!(seeded_feature_keys(), in_code);
    for key in seeded_feature_keys() {
        assert!(
            Feature::parse(&key).is_some(),
            "'{key}' is not a feature key"
        );
    }
    assert_eq!(
        seeded_role_keys(),
        SEEDED_ROLES
            .iter()
            .map(|r| r.to_string())
            .collect::<BTreeSet<_>>()
    );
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
async fn a_fresh_database_serves_pakaian_dinas_to_the_seeded_roles_and_nothing_else() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);

    let pakaian = seeded_feature_keys();
    for role in SEEDED_ROLES {
        assert_eq!(features_of(&server, role).await, pakaian, "{role}");
    }

    // A role the seed does not name has no row and no code default: no menu.
    for role in ["pusat", "analis_pusat"] {
        assert!(features_of(&server, role).await.is_empty(), "{role}");
    }

    // An administrator is unaffected by the seed and sees every feature.
    assert_eq!(
        features_of(&server, "admin").await.len(),
        Feature::ALL.len()
    );

    teardown_test_db(&db_name).await;
}
