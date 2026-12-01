//! Gambar referensi pakaian dinas: pemeriksaan berkas yang diunggah.
//!
//! Berkas datang dari pengguna dan disajikan kembali ke SEMUA peran, jadi jenisnya ditentukan dari
//! ISI (tanda tangan berkas), bukan dari nama atau `Content-Type` yang dikirim klien, dan hanya
//! format raster yang dikenal yang diterima. SVG sengaja ditolak: ia dokumen yang dapat memuat
//! skrip, dan menyajikannya dari asal yang sama dengan aplikasi adalah XSS tersimpan.

/// Batas ukuran gambar, sama dengan CHECK pada tabel (1 MiB).
pub const MAKS_BYTE_GAMBAR: usize = 1024 * 1024;

const PNG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// Jenis isi yang sah untuk `data`, atau kalimat penjelasan mengapa ditolak.
pub fn periksa_gambar(data: &[u8]) -> Result<&'static str, String> {
    if data.is_empty() {
        return Err("Berkas kosong. Pilih gambar PNG, JPEG, atau WebP.".to_string());
    }
    if data.len() > MAKS_BYTE_GAMBAR {
        return Err(format!(
            "Gambar {:.1} MB melebihi batas 1 MB. Perkecil ukurannya lalu coba lagi.",
            data.len() as f64 / (1024.0 * 1024.0)
        ));
    }
    if data.starts_with(&PNG) {
        Ok("image/png")
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Ok("image/jpeg")
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Ok("image/webp")
    } else {
        Err("Format gambar tidak dikenal. Gunakan PNG, JPEG, atau WebP (bukan SVG, GIF, atau dokumen lain)."
            .to_string())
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

    fn png() -> Vec<u8> {
        let mut v = PNG.to_vec();
        v.extend_from_slice(&[0; 32]);
        v
    }

    #[test]
    fn the_three_raster_formats_are_recognised_by_their_content() {
        assert_eq!(periksa_gambar(&png()), Ok("image/png"));
        assert_eq!(
            periksa_gambar(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F', b'I', b'F']),
            Ok("image/jpeg")
        );
        let mut webp = b"RIFF".to_vec();
        webp.extend_from_slice(&[0, 0, 0, 0]);
        webp.extend_from_slice(b"WEBPVP8 ");
        assert_eq!(periksa_gambar(&webp), Ok("image/webp"));
    }

    #[test]
    fn what_is_not_a_known_raster_image_is_refused_whatever_it_is_called() {
        for (nama, isi) in [
            (
                "svg",
                &b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>"[..],
            ),
            ("html", b"<html><script>alert(1)</script></html>"),
            ("gif", b"GIF89a\x01\x00\x01\x00"),
            ("exe", b"MZ\x90\x00\x03"),
            ("teks", b"ini bukan gambar"),
            ("riff bukan webp", b"RIFF\x00\x00\x00\x00WAVEfmt "),
        ] {
            let e = periksa_gambar(isi).unwrap_err();
            assert!(e.contains("tidak dikenal"), "{nama}: {e}");
        }
    }

    #[test]
    fn an_empty_file_and_an_oversized_one_are_refused_with_a_reason() {
        assert!(periksa_gambar(&[]).unwrap_err().contains("kosong"));
        let mut besar = png();
        besar.resize(MAKS_BYTE_GAMBAR + 1, 0);
        assert!(periksa_gambar(&besar).unwrap_err().contains("1 MB"));
        let mut pas = png();
        pas.resize(MAKS_BYTE_GAMBAR, 0);
        assert_eq!(
            periksa_gambar(&pas),
            Ok("image/png"),
            "tepat di batas masih boleh"
        );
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
