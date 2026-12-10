//! Gambar referensi pakaian dinas (V022): satu per jenis pakaian dan satu per spesifikasi.
//!
//! Dibaca semua peran, dipasang dan dihapus admin dan validator pusat. Berkas diperiksa dengan
//! kebijakan unggah server (ekstensi dalam daftar putih dan cocok dengan isinya), dibatasi 1 MiB dan
//! 4000 piksel per sisi, dan HARUS bisa didekode: hanya PNG/JPEG yang diterima, dan berkas
//! terpotong tak boleh menimpa gambar yang sedang berfungsi.

use super::pakaian_dinas_pengisian_test::{OPERATOR, PUSAT, SATKER_A, delete, get, headers, post};
use crate::common::{setup_test_app, teardown_test_db};
use axum_test::TestServer;
use serde_json::{Value, json};

const ADMIN: &str = "00000000-0000-0000-0000-000000000003";
const BATAS: &str = "----simpelGambarBatas7MA4YWxkTrZu0gW";

/// PNG sungguhan (dapat didekode); `isi` mengubah pikselnya sehingga checksum-nya berbeda.
fn png(isi: u8) -> Vec<u8> {
    kodekan(image::ImageFormat::Png, 24, 16, isi)
}

fn jpeg() -> Vec<u8> {
    kodekan(image::ImageFormat::Jpeg, 24, 16, 7)
}

fn kodekan(format: image::ImageFormat, lebar: u32, tinggi: u32, isi: u8) -> Vec<u8> {
    let gambar = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(lebar, tinggi, |x, y| {
        image::Rgb([(x * 9) as u8 ^ isi, (y * 11) as u8, isi.wrapping_mul(31)])
    }));
    let mut keluar = std::io::Cursor::new(Vec::new());
    gambar.write_to(&mut keluar, format).unwrap();
    keluar.into_inner()
}

/// PUT multipart dengan bidang `file`. Dirakit tangan: tak ada pustaka multipart di sisi klien tes.
async fn unggah(
    server: &TestServer,
    path: &str,
    role: &str,
    user: &str,
    nama_berkas: &str,
    isi: &[u8],
    bidang: &str,
) -> axum_test::TestResponse {
    let mut badan = format!(
        "--{BATAS}\r\nContent-Disposition: form-data; name=\"{bidang}\"; filename=\"{nama_berkas}\"\r\n\
         Content-Type: application/octet-stream\r\n\r\n"
    )
    .into_bytes();
    badan.extend_from_slice(isi);
    badan.extend_from_slice(format!("\r\n--{BATAS}--\r\n").as_bytes());
    let mut req = server
        .put(path)
        .content_type(&format!("multipart/form-data; boundary={BATAS}"))
        .bytes(badan.into());
    for (k, v) in headers(role, user, SATKER_A) {
        req = req.add_header(k, v);
    }
    req.await
}

async fn jenis_pertama(server: &TestServer) -> String {
    let r = get(
        server,
        "/pakaian-dinas/jenis?page=1&per_page=100",
        "admin",
        ADMIN,
        SATKER_A,
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    r.json::<Value>()["data"][0]["id"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn versi_jenis(server: &TestServer, id: &str) -> Option<String> {
    let r = get(
        server,
        "/pakaian-dinas/jenis?page=1&per_page=100",
        "operator_satker",
        OPERATOR,
        SATKER_A,
    )
    .await;
    r.json::<Value>()["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["id"] == id)
        .and_then(|j| j["gambar_versi"].as_str().map(str::to_string))
}

#[tokio::test]
async fn admin_yang_juga_validator_pusat_memasang_gambar_dicatat_sebagai_admin() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let id = jenis_pertama(&server).await;
    let jalan = format!("/pakaian-dinas/jenis/{id}/gambar");

    let r = unggah(
        &server,
        &jalan,
        "admin,validator_pusat",
        ADMIN,
        "pdh.png",
        &png(1),
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());

    let r = get(
        &server,
        &format!("/audit?module=pakaian_dinas&resource_id={id}&per_page=200"),
        "admin",
        ADMIN,
        SATKER_A,
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    let rows = &r.json::<Value>()["data"];
    let row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["action_name"] == json!("pakaian_dinas.gambar.jenis.pasang"))
        .unwrap_or_else(|| panic!("no image audit row: {rows}"));
    assert_eq!(
        row["actor_role"],
        json!("admin"),
        "require_any_role_or_admin authorizes the administrator first: {row}"
    );

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn gambar_jenis_dipasang_pusat_dan_admin_dan_dibaca_semua_peran() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let id = jenis_pertama(&server).await;
    let jalan = format!("/pakaian-dinas/jenis/{id}/gambar");

    assert_eq!(versi_jenis(&server, &id).await, None, "belum ada gambar");
    let r = get(&server, &jalan, "operator_satker", OPERATOR, SATKER_A).await;
    assert_eq!(r.status_code(), 404, "belum dipasang: {}", r.text());

    // Peran baca-saja ditolak di setiap pintu tulis.
    for peran in ["operator_satker", "validator_wilayah", "validator_satker"] {
        let r = unggah(&server, &jalan, peran, OPERATOR, "a.png", &png(1), "file").await;
        assert_eq!(r.status_code(), 403, "{peran} PUT: {}", r.text());
        let r = delete(&server, &jalan, peran, OPERATOR, SATKER_A).await;
        assert_eq!(r.status_code(), 403, "{peran} DELETE: {}", r.text());
    }

    // Validator pusat memasang.
    let r = unggah(
        &server,
        &jalan,
        "validator_pusat",
        PUSAT,
        "pdh.png",
        &png(1),
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    let versi1 = r.json::<Value>()["data"]["gambar_versi"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(versi1.len(), 16);
    assert_eq!(
        versi_jenis(&server, &id).await.as_deref(),
        Some(versi1.as_str()),
        "daftar membawa versinya"
    );

    // Semua peran membaca, dengan jenis isi yang benar dan tanpa menebak jenis (nosniff).
    let r = get(&server, &jalan, "operator_satker", OPERATOR, SATKER_A).await;
    assert_eq!(r.status_code(), 200);
    assert_eq!(r.header("content-type"), "image/png");
    assert_eq!(r.header("x-content-type-options"), "nosniff");
    assert_eq!(r.as_bytes().to_vec(), png(1), "isi persis sama");
    let etag = r.header("etag").to_str().unwrap().to_string();

    // Tak berubah → 304 tanpa isi.
    let mut req = server.get(&jalan).add_header(
        axum::http::header::IF_NONE_MATCH,
        axum::http::HeaderValue::from_str(&etag).unwrap(),
    );
    for (k, v) in headers("operator_satker", OPERATOR, SATKER_A) {
        req = req.add_header(k, v);
    }
    let r = req.await;
    assert_eq!(r.status_code(), 304, "ETag cocok");
    assert!(r.as_bytes().is_empty());

    // Admin mengganti dengan JPEG: ETag, versi, dan jenis isi berganti.
    let r = unggah(&server, &jalan, "admin", ADMIN, "baru.jpg", &jpeg(), "file").await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    let versi2 = r.json::<Value>()["data"]["gambar_versi"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(versi1, versi2);
    let r = get(&server, &jalan, "validator_pusat", PUSAT, SATKER_A).await;
    assert_eq!(r.header("content-type"), "image/jpeg");
    assert_ne!(r.header("etag").to_str().unwrap(), etag);

    // Hapus oleh validator pusat; sesudahnya hilang, dan menghapus lagi 404.
    let r = delete(&server, &jalan, "validator_pusat", PUSAT, SATKER_A).await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    assert_eq!(versi_jenis(&server, &id).await, None);
    let r = get(&server, &jalan, "operator_satker", OPERATOR, SATKER_A).await;
    assert_eq!(r.status_code(), 404);
    let r = delete(&server, &jalan, "validator_pusat", PUSAT, SATKER_A).await;
    assert_eq!(r.status_code(), 404, "tak ada yang dihapus");

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn gambar_spesifikasi_punya_jalur_sendiri_dan_versinya_ada_di_daftar() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let spek: String = db
        .pool()
        .get()
        .await
        .unwrap()
        .query_one(
            "SELECT id::text AS id FROM perlengkapan.ms_spesifikasi_pakaian_dinas ORDER BY created_at LIMIT 1",
            &[],
        )
        .await
        .unwrap()
        .get("id");
    let jalan = format!("/pakaian-dinas/spesifikasi/{spek}/gambar");

    let r = unggah(
        &server,
        &jalan,
        "validator_pusat",
        PUSAT,
        "baju.png",
        &png(9),
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    let versi = r.json::<Value>()["data"]["gambar_versi"]
        .as_str()
        .unwrap()
        .to_string();

    // Daftar spesifikasi dan pembacaan by-id membawa versi; gambarnya sendiri ada di jalurnya.
    let r = get(
        &server,
        &format!("/pakaian-dinas/spesifikasi/{spek}"),
        "operator_satker",
        OPERATOR,
        SATKER_A,
    )
    .await;
    assert_eq!(r.json::<Value>()["data"]["gambar_versi"], versi.as_str());
    let r = get(
        &server,
        "/pakaian-dinas/spesifikasi?page=1&per_page=500",
        "operator_satker",
        OPERATOR,
        SATKER_A,
    )
    .await;
    let semua = r.json::<Value>();
    let baris = semua["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == spek.as_str())
        .unwrap();
    assert_eq!(baris["gambar_versi"], versi.as_str());
    let tanpa = semua["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["id"] != spek.as_str())
        .all(|s| s["gambar_versi"].is_null());
    assert!(tanpa, "spesifikasi lain tak ikut punya gambar");
    let r = get(&server, &jalan, "operator_satker", OPERATOR, SATKER_A).await;
    assert_eq!(r.as_bytes().to_vec(), png(9));

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn berkas_yang_bukan_gambar_raster_ditolak_apa_pun_namanya_dan_tak_ada_yang_tersimpan() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let id = jenis_pertama(&server).await;
    let jalan = format!("/pakaian-dinas/jenis/{id}/gambar");

    let besar = {
        let mut v = png(2);
        v.resize(1024 * 1024 + 1, 0);
        v
    };
    for (nama, isi, kata) in [
        (
            "x.png",
            b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>".to_vec(),
            "tidak sesuai dengan ekstensi",
        ),
        (
            "x.svg",
            b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec(),
            "tidak diizinkan",
        ),
        (
            "x.png",
            b"<html><script>alert(1)</script></html>".to_vec(),
            "tidak sesuai dengan ekstensi",
        ),
        (
            "x.png",
            b"GIF89a\x01\x00\x01\x00".to_vec(),
            "tidak sesuai dengan ekstensi",
        ),
        (
            "x.png",
            b"MZ\x90\x00\x03 bukan gambar".to_vec(),
            "tidak sesuai dengan ekstensi",
        ),
        // Ekstensi harus cocok dengan isinya, ke dua arah.
        ("x.jpg", png(1), "tidak sesuai dengan ekstensi"),
        ("x.png", jpeg(), "tidak sesuai dengan ekstensi"),
        // WebP tak termasuk daftar putih ekstensi gambar.
        (
            "x.webp",
            b"RIFF\0\0\0\0WEBPVP8 ".to_vec(),
            "tidak diizinkan",
        ),
        ("tanpa-ekstensi", png(1), "tidak memiliki ekstensi"),
        ("x.pdf", b"%PDF-1.4 isi".to_vec(), "PNG atau JPEG"),
        ("x.png", Vec::new(), "kosong"),
        ("besar.png", besar, "1 MB"),
    ] {
        let r = unggah(
            &server,
            &jalan,
            "validator_pusat",
            PUSAT,
            nama,
            &isi,
            "file",
        )
        .await;
        assert_eq!(
            r.status_code(),
            400,
            "{nama} {} byte: {}",
            isi.len(),
            r.text()
        );
        assert!(r.text().contains(kata), "pesan menjelaskan: {}", r.text());
    }
    // Bidang yang salah namanya: tak ada berkas.
    let r = unggah(
        &server,
        &jalan,
        "validator_pusat",
        PUSAT,
        "a.png",
        &png(3),
        "lain",
    )
    .await;
    assert_eq!(r.status_code(), 400, "{}", r.text());
    assert_eq!(
        versi_jenis(&server, &id).await,
        None,
        "satu pun tak tersimpan"
    );

    // Pemilik yang tak ada: 404, bukan galat kunci asing.
    let r = unggah(
        &server,
        "/pakaian-dinas/jenis/00000000-0000-4000-8000-000000000000/gambar",
        "validator_pusat",
        PUSAT,
        "a.png",
        &png(3),
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 404, "{}", r.text());

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn menghapus_jenis_ikut_menghapus_gambarnya() {
    let (app, db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let r = post(
        &server,
        "/pakaian-dinas/jenis",
        "admin",
        ADMIN,
        SATKER_A,
        json!({"nama": "Jenis Gambar Uji", "is_active": true}),
    )
    .await;
    assert_eq!(r.status_code(), 201, "{}", r.text());
    let id = r.json::<Value>()["data"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let jalan = format!("/pakaian-dinas/jenis/{id}/gambar");
    let r = unggah(&server, &jalan, "admin", ADMIN, "a.png", &png(5), "file").await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    let hitung = || async {
        db.pool()
            .get()
            .await
            .unwrap()
            .query_one(
                "SELECT COUNT(*) AS n FROM perlengkapan.pakaian_dinas_gambar WHERE jenis_id::text = $1",
                &[&id],
            )
            .await
            .unwrap()
            .get::<_, i64>("n")
    };
    assert_eq!(hitung().await, 1);
    let r = delete(
        &server,
        &format!("/pakaian-dinas/jenis/{id}"),
        "admin",
        ADMIN,
        SATKER_A,
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    assert_eq!(
        hitung().await,
        0,
        "gambar ikut terhapus (ON DELETE CASCADE)"
    );

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn gambar_terpotong_atau_rusak_tak_menimpa_gambar_yang_berfungsi() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let id = jenis_pertama(&server).await;
    let jalan = format!("/pakaian-dinas/jenis/{id}/gambar");

    let asli = png(1);
    let r = unggah(
        &server,
        &jalan,
        "validator_pusat",
        PUSAT,
        "asli.png",
        &asli,
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    let versi = versi_jenis(&server, &id).await;
    let etag = get(&server, &jalan, "operator_satker", OPERATOR, SATKER_A)
        .await
        .header("etag")
        .to_str()
        .unwrap()
        .to_string();

    // Tanda tangan utuh, isi terpotong; tanda tangan saja; sisa yang dirusak.
    let mut separuh = png(2);
    separuh.truncate(separuh.len() / 2);
    let mut rusak = png(3);
    let n = rusak.len();
    for b in &mut rusak[n / 2..] {
        *b = 0xAB;
    }
    let mut jpeg_semu = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F'];
    jpeg_semu.extend(std::iter::repeat_n(7u8, 64));
    let utuh_jpeg = jpeg();
    let separuh_jpeg = utuh_jpeg[..utuh_jpeg.len() / 2].to_vec();
    let hampir_jpeg = utuh_jpeg[..utuh_jpeg.len() - 2].to_vec();
    for (nama, isi) in [
        ("separuh.jpg", separuh_jpeg),
        ("hampir.jpg", hampir_jpeg),
        ("separuh.png", separuh),
        (
            "tanda.png",
            vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
        ),
        ("rusak.png", rusak),
        ("semu.jpg", jpeg_semu),
    ] {
        let r = unggah(
            &server,
            &jalan,
            "validator_pusat",
            PUSAT,
            nama,
            &isi,
            "file",
        )
        .await;
        assert_eq!(r.status_code(), 400, "{nama}: {}", r.text());
        assert!(
            r.text().contains("rusak atau terpotong"),
            "{nama}: {}",
            r.text()
        );
    }

    // Gambar lama, versinya, dan ETag-nya tak tersentuh; isinya masih persis yang asli.
    assert_eq!(versi_jenis(&server, &id).await, versi);
    let r = get(&server, &jalan, "operator_satker", OPERATOR, SATKER_A).await;
    assert_eq!(r.status_code(), 200);
    assert_eq!(r.header("etag").to_str().unwrap(), etag);
    assert_eq!(r.as_bytes().to_vec(), asli, "yang asli masih utuh");

    teardown_test_db(&db_name).await;
}

/// PNG berindeks 24×16 (tipe warna 3, empat warna). Potongan `PLTE`-nya ada bila `dengan_palet`.
fn png_berindeks(dengan_palet: bool) -> Vec<u8> {
    let mut keluar = Vec::new();
    {
        let mut penyandi = png::Encoder::new(&mut keluar, 24, 16);
        penyandi.set_color(png::ColorType::Indexed);
        penyandi.set_depth(png::BitDepth::Eight);
        penyandi.set_palette(vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0]);
        let mut penulis = penyandi.write_header().unwrap();
        let indeks: Vec<u8> = (0..24 * 16).map(|i| (i % 4) as u8).collect();
        penulis.write_image_data(&indeks).unwrap();
    }
    if dengan_palet {
        keluar
    } else {
        buang_potongan(&keluar, b"PLTE")
    }
}

/// `png` tanpa semua potongan bertipe `tipe` (potongan lain, termasuk CRC-nya, tak disentuh).
fn buang_potongan(png: &[u8], tipe: &[u8; 4]) -> Vec<u8> {
    let mut hasil = png[..8].to_vec();
    let mut i = 8;
    while i + 12 <= png.len() {
        let isi = u32::from_be_bytes(png[i..i + 4].try_into().unwrap()) as usize;
        let akhir = i + 12 + isi;
        if &png[i + 4..i + 8] != tipe {
            hasil.extend_from_slice(&png[i..akhir]);
        }
        i = akhir;
    }
    hasil
}

#[tokio::test]
async fn png_berindeks_tanpa_palet_tak_menimpa_gambar_yang_berfungsi() {
    // Isi pikselnya (indeks) utuh, tetapi tanpa potongan PLTE tak ada warna yang bisa dipetakan:
    // peramban tak dapat menampilkannya. Pendekode yang menyalin indeks sebagai piksel mentah
    // menganggapnya sah dan gambar yang sedang berfungsi tertimpa.
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let id = jenis_pertama(&server).await;
    let jalan = format!("/pakaian-dinas/jenis/{id}/gambar");

    let asli = png(1);
    let r = unggah(
        &server,
        &jalan,
        "validator_pusat",
        PUSAT,
        "asli.png",
        &asli,
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    let versi = versi_jenis(&server, &id).await;

    let tanpa_palet = png_berindeks(false);
    assert!(
        !tanpa_palet.windows(4).any(|w| w == b"PLTE")
            && tanpa_palet.windows(4).any(|w| w == b"IDAT"),
        "premise: the fixture has its pixel data and no palette"
    );
    let r = unggah(
        &server,
        &jalan,
        "validator_pusat",
        PUSAT,
        "tanpa-palet.png",
        &tanpa_palet,
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 400, "{}", r.text());
    assert!(r.text().contains("rusak atau terpotong"), "{}", r.text());

    // Yang lama tak tersentuh: versi dan isinya sama persis.
    assert_eq!(versi_jenis(&server, &id).await, versi);
    let r = get(&server, &jalan, "operator_satker", OPERATOR, SATKER_A).await;
    assert_eq!(r.as_bytes().to_vec(), asli, "yang asli masih utuh");

    // Kontrol: gambar berindeks yang SAMA dengan paletnya diterima, jadi penolakan tadi karena palet.
    let r = unggah(
        &server,
        &jalan,
        "validator_pusat",
        PUSAT,
        "berpalet.png",
        &png_berindeks(true),
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    assert_ne!(
        versi_jenis(&server, &id).await,
        versi,
        "the valid indexed PNG did replace it"
    );

    teardown_test_db(&db_name).await;
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for b in data {
        c ^= u32::from(*b);
        for _ in 0..8 {
            c = if c & 1 == 1 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

/// Pecah PNG jadi potongan (tipe, isi) dan rakit ulang dengan CRC yang BENAR: pendekode crate `png`
/// menolak CRC yang salah sebelum sampai ke palet, jadi berkas yang diuji harus utuh di tingkat itu.
fn potongan_dari(png: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
    let mut hasil = Vec::new();
    let mut i = 8;
    while i + 12 <= png.len() {
        let isi = u32::from_be_bytes(png[i..i + 4].try_into().unwrap()) as usize;
        hasil.push((
            png[i + 4..i + 8].try_into().unwrap(),
            png[i + 8..i + 8 + isi].to_vec(),
        ));
        i += 12 + isi;
    }
    hasil
}

fn rakit_dari(potongan: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut png = png_berindeks(true)[..8].to_vec();
    for (tipe, isi) in potongan {
        let badan = [&tipe[..], isi].concat();
        png.extend_from_slice(&(isi.len() as u32).to_be_bytes());
        png.extend_from_slice(&badan);
        png.extend_from_slice(&crc32(&badan).to_be_bytes());
    }
    png
}

/// PNG berindeks 24×16 dengan PLTE berisi `palet` apa adanya, dan tRNS bila `trns` ada.
fn png_berindeks_dengan(palet: &[u8], trns: Option<&[u8]>) -> Vec<u8> {
    let mut potongan = potongan_dari(&png_berindeks(true));
    let i = potongan.iter().position(|(t, _)| t == b"PLTE").unwrap();
    potongan[i].1 = palet.to_vec();
    if let Some(trns) = trns {
        potongan.insert(i + 1, (*b"tRNS", trns.to_vec()));
    }
    rakit_dari(&potongan)
}

#[tokio::test]
async fn png_berindeks_dengan_palet_tak_utuh_dijawab_400_dan_gambar_lama_tak_berubah() {
    // PLTE yang panjangnya bukan kelipatan 3 membuat crate `png` PANIK saat palet dikembangkan, dan
    // profil rilis memakai `panic = "abort"`: satu unggahan admin atau validator pusat mematikan
    // seluruh layanan perlengkapan. Berkasnya harus ditolak SEBELUM pendekode menyentuhnya.
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let id = jenis_pertama(&server).await;
    let jalan = format!("/pakaian-dinas/jenis/{id}/gambar");

    let asli = png(1);
    let r = unggah(
        &server,
        &jalan,
        "validator_pusat",
        PUSAT,
        "asli.png",
        &asli,
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    let versi = versi_jenis(&server, &id).await;
    let etag = get(&server, &jalan, "operator_satker", OPERATOR, SATKER_A)
        .await
        .header("etag")
        .to_str()
        .unwrap()
        .to_string();

    let empat_entri = [255u8, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 0];
    for (nama, berkas) in [
        (
            "palet-4-byte.png",
            png_berindeks_dengan(&[255, 0, 0, 0], None),
        ),
        (
            "palet-5-byte.png",
            png_berindeks_dengan(&[255, 0, 0, 0, 255], None),
        ),
        (
            "palet-766-byte.png",
            png_berindeks_dengan(&[7u8; 766], None),
        ),
        ("palet-kosong.png", png_berindeks_dengan(&[], None)),
        (
            "palet-771-byte.png",
            png_berindeks_dengan(&[7u8; 771], None),
        ),
        (
            "trns-lebih-panjang-dari-palet.png",
            png_berindeks_dengan(&empat_entri, Some(&[9u8; 5])),
        ),
    ] {
        let r = unggah(
            &server,
            &jalan,
            "validator_pusat",
            PUSAT,
            nama,
            &berkas,
            "file",
        )
        .await;
        assert_eq!(r.status_code(), 400, "{nama}: {}", r.text());
        assert!(
            r.text().contains("rusak atau terpotong"),
            "{nama}: {}",
            r.text()
        );

        // Setiap kali: gambar lama, versinya, dan ETag-nya tak tersentuh.
        assert_eq!(versi_jenis(&server, &id).await, versi, "{nama}");
        let r = get(&server, &jalan, "operator_satker", OPERATOR, SATKER_A).await;
        assert_eq!(r.status_code(), 200, "{nama}");
        assert_eq!(r.header("etag").to_str().unwrap(), etag, "{nama}");
        assert_eq!(r.as_bytes().to_vec(), asli, "{nama}: yang asli masih utuh");
    }

    // Kontrol: palet utuh (4 entri) dengan tRNS 4 nilai diterima, jadi penolakan tadi karena palet
    // dan tRNS-nya, bukan karena fixture-nya.
    let sah = png_berindeks_dengan(&empat_entri, Some(&[255, 128, 0, 255]));
    let r = unggah(
        &server,
        &jalan,
        "validator_pusat",
        PUSAT,
        "sah.png",
        &sah,
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    assert_ne!(
        versi_jenis(&server, &id).await,
        versi,
        "the valid one did replace it"
    );

    teardown_test_db(&db_name).await;
}

#[tokio::test]
async fn gambar_bom_dimensi_ditolak_walau_kecil_dalam_byte() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let id = jenis_pertama(&server).await;
    let jalan = format!("/pakaian-dinas/jenis/{id}/gambar");

    // 6000 x 8 piksel: puluhan KB, tetapi melampaui 4000 piksel per sisi.
    let bom = kodekan(image::ImageFormat::Png, 6000, 8, 1);
    assert!(bom.len() < 1024 * 1024);
    let r = unggah(
        &server,
        &jalan,
        "validator_pusat",
        PUSAT,
        "bom.png",
        &bom,
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 400, "{}", r.text());
    assert!(r.text().contains("Dimensi gambar"), "{}", r.text());
    assert_eq!(versi_jenis(&server, &id).await, None);

    teardown_test_db(&db_name).await;
}

/// Decoding is limited to two at a time and the rest queue: a burst of uploads must all finish
/// (permits are returned, nothing deadlocks) and each must have stored its own picture.
#[tokio::test]
async fn unggahan_bersamaan_mengantre_dan_semuanya_selesai() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let r = get(
        &server,
        "/pakaian-dinas/jenis?page=1&per_page=100",
        "admin",
        ADMIN,
        SATKER_A,
    )
    .await;
    let ids: Vec<String> = r.json::<Value>()["data"]
        .as_array()
        .unwrap()
        .iter()
        .take(6)
        .map(|j| j["id"].as_str().unwrap().to_string())
        .collect();
    assert!(
        ids.len() >= 4,
        "enough jenis seeded for a burst: {}",
        ids.len()
    );
    let gambar: Vec<Vec<u8>> = (0..ids.len()).map(|i| png(i as u8 + 1)).collect();

    let hasil = futures::future::join_all(ids.iter().zip(&gambar).map(|(id, isi)| {
        let server = &server;
        async move {
            unggah(
                server,
                &format!("/pakaian-dinas/jenis/{id}/gambar"),
                "validator_pusat",
                PUSAT,
                "a.png",
                isi,
                "file",
            )
            .await
        }
    }))
    .await;
    for (i, r) in hasil.iter().enumerate() {
        assert_eq!(r.status_code(), 200, "unggahan {i}: {}", r.text());
    }
    for (id, isi) in ids.iter().zip(&gambar) {
        let r = get(
            &server,
            &format!("/pakaian-dinas/jenis/{id}/gambar"),
            "operator_satker",
            OPERATOR,
            SATKER_A,
        )
        .await;
        assert_eq!(
            r.as_bytes().to_vec(),
            *isi,
            "setiap jenis menyimpan gambarnya sendiri"
        );
    }

    teardown_test_db(&db_name).await;
}

/// Foto bergerak Android dan sebagian kamera menaruh video atau trailer SESUDAH JPEG yang lengkap.
/// Gambar diamnya sah dan harus diterima; hanya gambar itu yang disimpan dan disajikan, tanpa
/// video, dan JPEG yang terpotong di dalam gambarnya tetap ditolak.
#[tokio::test]
async fn jpeg_lengkap_dengan_trailer_kamera_diterima_dan_hanya_gambarnya_disimpan() {
    let (app, _db, db_name) = setup_test_app().await;
    let server = TestServer::new(app);
    let id = jenis_pertama(&server).await;
    let jalan = format!("/pakaian-dinas/jenis/{id}/gambar");

    let still = jpeg();
    let mut foto_bergerak = still.clone();
    foto_bergerak.extend_from_slice(b"\0\0\0\x18ftypmp42\0\0\0\0mp42isom");
    foto_bergerak.extend_from_slice(&[0xFF, 0xD9, 0xFF, 0xD8, 0x12, 0x34, 0xFF, 0xD9]);
    foto_bergerak.extend(std::iter::repeat_n(0xA5u8, 8192));
    let r = unggah(
        &server,
        &jalan,
        "validator_pusat",
        PUSAT,
        "foto.jpg",
        &foto_bergerak,
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 200, "{}", r.text());
    let r = get(&server, &jalan, "operator_satker", OPERATOR, SATKER_A).await;
    assert_eq!(r.header("content-type"), "image/jpeg");
    assert_eq!(
        r.as_bytes().to_vec(),
        still,
        "hanya gambar diamnya disimpan; video/trailer dibuang"
    );

    // Terpotong DI DALAM gambarnya: ditolak, dan gambar yang ada tak berubah.
    let versi = versi_jenis(&server, &id).await;
    let mut terpotong = still[..still.len() / 2].to_vec();
    terpotong.extend_from_slice(&foto_bergerak[still.len()..]);
    let r = unggah(
        &server,
        &jalan,
        "validator_pusat",
        PUSAT,
        "terpotong.jpg",
        &terpotong,
        "file",
    )
    .await;
    assert_eq!(r.status_code(), 400, "{}", r.text());
    assert_eq!(versi_jenis(&server, &id).await, versi);

    teardown_test_db(&db_name).await;
}
