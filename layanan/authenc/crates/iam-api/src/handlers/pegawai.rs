//! MySIMKARI employee lookup for admin user provisioning.
//!
//! The admin types a NIP and the portal shows the employee record before the
//! account is created, so the identity fields (name, post, satker) are copied
//! from MySIMKARI rather than retyped. This is the admin-side counterpart of
//! the read-at-login lookup in `authenc-api`, and it reads the same integrasi
//! read-model: the scheduler keeps `integrasi.mysimkari_pegawai` in sync, so
//! this is not a live call to MySIMKARI on every keystroke.
//!
//! The route sits behind the IAM admin guard. It matches the NIP **exactly**
//! (no free-text search), so it cannot be used to page through the national
//! roster. Every lookup is audited: NIP, name, post and photo are personal
//! data, and an admin opening one is an event worth keeping.

use axum::{
    Extension, Json,
    extract::{Query, State},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

use crate::audit_trail::{AdminAction, record_admin_action};
use crate::middleware::admin_auth::{AdminUser, ClientAddr};
use crate::{
    error::{ApiError, ApiResult},
    state::IamApiState,
};
use authenc_federation::integrasi_client::integrasi_proto::MysimkariPegawai;
use authenc_types::{AuthencError, RealmId};

/// Master realm UUID (migration 001). New accounts live here.
const MASTER_REALM_ID: Uuid = Uuid::from_bytes([0; 16]);

#[derive(Debug, Deserialize)]
pub struct LookupPegawaiQuery {
    /// Exact NIP. Trimmed before use.
    pub nip: String,
}

/// What the admin needs to confirm before creating the account.
#[derive(Debug, Serialize)]
pub struct PegawaiLookupResponse {
    pub nip: String,
    pub nama: String,
    pub jabatan: String,
    pub pangkat: String,
    pub golongan: String,
    pub satker_code: String,
    pub nama_satker: String,
    pub email: String,
    pub telepon: String,
    /// MySIMKARI photo FILE NAME, not a URL. The portal builds the URL with
    /// `lib_ui::foto_pegawai_url`, the one place that knows the media host.
    pub foto: Option<String>,
    pub status: String,
    /// An account with this NIP already exists. The portal then links to it
    /// instead of offering a second account.
    pub sudah_terdaftar: bool,
    pub user_id: Option<Uuid>,
}

/// Map the integrasi row to the admin response. Split out so the empty-photo
/// rule and the duplicate fields can be tested without a database or a gRPC
/// server.
fn to_response(
    p: MysimkariPegawai,
    sudah_terdaftar: bool,
    user_id: Option<Uuid>,
) -> PegawaiLookupResponse {
    PegawaiLookupResponse {
        nip: p.nip,
        nama: p.nama,
        jabatan: p.jabatan,
        pangkat: p.pangkat,
        golongan: p.golongan,
        satker_code: p.kode_satker,
        nama_satker: p.unit_kerja,
        email: p.email,
        telepon: p.telepon,
        foto: Some(p.foto).filter(|f| !f.trim().is_empty()),
        status: p.status,
        sudah_terdaftar,
        user_id,
    }
}

/// GET /api/v1/iam/pegawai/lookup?nip=...
pub async fn lookup_pegawai(
    State(state): State<Arc<IamApiState>>,
    Extension(admin): Extension<AdminUser>,
    Extension(addr): Extension<ClientAddr>,
    Query(params): Query<LookupPegawaiQuery>,
) -> ApiResult<Json<PegawaiLookupResponse>> {
    let nip = params.nip.trim();
    if nip.is_empty() {
        return Err(ApiError::from(AuthencError::validation("NIP wajib diisi.")));
    }
    if nip.len() > 50 {
        return Err(ApiError::from(AuthencError::validation(
            "NIP terlalu panjang.",
        )));
    }

    let Some(client) = state.integrasi_client.as_ref() else {
        return Err(ApiError::from(AuthencError::internal(
            "Layanan integrasi MySIMKARI tidak dikonfigurasi.",
        )));
    };

    let pegawai = client
        .get_pegawai_by_nip(nip)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::from(AuthencError::not_found(format!(
                "NIP {nip} tidak ditemukan di MySIMKARI."
            )))
        })?;

    let realm_id = RealmId::from_uuid(MASTER_REALM_ID);
    let (sudah_terdaftar, user_id) =
        match state.user_service.get_user_by_username(nip, realm_id).await {
            Ok(user) => (true, Some(user.id)),
            Err(AuthencError::UserNotFound(_)) => (false, None),
            Err(e) => return Err(ApiError::from(e)),
        };

    record_admin_action(
        &state,
        &admin,
        addr,
        AdminAction {
            event: "USER_LOOKUP",
            resource_type: "pegawai",
            resource_id: None,
            details: serde_json::json!({ "nip": nip }),
        },
    )
    .await;

    Ok(Json(to_response(pegawai, sudah_terdaftar, user_id)))
}

#[cfg(test)]
mod tests {
    use super::to_response;
    use authenc_federation::integrasi_client::integrasi_proto::MysimkariPegawai;
    use std::collections::HashMap;

    fn pegawai(foto: &str) -> MysimkariPegawai {
        MysimkariPegawai {
            nip: "200000000000000009".to_string(),
            nama: "E2E Pegawai Bandung".to_string(),
            jabatan: "Operator Satker".to_string(),
            pangkat: "Penata".to_string(),
            golongan: "III/c".to_string(),
            unit_kerja: "KEJAKSAAN NEGERI BANDUNG".to_string(),
            kode_satker: "0300010".to_string(),
            email: "200000000000000009@kejaksaan.go.id".to_string(),
            telepon: "081200000009".to_string(),
            status: "aktif".to_string(),
            foto: foto.to_string(),
            extra_fields: HashMap::new(),
        }
    }

    #[test]
    fn an_empty_photo_is_absence_not_an_empty_url() {
        assert_eq!(to_response(pegawai(""), false, None).foto, None);
        assert_eq!(to_response(pegawai("   "), false, None).foto, None);
        assert_eq!(
            to_response(pegawai("E2E Pegawai (1).jpg"), false, None).foto,
            Some("E2E Pegawai (1).jpg".to_string())
        );
    }

    #[test]
    fn satker_name_comes_from_the_integrasi_unit_kerja_column() {
        let response = to_response(pegawai(""), false, None);
        assert_eq!(response.satker_code, "0300010");
        assert_eq!(response.nama_satker, "KEJAKSAAN NEGERI BANDUNG");
    }

    #[test]
    fn an_existing_account_is_reported_with_its_id() {
        let id = uuid::Uuid::new_v4();
        let response = to_response(pegawai(""), true, Some(id));
        assert!(response.sudah_terdaftar);
        assert_eq!(response.user_id, Some(id));
    }
}
