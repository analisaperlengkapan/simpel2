//! Shared authentication and authorization helpers for API handlers.
//!
//! This module provides common authorization patterns for REST API endpoints.
//! It includes JWT token extraction, validation, and user identification.
//!
//! ## Usage
//!
//! ```ignore
//! use crate::handlers::auth_helpers::extract_user_from_token;
//!
//! async fn protected_handler(
//!     State(state): State<Arc<ApiState>>,
//!     headers: HeaderMap,
//! ) -> Result<impl IntoResponse, ErrorResponse> {
//!     let user_id = extract_user_from_token(&state, &headers).await?;
//!     // ... handler logic
//! }
//! ```

use std::sync::Arc;

use axum::http::HeaderMap;
use uuid::Uuid;

use crate::state::ApiState;

/// Error response for authorization failures
#[derive(Debug)]
pub struct AuthError {
    pub message: String,
    /// Machine-readable error code for programmatic discrimination.
    /// Avoids fragile `message.contains(…)` checks in callers.
    pub error_code: AuthErrorCode,
}

/// Machine-readable error codes for [`AuthError`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthErrorCode {
    /// Generic unauthorized (missing/invalid/expired token).
    Unauthorized,
    /// User must change password before accessing protected resources.
    PasswordChangeRequired,
}

impl AuthError {
    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            error_code: AuthErrorCode::Unauthorized,
        }
    }

    pub fn password_change_required(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            error_code: AuthErrorCode::PasswordChangeRequired,
        }
    }
}

/// Custom JWT claim marking a **half-authenticated** token: issued AFTER password
/// verification but BEFORE MFA completion. Such a token may ONLY drive the MFA
/// verification step (`/mfa/verify`, `/mfa/verify-recovery`) — it must NEVER be
/// accepted on a protected endpoint, otherwise an attacker with just the password
/// would gain full access and MFA would provide no security.
const MFA_PENDING_CLAIM: &str = "mfa_pending";

pub(crate) fn claims_are_mfa_pending(claims: &authenc_crypto::jwt::TokenClaims) -> bool {
    claims
        .custom
        .get(MFA_PENDING_CLAIM)
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

/// The scope carried by every token minted by `generate_refresh_token` /
/// `generate_refresh_token_with_active_role`. A token without it is some other
/// kind of token (an access token, an MFA temp token, an OAuth2 access token)
/// and must not be exchanged for a session.
pub(crate) const REFRESH_TOKEN_SCOPE: &str = "refresh_token";

/// Whether `claims` may be exchanged for a new session — i.e. this is a token
/// that was actually minted as a **refresh** token and is not a
/// half-authenticated pre-session token.
///
/// The scope test is a positive allowlist on purpose: the refresh endpoint is
/// the one endpoint that mints sessions, so it accepts exactly the one token
/// class intended for it. Denylisting `mfa_pending` alone would keep working
/// until the next half-authenticated token class is invented, and then fail
/// open. Any future pre-session token is rejected here without a code change.
///
/// The `mfa_pending` test is redundant with the scope test for tokens minted
/// today (`generate_mfa_temp_token` sets `scope="mfa"`), but the two are
/// independent facts about a token and a future minting site could satisfy one
/// without the other. Both are checked, in one place, so no caller can forget
/// one of them.
///
/// Mirrors the gRPC path (`crates/grpc/src/service.rs::refresh_token`), which
/// applies the same scope check, so the two transports agree.
pub(crate) fn token_is_exchangeable_for_session(claims: &authenc_crypto::jwt::TokenClaims) -> bool {
    claims.scope.as_deref() == Some(REFRESH_TOKEN_SCOPE) && !claims_are_mfa_pending(claims)
}

/// Refuse a token that was revoked before its `exp`.
///
/// A signature-valid, unexpired token may still have been revoked: logout,
/// a role change, the account being disabled. `validate`/`introspect` (which
/// the other services call) consult the revocation list, but authenc's own
/// self-service endpoints (`/auth/me`, `/auth/refresh`, passkeys, MFA,
/// sessions, password change) only verified the signature, so a revoked token
/// kept working there: it could read the profile, refresh itself and register a
/// new passkey, which is a standing way back in after the account was cut off.
///
/// Fails closed: if the revocation store cannot be read the token is refused,
/// the same call `validate` makes.
pub(crate) async fn ensure_not_revoked(
    state: &Arc<ApiState>,
    claims: &authenc_crypto::jwt::TokenClaims,
) -> Result<(), AuthError> {
    match state
        .revocation_store
        .is_revoked(&claims.jti, claims.sid.as_deref(), &claims.sub, claims.iat)
        .await
    {
        Ok(false) => Ok(()),
        Ok(true) => Err(AuthError::unauthorized("Token has been revoked")),
        Err(e) => {
            tracing::error!("Revocation check failed: {}", e);
            Err(AuthError::unauthorized("Token validation failed"))
        }
    }
}

/// Record that `user_id` completed a login (`last_login_at`, `login_count`).
///
/// Call it from EVERY place that hands out a session token after proving who the caller is: the password
/// login (when no second factor is pending), MFA verification, MFA recovery code, and passkey login.
/// `infra/scripts/check-login-recorded.py` fails CI when one of them forgets. Best effort: a failed stamp
/// is logged and never fails a login the user has already earned.
pub async fn catat_login(state: &Arc<ApiState>, user_id: Uuid) {
    if let Err(e) = authenc_storage::operations::users::record_login(&state.database, user_id).await
    {
        tracing::warn!(error = %e, user_id = %user_id, "could not record the login (last_login_at/login_count)");
    }
}

/// Mint a short-lived (5 min) MFA-pending temp token after a correct password,
/// when the account requires MFA. Carries `mfa_pending=true` so it cannot be used
/// as an access token. The MFA verify handlers exchange it for full tokens.
pub fn generate_mfa_temp_token(state: &Arc<ApiState>, user_id: Uuid) -> Result<String, AuthError> {
    let claims = authenc_crypto::jwt::TokenClaims::new(
        user_id.to_string(),
        state.jwt_service.issuer().to_string(),
        chrono::Duration::minutes(5),
    )
    .with_scope("mfa".to_string())
    .with_custom_claim(MFA_PENDING_CLAIM.to_string(), serde_json::json!(true));

    state
        .jwt_service
        .generate_token(&claims)
        .map_err(|e| AuthError::unauthorized(format!("Failed to issue MFA token: {}", e)))
}

/// Verify a temporary MFA token (from the verify request body or Authorization
/// header) and return the user id. REQUIRES the `mfa_pending` claim, so a regular
/// access token cannot be replayed to skip/spoof the MFA step.
pub async fn verify_mfa_pending_token(
    state: &Arc<ApiState>,
    token: &str,
) -> Result<Uuid, AuthError> {
    let claims = state
        .jwt_service
        .verify_token(token)
        .map_err(|e| AuthError::unauthorized(format!("Invalid or expired token: {}", e)))?;

    if !claims_are_mfa_pending(&claims) {
        return Err(AuthError::unauthorized(
            "Token bukan token verifikasi MFA yang sah",
        ));
    }

    Uuid::parse_str(&claims.sub).map_err(|_| AuthError::unauthorized("Invalid user ID in token"))
}

/// Extract bearer token from Authorization header.
///
/// # Arguments
/// * `headers` - HTTP headers containing Authorization bearer token
///
/// # Returns
/// * `Ok(String)` - The extracted JWT token
/// * `Err(AuthError)` - If token is missing or invalid format
pub fn extract_bearer_token(headers: &HeaderMap) -> Result<String, AuthError> {
    let auth_header = headers
        .get("Authorization")
        .ok_or_else(|| AuthError::unauthorized("Missing Authorization header"))?;

    let auth_str = auth_header
        .to_str()
        .map_err(|_| AuthError::unauthorized("Invalid Authorization header"))?;

    auth_str
        .strip_prefix("Bearer ")
        .map(|s| s.to_string())
        .ok_or_else(|| {
            AuthError::unauthorized("Invalid Authorization format - expected 'Bearer <token>'")
        })
}

/// Extract and validate JWT token, returning the user ID.
///
/// This is the primary helper for protected endpoints that need to identify
/// the authenticated user.
///
/// # Arguments
/// * `state` - API state containing JWT service
/// * `headers` - HTTP headers containing Authorization bearer token
///
/// # Returns
/// * `Ok(Uuid)` - The authenticated user ID
/// * `Err(AuthError)` - If token is invalid or expired
pub async fn extract_user_from_token(
    state: &Arc<ApiState>,
    headers: &HeaderMap,
) -> Result<Uuid, AuthError> {
    let token = extract_bearer_token(headers)?;

    // Validate JWT token
    let claims = state
        .jwt_service
        .verify_token(&token)
        .map_err(|e| AuthError::unauthorized(format!("Invalid or expired token: {}", e)))?;

    // A half-authenticated MFA-pending token must not reach protected endpoints.
    if claims_are_mfa_pending(&claims) {
        return Err(AuthError::unauthorized("MFA verification required"));
    }

    ensure_not_revoked(state, &claims).await?;

    // Extract user ID from subject claim
    Uuid::parse_str(&claims.sub).map_err(|_| AuthError::unauthorized("Invalid user ID in token"))
}

/// Verify JWT token from request body (for APIs that include token in JSON body).
///
/// This is useful for operations that pass the token in the request body
/// instead of the Authorization header.
///
/// # Arguments
/// * `state` - API state containing JWT service
/// * `token` - The JWT token string from request body
///
/// # Returns
/// * `Ok(Uuid)` - The authenticated user ID
/// * `Err(AuthError)` - If token is invalid or expired
pub async fn verify_token_from_body(state: &Arc<ApiState>, token: &str) -> Result<Uuid, AuthError> {
    // Validate JWT token
    let claims = state
        .jwt_service
        .verify_token(token)
        .map_err(|e| AuthError::unauthorized(format!("Invalid or expired token: {}", e)))?;

    // A half-authenticated MFA-pending token must not reach protected endpoints.
    if claims_are_mfa_pending(&claims) {
        return Err(AuthError::unauthorized("MFA verification required"));
    }

    ensure_not_revoked(state, &claims).await?;

    // Extract user ID from subject claim
    Uuid::parse_str(&claims.sub).map_err(|_| AuthError::unauthorized("Invalid user ID in token"))
}

/// Check if the authenticated user is the same as the target user.
///
/// This is useful for self-service operations where users can only
/// modify their own data.
///
/// # Arguments
/// * `authenticated_user_id` - The user ID from the JWT token
/// * `target_user_id` - The user ID being accessed/modified
///
/// # Returns
/// * `Ok(())` - If the user IDs match
/// * `Err(AuthError)` - If the user IDs don't match
pub fn verify_self_or_admin(
    authenticated_user_id: Uuid,
    target_user_id: Uuid,
) -> Result<(), AuthError> {
    if authenticated_user_id != target_user_id {
        return Err(AuthError::unauthorized(
            "You can only access your own resources",
        ));
    }
    Ok(())
}

/// Check whether the authenticated user must change their password before
/// accessing any endpoint other than the password-change endpoint itself.
///
/// Extracts the `require_password_change` claim from the JWT.  Returns
/// `Err(AuthError)` when the flag is `true`, signalling the caller to reject
/// the request with an appropriate HTTP 403 response.
pub fn check_password_change_required(
    state: &Arc<ApiState>,
    headers: &HeaderMap,
) -> Result<(), AuthError> {
    let token = extract_bearer_token(headers)?;
    let claims = state
        .jwt_service
        .verify_token(&token)
        .map_err(|e| AuthError::unauthorized(format!("Invalid or expired token: {}", e)))?;

    check_password_change_required_from_claims(&claims)
}

/// Same as [`check_password_change_required`] but accepts pre-verified claims
/// to avoid double JWT verification when the caller also needs the user ID.
pub fn check_password_change_required_from_claims(
    claims: &authenc_crypto::jwt::TokenClaims,
) -> Result<(), AuthError> {
    // Check the custom `require_password_change` claim embedded by
    // `build_user_custom_claims`.
    let must_change = claims
        .custom
        .get("require_password_change")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    if must_change {
        return Err(AuthError::password_change_required(
            "Anda harus mengubah password sebelum mengakses fitur lain.",
        ));
    }

    Ok(())
}

/// Extract bearer token, verify it, check password-change requirement, and
/// return the user UUID — all in a single JWT verification pass.
///
/// Use this instead of calling `check_password_change_required` followed by
/// `extract_user_from_token` to avoid verifying the JWT twice.
pub async fn extract_user_with_password_check(
    state: &Arc<ApiState>,
    headers: &HeaderMap,
) -> Result<Uuid, AuthError> {
    let token = extract_bearer_token(headers)?;
    let claims = state
        .jwt_service
        .verify_token(&token)
        .map_err(|e| AuthError::unauthorized(format!("Invalid or expired token: {}", e)))?;

    // A half-authenticated MFA-pending token must not reach protected endpoints.
    if claims_are_mfa_pending(&claims) {
        return Err(AuthError::unauthorized("MFA verification required"));
    }

    ensure_not_revoked(state, &claims).await?;

    check_password_change_required_from_claims(&claims)?;

    Uuid::parse_str(&claims.sub).map_err(|_| AuthError::unauthorized("Invalid user ID in token"))
}

/// Builds custom JWT claims for a user (NIP, name, jabatan, etc.)
pub fn build_user_custom_claims(
    user: Option<&authenc_types::User>,
) -> std::collections::HashMap<String, serde_json::Value> {
    let mut custom_claims = std::collections::HashMap::new();
    if let Some(u) = user {
        if let Some(ref nip) = u.nip {
            custom_claims.insert("nip".into(), serde_json::json!(nip));
        }
        // Build display name using the same logic as GET /me:
        // first_name + last_name, falling back to nama, then username.
        let display_name = match (&u.first_name, &u.last_name) {
            (Some(f), Some(l)) => Some(format!("{} {}", f, l)),
            (Some(f), None) => Some(f.clone()),
            (None, Some(l)) => Some(l.clone()),
            _ => u.nama.clone(),
        };
        if let Some(ref name) = display_name {
            custom_claims.insert("name".into(), serde_json::json!(name));
        }
        custom_claims.insert("preferred_username".into(), serde_json::json!(u.username));
        if let Some(ref jabatan) = u.jabatan {
            custom_claims.insert("jabatan".into(), serde_json::json!(jabatan));
        }
        if !u.satker_code.is_empty() {
            custom_claims.insert("satker_code".into(), serde_json::json!(u.satker_code));
        }
        if !u.email.is_empty() {
            custom_claims.insert("email".into(), serde_json::json!(u.email));
        }
        // MFA status
        custom_claims.insert("mfa_enabled".into(), serde_json::json!(u.mfa_enabled));
        // NOTE: mfa_setup_required is NOT simply `!mfa_enabled`.  Whether MFA
        // setup is required depends on the realm's MFA policy (Optional /
        // Required / RequiredForAdmins) which is evaluated during the login
        // flow and surfaced via `LoginResponse.mfa_setup_required`.  Setting
        // the JWT claim to `!mfa_enabled` would incorrectly mark every
        // non-MFA user as needing setup even when the policy is Optional.
        // We default to `false` here; the login handler overrides the
        // session flag when MFA setup is actually required.
        custom_claims.insert("mfa_setup_required".into(), serde_json::json!(false));
        // Password change requirement — always embedded in JWT so frontend
        // route guards and middleware can enforce the redirect without an
        // extra API round-trip.  We always emit the claim (even when false)
        // so the frontend never has to rely on serde(default) to infer the
        // value from a missing key.
        custom_claims.insert(
            "require_password_change".into(),
            serde_json::json!(u.require_password_change),
        );
        // Roles
        let roles: Vec<String> = u.roles.iter().map(|r| r.name.clone()).collect();
        custom_claims.insert("realm_access".into(), serde_json::json!({"roles": roles}));
    }
    custom_claims
}

#[cfg(test)]
mod tests {
    use super::*;
    use authenc_crypto::jwt::TokenClaims;
    use axum::http::HeaderValue;

    #[test]
    fn test_extract_bearer_token_valid() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "Authorization",
            HeaderValue::from_static("Bearer test_token_123"),
        );

        let token = extract_bearer_token(&headers).unwrap();
        assert_eq!(token, "test_token_123");
    }

    #[test]
    fn test_extract_bearer_token_missing() {
        let headers = HeaderMap::new();
        let result = extract_bearer_token(&headers);
        assert!(result.is_err());
        assert!(result.unwrap_err().message.contains("Missing"));
    }

    #[test]
    fn test_extract_bearer_token_wrong_format() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "Authorization",
            HeaderValue::from_static("Basic credentials"),
        );

        let result = extract_bearer_token(&headers);
        assert!(result.is_err());
        assert!(result.unwrap_err().message.contains("expected 'Bearer"));
    }

    #[test]
    fn test_mfa_pending_claim_detection() {
        // A normal token has no mfa_pending claim → treated as fully authenticated.
        let plain = TokenClaims::new(
            Uuid::new_v4().to_string(),
            "iss".to_string(),
            chrono::Duration::minutes(5),
        );
        assert!(!claims_are_mfa_pending(&plain));

        // A half-authenticated token carries mfa_pending=true.
        let pending =
            plain.with_custom_claim(MFA_PENDING_CLAIM.to_string(), serde_json::json!(true));
        assert!(claims_are_mfa_pending(&pending));

        // mfa_pending=false is also treated as not-pending.
        let explicit_false = TokenClaims::new(
            Uuid::new_v4().to_string(),
            "iss".to_string(),
            chrono::Duration::minutes(5),
        )
        .with_custom_claim(MFA_PENDING_CLAIM.to_string(), serde_json::json!(false));
        assert!(!claims_are_mfa_pending(&explicit_false));
    }

    /// Regression test for GHSA-3f53-j8mj-4gx6.
    ///
    /// `/auth/refresh` minted a full session from *any* correctly-signed token.
    /// The decisive case is the half-authenticated MFA temp token, so that
    /// negative assertion is the one that must never be dropped.
    ///
    /// Tokens are minted and verified with a real `JwtService` (not hand-built
    /// structs), so the assertion covers the actual claim shape and scope
    /// strings the crypto layer emits.
    #[test]
    fn only_refresh_tokens_may_be_exchanged_for_a_session() {
        use authenc_crypto::jwt::JwtService;

        let key = JwtService::generate_signing_key();
        let jwt = JwtService::new(
            &key,
            "https://test.example.com".to_string(),
            chrono::Duration::minutes(15),
            chrono::Duration::days(7),
        )
        .unwrap();

        let user = Uuid::new_v4().to_string();

        // A real refresh token — exactly what login/refresh hand out.
        let refresh = jwt.generate_refresh_token(&user, "sid-1").unwrap();
        assert!(
            token_is_exchangeable_for_session(&jwt.verify_token(&refresh).unwrap()),
            "a genuine refresh token must remain exchangeable"
        );

        // A real access token.
        let access = jwt
            .generate_access_token(&user, None, Some("openid profile email".to_string()), None)
            .unwrap();
        assert!(!token_is_exchangeable_for_session(
            &jwt.verify_token(&access).unwrap()
        ));

        // The half-authenticated MFA temp token. Built exactly as
        // `generate_mfa_temp_token` builds it (scope "mfa" + mfa_pending=true);
        // that function needs an `ApiState` and so a live DB, so the claims are
        // reproduced here and then really signed and verified.
        let mfa_temp = jwt
            .generate_token(
                &TokenClaims::new(
                    user.clone(),
                    jwt.issuer().to_string(),
                    chrono::Duration::minutes(5),
                )
                .with_scope("mfa".to_string())
                .with_custom_claim(MFA_PENDING_CLAIM.to_string(), serde_json::json!(true)),
            )
            .unwrap();
        let mfa_claims = jwt.verify_token(&mfa_temp).unwrap();
        assert!(claims_are_mfa_pending(&mfa_claims));
        assert!(
            !token_is_exchangeable_for_session(&mfa_claims),
            "the MFA temp token must never mint a session (GHSA-3f53-j8mj-4gx6)"
        );

        // A token carrying no scope at all.
        let scopeless = jwt
            .generate_token(&TokenClaims::new(
                user,
                jwt.issuer().to_string(),
                chrono::Duration::minutes(5),
            ))
            .unwrap();
        assert!(!token_is_exchangeable_for_session(
            &jwt.verify_token(&scopeless).unwrap()
        ));
    }

    /// Defence in depth: the guard must not depend on every future minting site
    /// remembering to clear `mfa_pending`, so the two facts are checked
    /// independently rather than one implying the other.
    #[test]
    fn a_pending_claim_is_refused_even_with_the_refresh_scope() {
        let contradictory = TokenClaims::new(
            Uuid::new_v4().to_string(),
            "iss".to_string(),
            chrono::Duration::minutes(5),
        )
        .with_scope(REFRESH_TOKEN_SCOPE.to_string())
        .with_custom_claim(MFA_PENDING_CLAIM.to_string(), serde_json::json!(true));
        assert!(claims_are_mfa_pending(&contradictory));
        assert!(!token_is_exchangeable_for_session(&contradictory));
    }

    #[test]
    fn mfa_temp_token_scope_is_not_the_refresh_scope() {
        // Guards the constant against drift from `generate_mfa_temp_token`.
        assert_ne!(REFRESH_TOKEN_SCOPE, "mfa");
    }

    #[test]
    fn test_verify_self_or_admin_same_user() {
        let user_id = Uuid::new_v4();
        let result = verify_self_or_admin(user_id, user_id);
        assert!(result.is_ok());
    }

    #[test]
    fn test_verify_self_or_admin_different_user() {
        let user1 = Uuid::new_v4();
        let user2 = Uuid::new_v4();
        let result = verify_self_or_admin(user1, user2);
        assert!(result.is_err());
        assert!(result.unwrap_err().message.contains("only access your own"));
    }
}
