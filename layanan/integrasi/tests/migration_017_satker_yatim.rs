//! Migrasi 017 menghapus `0100000` hanya bila benar-benar yatim. Sebuah pilihan satker
//! kampanye saja sudah cukup menahannya: kampanye menyimpan pilihannya sebagai teks tanpa
//! kunci asing, dan baris workflow bisa tak pernah dibuat (disaring angkatan/gender), jadi
//! pilihan itulah satu-satunya rujukan.
//!
//! `DATABASE_URL` WAJIB ada; tes yang melewati dirinya sendiri tak membuktikan apa pun.

use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use tokio_postgres::{Client, NoTls};

const KODE: &str = "0100000";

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
            "integrasi_yatim_{}_{}",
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

    async fn ada(&self) -> bool {
        self.client
            .query_one(
                "SELECT EXISTS (SELECT 1 FROM integrasi.mysimkari_satker WHERE kode_satker = $1)",
                &[&KODE],
            )
            .await
            .unwrap()
            .get(0)
    }

    async fn seed_0100000(&self) {
        self.client
            .batch_execute(&format!(
                "INSERT INTO integrasi.mysimkari_satker
                     (api_id, kode_satker, nama_satker, tipe_satker)
                 VALUES ('uji-0100000', '{KODE}', 'KEJAKSAAN AGUNG REPUBLIK INDONESIA', 'Kejaksaan Agung')"
            ))
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn an_orphan_0100000_is_deleted() {
    let db = Db::new().await;
    db.seed_0100000().await;
    assert!(
        db.ada().await,
        "baris harus ada sebelum migrasi dijalankan ulang"
    );

    migrate(&db.url);
    assert!(
        !db.ada().await,
        "tanpa rujukan apa pun, sisa tarikan 0100000 dihapus"
    );
}

#[tokio::test]
async fn a_campaign_selection_alone_keeps_0100000() {
    let db = Db::new().await;
    db.seed_0100000().await;
    // Perlengkapan memiliki tabel ini. Migrasi hanya memeriksanya bila ada, jadi tes ini
    // membuat bentuk minimalnya persis di skema yang dibaca migrasi.
    db.client
        .batch_execute(
            "CREATE SCHEMA IF NOT EXISTS perlengkapan;
             CREATE TABLE perlengkapan.pengajuan_pakaian_dinas_satker_terpilih (
                 pengajuan_id uuid NOT NULL,
                 satker_id character varying(20) NOT NULL,
                 PRIMARY KEY (pengajuan_id, satker_id)
             );
             INSERT INTO perlengkapan.pengajuan_pakaian_dinas_satker_terpilih
                 (pengajuan_id, satker_id)
             VALUES (gen_random_uuid(), '0100000');",
        )
        .await
        .unwrap();

    migrate(&db.url);
    assert!(
        db.ada().await,
        "satu pilihan satker kampanye menahan penghapusan"
    );
}
