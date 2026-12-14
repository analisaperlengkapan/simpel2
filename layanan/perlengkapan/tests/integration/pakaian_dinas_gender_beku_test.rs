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

    // Kolom kampanye lama (gender hilang saat dibuat) dipulihkan oleh migrasi HANYA bila datanya membuktikan
    // gender itu sudah berlaku saat kampanye dibuat. Menjalankannya dua kali tak mengubah apa pun lagi.
    let c = db.pool().get().await.unwrap();
    let migrasi = include_str!("../../migrations/V033__bekukan_gender_spesifikasi.sql");
    let gender_hijab = || async {
        c.query_one(
            "SELECT subspesifikasi_gender FROM perlengkapan.pengajuan_pakaian_dinas_pakaian
              WHERE spesifikasi_nama = 'Hijab'",
            &[],
        )
        .await
        .unwrap()
        .get::<_, Option<String>>(0)
    };
    let jadikan_lama = || async {
        c.execute(
            "UPDATE perlengkapan.pengajuan_pakaian_dinas_pakaian SET subspesifikasi_gender = NULL",
            &[],
        )
        .await
        .unwrap();
    };

    // 1. Spesifikasi diubah admin SESUDAH kampanye: tak ada bukti gender lamanya, kolom dibiarkan.
    jadikan_lama().await;
    c.execute(
        "UPDATE perlengkapan.ms_spesifikasi_pakaian_dinas SET updated_at = now() + interval '1 day'
          WHERE nama = 'Hijab'",
        &[],
    )
    .await
    .unwrap();
    c.batch_execute(migrasi).await.unwrap();
    assert_eq!(
        gender_hijab().await,
        None,
        "spesifikasi diubah sesudah kampanye: jangan ditebak"
    );

    // 2. Spesifikasi tak pernah diubah, tetapi ada jawaban tersimpan dari pegawai ber-gender lain.
    // Pemicu `updated_at` membuat spesifikasi tak bisa "dimundurkan"; yang dimajukan adalah kampanyenya
    // (dibuat sesudah perubahan terakhir spesifikasi).
    c.execute(
        "UPDATE perlengkapan.pengajuan_pakaian_dinas SET created_at = now() + interval '2 days'",
        &[],
    )
    .await
    .unwrap();
    c.execute(
        "INSERT INTO perlengkapan.pengajuan_pakaian_dinas_satker_pegawai_ukuran
             (pengajuan_satker_id, pegawai_id, pakaian_id, ukuran)
         SELECT sp.pengajuan_satker_id, sp.id, pk.id, 'L'
           FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai sp,
                perlengkapan.pengajuan_pakaian_dinas_pakaian pk
          WHERE sp.nip = '19900101200001100001' AND pk.spesifikasi_nama = 'Hijab'",
        &[],
    )
    .await
    .unwrap();
    c.batch_execute(migrasi).await.unwrap();
    assert_eq!(
        gender_hijab().await,
        None,
        "jawaban laki-laki yang sudah tersimpan tak boleh tersembunyi"
    );
    c.execute(
        "DELETE FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai_ukuran u
          USING perlengkapan.pengajuan_pakaian_dinas_satker_pegawai sp
          WHERE sp.id = u.pegawai_id AND sp.nip = '19900101200001100001'",
        &[],
    )
    .await
    .unwrap();

    // 3. Terbukti (tak diubah, tak ada jawaban yang bertentangan): dipulihkan, dan dua kali jalan sama saja.
    for _ in 0..2 {
        c.batch_execute(migrasi).await.unwrap();
    }
    assert_eq!(
        gender_hijab().await.as_deref(),
        Some("P"),
        "yang terbukti dipulihkan"
    );
    let kemeja: Option<String> = c
        .query_one(
            "SELECT subspesifikasi_gender FROM perlengkapan.pengajuan_pakaian_dinas_pakaian
              WHERE spesifikasi_nama = 'Kemeja'",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(kemeja, None, "SEMUA tetap tanpa gender");

    teardown_test_db(&db_name).await;
}

/// Kampanye khusus Hijab: satker yang pegawainya hanya laki-laki tak punya sel yang bisa diisi, dan tombol Ajukan
/// menuntut sekurangnya satu ukuran. Satker itu tak boleh dibuka; satker dengan sedikitnya satu perempuan dibuka;
/// bila tak ada satker yang berlaku sama sekali, pembuatan ditolak dengan pesan yang jelas.
#[tokio::test]
async fn a_satker_with_no_applicable_column_is_not_opened() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);

    let jenis = auth(
        server
            .post("/pakaian-dinas/jenis")
            .json(&json!({"nama": "Hijab saja", "is_active": true})),
        "admin",
        ADMIN,
        "SKR001",
    )
    .await
    .json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let hijab = auth(
        server.post("/pakaian-dinas/spesifikasi").json(&json!({
            "jenis_pakaian_dinas_id": jenis, "nama": "Hijab", "gender": "P",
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
    {
        let c = db.pool().get().await.unwrap();
        // SKR001: satu perempuan dan laki-laki. SKR003: hanya laki-laki (bawaan fixture)
        for (nip, api, jk) in [
            ("19900101200001100001", "api-skr001", "L"),
            ("19900101200001200002", "api-skr001", "P"),
        ] {
            c.execute(
                "INSERT INTO integrasi.mysimkari_pegawai (nip, nama, satker_id, nama_satker, jabatan, jk)
                 VALUES ($1, 'Pegawai ' || $1, $2, 'SATKER UJI', 'Staf', $3)",
                &[&nip, &api, &jk],
            )
            .await
            .unwrap();
        }
    }
    let buat = |satker: Vec<&'static str>| {
        let server = &server;
        let hijab = hijab.clone();
        async move {
            auth(
                server.post("/pakaian-dinas/pengajuan").json(&json!({
                    "nama": "Hijab 2026", "tahun": 2026,
                    "tgl_mulai": periode_berjalan().0, "tgl_selesai": periode_berjalan().1,
                    "pilihan_satker": "sebagian", "spesifikasi_ids": [hijab],
                    "satker_ids": satker})),
                "validator_pusat",
                PUSAT,
                "SKR001",
            )
            .await
        }
    };

    // Dua satker disasar: hanya yang punya perempuan dibuka.
    let res = buat(vec!["SKR001", "SKR003"]).await;
    assert_eq!(res.status_code(), 201, "{}", res.text());
    let id: uuid::Uuid = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let dibuka: Vec<String> = db
        .pool()
        .get()
        .await
        .unwrap()
        .query(
            "SELECT satker_id FROM perlengkapan.pengajuan_pakaian_dinas_satker
              WHERE pengajuan_id = $1 ORDER BY 1",
            &[&id],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| r.get(0))
        .collect();
    assert_eq!(
        dibuka,
        vec!["SKR001"],
        "satker tanpa sel berlaku tak boleh dibuka"
    );

    // Tak ada satker yang berlaku: ditolak, bukan kampanye yang tak bisa diajukan siapa pun.
    let res = buat(vec!["SKR003"]).await;
    assert_eq!(res.status_code(), 400, "{}", res.text());
    assert!(
        res.text().contains("kolom ukuran berlaku"),
        "pesannya harus menjelaskan sebabnya: {}",
        res.text()
    );

    teardown_test_db(&db_name).await;
}

/// Kampanye khusus Hijab di satker campuran: daftar pegawai kampanye hanya memuat yang punya kolom berlaku
/// (kesiapan dan progres tak menghitung yang tak punya sel untuk diisi), dan satker yang tak dibuka (semuanya
/// laki-laki) tak melihat kampanyenya meski ia berada dalam cakupan geografis kampanye.
#[tokio::test]
async fn only_employees_with_an_applicable_column_are_frozen_and_unopened_satkers_do_not_see_it() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);

    let jenis = auth(
        server
            .post("/pakaian-dinas/jenis")
            .json(&json!({"nama": "Hijab saja", "is_active": true})),
        "admin",
        ADMIN,
        "SKR001",
    )
    .await
    .json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let hijab = auth(
        server.post("/pakaian-dinas/spesifikasi").json(&json!({
            "jenis_pakaian_dinas_id": jenis, "nama": "Hijab", "gender": "P",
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
    {
        let c = db.pool().get().await.unwrap();
        for (nip, jk) in [
            ("19900101200001100001", "L"),
            ("19900101200001100002", "L"),
            ("19900101200001100003", "L"),
            ("19900101200001200004", "P"),
        ] {
            c.execute(
                "INSERT INTO integrasi.mysimkari_pegawai (nip, nama, satker_id, nama_satker, jabatan, jk)
                 VALUES ($1, 'Pegawai ' || $1, 'api-skr001', 'SATKER UJI', 'Staf', $2)",
                &[&nip, &jk],
            )
            .await
            .unwrap();
        }
    }
    // Tanpa satker_ids: seluruh cakupan (semua satker). SKR003 hanya berisi laki-laki.
    let res = auth(
        server.post("/pakaian-dinas/pengajuan").json(&json!({
            "nama": "Hijab semua", "tahun": 2026,
            "tgl_mulai": periode_berjalan().0, "tgl_selesai": periode_berjalan().1,
            "pilihan_satker": "semua", "spesifikasi_ids": [hijab]})),
        "validator_pusat",
        PUSAT,
        "SKR001",
    )
    .await;
    assert_eq!(res.status_code(), 201, "{}", res.text());
    let id: uuid::Uuid = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    // Hanya perempuan yang dibekukan; laki-laki satker itu tak ikut terhitung belum selesai.
    let pegawai: Vec<(String, String)> = db
        .pool()
        .get()
        .await
        .unwrap()
        .query(
            "SELECT satker_id, upper(jenis_kelamin)
               FROM perlengkapan.pengajuan_pakaian_dinas_pegawai_snapshot
              WHERE pengajuan_id = $1 AND satker_id = 'SKR001'",
            &[&id],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| (r.get(0), r.get(1)))
        .collect();
    assert!(
        !pegawai.is_empty() && pegawai.iter().all(|(_, jk)| jk == "P"),
        "hanya pegawai dengan kolom berlaku yang dibekukan: {pegawai:?}"
    );

    // Pembaca di satker yang tak dibuka (SKR003, hanya laki-laki) tak melihat kampanye ini; yang dibuka melihat.
    let ada = |satker: &'static str, peran: &'static str| {
        let server = &server;
        async move {
            let res = auth(
                server.get(&format!("/pakaian-dinas/pengajuan/{id}")),
                peran,
                OPERATOR,
                satker,
            )
            .await;
            res.status_code().as_u16()
        }
    };
    assert_eq!(ada("SKR001", "operator_satker").await, 200);
    assert_eq!(
        ada("SKR003", "operator_satker").await,
        404,
        "satker tanpa baris kerja tak melihat kampanyenya"
    );

    teardown_test_db(&db_name).await;
}
