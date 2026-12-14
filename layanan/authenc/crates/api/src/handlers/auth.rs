//! Authentication endpoint handlers

use std::sync::Arc;

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use garde::Validate;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::handlers::auth_helpers;
use crate::state::ApiState;

/// Login request payload
#[derive(Debug, Deserialize, Validate)]
pub struct LoginRequest {
    /// Username or email
    #[garde(length(min = 1, max = 255))]
    pub username: String,
    /// Password
    #[garde(length(min = 1, max = 128))]
    pub password: String,
    /// Optional realm ID (defaults to master realm)
    #[garde(skip)]
    pub realm_id: Option<Uuid>,
    /// Single-use CAPTCHA token (the solved challenge id returned by
    /// `POST /api/captcha/verify`). Required once the username crosses the
    /// brute-force CAPTCHA threshold (#49); ignored otherwise.
    #[serde(default)]
    #[garde(skip)]
    pub captcha_token: Option<String>,
}

/// Login response payload
#[derive(Debug, Serialize)]
pub struct LoginResponse {
    /// JWT access token
    pub access_token: String,
    /// Refresh token for obtaining new access tokens
    pub refresh_token: String,
    /// Token type (always "Bearer")
    pub token_type: String,
    /// Token expiration in seconds
    pub expires_in: u64,
    /// Temporary token for MFA flow (alias: mfa_token for portal compatibility)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mfa_token: Option<String>,
    /// Temporary token alias used by portal frontend
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temp_token: Option<String>,
    /// Whether MFA verification is required
    pub mfa_required: bool,
    /// Whether MFA setup is required (first-time)
    pub mfa_setup_required: bool,
    /// Whether password change is required before using the system
    pub require_password_change: bool,
    /// Status message
    pub message: String,
}

/// Logout request payload
#[derive(Debug, Deserialize)]
pub struct LogoutRequest {
    /// Refresh token to invalidate
    pub refresh_token: String,
}

/// Refresh token request payload
#[derive(Debug, Deserialize)]
pub struct RefreshTokenRequest {
    /// Refresh token
    pub refresh_token: String,
}

/// Refresh token response payload
#[derive(Debug, Serialize)]
pub struct RefreshTokenResponse {
    /// New JWT access token
    pub access_token: String,
    /// New refresh token
    pub refresh_token: String,
    /// Token type (always "Bearer")
    pub token_type: String,
    /// Token expiration in seconds
    pub expires_in: u64,
}

/// User profile response
#[derive(Debug, Serialize)]
pub struct UserProfileResponse {
    /// User ID
    pub id: Uuid,
    /// Username
    pub username: String,
    /// Email address
    pub email: String,
    /// Display name (first + last)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// First name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_name: Option<String>,
    /// Last name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_name: Option<String>,
    /// NIP (Nomor Induk Pegawai)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nip: Option<String>,
    /// Nama lengkap pegawai
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nama: Option<String>,
    /// Jabatan pegawai
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jabatan: Option<String>,
    /// Phone number
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    /// Avatar URL
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    /// Raw satker (work unit) code
    #[serde(skip_serializing_if = "Option::is_none")]
    pub satker_code: Option<String>,
    /// Nama satuan kerja (human-readable label derived from satker_code)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub satuan_kerja: Option<String>,
    /// MySIMKARI photo FILE NAME, resolved from integrasi at read time.
    ///
    /// Deliberately NOT `avatar`: `avatar` is an IAM concept (an image the
    /// user uploads here) and has always been `None` because nothing uploads
    /// one. This is kepegawaian data, owned by integrasi, and it is the same
    /// field name perlengkapan's `PegawaiInfo` already carries — one name for
    /// one thing across both frontends. The frontends build the URL from it
    /// (`lib_ui::foto_pegawai_url`), so the media host stays in one place.
    ///
    /// Resolved per request rather than stored: authenc is IAM-pure, and a
    /// `foto` column here would be a second copy of integrasi's data
    /// (SSoT — consumers fetch at read).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foto: Option<String>,
    /// Primary role
    pub role: String,
    /// Permissions list
    pub permissions: Vec<String>,
    /// Whether email is verified
    pub email_verified: bool,
    /// Whether MFA is enabled
    pub mfa_enabled: bool,
    /// Whether password change is required
    pub require_password_change: bool,
    /// Realm ID
    pub realm_id: Uuid,
}

/// In-memory cache for satker_code → nama_satker mappings.
/// Entries are cached for 10 minutes to avoid hitting the integrasi gRPC
/// service on every `/me` or profile-update request.
/// `(resolved_name, inserted_at, is_authoritative)` — `is_authoritative` is
/// `true` when the name came from a successful gRPC lookup, `false` when it is
/// a fallback (raw code due to error / not-found).
/// A cached satker resolution: `(resolved_name, inserted_at, is_authoritative)`.
type SatkerCacheEntry = (String, std::time::Instant, bool);
type SatkerCacheMap = std::collections::HashMap<String, SatkerCacheEntry>;

static SATKER_CACHE: std::sync::LazyLock<tokio::sync::RwLock<SatkerCacheMap>> =
    std::sync::LazyLock::new(|| tokio::sync::RwLock::new(std::collections::HashMap::new()));

/// How long a successfully-resolved cached satker name stays valid.
const SATKER_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(600);

/// How long a fallback (error / not-found) cached entry stays valid.
/// Kept short so that a transient gRPC outage doesn't lock in raw codes
/// for the full [`SATKER_CACHE_TTL`].
const SATKER_CACHE_ERROR_TTL: std::time::Duration = std::time::Duration::from_secs(30);

/// Maximum number of entries in the satker cache.  When the cache exceeds
/// this size during a write, all expired entries are evicted.  If the cache
/// is still over the limit after eviction, the oldest entries are removed.
/// This prevents unbounded memory growth over the lifetime of a long-running
/// server.
const SATKER_CACHE_MAX_ENTRIES: usize = 2048;

/// A cached photo lookup: `(file_name, inserted_at, is_authoritative)`.
/// An empty `file_name` means "this employee has no photo", which is a real
/// answer and cached as one.
type FotoCacheEntry = (String, std::time::Instant, bool);
type FotoCacheMap = std::collections::HashMap<String, FotoCacheEntry>;

static FOTO_CACHE: std::sync::LazyLock<tokio::sync::RwLock<FotoCacheMap>> =
    std::sync::LazyLock::new(|| tokio::sync::RwLock::new(std::collections::HashMap::new()));

/// Map one integrasi answer to `(file_name, authoritative)`.
///
/// `Ok(None)` is a successful "no such employee" answer and is cached as one
/// (the avatar stays initials for the full TTL). `Err` is a service failure,
/// not a verdict, so it is non-authoritative and cached only briefly; login
/// treats both as "no photo" and never fails on them.
fn foto_lookup_outcome(
    result: Result<
        Option<authenc_federation::integrasi_client::integrasi_proto::MysimkariPegawai>,
        authenc_types::AuthencError,
    >,
) -> (String, bool) {
    match result {
        Ok(Some(pegawai)) => (pegawai.foto.trim().to_string(), true),
        Ok(None) => (String::new(), true),
        Err(_) => (String::new(), false),
    }
}

/// Resolve an employee's MySIMKARI photo file name via integrasi.
///
/// Same shape as [`resolve_satuan_kerja`], and for the same reason: `/auth/me`
/// is hit on every page load, so an uncached gRPC round trip per call would
/// put integrasi on the critical path of the portal rendering at all. A
/// failure resolves to "no photo" — the avatar falls back to initials, which
/// is the correct degradation for a decorative field and never blocks login.
async fn resolve_foto_pegawai(
    integrasi_client: &Option<std::sync::Arc<authenc_federation::IntegrasiGrpcClient>>,
    nip: Option<&str>,
) -> Option<String> {
    let nip = nip.map(str::trim).filter(|n| !n.is_empty())?;

    {
        let cache = FOTO_CACHE.read().await;
        if let Some((foto, inserted_at, is_authoritative)) = cache.get(nip) {
            let ttl = if *is_authoritative {
                SATKER_CACHE_TTL
            } else {
                SATKER_CACHE_ERROR_TTL
            };
            if inserted_at.elapsed() < ttl {
                return Some(foto.clone()).filter(|f| !f.is_empty());
            }
        }
    }

    let (resolved, authoritative) = if let Some(client) = integrasi_client {
        let result = client.get_pegawai_by_nip(nip).await;
        if let Err(e) = &result {
            tracing::warn!(
                error = %e,
                "Failed to resolve pegawai photo from integrasi; falling back to initials"
            );
        }
        foto_lookup_outcome(result)
    } else {
        (String::new(), false)
    };

    {
        let mut cache = FOTO_CACHE.write().await;
        cache.insert(
            nip.to_string(),
            (resolved.clone(), std::time::Instant::now(), authoritative),
        );
        if cache.len() > SATKER_CACHE_MAX_ENTRIES {
            cache.retain(|_, (_, inserted_at, is_auth)| {
                let ttl = if *is_auth {
                    SATKER_CACHE_TTL
                } else {
                    SATKER_CACHE_ERROR_TTL
                };
                inserted_at.elapsed() < ttl
            });
        }
    }

    Some(resolved).filter(|f| !f.is_empty())
}

/// Resolve a raw satker_code to the human-readable `nama_satker` via the
/// integrasi gRPC service.  Falls back to returning the raw code when the
/// service is unavailable or the code is unknown.
///
/// Results are cached in-memory for [`SATKER_CACHE_TTL`] to avoid per-request
/// gRPC overhead on high-traffic endpoints like `GET /api/v1/auth/me`.
async fn resolve_satuan_kerja(
    integrasi_client: &Option<std::sync::Arc<authenc_federation::IntegrasiGrpcClient>>,
    satker_code: &str,
) -> Option<String> {
    if satker_code.is_empty() {
        return None;
    }

    // Check cache first
    {
        let cache = SATKER_CACHE.read().await;
        if let Some((name, inserted_at, is_authoritative)) = cache.get(satker_code) {
            let ttl = if *is_authoritative {
                SATKER_CACHE_TTL
            } else {
                SATKER_CACHE_ERROR_TTL
            };
            if inserted_at.elapsed() < ttl {
                return Some(name.clone());
            }
        }
    }

    let (resolved, authoritative) = if let Some(client) = integrasi_client {
        match client.get_satker_by_code(satker_code).await {
            Ok(Some(satker)) if !satker.nama_satker.is_empty() => (satker.nama_satker, true),
            Ok(_) => {
                tracing::debug!(
                    kode_satker = %satker_code,
                    "Satker code not found in integrasi, returning raw code"
                );
                (satker_code.to_string(), false)
            }
            Err(e) => {
                tracing::warn!(
                    kode_satker = %satker_code,
                    error = %e,
                    "Failed to resolve satker name from integrasi, returning raw code"
                );
                (satker_code.to_string(), false)
            }
        }
    } else {
        // No integrasi client configured — return the raw code
        (satker_code.to_string(), false)
    };

    // Store in cache, evicting expired/oldest entries if over capacity
    {
        let mut cache = SATKER_CACHE.write().await;
        cache.insert(
            satker_code.to_string(),
            (resolved.clone(), std::time::Instant::now(), authoritative),
        );

        // Evict expired entries when the cache exceeds the max size
        if cache.len() > SATKER_CACHE_MAX_ENTRIES {
            cache.retain(|_, (_, inserted_at, is_auth)| {
                let ttl = if *is_auth {
                    SATKER_CACHE_TTL
                } else {
                    SATKER_CACHE_ERROR_TTL
                };
                inserted_at.elapsed() < ttl
            });

            // If still over capacity after evicting expired entries, remove
            // the oldest entries until we're back under the limit.
            if cache.len() > SATKER_CACHE_MAX_ENTRIES {
                let mut entries: Vec<(String, std::time::Instant)> = cache
                    .iter()
                    .map(|(k, (_, ts, _))| (k.clone(), *ts))
                    .collect();
                entries.sort_by_key(|(_, ts)| *ts);
                let to_remove = cache.len() - SATKER_CACHE_MAX_ENTRIES;
                for (key, _) in entries.into_iter().take(to_remove) {
                    cache.remove(&key);
                }
            }
        }
    }

    Some(resolved)
}

/// API error response
#[derive(Debug, Serialize)]
pub struct ErrorResponse {
    /// Error code
    pub error: String,
    /// Error message
    pub message: String,
    /// HTTP status code
    #[serde(skip)]
    pub status_code: StatusCode,
}

impl IntoResponse for ErrorResponse {
    fn into_response(self) -> Response {
        (self.status_code, Json(self)).into_response()
    }
}

/// Annotate `response` with the actor a handler just authenticated.
///
/// See [`crate::middleware::security::AuthenticatedActor`] for why this handoff
/// exists. A login handler is the one place the identity is known but the audit
/// write is not; returning the response unchanged keeps every other path
/// (failed logins, unauthenticated requests) correctly unattributed.
pub(crate) fn with_authenticated_actor(
    mut response: axum::response::Response,
    user_id: &str,
    client_id: Option<&str>,
) -> axum::response::Response {
    response
        .extensions_mut()
        .insert(crate::middleware::security::AuthenticatedActor {
            user_id: user_id.to_string(),
            client_id: client_id.map(str::to_string),
        });
    response
}

/// POST /api/v1/auth/login - Username/password login
///
/// Authenticates a user with username and password.
/// Returns JWT access token and refresh token on success.
/// If MFA is enabled, returns mfa_token and requires MFA verification.
pub async fn login_handler(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(request): Json<LoginRequest>,
) -> impl axum::response::IntoResponse {
    use authenc_types::{
        AuthFailureReason, AuthResult, Credentials, RealmId, domain::Realm,
        traits::AuthenticationService,
    };

    // Validate request
    if let Err(e) = request.validate() {
        return ErrorResponse {
            status_code: StatusCode::BAD_REQUEST,
            error: "validation_error".to_string(),
            message: format!("Invalid input: {}", e),
        }
        .into_response();
    }

    // CAPTCHA gate (#49): once brute-force protection flags this username
    // (>= captcha_threshold failures within the window), a solved CAPTCHA is
    // MANDATORY before we even attempt authentication. The `captcha_token` is the
    // id of a challenge already solved via `POST /captcha/verify`; we redeem it
    // server-side (single-use, bounded by the challenge's expiry) — never trusting
    // a client-minted opaque token. Same protector instance as `auth_service`, so
    // the flag reflects real failure state.
    if let Some(protector) = state.brute_force_protector.as_ref()
        && protector.is_captcha_required(&request.username).await
    {
        let token = request.captcha_token.as_deref().unwrap_or("").trim();

        if token.is_empty() {
            return ErrorResponse {
                status_code: axum::http::StatusCode::UNAUTHORIZED,
                error: "captcha_required".to_string(),
                message: "Verifikasi CAPTCHA diperlukan setelah beberapa percobaan gagal."
                    .to_string(),
            }
            .into_response();
        }

        let redeemed = match Uuid::parse_str(token) {
            Ok(challenge_id) => state
                .captcha_service
                .redeem_solved(challenge_id)
                .await
                .unwrap_or(false),
            Err(_) => false,
        };

        if !redeemed {
            return ErrorResponse {
                status_code: axum::http::StatusCode::UNAUTHORIZED,
                error: "invalid_captcha".to_string(),
                message: "CAPTCHA tidak valid atau kedaluwarsa. Silakan ulangi verifikasi."
                    .to_string(),
            }
            .into_response();
        }
    }

    // Default to master realm if none provided (master realm = all-zeros UUID)
    let realm_id = RealmId::from_uuid(request.realm_id.unwrap_or(Realm::MASTER_ID));

    let credentials = Credentials {
        username: request.username.clone(),
        password: request.password.clone(),
    };

    match state.auth_service.authenticate(credentials, realm_id).await {
        Ok(AuthResult::Success {
            user_id,
            session_id,
        }) => {
            let uid = user_id.as_uuid().to_string();
            let sid = session_id.0.to_string();

            // Best-effort: stamp the new session row with the client address +
            // user agent so the self-service Sesi Aktif page can show which
            // device each session belongs to. Never fails the login.
            {
                let ip: Option<std::net::IpAddr> = headers
                    .get("x-forwarded-for")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.split(',').next())
                    .or_else(|| headers.get("x-real-ip").and_then(|v| v.to_str().ok()))
                    .and_then(|v| v.trim().parse().ok());
                let user_agent = headers
                    .get(axum::http::header::USER_AGENT)
                    .and_then(|v| v.to_str().ok())
                    .map(|v| v.chars().take(512).collect::<String>());
                if let Err(e) = state
                    .database
                    .query(
                        "UPDATE sessions SET ip_address = $2, user_agent = $3 WHERE id = $1",
                        &[&session_id.0, &ip, &user_agent],
                    )
                    .await
                {
                    tracing::debug!(error = %e, "Failed to stamp session client info");
                }
            }

            // Check if user must change password
            let user = match state.user_service.get_user(user_id).await {
                Ok(u) => u,
                Err(e) => {
                    tracing::error!(error = %e, "Failed to fetch user details for token claims — refusing to issue JWT without claims");
                    return ErrorResponse {
                        status_code: axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                        error: "internal_error".to_string(),
                        message: "Terjadi kesalahan sistem. Silakan coba lagi nanti.".to_string(),
                    }
                    .into_response();
                }
            };
            let require_password_change = user.require_password_change;

            // Enrich JWT with pegawai data
            let custom_claims =
                crate::handlers::active_role::build_claims_for_user(&state, &user, None).await;

            let access_token = match state.jwt_service.generate_access_token_with_claims(
                &uid,
                None,
                Some("openid profile email".to_string()),
                Some(sid.clone()),
                custom_claims,
            ) {
                Ok(t) => t,
                Err(e) => {
                    tracing::error!(error = %e, "Failed to generate access token");
                    return ErrorResponse {
                        status_code: axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                        error: "token_error".to_string(),
                        message: "Gagal membuat token akses. Silakan coba lagi nanti.".to_string(),
                    }
                    .into_response();
                }
            };

            let refresh_token = match state.jwt_service.generate_refresh_token(&uid, &sid) {
                Ok(t) => t,
                Err(e) => {
                    tracing::error!(error = %e, "Failed to generate refresh token");
                    return ErrorResponse {
                        status_code: axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                        error: "token_error".to_string(),
                        message: "Gagal membuat token refresh. Silakan coba lagi nanti."
                            .to_string(),
                    }
                    .into_response();
                }
            };

            crate::handlers::auth_helpers::catat_login(&state, *user_id.as_uuid()).await;

            let response = (
                axum::http::StatusCode::OK,
                axum::Json(LoginResponse {
                    access_token,
                    refresh_token,
                    token_type: "Bearer".to_string(),
                    expires_in: 900,
                    mfa_token: None,
                    temp_token: None,
                    mfa_required: false,
                    mfa_setup_required: false,
                    require_password_change,
                    message: if require_password_change {
                        "Anda harus mengubah password sebelum melanjutkan.".to_string()
                    } else {
                        String::new()
                    },
                }),
            )
                .into_response();
            // Hand the now-verified identity to `security_monitoring_middleware`
            // so the AUTH_SUCCESS audit row carries the user instead of leaving
            // `user_id` NULL. This is the only place the login path knows who
            // the caller is.
            with_authenticated_actor(response, &uid, None)
        }

        Ok(AuthResult::MfaRequired {
            user_id,
            mfa_token: _, // legacy stub (`mfa_<uuid>`); replaced by a real JWT below
        }) => {
            // Mint a short-lived, MFA-pending JWT temp token. The verify handler
            // exchanges it for full tokens; protected endpoints reject it (#MFA fix).
            // The previous code returned the auth-service stub `mfa_<uuid>`, which
            // is NOT a JWT, so `/mfa/verify` could never decode it → MFA login was
            // broken end-to-end.
            let temp_token = match auth_helpers::generate_mfa_temp_token(&state, *user_id.as_uuid())
            {
                Ok(t) => t,
                Err(e) => {
                    return ErrorResponse {
                        status_code: axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                        error: "token_error".to_string(),
                        message: e.message,
                    }
                    .into_response();
                }
            };

            (
                axum::http::StatusCode::OK,
                axum::Json(LoginResponse {
                    access_token: String::new(),
                    refresh_token: String::new(),
                    token_type: "Bearer".to_string(),
                    expires_in: 0,
                    mfa_token: Some(temp_token.clone()),
                    temp_token: Some(temp_token),
                    mfa_required: true,
                    mfa_setup_required: false,
                    require_password_change: false,
                    message: String::new(),
                }),
            )
                .into_response()
        }

        Ok(AuthResult::Failed { reason }) => {
            // Log actual reason server-side only — never expose to client
            tracing::warn!(
                username = %request.username,
                reason = %reason,
                "Authentication failed"
            );

            // Auto-provision: if username looks like NIP and the user does NOT
            // already exist locally, try fetching from MySIMKARI and create a
            // disabled account.  We always return the same generic error to
            // prevent NIP enumeration.
            //
            // IMPORTANT: provisioning is spawned asynchronously so the login
            // error response returns immediately.  This eliminates a timing
            // side-channel that would otherwise reveal whether an NIP exists
            // in MySIMKARI (slow = found & provisioned, fast = not found).
            if matches!(reason, AuthFailureReason::InvalidCredentials) {
                let username = request.username.clone();
                let is_nip = username.len() == 18 && username.chars().all(|c| c.is_ascii_digit());

                if is_nip {
                    let state = state.clone();
                    tokio::spawn(async move {
                        // Only attempt provisioning when the user does not exist locally.
                        // This avoids unnecessary gRPC calls for existing users with wrong passwords.
                        let user_exists = state
                            .user_service
                            .get_user_by_username(&username, realm_id)
                            .await
                            .is_ok();

                        if user_exists {
                            return;
                        }

                        let integrasi = match state.integrasi_client {
                            Some(ref client) => client.clone(),
                            None => return,
                        };

                        match integrasi.get_pegawai_by_nip(&username).await {
                            Ok(Some(pegawai)) => {
                                // Create a disabled user from pegawai data
                                let email = if pegawai.email.is_empty() {
                                    format!("{}@kejaksaan.go.id", username)
                                } else {
                                    pegawai.email.clone()
                                };
                                let create_req = authenc_types::CreateUserRequest {
                                    username: username.clone(),
                                    email,
                                    satker_code: pegawai.kode_satker.clone(),
                                    // Password needs uppercase, lowercase, digit, and length > 8
                                    password: Some(format!("Aa1{}", uuid::Uuid::new_v4())), // Random secure password
                                    first_name: None,
                                    last_name: None,
                                    nip: Some(username.clone()),
                                    nama: Some(pegawai.nama.clone()),
                                    jabatan: Some(pegawai.jabatan.clone()),
                                    phone_number: if pegawai.telepon.is_empty() {
                                        None
                                    } else {
                                        Some(pegawai.telepon.clone())
                                    },
                                    realm_id: Some(realm_id.0),
                                    organization_id: None,
                                    roles: None,
                                    attributes: None,
                                    enabled: Some(false), // Disable initially
                                };
                                match state.user_service.create_user(create_req).await {
                                    Ok(user) => {
                                        // Set require_password_change flag
                                        let update_req = authenc_types::UpdateUserRequest {
                                            require_password_change: Some(true),
                                            ..Default::default()
                                        };
                                        match state
                                            .user_service
                                            .update_user(
                                                authenc_types::UserId::from_uuid(user.id),
                                                update_req,
                                            )
                                            .await
                                        {
                                            Ok(_) => {
                                                tracing::info!(
                                                    nip = %username,
                                                    user_id = %user.id,
                                                    "Auto-provisioned disabled account from MySIMKARI"
                                                );
                                            }
                                            Err(e) => {
                                                tracing::warn!(
                                                    nip = %username,
                                                    error = %e,
                                                    "Failed to set require_password_change for auto-provisioned user, rolling back creation"
                                                );
                                                // Soft-delete marks the record with deleted_at so
                                                // it won't block future provisioning attempts for
                                                // the same NIP (username_exists filters on
                                                // deleted_at IS NULL).  The user is already
                                                // disabled, so even if this delete fails the
                                                // account cannot be used to log in.
                                                let _ = state
                                                    .user_service
                                                    .delete_user(authenc_types::UserId::from_uuid(
                                                        user.id,
                                                    ))
                                                    .await;
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        tracing::warn!(
                                            nip = %username,
                                            error = %e,
                                            "Failed to auto-provision user from MySIMKARI"
                                        );
                                    }
                                }
                            }
                            Ok(None) => {
                                tracing::debug!(
                                    nip = %authenc_types::mask_nip(&username),
                                    "NIP not found in MySIMKARI"
                                );
                            }
                            Err(e) => {
                                tracing::warn!(
                                    nip = %username,
                                    error = %e,
                                    "Failed to query MySIMKARI for auto-provisioning"
                                );
                            }
                        }
                    });
                }
            }

            let message = match &reason {
                AuthFailureReason::InvalidCredentials => {
                    "Username atau password salah".to_string()
                }
                AuthFailureReason::UserDisabled => {
                    "Akun Anda telah dinonaktifkan. Silakan hubungi administrator.".to_string()
                }
                AuthFailureReason::AccountLocked => {
                    "Akun dikunci sementara karena terlalu banyak percobaan gagal. Silakan coba lagi nanti.".to_string()
                }
                AuthFailureReason::RealmDisabled => {
                    "Layanan autentikasi tidak tersedia saat ini.".to_string()
                }
                AuthFailureReason::InternalError(_) => {
                    "Terjadi kesalahan sistem. Silakan coba lagi nanti.".to_string()
                }
            };

            ErrorResponse {
                status_code: axum::http::StatusCode::UNAUTHORIZED,
                error: "authentication_failed".to_string(),
                message,
            }
            .into_response()
        }

        Err(e) => {
            // Log actual error server-side only — never expose to client
            tracing::error!(
                username = %request.username,
                error = %e,
                "Internal error during authentication"
            );

            ErrorResponse {
                status_code: axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                error: "internal_error".to_string(),
                message: "Terjadi kesalahan sistem. Silakan coba lagi nanti.".to_string(),
            }
            .into_response()
        }
    }
}

/// POST /api/v1/auth/logout - Session invalidation
///
/// Invalidates the provided refresh token and associated session.
pub async fn logout_handler(
    State(state): State<Arc<ApiState>>,
    Json(request): Json<LogoutRequest>,
) -> impl axum::response::IntoResponse {
    use authenc_types::{SessionId, traits::AuthenticationService};

    // Validate the refresh token to extract session_id
    let claims = match state.jwt_service.verify_token(&request.refresh_token) {
        Ok(c) => c,
        Err(_) => {
            // Token is invalid or expired - still return success (idempotent logout)
            return axum::http::StatusCode::NO_CONTENT.into_response();
        }
    };

    // Extract session_id from the token's sid claim
    if let Some(sid_str) = &claims.sid {
        // Record a session-wide revocation so every access token carrying this
        // sid is rejected immediately (before its `exp`) by validate/introspect.
        // Upper-bound the row at the refresh lifetime — past that all tokens for
        // the session are expired anyway.
        let expires_at = chrono::Utc::now() + state.jwt_service.refresh_token_ttl();
        if let Err(e) = state
            .revocation_store
            .revoke_session(sid_str, expires_at, Some("logout"))
            .await
        {
            tracing::warn!("Failed to record session revocation on logout: {}", e);
        }

        if let Ok(session_uuid) = uuid::Uuid::parse_str(sid_str) {
            let session_id = SessionId(session_uuid);
            let _ = state.auth_service.logout(session_id).await;
        }
    }

    axum::http::StatusCode::NO_CONTENT.into_response()
}

/// POST /api/v1/auth/refresh - Refresh token exchange
///
/// Exchanges a refresh token for a new access token and refresh token.
pub async fn refresh_token_handler(
    State(state): State<Arc<ApiState>>,
    Json(request): Json<RefreshTokenRequest>,
) -> impl axum::response::IntoResponse {
    // Validate the refresh token
    let claims = match state.jwt_service.verify_token(&request.refresh_token) {
        Ok(c) => c,
        Err(_) => {
            return ErrorResponse {
                status_code: axum::http::StatusCode::UNAUTHORIZED,
                error: "invalid_token".to_string(),
                message: "Refresh token is invalid or expired".to_string(),
            }
            .into_response();
        }
    };

    // A session may only be minted from a token that was actually issued as a
    // refresh token. Without this, any correctly-signed token was exchangeable
    // here — including the half-authenticated MFA temp token (`scope="mfa"`,
    // `mfa_pending=true`) handed out after a correct password but before the
    // second factor, which let a password-only attacker obtain a full session
    // and defeated MFA entirely (GHSA-3f53-j8mj-4gx6).
    //
    // Positive allowlist rather than a `mfa_pending` denylist: this is the one
    // endpoint that mints sessions, so it accepts exactly the one token class
    // meant for it, and any future pre-session token class is refused by
    // construction. The gRPC path already checks the same scope.
    if !auth_helpers::token_is_exchangeable_for_session(&claims) {
        return ErrorResponse {
            status_code: axum::http::StatusCode::UNAUTHORIZED,
            error: "invalid_token".to_string(),
            message: "Token is not a refresh token".to_string(),
        }
        .into_response();
    }

    // A revoked refresh token (logout, account disabled, role change) must not
    // mint a new access token. Without this a refresh token kept working after the
    // account was cut off; for a login that has no session row (passkey, MFA) the
    // new token's fresh `iat` also slips past the "revoked before" cutoff.
    if let Err(e) = auth_helpers::ensure_not_revoked(&state, &claims).await {
        return ErrorResponse {
            status_code: axum::http::StatusCode::UNAUTHORIZED,
            error: "invalid_token".to_string(),
            message: e.message,
        }
        .into_response();
    }

    // Extract user_id and session_id from token claims
    let uid = claims.sub.clone();
    let sid = claims.sid.as_deref().unwrap_or("").to_string();

    // The session's active role rides in the (signed) refresh token, so a refresh
    // keeps acting as the role the user switched to instead of reverting to the
    // default. `build_claims_for_user` honours it only if the user is STILL
    // assigned that role — a role revoked since falls back to the default.
    let remembered_active_role = claims
        .custom
        .get("active_role")
        .and_then(|v| v.as_str())
        .map(str::to_string);

    // Fetch user from DB to build the same custom claims as the login handler
    let custom_claims = if let Ok(user_uuid) = uid.parse::<Uuid>() {
        let user_id = authenc_types::UserId::from_uuid(user_uuid);
        match state.user_service.get_user(user_id).await {
            Ok(user) => {
                crate::handlers::active_role::build_claims_for_user(
                    &state,
                    &user,
                    remembered_active_role.as_deref(),
                )
                .await
            }
            Err(e) => {
                tracing::error!(error = %e, "Failed to fetch user details for refresh token claims — refusing to issue JWT without claims");
                return ErrorResponse {
                    status_code: axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    error: "internal_error".to_string(),
                    message: "Terjadi kesalahan sistem. Silakan coba lagi nanti.".to_string(),
                }
                .into_response();
            }
        }
    } else {
        return ErrorResponse {
            status_code: axum::http::StatusCode::UNAUTHORIZED,
            error: "invalid_token".to_string(),
            message: "Invalid user ID in token".to_string(),
        }
        .into_response();
    };

    // Generate new access token with custom claims (keep same session_id)
    let access_token = match state.jwt_service.generate_access_token_with_claims(
        &uid,
        None,
        Some("openid profile email".to_string()),
        Some(sid.clone()),
        custom_claims,
    ) {
        Ok(t) => t,
        Err(e) => {
            tracing::error!(error = %e, "Failed to generate access token during refresh");
            return ErrorResponse {
                status_code: axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                error: "token_error".to_string(),
                message: "Gagal memperbarui token akses. Silakan coba lagi nanti.".to_string(),
            }
            .into_response();
        }
    };

    // Generate new refresh token (carrying the session's active role forward)
    let refresh_token = match state.jwt_service.generate_refresh_token_with_active_role(
        &uid,
        &sid,
        remembered_active_role.as_deref(),
    ) {
        Ok(t) => t,
        Err(e) => {
            tracing::error!(error = %e, "Failed to generate refresh token during refresh");
            return ErrorResponse {
                status_code: axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                error: "token_error".to_string(),
                message: "Gagal memperbarui token refresh. Silakan coba lagi nanti.".to_string(),
            }
            .into_response();
        }
    };

    (
        axum::http::StatusCode::OK,
        axum::Json(RefreshTokenResponse {
            access_token,
            refresh_token,
            token_type: "Bearer".to_string(),
            expires_in: 900,
        }),
    )
        .into_response()
}

/// GET /api/v1/auth/me - Get current user profile
///
/// Returns the profile of the currently authenticated user.
/// Requires valid JWT token in Authorization header.
///
/// Blocked when `require_password_change` is set — the user must change
/// their password first via `POST /api/v1/auth/me/password`.
pub async fn get_current_user_handler(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> impl axum::response::IntoResponse {
    use authenc_types::UserId;

    // Enforce password-change requirement and extract user ID in a single
    // JWT verification pass (avoids verifying the token twice).
    let user_uuid = match auth_helpers::extract_user_with_password_check(&state, &headers).await {
        Ok(u) => u,
        Err(e) => {
            // Distinguish password-change-required (403) from auth errors (401)
            let (status, error_code) =
                if e.error_code == auth_helpers::AuthErrorCode::PasswordChangeRequired {
                    (
                        axum::http::StatusCode::FORBIDDEN,
                        "password_change_required",
                    )
                } else {
                    (axum::http::StatusCode::UNAUTHORIZED, "unauthorized")
                };
            return ErrorResponse {
                status_code: status,
                error: error_code.to_string(),
                message: e.message,
            }
            .into_response();
        }
    };

    let user_id = UserId::from_uuid(user_uuid);
    match state.user_service.get_user(user_id).await {
        Ok(user) => {
            let realm_id = user
                .realm_id
                .unwrap_or(authenc_types::domain::Realm::MASTER_ID);
            // Build display name from first + last name
            let name = match (&user.first_name, &user.last_name) {
                (Some(f), Some(l)) => Some(format!("{} {}", f, l)),
                (Some(f), None) => Some(f.clone()),
                (None, Some(l)) => Some(l.clone()),
                _ => user.nama.clone(),
            };
            let satuan_kerja =
                resolve_satuan_kerja(&state.integrasi_client, &user.satker_code).await;
            let foto = resolve_foto_pegawai(&state.integrasi_client, user.nip.as_deref()).await;

            (
                axum::http::StatusCode::OK,
                axum::Json(UserProfileResponse {
                    id: user.id,
                    username: user.username,
                    email: user.email,
                    name,
                    first_name: user.first_name,
                    last_name: user.last_name,
                    nip: user.nip,
                    nama: user.nama,
                    jabatan: user.jabatan,
                    phone: user.phone_number,
                    avatar: None,
                    satker_code: Some(user.satker_code).filter(|s| !s.is_empty()),
                    satuan_kerja,
                    foto,
                    role: user
                        .roles
                        .first()
                        .map(|r| r.name.clone())
                        .unwrap_or_else(|| "user".to_string()),
                    permissions: Vec::new(),
                    email_verified: user.email_verified,
                    mfa_enabled: user.mfa_enabled,
                    require_password_change: user.require_password_change,
                    realm_id,
                }),
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to fetch user profile");
            ErrorResponse {
                status_code: axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                error: "internal_error".to_string(),
                message: "Terjadi kesalahan saat mengambil data profil. Silakan coba lagi nanti."
                    .to_string(),
            }
            .into_response()
        }
    }
}

// =============================================================================
// Profile & Password Management Handlers
// =============================================================================

/// Request body for profile update
#[derive(Debug, Deserialize)]
pub struct UpdateProfileRequest {
    /// Display name
    pub display_name: Option<String>,
    /// Email
    pub email: Option<String>,
    /// Phone number
    pub phone: Option<String>,
}

/// Request body for password change
#[derive(Debug, Deserialize)]
pub struct ChangePasswordRequest {
    /// Current password for verification
    pub current_password: String,
    /// New password
    pub new_password: String,
}

/// Request body for password reset request
#[derive(Debug, Deserialize)]
pub struct PasswordResetRequest {
    /// Email address to send reset link
    pub email: String,
    /// Optional captcha token
    pub captcha_token: Option<String>,
}

/// Request body for password reset confirmation
#[derive(Debug, Deserialize)]
pub struct PasswordResetConfirmRequest {
    /// Password reset token from email link
    pub token: String,
    /// New password
    pub new_password: String,
}

/// PUT /api/v1/auth/me - Update current user profile
///
/// Blocked when `require_password_change` is set.
pub async fn update_profile_handler(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(request): Json<UpdateProfileRequest>,
) -> Result<Json<UserProfileResponse>, ErrorResponse> {
    // Enforce password-change requirement and extract user ID in a single
    // JWT verification pass (avoids verifying the token twice).
    let user_uuid = auth_helpers::extract_user_with_password_check(&state, &headers)
        .await
        .map_err(|e| {
            let (status, error_code) =
                if e.error_code == auth_helpers::AuthErrorCode::PasswordChangeRequired {
                    (
                        axum::http::StatusCode::FORBIDDEN,
                        "password_change_required",
                    )
                } else {
                    (axum::http::StatusCode::UNAUTHORIZED, "unauthorized")
                };
            ErrorResponse {
                status_code: status,
                error: error_code.to_string(),
                message: e.message,
            }
        })?;

    let user_id = authenc_types::UserId::from_uuid(user_uuid);

    let update_req = authenc_types::UpdateUserRequest {
        // Map display_name to `nama` (full name) rather than `first_name`.
        // The display-name logic in GET /me builds name as
        // `first_name + " " + last_name`, falling back to `nama`.  Storing the
        // full display name in `first_name` would produce incorrect results
        // when `last_name` is also set (e.g. "New Name OldLastName").
        nama: request.display_name.clone(),
        email: request.email.clone(),
        phone_number: request.phone.clone(),
        ..Default::default()
    };

    let user = state
        .user_service
        .update_user(user_id, update_req)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "Failed to update user profile");
            ErrorResponse {
                status_code: axum::http::StatusCode::BAD_REQUEST,
                error: "update_failed".to_string(),
                message: "Gagal memperbarui profil. Silakan periksa input Anda.".to_string(),
            }
        })?;

    let realm_id = user
        .realm_id
        .unwrap_or(authenc_types::domain::Realm::MASTER_ID);
    let name = match (&user.first_name, &user.last_name) {
        (Some(f), Some(l)) => Some(format!("{} {}", f, l)),
        (Some(f), None) => Some(f.clone()),
        (None, Some(l)) => Some(l.clone()),
        _ => user.nama.clone(),
    };
    let satuan_kerja = resolve_satuan_kerja(&state.integrasi_client, &user.satker_code).await;
    let foto = resolve_foto_pegawai(&state.integrasi_client, user.nip.as_deref()).await;

    Ok(Json(UserProfileResponse {
        id: user.id,
        username: user.username,
        email: user.email,
        name,
        first_name: user.first_name,
        last_name: user.last_name,
        nip: user.nip,
        nama: user.nama,
        jabatan: user.jabatan,
        phone: user.phone_number,
        avatar: None,
        satker_code: Some(user.satker_code).filter(|s| !s.is_empty()),
        satuan_kerja,
        foto,
        role: user
            .roles
            .first()
            .map(|r| r.name.clone())
            .unwrap_or_else(|| "user".to_string()),
        permissions: Vec::new(),
        email_verified: user.email_verified,
        mfa_enabled: user.mfa_enabled,
        require_password_change: user.require_password_change,
        realm_id,
    }))
}

/// POST /api/v1/auth/me/password - Change password
pub async fn change_password_handler(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(request): Json<ChangePasswordRequest>,
) -> Result<StatusCode, ErrorResponse> {
    let user_uuid = auth_helpers::extract_user_from_token(&state, &headers)
        .await
        .map_err(|e| ErrorResponse {
            status_code: axum::http::StatusCode::UNAUTHORIZED,
            error: "unauthorized".to_string(),
            message: e.message,
        })?;

    let user_id = authenc_types::UserId::from_uuid(user_uuid);
    let user = state.user_service.get_user(user_id).await.map_err(|e| {
        tracing::error!(error = %e, "Failed to get user for password change");
        ErrorResponse {
            status_code: axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            error: "internal_error".to_string(),
            message: "Gagal memproses perubahan password.".to_string(),
        }
    })?;

    // Verify current password
    let stored_hash = match user.password_hash.as_deref() {
        Some(h) if !h.is_empty() => h,
        _ => {
            return Err(ErrorResponse {
                status_code: axum::http::StatusCode::BAD_REQUEST,
                error: "no_password".to_string(),
                message:
                    "Akun ini tidak memiliki password. Silakan gunakan metode autentikasi lain."
                        .to_string(),
            });
        }
    };
    let valid = state
        .auth_service
        .verify_password(&request.current_password, stored_hash)
        .unwrap_or_else(|e| {
            tracing::warn!(error = %e, "Password verification error during password change");
            false
        });

    if !valid {
        return Err(ErrorResponse {
            status_code: axum::http::StatusCode::BAD_REQUEST,
            error: "invalid_password".to_string(),
            message: "Password saat ini salah.".to_string(),
        });
    }

    // Reject password reuse — the new password must differ from the current one.
    // Without this check a user forced to change their password
    // (require_password_change) could "change" to the same value and clear the
    // flag without actually improving security.
    let same_as_current = state
        .auth_service
        .verify_password(&request.new_password, stored_hash)
        .unwrap_or_else(|e| {
            tracing::warn!(error = %e, "Password verification error during reuse check");
            false
        });
    if same_as_current {
        return Err(ErrorResponse {
            status_code: axum::http::StatusCode::BAD_REQUEST,
            error: "password_reuse".to_string(),
            message: "Password baru tidak boleh sama dengan password saat ini.".to_string(),
        });
    }

    // Update password and clear require_password_change flag
    let update_req = authenc_types::UpdateUserRequest {
        password: Some(request.new_password),
        require_password_change: Some(false),
        ..Default::default()
    };
    state
        .user_service
        .update_user(user_id, update_req)
        .await
        .map_err(password_update_error)?;

    Ok(StatusCode::NO_CONTENT)
}

/// What a failed password update means to the caller.
///
/// A password that breaks the policy is the CALLER's to fix, so it is a 400 that says
/// which rule. It used to fall into the generic arm and answer 500 "Gagal mengubah
/// password.", which tells a person nothing and tells a monitor that the server broke:
/// every policy violation counted as an outage. The IAM admin path already maps it
/// this way (`iam-api/src/error.rs`); this endpoint did not.
fn password_update_error(e: authenc_types::AuthencError) -> ErrorResponse {
    match e {
        authenc_types::AuthencError::ValidationError(rule) => ErrorResponse {
            status_code: axum::http::StatusCode::BAD_REQUEST,
            error: "password_policy".to_string(),
            message: format!("Password baru tidak memenuhi kebijakan: {rule}"),
        },
        other => {
            tracing::error!(error = %other, "Failed to update password");
            ErrorResponse {
                status_code: axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                error: "internal_error".to_string(),
                message: "Gagal mengubah password.".to_string(),
            }
        }
    }
}

/// POST /api/v1/auth/password/reset - Request password reset
pub async fn password_reset_request_handler(
    State(_state): State<Arc<ApiState>>,
    Json(_request): Json<PasswordResetRequest>,
) -> Result<StatusCode, ErrorResponse> {
    // NOTE: No auth required — public endpoint
    // TODO: Implement password reset email flow
    Err(ErrorResponse {
        status_code: axum::http::StatusCode::NOT_IMPLEMENTED,
        error: "not_implemented".to_string(),
        message: "Password reset request endpoint not yet implemented".to_string(),
    })
}

/// POST /api/v1/auth/password/reset/confirm - Confirm password reset
pub async fn password_reset_confirm_handler(
    State(_state): State<Arc<ApiState>>,
    Json(_request): Json<PasswordResetConfirmRequest>,
) -> Result<StatusCode, ErrorResponse> {
    // NOTE: No auth required — uses reset token
    // TODO: Implement password reset confirmation
    Err(ErrorResponse {
        status_code: axum::http::StatusCode::NOT_IMPLEMENTED,
        error: "not_implemented".to_string(),
        message: "Password reset confirm endpoint not yet implemented".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_login_request_deserialization() {
        let json = r#"{"username":"testuser","password":"testpass"}"#;
        let request: LoginRequest = serde_json::from_str(json).unwrap();
        assert_eq!(request.username, "testuser");
        assert_eq!(request.password, "testpass");
        // captcha_token is optional and defaults to None when absent (#49).
        assert!(request.captcha_token.is_none());
    }

    #[test]
    fn test_login_request_with_captcha_token() {
        let json = r#"{"username":"u","password":"p","captcha_token":"3f2504e0-4f89-41d3-9a0c-0305e82c3301"}"#;
        let request: LoginRequest = serde_json::from_str(json).unwrap();
        assert_eq!(
            request.captcha_token.as_deref(),
            Some("3f2504e0-4f89-41d3-9a0c-0305e82c3301")
        );
    }

    #[test]
    fn test_login_response_serialization() {
        let response = LoginResponse {
            access_token: "token123".to_string(),
            refresh_token: "refresh123".to_string(),
            token_type: "Bearer".to_string(),
            expires_in: 900,
            mfa_token: None,
            temp_token: None,
            mfa_required: false,
            mfa_setup_required: false,
            require_password_change: false,
            message: "Login successful".to_string(),
        };
        let json = serde_json::to_string(&response).unwrap();
        assert!(json.contains("access_token"));
        assert!(json.contains("Bearer"));
    }

    #[test]
    fn test_login_request_validation() {
        // Valid request
        let request = LoginRequest {
            username: "user".to_string(),
            password: "password".to_string(),
            realm_id: None,
            captcha_token: None,
        };
        assert!(request.validate().is_ok());

        // Empty username
        let request = LoginRequest {
            username: "".to_string(),
            password: "password".to_string(),
            realm_id: None,
            captcha_token: None,
        };
        assert!(request.validate().is_err());

        // Empty password
        let request = LoginRequest {
            username: "user".to_string(),
            password: "".to_string(),
            realm_id: None,
            captcha_token: None,
        };
        assert!(request.validate().is_err());

        // Over-length username
        let request = LoginRequest {
            username: "a".repeat(256),
            password: "password".to_string(),
            realm_id: None,
            captcha_token: None,
        };
        assert!(request.validate().is_err());

        // Over-length password
        let request = LoginRequest {
            username: "user".to_string(),
            password: "a".repeat(129),
            realm_id: None,
            captcha_token: None,
        };
        assert!(request.validate().is_err());
    }
}

#[cfg(test)]
mod password_update_error_tests {
    use super::*;
    use authenc_types::AuthencError;

    #[test]
    fn a_policy_violation_is_the_callers_400_and_names_the_rule() {
        let r = password_update_error(AuthencError::ValidationError(
            "Password must contain at least one uppercase letter".to_string(),
        ));
        assert_eq!(r.status_code, axum::http::StatusCode::BAD_REQUEST);
        assert_eq!(r.error, "password_policy");
        assert!(r.message.contains("uppercase letter"), "{}", r.message);
    }

    #[test]
    fn anything_else_is_still_a_500_that_does_not_leak_the_cause() {
        let r = password_update_error(AuthencError::ConfigError("db down".to_string()));
        assert_eq!(r.status_code, axum::http::StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(r.error, "internal_error");
        assert!(!r.message.contains("db down"), "{}", r.message);
    }
}

#[cfg(test)]
mod foto_lookup_tests {
    use super::foto_lookup_outcome;
    use authenc_types::AuthencError;

    #[test]
    fn a_successful_empty_lookup_is_authoritative_no_photo() {
        let (foto, authoritative) = foto_lookup_outcome(Ok(None));
        assert_eq!(foto, "");
        assert!(authoritative);
    }

    #[test]
    fn a_service_error_is_a_non_authoritative_fallback() {
        let (foto, authoritative) =
            foto_lookup_outcome(Err(AuthencError::internal("integrasi down")));
        assert_eq!(foto, "");
        assert!(!authoritative);
    }
}
