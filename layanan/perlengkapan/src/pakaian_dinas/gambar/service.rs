//! Aturan bisnis gambar referensi: memeriksa sebelum menyimpan, dan tak pernah menyimpan yang
//! gagal. Handler hanya menerjemahkan HTTP; SQL ada di `repository::gambar`.

use std::sync::{Arc, LazyLock};

use tokio::sync::Semaphore;
use uuid::Uuid;

use super::{GambarSah, periksa_gambar, versi_dari_checksum};
use crate::pakaian_dinas::repository::gambar::{GambarTersimpan, PemilikGambar};
use crate::pakaian_dinas::services::PakaianDinasService;
use crate::shared::error::{AppError, AppResult};

/// Dekode yang boleh berjalan bersamaan: SATU. Mendekode menghitung dan memakai memori (pendekode
/// JPEG progresif menyimpan seluruh koefisien gambar di luar anggaran alokasinya), prosesnya
/// melayani semua pengguna, dan podnya terbatas; pengunggah gambar referensi hanya segelintir
/// admin dan validator pusat, jadi mengantre tidak terasa dan beban tak pernah menumpuk.
const DEKODE_BERSAMAAN: usize = 1;

static ANTRIAN_DEKODE: LazyLock<Arc<Semaphore>> =
    LazyLock::new(|| Arc::new(Semaphore::new(DEKODE_BERSAMAAN)));

/// Jalankan `kerja` (berat, memblokir) setelah mendapat izin dari `antrian`, di utas pemblokir.
///
/// Izin ikut masuk KE DALAM kerja dan dilepas ketika kerjanya selesai, bukan ketika pemanggilnya
/// berhenti menunggu. Bila izin dipegang oleh future pemanggil, pengunggah yang memutus koneksi
/// di tengah dekode menghentikan future itu dan izinnya terlepas, padahal utas pemblokir (yang
/// tak bisa dibatalkan) masih menghitung: unggahan lain boleh mulai dan batasnya terlampaui.
async fn dalam_antrian<T, F>(antrian: &Arc<Semaphore>, kerja: F) -> AppResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let izin = Arc::clone(antrian)
        .acquire_owned()
        .await
        .map_err(|_| AppError::Internal("Antrian pemeriksaan gambar tertutup".to_string()))?;
    tokio::task::spawn_blocking(move || {
        let hasil = kerja();
        drop(izin);
        hasil
    })
    .await
    .map_err(|_| AppError::Internal("Pemeriksaan gambar terhenti".to_string()))
}

impl PakaianDinasService {
    /// Periksa lalu pasang atau ganti gambar `pemilik`; mengembalikan versinya yang baru.
    ///
    /// Pemeriksaan (termasuk dekode, yang menghitung) selesai SEBELUM apa pun ditulis, jadi
    /// berkas yang rusak tak menyentuh gambar yang sedang berfungsi.
    pub async fn pasang_gambar(
        &self,
        pemilik: PemilikGambar,
        nama_berkas: String,
        tipe_klien: Option<String>,
        data: Vec<u8>,
        oleh: Uuid,
    ) -> AppResult<String> {
        let sah: GambarSah = dalam_antrian(&ANTRIAN_DEKODE, move || {
            periksa_gambar(&nama_berkas, tipe_klien.as_deref(), &data)
        })
        .await??;
        self.repository
            .simpan_gambar(
                pemilik,
                sah.content_type,
                &sah.byte,
                &sah.checksum,
                Some(oleh),
            )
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    /// Melepas pekerjaan yang menunggu isyarat saat tes selesai, juga saat tes gagal.
    struct Lepaskan(Arc<AtomicBool>);

    impl Drop for Lepaskan {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    /// Tunggu sampai `kondisi` benar (paling lama 5 detik), tanpa tidur panjang yang rapuh.
    async fn tunggu(kondisi: impl Fn() -> bool) {
        for _ in 0..500 {
            if kondisi() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("kondisi tak terpenuhi dalam 5 detik");
    }

    #[tokio::test]
    async fn the_permit_is_held_until_the_work_ends_even_if_the_caller_goes_away() {
        let antrian = Arc::new(Semaphore::new(1));
        let mulai = Arc::new(AtomicBool::new(false));
        let lepas = Arc::new(AtomicBool::new(false));
        // Bila sebuah assert di bawah gagal, utas pemblokir harus tetap dilepas: menutup runtime uji
        // menunggunya, dan tes yang gagal akan menggantung alih-alih melapor.
        let _jaga = Lepaskan(Arc::clone(&lepas));

        let (m, l) = (Arc::clone(&mulai), Arc::clone(&lepas));
        let antrian2 = Arc::clone(&antrian);
        let pemanggil = tokio::spawn(async move {
            dalam_antrian(&antrian2, move || {
                m.store(true, Ordering::SeqCst);
                while !l.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(5));
                }
            })
            .await
        });
        tunggu(|| mulai.load(Ordering::SeqCst)).await;
        assert_eq!(antrian.available_permits(), 0, "dekode sedang berjalan");

        // Pengunggah memutus koneksi: future pemanggil dihentikan di tengah dekode.
        pemanggil.abort();
        let _ = pemanggil.await;
        assert_eq!(
            antrian.available_permits(),
            0,
            "utas pemblokir masih menghitung, jadi izinnya belum boleh kembali"
        );
        // Dan unggahan lain tak bisa mulai di sela itu.
        assert!(antrian.try_acquire().is_err());

        lepas.store(true, Ordering::SeqCst);
        tunggu(|| antrian.available_permits() == 1).await;
    }

    #[tokio::test]
    async fn work_runs_one_at_a_time_and_the_next_starts_when_the_first_ends() {
        let antrian = Arc::new(Semaphore::new(DEKODE_BERSAMAAN));
        let aktif = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let puncak = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let tugas: Vec<_> = (0..6)
            .map(|_| {
                let (antrian, aktif, puncak) = (
                    Arc::clone(&antrian),
                    Arc::clone(&aktif),
                    Arc::clone(&puncak),
                );
                tokio::spawn(async move {
                    dalam_antrian(&antrian, move || {
                        let sekarang = aktif.fetch_add(1, Ordering::SeqCst) + 1;
                        puncak.fetch_max(sekarang, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(15));
                        aktif.fetch_sub(1, Ordering::SeqCst);
                    })
                    .await
                })
            })
            .collect();
        for t in tugas {
            t.await.unwrap().unwrap();
        }
        assert_eq!(puncak.load(Ordering::SeqCst), DEKODE_BERSAMAAN);
        assert_eq!(antrian.available_permits(), DEKODE_BERSAMAAN);
    }
}
