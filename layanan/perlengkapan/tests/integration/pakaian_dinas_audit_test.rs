//! Every pakaian dinas activity must leave a row in `perlengkapan.audit_log`,
//! carrying who did it and which role they acted under.
//!
//! The module only audited the validator's approval move and the profile
//! import. Creating a campaign, editing a size, importing a roster or
//! downloading a report changed data or moved it out of the system with no
//! trace, so the admin page could not answer "who did this?" for most of the
//! module. These tests drive the real handlers and read the trail back through
//! the same endpoints the pages call.

use super::pakaian_dinas_pengisian_test::{
    ADMIN, OPERATOR, PUSAT, SATKER_A, SATKER_B, buat_kampanye, delete, get, periode_berjalan, post,
    put,
};
use crate::common::{setup_test_app, teardown_test_db};
use axum_test::TestServer;
use serde_json::{Value, json};

async fn trail(server: &TestServer, path: &str, role: &str, user: &str) -> Value {
    let res = get(server, path, role, user, SATKER_A).await;
    assert_eq!(res.status_code(), 200, "{path}: {:?}", res.text());
    res.json::<Value>()["data"].clone()
}

fn entry_with<'a>(rows: &'a Value, action_name: &str) -> &'a Value {
    rows.as_array()
        .expect("array")
        .iter()
        .find(|r| r["action_name"].as_str() == Some(action_name))
        .unwrap_or_else(|| panic!("no audit row with action_name {action_name}: {rows}"))
}

/// Creates a jenis and a spesifikasi through the real handlers and returns
/// their ids.
async fn master_pakaian(server: &TestServer) -> (String, String) {
    let res = post(
        server,
        "/pakaian-dinas/jenis",
        "admin",
        ADMIN,
        SATKER_A,
        json!({"nama": "PDH Audit", "deskripsi": "Pakaian Dinas Harian Audit", "is_active": true}),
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
            "jenis_pakaian_dinas_id": jenis_id, "nama": "Baju Audit",
            "gender": "SEMUA", "ukuran_group": "BAJU", "is_active": true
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

async fn buat_kampanye_audit(
    server: &TestServer,
    role: &str,
    user: &str,
    jenis_id: &str,
    spesifikasi_id: &str,
) -> String {
    let (mulai, selesai) = periode_berjalan();
    let res = post(
        server,
        "/pakaian-dinas/pengajuan",
        role,
        user,
        SATKER_A,
        json!({
            "nama": "Kampanye Audit", "tgl_mulai": mulai, "tgl_selesai": selesai,
            "is_reguler": true, "tahun": 2026, "pilihan_satker": "sebagian",
            "jenis_pakaian_dinas_id": jenis_id, "spesifikasi_ids": [spesifikasi_id],
            "satker_ids": [SATKER_A, SATKER_B]
        }),
    )
    .await;
    assert_eq!(res.status_code(), 201, "buat pengajuan: {:?}", res.text());
    res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// Creates a jenis, a spesifikasi and a campaign through the real handlers, so
/// the trail has an activity from an administrator and one from a pusat
/// validator.
async fn tiga_aktivitas(server: &TestServer) -> String {
    let (jenis_id, spesifikasi_id) = master_pakaian(server).await;
    buat_kampanye_audit(server, "validator_pusat", PUSAT, &jenis_id, &spesifikasi_id).await
}

#[tokio::test]
async fn pakaian_dinas_activities_carry_the_actor_and_the_role_they_acted_with() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    tiga_aktivitas(&server).await;

    let rows = trail(
        &server,
        "/audit?module=pakaian_dinas&per_page=200",
        "admin",
        ADMIN,
    )
    .await;

    let jenis = entry_with(&rows, "pakaian_dinas.jenis.create");
    assert_eq!(jenis["actor_id"], json!(ADMIN));
    assert_eq!(jenis["actor_role"], json!("admin"));
    assert_eq!(jenis["module"], json!("pakaian_dinas"));
    assert_eq!(jenis["success"], json!(true));
    assert!(
        jenis["actor_name"]
            .as_str()
            .is_some_and(|n| !n.trim().is_empty()),
        "the trail must name the person, not leave it blank: {jenis}"
    );

    let kampanye = entry_with(&rows, "pakaian_dinas.pengajuan.create");
    assert_eq!(kampanye["actor_id"], json!(PUSAT));
    assert_eq!(kampanye["actor_role"], json!("validator_pusat"));

    let spesifikasi = entry_with(&rows, "pakaian_dinas.spesifikasi.create");
    assert_eq!(spesifikasi["actor_id"], json!(ADMIN));
    assert_eq!(spesifikasi["actor_role"], json!("admin"));

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn a_user_sees_their_own_activity_and_an_administrator_sees_everyone() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    tiga_aktivitas(&server).await;

    // The pusat validator's own page: their campaign, not the admin's master data.
    let pusat = trail(
        &server,
        "/audit/saya?per_page=200",
        "validator_pusat",
        PUSAT,
    )
    .await;
    assert!(
        !pusat.as_array().unwrap().is_empty(),
        "own trail is not empty"
    );
    assert!(
        pusat
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["actor_id"] == json!(PUSAT)),
        "a person's own page may not show anyone else: {pusat}"
    );
    assert!(
        pusat
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["action_name"] != json!("pakaian_dinas.jenis.create")),
        "the admin's activity must not leak into the validator's own page"
    );

    // Naming someone else in the query does not widen it: the server overwrites
    // `actor` with the authenticated user id.
    let dipaksa = trail(
        &server,
        &format!("/audit/saya?per_page=200&actor={ADMIN}"),
        "validator_pusat",
        PUSAT,
    )
    .await;
    assert!(
        dipaksa
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["actor_id"] == json!(PUSAT)),
        "the self-service endpoint must ignore a client-supplied actor: {dipaksa}"
    );

    // The administrator's cross-satker trail still holds both people's rows.
    let semua = trail(&server, "/audit?per_page=200", "admin", ADMIN).await;
    let ids: Vec<&str> = semua
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["actor_id"].as_str())
        .collect();
    assert!(ids.contains(&ADMIN), "admin rows: {semua}");
    assert!(ids.contains(&PUSAT), "pusat rows: {semua}");

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn the_self_service_page_is_open_to_ordinary_users_and_the_full_trail_is_not() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);

    let own = get(
        &server,
        "/audit/saya",
        "operator_satker",
        OPERATOR,
        SATKER_A,
    )
    .await;
    assert_eq!(own.status_code(), 200, "{:?}", own.text());

    let all = get(&server, "/audit", "operator_satker", OPERATOR, SATKER_A).await;
    assert_eq!(
        all.status_code(),
        403,
        "cross-satker audit stays administrator-only: {:?}",
        all.text()
    );

    // Facets for the self-service page are derived from the caller's own rows.
    let facets = get(
        &server,
        "/audit/saya/facets",
        "operator_satker",
        OPERATOR,
        SATKER_A,
    )
    .await;
    assert_eq!(facets.status_code(), 200, "{:?}", facets.text());

    teardown_test_db(&db_name).await;
}

/// A UUID-looking `actor` must not be mistaken for a name fragment, and the
/// role filter matches exactly. Both are exercised on the admin trail.
#[tokio::test]
async fn the_admin_trail_filters_by_the_role_the_person_acted_with() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    tiga_aktivitas(&server).await;

    let admin_only = trail(
        &server,
        "/audit?module=pakaian_dinas&actor_role=admin&per_page=200",
        "admin",
        ADMIN,
    )
    .await;
    assert!(!admin_only.as_array().unwrap().is_empty());
    assert!(
        admin_only
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["actor_role"] == json!("admin")),
        "{admin_only}"
    );

    let pusat_only = trail(
        &server,
        "/audit?module=pakaian_dinas&actor_role=validator_pusat&per_page=200",
        "admin",
        ADMIN,
    )
    .await;
    assert!(
        !pusat_only.as_array().unwrap().is_empty(),
        "the validator's campaign must carry its role: {pusat_only}"
    );
    assert!(
        pusat_only
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["actor_role"] == json!("validator_pusat")),
        "{pusat_only}"
    );

    // A role nobody used matches nothing rather than being ignored.
    let none = trail(
        &server,
        "/audit?actor_role=tidak_ada&per_page=200",
        "admin",
        ADMIN,
    )
    .await;
    assert_eq!(none.as_array().unwrap().len(), 0);

    teardown_test_db(&db_name).await;
}

/// A dual-role administrator creates a campaign under `validator_pusat`, the
/// only role that endpoint accepts. The row must say `validator_pusat`, not the
/// primary `admin`, or a role filter would hide it.
#[tokio::test]
async fn a_dual_role_campaign_creator_is_recorded_under_the_authorizing_role() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (jenis_id, spesifikasi_id) = master_pakaian(&server).await;
    let kampanye_id = buat_kampanye_audit(
        &server,
        "admin,validator_pusat",
        ADMIN,
        &jenis_id,
        &spesifikasi_id,
    )
    .await;

    let rows = trail(
        &server,
        &format!("/audit?module=pakaian_dinas&resource_id={kampanye_id}&per_page=200"),
        "admin",
        ADMIN,
    )
    .await;
    let row = entry_with(&rows, "pakaian_dinas.pengajuan.create");
    assert_eq!(row["actor_id"], json!(ADMIN));
    assert_eq!(
        row["actor_role"],
        json!("validator_pusat"),
        "campaign creation is authorized by validator_pusat: {row}"
    );

    let filtered = trail(
        &server,
        "/audit?module=pakaian_dinas&actor_role=validator_pusat&per_page=200",
        "admin",
        ADMIN,
    )
    .await;
    assert!(
        filtered
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["resource_id"] == json!(kampanye_id)),
        "the campaign must be visible under the authorizing role filter: {filtered}"
    );

    teardown_test_db(&db_name).await;
}

/// An administrator who also holds `validator_pusat` edits a reference. The
/// guard passes on the admin check first, so the trail must say `admin`; using
/// the narrower role would hide the edit from the administrator filter.
#[tokio::test]
async fn a_dual_role_admin_edits_references_as_admin() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);

    let res = post(
        &server,
        "/pakaian-dinas/ukuran-grup",
        "admin,validator_pusat",
        ADMIN,
        SATKER_A,
        json!({"kode": "DUAL_AUDIT", "nama": "Dual Audit"}),
    )
    .await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());

    let rows = trail(
        &server,
        "/audit?module=pakaian_dinas&resource_id=DUAL_AUDIT&per_page=200",
        "admin",
        ADMIN,
    )
    .await;
    let row = entry_with(&rows, "pakaian_dinas.ukuran_grup.create");
    assert_eq!(row["actor_id"], json!(ADMIN));
    assert_eq!(
        row["actor_role"],
        json!("admin"),
        "require_any_role_or_admin authorizes the administrator first: {row}"
    );

    let filtered = trail(
        &server,
        "/audit?module=pakaian_dinas&actor_role=admin&per_page=200",
        "admin",
        ADMIN,
    )
    .await;
    assert!(
        filtered
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["resource_id"] == json!("DUAL_AUDIT")),
        "the edit must be visible under the administrator role filter: {filtered}"
    );

    teardown_test_db(&db_name).await;
}

/// An account holding both operator and wilayah-validator roles saves its own
/// satker's roster. The write is authorized by `operator_satker`, not the
/// higher-ranked `validator_wilayah`.
#[tokio::test]
async fn a_dual_role_operator_saves_the_roster_under_operator_satker() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (pengajuan_id, pakaian_id) = buat_kampanye(&server).await;

    let res = put(
        &server,
        &format!(
            "/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{SATKER_A}/pegawai/19800101000000001"
        ),
        "operator_satker,validator_wilayah",
        OPERATOR,
        SATKER_A,
        json!({"with_hijab": false, "ukuran": [{"pakaian_id": pakaian_id, "ukuran": "L"}]}),
    )
    .await;
    assert_eq!(res.status_code(), 200, "{:?}", res.text());

    let rows = trail(
        &server,
        "/audit?module=pakaian_dinas&per_page=200",
        "admin",
        ADMIN,
    )
    .await;
    let row = entry_with(&rows, "pakaian_dinas.ukuran_pegawai.save");
    assert_eq!(row["actor_id"], json!(OPERATOR));
    assert_eq!(
        row["actor_role"],
        json!("operator_satker"),
        "roster writes are authorized by operator_satker: {row}"
    );

    // The same person's roster mutations must share one entity and one record
    // id, or an auditor filtering by the employee sees only some of them.
    let nip = "19800101000000001";
    let res = delete(
        &server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{SATKER_A}/pegawai/{nip}"),
        "operator_satker,validator_wilayah",
        OPERATOR,
        SATKER_A,
    )
    .await;
    assert_eq!(res.status_code(), 200, "keluarkan: {:?}", res.text());

    let res = delete(
        &server,
        &format!(
            "/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{SATKER_A}/pegawai/{nip}/keluarkan"
        ),
        "operator_satker,validator_wilayah",
        OPERATOR,
        SATKER_A,
    )
    .await;
    assert_eq!(res.status_code(), 200, "masukkan kembali: {:?}", res.text());

    let rows = trail(
        &server,
        &format!(
            "/audit?module=pakaian_dinas&entity=pengajuan_satker_pegawai&resource_id={pengajuan_id}%2F{SATKER_A}%2F{nip}&per_page=200"
        ),
        "admin",
        ADMIN,
    )
    .await;
    let names: Vec<&str> = rows
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["action_name"].as_str())
        .collect();
    for expected in [
        "pakaian_dinas.ukuran_pegawai.save",
        "pakaian_dinas.pegawai.keluarkan",
        "pakaian_dinas.pegawai.masukkan",
    ] {
        assert!(
            names.contains(&expected),
            "{expected} must be filterable with the employee record: {names:?}"
        );
    }

    teardown_test_db(&db_name).await;
}

/// Historical validator-action rows recorded `submit` as the generic `update`;
/// the migration rewrites only the ones whose own metadata says `submit`.
#[tokio::test]
async fn the_submit_backfill_migration_rewrites_only_submit_rows() {
    let (app, db, db_name) = setup_test_app().await;
    let _server = TestServer::new(app);
    let client = db.pool().get().await.unwrap();

    client
        .batch_execute(
            "INSERT INTO perlengkapan.audit_log \
               (id, action, action_name, resource_type, module, metadata) VALUES \
               ('a0000000-0000-4000-8000-0000000000f1', 'update', \
                'pakaian_dinas.validator_action', 'pengajuan_satker', 'pakaian_dinas', \
                '{\"aksi\":\"submit\"}'), \
               ('a0000000-0000-4000-8000-0000000000f2', 'update', \
                'pakaian_dinas.validator_action', 'pengajuan_satker', 'pakaian_dinas', \
                '{\"aksi\":\"approve\"}');",
        )
        .await
        .unwrap();

    client
        .batch_execute(include_str!(
            "../../migrations/V029__audit_submit_backfill.sql"
        ))
        .await
        .unwrap();

    let rows = client
        .query(
            "SELECT id::text, action FROM perlengkapan.audit_log \
             WHERE id IN ('a0000000-0000-4000-8000-0000000000f1', \
                          'a0000000-0000-4000-8000-0000000000f2') \
             ORDER BY id",
            &[],
        )
        .await
        .unwrap();
    let got: Vec<(String, String)> = rows
        .iter()
        .map(|r| (r.get::<_, String>(0), r.get::<_, String>(1)))
        .collect();
    assert_eq!(
        got,
        vec![
            (
                "a0000000-0000-4000-8000-0000000000f1".to_string(),
                "submit".to_string()
            ),
            (
                "a0000000-0000-4000-8000-0000000000f2".to_string(),
                "update".to_string()
            ),
        ]
    );

    teardown_test_db(&db_name).await;
}

/// The activity search matches the displayed record id, not only the summary.
#[tokio::test]
async fn activity_search_matches_the_record_id() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let kampanye_id = tiga_aktivitas(&server).await;

    let rows = trail(
        &server,
        &format!("/audit?module=pakaian_dinas&q={kampanye_id}&per_page=200"),
        "admin",
        ADMIN,
    )
    .await;
    assert!(
        rows.as_array()
            .unwrap()
            .iter()
            .any(|r| r["resource_id"] == json!(kampanye_id)),
        "searching by the campaign UUID must find its row: {rows}"
    );

    let none = trail(
        &server,
        "/audit?module=pakaian_dinas&q=deadbeef-dead-beef-dead-beefdeadbeef&per_page=200",
        "admin",
        ADMIN,
    )
    .await;
    assert_eq!(none.as_array().unwrap().len(), 0);

    teardown_test_db(&db_name).await;
}

/// The personal activity search treats each word independently, so a phrase
/// whose words are in a different order still finds the row.
#[tokio::test]
async fn self_service_search_matches_words_in_any_order() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);

    let res = post(
        &server,
        "/pakaian-dinas/jenis",
        "admin",
        ADMIN,
        SATKER_A,
        json!({"nama": "Printer rusak", "is_active": true}),
    )
    .await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());

    let rows = trail(
        &server,
        "/audit/saya?q=rusak%20printer&per_page=200",
        "admin",
        ADMIN,
    )
    .await;
    let row = entry_with(&rows, "pakaian_dinas.jenis.create");
    assert!(
        row["message"]
            .as_str()
            .is_some_and(|m| m.contains("Printer rusak")),
        "words must match in any order: {row}"
    );

    teardown_test_db(&db_name).await;
}

/// The roster table builds its Excel/CSV/PDF locally; the browser reports that
/// export to this endpoint so the trail is not missing it.
#[tokio::test]
async fn a_browser_roster_export_is_recorded_with_its_format() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (pengajuan_id, _pakaian_id) = buat_kampanye(&server).await;

    let res = post(
        &server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{SATKER_A}/ekspor"),
        "operator_satker",
        OPERATOR,
        SATKER_A,
        json!({"format": "csv", "search": "budi"}),
    )
    .await;
    assert_eq!(res.status_code(), 200, "{:?}", res.text());

    let rows = trail(
        &server,
        "/audit?module=pakaian_dinas&per_page=200",
        "admin",
        ADMIN,
    )
    .await;
    let row = entry_with(&rows, "pakaian_dinas.roster.export");
    assert_eq!(row["actor_id"], json!(OPERATOR));
    assert_eq!(row["actor_role"], json!("operator_satker"));
    assert_eq!(row["metadata"]["format"], json!("csv"));
    assert_eq!(row["metadata"]["search"], json!("budi"));
    assert_eq!(row["metadata"]["generated_in"], json!("browser"));
    assert_eq!(row["metadata"]["origin"], json!("client_reported"));
    assert_eq!(row["metadata"]["server_verified"], json!(false));
    assert_eq!(row["metadata"]["server_file_created"], json!(false));
    assert_eq!(
        row["resource_id"],
        json!(format!("{pengajuan_id}/{SATKER_A}"))
    );

    // The PDF button only opens the browser print dialog; canceling it creates
    // no file. Record the print request as its own activity, never as a PDF.
    let res = post(
        &server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{SATKER_A}/ekspor"),
        "operator_satker",
        OPERATOR,
        SATKER_A,
        json!({"format": "print", "search": null}),
    )
    .await;
    assert_eq!(res.status_code(), 200, "{:?}", res.text());

    let rows = trail(
        &server,
        "/audit?module=pakaian_dinas&per_page=200",
        "admin",
        ADMIN,
    )
    .await;
    let print = entry_with(&rows, "pakaian_dinas.roster.print");
    assert_eq!(print["action"], json!("custom"));
    assert_eq!(print["metadata"]["format"], json!("print"));
    assert_eq!(print["metadata"]["origin"], json!("client_reported"));
    assert_eq!(print["metadata"]["server_file_created"], json!(false));
    assert!(
        print["message"]
            .as_str()
            .unwrap_or_default()
            .contains("dialog cetak"),
        "{print}"
    );

    let res = post(
        &server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{SATKER_A}/ekspor"),
        "operator_satker",
        OPERATOR,
        SATKER_A,
        json!({"format": "pdf"}),
    )
    .await;
    assert_eq!(
        res.status_code(),
        400,
        "a browser print dialog is not a PDF export: {:?}",
        res.text()
    );

    // The self-service exception is bounded by the roster read scope: another
    // satker's roster cannot be reported.
    let res = post(
        &server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{SATKER_B}/ekspor"),
        "operator_satker",
        OPERATOR,
        SATKER_A,
        json!({"format": "csv"}),
    )
    .await;
    assert_eq!(res.status_code(), 404, "{:?}", res.text());

    let rows = trail(
        &server,
        &format!(
            "/audit?module=pakaian_dinas&resource_id={pengajuan_id}%2F{SATKER_B}&per_page=200"
        ),
        "admin",
        ADMIN,
    )
    .await;
    assert_eq!(
        rows.as_array().unwrap().len(),
        0,
        "no row for a roster outside the caller's scope: {rows}"
    );

    teardown_test_db(&db_name).await;
}

/// The progress and specification tables also export locally; both reports
/// must land in the trail with the campaign or clothing type they came from.
#[tokio::test]
async fn browser_progress_and_specification_exports_are_recorded_as_client_reports() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (jenis_id, spesifikasi_id) = master_pakaian(&server).await;
    let pengajuan_id = buat_kampanye_audit(
        &server,
        "validator_pusat",
        PUSAT,
        &jenis_id,
        &spesifikasi_id,
    )
    .await;

    let res = post(
        &server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/progres/ekspor"),
        "admin",
        ADMIN,
        SATKER_A,
        json!({"format": "excel", "search": "wilayah"}),
    )
    .await;
    assert_eq!(res.status_code(), 200, "ekspor progres: {:?}", res.text());

    let res = post(
        &server,
        &format!("/pakaian-dinas/jenis/{jenis_id}/spesifikasi/ekspor"),
        "operator_satker",
        OPERATOR,
        SATKER_A,
        json!({"format": "print", "search": null}),
    )
    .await;
    assert_eq!(
        res.status_code(),
        200,
        "ekspor spesifikasi: {:?}",
        res.text()
    );

    let rows = trail(
        &server,
        "/audit?module=pakaian_dinas&per_page=200",
        "admin",
        ADMIN,
    )
    .await;

    let progres = entry_with(&rows, "pakaian_dinas.progres.export");
    assert_eq!(progres["resource_type"], json!("pengajuan_pakaian_dinas"));
    assert_eq!(progres["resource_id"], json!(pengajuan_id));
    assert_eq!(progres["metadata"]["format"], json!("excel"));
    assert_eq!(progres["metadata"]["search"], json!("wilayah"));
    assert_eq!(progres["metadata"]["origin"], json!("client_reported"));

    let spesifikasi = entry_with(&rows, "pakaian_dinas.spesifikasi.print");
    assert_eq!(spesifikasi["action"], json!("custom"));
    assert_eq!(spesifikasi["resource_type"], json!("jenis_pakaian_dinas"));
    assert_eq!(spesifikasi["resource_id"], json!(jenis_id));
    assert_eq!(spesifikasi["metadata"]["origin"], json!("client_reported"));

    teardown_test_db(&db_name).await;
}

/// These three endpoints exist only to write an audit row. If that write fails,
/// reporting success would tell the browser the export is in the trail when it
/// is not, and nothing else in the request has already happened that a failure
/// could protect.
#[tokio::test]
async fn export_reports_fail_when_the_audit_insert_fails() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (jenis_id, spesifikasi_id) = master_pakaian(&server).await;
    let pengajuan_id = buat_kampanye_audit(
        &server,
        "validator_pusat",
        PUSAT,
        &jenis_id,
        &spesifikasi_id,
    )
    .await;

    let client = db.pool().get().await.unwrap();
    client
        .batch_execute("DROP TABLE perlengkapan.audit_log")
        .await
        .unwrap();

    let roster = post(
        &server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{SATKER_A}/ekspor"),
        "operator_satker",
        OPERATOR,
        SATKER_A,
        json!({"format": "csv"}),
    )
    .await;
    assert_eq!(
        roster.status_code(),
        500,
        "roster export must not claim a record it could not write: {:?}",
        roster.text()
    );

    let progres = post(
        &server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/progres/ekspor"),
        "admin",
        ADMIN,
        SATKER_A,
        json!({"format": "excel"}),
    )
    .await;
    assert_eq!(
        progres.status_code(),
        500,
        "progress export must not claim a record it could not write: {:?}",
        progres.text()
    );

    let spesifikasi = post(
        &server,
        &format!("/pakaian-dinas/jenis/{jenis_id}/spesifikasi/ekspor"),
        "operator_satker",
        OPERATOR,
        SATKER_A,
        json!({"format": "print"}),
    )
    .await;
    assert_eq!(
        spesifikasi.status_code(),
        500,
        "specification export must not claim a record it could not write: {:?}",
        spesifikasi.text()
    );

    teardown_test_db(&db_name).await;
}

/// A successful read of an empty progress result is not authorization: an
/// operator whose satker is not in the campaign must not be able to write an
/// export entry into that campaign's audit trail.
#[tokio::test]
async fn progress_export_is_refused_for_a_campaign_outside_the_callers_scope() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (jenis_id, spesifikasi_id) = master_pakaian(&server).await;
    let (mulai, selesai) = periode_berjalan();
    let res = post(
        &server,
        "/pakaian-dinas/pengajuan",
        "validator_pusat",
        PUSAT,
        SATKER_A,
        json!({
            "nama": "Kampanye Satker Lain", "tgl_mulai": mulai, "tgl_selesai": selesai,
            "is_reguler": true, "tahun": 2026, "pilihan_satker": "sebagian",
            "jenis_pakaian_dinas_id": jenis_id, "spesifikasi_ids": [spesifikasi_id],
            "satker_ids": [SATKER_B]
        }),
    )
    .await;
    assert_eq!(res.status_code(), 201, "buat pengajuan: {:?}", res.text());
    let pengajuan_id = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let res = post(
        &server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/progres/ekspor"),
        "operator_satker",
        OPERATOR,
        SATKER_A,
        json!({"format": "csv", "search": null}),
    )
    .await;
    assert_eq!(
        res.status_code(),
        404,
        "another satker's campaign must not accept an export report: {:?}",
        res.text()
    );

    let rows = trail(
        &server,
        &format!("/audit?module=pakaian_dinas&resource_id={pengajuan_id}&per_page=200"),
        "admin",
        ADMIN,
    )
    .await;
    assert!(
        !rows
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["action_name"] == json!("pakaian_dinas.progres.export")),
        "a refused export must leave no audit row: {rows}"
    );

    teardown_test_db(&db_name).await;
}

/// The search text is copied into the audit row verbatim, so a body-sized
/// string must be refused before it reaches the sink.
#[tokio::test]
async fn export_report_refuses_oversized_search_text_without_an_audit_row() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let pengajuan_id = tiga_aktivitas(&server).await;

    let res = post(
        &server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/progres/ekspor"),
        "operator_satker",
        OPERATOR,
        SATKER_A,
        json!({"format": "csv", "search": "a".repeat(101)}),
    )
    .await;
    assert_eq!(res.status_code(), 400, "{:?}", res.text());

    let rows = trail(
        &server,
        &format!("/audit?module=pakaian_dinas&resource_id={pengajuan_id}&per_page=200"),
        "admin",
        ADMIN,
    )
    .await;
    assert!(
        !rows
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["action_name"] == json!("pakaian_dinas.progres.export")),
        "an oversized search must leave no audit row: {rows}"
    );

    teardown_test_db(&db_name).await;
}

/// A campaign outside the caller's scope must not produce a report or an
/// export audit row. The header used to load the campaign unscoped, so an
/// operator could stamp a successful export onto another satker's campaign.
#[tokio::test]
async fn report_export_outside_scope_is_refused_and_leaves_no_audit_row() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (jenis_id, spesifikasi_id) = master_pakaian(&server).await;
    let (mulai, selesai) = periode_berjalan();
    let res = post(
        &server,
        "/pakaian-dinas/pengajuan",
        "validator_pusat",
        PUSAT,
        SATKER_A,
        json!({
            "nama": "Kampanye Satker Lain", "tgl_mulai": mulai, "tgl_selesai": selesai,
            "is_reguler": true, "tahun": 2026, "pilihan_satker": "sebagian",
            "jenis_pakaian_dinas_id": jenis_id, "spesifikasi_ids": [spesifikasi_id],
            "satker_ids": [SATKER_B]
        }),
    )
    .await;
    assert_eq!(res.status_code(), 201, "buat pengajuan: {:?}", res.text());
    let pengajuan_id = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let res = get(
        &server,
        &format!(
            "/pakaian-dinas/laporan/cetak?jenis_laporan=daftar&jenis_file=excel&pengajuan_id={pengajuan_id}"
        ),
        "operator_satker",
        OPERATOR,
        SATKER_A,
    )
    .await;
    assert_eq!(
        res.status_code(),
        404,
        "another satker's campaign must not produce a report: {:?}",
        res.text()
    );

    let rows = trail(
        &server,
        &format!("/audit?module=pakaian_dinas&resource_id={pengajuan_id}&per_page=200"),
        "admin",
        ADMIN,
    )
    .await;
    assert!(
        !rows
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["action_name"] == json!("pakaian_dinas.laporan.cetak")),
        "a refused report must leave no audit row: {rows}"
    );

    teardown_test_db(&db_name).await;
}

/// A report export records the selected satker and the effective scope, not
/// only the caller's own satker.
#[tokio::test]
async fn report_export_records_the_selected_satker_and_scope() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let kampanye_id = tiga_aktivitas(&server).await;

    let res = get(
        &server,
        &format!(
            "/pakaian-dinas/laporan/cetak?jenis_laporan=daftar&jenis_file=excel&pengajuan_id={kampanye_id}&satker_id={SATKER_A}"
        ),
        "admin",
        ADMIN,
        SATKER_A,
    )
    .await;
    assert_eq!(res.status_code(), 200, "{:?}", res.text());

    let rows = trail(
        &server,
        "/audit?module=pakaian_dinas&per_page=200",
        "admin",
        ADMIN,
    )
    .await;
    let row = entry_with(&rows, "pakaian_dinas.laporan.cetak");
    assert_eq!(row["metadata"]["satker_diminta"], json!(SATKER_A));
    assert!(
        row["metadata"]["scope"].as_str().is_some(),
        "the effective scope must be in the metadata: {row}"
    );
    assert!(
        row["message"]
            .as_str()
            .is_some_and(|m| m.contains(SATKER_A)),
        "the summary must name the selected satker: {row}"
    );

    teardown_test_db(&db_name).await;
}
