//! The profile photo is served by this domain, not by Authenc.
//!
//! The microfrontend may not call `/api/v1/auth/me`: only the Portal IAM
//! console may reach Authenc. `GET /profil/foto` reads the caller's own
//! `integrasi.mysimkari_pegawai.foto` using the NIP in the validated token.
//! These tests pin the properties that make that safe: the photo comes from
//! the TOKEN (never from anything the caller names), and an account without a
//! NIP is answered with "no photo" instead of a lookup.

use crate::common::{setup_test_app, teardown_test_db};
use axum_test::TestServer;
use reqwest::header::{AUTHORIZATION, HeaderValue};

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

#[tokio::test]
async fn the_callers_own_photo_comes_from_the_domain_backend() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "UPDATE integrasi.mysimkari_pegawai SET foto = $1 WHERE nip = $2",
            &[
                &"Ywv1QHmgThRbGQmXh6BSsU9ENAx3NtkNLODA ATANDIMA.jpeg",
                &NIP_A,
            ],
        )
        .await
        .unwrap();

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
async fn the_photo_comes_from_the_token_not_from_a_named_nip() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "UPDATE integrasi.mysimkari_pegawai SET foto = 'foto-uji-a.jpg' WHERE nip = $1",
            &[&NIP_A],
        )
        .await
        .unwrap();

    // The same request shape, but the token belongs to B, whose photo is unset.
    let res = get_foto(&server, Some(NIP_B)).await;
    assert_eq!(res.status_code(), 200);
    let body: serde_json::Value = res.json();
    assert!(
        body["data"]["foto"].is_null(),
        "must not read A's photo for B's token: {body}"
    );

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn an_account_without_a_nip_has_no_photo() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);

    let res = get_foto(&server, None).await;
    assert_eq!(res.status_code(), 200);
    let body: serde_json::Value = res.json();
    assert!(body["data"]["foto"].is_null(), "{body}");

    teardown_test_db(&db_name).await;
}
