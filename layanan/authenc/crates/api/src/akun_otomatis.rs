//! Penguncian otomatis akun yang tak mengganti sandi awalnya.
//!
//! Aturannya hidup di SQL (`authenc.kunci_akun_sandi_awal()`, migrasi 010) supaya bisa diuji
//! langsung terhadap data; modul ini memanggilnya. Pencabutan token akun yang dikunci ditulis oleh
//! fungsi SQL itu sendiri di pernyataan yang sama (migrasi 012), jadi tak bergantung pada langkah kedua
//! dari server; pencabutan di sini hanya sabuk kedua yang idempoten.

use authenc_storage::{Database, PostgresRevocationStore};
use tracing::{info, warn};

/// Satu putaran: kunci akun yang sudah lewat batas dan cabut tokennya. Mengembalikan jumlahnya.
pub async fn kunci_akun_sandi_awal(
    db: &Database,
    revocation: &PostgresRevocationStore,
) -> Result<usize, String> {
    let rows = db
        .query("SELECT authenc.kunci_akun_sandi_awal()", &[])
        .await
        .map_err(|e| format!("kunci_akun_sandi_awal gagal: {e}"))?;
    let mut dicabut = 0usize;
    for row in &rows {
        let id: uuid::Uuid = row.get(0);
        // Setelah akun dimatikan: tanpa pencabutan tokennya tetap sah sampai kedaluwarsa. Satu
        // kegagalan tak boleh menghentikan akun lain.
        match revocation
            .revoke_user(
                &id.to_string(),
                chrono::Utc::now() + chrono::Duration::days(8),
                Some("sandi awal tidak diganti"),
            )
            .await
        {
            Ok(()) => dicabut += 1,
            Err(e) => warn!(user_id = %id, "akun dikunci tetapi tokennya gagal dicabut: {e}"),
        }
    }
    if !rows.is_empty() {
        info!(
            "{} akun dikunci karena sandi awal tak diganti ({} tokennya dicabut)",
            rows.len(),
            dicabut
        );
    }
    Ok(rows.len())
}

/// Satu putaran: samakan akun dengan data pegawai MySIMKARI (pindah satker, nonaktif, aktif
/// kembali). Akun yang dinonaktifkan atau berpindah satker dicabut tokennya: klaim `satker_code`
/// ada di dalam token, jadi tanpa itu token lama tetap memegang satker lama sampai kedaluwarsa.
pub async fn sesuaikan_akun_dari_pegawai(
    db: &Database,
    revocation: &PostgresRevocationStore,
) -> Result<usize, String> {
    let rows = db
        .query(
            "SELECT user_id, tindakan FROM authenc.sesuaikan_akun_dari_pegawai()",
            &[],
        )
        .await
        .map_err(|e| format!("sesuaikan_akun_dari_pegawai gagal: {e}"))?;
    let (mut nonaktif, mut aktif, mut pindah) = (0usize, 0usize, 0usize);
    for row in &rows {
        let id: uuid::Uuid = row.get(0);
        let tindakan: String = row.get(1);
        match tindakan.as_str() {
            "aktifkan" => {
                aktif += 1;
                continue;
            }
            "nonaktifkan" => nonaktif += 1,
            _ => pindah += 1,
        }
        if let Err(e) = revocation
            .revoke_user(
                &id.to_string(),
                chrono::Utc::now() + chrono::Duration::days(8),
                Some("disesuaikan dengan data pegawai MySIMKARI"),
            )
            .await
        {
            warn!(user_id = %id, "akun disesuaikan tetapi tokennya gagal dicabut: {e}");
        }
    }
    if !rows.is_empty() {
        info!(
            "akun disesuaikan dengan MySIMKARI: {nonaktif} dinonaktifkan, {aktif} diaktifkan kembali, {pindah} pindah satker"
        );
    }
    Ok(rows.len())
}

/// Satu putaran: salin nama, jabatan, telepon, dan email pegawai ke akunnya (migrasi 014).
/// Mengembalikan jumlah akun yang berubah. Tak ada token yang dicabut: klaim yang menentukan data
/// apa yang boleh dilihat (`satker_code`, peran) tak disentuh di sini.
pub async fn perbarui_data_akun_dari_pegawai(db: &Database) -> Result<usize, String> {
    let row = db
        .query_one("SELECT authenc.perbarui_data_akun_dari_pegawai()", &[])
        .await
        .map_err(|e| format!("perbarui_data_akun_dari_pegawai gagal: {e}"))?;
    let jumlah: i32 = row.get(0);
    if jumlah > 0 {
        info!("{jumlah} akun diperbarui dari data pegawai MySIMKARI");
    }
    Ok(jumlah.unsigned_abs() as usize)
}
