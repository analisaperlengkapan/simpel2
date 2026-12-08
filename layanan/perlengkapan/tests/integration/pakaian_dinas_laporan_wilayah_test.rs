//! Laporan per wilayah: ekspor satu Kejati hanya mencakup satkernya, dan Kejati tanpa nama tak mematikan ekspor.
//!
//! Dua cacat yang ditemukan review #1205:
//!
//! 1. Filter `wilayah` hanya dipasang pada baris pegawai. Daftar satker (judul blok dan baris rekap) dan
//!    cakupan di kepala ekspor hanya mengenal lingkup dan `satker_id`, jadi mengekspor satu wilayah dengan
//!    "Semua Satker" mencetak satker wilayah lain sebagai kosong dan menghitungnya dalam kalimat cakupan
//!    ("1 dari 2 satker sudah mengajukan" padahal wilayahnya lengkap).
//! 2. `wilayah_nama` dan `nama_satker` boleh NULL, dibaca sebagai `String`: ekspor wilayah yang pilihannya
//!    sengaja dibuat berlabel kode di layar mematikan proses (profil rilis `panic = "abort"`).
//!
//! Data uji bersama: KJT01 menaungi SKR001 dan SKR002, KJT02 menaungi SKR003.

use super::pakaian_dinas_laporan_cakupan_test::tambah_satker;
use super::pakaian_dinas_pengisian_test::{ADMIN, PUSAT, SATKER_A, get, post};
use crate::common::{setup_test_app, teardown_test_db};
use axum_test::TestServer;
use layanan_perlengkapan::pakaian_dinas::models::LaporanFilter;
use layanan_perlengkapan::pakaian_dinas::repository::PakaianDinasRepository;
use layanan_perlengkapan::shared::db::Database;
use layanan_perlengkapan::shared::satker_scope::SatkerScope;
use serde_json::{Value, json};
use uuid::Uuid;

const AKTIVITAS_SELESAI: i32 = 1008;
const AKTIVITAS_INPUT: i32 = 1000;

/// Kampanye untuk SKR001 (di bawah KJT01) dan SKR003 (di bawah KJT02), satu kolom BAJU.
async fn kampanye_dua_wilayah(server: &TestServer, db: &Database) -> (Uuid, Uuid) {
    let res = post(
        server,
        "/pakaian-dinas/jenis",
        "admin",
        ADMIN,
        SATKER_A,
        json!({"nama": "PDH", "is_active": true}),
    )
    .await;
    assert_eq!(res.status_code(), 201, "jenis: {:?}", res.text());
    let jenis = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let res = post(
        server,
        "/pakaian-dinas/spesifikasi",
        "admin",
        ADMIN,
        SATKER_A,
        json!({"jenis_pakaian_dinas_id": jenis, "nama": "Baju PDH", "gender": "SEMUA",
               "ukuran_group": "BAJU", "is_active": true}),
    )
    .await;
    assert_eq!(res.status_code(), 201, "spesifikasi: {:?}", res.text());
    let spek = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let res = post(
        server,
        "/pakaian-dinas/pengajuan",
        "validator_pusat",
        PUSAT,
        SATKER_A,
        json!({"nama": "Pengajuan dua wilayah", "tahun": 2026, "tgl_mulai": "2026-01-01",
               "tgl_selesai": "2026-12-31", "pilihan_satker": "sebagian",
               "spesifikasi_ids": [spek], "satker_ids": ["SKR001", "SKR003"]}),
    )
    .await;
    assert_eq!(res.status_code(), 201, "pengajuan: {:?}", res.text());
    let pengajuan = Uuid::parse_str(res.json::<Value>()["data"]["id"].as_str().unwrap()).unwrap();
    let pakaian: Uuid = db
        .pool()
        .get()
        .await
        .unwrap()
        .query_one(
            "SELECT id FROM perlengkapan.pengajuan_pakaian_dinas_pakaian WHERE pengajuan_id = $1",
            &[&pengajuan],
        )
        .await
        .unwrap()
        .get("id");
    (pengajuan, pakaian)
}

async fn kode_wilayah(db: &Database, satker: &str) -> String {
    db.pool()
        .get()
        .await
        .unwrap()
        .query_one(
            "SELECT wilayah_code FROM integrasi.v_satker_wilayah WHERE kode_satker = $1",
            &[&satker],
        )
        .await
        .unwrap_or_else(|e| panic!("{satker} tak punya wilayah di view: {e}"))
        .get("wilayah_code")
}

fn filter(pengajuan: Uuid, wilayah: Option<&str>, satker: Option<&str>) -> LaporanFilter {
    LaporanFilter {
        pengajuan_id: Some(pengajuan),
        wilayah: wilayah.map(str::to_string),
        satker_id: satker.map(str::to_string),
        ..Default::default()
    }
}

#[tokio::test]
async fn ekspor_satu_wilayah_hanya_mencakup_satker_wilayah_itu() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (pengajuan, pakaian) = kampanye_dua_wilayah(&server, &db).await;
    {
        let klien = db.pool().get().await.unwrap();
        // Tahap berbeda di dua wilayah: yang satu sudah disetujui, yang lain belum mengajukan.
        tambah_satker(
            &klien,
            pengajuan,
            pakaian,
            "SKR001",
            AKTIVITAS_SELESAI,
            "19800101000000001",
        )
        .await;
        tambah_satker(
            &klien,
            pengajuan,
            pakaian,
            "SKR003",
            AKTIVITAS_INPUT,
            "19800101000000003",
        )
        .await;
    }
    let jabar = kode_wilayah(&db, "SKR001").await;
    let jateng = kode_wilayah(&db, "SKR003").await;
    assert_ne!(jabar, jateng, "data uji harus memuat dua wilayah");
    let repo = PakaianDinasRepository::new(db.pool().clone());

    // Tanpa wilayah: kedua satker, satu dari dua sudah mengajukan.
    let semua = filter(pengajuan, None, None);
    let snap = repo
        .snapshot_laporan_rekap(pengajuan, &semua, &SatkerScope::All)
        .await
        .unwrap();
    assert_eq!(snap.satker_names.len(), 2, "{:?}", snap.satker_names);
    assert_eq!(
        (
            snap.cakupan.total,
            snap.cakupan.diajukan,
            snap.cakupan.selesai
        ),
        (2, 1, 1)
    );

    // Wilayah yang lengkap: HANYA satkernya, dan cakupannya "1 dari 1".
    let satu = filter(pengajuan, Some(&jabar), None);
    for snap in [
        {
            let s = repo
                .snapshot_laporan_rekap(pengajuan, &satu, &SatkerScope::All)
                .await
                .unwrap();
            (s.satker_names, s.cakupan)
        },
        {
            let s = repo
                .snapshot_laporan_daftar(pengajuan, &satu, &SatkerScope::All)
                .await
                .unwrap();
            (s.satker_names, s.cakupan)
        },
    ] {
        let (nama, cakupan) = snap;
        assert_eq!(nama.len(), 1, "satker wilayah lain ikut tercetak: {nama:?}");
        assert!(!nama.iter().any(|n| n.contains("UJI C")), "{nama:?}");
        assert_eq!(
            (cakupan.total, cakupan.diajukan, cakupan.selesai),
            (1, 1, 1),
            "wilayah ini lengkap, bukan '1 dari 2'"
        );
    }

    // Wilayah yang belum mengajukan: satkernya satu-satunya, dan belum satu pun diajukan.
    let lain = filter(pengajuan, Some(&jateng), None);
    let snap = repo
        .snapshot_laporan_rekap(pengajuan, &lain, &SatkerScope::All)
        .await
        .unwrap();
    assert_eq!(snap.satker_names.len(), 1, "{:?}", snap.satker_names);
    assert_eq!(
        (
            snap.cakupan.total,
            snap.cakupan.diajukan,
            snap.cakupan.selesai
        ),
        (1, 0, 0)
    );

    // Wilayah dan satker keduanya mempersempit: satker dari wilayah lain tak menghasilkan apa pun.
    let silang = filter(pengajuan, Some(&jabar), Some("SKR003"));
    let snap = repo
        .snapshot_laporan_rekap(pengajuan, &silang, &SatkerScope::All)
        .await
        .unwrap();
    assert!(snap.satker_names.is_empty(), "{:?}", snap.satker_names);
    assert_eq!(snap.cakupan.total, 0);

    // Lingkup pemanggil tetap menang: validator wilayah KJT02 yang meminta KJT01 mendapat kosong.
    let snap = repo
        .snapshot_laporan_rekap(pengajuan, &satu, &SatkerScope::WilayahKode(jateng.clone()))
        .await
        .unwrap();
    assert!(
        snap.satker_names.is_empty() && snap.cakupan.total == 0,
        "{:?}",
        snap.satker_names
    );

    // Dan lewat jalur ekspor yang sebenarnya, keempat berkas.
    for (laporan, berkas) in [
        ("rekap", "excel"),
        ("rekap", "pdf"),
        ("daftar", "excel"),
        ("daftar", "pdf"),
    ] {
        let res = get(
            &server,
            &format!(
                "/pakaian-dinas/laporan/cetak?jenis_laporan={laporan}&jenis_file={berkas}\
                 &pengajuan_id={pengajuan}&wilayah={jabar}"
            ),
            "validator_pusat",
            PUSAT,
            SATKER_A,
        )
        .await;
        assert_eq!(
            res.status_code(),
            200,
            "{laporan} {berkas}: {:?}",
            res.text()
        );
        assert!(!res.as_bytes().is_empty(), "{laporan} {berkas} kosong");
    }

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn wilayah_tanpa_nama_diekspor_dengan_kodenya_dan_tak_mematikan_proses() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (pengajuan, pakaian) = kampanye_dua_wilayah(&server, &db).await;
    {
        let klien = db.pool().get().await.unwrap();
        tambah_satker(
            &klien,
            pengajuan,
            pakaian,
            "SKR001",
            AKTIVITAS_SELESAI,
            "19800101000000001",
        )
        .await;
    }
    let kode = kode_wilayah(&db, "SKR001").await;
    // MySIMKARI mengirim Kejati ini tanpa nama (`upsert_satker` menyimpannya sebagai NULL), dan satker
    // di bawahnya tanpa nama juga.
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "UPDATE integrasi.mysimkari_satker SET nama_satker = NULL \
             WHERE kode_satker IN ($1, 'SKR001')",
            &[&kode],
        )
        .await
        .unwrap();
    let repo = PakaianDinasRepository::new(db.pool().clone());

    // Label filter dan judul laporan: kodenya, bukan panik.
    let f = filter(pengajuan, Some(&kode), None);
    let label = repo.get_laporan_filter_labels(pengajuan, &f).await.unwrap();
    assert_eq!(label.wilayah.as_deref(), Some(kode.as_str()));
    let judul = repo
        .get_laporan_inst_nama(&f, &SatkerScope::All)
        .await
        .unwrap();
    assert_eq!(judul, format!("WILAYAH {kode}"));
    // Jalur lingkup (validator wilayah) yang membaca nama yang sama.
    let judul = repo
        .get_laporan_inst_nama(
            &filter(pengajuan, None, None),
            &SatkerScope::WilayahKode(kode.clone()),
        )
        .await
        .unwrap();
    assert_eq!(judul, format!("WILAYAH {kode}"));
    let judul = repo
        .get_laporan_inst_nama(
            &filter(pengajuan, None, None),
            &SatkerScope::Wilayah("SKR001".to_string()),
        )
        .await
        .unwrap();
    assert_eq!(judul, format!("WILAYAH {kode}"));
    // Satker tanpa nama: kodenya.
    let fs = filter(pengajuan, None, Some("SKR001"));
    let label = repo
        .get_laporan_filter_labels(pengajuan, &fs)
        .await
        .unwrap();
    assert_eq!(label.satker.as_deref(), Some("SKR001"));
    assert_eq!(
        repo.get_laporan_inst_nama(&fs, &SatkerScope::All)
            .await
            .unwrap(),
        "SKR001"
    );

    // Dan lewat jalur ekspor yang sebenarnya (di sinilah prosesnya dulu mati).
    for (laporan, berkas) in [
        ("rekap", "excel"),
        ("rekap", "pdf"),
        ("daftar", "excel"),
        ("daftar", "pdf"),
    ] {
        let res = get(
            &server,
            &format!(
                "/pakaian-dinas/laporan/cetak?jenis_laporan={laporan}&jenis_file={berkas}\
                 &pengajuan_id={pengajuan}&wilayah={kode}"
            ),
            "validator_pusat",
            PUSAT,
            SATKER_A,
        )
        .await;
        assert_eq!(
            res.status_code(),
            200,
            "{laporan} {berkas}: {:?}",
            res.text()
        );
    }

    teardown_test_db(&db_name).await;
}
