//! The profile photo is served by this domain, not by Authenc.
//!
//! The microfrontend may not call `/api/v1/auth/me`: only the Portal IAM
//! console may reach Authenc. `GET /profil/foto` resolves the caller's CURRENT
//! employee link from `authenc.users` and reads
//! `integrasi.mysimkari_pegawai.foto`.
//!
//! These tests pin the properties that make that safe: the photo follows the
//! account's current NIP (a stale NIP claim in an old token must not read the
//! former employee's photo), and an account without a current employee link
//! gets no photo.

use crate::common::{setup_test_app, teardown_test_db};
use axum_test::TestServer;
use layanan_perlengkapan::shared::db::Database;
use reqwest::header::{AUTHORIZATION, HeaderValue};
use uuid::Uuid;

const USER_ID: &str = "00000000-0000-0000-0000-000000000001";
const NIP_A: &str = "19800101000000001";
const NIP_B: &str = "19800101000000002";

fn bearer(nip: Option<&str>) -> (reqwest::header::HeaderName, HeaderValue) {
    let base = "mock::operator_satker::00000000-0000-0000-0000-000000000001::SKR001";
    let token = match nip {
        Some(nip) => format!("{base}::{nip}"),
        None => base.to_string(),
    };
    (
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
    )
}

async fn get_foto(server: &TestServer, nip: Option<&str>) -> axum_test::TestResponse {
    let (header, value) = bearer(nip);
    server.get("/profil/foto").add_header(header, value).await
}

async fn set_current_nip(db: &Database, nip: Option<&str>) {
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "UPDATE authenc.users SET nip = $1 WHERE id = $2",
            &[&nip, &Uuid::parse_str(USER_ID).unwrap()],
        )
        .await
        .unwrap();
}

async fn set_foto(db: &Database, nip: &str, foto: &str) {
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "UPDATE integrasi.mysimkari_pegawai SET foto = $1 WHERE nip = $2",
            &[&foto, &nip],
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn the_callers_own_photo_comes_from_the_domain_backend() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    set_current_nip(&db, Some(NIP_A)).await;
    set_foto(
        &db,
        NIP_A,
        "Ywv1QHmgThRbGQmXh6BSsU9ENAx3NtkNLODA ATANDIMA.jpeg",
    )
    .await;

    let res = get_foto(&server, Some(NIP_A)).await;
    assert_eq!(res.status_code(), 200);
    let body: serde_json::Value = res.json();
    assert_eq!(
        body["data"]["foto"],
        "Ywv1QHmgThRbGQmXh6BSsU9ENAx3NtkNLODA ATANDIMA.jpeg"
    );

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn a_stale_token_nip_does_not_read_the_former_employees_photo() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    // The IAM correction has moved the account to NIP B; the old session still
    // carries NIP A in its token.
    set_current_nip(&db, Some(NIP_B)).await;
    set_foto(&db, NIP_A, "former-employee.jpg").await;
    set_foto(&db, NIP_B, "current-employee.jpg").await;

    let res = get_foto(&server, Some(NIP_A)).await;
    assert_eq!(res.status_code(), 200);
    let body: serde_json::Value = res.json();
    assert_eq!(
        body["data"]["foto"], "current-employee.jpg",
        "the current identity row wins over the token's stale NIP: {body}"
    );

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn an_account_no_longer_linked_to_an_employee_has_no_photo() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    set_current_nip(&db, None).await;
    set_foto(&db, NIP_A, "former-employee.jpg").await;

    let res = get_foto(&server, Some(NIP_A)).await;
    assert_eq!(res.status_code(), 200);
    let body: serde_json::Value = res.json();
    assert!(
        body["data"]["foto"].is_null(),
        "an unlinked account must not fall back to the token's NIP: {body}"
    );

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn a_disabled_account_has_no_photo() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    set_current_nip(&db, Some(NIP_A)).await;
    set_foto(&db, NIP_A, "foto-uji.jpg").await;
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "UPDATE authenc.users SET enabled = false WHERE id = $1",
            &[&Uuid::parse_str(USER_ID).unwrap()],
        )
        .await
        .unwrap();

    let res = get_foto(&server, Some(NIP_A)).await;
    assert_eq!(res.status_code(), 200);
    let body: serde_json::Value = res.json();
    assert!(body["data"]["foto"].is_null(), "{body}");

    teardown_test_db(&db_name).await;
}
