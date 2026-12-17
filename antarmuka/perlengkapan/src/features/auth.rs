//! Single source of truth for Perlengkapan session state.
//!
//! The only durable identity artifact is the JWT stored in `auth_token`.
//! Everything we know about the user — username, name, NIP, satker, roles —
//! is decoded from that JWT on demand. We intentionally no longer read the
//! legacy `perlengkapan_user_session`, `user_session`, or `active_role`
//! localStorage keys: they race with the portal, drift out of sync, and
//! produced the "ghost session" class of bugs. If the JWT is missing or
//! expired, the user is simply logged out.

use lib_core::authz::{Authorization, Capability};
use lib_core::encoding::base64_decode_url;
use lib_core::jwt_claims::Claims;
use serde::{Deserialize, Serialize};

pub const AUTH_TOKEN_KEY: &str = "auth_token";
pub const REFRESH_TOKEN_KEY: &str = "refresh_token";
/// Draf Helpdesk di `sessionStorage`; keluar menghapusnya supaya akun berikutnya di tab ini tak melihatnya.
pub const HELPDESK_DRAF_KEY: &str = "simpel_helpdesk_draf";
#[cfg(target_arch = "wasm32")]
pub const LOGOUT_EVENT_KEY: &str = "logout_event";

/// A failed renewal (`POST /api/v1/auth/refresh`). The status and the refresh token that was sent decide
/// whether the session ends: see [`lib_core::token_renewal::after_failed_renewal`].
#[cfg(target_arch = "wasm32")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefreshFailure {
    /// The refresh token sent; `None` when there was none to send.
    pub used: Option<String>,
    /// HTTP status of the answer; `None` when no answer came.
    pub status: Option<u16>,
    pub message: String,
}

#[cfg(target_arch = "wasm32")]
impl std::fmt::Display for RefreshFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Session derived from JWT claims. Never constructed from localStorage JSON —
/// always a projection of `Claims`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserSession {
    pub user_id: String,
    pub username: String,
    pub name: String,
    pub email: Option<String>,
    pub nip: Option<String>,
    pub jabatan: Option<String>,
    pub satker_code: Option<String>,
    /// Satker UUID — projected from the matching JWT claim. Required for
    /// any request payload that ties a record back to the satker (permit
    /// creation, penghapusan submission, etc.). `None` means the user is
    /// not yet attached to a satker on the authenc side.
    pub satker_id: Option<String>,
    /// Display-only satker name. `None` when authenc has not populated it.
    pub satker_nama: Option<String>,
    /// All realm roles from the JWT (`realm_access.roles`). Order matches the
    /// issuer — no filtering, no aliasing. Callers ask about specific roles.
    pub roles: Vec<String>,
    /// Primary role picked for UI surfaces that still need a single label.
    pub role: String,
    /// Every role the user is *assigned* (`assigned_roles` claim). Used only to
    /// offer the role switcher; authority comes from `roles`.
    #[serde(default)]
    pub assigned_roles: Vec<String>,
    /// The role this session currently acts as (`active_role` claim), when the
    /// issuer enforces a single active role.
    #[serde(default)]
    pub active_role: Option<String>,
    /// JWT expiry as a Unix timestamp (seconds). `None` means the token had
    /// no `exp` claim, which we treat as "already expired".
    pub expires_at: Option<i64>,
}

impl UserSession {
    pub fn has_role(&self, role: &str) -> bool {
        self.roles.iter().any(|r| r == role)
    }

    /// The roles the user may switch between, or `None` when there is nothing
    /// to offer.
    ///
    /// Switching is only real when the issuer enforces a single active role: the
    /// token then carries exactly one role although the user holds several. With
    /// one assigned role, or with enforcement off (every assigned role is already
    /// in the token and all of them apply at once), a switch control would be
    /// something the server refuses (`409 active_role_disabled`), so none is
    /// offered. This is what separates it from the old localStorage picker, which
    /// the server ignored and which let anyone "choose" a role they did not hold.
    pub fn switchable_roles(&self) -> Option<&[String]> {
        (self.assigned_roles.len() > 1 && self.roles.len() == 1)
            .then_some(self.assigned_roles.as_slice())
    }

    /// The role this session acts as: the `active_role` claim, else the only role
    /// in the token.
    pub fn acting_role(&self) -> Option<&str> {
        self.active_role
            .as_deref()
            .or_else(|| (self.roles.len() == 1).then(|| self.roles[0].as_str()))
    }

    /// Resolve this session's roles into the shared authorization model.
    ///
    /// Every role predicate on `UserSession` now routes through this, so the
    /// frontend and the backend agree on what each role means. Prefer asking
    /// the returned [`Authorization`] for a [`Capability`] over asking for a
    /// role name — a surface that names a role is a surface that has to be
    /// re-checked every time the role table changes.
    pub fn authz(&self) -> Authorization {
        Authorization::from_slice(&self.roles)
    }

    /// An admin is anyone holding an allowlisted administrative realm role
    /// (see [`lib_core::authz::ADMIN_ROLES`]).
    ///
    /// The list previously read `super_admin` / `admin_wilayah` / `admin_satker`
    /// and omitted `superadmin`, none of which the backend's `require_admin`
    /// accepts. The result was an admin menu whose every request returned 403.
    /// It now delegates, so the two sides cannot drift independently.
    pub fn is_admin(&self) -> bool {
        self.authz().is_admin()
    }

    pub fn is_validator_pusat(&self) -> bool {
        self.has_role("validator_pusat")
    }

    pub fn is_validator_wilayah(&self) -> bool {
        self.has_role("validator_wilayah")
    }

    /// True when the caller may read records across satker boundaries.
    pub fn is_cross_satker(&self) -> bool {
        self.authz().is_cross_satker()
    }

    /// Capability test. Prefer this over the role predicates above.
    pub fn can(&self, capability: Capability) -> bool {
        self.authz().can(capability)
    }

    /// Whether the JWT is still within its expiry window. A missing `exp`
    /// is treated as expired to avoid accepting malformed tokens.
    pub fn is_active(&self) -> bool {
        match self.expires_at {
            Some(exp) => (exp as f64) > current_unix_seconds(),
            None => false,
        }
    }

    /// True if the token expires within `seconds` — used to trigger refresh.
    #[cfg(target_arch = "wasm32")]
    pub fn expires_within(&self, seconds: i64) -> bool {
        match self.expires_at {
            Some(exp) => {
                let now = current_unix_seconds() as i64;
                exp - now <= seconds
            }
            None => true,
        }
    }
}

fn current_unix_seconds() -> f64 {
    js_sys::Date::now() / 1000.0
}

/// Pick the role to show when the token carries several.
///
/// Delegates to [`lib_core::authz::RoleSet::primary`]. This function used to
/// own a private copy of the priority list that named `super_admin` — a
/// spelling no issuer mints — and omitted the real `superadmin`, so a
/// superadmin fell through to the fallback and rendered as an operator.
fn pick_primary_role(roles: &[String]) -> String {
    lib_core::authz::RoleSet::from_slice(roles)
        .primary()
        .unwrap_or("operator_satker")
        .to_string()
}

/// What to tell the user when the server refuses a role switch: its own message
/// when it sent one, else a sentence for the status.
pub fn switch_error_message(status: u16, body: &str) -> String {
    let from_server = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v.get("message")
                .and_then(|m| m.as_str())
                .map(str::to_string)
        })
        .filter(|m| !m.trim().is_empty());
    from_server.unwrap_or_else(|| match status {
        401 => "Sesi berakhir; masuk ulang.".to_string(),
        403 | 409 => "Pergantian role tidak diizinkan.".to_string(),
        _ => format!("Gagal mengganti role (HTTP {status})."),
    })
}

pub struct AuthService;

impl AuthService {
    /// Load the current session by decoding the JWT from `auth_token`.
    /// Returns `None` if the token is missing, malformed, or expired.
    pub fn load_session() -> Option<UserSession> {
        let token = Self::read_token()?;
        let session = Self::session_from_token(&token).ok()?;
        if session.is_active() {
            Some(session)
        } else {
            None
        }
    }

    /// Best-effort access to the raw token. Callers that need the token for
    /// outbound HTTP calls should prefer `api::client::require_auth_token`
    /// which produces a typed error when it's missing.
    pub fn read_token() -> Option<String> {
        let storage = web_sys::window()?.local_storage().ok().flatten()?;
        storage
            .get_item(AUTH_TOKEN_KEY)
            .ok()
            .flatten()
            .filter(|t| !t.is_empty())
    }

    #[cfg(target_arch = "wasm32")]
    pub fn read_refresh_token() -> Option<String> {
        let storage = web_sys::window()?.local_storage().ok().flatten()?;
        storage
            .get_item(REFRESH_TOKEN_KEY)
            .ok()
            .flatten()
            .filter(|t| !t.is_empty())
    }

    /// Decode the JWT payload and project its claims into a `UserSession`.
    /// WASM-safe: no signature verification (the gateway already does that).
    pub fn session_from_token(token: &str) -> Result<UserSession, String> {
        let parts: Vec<&str> = token.split('.').collect();
        if parts.len() != 3 {
            return Err("Invalid JWT format".to_string());
        }
        let payload_bytes =
            base64_decode_url(parts[1]).map_err(|e| format!("base64 decode: {e}"))?;
        let payload = String::from_utf8(payload_bytes).map_err(|e| format!("utf8 decode: {e}"))?;
        let claims: Claims =
            serde_json::from_str(&payload).map_err(|e| format!("claim decode: {e}"))?;

        let roles = claims
            .realm_access
            .as_ref()
            .map(|ra| ra.roles.clone())
            .unwrap_or_default();
        let primary = pick_primary_role(&roles);
        let username = claims
            .preferred_username
            .clone()
            .unwrap_or_else(|| claims.sub.clone());
        let name = claims.name.clone().unwrap_or_else(|| username.clone());

        Ok(UserSession {
            user_id: claims.sub,
            username,
            name,
            email: claims.email,
            nip: claims.nip,
            jabatan: claims.jabatan,
            satker_code: claims.satker_code,
            satker_id: claims.satker_id,
            satker_nama: claims.satker_nama,
            roles,
            role: primary,
            assigned_roles: claims.assigned_roles,
            active_role: claims.active_role,
            expires_at: Some(claims.exp as i64),
        })
    }

    /// Act as another of the user's assigned roles
    /// (`POST /api/v1/auth/session/active-role`).
    ///
    /// The server needs the current access token (Bearer) and the session's
    /// refresh token, replaces both, and revokes the access token it replaces.
    /// The caller must reload the page afterwards: the menu, the guards and every
    /// page's data were resolved for the role being left.
    #[cfg(target_arch = "wasm32")]
    pub async fn switch_active_role(role: &str) -> Result<(), String> {
        let access = Self::read_token().ok_or_else(|| "Sesi tidak ditemukan.".to_string())?;
        let refresh = Self::read_refresh_token()
            .ok_or_else(|| "Token pembaruan tidak ada; masuk ulang.".to_string())?;
        let origin = web_sys::window()
            .and_then(|w| w.location().origin().ok())
            .unwrap_or_else(|| "http://localhost:8080".to_string());
        let body = serde_json::json!({ "role": role, "refresh_token": refresh }).to_string();

        let resp =
            gloo_net::http::Request::post(&format!("{origin}/api/v1/auth/session/active-role"))
                .header("Content-Type", "application/json")
                .header("Authorization", &format!("Bearer {access}"))
                .body(body)
                .map_err(|e| e.to_string())?
                .send()
                .await
                .map_err(|e| format!("Jaringan: {e}"))?;

        if !(200..300).contains(&resp.status()) {
            return Err(switch_error_message(
                resp.status(),
                &resp.text().await.unwrap_or_default(),
            ));
        }

        #[derive(Deserialize)]
        struct SwitchResponse {
            access_token: String,
            #[serde(default)]
            refresh_token: Option<String>,
        }
        let parsed: SwitchResponse = resp.json().await.map_err(|e| e.to_string())?;
        Self::store_token_pair(&parsed.access_token, parsed.refresh_token.as_deref());
        Ok(())
    }

    /// Host builds have no browser to switch in.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn switch_active_role(_role: &str) -> Result<(), String> {
        Err("Pergantian role hanya tersedia di peramban.".to_string())
    }

    /// Persist a freshly minted pair, refresh token FIRST. Each write emits a storage event so other
    /// tabs / the portal can react. We deliberately do **not** store a serialized session — it would
    /// duplicate the JWT and drift out of sync.
    ///
    /// An open Portal tab reacts to the `auth_token` storage event by renewing at once with whatever
    /// `refresh_token` holds at that moment. A role switch revokes the refresh token it replaces, so
    /// writing the access token first let that tab renew with the revoked one, fail, and log the whole
    /// session out (the user landed back on the login page with their default role).
    #[cfg(target_arch = "wasm32")]
    pub fn store_token_pair(access: &str, refresh: Option<&str>) {
        if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
            for (key, value) in lib_core::token_renewal::token_pair_write_order(
                AUTH_TOKEN_KEY,
                access,
                REFRESH_TOKEN_KEY,
                refresh,
            ) {
                let _ = storage.set_item(key, value);
            }
        }
    }

    /// Note in this tab that the next Portal sign-in should come back to the Perlengkapan dashboard.
    ///
    /// The Portal is the same origin and reads it from `sessionStorage` (see
    /// `lib_core::perlengkapan::kembali`), keeps it across MFA verification and a required password
    /// change, and consumes it once the sign-in completes, so `/portal/login` needs no `redirect_uri`.
    /// The note carries the time it was made and lapses after
    /// `lib_core::perlengkapan::kembali::BERLAKU_MS`, and the Portal login page takes it out of the tab
    /// when it opens, so a later Portal sign-in in the same tab stays on the Portal.
    /// The dashboard, not the page being left: the next account to sign in may not be allowed to see it.
    pub fn ingat_kembali_ke_perlengkapan() {
        #[cfg(target_arch = "wasm32")]
        {
            let nilai = lib_core::perlengkapan::kembali::nilai_tersimpan(
                lib_core::perlengkapan::path::DASHBOARD,
                js_sys::Date::now() as u64,
            );
            if let (Some(sesi), Some(nilai)) = (
                web_sys::window().and_then(|w| w.session_storage().ok().flatten()),
                nilai,
            ) {
                let _ = sesi.set_item(lib_core::perlengkapan::kembali::KUNCI, &nilai);
            }
        }
    }

    pub fn clear_session() {
        if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
            let _ = storage.remove_item(AUTH_TOKEN_KEY);
            let _ = storage.remove_item(REFRESH_TOKEN_KEY);
            // Best-effort cleanup of legacy keys so stale data from older
            // builds doesn't confuse diagnostics. `ui_active_role` was written
            // by the removed role switcher; clearing it stops a stale value
            // from resurfacing if a downgrade ever reinstalls that component.
            let _ = storage.remove_item("perlengkapan_user_session");
            let _ = storage.remove_item("user_session");
            let _ = storage.remove_item("active_role");
            let _ = storage.remove_item("ui_active_role");
        }
        if let Some(sesi) = web_sys::window().and_then(|w| w.session_storage().ok().flatten()) {
            let _ = sesi.remove_item(HELPDESK_DRAF_KEY);
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn logout() {
        let refresh = Self::read_refresh_token().unwrap_or_default();

        Self::broadcast_logout();
        Self::clear_session();

        wasm_bindgen_futures::spawn_local(async move {
            let origin = web_sys::window()
                .and_then(|w| w.location().origin().ok())
                .unwrap_or_else(|| "http://localhost:8080".to_string());
            let url = format!("{origin}/api/v1/auth/logout");
            let body = serde_json::json!({ "refresh_token": refresh }).to_string();

            use web_sys::{Headers, Request, RequestCredentials, RequestInit, RequestMode};
            let Ok(headers) = Headers::new() else {
                return;
            };
            let _ = headers.set("Content-Type", "application/json");

            let opts = RequestInit::new();
            opts.set_method("POST");
            opts.set_mode(RequestMode::Cors);
            opts.set_credentials(RequestCredentials::Include);
            opts.set_headers(&headers);
            opts.set_body(&wasm_bindgen::JsValue::from_str(&body));

            if let Some(window) = web_sys::window()
                && let Ok(request) = Request::new_with_str_and_init(&url, &opts)
            {
                let _ =
                    wasm_bindgen_futures::JsFuture::from(window.fetch_with_request(&request)).await;
            }
        });
    }

    #[cfg(target_arch = "wasm32")]
    pub fn broadcast_logout() {
        if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
            let timestamp = js_sys::Date::now().to_string();
            let _ = storage.set_item(LOGOUT_EVENT_KEY, &timestamp);
            let _ = storage.remove_item(LOGOUT_EVENT_KEY);
        }
    }

    /// Ask the authenc backend to mint a new access token. Returns the
    /// refreshed session if successful. Failures propagate so the caller
    /// can decide whether to fall back to a hard logout.
    #[cfg(target_arch = "wasm32")]
    pub async fn try_refresh() -> Result<UserSession, RefreshFailure> {
        let refresh = Self::read_refresh_token().ok_or_else(|| RefreshFailure {
            used: None,
            status: None,
            message: "no refresh token".to_string(),
        })?;
        let gagal = |status: Option<u16>, message: String| RefreshFailure {
            used: Some(refresh.clone()),
            status,
            message,
        };
        let origin = web_sys::window()
            .and_then(|w| w.location().origin().ok())
            .unwrap_or_else(|| "http://localhost:8080".to_string());
        let url = format!("{origin}/api/v1/auth/refresh");
        let body = serde_json::json!({ "refresh_token": refresh }).to_string();

        let resp = gloo_net::http::Request::post(&url)
            .header("Content-Type", "application/json")
            .body(body)
            .map_err(|e| gagal(None, e.to_string()))?
            .send()
            .await
            .map_err(|e| gagal(None, e.to_string()))?;

        let status = resp.status();
        if !(200..300).contains(&status) {
            return Err(gagal(
                Some(status),
                format!("refresh failed with status {status}"),
            ));
        }

        #[derive(Deserialize)]
        struct RefreshResponse {
            access_token: String,
            #[serde(default)]
            refresh_token: Option<String>,
        }

        let parsed: RefreshResponse = resp
            .json()
            .await
            .map_err(|e| gagal(Some(status), e.to_string()))?;
        Self::store_token_pair(&parsed.access_token, parsed.refresh_token.as_deref());
        Self::session_from_token(&parsed.access_token).map_err(|e| gagal(Some(status), e))
    }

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
                    AUTH_TOKEN_KEY => {
                        on_session_change(Self::load_session());
                    }
                    LOGOUT_EVENT_KEY => {
                        Self::clear_session();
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

        closure.forget();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_core::encoding::base64_encode_url;

    fn token(payload: serde_json::Value) -> String {
        format!(
            "{}.{}.sig",
            base64_encode_url(br#"{"alg":"HS256","typ":"JWT"}"#),
            base64_encode_url(payload.to_string().as_bytes())
        )
    }

    fn session(assigned: &[&str], roles: &[&str], active: Option<&str>) -> UserSession {
        UserSession {
            assigned_roles: assigned.iter().map(|r| r.to_string()).collect(),
            roles: roles.iter().map(|r| r.to_string()).collect(),
            active_role: active.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn the_session_reads_assigned_and_active_role_from_the_token() {
        let t = token(serde_json::json!({
            "sub": "u1", "exp": 4_000_000_000_u64, "iat": 1, "iss": "x",
            "realm_access": { "roles": ["admin"] },
            "assigned_roles": ["admin", "validator_pusat"],
            "active_role": "admin",
        }));
        let s = AuthService::session_from_token(&t).unwrap();
        assert_eq!(s.assigned_roles, vec!["admin", "validator_pusat"]);
        assert_eq!(s.active_role.as_deref(), Some("admin"));
        assert_eq!(s.roles, vec!["admin"]);
    }

    #[test]
    fn a_token_without_the_claims_still_decodes() {
        let t = token(
            serde_json::json!({ "sub": "u1", "exp": 4_000_000_000_u64, "iat": 1, "iss": "x" }),
        );
        let s = AuthService::session_from_token(&t).unwrap();
        assert!(s.assigned_roles.is_empty());
        assert!(s.active_role.is_none());
    }

    #[test]
    fn switching_is_offered_only_when_the_token_holds_fewer_roles_than_are_assigned() {
        // Enforcement on: two assigned, one active -> there is something to switch to.
        let on = session(&["admin", "validator_pusat"], &["admin"], Some("admin"));
        assert_eq!(on.switchable_roles().map(|r| r.len()), Some(2));
        // Enforcement off: every assigned role is in the token, the server would refuse.
        let off = session(
            &["admin", "validator_pusat"],
            &["admin", "validator_pusat"],
            None,
        );
        assert!(off.switchable_roles().is_none());
        // One assigned role: nothing to choose.
        let one = session(&["admin"], &["admin"], Some("admin"));
        assert!(one.switchable_roles().is_none());
        // An old token with no assigned_roles claim.
        assert!(session(&[], &["admin"], None).switchable_roles().is_none());
    }

    #[test]
    fn the_acting_role_is_the_claim_or_the_only_role() {
        assert_eq!(
            session(&["a", "b"], &["a"], Some("a")).acting_role(),
            Some("a")
        );
        assert_eq!(session(&[], &["admin"], None).acting_role(), Some("admin"));
        assert_eq!(session(&[], &["a", "b"], None).acting_role(), None);
    }

    #[test]
    fn a_refused_switch_shows_the_servers_message_or_a_sentence_for_the_status() {
        assert_eq!(
            switch_error_message(
                409,
                r#"{"error":"active_role_disabled","message":"Tidak diaktifkan."}"#
            ),
            "Tidak diaktifkan."
        );
        assert_eq!(switch_error_message(401, ""), "Sesi berakhir; masuk ulang.");
        assert_eq!(
            switch_error_message(409, "bukan json"),
            "Pergantian role tidak diizinkan."
        );
        assert_eq!(
            switch_error_message(500, "{}"),
            "Gagal mengganti role (HTTP 500)."
        );
    }
}
