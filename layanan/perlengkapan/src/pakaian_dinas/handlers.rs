//! # Pakaian Dinas HTTP Handlers
//!
//! Request handlers for Pakaian Dinas API endpoints.
//! Follows Axum 0.8.x patterns with proper error handling.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use serde::Deserialize;
use uuid::Uuid;

use super::audit as jejak;
use super::models::*;
use super::services::{Aktor, PakaianDinasService};
use crate::shared::error::*;
use crate::shared::middleware::Claims;
use crate::shared::pagination::PaginationQuery;
use crate::shared::satker_scope::SatkerScope;
use lib_perlengkapan::audit::{AuditAction, AuditEvent};
use lib_perlengkapan::response::{ApiResponse, PaginatedResponse};

// ============ Query Parameters ============

#[derive(Debug, Deserialize)]
pub struct JenisFilterQuery {
    #[serde(flatten)]
    pub pagination: PaginationQuery,
}

#[derive(Debug, Deserialize)]
pub struct SpesifikasiFilterQuery {
    #[serde(flatten)]
    pub pagination: PaginationQuery,
    /// Named for the column and the create DTO, which is also what the
    /// frontend has always sent. It used to be `jenis_id`, which nothing sent:
    /// serde drops unknown query keys, so the filter was permanently `None`
    /// and the endpoint answered 200 with EVERY jenis's spesifikasi. Both
    /// callers pass a jenis (the master drawer and the campaign form's
    /// picker), so the campaign form offered Toga rows under PDH.
    pub jenis_pakaian_dinas_id: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct SubSpesifikasiFilterQuery {
    #[serde(flatten)]
    pub pagination: PaginationQuery,
    pub spesifikasi_id: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct UkuranFilterQuery {
    pub group: Option<String>,
}

/// `?page=&per_page=&q=&status=` of the per-satker list of one pengajuan.
/// `q` searches the satker's name and code; `status` is a comma list of workflow codes.
#[derive(Debug, Deserialize)]
pub struct SatkerListQuery {
    #[serde(flatten)]
    pub pagination: PaginationQuery,
    pub q: Option<String>,
    pub status: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PengajuanFilterQuery {
    #[serde(flatten)]
    pub pagination: PaginationQuery,
    pub tahun: Option<i32>,
}

/// `?tahap=&satker_code=&terpilih=` of the readiness pre-flight.
///
/// `tahap` is `satker` | `wilayah` | `pusat`. `satker` takes `satker_code` and
/// answers for that one satker (a single-satker move). `wilayah` / `pusat` answer
/// for a BULK move; `terpilih` is the comma-separated list of participation rows
/// being moved, reported apart from the satker left behind. (`kecuali` is the old
/// name of `terpilih`, accepted so a front end cached from before still works.)
#[derive(Debug, Deserialize)]
pub struct KesiapanQuery {
    pub tahap: String,
    pub satker_code: Option<String>,
    #[serde(alias = "kecuali")]
    pub terpilih: Option<String>,
}

/// `terpilih` is a comma list. Blank entries are ignored; anything that is not a
/// UUID is a 400 rather than a silently ignored row.
fn parse_terpilih(raw: Option<&str>) -> AppResult<Vec<Uuid>> {
    raw.unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            Uuid::parse_str(s)
                .map_err(|_| bad_request("terpilih harus berupa daftar UUID dipisah koma"))
        })
        .collect()
}

#[derive(Debug, Deserialize)]
pub struct LaporanRekapQuery {
    pub pengajuan_id: Uuid,
    /// MySIMKARI `kode_satker` (V006/#94).
    pub satker_id: Option<String>,
    pub jenis_pakaian_id: Option<Uuid>,
    pub jenis_kelamin: Option<String>,
    pub eselon: Option<String>,
    pub jenis: Option<String>,
    /// Kejati penaung (`wilayah_code`) atau `pusat`; mempersempit bersama `satker_id`.
    pub wilayah: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LaporanDaftarQuery {
    #[serde(flatten)]
    pub pagination: PaginationQuery,
    pub pengajuan_id: Uuid,
    /// MySIMKARI `kode_satker` (V006/#94).
    pub satker_id: Option<String>,
    pub jenis_pakaian_id: Option<Uuid>,
    pub jenis_kelamin: Option<String>,
    pub eselon: Option<String>,
    pub jenis: Option<String>,
    /// Kejati penaung (`wilayah_code`) atau `pusat`; mempersempit bersama `satker_id`.
    pub wilayah: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LaporanKolomQuery {
    pub pengajuan_id: Uuid,
    pub jenis_pakaian_id: Option<Uuid>,
}

// ============ Master: Jenis Pakaian Dinas ============

pub async fn get_all_jenis_pakaian(
    State(service): State<PakaianDinasService>,
    Query(query): Query<JenisFilterQuery>,
    _claims: Claims,
) -> Result<Json<PaginatedResponse<JenisPakaianDinas>>, AppError> {
    query.pagination.validate()?;
    let (items, total) = service
        .get_all_jenis(query.pagination.page, query.pagination.per_page)
        .await?;

    Ok(Json(PaginatedResponse::new(
        items,
        total,
        query.pagination.page,
        query.pagination.per_page,
        "Jenis pakaian dinas berhasil diambil".to_string(),
    )))
}

pub async fn get_jenis_pakaian_by_id(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    _claims: Claims,
) -> Result<Json<ApiResponse<JenisPakaianDinas>>, AppError> {
    let item = service.get_jenis_by_id(id).await?;

    Ok(Json(ApiResponse::success(
        item,
        "Jenis pakaian dinas berhasil diambil".to_string(),
    )))
}

pub async fn create_jenis_pakaian(
    State(service): State<PakaianDinasService>,
    claims: Claims,
    Json(request): Json<CreateJenisPakaianDinasRequest>,
) -> Result<(StatusCode, Json<ApiResponse<JenisPakaianDinas>>), AppError> {
    // RBAC: master jenis pakaian hanya boleh diubah admin (plan §4.1).
    claims.require_admin()?;
    let item = service.create_jenis(request).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(lib_core::authz::ADMIN_ROLES),
            AuditAction::Create,
            "pakaian_dinas.jenis.create",
            "jenis_pakaian_dinas",
            Some(item.id.to_string()),
            format!("Menambah jenis pakaian dinas \"{}\"", item.nama),
        ))
        .await;

    Ok((
        StatusCode::CREATED,
        Json(ApiResponse::success(
            item,
            "Jenis pakaian dinas berhasil dibuat".to_string(),
        )),
    ))
}

pub async fn update_jenis_pakaian(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
    Json(request): Json<CreateJenisPakaianDinasRequest>,
) -> Result<Json<ApiResponse<JenisPakaianDinas>>, AppError> {
    claims.require_admin()?;
    let item = service.update_jenis(id, request).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(lib_core::authz::ADMIN_ROLES),
            AuditAction::Update,
            "pakaian_dinas.jenis.update",
            "jenis_pakaian_dinas",
            Some(item.id.to_string()),
            format!("Mengubah jenis pakaian dinas \"{}\"", item.nama),
        ))
        .await;

    Ok(Json(ApiResponse::success(
        item,
        "Jenis pakaian dinas berhasil diperbarui".to_string(),
    )))
}

/// PUT /pakaian-dinas/jenis/{id}/pilihan-hijab — hanya tanda hijab (admin).
pub async fn set_pilihan_hijab_jenis(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
    Json(request): Json<SetPilihanHijabJenisRequest>,
) -> Result<Json<ApiResponse<JenisPakaianDinas>>, AppError> {
    claims.require_admin()?;
    let item = service
        .set_jenis_ada_pilihan_hijab(id, request.ada_pilihan_hijab)
        .await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(lib_core::authz::ADMIN_ROLES),
            AuditAction::Update,
            "pakaian_dinas.jenis.hijab",
            "jenis_pakaian_dinas",
            Some(item.id.to_string()),
            format!(
                "Pilihan hijab jenis \"{}\" diubah menjadi {}",
                item.nama,
                if item.ada_pilihan_hijab {
                    "aktif"
                } else {
                    "tidak aktif"
                }
            ),
        ))
        .await;

    Ok(Json(ApiResponse::success(
        item,
        "Pilihan hijab jenis pakaian dinas berhasil diperbarui".to_string(),
    )))
}

pub async fn delete_jenis_pakaian(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
) -> Result<Json<ApiResponse<()>>, AppError> {
    claims.require_admin()?;
    service.delete_jenis(id).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(lib_core::authz::ADMIN_ROLES),
            AuditAction::Delete,
            "pakaian_dinas.jenis.delete",
            "jenis_pakaian_dinas",
            Some(id.to_string()),
            "Menghapus jenis pakaian dinas",
        ))
        .await;

    Ok(Json(ApiResponse::success(
        (),
        "Jenis pakaian dinas berhasil dihapus".to_string(),
    )))
}

// ============ Master: Spesifikasi ============

/// Sub-resource: list spesifikasi for a given jenis_id.
/// Used by the `/pakaian-dinas/jenis/:id/spesifikasi` frontend page.
pub async fn get_spesifikasi_by_jenis(
    State(service): State<PakaianDinasService>,
    Path(jenis_id): Path<Uuid>,
    Query(query): Query<PaginationQuery>,
    _claims: Claims,
) -> Result<Json<PaginatedResponse<SpesifikasiPakaianDinas>>, AppError> {
    query.validate()?;
    let (items, total) = service
        .get_all_spesifikasi(query.page, query.per_page, Some(jenis_id))
        .await?;

    Ok(Json(PaginatedResponse::new(
        items,
        total,
        query.page,
        query.per_page,
        "Spesifikasi jenis pakaian dinas berhasil diambil".to_string(),
    )))
}

pub async fn get_all_spesifikasi(
    State(service): State<PakaianDinasService>,
    Query(query): Query<SpesifikasiFilterQuery>,
    _claims: Claims,
) -> Result<Json<PaginatedResponse<SpesifikasiPakaianDinas>>, AppError> {
    query.pagination.validate()?;
    let (items, total) = service
        .get_all_spesifikasi(
            query.pagination.page,
            query.pagination.per_page,
            query.jenis_pakaian_dinas_id,
        )
        .await?;

    Ok(Json(PaginatedResponse::new(
        items,
        total,
        query.pagination.page,
        query.pagination.per_page,
        "Spesifikasi pakaian dinas berhasil diambil".to_string(),
    )))
}

pub async fn get_spesifikasi_by_id(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    _claims: Claims,
) -> Result<Json<ApiResponse<SpesifikasiPakaianDinas>>, AppError> {
    let item = service.get_spesifikasi_by_id(id).await?;

    Ok(Json(ApiResponse::success(
        item,
        "Spesifikasi pakaian dinas berhasil diambil".to_string(),
    )))
}

pub async fn create_spesifikasi(
    State(service): State<PakaianDinasService>,
    claims: Claims,
    Json(request): Json<CreateSpesifikasiRequest>,
) -> Result<(StatusCode, Json<ApiResponse<SpesifikasiPakaianDinas>>), AppError> {
    claims.require_admin()?;
    let item = service.create_spesifikasi(request).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(lib_core::authz::ADMIN_ROLES),
            AuditAction::Create,
            "pakaian_dinas.spesifikasi.create",
            "spesifikasi_pakaian_dinas",
            Some(item.id.to_string()),
            format!("Menambah spesifikasi pakaian dinas \"{}\"", item.nama),
        ))
        .await;

    Ok((
        StatusCode::CREATED,
        Json(ApiResponse::success(
            item,
            "Spesifikasi pakaian dinas berhasil dibuat".to_string(),
        )),
    ))
}

pub async fn update_spesifikasi(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
    Json(request): Json<CreateSpesifikasiRequest>,
) -> Result<Json<ApiResponse<SpesifikasiPakaianDinas>>, AppError> {
    claims.require_admin()?;
    let item = service.update_spesifikasi(id, request).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(lib_core::authz::ADMIN_ROLES),
            AuditAction::Update,
            "pakaian_dinas.spesifikasi.update",
            "spesifikasi_pakaian_dinas",
            Some(item.id.to_string()),
            format!("Mengubah spesifikasi pakaian dinas \"{}\"", item.nama),
        ))
        .await;

    Ok(Json(ApiResponse::success(
        item,
        "Spesifikasi pakaian dinas berhasil diperbarui".to_string(),
    )))
}

pub async fn delete_spesifikasi_handler(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
) -> Result<Json<ApiResponse<()>>, AppError> {
    claims.require_admin()?;
    service.delete_spesifikasi(id).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(lib_core::authz::ADMIN_ROLES),
            AuditAction::Delete,
            "pakaian_dinas.spesifikasi.delete",
            "spesifikasi_pakaian_dinas",
            Some(id.to_string()),
            "Menghapus spesifikasi pakaian dinas",
        ))
        .await;

    Ok(Json(ApiResponse::success(
        (),
        "Spesifikasi pakaian dinas berhasil dihapus".to_string(),
    )))
}

// ============ Master: SubSpesifikasi ============

pub async fn get_all_subspesifikasi(
    State(service): State<PakaianDinasService>,
    Query(query): Query<SubSpesifikasiFilterQuery>,
    _claims: Claims,
) -> Result<Json<PaginatedResponse<SubSpesifikasiPakaianDinas>>, AppError> {
    query.pagination.validate()?;
    let (items, total) = service
        .get_all_subspesifikasi(
            query.pagination.page,
            query.pagination.per_page,
            query.spesifikasi_id,
        )
        .await?;

    Ok(Json(PaginatedResponse::new(
        items,
        total,
        query.pagination.page,
        query.pagination.per_page,
        "Sub-spesifikasi pakaian dinas berhasil diambil".to_string(),
    )))
}

pub async fn get_subspesifikasi_by_id(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    _claims: Claims,
) -> Result<Json<ApiResponse<SubSpesifikasiPakaianDinas>>, AppError> {
    let item = service.get_subspesifikasi_by_id(id).await?;

    Ok(Json(ApiResponse::success(
        item,
        "Sub-spesifikasi pakaian dinas berhasil diambil".to_string(),
    )))
}

pub async fn create_subspesifikasi(
    State(service): State<PakaianDinasService>,
    claims: Claims,
    Json(request): Json<CreateSubSpesifikasiRequest>,
) -> Result<(StatusCode, Json<ApiResponse<SubSpesifikasiPakaianDinas>>), AppError> {
    claims.require_admin()?;
    let item = service.create_subspesifikasi(request).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(lib_core::authz::ADMIN_ROLES),
            AuditAction::Create,
            "pakaian_dinas.subspesifikasi.create",
            "subspesifikasi_pakaian_dinas",
            Some(item.id.to_string()),
            format!("Menambah sub-spesifikasi pakaian dinas \"{}\"", item.nama),
        ))
        .await;

    Ok((
        StatusCode::CREATED,
        Json(ApiResponse::success(
            item,
            "Sub-spesifikasi pakaian dinas berhasil dibuat".to_string(),
        )),
    ))
}

pub async fn delete_subspesifikasi_handler(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
) -> Result<Json<ApiResponse<()>>, AppError> {
    claims.require_admin()?;
    service.delete_subspesifikasi(id).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(lib_core::authz::ADMIN_ROLES),
            AuditAction::Delete,
            "pakaian_dinas.subspesifikasi.delete",
            "subspesifikasi_pakaian_dinas",
            Some(id.to_string()),
            "Menghapus sub-spesifikasi pakaian dinas",
        ))
        .await;

    Ok(Json(ApiResponse::success(
        (),
        "Sub-spesifikasi pakaian dinas berhasil dihapus".to_string(),
    )))
}

// ============ Master: Ukuran ============

/// Peran yang boleh mengubah referensi pakaian dinas yang terbuka bagi pusat selain admin (admin
/// selalu boleh): daftar ukuran beserta keterangannya, dan gambar jenis dan spesifikasi. Validator
/// pusat membuat kampanye dan memilih apa yang ditawarkan di dalamnya, jadi itu dalam
/// kewenangannya; peran lain hanya membaca. Jenis dan spesifikasinya sendiri tetap admin saja.
pub(crate) const REFERENSI_UKURAN_EDITOR: &[&str] = &["validator_pusat"];

pub async fn get_all_ukuran(
    State(service): State<PakaianDinasService>,
    Query(query): Query<UkuranFilterQuery>,
    _claims: Claims,
) -> Result<Json<ApiResponse<Vec<Ukuran>>>, AppError> {
    let items = service.get_all_ukuran(query.group).await?;

    Ok(Json(ApiResponse::success(
        items,
        "Daftar ukuran berhasil diambil".to_string(),
    )))
}

#[derive(Debug, Deserialize)]
pub struct UkuranGrupFilterQuery {
    /// `true` = hanya yang aktif (yang ditawarkan saat membuat spesifikasi baru).
    pub aktif: Option<bool>,
}

// ============ Master: Grup Ukuran (V019) ============

pub async fn get_all_ukuran_grup(
    State(service): State<PakaianDinasService>,
    Query(query): Query<UkuranGrupFilterQuery>,
    _claims: Claims,
) -> Result<Json<ApiResponse<Vec<UkuranGrup>>>, AppError> {
    let items = service
        .get_all_ukuran_grup(query.aktif.unwrap_or(false))
        .await?;

    Ok(Json(ApiResponse::success(
        items,
        "Daftar grup ukuran berhasil diambil".to_string(),
    )))
}

pub async fn create_ukuran_grup(
    State(service): State<PakaianDinasService>,
    claims: Claims,
    Json(request): Json<CreateUkuranGrupRequest>,
) -> Result<(StatusCode, Json<ApiResponse<UkuranGrup>>), AppError> {
    // RBAC: referensi ukuran diubah admin dan validator pusat (yang menetapkan ukuran apa yang
    // ditawarkan pada kampanye). Jenis dan spesifikasi tetap admin saja.
    claims.require_any_role_or_admin(REFERENSI_UKURAN_EDITOR)?;
    let item = service.create_ukuran_grup(request).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role_or_admin(REFERENSI_UKURAN_EDITOR),
            AuditAction::Create,
            "pakaian_dinas.ukuran_grup.create",
            "ukuran_grup",
            Some(item.kode.clone()),
            format!("Menambah grup ukuran \"{}\"", item.nama),
        ))
        .await;

    Ok((
        StatusCode::CREATED,
        Json(ApiResponse::success(
            item,
            "Grup ukuran berhasil dibuat".to_string(),
        )),
    ))
}

pub async fn update_ukuran_grup(
    State(service): State<PakaianDinasService>,
    Path(kode): Path<String>,
    claims: Claims,
    Json(request): Json<UpdateUkuranGrupRequest>,
) -> Result<Json<ApiResponse<UkuranGrup>>, AppError> {
    claims.require_any_role_or_admin(REFERENSI_UKURAN_EDITOR)?;
    let item = service.update_ukuran_grup(&kode, request).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role_or_admin(REFERENSI_UKURAN_EDITOR),
            AuditAction::Update,
            "pakaian_dinas.ukuran_grup.update",
            "ukuran_grup",
            Some(item.kode.clone()),
            format!("Mengubah grup ukuran \"{}\"", item.nama),
        ))
        .await;

    Ok(Json(ApiResponse::success(
        item,
        "Grup ukuran berhasil diubah".to_string(),
    )))
}

pub async fn delete_ukuran_grup(
    State(service): State<PakaianDinasService>,
    Path(kode): Path<String>,
    claims: Claims,
) -> Result<Json<ApiResponse<()>>, AppError> {
    claims.require_any_role_or_admin(REFERENSI_UKURAN_EDITOR)?;
    service.delete_ukuran_grup(&kode).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role_or_admin(REFERENSI_UKURAN_EDITOR),
            AuditAction::Delete,
            "pakaian_dinas.ukuran_grup.delete",
            "ukuran_grup",
            Some(kode.clone()),
            "Menghapus grup ukuran",
        ))
        .await;

    Ok(Json(ApiResponse::success(
        (),
        "Grup ukuran berhasil dihapus".to_string(),
    )))
}

// ============ Master: daftar ukuran per grup (V019) ============

pub async fn create_ukuran(
    State(service): State<PakaianDinasService>,
    claims: Claims,
    Json(request): Json<CreateUkuranRequest>,
) -> Result<(StatusCode, Json<ApiResponse<Ukuran>>), AppError> {
    claims.require_any_role_or_admin(REFERENSI_UKURAN_EDITOR)?;
    let item = service.create_ukuran(request).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role_or_admin(REFERENSI_UKURAN_EDITOR),
            AuditAction::Create,
            "pakaian_dinas.ukuran.create",
            "ukuran",
            Some(format!("{}/{}", item.group, item.ukuran)),
            format!("Menambah ukuran {} pada grup {}", item.ukuran, item.group),
        ))
        .await;

    Ok((
        StatusCode::CREATED,
        Json(ApiResponse::success(
            item,
            "Ukuran berhasil ditambahkan".to_string(),
        )),
    ))
}

pub async fn update_ukuran_urutan(
    State(service): State<PakaianDinasService>,
    Path((group, ukuran)): Path<(String, String)>,
    claims: Claims,
    Json(request): Json<UpdateUkuranUrutanRequest>,
) -> Result<Json<ApiResponse<Ukuran>>, AppError> {
    claims.require_any_role_or_admin(REFERENSI_UKURAN_EDITOR)?;
    let item = service
        .update_ukuran_urutan(&group, &ukuran, request)
        .await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role_or_admin(REFERENSI_UKURAN_EDITOR),
            AuditAction::Update,
            "pakaian_dinas.ukuran.update",
            "ukuran",
            Some(format!("{}/{}", item.group, item.ukuran)),
            "Mengubah urutan ukuran",
        ))
        .await;

    Ok(Json(ApiResponse::success(
        item,
        "Urutan ukuran berhasil diubah".to_string(),
    )))
}

/// PUT /pakaian-dinas/ukuran/{group}/{ukuran}/deskripsi
/// Ganti atau hapus keterangan sebuah ukuran (admin dan validator pusat).
pub async fn update_ukuran_deskripsi(
    State(service): State<PakaianDinasService>,
    Path((group, ukuran)): Path<(String, String)>,
    claims: Claims,
    Json(request): Json<UpdateUkuranDeskripsiRequest>,
) -> Result<Json<ApiResponse<Ukuran>>, AppError> {
    claims.require_any_role_or_admin(REFERENSI_UKURAN_EDITOR)?;
    let item = service
        .update_ukuran_deskripsi(&group, &ukuran, request)
        .await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role_or_admin(REFERENSI_UKURAN_EDITOR),
            AuditAction::Update,
            "pakaian_dinas.ukuran.deskripsi",
            "ukuran",
            Some(format!("{}/{}", item.group, item.ukuran)),
            "Mengubah keterangan ukuran",
        ))
        .await;

    Ok(Json(ApiResponse::success(
        item,
        "Keterangan ukuran berhasil disimpan".to_string(),
    )))
}

/// PUT /pakaian-dinas/ukuran-grup/{kode}/urutan-ukuran
/// Susun ulang seluruh daftar ukuran sebuah grup dalam satu transaksi (admin).
pub async fn urutkan_ukuran(
    State(service): State<PakaianDinasService>,
    Path(kode): Path<String>,
    claims: Claims,
    Json(request): Json<UrutkanUkuranRequest>,
) -> Result<Json<ApiResponse<Vec<Ukuran>>>, AppError> {
    claims.require_any_role_or_admin(REFERENSI_UKURAN_EDITOR)?;
    let items = service.urutkan_ukuran(&kode, request).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role_or_admin(REFERENSI_UKURAN_EDITOR),
            AuditAction::Update,
            "pakaian_dinas.ukuran.urutkan",
            "ukuran_grup",
            Some(kode.clone()),
            "Menyusun ulang daftar ukuran satu grup",
        ))
        .await;

    Ok(Json(ApiResponse::success(
        items,
        "Urutan ukuran berhasil disimpan".to_string(),
    )))
}

pub async fn delete_ukuran(
    State(service): State<PakaianDinasService>,
    Path((group, ukuran)): Path<(String, String)>,
    claims: Claims,
) -> Result<Json<ApiResponse<()>>, AppError> {
    claims.require_any_role_or_admin(REFERENSI_UKURAN_EDITOR)?;
    service.delete_ukuran(&group, &ukuran).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role_or_admin(REFERENSI_UKURAN_EDITOR),
            AuditAction::Delete,
            "pakaian_dinas.ukuran.delete",
            "ukuran",
            Some(format!("{group}/{ukuran}")),
            "Menghapus ukuran",
        ))
        .await;

    Ok(Json(ApiResponse::success(
        (),
        "Ukuran berhasil dihapus".to_string(),
    )))
}

// ============ Pengajuan ============

pub async fn get_all_pengajuan_pakaian(
    State(service): State<PakaianDinasService>,
    Query(query): Query<PengajuanFilterQuery>,
    claims: Claims,
) -> Result<Json<PaginatedResponse<PengajuanPakaianDinas>>, AppError> {
    query.pagination.validate()?;
    // Whoever opens the campaign list becomes reachable by a handover notification.
    service.catat_pengguna(&claims).await;
    // Tiered-RBAC visibility (#72): pusat/admin see all campaigns; validator_wilayah
    // sees campaigns touching their wilayah; operator/validator_satker see only
    // campaigns targeting their satker; no satker identity → fail-closed.
    let scope = crate::shared::satker_scope::SatkerScope::from_claims(&claims);
    let (items, total) = service
        .get_all_pengajuan(
            query.pagination.page,
            query.pagination.per_page,
            query.tahun,
            &scope,
        )
        .await?;

    Ok(Json(PaginatedResponse::new(
        items,
        total,
        query.pagination.page,
        query.pagination.per_page,
        "Daftar pengajuan pakaian dinas berhasil diambil".to_string(),
    )))
}

pub async fn get_pengajuan_pakaian_by_id(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
) -> Result<Json<ApiResponse<PengajuanPakaianDinas>>, AppError> {
    // Gated on the same visibility the list uses: a campaign missing from your
    // list must not be readable by id.
    let item = service
        .get_pengajuan_by_id_scoped(id, &SatkerScope::from_claims(&claims))
        .await?;

    Ok(Json(ApiResponse::success(
        item,
        "Detail pengajuan pakaian dinas berhasil diambil".to_string(),
    )))
}

/// Query `GET /pakaian-dinas/satker-pilihan`.
#[derive(Debug, Deserialize)]
pub struct SatkerPilihanQuery {
    /// Mencari pada nama dan kode satker.
    pub q: Option<String>,
    /// Membatasi ke satu Kejaksaan Tinggi (kode satker).
    pub wilayah: Option<String>,
    /// Maksimum baris (bawaan 100, paling banyak 600).
    pub limit: Option<i64>,
}

/// GET /pakaian-dinas/satker-pilihan — satker untuk pemilih "satuan kerja tertentu" di form kampanye.
/// Hanya pembuat kampanye (validator pusat) yang memakainya.
pub async fn list_satker_pilihan(
    State(service): State<PakaianDinasService>,
    claims: Claims,
    Query(query): Query<SatkerPilihanQuery>,
) -> Result<Json<ApiResponse<Vec<SatkerPilihan>>>, AppError> {
    claims.require_any_role(&["validator_pusat"])?;
    let batas = query.limit.unwrap_or(100).clamp(1, 600);
    let daftar = service
        .list_satker_pilihan(query.q.as_deref(), query.wilayah.as_deref(), batas)
        .await?;
    Ok(Json(ApiResponse::success(
        daftar,
        "Daftar satker berhasil diambil".to_string(),
    )))
}

/// GET /pakaian-dinas/wilayah-pilihan — wilayah hukum di form kampanye: setiap Kejaksaan Tinggi dan "KEJAKSAAN
/// AGUNG" (satker tanpa Kejaksaan Tinggi). Hanya pembuat kampanye (validator pusat) yang memakainya.
pub async fn list_wilayah_pilihan(
    State(service): State<PakaianDinasService>,
    claims: Claims,
) -> Result<Json<ApiResponse<Vec<crate::kebutuhan_bmn::models::WilayahKejati>>>, AppError> {
    claims.require_any_role(&["validator_pusat"])?;
    let daftar = service.list_wilayah_pilihan().await?;
    Ok(Json(ApiResponse::success(
        daftar,
        "Daftar wilayah hukum berhasil diambil".to_string(),
    )))
}

pub async fn create_pengajuan_pakaian(
    State(service): State<PakaianDinasService>,
    claims: Claims,
    Json(request): Json<CreatePengajuanRequest>,
) -> Result<(StatusCode, Json<ApiResponse<PengajuanPakaianDinas>>), AppError> {
    // A campaign is a pusat instrument: it targets satkers nationwide and
    // every satker-tier caller is a RESPONDENT to it. `pakaian_dinas::scope`
    // already relies on that ("campaigns can only be authored by
    // validator_pusat, who is a cross-satker role and already sees all") — the
    // list-scoping's no-`created_by`-escape-hatch argument rests on it. It was
    // documented but never enforced: this handler read `claims` only for a
    // user id, so any authenticated caller reached campaign creation and was
    // stopped, if at all, by business validation.
    claims.require_any_role(&["validator_pusat"])?;
    let user_id = Some(claims.user_id);
    let item = service.create_pengajuan(request, user_id).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(&["validator_pusat"]),
            AuditAction::Create,
            "pakaian_dinas.pengajuan.create",
            "pengajuan_pakaian_dinas",
            Some(item.id.to_string()),
            format!("Membuat pengajuan pakaian dinas \"{}\"", item.nama),
        ))
        .await;

    Ok((
        StatusCode::CREATED,
        Json(ApiResponse::success(
            item,
            "Pengajuan pakaian dinas berhasil dibuat".to_string(),
        )),
    ))
}

pub async fn update_pengajuan_pakaian(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
    Json(request): Json<UpdatePengajuanRequest>,
) -> Result<Json<ApiResponse<PengajuanPakaianDinas>>, AppError> {
    // Same authority as creating or deleting a campaign.
    claims.require_any_role(&["validator_pusat"])?;
    let item = service.update_pengajuan(id, request).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(&["validator_pusat"]),
            AuditAction::Update,
            "pakaian_dinas.pengajuan.update",
            "pengajuan_pakaian_dinas",
            Some(item.id.to_string()),
            format!("Mengubah pengajuan pakaian dinas \"{}\"", item.nama),
        ))
        .await;

    Ok(Json(ApiResponse::success(
        item,
        "Pengajuan pakaian dinas berhasil diubah".to_string(),
    )))
}

pub async fn delete_pengajuan_pakaian(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
) -> Result<Json<ApiResponse<()>>, AppError> {
    // Deleting a campaign cascades through every participating satker's rows.
    // Same authority as creating one.
    claims.require_any_role(&["validator_pusat"])?;
    service.delete_pengajuan(id).await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(&["validator_pusat"]),
            AuditAction::Delete,
            "pakaian_dinas.pengajuan.delete",
            "pengajuan_pakaian_dinas",
            Some(id.to_string()),
            "Menghapus pengajuan pakaian dinas",
        ))
        .await;

    Ok(Json(ApiResponse::success(
        (),
        "Pengajuan pakaian dinas berhasil dihapus".to_string(),
    )))
}

/// Approve several satker at once ("Teruskan" for a wilayah validator, "Setujui"
/// for pusat). Same coarse gate as a single action; the per-row role, status and
/// scope checks are the single action's own.
pub async fn process_validator_action_bulk(
    State(service): State<PakaianDinasService>,
    claims: Claims,
    Json(request): Json<BulkValidatorActionRequest>,
) -> Result<Json<ApiResponse<BulkActionResult>>, AppError> {
    // Validators only: an operator submits one satker at a time, from its own page.
    claims.require_any_role(&["validator_wilayah", "validator_pusat"])?;
    let aktor = Aktor {
        id: claims.user_id,
        nip: claims.nip.as_deref().unwrap_or("unknown"),
        nama: claims.name.as_deref().unwrap_or("unknown"),
        username: &claims.username,
    };
    let user_roles: Vec<String> = claims.role_set().iter().map(str::to_string).collect();

    let result = service
        .process_validator_action_bulk(
            request,
            &aktor,
            &user_roles,
            &SatkerScope::from_claims(&claims),
        )
        .await?;

    let message = format!(
        "{} satker diproses, {} ditolak",
        result.berhasil.len(),
        result.gagal.len()
    );
    Ok(Json(ApiResponse::success(result, message)))
}

/// How much pakaian dinas work is waiting on the caller (dashboard tile).
pub async fn get_menunggu_pakaian_dinas(
    State(service): State<PakaianDinasService>,
    claims: Claims,
) -> Result<Json<ApiResponse<MenungguPakaianDinas>>, AppError> {
    service.catat_pengguna(&claims).await;
    let item = service
        .hitung_menunggu(&claims.roles, &SatkerScope::from_claims(&claims))
        .await?;
    Ok(Json(ApiResponse::success(
        item,
        "Pekerjaan pakaian dinas yang menunggu".to_string(),
    )))
}

/// GET /pakaian-dinas/pengajuan/{pengajuan_id}/kesiapan
///
/// Pre-flight counts for the confirmation dialog shown before a move. Which counts
/// depends on the scope of the action: `tahap=satker` for one satker (operator
/// submit, or a validator moving a single row), `tahap=wilayah|pusat` with
/// `terpilih` for a bulk move. Advisory — it never blocks; the client shows the
/// warning and the person decides.
pub async fn get_kesiapan_pakaian_dinas(
    State(service): State<PakaianDinasService>,
    Path(pengajuan_id): Path<Uuid>,
    Query(query): Query<KesiapanQuery>,
    claims: Claims,
) -> Result<Json<ApiResponse<KesiapanPakaianDinas>>, AppError> {
    let item = service
        .kesiapan(
            pengajuan_id,
            &query.tahap,
            query.satker_code.as_deref(),
            &parse_terpilih(query.terpilih.as_deref())?,
            &SatkerScope::from_claims(&claims),
        )
        .await?;

    Ok(Json(ApiResponse::success(
        item,
        "Kesiapan pengajuan pakaian dinas berhasil diambil".to_string(),
    )))
}

/// GET /pakaian-dinas/pengajuan/{pengajuan_id}/progres
///
/// Monitoring: where the campaign stands, per wilayah, and the satker furthest
/// behind. Read-only, inside the caller's scope (a wilayah validator sees their
/// wilayah, pusat everything, an operator their own satker).
pub async fn get_progres_pakaian_dinas(
    State(service): State<PakaianDinasService>,
    Path(pengajuan_id): Path<Uuid>,
    claims: Claims,
) -> Result<Json<ApiResponse<ProgresPakaianDinas>>, AppError> {
    let item = service
        .progres(pengajuan_id, &SatkerScope::from_claims(&claims))
        .await?;
    Ok(Json(ApiResponse::success(
        item,
        "Progres pengajuan pakaian dinas berhasil diambil".to_string(),
    )))
}

// ============ Pengajuan Satker ============

pub async fn get_pengajuan_satker_list(
    State(service): State<PakaianDinasService>,
    Path(pengajuan_id): Path<Uuid>,
    Query(query): Query<SatkerListQuery>,
    claims: Claims,
) -> Result<Json<PaginatedResponse<PengajuanSatker>>, AppError> {
    let pagination = &query.pagination;
    pagination.validate()?;
    let filter = SatkerListFilter::parse(query.q.as_deref(), query.status.as_deref())?;
    service.catat_pengguna(&claims).await;
    // The campaign may be nationwide; a satker's response to it is not.
    let (items, total) = service
        .get_pengajuan_satker_list(
            pengajuan_id,
            pagination.page,
            pagination.per_page,
            &filter,
            &SatkerScope::from_claims(&claims),
        )
        .await?;

    Ok(Json(PaginatedResponse::new(
        items,
        total,
        pagination.page,
        pagination.per_page,
        "Daftar satker pengajuan berhasil diambil".to_string(),
    )))
}

pub async fn get_pengajuan_satker_by_id(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
) -> Result<Json<ApiResponse<PengajuanSatker>>, AppError> {
    let item = service
        .get_pengajuan_satker_by_id(id, &SatkerScope::from_claims(&claims))
        .await?;

    Ok(Json(ApiResponse::success(
        item,
        "Detail pengajuan satker berhasil diambil".to_string(),
    )))
}

/// GET /pakaian-dinas/satker/{id}/aktivitas — per-satker workflow history (#40).
pub async fn get_pengajuan_satker_aktivitas(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
) -> Result<Json<ApiResponse<Vec<PengajuanSatkerAktivitas>>>, AppError> {
    // The trail names the people who acted, with their NIPs.
    let items = service
        .list_satker_aktivitas(id, &SatkerScope::from_claims(&claims))
        .await?;
    Ok(Json(ApiResponse::success(
        items,
        "Riwayat aktivitas satker berhasil diambil".to_string(),
    )))
}

// ============ Workflow Actions ============

pub async fn process_validator_action(
    State(service): State<PakaianDinasService>,
    claims: Claims,
    Json(request): Json<ValidatorActionRequest>,
) -> Result<Json<ApiResponse<PengajuanSatker>>, AppError> {
    // Coarse gate: only the roles that take part in this workflow. Which of them
    // may make WHICH move from the current state is decided by
    // `determine_next_status` in the service; this refuses everyone else up front
    // (an approver of another workflow, an administrator) instead of leaving the
    // decision to the "no valid (status, action, role)" fall-through.
    claims.require_any_role(&["operator_satker", "validator_wilayah", "validator_pusat"])?;
    let aktor = Aktor {
        id: claims.user_id,
        nip: claims.nip.as_deref().unwrap_or("unknown"),
        nama: claims.name.as_deref().unwrap_or("unknown"),
        username: &claims.username,
    };
    // Every role the caller holds, sorted (`RoleSet` order); the service acts
    // as the first one for which the requested move is valid.
    let user_roles: Vec<String> = claims.role_set().iter().map(str::to_string).collect();

    // The role gate lives in `determine_next_status`; this is the object gate
    // beside it. Without it a validator could approve or reject a satker's
    // submission from outside their own satker or wilayah entirely.
    let item = service
        .process_validator_action(
            request,
            &aktor,
            &user_roles,
            &SatkerScope::from_claims(&claims),
        )
        .await?;

    Ok(Json(ApiResponse::success(
        item,
        "Aksi validator berhasil diproses".to_string(),
    )))
}

// ============ Personal Uniform Sizes ============

pub async fn get_personal_ukuran(
    State(service): State<PakaianDinasService>,
    claims: Claims,
) -> Result<Json<ApiResponse<Option<PegawaiPakaianDinas>>>, AppError> {
    let nip = claims
        .nip
        .as_deref()
        .ok_or_else(|| bad_request("NIP tidak ditemukan"))?;
    let item = service.get_personal_ukuran(nip).await?;

    Ok(Json(ApiResponse::success(
        item,
        "Data ukuran pakaian berhasil diambil".to_string(),
    )))
}

/// Profil ukuran seorang pegawai per kolom pakaian (V019): semua spesifikasi aktif beserta
/// ukuran yang tercatat, dari NIP pemanggil sendiri. Layar Ukuran memakai ini, bukan tiga
/// kolom tetap.
pub async fn get_ukuran_profil(
    State(service): State<PakaianDinasService>,
    claims: Claims,
) -> Result<Json<ApiResponse<Vec<UkuranProfilItem>>>, AppError> {
    let nip = claims
        .nip
        .as_deref()
        .ok_or_else(|| bad_request("NIP tidak ditemukan"))?;
    let items = service.get_ukuran_profil(nip).await?;

    Ok(Json(ApiResponse::success(
        items,
        "Profil ukuran berhasil diambil".to_string(),
    )))
}

/// Simpan profil ukuran per spesifikasi untuk NIP pemanggil sendiri. NIP datang dari klaim,
/// bukan dari badan permintaan: seseorang hanya bisa menulis profilnya sendiri.
pub async fn simpan_ukuran_profil(
    State(service): State<PakaianDinasService>,
    claims: Claims,
    Json(request): Json<SimpanUkuranProfilRequest>,
) -> Result<Json<ApiResponse<Vec<UkuranProfilItem>>>, AppError> {
    let nip = claims
        .nip
        .as_deref()
        .ok_or_else(|| bad_request("NIP tidak ditemukan"))?;
    let nama = claims.name.as_deref();
    let items = service.simpan_ukuran_profil(nip, nama, request).await?;
    service
        .catat_audit(jejak::event_primary(
            &claims,
            AuditAction::Update,
            "pakaian_dinas.ukuran_profil.update",
            "pegawai_pakaian_dinas",
            Some(nip.to_string()),
            "Menyimpan profil ukuran pakaian sendiri",
        ))
        .await;

    Ok(Json(ApiResponse::success(
        items,
        "Profil ukuran berhasil disimpan".to_string(),
    )))
}

/// POST /pakaian-dinas/impor-profil
/// Impor satu lot profil ukuran awal (admin). `dry_run: true` hanya memeriksa dan menghitung.
pub async fn impor_profil(
    State(service): State<PakaianDinasService>,
    claims: Claims,
    Json(request): Json<super::impor_profil::ImporProfilRequest>,
) -> Result<Json<ApiResponse<super::impor_profil::ImporProfilHasil>>, AppError> {
    claims.require_admin()?;
    let aktor = Some((
        claims.user_id,
        jejak::label(&claims),
        claims.acting_role(lib_core::authz::ADMIN_ROLES),
    ));
    let dry_run = request.dry_run;
    let hasil = service.impor_profil(request, aktor).await?;

    Ok(Json(ApiResponse::success(
        hasil,
        if dry_run {
            "Pemeriksaan impor selesai; tidak ada yang ditulis".to_string()
        } else {
            "Impor profil ukuran selesai".to_string()
        },
    )))
}

pub async fn update_personal_ukuran(
    State(service): State<PakaianDinasService>,
    claims: Claims,
    Json(request): Json<UpdatePersonalUkuranRequest>,
) -> Result<Json<ApiResponse<PegawaiPakaianDinas>>, AppError> {
    let nip = claims
        .nip
        .as_deref()
        .ok_or_else(|| bad_request("NIP tidak ditemukan"))?;
    let nama = claims.name.as_deref();

    let item = service.update_personal_ukuran(request, nip, nama).await?;
    service
        .catat_audit(jejak::event_primary(
            &claims,
            AuditAction::Update,
            "pakaian_dinas.ukuran_personal.update",
            "pegawai_pakaian_dinas",
            Some(nip.to_string()),
            "Menyimpan ukuran pakaian sendiri",
        ))
        .await;

    Ok(Json(ApiResponse::success(
        item,
        "Data ukuran pakaian berhasil disimpan".to_string(),
    )))
}

// ============ Profile Upsert (reporting fields + sizes) ============

/// Upsert a single pegawai profile — sets sizes AND reporting fields
/// (eselon, jenis_kelamin, jenis_pegawai, with_hijab, mapped_unit_kerja).
pub async fn upsert_pegawai_profile(
    State(service): State<PakaianDinasService>,
    claims: Claims,
    Json(request): Json<UpsertPegawaiProfileRequest>,
) -> Result<Json<ApiResponse<PegawaiPakaianDinas>>, AppError> {
    // Filling in a satker's roster is that satker's operator's job. Scope decides
    // WHICH satker; with no role gate a validator_pusat (scope `All`) could
    // rewrite any employee's record in the country.
    claims.require_role("operator_satker")?;
    // The request used to carry `kode_satker`, and nothing checked it: one
    // satker's operator could overwrite another satker's employee — measured
    // on staging, 200 with the row rewritten. The satker now comes from the
    // SoT and the caller's scope gates which employees they may touch.
    let item = service
        .repository
        .upsert_pegawai_profile(&request, &SatkerScope::from_claims(&claims))
        .await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(&["operator_satker"]),
            AuditAction::Update,
            "pakaian_dinas.pegawai_profile.save",
            "pegawai_pakaian_dinas",
            Some(item.nip.clone()),
            "Menyimpan profil dan ukuran pegawai",
        ))
        .await;

    Ok(Json(ApiResponse::success(
        item,
        "Profil pegawai berhasil disimpan".to_string(),
    )))
}

/// Bulk upsert pegawai profiles — used by the wizard to submit an
/// entire satker roster in one request.
pub async fn bulk_upsert_pegawai_profiles(
    State(service): State<PakaianDinasService>,
    claims: Claims,
    Json(requests): Json<Vec<UpsertPegawaiProfileRequest>>,
) -> Result<Json<ApiResponse<usize>>, AppError> {
    // Filling in a satker's roster is that satker's operator's job. Scope decides
    // WHICH satker; with no role gate a validator_pusat (scope `All`) could
    // rewrite any employee's record in the country.
    claims.require_role("operator_satker")?;
    let count = service
        .repository
        .bulk_upsert_pegawai_profiles(&requests, &SatkerScope::from_claims(&claims))
        .await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(&["operator_satker"]),
            AuditAction::Update,
            "pakaian_dinas.pegawai_profile.bulk_save",
            "pegawai_pakaian_dinas",
            None,
            format!("Menyimpan {count} profil pegawai sekaligus"),
        ))
        .await;

    Ok(Json(ApiResponse::success(
        count,
        format!("{} profil pegawai berhasil disimpan", count),
    )))
}

// ============ MySIMKARI Integration ============

pub async fn get_pegawai_by_satker(
    State(service): State<PakaianDinasService>,
    // MySIMKARI `kode_satker`, not a uuid (V006/#94).
    Path(satker_code): Path<String>,
    claims: Claims,
) -> Result<Json<ApiResponse<Vec<MysimkariPegawai>>>, AppError> {
    // A roster is named people, not reference data. This handler took
    // `_claims` and read neither role nor satker, so any authenticated caller
    // could name any satker in the path and read its staff list.
    let items = service
        .get_pegawai_by_satker(&satker_code, &SatkerScope::from_claims(&claims))
        .await?;

    Ok(Json(ApiResponse::success(
        items,
        "Daftar pegawai satker berhasil diambil".to_string(),
    )))
}

/// Roster pegawai satker + info kesegaran sinkronisasi MySIMKARI (Fase 2.4).
/// Dipakai wizard ukuran utk menampilkan `last_sync_at` + banner data basi.
pub async fn get_pegawai_roster_with_sync(
    State(service): State<PakaianDinasService>,
    // MySIMKARI `kode_satker`, not a uuid (V006/#94).
    Path(satker_code): Path<String>,
    claims: Claims,
) -> Result<Json<ApiResponse<PegawaiRosterWithSync>>, AppError> {
    let roster = service
        .get_pegawai_roster_with_sync(&satker_code, &SatkerScope::from_claims(&claims))
        .await?;

    Ok(Json(ApiResponse::success(
        roster,
        "Roster pegawai + status sinkronisasi berhasil diambil".to_string(),
    )))
}

/// Response type for pegawai with existing sizes
#[derive(serde::Serialize)]
pub struct PegawaiWithSizes {
    pub pegawai: MysimkariPegawai,
    pub existing_sizes: Option<PegawaiPakaianDinas>,
}

pub async fn get_pegawai_with_sizes(
    State(service): State<PakaianDinasService>,
    // MySIMKARI `kode_satker`, not a uuid (V006/#94).
    Path(satker_code): Path<String>,
    claims: Claims,
) -> Result<Json<ApiResponse<Vec<PegawaiWithSizes>>>, AppError> {
    // Same roster, plus each person's uniform measurements.
    let items = service
        .get_pegawai_with_sizes(&satker_code, &SatkerScope::from_claims(&claims))
        .await?;

    let response: Vec<PegawaiWithSizes> = items
        .into_iter()
        .map(|(pegawai, sizes)| PegawaiWithSizes {
            pegawai,
            existing_sizes: sizes,
        })
        .collect();

    Ok(Json(ApiResponse::success(
        response,
        "Daftar pegawai dengan ukuran berhasil diambil".to_string(),
    )))
}

// ============ Reports ============

pub async fn get_laporan_rekap_ukuran(
    State(service): State<PakaianDinasService>,
    Query(query): Query<LaporanRekapQuery>,
    claims: Claims,
) -> Result<Json<ApiResponse<Vec<LaporanRekapUkuran>>>, AppError> {
    let filter = LaporanFilter {
        pengajuan_id: Some(query.pengajuan_id),
        satker_id: query.satker_id,
        jenis_pakaian_id: query.jenis_pakaian_id,
        jenis_kelamin: query.jenis_kelamin,
        eselon: query.eselon,
        jenis: query.jenis,
        wilayah: query.wilayah,
        ..Default::default()
    };

    // Unscoped, this returned the national table to a satker operator. The
    // client's own `satker_id` filter is a convenience, not a boundary.
    let items = service
        .get_laporan_rekap_ukuran(
            query.pengajuan_id,
            filter,
            &SatkerScope::from_claims(&claims),
        )
        .await?;

    Ok(Json(ApiResponse::success(
        items,
        "Laporan rekap ukuran berhasil diambil".to_string(),
    )))
}

pub async fn get_laporan_daftar_pegawai(
    State(service): State<PakaianDinasService>,
    Query(query): Query<LaporanDaftarQuery>,
    claims: Claims,
) -> Result<Json<PaginatedResponse<LaporanDaftarPegawai>>, AppError> {
    query.pagination.validate()?;

    let filter = LaporanFilter {
        pengajuan_id: Some(query.pengajuan_id),
        satker_id: query.satker_id,
        jenis_pakaian_id: query.jenis_pakaian_id,
        jenis_kelamin: query.jenis_kelamin,
        eselon: query.eselon,
        jenis: query.jenis,
        wilayah: query.wilayah,
        ..Default::default()
    };

    let (items, total) = service
        .get_laporan_daftar_pegawai(
            query.pengajuan_id,
            filter,
            query.pagination.page,
            query.pagination.per_page,
            &SatkerScope::from_claims(&claims),
        )
        .await?;

    Ok(Json(PaginatedResponse::new(
        items,
        total,
        query.pagination.page,
        query.pagination.per_page,
        "Laporan daftar pegawai berhasil diambil".to_string(),
    )))
}

/// GET /pakaian-dinas/laporan/daftar-kolom
/// Nama kolom pakaian sebuah pengajuan, dalam urutan yang dipakai ekspor daftar. Tabel daftar di
/// layar berhalaman: kolomnya harus sama di setiap halaman, bukan gabungan dari yang kebetulan
/// terisi di halaman itu.
pub async fn get_laporan_daftar_kolom(
    State(service): State<PakaianDinasService>,
    Query(query): Query<LaporanKolomQuery>,
    _claims: Claims,
) -> Result<Json<ApiResponse<Vec<String>>>, AppError> {
    let filter = LaporanFilter {
        pengajuan_id: Some(query.pengajuan_id),
        jenis_pakaian_id: query.jenis_pakaian_id,
        ..Default::default()
    };
    let kolom = service
        .get_laporan_daftar_kolom(query.pengajuan_id, filter)
        .await?;

    Ok(Json(ApiResponse::success(
        kolom,
        "Kolom laporan daftar pegawai berhasil diambil".to_string(),
    )))
}

// ============ Workflow Transition Handlers ============

/// Submit pengajuan for approval
pub async fn submit_pengajuan_handler(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
    Json(request): Json<serde_json::Value>,
) -> Result<Json<ApiResponse<PengajuanPakaianDinas>>, AppError> {
    // These move a whole *campaign* — the record every satker responds to —
    // and had no check at all: any authenticated caller could approve or
    // reject a nationwide campaign. Campaigns are authored (and deleted) by
    // validator_pusat, so that is who advances them.
    claims.require_any_role(&["validator_pusat"])?;
    let catatan = request
        .get("catatan")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let item = service
        .submit_pengajuan(id, claims.user_id, catatan)
        .await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(&["validator_pusat"]),
            AuditAction::Submit,
            "pakaian_dinas.pengajuan.submit",
            "pengajuan_pakaian_dinas",
            Some(item.id.to_string()),
            "Mengajukan pengajuan pakaian dinas",
        ))
        .await;

    Ok(Json(ApiResponse::success(
        item,
        "Pengajuan berhasil disubmit".to_string(),
    )))
}

/// Approve pengajuan
pub async fn approve_pengajuan_handler(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
    Json(request): Json<serde_json::Value>,
) -> Result<Json<ApiResponse<PengajuanPakaianDinas>>, AppError> {
    // These move a whole *campaign* — the record every satker responds to —
    // and had no check at all: any authenticated caller could approve or
    // reject a nationwide campaign. Campaigns are authored (and deleted) by
    // validator_pusat, so that is who advances them.
    claims.require_any_role(&["validator_pusat"])?;
    let catatan = request
        .get("catatan")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let item = service
        .approve_pengajuan(id, claims.user_id, catatan)
        .await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(&["validator_pusat"]),
            AuditAction::Approve,
            "pakaian_dinas.pengajuan.approve",
            "pengajuan_pakaian_dinas",
            Some(item.id.to_string()),
            "Menyetujui pengajuan pakaian dinas",
        ))
        .await;

    Ok(Json(ApiResponse::success(
        item,
        "Pengajuan berhasil diapprove".to_string(),
    )))
}

/// Reject pengajuan
pub async fn reject_pengajuan_handler(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
    Json(request): Json<serde_json::Value>,
) -> Result<Json<ApiResponse<PengajuanPakaianDinas>>, AppError> {
    // These move a whole *campaign* — the record every satker responds to —
    // and had no check at all: any authenticated caller could approve or
    // reject a nationwide campaign. Campaigns are authored (and deleted) by
    // validator_pusat, so that is who advances them.
    claims.require_any_role(&["validator_pusat"])?;
    let catatan = request
        .get("catatan")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let item = service
        .reject_pengajuan(id, claims.user_id, catatan)
        .await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(&["validator_pusat"]),
            AuditAction::Reject,
            "pakaian_dinas.pengajuan.reject",
            "pengajuan_pakaian_dinas",
            Some(item.id.to_string()),
            "Menolak pengajuan pakaian dinas",
        ))
        .await;

    Ok(Json(ApiResponse::success(
        item,
        "Pengajuan berhasil direject".to_string(),
    )))
}

/// Download rekapitulasi document
pub async fn download_rekapitulasi_handler(
    State(service): State<PakaianDinasService>,
    Path(id): Path<Uuid>,
    claims: Claims,
) -> Result<Json<ApiResponse<serde_json::Value>>, AppError> {
    // Get pengajuan to check document URL
    let pengajuan = service
        .get_pengajuan_by_id_scoped(id, &SatkerScope::from_claims(&claims))
        .await?;

    // Check if document exists
    let document_url = pengajuan
        .aktivitas_label
        .ok_or_else(|| bad_request("Rekapitulasi belum tersedia"))?;

    service
        .catat_audit(jejak::event_primary(
            &claims,
            AuditAction::Export,
            "pakaian_dinas.rekapitulasi.download",
            "pengajuan_pakaian_dinas",
            Some(id.to_string()),
            "Mengunduh rekapitulasi pengajuan pakaian dinas",
        ))
        .await;

    Ok(Json(ApiResponse::success(
        serde_json::json!({
            "document_url": document_url,
            "pengajuan_id": id,
        }),
        "URL rekapitulasi berhasil diambil".to_string(),
    )))
}
// ============ Export / Cetak Handlers ============

#[derive(Debug, Deserialize)]
pub struct CetakQuery {
    pub jenis_laporan: String, // "rekap" or "daftar"
    pub jenis_file: String,    // "excel" or "pdf"
    pub pengajuan_id: Uuid,
    /// MySIMKARI `kode_satker` (V006/#94).
    pub satker_id: Option<String>,
    pub jenis_pakaian_id: Option<Uuid>,
    pub jenis_kelamin: Option<String>,
    pub eselon: Option<String>,
    pub jenis: Option<String>,
    /// Kejati penaung (`wilayah_code`) atau `pusat`; mempersempit bersama `satker_id`.
    pub wilayah: Option<String>,
}

/// GET /pakaian-dinas/laporan/cetak
/// Export report as PDF or Excel — matching simpel_web-main LaporanController::cetak()
pub async fn cetak_laporan(
    State(service): State<PakaianDinasService>,
    Query(query): Query<CetakQuery>,
    claims: Claims,
) -> Result<axum::response::Response, AppError> {
    use axum::http::header;
    use axum::response::IntoResponse;

    // The exported file is the same data as the on-screen report, so it needs
    // the same scope. `query.satker_id` is a filter the client chooses; it can
    // only narrow what the scope already allows, never widen it.
    let scope = SatkerScope::from_claims(&claims);
    // Fail before building a file or writing the export audit row. The report
    // builders check again, but the handler owns the access decision.
    service
        .get_pengajuan_by_id_scoped(query.pengajuan_id, &scope)
        .await?;

    let filter = LaporanFilter {
        pengajuan_id: Some(query.pengajuan_id),
        satker_id: query.satker_id,
        jenis_pakaian_id: query.jenis_pakaian_id,
        jenis_kelamin: query.jenis_kelamin,
        eselon: query.eselon,
        jenis: query.jenis,
        wilayah: query.wilayah,
        ..Default::default()
    };

    let response = match (query.jenis_laporan.as_str(), query.jenis_file.as_str()) {
        ("rekap", "excel") => {
            let buffer = super::xlsx_export::generate_rekap_xlsx(
                &service,
                query.pengajuan_id,
                &filter,
                &scope,
            )
            .await?;
            let headers = [
                (
                    header::CONTENT_TYPE,
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                ),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"Laporan_Rekap.xlsx\"",
                ),
            ];
            (headers, buffer).into_response()
        }
        ("daftar", "excel") => {
            let buffer = super::xlsx_export::generate_daftar_xlsx(
                &service,
                query.pengajuan_id,
                &filter,
                &scope,
            )
            .await?;
            let headers = [
                (
                    header::CONTENT_TYPE,
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                ),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"Laporan_Daftar.xlsx\"",
                ),
            ];
            (headers, buffer).into_response()
        }
        ("rekap", "pdf") => {
            let buffer = super::pdf_export::generate_rekap_pdf(
                &service,
                query.pengajuan_id,
                &filter,
                &scope,
            )
            .await?;
            let headers = [
                (header::CONTENT_TYPE, "application/pdf"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"Laporan_Rekap.pdf\"",
                ),
            ];
            (headers, buffer).into_response()
        }
        ("daftar", "pdf") => {
            let buffer = super::pdf_export::generate_daftar_pdf(
                &service,
                query.pengajuan_id,
                &filter,
                &scope,
            )
            .await?;
            let headers = [
                (header::CONTENT_TYPE, "application/pdf"),
                (
                    header::CONTENT_DISPOSITION,
                    "attachment; filename=\"Laporan_Daftar.pdf\"",
                ),
            ];
            (headers, buffer).into_response()
        }
        _ => {
            return Err(bad_request(
                "Jenis laporan atau file tidak valid. Gunakan jenis_laporan=rekap|daftar dan jenis_file=excel|pdf",
            ));
        }
    };

    let satker = filter
        .satker_id
        .as_deref()
        .unwrap_or("semua satker dalam wewenang");
    let event = jejak::event_primary(
        &claims,
        AuditAction::Export,
        "pakaian_dinas.laporan.cetak",
        "laporan_pakaian_dinas",
        Some(query.pengajuan_id.to_string()),
        format!(
            "Mengekspor laporan {} sebagai {} untuk satker {}",
            query.jenis_laporan, query.jenis_file, satker
        ),
    );
    let event = jejak::add_metadata(
        event,
        serde_json::json!({
            "jenis_laporan": query.jenis_laporan,
            "jenis_file": query.jenis_file,
            "satker_diminta": filter.satker_id,
            "scope": format!("{scope:?}"),
            "filter": {
                "jenis_pakaian_id": filter.jenis_pakaian_id,
                "jenis_kelamin": filter.jenis_kelamin,
                "eselon": filter.eselon,
                "jenis": filter.jenis,
            },
        }),
    );
    service.catat_audit(event).await;

    Ok(response)
}

// ============ Unit Tests ============

// ============ Pengisian ukuran per satker ============

/// Daftar pengisian satu satker pada satu pengajuan.
///
/// Kolomnya dari kampanye, orangnya dari kepegawaian, ukurannya dari yang sudah
/// tersimpan. Operator satker tidak mengetik satu pun identitas.
pub async fn get_roster_pengisian(
    State(service): State<PakaianDinasService>,
    // MySIMKARI `kode_satker`, not a uuid (V006/#94).
    Path((pengajuan_id, satker_code)): Path<(Uuid, String)>,
    claims: Claims,
) -> Result<Json<ApiResponse<RosterPengisian>>, AppError> {
    service.catat_pengguna(&claims).await;
    let roster = service
        .repository
        .get_roster_pengisian(
            pengajuan_id,
            &satker_code,
            &SatkerScope::from_claims(&claims),
        )
        .await?;
    Ok(Json(ApiResponse::success(
        roster,
        "Daftar pengisian berhasil diambil".to_string(),
    )))
}

#[derive(Debug, Deserialize)]
pub struct CatatEksporTabelRequest {
    /// `excel`, `csv`, or `print`.
    pub format: String,
    /// The search text active when the file was generated.
    #[serde(default)]
    pub search: Option<String>,
}

/// Longest search text kept in an export report. The search box filters rows
/// already on screen; a longer string is not a query anyone typed and would be
/// copied verbatim into the audit table.
const MAX_SEARCH_CHARS: usize = 100;

fn format_ekspor_tabel(
    request: &CatatEksporTabelRequest,
) -> Result<(String, Option<String>), AppError> {
    let format = request.format.trim().to_ascii_lowercase();
    if !matches!(format.as_str(), "excel" | "csv" | "print") {
        return Err(bad_request("Format ekspor harus excel, csv, atau print"));
    }
    let search = request
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if let Some(search) = &search
        && search.chars().count() > MAX_SEARCH_CHARS
    {
        return Err(bad_request(&format!(
            "Kata pencarian maksimal {MAX_SEARCH_CHARS} karakter"
        )));
    }
    Ok((format, search))
}

/// Audit event for a table export the browser generated locally.
///
/// The server cannot verify that a file exists: the client only reports that it
/// started a download or opened the print dialog. Mark the origin and keep
/// `server_file_created` false so an auditor never mistakes this for a
/// server-generated export. `print` is its own action because `window.print()`
/// cannot distinguish saving, printing, and canceling.
fn event_ekspor_tabel(
    claims: &Claims,
    format: &str,
    search: Option<String>,
    resource_type: &str,
    resource_id: String,
    action_prefix: &str,
    label: &str,
) -> AuditEvent {
    let print = format == "print";
    let action = if print {
        AuditAction::Custom
    } else {
        AuditAction::Export
    };
    let action_name = if print {
        format!("{action_prefix}.print")
    } else {
        format!("{action_prefix}.export")
    };
    let message = if print {
        format!("Membuka dialog cetak {label} (belum tentu disimpan)")
    } else {
        format!(
            "Melaporkan ekspor {label} sebagai {format} (dibuat di browser; tidak diverifikasi server)"
        )
    };
    let event = jejak::event_primary(
        claims,
        action,
        &action_name,
        resource_type,
        Some(resource_id),
        message,
    );
    jejak::add_metadata(
        event,
        serde_json::json!({
            "format": format,
            "search": search,
            "generated_in": "browser",
            "origin": "client_reported",
            "server_verified": false,
            "server_file_created": false,
        }),
    )
}

/// Record a roster export that the browser generated from the rows on screen.
///
/// The file never reaches the server (the table is fully loaded), so this is a
/// client-reported activity, not a server-generated download. The roster read
/// still enforces the caller's satker scope; metadata marks the origin so an
/// auditor can tell it apart from `/ukuran-excel` downloads.
///
/// Authorization is the same read scope that let the caller see the roster.
/// This is a self-service activity record, not a business mutation, so it has
/// no separate write role; `check-authz-guards.py` allowlists it with that
/// reason.
pub async fn catat_ekspor_roster(
    State(service): State<PakaianDinasService>,
    Path((pengajuan_id, satker_code)): Path<(Uuid, String)>,
    claims: Claims,
    Json(request): Json<CatatEksporTabelRequest>,
) -> Result<Json<ApiResponse<serde_json::Value>>, AppError> {
    let (format, search) = format_ekspor_tabel(&request)?;
    // Authorize by reading the same roster the screen exported; this applies the
    // caller's satker scope and returns 404 for a satker outside it.
    service
        .repository
        .get_roster_pengisian(
            pengajuan_id,
            &satker_code,
            &SatkerScope::from_claims(&claims),
        )
        .await?;
    let event = event_ekspor_tabel(
        &claims,
        &format,
        search,
        "roster_pakaian_dinas",
        format!("{pengajuan_id}/{satker_code}"),
        "pakaian_dinas.roster",
        &format!("roster ukuran satker {satker_code}"),
    );
    service.catat_audit_required(event).await?;
    Ok(Json(ApiResponse::success(
        serde_json::json!({ "recorded": true }),
        "Aktivitas ekspor roster dicatat".to_string(),
    )))
}

/// Record a progress-table export the browser generated locally.
///
/// The progress read applies the caller's `SatkerScope`, so a wilayah validator
/// can only report exports of the progress they can see.
pub async fn catat_ekspor_progres(
    State(service): State<PakaianDinasService>,
    Path(pengajuan_id): Path<Uuid>,
    claims: Claims,
    Json(request): Json<CatatEksporTabelRequest>,
) -> Result<Json<ApiResponse<serde_json::Value>>, AppError> {
    let (format, search) = format_ekspor_tabel(&request)?;
    let progres = service
        .progres(pengajuan_id, &SatkerScope::from_claims(&claims))
        .await?;
    // An empty result means the campaign is outside the caller's scope (or does
    // not exist). A successful read is not authorization: without this check any
    // signed-in user could add a client-reported export to another campaign's
    // audit trail. 404 keeps the existence of an out-of-scope campaign hidden.
    if progres.per_wilayah.is_empty() {
        return Err(AppError::NotFound(
            "pengajuan pakaian dinas tidak ditemukan dalam cakupan Anda".to_string(),
        ));
    }
    let event = event_ekspor_tabel(
        &claims,
        &format,
        search,
        "pengajuan_pakaian_dinas",
        pengajuan_id.to_string(),
        "pakaian_dinas.progres",
        "progres kegiatan pakaian dinas",
    );
    service.catat_audit_required(event).await?;
    Ok(Json(ApiResponse::success(
        serde_json::json!({ "recorded": true }),
        "Aktivitas ekspor progres dicatat".to_string(),
    )))
}

/// Record a specification-table export the browser generated locally.
///
/// The list is readable by every authenticated user; validating the jenis keeps
/// the reported record id real without adding a write role.
pub async fn catat_ekspor_spesifikasi(
    State(service): State<PakaianDinasService>,
    Path(jenis_id): Path<Uuid>,
    claims: Claims,
    Json(request): Json<CatatEksporTabelRequest>,
) -> Result<Json<ApiResponse<serde_json::Value>>, AppError> {
    let (format, search) = format_ekspor_tabel(&request)?;
    service.get_jenis_by_id(jenis_id).await?;
    let event = event_ekspor_tabel(
        &claims,
        &format,
        search,
        "jenis_pakaian_dinas",
        jenis_id.to_string(),
        "pakaian_dinas.spesifikasi",
        "daftar spesifikasi pakaian dinas",
    );
    service.catat_audit_required(event).await?;
    Ok(Json(ApiResponse::success(
        serde_json::json!({ "recorded": true }),
        "Aktivitas ekspor spesifikasi dicatat".to_string(),
    )))
}

/// Simpan ukuran satu pegawai — satu baris, satu simpanan.
///
/// Per pegawai dan bukan satu kiriman raksasa di akhir: satker besar berisi
/// ratusan orang, dan kehilangan seluruh pekerjaan karena satu kegagalan di
/// langkah terakhir adalah kerugian yang tidak perlu.
pub async fn simpan_ukuran_pegawai(
    State(service): State<PakaianDinasService>,
    Path((pengajuan_id, satker_code, nip)): Path<(Uuid, String, String)>,
    claims: Claims,
    Json(request): Json<SimpanUkuranPegawaiRequest>,
) -> Result<Json<ApiResponse<RosterPengisian>>, AppError> {
    // Filling in a satker's roster is that satker's operator's job. Scope decides
    // WHICH satker; with no role gate a validator_pusat (scope `All`) could
    // rewrite any employee's record in the country.
    claims.require_role("operator_satker")?;
    // Write scope, not read scope: an account that is also a wilayah validator
    // reads its region but may only write its own satker's roster.
    let scope = SatkerScope::own_satker_from_claims(&claims);
    service
        .repository
        .simpan_ukuran_pegawai(pengajuan_id, &satker_code, &nip, &request, &scope)
        .await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(&["operator_satker"]),
            AuditAction::Update,
            "pakaian_dinas.ukuran_pegawai.save",
            "pengajuan_satker_pegawai",
            Some(format!("{pengajuan_id}/{satker_code}/{nip}")),
            "Menyimpan ukuran pakaian seorang pegawai",
        ))
        .await;
    // Kembalikan daftar yang sudah diperbarui supaya layar tidak perlu menebak
    // keadaan barunya sendiri.
    let roster = service
        .repository
        .get_roster_pengisian(pengajuan_id, &satker_code, &scope)
        .await
        .map_err(gagal_setelah_commit)?;
    Ok(Json(ApiResponse::success(
        roster,
        "Ukuran pegawai berhasil disimpan".to_string(),
    )))
}

/// Pembacaan roster SESUDAH commit gagal: ukurannya sudah tersimpan.
///
/// Kontrak endpoint simpan ukuran pegawai, yang dipegang layar pengisian: **respons 4xx berarti
/// permintaan ditolak sebelum commit dan tidak ada yang tertulis**; hasil lain (5xx, terputus, tak
/// menjawab) tak pasti dan harus dianggap bisa sudah tersimpan. Pembacaan roster memetakan galat
/// basis datanya ke `bad_request` (400), status yang sama dengan penolakan validasi, jadi tanpa
/// pemetaan ini sebuah penyimpanan yang SUDAH ter-commit bisa tampak "ditolak" di layar, dan layar
/// akan menimpanya tanpa peringatan saat operator mencoba lagi.
fn gagal_setelah_commit(e: AppError) -> AppError {
    tracing::error!(error = ?e, "ukuran pegawai tersimpan, tetapi daftar tak bisa dibaca kembali");
    AppError::Internal(format!(
        "ukuran pegawai tersimpan, tetapi daftar tak bisa dibaca kembali: {e}"
    ))
}

/// Keluarkan satu pegawai dari pengajuan.
pub async fn hapus_pegawai_dari_pengajuan(
    State(service): State<PakaianDinasService>,
    Path((pengajuan_id, satker_code, nip)): Path<(Uuid, String, String)>,
    claims: Claims,
) -> Result<Json<ApiResponse<RosterPengisian>>, AppError> {
    // Filling in a satker's roster is that satker's operator's job. Scope decides
    // WHICH satker; with no role gate a validator_pusat (scope `All`) could
    // rewrite any employee's record in the country.
    claims.require_role("operator_satker")?;
    let scope = SatkerScope::own_satker_from_claims(&claims);
    service
        .repository
        .hapus_pegawai_dari_pengajuan(pengajuan_id, &satker_code, &nip, &scope)
        .await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(&["operator_satker"]),
            AuditAction::Delete,
            "pakaian_dinas.pegawai.keluarkan",
            "pengajuan_satker_pegawai",
            Some(format!("{pengajuan_id}/{satker_code}/{nip}")),
            "Mengeluarkan pegawai dari pengajuan",
        ))
        .await;
    let roster = service
        .repository
        .get_roster_pengisian(pengajuan_id, &satker_code, &scope)
        .await?;
    Ok(Json(ApiResponse::success(
        roster,
        "Pegawai dikeluarkan dari pengajuan".to_string(),
    )))
}

/// Masukkan kembali pegawai yang sebelumnya dikeluarkan dari pengajuan.
pub async fn masukkan_kembali_pegawai(
    State(service): State<PakaianDinasService>,
    Path((pengajuan_id, satker_code, nip)): Path<(Uuid, String, String)>,
    claims: Claims,
) -> Result<Json<ApiResponse<RosterPengisian>>, AppError> {
    // Same gate as excluding them: the satker's own operator, on a row that is
    // still editable.
    claims.require_role("operator_satker")?;
    let scope = SatkerScope::own_satker_from_claims(&claims);
    service
        .repository
        .masukkan_kembali_pegawai(pengajuan_id, &satker_code, &nip, &scope)
        .await?;
    service
        .catat_audit(jejak::event(
            &claims,
            &claims.acting_role(&["operator_satker"]),
            AuditAction::Update,
            "pakaian_dinas.pegawai.masukkan",
            "pengajuan_satker_pegawai",
            Some(format!("{pengajuan_id}/{satker_code}/{nip}")),
            "Memasukkan kembali pegawai ke pengajuan",
        ))
        .await;
    let roster = service
        .repository
        .get_roster_pengisian(pengajuan_id, &satker_code, &scope)
        .await?;
    Ok(Json(ApiResponse::success(
        roster,
        "Pegawai dimasukkan kembali ke pengajuan".to_string(),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;

    #[test]
    fn a_failure_after_the_commit_is_never_a_4xx() {
        // Layar pengisian membaca 4xx pada simpan ukuran pegawai sebagai "tak ada yang tertulis".
        // Pembacaan roster sesudah commit memetakan galat basis datanya ke 400; jangan sampai itu bocor.
        for e in [
            bad_request("koneksi basis data habis"),
            AppError::NotFound("pengajuan satker tidak ditemukan".to_string()),
            AppError::Authorization("bukan satker Anda".to_string()),
            AppError::Conflict("berubah".to_string()),
        ] {
            let status = gagal_setelah_commit(e).into_response().status();
            assert!(
                status.is_server_error(),
                "setelah commit, hasilnya tak pasti (5xx), bukan {status}"
            );
        }
    }

    #[test]
    fn parse_terpilih_reads_a_comma_list_and_ignores_blanks() {
        assert_eq!(parse_terpilih(None).unwrap(), Vec::<Uuid>::new());
        assert_eq!(parse_terpilih(Some("")).unwrap(), Vec::<Uuid>::new());
        assert_eq!(parse_terpilih(Some(" , ,")).unwrap(), Vec::<Uuid>::new());

        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        // Spaces around an entry are an artefact of the query string, not a
        // reason to refuse the whole pre-flight.
        assert_eq!(
            parse_terpilih(Some(&format!(" {a} , {b} ,"))).unwrap(),
            vec![a, b]
        );
    }

    #[test]
    fn parse_terpilih_refuses_a_value_that_is_not_a_uuid() {
        let a = Uuid::new_v4();
        // Mixed valid/invalid must not silently drop the bad entry: the count
        // would then include the row the caller is about to move.
        let err = parse_terpilih(Some(&format!("{a},bukan-uuid"))).unwrap_err();
        assert!(matches!(err, AppError::BadRequest(_)), "{err:?}");
    }

    #[test]
    fn test_query_params_default() {
        let query: PengajuanFilterQuery = serde_json::from_str("{}").unwrap();
        assert_eq!(query.pagination.page, 1);
        assert_eq!(query.pagination.per_page, 20);
        assert!(query.tahun.is_none());
    }

    #[test]
    fn test_laporan_filter_query() {
        let json =
            r#"{"pengajuan_id": "550e8400-e29b-41d4-a716-446655440000", "jenis_kelamin": "L"}"#;
        let query: LaporanRekapQuery = serde_json::from_str(json).unwrap();
        assert_eq!(query.jenis_kelamin, Some("L".to_string()));
    }

    #[test]
    fn export_search_is_trimmed_and_blank_becomes_none() {
        let (_, search) = format_ekspor_tabel(&CatatEksporTabelRequest {
            format: "excel".to_string(),
            search: Some("  budi  ".to_string()),
        })
        .unwrap();
        assert_eq!(search.as_deref(), Some("budi"));

        let (_, search) = format_ekspor_tabel(&CatatEksporTabelRequest {
            format: "csv".to_string(),
            search: Some("   ".to_string()),
        })
        .unwrap();
        assert_eq!(search, None);
    }

    #[test]
    fn export_search_refuses_text_longer_than_the_search_box_allows() {
        let accepted = format_ekspor_tabel(&CatatEksporTabelRequest {
            format: "print".to_string(),
            search: Some("a".repeat(MAX_SEARCH_CHARS)),
        });
        assert!(accepted.is_ok());

        let refused = format_ekspor_tabel(&CatatEksporTabelRequest {
            format: "print".to_string(),
            search: Some("a".repeat(MAX_SEARCH_CHARS + 1)),
        });
        assert!(
            matches!(refused, Err(AppError::BadRequest(_))),
            "{refused:?}"
        );
    }
}
