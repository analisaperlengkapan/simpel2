//! Creating an account for an employee: the MySIMKARI lookup by NIP and the
//! account creation itself.
//!
//! The admin types a NIP and the portal shows the employee record before the
//! account is created, so the identity fields (name, post, satker) are copied
//! from MySIMKARI rather than retyped. This is the admin-side counterpart of
//! the read-at-login lookup in `authenc-api`, and it reads the same integrasi
//! read-model: the scheduler keeps `integrasi.mysimkari_pegawai` in sync, so
//! this is not a live call to MySIMKARI on every keystroke.
//!
//! Both operations are reached over gRPC only ([`crate::grpc`]), from the
//! domain backend the portal calls; there is no REST route for them (#1214).
//! They take an [`AdminUser`], which only the admin guard produces, so neither
//! can be called without that decision having been made.
//!
//! The lookup matches the NIP **exactly** (no free-text search), so it cannot
//! be used to page through the national roster. Every lookup is audited: NIP,
//! name, post and photo are personal data, and an admin opening one is an
//! event worth keeping.

use uuid::Uuid;

use crate::audit_trail::{AdminAction, record_admin_action};
use crate::middleware::admin_auth::{AdminUser, ClientAddr};
use crate::state::IamApiState;
use authenc_federation::integrasi_client::integrasi_proto::MysimkariPegawai;
use authenc_types::{AuthencError, RealmId, User};

/// Master realm UUID (migration 001). New accounts live here.
const MASTER_REALM_ID: Uuid = Uuid::from_bytes([0; 16]);

/// Why a provisioning operation did not go through.
#[derive(Debug)]
pub enum ProvisioningError {
    /// Refused or failed inside authenc: bad input, a conflict, the database.
    Identity(AuthencError),
    /// The MySIMKARI roster could not be read. Kept apart because nothing is
    /// wrong with what the admin typed, and trying again later is the answer.
    RosterUnavailable(String),
}

impl From<AuthencError> for ProvisioningError {
    fn from(e: AuthencError) -> Self {
        Self::Identity(e)
    }
}

/// The account an administrator asks for. There is no realm to choose: the
/// console only ever creates accounts in the master realm.
pub struct NewAccount {
    pub username: String,
    pub email: String,
    pub password: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub enabled: Option<bool>,
    pub nip: Option<String>,
    pub nama: Option<String>,
    pub jabatan: Option<String>,
    pub satker_code: Option<String>,
}

/// What the admin needs to confirm before creating the account.
#[derive(Debug)]
pub struct PegawaiLookup {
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
fn pegawai_aktif(p: &MysimkariPegawai) -> bool {
    let status = p.status.trim().to_ascii_lowercase();
    status.is_empty() || status == "aktif"
}

/// Map the integrasi row to the lookup result. Split out so the empty-photo
/// rule and the duplicate fields can be tested without a database or a gRPC
/// server.
fn to_lookup(p: MysimkariPegawai, check: DuplicateCheck) -> PegawaiLookup {
    PegawaiLookup {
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

/// The NIP a lookup may use: whitespace removed (people paste the grouped
/// spelling "19920314 201403 1 001"), not empty, not absurdly long.
fn lookup_nip(raw: &str) -> authenc_types::Result<String> {
    let nip = authenc_types::normalize_nip(raw);
    if nip.is_empty() {
        return Err(AuthencError::validation("NIP wajib diisi."));
    }
    if nip.len() > 50 {
        return Err(AuthencError::validation("NIP terlalu panjang."));
    }
    Ok(nip)
}

/// One employee by exact NIP, and whether the NIP already has an account.
pub async fn lookup_pegawai(
    state: &IamApiState,
    admin: &AdminUser,
    addr: ClientAddr,
    nip: &str,
) -> Result<PegawaiLookup, ProvisioningError> {
    let nip = lookup_nip(nip)?;

    let Some(client) = state.integrasi_client.as_ref() else {
        return Err(ProvisioningError::RosterUnavailable(
            "INTEGRASI_GRPC_URL is not configured".to_string(),
        ));
    };
    let pegawai = client
        .get_pegawai_by_nip(&nip)
        .await
        .map_err(|e| ProvisioningError::RosterUnavailable(e.to_string()))?
        .ok_or_else(|| {
            AuthencError::not_found(format!("NIP {nip} tidak ditemukan di MySIMKARI."))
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
        Err(e) => return Err(e.into()),
    };
    let check = duplicate_check(&by_nip, by_username.as_ref(), &nip);

    record_admin_action(
        state,
        admin,
        addr,
        AdminAction {
            event: "USER_LOOKUP",
            resource_type: "pegawai",
            resource_id: None,
            details: serde_json::json!({ "nip": nip }),
        },
    )
    .await;

    Ok(to_lookup(pegawai, check))
}

/// The satker an account for a roster employee gets, or why it gets none.
///
/// The roster is authoritative for a known employee: a satker captured before
/// a transfer must not survive into the account. Only an unmapped roster row
/// needs (and accepts) the admin's manual code.
fn roster_satker(p: &MysimkariPegawai, typed: Option<String>) -> authenc_types::Result<String> {
    if !pegawai_aktif(p) {
        return Err(AuthencError::validation(
            "Pegawai ini berstatus tidak aktif di MySIMKARI; akun tidak dibuat.",
        ));
    }
    let roster = p.kode_satker.trim();
    if !roster.is_empty() {
        return Ok(roster.to_string());
    }
    typed.ok_or_else(|| {
        AuthencError::validation(
            "Satker pegawai belum terpetakan di MySIMKARI; isi kode satker atau perbaiki data roster.",
        )
    })
}

/// Create an account in the master realm.
pub async fn create_account(
    state: &IamApiState,
    admin: &AdminUser,
    addr: ClientAddr,
    req: NewAccount,
) -> Result<User, ProvisioningError> {
    // Normalize the employee number once: validation, persistence, and later
    // exact lookups must all use the same value.
    let nip = req
        .nip
        .as_deref()
        .map(authenc_types::normalize_nip)
        .filter(|n| !n.is_empty());
    let mut satker_code = req
        .satker_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    // A known roster employee must pass the same eligibility checks as the
    // lookup, even when the admin cleared the preview and typed the NIP by
    // hand. Otherwise a rejected preview can be bypassed with a different
    // username and email, creating an enabled account for an inactive
    // employee or a second account for the same NIP.
    if let Some(nip) = nip.as_deref() {
        // A NIP is an employee identity, not a login name: a second account
        // with the same stored NIP is a duplicate even when the NIP is not in
        // the current roster.
        let existing = state
            .user_service
            .get_users_by_nip(nip, RealmId::from_uuid(MASTER_REALM_ID))
            .await?;
        if !existing.is_empty() {
            return Err(AuthencError::conflict(
                "NIP ini sudah memiliki akun. Buka detail pengguna yang ada.",
            )
            .into());
        }
        if let Some(client) = state.integrasi_client.as_ref()
            && let Some(p) = client
                .get_pegawai_by_nip(nip)
                .await
                .map_err(|e| ProvisioningError::RosterUnavailable(e.to_string()))?
        {
            satker_code = Some(roster_satker(&p, satker_code)?);
        }
    }

    // Captured before `req` is moved into the domain request. Names and codes
    // only — never the password.
    let audit_details = serde_json::json!({
        "username": req.username,
        "satker_code": satker_code,
        "enabled": req.enabled,
    });

    let user = state
        .user_service
        .create_user(authenc_types::domain::CreateUserRequest {
            username: req.username,
            email: req.email,
            password: req.password,
            realm_id: Some(MASTER_REALM_ID),
            satker_code: satker_code.unwrap_or_default(),
            first_name: req.first_name,
            last_name: req.last_name,
            nip,
            nama: req.nama,
            jabatan: req.jabatan,
            phone_number: None,
            organization_id: None,
            roles: None,
            attributes: None,
            enabled: req.enabled,
        })
        .await?;

    record_admin_action(
        state,
        admin,
        addr,
        AdminAction {
            event: "USER_CREATE",
            resource_type: "user",
            resource_id: Some(user.id),
            details: audit_details,
        },
    )
    .await;

    Ok(user)
}

#[cfg(test)]
mod tests {
    use super::{DuplicateCheck, duplicate_check, lookup_nip, roster_satker, to_lookup};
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
        assert_eq!(to_lookup(pegawai(""), no_duplicate()).foto, None);
        assert_eq!(to_lookup(pegawai("   "), no_duplicate()).foto, None);
        assert_eq!(
            to_lookup(pegawai("E2E Pegawai (1).jpg"), no_duplicate()).foto,
            Some("E2E Pegawai (1).jpg".to_string())
        );
    }

    #[test]
    fn satker_name_comes_from_the_integrasi_unit_kerja_column() {
        let response = to_lookup(pegawai(""), no_duplicate());
        assert_eq!(response.satker_code, "0300010");
        assert_eq!(response.nama_satker, "KEJAKSAAN NEGERI BANDUNG");
    }

    #[test]
    fn an_existing_account_is_reported_with_its_id() {
        let id = Uuid::new_v4();
        let response = to_lookup(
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

    #[test]
    fn a_grouped_nip_is_looked_up_as_one_number() {
        assert_eq!(lookup_nip("20000000 000000 0009").unwrap(), NIP);
        for blank in ["", "   ", "\t\n"] {
            assert!(lookup_nip(blank).is_err(), "{blank:?} is not a NIP");
        }
        assert!(lookup_nip(&"9".repeat(51)).is_err());
    }

    #[test]
    fn the_roster_satker_replaces_a_stale_typed_one() {
        let satker = roster_satker(&pegawai(""), Some("9999999".to_string())).unwrap();
        assert_eq!(satker, "0300010");
    }

    #[test]
    fn an_unmapped_employee_needs_a_typed_satker() {
        let mut p = pegawai("");
        p.kode_satker = "  ".to_string();
        assert!(roster_satker(&p, None).is_err());
        assert_eq!(
            roster_satker(&p, Some("0100000".to_string())).unwrap(),
            "0100000"
        );
    }

    /// The satker is fine; the employee is not. Clearing the lookup preview
    /// and typing everything by hand must not get around this.
    #[test]
    fn an_inactive_employee_gets_no_account() {
        let mut p = pegawai("");
        p.status = "NONAKTIF".to_string();
        assert!(roster_satker(&p, Some("0100000".to_string())).is_err());
        // The roster sometimes omits the status; that is not "inactive".
        p.status = String::new();
        assert!(roster_satker(&p, None).is_ok());
    }
}
