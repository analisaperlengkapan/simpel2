//! A role revision must survive a reset.
//!
//! The editor sends the revision it loaded. If reset deleted the counter along
//! with the override, the next save would start at revision 1 again and a stale
//! editor could silently replace the new grants. This walks the real endpoints
//! through save → reset → recreate, then proves both a stale save and a stale
//! reset are refused.

use crate::common::{setup_test_app, teardown_test_db};
use axum_test::TestServer;
use serde_json::{Value, json};

const ADMIN: &str = "00000000-0000-0000-0000-000000000009";
const SATKER: &str = "SKR001";
const ROLE: &str = "operator_satker";

fn auth_headers() -> Vec<(reqwest::header::HeaderName, reqwest::header::HeaderValue)> {
    vec![(
        reqwest::header::HeaderName::from_static("authorization"),
        reqwest::header::HeaderValue::from_str(&format!("Bearer mock::admin::{ADMIN}::{SATKER}"))
            .unwrap(),
    )]
}

async fn call(
    server: &TestServer,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> axum_test::TestResponse {
    let mut req = match method {
        "GET" => server.get(path),
        "PUT" => server.put(path),
        "DELETE" => server.delete(path),
        other => panic!("unsupported method {other}"),
    };
    if let Some(body) = body {
        req = req.json(&body);
    }
    for (key, value) in auth_headers() {
        req = req.add_header(key, value);
    }
    req.await
}

fn role<'a>(matrix: &'a Value, key: &str) -> &'a Value {
    matrix["data"]["roles"]
        .as_array()
        .expect("roles is a list")
        .iter()
        .find(|role| role["role"] == key)
        .unwrap_or_else(|| panic!("role {key} missing from {matrix}"))
}

fn revision(matrix: &Value) -> i64 {
    role(matrix, ROLE)["revision"].as_i64().unwrap()
}

fn features(matrix: &Value) -> Vec<&str> {
    role(matrix, ROLE)["features"]
        .as_array()
        .expect("features is a list")
        .iter()
        .map(|feature| feature.as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn a_save_reset_recreate_keeps_the_revision_and_rejects_stale_editors() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);

    let initial = call(&server, "GET", "/admin/rbac", None).await;
    assert_eq!(initial.status_code(), 200, "{:?}", initial.text());
    let initial = initial.json::<Value>();
    // The first-release seed (V027) has already granted the role its Pakaian
    // Dinas screens; that row is not an administrator's edit, so it is revision 0.
    assert_eq!(revision(&initial), 0);
    assert_eq!(role(&initial, ROLE)["configured"].as_bool(), Some(true));

    // Ana's first save: revision 1.
    let saved = call(
        &server,
        "PUT",
        &format!("/admin/rbac/{ROLE}"),
        Some(json!({
            "features": ["pakaian_pengajuan"],
            "expected_revision": 0
        })),
    )
    .await;
    assert_eq!(saved.status_code(), 200, "{:?}", saved.text());
    let saved = saved.json::<Value>();
    assert_eq!(revision(&saved), 1);

    // Budi resets: the override is gone, but the revision advances to 2.
    let reset = call(
        &server,
        "DELETE",
        &format!("/admin/rbac/{ROLE}?expected_revision=1"),
        None,
    )
    .await;
    assert_eq!(reset.status_code(), 200, "{:?}", reset.text());
    let reset = reset.json::<Value>();
    assert_eq!(revision(&reset), 2);
    assert_eq!(role(&reset, ROLE)["configured"].as_bool(), Some(false));
    // "Back to the default" means the code default, and for a non-administrator
    // that is no menu at all: the seed is not what a reset returns to.
    assert!(features(&reset).is_empty(), "{:?}", features(&reset));

    // Budi recreates with different grants: revision 3.
    let recreated = call(
        &server,
        "PUT",
        &format!("/admin/rbac/{ROLE}"),
        Some(json!({
            "features": ["pakaian_jenis"],
            "expected_revision": 2
        })),
    )
    .await;
    assert_eq!(recreated.status_code(), 200, "{:?}", recreated.text());
    let recreated = recreated.json::<Value>();
    assert_eq!(revision(&recreated), 3);
    assert_eq!(features(&recreated), vec!["pakaian_jenis"]);

    // Ana still holds revision 1: both her save and her reset must conflict.
    let stale_save = call(
        &server,
        "PUT",
        &format!("/admin/rbac/{ROLE}"),
        Some(json!({
            "features": ["kebutuhan_daftar"],
            "expected_revision": 1
        })),
    )
    .await;
    assert_eq!(stale_save.status_code(), 409, "{:?}", stale_save.text());

    let stale_reset = call(
        &server,
        "DELETE",
        &format!("/admin/rbac/{ROLE}?expected_revision=1"),
        None,
    )
    .await;
    assert_eq!(stale_reset.status_code(), 409, "{:?}", stale_reset.text());

    let current = call(&server, "GET", "/admin/rbac", None).await;
    assert_eq!(current.status_code(), 200, "{:?}", current.text());
    let current = current.json::<Value>();
    assert_eq!(revision(&current), 3);
    assert_eq!(features(&current), vec!["pakaian_jenis"]);

    teardown_test_db(&db_name).await;
}
