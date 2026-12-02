//! HTTP: unduh templat Excel pengisian ukuran dan unggah berkas yang sudah diisi.
//!
//! Tipis: peran, multipart, dan batas ukuran di sini; aturan nilai di `impor`, berkas di `xlsx`,
//! SQL di `repository::roster`.

use axum::{
    Json,
    extract::{Path, State},
};
use uuid::Uuid;

use crate::pakaian_dinas::services::PakaianDinasService;
use crate::shared::error::*;
use crate::shared::middleware::Claims;
use crate::shared::satker_scope::SatkerScope;
use lib_perlengkapan::response::ApiResponse;

/// GET /pakaian-dinas/pengajuan/{pengajuan_id}/satker/{satker_code}/ukuran-excel
///
/// Daftar pegawai satker ini sebagai berkas Excel, dengan ukuran yang sudah tersimpan, untuk
/// diisi di luar aplikasi lalu diunggah kembali (`impor_ukuran_excel`). Dibaca dengan lingkup baca
/// yang sama dengan layar pengisian: siapa yang boleh melihat daftarnya boleh mengunduhnya.
pub async fn unduh_template_ukuran(
    State(service): State<PakaianDinasService>,
    Path((pengajuan_id, satker_code)): Path<(Uuid, String)>,
    claims: Claims,
) -> Result<axum::response::Response, AppError> {
    use axum::http::header;
    use axum::response::IntoResponse;

    service.catat_pengguna(&claims).await;
    let (roster, aturan) = service
        .repository
        .siapkan_template_ukuran(
            pengajuan_id,
            &satker_code,
            &SatkerScope::from_claims(&claims),
        )
        .await?;
    let buffer = crate::pakaian_dinas::xlsx_ukuran::buat_template(&roster, &aturan)?;
    // Kode satker dari URL menjadi bagian nama berkas: hanya karakter aman.
    let aman: String = satker_code
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let nama = format!("Ukuran_Pakaian_Dinas_{aman}.xlsx");
    Ok((
        [
            (
                header::CONTENT_TYPE,
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string(),
            ),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{nama}\""),
            ),
        ],
        buffer,
    )
        .into_response())
}

/// Batas berkas Excel unggahan: 2 MiB. Layar menolak yang lebih besar sebelum mengirim
/// (`MAKS_BYTE_UNGGAH` di `features/pakaian_dinas/excel_ukuran.rs`) dan menganggap TEPAT 2 MiB sah,
/// jadi server harus sependapat.
pub(crate) const MAKS_BYTE_EXCEL: usize = 2 * 1024 * 1024;

/// Badan permintaan lebih besar daripada berkasnya (bingkai multipart: batas, nama bidang, tipe).
/// Batas badan di rute diberi ruang sebanyak ini supaya berkas TEPAT di batas tidak jatuh karena
/// bingkainya, dan yang melebihi batas ditolak oleh pemeriksaan di handler dengan alasan yang jelas.
pub(crate) const RUANG_BINGKAI_MULTIPART: usize = 64 * 1024;

const GALAT_BACA_EXCEL: &str =
    "Gagal membaca berkas yang diunggah. Bila berkasnya lebih dari 2 MB, kurangi isinya dulu.";

/// POST /pakaian-dinas/pengajuan/{pengajuan_id}/satker/{satker_code}/ukuran-excel
///
/// Terapkan berkas Excel pengisian (multipart, bidang `file`). Berkas diperiksa seluruhnya; bila
/// ada satu kesalahan pun, tak ada yang disimpan dan jawabannya (`diterapkan: false`) memuat
/// daftar kesalahan dengan baris, NIP, dan kolomnya. Berkas yang bukan Excel sama sekali dijawab
/// 400 dengan kalimat penjelasan.
pub async fn impor_ukuran_excel(
    State(service): State<PakaianDinasService>,
    Path((pengajuan_id, satker_code)): Path<(Uuid, String)>,
    claims: Claims,
    mut multipart: axum::extract::Multipart,
) -> Result<Json<ApiResponse<crate::pakaian_dinas::impor_ukuran::HasilImporUkuran>>, AppError> {
    // Sama dengan pengisian per pegawai: tugas operator satker itu sendiri, dan menulis hanya ke
    // satkernya sendiri.
    claims.require_role("operator_satker")?;
    let scope = SatkerScope::own_satker_from_claims(&claims);

    let mut berkas: Option<Vec<u8>> = None;
    while let Some(bidang) = multipart
        .next_field()
        .await
        .map_err(|_| bad_request(GALAT_BACA_EXCEL))?
    {
        if bidang.name() == Some("file") {
            let data = bidang
                .bytes()
                .await
                .map_err(|_| bad_request(GALAT_BACA_EXCEL))?;
            if data.len() > MAKS_BYTE_EXCEL {
                return Err(bad_request(
                    "Berkas lebih dari 2 MB. Kurangi isinya atau bagi menjadi beberapa berkas.",
                ));
            }
            berkas = Some(data.to_vec());
            break;
        }
    }
    let berkas =
        berkas.ok_or_else(|| bad_request("Pilih berkas Excel (.xlsx) yang akan diunggah"))?;
    let lembar =
        crate::pakaian_dinas::xlsx_ukuran::baca_lembar(&berkas).map_err(|e| bad_request(&e))?;
    let hasil = service
        .repository
        .impor_ukuran(pengajuan_id, &satker_code, &lembar, &scope)
        .await?;
    let pesan = if hasil.diterapkan {
        format!(
            "Berkas diterapkan: {} pegawai diperbarui, {} tidak berubah",
            hasil.pegawai_diperbarui, hasil.pegawai_tetap
        )
    } else {
        format!(
            "Berkas tidak disimpan: {} kesalahan ditemukan",
            hasil.galat_total
        )
    };
    Ok(Json(ApiResponse::success(hasil, pesan)))
}
