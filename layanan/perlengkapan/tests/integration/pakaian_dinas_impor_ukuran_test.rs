//! Pengisian ukuran lewat Excel: unduh daftar pegawai, isi di luar aplikasi, unggah kembali.
//!
//! Aturannya semua-atau-tidak-sama-sekali: satu kesalahan pun berarti tak ada yang disimpan, dan
//! jawabannya menyebut baris, NIP, dan kolom yang salah.

use super::pakaian_dinas_pengisian_test::{
    NIP_A, OPERATOR, PUSAT, SATKER_A, buat_kampanye, get, headers, put,
};
use crate::common::{setup_test_app, teardown_test_db};
use axum_test::TestServer;
use layanan_perlengkapan::pakaian_dinas::xlsx_ukuran::{
    BarisLembar, Penanda, baca_lembar, baca_penanda,
};
use rust_xlsxwriter::Workbook;
use serde_json::{Value, json};

const BATAS: &str = "----simpelImporUkuranBatas9XkQ2";
const NAMA_KOLOM_PAKAIAN: usize = 4;

fn jalur(pengajuan_id: &str, satker: &str) -> String {
    format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{satker}/ukuran-excel")
}

/// Hasil mengunduh templat: barisnya, penanda yang dimuatnya, dan nama berkas dari server.
struct Templat {
    baris: Vec<BarisLembar>,
    penanda: Penanda,
    nama_berkas: String,
}

impl std::ops::Deref for Templat {
    type Target = [BarisLembar];
    fn deref(&self) -> &[BarisLembar] {
        &self.baris
    }
}

async fn unduh(server: &TestServer, pengajuan_id: &str) -> Templat {
    let r = get(
        server,
        &jalur(pengajuan_id, SATKER_A),
        "operator_satker",
        OPERATOR,
        SATKER_A,
    )
    .await;
    assert_eq!(r.status_code(), 200, "unduh templat: {}", r.text());
    assert_eq!(
        r.header("content-type"),
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    );
    let disposisi = r
        .header("content-disposition")
        .to_str()
        .unwrap()
        .to_string();
    assert!(disposisi.contains(".xlsx"), "dibuka sebagai unduhan");
    let nama_berkas = disposisi
        .split("filename=\"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .expect("nama berkas")
        .to_string();
    Templat {
        baris: baca_lembar(r.as_bytes()).expect("templat yang diunduh dapat dibaca kembali"),
        penanda: baca_penanda(r.as_bytes()).expect("templat memuat penanda pengajuannya"),
        nama_berkas,
    }
}

/// Berkas .xlsx dari baris-baris sel teks (baris pertama = judul), lembar bernama "Ukuran", dan
/// lembar tersembunyi "Meta" bila `penanda` ada (seperti templat yang diunduh dari halaman itu).
fn berkas_dengan(penanda: Option<&Penanda>, baris: &[Vec<String>]) -> Vec<u8> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("Ukuran").unwrap();
    for (r, isi) in baris.iter().enumerate() {
        for (c, sel) in isi.iter().enumerate() {
            if !sel.is_empty() {
                ws.write_string(r as u32, c as u16, sel).unwrap();
            }
        }
    }
    if let Some(p) = penanda {
        let meta = wb.add_worksheet();
        meta.set_name("Meta").unwrap();
        meta.set_hidden(true);
        for (r, (k, v)) in [
            ("pengajuan_satker_id", p.pengajuan_satker_id.to_string()),
            ("satker_kode", p.satker_kode.clone()),
            ("pengajuan_nama", p.pengajuan_nama.clone()),
        ]
        .iter()
        .enumerate()
        {
            meta.write_string(r as u32, 0, *k).unwrap();
            meta.write_string(r as u32, 1, v).unwrap();
        }
    }
    wb.save_to_buffer().unwrap()
}

/// Berkas isian untuk halaman yang mengunduh `templat`: memuat penandanya.
fn berkas(templat: &Templat, baris: &[Vec<String>]) -> Vec<u8> {
    berkas_dengan(Some(&templat.penanda), baris)
}

/// Judul templat + baris tiap pegawai, dengan kolom pakaian pertama diisi `ukuran` untuk
/// pegawai yang NIP-nya `nip` saja.
fn isi_ukuran(templat: &[BarisLembar], nip: &str, ukuran: &str) -> Vec<Vec<String>> {
    templat
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let mut sel = b.sel.clone();
            if i > 0 && sel.first().map(String::as_str) == Some(nip) {
                sel.resize(NAMA_KOLOM_PAKAIAN + 1, String::new());
                sel[NAMA_KOLOM_PAKAIAN] = ukuran.to_string();
            }
            sel
        })
        .collect()
}

async fn unggah(
    server: &TestServer,
    pengajuan_id: &str,
    satker: &str,
    peran: &str,
    pengguna: &str,
    isi: &[u8],
    bidang: &str,
) -> axum_test::TestResponse {
    unggah_bernama(
        server,
        pengajuan_id,
        satker,
        peran,
        pengguna,
        isi,
        bidang,
        "ukuran.xlsx",
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn unggah_bernama(
    server: &TestServer,
    pengajuan_id: &str,
    satker: &str,
    peran: &str,
    pengguna: &str,
    isi: &[u8],
    bidang: &str,
    nama_berkas: &str,
) -> axum_test::TestResponse {
    let mut badan = format!(
        "--{BATAS}\r\nContent-Disposition: form-data; name=\"{bidang}\"; filename=\"{nama_berkas}\"\r\n\
         Content-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    badan.extend_from_slice(isi);
    badan.extend_from_slice(format!("\r\n--{BATAS}--\r\n").as_bytes());
    let mut req = server
        .post(&jalur(pengajuan_id, satker))
        .content_type(&format!("multipart/form-data; boundary={BATAS}"))
        .bytes(badan.into());
    for (k, v) in headers(peran, pengguna, SATKER_A) {
        req = req.add_header(k, v);
    }
    req.await
}

async fn ukuran_tersimpan(server: &TestServer, pengajuan_id: &str, nip: &str) -> Option<String> {
    let r = get(
        server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{SATKER_A}/pegawai"),
        "operator_satker",
        OPERATOR,
        SATKER_A,
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    r.json::<Value>()["data"]["pegawai"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["nip"] == nip)
        .and_then(|p| p["ukuran"][0]["ukuran"].as_str().map(str::to_string))
}

#[tokio::test]
async fn templat_memuat_pegawai_satker_dan_berkas_yang_diisi_diterapkan_lalu_terbaca_di_layar() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (pengajuan_id, _pakaian) = buat_kampanye(&server).await;

    let templat = unduh(&server, &pengajuan_id).await;
    assert_eq!(
        templat[0].sel[..4],
        ["NIP", "Nama", "Jenis Kelamin", "Berhijab (Y/T)"],
        "judul tetap di depan"
    );
    assert!(
        templat.iter().skip(1).any(|b| b.sel[0] == NIP_A),
        "pegawai satker ada di daftar: {:?}",
        templat.baris
    );
    assert_eq!(ukuran_tersimpan(&server, &pengajuan_id, NIP_A).await, None);

    let terisi = berkas(&templat, &isi_ukuran(&templat, NIP_A, "L"));
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &terisi,
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    let hasil = r.json::<Value>()["data"].clone();
    assert_eq!(hasil["diterapkan"], true, "{hasil}");
    assert_eq!(hasil["pegawai_diperbarui"], 1);
    assert_eq!(hasil["galat_total"], 0);
    assert_eq!(
        ukuran_tersimpan(&server, &pengajuan_id, NIP_A)
            .await
            .as_deref(),
        Some("L"),
        "sama dengan yang diisi lewat layar"
    );

    // Mengunggah berkas yang sama lagi tidak mengubah apa pun (tak ada tulisan sia-sia).
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &terisi,
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    let hasil = r.json::<Value>()["data"].clone();
    assert_eq!(hasil["diterapkan"], true);
    assert_eq!(hasil["pegawai_diperbarui"], 0, "{hasil}");

    // Sel yang dikosongkan TIDAK menghapus ukuran yang sudah ada.
    let kosong = berkas(&templat, &isi_ukuran(&templat, NIP_A, ""));
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &kosong,
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    assert_eq!(
        ukuran_tersimpan(&server, &pengajuan_id, NIP_A)
            .await
            .as_deref(),
        Some("L"),
        "kosong = tidak diubah"
    );

    teardown_test_db(&db_name).await;
}

/// Pegawai kedua pada satker `SKR001`, ditambahkan SEBELUM kampanye dibuat (daftar pegawai kampanye
/// dibekukan saat ia dibuat). Fixture bawaan hanya punya satu pegawai di satker itu, jadi tanpa ini
/// tak ada "ukuran yang benar" yang bisa dibuktikan ikut tertahan.
const NIP_Z: &str = "19800101000000009";

async fn tambah_pegawai_satker_a(db: &layanan_perlengkapan::shared::db::Database) {
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "INSERT INTO integrasi.mysimkari_pegawai (nip, nama, satker_id, nama_satker, jabatan, jk)
             VALUES ($1, 'Pegawai Uji Z', 'api-skr001', 'KEJAKSAAN NEGERI UJI A', 'Staf', 'P')",
            &[&NIP_Z],
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn satu_kesalahan_berarti_tak_ada_yang_disimpan_dan_semua_kesalahan_disebut() {
    let (app, db, db_name) = setup_test_app().await;
    tambah_pegawai_satker_a(&db).await;
    let server = TestServer::new(app);
    let (pengajuan_id, _pakaian) = buat_kampanye(&server).await;
    let templat = unduh(&server, &pengajuan_id).await;
    assert!(
        templat.iter().skip(1).any(|b| b.sel[0] == NIP_A)
            && templat.iter().skip(1).any(|b| b.sel[0] == NIP_Z),
        "premise: DUA pegawai di satker ini: {:?}",
        templat.baris
    );

    // Pegawai Z: ukuran yang BENAR (harus tertahan). Pegawai A: ukuran di luar daftar. Dan satu NIP
    // orang asing.
    let mut baris = isi_ukuran(&templat, NIP_Z, "L");
    for sel in baris.iter_mut().skip(1) {
        if sel[0] == NIP_A {
            sel.resize(NAMA_KOLOM_PAKAIAN + 1, String::new());
            sel[NAMA_KOLOM_PAKAIAN] = "ZZZ".to_string();
        }
    }
    baris.push(vec![
        "99999999999999999".to_string(),
        "Orang Asing".to_string(),
        "L".to_string(),
        String::new(),
        "L".to_string(),
    ]);
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &berkas(&templat, &baris),
        "file",
    )
    .await;
    assert_eq!(
        r.status_code(),
        200,
        "kesalahan isi dilaporkan di badan, bukan 4xx: {}",
        r.text()
    );
    let hasil = r.json::<Value>()["data"].clone();
    assert_eq!(hasil["diterapkan"], false, "{hasil}");
    assert!(hasil["galat_total"].as_u64().unwrap() >= 2, "{hasil}");
    let galat = hasil["galat"].as_array().unwrap();
    assert!(
        galat.iter().all(|g| g["baris"].as_u64().unwrap() >= 2),
        "nomor baris Excel (judul = 1)"
    );
    assert!(
        galat.iter().any(|g| g["nip"] == "99999999999999999"),
        "orang asing disebut dengan NIP-nya: {galat:?}"
    );
    assert!(
        galat.iter().any(|g| g["nip"] == NIP_A),
        "ukuran yang salah disebut dengan NIP-nya: {galat:?}"
    );
    assert!(
        galat
            .iter()
            .any(|g| g["kolom"].as_str().is_some_and(|k| !k.is_empty())),
        "kolom yang salah disebut: {galat:?}"
    );
    assert_eq!(
        ukuran_tersimpan(&server, &pengajuan_id, NIP_Z).await,
        None,
        "ukuran pegawai Z BENAR, tetapi karena berkasnya salah di tempat lain ia pun tak disimpan"
    );
    assert_eq!(ukuran_tersimpan(&server, &pengajuan_id, NIP_A).await, None);

    // Kontrol: tanpa kesalahan, ukuran Z yang sama tersimpan, jadi tak tersimpannya tadi karena
    // kesalahan itu dan bukan karena Z tak bisa diisi.
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &berkas(&templat, &isi_ukuran(&templat, NIP_Z, "L")),
        "file",
    )
    .await;
    assert_eq!(
        r.json::<Value>()["data"]["diterapkan"],
        true,
        "{}",
        r.text()
    );
    assert_eq!(
        ukuran_tersimpan(&server, &pengajuan_id, NIP_Z).await,
        Some("L".to_string())
    );

    teardown_test_db(&db_name).await;
}

/// `templat` dengan sel hijab (kolom D) pegawai `nip` diisi `nilai`.
fn isi_hijab(templat: &[BarisLembar], nip: &str, nilai: &str) -> Vec<Vec<String>> {
    templat
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let mut sel = b.sel.clone();
            if i > 0 && sel.first().map(String::as_str) == Some(nip) {
                sel.resize(4, String::new());
                sel[3] = nilai.to_string();
            }
            sel
        })
        .collect()
}

fn hijab_di_templat(templat: &[BarisLembar], nip: &str) -> String {
    templat
        .iter()
        .skip(1)
        .find(|b| b.sel.first().map(String::as_str) == Some(nip))
        .map(|b| b.sel.get(3).cloned().unwrap_or_default())
        .unwrap_or_else(|| panic!("{nip} tak ada di templat: {:?}", templat))
}

#[tokio::test]
async fn pilihan_hijab_eksplisit_yang_sama_dengan_saran_profil_tetap_tersimpan() {
    // Profil menyarankan Y untuk Z, tetapi kampanye ini belum punya pilihan tersimpan baginya, jadi
    // templat mengosongkan selnya. Operator mengisi Y (sama dengan saran) dan membiarkan ukuran.
    // Dulu perbandingan hanya melihat boolean dan ukuran: "0 pegawai diperbarui", dan unduhan
    // berikutnya masih kosong.
    let (app, db, db_name) = setup_test_app().await;
    tambah_pegawai_satker_a(&db).await;
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "INSERT INTO perlengkapan.pegawai_pakaian_dinas (nip, with_hijab) VALUES ($1, true)",
            &[&NIP_Z],
        )
        .await
        .unwrap();
    let server = TestServer::new(app);
    let (pengajuan_id, _pakaian) = buat_kampanye(&server).await;

    let templat = unduh(&server, &pengajuan_id).await;
    assert_eq!(
        hijab_di_templat(&templat, NIP_Z),
        "",
        "saran profil bukan pilihan tersimpan: selnya kosong"
    );

    let unggah_hijab =
        |templat: &Templat, nilai: &str| berkas(templat, &isi_hijab(templat, NIP_Z, nilai));
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &unggah_hijab(&templat, "Y"),
        "file",
    )
    .await;
    let hasil = r.json::<Value>()["data"].clone();
    assert_eq!(hasil["diterapkan"], true, "{hasil}");
    assert_eq!(
        hasil["pegawai_diperbarui"], 1,
        "pilihan eksplisit yang sama dengan saran tetap dicatat: {hasil}"
    );

    // Unduhan berikutnya menampilkan pilihan yang kini TERSIMPAN.
    let sesudah = unduh(&server, &pengajuan_id).await;
    assert_eq!(hijab_di_templat(&sesudah, NIP_Z), "Y");

    // Mengunggah pilihan yang sama lagi tak mengubah apa pun.
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &unggah_hijab(&sesudah, "Y"),
        "file",
    )
    .await;
    let hasil = r.json::<Value>()["data"].clone();
    assert_eq!(hasil["diterapkan"], true, "{hasil}");
    assert_eq!(
        hasil["pegawai_diperbarui"], 0,
        "unggah ulang adalah no-op: {hasil}"
    );
    assert!(hasil["pegawai_tetap"].as_u64().unwrap() >= 1, "{hasil}");

    // Hanya pilihan hijab yang tersimpan: tak ada ukuran, jadi belum dihitung sudah mengisi.
    assert_eq!(ukuran_tersimpan(&server, &pengajuan_id, NIP_Z).await, None);

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn berkas_dibatasi_2_mib_tepat_di_batas_masih_dibaca_dan_satu_byte_lebih_ditolak() {
    // Batas tidak boleh bergantung pada bawaan kerangka: layar menolak berkas > 2 MiB sebelum
    // mengirim dan menganggap TEPAT 2 MiB sah, jadi server harus sependapat. Bingkai multipart
    // menambah beberapa ratus byte pada badan; tepat 2 MiB tak boleh jatuh karenanya.
    const BATAS: usize = 2 * 1024 * 1024;
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (pengajuan_id, _pakaian) = buat_kampanye(&server).await;

    let mut pas = b"PK\x03\x04".to_vec();
    pas.resize(BATAS, b'x');
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &pas,
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 400, "{}", r.text());
    assert!(
        r.text().contains("bukan Excel") && !r.text().contains("2 MB"),
        "tepat 2 MiB lolos gerbang ukuran dan baru ditolak karena isinya: {}",
        r.text()
    );

    let mut lebih = b"PK\x03\x04".to_vec();
    lebih.resize(BATAS + 1, b'x');
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &lebih,
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 400, "{}", r.text());
    assert!(
        r.text().contains("2 MB"),
        "satu byte di atas batas ditolak dengan alasan ukuran: {}",
        r.text()
    );
    // Jauh di atas batas (lebih besar daripada ruang bingkai): ditolak pembaca badan, juga dengan
    // alasan ukuran, bukan galat jaringan yang tak berpesan.
    let mut jauh = b"PK\x03\x04".to_vec();
    jauh.resize(3 * BATAS, b'x');
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &jauh,
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 400, "{}", r.text());
    assert!(r.text().contains("2 MB"), "{}", r.text());
    assert_eq!(ukuran_tersimpan(&server, &pengajuan_id, NIP_A).await, None);

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn bukan_excel_atau_tanpa_berkas_ditolak_dengan_kalimat_dan_tak_menyentuh_data() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (pengajuan_id, _pakaian) = buat_kampanye(&server).await;

    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        b"ini teks biasa, bukan excel",
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 400, "{}", r.text());
    // Kebijakan unggah bersama menolak isi yang tak cocok dengan ekstensinya sebelum pembaca Excel
    // melihatnya; pesannya menyebut berkas dan ekstensinya.
    assert!(
        r.text().contains("tidak sesuai dengan ekstensi") || r.text().contains("Excel"),
        "pesan menjelaskan: {}",
        r.text()
    );

    let templat = unduh(&server, &pengajuan_id).await;
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &berkas(&templat, &isi_ukuran(&templat, NIP_A, "L")),
        "lain",
    )
    .await;
    assert_eq!(
        r.status_code(),
        400,
        "bidang bernama salah = tak ada berkas: {}",
        r.text()
    );

    // Berkas Excel yang bukan templat ini (judul kolom asing) ditolak seluruhnya dengan kalimat.
    let asing = berkas_dengan(
        Some(&templat.penanda),
        &[
            vec!["Kolom A".to_string(), "Kolom B".to_string()],
            vec!["1".to_string(), "2".to_string()],
        ],
    );
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &asing,
        "file",
    )
    .await;
    let tolak = r.status_code() == 400 || r.json::<Value>()["data"]["diterapkan"] == false;
    assert!(tolak, "templat asing tak diterapkan: {}", r.text());
    assert_eq!(ukuran_tersimpan(&server, &pengajuan_id, NIP_A).await, None);

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn hanya_operator_satkernya_yang_boleh_mengunggah_dan_yang_sudah_diajukan_terkunci() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (pengajuan_id, _pakaian) = buat_kampanye(&server).await;
    let templat = unduh(&server, &pengajuan_id).await;
    let terisi = berkas(&templat, &isi_ukuran(&templat, NIP_A, "L"));

    // Validator pusat boleh MELIHAT daftar, tetapi pengisian adalah tugas operator satker.
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "validator_pusat",
        PUSAT,
        &terisi,
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 403, "{}", r.text());
    assert_eq!(ukuran_tersimpan(&server, &pengajuan_id, NIP_A).await, None);

    // Operator satker lain tak menulis ke satker ini.
    let r = unggah(
        &server,
        &pengajuan_id,
        "SKR002",
        "operator_satker",
        OPERATOR,
        &terisi,
        "file",
    )
    .await;
    assert!(r.status_code().is_client_error(), "{}", r.text());
    assert_eq!(ukuran_tersimpan(&server, &pengajuan_id, NIP_A).await, None);

    // Setelah diajukan, ukuran tak bisa diubah lewat Excel pula: penolakan dari server.
    let r = put(
        &server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{SATKER_A}/pegawai/{NIP_A}"),
        "operator_satker",
        OPERATOR,
        SATKER_A,
        json!({"with_hijab": false, "ukuran": []}),
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    let r = get(
        &server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker"),
        "operator_satker",
        OPERATOR,
        SATKER_A,
    )
    .await;
    let baris_id = r.json::<Value>()["data"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let r = super::pakaian_dinas_pengisian_test::post(
        &server,
        "/pakaian-dinas/validator-action",
        "operator_satker",
        OPERATOR,
        SATKER_A,
        json!({"pengajuan_satker_id": baris_id, "aksi": "submit"}),
    )
    .await;
    assert_eq!(r.status_code(), 200, "ajukan: {}", r.text());
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &terisi,
        "file",
    )
    .await;
    assert!(
        r.status_code().is_client_error(),
        "terkunci: {} {}",
        r.status_code(),
        r.text()
    );
    assert_eq!(ukuran_tersimpan(&server, &pengajuan_id, NIP_A).await, None);

    teardown_test_db(&db_name).await;
}

/// Kampanye KEDUA untuk satker yang sama: jenis dan spesifikasi yang sama, nama lain. Dua kampanye
/// terbuka bagi satu satker memuat pegawai dan judul kolom yang sama persis.
async fn buat_kampanye_kedua(server: &TestServer, pertama: &str, nama: &str) -> String {
    use super::pakaian_dinas_pengisian_test::{SATKER_B, periode_berjalan, post};
    // Jenis dan spesifikasi dibaca dari kampanye pertama (daftar pengisiannya menyebut spesifikasinya).
    let roster = get(
        server,
        &format!("/pakaian-dinas/pengajuan/{pertama}/satker/{SATKER_A}/pegawai"),
        "operator_satker",
        OPERATOR,
        SATKER_A,
    )
    .await;
    let spesifikasi_id = roster.json::<Value>()["data"]["pakaian"][0]["spesifikasi_id"]
        .as_str()
        .expect("kolom pertama kampanye menyebut spesifikasinya")
        .to_string();
    let jenis = get(
        server,
        "/pakaian-dinas/jenis?page=1&per_page=100",
        "validator_pusat",
        PUSAT,
        SATKER_A,
    )
    .await;
    let jenis_id = jenis.json::<Value>()["data"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|j| j["id"].as_str())
        .unwrap_or_else(|| panic!("daftar jenis: {}", jenis.text()))
        .to_string();
    let (mulai, selesai) = periode_berjalan();
    let res = post(
        server,
        "/pakaian-dinas/pengajuan",
        "validator_pusat",
        PUSAT,
        SATKER_A,
        json!({
            "nama": nama, "tgl_mulai": mulai, "tgl_selesai": selesai, "is_reguler": true,
            "tahun": 2026, "pilihan_satker": "sebagian", "jenis_pakaian_dinas_id": jenis_id,
            "spesifikasi_ids": [spesifikasi_id], "satker_ids": [SATKER_A, SATKER_B]
        }),
    )
    .await;
    assert_eq!(res.status_code(), 201, "kampanye kedua: {}", res.text());
    res.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn berkas_kampanye_lain_atau_tanpa_penanda_tak_menimpa_dan_nama_unduhan_membedakan_kampanye()
{
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (pertama, _) = buat_kampanye(&server).await;
    let kedua = buat_kampanye_kedua(
        &server,
        &pertama,
        "Kebutuhan Pakaian Dinas PDH 2026 (tambahan)",
    )
    .await;

    let t1 = unduh(&server, &pertama).await;
    let t2 = unduh(&server, &kedua).await;
    assert_ne!(
        t1.nama_berkas, t2.nama_berkas,
        "dua kampanye untuk satker yang sama tak boleh memberi nama unduhan yang sama"
    );
    assert!(t1.nama_berkas.ends_with(".xlsx") && t1.nama_berkas.contains(SATKER_A));
    assert_ne!(
        t1.penanda.pengajuan_satker_id,
        t2.penanda.pengajuan_satker_id
    );
    assert_eq!(
        t1.baris[0].sel, t2.baris[0].sel,
        "premise: judul kolom kedua kampanye SAMA, hanya penanda yang membedakan"
    );

    // Berkas kampanye pertama (XL ... "L") diunggah di halaman kampanye KEDUA.
    let r = unggah(
        &server,
        &kedua,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &berkas(&t1, &isi_ukuran(&t1, NIP_A, "L")),
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    let hasil = r.json::<Value>()["data"].clone();
    assert_eq!(hasil["diterapkan"], false, "{hasil}");
    assert_eq!(hasil["galat_total"], 1, "{hasil}");
    let pesan = hasil["galat"][0]["pesan"].as_str().unwrap();
    assert!(
        pesan.contains("Kebutuhan Pakaian Dinas PDH 2026") && pesan.contains("(tambahan)"),
        "menyebut pengajuan halaman ini: {pesan}"
    );
    assert_eq!(ukuran_tersimpan(&server, &kedua, NIP_A).await, None);
    assert_eq!(ukuran_tersimpan(&server, &pertama, NIP_A).await, None);

    // Tanpa penanda sama sekali (berkas buatan sendiri): tidak didukung.
    let r = unggah(
        &server,
        &pertama,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &berkas_dengan(None, &isi_ukuran(&t1, NIP_A, "L")),
        "file",
    )
    .await;
    let hasil = r.json::<Value>()["data"].clone();
    assert_eq!(hasil["diterapkan"], false, "{hasil}");
    assert!(
        hasil["galat"][0]["pesan"]
            .as_str()
            .unwrap()
            .contains("penanda"),
        "{hasil}"
    );
    assert_eq!(ukuran_tersimpan(&server, &pertama, NIP_A).await, None);

    // Kontrol: berkas yang benar di halaman yang benar diterapkan, dan hanya di sana.
    let r = unggah(
        &server,
        &pertama,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &berkas(&t1, &isi_ukuran(&t1, NIP_A, "L")),
        "file",
    )
    .await;
    assert_eq!(
        r.json::<Value>()["data"]["diterapkan"],
        true,
        "{}",
        r.text()
    );
    assert_eq!(
        ukuran_tersimpan(&server, &pertama, NIP_A).await,
        Some("L".to_string())
    );
    assert_eq!(
        ukuran_tersimpan(&server, &kedua, NIP_A).await,
        None,
        "kampanye lain tak tersentuh"
    );

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn ekstensi_berkas_diperiksa_server_bukan_hanya_layar() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (pengajuan_id, _pakaian) = buat_kampanye(&server).await;
    let templat = unduh(&server, &pengajuan_id).await;
    let sah = berkas(&templat, &isi_ukuran(&templat, NIP_A, "L"));

    // Isinya workbook yang SAH; hanya namanya yang salah. `.docx` sengaja ada: kebijakan unggah
    // bersama mengizinkannya dan isinya (zip) cocok, jadi hanya aturan khusus Excel yang menolaknya.
    for nama in [
        "isi.csv",
        "isi.docx",
        "isi.xls",
        "isi",
        "isi.xlsx.exe",
        ".xlsx",
    ] {
        let r = unggah_bernama(
            &server,
            &pengajuan_id,
            SATKER_A,
            "operator_satker",
            OPERATOR,
            &sah,
            "file",
            nama,
        )
        .await;
        assert_eq!(r.status_code(), 400, "{nama}: {}", r.text());
        assert!(
            r.text().contains(".xlsx")
                || r.text().contains("ekstensi")
                || r.text().contains("diizinkan"),
            "{nama}: pesan menyebut yang diminta: {}",
            r.text()
        );
        assert_eq!(
            ukuran_tersimpan(&server, &pengajuan_id, NIP_A).await,
            None,
            "{nama}: isi yang sah pun tak disimpan bila namanya bukan .xlsx"
        );
    }

    // Huruf besar tak jadi soal.
    let r = unggah_bernama(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &sah,
        "file",
        "ISI.XLSX",
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    assert_eq!(
        r.json::<Value>()["data"]["diterapkan"],
        true,
        "{}",
        r.text()
    );

    teardown_test_db(&db_name).await;
}

/// Tunggu sampai ada koneksi yang MENUNGGU kunci (impor yang tertahan kunci baris satker).
async fn tunggu_ada_yang_menunggu_kunci(db: &layanan_perlengkapan::shared::db::Database) {
    let klien = db.pool().get().await.unwrap();
    for _ in 0..200 {
        let n: i64 = klien
            .query_one(
                "SELECT count(*) FROM pg_stat_activity
                 WHERE datname = current_database() AND wait_event_type = 'Lock'",
                &[],
            )
            .await
            .unwrap()
            .get(0);
        if n > 0 {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("tak ada koneksi yang menunggu kunci dalam 10 detik: impor tak sampai ke kunci");
}

#[tokio::test]
async fn pengecualian_yang_selesai_selagi_impor_menunggu_kunci_tak_dihidupkan_kembali() {
    use layanan_perlengkapan::pakaian_dinas::repository::PakaianDinasRepository;
    use layanan_perlengkapan::shared::satker_scope::SatkerScope;

    let (app, db, db_name) = setup_test_app().await;
    let server = std::sync::Arc::new(TestServer::new(app));
    let (pengajuan_id, _pakaian) = buat_kampanye(&server).await;

    // NIP_A sudah mengisi: ada baris partisipasi dan ukuran yang akan dihapus pengecualian.
    let templat = unduh(&server, &pengajuan_id).await;
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &berkas(&templat, &isi_ukuran(&templat, NIP_A, "M")),
        "file",
    )
    .await;
    assert_eq!(
        r.json::<Value>()["data"]["diterapkan"],
        true,
        "{}",
        r.text()
    );
    // Berkas yang akan diunggah selagi pengecualian berjalan: mengubah NIP_A menjadi L.
    let templat = unduh(&server, &pengajuan_id).await;
    let isi = berkas(&templat, &isi_ukuran(&templat, NIP_A, "L"));

    // Pengecualian: menulis semuanya, MENAHAN kunci baris satker, belum commit.
    let repo = PakaianDinasRepository::new(db.pool().clone());
    let pid: uuid::Uuid = pengajuan_id.parse().unwrap();
    let (siap_tx, siap_rx) = tokio::sync::oneshot::channel::<()>();
    let (lepas_tx, lepas_rx) = tokio::sync::oneshot::channel::<()>();
    let pengecualian = tokio::spawn({
        let repo = repo.clone();
        async move {
            repo.hapus_pegawai_dari_pengajuan_dengan_jeda(
                pid,
                SATKER_A,
                NIP_A,
                &SatkerScope::Satker(SATKER_A.to_string()),
                async move {
                    let _ = siap_tx.send(());
                    let _ = lepas_rx.await;
                },
            )
            .await
        }
    });
    siap_rx.await.unwrap();

    // Impor dimulai SELAGI pengecualian belum commit: ia membaca keadaan yang masih menyebut NIP_A
    // aktif, lalu tertahan kunci baris satker.
    let impor = tokio::spawn({
        let server = server.clone();
        let id = pengajuan_id.clone();
        async move {
            unggah(
                &server,
                &id,
                SATKER_A,
                "operator_satker",
                OPERATOR,
                &isi,
                "file",
            )
            .await
        }
    });
    tunggu_ada_yang_menunggu_kunci(&db).await;

    // Pengecualian commit; impor melanjutkan.
    let _ = lepas_tx.send(());
    pengecualian.await.unwrap().expect("pengecualian berhasil");
    let r = impor.await.unwrap();
    assert_eq!(r.status_code(), 200, "{}", r.text());
    let hasil = r.json::<Value>()["data"].clone();
    assert_eq!(
        hasil["diterapkan"], false,
        "impor membaca keadaan SESUDAH pengecualian (NIP_A dikeluarkan), bukan yang dibacanya sebelum menunggu: {hasil}"
    );
    assert!(
        hasil["galat"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["nip"] == NIP_A && g["pesan"].as_str().unwrap().contains("dikeluarkan")),
        "{hasil}"
    );

    // Pegawai itu tidak punya baris partisipasi lagi, dan pengecualiannya masih tercatat.
    let klien = db.pool().get().await.unwrap();
    let baris_partisipasi: i64 = klien
        .query_one(
            "SELECT count(*) FROM perlengkapan.pengajuan_pakaian_dinas_satker_pegawai psp
             JOIN perlengkapan.pengajuan_pakaian_dinas_satker s ON s.id = psp.pengajuan_satker_id
             WHERE s.pengajuan_id = $1 AND psp.nip = $2",
            &[&pid, &NIP_A],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(
        baris_partisipasi, 0,
        "pegawai yang dikeluarkan tak boleh punya baris partisipasi"
    );
    let dikeluarkan: i64 = klien
        .query_one(
            "SELECT count(*) FROM perlengkapan.pengajuan_pakaian_dinas_pegawai_dikeluarkan
             WHERE pengajuan_id = $1 AND nip = $2",
            &[&pid, &NIP_A],
        )
        .await
        .unwrap()
        .get(0);
    assert_eq!(dikeluarkan, 1);

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn kampanye_tanpa_pilihan_hijab_tak_menjadikan_saran_profil_sebuah_jawaban() {
    // Profil pegawai menyarankan Y. Pada kampanye yang menawarkan hijab, saran itu hanya tampil di
    // layar; pada kampanye TANPA pilihan hijab ia tak punya tempat, dan mengunggah ukuran saja
    // tak boleh menuliskannya diam-diam sebagai jawaban kampanye ini (bahannya `with_hijab` roster
    // yang berasal dari profil, bukan dari berkas).
    let (app, db, db_name) = setup_test_app().await;
    tambah_pegawai_satker_a(&db).await;
    let klien = db.pool().get().await.unwrap();
    klien
        .execute(
            "INSERT INTO perlengkapan.pegawai_pakaian_dinas (nip, with_hijab) VALUES ($1, true)",
            &[&NIP_Z],
        )
        .await
        .unwrap();
    let server = TestServer::new(app);
    let (pengajuan_id, _pakaian) = buat_kampanye(&server).await;
    // Kampanye ini dibuat dari jenis yang tak menawarkan hijab (tandanya dibekukan di pakaiannya).
    let id: uuid::Uuid = pengajuan_id.parse().unwrap();
    klien
        .execute(
            "UPDATE perlengkapan.pengajuan_pakaian_dinas_pakaian
             SET jenis_ada_pilihan_hijab = false WHERE pengajuan_id = $1",
            &[&id],
        )
        .await
        .unwrap();

    let templat = unduh(&server, &pengajuan_id).await;
    assert_eq!(
        templat.baris[0].sel,
        ["NIP", "Nama", "Jenis Kelamin", "Pakaian Dinas"],
        "tanpa pilihan hijab tak ada kolomnya"
    );
    let isi: Vec<Vec<String>> = templat
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let mut sel = b.sel.clone();
            if i > 0 && sel.first().map(String::as_str) == Some(NIP_Z) {
                sel.resize(4, String::new());
                sel[3] = "L".to_string();
            }
            sel
        })
        .collect();
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &berkas(&templat, &isi),
        "file",
    )
    .await;
    let hasil = r.json::<Value>()["data"].clone();
    assert_eq!(hasil["diterapkan"], true, "{hasil}");

    let r = get(
        &server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{SATKER_A}/pegawai"),
        "operator_satker",
        OPERATOR,
        SATKER_A,
    )
    .await;
    let roster = r.json::<Value>()["data"].clone();
    let p = roster["pegawai"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["nip"] == NIP_Z)
        .expect("pegawai ada di roster")
        .clone();
    assert_eq!(p["ukuran"][0]["ukuran"], "L", "ukurannya tersimpan");
    assert_eq!(
        p["with_hijab"], false,
        "saran profil tak menjadi jawaban pada kampanye tanpa pilihan hijab: {p}"
    );

    teardown_test_db(&db_name).await;
}

/// Berkas unduhan SEBELUM V030 masih membawa kolom "Berhijab" yang terisi. Kolom itu dipensiunkan: berkas
/// tak ditolak, ukuran yang valid tersimpan, dan jawaban hijab yang sudah tersimpan tak tertimpa.
#[tokio::test]
async fn a_workbook_downloaded_before_the_hijab_column_was_retired_still_imports() {
    let (app, db, db_name) = setup_test_app().await;
    tambah_pegawai_satker_a(&db).await;
    let klien = db.pool().get().await.unwrap();
    let server = TestServer::new(app);
    let (pengajuan_id, pakaian) = buat_kampanye(&server).await;

    // Jawaban "Ya" tersimpan selagi kampanye masih menawarkan pertanyaannya.
    let r = put(
        &server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{SATKER_A}/pegawai/{NIP_Z}"),
        "operator_satker",
        OPERATOR,
        SATKER_A,
        json!({"with_hijab": true, "ukuran": [{"pakaian_id": pakaian, "ukuran": "S"}]}),
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    let lama = unduh(&server, &pengajuan_id).await;
    assert_eq!(
        lama.baris[0].sel[3], "Berhijab (Y/T)",
        "templat sebelum V030"
    );
    let isi_lama = isi_hijab(&lama, NIP_Z, "Y");
    let isi_lama: Vec<Vec<String>> = isi_lama
        .into_iter()
        .enumerate()
        .map(|(i, mut sel)| {
            if i > 0 && sel.first().map(String::as_str) == Some(NIP_Z) {
                sel.resize(5, String::new());
                sel[4] = "L".to_string();
            }
            sel
        })
        .collect();

    // V030 pada kampanye yang sudah ada.
    let id: uuid::Uuid = pengajuan_id.parse().unwrap();
    klien
        .execute(
            "UPDATE perlengkapan.pengajuan_pakaian_dinas_pakaian SET jenis_ada_pilihan_hijab = false
              WHERE pengajuan_id = $1",
            &[&id],
        )
        .await
        .unwrap();

    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &berkas(&lama, &isi_lama),
        "file",
    )
    .await;
    let hasil = r.json::<Value>()["data"].clone();
    assert_eq!(
        hasil["diterapkan"],
        true,
        "berkas lama tak ditolak: {hasil} / {}",
        r.text()
    );
    assert_eq!(
        ukuran_tersimpan(&server, &pengajuan_id, NIP_Z)
            .await
            .as_deref(),
        Some("L"),
        "ukuran yang valid tersimpan"
    );
    let dibaca = get(
        &server,
        &format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{SATKER_A}/pegawai"),
        "operator_satker",
        OPERATOR,
        SATKER_A,
    )
    .await
    .json::<Value>()["data"]["pegawai"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["nip"] == NIP_Z)
        .cloned()
        .unwrap();
    assert_eq!(
        dibaca["with_hijab"], true,
        "jawaban hijab tersimpan tak tertimpa oleh impor: {dibaca}"
    );

    teardown_test_db(&db_name).await;
}

// ── satker besar: Kejaksaan Agung punya 5.649 pegawai ───────────────────────────────────────────────────────────
// Unduh, isi, unggah untuk satker sebesar itu pernah berhenti di "Berkas memuat lebih dari 5000 baris".

/// Tambahkan `jumlah` pegawai ke satker `SKR001` SEBELUM kampanye dibuat (daftar pegawai dibekukan saat dibuat).
async fn tambah_banyak_pegawai_satker_a(
    db: &layanan_perlengkapan::shared::db::Database,
    jumlah: i64,
) {
    db.pool()
        .get()
        .await
        .unwrap()
        .execute(
            "INSERT INTO integrasi.mysimkari_pegawai (nip, nama, satker_id, nama_satker, jabatan, jk)
             SELECT '1970' || lpad(g::text, 14, '0'), 'Pegawai Besar ' || g, 'api-skr001',
                    'KEJAKSAAN NEGERI UJI A', 'Staf', CASE WHEN g % 2 = 0 THEN 'L' ELSE 'P' END
               FROM generate_series(1, $1::bigint) g",
            &[&jumlah],
        )
        .await
        .unwrap();
}

/// Templat dengan kolom pakaian pertama diisi `ukuran` untuk SETIAP pegawai.
fn isi_semua(templat: &[BarisLembar], ukuran: &str) -> Vec<Vec<String>> {
    templat
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let mut sel = b.sel.clone();
            if i > 0 {
                sel.resize(NAMA_KOLOM_PAKAIAN + 1, String::new());
                sel[NAMA_KOLOM_PAKAIAN] = ukuran.to_string();
            }
            sel
        })
        .collect()
}

async fn satker_besar_unduh_isi_unggah(jumlah: i64) {
    let (app, db, db_name) = setup_test_app().await;
    tambah_banyak_pegawai_satker_a(&db, jumlah).await;
    let server = TestServer::new(app);
    let (pengajuan_id, _pakaian) = buat_kampanye(&server).await;

    let t = std::time::Instant::now();
    let templat = unduh(&server, &pengajuan_id).await;
    let unduhan = t.elapsed();
    assert!(
        templat.len() as i64 > jumlah,
        "templat memuat setiap pegawai: {} baris untuk {jumlah} pegawai",
        templat.len()
    );

    let terisi = berkas(&templat, &isi_semua(&templat, "L"));
    let t = std::time::Instant::now();
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &terisi,
        "file",
    )
    .await;
    let unggahan = t.elapsed();
    assert_eq!(r.status_code(), 200, "{}", r.text());
    let hasil = r.json::<Value>()["data"].clone();
    assert_eq!(hasil["diterapkan"], true, "{}", hasil["galat"]);
    assert!(
        hasil["pegawai_diperbarui"].as_i64().unwrap() >= jumlah,
        "{hasil}"
    );
    eprintln!(
        "SATKER BESAR: {jumlah} pegawai, berkas {} KiB, unduh {unduhan:?}, unggah dan simpan {unggahan:?}",
        terisi.len() / 1024
    );
    // nginx menunggu jawaban paling lama 60 detik; ruang yang lega untuk mesin yang lebih lambat
    assert!(
        unggahan < std::time::Duration::from_secs(20),
        "unggah {unggahan:?}"
    );

    // Mengunggah berkas yang sama lagi tidak mengubah apa pun.
    let r = unggah(
        &server,
        &pengajuan_id,
        SATKER_A,
        "operator_satker",
        OPERATOR,
        &terisi,
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    assert_eq!(r.json::<Value>()["data"]["pegawai_diperbarui"], 0);
    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn satker_dengan_5649_pegawai_bisa_diunduh_diisi_dan_diunggah_kembali() {
    satker_besar_unduh_isi_unggah(5_649).await;
}
