//! A sync must land in the tables the application reads, once per record.
//!
//! Every CronJob runs `./scheduler --source <provider>`. These tests run that binary against a
//! local HTTP server that answers like MySIMKARI and SIMAN, and against a database that the real
//! `integrasi-migrate` migrated. They then count rows in the tables the rest of the system reads:
//!
//! * `integrasi.mysimkari_satker` / `integrasi.mysimkari_pegawai`. The employee lookup by NIP,
//!   the satker roster, `v_mysimkari_pegawai_summary` and `v_satker_code_map` all read these.
//! * `integrasi.siman_aset`. Bank aset, the dashboard, pemakaian, kebutuhan and the derived
//!   snapshots all read this.
//!
//! Found by reading the code before the first production install (2026-11-12). Run against the
//! code it was found in, these tests showed:
//!
//! * MySIMKARI wrote to `mysimkari_satker_satker` and `mysimkari_pegawai_pegawai`, two tables
//!   it created for itself. It fetched employees for the first five satker only ("as sample").
//!   The tables above stayed empty, so no NIP typed into any form could ever be found.
//! * SIMAN has no key the insert can conflict on, so every weekly run appended the whole asset
//!   register again. A run cut short added its half on top of the last complete copy.
//!
//! The same run is also where `SIMAN_BA_KEY`, a credential, got out: in the path of
//! `getRowCount/<BA_KEY>/<table>`, it was printed at INFO, stored in `integrasi.api_log.url`, and
//! quoted again by every reqwest error about that URL. The BA-key tests read the run's whole
//! output and `api_log` for any 8 characters of it.
//!
//! The upstream records below are made up. Their SHAPE follows `dokumentasi_mysimkari.md`: a
//! `{status, message, data}` envelope, satker `id` as a string, and the employee key `GOL_KD` in
//! upper case.
//!
//! `DATABASE_URL` is REQUIRED. A missing or unreachable database FAILS the test (see
//! `db_reconnect.rs` for why a test that skips itself is worth nothing here).

use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use tokio_postgres::{Client, NoTls};
use wiremock::matchers::{body_string_contains, header, method, path, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

const SATKER_TOKEN: &str = "uji-token-satker";
const PEGAWAI_TOKEN: &str = "uji-token-pegawai";
/// A credential (operator decision 2026-11-12). Long and distinctive so that any 8 characters of
/// it can be searched for in what a run printed or stored.
const BA_KEY: &str = "BAKEY-q7Rm2XvL9tWc4H";
const SIMAN: &str = "/gateway/SLDKSimanKL/2.0";

// ---------------------------------------------------------------------------------------------
// A database of its own, migrated like production's.
// ---------------------------------------------------------------------------------------------

fn admin_url() -> String {
    std::env::var("DATABASE_URL").expect(
        "DATABASE_URL must point at a Postgres for this test \
         (locally: postgres://simpel:simpel@localhost:5456/postgres)",
    )
}

/// The same server, another database: swap the path of the URL, keep its query string.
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
    /// Runs on a failed assertion too. A thread of its own, because a runtime cannot be blocked on
    /// from inside the test's runtime.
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

impl Db {
    async fn new() -> Self {
        static SEQ: AtomicU32 = AtomicU32::new(0);
        let admin = admin_url();
        // Lower-case letters, digits and underscores only: it is spliced into CREATE DATABASE.
        let database = format!(
            "integrasi_sync_{}_{}",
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

        let migrate = Command::new(env!("CARGO_BIN_EXE_integrasi-migrate"))
            .env_clear()
            .env("DATABASE_URL", &url)
            .output()
            .expect("integrasi-migrate must start");
        assert!(
            migrate.status.success(),
            "integrasi-migrate failed on an empty database:\n{}{}",
            String::from_utf8_lossy(&migrate.stdout),
            String::from_utf8_lossy(&migrate.stderr)
        );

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
        self.client
            .query_one(sql, &[])
            .await
            .unwrap_or_else(|e| panic!("{sql}: {e:?}"))
            .get(0)
    }

    async fn exec(&self, sql: &str) {
        self.client
            .batch_execute(sql)
            .await
            .unwrap_or_else(|e| panic!("{sql}: {e:?}"));
    }

    async fn text(&self, sql: &str) -> Option<String> {
        self.client
            .query_one(sql, &[])
            .await
            .unwrap_or_else(|e| panic!("{sql}: {e:?}"))
            .get(0)
    }

    /// Every table the service could have written to.
    async fn tables(&self) -> BTreeSet<String> {
        self.client
            .query(
                "SELECT schemaname || '.' || tablename FROM pg_tables \
                 WHERE schemaname IN ('integrasi', 'public')",
                &[],
            )
            .await
            .expect("list tables")
            .iter()
            .map(|r| r.get(0))
            .collect()
    }
}

/// Run the CronJob's command line and return whether it exited 0, and what it printed.
async fn scheduler(db: &Db, source: &str, envs: Vec<(&'static str, String)>) -> (bool, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_scheduler"));
    cmd.args(["--source", source])
        // Nothing from the developer's or CI's shell: no real tokens, no real API hosts.
        .env_clear()
        .env("RUST_LOG", "info")
        .env("STORAGE_TYPE", "database")
        .env("DATABASE_URL", &db.url);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    // Blocking wait off the runtime: the mock server answers on this runtime meanwhile.
    let out = tokio::task::spawn_blocking(move || cmd.output())
        .await
        .expect("join")
        .expect("the scheduler binary must start");
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), log)
}

/// Like `scheduler`, but the process keeps running: for a test that signals it.
fn spawn_scheduler(
    db: &Db,
    source: &str,
    envs: Vec<(&'static str, String)>,
) -> std::process::Child {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_scheduler"));
    cmd.args(["--source", source])
        .env_clear()
        .env("RUST_LOG", "info")
        .env("STORAGE_TYPE", "database")
        .env("DATABASE_URL", &db.url)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd.spawn().expect("the scheduler binary must start")
}

// ---------------------------------------------------------------------------------------------
// MySIMKARI
// ---------------------------------------------------------------------------------------------

/// `9001` … `9007`.
fn satker_id(n: u32) -> String {
    format!("{}", 9000 + n)
}

/// 18 digits: `9000000000000` + satker (3) + employee (2). Characters 14–16 are the satker, so
/// SQL can tell which satker an employee was fetched for.
fn nip(satker: u32, k: u32) -> String {
    format!("9000000000000{satker:03}{k:02}")
}

fn satker(n: u32) -> Value {
    json!({
        "id": satker_id(n),
        "parent_id": if n == 1 { Value::Null } else { json!(satker_id(1)) },
        "nama_satker": format!("Satker Uji {n}"),
        "tipe_satker": "3",
        "alamat_satker": format!("Jalan Uji No. {n}"),
        "kode_satker": format!("99.{n:02}"),
        "telp_satker": "000",
        "website_satker": "https://uji.invalid/",
        "city": "Kota Uji",
        "long": "106.8",
        "lat": "-6.2",
        "provinsi": "Provinsi Uji",
        "wilayah": "I",
        "kategori_satker": "Uji",
        "pulau": "Jawa"
    })
}

fn pegawai(satker: u32, k: u32) -> Value {
    json!({
        "nama": format!("Pegawai Uji {satker}-{k}"),
        "nip": nip(satker, k),
        "no_hp": "000",
        "email_dinas": format!("pegawai{satker}{k}@uji.invalid"),
        "bidang": "Pembinaan",
        "foto": null,
        "jk": "L",
        "agama": "Islam",
        "nrp": null,
        "jabatan": "Pengadministrasi Uji",
        "golpang": "Penata Muda (III/a)",
        "jenis_jabatan_terakhir": "Pelaksana",
        "jabat_tmt": "2024-01-01",
        "eselon": null,
        "GOL_KD": "3A"
    })
}

fn envelope(data: Value) -> Value {
    json!({ "status": true, "message": "Berhasil", "data": data })
}

/// Satker `n` and its roster; `None` = that satker's roster answers HTTP 500.
type Plan = Vec<(u32, Option<Vec<Value>>)>;

/// Seven satker, two employees each.
fn full_plan() -> Plan {
    (1..=7)
        .map(|n| (n, Some(vec![pegawai(n, 1), pegawai(n, 2)])))
        .collect()
}

async fn mount_mysimkari(server: &MockServer, plan: &Plan) {
    server.reset().await;
    let satkers: Vec<Value> = plan.iter().map(|(n, _)| satker(*n)).collect();
    Mock::given(method("GET"))
        .and(path("/get-satker"))
        .and(header(
            "Authorization",
            format!("Bearer {SATKER_TOKEN}").as_str(),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(envelope(json!(satkers))))
        .mount(server)
        .await;
    for (n, roster) in plan {
        let reply = match roster {
            Some(list) => ResponseTemplate::new(200).set_body_json(envelope(json!(list))),
            None => ResponseTemplate::new(500).set_body_string("Internal Server Error"),
        };
        Mock::given(method("GET"))
            .and(path(format!("/pegawai-satker/{}", satker_id(*n))))
            .and(header(
                "Authorization",
                format!("Bearer {PEGAWAI_TOKEN}").as_str(),
            ))
            .respond_with(reply)
            .mount(server)
            .await;
    }
}

fn mysimkari_env(server: &MockServer) -> Vec<(&'static str, String)> {
    vec![
        ("MYSIMKARI_BASE_URL", server.uri()),
        ("MYSIMKARI_TOKEN", SATKER_TOKEN.to_string()),
        ("MYSIMKARI_TOKEN_PEGAWAI", PEGAWAI_TOKEN.to_string()),
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mysimkari_sync_fills_the_tables_the_application_reads() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_mysimkari(&server, &full_plan()).await;
    let before = db.tables().await;

    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "the sync failed:\n{log}");

    let created: Vec<String> = db.tables().await.difference(&before).cloned().collect();
    assert!(
        created.is_empty(),
        "the sync created tables of its own, which nothing reads: {created:?}\n{log}"
    );
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.mysimkari_satker")
            .await,
        7,
        "every satker MySIMKARI listed:\n{log}"
    );
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.mysimkari_pegawai")
            .await,
        14,
        "the employees of EVERY satker, not a sample:\n{log}"
    );
    // The roster reply does not say which satker it belongs to; the sync must record it.
    assert_eq!(
        db.count(
            "SELECT count(*) FROM integrasi.mysimkari_pegawai p \
             JOIN integrasi.mysimkari_satker s ON s.api_id = p.satker_id \
             WHERE p.satker_id = '9' || substr(p.nip, 14, 3)"
        )
        .await,
        14,
        "each employee must carry the id of the satker it was fetched for"
    );
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.mysimkari_pegawai WHERE gol_kd = '3A'")
            .await,
        14,
        "the API spells this key GOL_KD"
    );
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.mysimkari_pegawai WHERE status_pegawai = 'aktif'")
            .await,
        14
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_mysimkari_sync_updates_in_place_and_retires_who_left() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_mysimkari(&server, &full_plan()).await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "first sync failed:\n{log}");

    // Six hours later: one employee has left satker 1, one in satker 2 has a new position.
    let mut plan = full_plan();
    plan[0].1 = Some(vec![pegawai(1, 1)]);
    let mut promoted = pegawai(2, 1);
    promoted["jabatan"] = json!("Kepala Subbagian Uji");
    plan[1].1 = Some(vec![promoted, pegawai(2, 2)]);
    mount_mysimkari(&server, &plan).await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "second sync failed:\n{log}");

    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.mysimkari_satker")
            .await,
        7,
        "a second run must not add the satker again:\n{log}"
    );
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.mysimkari_pegawai")
            .await,
        14,
        "a second run must neither duplicate nor delete employees:\n{log}"
    );
    assert_eq!(
        db.text(&format!(
            "SELECT status_pegawai FROM integrasi.mysimkari_pegawai WHERE nip = '{}'",
            nip(1, 2)
        ))
        .await
        .as_deref(),
        Some("nonaktif"),
        "an employee MySIMKARI no longer lists is retired, not left active"
    );
    assert_eq!(
        db.count(
            "SELECT count(*) FROM integrasi.mysimkari_pegawai WHERE status_pegawai = 'nonaktif'"
        )
        .await,
        1
    );
    assert_eq!(
        db.text(&format!(
            "SELECT jabatan FROM integrasi.mysimkari_pegawai WHERE nip = '{}'",
            nip(2, 1)
        ))
        .await
        .as_deref(),
        Some("Kepala Subbagian Uji"),
        "a changed record is updated in place"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_roster_that_could_not_be_read_fails_the_run_and_retires_nobody() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_mysimkari(&server, &full_plan()).await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "first sync failed:\n{log}");

    // The roster of satker 3 cannot be read this time. Its two employees did not leave: nobody
    // knows who is in it. Retiring them would lock them out of every form that looks up a NIP.
    let mut plan = full_plan();
    plan[2].1 = None;
    mount_mysimkari(&server, &plan).await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;

    assert!(
        !ok,
        "a sync that could not read a satker's roster exited 0:\n{log}"
    );
    assert!(
        log.contains(&satker_id(3)),
        "the failure must name the satker whose roster was not read:\n{log}"
    );
    assert_eq!(
        db.count(
            "SELECT count(*) FROM integrasi.mysimkari_pegawai WHERE status_pegawai = 'nonaktif'"
        )
        .await,
        0,
        "employees were retired because their roster could not be READ:\n{log}"
    );
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.mysimkari_pegawai WHERE status_pegawai = 'aktif'")
            .await,
        14,
        "{log}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_pull_leaves_the_split_units_where_they_belong() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    // Satker 99.02 folds a unit into itself, like the hospitals under `00`: whoever's jabatan matches
    // lives in unit 99T1, not in the parent.
    db.exec(
        "INSERT INTO integrasi.satker_turunan (kode_satker, nama_satker, tipe_satker, provinsi, induk_kode, pola_jabatan) \
         VALUES ('99T1', 'Unit Uji', 'Unit Khusus', 'Provinsi Uji', '99.02', 'unit uji')",
    )
    .await;
    let mut plan = full_plan();
    let mut di_unit = pegawai(2, 1);
    di_unit["jabatan"] = json!("Staf Unit Uji");
    plan[1].1 = Some(vec![di_unit, pegawai(2, 2)]);
    mount_mysimkari(&server, &plan).await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "first sync failed:\n{log}");
    let satker_pegawai = format!(
        "SELECT satker_id FROM integrasi.mysimkari_pegawai WHERE nip = '{}'",
        nip(2, 1)
    );
    assert_eq!(
        db.text(&satker_pegawai).await.as_deref(),
        Some("turunan-99T1"),
        "{log}"
    );

    // Next pull: an UNRELATED roster (satker 5) cannot be read. The rosters before it were already saved,
    // and saving puts the employee back under the parent. The run fails, and the employee must still be
    // in the unit: until the next good pull the parent's operators would otherwise read the unit's staff.
    plan[4].1 = None;
    mount_mysimkari(&server, &plan).await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(!ok, "a pull with an unreadable roster exited 0:\n{log}");
    assert_eq!(
        db.text(&satker_pegawai).await.as_deref(),
        Some("turunan-99T1"),
        "a failed pull left the unit's employee under the parent satker:\n{log}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_unit_is_split_out_of_its_parent_while_the_pull_is_still_running() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    db.exec(
        "INSERT INTO integrasi.satker_turunan (kode_satker, nama_satker, tipe_satker, provinsi, induk_kode, pola_jabatan) \
         VALUES ('99T1', 'Unit Uji', 'Unit Khusus', 'Provinsi Uji', '99.02', 'unit uji')",
    )
    .await;
    let mut plan = full_plan();
    let mut di_unit = pegawai(2, 1);
    di_unit["jabatan"] = json!("Staf Unit Uji");
    plan[1].1 = Some(vec![di_unit, pegawai(2, 2)]);
    mount_mysimkari(&server, &plan).await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "first sync failed:\n{log}");
    let satker_pegawai = format!(
        "SELECT satker_id FROM integrasi.mysimkari_pegawai WHERE nip = '{}'",
        nip(2, 1)
    );
    assert_eq!(
        db.text(&satker_pegawai).await.as_deref(),
        Some("turunan-99T1"),
        "{log}"
    );

    // Second pull: the LAST roster answers slowly, so for seconds the early rosters are saved and the pull
    // is not over. The parent's roster was written again, and the unit's employee must not sit under the
    // parent for the rest of the pull.
    Mock::given(method("GET"))
        .and(path(format!("/pegawai-satker/{}", satker_id(7))))
        .and(header(
            "Authorization",
            format!("Bearer {PEGAWAI_TOKEN}").as_str(),
        ))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_secs(8))
                .set_body_json(envelope(json!([pegawai(7, 1), pegawai(7, 2)]))),
        )
        .with_priority(1)
        .mount(&server)
        .await;
    let mut anak = spawn_scheduler(&db, "mysimkari", mysimkari_env(&server));
    // Satker 1-6 take about 3 s (500 ms between rosters); the sample is taken inside the 8 s wait.
    tokio::time::sleep(Duration::from_secs(5)).await;
    let tengah = db.text(&satker_pegawai).await;
    let _ = anak.wait();
    assert_eq!(
        tengah.as_deref(),
        Some("turunan-99T1"),
        "in the middle of a pull the unit's employee was back under the parent satker"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_record_that_cannot_be_stored_fails_the_run_and_stays_out_of_the_log() {
    let db = Db::new().await;
    let server = MockServer::start().await;

    // Satker 4 lists an employee without an NIP (`nip` is NOT NULL). Everything about that
    // person is personal data; none of it may reach the pod log.
    let mut nameless = pegawai(4, 3);
    nameless["nip"] = Value::Null;
    nameless["nama"] = json!("Nama Rahasia Uji");
    nameless["email_dinas"] = json!("rahasia.uji@uji.invalid");
    nameless["no_hp"] = json!("081299990000");
    let mut plan = full_plan();
    plan[3].1 = Some(vec![pegawai(4, 1), pegawai(4, 2), nameless]);
    mount_mysimkari(&server, &plan).await;

    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;

    assert!(
        !ok,
        "a sync that could not store a record exited 0, so the Job is Complete:\n{log}"
    );
    assert!(
        log.contains(&satker_id(4)) && log.contains("mysimkari_pegawai"),
        "the failure must say which satker and which table:\n{log}"
    );
    for secret in [
        "Nama Rahasia Uji",
        "rahasia.uji@uji.invalid",
        "081299990000",
    ] {
        assert!(
            !log.contains(secret),
            "the log carries `{secret}`, a value from the record that failed:\n{log}"
        );
    }
    // The run failed, so nobody is retired; the records that could be stored are.
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.mysimkari_pegawai")
            .await,
        14,
        "{log}"
    );
    assert_eq!(
        db.count(
            "SELECT count(*) FROM integrasi.mysimkari_pegawai WHERE status_pegawai = 'nonaktif'"
        )
        .await,
        0
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn upstream_keys_that_are_reserved_words_or_not_names_do_not_sink_the_reply() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_mysimkari(&server, &full_plan()).await;

    // One key that is a reserved word, one that cannot be a column name at all. Unquoted, the
    // first made `ALTER TABLE … ADD COLUMN order` a syntax error; then every row of the reply
    // failed, because the INSERT named a column that did not exist.
    let satkers: Vec<Value> = (1..=7)
        .map(|n| {
            let mut s = satker(n);
            s["order"] = json!(n);
            s["kode satker; lama"] = json!("x");
            s
        })
        .collect();
    Mock::given(method("GET"))
        .and(path("/get-satker"))
        .respond_with(ResponseTemplate::new(200).set_body_json(envelope(json!(satkers))))
        .with_priority(1)
        .mount(&server)
        .await;

    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "the sync failed:\n{log}");
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.mysimkari_satker")
            .await,
        7,
        "{log}"
    );
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.mysimkari_satker WHERE \"order\" IS NOT NULL")
            .await,
        7,
        "a key named like a SQL keyword is still a column:\n{log}"
    );
    assert!(
        log.contains("kode satker; lama"),
        "the key that was not stored must be named in the log:\n{log}"
    );
}

// ---------------------------------------------------------------------------------------------
// SIMAN
// ---------------------------------------------------------------------------------------------

fn aset(i: u32) -> Value {
    json!({
        "id": i,
        "kdsatker_keu": format!("99{:04}", i % 7),
        "nama_satker": "Satker Uji",
        "kd_brg": "2010104001",
        "nup": i.to_string(),
        "nama": format!("Tanah Uji {i}"),
        "ur_sskel": "Tanah Bangunan Kantor Pemerintah",
        "kondisi": "1",
        "ur_kondisi": "Baik",
        "rph_aset": "1000000",
        "tgl_perlh": "2020-01-01"
    })
}

/// SIMAN with `total` assets in category Tanah and none in the other nine. The data endpoint
/// pages by `ID_1`..`ID_2` in blocks of 1000; every block from `fail_from` on answers HTTP 500.
async fn mount_siman(server: &MockServer, total: u32, fail_from: Option<u32>) {
    mount_siman_shaped(server, total, fail_from, None, None).await;
}

/// `mount_siman`, plus: every block from `slow_from` on answers only after two minutes (a run that
/// is stopped meanwhile is mid-category), and asset number `poison` carries a NUL byte, which
/// PostgreSQL refuses in a text column.
async fn mount_siman_shaped(
    server: &MockServer,
    total: u32,
    fail_from: Option<u32>,
    slow_from: Option<u32>,
    poison: Option<u32>,
) {
    server.reset().await;
    Mock::given(method("POST"))
        .and(path("/connect/token"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "uji-akses",
            "token_type": "Bearer",
            "expires_in": 3600
        })))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!(
            "{SIMAN}/getRowCount/{BA_KEY}/SIMAN2_M_ASET_TANAH"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{ "row_count": total }])))
        .with_priority(1)
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/gateway/SLDKSimanKL/2\.0/getRowCount/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{ "row_count": 0 }])))
        .with_priority(5)
        .mount(server)
        .await;
    for start in (1..=total).step_by(1000) {
        let end = (start + 999).min(total);
        let reply = if fail_from.is_some_and(|f| start >= f) {
            ResponseTemplate::new(500).set_body_string("Internal Server Error")
        } else {
            let records: Vec<Value> = (start..=end)
                .map(|i| {
                    let mut a = aset(i);
                    if poison == Some(i) {
                        a["nama"] = json!("Tanah\u{0}Uji");
                    }
                    a
                })
                .collect();
            let reply = ResponseTemplate::new(200).set_body_json(json!({ "results": records }));
            if slow_from.is_some_and(|f| start >= f) {
                reply.set_delay(Duration::from_secs(120))
            } else {
                reply
            }
        };
        Mock::given(method("POST"))
            .and(path(format!("{SIMAN}/getAsetTanah")))
            // The form body is `BA_KEY=…&ID_1=<start>&ID_2=<end>`.
            .and(body_string_contains(format!("ID_1={start}&")))
            .respond_with(reply)
            .mount(server)
            .await;
    }
}

fn siman_env(server: &MockServer) -> Vec<(&'static str, String)> {
    vec![
        ("SIMAN_BASE_URL", server.uri()),
        ("SIMAN_TOKEN_URL", format!("{}/connect/token", server.uri())),
        ("SIMAN_CLIENT_ID", "uji-client".to_string()),
        ("SIMAN_CLIENT_SECRET", "uji-rahasia".to_string()),
        ("SIMAN_BA_KEY", BA_KEY.to_string()),
        // The default pause before the second attempt is two seconds; a test has no use for it.
        ("SIMAN_BLOCK_RETRY_DELAY_MS", "10".to_string()),
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn siman_keeps_one_row_per_asset_however_often_it_runs() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_siman(&server, 3, None).await;

    for run in 1..=2 {
        let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
        assert!(ok, "run {run} failed:\n{log}");
        assert_eq!(
            db.count("SELECT count(*) FROM integrasi.siman_aset").await,
            3,
            "after run {run}: SIMAN lists 3 assets\n{log}"
        );
    }
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_aset WHERE jenis_aset = 'Tanah'")
            .await,
        3
    );

    // An asset SIMAN no longer lists (disposed of) is no longer in the local copy.
    mount_siman(&server, 2, None).await;
    let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(ok, "run 3 failed:\n{log}");
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_aset").await,
        2,
        "after run 3: SIMAN lists 2 assets\n{log}"
    );
}

/// Fail if `text` holds any 8 consecutive characters of the BA key.
fn assert_no_ba_key(what: &str, text: &str) {
    let chars: Vec<char> = BA_KEY.chars().collect();
    for window in chars.windows(8) {
        let fragment: String = window.iter().collect();
        assert!(
            !text.contains(&fragment),
            "{what} contains `{fragment}`, a fragment of SIMAN_BA_KEY.\n--- {what} ---\n{text}"
        );
    }
}

/// Everything a run left in `integrasi.api_log` that a person or a monitoring endpoint can read.
async fn api_log_text(db: &Db) -> (i64, String) {
    let rows = db
        .client
        .query(
            "SELECT concat_ws(' | ', endpoint, kode_kl, kdsatker, full_url, error_message) \
             FROM integrasi.api_log WHERE module = 'SIMAN' ORDER BY id",
            &[],
        )
        .await
        .expect("read api_log");
    let text = rows
        .iter()
        .map(|r| r.get::<_, String>(0))
        .collect::<Vec<_>>()
        .join("\n");
    (rows.len() as i64, text)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_siman_run_keeps_the_ba_key_out_of_its_log_and_out_of_api_log() {
    // SIMAN asks for the key in the PATH of getRowCount, so the URL of that call is a credential.
    // The old code printed it at INFO ("Fetching SIMAN row count: …") and stored it in
    // `integrasi.api_log.url`, a table four unauthenticated HTTP endpoints served.
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_siman(&server, 3, None).await;

    let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(ok, "the run failed:\n{log}");
    // The run really used the key: the only getRowCount the mock answers with rows is the one
    // whose path carries it, and the assets landed.
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_aset").await,
        3
    );
    let (rows, stored) = api_log_text(&db).await;
    assert!(rows > 0, "the run logged no SIMAN call in api_log:\n{log}");

    assert_no_ba_key("the run's log", &log);
    assert_no_ba_key("integrasi.api_log", &stored);

    // Hidden, not lost: both still say which call was made.
    assert!(
        log.contains("Fetching SIMAN row count") && log.contains("<SIMAN_BA_KEY>"),
        "the log must show the row-count call, with the key replaced:\n{log}"
    );
    assert!(
        stored.contains("getRowCount/<SIMAN_BA_KEY>/SIMAN2_M_ASET_TANAH"),
        "api_log must still say which call was made:\n{stored}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_siman_failure_does_not_carry_the_ba_key_into_the_log() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    let token = || {
        Mock::given(method("POST"))
            .and(path("/connect/token"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "access_token": "uji-akses",
                "token_type": "Bearer",
                "expires_in": 3600
            })))
    };

    // 1. The row count is refused, and the refusal quotes the request.
    server.reset().await;
    token().mount(&server).await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/gateway/SLDKSimanKL/2\.0/getRowCount/"))
        .respond_with(ResponseTemplate::new(500).set_body_string(format!(
            "getRowCount/{BA_KEY}: BA_KEY {BA_KEY} tidak dikenal"
        )))
        .mount(&server)
        .await;
    let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(!ok, "a run whose every row count failed exited 0:\n{log}");
    assert!(log.contains("500"), "the log must say what failed:\n{log}");
    assert_no_ba_key("the log of a refused row count", &log);

    // 2. The data call is refused, and the refusal echoes its form body (`BA_KEY=…&ID_1=…`).
    server.reset().await;
    token().mount(&server).await;
    Mock::given(method("GET"))
        .and(path(format!(
            "{SIMAN}/getRowCount/{BA_KEY}/SIMAN2_M_ASET_TANAH"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{ "row_count": 1 }])))
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path_regex(r"^/gateway/SLDKSimanKL/2\.0/getRowCount/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{ "row_count": 0 }])))
        .with_priority(5)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(format!("{SIMAN}/getAsetTanah")))
        .respond_with(
            ResponseTemplate::new(500)
                .set_body_string(format!("permintaan ditolak: BA_KEY={BA_KEY}&ID_1=1&ID_2=1")),
        )
        .mount(&server)
        .await;
    let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(!ok, "a run whose data call failed exited 0:\n{log}");
    assert!(
        log.contains("getAsetTanah"),
        "the log must say which call failed:\n{log}"
    );
    assert_no_ba_key("the log of a refused data call", &log);

    // 3. Nothing listens where the API should be. reqwest's error quotes the whole URL, and the
    //    URL of the row count holds the key.
    server.reset().await;
    token().mount(&server).await;
    let mut env = siman_env(&server);
    for (k, v) in env.iter_mut() {
        if *k == "SIMAN_BASE_URL" {
            *v = "http://127.0.0.1:9".to_string();
        }
    }
    let (ok, log) = scheduler(&db, "siman", env).await;
    assert!(!ok, "a run that reached no API exited 0:\n{log}");
    assert!(
        log.contains("error sending request"),
        "the log must say the request could not be sent:\n{log}"
    );
    assert_no_ba_key("the log of an unreachable API", &log);

    let (_, stored) = api_log_text(&db).await;
    assert_no_ba_key("integrasi.api_log", &stored);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_siman_category_cut_short_keeps_the_last_complete_copy() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_siman(&server, 1500, None).await;
    let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(ok, "first run failed:\n{log}");
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_aset").await,
        1500,
        "{log}"
    );

    // Assets 1001-1500 cannot be fetched this time; 1-1000 can.
    mount_siman(&server, 1500, Some(1001)).await;
    let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(
        !ok,
        "a run that fetched 1000 of 1500 assets exited 0:\n{log}"
    );
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_aset").await,
        1500,
        "a run cut short must leave the last COMPLETE copy, not add its half to it:\n{log}"
    );
    assert_eq!(
        db.count("SELECT count(DISTINCT nup) FROM integrasi.siman_aset")
            .await,
        1500
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_block_that_fails_once_is_asked_for_again_and_the_category_completes() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_siman(&server, 2500, None).await;
    // The second block (assets 1001-2000) answers HTTP 500 the first time only: a dropped
    // connection or a restarting gateway. It used to cost the whole category.
    Mock::given(method("POST"))
        .and(path(format!("{SIMAN}/getAsetTanah")))
        .and(body_string_contains("ID_1=1001&"))
        .respond_with(ResponseTemplate::new(500).set_body_string("Bad Gateway"))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;

    let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(ok, "a block that failed once ended the run:\n{log}");
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_aset").await,
        2500,
        "{log}"
    );
    assert!(
        log.contains("Asking again for 1001-2000"),
        "the retry is not visible in the log:\n{log}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_block_that_cannot_be_fetched_says_why_in_sync_status() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_siman(&server, 1500, Some(1001)).await;
    let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(!ok, "{log}");
    let st = status(&db, "SIMAN", "aset").await;
    let error = st.error.expect("a failed run records its error");
    assert!(
        error.contains("1001-1500") && error.contains("3 attempt"),
        "the administrator must see WHICH block and after how many tries: {error}"
    );
    assert!(error.contains("500"), "and the reason: {error}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_told_to_stop_discards_what_it_wrote_and_fails_inside_the_grace_period() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_siman(&server, 3000, None).await;
    let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(ok, "the first, complete run failed:\n{log}");
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_aset").await,
        3000
    );

    // Block 1 answers at once; blocks 2 and 3 only after two minutes. The second run writes 1000
    // new rows next to the 3000 old ones and then waits: that is where Kubernetes' deadline lands.
    mount_siman_shaped(&server, 3000, None, Some(1001), None).await;
    let child = spawn_scheduler(&db, "siman", siman_env(&server));
    let pid = child.id();
    let mut waited = 0;
    while db.count("SELECT count(*) FROM integrasi.siman_aset").await < 4000 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        waited += 1;
        assert!(waited < 300, "the second run never wrote its first block");
    }

    let signalled = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .expect("kill");
    assert!(signalled.success());
    let started = std::time::Instant::now();
    let out = tokio::time::timeout(
        Duration::from_secs(20),
        tokio::task::spawn_blocking(move || child.wait_with_output()),
    )
    .await;
    let out = match out {
        Ok(joined) => joined.expect("join").expect("wait"),
        Err(_) => {
            let _ = Command::new("kill")
                .args(["-KILL", &pid.to_string()])
                .status();
            panic!(
                "the run did not end within 20 s of SIGTERM (Kubernetes allows 30 s before SIGKILL)"
            );
        }
    };
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "it took {:?} to stop",
        started.elapsed()
    );
    assert!(
        !out.status.success(),
        "a run that was stopped exited 0:\n{log}"
    );
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_aset").await,
        3000,
        "the half of a category a stopped run wrote must be gone, the last complete copy kept:\n{log}"
    );
    let st = status(&db, "SIMAN", "aset").await;
    assert_eq!(st.status, "failed", "{log}");
    assert!(
        st.error.as_deref().unwrap_or("").contains("SIGTERM"),
        "the administrator must be able to tell an interrupted run from a broken API: {:?}",
        st.error
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn rows_left_by_a_run_that_was_killed_are_removed_before_the_next_run() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_siman(&server, 1500, None).await;
    let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(ok, "{log}");
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_copy WHERE jenis_aset = 'Tanah'")
            .await,
        1,
        "a complete run records where its copy ends"
    );

    // What a run killed by SIGKILL leaves: rows written after the last complete copy settled and
    // BEFORE the next run starts. Stamped in between (not in the future): a row stamped after the
    // next run began would be taken for that run's own and discarded by its settle, which proves
    // nothing about the reclaim.
    tokio::time::sleep(Duration::from_millis(100)).await;
    db.client
        .batch_execute(
            "INSERT INTO integrasi.siman_aset (jenis_aset, nup, synced_at) \
             SELECT 'Tanah', 'bocor' || g, clock_timestamp() FROM generate_series(1, 700) g",
        )
        .await
        .expect("seed the leftovers");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_aset").await,
        2200
    );

    // The next run cannot even complete (the second block fails), so only the reclaim can have
    // removed them: the settle of an incomplete run deletes its own rows, not an earlier run's.
    mount_siman(&server, 1500, Some(1001)).await;
    let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(!ok, "{log}");
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_aset WHERE nup LIKE 'bocor%'")
            .await,
        0,
        "rows of a killed run survived the next run:\n{log}"
    );
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_aset").await,
        1500,
        "the last complete copy must be intact:\n{log}"
    );
}

/// Wait for `child` to exit, killing it if it does not within `limit`.
async fn wait_for_exit(
    child: std::process::Child,
    limit: Duration,
) -> (std::process::ExitStatus, String) {
    let pid = child.id();
    let out = tokio::time::timeout(
        limit,
        tokio::task::spawn_blocking(move || child.wait_with_output()),
    )
    .await;
    match out {
        Ok(joined) => {
            let out = joined.expect("join").expect("wait");
            let log = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            (out.status, log)
        }
        Err(_) => {
            let _ = Command::new("kill")
                .args(["-KILL", &pid.to_string()])
                .status();
            panic!("the process did not exit within {limit:?}");
        }
    }
}

fn sigterm(pid: u32) {
    let status = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .expect("kill");
    assert!(status.success());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_replaced_by_a_version_without_the_marker_is_not_taken_for_leftovers() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_siman(&server, 1500, None).await;
    let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(ok, "{log}");

    // A rollback to a version that does not know `siman_copy`, and ITS complete run: it deletes the
    // whole earlier copy and writes a new one, leaving the marker where the first run put it. Every
    // row of the new copy is now stamped after the marker.
    tokio::time::sleep(Duration::from_millis(100)).await;
    db.client
        .batch_execute(
            "DELETE FROM integrasi.siman_aset WHERE jenis_aset = 'Tanah'; \
             INSERT INTO integrasi.siman_aset (jenis_aset, nup, synced_at) \
             SELECT 'Tanah', 'lama' || g, clock_timestamp() FROM generate_series(1, 1500) g",
        )
        .await
        .expect("replace the copy as the old version would");
    tokio::time::sleep(Duration::from_millis(100)).await;

    // The new version again, and one block of its fetch fails. If the reclaim had taken the old
    // version's complete copy for a dead run's leftovers, nothing would be left.
    mount_siman(&server, 1500, Some(1001)).await;
    let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(!ok, "{log}");
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_aset WHERE nup LIKE 'lama%'")
            .await,
        1500,
        "the complete copy written by the older version was deleted:\n{log}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_run_does_not_delete_the_rows_a_run_in_progress_has_written() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_siman(&server, 3000, None).await;
    let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(ok, "{log}");

    // Run A writes its first block and waits for the others.
    mount_siman_shaped(&server, 3000, None, Some(1001), None).await;
    let a = spawn_scheduler(&db, "siman", siman_env(&server));
    let a_pid = a.id();
    let mut waited = 0;
    while db.count("SELECT count(*) FROM integrasi.siman_aset").await < 4000 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        waited += 1;
        assert!(waited < 300, "run A never wrote its first block");
    }

    // Run B starts on the same category: a Job someone created by hand while the CronJob's was going.
    let (ok_b, log_b) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(
        !ok_b,
        "a second run beside a running one exited 0:\n{log_b}"
    );
    assert!(
        log_b.contains("another SIMAN run is already fetching Tanah"),
        "the refusal must say why:\n{log_b}"
    );
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_aset").await,
        4000,
        "the second run deleted rows the first had written:\n{log_b}"
    );

    // The lock goes with the run: once A has been stopped, a run can take the category again.
    sigterm(a_pid);
    let (status, log_a) = wait_for_exit(a, Duration::from_secs(20)).await;
    assert!(!status.success(), "{log_a}");
    mount_siman(&server, 3000, None).await;
    let (ok_c, log_c) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(ok_c, "the lock outlived its run:\n{log_c}");
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_aset").await,
        3000
    );
}

/// A process that exits releases its session locks by itself, so a one-shot CronJob cannot show whether a
/// category lock is released on purpose. The daemon keeps its connection for weeks: a lock it never released
/// would refuse every later run of that category, a Job created by hand included, for as long as it lives.
/// So this runs the category in THIS process, on a connection that stays open, and asks from another
/// session whether the lock is free afterwards.
#[tokio::test(flavor = "multi_thread")]
async fn the_category_lock_is_released_when_the_category_ends_not_only_when_the_process_does() {
    use layanan_integrasi::StorageStrategy;
    use layanan_integrasi::client::MonsaktiClient;
    use layanan_integrasi::config::Config;
    use layanan_integrasi::siman::{SimanAssetCategory, endpoints::fetch_category};
    use layanan_integrasi::stop::Stop;

    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_siman(&server, 5, None).await;

    let (conn, connection) = tokio_postgres::connect(&db.url, NoTls)
        .await
        .expect("a connection for the client under test");
    tokio::spawn(connection);
    let config = Config {
        siman_base_url: server.uri(),
        siman_token_url: format!("{}/connect/token", server.uri()),
        siman_client_id: Some("uji-client".to_string()),
        siman_client_secret: Some("uji-rahasia".to_string()),
        siman_ba_key: Some(BA_KEY.to_string()),
        ..Default::default()
    };
    let mut client = MonsaktiClient::new_with_db(config, std::sync::Arc::new(conn))
        .await
        .expect("client");
    let outcome = fetch_category(
        &mut client,
        &StorageStrategy::Database,
        SimanAssetCategory::Tanah,
        &Stop::never(),
    )
    .await
    .expect("the category run");
    assert_eq!(outcome.ok, 5);

    // The client's connection is still open. From another session, is the lock free?
    let free: bool = db
        .client
        .query_one(
            "SELECT pg_try_advisory_lock(hashtextextended($1, 0))",
            &[&"integrasi.siman_aset:Tanah"],
        )
        .await
        .expect("try the lock")
        .get(0);
    assert!(
        free,
        "the category lock is still held by a connection that is still open"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_daemon_mode_stops_on_sigterm_instead_of_ignoring_it() {
    let db = Db::new().await;
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_scheduler"));
    cmd.env_clear()
        .env("RUST_LOG", "info")
        .env("STORAGE_TYPE", "database")
        .env("DATABASE_URL", &db.url)
        .env("SCHEDULER_ENABLED", "true")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = cmd.spawn().expect("the scheduler binary must start");
    let pid = child.id();
    tokio::time::sleep(Duration::from_millis(2500)).await;
    sigterm(pid);
    let (status, log) = wait_for_exit(child, Duration::from_secs(25)).await;
    assert!(
        status.success() && log.contains("Scheduler stopped successfully"),
        "the daemon did not shut down cleanly on SIGTERM ({status:?}):\n{log}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_category_with_no_marker_is_left_alone_by_the_reclaim() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    // The state of every database before migration 008: rows, and no marker for the category.
    db.client
        .batch_execute(
            "INSERT INTO integrasi.siman_aset (jenis_aset, nup, synced_at) \
             SELECT 'Tanah', 'lama' || g, now() - interval '1 day' FROM generate_series(1, 10) g",
        )
        .await
        .expect("seed");
    mount_siman(&server, 1500, Some(1001)).await;
    let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(!ok, "{log}");
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_aset WHERE nup LIKE 'lama%'")
            .await,
        10,
        "with no marker nothing proves a row is a leftover, so none may be deleted:\n{log}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn one_refused_record_in_a_block_is_found_not_the_whole_block_blamed() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    // Asset 2 of 3 holds a NUL byte, which PostgreSQL refuses: the one statement that carries all
    // three fails, and the rows are then tried one by one.
    mount_siman_shaped(&server, 3, None, None, Some(2)).await;
    let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(!ok, "a refused record must fail the run:\n{log}");
    let st = status(&db, "SIMAN", "aset").await;
    let error = st.error.unwrap_or_default();
    assert!(
        error.contains("1 dari 3 baris gagal"),
        "exactly the one bad row must be counted, not all three: {error}"
    );
    // The incomplete category is discarded as a whole; what matters is that the bad row was found.
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_aset").await,
        0
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn many_rows_go_in_by_the_hundred_and_all_arrive_once() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_siman(&server, 2500, None).await;
    let (ok, log) = scheduler(&db, "siman", siman_env(&server)).await;
    assert!(ok, "{log}");
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.siman_aset").await,
        2500
    );
    assert_eq!(
        db.count("SELECT count(DISTINCT nup) FROM integrasi.siman_aset")
            .await,
        2500,
        "a multi-row statement must not drop or double a row"
    );
}

// ---------------------------------------------------------------------------------------------
// Every run leaves its outcome in integrasi.sync_status
//
// The table existed since migration 002 and nothing wrote it: on staging its six rows still said
// `pending` after months of runs. A failed run left a pod log (one day, cluster access only), and
// `api_log` only holds calls that got an HTTP answer.
// ---------------------------------------------------------------------------------------------

/// One `sync_status` row, as the administrator's page reads it. Timestamps are compared in SQL.
#[derive(Debug)]
struct Status {
    status: String,
    records: i32,
    error: Option<String>,
    completed: i32,
    failed: i32,
    frequency: Option<String>,
    /// `next_sync_scheduled_at`, in Jakarta time, `HH24:MI` and ISO day of week.
    next_wib: Option<String>,
    next_in_future: bool,
    started: bool,
    finished: bool,
    /// `last_success_at` as epoch microseconds, so two reads can be compared exactly.
    success_at: Option<i64>,
}

async fn status(db: &Db, module: &str, endpoint: &str) -> Status {
    let r = db
        .client
        .query_one(
            "SELECT last_sync_status, last_sync_records_count, last_sync_error, \
                    total_syncs_completed, total_syncs_failed, sync_frequency, \
                    to_char(next_sync_scheduled_at AT TIME ZONE 'Asia/Jakarta', 'HH24:MI ID'), \
                    coalesce(next_sync_scheduled_at > now(), false), \
                    last_sync_started_at IS NOT NULL, last_sync_completed_at IS NOT NULL, \
                    (extract(epoch FROM last_success_at) * 1000000)::bigint \
               FROM integrasi.sync_status WHERE module = $1 AND endpoint = $2",
            &[&module, &endpoint],
        )
        .await
        .unwrap_or_else(|e| panic!("sync_status {module}/{endpoint}: {e:?}"));
    Status {
        status: r.get(0),
        records: r.get(1),
        error: r.get(2),
        completed: r.get(3),
        failed: r.get(4),
        frequency: r.get(5),
        next_wib: r.get(6),
        next_in_future: r.get(7),
        started: r.get(8),
        finished: r.get(9),
        success_at: r.get(10),
    }
}

/// The CronJob's schedule as the chart passes it (`_cronjob.tpl`).
fn with_schedule(
    mut env: Vec<(&'static str, String)>,
    schedule: &str,
) -> Vec<(&'static str, String)> {
    env.push(("SYNC_SCHEDULE", schedule.to_string()));
    env.push(("SYNC_TIMEZONE", "Asia/Jakarta".to_string()));
    env
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mysimkari_run_records_its_outcome_and_a_failed_one_keeps_the_last_success() {
    let db = Db::new().await;
    let fresh = status(&db, "MySIMKARI", "satker").await;
    assert_eq!(
        fresh.status, "pending",
        "migration 002 seeds the row: {fresh:?}"
    );

    let server = MockServer::start().await;
    mount_mysimkari(&server, &full_plan()).await;
    let env = with_schedule(mysimkari_env(&server), "0 */6 * * *");
    let (ok, log) = scheduler(&db, "mysimkari", env.clone()).await;
    assert!(ok, "the run failed:\n{log}");

    let satker = status(&db, "MySIMKARI", "satker").await;
    let pegawai = status(&db, "MySIMKARI", "pegawai").await;
    for (what, s) in [("satker", &satker), ("pegawai", &pegawai)] {
        assert_eq!(s.status, "completed", "{what}: {s:?}\n{log}");
        assert!(
            s.started && s.finished && s.success_at.is_some(),
            "{what}: {s:?}"
        );
        assert_eq!(s.error, None, "{what}: {s:?}");
        assert_eq!((s.completed, s.failed), (1, 0), "{what}: {s:?}");
        assert_eq!(
            s.frequency.as_deref(),
            Some("0 */6 * * * Asia/Jakarta"),
            "{what}"
        );
        // The next run is a six-hour mark in Jakarta time, and in the future.
        let next = s.next_wib.clone().unwrap_or_default();
        assert!(
            s.next_in_future
                && ["00:00", "06:00", "12:00", "18:00"]
                    .iter()
                    .any(|t| next.starts_with(t)),
            "{what}: next run {next:?} is not the next six-hour mark: {s:?}"
        );
    }
    // Rows in the tables the application reads: 7 satker, 14 active employees.
    assert_eq!(satker.records, 7, "{satker:?}");
    assert_eq!(pegawai.records, 14, "{pegawai:?}");
    // Another source's row is not touched by this run.
    assert_eq!(status(&db, "SIMAN", "aset").await.status, "pending");

    // The next run cannot read the roster of satker 9003.
    let mut plan = full_plan();
    plan[2].1 = None;
    mount_mysimkari(&server, &plan).await;
    let (ok, log) = scheduler(&db, "mysimkari", env).await;
    assert!(!ok, "a run with an unreadable roster exited 0:\n{log}");

    let after = status(&db, "MySIMKARI", "pegawai").await;
    assert_eq!(after.status, "failed", "{after:?}\n{log}");
    let reason = after.error.clone().unwrap_or_default();
    assert!(
        reason.contains("9003"),
        "the reason must name what failed, it says: {reason:?}"
    );
    assert_eq!((after.completed, after.failed), (1, 1), "{after:?}");
    // How old the data is that the application reads is still known.
    assert_eq!(after.success_at, pegawai.success_at, "{after:?}");
    assert_eq!(
        after.records, 14,
        "nobody was retired, so 14 remain: {after:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_siman_run_that_never_got_an_answer_is_recorded_too() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_siman(&server, 3, None).await;
    let env = with_schedule(siman_env(&server), "0 4 * * 0");
    let (ok, log) = scheduler(&db, "siman", env.clone()).await;
    assert!(ok, "the run failed:\n{log}");
    let done = status(&db, "SIMAN", "aset").await;
    assert_eq!(done.status, "completed", "{done:?}\n{log}");
    assert_eq!(done.records, 3, "{done:?}");
    assert_eq!(
        done.next_wib.as_deref(),
        Some("04:00 7"),
        "SIMAN runs Sunday 04:00 Jakarta time: {done:?}"
    );

    // The token service cannot be reached: no HTTP answer, so api_log gets nothing.
    let api_log_before = db.count("SELECT count(*) FROM integrasi.api_log").await;
    let mut env = env;
    for (k, v) in env.iter_mut() {
        if *k == "SIMAN_TOKEN_URL" {
            *v = "http://127.0.0.1:9/connect/token".to_string();
        }
    }
    let (ok, log) = scheduler(&db, "siman", env).await;
    assert!(!ok, "a run that reached no token service exited 0:\n{log}");
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.api_log").await,
        api_log_before,
        "this failure is the kind api_log never saw"
    );

    let failed = status(&db, "SIMAN", "aset").await;
    assert_eq!(failed.status, "failed", "{failed:?}\n{log}");
    assert!(
        failed
            .error
            .as_deref()
            .is_some_and(|e| e.contains("error sending request")),
        "the reason must say the request could not be sent: {failed:?}"
    );
    assert_eq!(failed.success_at, done.success_at);
    assert_eq!(
        failed.records, 3,
        "the last complete copy is still there: {failed:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_one_shot_run_logs_no_error_about_a_scheduler_it_never_used() {
    // `--source <x>` used to build the daemon's cron engine anyway. Its notification tasks then
    // logged `ERROR Error receiving Closed` when the process exited, in 10 of 15 failed runs
    // measured on 2026-11-13: an ERROR line about nothing, in the one log an operator reads when a
    // sync fails. Ten runs: on the old code the chance that none of them shows it is about
    // (1/3)^10.
    let db = Db::new().await;
    let server = MockServer::start().await;
    let mut env = siman_env(&server);
    for (k, v) in env.iter_mut() {
        if *k == "SIMAN_TOKEN_URL" {
            *v = "http://127.0.0.1:9/connect/token".to_string();
        }
    }
    for run in 1..=10 {
        let (ok, log) = scheduler(&db, "siman", env.clone()).await;
        assert!(
            !ok,
            "run {run}: a run that reached no token service exited 0:\n{log}"
        );
        assert!(
            !log.contains("Error receiving"),
            "run {run} logged an error from the unused cron engine:\n{log}"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Satker turunan: the Adhyaksa hospitals are their own satker, not part of the Kejaksaan Agung.
// ---------------------------------------------------------------------------------------------

/// MySIMKARI folds the hospitals into the central satker `00`. One satker, whose roster is the
/// given employees.
async fn mount_pusat(server: &MockServer, roster: Vec<Value>) {
    server.reset().await;
    let mut induk = satker(1);
    induk["kode_satker"] = json!("00");
    induk["nama_satker"] = json!("KEJAKSAAN AGUNG");
    induk["tipe_satker"] = json!("Kejaksaan Agung");
    Mock::given(method("GET"))
        .and(path("/get-satker"))
        .and(header(
            "Authorization",
            format!("Bearer {SATKER_TOKEN}").as_str(),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(envelope(json!([induk]))))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/pegawai-satker/{}", satker_id(1))))
        .and(header(
            "Authorization",
            format!("Bearer {PEGAWAI_TOKEN}").as_str(),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(envelope(json!(roster))))
        .mount(server)
        .await;
}

fn dengan_jabatan(k: u32, jabatan: &str) -> Value {
    let mut p = pegawai(1, k);
    p["jabatan"] = json!(jabatan);
    p
}

async fn satker_of(db: &Db, k: u32) -> String {
    db.text(&format!(
        "SELECT s.kode_satker FROM integrasi.mysimkari_pegawai p \
         JOIN integrasi.mysimkari_satker s ON s.api_id = p.satker_id WHERE p.nip = '{}'",
        nip(1, k)
    ))
    .await
    .expect("the employee must belong to a known satker")
}

#[tokio::test(flavor = "multi_thread")]
async fn each_adhyaksa_hospital_becomes_its_own_satker_and_the_rest_stay_in_the_central_one() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    let roster = || {
        vec![
            dengan_jabatan(1, "Dokter Ahli Muda pada Rumah Sakit Adhyaksa Jakarta"),
            dengan_jabatan(2, "Perawat Ahli Pertama pada RSU Adhyaksa Jawa Timur"),
            dengan_jabatan(
                3,
                "Kepala Seksi Keperawatan pada Bidang Pelayanan Medik Rumah Sakit Adhyaksa Banten",
            ),
            // Which hospital is not stated: it cannot be told, so it stays where it is.
            dengan_jabatan(4, "Analis pada Rumah Sakit Adhyaksa"),
            dengan_jabatan(
                5,
                "Dokter Gigi pada Klinik Adhyaksa Pusat Kesehatan Yustisial Kejaksaan Agung",
            ),
            dengan_jabatan(6, "Penata Laksana Barang pada Biro Perlengkapan"),
        ]
    };
    mount_mysimkari(&server, &vec![]).await;
    mount_pusat(&server, roster()).await;

    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "the sync failed:\n{log}");

    assert_eq!(
        satker_of(&db, 1).await,
        "626351",
        "Rumah Sakit Adhyaksa Jakarta"
    );
    assert_eq!(satker_of(&db, 2).await, "691160", "RSU Adhyaksa Jawa Timur");
    assert_eq!(
        satker_of(&db, 3).await,
        "626352",
        "Rumah Sakit Adhyaksa Banten"
    );
    for k in [4, 5, 6] {
        assert_eq!(
            satker_of(&db, k).await,
            "005016",
            "employee {k} cannot be placed in a hospital for certain, so it goes to the catch-all \
             (Jaksa Agung Muda Bidang Pembinaan), never to a hospital"
        );
    }
    // The hospital is an ordinary satker row below the central one, so readers need no special case.
    assert_eq!(
        db.count(
            "SELECT count(*) FROM integrasi.mysimkari_satker h \
             JOIN integrasi.mysimkari_satker p ON p.api_id = h.parent_id AND p.kode_satker = '00' \
             WHERE h.kode_satker IN ('626351', '691160', '626352')"
        )
        .await,
        3
    );
    // Each hospital's assets are its own, and the central satker holds none of them.
    let kode_aset = |kd: &str| {
        format!("SELECT kode_satker FROM integrasi.v_satker_code_map WHERE kdsatker_keu = '{kd}'")
    };
    assert_eq!(
        db.text(&kode_aset("006010100626351000KD")).await.as_deref(),
        Some("626351")
    );
    assert_eq!(
        db.text(&kode_aset("006012900626352000KD")).await.as_deref(),
        Some("626352")
    );
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.v_satker_code_map WHERE kode_satker = '00'")
            .await,
        0
    );

    // A second sync puts every employee back under the parent before the split is applied again;
    // the end state must be the same, not "whoever the last upsert touched".
    mount_pusat(&server, roster()).await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "the second sync failed:\n{log}");
    assert_eq!(satker_of(&db, 1).await, "626351");
    assert_eq!(satker_of(&db, 4).await, "005016");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_employee_whose_post_no_longer_names_a_hospital_goes_back_to_the_parent() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_pusat(
        &server,
        vec![dengan_jabatan(
            1,
            "Dokter Ahli Muda pada Rumah Sakit Adhyaksa Jakarta",
        )],
    )
    .await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "the sync failed:\n{log}");
    assert_eq!(satker_of(&db, 1).await, "626351");

    mount_pusat(
        &server,
        vec![dengan_jabatan(
            1,
            "Penata Laksana Barang pada Biro Perlengkapan",
        )],
    )
    .await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "the second sync failed:\n{log}");
    assert_eq!(
        satker_of(&db, 1).await,
        "005016",
        "a mutation is applied straight away: nobody keeps a hospital they have left"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_satker_that_mysimkari_itself_delivers_is_never_overwritten_by_the_derived_one() {
    let db = Db::new().await;
    db.client
        .batch_execute(
            "INSERT INTO integrasi.mysimkari_satker (api_id, kode_satker, nama_satker, tipe_satker) \
             VALUES ('uji-induk', '00', 'KEJAKSAAN AGUNG', 'Kejaksaan Agung'), \
                    ('dari-api', '626351', 'NAMA RESMI DARI API', 'Rumah Sakit Resmi')",
        )
        .await
        .unwrap();
    db.client
        .batch_execute("SELECT * FROM integrasi.terapkan_satker_turunan()")
        .await
        .unwrap();
    assert_eq!(
        db.text("SELECT nama_satker FROM integrasi.mysimkari_satker WHERE kode_satker = '626351'")
            .await
            .as_deref(),
        Some("NAMA RESMI DARI API"),
        "the row MySIMKARI delivered is the truth"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_split_works_on_a_database_whose_ids_were_loaded_ahead_of_the_sequence() {
    // A seed or a restored copy inserts rows with explicit ids and leaves the sequence behind
    // (staging has 4 such sequences). The first row the split inserts then takes id 1 again and collides on the key.
    let db = Db::new().await;
    db.client
        .batch_execute(
            "INSERT INTO integrasi.mysimkari_satker (id, api_id, kode_satker, nama_satker, tipe_satker) \
             VALUES (1, 'uji-induk', '00', 'KEJAKSAAN AGUNG', 'Kejaksaan Agung'), \
                    (2, 'uji-lain', '99.01', 'SATKER LAIN', 'Kejaksaan Negeri'), \
                    (3, 'uji-lain-2', '99.02', 'SATKER LAIN 2', 'Kejaksaan Negeri')",
        )
        .await
        .unwrap();
    db.client
        .batch_execute("SELECT * FROM integrasi.terapkan_satker_turunan()")
        .await
        .expect("the split must not depend on the sequence being ahead of the data");
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.mysimkari_satker WHERE api_id LIKE 'turunan-%'")
            .await,
        db.count("SELECT count(*) FROM integrasi.satker_turunan")
            .await,
        "every rule becomes a satker, whatever the sequence said"
    );
}

// ---------------------------------------------------------------------------------------------
// Mutasi pegawai: what changed between two pulls is recorded, and only that.
// ---------------------------------------------------------------------------------------------

async fn mutasi(db: &Db, nip: &str) -> Vec<String> {
    db.client
        .query(
            "SELECT jenis || ':' || coalesce(satker_dari, '-') || '>' || coalesce(satker_ke, '-') \
             FROM integrasi.pegawai_mutasi WHERE nip = $1 ORDER BY id",
            &[&nip],
        )
        .await
        .unwrap()
        .iter()
        .map(|r| r.get::<_, String>(0))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pull_records_who_moved_changed_post_left_or_came_back_and_nothing_else() {
    let db = Db::new().await;
    let server = MockServer::start().await;

    // Pull 1: the baseline. Forty-odd thousand "new" employees are not mutations.
    mount_mysimkari(&server, &full_plan()).await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "the first sync failed:\n{log}");
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.pegawai_mutasi")
            .await,
        0,
        "the first pull is a baseline, not 14 'new' employees"
    );

    // Pull 2: (1,2) is gone, (1,3) is new, (2,1) moved to satker 3, (3,1) has another post.
    let mut plan: Plan = full_plan();
    plan[0].1 = Some(vec![pegawai(1, 1), pegawai(1, 3)]);
    plan[1].1 = Some(vec![pegawai(2, 2)]);
    let mut dipindah = pegawai(2, 1);
    dipindah["jabatan"] = json!("Pengadministrasi Uji");
    plan[2].1 = Some(vec![
        dipindah,
        {
            let mut p = pegawai(3, 1);
            p["jabatan"] = json!("Kepala Subbagian Uji");
            p
        },
        pegawai(3, 2),
    ]);
    mount_mysimkari(&server, &plan).await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "the second sync failed:\n{log}");

    assert_eq!(mutasi(&db, &nip(1, 2)).await, vec!["nonaktif:99.01>99.01"]);
    assert_eq!(mutasi(&db, &nip(1, 3)).await, vec!["baru:->99.01"]);
    assert_eq!(
        mutasi(&db, &nip(2, 1)).await,
        vec!["pindah_satker:99.02>99.03"]
    );
    assert_eq!(
        mutasi(&db, &nip(3, 1)).await,
        vec!["ganti_jabatan:99.03>99.03"]
    );
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.pegawai_mutasi")
            .await,
        4,
        "exactly the four changes, nothing for the ten employees who did not change"
    );

    // The same pull again records nothing.
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "the third sync failed:\n{log}");
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.pegawai_mutasi")
            .await,
        4
    );

    // Pull 4: (1,2) is back.
    plan[0].1 = Some(vec![pegawai(1, 1), pegawai(1, 2), pegawai(1, 3)]);
    mount_mysimkari(&server, &plan).await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "the fourth sync failed:\n{log}");
    assert_eq!(
        mutasi(&db, &nip(1, 2)).await,
        vec!["nonaktif:99.01>99.01", "aktif_kembali:99.01>99.01"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_hospital_split_is_not_recorded_as_a_move_on_every_pull() {
    // Every pull puts the hospital staff back under the central satker and the split moves them out
    // again. Compared before the split they would be thousands of moves per pull; compared after it,
    // none.
    let db = Db::new().await;
    let server = MockServer::start().await;
    let roster = || {
        vec![dengan_jabatan(
            1,
            "Dokter Ahli Muda pada Rumah Sakit Adhyaksa Jakarta",
        )]
    };
    mount_pusat(&server, roster()).await;
    for run in 1..=3 {
        let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
        assert!(ok, "sync {run} failed:\n{log}");
        assert_eq!(
            db.count("SELECT count(*) FROM integrasi.pegawai_mutasi")
                .await,
            0,
            "after pull {run}, the staff of a derived satker must not show up as moving"
        );
    }

    // A move BETWEEN two hospitals is a real one, and is recorded under the hospitals' own codes:
    // were the pull compared before the split, both ends would read "00" and nothing would show.
    mount_pusat(
        &server,
        vec![dengan_jabatan(
            1,
            "Dokter Ahli Muda pada Rumah Sakit Adhyaksa Banten",
        )],
    )
    .await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "the sync after the transfer failed:\n{log}");
    assert_eq!(
        mutasi(&db, &nip(1, 1)).await.first().map(String::as_str),
        Some("pindah_satker:626351>626352")
    );
}

// ---------------------------------------------------------------------------------------------
// Unit pusat dan atase: each central unit is its own satker, by bidang; the rest go to Pembinaan.
// ---------------------------------------------------------------------------------------------

fn dengan(k: u32, jabatan: &str, bidang: Value) -> Value {
    let mut p = pegawai(1, k);
    p["jabatan"] = json!(jabatan);
    p["bidang"] = bidang;
    p
}

#[tokio::test(flavor = "multi_thread")]
async fn each_central_unit_gets_its_own_employees_and_the_unplaced_go_to_pembinaan() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    let roster = || {
        vec![
            dengan(1, "Jaksa Ahli Muda", json!("PIDSUS")),
            dengan(2, "Jaksa Ahli Pertama", json!("Intelijen")),
            dengan(
                3,
                "Analis",
                json!("PUSAT MANAJEMEN, PENELUSURAN, DAN PERAMPASAN ASET"),
            ),
            dengan(4, "Staf Ahli Jaksa Agung", json!("STAF AHLI")),
            dengan(5, "Pengadministrasi", Value::Null),
            dengan(6, "Pengadministrasi", json!("PEMBINAAN")),
            // The hospital is named in the post and beats the bidang.
            dengan(
                7,
                "Dokter Ahli Muda pada Rumah Sakit Adhyaksa Banten",
                json!("PIDSUS"),
            ),
            // The four attaches have bidang PEMBINAAN: their post is the more specific fact.
            dengan(
                8,
                "ATASE KEJAKSAAN KBRI BANGKOK PADA KEMENLU RI",
                json!("PEMBINAAN"),
            ),
            dengan(
                9,
                "Jaksa Ahli Madya / Jaksa Utama Pratama pada Jaksa Agung Muda Bidang Pembinaan Kejaksaan Agung (ATASE HUKUM KEDUBES RI DI RIYADH PADA KEMENLU RI)",
                json!("PEMBINAAN"),
            ),
            dengan(
                10,
                "Jaksa Ahli Madya pada Jaksa Agung Muda Bidang Pembinaan (Jaksa ditugaskan pada Kementerian Luar Negeri sebagai Atase Kejaksaan pada Kedutaan Besar Republik Indonesia di Singapura)",
                json!("PEMBINAAN"),
            ),
            dengan(
                11,
                "STAFTEKNIS KEJAKSAAN DI HONGKONG PADA KEMENLU RI",
                json!("PEMBINAAN"),
            ),
        ]
    };
    mount_mysimkari(&server, &vec![]).await;
    mount_pusat(&server, roster()).await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "the sync failed:\n{log}");

    let expected = [
        (1, "419344", "PIDSUS goes to Jaksa Agung Muda Pidsus"),
        (2, "419345", "the bidang is compared in upper case"),
        (3, "691270", "the asset-recovery family is one unit"),
        (4, "005016", "an unknown bidang goes to Pembinaan"),
        (5, "005016", "no bidang at all goes to Pembinaan"),
        (6, "005016", "PEMBINAAN is Pembinaan"),
        (
            7,
            "626352",
            "the hospital named in the post beats the bidang",
        ),
        (8, "009120", "attache Bangkok"),
        (9, "419347", "attache Riyadh"),
        (10, "417024", "attache Singapura"),
        (11, "009137", "staff of the Hong Kong post"),
    ];
    for (k, kode, why) in expected {
        assert_eq!(satker_of(&db, k).await, kode, "employee {k}: {why}");
    }
    // Their assets follow: every unit has its own finance code, and the central satker holds none.
    assert_eq!(
        db.text("SELECT kode_satker FROM integrasi.v_satker_code_map WHERE kdsatker_keu = '006010199419344000KP'")
            .await
            .as_deref(),
        Some("419344")
    );
    assert_eq!(
        db.count("SELECT count(*) FROM integrasi.v_satker_code_map WHERE kode_satker = '00'")
            .await,
        0
    );

    // A second pull (everybody back under the parent first) ends in the same place.
    mount_pusat(&server, roster()).await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "the second sync failed:\n{log}");
    for (k, kode, why) in expected {
        assert_eq!(
            satker_of(&db, k).await,
            kode,
            "after a second pull, employee {k}: {why}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_employee_who_changes_bidang_changes_unit_and_it_is_recorded() {
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_pusat(&server, vec![dengan(1, "Jaksa", json!("PIDSUS"))]).await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "the sync failed:\n{log}");
    assert_eq!(satker_of(&db, 1).await, "419344");

    mount_pusat(&server, vec![dengan(1, "Jaksa", json!("PIDUM"))]).await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "the second sync failed:\n{log}");
    assert_eq!(satker_of(&db, 1).await, "418326");
    assert_eq!(
        mutasi(&db, &nip(1, 1)).await.first().map(String::as_str),
        Some("pindah_satker:419344>418326")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_rule_applies_to_employees_already_in_a_unit_without_waiting_for_a_pull() {
    // A migration that adds or edits a unit runs with no pull behind it, so the employees it must
    // move are not under the parent but in another derived unit.
    let db = Db::new().await;
    let server = MockServer::start().await;
    mount_pusat(&server, vec![dengan(1, "Jaksa", json!("PIDSUS"))]).await;
    let (ok, log) = scheduler(&db, "mysimkari", mysimkari_env(&server)).await;
    assert!(ok, "the sync failed:\n{log}");
    assert_eq!(satker_of(&db, 1).await, "419344");

    db.client
        .batch_execute(
            "UPDATE integrasi.satker_turunan SET bidang = ARRAY['TIDAK-ADA'] WHERE kode_satker = '419344'; \
             SELECT * FROM integrasi.terapkan_satker_turunan()",
        )
        .await
        .unwrap();
    assert_eq!(
        satker_of(&db, 1).await,
        "005016",
        "the rule no longer matches, so the employee moves on at once"
    );
}
