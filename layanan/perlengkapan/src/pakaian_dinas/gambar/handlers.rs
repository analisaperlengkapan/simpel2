//! HTTP untuk gambar referensi: multipart, peran, dan ETag. Aturan ada di `service`.

use axum::{
    Json,
    extract::{Multipart, Path, State},
    http::{HeaderMap, HeaderName, StatusCode, header},
    response::{IntoResponse, Response},
};
use uuid::Uuid;

use crate::pakaian_dinas::audit as jejak;
use crate::pakaian_dinas::handlers::REFERENSI_UKURAN_EDITOR;
use crate::pakaian_dinas::repository::gambar::PemilikGambar;
use crate::pakaian_dinas::services::PakaianDinasService;
use crate::shared::error::{AppError, bad_request};
use crate::shared::middleware::Claims;
use lib_perlengkapan::audit::AuditAction;
use lib_perlengkapan::response::ApiResponse;

/// Jawaban pemasangan gambar: versi barunya, untuk layar yang langsung menampilkannya.
#[derive(Debug, serde::Serialize)]
pub struct GambarDipasang {
    pub gambar_versi: String,
}

/// Berkas yang diunggah, belum diperiksa.
struct BerkasUnggahan {
    nama: String,
    tipe_klien: Option<String>,
    isi: Vec<u8>,
}

/// Bidang `file` dari permintaan multipart.
async fn baca_berkas(mut multipart: Multipart) -> Result<BerkasUnggahan, AppError> {
    while let Some(bidang) = multipart
        .next_field()
        .await
        .map_err(|_| bad_request("Gagal membaca berkas yang diunggah"))?
    {
        if bidang.name() == Some("file") {
            let nama = bidang.file_name().unwrap_or_default().to_string();
            let tipe_klien = bidang.content_type().map(str::to_string);
            let isi = bidang.bytes().await.map_err(|_| {
                bad_request("Gagal membaca berkas yang diunggah (mungkin lebih dari 1 MB)")
            })?;
            return Ok(BerkasUnggahan {
                nama,
                tipe_klien,
                isi: isi.to_vec(),
            });
        }
    }
    Err(bad_request("Pilih berkas gambar (PNG atau JPEG)"))
}

/// Apakah `If-None-Match` memuat ETag ini?
fn etag_cocok(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            v.split(',')
                .any(|t| t.trim().trim_start_matches("W/") == etag)
        })
}

/// Sajikan gambar `pemilik`, dengan ETag: layar memeriksanya tiap kali (`no-cache`) dan server
/// menjawab 304 TANPA membaca isinya dari basis data bila tak berubah. Dibaca semua peran,
/// seperti referensi yang digambarkannya.
async fn sajikan_gambar(
    service: &PakaianDinasService,
    pemilik: PemilikGambar,
    headers: &HeaderMap,
) -> Result<Response, AppError> {
    let umum = |etag: String| {
        [
            (header::ETAG, etag),
            (header::CACHE_CONTROL, "private, no-cache".to_string()),
        ]
    };
    // Hanya permintaan bersyarat yang perlu tahu checksum lebih dulu; tanpa `If-None-Match`
    // isinya sendiri sudah membawa checksum-nya, jadi tak ada kueri kedua.
    if headers.contains_key(header::IF_NONE_MATCH) {
        let etag = format!("\"{}\"", service.checksum_gambar_tersimpan(pemilik).await?);
        if etag_cocok(headers, &etag) {
            return Ok((StatusCode::NOT_MODIFIED, umum(etag)).into_response());
        }
    }
    // Isinya sendiri membawa checksum-nya: bila gambar diganti di antara dua pembacaan, ETag yang
    // dikirim tetap milik byte yang dikirim.
    let gambar = service.ambil_gambar(pemilik).await?;
    Ok((
        [
            (header::CONTENT_TYPE, gambar.content_type),
            (
                HeaderName::from_static("x-content-type-options"),
                "nosniff".to_string(),
            ),
        ],
        umum(format!("\"{}\"", gambar.checksum)),
        gambar.data,
    )
        .into_response())
}

/// GET /pakaian-dinas/jenis/{id}/gambar
pub async fn get_gambar_jenis(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    _claims: Claims,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    sajikan_gambar(&service, PemilikGambar::Jenis(id), &headers).await
}

/// PUT /pakaian-dinas/jenis/{id}/gambar (multipart, bidang `file`) — admin dan validator pusat.
pub async fn pasang_gambar_jenis(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
    multipart: Multipart,
) -> Result<Json<ApiResponse<GambarDipasang>>, AppError> {
    // Admin dan validator pusat; peran lain hanya melihat (sama dengan referensi ukuran).
    claims.require_any_role_or_admin(REFERENSI_UKURAN_EDITOR)?;
    let berkas = baca_berkas(multipart).await?;
    let gambar_versi = service
        .pasang_gambar(
            PemilikGambar::Jenis(id),
            berkas.nama,
            berkas.tipe_klien,
            berkas.isi,
            claims.user_id,
        )
        .await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role_or_admin(REFERENSI_UKURAN_EDITOR),
            AuditAction::Update,
            "pakaian_dinas.gambar.jenis.pasang",
            "jenis_pakaian_dinas",
            Some(id.to_string()),
            "Memasang gambar referensi jenis pakaian dinas",
        ))
        .await;
    Ok(Json(ApiResponse::success(
        GambarDipasang { gambar_versi },
        "Gambar berhasil disimpan".to_string(),
    )))
}

/// DELETE /pakaian-dinas/jenis/{id}/gambar — admin dan validator pusat.
pub async fn hapus_gambar_jenis(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
) -> Result<Json<ApiResponse<()>>, AppError> {
    claims.require_any_role_or_admin(REFERENSI_UKURAN_EDITOR)?;
    service.hapus_gambar(PemilikGambar::Jenis(id)).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role_or_admin(REFERENSI_UKURAN_EDITOR),
            AuditAction::Delete,
            "pakaian_dinas.gambar.jenis.hapus",
            "jenis_pakaian_dinas",
            Some(id.to_string()),
            "Menghapus gambar referensi jenis pakaian dinas",
        ))
        .await;
    Ok(Json(ApiResponse::success(
        (),
        "Gambar berhasil dihapus".to_string(),
    )))
}

/// GET /pakaian-dinas/spesifikasi/{id}/gambar
pub async fn get_gambar_spesifikasi(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    _claims: Claims,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    sajikan_gambar(&service, PemilikGambar::Spesifikasi(id), &headers).await
}

/// PUT /pakaian-dinas/spesifikasi/{id}/gambar (multipart, bidang `file`) — admin dan validator pusat.
pub async fn pasang_gambar_spesifikasi(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
    multipart: Multipart,
) -> Result<Json<ApiResponse<GambarDipasang>>, AppError> {
    claims.require_any_role_or_admin(REFERENSI_UKURAN_EDITOR)?;
    let berkas = baca_berkas(multipart).await?;
    let gambar_versi = service
        .pasang_gambar(
            PemilikGambar::Spesifikasi(id),
            berkas.nama,
            berkas.tipe_klien,
            berkas.isi,
            claims.user_id,
        )
        .await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role_or_admin(REFERENSI_UKURAN_EDITOR),
            AuditAction::Update,
            "pakaian_dinas.gambar.spesifikasi.pasang",
            "spesifikasi_pakaian_dinas",
            Some(id.to_string()),
            "Memasang gambar referensi spesifikasi pakaian dinas",
        ))
        .await;
    Ok(Json(ApiResponse::success(
        GambarDipasang { gambar_versi },
        "Gambar berhasil disimpan".to_string(),
    )))
}

/// DELETE /pakaian-dinas/spesifikasi/{id}/gambar — admin dan validator pusat.
pub async fn hapus_gambar_spesifikasi(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
) -> Result<Json<ApiResponse<()>>, AppError> {
    claims.require_any_role_or_admin(REFERENSI_UKURAN_EDITOR)?;
    service.hapus_gambar(PemilikGambar::Spesifikasi(id)).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role_or_admin(REFERENSI_UKURAN_EDITOR),
            AuditAction::Delete,
            "pakaian_dinas.gambar.spesifikasi.hapus",
            "spesifikasi_pakaian_dinas",
            Some(id.to_string()),
            "Menghapus gambar referensi spesifikasi pakaian dinas",
        ))
        .await;
    Ok(Json(ApiResponse::success(
        (),
        "Gambar berhasil dihapus".to_string(),
    )))
}
