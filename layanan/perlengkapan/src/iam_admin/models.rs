//! JSON shapes of the IAM admin routes, and their gRPC counterparts.
//!
//! The field names are the ones the portal already read from authenc's REST
//! console, so an account looks the same whether it comes from here (just
//! created) or from authenc's list.

use serde::{Deserialize, Serialize};

use crate::shared::grpc::clients::authenc::v1::{
    CreateAccountRequest, IamAccount, LookupPegawaiResponse,
};

/// `POST /iam/pegawai/lookup`. The NIP travels in the body, not the URL: every
/// proxy on the way logs request lines, and an employee number is personal data.
#[derive(Deserialize)]
pub struct LookupPegawaiRequest {
    pub nip: String,
}

/// `POST /iam/users`. Deliberately not `Debug`: it carries the first password.
#[derive(Deserialize)]
pub struct CreateIamUserRequest {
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

impl From<CreateIamUserRequest> for CreateAccountRequest {
    fn from(r: CreateIamUserRequest) -> Self {
        Self {
            username: r.username,
            email: r.email,
            password: r.password,
            first_name: r.first_name,
            last_name: r.last_name,
            enabled: r.enabled,
            nip: r.nip,
            nama: r.nama,
            jabatan: r.jabatan,
            satker_code: r.satker_code,
        }
    }
}

/// An account, as authenc's user list shows it. Times are RFC 3339 (UTC).
#[derive(Debug, Serialize)]
pub struct IamUser {
    pub id: String,
    pub username: String,
    pub email: String,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub enabled: bool,
    pub email_verified: bool,
    pub mfa_enabled: bool,
    pub nip: Option<String>,
    pub nama: Option<String>,
    pub jabatan: Option<String>,
    pub satker_code: String,
    pub require_password_change: bool,
    pub roles: Vec<String>,
    pub last_login_at: Option<String>,
    pub realm_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<IamAccount> for IamUser {
    fn from(a: IamAccount) -> Self {
        Self {
            id: a.id,
            username: a.username,
            email: a.email,
            first_name: a.first_name,
            last_name: a.last_name,
            enabled: a.enabled,
            email_verified: a.email_verified,
            mfa_enabled: a.mfa_enabled,
            nip: a.nip,
            nama: a.nama,
            jabatan: a.jabatan,
            satker_code: a.satker_code,
            require_password_change: a.require_password_change,
            roles: a.roles,
            last_login_at: a.last_login_at,
            realm_id: a.realm_id,
            created_at: a.created_at,
            updated_at: a.updated_at,
        }
    }
}

/// One MySIMKARI employee and whether the NIP already has an account. What each
/// field means is written once, in `authenc.proto` (`LookupPegawaiResponse`).
#[derive(Debug, Serialize)]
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
    pub foto: Option<String>,
    pub status: String,
    pub sudah_terdaftar: bool,
    pub username_taken: bool,
    pub nip_account_count: u32,
    pub user_id: Option<String>,
    pub username_owner_id: Option<String>,
}

impl From<LookupPegawaiResponse> for PegawaiLookup {
    fn from(p: LookupPegawaiResponse) -> Self {
        Self {
            nip: p.nip,
            nama: p.nama,
            jabatan: p.jabatan,
            pangkat: p.pangkat,
            golongan: p.golongan,
            satker_code: p.satker_code,
            nama_satker: p.nama_satker,
            email: p.email,
            telepon: p.telepon,
            foto: p.foto,
            status: p.status,
            sudah_terdaftar: p.sudah_terdaftar,
            username_taken: p.username_taken,
            nip_account_count: p.nip_account_count,
            user_id: p.user_id,
            username_owner_id: p.username_owner_id,
        }
    }
}
