//! Pergantian peran aktif mencabut PASANGAN token yang diganti: access DAN refresh.
//!
//! `refresh_token_handler` menerbitkan ulang peran yang diingat refresh token. Bila refresh token lama tak
//! dicabut, salinannya tetap mencetak peran yang baru ditinggalkan selama masa hidupnya, padahal DSD
//! melarang dua peran dapat dipakai bersamaan.
//!
//! Dijalankan terhadap authenc-migrate yang sungguhan. `DATABASE_URL` WAJIB ada; tes yang
//! melewati dirinya sendiri tidak berarti apa-apa.

use authenc_api::handlers::active_role::revoke_replaced_pair;
use authenc_storage::{Database, PostgresRevocationStore};
use std::process::Command;
use std::sync::Arc;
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
    db: Arc<Database>,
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
            "authenc_ganti_{}_{}",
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
            db: Arc::new(db),
        }
    }
}

#[tokio::test]
async fn a_role_switch_revokes_both_the_old_access_and_the_old_refresh_token() {
    let u = Uji::baru().await;
    let toko = PostgresRevocationStore::new(u.db.clone());
    let nanti = chrono::Utc::now().timestamp() + 3600;
    let iat = chrono::Utc::now().timestamp() - 10;

    let gagal = revoke_replaced_pair(
        &toko,
        ("akses-lama", nanti),
        ("refresh-lama", nanti + 86_400),
    )
    .await;
    assert!(gagal.is_empty(), "keduanya tercabut: {gagal:?}");

    for (jti, nama) in [("akses-lama", "access"), ("refresh-lama", "refresh")] {
        assert!(
            toko.is_revoked(jti, Some("sesi-1"), "pengguna-1", iat)
                .await
                .unwrap(),
            "token {nama} lama masih berlaku sesudah ganti peran"
        );
    }
    // Token baru dari pergantian itu (jti lain, sesi sama) tetap sah.
    for jti in ["akses-baru", "refresh-baru"] {
        assert!(
            !toko
                .is_revoked(jti, Some("sesi-1"), "pengguna-1", iat)
                .await
                .unwrap(),
            "{jti} ikut tercabut: pergantian tak boleh mematikan sesinya sendiri"
        );
    }
}

#[tokio::test]
async fn a_failed_write_revokes_neither_token_so_the_pair_is_never_half_revoked() {
    let u = Uji::baru().await;
    let toko = PostgresRevocationStore::new(u.db.clone());
    let nanti = chrono::Utc::now().timestamp() + 3600;
    let iat = chrono::Utc::now().timestamp() - 10;

    // The database refuses exactly the refresh token's row. With two separate writes the access token would
    // already be revoked by then, leaving the pair half-done.
    u.db.get_connection()
        .await
        .unwrap()
        .batch_execute(
            "CREATE FUNCTION authenc.tolak_refresh_uji() RETURNS trigger AS $$
             BEGIN
               IF NEW.value = 'refresh-lama' THEN RAISE EXCEPTION 'ditolak untuk uji'; END IF;
               RETURN NEW;
             END $$ LANGUAGE plpgsql;
             CREATE TRIGGER tolak_refresh_uji BEFORE INSERT ON authenc.token_revocations
               FOR EACH ROW EXECUTE FUNCTION authenc.tolak_refresh_uji();",
        )
        .await
        .expect("trigger uji");

    let gagal = revoke_replaced_pair(&toko, ("akses-lama", nanti), ("refresh-lama", nanti)).await;
    assert_eq!(
        gagal,
        vec!["access", "refresh"],
        "kegagalan harus dilaporkan"
    );
    for jti in ["akses-lama", "refresh-lama"] {
        assert!(
            !toko
                .is_revoked(jti, Some("sesi-1"), "pengguna-1", iat)
                .await
                .unwrap(),
            "{jti} tercabut sebagian: pasangan harus atomik"
        );
    }
}

/// Validasi JWT menerima token sepanjang detik `exp` (dan selisih jam antarpod); pencabutan yang berhenti tepat
/// pada `exp` membiarkan token yang dicabut hidup lagi sebentar. Margin satu menit menutupnya, dan pembersihan
/// tak menghapus baris yang masih di dalam margin.
#[tokio::test]
async fn a_revocation_outlives_the_token_exp_by_a_margin() {
    let u = Uji::baru().await;
    let toko = PostgresRevocationStore::new(u.db.clone());
    let iat = chrono::Utc::now().timestamp() - 3600;
    let sekarang = chrono::Utc::now();

    toko.revoke_jti("baru-lewat", sekarang - chrono::Duration::seconds(2), None)
        .await
        .unwrap();
    toko.revoke_jti("sudah-lama", sekarang - chrono::Duration::minutes(5), None)
        .await
        .unwrap();

    assert!(
        toko.is_revoked("baru-lewat", None, "pengguna-1", iat)
            .await
            .unwrap(),
        "token yang baru lewat exp-nya masih bisa diterima validasi JWT: pencabutannya harus masih berlaku"
    );
    assert!(
        !toko
            .is_revoked("sudah-lama", None, "pengguna-1", iat)
            .await
            .unwrap(),
        "di luar margin pencabutan boleh berakhir"
    );
    assert_eq!(
        toko.cleanup_expired().await.unwrap(),
        1,
        "hanya baris di luar margin yang dibersihkan"
    );
    assert!(
        toko.is_revoked("baru-lewat", None, "pengguna-1", iat)
            .await
            .unwrap()
    );
}
