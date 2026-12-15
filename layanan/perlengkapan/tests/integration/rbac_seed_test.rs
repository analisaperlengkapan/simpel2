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

/// Revision of a role, `0` when it has no row (the built-in default).
async fn revision_of(client: &deadpool_postgres::Client, role: &str) -> i64 {
    client
        .query_opt(
            "SELECT revision FROM perlengkapan.rbac_role_revisions WHERE role_key = $1",
            &[&role],
        )
        .await
        .unwrap()
        .map_or(0, |row| row.get::<_, i64>(0))
}

async fn stored_features(client: &deadpool_postgres::Client, role: &str) -> Option<Vec<String>> {
    client
        .query_opt(
            "SELECT features FROM perlengkapan.rbac_role_features WHERE role_key = $1",
            &[&role],
        )
        .await
        .unwrap()
        .map(|row| row.get::<_, Vec<String>>(0))
}

/// V034 on the three states a database can be in when it runs: the central validator's saved
/// list, the central validator after a reset, and the administrator roles that have no row.
#[tokio::test]
async fn the_dashboard_migration_keeps_the_central_validator_and_moves_the_revisions() {
    let (_app, db, db_name) = setup_test_app().await;
    let client = db.pool().get().await.unwrap();

    // 1. A saved list without the key gets it once, and a replay does not repeat it. (The write that
    //    takes the key away says it is exact, like the application's own save does; see the trigger.)
    client
        .execute(
            "SELECT set_config('perlengkapan.rbac_exact_write', 'on', false)",
            &[],
        )
        .await
        .unwrap();
    client
        .execute(
            "UPDATE perlengkapan.rbac_role_features \
             SET features = array_remove(features, 'dashboard') WHERE role_key = $1",
            &[&PUSAT_ROLE],
        )
        .await
        .unwrap();
    client
        .execute(
            "SELECT set_config('perlengkapan.rbac_exact_write', '', false)",
            &[],
        )
        .await
        .unwrap();
    let before = revision_of(&client, PUSAT_ROLE).await;
    client.batch_execute(DASHBOARD_SQL).await.unwrap();
    client.batch_execute(DASHBOARD_SQL).await.unwrap();
    let list = stored_features(&client, PUSAT_ROLE).await.expect("row");
    assert_eq!(list.iter().filter(|key| *key == "dashboard").count(), 1);
    assert!(
        revision_of(&client, PUSAT_ROLE).await > before,
        "a stale matrix must be refused"
    );

    // 2. A reset central validator (no row) keeps the dashboard it had, and ONLY that.
    client
        .execute(
            "DELETE FROM perlengkapan.rbac_role_features WHERE role_key = $1",
            &[&PUSAT_ROLE],
        )
        .await
        .unwrap();
    let before = revision_of(&client, PUSAT_ROLE).await;
    client.batch_execute(DASHBOARD_SQL).await.unwrap();
    assert_eq!(
        stored_features(&client, PUSAT_ROLE).await,
        Some(vec!["dashboard".to_string()])
    );
    assert!(revision_of(&client, PUSAT_ROLE).await > before);

    // 3. An administrator role without a row keeps no row, and its revision still moves on.
    client
        .execute(
            "DELETE FROM perlengkapan.rbac_role_revisions WHERE role_key = 'admin'",
            &[],
        )
        .await
        .unwrap();
    client.batch_execute(DASHBOARD_SQL).await.unwrap();
    assert_eq!(stored_features(&client, "admin").await, None);
    assert!(
        revision_of(&client, "admin").await >= 1,
        "an open admin tab must conflict"
    );

    teardown_test_db(&db_name).await;
}

/// The migration waits for an in-flight matrix write instead of reading around it: a reset that has
/// deleted the row but not committed must be seen by the grant, not skipped.
#[tokio::test]
async fn the_dashboard_migration_waits_for_an_in_flight_reset() {
    use std::time::Duration;

    let (_app, db, db_name) = setup_test_app().await;
    let mut writer = db.pool().get().await.unwrap();
    let migrator = db.pool().get().await.unwrap();

    // An administrator's reset on an old pod: it holds the writers' lock and has deleted the row.
    let tx = writer.transaction().await.unwrap();
    tx.execute(
        "SELECT pg_advisory_xact_lock(hashtext('perlengkapan.rbac_role_features')::bigint)",
        &[],
    )
    .await
    .unwrap();
    tx.execute(
        "DELETE FROM perlengkapan.rbac_role_features WHERE role_key = $1",
        &[&PUSAT_ROLE],
    )
    .await
    .unwrap();

    let run = tokio::spawn(async move {
        migrator.batch_execute(DASHBOARD_SQL).await.unwrap();
        migrator
    });
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(
        !run.is_finished(),
        "the migration must wait for the reset to commit"
    );

    tx.commit().await.unwrap();
    let migrator = tokio::time::timeout(Duration::from_secs(20), run)
        .await
        .expect("the migration proceeds once the reset has committed")
        .unwrap();

    // It saw the deletion and replaced it with the dashboard-only row.
    assert_eq!(
        stored_features(&migrator, PUSAT_ROLE).await,
        Some(vec!["dashboard".to_string()])
    );

    teardown_test_db(&db_name).await;
}

/// During the rolling deploy and after a rollback, a version that does not know `dashboard` saves a
/// list without it. The trigger of V034 undoes that; a writer that means it (this version) is obeyed.
#[tokio::test]
async fn an_older_writer_cannot_drop_the_dashboard_grant_but_this_version_can() {
    let (app, db, db_name) = setup_test_app().await;
    let client = db.pool().get().await.unwrap();
    let server = TestServer::new(app);

    // An older pod unchecks FAQ and, not knowing the key, writes the list without `dashboard`.
    client
        .execute(
            "UPDATE perlengkapan.rbac_role_features \
             SET features = array_remove(array_remove(features, 'bantuan_faq'), 'dashboard') \
             WHERE role_key = $1",
            &[&PUSAT_ROLE],
        )
        .await
        .unwrap();
    let list = stored_features(&client, PUSAT_ROLE).await.expect("row");
    assert!(
        list.contains(&"dashboard".to_string()),
        "the grant survives an older writer"
    );
    assert!(
        !list.contains(&"bantuan_faq".to_string()),
        "the change it did mean is applied"
    );

    // This version's own save, through the API, can take the dashboard away on purpose.
    let revision = revision_of(&client, PUSAT_ROLE).await;
    let response = server
        .put(&format!("/admin/rbac/{PUSAT_ROLE}"))
        .add_header(
            reqwest::header::HeaderName::from_static("authorization"),
            reqwest::header::HeaderValue::from_str(&format!(
                "Bearer mock::admin::{USER}::{SATKER}"
            ))
            .unwrap(),
        )
        .json(&serde_json::json!({ "features": ["bantuan_faq"], "expected_revision": revision }))
        .await;
    assert_eq!(response.status_code(), 200, "{:?}", response.text());
    assert_eq!(
        stored_features(&client, PUSAT_ROLE).await,
        Some(vec!["bantuan_faq".to_string()])
    );

    teardown_test_db(&db_name).await;
}
