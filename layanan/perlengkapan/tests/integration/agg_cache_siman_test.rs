//! The aggregate cache over `integrasi.siman_aset` (`shared::agg_cache`, migration integrasi 016).
//!
//! The harness stubs integrasi's tables, so migration 016 is applied here by hand. What has to hold:
//!   * the cache is really used: a change the version cannot see (the trigger switched off) is NOT reflected;
//!   * the version does see a change that commits: the same call then returns the new numbers;
//!   * a write still in an open transaction changes nothing for readers, and appears when it commits;
//!   * scopes never share a value;
//!   * without migration 016 the cache steps aside and every call reads the data.

use crate::common::{setup_test_db, teardown_test_db};
use layanan_perlengkapan::bank_aset::AsetScope;
use layanan_perlengkapan::bank_aset::repository::{AsetFilter, BankAsetRepository};
use layanan_perlengkapan::shared::agg_cache;

const MIGRATION_016: &str =
    include_str!("../../../integrasi/migrations/016_data_besar_indeks_dan_versi.sql");

async fn apply_migration_016(db: &layanan_perlengkapan::shared::db::Database) {
    let client = db.pool().get().await.unwrap();
    // 016 puts a trigger on every table its aggregates read; the harness stubs only some of them.
    client
        .batch_execute(
            "CREATE TABLE IF NOT EXISTS integrasi.satker_turunan (id BIGSERIAL PRIMARY KEY);
             CREATE TABLE IF NOT EXISTS integrasi.satker_code_map (kode_satker TEXT, kdsatker_keu TEXT);
             SET search_path TO integrasi, public;",
        )
        .await
        .unwrap();
    client
        .batch_execute(MIGRATION_016)
        .await
        .expect("migration 016 applies");
}

async fn insert_asset(db: &layanan_perlengkapan::shared::db::Database, satker: &str) {
    let client = db.pool().get().await.unwrap();
    client
        .execute(
            "INSERT INTO integrasi.siman_aset (jenis_aset, nama_satker, kdsatker_keu, ur_kondisi, rph_aset)
             VALUES ('PERALATAN', $1, $1, 'BAIK', '1000')",
            &[&satker],
        )
        .await
        .unwrap();
}

/// The rows really in the table, counted directly (never through the cache). The harness seeds some of its own.
async fn rows(db: &layanan_perlengkapan::shared::db::Database) -> i64 {
    let client = db.pool().get().await.unwrap();
    client
        .query_one("SELECT COUNT(*) FROM integrasi.siman_aset", &[])
        .await
        .unwrap()
        .get(0)
}

async fn total(db: &layanan_perlengkapan::shared::db::Database, scope: &AsetScope) -> i64 {
    BankAsetRepository::new(db.pool().clone())
        .dashboard(&AsetFilter::default(), scope)
        .await
        .expect("dashboard")
        .total_aset
}

#[tokio::test]
async fn the_version_is_readable_once_migration_016_is_applied_and_not_before() {
    let (db, name) = setup_test_db().await;
    assert!(
        agg_cache::data_version(db.pool()).await.is_none(),
        "no data_versi, no version"
    );
    apply_migration_016(&db).await;
    let v = agg_cache::data_version(db.pool()).await;
    assert!(v.is_some(), "readable after 016");
    insert_asset(&db, "SATKER-A").await;
    let w = agg_cache::data_version(db.pool()).await;
    assert_ne!(
        v, w,
        "a committed write to siman_aset moves the version: {v:?} -> {w:?}"
    );
    teardown_test_db(&name).await;
}

#[tokio::test]
async fn a_cached_aggregate_is_served_until_the_data_changes() {
    let (db, name) = setup_test_db().await;
    apply_migration_016(&db).await;
    insert_asset(&db, "SATKER-A").await;
    let base = rows(&db).await;
    assert_eq!(total(&db, &AsetScope::All).await, base);

    // a change the version cannot see (the trigger is off): the stored value is served, so the cache is in use
    let client = db.pool().get().await.unwrap();
    client
        .batch_execute("ALTER TABLE integrasi.siman_aset DISABLE TRIGGER versi_siman_aset")
        .await
        .unwrap();
    insert_asset(&db, "SATKER-A").await;
    assert_eq!(rows(&db).await, base + 1);
    assert_eq!(
        total(&db, &AsetScope::All).await,
        base,
        "served from the cache"
    );
    client
        .batch_execute("ALTER TABLE integrasi.siman_aset ENABLE TRIGGER versi_siman_aset")
        .await
        .unwrap();
    assert_eq!(
        total(&db, &AsetScope::All).await,
        base,
        "enabling the trigger changes no data and no version"
    );

    // a change the version sees: the next call is computed again, and counts both rows
    insert_asset(&db, "SATKER-A").await;
    assert_eq!(
        total(&db, &AsetScope::All).await,
        base + 2,
        "a committed write invalidates the stored value"
    );
    teardown_test_db(&name).await;
}

#[tokio::test]
async fn a_write_in_an_open_transaction_is_invisible_until_it_commits() {
    let (db, name) = setup_test_db().await;
    apply_migration_016(&db).await;
    insert_asset(&db, "SATKER-A").await;
    let base = rows(&db).await;
    assert_eq!(total(&db, &AsetScope::All).await, base);

    let mut writer = db.pool().get().await.unwrap();
    let tx = writer.transaction().await.unwrap();
    tx.execute(
        "INSERT INTO integrasi.siman_aset (jenis_aset, nama_satker, kdsatker_keu) VALUES ('PERALATAN', 'SATKER-B', 'SATKER-B')",
        &[],
    )
    .await
    .unwrap();
    // the counter moves with the writer's transaction, not before: a reader now sees neither the row nor a new version
    assert_eq!(
        total(&db, &AsetScope::All).await,
        base,
        "an uncommitted row is not counted, and not stored as if it were"
    );
    tx.commit().await.unwrap();
    assert_eq!(
        total(&db, &AsetScope::All).await,
        base + 1,
        "after the commit the same call sees it"
    );
    teardown_test_db(&name).await;
}

#[tokio::test]
async fn scopes_never_share_a_stored_value() {
    let (db, name) = setup_test_db().await;
    apply_migration_016(&db).await;
    insert_asset(&db, "SATKER-A").await;
    insert_asset(&db, "SATKER-B").await;
    let base = rows(&db).await;
    // the unrestricted scope and a region that holds nothing: the second never receives the first's numbers
    assert_eq!(total(&db, &AsetScope::All).await, base);
    assert_eq!(
        total(&db, &AsetScope::WilayahKode("0000".to_string())).await,
        0
    );
    assert_eq!(total(&db, &AsetScope::All).await, base);
    teardown_test_db(&name).await;
}

#[tokio::test]
async fn without_migration_016_every_call_reads_the_data() {
    let (db, name) = setup_test_db().await;
    insert_asset(&db, "SATKER-A").await;
    let base = rows(&db).await;
    assert_eq!(total(&db, &AsetScope::All).await, base);
    insert_asset(&db, "SATKER-A").await;
    assert_eq!(
        total(&db, &AsetScope::All).await,
        base + 1,
        "no version to compare: nothing is stored"
    );
    teardown_test_db(&name).await;
}
