//! Gambar referensi pakaian dinas (V022): satu per jenis pakaian dan satu per spesifikasi.
//!
//! * `mod.rs` (berkas ini) — aturan murni: apa yang boleh disimpan sebagai gambar;
//! * [`service`] — `PakaianDinasService`: memeriksa lalu menyimpan, menghapus, membaca;
//! * [`handlers`] — HTTP: multipart, peran, ETag; tanpa aturan bisnis;
//! * `repository::gambar` — SQL.
//!
//! Berkas datang dari pengguna dan disajikan kembali ke SEMUA peran, jadi kebijakan unggah server
//! (`shared::upload`: ekstensi dalam daftar putih, isi harus cocok dengan ekstensinya, jenis isi
//! diturunkan server) berlaku di sini juga, dan ditambah satu hal yang hanya berlaku bagi gambar:
//! berkas harus BISA DIDEKODE. Tanda tangan yang utuh dengan isi terpotong lolos pemeriksaan
//! tanda tangan, lalu menimpa gambar yang sedang berfungsi dengan berkas yang tak bisa
//! ditampilkan peramban. SVG sengaja tidak termasuk: ia dokumen yang dapat memuat skrip, dan
//! menyajikannya dari asal yang sama dengan aplikasi adalah XSS tersimpan.

pub mod handlers;
pub mod service;

use image::{ImageError, ImageFormat, Limits};

use crate::shared::error::AppError;
use crate::shared::upload::validate_upload;

/// Batas ukuran berkas, sama dengan CHECK pada tabel (1 MiB).
pub const MAKS_BYTE_GAMBAR: usize = 1024 * 1024;
/// Sisi terpanjang yang diterima, dalam piksel. Dibatasi terpisah dari ukuran berkas: PNG 1 MiB
/// dapat memuat puluhan ribu piksel per sisi yang saat didekode memakan gigabyte memori.
pub const MAKS_SISI_PIKSEL: u32 = 4000;
/// Memori yang boleh dialokasikan pendekode (RGBA 4000×4000 = 64 MB, jadi ini juga menolak PNG
/// 16-bit yang sebesar itu).
const MAKS_ALOKASI_BYTE: u64 = 72 * 1024 * 1024;

/// Gambar yang lolos pemeriksaan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GambarSah {
    /// `image/png` atau `image/jpeg`: diturunkan dari ekstensi yang cocok dengan isinya.
    pub content_type: &'static str,
    pub checksum: String,
    pub lebar: u32,
    pub tinggi: u32,
}

fn galat(pesan: impl Into<String>) -> AppError {
    AppError::BadRequest(pesan.into())
}

/// Periksa berkas yang diunggah: ukuran, kebijakan unggah server, lalu dekode.
///
/// `tipe_klien` hanya dipakai untuk menolak pertentangan (`.png` yang mengaku `text/html`); yang
/// disimpan selalu jenis yang diturunkan server.
pub fn periksa_gambar(
    nama_berkas: &str,
    tipe_klien: Option<&str>,
    data: &[u8],
) -> Result<GambarSah, AppError> {
    if data.is_empty() {
        return Err(galat("Berkas kosong. Pilih gambar PNG atau JPEG."));
    }
    if data.len() > MAKS_BYTE_GAMBAR {
        return Err(galat(format!(
            "Gambar {:.1} MB melebihi batas 1 MB. Perkecil ukurannya lalu coba lagi.",
            data.len() as f64 / (1024.0 * 1024.0)
        )));
    }
    let sah = validate_upload(nama_berkas, tipe_klien, data)?;
    let format = match sah.ext {
        "png" => ImageFormat::Png,
        "jpg" | "jpeg" => ImageFormat::Jpeg,
        _ => {
            return Err(galat(
                "Pilih gambar PNG atau JPEG (bukan SVG, GIF, WebP, atau dokumen lain).",
            ));
        }
    };
    let (lebar, tinggi) = dekode(data, format)?;
    Ok(GambarSah {
        content_type: sah.content_type,
        checksum: checksum_gambar(data),
        lebar,
        tinggi,
    })
}

/// Dekode penuh dengan batas dimensi dan alokasi, lalu kembalikan ukurannya. Gagal berarti
/// peramban pun tak akan dapat menampilkannya.
fn dekode(data: &[u8], format: ImageFormat) -> Result<(u32, u32), AppError> {
    let mut batas = Limits::default();
    batas.max_image_width = Some(MAKS_SISI_PIKSEL);
    batas.max_image_height = Some(MAKS_SISI_PIKSEL);
    batas.max_alloc = Some(MAKS_ALOKASI_BYTE);
    let mut pembaca = image::ImageReader::with_format(std::io::Cursor::new(data), format);
    pembaca.limits(batas);
    match pembaca.decode() {
        Ok(gambar) => Ok((gambar.width(), gambar.height())),
        Err(ImageError::Limits(_)) => Err(galat(format!(
            "Dimensi gambar melebihi batas {MAKS_SISI_PIKSEL}×{MAKS_SISI_PIKSEL} piksel. \
             Perkecil gambarnya lalu coba lagi."
        ))),
        Err(_) => Err(galat(
            "Gambar rusak atau terpotong sehingga tidak dapat ditampilkan. \
             Pilih berkas lain, atau simpan ulang gambarnya.",
        )),
    }
}

/// SHA-256 heksadesimal isi gambar: ETag dan versinya.
pub fn checksum_gambar(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(data))
}

/// Versi pendek yang dibawa daftar referensi (awalan checksum): cukup untuk membedakan dua gambar
/// pada pemilik yang sama dan untuk memecah cache peramban saat gambar diganti.
pub fn versi_dari_checksum(checksum: &str) -> String {
    checksum.chars().take(16).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, RgbImage};
    use std::io::Cursor;

    fn kodekan(format: ImageFormat, lebar: u32, tinggi: u32) -> Vec<u8> {
        let gambar = DynamicImage::ImageRgb8(RgbImage::from_fn(lebar, tinggi, |x, y| {
            image::Rgb([(x * 7) as u8, (y * 5) as u8, 90])
        }));
        let mut keluar = Cursor::new(Vec::new());
        gambar.write_to(&mut keluar, format).unwrap();
        keluar.into_inner()
    }

    fn png() -> Vec<u8> {
        kodekan(ImageFormat::Png, 40, 30)
    }

    fn jpeg() -> Vec<u8> {
        kodekan(ImageFormat::Jpeg, 40, 30)
    }

    #[test]
    fn a_real_png_and_a_real_jpeg_are_accepted_with_their_derived_type() {
        let a = periksa_gambar("baju.png", Some("image/png"), &png()).unwrap();
        assert_eq!((a.content_type, a.lebar, a.tinggi), ("image/png", 40, 30));
        let b = periksa_gambar("baju.JPG", None, &jpeg()).unwrap();
        assert_eq!(b.content_type, "image/jpeg");
        assert_eq!(periksa_gambar("baju.jpeg", None, &jpeg()).unwrap(), b);
        assert_eq!(b.checksum.len(), 64);
    }

    #[test]
    fn the_extension_must_agree_with_the_content() {
        // A JPEG named .png, a PNG named .jpg: the server policy refuses both.
        for (nama, isi) in [("x.png", jpeg()), ("x.jpg", png())] {
            let e = periksa_gambar(nama, None, &isi).unwrap_err().to_string();
            assert!(e.contains("tidak sesuai dengan ekstensi"), "{nama}: {e}");
        }
        // No extension, or one outside the picture allowlist.
        assert!(periksa_gambar("gambar", None, &png()).is_err());
        let e = periksa_gambar("x.pdf", None, b"%PDF-1.4 isi")
            .unwrap_err()
            .to_string();
        assert!(e.contains("PNG atau JPEG"), "{e}");
        // The client's own claim cannot contradict the name.
        let e = periksa_gambar("x.png", Some("text/html"), &png())
            .unwrap_err()
            .to_string();
        assert!(e.contains("Tipe konten"), "{e}");
    }

    #[test]
    fn webp_svg_gif_and_the_rest_are_refused_whatever_they_are_called() {
        let mut webp = b"RIFF".to_vec();
        webp.extend_from_slice(&[0, 0, 0, 0]);
        webp.extend_from_slice(b"WEBPVP8 ");
        for (nama, isi) in [
            ("x.webp", &webp[..]),
            (
                "x.svg",
                &b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>"[..],
            ),
            ("x.png", b"<html><script>alert(1)</script></html>"),
            ("x.png", b"GIF89a\x01\x00\x01\x00"),
            ("x.png", b"MZ\x90\x00\x03"),
            ("x.gif", b"GIF89a\x01\x00\x01\x00"),
        ] {
            assert!(
                periksa_gambar(nama, None, isi).is_err(),
                "{nama} {:?}",
                &isi[..isi.len().min(8)]
            );
        }
    }

    #[test]
    fn a_file_that_cannot_be_decoded_is_refused_even_with_an_intact_signature() {
        // The reported case: signature in place, image data cut off or never there.
        let mut terpotong = png();
        terpotong.truncate(terpotong.len() / 2);
        let e = periksa_gambar("x.png", None, &terpotong)
            .unwrap_err()
            .to_string();
        assert!(e.contains("rusak atau terpotong"), "{e}");
        let hanya_tanda = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        assert!(periksa_gambar("x.png", None, &hanya_tanda).is_err());
        let mut tanda_jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F', b'I', b'F'];
        tanda_jpeg.extend_from_slice(&[7; 64]);
        assert!(periksa_gambar("x.jpg", None, &tanda_jpeg).is_err());
        // Garbage after a valid header.
        let mut rusak = png();
        let n = rusak.len();
        for b in &mut rusak[n / 2..] {
            *b = 0xAB;
        }
        assert!(periksa_gambar("x.png", None, &rusak).is_err());
    }

    #[test]
    fn size_and_dimensions_are_bounded_separately() {
        assert!(
            periksa_gambar("x.png", None, &[])
                .unwrap_err()
                .to_string()
                .contains("kosong")
        );
        let mut besar = png();
        besar.resize(MAKS_BYTE_GAMBAR + 1, 0);
        assert!(
            periksa_gambar("x.png", None, &besar)
                .unwrap_err()
                .to_string()
                .contains("1 MB")
        );
        // Tiny in bytes, enormous in pixels: a decompression bomb is refused on its dimensions.
        let bom = kodekan(ImageFormat::Png, MAKS_SISI_PIKSEL + 1, 8);
        assert!(bom.len() < MAKS_BYTE_GAMBAR);
        let e = periksa_gambar("x.png", None, &bom).unwrap_err().to_string();
        assert!(e.contains("Dimensi gambar"), "{e}");
        // Exactly at the limit is fine.
        let pas = kodekan(ImageFormat::Png, MAKS_SISI_PIKSEL, 4);
        assert!(periksa_gambar("x.png", None, &pas).is_ok());
    }

    #[test]
    fn the_checksum_is_stable_and_the_version_is_its_prefix() {
        let a = checksum_gambar(&png());
        assert_eq!(a, checksum_gambar(&png()));
        assert_eq!(a.len(), 64);
        assert_ne!(a, checksum_gambar(b"lain"));
        assert_eq!(versi_dari_checksum(&a), &a[..16]);
    }
}
