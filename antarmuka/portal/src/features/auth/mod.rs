//! Authentication types and service
//!
//! Provides authentication state management and user session handling

pub mod policy_step;

use serde::{Deserialize, Serialize};

/// Authentication state
#[derive(Clone, Debug, PartialEq)]
pub enum AuthState {
    /// User is not authenticated
    LoggedOut,
    /// User is authenticated
    LoggedIn,
    /// Authentication in progress
    Authenticating,
}

/// User session data
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub struct UserSession {
    /// User's unique identifier
    pub id: String,
    /// User's login username
    pub username: String,
    /// User's role in the system
    pub role: UserRole,
    /// User's display name
    pub name: String,
    /// User's email
    pub email: String,
    /// Profile picture URL
    pub avatar: Option<String>,
    /// NIP (Nomor Induk Pegawai)
    pub nip: Option<String>,
    /// Jabatan (position/title)
    pub jabatan: Option<String>,
    /// Kode Satker (work unit code)
    pub satker_code: Option<String>,
    /// Nama satuan kerja
    pub satuan_kerja: String,
    /// CAPTCHA validation status
    pub captcha_validated: bool,
    /// MFA enabled status
    pub mfa_enabled: bool,
    /// MFA setup required (true if user needs to setup MFA)
    pub mfa_setup_required: bool,
    /// Whether user must change password before using the system
    #[serde(default)]
    pub require_password_change: bool,
    /// Session creation timestamp
    pub created_at: Option<String>,
    /// JWT access token
    pub access_token: Option<String>,
    /// JWT refresh token
    pub refresh_token: Option<String>,
    /// Token expiration timestamp (Unix timestamp)
    pub expires_at: Option<i64>,
    /// Realm roles from the token (`realm_access.roles`).
    ///
    /// Named `roles`, not `permissions`: this list holds Keycloak-style role
    /// names (`admin`, `validator_pusat`, …), never permission strings. The
    /// old name invited callers to test it against a permission vocabulary
    /// that does not exist in this system, which is why `has_permission`
    /// could never match anything and `MenuVisibility::AnyPermission` never
    /// fired. The `alias` keeps a session persisted before the rename
    /// loadable, so no user is silently logged out by the upgrade.
    #[serde(default, alias = "permissions")]
    pub roles: Vec<String>,
    /// Every role the user is *assigned* (`assigned_roles` claim). Display only —
    /// authority is `roles`, which the server derives. The Portal applies whatever
    /// access the token carries and offers no control to act as another role;
    /// switching, when the issuer enforces a single active role, is done from the
    /// Perlengkapan profile menu.
    #[serde(default)]
    pub assigned_roles: Vec<String>,
    /// The role this session currently acts as (`active_role` claim).
    #[serde(default)]
    pub active_role: Option<String>,
    /// The token was adopted from the other app and its remaining life is unknown, so it must be
    /// renewed at once. Kept apart from `expires_at` (the validity deadline): shortening the validity
    /// to force a renewal signed the user out when the tab was closed before it finished.
    #[serde(default)]
    pub refresh_due: bool,
}

pub use lib_core::auth::UserRole;

impl UserSession {
    /// May this session use the identity-provider console (users, roles, MFA
    /// resets, OAuth clients, the IAM audit trail)?
    ///
    /// **Exact `admin`** — `lib_core::authz::Capability::AdministerIam`, the same
    /// rule the IAM API enforces. The gate used to be `UserRole::is_admin()`, i.e.
    /// the *application* admin list (`admin_pusat`, `superadmin`), so the console
    /// opened for roles whose every request it then answered 403.
    ///
    /// A session persisted before `roles` existed has an empty list; fall back to
    /// the single `role` it did carry, which is `UserRole::Admin` only for the
    /// exact string `admin`.
    pub fn can_administer_iam(&self) -> bool {
        if self.roles.is_empty() {
            return matches!(self.role, UserRole::Admin);
        }
        lib_core::authz::Authorization::from_slice(&self.roles).is_iam_admin()
    }
}

/// Login credentials
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoginCredentials {
    /// Username
    pub username: String,
    /// Password
    pub password: String,
    /// CAPTCHA token (optional, required after failed attempts)
    pub captcha_token: Option<String>,
}

/// Login result
#[derive(Clone, Debug)]
pub enum LoginResult {
    /// Login successful with session
    Success(Box<UserSession>),
    /// MFA setup required - contains temp token
    MfaSetupRequired(String), // temp_token
    /// MFA verification required - contains temp token
    MfaVerificationRequired(String), // temp_token
    /// Password change required before using the system
    PasswordChangeRequired(Box<UserSession>),
    /// Login failed with error message
    Error(String),
}

/// OAuth2 token response
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TokenResponse {
    /// JWT access token
    pub access_token: String,
    /// Token type (usually "Bearer")
    pub token_type: String,
    /// Token expiration time in seconds
    pub expires_in: u64,
    /// Optional refresh token for token renewal
    pub refresh_token: Option<String>,
}

/// A failed token renewal (`POST /api/v1/auth/refresh`).
///
/// `status` is what decides the reaction (see [`lib_core::token_renewal::after_failed_renewal`]): a
/// `401` means the refresh token was refused, while no answer, `429` or `5xx` say nothing about the
/// session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefreshError {
    /// HTTP status of the answer; `None` when no answer came (network, request not built).
    pub status: Option<u16>,
    pub message: String,
}

impl RefreshError {
    fn without_answer(message: impl Into<String>) -> Self {
        Self {
            status: None,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for RefreshError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Login response from authenc (with MFA support)
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LoginResponse {
    /// Access token (only present after full authentication)
    pub access_token: Option<String>,
    /// Refresh token (only present after full authentication)
    pub refresh_token: Option<String>,
    /// Temporary token (present when MFA verification needed)
    pub temp_token: Option<String>,
    /// Whether MFA verification is required
    pub mfa_required: bool,
    /// Whether MFA setup is required
    pub mfa_setup_required: bool,
    /// Whether password change is required
    #[serde(default)]
    pub require_password_change: bool,
    /// Response message
    pub message: String,
}

/// Server menjawab "berhasil" tetapi isinya tidak bisa dipakai. Rinciannya untuk konsol; orang yang
/// sedang masuk mendapat kalimat yang bilang apa yang bisa dilakukan.
#[cfg(target_arch = "wasm32")]
fn jawaban_tak_utuh(rincian: &str) -> LoginResult {
    leptos::logging::error!("login: {rincian}");
    LoginResult::Error(
        "Jawaban server tidak lengkap. Coba lagi, dan hubungi administrator bila berulang."
            .to_string(),
    )
}

/// Authentication service
pub struct AuthService;

impl AuthService {
    /// Get authenc API base URL from window.location.origin (same-origin pattern).
    /// This ensures the URL always matches the user's access URL, avoiding
    /// cross-origin or mixed-content issues from hardcoded config values.
    #[allow(dead_code)]
    fn get_api_url() -> String {
        #[cfg(target_arch = "wasm32")]
        {
            let origin = web_sys::window()
                .and_then(|w| w.location().origin().ok())
                .unwrap_or_else(|| "http://localhost:8080".to_string());
            format!("{}/api/v1/auth", origin)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let config = crate::utils::config::get_config();
            config.authenc_url
        }
    }

    /// Validate login credentials via authenc API
    ///
    /// Calls authenc /api/auth/login endpoint with MFA support
    /// Returns appropriate LoginResult based on MFA status
    pub async fn login(credentials: LoginCredentials) -> LoginResult {
        // Validate input
        if credentials.username.trim().is_empty() {
            return LoginResult::Error("Nama pengguna belum diisi".to_string());
        }

        if credentials.password.is_empty() {
            return LoginResult::Error("Kata sandi belum diisi".to_string());
        }

        // Call authenc login endpoint with MFA support
        #[cfg(target_arch = "wasm32")]
        {
            use gloo_net::http::Request;

            let api_url = Self::get_api_url();
            // api_url already includes /api/auth prefix
            let login_url = format!("{}/login", api_url);

            // Prepare JSON request body
            let body = serde_json::json!({
                "username": credentials.username,
                "password": credentials.password,
                "realm": "master",
                "captcha_token": credentials.captcha_token,
            });

            let request = match Request::post(&login_url)
                .header("Content-Type", "application/json")
                .json(&body)
            {
                Ok(req) => req,
                Err(e) => return jawaban_tak_utuh(&format!("cannot build request: {e}")),
            };

            match request.send().await {
                Ok(response) => {
                    if response.ok() {
                        // Parse login response with MFA support
                        match response.json::<LoginResponse>().await {
                            Ok(login_resp) => {
                                // Check MFA status and return appropriate result
                                if login_resp.mfa_setup_required {
                                    // User needs to setup MFA
                                    if let Some(temp_token) = login_resp.temp_token {
                                        LoginResult::MfaSetupRequired(temp_token)
                                    } else {
                                        jawaban_tak_utuh("MFA setup required but no temp token")
                                    }
                                } else if login_resp.mfa_required {
                                    // User needs to verify MFA
                                    if let Some(temp_token) = login_resp.temp_token {
                                        LoginResult::MfaVerificationRequired(temp_token)
                                    } else {
                                        jawaban_tak_utuh(
                                            "MFA verification required but no temp token",
                                        )
                                    }
                                } else if let Some(access_token) =
                                    login_resp.access_token.filter(|t| !t.is_empty())
                                {
                                    // Full authentication complete
                                    Self::save_token(&access_token);
                                    if let Some(refresh_token) = &login_resp.refresh_token {
                                        Self::save_refresh_token(refresh_token);
                                    }

                                    // Decode JWT to extract user info
                                    match Self::decode_jwt_claims(&access_token) {
                                        Ok(mut session) => {
                                            if let Some(refresh) = &login_resp.refresh_token {
                                                session.refresh_token = Some(refresh.clone());
                                            }
                                            Self::save_session(&session);
                                            if login_resp.require_password_change {
                                                LoginResult::PasswordChangeRequired(Box::new(
                                                    session,
                                                ))
                                            } else {
                                                LoginResult::Success(Box::new(session))
                                            }
                                        }
                                        Err(e) => {
                                            jawaban_tak_utuh(&format!("cannot decode token: {e}"))
                                        }
                                    }
                                } else {
                                    jawaban_tak_utuh("no token and no MFA status")
                                }
                            }
                            Err(e) => jawaban_tak_utuh(&format!("cannot parse body: {e}")),
                        }
                    } else {
                        let status = response.status();
                        // Parse error response JSON to extract user-friendly message
                        let error_msg = match response.json::<serde_json::Value>().await {
                            Ok(json) => json
                                .get("message")
                                .and_then(|m| m.as_str())
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| {
                                    if status == 401 {
                                        "Nama pengguna atau kata sandi salah".to_string()
                                    } else {
                                        "Terjadi kesalahan sistem. Silakan coba lagi nanti."
                                            .to_string()
                                    }
                                }),
                            Err(_) => {
                                if status == 401 {
                                    "Nama pengguna atau kata sandi salah".to_string()
                                } else {
                                    "Terjadi kesalahan sistem. Silakan coba lagi nanti.".to_string()
                                }
                            }
                        };
                        LoginResult::Error(error_msg)
                    }
                }
                Err(e) => {
                    leptos::logging::error!("login: request not answered: {e}");
                    LoginResult::Error(
                        "Server tidak dapat dihubungi. Periksa jaringan Anda, lalu coba lagi."
                            .to_string(),
                    )
                }
            }
        }

        // Fallback for non-WASM (server-side rendering, testing)
        #[cfg(not(target_arch = "wasm32"))]
        {
            Self::create_mock_session(credentials)
        }
    }

    /// Create mock session for testing (non-WASM only)
    #[cfg(not(target_arch = "wasm32"))]
    fn create_mock_session(credentials: LoginCredentials) -> LoginResult {
        // Mock MFA flow based on username patterns for testing
        // - username ending with "_nomfa": Skip MFA (direct login)
        // - username ending with "_setup": Require MFA setup
        // - username ending with "_verify": Require MFA verification
        // - default: Skip MFA for demo simplicity

        let username_lower = credentials.username.to_lowercase();

        if username_lower.ends_with("_setup") {
            // Simulate MFA setup required
            return LoginResult::MfaSetupRequired("mock_temp_token_setup".to_string());
        } else if username_lower.ends_with("_verify") {
            // Simulate MFA verification required
            return LoginResult::MfaVerificationRequired("mock_temp_token_verify".to_string());
        }

        // Default: Create full session (no MFA for demo)
        let role = if credentials.username == "admin" {
            UserRole::Admin
        } else if credentials.username.starts_with("super") {
            UserRole::Supervisor
        } else {
            UserRole::User
        };

        // Roles are the token's realm roles. The mock path has no token, so
        // synthesize the equivalent realm role names rather than inventing a
        // separate permission vocabulary that the real path never produces.
        let roles: Vec<String> = match role {
            UserRole::Admin => lib_core::authz::ADMIN_ROLES
                .iter()
                .take(1)
                .map(|r| r.to_string())
                .collect(),
            UserRole::Supervisor => vec!["validator_wilayah".to_string()],
            UserRole::User => vec!["operator_satker".to_string()],
            UserRole::Guest => vec![],
            UserRole::Custom(ref name) => vec![name.clone()],
        };

        let now = chrono::Utc::now();
        let expires_at = now + chrono::Duration::hours(8);

        let session = UserSession {
            id: uuid::Uuid::new_v4().to_string(),
            username: credentials.username.clone(),
            role,
            name: Self::generate_display_name(&credentials.username),
            email: format!("{}@kejaksaan.go.id", credentials.username),
            avatar: None,
            nip: Some(credentials.username.clone()),
            jabatan: Some("Kasubag Perlengkapan".to_string()),
            satker_code: Some("0100000".to_string()),
            satuan_kerja: "0100000".to_string(),
            captcha_validated: credentials.captcha_token.is_some(),
            mfa_enabled: username_lower.ends_with("_verify"), // MFA enabled if verification was required
            mfa_setup_required: false,                        // Setup complete in mock
            require_password_change: false,
            created_at: Some(now.to_rfc3339()),
            access_token: Some("mock_access_token".to_string()),
            refresh_token: Some("mock_refresh_token".to_string()),
            expires_at: Some(expires_at.timestamp()),
            roles,
            assigned_roles: Vec::new(),
            active_role: None,
            refresh_due: false,
        };

        LoginResult::Success(Box::new(session))
    }

    /// Decode JWT token to extract user claims
    pub fn decode_jwt_claims(token: &str) -> Result<UserSession, String> {
        // Note: For WASM we just do basic base64 decode of payload since we don't have the secret
        // Full verification happens on the backend.
        let parts: Vec<&str> = token.split('.').collect();
        if parts.len() != 3 {
            return Err("Invalid JWT format".to_string());
        }

        // JWT uses URL-safe Base64 encoding without padding
        use lib_core::encoding::base64_decode_url;
        let payload_bytes =
            base64_decode_url(parts[1]).map_err(|e| format!("Base64 decode error: {}", e))?;

        let payload_str =
            String::from_utf8(payload_bytes).map_err(|e| format!("UTF-8 decode error: {}", e))?;

        use lib_core::jwt_claims::Claims;
        let claims: Claims =
            serde_json::from_str(&payload_str).map_err(|e| format!("JSON parse error: {}", e))?;

        // Map roles
        let role = claims.get_primary_role();
        let username = claims.preferred_username.unwrap_or(claims.sub.clone());
        let roles = claims.realm_access.map(|ra| ra.roles).unwrap_or_default();

        // Use the raw satker code as the satuan_kerja fallback.  The profile
        // page resolves the human-readable name via the API's
        // `resolve_satuan_kerja` helper; here we only have JWT claims.
        let satuan_kerja = match claims.satker_code.as_deref() {
            Some(code) if !code.is_empty() => code.to_string(),
            _ => String::new(),
        };

        Ok(UserSession {
            id: claims.sub,
            username: username.clone(),
            role,
            name: claims
                .name
                .unwrap_or_else(|| Self::generate_display_name(&username)),
            email: claims
                .email
                .unwrap_or_else(|| format!("{}@kejaksaan.go.id", username)),
            avatar: None,
            nip: claims.nip.clone(),
            jabatan: claims.jabatan.clone(),
            satker_code: claims.satker_code.clone(),
            satuan_kerja,
            captcha_validated: true,
            mfa_enabled: claims.mfa_enabled,
            mfa_setup_required: claims.mfa_setup_required,
            require_password_change: claims.require_password_change,
            created_at: Some(chrono::Utc::now().to_rfc3339()),
            access_token: Some(token.to_string()),
            refresh_token: None,
            expires_at: Some(claims.exp as i64),
            roles,
            assigned_roles: claims.assigned_roles,
            active_role: claims.active_role,
            refresh_due: false,
        })
    }

    /// Save authentication token to localStorage
    pub fn save_token(token: &str) {
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(storage) = web_sys::window()
                .and_then(|w| w.local_storage().ok())
                .flatten()
            {
                let _ = storage.set_item("auth_token", token);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = token; // Suppress unused warning
        }
    }

    /// Get stored authentication token
    pub fn get_token() -> Option<String> {
        #[cfg(target_arch = "wasm32")]
        {
            web_sys::window()
                .and_then(|w| w.local_storage().ok())
                .flatten()
                .and_then(|storage| storage.get_item("auth_token").ok())
                .flatten()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            None
        }
    }

    /// The refresh token both apps share (`refresh_token`), if there is one.
    pub fn read_shared_refresh_token() -> Option<String> {
        #[cfg(target_arch = "wasm32")]
        {
            web_sys::window()
                .and_then(|w| w.local_storage().ok().flatten())
                .and_then(|s| s.get_item("refresh_token").ok().flatten())
                .filter(|t| !t.is_empty())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            None
        }
    }

    /// Save refresh token to localStorage
    pub fn save_refresh_token(token: &str) {
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(storage) = web_sys::window()
                .and_then(|w| w.local_storage().ok())
                .flatten()
            {
                let _ = storage.set_item("refresh_token", token);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = token;
        }
    }

    /// Save temporary token to localStorage (for MFA flow)
    pub fn save_temp_token(token: &str) {
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(storage) = web_sys::window()
                .and_then(|w| w.local_storage().ok())
                .flatten()
            {
                let _ = storage.set_item("temp_token", token);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = token; // Suppress unused warning
        }
    }

    /// Get stored temporary token
    pub fn get_temp_token() -> Option<String> {
        #[cfg(target_arch = "wasm32")]
        {
            web_sys::window()
                .and_then(|w| w.local_storage().ok())
                .flatten()
                .and_then(|storage| storage.get_item("temp_token").ok())
                .flatten()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            None
        }
    }

    /// Clear temporary token from localStorage
    pub fn clear_temp_token() {
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(storage) = web_sys::window()
                .and_then(|w| w.local_storage().ok())
                .flatten()
            {
                let _ = storage.remove_item("temp_token");
            }
        }
    }

    /// Remember a `redirect_uri` target across MFA/password-change detours.
    /// Stored in sessionStorage so it's scoped to the tab and cleared
    /// automatically when the tab closes, with the time it was saved so it
    /// lapses after [`lib_core::perlengkapan::kembali::BERLAKU_MS`]. Only
    /// `/perlengkapan/…` paths on this origin are accepted to prevent
    /// open-redirect abuse (see [`lib_core::perlengkapan::kembali`]). The login
    /// page writes it before the request; the pages that finish a sign-in read
    /// and consume it.
    pub fn save_post_login_redirect(target: &str) {
        let Some(value) =
            lib_core::perlengkapan::kembali::nilai_tersimpan(target, Self::sekarang_ms())
        else {
            return;
        };
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(storage) = web_sys::window()
                .and_then(|w| w.session_storage().ok())
                .flatten()
            {
                let _ = storage.set_item(lib_core::perlengkapan::kembali::KUNCI, &value);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = value;
    }

    /// Consume any stored post-login redirect, clearing it so it fires once.
    /// A value that has lapsed is cleared and ignored.
    pub fn take_post_login_redirect() -> Option<String> {
        #[cfg(target_arch = "wasm32")]
        {
            let storage = web_sys::window()
                .and_then(|w| w.session_storage().ok())
                .flatten()?;
            let value = storage
                .get_item(lib_core::perlengkapan::kembali::KUNCI)
                .ok()
                .flatten()?;
            let _ = storage.remove_item(lib_core::perlengkapan::kembali::KUNCI);
            lib_core::perlengkapan::kembali::baca_tersimpan(&value, Self::sekarang_ms())
                .map(str::to_string)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            None
        }
    }

    fn sekarang_ms() -> u64 {
        #[cfg(target_arch = "wasm32")]
        {
            js_sys::Date::now() as u64
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            0
        }
    }

    /// Logout user - calls backend and clears local state
    pub fn logout() {
        // 1. Read refresh token BEFORE clearing localStorage
        #[cfg(target_arch = "wasm32")]
        let saved_refresh_token = web_sys::window()
            .and_then(|w| w.local_storage().ok().flatten())
            .and_then(|s| s.get_item("refresh_token").ok().flatten())
            .unwrap_or_default();

        // 2. Clear localStorage immediately for responsive UI
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(storage) = web_sys::window()
                .and_then(|w| w.local_storage().ok())
                .flatten()
            {
                let _ = storage.remove_item("user_session");
                let _ = storage.remove_item("auth_token");
                let _ = storage.remove_item("refresh_token");
                // Clear Perlengkapan token as well (Global Logout)
                let _ = storage.remove_item("jwt_token");
            }
            // Draf Helpdesk Perlengkapan (subjek dan pesan yang diketik) hidup di sessionStorage tab ini,
            // satu origin dengan Portal. Tanpa ini, keluar dari Portal di tab yang sama meninggalkan teks
            // akun sebelumnya terbaca di penyimpanan peramban oleh orang berikutnya. Kuncinya sama dengan
            // `HELPDESK_DRAF_KEY` di antarmuka/perlengkapan (aplikasi terpisah, jadi disalin di sini).
            if let Some(sesi) = web_sys::window()
                .and_then(|w| w.session_storage().ok())
                .flatten()
            {
                let _ = sesi.remove_item("simpel_helpdesk_draf");
            }
        }

        // 3. Call backend logout endpoint asynchronously
        #[cfg(target_arch = "wasm32")]
        {
            use wasm_bindgen_futures::spawn_local;

            spawn_local(async move {
                let origin = web_sys::window()
                    .and_then(|w| w.location().origin().ok())
                    .unwrap_or_else(|| "http://localhost:8080".to_string());

                // Use the standard auth logout endpoint which is routed
                // through Istio to authenc via the /api/v1/auth prefix.
                let logout_url = format!("{}/api/v1/auth/logout", origin);

                let refresh_token = saved_refresh_token;

                // POST to /api/v1/auth/logout with the refresh token
                if let Some(window) = web_sys::window() {
                    use web_sys::{Headers, Request, RequestCredentials, RequestInit, RequestMode};

                    let body = serde_json::json!({ "refresh_token": refresh_token }).to_string();

                    let headers = Headers::new().unwrap();
                    let _ = headers.set("Content-Type", "application/json");

                    let opts = RequestInit::new();
                    opts.set_method("POST");
                    opts.set_mode(RequestMode::Cors);
                    opts.set_credentials(RequestCredentials::Include);
                    opts.set_headers(&headers);
                    opts.set_body(&wasm_bindgen::JsValue::from_str(&body));
                    // The page navigates to the login screen the moment the click
                    // handler returns, and a plain fetch is cancelled with the
                    // document it was started from. Measured on staging: 2 of 5
                    // sign-outs never reached the server, so the session stayed
                    // alive after the user had "logged out" (the server revokes
                    // 10 of 10 when the request arrives). `keepalive` lets the
                    // request outlive the page.
                    // (`RequestInit::set_keepalive` is not exposed by this web-sys
                    // build, so the member is set directly.)
                    let _ = js_sys::Reflect::set(
                        opts.as_ref(),
                        &wasm_bindgen::JsValue::from_str("keepalive"),
                        &wasm_bindgen::JsValue::TRUE,
                    );

                    if let Ok(request) = Request::new_with_str_and_init(&logout_url, &opts) {
                        let _ = wasm_bindgen_futures::JsFuture::from(
                            window.fetch_with_request(&request),
                        )
                        .await;
                    }
                }
            });
        }
    }

    /// Load session from localStorage.
    ///
    /// Returns `None` for a stored session that has expired (or whose expiry is
    /// unknown — see `is_session_valid`). Every consumer treats `None` as
    /// "not logged in": the root `user_session` signal starts logged out, the
    /// route guards render the login page, and the session monitor skips the
    /// record. Validating here rather than at each call site is what makes the
    /// fail-closed decision stick — a caller that only reads the JSON would
    /// otherwise re-authenticate from a stale blob.
    pub fn load_session() -> Option<UserSession> {
        #[cfg(target_arch = "wasm32")]
        {
            use lib_ui::utils::storage::load_from_storage;
            let session: Option<UserSession> = load_from_storage("user_session");
            // The access token is shared too (`auth_token`), and the other app replaces it when the user
            // switches role there. The saved claims (roles, expiry) must follow it BEFORE expiry is judged
            // and before any guard reads a role, or Portal keeps acting as the role it last renewed as.
            let bersama_akses = Self::get_token();
            // The result is SAVED when a newer token was adopted, so the deadline set at that moment stays
            // fixed: an unsaved result would be recomputed (and pushed forward) on every read.
            let session = session.map(|saved| {
                let sebelum = saved.access_token.clone();
                let hasil = Self::reconcile_with_shared_token(saved, bersama_akses.as_deref());
                if hasil.access_token != sebelum {
                    Self::save_session(&hasil);
                }
                hasil
            });
            // The refresh token lives in ONE place that both apps share (`refresh_token`): Perlengkapan
            // reads and writes only that key. The copy inside `user_session` goes stale as soon as the
            // other app switches roles, and since a switch revokes the refresh token it replaces, a stale
            // copy is a 401 and a logout. So the shared key wins whenever it holds something.
            session.filter(Self::is_session_valid).map(|mut s| {
                if let Some(bersama) = Self::read_shared_refresh_token() {
                    s.refresh_token = Some(bersama);
                }
                s
            })
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            None
        }
    }

    /// Save session to localStorage
    pub fn save_session(session: &UserSession) {
        #[cfg(target_arch = "wasm32")]
        {
            use lib_ui::utils::storage::save_to_storage;
            let _ = save_to_storage("user_session", session);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = session; // Suppress unused warning in non-WASM
        }
    }

    /// Update existing session with MFA enabled
    pub fn update_session_mfa_enabled() {
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(mut session) = Self::load_session() {
                session.mfa_enabled = true;
                session.mfa_setup_required = false;
                Self::save_session(&session);
            }
        }
    }

    /// Generate display name from username
    fn generate_display_name(username: &str) -> String {
        // Capitalize first letter
        username
            .chars()
            .enumerate()
            .map(|(i, c)| {
                if i == 0 {
                    c.to_uppercase().to_string()
                } else {
                    c.to_string()
                }
            })
            .collect()
    }

    /// Whether a stored session may still be trusted.
    ///
    /// Fails **closed**: a session with no `expires_at` is treated as expired
    /// rather than valid-forever. `expires_at` is `Option` because the field is
    /// `#[serde(default)]`-deserialized from `localStorage`, so `None` does not
    /// mean "this session never expires" — it means the payload did not carry an
    /// expiry (written by an older build, or edited by hand). Reading that as
    /// "valid" turned a missing field into an unbounded session: a tampered
    /// `auth_token` entry kept the UI authenticated indefinitely, and the
    /// session monitor had nothing to act on because the one predicate it trusts
    /// said the session was fine. Treating unknown as expired costs at most one
    /// extra login after an upgrade; the other direction costs the guarantee.
    pub fn is_session_valid(session: &UserSession) -> bool {
        match session.expires_at {
            Some(expires_at) => expires_at > chrono::Utc::now().timestamp(),
            None => false,
        }
    }

    /// Check if token needs refresh (expires in less than 5 minutes).
    ///
    /// An unknown expiry also refreshes: the caller cannot tell a healthy
    /// session from a stale one, and a refresh either restores a known-good
    /// `expires_at` or fails and ends the session. `is_session_valid` rejects
    /// the unknown case outright, so this only decides between "refresh now" and
    /// "keep going".
    pub fn should_refresh_token(session: &UserSession) -> bool {
        if session.refresh_due {
            return true;
        }
        match session.expires_at {
            Some(expires_at) => {
                let time_until_expiry = expires_at - chrono::Utc::now().timestamp();
                time_until_expiry < 300 // Less than 5 minutes
            }
            None => true,
        }
    }

    /// Refresh access token using refresh token
    pub async fn refresh_token(_refresh_token: &str) -> Result<TokenResponse, RefreshError> {
        #[cfg(target_arch = "wasm32")]
        {
            use gloo_net::http::Request;

            let api_url = Self::get_api_url();
            if api_url == "demo" || api_url == "mock" || api_url.is_empty() {
                // Mock refresh for demo
                return Ok(TokenResponse {
                    access_token: "mock_refreshed_access_token".to_string(),
                    token_type: "Bearer".to_string(),
                    expires_in: 28800, // 8 hours
                    refresh_token: Some(_refresh_token.to_string()),
                });
            }

            let token_url = format!("{}/refresh", api_url);

            let form_data = format!("{{\"refresh_token\":\"{}\"}}", _refresh_token);

            let request = Request::post(&token_url)
                .header("Content-Type", "application/json")
                .body(form_data)
                .map_err(|e| {
                    RefreshError::without_answer(format!("Failed to build request: {}", e))
                })?;

            let response = request
                .send()
                .await
                .map_err(|e| RefreshError::without_answer(format!("Network error: {}", e)))?;

            if response.ok() {
                response
                    .json::<TokenResponse>()
                    .await
                    .map_err(|e| RefreshError {
                        status: Some(response.status()),
                        message: format!("Failed to parse response: {}", e),
                    })
            } else {
                Err(RefreshError {
                    status: Some(response.status()),
                    message: format!("Token refresh failed: HTTP {}", response.status()),
                })
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            Err(RefreshError::without_answer(
                "Token refresh not available in non-WASM environment",
            ))
        }
    }

    /// Copy the claim-derived fields of a freshly decoded token into `session`.
    ///
    /// One mapping for both ways a newer token reaches the saved session: this app renewing its own
    /// token ([`Self::update_session_token`]) and the other app switching role
    /// ([`Self::reconcile_with_shared_token`]).
    fn adopt_claims(session: &mut UserSession, decoded: UserSession) {
        session.name = decoded.name;
        session.email = decoded.email;
        session.role = decoded.role;
        session.nip = decoded.nip;
        session.jabatan = decoded.jabatan;
        session.satker_code = decoded.satker_code;
        session.satuan_kerja = decoded.satuan_kerja;
        session.mfa_enabled = decoded.mfa_enabled;
        session.mfa_setup_required = decoded.mfa_setup_required;
        session.require_password_change = decoded.require_password_change;
        session.roles = decoded.roles;
        session.assigned_roles = decoded.assigned_roles;
        session.active_role = decoded.active_role;
    }

    /// Bring a saved session up to the shared access token, without writing anything.
    ///
    /// Perlengkapan switches role by replacing the shared tokens; it cannot touch the serialized
    /// `user_session` Portal keeps. Without this the saved roles and expiry stay those of the last
    /// renewal, so the IAM guard refuses a user who has just become `admin` until the next refresh
    /// (up to ten minutes later, and across reloads). The loader only reads: it does not rotate or
    /// rewrite the shared tokens.
    pub fn reconcile_with_shared_token(saved: UserSession, shared: Option<&str>) -> UserSession {
        let Some(token) = shared else {
            return saved;
        };
        if saved.access_token.as_deref() == Some(token) {
            return saved;
        }
        match Self::decode_jwt_claims(token) {
            Ok(decoded) => {
                Self::adopt_shared_token(saved, token, decoded, chrono::Utc::now().timestamp())
            }
            Err(_) => saved,
        }
    }

    /// The decision, split from the storage read so it can be tested.
    ///
    /// The shared `auth_token` is the canonical token: both apps write it whenever they renew or
    /// switch, so it is never older than the saved copy. It is adopted when it belongs to the same
    /// person and has not expired. The saved `expires_at` is deliberately NOT compared with it:
    /// that value is a deadline on THIS device's clock (`now + expires_in`, see
    /// `update_session_token`), while the token carries the issuer's own expiry.
    ///
    /// What the other app never tells us is when the token was issued, so how long it has left on
    /// THIS device's clock is unknown. Validity and renewal are therefore kept apart: `expires_at`
    /// becomes the token's own signed expiry (the session stays valid as long as the token is, even if
    /// Portal is closed before the renewal finishes) and `refresh_due` makes the session monitor renew it
    /// at its next tick; the renewal replaces both with a real device-clock deadline. A token already
    /// adopted (same token as saved) is returned untouched, so a second read cannot move anything.
    fn adopt_shared_token(
        mut saved: UserSession,
        token: &str,
        decoded: UserSession,
        now: i64,
    ) -> UserSession {
        if saved.access_token.as_deref() == Some(token) {
            return saved;
        }
        let same_person = saved.email == decoded.email && saved.nip == decoded.nip;
        let alive = decoded.expires_at.is_some_and(|exp| exp > now);
        if !same_person || !alive {
            return saved;
        }
        saved.access_token = Some(token.to_string());
        saved.expires_at = decoded.expires_at;
        saved.refresh_due = true;
        Self::adopt_claims(&mut saved, decoded);
        saved
    }

    /// A renewal succeeded: record the new device-clock deadline and clear the "renew at once" mark that
    /// an adopted token carried.
    fn mark_renewed(session: &mut UserSession, expires_at: i64) {
        session.expires_at = Some(expires_at);
        session.refresh_due = false;
    }

    /// Update session with new token
    ///
    /// Re-decodes the JWT to refresh claim-derived fields (e.g.
    /// `require_password_change`, `nip`, `jabatan`, `roles`) so that
    /// route guards and UI components see up-to-date values after an
    /// automatic token refresh.
    pub fn update_session_token(token_response: &TokenResponse) {
        // The STORED record, not `load_session()`: that loader drops a session whose access token has
        // expired, and a renewal started while the token was still valid can well be answered after it
        // expired. The response is good (the refresh token is a separate credential), so it must be
        // written, or the monitor publishes an empty session and signs the user out. Expiry stays
        // judged by the normal loader; this only needs the record to still exist.
        let Some(mut session) = Self::load_stored_session() else {
            // Signed out while the request was in flight: a delayed response must not bring it back.
            return;
        };
        let decoded = Self::decode_jwt_claims(&token_response.access_token).ok();
        if let Some(decoded) = &decoded
            && !Self::same_account(&session, decoded)
        {
            // Another account signed in meanwhile: this response belongs to the replaced session.
            return;
        }

        session.access_token = Some(token_response.access_token.clone());
        // A response without a refresh token keeps the current one; a response with one replaces it in
        // the shared key too, so the other app renews with the new token instead of a revoked one.
        if let Some(baru) = &token_response.refresh_token {
            session.refresh_token = Some(baru.clone());
            Self::save_refresh_token(baru);
        }

        // Calculate new expiration time
        let now = chrono::Utc::now();
        let expires_at = now + chrono::Duration::seconds(token_response.expires_in as i64);
        Self::mark_renewed(&mut session, expires_at.timestamp());

        // Re-decode JWT claims so that claim-derived fields (name,
        // nip, jabatan, satker_code, require_password_change, roles,
        // mfa_enabled, etc.) are refreshed from the new token.
        // Without this, a stale `require_password_change: true` would
        // keep redirecting the user to the password-change page even
        // after the flag was cleared in the DB and the new JWT.
        if let Some(decoded) = decoded {
            // `expires_at` stays the deadline on THIS device's clock (set above from
            // `expires_in`): the refresh window is measured against that clock, and the token's
            // signed expiry would put a fast clock permanently inside it (refresh, refresh, 429).
            Self::adopt_claims(&mut session, decoded);
        }

        Self::save_session(&session);

        #[cfg(target_arch = "wasm32")]
        Self::save_token(&token_response.access_token);
    }

    /// The saved session exactly as stored: no expiry filter, no reconciliation. For code that must
    /// write over the record whatever its access deadline says (a renewal answered after the token
    /// expired); everything that decides whether a user is signed in goes through [`Self::load_session`].
    fn load_stored_session() -> Option<UserSession> {
        #[cfg(target_arch = "wasm32")]
        {
            use lib_ui::utils::storage::load_from_storage;
            load_from_storage("user_session")
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            None
        }
    }

    /// Does a decoded token belong to the account the saved session is for?
    fn same_account(saved: &UserSession, decoded: &UserSession) -> bool {
        saved.id == decoded.id
    }

    /// Validate JWT token structure (basic validation)
    pub fn validate_token_structure(token: &str) -> bool {
        let parts: Vec<&str> = token.split('.').collect();
        parts.len() == 3
    }

    /// Resolve this session's roles into the shared authorization model.
    ///
    /// Portal's admin surfaces should ask the returned [`Authorization`] for a
    /// [`lib_core::authz::Capability`]. The previous `has_permission` compared
    /// role names against a permission string vocabulary (`"user:read"`) that
    /// nothing in this system ever issues, so it was guaranteed to return
    /// false for every real caller.
    pub fn authz(session: &UserSession) -> lib_core::authz::Authorization {
        lib_core::authz::Authorization::from_slice(&session.roles)
    }

    /// Broadcast logout event to all tabs/windows
    #[cfg(target_arch = "wasm32")]
    pub fn broadcast_logout() {
        if let Some(storage) = web_sys::window()
            .and_then(|w| w.local_storage().ok())
            .flatten()
        {
            // Set a logout flag that other tabs can detect
            let _ = storage.set_item("logout_event", &chrono::Utc::now().timestamp().to_string());
            // Remove it immediately (the storage event will still fire)
            let _ = storage.remove_item("logout_event");
        }
    }

    /// Setup storage event listener for cross-tab session sync
    #[cfg(target_arch = "wasm32")]
    pub fn setup_storage_listener<F>(on_session_change: F)
    where
        F: Fn(Option<UserSession>) + 'static,
    {
        use wasm_bindgen::JsCast;
        use wasm_bindgen::prelude::*;

        let closure = Closure::wrap(Box::new(move |event: web_sys::StorageEvent| {
            if let Some(key) = event.key() {
                match key.as_str() {
                    // Canonical: any tab (Portal or Perlengkapan MFE) that
                    // refreshes the access token writes `auth_token`. Reload
                    // the session so this tab picks up the new JWT claims
                    // (expiry, roles, satker) without waiting for the next
                    // refresh tick.
                    "auth_token" | "user_session" => {
                        let session = Self::load_session();
                        on_session_change(session);
                    }
                    "logout_event" => {
                        on_session_change(None);
                    }
                    _ => {}
                }
            }
        }) as Box<dyn FnMut(_)>);

        if let Some(window) = web_sys::window() {
            let _ = window
                .add_event_listener_with_callback("storage", closure.as_ref().unchecked_ref());
        }

        closure.forget(); // Keep the closure alive
    }

    // ========== MFA Methods ==========

    /// Setup MFA for the current user
    /// Calls authenc /api/auth/mfa/setup endpoint
    /// Returns MFA setup data including QR code and secret key
    pub async fn setup_mfa() -> Result<MfaSetupData, String> {
        #[cfg(target_arch = "wasm32")]
        {
            use gloo_net::http::Request;

            let api_url = Self::get_api_url();
            // api_url already includes /api/auth prefix
            let setup_url = format!("{}/mfa/setup", api_url);

            // Get temp token for authentication
            let token = Self::get_temp_token()
                .or_else(Self::get_token)
                .ok_or_else(|| "No authentication token available".to_string())?;

            let request = Request::post(&setup_url)
                .header("Authorization", &format!("Bearer {}", token))
                .header("Content-Type", "application/json")
                .build()
                .map_err(|e| format!("Failed to build request: {}", e))?;

            let response = request
                .send()
                .await
                .map_err(|e| format!("Network error: {}", e))?;

            if response.ok() {
                response
                    .json::<MfaSetupData>()
                    .await
                    .map_err(|e| format!("Failed to parse response: {}", e))
            } else {
                let status = response.status();
                let error_text = response
                    .text()
                    .await
                    .unwrap_or_else(|_| "Unknown error".to_string());
                Err(format!(
                    "MFA setup failed: HTTP {} - {}",
                    status, error_text
                ))
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            Err("MFA setup not available in non-WASM environment".to_string())
        }
    }

    /// Verify MFA setup with initial OTP code
    /// Calls authenc /api/auth/mfa/verify-setup endpoint
    pub async fn verify_mfa_setup(code: &str) -> Result<(), String> {
        #[cfg(target_arch = "wasm32")]
        {
            use gloo_net::http::Request;

            let api_url = Self::get_api_url();
            // api_url already includes /api/auth prefix
            let verify_url = format!("{}/mfa/verify-setup", api_url);

            // Get temp token for authentication
            let token = Self::get_temp_token()
                .or_else(Self::get_token)
                .ok_or_else(|| "No authentication token available".to_string())?;

            let body = serde_json::json!({
                "code": code
            });

            let request = Request::post(&verify_url)
                .header("Authorization", &format!("Bearer {}", token))
                .header("Content-Type", "application/json")
                .json(&body)
                .map_err(|e| format!("Failed to build request: {}", e))?;

            let response = request
                .send()
                .await
                .map_err(|e| format!("Network error: {}", e))?;

            if response.ok() {
                Ok(())
            } else {
                let status = response.status();
                let error_text = response
                    .text()
                    .await
                    .unwrap_or_else(|_| "Unknown error".to_string());
                Err(format!(
                    "MFA setup verification failed: HTTP {} - {}",
                    status, error_text
                ))
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = code;
            Err("MFA setup verification not available in non-WASM environment".to_string())
        }
    }

    /// Verify MFA code during login
    /// Calls authenc /api/auth/mfa/verify endpoint
    /// Returns access token on successful verification
    pub async fn verify_mfa(code: &str) -> Result<String, String> {
        #[cfg(target_arch = "wasm32")]
        {
            use gloo_net::http::Request;

            let api_url = Self::get_api_url();
            // api_url already includes /api/auth prefix
            let verify_url = format!("{}/mfa/verify", api_url);

            // Get temp token for authentication
            let token =
                Self::get_temp_token().ok_or_else(|| "No temporary token available".to_string())?;

            let body = serde_json::json!({
                "code": code
            });

            let request = Request::post(&verify_url)
                .header("Authorization", &format!("Bearer {}", token))
                .header("Content-Type", "application/json")
                .json(&body)
                .map_err(|e| format!("Failed to build request: {}", e))?;

            let response = request
                .send()
                .await
                .map_err(|e| format!("Network error: {}", e))?;

            if response.ok() {
                #[derive(Deserialize)]
                struct MfaVerifyResponse {
                    access_token: String,
                }

                let verify_response = response
                    .json::<MfaVerifyResponse>()
                    .await
                    .map_err(|e| format!("Failed to parse response: {}", e))?;

                Ok(verify_response.access_token)
            } else {
                let status = response.status();
                let error_text = response
                    .text()
                    .await
                    .unwrap_or_else(|_| "Unknown error".to_string());
                Err(format!(
                    "MFA verification failed: HTTP {} - {}",
                    status, error_text
                ))
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = code;
            Err("MFA verification not available in non-WASM environment".to_string())
        }
    }

    /// Get MFA status for the current user
    /// Calls authenc /api/auth/mfa/status endpoint
    pub async fn get_mfa_status() -> Result<MfaStatus, String> {
        #[cfg(target_arch = "wasm32")]
        {
            use gloo_net::http::Request;

            let api_url = Self::get_api_url();
            // api_url already includes /api/auth prefix
            let status_url = format!("{}/mfa/status", api_url);

            // Get token for authentication
            let token =
                Self::get_token().ok_or_else(|| "No authentication token available".to_string())?;

            let request = Request::get(&status_url)
                .header("Authorization", &format!("Bearer {}", token))
                .build()
                .map_err(|e| format!("Failed to build request: {}", e))?;

            let response = request
                .send()
                .await
                .map_err(|e| format!("Network error: {}", e))?;

            if response.ok() {
                response
                    .json::<MfaStatus>()
                    .await
                    .map_err(|e| format!("Failed to parse response: {}", e))
            } else {
                let status = response.status();
                let error_text = response
                    .text()
                    .await
                    .unwrap_or_else(|_| "Unknown error".to_string());
                Err(format!(
                    "Failed to get MFA status: HTTP {} - {}",
                    status, error_text
                ))
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            Err("MFA status check not available in non-WASM environment".to_string())
        }
    }

    /// Update session with MFA state tracking
    /// Updates mfa_enabled, mfa_setup_required, and mfa_verification_required flags
    pub fn update_session_mfa_state(
        mfa_enabled: bool,
        mfa_setup_required: bool,
        _mfa_verification_required: bool,
    ) {
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(mut session) = Self::load_session() {
                session.mfa_enabled = mfa_enabled;
                session.mfa_setup_required = mfa_setup_required;
                // Note: mfa_verification_required is not stored in UserSession
                // It's a transient state during login flow
                Self::save_session(&session);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (mfa_enabled, mfa_setup_required, _mfa_verification_required);
        }
    }
}

/// MFA setup data returned from authenc
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MfaSetupData {
    /// QR code as data URL (data:image/png;base64,...)
    pub qr_code_url: String,
    /// Secret key for manual entry
    pub secret_key: String,
    /// Backup codes for recovery
    pub backup_codes: Vec<String>,
}

/// MFA status information
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MfaStatus {
    /// Whether MFA is enabled for the user
    pub enabled: bool,
    /// When MFA was set up (ISO 8601 timestamp)
    pub setup_at: Option<String>,
    /// Number of remaining backup codes
    pub backup_codes_remaining: i32,
    /// Last time MFA was used (ISO 8601 timestamp)
    pub last_used: Option<String>,
}

// Internal structures for JWT parsing removed - using lib_core::jwt::Claims

// ---- F0-B: oauth + tests live under the auth feature ----
pub mod oauth;
pub use oauth::*;

#[cfg(test)]
mod tests;

// ---- F0-B: auth feature pages ----
pub mod pages;
pub use pages::*;
