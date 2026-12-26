//! Accounts of employees: the MySIMKARI lookup by NIP, creating the account, and
//! bringing an existing account up to date.
//!
//! **An account's identity is never typed.** The admin gives a NIP; the name,
//! post, satker, address and telephone are read here, on the server, from the
//! integrasi read-model the scheduler keeps in sync with MySIMKARI. A request has
//! no field for them, so neither a form nor a hand-written call can put something
//! else in an account. What the admin decides is only what MySIMKARI cannot know:
//! whether the account is active, its password, and its roles.
//!
//! These operations are reached over gRPC only ([`crate::grpc`]), from the
//! domain backend the portal calls; there is no REST route for them (#1214).
//! They take an [`AdminUser`], which only the admin guard produces, so none
//! can be called without that decision having been made.
//!
//! The lookup matches the NIP **exactly** (no free-text search), so it cannot
//! be used to page through the national roster. Every lookup is audited: NIP,
//! name, post and photo are personal data, and an admin opening one is an
//! event worth keeping.

use uuid::Uuid;

use crate::audit_trail::{AdminAction, changed_fields, record_admin_action};
use crate::middleware::admin_auth::{AdminUser, ClientAddr};
use crate::state::IamApiState;
use authenc_federation::integrasi_client::integrasi_proto::MysimkariPegawai;
use authenc_types::{AuthencError, RealmId, UpdateUserRequest, User, UserId};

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
    /// The address the account gets, which is not always MySIMKARI's: see
    /// [`roster_email`].
    pub email: String,
    /// False when `email` is the stand-in and not what MySIMKARI has on record.
    pub email_from_roster: bool,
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
fn to_lookup(
    p: MysimkariPegawai,
    roster_email: Option<String>,
    check: DuplicateCheck,
) -> PegawaiLookup {
    let email_from_roster = roster_email.is_some();
    let email = roster_email.unwrap_or_else(|| institutional_email(&p.nip));
    PegawaiLookup {
        nip: p.nip,
        nama: p.nama,
        jabatan: p.jabatan,
        pangkat: p.pangkat,
        golongan: p.golongan,
        satker_code: p.kode_satker,
        nama_satker: p.unit_kerja,
        email_from_roster,
        email,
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

/// The employee MySIMKARI has under this NIP.
async fn roster_employee(
    state: &IamApiState,
    nip: &str,
) -> Result<MysimkariPegawai, ProvisioningError> {
    let Some(client) = state.integrasi_client.as_ref() else {
        return Err(ProvisioningError::RosterUnavailable(
            "INTEGRASI_GRPC_URL is not configured".to_string(),
        ));
    };
    client
        .get_pegawai_by_nip(nip)
        .await
        .map_err(|e| ProvisioningError::RosterUnavailable(e.to_string()))?
        .ok_or_else(|| {
            AuthencError::not_found(format!("NIP {nip} tidak ditemukan di MySIMKARI.")).into()
        })
}

/// One employee by exact NIP, and whether the NIP already has an account.
pub async fn lookup_pegawai(
    state: &IamApiState,
    admin: &AdminUser,
    addr: ClientAddr,
    nip: &str,
) -> Result<PegawaiLookup, ProvisioningError> {
    let nip = lookup_nip(nip)?;
    let pegawai = roster_employee(state, &nip).await?;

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
    let email = roster_email(state, &pegawai, check.user_id).await?;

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

    Ok(to_lookup(pegawai, email, check))
}

/// The identity fields MySIMKARI supplies for an account.
#[derive(Debug, PartialEq)]
struct RosterIdentity {
    nama: String,
    satker_code: String,
    /// `None`: MySIMKARI has nothing on record.
    jabatan: Option<String>,
    telepon: Option<String>,
}

/// Read what an account needs from the roster row, or say why this employee
/// cannot have one. Nothing here falls back to something an admin typed: a row
/// that is incomplete is repaired in MySIMKARI (or in the satker mapping), where
/// every other reader of it benefits too.
fn roster_identity(p: &MysimkariPegawai) -> authenc_types::Result<RosterIdentity> {
    if !pegawai_aktif(p) {
        return Err(AuthencError::validation(
            "Pegawai ini berstatus tidak aktif di MySIMKARI, jadi tidak dapat memiliki akun aktif.",
        ));
    }
    let Some(nama) = filled(&p.nama, 255) else {
        return Err(AuthencError::validation(
            "Nama pegawai ini kosong di MySIMKARI. Perbaiki datanya di MySIMKARI, lalu coba lagi setelah sinkronisasi.",
        ));
    };
    let Some(satker_code) = filled(&p.kode_satker, 50) else {
        return Err(AuthencError::validation(
            "Satker pegawai belum terpetakan di MySIMKARI. Perbaiki datanya di MySIMKARI, lalu coba lagi setelah sinkronisasi.",
        ));
    };
    Ok(RosterIdentity {
        nama,
        satker_code,
        jabatan: filled(&p.jabatan, 255),
        telepon: filled(&p.telepon, 50),
    })
}

/// A roster value trimmed and cut to its column, or `None` when it is blank.
fn filled(value: &str, max_chars: usize) -> Option<String> {
    let value: String = value.trim().chars().take(max_chars).collect();
    (!value.is_empty()).then_some(value)
}

/// The address of an employee whose own one cannot be used. The seed and the
/// account made at a first login attempt follow the same pattern.
fn institutional_email(nip: &str) -> String {
    format!("{nip}@kejaksaan.go.id")
}

/// MySIMKARI's address, if it is one an account can carry.
fn usable_email(raw: &str) -> Option<&str> {
    let email = raw.trim();
    let (local, domain) = email.split_once('@')?;
    let ok = !local.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && email.len() <= 255
        && !email.chars().any(|c| c.is_whitespace() || c.is_control());
    ok.then_some(email)
}

/// MySIMKARI's address for this employee, unless it is unusable or another
/// account has it: addresses are unique, and two employees sharing one in the
/// roster must not stop the second from getting an account. `own` is the account
/// the address is for, when it exists already.
async fn roster_email(
    state: &IamApiState,
    p: &MysimkariPegawai,
    own: Option<Uuid>,
) -> authenc_types::Result<Option<String>> {
    let Some(email) = usable_email(&p.email) else {
        return Ok(None);
    };
    let owner = state
        .user_service
        .get_user_by_email(email, RealmId::from_uuid(MASTER_REALM_ID))
        .await;
    match owner {
        Ok(user) if Some(user.id) != own => Ok(None),
        Ok(_) | Err(AuthencError::UserNotFound(_)) => Ok(Some(email.to_string())),
        Err(e) => Err(e),
    }
}

/// Create the account of one employee in the master realm.
pub async fn create_account(
    state: &IamApiState,
    admin: &AdminUser,
    addr: ClientAddr,
    nip: &str,
    password: Option<String>,
) -> Result<User, ProvisioningError> {
    let nip = lookup_nip(nip)?;
    // A NIP is an employee identity, not a login name: an account that carries it
    // under another username is still this employee's account.
    let existing = state
        .user_service
        .get_users_by_nip(&nip, RealmId::from_uuid(MASTER_REALM_ID))
        .await?;
    if !existing.is_empty() {
        return Err(nip_taken().into());
    }
    let pegawai = roster_employee(state, &nip).await?;
    let identity = roster_identity(&pegawai)?;
    let email = roster_email(state, &pegawai, None)
        .await?
        .unwrap_or_else(|| institutional_email(&nip));

    // Names and codes only, never the password.
    let audit_details = serde_json::json!({
        "username": nip,
        "satker_code": identity.satker_code,
        "source": "MySIMKARI",
    });

    let user = state
        .user_service
        .create_user(authenc_types::domain::CreateUserRequest {
            username: nip.clone(),
            email,
            password,
            realm_id: Some(MASTER_REALM_ID),
            satker_code: identity.satker_code,
            first_name: None,
            last_name: None,
            nip: Some(nip),
            nama: Some(identity.nama),
            jabatan: identity.jabatan,
            phone_number: identity.telepon,
            organization_id: None,
            roles: None,
            attributes: None,
            enabled: Some(true),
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

fn nip_taken() -> AuthencError {
    AuthencError::conflict("NIP ini sudah memiliki akun. Buka detail pengguna yang ada.")
}

/// What copying the roster into `user` changes. Pure, so every rule about what is
/// overwritten and what is kept can be tested without a database.
struct SyncPlan {
    update: UpdateUserRequest,
    /// The NIP or the satker changes. Both are claims in the access token and the
    /// data scoping reads the satker from there, so the sessions must be cut.
    cuts_sessions: bool,
}

fn sync_plan(user: &User, nip: &str, identity: RosterIdentity, email: Option<String>) -> SyncPlan {
    // The account goes from one employee to another. Nothing of the first one may
    // stay behind, least of all the address a password reset is sent to.
    let other_person = user.nip.as_deref().is_some_and(|before| before != nip);
    let blank = || other_person.then(String::new);
    SyncPlan {
        cuts_sessions: user.nip.as_deref() != Some(nip) || user.satker_code != identity.satker_code,
        update: UpdateUserRequest {
            email: email.or_else(|| other_person.then(|| institutional_email(nip))),
            satker_code: Some(identity.satker_code),
            nip: Some(nip.to_string()),
            nama: Some(identity.nama),
            // The two halves are what an admin once typed; `nama` replaces them.
            first_name: Some(String::new()),
            last_name: Some(String::new()),
            jabatan: identity.jabatan.or_else(blank),
            phone_number: identity.telepon.or_else(blank),
            ..Default::default()
        },
    }
}

/// Copy an employee's current MySIMKARI data into an existing account.
///
/// `nip` names the employee when the account carries no NIP yet or carries the
/// wrong one; otherwise the account's own NIP is used. Whether the account is
/// active is not touched here.
pub async fn sync_account(
    state: &IamApiState,
    admin: &AdminUser,
    addr: ClientAddr,
    user_id: Uuid,
    nip: Option<&str>,
) -> Result<User, ProvisioningError> {
    let id = UserId::from_uuid(user_id);
    let user = state.user_service.get_user(id).await?;
    let nip = match nip
        .map(authenc_types::normalize_nip)
        .filter(|n| !n.is_empty())
        .or_else(|| user.nip.clone())
    {
        Some(nip) => lookup_nip(&nip)?,
        None => {
            return Err(AuthencError::validation(
                "Akun ini belum terhubung ke pegawai. Isi NIP pegawainya.",
            )
            .into());
        }
    };
    let owners = state
        .user_service
        .get_users_by_nip(&nip, RealmId::from_uuid(MASTER_REALM_ID))
        .await?;
    if owners.iter().any(|owner| owner.id != user_id) {
        return Err(nip_taken().into());
    }
    let pegawai = roster_employee(state, &nip).await?;
    let identity = roster_identity(&pegawai)?;
    let email = roster_email(state, &pegawai, Some(user_id)).await?;
    let plan = sync_plan(&user, &nip, identity, email);
    let fields = changed_fields(&[
        ("nip", user.nip != plan.update.nip),
        ("nama", user.nama != plan.update.nama),
        (
            "satker_code",
            Some(&user.satker_code) != plan.update.satker_code.as_ref(),
        ),
        ("jabatan", differs(&user.jabatan, &plan.update.jabatan)),
        (
            "phone_number",
            differs(&user.phone_number, &plan.update.phone_number),
        ),
        (
            "email",
            plan.update.email.as_ref().is_some_and(|e| *e != user.email),
        ),
    ]);
    let satker_code = plan.update.satker_code.clone();

    // A move narrows what the account may see, so it is fail-closed: the sessions
    // are cut BEFORE the change and the request is refused if that cannot be done,
    // leaving everything as it was and the same request safe to repeat. Cutting
    // only afterwards would leave a move reported as done with the old satker's
    // data still open to the old token, and a retry would not repair it, since the
    // satker would no longer be changing.
    //
    // The price, accepted on purpose: if the update is then rejected the account's
    // user signs in again although nothing moved. Making the two atomic would take
    // one transaction around the revocation store and the user update, which
    // neither takes today.
    if plan.cuts_sessions {
        state
            .try_revoke_user_sessions(user_id, "satker changing")
            .await?;
    }
    let user = state.user_service.update_user(id, plan.update).await?;
    // Once more, for a token issued between the two.
    if plan.cuts_sessions {
        state.revoke_user_sessions(user_id, "satker changed").await;
    }

    record_admin_action(
        state,
        admin,
        addr,
        AdminAction {
            event: "USER_SYNC",
            resource_type: "user",
            resource_id: Some(user_id),
            details: serde_json::json!({
                "fields": fields,
                "satker_code": satker_code,
                "source": "MySIMKARI",
            }),
        },
    )
    .await;

    Ok(user)
}

/// Whether an update that may leave a field alone (`None`) or clear it (blank)
/// changes the value stored now.
fn differs(before: &Option<String>, after: &Option<String>) -> bool {
    after
        .as_deref()
        .is_some_and(|after| after != before.as_deref().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::{
        DuplicateCheck, RosterIdentity, duplicate_check, lookup_nip, roster_identity, sync_plan,
        to_lookup, usable_email,
    };
    use authenc_federation::integrasi_client::integrasi_proto::MysimkariPegawai;
    use authenc_types::User;
    use std::collections::HashMap;
    use uuid::Uuid;

    const NIP: &str = "200000000000000009";
    const EMAIL: &str = "200000000000000009@kejaksaan.go.id";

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
        assert_eq!(to_lookup(pegawai(""), None, no_duplicate()).foto, None);
        assert_eq!(to_lookup(pegawai("   "), None, no_duplicate()).foto, None);
        assert_eq!(
            to_lookup(pegawai("E2E Pegawai (1).jpg"), None, no_duplicate()).foto,
            Some("E2E Pegawai (1).jpg".to_string())
        );
    }

    #[test]
    fn satker_name_comes_from_the_integrasi_unit_kerja_column() {
        let response = to_lookup(pegawai(""), None, no_duplicate());
        assert_eq!(response.satker_code, "0300010");
        assert_eq!(response.nama_satker, "KEJAKSAAN NEGERI BANDUNG");
    }

    #[test]
    fn an_existing_account_is_reported_with_its_id() {
        let id = Uuid::new_v4();
        let response = to_lookup(
            pegawai(""),
            None,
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

    /// The admin sees the address the account will get, and is told when it is not
    /// MySIMKARI's.
    #[test]
    fn the_stand_in_address_is_not_passed_off_as_the_roster_one() {
        let own = to_lookup(
            pegawai(""),
            Some("a@kejaksaan.go.id".into()),
            no_duplicate(),
        );
        assert_eq!(own.email, "a@kejaksaan.go.id");
        assert!(own.email_from_roster);
        let stand_in = to_lookup(pegawai(""), None, no_duplicate());
        assert_eq!(stand_in.email, EMAIL);
        assert!(!stand_in.email_from_roster);
    }

    /// A row MySIMKARI has not finished gives no account; there is no field an
    /// admin could fill in instead.
    #[test]
    fn an_incomplete_or_inactive_employee_gets_no_account() {
        let refused = |change: fn(&mut MysimkariPegawai)| {
            let mut p = pegawai("");
            change(&mut p);
            roster_identity(&p).unwrap_err().to_string()
        };
        assert!(refused(|p| p.kode_satker = "  ".into()).contains("Satker pegawai"));
        assert!(refused(|p| p.nama = String::new()).contains("Nama pegawai"));
        assert!(refused(|p| p.status = "NONAKTIF".into()).contains("tidak aktif"));

        // The roster sometimes omits the status; that is not "inactive".
        let mut p = pegawai("");
        p.status = String::new();
        assert!(roster_identity(&p).is_ok());
    }

    #[test]
    fn a_blank_roster_value_is_absence_and_a_long_one_fits_its_column() {
        let mut p = pegawai("");
        p.nama = format!("  {}  ", "n".repeat(300));
        p.jabatan = " ".to_string();
        p.telepon = "1".repeat(60);
        let identity = roster_identity(&p).unwrap();
        assert_eq!(identity.nama.len(), 255);
        assert_eq!(identity.jabatan, None);
        assert_eq!(identity.telepon.unwrap().len(), 50);
    }

    #[test]
    fn only_a_well_formed_address_is_taken_from_the_roster() {
        assert_eq!(
            usable_email(" a.b@kejaksaan.go.id "),
            Some("a.b@kejaksaan.go.id")
        );
        for bad in [
            "",
            "-",
            "tidak ada",
            "a@b",
            "@x.id",
            "a@.id",
            "a@x.",
            "a@b@x.id",
            "a b@x.id",
        ] {
            assert_eq!(usable_email(bad), None, "{bad:?}");
        }
    }

    fn identity() -> RosterIdentity {
        RosterIdentity {
            nama: "Budi Santoso".to_string(),
            satker_code: "0300010".to_string(),
            jabatan: None,
            telepon: None,
        }
    }

    /// What MySIMKARI does not know stays as it is, and nobody is signed out for a
    /// refresh that moves nothing.
    #[test]
    fn refreshing_the_same_employee_keeps_what_the_roster_lacks() {
        let mut account = user("budi.s", Some(NIP));
        account.jabatan = Some("Arsiparis".to_string());
        let plan = sync_plan(&account, NIP, identity(), None);
        assert!(!plan.cuts_sessions);
        assert_eq!(plan.update.jabatan, None);
        assert_eq!(plan.update.phone_number, None);
        assert_eq!(plan.update.email, None);
        assert_eq!(plan.update.nama.as_deref(), Some("Budi Santoso"));
        // The halves an admin once typed give way to the roster's full name.
        assert_eq!(plan.update.first_name.as_deref(), Some(""));
        assert_eq!(plan.update.last_name.as_deref(), Some(""));
        // Not an identity field, so not this operation's to change.
        assert_eq!(plan.update.enabled, None);
        assert_eq!(plan.update.username, None);
    }

    #[test]
    fn a_move_to_another_satker_cuts_the_sessions() {
        let mut account = user("budi.s", Some(NIP));
        account.satker_code = "0100000".to_string();
        let plan = sync_plan(&account, NIP, identity(), None);
        assert!(plan.cuts_sessions);
        assert_eq!(plan.update.satker_code.as_deref(), Some("0300010"));
    }

    /// An account handed to another employee keeps nothing of the first one: a
    /// password reset must not go to the address of the person who had it before.
    #[test]
    fn a_change_of_employee_leaves_nothing_of_the_first_one() {
        let mut account = user("budi.s", Some("199999999999999999"));
        account.jabatan = Some("Arsiparis".to_string());
        account.phone_number = Some("0811".to_string());
        let plan = sync_plan(&account, NIP, identity(), None);
        assert!(plan.cuts_sessions);
        assert_eq!(plan.update.email.as_deref(), Some(EMAIL));
        assert_eq!(plan.update.jabatan.as_deref(), Some(""));
        assert_eq!(plan.update.phone_number.as_deref(), Some(""));
    }

    /// Linking an account that had no NIP is not a change of employee: its address
    /// is its owner's.
    #[test]
    fn linking_an_account_without_a_nip_keeps_its_address() {
        let plan = sync_plan(&user("budi.s", None), NIP, identity(), None);
        assert!(plan.cuts_sessions);
        assert_eq!(plan.update.email, None);
        assert_eq!(plan.update.nip.as_deref(), Some(NIP));
    }
}
