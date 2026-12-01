//! The laporan's status filter, asserted as a filter — and as valid SQL.
//!
//! Every laporan query counts the satker that have SUBMITTED their sizes and whose submission
//! stands: `SubmitToValidator` (1001), `SubmitToValidatorWilayah` (1012), `SubmitToPusat` (1004),
//! `SubmitToPusatFromWilayah` (1010) and `Selesai` (1008). It used to count `Selesai` alone, so
//! until the very last approval the recap and the employee list were empty and the people who read
//! them could not see what the satker had entered. What stays OUT is what is still in flux:
//! `Input` (1000, not submitted), the `Revisi*` states (1003/1005/1007) and `Ditolak` (1006), which
//! a validator sent back for the operator to change.
//!
//! Three things are asserted here, and none is the SQL text:
//!
//! 1. **The filter's effect, in both directions.** Every submitted status is present and every
//!    in-flux status is absent. Asserting only one side passes just as well with no filter at all
//!    or with a filter that matches everything.
//! 2. **The query still parses.** The list is interpolated into the SQL, and several blocks are raw
//!    `r#"…"#` strings where a `{name}` is literal text, not a value. Postgres rejects that at
//!    RUNTIME; `cargo check` is perfectly happy. A 200 with rows is the only proof.
//! 3. **The page can tell how final the numbers are.** The campaign carries `satker_diajukan` and
//!    `satker_selesai` out of `total_satker`, and each employee row names its satker's stage.

use crate::common::{setup_test_app, teardown_test_db};
use axum_test::TestServer;
use serde_json::json;
use uuid::Uuid;

const ADMIN: &str = "00000000-0000-0000-0000-000000000003";
pub(crate) const PUSAT: &str = "00000000-0000-0000-0000-000000000002";

type Headers = Vec<(reqwest::header::HeaderName, reqwest::header::HeaderValue)>;

fn auth_headers(role: &str, user_id: &str, satker: &str) -> Headers {
    vec![
        (
            reqwest::header::HeaderName::from_static("x-user-id"),
            reqwest::header::HeaderValue::from_str(user_id).unwrap(),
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
                "Bearer mock::{role}::{user_id}::{satker}"
            ))
            .unwrap(),
        ),
    ]
}

pub(crate) async fn get(
    server: &TestServer,
    path: &str,
    role: &str,
    user: &str,
) -> axum_test::TestResponse {
    let mut req = server.get(path);
    for (k, v) in auth_headers(role, user, "PUSAT001") {
        req = req.add_header(k, v);
    }
    req.await
}

async fn post(
    server: &TestServer,
    path: &str,
    role: &str,
    user: &str,
    body: serde_json::Value,
) -> axum_test::TestResponse {
    let mut req = server.post(path).json(&body);
    for (k, v) in auth_headers(role, user, "PUSAT001") {
        req = req.add_header(k, v);
    }
    req.await
}

/// One campaign, two participating satker at DIFFERENT workflow stages — one approved (`Selesai`),
/// one still being filled in (`Input`) — each with one employee carrying one recorded size. The
/// smallest shape in which "counts what was submitted" and "counts everything" give different
/// answers.
pub(crate) struct Fixture {
    pub(crate) pengajuan_id: Uuid,
}

pub(crate) const SATKER_SELESAI: &str = "SKR001";
/// Still at `Input`: not submitted, so not in any report.
pub(crate) const SATKER_BELUM: &str = "SKR002";

/// One participating satker at `aktivitas`, with one employee carrying one recorded size.
pub(crate) async fn tambah_satker(
    client: &deadpool_postgres::Object,
    pengajuan_id: Uuid,
    pakaian_id: Uuid,
    satker: &str,
    aktivitas: i32,
    nip: &str,
) {
    // Campaign creation already makes a participation row for each satker it names; moving THAT
    // row to the wanted stage keeps one row per satker (inserting a second made the counts of a
    // campaign twice what the test meant). A satker the campaign did not name gets a new row.
    let ada = client
        .query_opt(
            "UPDATE perlengkapan.pengajuan_pakaian_dinas_satker SET aktivitas_id = $3 \
             WHERE pengajuan_id = $1 AND satker_id = $2 RETURNING id",
            &[&pengajuan_id, &satker, &aktivitas],
        )
        .await
        .expect("move the existing participation row");
    let row_id: Uuid = match ada {
        Some(r) => r.get("id"),
        None => {
            let id = Uuid::new_v4();
            client
                .execute(
                    "INSERT INTO perlengkapan.pengajuan_pakaian_dinas_satker \
                     (id, pengajuan_id, satker_id, aktivitas_id, created_by) \
                     VALUES ($1, $2, $3, $4, $5)",
                    &[
                        &id,
                        &pengajuan_id,
                        &satker,
                        &aktivitas,
                        &Uuid::parse_str(PUSAT).unwrap(),
                    ],
                )
                .await
                .expect("seed participation row");
            id
        }
    };
    let pegawai_id: Uuid = client
        .query_one(
            "INSERT INTO perlengkapan.pengajuan_pakaian_dinas_satker_pegawai \
             (pengajuan_satker_id, nip, nama, jenis_kelamin) \
             VALUES ($1, $2, $3, 'L') RETURNING id",
            &[&row_id, &nip, &format!("Pegawai {satker}")],
        )
        .await
        .expect("seed participation employee")
        .get("id");
    client
        .execute(
            "INSERT INTO perlengkapan.pengajuan_pakaian_dinas_satker_pegawai_ukuran \
             (pengajuan_satker_id, pegawai_id, pakaian_id, ukuran) \
             VALUES ($1, $2, $3, 'L')",
            &[&row_id, &pegawai_id, &pakaian_id],
        )
        .await
        .expect("seed recorded size");
}

pub(crate) async fn seed(
    server: &TestServer,
    db: &layanan_perlengkapan::shared::db::Database,
) -> Fixture {
    let r = post(
        server,
        "/pakaian-dinas/jenis",
        "admin",
        ADMIN,
        json!({"nama": "PDH", "is_active": true}),
    )
    .await;
    assert_eq!(r.status_code(), 201, "create jenis: {:?}", r.text());
    let jenis_id = r.json::<serde_json::Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let r = post(
        server,
        "/pakaian-dinas/spesifikasi",
        "admin",
        ADMIN,
        json!({"jenis_pakaian_dinas_id": jenis_id, "nama": "Baju PDH",
               "gender": "SEMUA", "ukuran_group": "BAJU", "is_active": true}),
    )
    .await;
    assert_eq!(r.status_code(), 201, "create spesifikasi: {:?}", r.text());
    let spec_id = r.json::<serde_json::Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let r = post(
        server,
        "/pakaian-dinas/pengajuan",
        "validator_pusat",
        PUSAT,
        json!({"nama": "Pengajuan PDH 2026", "tahun": 2026,
               "tgl_mulai": "2026-01-01", "tgl_selesai": "2026-12-31",
               "pilihan_satker": "sebagian", "spesifikasi_ids": [spec_id],
               "satker_ids": [SATKER_SELESAI, SATKER_BELUM]}),
    )
    .await;
    assert_eq!(r.status_code(), 201, "create pengajuan: {:?}", r.text());
    let pengajuan_id = Uuid::parse_str(
        r.json::<serde_json::Value>()["data"]["id"]
            .as_str()
            .unwrap(),
    )
    .unwrap();

    let client = db.pool().get().await.unwrap();
    let pakaian_id: Uuid = client
        .query_one(
            "SELECT id FROM perlengkapan.pengajuan_pakaian_dinas_pakaian WHERE pengajuan_id = $1",
            &[&pengajuan_id],
        )
        .await
        .expect("the campaign must carry its clothing item")
        .get("id");

    // No API path materialises the per-satker rows yet, so seed them directly.
    // Everything under test below is the production read path.
    for (satker, aktivitas, nip) in [
        (SATKER_SELESAI, 1008_i32, "198001010000000001"),
        (SATKER_BELUM, 1000_i32, "198001010000000002"),
    ] {
        tambah_satker(&client, pengajuan_id, pakaian_id, satker, aktivitas, nip).await;
    }

    Fixture { pengajuan_id }
}

#[tokio::test]
async fn the_recap_counts_the_finished_satker_and_not_the_one_still_at_input() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let f = seed(&server, &db).await;

    let res = get(
        &server,
        &format!(
            "/pakaian-dinas/laporan/rekap-ukuran?pengajuan_id={}",
            f.pengajuan_id
        ),
        "validator_pusat",
        PUSAT,
    )
    .await;
    // A 200 here is itself the proof that the interpolated list produced NUMBERS and not the
    // literal text `{diajukan}`, which Postgres would reject as a syntax error long after
    // `cargo check` was satisfied.
    assert_eq!(res.status_code(), 200, "rekap: {:?}", res.text());

    let body = res.json::<serde_json::Value>();
    let rows = body["data"].as_array().expect("data must be an array");
    let total: i64 = rows
        .iter()
        .map(|r| r["jumlah_total"].as_i64().unwrap_or(0))
        .sum();

    // Two employees have a recorded size; only one of them belongs to a satker that submitted.
    // Counting both would mean the status filter is dead; counting neither would mean the
    // query matches nothing at all.
    assert_eq!(
        total, 1,
        "recap must count only the submitted satker's employee: {body:?}"
    );

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn the_employee_list_answers_and_excludes_the_satker_still_at_input() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let f = seed(&server, &db).await;

    let res = get(
        &server,
        &format!(
            "/pakaian-dinas/laporan/daftar-pegawai?pengajuan_id={}&page=1&per_page=50",
            f.pengajuan_id
        ),
        "validator_pusat",
        PUSAT,
    )
    .await;
    assert_eq!(res.status_code(), 200, "daftar: {:?}", res.text());

    let body = res.json::<serde_json::Value>();
    let rows = body["data"].as_array().expect("data must be an array");
    assert_eq!(
        rows.len(),
        1,
        "only the submitted satker's employee: {body:?}"
    );
    let text = body.to_string();
    assert!(
        text.contains(SATKER_SELESAI),
        "the submitted satker must be present: {body:?}"
    );
    assert!(
        !text.contains(SATKER_BELUM),
        "the satker still at Input must not appear: {body:?}"
    );

    teardown_test_db(&db_name).await;
}

/// Every status in the chain from "handed in" to "approved", with the label the page shows.
const DIAJUKAN: [(&str, i32, &str); 4] = [
    ("SKR101", 1001, "Diajukan ke Validator"),
    ("SKR102", 1012, "Diajukan ke Validator Wilayah"),
    ("SKR103", 1004, "Diajukan ke Pusat"),
    ("SKR104", 1010, "Diajukan ke Pusat dari Wilayah"),
];

/// Everything that is NOT in a report: sent back for revision, or rejected. (`Input` is the
/// fixture's own `SATKER_BELUM`.)
const BERUBAH: [(&str, i32); 4] = [
    ("SKR201", 1003),
    ("SKR202", 1005),
    ("SKR203", 1006),
    ("SKR204", 1007),
];

/// Adds the extra satker above to the shared fixture and returns its campaign.
async fn seed_semua_tahap(
    server: &TestServer,
    db: &layanan_perlengkapan::shared::db::Database,
) -> Fixture {
    let f = seed(server, db).await;
    let client = db.pool().get().await.unwrap();
    let pakaian_id: Uuid = client
        .query_one(
            "SELECT id FROM perlengkapan.pengajuan_pakaian_dinas_pakaian WHERE pengajuan_id = $1",
            &[&f.pengajuan_id],
        )
        .await
        .expect("the campaign must carry its clothing item")
        .get("id");
    let mut n = 10_u32;
    for (satker, aktivitas, _) in DIAJUKAN {
        n += 1;
        tambah_satker(
            &client,
            f.pengajuan_id,
            pakaian_id,
            satker,
            aktivitas,
            &format!("19800101000000{n:04}"),
        )
        .await;
    }
    for (satker, aktivitas) in BERUBAH {
        n += 1;
        tambah_satker(
            &client,
            f.pengajuan_id,
            pakaian_id,
            satker,
            aktivitas,
            &format!("19800101000000{n:04}"),
        )
        .await;
    }
    f
}

#[tokio::test]
async fn a_report_counts_every_submitted_satker_and_nothing_still_in_flux() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let f = seed_semua_tahap(&server, &db).await;

    // Recap: the approved satker plus the four submitted ones, one employee with one size each.
    let res = get(
        &server,
        &format!(
            "/pakaian-dinas/laporan/rekap-ukuran?pengajuan_id={}",
            f.pengajuan_id
        ),
        "validator_pusat",
        PUSAT,
    )
    .await;
    assert_eq!(res.status_code(), 200, "rekap: {:?}", res.text());
    let body = res.json::<serde_json::Value>();
    let total: i64 = body["data"]
        .as_array()
        .expect("data must be an array")
        .iter()
        .map(|r| r["jumlah_total"].as_i64().unwrap_or(0))
        .sum();
    assert_eq!(
        total, 5,
        "1 approved + 4 submitted; Input and the Revisi/Ditolak satker stay out: {body:?}"
    );

    // Employee list: the same five people, each carrying the stage of their satker.
    let res = get(
        &server,
        &format!(
            "/pakaian-dinas/laporan/daftar-pegawai?pengajuan_id={}&page=1&per_page=50",
            f.pengajuan_id
        ),
        "validator_pusat",
        PUSAT,
    )
    .await;
    assert_eq!(res.status_code(), 200, "daftar: {:?}", res.text());
    let body = res.json::<serde_json::Value>();
    let rows = body["data"].as_array().expect("data must be an array");
    assert_eq!(rows.len(), 5, "{body:?}");
    let stage_of = |satker: &str| -> String {
        rows.iter()
            .find(|r| r["nama"].as_str() == Some(&format!("Pegawai {satker}")))
            .unwrap_or_else(|| panic!("{satker} must be listed: {body:?}"))["status_satker"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    assert_eq!(stage_of(SATKER_SELESAI), "Selesai");
    for (satker, _, label) in DIAJUKAN {
        assert_eq!(stage_of(satker), label, "{satker}");
    }
    let text = body.to_string();
    for absent in std::iter::once(SATKER_BELUM).chain(BERUBAH.iter().map(|(s, _)| *s)) {
        assert!(
            !text.contains(&format!("Pegawai {absent}")),
            "{absent} is still in flux and must not be reported: {body:?}"
        );
    }

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn the_campaign_states_how_many_satker_submitted_and_how_many_are_approved() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let f = seed_semua_tahap(&server, &db).await;

    let res = get(
        &server,
        &format!("/pakaian-dinas/pengajuan/{}", f.pengajuan_id),
        "validator_pusat",
        PUSAT,
    )
    .await;
    assert_eq!(res.status_code(), 200, "pengajuan: {:?}", res.text());
    let body = res.json::<serde_json::Value>();
    let d = &body["data"];
    // 2 (fixture) + 4 submitted + 4 in flux participate; 1 + 4 have submitted; 1 is approved.
    let client = db.pool().get().await.unwrap();
    let baris: i64 = client
        .query_one(
            "SELECT COUNT(*) AS n FROM perlengkapan.pengajuan_pakaian_dinas_satker \
             WHERE pengajuan_id = $1",
            &[&f.pengajuan_id],
        )
        .await
        .unwrap()
        .get("n");
    assert_eq!(baris, 10, "one row per satker, no twins");
    assert_eq!(d["total_satker"].as_i64(), Some(10), "{body:?}");
    assert_eq!(d["satker_diajukan"].as_i64(), Some(5), "{body:?}");
    assert_eq!(d["satker_selesai"].as_i64(), Some(1), "{body:?}");

    // The numbers describe the satker the CALLER may see. An operator of SKR001 (approved) reads
    // the same shared campaign and is told about their own satker only, not how far the other
    // nine have got.
    let res = super::pakaian_dinas_pengisian_test::get(
        &server,
        &format!("/pakaian-dinas/pengajuan/{}", f.pengajuan_id),
        "operator_satker",
        "00000000-0000-0000-0000-000000000001",
        SATKER_SELESAI,
    )
    .await;
    assert_eq!(
        res.status_code(),
        200,
        "operator reads it: {:?}",
        res.text()
    );
    let body = res.json::<serde_json::Value>();
    let d = &body["data"];
    assert_eq!(
        d["total_satker"].as_i64(),
        Some(1),
        "own satker only: {body:?}"
    );
    assert_eq!(d["satker_diajukan"].as_i64(), Some(1), "{body:?}");
    assert_eq!(d["satker_selesai"].as_i64(), Some(1), "{body:?}");

    // A satker still at Input sees itself as not submitted.
    let res = super::pakaian_dinas_pengisian_test::get(
        &server,
        &format!("/pakaian-dinas/pengajuan/{}", f.pengajuan_id),
        "operator_satker",
        "00000000-0000-0000-0000-000000000001",
        SATKER_BELUM,
    )
    .await;
    assert_eq!(res.status_code(), 200, "{:?}", res.text());
    let d = &res.json::<serde_json::Value>()["data"];
    assert_eq!(d["total_satker"].as_i64(), Some(1), "{d:?}");
    assert_eq!(d["satker_diajukan"].as_i64(), Some(0), "{d:?}");

    teardown_test_db(&db_name).await;
}

/// A file that leaves the application carries what it covers and which block is final.
#[tokio::test]
async fn an_export_states_its_coverage_and_marks_the_blocks_that_are_not_final() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let f = seed_semua_tahap(&server, &db).await;

    // Excel: the header carries the coverage statement, and a block that is submitted but not
    // approved says so in its heading; an approved block keeps the plain name.
    let res = get(
        &server,
        &format!(
            "/pakaian-dinas/laporan/cetak?jenis_laporan=daftar&jenis_file=excel&pengajuan_id={}",
            f.pengajuan_id
        ),
        "validator_pusat",
        PUSAT,
    )
    .await;
    assert_eq!(res.status_code(), 200, "xlsx: {:?}", res.text());
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(res.as_bytes().to_vec())).unwrap();
    let mut teks = String::new();
    for nama in ["xl/sharedStrings.xml", "xl/worksheets/sheet1.xml"] {
        if let Ok(mut e) = z.by_name(nama) {
            std::io::Read::read_to_string(&mut e, &mut teks).unwrap();
        }
    }
    assert!(
        teks.contains("Cakupan"),
        "coverage line is in the header: {teks}"
    );
    // The sentence is wrapped to the table's width over several rows, so it is looked for in
    // pieces that cannot be split by a wrap.
    assert!(
        teks.contains("5 dari 10 satker sudah mengajukan")
            && teks.contains("ANGKA BELUM")
            && teks.contains("FINAL:"),
        "the statement says it is provisional: {teks}"
    );
    assert!(
        teks.contains("Diajukan ke Validator Wilayah (belum disetujui)"),
        "a submitted-but-unapproved block is marked: {teks}"
    );
    assert!(
        teks.contains("Revisi Pelaksana (belum mengajukan, tidak dihitung)"),
        "a block that is not counted says so: {teks}"
    );

    // PDF: same header, must still be a PDF.
    let res = get(
        &server,
        &format!(
            "/pakaian-dinas/laporan/cetak?jenis_laporan=rekap&jenis_file=pdf&pengajuan_id={}",
            f.pengajuan_id
        ),
        "validator_pusat",
        PUSAT,
    )
    .await;
    assert_eq!(res.status_code(), 200, "pdf: {:?}", res.text());
    assert!(res.as_bytes().starts_with(b"%PDF"));
    // The statement is IN the file, not only the signature: read the drawn text back.
    let mut warnings = Vec::new();
    let doc = printpdf::PdfDocument::parse(
        res.as_bytes(),
        &printpdf::PdfParseOptions::default(),
        &mut warnings,
    )
    .expect("the export parses as a PDF");
    let digambar: Vec<String> = doc.extract_text().into_iter().flatten().collect();
    let gabung = digambar.join(" ");
    assert!(
        gabung.contains("Cakupan") && gabung.contains("5 dari 10 satker sudah mengajukan"),
        "the coverage statement is drawn in the PDF: {gabung}"
    );
    assert!(
        gabung.contains("ANGKA BELUM FINAL"),
        "and it says the figures are provisional: {gabung}"
    );

    teardown_test_db(&db_name).await;
}

/// Approves SKR103 from another session: its stage name changes from the provisional label to the
/// plain name, which is what the satker blocks and the rows beneath them are matched on.
async fn setujui_skr103(db: &layanan_perlengkapan::shared::db::Database, pengajuan_id: uuid::Uuid) {
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "UPDATE perlengkapan.pengajuan_pakaian_dinas_satker SET aktivitas_id = 1008 \
             WHERE pengajuan_id = $1 AND satker_id = 'SKR103'",
            &[&pengajuan_id],
        )
        .await
        .unwrap();
}

const SKR103_BELUM: &str = "SKR103 — Diajukan ke Pusat (belum disetujui)";

/// The list of satker blocks and the rows beneath them are read separately, and a block's NAME
/// carries its satker's stage; the pivots group rows into blocks by that name. If an approval
/// commits between the two reads, the same satker has two names: an empty provisional block, then a
/// plain block holding the employees. This shows that hazard exists with separate reads.
#[tokio::test]
async fn separate_reads_disagree_when_an_approval_lands_between_them() {
    use layanan_perlengkapan::pakaian_dinas::models::LaporanFilter;
    use layanan_perlengkapan::pakaian_dinas::repository::PakaianDinasRepository;
    use layanan_perlengkapan::shared::satker_scope::SatkerScope;

    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let f = seed_semua_tahap(&server, &db).await;
    let repo = PakaianDinasRepository::new(db.pool().clone());
    let filter = LaporanFilter {
        pengajuan_id: Some(f.pengajuan_id),
        ..Default::default()
    };

    let nama_sebelum = repo
        .get_laporan_satker_names(f.pengajuan_id, &filter, &SatkerScope::All)
        .await
        .unwrap();
    assert!(
        nama_sebelum.iter().any(|n| n == SKR103_BELUM),
        "{nama_sebelum:?}"
    );
    setujui_skr103(&db, f.pengajuan_id).await;
    let baris_sesudah = repo
        .get_laporan_daftar_long(f.pengajuan_id, &filter, &SatkerScope::All)
        .await
        .unwrap();
    assert!(
        baris_sesudah.iter().any(|r| r.satker_nama == "SKR103")
            && !nama_sebelum.iter().any(|n| n == "SKR103"),
        "separate reads disagree on the satker's name — the reason for the snapshot"
    );

    teardown_test_db(&db_name).await;
}

/// The fix, with the approval committing BETWEEN the snapshot's own reads (the `jeda` seam runs
/// after the blocks are read and before the rows are). Under read committed the rows would carry
/// the plain name the blocks do not have; under the snapshot every row's name is a block's name,
/// and the approval is only visible to a read made afterwards.
#[tokio::test]
async fn an_approval_between_the_snapshots_own_reads_is_not_seen_by_it() {
    use layanan_perlengkapan::pakaian_dinas::models::{LaporanFilter, build_daftar_report};
    use layanan_perlengkapan::pakaian_dinas::repository::PakaianDinasRepository;
    use layanan_perlengkapan::shared::satker_scope::SatkerScope;

    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let f = seed_semua_tahap(&server, &db).await;
    let repo = PakaianDinasRepository::new(db.pool().clone());
    let filter = LaporanFilter {
        pengajuan_id: Some(f.pengajuan_id),
        ..Default::default()
    };

    let snap = repo
        .snapshot_laporan_daftar_dengan_jeda(f.pengajuan_id, &filter, &SatkerScope::All, || {
            setujui_skr103(&db, f.pengajuan_id)
        })
        .await
        .unwrap();
    assert!(
        snap.satker_names.iter().any(|n| n == SKR103_BELUM),
        "{:?}",
        snap.satker_names
    );
    assert!(!snap.rows.is_empty());
    for r in &snap.rows {
        assert!(
            snap.satker_names.contains(&r.satker_nama),
            "row of {:?} has no block in {:?}: the second read saw the approval the first did not",
            r.satker_nama,
            snap.satker_names
        );
    }
    assert!(
        !snap.rows.iter().any(|r| r.satker_nama == "SKR103"),
        "the approval committed after the snapshot began, so its rows keep the provisional name"
    );
    // The pivot built from it shows the satker once, under the name it had in the snapshot.
    let laporan = build_daftar_report(
        Default::default(),
        vec!["Baju PDH".to_string()],
        snap.satker_names.clone(),
        snap.rows,
    );
    let blok: Vec<_> = laporan
        .satkers
        .iter()
        .filter(|g| g.satker_nama.starts_with("SKR103"))
        .collect();
    assert_eq!(
        blok.len(),
        1,
        "one block per satker: {:?}",
        laporan
            .satkers
            .iter()
            .map(|g| &g.satker_nama)
            .collect::<Vec<_>>()
    );
    assert_eq!(blok[0].satker_nama, SKR103_BELUM);
    assert!(!blok[0].rows.is_empty(), "and it holds its employees");

    // The approval did commit: a read made afterwards sees it.
    let sesudah = repo
        .snapshot_laporan_daftar(f.pengajuan_id, &filter, &SatkerScope::All)
        .await
        .unwrap();
    assert!(
        sesudah.rows.iter().any(|r| r.satker_nama == "SKR103")
            && sesudah.satker_names.iter().any(|n| n == "SKR103"),
        "a later snapshot sees the approval, in blocks and rows alike"
    );

    teardown_test_db(&db_name).await;
}

/// The same for a Rekap export.
#[tokio::test]
async fn the_rekap_snapshot_is_also_unmoved_by_an_approval_between_its_reads() {
    use layanan_perlengkapan::pakaian_dinas::models::LaporanFilter;
    use layanan_perlengkapan::pakaian_dinas::repository::PakaianDinasRepository;
    use layanan_perlengkapan::shared::satker_scope::SatkerScope;

    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let f = seed_semua_tahap(&server, &db).await;
    let repo = PakaianDinasRepository::new(db.pool().clone());
    let filter = LaporanFilter {
        pengajuan_id: Some(f.pengajuan_id),
        ..Default::default()
    };

    let snap = repo
        .snapshot_laporan_rekap_dengan_jeda(f.pengajuan_id, &filter, &SatkerScope::All, || {
            setujui_skr103(&db, f.pengajuan_id)
        })
        .await
        .unwrap();
    assert!(
        snap.satker_names.iter().any(|n| n == SKR103_BELUM),
        "{:?}",
        snap.satker_names
    );
    for r in &snap.rows {
        assert!(
            snap.satker_names.contains(&r.satker_nama),
            "row of {:?} has no block in {:?}",
            r.satker_nama,
            snap.satker_names
        );
    }
    assert!(
        !snap.rows.iter().any(|r| r.satker_nama == "SKR103"),
        "the approval committed after the snapshot began, so its rows keep the provisional name"
    );
    // And the satker's rows are THERE under that name: a snapshot that dropped them altogether
    // would satisfy both checks above.
    assert!(
        snap.rows.iter().any(|r| r.satker_nama == SKR103_BELUM),
        "the rekap still carries the satker's rows under its provisional name: {:?}",
        snap.rows
            .iter()
            .map(|r| r.satker_nama.as_str())
            .collect::<std::collections::BTreeSet<_>>()
    );

    teardown_test_db(&db_name).await;
}
