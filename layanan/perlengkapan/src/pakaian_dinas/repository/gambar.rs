//! Gambar referensi pakaian dinas (V022): satu per jenis pakaian dan satu per spesifikasi.

use uuid::Uuid;

use super::PakaianDinasRepository;
use crate::shared::error::{AppError, AppResult, bad_request};

/// Siapa pemilik sebuah gambar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PemilikGambar {
    Jenis(Uuid),
    Spesifikasi(Uuid),
}

impl PemilikGambar {
    /// Nama kolom kunci asing. Konstanta, bukan masukan: aman disisipkan ke SQL.
    fn kolom(self) -> &'static str {
        match self {
            Self::Jenis(_) => "jenis_id",
            Self::Spesifikasi(_) => "spesifikasi_id",
        }
    }

    fn id(self) -> Uuid {
        match self {
            Self::Jenis(id) | Self::Spesifikasi(id) => id,
        }
    }

    fn tabel_pemilik(self) -> &'static str {
        match self {
            Self::Jenis(_) => "perlengkapan.ms_jenis_pakaian_dinas",
            Self::Spesifikasi(_) => "perlengkapan.ms_spesifikasi_pakaian_dinas",
        }
    }

    fn nama(self) -> &'static str {
        match self {
            Self::Jenis(_) => "Jenis pakaian dinas",
            Self::Spesifikasi(_) => "Spesifikasi pakaian dinas",
        }
    }
}

/// Satu gambar yang tersimpan.
#[derive(Debug, Clone)]
pub struct GambarTersimpan {
    pub content_type: String,
    pub data: Vec<u8>,
    pub checksum: String,
}

impl PakaianDinasRepository {
    /// Gambar milik `pemilik`, atau `None` bila belum dipasang.
    pub async fn get_gambar(&self, pemilik: PemilikGambar) -> AppResult<Option<GambarTersimpan>> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let sql = format!(
            "SELECT content_type, data, checksum FROM perlengkapan.pakaian_dinas_gambar \
             WHERE {} = $1",
            pemilik.kolom()
        );
        let row = client
            .query_opt(&sql, &[&pemilik.id()])
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Ok(row.map(|r| GambarTersimpan {
            content_type: r.get("content_type"),
            data: r.get("data"),
            checksum: r.get("checksum"),
        }))
    }

    /// Checksum gambar `pemilik` tanpa isinya, atau `None` bila belum dipasang: menjawab
    /// `If-None-Match` tanpa membaca bytea sampai 1 MiB dari basis data.
    pub async fn get_gambar_checksum(&self, pemilik: PemilikGambar) -> AppResult<Option<String>> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let sql = format!(
            "SELECT checksum FROM perlengkapan.pakaian_dinas_gambar WHERE {} = $1",
            pemilik.kolom()
        );
        let row = client
            .query_opt(&sql, &[&pemilik.id()])
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Ok(row.map(|r| r.get("checksum")))
    }

    /// Pasang atau ganti gambar `pemilik`. NotFound bila pemiliknya tak ada (jenis atau spesifikasi
    /// yang sudah dihapus), bukan galat kunci asing mentah.
    pub async fn simpan_gambar(
        &self,
        pemilik: PemilikGambar,
        content_type: &str,
        data: &[u8],
        checksum: &str,
        oleh: Option<Uuid>,
    ) -> AppResult<()> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let ada = client
            .query_opt(
                &format!("SELECT 1 FROM {} WHERE id = $1", pemilik.tabel_pemilik()),
                &[&pemilik.id()],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        if ada.is_none() {
            return Err(AppError::NotFound(format!(
                "{} tidak ditemukan",
                pemilik.nama()
            )));
        }
        let kolom = pemilik.kolom();
        let sql = format!(
            "INSERT INTO perlengkapan.pakaian_dinas_gambar \
                 ({kolom}, content_type, data, ukuran_byte, checksum, diubah_oleh) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT ({kolom}) WHERE {kolom} IS NOT NULL DO UPDATE \
             SET content_type = EXCLUDED.content_type, data = EXCLUDED.data, \
                 ukuran_byte = EXCLUDED.ukuran_byte, checksum = EXCLUDED.checksum, \
                 diubah_oleh = EXCLUDED.diubah_oleh, updated_at = now()"
        );
        client
            .execute(
                &sql,
                &[
                    &pemilik.id(),
                    &content_type,
                    &data,
                    &(data.len() as i32),
                    &checksum,
                    &oleh,
                ],
            )
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Ok(())
    }

    /// Hapus gambar `pemilik`. `false` bila memang tak ada.
    pub async fn hapus_gambar(&self, pemilik: PemilikGambar) -> AppResult<bool> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        let sql = format!(
            "DELETE FROM perlengkapan.pakaian_dinas_gambar WHERE {} = $1",
            pemilik.kolom()
        );
        let n = client
            .execute(&sql, &[&pemilik.id()])
            .await
            .map_err(|e| bad_request(&e.to_string()))?;
        Ok(n > 0)
    }
}
