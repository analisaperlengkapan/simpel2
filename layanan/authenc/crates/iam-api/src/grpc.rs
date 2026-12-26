//! gRPC `IamAdminService`: IAM operations a domain backend performs for a
//! signed-in administrator (#1214).
//!
//! The calling service proves itself with mTLS. That is not enough to create an
//! account: the administrator must be proven too, so every method starts with
//! [`IamAdminGrpc::admin`], which verifies the person's own access token with
//! the same [`authorize_admin_token`] the REST console uses. A new method that
//! skips it has no [`AdminUser`] to pass on, and does not compile.

use std::sync::Arc;

use axum::http::StatusCode;
use tonic::{Request, Response, Status};

use crate::audit_trail::record_refusal;
use crate::error::http_status;
use crate::middleware::admin_auth::{AdminRefusal, AdminUser, ClientAddr, authorize_admin_token};
use crate::provisioning::{self, PegawaiLookup, ProvisioningError};
use crate::state::IamApiState;
use authenc_grpc::proto::authenc::v1::{
    CreateAccountRequest, CreateAccountResponse, IamAccount, LookupPegawaiRequest,
    LookupPegawaiResponse, SyncAccountRequest, SyncAccountResponse,
    iam_admin_service_server::{IamAdminService, IamAdminServiceServer},
};
use authenc_types::{AuthencError, User};
use lib_backend::grpc::caller;

const LOOKUP_PEGAWAI: &str = "/authenc.v1.IamAdminService/LookupPegawai";
const CREATE_ACCOUNT: &str = "/authenc.v1.IamAdminService/CreateAccount";
const SYNC_ACCOUNT: &str = "/authenc.v1.IamAdminService/SyncAccount";

/// Implementation of `authenc.v1.IamAdminService`.
pub struct IamAdminGrpc {
    state: Arc<IamApiState>,
}

impl IamAdminGrpc {
    /// The service as routes, for `GrpcServerBuilder::with_routes`.
    pub fn routes(state: Arc<IamApiState>) -> tonic::service::Routes {
        tonic::service::Routes::new(IamAdminServiceServer::new(Self { state }))
    }

    /// The administrator behind the call, or the refusal to answer with.
    async fn admin<T>(
        &self,
        request: &Request<T>,
        method: &'static str,
    ) -> Result<(AdminUser, ClientAddr), Status> {
        let addr = ClientAddr(caller::client_ip(request.metadata()));
        let token = caller::bearer_token(request.metadata())
            .ok_or_else(|| Status::unauthenticated("Token akses administrator tidak ada."))?;
        match authorize_admin_token(&self.state, token).await {
            Ok(admin) => Ok((admin, addr)),
            Err(refusal) => {
                if refusal.status == StatusCode::FORBIDDEN
                    && let Some(actor) = refusal.actor
                {
                    let code = refusal.status.as_u16();
                    record_refusal(&self.state, actor, addr, method, code).await;
                }
                Err(refusal_to_status(refusal))
            }
        }
    }
}

#[tonic::async_trait]
impl IamAdminService for IamAdminGrpc {
    async fn lookup_pegawai(
        &self,
        request: Request<LookupPegawaiRequest>,
    ) -> Result<Response<LookupPegawaiResponse>, Status> {
        let (admin, addr) = self.admin(&request, LOOKUP_PEGAWAI).await?;
        let nip = request.into_inner().nip;
        let found = provisioning::lookup_pegawai(&self.state, &admin, addr, &nip)
            .await
            .map_err(to_status)?;
        Ok(Response::new(lookup_message(found)))
    }

    async fn create_account(
        &self,
        request: Request<CreateAccountRequest>,
    ) -> Result<Response<CreateAccountResponse>, Status> {
        let (admin, addr) = self.admin(&request, CREATE_ACCOUNT).await?;
        let req = request.into_inner();
        let state = self.state.clone();
        let user = finish(async move {
            provisioning::create_account(&state, &admin, addr, &req.nip, req.password).await
        })
        .await?;
        Ok(Response::new(CreateAccountResponse {
            account: Some(account_message(user)),
        }))
    }

    async fn sync_account(
        &self,
        request: Request<SyncAccountRequest>,
    ) -> Result<Response<SyncAccountResponse>, Status> {
        let (admin, addr) = self.admin(&request, SYNC_ACCOUNT).await?;
        let req = request.into_inner();
        let user_id = uuid::Uuid::parse_str(&req.user_id)
            .map_err(|_| Status::invalid_argument("ID pengguna tidak sah."))?;
        let state = self.state.clone();
        let user = finish(async move {
            provisioning::sync_account(&state, &admin, addr, user_id, req.nip.as_deref()).await
        })
        .await?;
        Ok(Response::new(SyncAccountResponse {
            account: Some(account_message(user)),
        }))
    }
}

/// Run a change to its end whatever becomes of the call. Tonic drops the method's
/// future when the caller hangs up or its deadline passes, and between saving the
/// account and writing the audit row that would leave a change nobody is on record
/// for.
async fn finish(
    change: impl Future<Output = Result<User, ProvisioningError>> + Send + 'static,
) -> Result<User, Status> {
    tokio::spawn(change)
        .await
        .map_err(|e| {
            tracing::error!("account change task died: {e}");
            Status::internal("Kesalahan internal layanan identitas.")
        })?
        .map_err(to_status)
}

fn lookup_message(p: PegawaiLookup) -> LookupPegawaiResponse {
    LookupPegawaiResponse {
        nip: p.nip,
        nama: p.nama,
        jabatan: p.jabatan,
        pangkat: p.pangkat,
        golongan: p.golongan,
        satker_code: p.satker_code,
        nama_satker: p.nama_satker,
        email: p.email,
        email_from_roster: p.email_from_roster,
        telepon: p.telepon,
        foto: p.foto,
        status: p.status,
        sudah_terdaftar: p.sudah_terdaftar,
        username_taken: p.username_taken,
        nip_account_count: p.nip_account_count,
        user_id: p.user_id.map(|id| id.to_string()),
        username_owner_id: p.username_owner_id.map(|id| id.to_string()),
    }
}

/// Never copies a credential: `User` holds the password hash, the message has no
/// field for it.
fn account_message(user: User) -> IamAccount {
    let time =
        |t: chrono::DateTime<chrono::Utc>| t.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true);
    IamAccount {
        id: user.id.to_string(),
        username: user.username,
        email: user.email,
        first_name: user.first_name,
        last_name: user.last_name,
        enabled: user.enabled,
        email_verified: user.email_verified,
        mfa_enabled: user.mfa_enabled,
        nip: user.nip,
        nama: user.nama,
        jabatan: user.jabatan,
        satker_code: user.satker_code,
        require_password_change: user.require_password_change,
        roles: user.roles.into_iter().map(|r| r.name).collect(),
        last_login_at: user.last_login_at.map(time),
        realm_id: user.realm_id.map(|id| id.to_string()),
        created_at: time(user.created_at),
        updated_at: time(user.updated_at),
    }
}

fn refusal_to_status(refusal: AdminRefusal) -> Status {
    Status::new(code_of(refusal.status), refusal.message)
}

/// The gRPC code that says the same as an HTTP status, so the calling backend
/// can answer the browser with the status the REST console would have given.
fn code_of(status: StatusCode) -> tonic::Code {
    use tonic::Code;
    match status {
        StatusCode::BAD_REQUEST => Code::InvalidArgument,
        StatusCode::UNAUTHORIZED => Code::Unauthenticated,
        StatusCode::FORBIDDEN => Code::PermissionDenied,
        StatusCode::NOT_FOUND => Code::NotFound,
        StatusCode::CONFLICT => Code::AlreadyExists,
        StatusCode::TOO_MANY_REQUESTS => Code::ResourceExhausted,
        StatusCode::NOT_IMPLEMENTED => Code::Unimplemented,
        StatusCode::SERVICE_UNAVAILABLE => Code::Unavailable,
        _ => Code::Internal,
    }
}

/// The message ends up on the administrator's screen: the sentence written for
/// a person, without the English category prefix of `AuthencError`'s `Display`,
/// and never the cause of an internal failure (that goes to the log).
fn to_status(error: ProvisioningError) -> Status {
    let error = match error {
        ProvisioningError::RosterUnavailable(cause) => {
            tracing::error!("MySIMKARI roster could not be read: {cause}");
            return Status::unavailable(
                "Data pegawai MySIMKARI sedang tidak dapat dibaca. Coba lagi beberapa saat lagi.",
            );
        }
        ProvisioningError::Identity(error) => error,
    };
    let code = code_of(http_status(&error));
    if code == tonic::Code::Internal {
        tracing::error!("IAM admin operation failed: {error}");
        return Status::internal("Kesalahan internal layanan identitas.");
    }
    let message = match error {
        AuthencError::UsernameAlreadyExists(username) => {
            format!("Nama pengguna {username} sudah dipakai akun lain.")
        }
        AuthencError::EmailAlreadyExists(email) => {
            format!("Email {email} sudah dipakai akun lain.")
        }
        AuthencError::ValidationError(m)
        | AuthencError::Conflict(m)
        | AuthencError::NotFound(m) => m,
        other => other.to_string(),
    };
    Status::new(code, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tonic::Code;

    #[test]
    fn a_refusal_keeps_its_meaning_across_the_wire() {
        for (http, grpc) in [
            (StatusCode::UNAUTHORIZED, Code::Unauthenticated),
            (StatusCode::FORBIDDEN, Code::PermissionDenied),
            (StatusCode::SERVICE_UNAVAILABLE, Code::Unavailable),
        ] {
            let status = refusal_to_status(AdminRefusal {
                status: http,
                message: "alasan".to_string(),
                actor: None,
            });
            assert_eq!(status.code(), grpc);
            assert_eq!(status.message(), "alasan");
        }
    }

    #[test]
    fn what_the_admin_did_wrong_is_said_without_a_category_prefix() {
        let status = to_status(AuthencError::conflict("NIP ini sudah memiliki akun.").into());
        assert_eq!(status.code(), Code::AlreadyExists);
        assert_eq!(status.message(), "NIP ini sudah memiliki akun.");

        let status = to_status(AuthencError::validation("NIP wajib diisi.").into());
        assert_eq!(status.code(), Code::InvalidArgument);
        assert_eq!(status.message(), "NIP wajib diisi.");

        let status = to_status(AuthencError::not_found("NIP 1 tidak ditemukan.").into());
        assert_eq!(status.code(), Code::NotFound);
        assert_eq!(status.message(), "NIP 1 tidak ditemukan.");

        let status = to_status(AuthencError::UsernameAlreadyExists("budi".into()).into());
        assert_eq!(status.code(), Code::AlreadyExists);
        assert_eq!(
            status.message(),
            "Nama pengguna budi sudah dipakai akun lain."
        );
    }

    #[test]
    fn an_internal_cause_never_leaves_the_service() {
        let status = to_status(
            AuthencError::database("42P01: relation \"authenc.users\" does not exist").into(),
        );
        assert_eq!(status.code(), Code::Internal);
        assert!(!status.message().contains("authenc.users"));

        let status = to_status(ProvisioningError::RosterUnavailable(
            "tcp connect error: 10.1.2.3:50052".to_string(),
        ));
        assert_eq!(status.code(), Code::Unavailable);
        assert!(!status.message().contains("10.1.2.3"));
    }

    #[test]
    fn an_account_message_carries_the_identity_and_no_credential() {
        let mut user = User::new(
            "budi".to_string(),
            "budi@kejaksaan.go.id".to_string(),
            "0300010".to_string(),
            Some("$argon2id$rahasia".to_string()),
            None,
        );
        user.nip = Some("200000000000000009".to_string());
        let id = user.id.to_string();
        let message = account_message(user);
        assert_eq!(message.id, id);
        assert_eq!(message.nip.as_deref(), Some("200000000000000009"));
        assert_eq!(message.satker_code, "0300010");
        assert!(message.created_at.ends_with('Z'), "{}", message.created_at);
        assert!(!format!("{message:?}").contains("argon2id"));
    }
}
