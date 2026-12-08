use crate::pakaian_dinas::models::*;
use crate::pakaian_dinas::repository::laporan::{
    JenisPakaianPredicate, nama_atau_kode, push_filter_satker, push_laporan_filters,
};
use crate::shared::satker_scope::SatkerScope;
use tokio_postgres::types::ToSql;
use uuid::Uuid;

// Note: Most tests require a database connection
// Run integration tests with: cargo test --features test-db

#[test]
fn test_repository_new() {
    // This is a placeholder for integration tests
    // Actual tests would require a database connection
}

fn build(filter: &LaporanFilter, mode: JenisPakaianPredicate) -> (String, usize, Option<usize>) {
    build_scoped(filter, mode, &SatkerScope::All)
}

fn build_scoped(
    filter: &LaporanFilter,
    mode: JenisPakaianPredicate,
    scope: &SatkerScope,
) -> (String, usize, Option<usize>) {
    let mut sql = String::from("WHERE ps.pengajuan_id = $1");
    let mut params: Vec<Box<dyn ToSql + Sync + Send>> = vec![Box::new(Uuid::nil())];
    let built = push_laporan_filters(&mut sql, &mut params, filter, 2, mode, scope);
    // One bound value per placeholder, always — a mismatch here is the bug that
    // makes tokio-postgres fail at bind time rather than at compile time.
    assert_eq!(params.len(), built.next_idx - 1);
    (sql, built.next_idx, built.jenis_pakaian_idx)
}

/// Regression guard for Fase 0.1 — the laporan filter builder must use
/// parameter placeholders ($N) rather than concatenating user values, so
/// payloads like `' OR 1=1 --` cannot escape the SQL string.
///
/// This calls the production builder directly. An earlier version of this test
/// re-implemented the same `if let` chain and carried a note asking future
/// readers to keep the copy in sync; it then certified a builder that silently
/// dropped `satker_id`, because the copy dropped it too.
#[test]
fn filter_uses_parameter_binding_not_concat() {
    let malicious = "' OR 1=1 --";
    let filter = LaporanFilter {
        satker_id: Some(malicious.to_string()),
        jenis_kelamin: Some(malicious.to_string()),
        eselon: Some(malicious.to_string()),
        jenis: Some(malicious.to_string()),
        ..Default::default()
    };

    let (sql, next_idx, _) = build(&filter, JenisPakaianPredicate::Column);

    assert!(
        !sql.contains(malicious),
        "filter value leaked into SQL string: {sql}"
    );
    assert!(!sql.contains("' OR 1=1"));
    assert_eq!(next_idx, 6, "four filters must bind $2..$5");
    for p in ["$2", "$3", "$4", "$5"] {
        assert!(sql.contains(p), "missing placeholder {p} in: {sql}");
    }
}

/// Every filter the API accepts must reach the SQL. `satker_id` is named
/// explicitly because it was the one that did not: the rekap screen query
/// omitted it while the export built from the same `LaporanFilter` applied it,
/// so one selection produced a national table and a single-satker spreadsheet.
#[test]
fn every_filter_field_reaches_the_sql() {
    let filter = LaporanFilter {
        satker_id: Some("0200010".to_string()),
        jenis_pakaian_id: Some(Uuid::from_u128(7)),
        jenis_kelamin: Some("L".to_string()),
        eselon: Some("IV".to_string()),
        jenis: Some("0".to_string()),
        ..Default::default()
    };

    let (sql, _, _) = build(&filter, JenisPakaianPredicate::Column);

    for column in [
        "psp.jenis_kelamin",
        "ps.satker_id",
        "psp.eselon",
        "psp.jenis",
        "pp.jenis_pakaian_id",
    ] {
        assert!(
            sql.contains(column),
            "filter dropped: {column} not in {sql}"
        );
    }
}

/// An empty filter must add nothing at all — the report is national by default,
/// and an accidental `AND` would make every unfiltered report return zero rows.
#[test]
fn empty_filter_adds_no_predicates() {
    let (sql, next_idx, jenis_idx) =
        build(&LaporanFilter::default(), JenisPakaianPredicate::Column);

    assert_eq!(sql, "WHERE ps.pengajuan_id = $1");
    assert_eq!(next_idx, 2);
    assert!(jenis_idx.is_none());
}

/// The daftar queries share one WHERE clause between a COUNT that joins only
/// `psp`/`ps` and a data query that LEFT JOINs the item tables. A `pp.`
/// predicate would be an unknown identifier in the first and would turn the
/// LEFT JOIN inner in the second, so that mode must emit an EXISTS instead —
/// and must not mention `pp.` at all.
#[test]
fn exists_mode_does_not_reference_the_joined_item_alias() {
    let filter = LaporanFilter {
        jenis_pakaian_id: Some(Uuid::from_u128(7)),
        ..Default::default()
    };

    let (sql, _, jenis_idx) = build(&filter, JenisPakaianPredicate::ExistsOnPegawai);

    assert!(sql.contains("EXISTS"), "expected an EXISTS in: {sql}");
    assert!(
        !sql.contains("pp."),
        "EXISTS mode must not reference the outer `pp` alias: {sql}"
    );
    assert!(sql.contains("pux.pegawai_id = psp.id"));
    assert!(sql.contains("ppx.jenis_pakaian_id"));
    assert_eq!(
        jenis_idx,
        Some(2),
        "the daftar data query reuses this placeholder in its LEFT JOIN"
    );
}

/// The placeholder reported back must be the one actually written into the SQL;
/// the daftar data query binds nothing extra for its `LEFT JOIN … pp` ON clause
/// and relies on referencing this exact index a second time.
#[test]
fn reported_jenis_pakaian_placeholder_matches_the_sql() {
    let filter = LaporanFilter {
        jenis_kelamin: Some("P".to_string()),
        satker_id: Some("0200020".to_string()),
        jenis_pakaian_id: Some(Uuid::from_u128(7)),
        ..Default::default()
    };

    let (sql, next_idx, jenis_idx) = build(&filter, JenisPakaianPredicate::ExistsOnPegawai);

    let idx = jenis_idx.expect("filter set jenis_pakaian_id");
    assert_eq!(idx, 4, "two filters precede it");
    assert_eq!(next_idx, 5);
    assert!(
        sql.contains(&format!("ppx.jenis_pakaian_id = ${idx}")),
        "reported placeholder ${idx} is not the one in: {sql}"
    );
}

// ── Scope is part of the filter builder, not an optional extra ────────────

/// The scope binds BEFORE any client-chosen filter, so its placeholder is `$2`
/// and every later filter shifts up by one. Getting this wrong does not fail to
/// compile; it binds the satker code to whichever value happens to sit at that
/// index, and the report quietly answers about the wrong thing.
#[test]
fn scope_binds_first_and_shifts_the_client_filters() {
    let filter = LaporanFilter {
        jenis_kelamin: Some("L".to_string()),
        ..Default::default()
    };
    let (sql, next, _) = build_scoped(
        &filter,
        JenisPakaianPredicate::ExistsOnPegawai,
        &SatkerScope::Satker("02.28".to_string()),
    );
    assert!(sql.contains("AND ps.satker_id = $2"), "sql: {sql}");
    assert!(sql.contains("AND psp.jenis_kelamin = $3"), "sql: {sql}");
    assert_eq!(next, 4);
}

/// A client-supplied `satker_id` narrows; it never widens. Both predicates are
/// present and ANDed, so asking about another satker returns nothing rather
/// than that satker's rows.
#[test]
fn a_client_satker_filter_can_only_narrow() {
    let filter = LaporanFilter {
        satker_id: Some("02.99".to_string()),
        ..Default::default()
    };
    let (sql, _, _) = build_scoped(
        &filter,
        JenisPakaianPredicate::ExistsOnPegawai,
        &SatkerScope::Satker("02.28".to_string()),
    );
    assert_eq!(
        sql.matches("ps.satker_id = $").count(),
        2,
        "both the scope and the client filter must be present: {sql}"
    );
}

#[test]
fn a_denied_scope_matches_no_row() {
    let (sql, next, _) = build_scoped(
        &LaporanFilter::default(),
        JenisPakaianPredicate::ExistsOnPegawai,
        &SatkerScope::Denied,
    );
    assert!(sql.contains("AND FALSE"), "sql: {sql}");
    // FALSE binds nothing, so the next placeholder is unchanged.
    assert_eq!(next, 2);
}

#[test]
fn an_unrestricted_scope_adds_nothing() {
    let (sql, next, _) = build_scoped(
        &LaporanFilter::default(),
        JenisPakaianPredicate::ExistsOnPegawai,
        &SatkerScope::All,
    );
    assert_eq!(sql, "WHERE ps.pengajuan_id = $1");
    assert_eq!(next, 2);
}

#[test]
fn a_wilayah_scope_resolves_through_the_shared_view() {
    let (sql, _, _) = build_scoped(
        &LaporanFilter::default(),
        JenisPakaianPredicate::ExistsOnPegawai,
        &SatkerScope::Wilayah("02.28".to_string()),
    );
    assert!(sql.contains("integrasi.v_satker_wilayah"), "sql: {sql}");
    assert!(!sql.contains("mysimkari_satker"), "sql: {sql}");
}

// ── Eselon: tingkat, bukan kesamaan teks; dan "Non Eselon" ────────────────

/// MySIMKARI menyimpan eselon sebagai tingkat DAN sub-tingkat ("IV/a", "III/b"), dan menyimpan NULL atau
/// kosong untuk yang bukan pejabat struktural. Filter lama membandingkan `psp.eselon = 'IV'`, jadi
/// "Eselon IV" tak pernah cocok dengan "IV/a" (data contoh: 1.740 pegawai "IV/a", 2 "IV"). Yang dibandingkan
/// kini tingkatnya: bagian sebelum "/", tanpa spasi dan tanpa membedakan huruf besar.
#[test]
fn eselon_compares_the_level_before_the_slash_not_the_whole_text() {
    let filter = LaporanFilter {
        eselon: Some("IV".to_string()),
        ..Default::default()
    };
    let (sql, next, _) = build(&filter, JenisPakaianPredicate::Column);
    assert!(
        sql.contains("upper(split_part(btrim(psp.eselon), '/', 1)) = upper($2)"),
        "sql: {sql}"
    );
    assert!(
        !sql.contains("psp.eselon = $"),
        "the whole-text equality is what made IV miss IV/a: {sql}"
    );
    assert_eq!(next, 3, "the level is one bound value");
}

#[test]
fn non_eselon_means_an_empty_or_missing_eselon_and_binds_nothing() {
    let filter = LaporanFilter {
        eselon: Some("non_eselon".to_string()),
        ..Default::default()
    };
    let (sql, next, _) = build(&filter, JenisPakaianPredicate::Column);
    assert!(
        sql.contains("COALESCE(btrim(psp.eselon), '') = ''"),
        "sql: {sql}"
    );
    assert!(
        !sql.contains("non_eselon"),
        "the keyword must not reach the SQL text: {sql}"
    );
    assert_eq!(next, 2, "the keyword is a condition, not a value");
}

#[test]
fn non_eselon_is_recognised_whatever_its_case() {
    let filter = LaporanFilter {
        eselon: Some("NON_ESELON".to_string()),
        ..Default::default()
    };
    let (sql, _, _) = build(&filter, JenisPakaianPredicate::Column);
    assert!(
        sql.contains("COALESCE(btrim(psp.eselon), '') = ''"),
        "sql: {sql}"
    );
}

// ── Wilayah: Kejaksaan Tinggi penaung, lewat view bersama ─────────────────

#[test]
fn a_wilayah_filter_narrows_through_the_shared_view_with_a_bound_code() {
    let filter = LaporanFilter {
        wilayah: Some("0100000".to_string()),
        ..Default::default()
    };
    let (sql, next, _) = build(&filter, JenisPakaianPredicate::Column);
    assert!(sql.contains("integrasi.v_satker_wilayah"), "sql: {sql}");
    assert!(sql.contains("wilayah_code = $2"), "sql: {sql}");
    assert!(!sql.contains("0100000"), "the code must be bound: {sql}");
    assert_eq!(next, 3);
}

/// Placeholder tak bisa diperiksa tipe: wilayah, eselon, dan jenis yang berurutan harus mengikat `$2`, `$3`,
/// `$4`, bukan dua nilai pada indeks yang sama. Bila blok wilayah lupa memajukan indeks, filter sesudahnya
/// mengikat nilainya ke tempat yang salah, dan laporan menjawab pertanyaan lain tanpa galat apa pun.
#[test]
fn the_filters_after_the_wilayah_keep_their_own_placeholders() {
    let filter = LaporanFilter {
        wilayah: Some("10".to_string()),
        eselon: Some("IV".to_string()),
        jenis: Some("0".to_string()),
        ..Default::default()
    };
    let (sql, next, _) = build(&filter, JenisPakaianPredicate::Column);
    assert!(sql.contains("wilayah_code = $2"), "sql: {sql}");
    assert!(sql.contains("= upper($3)"), "sql: {sql}");
    assert!(sql.contains("psp.jenis = $4"), "sql: {sql}");
    assert_eq!(next, 5);
}

#[test]
fn the_pusat_wilayah_is_the_satker_the_view_does_not_place_under_any_kejati() {
    let filter = LaporanFilter {
        wilayah: Some("pusat".to_string()),
        ..Default::default()
    };
    let (sql, next, _) = build(&filter, JenisPakaianPredicate::Column);
    assert!(sql.contains("NOT EXISTS"), "sql: {sql}");
    assert!(sql.contains("integrasi.v_satker_wilayah"), "sql: {sql}");
    assert_eq!(next, 2, "the keyword is a condition, not a value");
}

/// Wilayah dan satker saling mempersempit (AND), dan keduanya mempersempit lingkup pemanggil; tak ada yang
/// bisa memperluas. Memilih satker dari wilayah lain daripada wilayah terpilih menghasilkan nol baris.
#[test]
fn wilayah_and_satker_both_narrow_and_neither_widens_the_scope() {
    let filter = LaporanFilter {
        wilayah: Some("0100000".to_string()),
        satker_id: Some("0200010".to_string()),
        ..Default::default()
    };
    let (sql, next, _) = build_scoped(
        &filter,
        JenisPakaianPredicate::Column,
        &SatkerScope::Satker("02.28".to_string()),
    );
    assert_eq!(sql.matches("ps.satker_id = $").count(), 2, "sql: {sql}");
    assert!(sql.contains("wilayah_code = $4"), "sql: {sql}");
    assert_eq!(next, 5);
}

// ── Predikat tingkat SATKER KERJA: satu helper untuk baris pegawai, daftar satker, dan cakupan ──────────

fn bangun_satker(filter: &LaporanFilter, scope: &SatkerScope) -> (String, usize) {
    let mut sql = String::from("WHERE ps.pengajuan_id = $1");
    let mut params: Vec<Box<dyn ToSql + Sync + Send>> = vec![Box::new(Uuid::nil())];
    push_filter_satker(&mut sql, &mut params, filter, scope);
    (sql, params.len() + 1)
}

/// Daftar satker dan kalimat cakupan di kepala ekspor dulu hanya mengenal lingkup dan `satker_id`, jadi
/// mengekspor satu wilayah dengan "Semua Satker" mencetak satker wilayah lain sebagai kosong dan
/// menghitungnya dalam cakupan (temuan review #1205). Ketiga kueri kini memakai SATU helper ini.
#[test]
fn the_satker_helper_applies_scope_satker_and_wilayah_in_that_order() {
    let filter = LaporanFilter {
        satker_id: Some("0200010".to_string()),
        wilayah: Some("10".to_string()),
        ..Default::default()
    };
    let (sql, next) = bangun_satker(&filter, &SatkerScope::Satker("02.28".to_string()));
    assert!(sql.contains("ps.satker_id = $2"), "scope first: {sql}");
    assert!(sql.contains("ps.satker_id = $3"), "then the satker: {sql}");
    assert!(sql.contains("wilayah_code = $4"), "then the wilayah: {sql}");
    assert_eq!(next, 5);
}

#[test]
fn the_satker_helper_adds_nothing_for_an_empty_filter_and_an_unrestricted_scope() {
    let (sql, next) = bangun_satker(&LaporanFilter::default(), &SatkerScope::All);
    assert_eq!(sql, "WHERE ps.pengajuan_id = $1");
    assert_eq!(next, 2);
}

/// Daftar satker dan cakupan tak membaca baris pegawai (`psp`) dan item pakaian (`pp`), jadi satu
/// predikat tingkat pegawai di helper ini akan menjadi pengenal tak dikenal di kueri-kueri itu, atau
/// menyaring satker yang belum punya pegawai.
#[test]
fn the_satker_helper_never_mentions_an_employee_level_column() {
    let filter = LaporanFilter {
        satker_id: Some("0200010".to_string()),
        wilayah: Some("pusat".to_string()),
        jenis_kelamin: Some("L".to_string()),
        eselon: Some("IV".to_string()),
        jenis: Some("0".to_string()),
        jenis_pakaian_id: Some(Uuid::from_u128(7)),
        ..Default::default()
    };
    let (sql, _) = bangun_satker(&filter, &SatkerScope::All);
    for kolom in ["psp.", "pp.", "pux.", "eselon", "jenis_kelamin"] {
        assert!(!sql.contains(kolom), "{kolom} in {sql}");
    }
    assert!(
        sql.contains("ps.satker_id = $2") && sql.contains("NOT EXISTS"),
        "{sql}"
    );
}

#[test]
fn the_employee_filters_are_the_satker_helper_plus_the_employee_predicates() {
    let filter = LaporanFilter {
        satker_id: Some("0200010".to_string()),
        wilayah: Some("10".to_string()),
        eselon: Some("IV".to_string()),
        ..Default::default()
    };
    let (sql_pegawai, _, _) = build(&filter, JenisPakaianPredicate::Column);
    let (sql_satker, _) = bangun_satker(&filter, &SatkerScope::All);
    let tambahan = sql_pegawai.strip_prefix(sql_satker.as_str());
    assert!(
        tambahan.is_some_and(|t| t.contains("upper(split_part")),
        "the employee query must START with exactly the satker predicates: {sql_pegawai}"
    );
}

// ── Nama yang boleh kosong ─────────────────────────────────────────────────────────────────────────────

/// `wilayah_nama` dan `nama_satker` boleh NULL (MySIMKARI mengirim satker tanpa nama dan view menurunkan
/// nama wilayah dari baris Kejati itu). Membacanya sebagai `String` membuat proses MATI (profil rilis
/// `panic = "abort"`), tepat pada ekspor wilayah yang pilihannya dibuat berlabel kode di layar.
#[test]
fn a_missing_or_blank_name_falls_back_to_the_code() {
    assert_eq!(nama_atau_kode(None, "10"), "10");
    assert_eq!(nama_atau_kode(Some(String::new()), "10"), "10");
    assert_eq!(nama_atau_kode(Some("   ".to_string()), "10"), "10");
    assert_eq!(
        nama_atau_kode(Some(" KEJATI JAWA BARAT ".to_string()), "10"),
        "KEJATI JAWA BARAT"
    );
}
