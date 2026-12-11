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

use axum::{Extension, Json, extract::State};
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
use authenc_types::{AuthencError, RealmId, User};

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
    /// A non-deleted account in the master realm already carries this NIP,
    /// whatever its username. The portal links to it instead of offering a
    /// second account for the same employee.
    pub sudah_terdaftar: bool,
    /// Some account already uses the NIP as its username, even if its stored
    /// NIP differs. The create form cannot use `username = NIP` until the
    /// admin resolves that account.
    pub username_taken: bool,
    /// Number of non-deleted accounts whose stored NIP is this NIP. More than
    /// one means the realm already has duplicates an admin must reconcile.
    pub nip_account_count: u32,
    pub user_id: Option<Uuid>,
    /// The account that owns `username = NIP`, when it is not the same account
    /// as `user_id`. The portal links to it separately.
    pub username_owner_id: Option<Uuid>,
}

/// The two independent collisions the create form must know about: the NIP
/// itself, and the NIP-shaped username.
struct DuplicateCheck {
    sudah_terdaftar: bool,
    username_taken: bool,
    nip_account_count: u32,
    user_id: Option<Uuid>,
    username_owner_id: Option<Uuid>,
}

fn duplicate_check(by_nip: &[User], by_username: Option<&User>, nip: &str) -> DuplicateCheck {
    let nip_owner = by_nip.first().map(|u| u.id);
    let username_owner = by_username
        .map(|u| u.id)
        .or_else(|| by_nip.iter().find(|u| u.username == nip).map(|u| u.id));
    let user_id = nip_owner.or(username_owner);
    DuplicateCheck {
        sudah_terdaftar: !by_nip.is_empty(),
        username_taken: username_owner.is_some(),
        nip_account_count: by_nip.len() as u32,
        user_id,
        username_owner_id: username_owner.filter(|id| Some(*id) != user_id),
    }
}

/// An empty status is treated as active: the roster sometimes omits it, and
/// the portal already treats "no status" as not-inactive.
pub(crate) fn pegawai_aktif(p: &MysimkariPegawai) -> bool {
    let status = p.status.trim().to_ascii_lowercase();
    status.is_empty() || status == "aktif"
}

/// Map the integrasi row to the admin response. Split out so the empty-photo
/// rule and the duplicate fields can be tested without a database or a gRPC
/// server.
fn to_response(p: MysimkariPegawai, check: DuplicateCheck) -> PegawaiLookupResponse {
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
        sudah_terdaftar: check.sudah_terdaftar,
        username_taken: check.username_taken,
        nip_account_count: check.nip_account_count,
        user_id: check.user_id,
        username_owner_id: check.username_owner_id,
    }
}

/// POST /api/v1/iam/pegawai/lookup with `{ "nip": "..." }`.
///
/// The NIP travels in the body, not the URL, so the portal proxy's request
/// log does not record an employee number.
pub async fn lookup_pegawai(
    State(state): State<Arc<IamApiState>>,
    Extension(admin): Extension<AdminUser>,
    Extension(addr): Extension<ClientAddr>,
    Json(params): Json<LookupPegawaiQuery>,
) -> ApiResult<Json<PegawaiLookupResponse>> {
    let nip = authenc_types::normalize_nip(&params.nip);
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
        .get_pegawai_by_nip(&nip)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::from(AuthencError::not_found(format!(
                "NIP {nip} tidak ditemukan di MySIMKARI."
            )))
        })?;

    let realm_id = RealmId::from_uuid(MASTER_REALM_ID);
    // The stored NIP is the employee identity. Looking only at
    // `username = NIP` misses an account created with a custom username, and
    // the portal would then offer a second account for the same employee.
    let by_nip = state.user_service.get_users_by_nip(&nip, realm_id).await?;
    let by_username = match state
        .user_service
        .get_user_by_username(&nip, realm_id)
        .await
    {
        Ok(user) => Some(user),
        Err(AuthencError::UserNotFound(_)) => None,
        Err(e) => return Err(ApiError::from(e)),
    };
    let check = duplicate_check(&by_nip, by_username.as_ref(), &nip);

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

    Ok(Json(to_response(pegawai, check)))
}

#[cfg(test)]
mod tests {
    use super::{DuplicateCheck, duplicate_check, to_response};
    use authenc_federation::integrasi_client::integrasi_proto::MysimkariPegawai;
    use authenc_types::User;
    use std::collections::HashMap;
    use uuid::Uuid;

    const NIP: &str = "200000000000000009";

    fn pegawai(foto: &str) -> MysimkariPegawai {
        MysimkariPegawai {
            nip: NIP.to_string(),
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

    fn user(username: &str, nip: Option<&str>) -> User {
        let mut user = User::new(
            username.to_string(),
            format!("{username}@kejaksaan.go.id"),
            "0300010".to_string(),
            None,
            None,
        );
        user.nip = nip.map(str::to_string);
        user
    }

    fn no_duplicate() -> DuplicateCheck {
        DuplicateCheck {
            sudah_terdaftar: false,
            username_taken: false,
            nip_account_count: 0,
            user_id: None,
            username_owner_id: None,
        }
    }

    #[test]
    fn an_empty_photo_is_absence_not_an_empty_url() {
        assert_eq!(to_response(pegawai(""), no_duplicate()).foto, None);
        assert_eq!(to_response(pegawai("   "), no_duplicate()).foto, None);
        assert_eq!(
            to_response(pegawai("E2E Pegawai (1).jpg"), no_duplicate()).foto,
            Some("E2E Pegawai (1).jpg".to_string())
        );
    }

    #[test]
    fn satker_name_comes_from_the_integrasi_unit_kerja_column() {
        let response = to_response(pegawai(""), no_duplicate());
        assert_eq!(response.satker_code, "0300010");
        assert_eq!(response.nama_satker, "KEJAKSAAN NEGERI BANDUNG");
    }

    #[test]
    fn an_existing_account_is_reported_with_its_id() {
        let id = Uuid::new_v4();
        let response = to_response(
            pegawai(""),
            DuplicateCheck {
                sudah_terdaftar: true,
                username_taken: false,
                nip_account_count: 1,
                user_id: Some(id),
                username_owner_id: None,
            },
        );
        assert!(response.sudah_terdaftar);
        assert_eq!(response.user_id, Some(id));
        assert_eq!(response.nip_account_count, 1);
    }

    /// The regression: the account for this NIP has a custom username, so a
    /// `username = NIP` check alone says "not registered" and lets the portal
    /// create a second account for the same employee.
    #[test]
    fn a_custom_username_does_not_hide_the_nip() {
        let existing = user("budi.s", Some(NIP));
        let id = existing.id;
        let check = duplicate_check(&[existing], None, NIP);
        assert!(check.sudah_terdaftar);
        assert!(!check.username_taken);
        assert_eq!(check.nip_account_count, 1);
        assert_eq!(check.user_id, Some(id));
    }

    /// The stored-NIP owner and the NIP-shaped username owner can be two
    /// different accounts; the admin needs links to both.
    #[test]
    fn a_stored_nip_owner_and_a_username_owner_are_both_reported() {
        let nip_owner = user("budi.s", Some(NIP));
        let username_owner = user(NIP, Some("199999999999999999"));
        let nip_id = nip_owner.id;
        let username_id = username_owner.id;
        let check = duplicate_check(&[nip_owner], Some(&username_owner), NIP);
        assert!(check.sudah_terdaftar);
        assert!(check.username_taken);
        assert_eq!(check.user_id, Some(nip_id));
        assert_eq!(check.username_owner_id, Some(username_id));
    }

    /// A different account may already use the NIP-shaped username even when
    /// its stored NIP differs. The create form must not treat that as free.
    #[test]
    fn an_occupied_nip_shaped_username_is_reported() {
        let existing = user(NIP, Some("199999999999999999"));
        let id = existing.id;
        let check = duplicate_check(&[], Some(&existing), NIP);
        assert!(!check.sudah_terdaftar);
        assert!(check.username_taken);
        assert_eq!(check.nip_account_count, 0);
        assert_eq!(check.user_id, Some(id));
        assert_eq!(check.username_owner_id, None);
    }

    #[test]
    fn duplicate_nip_accounts_are_counted() {
        let check = duplicate_check(
            &[user("budi.s", Some(NIP)), user("budi.s2", Some(NIP))],
            None,
            NIP,
        );
        assert!(check.sudah_terdaftar);
        assert_eq!(check.nip_account_count, 2);
    }
}
