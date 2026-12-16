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
/// Resolved from the stable user id, not the token's NIP: the NIP claim is a
/// snapshot from login, and after an IAM NIP correction it still names the
/// former employee. This mirrors authenc's `/auth/me`, which reads the user row
/// by id and only then resolves the photo. It also means this needs no satker
/// scope — the identity row is the caller's own.
pub async fn get_foto_profil(
    State(pool): State<Pool>,
    claims: Claims,
) -> AppResult<Json<ApiResponse<FotoProfil>>> {
    let foto = repository::foto_pegawai_pengguna(&pool, claims.user_id).await?;
    Ok(Json(ApiResponse::success(
        FotoProfil { foto },
        "Foto profil berhasil diambil".to_string(),
    )))
}
