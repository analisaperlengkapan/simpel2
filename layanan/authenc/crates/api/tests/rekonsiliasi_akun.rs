//! Akun login mengikuti data pegawai MySIMKARI: pindah satker, nonaktif, aktif kembali (migrasi 011).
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
            "authenc_rekon_{}_{}",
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

// Tabel integrasi yang NYATA: migrasi 001 dan 002 integrasi, bukan tiruan tulisan tangan.
const INTEGRASI_001: &str = include_str!("../../../../integrasi/migrations/001_init_schema.sql");
const INTEGRASI_002: &str =
    include_str!("../../../../integrasi/migrations/002_enhance_integration_schema.sql");

impl Uji {
    async fn pasang_integrasi(&self) {
        self.sql(&format!(
            "CREATE SCHEMA IF NOT EXISTS integrasi; SET search_path TO integrasi, public; {INTEGRASI_001}\n{INTEGRASI_002}\nSET search_path TO DEFAULT;"
        ))
        .await;
    }

    async fn satker(&self, kode: &str) {
        self.sql(&format!(
            "INSERT INTO integrasi.mysimkari_satker (api_id, kode_satker, nama_satker) VALUES ('api-{kode}', '{kode}', 'SATKER {kode}')"
        ))
        .await;
    }

    /// Pegawai di satker `kode` (lewat id API), dengan status `aktif` atau `nonaktif`.
    async fn pegawai(&self, nip: &str, kode: &str, status: &str) {
        self.sql(&format!(
            "INSERT INTO integrasi.mysimkari_pegawai (nip, nama, satker_id, status_pegawai) VALUES ('{nip}', 'P {nip}', 'api-{kode}', '{status}')"
        ))
        .await;
    }

    /// Akun ber-NIP. `penanda` = alasan penonaktifan otomatis, atau NULL.
    async fn akun(&self, nip: &str, satker: &str, aktif: bool, penanda: Option<&str>) {
        let penanda = penanda
            .map(|p| format!("'{p}'"))
            .unwrap_or_else(|| "NULL".into());
        self.sql(&format!(
            "INSERT INTO authenc.users (id, username, email, password_hash, email_verified, enabled, federated, \
               satker_code, nip, nama, require_password_change, password_changed_at, realm_id, dinonaktifkan_otomatis_karena) \
             VALUES (gen_random_uuid(), '{nip}', '{nip}@uji.invalid', 'x', true, {aktif}, false, '{satker}', '{nip}', '{nip}', \
               false, now(), '00000000-0000-0000-0000-000000000000', {penanda})"
        ))
        .await;
    }

    async fn admin_tetap(&self, nip: &str) {
        self.sql(&format!(
            "INSERT INTO authenc.user_roles (user_id, role_id) SELECT u.id, r.id FROM authenc.users u, authenc.roles r \
              WHERE u.username = '{nip}' AND r.name = 'admin'"
        ))
        .await;
    }

    async fn jalankan(&self) -> String {
        self.teks(
            "SELECT u.username || ':' || k.tindakan FROM authenc.sesuaikan_akun_dari_pegawai() k \
             JOIN authenc.users u ON u.id = k.user_id ORDER BY 1",
        )
        .await
    }

    async fn keadaan(&self, nip: &str) -> String {
        self.teks(&format!(
            "SELECT satker_code || '|' || enabled || '|' || coalesce(dinonaktifkan_otomatis_karena, '-') \
               FROM authenc.users WHERE username = '{nip}'"
        ))
        .await
    }
}

const A: &str = "100000000000000001";
const B: &str = "100000000000000002";
const C: &str = "100000000000000003";
const D: &str = "100000000000000004";
const E: &str = "100000000000000005";
const F: &str = "100000000000000006";
const G: &str = "100000000000000007";
const H: &str = "100000000000000008";

#[tokio::test]
async fn nothing_happens_before_the_integration_schema_exists() {
    let u = Uji::baru().await;
    u.akun(A, "X", true, None).await;
    assert_eq!(
        u.jalankan().await,
        "",
        "no integrasi schema: nothing to compare with, and no error"
    );
    assert_eq!(u.keadaan(A).await, "X|true|-");
}

#[tokio::test]
async fn an_account_follows_its_employee_to_the_new_satker() {
    let u = Uji::baru().await;
    u.pasang_integrasi().await;
    u.satker("S1").await;
    u.satker("S2").await;
    u.pegawai(A, "S2", "aktif").await; // pindah dari S1
    u.akun(A, "S1", true, None).await;
    u.pegawai(B, "S1", "aktif").await; // tetap
    u.akun(B, "S1", true, None).await;
    u.akun(C, "S1", true, None).await; // tak ada di MySIMKARI
    u.pegawai(D, "TAK-DIKENAL", "aktif").await; // satkernya tak dikenal
    u.akun(D, "S1", true, None).await;

    assert_eq!(u.jalankan().await, format!("{A}:pindah_satker"));
    assert_eq!(u.keadaan(A).await, "S2|true|-");
    assert_eq!(u.keadaan(B).await, "S1|true|-");
    assert_eq!(
        u.keadaan(C).await,
        "S1|true|-",
        "an account with no employee is not ours to touch"
    );
    assert_eq!(
        u.keadaan(D).await,
        "S1|true|-",
        "an employee in an unknown satker moves nobody"
    );
    assert_eq!(
        u.teks("SELECT details->>'lama' || '>' || (details->>'baru') FROM authenc.audit_logs WHERE event_type = 'user.sinkron_mysimkari'")
            .await,
        "S1>S2",
        "the move is audited with where from and where to"
    );
    assert_eq!(
        u.jalankan().await,
        "",
        "a second run finds nothing left to do"
    );
}

#[tokio::test]
async fn a_retired_employee_loses_the_account_and_gets_it_back_when_they_return() {
    let u = Uji::baru().await;
    u.pasang_integrasi().await;
    u.satker("S1").await;
    u.pegawai(A, "S1", "nonaktif").await;
    u.akun(A, "S1", true, None).await;
    u.satker("S2").await;
    // Admin permanen yang sudah tak muncul lagi, dengan satker terakhir yang BERBEDA dari akunnya:
    // data pegawai yang sudah hilang itu basi, jadi tak boleh dipakai memindahkan akunnya.
    u.pegawai(B, "S2", "nonaktif").await;
    u.akun(B, "S1", true, None).await;
    u.admin_tetap(B).await;
    u.pegawai(C, "S1", "nonaktif").await; // sudah dimatikan admin
    u.akun(C, "S1", false, None).await;

    assert_eq!(u.jalankan().await, format!("{A}:nonaktifkan"));
    assert_eq!(u.keadaan(A).await, "S1|false|pegawai_nonaktif_mysimkari");
    assert_eq!(
        u.keadaan(B).await,
        "S1|true|-",
        "a permanent admin is never switched off by a feed, and the stale satker of someone who is gone moves nothing"
    );
    assert_eq!(
        u.keadaan(C).await,
        "S1|false|-",
        "disabled by an admin: left exactly as it was"
    );

    // Pegawai A muncul lagi di MySIMKARI: akunnya hidup kembali, dan tandanya hilang.
    u.sql(&format!(
        "UPDATE integrasi.mysimkari_pegawai SET status_pegawai = 'aktif' WHERE nip = '{A}'"
    ))
    .await;
    assert_eq!(u.jalankan().await, format!("{A}:aktifkan"));
    assert_eq!(u.keadaan(A).await, "S1|true|-");
}

#[tokio::test]
async fn only_what_the_feed_switched_off_is_switched_back_on() {
    let u = Uji::baru().await;
    u.pasang_integrasi().await;
    u.satker("S1").await;
    for nip in [E, F, G] {
        u.pegawai(nip, "S1", "aktif").await;
    }
    u.akun(E, "S1", false, Some("pegawai_nonaktif_mysimkari"))
        .await; // dimatikan sinkron
    u.akun(F, "S1", false, Some("sandi_awal_tidak_diganti"))
        .await; // dikunci kebijakan sandi
    u.akun(G, "S1", false, None).await; // dimatikan admin
    u.pegawai(H, "S1", "aktif").await;
    u.akun(H, "S1", true, None).await;

    assert_eq!(u.jalankan().await, format!("{E}:aktifkan"));
    assert_eq!(
        u.keadaan(F).await,
        "S1|false|sandi_awal_tidak_diganti",
        "the password lock is only undone by an admin reset"
    );
    assert_eq!(
        u.keadaan(G).await,
        "S1|false|-",
        "an admin's decision to disable stands, whatever the feed says"
    );
}

#[tokio::test]
async fn an_employee_who_returns_in_another_satker_comes_back_with_the_new_satker() {
    // Dua UPDATE atas baris yang sama dalam satu pernyataan: hanya satu yang berlaku. Akun yang
    // menyala dengan satker lamanya sampai putaran berikutnya melihat data satker yang sudah ditinggalkan.
    let u = Uji::baru().await;
    u.pasang_integrasi().await;
    u.satker("S1").await;
    u.satker("S2").await;
    u.pegawai(A, "S2", "aktif").await;
    u.akun(A, "S1", false, Some("pegawai_nonaktif_mysimkari"))
        .await;

    let hasil = u.jalankan().await;
    assert_eq!(
        u.keadaan(A).await,
        "S2|true|-",
        "menyala DAN pindah dalam satu putaran (hasil: {hasil})"
    );
    assert!(
        hasil.contains(&format!("{A}:aktifkan")) && hasil.contains(&format!("{A}:pindah_satker")),
        "{hasil}"
    );
}

#[tokio::test]
async fn a_switch_off_or_a_move_revokes_the_tokens_in_the_same_statement() {
    let u = Uji::baru().await;
    u.pasang_integrasi().await;
    u.satker("S1").await;
    u.satker("S2").await;
    u.pegawai(A, "S1", "nonaktif").await; // akan dinonaktifkan
    u.akun(A, "S1", true, None).await;
    u.pegawai(B, "S2", "aktif").await; // akan pindah
    u.akun(B, "S1", true, None).await;
    u.pegawai(C, "S1", "aktif").await; // tak berubah
    u.akun(C, "S1", true, None).await;

    u.jalankan().await;
    assert_eq!(
        u.teks(
            "SELECT u.username FROM authenc.token_revocations t JOIN authenc.users u ON u.id::text = t.value \
              WHERE t.kind = 'user' ORDER BY 1"
        )
        .await,
        format!("{A},{B}"),
        "akun yang dinonaktifkan dan yang pindah dicabut tokennya; yang tak berubah tidak"
    );
}

#[tokio::test]
async fn reactivating_a_returning_employee_revokes_nothing() {
    let u = Uji::baru().await;
    u.pasang_integrasi().await;
    u.satker("S1").await;
    u.pegawai(A, "S1", "aktif").await;
    u.akun(A, "S1", false, Some("pegawai_nonaktif_mysimkari"))
        .await;
    assert_eq!(u.jalankan().await, format!("{A}:aktifkan"));
    assert_eq!(
        u.teks("SELECT count(*)::text FROM authenc.token_revocations")
            .await,
        "0",
        "menyalakan akun tak perlu mencabut apa pun"
    );
}

#[tokio::test]
async fn an_administrators_suspension_is_not_undone_when_the_employee_returns() {
    // Akun dimatikan umpan (penanda terpasang). Admin kemudian menyimpannya sebagai nonaktif lewat
    // konsol: itu keputusan admin, jadi penanda tak berlaku lagi dan pegawai yang muncul kembali tak
    // menyalakannya.
    let u = Uji::baru().await;
    u.pasang_integrasi().await;
    u.satker("S1").await;
    u.pegawai(A, "S1", "aktif").await;
    u.akun(A, "S1", false, Some("pegawai_nonaktif_mysimkari"))
        .await;
    u.pegawai(B, "S1", "aktif").await;
    u.akun(B, "S1", false, Some("pegawai_nonaktif_mysimkari"))
        .await;

    // Konsol IAM menyimpan `enabled`; hanya A yang disimpan admin.
    u.sql(&format!(
        "UPDATE authenc.users SET enabled = false WHERE username = '{A}'"
    ))
    .await;

    assert_eq!(
        u.jalankan().await,
        format!("{B}:aktifkan"),
        "hanya akun yang masih dimatikan umpan yang dinyalakan kembali"
    );
    assert_eq!(u.keadaan(A).await, "S1|false|-", "skors admin tetap");
    assert_eq!(u.keadaan(B).await, "S1|true|-");
}
