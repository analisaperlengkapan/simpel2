//! Cakupan kampanye pakaian dinas yang dinamis (V032): semua satker, satu atau lebih wilayah hukum
//! Kejaksaan Tinggi, atau satuan kerja tertentu, dan di semuanya boleh mengecualikan Kejaksaan
//! Agung dan unit pusat (satker di luar semua Kejaksaan Tinggi, wilayah SIMAN 0199).

use crate::common::{setup_test_app, teardown_test_db};
use axum_test::TestServer;
use serde_json::{Value, json};

const ADMIN: &str = "00000000-0000-0000-0000-000000000003";
const OPERATOR: &str = "00000000-0000-0000-0000-000000000001";
const PUSAT: &str = "00000000-0000-0000-0000-000000000002";
const SATKER_A: &str = "SKR001";
const SATKER_C: &str = "SKR003";
/// Satker pusat: tak punya Kejaksaan Tinggi di atasnya.
const KEJAGUNG: &str = "00";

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

/// Kampanye dengan badan bebas (lingkup menentukan sisanya).
async fn buat(
    server: &TestServer,
    jenis_id: &str,
    spesifikasi_id: &str,
    lingkup: Value,
) -> axum_test::TestResponse {
    let hari = chrono::Utc::now().date_naive();
    let mut badan = json!({
        "nama": "Kebutuhan Pakaian Dinas",
        "tgl_mulai": (hari - chrono::Duration::days(30)).to_string(),
        "tgl_selesai": (hari + chrono::Duration::days(300)).to_string(),
        "is_reguler": true,
        "tahun": 2026,
        "jenis_pakaian_dinas_id": jenis_id,
        "spesifikasi_ids": [spesifikasi_id],
    });
    for (k, v) in lingkup.as_object().unwrap() {
        badan[k] = v.clone();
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

/// Semua nilai `satker_id` di sebuah jawaban, di kedalaman mana pun.
fn kumpulkan_satker(v: &Value, hasil: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                if (k == "satker_id" || k == "kode_satker")
                    && let Some(s) = x.as_str()
                {
                    hasil.push(s.to_string());
                }
                kumpulkan_satker(x, hasil);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| kumpulkan_satker(x, hasil)),
        _ => {}
    }
}

async fn satker_kampanye(server: &TestServer, id: &str) -> Vec<String> {
    let res = get(
        server,
        &format!("/pakaian-dinas/pengajuan/{id}/satker"),
        "validator_pusat",
        PUSAT,
        SATKER_A,
    )
    .await;
    assert_eq!(res.status_code(), 200, "{:?}", res.text());
    let mut daftar = Vec::new();
    kumpulkan_satker(&res.json::<Value>(), &mut daftar);
    daftar.sort();
    daftar.dedup();
    daftar
}

/// Apakah operator satker `satker` melihat kampanye `id` di daftarnya.
async fn terlihat_oleh(server: &TestServer, id: &str, satker: &str) -> bool {
    let res = get(
        server,
        "/pakaian-dinas/pengajuan",
        "operator_satker",
        OPERATOR,
        satker,
    )
    .await;
    assert_eq!(res.status_code(), 200, "{:?}", res.text());
    res.text().contains(id)
}

/// Kejaksaan Agung beserta seorang pegawai: satker tanpa Kejaksaan Tinggi di atasnya.
async fn tambah_kejagung(db: &layanan_perlengkapan::shared::db::Database) {
    let client = db.pool().get().await.unwrap();
    client
        .execute(
            "INSERT INTO integrasi.mysimkari_satker (kode_satker, nama_satker, wilayah, tipe_satker, api_id, parent_id)
             VALUES ('00', 'KEJAKSAAN AGUNG', 'II', 'Kejaksaan Agung', 'api-00', NULL)
             ON CONFLICT (kode_satker) DO NOTHING",
            &[],
        )
        .await
        .unwrap();
    client
        .execute(
            "INSERT INTO integrasi.mysimkari_pegawai (nip, nama, satker_id, nama_satker, jabatan, jk)
             VALUES ('197001012000011001', 'Pegawai Pusat', 'api-00', 'KEJAKSAAN AGUNG', 'Jaksa', 'L')",
            &[],
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn one_wilayah_keeps_the_old_behaviour_and_hides_the_campaign_from_other_regions() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (jenis, spek) = siapkan_pakaian(&server).await;

    let res = buat(
        &server,
        &jenis,
        &spek,
        json!({"pilihan_satker": "wilayah", "wilayah_id": "KJT01"}),
    )
    .await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());
    let data = res.json::<Value>()["data"].clone();
    let id = data["id"].as_str().unwrap();
    assert_eq!(data["wilayah_ids"], json!(["KJT01"]));
    let satker = satker_kampanye(&server, id).await;
    assert!(
        satker.contains(&"SKR001".to_string()) && satker.contains(&"SKR002".to_string()),
        "{satker:?}"
    );
    assert!(
        !satker.contains(&SATKER_C.to_string()),
        "SKR003 ada di wilayah lain: {satker:?}"
    );
    assert!(terlihat_oleh(&server, id, SATKER_A).await);
    assert!(
        !terlihat_oleh(&server, id, SATKER_C).await,
        "operator wilayah lain tak melihatnya"
    );

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn several_wilayah_are_one_campaign_seen_by_each_of_them() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (jenis, spek) = siapkan_pakaian(&server).await;

    let res = buat(
        &server,
        &jenis,
        &spek,
        json!({"pilihan_satker": "wilayah", "wilayah_ids": ["KJT02", "KJT01", "KJT01"]}),
    )
    .await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());
    let data = res.json::<Value>()["data"].clone();
    let id = data["id"].as_str().unwrap();
    assert_eq!(
        data["wilayah_ids"],
        json!(["KJT01", "KJT02"]),
        "dirapikan dan tanpa ganda: {data}"
    );
    let satker = satker_kampanye(&server, id).await;
    for kode in ["SKR001", "SKR002", "SKR003"] {
        assert!(
            satker.contains(&kode.to_string()),
            "{kode} ada di salah satu wilayah: {satker:?}"
        );
    }
    // Pembatas akses mengikuti daftar satker yang dijabarkan: dua wilayah, dua-duanya melihat.
    assert!(terlihat_oleh(&server, id, SATKER_A).await);
    assert!(terlihat_oleh(&server, id, SATKER_C).await);

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn all_satker_except_kejaksaan_agung_leaves_out_every_satker_without_a_kejati() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    tambah_kejagung(&db).await;
    let (jenis, spek) = siapkan_pakaian(&server).await;

    let semua = buat(&server, &jenis, &spek, json!({"pilihan_satker": "semua"})).await;
    assert_eq!(semua.status_code(), 201, "{:?}", semua.text());
    let id_semua = semua.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        satker_kampanye(&server, &id_semua)
            .await
            .contains(&KEJAGUNG.to_string()),
        "tanpa pengecualian, Kejaksaan Agung ikut"
    );

    let res = buat(
        &server,
        &jenis,
        &spek,
        json!({"pilihan_satker": "semua", "kecualikan_pusat": true}),
    )
    .await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());
    let data = res.json::<Value>()["data"].clone();
    assert_eq!(data["kecualikan_pusat"], json!(true));
    let id = data["id"].as_str().unwrap();
    let satker = satker_kampanye(&server, id).await;
    assert!(
        !satker.contains(&KEJAGUNG.to_string()),
        "Kejaksaan Agung dikecualikan: {satker:?}"
    );
    for kode in ["SKR001", "SKR002", "SKR003"] {
        assert!(
            satker.contains(&kode.to_string()),
            "{kode} tetap ikut: {satker:?}"
        );
    }
    assert!(
        terlihat_oleh(&server, id, SATKER_C).await,
        "satker di bawah Kejati melihatnya"
    );

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn chosen_satker_can_be_narrowed_too_and_a_scope_with_nobody_left_is_refused() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    tambah_kejagung(&db).await;
    let (jenis, spek) = siapkan_pakaian(&server).await;

    let res = buat(
        &server,
        &jenis,
        &spek,
        json!({"pilihan_satker": "sebagian", "satker_ids": ["SKR001", "00"], "kecualikan_pusat": true}),
    )
    .await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());
    let id = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        satker_kampanye(&server, &id).await,
        vec!["SKR001".to_string()]
    );

    // Hanya satker pusat yang dipilih, lalu pusat dikecualikan: tak ada yang tersisa.
    let res = buat(
        &server,
        &jenis,
        &spek,
        json!({"pilihan_satker": "sebagian", "satker_ids": ["00"], "kecualikan_pusat": true}),
    )
    .await;
    assert_eq!(res.status_code(), 400, "{:?}", res.text());
    assert!(res.text().contains("dikecualikan"), "{:?}", res.text());

    // Wilayah yang tak dikenal ditolak dengan namanya, bukan menghasilkan kampanye kosong.
    let res = buat(
        &server,
        &jenis,
        &spek,
        json!({"pilihan_satker": "wilayah", "wilayah_ids": ["KJT01", "TAK-ADA"]}),
    )
    .await;
    assert_eq!(res.status_code(), 400, "{:?}", res.text());
    assert!(res.text().contains("TAK-ADA"), "{:?}", res.text());

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn the_satker_picker_marks_pusat_filters_and_is_for_the_campaign_author_only() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    tambah_kejagung(&db).await;

    let res = get(
        &server,
        "/pakaian-dinas/satker-pilihan",
        "validator_pusat",
        PUSAT,
        SATKER_A,
    )
    .await;
    assert_eq!(res.status_code(), 200, "{:?}", res.text());
    let daftar = res.json::<Value>()["data"].clone();
    let cari = |kode: &str| {
        daftar
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["kode"] == kode)
            .cloned()
    };
    assert_eq!(
        cari("00").unwrap()["pusat"],
        json!(true),
        "Kejaksaan Agung ditandai pusat"
    );
    assert_eq!(cari("SKR001").unwrap()["pusat"], json!(false));
    assert_eq!(cari("SKR001").unwrap()["wilayah_kode"], json!("KJT01"));

    let res = get(
        &server,
        "/pakaian-dinas/satker-pilihan?q=uji%20c",
        "validator_pusat",
        PUSAT,
        SATKER_A,
    )
    .await;
    let hit: Vec<String> = res.json::<Value>()["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["kode"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        hit,
        vec!["SKR003".to_string()],
        "pencarian pada nama, tak peka huruf"
    );
    let res = get(
        &server,
        "/pakaian-dinas/satker-pilihan?wilayah=KJT02",
        "validator_pusat",
        PUSAT,
        SATKER_A,
    )
    .await;
    let hit: Vec<String> = res.json::<Value>()["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["kode"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(hit, vec!["KJT02".to_string(), "SKR003".to_string()]);

    let res = get(
        &server,
        "/pakaian-dinas/satker-pilihan",
        "operator_satker",
        OPERATOR,
        SATKER_A,
    )
    .await;
    assert_eq!(res.status_code(), 403, "operator bukan pembuat kampanye");
    let _ = ADMIN;

    teardown_test_db(&db_name).await;
}

// ── kode satker di pemilih: satu jenis (Kemenkeu 6 digit), dan 00 = 005016 ───────────────────────────────────────

/// Pasangan SIMAN `kdsatker_keu` (digit 10-15 = kode Kemenkeu) untuk `kode_satker`, yang terverifikasi.
async fn pasangkan_siman(
    db: &layanan_perlengkapan::shared::db::Database,
    kode_satker: &str,
    kdsatker_keu: &str,
) {
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "INSERT INTO integrasi.satker_code_map (kode_satker, kdsatker_keu, nama_satker, verified)
             VALUES ($1, $2, $1, TRUE) ON CONFLICT (kode_satker) DO UPDATE SET kdsatker_keu = EXCLUDED.kdsatker_keu",
            &[&kode_satker, &kdsatker_keu],
        )
        .await
        .unwrap();
}

async fn pilihan(server: &TestServer, query: &str) -> Vec<Value> {
    let res = get(
        server,
        &format!("/pakaian-dinas/satker-pilihan{query}"),
        "validator_pusat",
        PUSAT,
        SATKER_A,
    )
    .await;
    assert_eq!(res.status_code(), 200, "{:?}", res.text());
    res.json::<Value>()["data"].as_array().unwrap().clone()
}

#[tokio::test]
async fn the_satker_picker_shows_the_kemenkeu_code_and_offers_00_only_when_005016_is_absent() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    tambah_kejagung(&db).await;
    // SKR001 dipasangkan ke kode SIMAN: digit 10-15 = 006050. Dua satker lain tanpa pasangan: satu berkode 6 digit
    // (memakai kodenya sendiri) dan satu yang bukan (tak ada kode yang ditampilkan).
    pasangkan_siman(&db, "SKR001", "006010600006050000KD").await;
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "INSERT INTO integrasi.mysimkari_satker (kode_satker, nama_satker, wilayah, tipe_satker, api_id, parent_id)
             VALUES ('123456', 'UNIT ENAM DIGIT', 'II', 'Unit Pusat', 'api-123456', NULL),
                    ('TANPA01', 'TANPA PASANGAN', 'II', 'Kejaksaan Negeri', 'api-tanpa01', NULL)",
            &[],
        )
        .await
        .unwrap();

    let daftar = pilihan(&server, "").await;
    let cari = |kode: &str| daftar.iter().find(|s| s["kode"] == kode).cloned();
    assert_eq!(
        cari("SKR001").unwrap()["kode_kemenkeu"],
        json!("006050"),
        "dari digit 10-15 kode SIMAN"
    );
    assert_eq!(
        cari("SKR001").unwrap()["kode"],
        json!("SKR001"),
        "identitasnya tetap kode MySIMKARI"
    );
    assert_eq!(
        cari("123456").unwrap()["kode_kemenkeu"],
        json!("123456"),
        "tanpa pasangan tetapi sudah 6 digit"
    );
    assert_eq!(
        cari("TANPA01").unwrap()["kode_kemenkeu"],
        Value::Null,
        "tanpa pasangan dan bukan 6 digit: tak ada yang ditampilkan"
    );
    assert!(
        cari("00").is_some(),
        "tanpa 005016, Kejaksaan Agung tetap ditawarkan"
    );

    // Jaksa Agung Muda Bidang Pembinaan ada: 00 dan 005016 adalah satu satker, jadi hanya 005016 yang ditawarkan.
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "INSERT INTO integrasi.mysimkari_satker (kode_satker, nama_satker, wilayah, tipe_satker, api_id, parent_id)
             VALUES ('005016', 'JAKSA AGUNG MUDA BIDANG PEMBINAAN', 'II', 'Unit Pusat', 'api-005016', NULL)",
            &[],
        )
        .await
        .unwrap();
    pasangkan_siman(&db, "005016", "006010199005016000KP").await;
    // Sisa tarikan lama yang tak pernah hilang: tak ditawarkan, di pemilih maupun di wilayah Kejaksaan Agung.
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "INSERT INTO integrasi.mysimkari_satker (kode_satker, nama_satker, wilayah, tipe_satker, api_id, parent_id)
             VALUES ('0100000', 'KEJAKSAAN AGUNG REPUBLIK INDONESIA', 'II', 'Kejaksaan Agung', 'api-0100000', NULL)",
            &[],
        )
        .await
        .unwrap();
    let daftar = pilihan(&server, "").await;
    let cari = |kode: &str| daftar.iter().find(|s| s["kode"] == kode).cloned();
    assert!(cari("0100000").is_none(), "0100000 tidak ditawarkan");
    assert!(cari("00").is_none(), "00 tidak lagi ditawarkan");
    let jam = cari("005016").expect("005016 ditawarkan");
    assert_eq!(jam["kode_kemenkeu"], json!("005016"));
    assert_eq!(jam["pusat"], json!(true));

    // Kode Kemenkeu juga dapat dicari, bukan hanya nama dan kode MySIMKARI.
    let hit: Vec<String> = pilihan(&server, "?q=006050")
        .await
        .iter()
        .map(|s| s["kode"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(hit, vec!["SKR001".to_string()]);

    // Yang sudah terpasang pada kampanye lama tetap sah: 00 masih bisa menjadi satker kampanye.
    let (jenis, spek) = siapkan_pakaian(&server).await;
    let res = buat(
        &server,
        &jenis,
        &spek,
        json!({"pilihan_satker": "sebagian", "satker_ids": ["005016"]}),
    )
    .await;
    assert_eq!(
        res.status_code(),
        400,
        "pilihan eksplisit 005016 juga harus menahan pegawai yang masih di 00: {:?}",
        res.text()
    );
    assert!(
        res.text().contains("rekonsiliasi"),
        "pesannya harus menyebut rekonsiliasi: {:?}",
        res.text()
    );

    let res = buat(
        &server,
        &jenis,
        &spek,
        json!({"pilihan_satker": "sebagian", "satker_ids": ["00"]}),
    )
    .await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());
    teardown_test_db(&db_name).await;
}

// ── "KEJAKSAAN AGUNG" adalah sebuah wilayah hukum, bukan hanya satker ─────────────────────────────────────────────

#[tokio::test]
async fn kejaksaan_agung_is_not_offered_when_it_has_no_target_unit() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    // Hanya 0100000 yang tersisa sebagai satker pusat, dan ia memang disembunyikan. Wilayah
    // Kejaksaan Agung tak punya satu pun satker sasaran, jadi tak boleh ditawarkan.
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "INSERT INTO integrasi.mysimkari_satker (kode_satker, nama_satker, wilayah, tipe_satker, api_id, parent_id)
             VALUES ('0100000', 'KEJAKSAAN AGUNG REPUBLIK INDONESIA', 'PUSAT', 'Kejaksaan Agung', 'api-0100000', NULL)",
            &[],
        )
        .await
        .unwrap();

    let res = get(
        &server,
        "/pakaian-dinas/wilayah-pilihan",
        "validator_pusat",
        PUSAT,
        SATKER_A,
    )
    .await;
    assert_eq!(res.status_code(), 200, "{:?}", res.text());
    let daftar = res.json::<Value>()["data"].as_array().unwrap().clone();
    assert!(
        daftar.iter().all(|w| w["kode"] != "pusat"),
        "Kejaksaan Agung tanpa satker sasaran tak boleh ditawarkan: {daftar:?}"
    );
    assert!(
        daftar.iter().any(|w| w["kode"] == "KJT01"),
        "Kejaksaan Tinggi tetap ada: {daftar:?}"
    );

    // Pilihan lama yang masih mengirim "pusat" bersama Kejati yang sah tidak boleh menolak
    // seluruh kampanye: pusat yang kosong dilewati, satker Kejati tetap dibekukan.
    let (jenis, spek) = siapkan_pakaian(&server).await;
    let res = buat(
        &server,
        &jenis,
        &spek,
        json!({"pilihan_satker": "wilayah", "wilayah_ids": ["pusat", "KJT01"]}),
    )
    .await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());
    let id = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let satker = satker_kampanye(&server, &id).await;
    assert!(
        satker.contains(&"SKR001".to_string()) && satker.contains(&"SKR002".to_string()),
        "satker Kejati tetap ikut: {satker:?}"
    );
    assert!(
        !satker.contains(&"0100000".to_string()),
        "0100000 tetap tersembunyi: {satker:?}"
    );

    // Hanya "pusat" dan kosong: tak ada yang bisa dibuka, jadi tetap ditolak.
    let res = buat(
        &server,
        &jenis,
        &spek,
        json!({"pilihan_satker": "wilayah", "wilayah_ids": ["pusat"]}),
    )
    .await;
    assert_eq!(res.status_code(), 400, "{:?}", res.text());

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn kejaksaan_agung_is_a_wilayah_in_the_list_and_resolves_to_the_satker_without_a_kejati() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    tambah_kejagung(&db).await;

    let res = get(
        &server,
        "/pakaian-dinas/wilayah-pilihan",
        "validator_pusat",
        PUSAT,
        SATKER_A,
    )
    .await;
    assert_eq!(res.status_code(), 200, "{:?}", res.text());
    let daftar = res.json::<Value>()["data"].as_array().unwrap().clone();
    assert_eq!(
        daftar[0]["kode"],
        json!("pusat"),
        "Kejaksaan Agung di urutan pertama"
    );
    assert_eq!(daftar[0]["nama"], json!("KEJAKSAAN AGUNG"));
    assert!(
        daftar.iter().skip(1).any(|w| w["kode"] == "KJT01"),
        "Kejaksaan Tinggi tetap ada: {daftar:?}"
    );
    let res = get(
        &server,
        "/pakaian-dinas/wilayah-pilihan",
        "operator_satker",
        OPERATOR,
        SATKER_A,
    )
    .await;
    assert_eq!(res.status_code(), 403, "daftar ini untuk pembuat kampanye");

    // Kejaksaan Agung saja: hanya satker tanpa Kejati. Satker daerah tak ikut.
    let (jenis, spek) = siapkan_pakaian(&server).await;
    let res = buat(
        &server,
        &jenis,
        &spek,
        json!({"pilihan_satker": "wilayah", "wilayah_ids": ["pusat"]}),
    )
    .await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());
    let id = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let satker = satker_kampanye(&server, &id).await;
    assert!(
        satker.contains(&"00".to_string()),
        "Kejaksaan Agung ikut: {satker:?}"
    );
    assert!(
        !satker.contains(&"SKR001".to_string()),
        "satker daerah tak ikut: {satker:?}"
    );

    // Kejaksaan Agung bersama sebuah Kejati: gabungan keduanya, dan bukan "satu wilayah" bagi pembatas akses.
    let res = buat(
        &server,
        &jenis,
        &spek,
        json!({"pilihan_satker": "wilayah", "wilayah_ids": ["pusat", "KJT01"]}),
    )
    .await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());
    let id = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let satker = satker_kampanye(&server, &id).await;
    assert!(
        satker.contains(&"00".to_string()) && satker.contains(&"SKR001".to_string()),
        "{satker:?}"
    );

    // 00 dan 005016 satu satker, tetapi keberadaan 005016 tidak membuktikan pegawai sudah pindah.
    // Kampanye pusat yang hanya menyasar 005016 tak boleh membekukan daftar tanpa pegawai yang masih di 00.
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "INSERT INTO integrasi.mysimkari_satker (kode_satker, nama_satker, wilayah, tipe_satker, api_id, parent_id)
             VALUES ('005016', 'JAKSA AGUNG MUDA BIDANG PEMBINAAN', 'II', 'Unit Pusat', 'api-005016', NULL)",
            &[],
        )
        .await
        .unwrap();
    // Sinkronisasi menyimpan pegawai yang hilang dari tarikan sebagai nonaktif untuk audit.
    // Rekonsiliasi tidak memindahkan mereka, jadi mereka tak boleh menahan kampanye selamanya.
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "INSERT INTO integrasi.mysimkari_pegawai
                 (nip, nama, satker_id, nama_satker, jabatan, jk, status_pegawai)
             VALUES ('197001012000011002', 'Pegawai Pusat Nonaktif', 'api-00',
                     'KEJAKSAAN AGUNG', 'Jaksa', 'L', 'nonaktif')",
            &[],
        )
        .await
        .unwrap();
    // Pegawai nonaktif di satker tujuan juga tak boleh masuk daftar beku baru.
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "INSERT INTO integrasi.mysimkari_pegawai
                 (nip, nama, satker_id, nama_satker, jabatan, jk, status_pegawai)
             VALUES ('197001012000011003', 'Pegawai 005016 Nonaktif', 'api-005016',
                     'JAKSA AGUNG MUDA BIDANG PEMBINAAN', 'Jaksa', 'L', 'nonaktif')",
            &[],
        )
        .await
        .unwrap();
    let res = buat(
        &server,
        &jenis,
        &spek,
        json!({"pilihan_satker": "wilayah", "wilayah_ids": ["pusat"]}),
    )
    .await;
    assert_eq!(
        res.status_code(),
        400,
        "pegawai aktif yang masih di 00 harus menahan kampanye: {:?}",
        res.text()
    );
    assert!(
        res.text().contains("005016") && res.text().contains("rekonsiliasi"),
        "pesannya harus menyebut rekonsiliasi: {:?}",
        res.text()
    );

    // Rekonsiliasi memindahkan pegawai aktif ke unitnya. Pegawai nonaktif tetap di 00, tetapi
    // rekonsiliasi memang tak pernah memindahkannya, jadi ia tak boleh menahan kampanye.
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "UPDATE integrasi.mysimkari_pegawai
                SET satker_id = 'api-005016', nama_satker = 'JAKSA AGUNG MUDA BIDANG PEMBINAAN'
              WHERE nip = '197001012000011001'",
            &[],
        )
        .await
        .unwrap();
    let res = buat(
        &server,
        &jenis,
        &spek,
        json!({"pilihan_satker": "wilayah", "wilayah_ids": ["pusat"]}),
    )
    .await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());
    let id = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let satker = satker_kampanye(&server, &id).await;
    assert!(
        satker.contains(&"005016".to_string()) && !satker.contains(&"00".to_string()),
        "{satker:?}"
    );
    let nips: Vec<String> = db
        .pool()
        .get()
        .await
        .unwrap()
        .query(
            "SELECT nip
               FROM perlengkapan.pengajuan_pakaian_dinas_pegawai_snapshot
              WHERE pengajuan_id = $1::text::uuid
              ORDER BY nip",
            &[&id],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| r.get(0))
        .collect();
    assert_eq!(
        nips,
        vec!["197001012000011001".to_string()],
        "daftar beku baru hanya berisi pegawai aktif di 005016"
    );
    // Sisa tarikan lama 0100000 ikut tersembunyi dari wilayah Kejaksaan Agung.
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "INSERT INTO integrasi.mysimkari_satker (kode_satker, nama_satker, wilayah, tipe_satker, api_id, parent_id)
             VALUES ('0100000', 'KEJAKSAAN AGUNG REPUBLIK INDONESIA', 'II', 'Kejaksaan Agung', 'api-0100000', NULL)
             ON CONFLICT (kode_satker) DO NOTHING",
            &[],
        )
        .await
        .unwrap();
    let res = buat(
        &server,
        &jenis,
        &spek,
        json!({"pilihan_satker": "wilayah", "wilayah_ids": ["pusat"]}),
    )
    .await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());
    let id = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let satker = satker_kampanye(&server, &id).await;
    assert!(!satker.contains(&"0100000".to_string()), "{satker:?}");

    teardown_test_db(&db_name).await;
}
