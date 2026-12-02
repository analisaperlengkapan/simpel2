//! Pengisian ukuran lewat Excel: unduh daftar pegawai, isi di luar aplikasi, unggah kembali.
//!
//! Aturannya semua-atau-tidak-sama-sekali: satu kesalahan pun berarti tak ada yang disimpan, dan
//! jawabannya menyebut baris, NIP, dan kolom yang salah.

use super::pakaian_dinas_pengisian_test::{
    NIP_A, OPERATOR, PUSAT, SATKER_A, buat_kampanye, get, headers, put,
};
use crate::common::{setup_test_app, teardown_test_db};
use axum_test::TestServer;
use layanan_perlengkapan::pakaian_dinas::xlsx_ukuran::{BarisLembar, baca_lembar};
use rust_xlsxwriter::Workbook;
use serde_json::{Value, json};

const BATAS: &str = "----simpelImporUkuranBatas9XkQ2";
const NAMA_KOLOM_PAKAIAN: usize = 4;

fn jalur(pengajuan_id: &str, satker: &str) -> String {
    format!("/pakaian-dinas/pengajuan/{pengajuan_id}/satker/{satker}/ukuran-excel")
}

async fn unduh(server: &TestServer, pengajuan_id: &str) -> Vec<BarisLembar> {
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
    assert!(
        r.header("content-disposition")
            .to_str()
            .unwrap()
            .contains(".xlsx"),
        "dibuka sebagai unduhan"
    );
    baca_lembar(r.as_bytes()).expect("templat yang diunduh dapat dibaca kembali")
}

/// Berkas .xlsx dari baris-baris sel teks (baris pertama = judul), lembar bernama "Ukuran".
fn berkas(baris: &[Vec<String>]) -> Vec<u8> {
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
    wb.save_to_buffer().unwrap()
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
    let mut badan = format!(
        "--{BATAS}\r\nContent-Disposition: form-data; name=\"{bidang}\"; filename=\"ukuran.xlsx\"\r\n\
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
        "pegawai satker ada di daftar: {templat:?}"
    );
    assert_eq!(ukuran_tersimpan(&server, &pengajuan_id, NIP_A).await, None);

    let terisi = berkas(&isi_ukuran(&templat, NIP_A, "L"));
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
    let kosong = berkas(&isi_ukuran(&templat, NIP_A, ""));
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

#[tokio::test]
async fn satu_kesalahan_berarti_tak_ada_yang_disimpan_dan_semua_kesalahan_disebut() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let (pengajuan_id, _pakaian) = buat_kampanye(&server).await;
    let templat = unduh(&server, &pengajuan_id).await;

    // Satu baris benar (NIP_A → L), satu ukuran di luar daftar, dan satu NIP orang asing.
    let mut baris = isi_ukuran(&templat, NIP_A, "L");
    let mut lain = templat[1].sel.clone();
    lain.resize(NAMA_KOLOM_PAKAIAN + 1, String::new());
    lain[NAMA_KOLOM_PAKAIAN] = "ZZZ".to_string();
    if lain[0] == NIP_A {
        // Hanya ada satu pegawai di templat: pakai baris yang sama untuk ukuran yang salah dan
        // tambahkan orang asing di bawahnya.
        baris[1][NAMA_KOLOM_PAKAIAN] = "ZZZ".to_string();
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
        &berkas(&baris),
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
        galat
            .iter()
            .any(|g| g["kolom"].as_str().is_some_and(|k| !k.is_empty())),
        "kolom yang salah disebut: {galat:?}"
    );
    assert_eq!(
        ukuran_tersimpan(&server, &pengajuan_id, NIP_A).await,
        None,
        "baris yang benar pun tidak disimpan"
    );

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

    let pas = vec![b'x'; BATAS];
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

    let lebih = vec![b'x'; BATAS + 1];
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
    let jauh = vec![b'x'; 3 * BATAS];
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
    assert!(
        r.text().contains("Excel"),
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
        &berkas(&isi_ukuran(&templat, NIP_A, "L")),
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
    let asing = berkas(&[
        vec!["Kolom A".to_string(), "Kolom B".to_string()],
        vec!["1".to_string(), "2".to_string()],
    ]);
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
    let terisi = berkas(&isi_ukuran(&templat, NIP_A, "L"));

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
