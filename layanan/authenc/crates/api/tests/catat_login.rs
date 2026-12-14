//! `authenc.users.last_login_at` dan `login_count` dicatat saat login selesai.
//!
//! Sebelumnya tak pernah ditulis (0 baris terisi di produksi), sehingga "siapa yang pernah masuk" harus
//! ditebak dari log audit. Laporan akhir peran sementara (24 Des) dan penguncian akun bergantung padanya.
//!
//! Dijalankan terhadap authenc-migrate yang sungguhan. `DATABASE_URL` WAJIB ada; tes yang
//! melewati dirinya sendiri tidak berarti apa-apa.

use authenc_storage::Database;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

fn admin_url() -> String {
    std::env::var("DATABASE_URL").expect(
        "DATABASE_URL must point at a Postgres for this test \
         (locally: postgres://simpel:simpel@localhost:5456/postgres)",
    )
}

fn url_for(admin: &str, database: &str) -> String {
    let (base, tail) = admin.rsplit_once('/').expect("postgres://…/database");
    let query = tail
        .split_once('?')
        .map(|(_, q)| format!("?{q}"))
        .unwrap_or_default();
    format!("{base}/{database}{query}")
}

struct Uji {
    admin: String,
    database: String,
    db: Database,
}

impl Drop for Uji {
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
                if let Ok(db) = Database::new(&admin, 1).await
                    && let Ok(c) = db.get_connection().await
                {
                    let _ = c
                        .batch_execute(&format!("DROP DATABASE IF EXISTS {database} WITH (FORCE)"))
                        .await;
                }
            });
        })
        .join();
    }
}

impl Uji {
    async fn baru() -> Self {
        static SEQ: AtomicU32 = AtomicU32::new(0);
        let admin = admin_url();
        let database = format!(
            "authenc_login_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::SeqCst)
        );
        let pangkal = Database::new(&admin, 1).await.expect("connect");
        pangkal
            .get_connection()
            .await
            .unwrap()
            .batch_execute(&format!("CREATE DATABASE {database}"))
            .await
            .expect("CREATE DATABASE");
        let url = url_for(&admin, &database);
        // authenc-migrate reads `migrations/` from the working directory (or /app/migrations).
        let out = Command::new(env!("CARGO_BIN_EXE_authenc-migrate"))
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
            .env_clear()
            .env("DATABASE_URL", &url)
            .output()
            .expect("authenc-migrate must start");
        assert!(
            out.status.success(),
            "authenc-migrate failed:\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let db = Database::new(&url, 2).await.expect("connect to test db");
        Uji {
            admin,
            database,
            db,
        }
    }

    async fn sql(&self, sql: &str) {
        self.db
            .get_connection()
            .await
            .unwrap()
            .batch_execute(sql)
            .await
            .unwrap_or_else(|e| {
                panic!(
                    "{sql}\n{:?}",
                    e.as_db_error().map(|d| format!(
                        "{} / {}",
                        d.message(),
                        d.detail().unwrap_or("")
                    ))
                )
            });
    }

    async fn teks(&self, sql: &str) -> String {
        let c = self.db.get_connection().await.unwrap();
        let rows = c.query(sql, &[]).await.unwrap();
        rows.iter()
            .map(|r| r.get::<_, String>(0))
            .collect::<Vec<_>>()
            .join(",")
    }
}

impl Uji {
    async fn akun(&self, nip: &str, terkunci: bool) {
        self.sql(&format!(
            "INSERT INTO authenc.users (id, username, email, password_hash, email_verified, enabled, federated, \
               nip, nama, require_password_change, password_changed_at, realm_id, account_locked, account_locked_until) \
             VALUES (gen_random_uuid(), '{nip}', '{nip}@uji.invalid', 'x', true, true, false, '{nip}', '{nip}', \
               false, now(), '00000000-0000-0000-0000-000000000000', {terkunci}, \
               CASE WHEN {terkunci} THEN now() + interval '1 day' ELSE NULL END)"
        ))
        .await;
    }

    async fn id(&self, nip: &str) -> uuid::Uuid {
        let c = self.db.get_connection().await.unwrap();
        c.query_one("SELECT id FROM authenc.users WHERE username = $1", &[&nip])
            .await
            .unwrap()
            .get(0)
    }

    async fn baris(&self, nip: &str) -> String {
        self.teks(&format!(
            "SELECT login_count::text || '|' || (last_login_at IS NOT NULL)::text || '|' || account_locked::text || '|' \
                    || (account_locked_until IS NOT NULL)::text \
               FROM authenc.users WHERE username = '{nip}'"
        ))
        .await
    }
}

#[tokio::test]
async fn each_completed_login_is_counted_and_stamped() {
    let u = Uji::baru().await;
    u.akun("199001012020011001", false).await;
    u.akun("199001012020011002", false).await;
    assert_eq!(
        u.baris("199001012020011001").await,
        "0|false|false|false",
        "belum pernah masuk"
    );

    let id = u.id("199001012020011001").await;
    authenc_storage::operations::users::record_login(&u.db, id)
        .await
        .unwrap();
    assert_eq!(u.baris("199001012020011001").await, "1|true|false|false");
    authenc_storage::operations::users::record_login(&u.db, id)
        .await
        .unwrap();
    assert_eq!(u.baris("199001012020011001").await, "2|true|false|false");

    // Pengguna lain tak ikut tersentuh.
    assert_eq!(u.baris("199001012020011002").await, "0|false|false|false");
}

#[tokio::test]
async fn recording_a_login_does_not_undo_a_lock() {
    // Kunci yang dipasang antara langkah sandi dan faktor kedua (admin, atau kebijakan sandi awal 7 hari)
    // tidak boleh dibuka oleh pencatatan login itu sendiri.
    let u = Uji::baru().await;
    u.akun("199001012020011003", true).await;
    let id = u.id("199001012020011003").await;
    authenc_storage::operations::users::record_login(&u.db, id)
        .await
        .unwrap();
    assert_eq!(
        u.baris("199001012020011003").await,
        "1|true|true|true",
        "tetap terkunci"
    );
}
