//! Mengubah masa berlaku peran yang sudah ada tidak boleh memulihkan awal yang basi dari layar.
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
            "authenc_peran_{}_{}",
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
}

use authenc_iam_api::handlers::roles::apply_expiry_only;
use chrono::{Duration, Utc};
use uuid::Uuid;

impl Uji {
    async fn sql(&self, sql: &str) {
        self.db
            .get_connection()
            .await
            .unwrap()
            .batch_execute(sql)
            .await
            .unwrap_or_else(|e| panic!("{sql}\n{e:?}"));
    }

    async fn teks(&self, sql: &str) -> String {
        let c = self.db.get_connection().await.unwrap();
        let rows = c.query(sql, &[]).await.unwrap();
        rows.iter()
            .map(|r| r.get::<_, String>(0))
            .collect::<Vec<_>>()
            .join(",")
    }

    async fn akun_dan_peran(&self) -> (Uuid, Uuid) {
        let user = Uuid::new_v4();
        self.sql(&format!(
            "INSERT INTO authenc.users (id, username, email, password_hash, email_verified, enabled, federated, \
               require_password_change, password_changed_at, realm_id) \
             VALUES ('{user}', 'u_{user}', '{user}@uji.invalid', 'x', true, true, false, false, now(), \
               '00000000-0000-0000-0000-000000000000')"
        ))
        .await;
        let peran: Uuid = self
            .teks("SELECT id::text FROM authenc.roles WHERE name = 'operator_satker' AND deleted_at IS NULL")
            .await
            .parse()
            .unwrap();
        (user, peran)
    }

    /// Jalankan `apply_expiry_only` dalam transaksinya sendiri dan commit bila berhasil.
    async fn ubah_batas(
        &self,
        user: Uuid,
        peran: Uuid,
        batas: Option<chrono::DateTime<Utc>>,
    ) -> Result<authenc_iam_api::handlers::roles::ExpiryEdit, authenc_types::AuthencError> {
        let mut c = self.db.get_connection().await.unwrap();
        let tx = c.transaction().await.unwrap();
        let hasil = apply_expiry_only(&tx, user, peran, batas, Utc::now()).await?;
        tx.commit().await.unwrap();
        Ok(hasil)
    }
}

/// Tab A menampilkan peran terjadwal mulai +5 hari. Di tab B admin lain mencabutnya dan menetapkan peran itu
/// sekarang juga. Menyimpan masa berlaku dari tab A tak boleh mengembalikan awal +5 hari: pengguna kehilangan
/// peran sampai tanggal itu pada masuk berikutnya.
#[tokio::test]
async fn an_expiry_edit_keeps_the_start_the_database_has_now_not_the_one_the_screen_showed() {
    let u = Uji::baru().await;
    let (user, peran) = u.akun_dan_peran().await;
    u.sql(&format!(
        "INSERT INTO authenc.user_roles (user_id, role_id, valid_from, valid_until) \
         VALUES ('{user}', '{peran}', now() + interval '5 days', now() + interval '30 days')"
    ))
    .await;
    // Tab B.
    u.sql(&format!(
        "DELETE FROM authenc.user_roles WHERE user_id = '{user}' AND role_id = '{peran}';
         INSERT INTO authenc.user_roles (user_id, role_id, valid_from, valid_until) \
         VALUES ('{user}', '{peran}', NULL, NULL)"
    ))
    .await;
    // Tab A menyimpan masa berlaku baru.
    let batas = Utc::now() + Duration::days(40);
    let hasil = u.ubah_batas(user, peran, Some(batas)).await.unwrap();
    assert_eq!(
        hasil.valid_from, None,
        "awal yang dipakai = milik basis data"
    );
    assert_eq!(hasil.rows_changed, 1);
    let aktif = u
        .teks(&format!(
            "SELECT (valid_from IS NULL)::text || ',' || authenc.role_grant_active(valid_from, valid_until)::text \
               FROM authenc.user_roles WHERE user_id = '{user}' AND role_id = '{peran}'"
        ))
        .await;
    assert_eq!(
        aktif, "true,true",
        "peran tetap aktif sekarang, awalnya tak dipulihkan"
    );
}

/// Peran yang sudah dicabut admin lain: sunting masa berlaku ditolak (404), tidak membuat peran baru.
#[tokio::test]
async fn an_expiry_edit_of_a_revoked_grant_is_refused_and_inserts_nothing() {
    let u = Uji::baru().await;
    let (user, peran) = u.akun_dan_peran().await;
    let galat = u
        .ubah_batas(user, peran, Some(Utc::now() + Duration::days(10)))
        .await
        .expect_err("peran tak ada");
    assert!(
        galat.to_string().to_lowercase().contains("not found")
            || galat.to_string().to_lowercase().contains("role grant"),
        "{galat}"
    );
    let jumlah = u
        .teks(&format!(
            "SELECT count(*)::text FROM authenc.user_roles WHERE user_id = '{user}'"
        ))
        .await;
    assert_eq!(jumlah, "0", "tak ada baris yang dibuat");
}

/// Masa berlaku baru divalidasi terhadap awal yang TERSIMPAN: berakhir sebelum awalnya ditolak, dan tak ada
/// yang berubah; menghapus batas (permanen) mempertahankan awal terjadwal.
#[tokio::test]
async fn the_new_expiry_is_validated_against_the_stored_start_and_clearing_it_keeps_the_start() {
    let u = Uji::baru().await;
    let (user, peran) = u.akun_dan_peran().await;
    u.sql(&format!(
        "INSERT INTO authenc.user_roles (user_id, role_id, valid_from, valid_until) \
         VALUES ('{user}', '{peran}', now() + interval '10 days', now() + interval '20 days')"
    ))
    .await;
    let galat = u
        .ubah_batas(user, peran, Some(Utc::now() + Duration::days(5)))
        .await
        .expect_err("berakhir sebelum mulai");
    assert!(galat.to_string().contains("valid_until"), "{galat}");
    let hasil = u.ubah_batas(user, peran, None).await.unwrap();
    assert!(hasil.valid_from.is_some(), "awal terjadwal dipertahankan");
    let sisa = u
        .teks(&format!(
            "SELECT (valid_from > now())::text || ',' || (valid_until IS NULL)::text \
               FROM authenc.user_roles WHERE user_id = '{user}' AND role_id = '{peran}'"
        ))
        .await;
    assert_eq!(sisa, "true,true");
}
