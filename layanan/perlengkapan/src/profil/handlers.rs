use axum::{Json, extract::State};
use deadpool_postgres::Pool;
use lib_perlengkapan::response::ApiResponse;
use serde::Serialize;

use crate::shared::error::AppResult;
use crate::shared::middleware::Claims;

use super::repository;

#[derive(Debug, Serialize)]
pub struct FotoProfil {
    pub foto: Option<String>,
}

/// GET /profil/foto — the caller's own employee photo (a MySIMKARI file name).
///
/// The NIP comes from the validated token, so this cannot read anyone else's
/// photo and needs no satker scope.
pub async fn get_foto_profil(
    State(pool): State<Pool>,
    claims: Claims,
) -> AppResult<Json<ApiResponse<FotoProfil>>> {
    let foto = match claims
        .nip
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        Some(nip) => repository::foto_pegawai(&pool, nip).await?,
        // An authenticated account need not be tied to an employee row; it
        // simply has no photo.
        None => None,
    };
    Ok(Json(ApiResponse::success(
        FotoProfil { foto },
        "Foto profil berhasil diambil".to_string(),
    )))
}
