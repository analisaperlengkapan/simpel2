//! Aturan bisnis gambar referensi: memeriksa sebelum menyimpan, dan tak pernah menyimpan yang
//! gagal. Handler hanya menerjemahkan HTTP; SQL ada di `repository::gambar`.

use uuid::Uuid;

use super::{periksa_gambar, versi_dari_checksum};
use crate::pakaian_dinas::repository::gambar::{GambarTersimpan, PemilikGambar};
use crate::pakaian_dinas::services::PakaianDinasService;
use crate::shared::error::{AppError, AppResult};

/// Dekode yang boleh berjalan bersamaan. Mendekode menghitung dan memakai memori (pendekode JPEG
/// progresif menyimpan seluruh koefisien gambar di luar anggaran alokasinya), dan prosesnya melayani
/// semua pengguna: unggahan yang bertumpuk mengantre, bukan saling menambah beban.
const DEKODE_BERSAMAAN: usize = 2;

static ANTRIAN_DEKODE: std::sync::LazyLock<tokio::sync::Semaphore> =
    std::sync::LazyLock::new(|| tokio::sync::Semaphore::new(DEKODE_BERSAMAAN));

impl PakaianDinasService {
    /// Periksa lalu pasang atau ganti gambar `pemilik`; mengembalikan versinya yang baru.
    ///
    /// Pemeriksaan (termasuk dekode, yang menghitung) selesai SEBELUM apa pun ditulis, jadi
    /// berkas yang rusak tak menyentuh gambar yang sedang berfungsi, dan berjalan di utas
    /// pemblokir supaya tak menahan pekerja async.
    pub async fn pasang_gambar(
        &self,
        pemilik: PemilikGambar,
        nama_berkas: String,
        tipe_klien: Option<String>,
        data: Vec<u8>,
        oleh: Uuid,
    ) -> AppResult<String> {
        let _izin = ANTRIAN_DEKODE
            .acquire()
            .await
            .map_err(|_| AppError::Internal("Antrian pemeriksaan gambar tertutup".to_string()))?;
        let (sah, data) = tokio::task::spawn_blocking(move || {
            periksa_gambar(&nama_berkas, tipe_klien.as_deref(), &data).map(|sah| (sah, data))
        })
        .await
        .map_err(|_| AppError::Internal("Pemeriksaan gambar terhenti".to_string()))??;
        self.repository
            .simpan_gambar(pemilik, sah.content_type, &data, &sah.checksum, Some(oleh))
            .await?;
        Ok(versi_dari_checksum(&sah.checksum))
    }

    /// Hapus gambar `pemilik`; NotFound bila memang belum ada.
    pub async fn hapus_gambar(&self, pemilik: PemilikGambar) -> AppResult<()> {
        if self.repository.hapus_gambar(pemilik).await? {
            Ok(())
        } else {
            Err(AppError::NotFound("Gambar belum dipasang".to_string()))
        }
    }

    /// Checksum gambar `pemilik` tanpa membaca isinya: cukup untuk menjawab `If-None-Match`.
    pub async fn checksum_gambar_tersimpan(&self, pemilik: PemilikGambar) -> AppResult<String> {
        self.repository
            .get_gambar_checksum(pemilik)
            .await?
            .ok_or_else(|| AppError::NotFound("Gambar belum dipasang".to_string()))
    }

    /// Gambar `pemilik` beserta isinya.
    pub async fn ambil_gambar(&self, pemilik: PemilikGambar) -> AppResult<GambarTersimpan> {
        self.repository
            .get_gambar(pemilik)
            .await?
            .ok_or_else(|| AppError::NotFound("Gambar belum dipasang".to_string()))
    }
}
