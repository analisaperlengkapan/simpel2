//! Gender spesifikasi ikut dibekukan ke kolom kampanye.
//!
//! Spesifikasi khusus perempuan (Hijab) yang dipilih saat membuat kampanye lewat formulir biasa harus tetap
//! khusus perempuan di roster pengisian; kalau gendernya hilang, formulir menganggapnya berlaku untuk semua
//! dan pegawai laki-laki mengisi pilihan yang bukan miliknya.

use super::pakaian_dinas_pengisian_test::periode_berjalan;
use crate::common::{setup_test_app, teardown_test_db};
use axum_test::TestServer;
use serde_json::{Value, json};

const ADMIN: &str = "00000000-0000-0000-0000-000000000003";
const OPERATOR: &str = "00000000-0000-0000-0000-000000000001";
const PUSAT: &str = "00000000-0000-0000-0000-000000000002";

fn auth(
    mut req: axum_test::TestRequest,
    role: &str,
    user: &str,
    satker: &str,
) -> axum_test::TestRequest {
    for (k, v) in [
        ("x-user-id", user.to_string()),
        ("x-user-role", role.to_string()),
        ("x-satker-id", satker.to_string()),
        (
            "authorization",
            format!("Bearer mock::{role}::{user}::{satker}"),
        ),
    ] {
        req = req.add_header(
            reqwest::header::HeaderName::from_static(k),
            reqwest::header::HeaderValue::from_str(&v).unwrap(),
        );
    }
    req
}

#[tokio::test]
async fn a_womens_only_specification_stays_womens_only_in_the_campaign() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);

    let jenis = auth(
        server
            .post("/pakaian-dinas/jenis")
            .json(&json!({"nama": "PDH", "is_active": true})),
        "admin",
        ADMIN,
        "SKR001",
    )
    .await
    .json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut spesifikasi = Vec::new();
    for (nama, gender) in [("Hijab", "P"), ("Kemeja", "SEMUA")] {
        let id = auth(
            server.post("/pakaian-dinas/spesifikasi").json(&json!({
                "jenis_pakaian_dinas_id": jenis, "nama": nama, "gender": gender,
                "ukuran_group": "BAJU", "is_active": true})),
            "admin",
            ADMIN,
            "SKR001",
        )
        .await
        .json::<Value>()["data"]["id"]
            .as_str()
            .unwrap()
            .to_string();
        spesifikasi.push(id);
    }
    {
        let c = db.pool().get().await.unwrap();
        for (nip, jk) in [("19900101200001100001", "L"), ("19900101200001200002", "P")] {
            c.execute(
                "INSERT INTO integrasi.mysimkari_pegawai (nip, nama, satker_id, nama_satker, jabatan, jk)
                 VALUES ($1, 'Pegawai ' || $1, 'api-skr001', 'SATKER UJI', 'Staf', $2)",
                &[&nip, &jk],
            )
            .await
            .unwrap();
        }
    }
    let kampanye = auth(
        server.post("/pakaian-dinas/pengajuan").json(&json!({
            "nama": "PDH 2026", "tahun": 2026,
            "tgl_mulai": periode_berjalan().0, "tgl_selesai": periode_berjalan().1,
            "pilihan_satker": "sebagian", "spesifikasi_ids": spesifikasi,
            "satker_ids": ["SKR001"]})),
        "validator_pusat",
        PUSAT,
        "SKR001",
    )
    .await
    .json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let res = auth(
        server.get(&format!(
            "/pakaian-dinas/pengajuan/{kampanye}/satker/SKR001/pegawai"
        )),
        "operator_satker",
        OPERATOR,
        "SKR001",
    )
    .await;
    assert_eq!(res.status_code(), 200, "{:?}", res.text());
    let pakaian = res.json::<Value>()["data"]["pakaian"]
        .as_array()
        .cloned()
        .unwrap();
    let gender_dari = |nama: &str| {
        pakaian
            .iter()
            .find(|p| p["spesifikasi_nama"] == json!(nama))
            .unwrap_or_else(|| panic!("kolom {nama} tak ada: {pakaian:?}"))["subspesifikasi_gender"]
            .clone()
    };
    let id_kolom = |nama: &str| {
        pakaian
            .iter()
            .find(|p| p["spesifikasi_nama"] == json!(nama))
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    // Simpan langsung: kolom khusus perempuan ditolak untuk pegawai laki-laki, diterima untuk perempuan.
    let simpan = |nip: &'static str, kolom: String| {
        let server = &server;
        let kampanye = kampanye.clone();
        async move {
            auth(
                server
                    .put(&format!("/pakaian-dinas/pengajuan/{kampanye}/satker/SKR001/pegawai/{nip}"))
                    .json(&json!({"with_hijab": false, "ukuran": [{"pakaian_id": kolom, "ukuran": "L"}]})),
                "operator_satker",
                OPERATOR,
                "SKR001",
            )
            .await
        }
    };
    let res = simpan("19900101200001100001", id_kolom("Hijab")).await;
    assert_eq!(
        res.status_code(),
        400,
        "kolom khusus perempuan untuk laki-laki: {:?}",
        res.text()
    );
    assert!(
        res.text().contains("tidak berlaku untuk pegawai laki-laki"),
        "{:?}",
        res.text()
    );
    let res = simpan("19900101200001200002", id_kolom("Hijab")).await;
    assert_eq!(res.status_code(), 200, "perempuan: {:?}", res.text());
    let res = simpan("19900101200001100001", id_kolom("Kemeja")).await;
    assert_eq!(
        res.status_code(),
        200,
        "kolom untuk semua: {:?}",
        res.text()
    );

    assert_eq!(
        gender_dari("Hijab"),
        json!("P"),
        "Hijab harus tetap khusus perempuan"
    );
    assert_eq!(
        gender_dari("Kemeja"),
        Value::Null,
        "SEMUA disimpan sebagai tanpa gender"
    );

    // Kolom kampanye lama (gender hilang saat dibuat) dipulihkan oleh migrasi, dan menjalankannya dua kali
    // tak mengubah apa pun lagi.
    let c = db.pool().get().await.unwrap();
    c.execute(
        "UPDATE perlengkapan.pengajuan_pakaian_dinas_pakaian SET subspesifikasi_gender = NULL",
        &[],
    )
    .await
    .unwrap();
    let migrasi = include_str!("../../migrations/V033__bekukan_gender_spesifikasi.sql");
    for _ in 0..2 {
        c.batch_execute(migrasi).await.unwrap();
    }
    let baris = c
        .query(
            "SELECT spesifikasi_nama, subspesifikasi_gender FROM perlengkapan.pengajuan_pakaian_dinas_pakaian
              ORDER BY spesifikasi_nama",
            &[],
        )
        .await
        .unwrap();
    let hasil: Vec<(String, Option<String>)> = baris.iter().map(|r| (r.get(0), r.get(1))).collect();
    assert_eq!(
        hasil,
        vec![
            ("Hijab".to_string(), Some("P".to_string())),
            ("Kemeja".to_string(), None)
        ],
        "migrasi memulihkan yang L/P dan membiarkan SEMUA"
    );

    teardown_test_db(&db_name).await;
}
