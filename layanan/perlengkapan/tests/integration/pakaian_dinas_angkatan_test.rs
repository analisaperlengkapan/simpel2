//! Kampanye pakaian dinas untuk angkatan tertentu saja (V031).
//!
//! Angkatan = NIP digit 9-14 (TMT CPNS, `YYYYMM`). Kampanye berangkatan hanya membekukan pegawai
//! dengan angkatan itu, hanya membuka satker yang punya pegawai sasaran, menolak angkatan yang
//! tak sah, dan menolak kampanye yang tak akan punya satu pegawai pun.

use crate::common::{setup_test_app, teardown_test_db};
use axum_test::TestServer;
use serde_json::{Value, json};

const ADMIN: &str = "00000000-0000-0000-0000-000000000003";
const OPERATOR: &str = "00000000-0000-0000-0000-000000000001";
const PUSAT: &str = "00000000-0000-0000-0000-000000000002";
const SATKER_A: &str = "SKR001";
const SATKER_B: &str = "SKR002";

/// 18 digit: tanggal lahir (8) + angkatan (6) + jenis kelamin (1) + urutan (3).
const MEI_2025_A: &str = "199901012025051001";
const MEI_2025_B: &str = "200001012025052002";
const DES_2024_A: &str = "199801012024121003";

type Headers = Vec<(reqwest::header::HeaderName, reqwest::header::HeaderValue)>;

fn headers(role: &str, user: &str, satker: &str) -> Headers {
    vec![
        (
            reqwest::header::HeaderName::from_static("x-user-id"),
            reqwest::header::HeaderValue::from_str(user).unwrap(),
        ),
        (
            reqwest::header::HeaderName::from_static("x-user-role"),
            reqwest::header::HeaderValue::from_str(role).unwrap(),
        ),
        (
            reqwest::header::HeaderName::from_static("x-satker-id"),
            reqwest::header::HeaderValue::from_str(satker).unwrap(),
        ),
        (
            reqwest::header::HeaderName::from_static("authorization"),
            reqwest::header::HeaderValue::from_str(&format!(
                "Bearer mock::{}::{}::{}",
                role, user, satker
            ))
            .unwrap(),
        ),
    ]
}

async fn get(
    server: &TestServer,
    path: &str,
    role: &str,
    user: &str,
    satker: &str,
) -> axum_test::TestResponse {
    let mut req = server.get(path);
    for (k, v) in headers(role, user, satker) {
        req = req.add_header(k, v);
    }
    req.await
}

async fn post(
    server: &TestServer,
    path: &str,
    role: &str,
    user: &str,
    satker: &str,
    body: Value,
) -> axum_test::TestResponse {
    let mut req = server.post(path).json(&body);
    for (k, v) in headers(role, user, satker) {
        req = req.add_header(k, v);
    }
    req.await
}

/// Jenis dan spesifikasi yang dipakai kampanye. Mengembalikan `(jenis_id, spesifikasi_id)`.
async fn siapkan_pakaian(server: &TestServer) -> (String, String) {
    let res = post(
        server,
        "/pakaian-dinas/jenis",
        "admin",
        ADMIN,
        SATKER_A,
        json!({"nama": "PDH", "deskripsi": "Pakaian Dinas Harian", "is_active": true}),
    )
    .await;
    assert_eq!(res.status_code(), 201, "buat jenis: {:?}", res.text());
    let jenis_id = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let res = post(
        server,
        "/pakaian-dinas/spesifikasi",
        "admin",
        ADMIN,
        SATKER_A,
        json!({
            "jenis_pakaian_dinas_id": jenis_id,
            "nama": "Pakaian Dinas",
            "gender": "SEMUA",
            "ukuran_group": "BAJU",
            "is_active": true
        }),
    )
    .await;
    assert_eq!(res.status_code(), 201, "buat spesifikasi: {:?}", res.text());
    let spesifikasi_id = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    (jenis_id, spesifikasi_id)
}

async fn buat_kampanye(
    server: &TestServer,
    jenis_id: &str,
    spesifikasi_id: &str,
    angkatan: Option<Value>,
) -> axum_test::TestResponse {
    let hari = chrono::Utc::now().date_naive();
    let mut badan = json!({
        "nama": "Kebutuhan Pakaian Dinas",
        "tgl_mulai": (hari - chrono::Duration::days(30)).to_string(),
        "tgl_selesai": (hari + chrono::Duration::days(300)).to_string(),
        "is_reguler": true,
        "tahun": 2026,
        "pilihan_satker": "sebagian",
        "jenis_pakaian_dinas_id": jenis_id,
        "spesifikasi_ids": [spesifikasi_id],
        "satker_ids": [SATKER_A, SATKER_B]
    });
    if let Some(a) = angkatan {
        badan["angkatan"] = a;
    }
    post(
        server,
        "/pakaian-dinas/pengajuan",
        "validator_pusat",
        PUSAT,
        SATKER_A,
        badan,
    )
    .await
}

async fn nip_roster(server: &TestServer, pengajuan_id: &str, satker: &str) -> Vec<String> {
    let res = get(
        server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{satker}/pegawai"),
        "operator_satker",
        OPERATOR,
        satker,
    )
    .await;
    assert_eq!(res.status_code(), 200, "{:?}", res.text());
    let mut nips: Vec<String> = res.json::<Value>()["data"]["pegawai"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["nip"].as_str().unwrap().to_string())
        .collect();
    nips.sort();
    nips
}

/// Tiga pegawai di dua satker, selain pegawai bawaan harness (yang angkatannya `000000`).
async fn tambah_pegawai(db: &layanan_perlengkapan::shared::db::Database) {
    let client = db.pool().get().await.unwrap();
    for (nip, satker_api) in [
        (MEI_2025_A, "api-skr001"),
        (DES_2024_A, "api-skr001"),
        (MEI_2025_B, "api-skr002"),
    ] {
        client
            .execute(
                "INSERT INTO integrasi.mysimkari_pegawai (nip, nama, satker_id, nama_satker, jabatan, jk)
                 VALUES ($1, 'Pegawai ' || $1, $2, 'SATKER UJI', 'Staf', 'L')",
                &[&nip, &satker_api],
            )
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn only_the_chosen_angkatan_is_frozen_into_the_campaign() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    tambah_pegawai(&db).await;
    let (jenis, spesifikasi) = siapkan_pakaian(&server).await;

    let res = buat_kampanye(&server, &jenis, &spesifikasi, Some(json!([" 202505 "]))).await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());
    let data = res.json::<Value>()["data"].clone();
    assert_eq!(
        data["angkatan"],
        json!(["202505"]),
        "dirapikan, dan ikut di respons: {data}"
    );
    let id = data["id"].as_str().unwrap();

    assert_eq!(
        nip_roster(&server, id, SATKER_A).await,
        vec![MEI_2025_A.to_string()],
        "hanya angkatan 202505: bukan 202412 dan bukan pegawai bawaan"
    );
    assert_eq!(
        nip_roster(&server, id, SATKER_B).await,
        vec![MEI_2025_B.to_string()]
    );

    // Tanpa angkatan, semua pegawai ikut (perilaku lama) dan respons menyebut daftar kosong.
    let semua = buat_kampanye(&server, &jenis, &spesifikasi, None).await;
    assert_eq!(semua.status_code(), 201, "{:?}", semua.text());
    let semua = semua.json::<Value>()["data"].clone();
    assert_eq!(semua["angkatan"], json!([]));
    assert!(
        nip_roster(&server, semua["id"].as_str().unwrap(), SATKER_A)
            .await
            .len()
            >= 3,
        "tanpa penyaringan semua pegawai SKR001 ikut"
    );

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn several_angkatan_can_be_chosen_at_once() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    tambah_pegawai(&db).await;
    let (jenis, spesifikasi) = siapkan_pakaian(&server).await;

    let res = buat_kampanye(
        &server,
        &jenis,
        &spesifikasi,
        Some(json!(["202505", "202412"])),
    )
    .await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());
    let id = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        nip_roster(&server, &id, SATKER_A).await,
        vec![DES_2024_A.to_string(), MEI_2025_A.to_string()]
    );

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn a_satker_with_nobody_from_the_angkatan_is_not_opened() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    tambah_pegawai(&db).await;
    let (jenis, spesifikasi) = siapkan_pakaian(&server).await;

    // 202412 hanya ada di SKR001: SKR002 tak punya apa-apa untuk diisi.
    let res = buat_kampanye(&server, &jenis, &spesifikasi, Some(json!(["202412"]))).await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());
    let id = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let daftar = get(
        &server,
        &format!("/pakaian-dinas/pengajuan/{id}/satker"),
        "validator_pusat",
        PUSAT,
        SATKER_A,
    )
    .await;
    assert_eq!(daftar.status_code(), 200, "{:?}", daftar.text());
    let teks = daftar.text();
    assert!(
        teks.contains(SATKER_A),
        "satker yang punya pegawai sasaran dibuka: {teks}"
    );
    assert!(
        !teks.contains(SATKER_B),
        "satker tanpa pegawai sasaran tak boleh tampil sebagai 'belum mulai' selamanya: {teks}"
    );

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn a_unit_the_campaign_did_not_open_does_not_see_the_campaign_either() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    tambah_pegawai(&db).await;
    let (jenis, spesifikasi) = siapkan_pakaian(&server).await;

    // 202412 hanya ada di SKR001; SKR002 sama-sama disasar secara geografis tetapi tak dibukakan baris.
    let res = buat_kampanye(&server, &jenis, &spesifikasi, Some(json!(["202412"]))).await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());
    let berangkatan = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    // Kampanye tanpa angkatan: SKR002 ikut, jadi tetap melihatnya (kontrol).
    let res = buat_kampanye(&server, &jenis, &spesifikasi, None).await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());
    let biasa = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let lihat = |satker: &'static str| {
        let server = &server;
        async move {
            let r = get(
                server,
                "/pakaian-dinas/pengajuan?per_page=100",
                "operator_satker",
                OPERATOR,
                satker,
            )
            .await;
            assert_eq!(r.status_code(), 200, "{:?}", r.text());
            r.text()
        }
    };
    let a = lihat(SATKER_A).await;
    assert!(
        a.contains(&berangkatan),
        "satker yang dibuka melihat kampanyenya: {a}"
    );
    assert!(a.contains(&biasa));
    let b = lihat(SATKER_B).await;
    assert!(
        !b.contains(&berangkatan),
        "satker yang tak punya pegawai sasaran tak boleh melihat kampanye yang tak membukanya: {b}"
    );
    assert!(
        b.contains(&biasa),
        "kampanye tanpa angkatan tetap terlihat: {b}"
    );

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn a_bad_angkatan_or_one_nobody_belongs_to_is_refused_and_nothing_is_created() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    tambah_pegawai(&db).await;
    let (jenis, spesifikasi) = siapkan_pakaian(&server).await;

    for buruk in [
        json!(["2025-05"]),
        json!(["202513"]),
        json!(["202505", "abc"]),
        json!(["20255"]),
    ] {
        let res = buat_kampanye(&server, &jenis, &spesifikasi, Some(buruk.clone())).await;
        assert_eq!(
            res.status_code(),
            400,
            "{buruk} harus ditolak: {:?}",
            res.text()
        );
        assert!(
            res.text().contains("Angkatan"),
            "alasannya disebut: {:?}",
            res.text()
        );
    }
    // Sah, tetapi tak seorang pun di satker yang dipilih.
    let res = buat_kampanye(&server, &jenis, &spesifikasi, Some(json!(["209901"]))).await;
    assert_eq!(res.status_code(), 400, "{:?}", res.text());
    assert!(res.text().contains("Tidak ada pegawai"), "{:?}", res.text());

    // Penolakan tak meninggalkan kampanye setengah jadi.
    let client = db.pool().get().await.unwrap();
    let jumlah: i64 = client
        .query_one(
            "SELECT count(*) FROM perlengkapan.pengajuan_pakaian_dinas",
            &[],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(jumlah, 0);

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn a_transfer_during_creation_cannot_leave_the_units_and_the_roster_disagreeing() {
    // Pembuatan kampanye membaca MySIMKARI dua kali dalam satu transaksi: pertama untuk memilih satker yang
    // punya pegawai sasaran, lalu untuk membekukan daftar pegawainya. Pada Read Committed tiap pernyataan
    // punya potret sendiri, jadi sinkron pegawai yang memindahkan pegawai di antara keduanya membuat satker
    // lama dibuka dengan daftar kosong, satker baru tak dibuka, dan pegawainya hilang dari daftar beku.
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let sasaran = "199901012026011001"; // angkatan 202601, satu-satunya pegawai sasaran, di SKR001
    {
        let client = db.pool().get().await.unwrap();
        client
            .execute(
                "INSERT INTO integrasi.mysimkari_pegawai (nip, nama, satker_id, nama_satker, jabatan, jk)
                 VALUES ($1, 'Pegawai sasaran', 'api-skr001', 'SATKER UJI', 'Staf', 'L')",
                &[&sasaran],
            )
            .await
            .unwrap();
        // Jeda di antara pembukaan satker dan pembekuan daftar, supaya pemindahan jatuh tepat di celah itu.
        client
            .batch_execute(
                "CREATE FUNCTION perlengkapan.uji_tunda() RETURNS trigger LANGUAGE plpgsql AS
                 $$ BEGIN PERFORM pg_sleep(2); RETURN NEW; END $$;
                 CREATE TRIGGER uji_tunda BEFORE INSERT ON perlengkapan.pengajuan_pakaian_dinas_satker
                 FOR EACH ROW EXECUTE FUNCTION perlengkapan.uji_tunda();",
            )
            .await
            .unwrap();
    }
    let (jenis, spesifikasi) = siapkan_pakaian(&server).await;

    let pindahkan = async {
        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        let client = db.pool().get().await.unwrap();
        client
            .execute(
                "UPDATE integrasi.mysimkari_pegawai SET satker_id = 'api-skr002' WHERE nip = $1",
                &[&sasaran],
            )
            .await
            .unwrap();
    };
    let (res, ()) = tokio::join!(
        buat_kampanye(&server, &jenis, &spesifikasi, Some(json!(["202601"]))),
        pindahkan
    );
    assert_eq!(res.status_code(), 201, "{:?}", res.text());
    let id = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let dibuka: Vec<String> = {
        let client = db.pool().get().await.unwrap();
        client
            .query(
                "SELECT satker_id FROM perlengkapan.pengajuan_pakaian_dinas_satker
                  WHERE pengajuan_id::text = $1 ORDER BY satker_id",
                &[&id],
            )
            .await
            .unwrap()
            .iter()
            .map(|r| r.get::<_, String>(0))
            .collect()
    };
    let beku: Vec<String> = {
        let client = db.pool().get().await.unwrap();
        client
            .query(
                "SELECT DISTINCT satker_id FROM perlengkapan.pengajuan_pakaian_dinas_pegawai_snapshot
                  WHERE pengajuan_id::text = $1 ORDER BY satker_id",
                &[&id],
            )
            .await
            .unwrap()
            .iter()
            .map(|r| r.get::<_, String>(0))
            .collect()
    };
    assert_eq!(
        beku, dibuka,
        "satker yang dibuka dan satker pemilik daftar beku harus sama: dibuka {dibuka:?}, beku {beku:?}"
    );
    assert_eq!(
        nip_roster(&server, &id, SATKER_A).await,
        vec![sasaran.to_string()],
        "pegawai sasaran ada di daftar beku, di satker tempat ia berada saat kampanye dibuat"
    );

    teardown_test_db(&db_name).await;
}
