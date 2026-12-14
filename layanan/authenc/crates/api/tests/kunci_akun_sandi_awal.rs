//! Akun yang tak mengganti sandi awalnya dikunci otomatis, dan hanya itu (migrasi 010).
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
            "authenc_kunci_{}_{}",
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

    /// Satu akun. `umur_hari` = berapa hari lalu dibuat dan sandinya direset; `wajib` = masih
    /// wajib ganti sandi.
    async fn akun(&self, nama: &str, umur_hari: u32, wajib: bool, aktif: bool) {
        self.sql(&format!(
            "INSERT INTO authenc.users (id, username, email, password_hash, email_verified, enabled, \
               federated, satker_code, nama, require_password_change, password_changed_at, created_at, realm_id) \
             VALUES (gen_random_uuid(), '{nama}', '{nama}@uji.invalid', 'x', true, {aktif}, false, '99.01', \
               '{nama}', {wajib}, now() - interval '{umur_hari} days', now() - interval '{umur_hari} days', \
               '00000000-0000-0000-0000-000000000000')"
        ))
        .await;
    }

    async fn beri_peran(&self, nama: &str, peran: &str, sementara: bool) {
        let batas = if sementara {
            "now() + interval '30 days'"
        } else {
            "NULL"
        };
        self.sql(&format!(
            "INSERT INTO authenc.user_roles (user_id, role_id, valid_until) \
             SELECT u.id, r.id, {batas} FROM authenc.users u, authenc.roles r \
              WHERE u.username = '{nama}' AND r.name = '{peran}'"
        ))
        .await;
    }

    async fn mulai(&self, hari_lalu: Option<u32>) {
        let nilai = hari_lalu
            .map(|d| format!("now() - interval '{d} days'"))
            .unwrap_or_else(|| "NULL".into());
        self.sql(&format!(
            "UPDATE authenc.kebijakan_akun SET hitung_mulai = {nilai} WHERE id = 1"
        ))
        .await;
    }

    async fn terkunci(&self) -> String {
        self.teks(
            "SELECT username FROM authenc.users WHERE dinonaktifkan_otomatis_karena IS NOT NULL ORDER BY username",
        )
        .await
    }

    async fn jalankan(&self) -> String {
        self.teks(
            "SELECT u.username FROM authenc.kunci_akun_sandi_awal() k JOIN authenc.users u ON u.id = k ORDER BY 1",
        )
        .await
    }
}

async fn semua_kasus(u: &Uji) {
    u.akun("a_lama_wajib", 30, true, true).await;
    u.akun("b_lama_wajib", 30, true, true).await;
    u.akun("c_sudah_ganti", 30, false, true).await;
    u.akun("d_admin_tetap", 30, true, true).await;
    u.akun("e_baru_dua_hari", 2, true, true).await;
    u.akun("f_sudah_nonaktif", 30, true, false).await;
    u.akun("g_admin_sementara", 30, true, true).await;
    u.beri_peran("d_admin_tetap", "admin", false).await;
    u.beri_peran("g_admin_sementara", "admin", true).await;
}

#[tokio::test]
async fn nothing_is_locked_until_the_policy_is_switched_on() {
    let u = Uji::baru().await;
    semua_kasus(&u).await;
    assert_eq!(u.jalankan().await, "", "no start date means no policy");
    assert_eq!(u.terkunci().await, "");
}

#[tokio::test]
async fn only_accounts_past_their_week_that_still_owe_a_password_change_are_locked() {
    let u = Uji::baru().await;
    semua_kasus(&u).await;
    // The announcement was ten days ago, so every account older than that has had its seven days.
    u.mulai(Some(10)).await;

    assert_eq!(
        u.jalankan().await,
        "a_lama_wajib,b_lama_wajib,g_admin_sementara",
        "the old accounts that still owe a change, and a temporary admin (only a PERMANENT one is exempt)"
    );
    // Not locked, each for its own reason.
    for (nama, kenapa) in [
        ("c_sudah_ganti", "already changed its password"),
        (
            "d_admin_tetap",
            "a permanent admin: locking the last admin locks the system",
        ),
        (
            "e_baru_dua_hari",
            "created two days ago: its own week has not passed, whatever the announcement",
        ),
        (
            "f_sudah_nonaktif",
            "already disabled by someone else: not ours to mark",
        ),
    ] {
        let tercatat = u
            .teks(&format!(
                "SELECT username FROM authenc.users WHERE username = '{nama}' AND dinonaktifkan_otomatis_karena IS NOT NULL"
            ))
            .await;
        assert_eq!(tercatat, "", "{nama} must not be locked: {kenapa}");
    }
    assert_eq!(
        u.teks(
            "SELECT username FROM authenc.users WHERE enabled AND username ~ '^[a-g]_' ORDER BY 1"
        )
        .await,
        "c_sudah_ganti,d_admin_tetap,e_baru_dua_hari",
        "the three that were locked are really disabled, nobody else was touched"
    );
    assert_eq!(
        u.teks(
            "SELECT count(*)::text FROM authenc.audit_logs WHERE event_type = 'user.auto_disabled'"
        )
        .await,
        "3",
        "each lock leaves an audit row"
    );

    // Run again: nothing left to lock.
    assert_eq!(u.jalankan().await, "");
    assert_eq!(
        u.teks(
            "SELECT count(*)::text FROM authenc.audit_logs WHERE event_type = 'user.auto_disabled'"
        )
        .await,
        "3"
    );
}

#[tokio::test]
async fn the_clock_starts_at_the_announcement_for_accounts_created_before_it() {
    let u = Uji::baru().await;
    semua_kasus(&u).await;
    // Announced three days ago: the old accounts have had three of their seven days, not a month.
    u.mulai(Some(3)).await;
    assert_eq!(
        u.jalankan().await,
        "",
        "an account made before the announcement is not locked before it has been told"
    );
    // Four days later (announcement seven days ago) they are.
    u.mulai(Some(7)).await;
    assert_eq!(
        u.jalankan().await,
        "a_lama_wajib,b_lama_wajib,g_admin_sementara"
    );
}

#[tokio::test]
async fn the_lock_revokes_the_tokens_in_the_same_statement() {
    // Pencabutan tak boleh bergantung pada server yang menulisnya SESUDAH fungsi selesai: bila penulisan
    // itu gagal, akun sudah mati dan putaran berikutnya melewatinya, jadi tokennya hidup sampai habis.
    let u = Uji::baru().await;
    semua_kasus(&u).await;
    u.mulai(Some(10)).await;
    assert_eq!(
        u.jalankan().await,
        "a_lama_wajib,b_lama_wajib,g_admin_sementara"
    );
    assert_eq!(
        u.teks(
            "SELECT u.username FROM authenc.token_revocations t JOIN authenc.users u ON u.id::text = t.value \
              WHERE t.kind = 'user' ORDER BY 1"
        )
        .await,
        "a_lama_wajib,b_lama_wajib,g_admin_sementara",
        "tepat akun yang dikunci yang tokennya dicabut, tanpa langkah kedua dari server"
    );
}

#[tokio::test]
async fn an_account_an_administrator_switches_back_on_gets_a_whole_new_week() {
    // Pemulihan = aktifkan lalu reset sandi, dua operasi terpisah. Di antaranya akun masih wajib ganti
    // sandi dan sudah lewat batas; tanpa masa baru putaran berikutnya langsung mengunci lagi.
    let u = Uji::baru().await;
    u.akun("a_lama_wajib", 30, true, true).await;
    u.mulai(Some(10)).await;
    assert_eq!(u.jalankan().await, "a_lama_wajib");

    u.sql(
        "UPDATE authenc.users SET enabled = true, dinonaktifkan_otomatis_karena = NULL WHERE username = 'a_lama_wajib'",
    )
    .await;
    assert_eq!(
        u.jalankan().await,
        "",
        "dikunci lagi sebelum admin sempat mereset sandinya"
    );

    // Seminggu kemudian tanpa ganti sandi: dikunci lagi, seperti akun lain.
    u.sql(
        "UPDATE authenc.users SET diaktifkan_ulang_pada = now() - interval '8 days' WHERE username = 'a_lama_wajib'",
    )
    .await;
    assert_eq!(u.jalankan().await, "a_lama_wajib");
}

#[tokio::test]
async fn the_audit_of_a_lock_names_the_system_not_the_locked_account_as_the_actor() {
    let u = Uji::baru().await;
    u.akun("a_lama_wajib", 30, true, true).await;
    u.mulai(Some(10)).await;
    assert_eq!(u.jalankan().await, "a_lama_wajib");
    assert_eq!(
        u.teks(
            "SELECT (user_id IS NULL)::text || '|' || (resource_id = (SELECT id FROM authenc.users WHERE username = 'a_lama_wajib'))::text \
               FROM authenc.audit_logs WHERE event_type = 'user.auto_disabled'"
        )
        .await,
        "true|true",
        "pelaku kosong (sistem), akun yang terkena tercatat sebagai sumber daya"
    );
}
