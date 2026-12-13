//! Satu satker MySIMKARI boleh memegang banyak kode keuangan SIMAN (migrasi 010), dan pemetaan manual
//! 011 mengisinya tanpa menimpa koreksi yang sudah ada.
//!
//! MySIMKARI hanya punya satu satker pusat (`00` KEJAKSAAN AGUNG); SIMAN memecahnya per unit, jadi
//! satker itu harus bisa menampung banyak kode. Tabel lama berkunci utama `kode_satker`, sehingga
//! baris kedua untuk satker yang sama ditolak. Tes ini memakai `integrasi-migrate` yang sungguhan,
//! dua kali, karena runner menerapkan SEMUA migrasi di SETIAP invokasi (database produksi tak
//! pernah kosong, dan lintasan pertama selalu yang berhasil).
//!
//! `DATABASE_URL` WAJIB ada; tes yang melewati dirinya sendiri tidak berarti apa-apa.

use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use tokio_postgres::{Client, NoTls};

fn admin_url() -> String {
    std::env::var("DATABASE_URL").expect(
        "DATABASE_URL must point at a Postgres for this test \
         (locally: postgres://simpel:simpel@localhost:5456/postgres)",
    )
}

fn url_for(admin: &str, database: &str) -> String {
    let (base, tail) = admin
        .rsplit_once('/')
        .expect("DATABASE_URL must look like postgres://user:pass@host:port/database");
    let query = tail
        .split_once('?')
        .map(|(_, q)| format!("?{q}"))
        .unwrap_or_default();
    format!("{base}/{database}{query}")
}

struct Db {
    admin: String,
    database: String,
    url: String,
    client: Client,
}

impl Drop for Db {
    fn drop(&mut self) {
        let (admin, database) = (self.admin.clone(), self.database.clone());
        let _ = std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async {
                if let Ok((client, connection)) = tokio_postgres::connect(&admin, NoTls).await {
                    tokio::spawn(connection);
                    let _ = client
                        .batch_execute(&format!("DROP DATABASE IF EXISTS {database} WITH (FORCE)"))
                        .await;
                }
            });
        })
        .join();
    }
}

fn migrate(url: &str) {
    let out = Command::new(env!("CARGO_BIN_EXE_integrasi-migrate"))
        .env_clear()
        .env("DATABASE_URL", url)
        .output()
        .expect("integrasi-migrate must start");
    assert!(
        out.status.success(),
        "integrasi-migrate failed:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

impl Db {
    async fn new() -> Self {
        static SEQ: AtomicU32 = AtomicU32::new(0);
        let admin = admin_url();
        let database = format!(
            "integrasi_peta_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::SeqCst)
        );
        let (client, connection) = tokio_postgres::connect(&admin, NoTls)
            .await
            .expect("connect to DATABASE_URL");
        tokio::spawn(connection);
        client
            .batch_execute(&format!("CREATE DATABASE {database}"))
            .await
            .expect("CREATE DATABASE");
        let url = url_for(&admin, &database);
        migrate(&url);
        let (client, connection) = tokio_postgres::connect(&url, NoTls)
            .await
            .expect("connect to the test database");
        tokio::spawn(connection);
        Db {
            admin,
            database,
            url,
            client,
        }
    }

    async fn count(&self, sql: &str) -> i64 {
        self.client.query_one(sql, &[]).await.unwrap().get(0)
    }
}

/// Dua satker: pusat (`00`, tak boleh dipetakan oleh 011) dan Kejari Halmahera Utara (Tobelo).
async fn seed_satker(db: &Db) {
    db.client
        .batch_execute(
            "INSERT INTO integrasi.mysimkari_satker (api_id, kode_satker, nama_satker, tipe_satker)
             VALUES ('uji-00', '00', 'KEJAKSAAN AGUNG', 'Kejaksaan Agung'),
                    ('uji-2704', '27.04', 'KEJAKSAAN NEGERI HALMAHERA UTARA', 'Kejaksaan Negeri')",
        )
        .await
        .unwrap();
}

const TOBELO: &str = "006012800008601000KD";

#[tokio::test]
async fn one_satker_can_hold_many_finance_codes_but_a_code_belongs_to_one_satker() {
    let db = Db::new().await;
    db.client
        .batch_execute(
            "INSERT INTO integrasi.satker_code_map (kode_satker, kdsatker_keu, nama_satker)
             VALUES ('00', '006010199005016000KP', 'JAM Pembinaan'),
                    ('00', '006010199666405000KP', 'Badiklat')",
        )
        .await
        .expect("a second code for the same satker must be accepted");

    let err = db
        .client
        .batch_execute(
            "INSERT INTO integrasi.satker_code_map (kode_satker, kdsatker_keu, nama_satker)
             VALUES ('27.04', '006010199005016000KP', 'dobel')",
        )
        .await
        .expect_err("one finance code must never belong to two satkers");
    assert_eq!(
        err.code().map(|c| c.code()),
        Some("23505"),
        "the rejection must come from the unique key on kdsatker_keu: {err}"
    );

    let via_view = db
        .count("SELECT count(*) FROM integrasi.v_satker_code_map WHERE kode_satker = '00'")
        .await;
    assert_eq!(
        via_view, 2,
        "the resolved view must carry both codes for the satker"
    );
}

#[tokio::test]
async fn the_manual_mapping_fills_what_exists_and_skips_what_does_not() {
    let db = Db::new().await;
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.satker_code_map")
            .await,
        0,
        "with no MySIMKARI satker at all, no dangling reference may be written"
    );

    seed_satker(&db).await;
    migrate(&db.url);

    // Hanya Tobelo (satker daerah) yang diisi. Unit pusat dan RS sengaja TIDAK dipetakan ke `00`:
    // itu membuka aset semua unit pusat bagi 5.578 pegawai Kejaksaan Agung sekaligus.
    // (Migrasi 012 memetakan tiga RS sendiri begitu `00` ada; itu bukan bagian dari 011.)
    assert_eq!(
        db.count(
            "SELECT count(*) FROM integrasi.satker_code_map \
             WHERE notes IS DISTINCT FROM 'satker turunan'"
        )
        .await,
        1
    );
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.satker_code_map WHERE kode_satker = '00'")
            .await,
        0,
        "the one central satker must not swallow every central unit's assets"
    );
    let tobelo: String = db
        .client
        .query_one(
            "SELECT kode_satker FROM integrasi.v_satker_code_map WHERE kdsatker_keu = $1",
            &[&TOBELO],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        tobelo, "27.04",
        "Tobelo is the Kejaksaan Negeri Halmahera Utara"
    );
}

#[tokio::test]
async fn running_the_migrations_again_neither_fails_nor_overwrites_a_manual_correction() {
    let db = Db::new().await;
    seed_satker(&db).await;
    migrate(&db.url);
    let before = db
        .count("SELECT count(*) FROM integrasi.satker_code_map")
        .await;

    // Seorang operator membetulkan satu pasangan; migrasi berikutnya tidak boleh membatalkannya.
    db.client
        .execute(
            "UPDATE integrasi.satker_code_map SET kode_satker = '00', verified = TRUE WHERE kdsatker_keu = $1",
            &[&TOBELO],
        )
        .await
        .unwrap();
    migrate(&db.url);
    migrate(&db.url);

    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.satker_code_map")
            .await,
        before,
        "a re-run must not add rows"
    );
    let kept: String = db
        .client
        .query_one(
            "SELECT kode_satker FROM integrasi.satker_code_map WHERE kdsatker_keu = $1",
            &[&TOBELO],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        kept, "00",
        "a manual correction survives every later deploy"
    );
}
