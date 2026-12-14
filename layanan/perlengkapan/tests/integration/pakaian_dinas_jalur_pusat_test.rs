//! Satker tanpa Kejaksaan Tinggi (Kejaksaan Agung, unit pusat, Rumah Sakit Adhyaksa) mengajukan pakaian dinas
//! LANGSUNG ke validator pusat.
//!
//! Langkah wilayah adalah milik Kejati dan hanya `validator_wilayah` yang bisa bertindak di sana. Satker yang
//! tak punya Kejati (tak ada baris di `integrasi.v_satker_wilayah`) yang dikirim ke langkah itu menunggu
//! peran yang tidak ada untuknya: pengajuannya tersangkut. Tes ini menjalankan mesin status sungguhan.
//!
//! Dijalankan terhadap Postgres sungguhan; `DATABASE_URL` WAJIB ada.

use super::pakaian_dinas_pengisian_test::periode_berjalan;
use crate::common::{setup_test_app, teardown_test_db};
use axum_test::TestServer;
use serde_json::json;
use uuid::Uuid;

const PUSAT: &str = "00000000-0000-0000-0000-000000000002";
const OPERATOR: &str = "00000000-0000-0000-0000-000000000001";
const ADMIN: &str = "00000000-0000-0000-0000-000000000003";

fn dengan_auth<'a>(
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

async fn aksi(
    server: &TestServer,
    baris: Uuid,
    role: &str,
    satker: &str,
    aksi: &str,
) -> axum_test::TestResponse {
    let user = if role == "operator_satker" {
        OPERATOR
    } else {
        PUSAT
    };
    dengan_auth(
        server.post("/pakaian-dinas/validator-action").json(&json!({
            "pengajuan_satker_id": baris, "aksi": aksi, "komentar": "uji"
        })),
        role,
        user,
        satker,
    )
    .await
}

fn status(res: &axum_test::TestResponse) -> i64 {
    res.json::<serde_json::Value>()["data"]["aktivitas_id"]
        .as_i64()
        .unwrap_or(-1)
}

#[tokio::test]
async fn satker_without_a_kejati_goes_straight_to_pusat_and_a_return_goes_back_to_the_operator() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);

    {
        let c = db.pool().get().await.unwrap();
        c.execute(
            "INSERT INTO integrasi.mysimkari_satker
                 (kode_satker, nama_satker, wilayah, tipe_satker, api_id, parent_id)
             VALUES ('PST01', 'KEJAKSAAN AGUNG UJI', 'II', 'Kejaksaan Agung', 'api-pst01', NULL),
                    ('RS001', 'RS ADHYAKSA UJI', 'II', 'Rumah Sakit', 'api-rs001', 'api-pst01'),
                    ('UPS01', 'BIDANG PUSAT UJI', 'II', 'Kejaksaan Agung', 'api-ups01', 'api-pst01'),
                    ('ATS01', 'ATASE KEJAKSAAN BANGKOK UJI', 'II', 'Perwakilan Luar Negeri', 'api-ats01', 'api-pst01'),
                    ('KJRRSK', 'KEJARI HIERARKI RUSAK', 'II', 'Kejaksaan Negeri', 'api-kjrrsk', NULL)
             ON CONFLICT (kode_satker) DO NOTHING",
            &[],
        )
        .await
        .unwrap();
    }

    // Satu kampanye (dibuat pusat), lalu satu baris per satker di status Input.
    let jenis = dengan_auth(
        server
            .post("/pakaian-dinas/jenis")
            .json(&json!({"nama": "PDH", "is_active": true})),
        "admin",
        ADMIN,
        "SKR001",
    )
    .await
    .json::<serde_json::Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let spesifikasi = dengan_auth(
        server.post("/pakaian-dinas/spesifikasi").json(&json!({
            "jenis_pakaian_dinas_id": jenis, "nama": "Baju PDH", "gender": "SEMUA",
            "ukuran_group": "BAJU", "is_active": true})),
        "admin",
        ADMIN,
        "SKR001",
    )
    .await
    .json::<serde_json::Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let kampanye = dengan_auth(
        server.post("/pakaian-dinas/pengajuan").json(&json!({
            "nama": "PDH 2026", "tahun": 2026,
            "tgl_mulai": periode_berjalan().0, "tgl_selesai": periode_berjalan().1,
            "pilihan_satker": "sebagian", "spesifikasi_ids": [spesifikasi],
            "satker_ids": ["SKR001"]})),
        "validator_pusat",
        PUSAT,
        "SKR001",
    )
    .await
    .json::<serde_json::Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let mut baris = std::collections::HashMap::new();
    {
        let c = db.pool().get().await.unwrap();
        for kode in ["SKR001", "RS001", "UPS01", "ATS01", "KJRRSK"] {
            let id = Uuid::new_v4();
            c.execute(
                "INSERT INTO perlengkapan.pengajuan_pakaian_dinas_satker
                     (id, pengajuan_id, satker_id, aktivitas_id, created_by)
                 SELECT $1, $2, $3::varchar, 1000, $4
                  WHERE NOT EXISTS (SELECT 1 FROM perlengkapan.pengajuan_pakaian_dinas_satker
                                     WHERE pengajuan_id = $2 AND satker_id = $3::varchar)",
                &[
                    &id,
                    &Uuid::parse_str(&kampanye).unwrap(),
                    &kode,
                    &Uuid::parse_str(OPERATOR).unwrap(),
                ],
            )
            .await
            .unwrap();
            // Baris SKR001 sudah dibuat oleh pembuatan kampanye: pakai yang ada.
            let nyata: Uuid = c
                .query_one(
                    "SELECT id FROM perlengkapan.pengajuan_pakaian_dinas_satker
                      WHERE pengajuan_id = $1 AND satker_id = $2",
                    &[&Uuid::parse_str(&kampanye).unwrap(), &kode],
                )
                .await
                .unwrap()
                .get(0);
            baris.insert(kode, nyata);
        }
    }

    // Halaman pengisian diberi tahu, supaya tombolnya tak menyebut validator wilayah yang tak ada.
    for (kode, harapan) in [
        ("RS001", true),
        ("ATS01", true),
        ("SKR001", false),
        ("KJRRSK", false),
    ] {
        let res = dengan_auth(
            server.get(&format!(
                "/pakaian-dinas/pengajuan/{kampanye}/satker/{kode}/pegawai"
            )),
            "operator_satker",
            OPERATOR,
            kode,
        )
        .await;
        assert_eq!(res.status_code(), 200, "roster {kode}: {:?}", res.text());
        assert_eq!(
            res.json::<serde_json::Value>()["data"]["jalur_pusat"],
            json!(harapan),
            "jalur_pusat untuk {kode}"
        );
    }

    // Rumah Sakit: tanpa Kejati ⇒ 1000 → 1004, bukan 1001.
    let res = aksi(
        &server,
        baris["RS001"],
        "operator_satker",
        "RS001",
        "submit",
    )
    .await;
    assert_eq!(res.status_code(), 200, "RS submit: {:?}", res.text());
    assert_eq!(status(&res), 1004, "RS harus langsung ke pusat");

    // Pusat mengembalikan: kembali ke operator (1003), bukan ke wilayah yang tak ada (1007).
    let res = aksi(
        &server,
        baris["RS001"],
        "validator_pusat",
        "RS001",
        "reject",
    )
    .await;
    assert_eq!(res.status_code(), 200, "RS reject: {:?}", res.text());
    assert_eq!(
        status(&res),
        1003,
        "pengembalian harus sampai ke operator RS"
    );

    // Operator mengajukan ulang, pusat menyetujui: selesai.
    let res = aksi(
        &server,
        baris["RS001"],
        "operator_satker",
        "RS001",
        "submit",
    )
    .await;
    assert_eq!(status(&res), 1004, "{:?}", res.text());
    let res = aksi(
        &server,
        baris["RS001"],
        "validator_pusat",
        "RS001",
        "approve",
    )
    .await;
    assert_eq!(status(&res), 1008, "{:?}", res.text());

    // Unit pusat berperilaku sama.
    let res = aksi(
        &server,
        baris["UPS01"],
        "operator_satker",
        "UPS01",
        "submit",
    )
    .await;
    assert_eq!(status(&res), 1004, "unit pusat: {:?}", res.text());

    // Atase (tipe "Perwakilan Luar Negeri", mengandung "negeri") bukan kantor Kejaksaan regional: langsung ke
    // pusat, kembali ke operator, lalu selesai. Tipenya dulu dikira Kejari dan pengajuannya berhenti di 1001.
    let res = aksi(
        &server,
        baris["ATS01"],
        "operator_satker",
        "ATS01",
        "submit",
    )
    .await;
    assert_eq!(status(&res), 1004, "atase: {:?}", res.text());
    let res = aksi(
        &server,
        baris["ATS01"],
        "validator_pusat",
        "ATS01",
        "reject",
    )
    .await;
    assert_eq!(status(&res), 1003, "atase dikembalikan: {:?}", res.text());
    let res = aksi(
        &server,
        baris["ATS01"],
        "operator_satker",
        "ATS01",
        "submit",
    )
    .await;
    assert_eq!(status(&res), 1004, "{:?}", res.text());
    let res = aksi(
        &server,
        baris["ATS01"],
        "validator_pusat",
        "ATS01",
        "approve",
    )
    .await;
    assert_eq!(status(&res), 1008, "atase selesai: {:?}", res.text());

    // Kejari BIASA tetap lewat wilayah.
    let res = aksi(
        &server,
        baris["SKR001"],
        "operator_satker",
        "SKR001",
        "submit",
    )
    .await;
    assert_eq!(
        status(&res),
        1001,
        "Kejari harus lewat wilayah: {:?}",
        res.text()
    );

    // Kejari berhierarki rusak (tak ada Kejati di atasnya) TIDAK boleh melompati wilayah: itu data yang
    // rusak, bukan satker pusat.
    let res = aksi(
        &server,
        baris["KJRRSK"],
        "operator_satker",
        "KJRRSK",
        "submit",
    )
    .await;
    assert_eq!(
        status(&res),
        1001,
        "satker bertipe Kejari tak boleh dianggap jalur pusat: {:?}",
        res.text()
    );

    // Pintasan bukan jalan memutar peran: admin tidak bisa mengajukan atas nama satker.
    let res = aksi(&server, baris["RS001"], "admin", "RS001", "submit").await;
    assert_ne!(res.status_code(), 200, "admin tak boleh mengajukan");

    teardown_test_db(&db_name).await;
}

/// Membaca roster dan mengimpor Excel tak boleh meminta koneksi KEDUA dari kolam sementara memegang yang pertama:
/// bila semua koneksi dipegang permintaan yang menunggu koneksi kedua, tak satu pun maju sampai waktu tunggu
/// habis, dan impor yang kehabisan waktu membatalkan seluruh spreadsheet. Dengan kolam satu koneksi, kedua jalur
/// harus tetap selesai.
#[tokio::test]
async fn roster_and_import_work_with_a_one_connection_pool() {
    use layanan_perlengkapan::pakaian_dinas::PakaianDinasRepository;
    use layanan_perlengkapan::shared::satker_scope::SatkerScope;

    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let jenis = dengan_auth(
        server
            .post("/pakaian-dinas/jenis")
            .json(&json!({"nama": "PDH", "is_active": true})),
        "admin",
        ADMIN,
        "SKR001",
    )
    .await
    .json::<serde_json::Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let spesifikasi = dengan_auth(
        server.post("/pakaian-dinas/spesifikasi").json(&json!({
            "jenis_pakaian_dinas_id": jenis, "nama": "Baju PDH", "gender": "SEMUA",
            "ukuran_group": "BAJU", "is_active": true})),
        "admin",
        ADMIN,
        "SKR001",
    )
    .await
    .json::<serde_json::Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let kampanye: Uuid = dengan_auth(
        server.post("/pakaian-dinas/pengajuan").json(&json!({
            "nama": "PDH 2026", "tahun": 2026,
            "tgl_mulai": periode_berjalan().0, "tgl_selesai": periode_berjalan().1,
            "pilihan_satker": "sebagian", "spesifikasi_ids": [spesifikasi],
            "satker_ids": ["SKR001"]})),
        "validator_pusat",
        PUSAT,
        "SKR001",
    )
    .await
    .json::<serde_json::Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    // Kolam SATU koneksi ke basis data uji yang sama, dengan waktu tunggu pendek: bila kode meminta koneksi
    // kedua, ia gagal dalam 2 detik alih-alih menggantung.
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL wajib ada");
    let (dasar, _) = url.rsplit_once('/').unwrap();
    let kolam = lib_backend::db::create_postgres_pool(
        lib_backend::db::DbConfig::new(format!("{dasar}/{db_name}"))
            .with_max_size(1)
            .with_connection_timeout(std::time::Duration::from_secs(2)),
    )
    .unwrap();
    let repo = PakaianDinasRepository::new(kolam);
    let lingkup = SatkerScope::All;

    let roster = repo
        .get_roster_pengisian(kampanye, "SKR001", &lingkup)
        .await
        .expect("roster dengan satu koneksi");
    assert!(!roster.jalur_pusat);

    let hasil = repo
        .impor_ukuran(kampanye, "SKR001", &[], None, &lingkup)
        .await
        .expect("impor dengan satu koneksi");
    let _ = hasil;
    let _ = db;

    teardown_test_db(&db_name).await;
}
