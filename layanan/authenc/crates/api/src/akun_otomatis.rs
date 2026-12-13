//! Penguncian otomatis akun yang tak mengganti sandi awalnya.
//!
//! Aturannya hidup di SQL (`authenc.kunci_akun_sandi_awal()`, migrasi 010) supaya bisa diuji
//! langsung terhadap data; modul ini hanya memanggilnya dan mencabut token akun yang dikunci.
//! Mematikan akun lewat konsol IAM mencabut tokennya seketika; akun yang dimatikan di sini
//! harus sama (tanpa itu token yang sudah terbit tetap hidup sampai habis masa berlakunya).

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
