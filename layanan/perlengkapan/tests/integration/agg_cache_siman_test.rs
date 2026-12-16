//! The aggregate cache over `integrasi.siman_aset` (`shared::agg_cache`, migration integrasi 016).
//!
//! The harness stubs integrasi's tables, so migration 016 is applied here by hand. What has to hold:
//!   * the cache is really used: a change the version cannot see (the trigger switched off) is NOT reflected;
//!   * the version does see a change that commits: the same call then returns the new numbers;
//!   * a write still in an open transaction changes nothing for readers, and appears when it commits;
//!   * scopes never share a value;
//!   * without migration 016 the cache steps aside and every call reads the data.

use crate::common::{setup_test_db, teardown_test_db};
use deadpool_postgres::Pool;
use layanan_perlengkapan::bank_aset::AsetScope;
use layanan_perlengkapan::bank_aset::repository::{AsetFilter, BankAsetRepository, ListFilter};
use layanan_perlengkapan::dashboard::repository::fetch_gap_analysis;
use layanan_perlengkapan::shared::agg_cache;
use layanan_perlengkapan::shared::satker_scope::SatkerScope;
use std::time::{Duration, Instant};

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

// ── no request may hold a pool slot while it waits for a second one ────────────────────────────────────────────

/// A pool of ONE connection to the test database: a request that checks out a second connection while it holds the
/// first can only wait (here for its 5 s checkout timeout), so a nested checkout shows up as time, deterministically.
fn one_slot_pool(db_name: &str) -> Pool {
    let base: tokio_postgres::Config = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://simpel:simpel@localhost:5432/postgres".to_string())
        .parse()
        .expect("DATABASE_URL");
    let host = match base.get_hosts().first() {
        Some(tokio_postgres::config::Host::Tcp(h)) => h.clone(),
        _ => "localhost".to_string(),
    };
    let port = base.get_ports().first().copied().unwrap_or(5432);
    let url = format!(
        "postgres://{}:simpel@{host}:{port}/{db_name}",
        base.get_user().unwrap_or("simpel")
    );
    lib_backend::db::create_postgres_pool(
        lib_backend::db::DbConfig::new(url)
            .with_max_size(1)
            .with_connection_timeout(Duration::from_secs(5)),
    )
    .expect("one-slot pool")
}

/// Far under the 2 s the version read is allowed to wait, so a request that had to wait for its own second slot
/// (and then fell back to an uncached read) cannot pass.
const FAST: Duration = Duration::from_millis(1500);

async fn first_page(
    repo: &BankAsetRepository,
) -> layanan_perlengkapan::shared::error::AppResult<(
    Vec<layanan_perlengkapan::bank_aset::models::BankAsetItem>,
    i64,
)> {
    repo.list(
        ListFilter {
            page: 1,
            per_page: 10,
            sort: None,
            f: AsetFilter::default(),
        },
        &AsetScope::All,
    )
    .await
}

#[tokio::test]
async fn the_asset_list_needs_one_connection_at_a_time() {
    let (db, name) = setup_test_db().await;
    apply_migration_016(&db).await;
    insert_asset(&db, "SATKER-A").await;
    let base = rows(&db).await;
    let repo = BankAsetRepository::new(one_slot_pool(&name));

    let started = Instant::now();
    let (_, count) = first_page(&repo).await.expect("list on a one-slot pool");
    assert_eq!(count, base);
    assert!(
        started.elapsed() < FAST,
        "a miss took {:?}: the list held a slot while it asked for another",
        started.elapsed()
    );

    // the second call is a hit: the version is read, nothing is held, and the stored count is served
    let client = db.pool().get().await.unwrap();
    client
        .batch_execute("ALTER TABLE integrasi.siman_aset DISABLE TRIGGER versi_siman_aset")
        .await
        .unwrap();
    insert_asset(&db, "SATKER-A").await;
    let started = Instant::now();
    let (_, cached) = first_page(&repo)
        .await
        .expect("list on a one-slot pool, cached");
    assert_eq!(
        cached, base,
        "the count came from the cache, so the version was read on a one-slot pool"
    );
    assert!(
        started.elapsed() < FAST,
        "a hit took {:?}",
        started.elapsed()
    );
    teardown_test_db(&name).await;
}

#[tokio::test]
async fn the_gap_analysis_gives_back_its_connection_before_it_asks_for_the_siman_side() {
    let (db, name) = setup_test_db().await;
    apply_migration_016(&db).await;
    insert_asset(&db, "SATKER-A").await;
    let pool = one_slot_pool(&name);

    for round in ["miss", "hit"] {
        let started = Instant::now();
        fetch_gap_analysis(&pool, 10, &SatkerScope::All, &AsetScope::All)
            .await
            .unwrap_or_else(|e| panic!("gap analysis ({round}) on a one-slot pool: {e:?}"));
        assert!(
            started.elapsed() < FAST,
            "{round} took {:?}: it held its slot while the SIMAN side asked for another",
            started.elapsed()
        );
    }
    teardown_test_db(&name).await;
}

#[tokio::test]
async fn the_dashboard_figures_need_one_connection_at_a_time() {
    let (db, name) = setup_test_db().await;
    apply_migration_016(&db).await;
    insert_asset(&db, "SATKER-A").await;
    let repo = BankAsetRepository::new(one_slot_pool(&name));
    for round in ["miss", "hit"] {
        let started = Instant::now();
        repo.dashboard(&AsetFilter::default(), &AsetScope::All)
            .await
            .expect("dashboard");
        repo.sebaran(&AsetScope::All).await.expect("sebaran");
        assert!(
            started.elapsed() < FAST,
            "{round} took {:?}",
            started.elapsed()
        );
    }
    teardown_test_db(&name).await;
}
