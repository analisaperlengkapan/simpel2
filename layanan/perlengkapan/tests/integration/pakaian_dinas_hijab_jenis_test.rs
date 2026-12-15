//! Pilihan hijab menurut jenis pakaian dinas (V023).
//!
//! Dulu setiap pegawai perempuan selalu ditanya "Berhijab (Y/T)" di layar dan di Excel, apa pun
//! pakaian yang diminta kampanye. Kini referensi jenis membawa tanda `ada_pilihan_hijab`, tanda itu
//! dibekukan ke pakaian kampanye saat kampanye dibuat, dan kolom itu ada hanya bila kampanye memuat
//! jenis bertanda. Jawabannya tetap satu per pegawai.

use super::pakaian_dinas_pengisian_test::{
    ADMIN, OPERATOR, PUSAT, SATKER_A, SATKER_B, get, periode_berjalan, post, put,
};
use crate::common::{setup_test_app, teardown_test_db};
use axum_test::TestServer;
use layanan_perlengkapan::pakaian_dinas::xlsx_ukuran::baca_lembar;
use serde_json::{Value, json};

/// Pegawai perempuan satker SKR002 pada data uji bersama.
const NIP_P: &str = "19800101000000002";

async fn buat_jenis(server: &TestServer, nama: &str, tanda: Option<bool>) -> String {
    let mut badan = json!({"nama": nama, "deskripsi": null, "is_active": true});
    if let Some(t) = tanda {
        badan["ada_pilihan_hijab"] = json!(t);
    }
    let res = post(
        server,
        "/pakaian-dinas/jenis",
        "admin",
        ADMIN,
        SATKER_A,
        badan,
    )
    .await;
    assert_eq!(res.status_code(), 201, "buat jenis: {:?}", res.text());
    res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn ubah_jenis(server: &TestServer, id: &str, badan: Value) -> Value {
    let res = put(
        server,
        &format!("/pakaian-dinas/jenis/{id}"),
        "admin",
        ADMIN,
        SATKER_A,
        badan,
    )
    .await;
    assert_eq!(res.status_code(), 200, "ubah jenis: {:?}", res.text());
    res.json::<Value>()["data"].clone()
}

/// Kampanye untuk `jenis_id` dengan satu kolom BAJU, menyasar SKR001 dan SKR002.
/// Mengembalikan `(pengajuan_id, pakaian_id)`.
async fn buat_kampanye_jenis(server: &TestServer, jenis_id: &str, nama: &str) -> (String, String) {
    let res = post(
        server,
        "/pakaian-dinas/spesifikasi",
        "admin",
        ADMIN,
        SATKER_A,
        json!({
            "jenis_pakaian_dinas_id": jenis_id, "nama": format!("Baju {nama}"),
            "gender": "SEMUA", "ukuran_group": "BAJU", "is_active": true
        }),
    )
    .await;
    assert_eq!(res.status_code(), 201, "buat spesifikasi: {:?}", res.text());
    let spesifikasi_id = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (mulai, selesai) = periode_berjalan();
    let res = post(
        server,
        "/pakaian-dinas/pengajuan",
        "validator_pusat",
        PUSAT,
        SATKER_A,
        json!({
            "nama": format!("Kampanye {nama}"), "tgl_mulai": mulai, "tgl_selesai": selesai,
            "is_reguler": true, "tahun": 2026, "pilihan_satker": "sebagian",
            "jenis_pakaian_dinas_id": jenis_id, "spesifikasi_ids": [spesifikasi_id],
            "satker_ids": [SATKER_A, SATKER_B]
        }),
    )
    .await;
    assert_eq!(res.status_code(), 201, "buat pengajuan: {:?}", res.text());
    let pengajuan_id = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let roster = roster(server, &pengajuan_id, SATKER_B).await;
    let pakaian_id = roster["pakaian"][0]["id"].as_str().unwrap().to_string();
    (pengajuan_id, pakaian_id)
}

async fn roster(server: &TestServer, pengajuan_id: &str, satker: &str) -> Value {
    let res = get(
        server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{satker}/pegawai"),
        "operator_satker",
        OPERATOR,
        satker,
    )
    .await;
    assert_eq!(res.status_code(), 200, "roster: {:?}", res.text());
    res.json::<Value>()["data"].clone()
}

async fn simpan(server: &TestServer, pengajuan_id: &str, pakaian_id: &str, hijab: bool) {
    let res = put(
        server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{SATKER_B}/pegawai/{NIP_P}"),
        "operator_satker",
        OPERATOR,
        SATKER_B,
        json!({"with_hijab": hijab, "ukuran": [{"pakaian_id": pakaian_id, "ukuran": "L"}]}),
    )
    .await;
    assert_eq!(res.status_code(), 200, "simpan ukuran: {:?}", res.text());
}

fn pegawai_p(roster: &Value) -> Value {
    roster["pegawai"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["nip"].as_str() == Some(NIP_P))
        .expect("pegawai perempuan uji ada di roster")
        .clone()
}

#[tokio::test]
async fn jenis_menawarkan_hijab_secara_bawaan_dan_menyunting_tanpa_menyebut_tanda_tak_mengubahnya()
{
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);

    // Tak disebut saat dibuat = TIDAK menawarkan: pertanyaan "Berhijab" bawaan dipensiunkan (V030), jadi
    // jenis baru tak menghidupkannya kembali (bawaan sama dengan bawaan kolom di V030).
    let id = buat_jenis(&server, "PDH", None).await;
    let res = get(
        &server,
        &format!("/pakaian-dinas/jenis/{id}"),
        "admin",
        ADMIN,
        SATKER_A,
    )
    .await;
    assert_eq!(
        res.json::<Value>()["data"]["ada_pilihan_hijab"],
        json!(false)
    );

    // Menyalakannya secara tegas lalu mematikannya, dan menyunting nama TANPA menyebut tanda: tanda tak
    // boleh berubah (klien lama yang tak mengenal kolom ini akan menimpanya diam-diam).
    let d = ubah_jenis(
        &server,
        &id,
        json!({"nama": "PDH", "is_active": true, "ada_pilihan_hijab": true}),
    )
    .await;
    assert_eq!(d["ada_pilihan_hijab"], json!(true));
    let d = ubah_jenis(
        &server,
        &id,
        json!({"nama": "PDH", "is_active": true, "ada_pilihan_hijab": false}),
    )
    .await;
    assert_eq!(d["ada_pilihan_hijab"], json!(false));
    let d = ubah_jenis(&server, &id, json!({"nama": "PDH Baru", "is_active": true})).await;
    assert_eq!(
        d["ada_pilihan_hijab"],
        json!(false),
        "menyunting tanpa menyebut tanda tak mengubahnya"
    );
    assert_eq!(d["nama"], json!("PDH Baru"));
    let d = ubah_jenis(
        &server,
        &id,
        json!({"nama": "PDH Baru", "is_active": true, "ada_pilihan_hijab": true}),
    )
    .await;
    assert_eq!(d["ada_pilihan_hijab"], json!(true));

    // Daftar membawa tandanya, dan jenis yang dibuat mati membawanya mati.
    let mati = buat_jenis(&server, "PDL", Some(false)).await;
    let res = get(
        &server,
        "/pakaian-dinas/jenis?per_page=100",
        "admin",
        ADMIN,
        SATKER_A,
    )
    .await;
    let daftar = res.json::<Value>()["data"].clone();
    let baris = |id: &str| {
        daftar
            .as_array()
            .or_else(|| daftar["items"].as_array())
            .expect("daftar jenis")
            .iter()
            .find(|j| j["id"].as_str() == Some(id))
            .cloned()
            .expect("jenis ada di daftar")
    };
    assert_eq!(baris(&mati)["ada_pilihan_hijab"], json!(false));
    assert_eq!(baris(&id)["ada_pilihan_hijab"], json!(true));

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn kampanye_membekukan_tanda_jenisnya_dan_menyunting_referensi_tak_mengubah_kampanye_berjalan()
 {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let jenis = buat_jenis(&server, "PDL", Some(false)).await;
    let (lama, _) = buat_kampanye_jenis(&server, &jenis, "lama").await;
    let r = roster(&server, &lama, SATKER_B).await;
    assert_eq!(r["pakaian"][0]["jenis_ada_pilihan_hijab"], json!(false));

    // Admin menyalakan tandanya: kampanye yang sudah jalan tetap seperti saat dibuat...
    ubah_jenis(
        &server,
        &jenis,
        json!({"nama": "PDL", "is_active": true, "ada_pilihan_hijab": true}),
    )
    .await;
    let r = roster(&server, &lama, SATKER_B).await;
    assert_eq!(
        r["pakaian"][0]["jenis_ada_pilihan_hijab"],
        json!(false),
        "dibekukan"
    );

    // ...dan kampanye baru dari jenis yang sama membawa nilai yang sekarang.
    let (baru, _) = buat_kampanye_jenis(&server, &jenis, "baru").await;
    let r = roster(&server, &baru, SATKER_B).await;
    assert_eq!(r["pakaian"][0]["jenis_ada_pilihan_hijab"], json!(true));

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn jawaban_hijab_hanya_tersimpan_bila_kampanye_menawarkannya() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);

    let tanpa = buat_jenis(&server, "PDL", Some(false)).await;
    let (k_tanpa, p_tanpa) = buat_kampanye_jenis(&server, &tanpa, "tanpa").await;
    // Klien yang masih mengirim with_hijab: true untuk kampanye tanpa pilihan itu tak membuat
    // jawaban gaib: ukurannya tersimpan, hijabnya tidak.
    simpan(&server, &k_tanpa, &p_tanpa, true).await;
    let p = pegawai_p(&roster(&server, &k_tanpa, SATKER_B).await);
    assert_eq!(p["sudah_diisi"], json!(true));
    assert_eq!(
        p["with_hijab"],
        json!(false),
        "tak ada pilihan hijab pada kampanye ini"
    );

    let dengan = buat_jenis(&server, "PDH", Some(true)).await;
    let (k_dengan, p_dengan) = buat_kampanye_jenis(&server, &dengan, "dengan").await;
    simpan(&server, &k_dengan, &p_dengan, true).await;
    let p = pegawai_p(&roster(&server, &k_dengan, SATKER_B).await);
    assert_eq!(
        p["with_hijab"],
        json!(true),
        "kampanye yang menawarkannya menyimpan jawabannya"
    );
    simpan(&server, &k_dengan, &p_dengan, false).await;
    let p = pegawai_p(&roster(&server, &k_dengan, SATKER_B).await);
    assert_eq!(p["with_hijab"], json!(false));

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn templat_excel_memuat_kolom_berhijab_hanya_bila_kampanye_menawarkannya() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let unduh = |id: String| {
        let server = &server;
        async move {
            let r = get(
                server,
                &format!("/pakaian-dinas/pengajuan/{id}/satker/{SATKER_B}/ukuran-excel"),
                "operator_satker",
                OPERATOR,
                SATKER_B,
            )
            .await;
            assert_eq!(r.status_code(), 200, "unduh templat: {}", r.text());
            baca_lembar(r.as_bytes()).expect("templat dapat dibaca kembali")[0]
                .sel
                .clone()
        }
    };

    let tanpa = buat_jenis(&server, "PDL", Some(false)).await;
    let (k_tanpa, _) = buat_kampanye_jenis(&server, &tanpa, "tanpa").await;
    let kepala = unduh(k_tanpa).await;
    assert_eq!(kepala[..3], ["NIP", "Nama", "Jenis Kelamin"]);
    assert!(
        !kepala.iter().any(|k| k.to_lowercase().contains("hijab")),
        "tanpa pilihan hijab tak ada kolomnya: {kepala:?}"
    );
    assert_eq!(
        kepala[3], "Baju tanpa",
        "kolom pakaian mulai di kolom keempat"
    );

    let dengan = buat_jenis(&server, "PDH", Some(true)).await;
    let (k_dengan, _) = buat_kampanye_jenis(&server, &dengan, "dengan").await;
    let kepala = unduh(k_dengan).await;
    assert_eq!(kepala[3], "Berhijab (Y/T)");
    assert_eq!(kepala[4], "Baju dengan");

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn saklar_hijab_hanya_menulis_tandanya_dan_tak_mengaktifkan_kembali_jenis_nonaktif() {
    // Master Data memungkinkan admin menonaktifkan sebuah jenis. Saklar di daftar jenis dulu memakai
    // PUT seluruh-catatan yang bawaan `is_active`-nya `true`, jadi menyalakan hijab pada jenis yang
    // dinonaktifkan mengaktifkannya kembali diam-diam.
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let res = post(
        &server,
        "/pakaian-dinas/jenis",
        "admin",
        ADMIN,
        SATKER_A,
        json!({"nama": "PDL", "deskripsi": "Pakaian Dinas Lapangan", "is_active": true}),
    )
    .await;
    assert_eq!(res.status_code(), 201, "{:?}", res.text());
    let id = res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    // Dinonaktifkan lewat kontrak PUT penuh yang ada (tak berubah).
    let d = ubah_jenis(
        &server,
        &id,
        json!({"nama": "PDL", "deskripsi": "Pakaian Dinas Lapangan", "is_active": false}),
    )
    .await;
    assert_eq!(d["is_active"], json!(false));

    let jalur = format!("/pakaian-dinas/jenis/{id}/pilihan-hijab");
    let res = put(
        &server,
        &jalur,
        "admin",
        ADMIN,
        SATKER_A,
        json!({"ada_pilihan_hijab": false}),
    )
    .await;
    assert_eq!(res.status_code(), 200, "{:?}", res.text());
    let d = res.json::<Value>()["data"].clone();
    assert_eq!(d["ada_pilihan_hijab"], json!(false));
    assert_eq!(
        d["is_active"],
        json!(false),
        "jenis nonaktif tetap nonaktif"
    );
    assert_eq!(d["nama"], json!("PDL"));
    assert_eq!(d["deskripsi"], json!("Pakaian Dinas Lapangan"));

    // Yang tersimpan, bukan hanya jawabannya.
    let res = get(
        &server,
        &format!("/pakaian-dinas/jenis/{id}"),
        "admin",
        ADMIN,
        SATKER_A,
    )
    .await;
    let d = res.json::<Value>()["data"].clone();
    assert_eq!(
        (d["is_active"].clone(), d["ada_pilihan_hijab"].clone()),
        (json!(false), json!(false))
    );

    // Menyalakan lagi pun tak menyentuh status aktifnya.
    let res = put(
        &server,
        &jalur,
        "admin",
        ADMIN,
        SATKER_A,
        json!({"ada_pilihan_hijab": true}),
    )
    .await;
    let d = res.json::<Value>()["data"].clone();
    assert_eq!(
        (d["is_active"].clone(), d["ada_pilihan_hijab"].clone()),
        (json!(false), json!(true))
    );

    // Hanya admin; jenis yang tak ada = 404; badan tanpa tanda ditolak.
    let res = put(
        &server,
        &jalur,
        "validator_pusat",
        PUSAT,
        SATKER_A,
        json!({"ada_pilihan_hijab": false}),
    )
    .await;
    assert_eq!(res.status_code(), 403, "{:?}", res.text());
    let res = put(
        &server,
        "/pakaian-dinas/jenis/00000000-0000-4000-8000-000000000999/pilihan-hijab",
        "admin",
        ADMIN,
        SATKER_A,
        json!({"ada_pilihan_hijab": false}),
    )
    .await;
    assert_eq!(res.status_code(), 404, "{:?}", res.text());
    let res = put(&server, &jalur, "admin", ADMIN, SATKER_A, json!({})).await;
    assert!(
        res.status_code().is_client_error(),
        "badan tanpa tanda ditolak: {:?}",
        res.text()
    );

    teardown_test_db(&db_name).await;
}

/// V030 mematikan pertanyaan "Berhijab" bawaan pada kampanye yang sudah berjalan tanpa menghapus jawaban yang
/// tersimpan. Mengubah ukuran sesudahnya tak boleh menimpa jawaban itu dengan "Tidak" (klien tak lagi
/// mengirimnya).
#[tokio::test]
async fn a_size_edit_keeps_a_saved_hijab_answer_once_the_campaign_stops_offering_it() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let jenis = buat_jenis(&server, "PDH", Some(true)).await;
    let (kampanye, pakaian) = buat_kampanye_jenis(&server, &jenis, "lama").await;
    simpan(&server, &kampanye, &pakaian, true).await;
    assert_eq!(
        pegawai_p(&roster(&server, &kampanye, SATKER_B).await)["with_hijab"],
        json!(true)
    );

    // Yang dilakukan V030 pada kampanye yang sudah ada.
    let id: uuid::Uuid = kampanye.parse().unwrap();
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "UPDATE perlengkapan.pengajuan_pakaian_dinas_pakaian SET jenis_ada_pilihan_hijab = false
              WHERE pengajuan_id = $1",
            &[&id],
        )
        .await
        .unwrap();

    // Ukuran diubah dari L ke M; klien mengirim with_hijab=false karena tak lagi menampilkan pertanyaannya.
    let res = put(
        &server,
        &format!("/pakaian-dinas/pengajuan/{kampanye}/satker/{SATKER_B}/pegawai/{NIP_P}"),
        "operator_satker",
        OPERATOR,
        SATKER_B,
        json!({"with_hijab": false, "ukuran": [{"pakaian_id": pakaian, "ukuran": "M"}]}),
    )
    .await;
    assert_eq!(res.status_code(), 200, "{}", res.text());
    let p = pegawai_p(&roster(&server, &kampanye, SATKER_B).await);
    assert_eq!(p["ukuran"][0]["ukuran"], json!("M"), "ukurannya berubah");
    assert_eq!(
        p["with_hijab"],
        json!(true),
        "jawaban hijab yang tersimpan tak ikut tertimpa: {p}"
    );

    teardown_test_db(&db_name).await;
}
