//! Authenc API Client
//!
//! Type-safe, centralized API client for communicating directly with Authenc REST API.
//! Eliminates the need for layanan-portal by calling authenc-api and authenc-iam-api directly.
//!
//! ## Architecture
//!
//! ```text
//! Portal (WASM) → AuthencApiClient → Authenc REST API
//!                                   ├── /api/v1/auth/*      (authenc-api)
//!                                   ├── /api/v1/oauth2/*    (authenc-api)
//!                                   └── /api/v1/iam/*       (authenc-iam-api)
//!                 └────────────────→ layanan-perlengkapan REST → Authenc gRPC
//!                                       /api/v1/perlengkapan/iam/*
//! ```
//!
//! The second path is where the IAM console is moving, one group of operations at
//! a time (`layanan/authenc/AGENTS.md`): creating a user and the employee lookup
//! are there already.

use serde::{Deserialize, Serialize};

// ─── Constants ───────────────────────────────────────────────────────────────

/// Standard Master Realm ID (all zeros UUID)
pub const MASTER_REALM_ID: &str = "00000000-0000-0000-0000-000000000000";

// ─── Request / Response Types ────────────────────────────────────────────────

/// What an add-only role assignment actually did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOutcome {
    Activated,
    Scheduled,
    Unchanged,
}

/// Satu peran milik pengguna beserta masa berlakunya (`GET /iam/users/{id}/role-grants`), termasuk
/// yang sudah berakhir (`active: false`).
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RoleGrantInfo {
    pub role_id: String,
    pub role: String,
    #[serde(default)]
    pub valid_from: Option<String>,
    #[serde(default)]
    pub valid_until: Option<String>,
    pub active: bool,
}

/// Login request body
#[derive(Clone, Debug, Serialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
    pub realm: String,
    pub captcha_token: Option<String>,
}

/// Login response from authenc
#[derive(Clone, Debug, Deserialize)]
pub struct LoginResponse {
    pub access_token: Option<String>,
    pub temp_token: Option<String>,
    pub refresh_token: Option<String>,
    pub token_type: Option<String>,
    pub expires_in: Option<u64>,
    pub mfa_required: bool,
    pub mfa_setup_required: bool,
    pub message: String,
}

/// Token refresh request
#[derive(Clone, Debug, Serialize)]
pub struct RefreshTokenRequest {
    pub refresh_token: String,
}

/// Token response
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub token_type: String,
    pub expires_in: u64,
    pub refresh_token: Option<String>,
}

/// Current user info
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct UserInfo {
    pub id: String,
    pub username: String,
    pub email: String,
    pub name: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub phone: Option<String>,
    pub avatar: Option<String>,
    /// MySIMKARI photo FILE NAME (not a URL) — build the URL with
    /// `lib_ui::foto_pegawai_url`. Distinct from `avatar`, which is an IAM
    /// concept nothing ever populates.
    #[serde(default)]
    pub foto: Option<String>,
    /// Raw satker (work unit) code
    #[serde(default)]
    pub satker_code: Option<String>,
    /// Nama satuan kerja (resolved from satker_code by the backend)
    pub satuan_kerja: Option<String>,
    pub role: String,
    pub permissions: Vec<String>,
    pub mfa_enabled: bool,
    pub email_verified: bool,
    pub created_at: Option<String>,
}

/// Password change request
#[derive(Clone, Debug, Serialize)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

/// Password reset request
#[derive(Clone, Debug, Serialize)]
pub struct PasswordResetRequest {
    pub email: String,
    pub captcha_token: Option<String>,
}

/// Password reset confirm request
#[derive(Clone, Debug, Serialize)]
pub struct PasswordResetConfirmRequest {
    pub token: String,
    pub new_password: String,
}

// ─── WebAuthn Types ──────────────────────────────────────────────────────────

/// WebAuthn start response (registration or authentication)
///
/// The backend returns `{ challenge: <WebAuthnOptions>, session_id: <String> }`.
/// The `challenge` is passed to the browser WebAuthn API;
/// the `session_id` is sent back in the finish request.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct WebAuthnStartResponse {
    /// WebAuthn options to pass to navigator.credentials.create()/get()
    pub challenge: serde_json::Value,
    /// Session ID for the finish request
    pub session_id: String,
}

/// WebAuthn finish request wrapper
///
/// Sent as the body to register/finish and authenticate/finish endpoints.
#[derive(Clone, Debug, Serialize)]
pub struct WebAuthnFinishRequest {
    /// Session ID from the start response
    pub session_id: String,
    /// Credential/assertion from the browser WebAuthn API
    pub credential: serde_json::Value,
}

/// Registered passkey/credential info
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PasskeyInfo {
    pub id: String,
    pub nickname: Option<String>,
    pub credential_type: String,
    pub created_at: String,
    pub last_used: Option<String>,
    pub aaguid: Option<String>,
    pub is_platform: bool,
}

/// Update passkey nickname
#[derive(Clone, Debug, Serialize)]
pub struct UpdatePasskeyRequest {
    pub nickname: String,
}

// ─── MFA Types ───────────────────────────────────────────────────────────────

/// TOTP enable response
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct TotpEnableResponse {
    pub secret: String,
    pub qr_code_url: String,
    pub backup_codes: Vec<String>,
}

/// TOTP verify request
#[derive(Clone, Debug, Serialize)]
pub struct TotpVerifyRequest {
    pub code: String,
    pub temp_token: Option<String>,
}

// ─── Session Types ───────────────────────────────────────────────────────────

/// Active session info from `GET /api/v1/auth/sessions` (self-service; serde
/// ignores fields the UI doesn't need, e.g. `expires_at`).
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SessionInfo {
    pub id: String,
    pub ip_address: Option<String>,
    pub user_agent: Option<String>,
    pub created_at: String,
    pub last_active: String,
    pub is_current: bool,
}

// ─── IAM Admin Types ─────────────────────────────────────────────────────────

/// IAM User (admin view) — mirrors the backend `UserResponse` field names.
/// The old shape expected `last_login` and required `roles`, neither of
/// which the backend sent, so every `iam_get_user` deserialization failed.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct IamUser {
    pub id: String,
    pub username: String,
    pub email: String,
    /// Full name as MySIMKARI spells it. The two halves below are what accounts
    /// that are not an employee's still have.
    #[serde(default)]
    pub nama: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub enabled: bool,
    pub email_verified: bool,
    pub mfa_enabled: bool,
    pub created_at: String,
    pub last_login_at: Option<String>,
    pub roles: Vec<String>,
    /// Employee number. `None`: the account is not linked to an employee yet.
    #[serde(default)]
    pub nip: Option<String>,
    #[serde(default)]
    pub jabatan: Option<String>,
    #[serde(default)]
    pub phone_number: Option<String>,
    /// MySIMKARI satker code. It decides which data the account can see, so an
    /// empty value is worth showing to the admin rather than hiding.
    #[serde(default)]
    pub satker_code: String,
    /// Only on the detail of one account; absent when MySIMKARI did not answer.
    #[serde(default)]
    pub nama_satker: Option<String>,
}

impl IamUser {
    /// What to call this person on screen: the MySIMKARI name, then the name an
    /// older account was given, then the login name.
    pub fn nama_tampil(&self) -> String {
        let isi = |s: &Option<String>| {
            s.as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        isi(&self.nama)
            .or_else(|| {
                let halves: Vec<_> = [isi(&self.first_name), isi(&self.last_name)]
                    .into_iter()
                    .flatten()
                    .collect();
                (!halves.is_empty()).then(|| halves.join(" "))
            })
            .unwrap_or_else(|| self.username.clone())
    }
}

/// Create user request: which employee, and the first password. Everything else
/// about the account comes from MySIMKARI, on the server.
#[derive(Clone, Debug, Serialize)]
pub struct CreateUserRequest {
    pub nip: String,
    pub password: String,
}

/// One MySIMKARI employee, as returned by the admin NIP lookup.
///
/// For the admin to confirm it is the right person. Nothing here is sent back: the
/// server reads the record again when it creates or links the account.
#[derive(Clone, Debug, Deserialize)]
pub struct PegawaiLookup {
    pub nip: String,
    pub nama: String,
    pub jabatan: String,
    pub pangkat: String,
    pub golongan: String,
    pub satker_code: String,
    pub nama_satker: String,
    pub email: String,
    /// `false`: MySIMKARI has no usable address, and `email` is the stand-in the
    /// account gets instead.
    #[serde(default = "benar")]
    pub email_from_roster: bool,
    pub telepon: String,
    /// MySIMKARI photo file name (not a URL); build it with `foto_pegawai_url`.
    #[serde(default)]
    pub foto: Option<String>,
    pub status: String,
    /// A non-deleted account already carries this NIP, whatever its username.
    pub sudah_terdaftar: bool,
    /// Some account already uses the NIP as its username, even if its stored
    /// NIP differs.
    #[serde(default)]
    pub username_taken: bool,
    /// Number of non-deleted accounts whose stored NIP is this NIP.
    #[serde(default)]
    pub nip_account_count: u32,
    pub user_id: Option<String>,
    /// The account that owns `username = NIP`, when it is not `user_id`.
    #[serde(default)]
    pub username_owner_id: Option<String>,
}

fn benar() -> bool {
    true
}

/// Update user request: what an administrator decides about an account. A field left
/// out is left alone.
#[derive(Clone, Debug, Default, Serialize)]
pub struct UpdateUserRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Make the user choose a new password at the next login.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub require_password_change: Option<bool>,
}

/// OAuth2 Client info (read-only inspection; clients are seeded config)
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ClientInfo {
    pub id: String,
    pub client_id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub client_type: String,
    pub redirect_uris: Vec<String>,
    pub enabled: bool,
    pub created_at: String,
}

/// Role info
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RoleInfo {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub permissions: Vec<String>,
    pub user_count: Option<u64>,
    pub created_at: String,
}

/// Audit log entry
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AuditLogEntry {
    pub id: String,
    pub event_type: String,
    pub user_id: Option<String>,
    pub username: Option<String>,
    /// Akun yang terkena peristiwa (berbeda dari pelaku): peristiwa otomatis dicatat tanpa pelaku.
    #[serde(default)]
    pub target_user_id: Option<String>,
    #[serde(default)]
    pub target_username: Option<String>,
    pub ip_address: Option<String>,
    pub details: Option<String>,
    pub realm: Option<String>,
    pub timestamp: String,
    pub success: bool,
}

/// Isi permintaan penetapan peran. Mengubah masa berlaku peran yang SUDAH ada memakai mode `expiry_only`:
/// server mempertahankan awal yang tersimpan di basis data dan memvalidasi masa berlaku baru terhadapnya dalam
/// transaksi yang sama (salinan awal di layar bisa basi bila admin lain mengubah peran itu di tab lain).
/// Penetapan baru tak membawa awal: `valid_until` saja (sementara), atau mode tambah-saja (permanen).
pub fn assign_role_body(valid_until: Option<&str>, timpa: bool) -> serde_json::Value {
    match (valid_until, timpa) {
        (Some(batas), true) => serde_json::json!({ "mode": "expiry_only", "valid_until": batas }),
        (None, true) => serde_json::json!({ "mode": "expiry_only" }),
        (Some(batas), false) => serde_json::json!({ "valid_until": batas }),
        (None, false) => serde_json::json!({ "mode": "add_only" }),
    }
}

#[cfg(test)]
mod assign_role_body_tests {
    use super::assign_role_body;
    use serde_json::json;

    #[test]
    fn editing_an_existing_grant_never_sends_a_start_date() {
        assert_eq!(
            assign_role_body(Some("2027-01-10T00:00:00Z"), true),
            json!({"mode": "expiry_only", "valid_until": "2027-01-10T00:00:00Z"})
        );
        assert_eq!(
            assign_role_body(None, true),
            json!({"mode": "expiry_only"}),
            "tanpa batas = permanen, awalnya tetap"
        );
    }

    #[test]
    fn a_new_grant_keeps_the_old_shapes() {
        assert_eq!(
            assign_role_body(Some("2027-01-10T00:00:00Z"), false),
            json!({"valid_until": "2027-01-10T00:00:00Z"})
        );
        assert_eq!(assign_role_body(None, false), json!({"mode": "add_only"}));
    }
}

/// Audit log query params
#[derive(Clone, Debug, Serialize)]
pub struct AuditLogQuery {
    pub event_type: Option<String>,
    pub user_id: Option<String>,
    /// Username atau ID akun, sebagai pelaku maupun akun yang terkena peristiwa.
    pub akun: Option<String>,
    pub from_date: Option<String>,
    pub to_date: Option<String>,
    pub page: Option<u32>,
    pub per_page: Option<u32>,
}

/// Admin statistics
/// Subset of the backend `SystemStats` the admin overview renders
/// (serde ignores the extra fields the backend also reports).
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct AdminStats {
    pub total_users: u64,
    pub active_users: u64,
    pub total_sessions: u64,
    pub active_sessions: u64,
    pub total_clients: u64,
}

/// Paginated response wrapper
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PaginatedResponse<T> {
    pub data: Vec<T>,
    pub total: u64,
    pub page: u32,
    pub per_page: u32,
    pub total_pages: u32,
}

/// Generic API error
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ApiError {
    pub error: String,
    pub message: String,
    pub status: Option<u16>,
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

// ─── API Client ──────────────────────────────────────────────────────────────

/// Centralized Authenc API Client
///
/// Provides type-safe, grouped methods for all Authenc REST API endpoints.
/// Communicates directly with authenc-api and authenc-iam-api without layanan-portal proxy.
#[derive(Clone, Debug)]
pub struct AuthencApiClient {
    #[allow(dead_code)]
    base_url: String,
}

impl Default for AuthencApiClient {
    fn default() -> Self {
        Self::new()
    }
}

impl AuthencApiClient {
    /// Create a new API client using the current origin
    pub fn new() -> Self {
        let base_url = {
            #[cfg(target_arch = "wasm32")]
            {
                web_sys::window()
                    .and_then(|w| w.location().origin().ok())
                    .unwrap_or_else(|| "http://localhost:3000".to_string())
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                "http://localhost:3000".to_string()
            }
        };
        Self { base_url }
    }

    /// Create client with custom base URL
    pub fn with_base_url(base_url: &str) -> Self {
        Self {
            base_url: base_url.to_string(),
        }
    }

    /// Get the stored JWT token from localStorage.
    ///
    /// Uses the canonical `auth_token` key shared across all microfrontends
    /// (Portal `AuthService`, Perlengkapan `api/client.rs`, `lib_ui` hooks).
    #[allow(dead_code)]
    fn get_token() -> Option<String> {
        #[cfg(target_arch = "wasm32")]
        {
            web_sys::window()
                .and_then(|w| w.local_storage().ok().flatten())
                .and_then(|s| s.get_item("auth_token").ok().flatten())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            None
        }
    }

    // ─── Internal HTTP helpers ───────────────────────────────────────────────

    #[cfg(target_arch = "wasm32")]
    async fn get(&self, path: &str) -> Result<gloo_net::http::Response, String> {
        let url = format!("{}{}", self.base_url, path);
        let mut req = gloo_net::http::Request::get(&url);
        if let Some(token) = Self::get_token() {
            req = req.header("Authorization", &format!("Bearer {}", token));
        }
        req.send()
            .await
            .map_err(|e| format!("Network error: {}", e))
    }

    #[cfg(target_arch = "wasm32")]
    async fn post<T: Serialize>(
        &self,
        path: &str,
        body: &T,
    ) -> Result<gloo_net::http::Response, String> {
        let url = format!("{}{}", self.base_url, path);
        let mut req =
            gloo_net::http::Request::post(&url).header("Content-Type", "application/json");
        if let Some(token) = Self::get_token() {
            req = req.header("Authorization", &format!("Bearer {}", token));
        }
        req.json(body)
            .map_err(|e| format!("Serialization error: {}", e))?
            .send()
            .await
            .map_err(|e| format!("Network error: {}", e))
    }

    #[cfg(target_arch = "wasm32")]
    async fn put<T: Serialize>(
        &self,
        path: &str,
        body: &T,
    ) -> Result<gloo_net::http::Response, String> {
        let url = format!("{}{}", self.base_url, path);
        let mut req = gloo_net::http::Request::put(&url).header("Content-Type", "application/json");
        if let Some(token) = Self::get_token() {
            req = req.header("Authorization", &format!("Bearer {}", token));
        }
        req.json(body)
            .map_err(|e| format!("Serialization error: {}", e))?
            .send()
            .await
            .map_err(|e| format!("Network error: {}", e))
    }

    #[cfg(target_arch = "wasm32")]
    async fn patch<T: Serialize>(
        &self,
        path: &str,
        body: &T,
    ) -> Result<gloo_net::http::Response, String> {
        let url = format!("{}{}", self.base_url, path);
        let mut req =
            gloo_net::http::Request::patch(&url).header("Content-Type", "application/json");
        if let Some(token) = Self::get_token() {
            req = req.header("Authorization", &format!("Bearer {}", token));
        }
        req.json(body)
            .map_err(|e| format!("Serialization error: {}", e))?
            .send()
            .await
            .map_err(|e| format!("Network error: {}", e))
    }

    #[cfg(target_arch = "wasm32")]
    async fn delete(&self, path: &str) -> Result<gloo_net::http::Response, String> {
        let url = format!("{}{}", self.base_url, path);
        let mut req = gloo_net::http::Request::delete(&url);
        if let Some(token) = Self::get_token() {
            req = req.header("Authorization", &format!("Bearer {}", token));
        }
        req.send()
            .await
            .map_err(|e| format!("Network error: {}", e))
    }

    /// Parse a JSON response or return error
    #[cfg(target_arch = "wasm32")]
    async fn parse_response<T: serde::de::DeserializeOwned>(
        resp: gloo_net::http::Response,
    ) -> Result<T, String> {
        if resp.ok() {
            resp.json::<T>()
                .await
                .map_err(|e| format!("Parse error: {}", e))
        } else {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            Err(format!("HTTP {}: {}", status, body))
        }
    }

    /// Parse a `layanan-perlengkapan` answer: the same errors as
    /// [`Self::parse_response`], the data inside that service's envelope.
    #[cfg(target_arch = "wasm32")]
    async fn parse_perlengkapan<T: serde::de::DeserializeOwned>(
        resp: gloo_net::http::Response,
    ) -> Result<T, String> {
        let envelope: super::api::PerlengkapanResponse<T> = Self::parse_response(resp).await?;
        envelope.into_data()
    }

    /// Check if response is successful (for empty-body responses)
    #[cfg(target_arch = "wasm32")]
    async fn check_ok(resp: gloo_net::http::Response) -> Result<(), String> {
        if resp.ok() {
            Ok(())
        } else {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            Err(format!("HTTP {}: {}", status, body))
        }
    }

    // ═════════════════════════════════════════════════════════════════════════
    // Authentication endpoints (/api/v1/auth/)
    // ═════════════════════════════════════════════════════════════════════════

    /// Login with username/password
    #[cfg(target_arch = "wasm32")]
    pub async fn login(&self, req: &LoginRequest) -> Result<LoginResponse, String> {
        let resp = self.post("/api/v1/auth/login", req).await?;
        Self::parse_response(resp).await
    }

    /// Logout (invalidate session)
    #[cfg(target_arch = "wasm32")]
    pub async fn logout(&self) -> Result<(), String> {
        let resp = self
            .post("/api/v1/auth/logout", &serde_json::json!({}))
            .await?;
        Self::check_ok(resp).await
    }

    /// Refresh access token
    #[cfg(target_arch = "wasm32")]
    pub async fn refresh_token(&self, req: &RefreshTokenRequest) -> Result<TokenResponse, String> {
        let resp = self.post("/api/v1/auth/refresh", req).await?;
        Self::parse_response(resp).await
    }

    /// Get current user info
    #[cfg(target_arch = "wasm32")]
    pub async fn get_me(&self) -> Result<UserInfo, String> {
        let resp = self.get("/api/v1/auth/me").await?;
        Self::parse_response(resp).await
    }

    // ═════════════════════════════════════════════════════════════════════════
    // WebAuthn/Passkey endpoints (/api/v1/auth/webauthn/)
    // ═════════════════════════════════════════════════════════════════════════

    /// Start passkey registration — returns WebAuthn options + session ID
    #[cfg(target_arch = "wasm32")]
    pub async fn webauthn_register_start(&self) -> Result<WebAuthnStartResponse, String> {
        let resp = self
            .post(
                "/api/v1/auth/webauthn/register/start",
                &serde_json::json!({}),
            )
            .await?;
        Self::parse_response(resp).await
    }

    /// Finish passkey registration — sends session_id + browser credential.
    ///
    /// Success is the status, not the body. The server answers `{id,
    /// credential_id, message}`, while this used to parse a whole `PasskeyInfo`
    /// (type, timestamps, authenticator data) that the endpoint has never sent,
    /// so every registration the server accepted was reported to the user as a
    /// failure, the list was not refreshed, and the natural reaction, registering
    /// again, stored a duplicate.
    #[cfg(target_arch = "wasm32")]
    pub async fn webauthn_register_finish(
        &self,
        session_id: &str,
        credential: &serde_json::Value,
    ) -> Result<(), String> {
        let body = WebAuthnFinishRequest {
            session_id: session_id.to_string(),
            credential: credential.clone(),
        };
        let resp = self
            .post("/api/v1/auth/webauthn/register/finish", &body)
            .await?;
        Self::check_ok(resp).await
    }

    /// Start passkey authentication — returns WebAuthn options + session ID
    #[cfg(target_arch = "wasm32")]
    pub async fn webauthn_authenticate_start(&self) -> Result<WebAuthnStartResponse, String> {
        let resp = self
            .post(
                "/api/v1/auth/webauthn/authenticate/start",
                &serde_json::json!({}),
            )
            .await?;
        Self::parse_response(resp).await
    }

    /// Finish passkey authentication — sends session_id + browser assertion
    #[cfg(target_arch = "wasm32")]
    pub async fn webauthn_authenticate_finish(
        &self,
        session_id: &str,
        assertion: &serde_json::Value,
    ) -> Result<TokenResponse, String> {
        let body = WebAuthnFinishRequest {
            session_id: session_id.to_string(),
            credential: assertion.clone(),
        };
        let resp = self
            .post("/api/v1/auth/webauthn/authenticate/finish", &body)
            .await?;
        Self::parse_response(resp).await
    }

    /// List registered passkeys
    #[cfg(target_arch = "wasm32")]
    pub async fn webauthn_list_credentials(&self) -> Result<Vec<PasskeyInfo>, String> {
        let resp = self.get("/api/v1/auth/webauthn/credentials").await?;
        Self::parse_response(resp).await
    }

    /// Delete a passkey
    #[cfg(target_arch = "wasm32")]
    pub async fn webauthn_delete_credential(&self, id: &str) -> Result<(), String> {
        let resp = self
            .delete(&format!("/api/v1/auth/webauthn/credentials/{}", id))
            .await?;
        Self::check_ok(resp).await
    }

    /// Update a passkey nickname
    #[cfg(target_arch = "wasm32")]
    pub async fn webauthn_update_credential(
        &self,
        id: &str,
        req: &UpdatePasskeyRequest,
    ) -> Result<(), String> {
        let resp = self
            .patch(&format!("/api/v1/auth/webauthn/credentials/{}", id), req)
            .await?;
        Self::check_ok(resp).await
    }

    // ═════════════════════════════════════════════════════════════════════════
    // TOTP / MFA endpoints (/api/v1/auth/totp/)
    // ═════════════════════════════════════════════════════════════════════════

    /// Enable TOTP MFA
    #[cfg(target_arch = "wasm32")]
    pub async fn totp_enable(&self) -> Result<TotpEnableResponse, String> {
        let resp = self
            .post("/api/v1/auth/totp/enable", &serde_json::json!({}))
            .await?;
        Self::parse_response(resp).await
    }

    /// Disable TOTP MFA
    #[cfg(target_arch = "wasm32")]
    pub async fn totp_disable(&self) -> Result<(), String> {
        let resp = self
            .post("/api/v1/auth/totp/disable", &serde_json::json!({}))
            .await?;
        Self::check_ok(resp).await
    }

    /// Verify TOTP code
    #[cfg(target_arch = "wasm32")]
    pub async fn totp_verify(&self, req: &TotpVerifyRequest) -> Result<TokenResponse, String> {
        let resp = self.post("/api/v1/auth/totp/verify", req).await?;
        Self::parse_response(resp).await
    }

    // ═════════════════════════════════════════════════════════════════════════
    // Profile & Self-Service endpoints
    // ═════════════════════════════════════════════════════════════════════════

    /// Change password
    #[cfg(target_arch = "wasm32")]
    pub async fn change_password(&self, req: &ChangePasswordRequest) -> Result<(), String> {
        let resp = self.post("/api/v1/auth/me/password", req).await?;
        Self::check_ok(resp).await
    }

    /// Request password reset
    #[cfg(target_arch = "wasm32")]
    pub async fn request_password_reset(&self, req: &PasswordResetRequest) -> Result<(), String> {
        let resp = self.post("/api/v1/auth/password/reset", req).await?;
        Self::check_ok(resp).await
    }

    /// Confirm password reset
    #[cfg(target_arch = "wasm32")]
    pub async fn confirm_password_reset(
        &self,
        req: &PasswordResetConfirmRequest,
    ) -> Result<(), String> {
        let resp = self
            .post("/api/v1/auth/password/reset/confirm", req)
            .await?;
        Self::check_ok(resp).await
    }

    // ═════════════════════════════════════════════════════════════════════════
    // Session management endpoints
    // ═════════════════════════════════════════════════════════════════════════

    /// List the caller's own active sessions (self-service, REQ-PORTAL-008).
    #[cfg(target_arch = "wasm32")]
    pub async fn list_sessions(&self) -> Result<Vec<SessionInfo>, String> {
        #[derive(Deserialize)]
        struct ListSessionsResponse {
            sessions: Vec<SessionInfo>,
        }
        let resp = self.get("/api/v1/auth/sessions").await?;
        Self::parse_response::<ListSessionsResponse>(resp)
            .await
            .map(|r| r.sessions)
    }

    /// Terminate one of the caller's OTHER sessions (the current session ends
    /// via logout).
    #[cfg(target_arch = "wasm32")]
    pub async fn terminate_session(&self, session_id: &str) -> Result<(), String> {
        let resp = self
            .delete(&format!("/api/v1/auth/sessions/{}", session_id))
            .await?;
        Self::check_ok(resp).await
    }

    // ═════════════════════════════════════════════════════════════════════════
    // IAM Admin: User Management (/api/v1/iam/users/)
    // ═════════════════════════════════════════════════════════════════════════

    /// List users
    #[cfg(target_arch = "wasm32")]
    pub async fn iam_list_users(
        &self,
        page: u32,
        per_page: u32,
        search: Option<&str>,
    ) -> Result<PaginatedResponse<IamUser>, String> {
        let mut path = format!("/api/v1/iam/users?page={}&per_page={}", page, per_page);
        if let Some(q) = search {
            path.push_str(&format!("&search={}", urlencoding::encode(q)));
        }
        let resp = self.get(&path).await?;
        Self::parse_response(resp).await
    }

    /// Create user.
    ///
    /// Through the domain backend, which calls Authenc over gRPC; Authenc has no
    /// REST route for this. The rest of the IAM console still calls Authenc's
    /// `/api/v1/iam/*`; see `layanan/authenc/AGENTS.md`.
    #[cfg(target_arch = "wasm32")]
    pub async fn iam_create_user(&self, req: &CreateUserRequest) -> Result<IamUser, String> {
        let resp = self.post("/api/v1/perlengkapan/iam/users", req).await?;
        Self::parse_perlengkapan(resp).await
    }

    /// Look up one employee by NIP before creating the account. Exact match
    /// only; the backend refuses to search by name so the national roster
    /// cannot be paged through from this form.
    ///
    /// Trust boundary: the same path as [`Self::iam_create_user`]. The domain
    /// backend only forwards this session's token; Authenc decides whether it
    /// belongs to an IAM administrator, reads the roster and audits the lookup.
    /// The portal never calls integrasi.
    #[cfg(target_arch = "wasm32")]
    pub async fn iam_lookup_pegawai(&self, nip: &str) -> Result<PegawaiLookup, String> {
        // The NIP goes in the body, not the URL: the portal proxy logs request
        // lines, and an employee number is personal data.
        let resp = self
            .post(
                "/api/v1/perlengkapan/iam/pegawai/lookup",
                &serde_json::json!({ "nip": nip.trim() }),
            )
            .await?;
        Self::parse_perlengkapan(resp).await
    }

    /// Copy an employee's current MySIMKARI data into an account. `nip` names the
    /// employee when the account is being linked; `None` keeps the one it has.
    #[cfg(target_arch = "wasm32")]
    pub async fn iam_sync_user(&self, id: &str, nip: Option<&str>) -> Result<IamUser, String> {
        let resp = self
            .post(
                &format!("/api/v1/perlengkapan/iam/users/{id}/mysimkari"),
                &serde_json::json!({ "nip": nip }),
            )
            .await?;
        Self::parse_perlengkapan(resp).await
    }

    /// Get user by ID
    #[cfg(target_arch = "wasm32")]
    pub async fn iam_get_user(&self, id: &str) -> Result<IamUser, String> {
        let resp = self.get(&format!("/api/v1/iam/users/{}", id)).await?;
        Self::parse_response(resp).await
    }

    /// Get client by ID
    #[cfg(target_arch = "wasm32")]
    pub async fn iam_get_client(&self, id: &str) -> Result<ClientInfo, String> {
        let resp = self.get(&format!("/api/v1/iam/clients/{}", id)).await?;
        Self::parse_response(resp).await
    }

    /// Update user
    #[cfg(target_arch = "wasm32")]
    pub async fn iam_update_user(
        &self,
        id: &str,
        req: &UpdateUserRequest,
    ) -> Result<IamUser, String> {
        let resp = self.put(&format!("/api/v1/iam/users/{}", id), req).await?;
        Self::parse_response(resp).await
    }

    /// Delete user
    #[cfg(target_arch = "wasm32")]
    pub async fn iam_delete_user(&self, id: &str) -> Result<(), String> {
        let resp = self.delete(&format!("/api/v1/iam/users/{}", id)).await?;
        Self::check_ok(resp).await
    }

    /// Set a new password for the user (admin). The backend requires the new
    /// password in the body (`ResetPasswordRequest { new_password }`); the old
    /// call sent `{}` and always came back 422.
    #[cfg(target_arch = "wasm32")]
    pub async fn iam_reset_user_password(
        &self,
        id: &str,
        new_password: &str,
    ) -> Result<(), String> {
        let resp = self
            .post(
                &format!("/api/v1/iam/users/{}/password/reset", id),
                &serde_json::json!({ "new_password": new_password }),
            )
            .await?;
        Self::check_ok(resp).await
    }

    /// Daftar peran satu pengguna beserta masa berlakunya (permanen, sementara, terjadwal, berakhir).
    #[cfg(target_arch = "wasm32")]
    pub async fn iam_list_role_grants(&self, user_id: &str) -> Result<Vec<RoleGrantInfo>, String> {
        let resp = self
            .get(&format!("/api/v1/iam/users/{}/role-grants", user_id))
            .await?;
        Self::parse_response(resp).await
    }

    /// Tetapkan peran. `valid_until` = batas peran sementara (RFC 3339); `None` = permanen.
    /// `timpa = false` hanya membuat peran yang belum ada (yang sudah ada, termasuk yang terjadwal,
    /// tak diubah); `timpa = true` menulis ulang masanya, dipakai untuk mengubah permanen menjadi
    /// sementara atau sebaliknya.
    #[cfg(target_arch = "wasm32")]
    pub async fn iam_assign_role(
        &self,
        user_id: &str,
        role_id: &str,
        valid_until: Option<&str>,
        timpa: bool,
    ) -> Result<AssignOutcome, String> {
        // Penetapan menulis ulang KEDUA tanggal. Mengubah masa berlaku tanpa mengirim awal yang sudah ada
        // membuat peran yang dijadwalkan langsung aktif (awalnya jadi kosong); pemanggil meneruskan awal
        // yang tersimpan lewat `valid_from`.
        let badan = assign_role_body(valid_until, timpa);
        let resp = self
            .post(
                &format!("/api/v1/iam/users/{}/roles/{}", user_id, role_id),
                &badan,
            )
            .await?;
        let outcome = match resp.headers().get("x-role-assignment").as_deref() {
            Some("scheduled") => AssignOutcome::Scheduled,
            Some("unchanged") => AssignOutcome::Unchanged,
            _ => AssignOutcome::Activated,
        };
        Self::check_ok(resp).await?;
        Ok(outcome)
    }

    /// Remove role from user
    #[cfg(target_arch = "wasm32")]
    pub async fn iam_remove_role(&self, user_id: &str, role_id: &str) -> Result<(), String> {
        let resp = self
            .delete(&format!("/api/v1/iam/users/{}/roles/{}", user_id, role_id))
            .await?;
        Self::check_ok(resp).await
    }

    // ═════════════════════════════════════════════════════════════════════════
    // IAM Admin: Client Inspection (/api/v1/iam/clients/, read-only)
    // ═════════════════════════════════════════════════════════════════════════

    /// List OAuth2 clients
    #[cfg(target_arch = "wasm32")]
    pub async fn iam_list_clients(&self) -> Result<Vec<ClientInfo>, String> {
        let resp = self.get("/api/v1/iam/clients").await?;
        Self::parse_response(resp).await
    }

    // ═════════════════════════════════════════════════════════════════════════
    // IAM Admin: Role Listing (/api/v1/iam/roles)
    // ═════════════════════════════════════════════════════════════════════════

    /// List roles
    #[cfg(target_arch = "wasm32")]
    pub async fn iam_list_roles(&self) -> Result<Vec<RoleInfo>, String> {
        let resp = self.get("/api/v1/iam/roles").await?;
        Self::parse_response(resp).await
    }

    // ═════════════════════════════════════════════════════════════════════════
    // IAM Admin: Audit Logs (/api/v1/iam/audit-logs/)
    // ═════════════════════════════════════════════════════════════════════════

    /// Query audit logs
    #[cfg(target_arch = "wasm32")]
    pub async fn iam_query_audit_logs(
        &self,
        query: &AuditLogQuery,
    ) -> Result<PaginatedResponse<AuditLogEntry>, String> {
        let mut path = String::from("/api/v1/iam/audit-logs?");
        if let Some(ref et) = query.event_type {
            path.push_str(&format!("event_type={}&", urlencoding::encode(et)));
        }
        if let Some(ref uid) = query.user_id {
            path.push_str(&format!("user_id={}&", urlencoding::encode(uid)));
        }
        if let Some(ref akun) = query.akun {
            path.push_str(&format!("akun={}&", urlencoding::encode(akun)));
        }
        if let Some(ref from) = query.from_date {
            path.push_str(&format!("from_date={}&", urlencoding::encode(from)));
        }
        if let Some(ref to) = query.to_date {
            path.push_str(&format!("to_date={}&", urlencoding::encode(to)));
        }
        if let Some(p) = query.page {
            path.push_str(&format!("page={}&", p));
        }
        if let Some(pp) = query.per_page {
            path.push_str(&format!("per_page={}&", pp));
        }
        // Remove trailing &
        if path.ends_with('&') {
            path.pop();
        }
        let resp = self.get(&path).await?;
        Self::parse_response(resp).await
    }

    /// Export audit logs (returns CSV/JSON text)
    #[cfg(target_arch = "wasm32")]
    pub async fn iam_export_audit_logs(&self, format: &str) -> Result<String, String> {
        let resp = self
            .get(&format!("/api/v1/iam/audit-logs/export?format={}", format))
            .await?;
        if resp.ok() {
            resp.text().await.map_err(|e| format!("Read error: {}", e))
        } else {
            let status = resp.status();
            Err(format!("HTTP {}", status))
        }
    }

    // ═════════════════════════════════════════════════════════════════════════
    // IAM Admin: Dashboard & Stats (/api/v1/iam/admin/)
    // ═════════════════════════════════════════════════════════════════════════

    /// Get admin statistics
    #[cfg(target_arch = "wasm32")]
    pub async fn iam_admin_stats(&self) -> Result<AdminStats, String> {
        let resp = self.get("/api/v1/iam/admin/stats").await?;
        Self::parse_response(resp).await
    }

    // ═════════════════════════════════════════════════════════════════════════
    // Non-WASM stubs (for compilation in non-WASM targets)
    // ═════════════════════════════════════════════════════════════════════════

    #[cfg(not(target_arch = "wasm32"))]
    pub async fn login(&self, _req: &LoginRequest) -> Result<LoginResponse, String> {
        Ok(LoginResponse {
            access_token: Some("mock_token".to_string()),
            temp_token: None,
            refresh_token: Some("mock_refresh".to_string()),
            token_type: Some("Bearer".to_string()),
            expires_in: Some(3600),
            mfa_required: false,
            mfa_setup_required: false,
            message: "Mock login".to_string(),
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub async fn logout(&self) -> Result<(), String> {
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub async fn refresh_token(&self, _req: &RefreshTokenRequest) -> Result<TokenResponse, String> {
        Ok(TokenResponse {
            access_token: "mock_token".to_string(),
            token_type: "Bearer".to_string(),
            expires_in: 3600,
            refresh_token: Some("mock_refresh".to_string()),
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub async fn get_me(&self) -> Result<UserInfo, String> {
        Ok(UserInfo {
            id: "mock-id".to_string(),
            username: "admin".to_string(),
            email: "admin@kejaksaan.go.id".to_string(),
            name: Some("Admin User".to_string()),
            first_name: Some("Admin".to_string()),
            last_name: Some("User".to_string()),
            phone: None,
            avatar: None,
            // A file name, matching the shape the real `/auth/me` returns —
            // not a URL and not an empty string, both of which would let a
            // consumer that mishandles either pass against this stub.
            foto: Some("mock-pasfoto.jpg".to_string()),
            satker_code: Some("0100000".to_string()),
            satuan_kerja: Some("Bagian Umum".to_string()),
            role: "admin".to_string(),
            permissions: vec!["admin:*".to_string()],
            mfa_enabled: false,
            email_verified: true,
            created_at: None,
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub async fn webauthn_register_start(&self) -> Result<WebAuthnStartResponse, String> {
        Ok(WebAuthnStartResponse {
            challenge: serde_json::json!({}),
            session_id: "mock-session".to_string(),
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn webauthn_register_finish(
        &self,
        _sid: &str,
        _c: &serde_json::Value,
    ) -> Result<(), String> {
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn webauthn_authenticate_start(&self) -> Result<WebAuthnStartResponse, String> {
        Ok(WebAuthnStartResponse {
            challenge: serde_json::json!({}),
            session_id: "mock-session".to_string(),
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn webauthn_authenticate_finish(
        &self,
        _sid: &str,
        _a: &serde_json::Value,
    ) -> Result<TokenResponse, String> {
        Ok(TokenResponse {
            access_token: "mock".to_string(),
            token_type: "Bearer".to_string(),
            expires_in: 3600,
            refresh_token: None,
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn webauthn_list_credentials(&self) -> Result<Vec<PasskeyInfo>, String> {
        Ok(vec![])
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn webauthn_delete_credential(&self, _id: &str) -> Result<(), String> {
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn webauthn_update_credential(
        &self,
        _id: &str,
        _r: &UpdatePasskeyRequest,
    ) -> Result<(), String> {
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn totp_enable(&self) -> Result<TotpEnableResponse, String> {
        Ok(TotpEnableResponse {
            secret: "mock".to_string(),
            qr_code_url: "mock".to_string(),
            backup_codes: vec![],
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn totp_disable(&self) -> Result<(), String> {
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn totp_verify(&self, _r: &TotpVerifyRequest) -> Result<TokenResponse, String> {
        Ok(TokenResponse {
            access_token: "mock".to_string(),
            token_type: "Bearer".to_string(),
            expires_in: 3600,
            refresh_token: None,
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn change_password(&self, _r: &ChangePasswordRequest) -> Result<(), String> {
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn request_password_reset(&self, _r: &PasswordResetRequest) -> Result<(), String> {
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn confirm_password_reset(
        &self,
        _r: &PasswordResetConfirmRequest,
    ) -> Result<(), String> {
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn list_sessions(&self) -> Result<Vec<SessionInfo>, String> {
        Ok(vec![])
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn terminate_session(&self, _id: &str) -> Result<(), String> {
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn iam_list_users(
        &self,
        _p: u32,
        _pp: u32,
        _s: Option<&str>,
    ) -> Result<PaginatedResponse<IamUser>, String> {
        Ok(PaginatedResponse {
            data: vec![],
            total: 0,
            page: 1,
            per_page: 20,
            total_pages: 0,
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn iam_create_user(&self, _r: &CreateUserRequest) -> Result<IamUser, String> {
        Ok(IamUser {
            id: "mock".to_string(),
            username: "mock".to_string(),
            email: "mock@test.com".to_string(),
            nama: None,
            first_name: None,
            last_name: None,
            enabled: true,
            email_verified: false,
            mfa_enabled: false,
            created_at: "2026-01-01".to_string(),
            last_login_at: None,
            roles: vec![],
            nip: None,
            jabatan: None,
            phone_number: None,
            satker_code: String::new(),
            nama_satker: None,
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn iam_lookup_pegawai(&self, _nip: &str) -> Result<PegawaiLookup, String> {
        Err("lookup pegawai hanya tersedia di browser".to_string())
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn iam_sync_user(&self, id: &str, _nip: Option<&str>) -> Result<IamUser, String> {
        self.iam_get_user(id).await
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn iam_get_user(&self, _id: &str) -> Result<IamUser, String> {
        self.iam_create_user(&CreateUserRequest {
            nip: "mock".to_string(),
            password: "mock".to_string(),
        })
        .await
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn iam_update_user(
        &self,
        _id: &str,
        _r: &UpdateUserRequest,
    ) -> Result<IamUser, String> {
        self.iam_get_user("mock").await
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn iam_delete_user(&self, _id: &str) -> Result<(), String> {
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn iam_reset_user_password(
        &self,
        _id: &str,
        _new_password: &str,
    ) -> Result<(), String> {
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn iam_assign_role(
        &self,
        _uid: &str,
        _rid: &str,
        _valid_until: Option<&str>,
        _timpa: bool,
    ) -> Result<AssignOutcome, String> {
        Ok(AssignOutcome::Activated)
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn iam_list_role_grants(&self, _uid: &str) -> Result<Vec<RoleGrantInfo>, String> {
        Ok(vec![])
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn iam_remove_role(&self, _uid: &str, _rid: &str) -> Result<(), String> {
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn iam_list_clients(&self) -> Result<Vec<ClientInfo>, String> {
        Ok(vec![])
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn iam_list_roles(&self) -> Result<Vec<RoleInfo>, String> {
        Ok(vec![])
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub async fn iam_get_client(&self, id: &str) -> Result<ClientInfo, String> {
        Ok(ClientInfo {
            id: id.to_string(),
            client_id: "mock_client".to_string(),
            name: None,
            description: None,
            client_type: "public".to_string(),
            redirect_uris: vec![],
            enabled: true,
            created_at: "2026-01-01".to_string(),
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub async fn iam_query_audit_logs(
        &self,
        _q: &AuditLogQuery,
    ) -> Result<PaginatedResponse<AuditLogEntry>, String> {
        Ok(PaginatedResponse {
            data: vec![],
            total: 0,
            page: 1,
            per_page: 20,
            total_pages: 0,
        })
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn iam_export_audit_logs(&self, _f: &str) -> Result<String, String> {
        Ok(String::new())
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn iam_admin_stats(&self) -> Result<AdminStats, String> {
        Ok(AdminStats {
            total_users: 0,
            active_users: 0,
            total_sessions: 0,
            active_sessions: 0,
            total_clients: 0,
        })
    }
}
