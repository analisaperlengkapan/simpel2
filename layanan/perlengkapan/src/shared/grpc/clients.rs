use anyhow::Result;
use std::collections::HashMap;
use std::future::Future;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;
use tonic::transport::Channel;

use crate::shared::resilience::{
    CircuitBreaker, CircuitBreakerConfig, CircuitState, ResiliencePolicy, guarded,
};

pub mod secreton {
    pub mod v1 {
        tonic::include_proto!("secreton.v1");
    }
}

pub mod authenc {
    pub mod v1 {
        tonic::include_proto!("authenc.v1");
    }
}

pub mod common {
    pub mod v1 {
        tonic::include_proto!("common.v1");
    }
}

pub mod integrasi {
    pub mod v1 {
        tonic::include_proto!("integrasi.v1");
    }
}

use secreton::v1::secreton_service_client::SecretonServiceClient;
use secreton::v1::{GenerateDatabaseCredentialsRequest, GetSecretRequest, RenewLeaseRequest};

use authenc::v1::authenc_service_client::AuthencServiceClient;
use authenc::v1::iam_admin_service_client::IamAdminServiceClient;
use authenc::v1::{
    CreateAccountRequest, IamAccount, ListRolesRequest, LookupPegawaiRequest,
    LookupPegawaiResponse, SyncAccountRequest, ValidateTokenRequest,
};

use integrasi::v1::{
    DataSource, GetLastSyncTimestampsRequest, GetMonsaktiPersediaanRequest,
    GetMysimkariPegawaiRequest, GetMysimkariSatkerRequest, GetSimanAssetsRequest,
    GetSyncStatusRequest, HealthCheckRequest, Pagination, SimanAssetCategory,
    integrasi_service_client::IntegrasiServiceClient,
};

#[derive(Clone)]
pub struct SecretonClient {
    client: SecretonServiceClient<Channel>,
}

impl SecretonClient {
    pub async fn connect(addr: String) -> Result<Self> {
        let channel = lib_backend::grpc::client::endpoint_from_env(&addr)?
            .connect()
            .await?;
        let client = SecretonServiceClient::new(channel);
        Ok(Self { client })
    }

    pub async fn get_secret(&self, path: &str) -> Result<HashMap<String, String>> {
        let mut client = self.client.clone();
        let request = tonic::Request::new(GetSecretRequest {
            path: path.to_string(),
            version: None,
        });

        let response = client.get_secret(request).await?;
        Ok(response.into_inner().data)
    }

    /// Generate short-lived dynamic database credentials for `role_name` from
    /// Secreton's database secrets engine (Vault-style lease). The returned
    /// `connection_url` is used to build the pool; the `lease_id` must be kept
    /// alive via [`Self::renew_lease`] (see the renewal task in `main.rs`).
    pub async fn generate_database_credentials(
        &self,
        role_name: &str,
        ttl_seconds: Option<u32>,
    ) -> Result<DynamicDbCredentials> {
        let mut client = self.client.clone();
        let request = tonic::Request::new(GenerateDatabaseCredentialsRequest {
            role_name: role_name.to_string(),
            ttl_seconds,
        });

        let resp = client
            .generate_database_credentials(request)
            .await?
            .into_inner();

        let creds = resp
            .credentials
            .ok_or_else(|| anyhow::anyhow!("Secreton returned no database credentials"))?;
        let connection_url = creds.connection_url.ok_or_else(|| {
            anyhow::anyhow!("Secreton database credentials missing connection_url")
        })?;

        Ok(DynamicDbCredentials {
            connection_url,
            lease_id: resp.lease_id,
            lease_duration: resp.lease_duration,
            renewable: resp.renewable,
        })
    }

    /// Renew a lease (e.g. the dynamic DB credentials lease) so the underlying
    /// Postgres role stays valid and the existing pool keeps working without a
    /// credential change. `increment` requests a new TTL in seconds.
    pub async fn renew_lease(
        &self,
        lease_id: &str,
        increment: Option<i64>,
    ) -> Result<LeaseRenewal> {
        let mut client = self.client.clone();
        let request = tonic::Request::new(RenewLeaseRequest {
            lease_id: lease_id.to_string(),
            increment,
        });

        let resp = client.renew_lease(request).await?.into_inner();
        Ok(LeaseRenewal {
            lease_duration: resp.lease_duration,
            renewable: resp.renewable,
            renew_count: resp.renew_count,
            max_renewals: resp.max_renewals,
        })
    }
}

/// Dynamic database credentials issued by Secreton with an attached lease.
#[derive(Clone, Debug)]
pub struct DynamicDbCredentials {
    /// Full DSN to build the connection pool from.
    pub connection_url: String,
    /// Lease handle for renewal/revocation.
    pub lease_id: String,
    /// Lease validity in seconds.
    pub lease_duration: i64,
    /// Whether the lease can be renewed (vs. requiring re-issue/restart).
    pub renewable: bool,
}

/// Result of a [`SecretonClient::renew_lease`] call.
#[derive(Clone, Debug)]
pub struct LeaseRenewal {
    pub lease_duration: i64,
    pub renewable: bool,
    pub renew_count: u32,
    pub max_renewals: Option<u32>,
}

/// The signed-in person an authenc call is made for: their own access token and
/// the address they came from. Not `Debug`, so the token cannot be logged.
pub struct OnBehalfOf {
    token: String,
    client_ip: Option<IpAddr>,
}

impl OnBehalfOf {
    pub fn new(token: String, client_ip: Option<IpAddr>) -> Self {
        Self { token, client_ip }
    }

    fn request<T>(&self, message: T) -> Result<tonic::Request<T>, tonic::Status> {
        let mut request = tonic::Request::new(message);
        lib_backend::grpc::caller::set_caller(request.metadata_mut(), &self.token, self.client_ip)
            .map_err(|_| tonic::Status::unauthenticated("Token akses tidak sah."))?;
        // So authenc stops working on it, too, once nobody waits any more.
        request.set_timeout(IAM_ADMIN_DEADLINE);
        Ok(request)
    }
}

/// How long an IAM admin call may take in all. A lookup reads the MySIMKARI
/// read-model through a third service; the browser's proxy gives up at 60 s.
const IAM_ADMIN_DEADLINE: Duration = Duration::from_secs(30);

/// Bound the whole call, connecting included: the gRPC timeout only starts once
/// there is a connection to send the request on.
async fn within_deadline<T>(
    call: impl Future<Output = Result<tonic::Response<T>, tonic::Status>>,
) -> Result<T, tonic::Status> {
    match tokio::time::timeout(IAM_ADMIN_DEADLINE, call).await {
        Ok(answer) => answer.map(tonic::Response::into_inner),
        Err(_) => Err(tonic::Status::deadline_exceeded("authenc did not answer")),
    }
}

#[derive(Clone)]
pub struct AuthencClient {
    client: Option<AuthencServiceClient<Channel>>,
    /// IAM administration on behalf of a person; same channel, `None` together
    /// with `client`.
    iam_admin: Option<IamAdminServiceClient<Channel>>,
}

impl AuthencClient {
    /// Connect lazily.
    ///
    /// The eager `AuthencServiceClient::connect` this replaced resolved the
    /// upstream ONCE at boot. Losing that race — authenc not yet listening
    /// while perlengkapan burned its five retries — left `client: None`
    /// permanently, and `None` is the accept-all dev dummy below. That is not
    /// a hypothetical: staging ran 69 days that way, authenticating every
    /// bearer token as `admin`, because the failure is silent and `401 without
    /// a token` keeps working the whole time.
    ///
    /// `connect_lazy` never fails at startup and reconnects transparently, so
    /// a slow upstream produces a failed *call* (surfaced as 401) instead of a
    /// permanently degraded *client*.
    pub fn connect_lazy(addr: String) -> Result<Self> {
        let channel = lib_backend::grpc::client::endpoint_from_env(&addr)?.connect_lazy();
        Ok(Self {
            client: Some(AuthencServiceClient::new(channel.clone())),
            iam_admin: Some(IamAdminServiceClient::new(channel)),
        })
    }

    /// Create a dummy/mock client for development without Authenc
    pub fn dummy() -> Self {
        Self {
            client: None,
            iam_admin: None,
        }
    }

    /// The IAM admin client. The dummy has none and says so: unlike
    /// [`Self::validate_token`] there is no harmless pretend answer to "create
    /// this account".
    fn iam_admin(&self) -> Result<IamAdminServiceClient<Channel>, tonic::Status> {
        self.iam_admin
            .clone()
            .ok_or_else(|| tonic::Status::unavailable("authenc is not configured"))
    }

    /// One MySIMKARI employee by exact NIP, for an administrator.
    pub async fn lookup_pegawai(
        &self,
        admin: &OnBehalfOf,
        nip: String,
    ) -> Result<LookupPegawaiResponse, tonic::Status> {
        let mut client = self.iam_admin()?;
        let request = admin.request(LookupPegawaiRequest { nip })?;
        within_deadline(client.lookup_pegawai(request)).await
    }

    /// Create an account, for an administrator. Never retried: a lost answer does
    /// not mean the account was not created.
    pub async fn create_account(
        &self,
        admin: &OnBehalfOf,
        account: CreateAccountRequest,
    ) -> Result<IamAccount, tonic::Status> {
        let mut client = self.iam_admin()?;
        let request = admin.request(account)?;
        within_deadline(client.create_account(request))
            .await?
            .account
            .ok_or_else(|| tonic::Status::internal("CreateAccount answered without an account"))
    }

    /// Copy an employee's MySIMKARI data into an account, for an administrator.
    pub async fn sync_account(
        &self,
        admin: &OnBehalfOf,
        user_id: uuid::Uuid,
        nip: Option<String>,
    ) -> Result<IamAccount, tonic::Status> {
        let mut client = self.iam_admin()?;
        let request = admin.request(SyncAccountRequest {
            user_id: user_id.to_string(),
            nip,
        })?;
        within_deadline(client.sync_account(request))
            .await?
            .account
            .ok_or_else(|| tonic::Status::internal("SyncAccount answered without an account"))
    }

    /// Probe authenc reachability without minting a bogus token.
    ///
    /// The health check used to call `validate_token("health_check_token")`.
    /// That string is not a JWT, so authenc rejected it and logged
    /// `Token validation failed: Invalid token: Invalid JWT format` on every
    /// probe. With startup + liveness + readiness all polling this service,
    /// that produced a permanent stream of authentication errors in authenc's
    /// log which buried the real ones. `HealthCheck` is the purpose-built RPC
    /// and logs at `debug`.
    ///
    /// Returns `Err` only when authenc could not be reached at all — the
    /// distinction the caller needs and could not previously make.
    pub async fn health_check(&self) -> Result<()> {
        let Some(ref client) = self.client else {
            // Dev/dummy client: there is no upstream, so there is nothing that
            // can be unreachable. Matches `validate_token`'s dev behaviour.
            return Ok(());
        };
        let mut client = client.clone();
        let request = tonic::Request::new(common::v1::HealthCheckRequest {
            service: "authenc".to_string(),
        });
        client.health_check(request).await?;
        Ok(())
    }

    /// Role names from authenc's canonical IAM catalogue.
    ///
    /// The Otorisasi matrix uses this to offer a role that exists in IAM but
    /// has no stored override yet. A dummy/dev client has no upstream, so it
    /// returns an empty list and the compiled `ROLE_CATALOG` remains the
    /// only source.
    pub async fn list_roles(&self) -> Result<Vec<String>> {
        let Some(ref client) = self.client else {
            return Ok(Vec::new());
        };
        let mut client = client.clone();
        let request = tonic::Request::new(ListRolesRequest { user_id: None });
        let response = client.list_roles(request).await?;
        Ok(response
            .into_inner()
            .roles
            .into_iter()
            .map(|role| role.name)
            .collect())
    }

    pub async fn validate_token(&self, token: &str) -> Result<authenc::v1::ValidateTokenResponse> {
        if let Some(ref client) = self.client {
            let mut client = client.clone();
            let request = tonic::Request::new(ValidateTokenRequest {
                token: token.to_string(),
                required_scopes: vec![],
            });
            let response = client.validate_token(request).await?;
            Ok(response.into_inner())
        } else {
            // In dev mode without Authenc, accept all tokens
            tracing::warn!("Authenc not connected - accepting token in dev mode");

            let mut user_id = Some("00000000-0000-0000-0000-000000000001".to_string());
            let mut role = "admin".to_string();
            let mut satker_code = None;
            let mut nip = None;

            // `mock::<role>[,<role>...]::<user_id>::<satker_code>[::<nip>]`
            //
            // The trailing NIP is optional and dev-only. Without it every
            // NIP-gated endpoint (the personal-ukuran pair, which resolves the
            // employee from this claim rather than from a body field) returns
            // 400 and cannot be covered below the e2e layer at all. Roles are
            // comma-separated so a fixture can hold two at once (the seeded
            // administrator holds both validator roles, and that is exactly the
            // account a stale-dialog race needs).
            if token.starts_with("mock::") {
                let parts: Vec<&str> = token.split("::").collect();
                if parts.len() >= 4 {
                    role = parts[1].to_string();
                    user_id = Some(parts[2].to_string());
                    satker_code = Some(parts[3].to_string());
                }
                if let Some(v) = parts.get(4) {
                    nip = Some((*v).to_string());
                }
            }

            Ok(authenc::v1::ValidateTokenResponse {
                valid: true,
                user_id,
                scopes: vec![],
                expires_at: None,
                error: None,
                username: None,
                name: None,
                nip,
                jabatan: None,
                satker_code,
                realm_roles: role
                    .split(',')
                    .map(str::trim)
                    .filter(|r| !r.is_empty())
                    .map(str::to_string)
                    .collect(),
                require_password_change: None,
                mfa_setup_required: None,
            })
        }
    }
}

/// Circuit breaker per sumber data eksternal — gagal independen, sehingga
/// down-nya MySIMKARI tidak ikut membuka sirkuit SIMAN/MonSAKTI.
#[derive(Debug)]
struct IntegrasiBreakers {
    mysimkari: CircuitBreaker,
    siman: CircuitBreaker,
    monsakti: CircuitBreaker,
}

impl IntegrasiBreakers {
    fn new() -> Self {
        let cfg = CircuitBreakerConfig::default();
        Self {
            mysimkari: CircuitBreaker::new("mysimkari", cfg.clone()),
            siman: CircuitBreaker::new("siman", cfg.clone()),
            monsakti: CircuitBreaker::new("monsakti", cfg),
        }
    }
}

/// gRPC Client for layanan-integrasi
/// Provides access to MonSAKTI, MySIMKARI, and SIMAN data.
///
/// Setiap panggilan data dibungkus circuit breaker + retry + timeout
/// (Fase 2.2) agar downtime sumber eksternal tidak menggantungkan request.
#[derive(Clone)]
pub struct IntegrasiClient {
    client: IntegrasiServiceClient<Channel>,
    breakers: Arc<IntegrasiBreakers>,
    policy: ResiliencePolicy,
}

impl IntegrasiClient {
    /// Build the integrasi client WITHOUT dialling.
    ///
    /// The previous eager `connect()` tried three times in ~7 s at boot and, when
    /// integrasi was not answering yet, left the pod with NO client for the rest of
    /// its life ("MySIMKARI rekap will be disabled"). rc40 hit exactly that on
    /// staging: a rolling upgrade restarts integrasi and perlengkapan together, one
    /// replica gave up and kept serving without MySIMKARI/SIMAN while its sibling
    /// had them, so the answer depended on which pod the request landed on, and
    /// nothing ever restored it short of deleting the pod.
    ///
    /// `connect_lazy` never fails on a slow upstream and reconnects transparently: an
    /// unreachable integrasi becomes a failed *call* (which the circuit breakers and
    /// the "unknown freshness" paths already handle) instead of a permanently
    /// degraded *client*. Same pattern as [`AuthencClient::connect_lazy`]. An invalid URL or unreadable mTLS material still fails here,
    /// at startup, where it should.
    pub fn connect_lazy(addr: String) -> Result<Self> {
        let channel = lib_backend::grpc::client::endpoint_from_env(&addr)?.connect_lazy();
        let client = IntegrasiServiceClient::new(channel);
        Ok(Self {
            client,
            breakers: Arc::new(IntegrasiBreakers::new()),
            policy: ResiliencePolicy::default(),
        })
    }

    /// Snapshot status sirkuit per sumber (untuk health endpoint / banner UI).
    pub fn circuit_states(&self) -> Vec<(&'static str, CircuitState)> {
        vec![
            ("mysimkari", self.breakers.mysimkari.state()),
            ("siman", self.breakers.siman.state()),
            ("monsakti", self.breakers.monsakti.state()),
        ]
    }

    /// Health check
    pub async fn health_check(&self) -> Result<integrasi::v1::HealthCheckResponse> {
        let mut client = self.client.clone();
        let request = tonic::Request::new(HealthCheckRequest {});
        let response = client.health_check(request).await?;
        Ok(response.into_inner())
    }

    /// Get sync status for a data source
    pub async fn get_sync_status(
        &self,
        source: DataSource,
    ) -> Result<integrasi::v1::GetSyncStatusResponse> {
        let mut client = self.client.clone();
        let request = tonic::Request::new(GetSyncStatusRequest {
            source: source.into(),
        });
        let response = client.get_sync_status(request).await?;
        Ok(response.into_inner())
    }

    /// Get last sync timestamps for all sources
    pub async fn get_last_sync_timestamps(
        &self,
    ) -> Result<integrasi::v1::GetLastSyncTimestampsResponse> {
        let mut client = self.client.clone();
        let request = tonic::Request::new(GetLastSyncTimestampsRequest {});
        let response = client.get_last_sync_timestamps(request).await?;
        Ok(response.into_inner())
    }

    /// Get MonSAKTI persediaan (inventory) data
    pub async fn get_monsakti_persediaan(
        &self,
        kode_kl: &str,
        kode_satker: &str,
        page: i32,
        per_page: i32,
    ) -> Result<integrasi::v1::GetMonsaktiPersediaanResponse> {
        guarded(&self.breakers.monsakti, &self.policy, || {
            let mut client = self.client.clone();
            let request = GetMonsaktiPersediaanRequest {
                kode_kl: kode_kl.to_string(),
                kode_satker: kode_satker.to_string(),
                pagination: Some(Pagination {
                    page,
                    per_page,
                    sort_by: String::new(),
                    ascending: true,
                }),
            };
            async move {
                client
                    .get_monsakti_persediaan(tonic::Request::new(request))
                    .await
                    .map(|r| r.into_inner())
            }
        })
        .await
        .map_err(|e| anyhow::anyhow!(e.to_string()))
    }

    /// Get MySIMKARI satker (work units) data
    pub async fn get_mysimkari_satker(
        &self,
        kode_satker: Option<&str>,
        page: i32,
        per_page: i32,
    ) -> Result<integrasi::v1::GetMysimkariSatkerResponse> {
        guarded(&self.breakers.mysimkari, &self.policy, || {
            let mut client = self.client.clone();
            let request = GetMysimkariSatkerRequest {
                kode_satker: kode_satker.unwrap_or("").to_string(),
                pagination: Some(Pagination {
                    page,
                    per_page,
                    sort_by: String::new(),
                    ascending: true,
                }),
            };
            async move {
                client
                    .get_mysimkari_satker(tonic::Request::new(request))
                    .await
                    .map(|r| r.into_inner())
            }
        })
        .await
        .map_err(|e| anyhow::anyhow!(e.to_string()))
    }

    /// Get MySIMKARI pegawai (employees) data
    pub async fn get_mysimkari_pegawai(
        &self,
        kode_satker: &str,
        page: i32,
        per_page: i32,
    ) -> Result<integrasi::v1::GetMysimkariPegawaiResponse> {
        guarded(&self.breakers.mysimkari, &self.policy, || {
            let mut client = self.client.clone();
            let request = GetMysimkariPegawaiRequest {
                kode_satker: kode_satker.to_string(),
                nama_filter: String::new(),
                nip_filter: String::new(),
                pagination: Some(Pagination {
                    page,
                    per_page,
                    sort_by: String::new(),
                    ascending: true,
                }),
            };
            async move {
                client
                    .get_mysimkari_pegawai(tonic::Request::new(request))
                    .await
                    .map(|r| r.into_inner())
            }
        })
        .await
        .map_err(|e| anyhow::anyhow!(e.to_string()))
    }

    /// Fetch one employee's photo bytes.
    ///
    /// perlengkapan cannot fetch this itself: `layanan-integrasi-egress` is
    /// the only NetworkPolicy opening `0.0.0.0/0:443`, and the SK izin PDF is
    /// rendered server-side, so there is no browser to hand a URL to.
    ///
    /// `Ok(None)` means the employee has no photo on record — an ordinary
    /// answer. A transport or media-host failure is an `Err`, and the SK falls
    /// back to its placeholder box rather than failing the whole download.
    pub async fn get_pegawai_foto(&self, nip: &str) -> Result<Option<(Vec<u8>, String)>> {
        let nip = nip.to_string();
        let response = guarded(&self.breakers.mysimkari, &self.policy, || {
            let mut client = self.client.clone();
            let request = integrasi::v1::GetPegawaiFotoRequest { nip: nip.clone() };
            async move {
                client
                    .get_pegawai_foto(tonic::Request::new(request))
                    .await
                    .map(|r| r.into_inner())
            }
        })
        .await
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;

        // `found` is the authority, not `data.is_empty()`: a zero-byte body
        // that somehow arrived with `found: true` is a broken photo, and
        // treating it as "no photo" would hide that.
        Ok(response
            .found
            .then_some((response.data, response.content_type)))
    }

    /// Get SIMAN assets by category
    pub async fn get_siman_assets(
        &self,
        category: SimanAssetCategory,
        kode_satker: Option<&str>,
        page: i32,
        per_page: i32,
    ) -> Result<integrasi::v1::GetSimanAssetsResponse> {
        guarded(&self.breakers.siman, &self.policy, || {
            let mut client = self.client.clone();
            let request = GetSimanAssetsRequest {
                category: category.into(),
                kode_satker: kode_satker.unwrap_or("").to_string(),
                pagination: Some(Pagination {
                    page,
                    per_page,
                    sort_by: String::new(),
                    ascending: true,
                }),
            };
            async move {
                client
                    .get_siman_assets(tonic::Request::new(request))
                    .await
                    .map(|r| r.into_inner())
            }
        })
        .await
        .map_err(|e| anyhow::anyhow!(e.to_string()))
    }

    /// Get SIMAN tanah (land) assets
    pub async fn get_siman_tanah(
        &self,
        kode_satker: Option<&str>,
        page: i32,
        per_page: i32,
    ) -> Result<integrasi::v1::GetSimanAssetsResponse> {
        self.get_siman_assets(SimanAssetCategory::Tanah, kode_satker, page, per_page)
            .await
    }

    /// Get SIMAN gedung bangunan (buildings) assets
    pub async fn get_siman_gedung_bangunan(
        &self,
        kode_satker: Option<&str>,
        page: i32,
        per_page: i32,
    ) -> Result<integrasi::v1::GetSimanAssetsResponse> {
        self.get_siman_assets(
            SimanAssetCategory::GedungBangunan,
            kode_satker,
            page,
            per_page,
        )
        .await
    }

    /// Get SIMAN angkutan bermotor (vehicles) assets
    pub async fn get_siman_angkutan_bermotor(
        &self,
        kode_satker: Option<&str>,
        page: i32,
        per_page: i32,
    ) -> Result<integrasi::v1::GetSimanAssetsResponse> {
        self.get_siman_assets(
            SimanAssetCategory::AngkutanBermotor,
            kode_satker,
            page,
            per_page,
        )
        .await
    }
}

// Re-export commonly used types from integrasi proto

#[cfg(test)]
mod health_check_tests {
    use super::*;

    /// The property the old code could not express: an authenc that cannot be
    /// reached must surface as `Err`. `check_authenc_health` matched
    /// `Ok(_) | Err(_)` and reported `Healthy` either way, so readiness could
    /// never go 503 no matter what happened to authenc — while its own doc
    /// comment promised exactly that. Pin the distinction here so it cannot
    /// quietly collapse back into "always healthy".
    #[tokio::test]
    async fn unreachable_authenc_is_an_error() {
        // Port 1 is reserved and nothing listens on it. `connect_lazy` does not
        // fail at construction, so the failure lands on the CALL — which is the
        // behaviour the health check depends on.
        let client = AuthencClient::connect_lazy("http://127.0.0.1:1".to_string())
            .expect("connect_lazy does not dial, so it cannot fail here");
        assert!(
            client.health_check().await.is_err(),
            "an unreachable authenc must report an error, not health"
        );
    }

    /// rc40 on staging: a rolling upgrade restarted integrasi and perlengkapan
    /// together; one perlengkapan replica's three eager connects all failed, it
    /// logged "MySIMKARI rekap will be disabled" and served without an integrasi
    /// client until it was deleted by hand, while its sibling had one. An
    /// unreachable integrasi at construction time must therefore still yield a
    /// client, and the failure must land on the CALL (where the breakers and the
    /// "unknown freshness" paths absorb it), not on the client's existence.
    #[tokio::test]
    async fn integrasi_down_at_startup_still_yields_a_client() {
        // Port 1 is reserved and nothing listens on it.
        let client = IntegrasiClient::connect_lazy("http://127.0.0.1:1".to_string())
            .expect("connect_lazy does not dial, so a down integrasi cannot fail construction");
        assert!(
            client.get_sync_status(DataSource::Mysimkari).await.is_err(),
            "the call to an unreachable integrasi must fail, not pretend to succeed"
        );
    }

    /// What makes authenc able to decide and to audit: the person's own token and
    /// address, not this service's word for them.
    #[test]
    fn an_iam_admin_call_carries_the_person() {
        let ip: IpAddr = "10.20.30.40".parse().unwrap();
        let request = OnBehalfOf::new("aaa.bbb.ccc".to_string(), Some(ip))
            .request(())
            .unwrap();
        let metadata = request.metadata();
        assert_eq!(
            lib_backend::grpc::caller::bearer_token(metadata),
            Some("aaa.bbb.ccc")
        );
        assert_eq!(lib_backend::grpc::caller::client_ip(metadata), Some(ip));
        assert!(metadata.contains_key("grpc-timeout"));
    }

    /// Token validation has an accept-all stand-in for development; creating an
    /// account must not.
    #[tokio::test]
    async fn without_authenc_no_account_is_created() {
        let admin = OnBehalfOf::new("mock::admin::x::y".to_string(), None);
        let status = AuthencClient::dummy()
            .create_account(&admin, CreateAccountRequest::default())
            .await
            .unwrap_err();
        assert_eq!(status.code(), tonic::Code::Unavailable);
    }

    #[tokio::test]
    async fn an_unreachable_authenc_answers_unavailable() {
        let client = AuthencClient::connect_lazy("http://127.0.0.1:1".to_string()).unwrap();
        let admin = OnBehalfOf::new("t".to_string(), None);
        let status = client
            .lookup_pegawai(&admin, "1".to_string())
            .await
            .unwrap_err();
        assert_eq!(status.code(), tonic::Code::Unavailable);
    }

    /// The dev/dummy client has no upstream at all, so there is nothing that
    /// can be unreachable — it must not report the local stub as an outage.
    #[tokio::test]
    async fn dummy_client_is_healthy() {
        assert!(AuthencClient::dummy().health_check().await.is_ok());
    }
}
