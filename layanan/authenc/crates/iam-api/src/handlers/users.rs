//! User management HTTP handlers

use axum::{
    Extension, Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

use crate::audit_trail::{AdminAction, changed_fields, record_admin_action};
use crate::middleware::admin_auth::{AdminUser, ClientAddr};
use crate::{error::ApiResult, state::IamApiState};
use authenc_types::{AuthencError, RealmId, UserId};

/// The 008 deferred trigger rejects a commit that would leave no permanent
/// admin; surface that as a 409 instead of a 500.
fn map_admin_invariant(e: AuthencError) -> AuthencError {
    if e.to_string().contains("permanent_admin_required") {
        AuthencError::conflict("Setidaknya satu administrator permanen harus tetap ada.")
    } else {
        e
    }
}

/// Master realm UUID constant (from migration 001)
const MASTER_REALM_ID: Uuid = Uuid::from_bytes([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);

/// Query parameters for listing users
#[derive(Debug, Deserialize)]
pub struct ListUsersQuery {
    /// Page number (1-indexed)
    #[serde(default = "default_page")]
    pub page: u32,

    /// Items per page (the portal's parameter name; the old handler read
    /// `page_size`, silently ignoring what the frontend actually sent)
    #[serde(default = "default_page_size")]
    pub per_page: u32,

    /// Search query (username, email, nip, nama)
    pub search: Option<String>,

    /// Filter by enabled status
    pub enabled: Option<bool>,

    /// Filter by realm ID
    pub realm_id: Option<Uuid>,
}

fn default_page() -> u32 {
    1
}
fn default_page_size() -> u32 {
    20
}

/// Paginated user list response (canonical envelope shared with the
/// audit-log listing: data/total/page/per_page/total_pages)
#[derive(Debug, Serialize)]
pub struct PaginatedUsers {
    pub data: Vec<UserResponse>,
    pub total: i64,
    pub page: u32,
    pub per_page: u32,
    pub total_pages: u32,
}

/// User response DTO (enriched with pegawai fields)
#[derive(Debug, Serialize)]
pub struct UserResponse {
    pub id: Uuid,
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
    pub phone_number: Option<String>,
    pub satker_code: String,
    /// Name of that satker. Only for one account ([`get_user`]), not for the list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nama_satker: Option<String>,
    pub require_password_change: bool,
    /// Role names from the user_roles → roles relation (the same set the
    /// login flow embeds in `realm_access.roles`)
    pub roles: Vec<String>,
    pub last_login_at: Option<chrono::DateTime<chrono::Utc>>,
    pub realm_id: Option<Uuid>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

/// Update user request: what an administrator decides about an account.
///
/// Who the account belongs to is not among it. Name, NIP, address, post and satker
/// come from MySIMKARI (`crate::provisioning`), so a request that carries one is
/// refused instead of having it silently dropped.
#[derive(Debug, Deserialize)]
pub struct UpdateUserRequest {
    pub enabled: Option<bool>,
    pub require_password_change: Option<bool>,
    #[serde(flatten)]
    pub others: serde_json::Map<String, serde_json::Value>,
}

impl UpdateUserRequest {
    /// `null` counts as absent: that is how a console from before this rule sends
    /// the fields it leaves alone.
    fn refuse_identity_fields(&self) -> Result<(), AuthencError> {
        if self.others.values().all(serde_json::Value::is_null) {
            return Ok(());
        }
        Err(AuthencError::validation(
            "Data pegawai pada akun hanya berasal dari MySIMKARI. Gunakan Perbarui dari MySIMKARI di halaman detail pengguna.",
        ))
    }
}

/// Reset password request
#[derive(Debug, Deserialize)]
pub struct ResetPasswordRequest {
    pub new_password: String,
}

/// Enable MFA response
#[derive(Debug, Serialize)]
pub struct EnableMfaResponse {
    pub secret: String,
    pub qr_code: String,
}

/// Convert domain User to API UserResponse DTO
fn user_to_response(user: &authenc_types::domain::user::User) -> UserResponse {
    UserResponse {
        id: user.id,
        username: user.username.clone(),
        email: user.email.clone(),
        first_name: user.first_name.clone(),
        last_name: user.last_name.clone(),
        enabled: user.enabled,
        email_verified: user.email_verified,
        mfa_enabled: user.mfa_enabled,
        nip: user.nip.clone(),
        nama: user.nama.clone(),
        jabatan: user.jabatan.clone(),
        phone_number: user.phone_number.clone(),
        satker_code: user.satker_code.clone(),
        nama_satker: None,
        require_password_change: user.require_password_change,
        roles: user.roles.iter().map(|r| r.name.clone()).collect(),
        last_login_at: user.last_login_at,
        realm_id: user.realm_id,
        created_at: user.created_at,
        updated_at: user.updated_at,
    }
}

/// GET /api/v1/iam/users - List users with pagination and search
pub async fn list_users(
    State(state): State<Arc<IamApiState>>,
    Query(params): Query<ListUsersQuery>,
) -> ApiResult<Json<PaginatedUsers>> {
    let realm_id = RealmId::from_uuid(params.realm_id.unwrap_or(MASTER_REALM_ID));
    let per_page = params.per_page.clamp(1, 100);
    let page = params.page.max(1);
    let offset = ((page - 1) * per_page) as usize;
    let limit = per_page as usize;

    let (users, total) = if let Some(ref search) = params.search {
        state
            .user_service
            .search_users_paginated(realm_id, search, params.enabled, offset, limit)
            .await
            .map_err(crate::error::ApiError)?
    } else {
        let total = state
            .user_service
            .count_users_filtered(realm_id, params.enabled)
            .await
            .map_err(crate::error::ApiError)?;
        let users = state
            .user_service
            .list_users_filtered(realm_id, params.enabled, offset, limit)
            .await
            .map_err(crate::error::ApiError)?;
        (users, total)
    };

    let total_pages = if total > 0 {
        (total as u32).div_ceil(per_page)
    } else {
        0
    };

    let response = PaginatedUsers {
        data: users.iter().map(user_to_response).collect(),
        total,
        page,
        per_page,
        total_pages,
    };

    Ok(Json(response))
}

/// GET /api/v1/iam/users/{id} - Get user details
pub async fn get_user(
    State(state): State<Arc<IamApiState>>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<UserResponse>> {
    let user = state
        .user_service
        .get_user(UserId::from_uuid(id))
        .await
        .map_err(crate::error::ApiError)?;

    let mut response = user_to_response(&user);
    response.nama_satker = satker_name(&state, &user.satker_code).await;
    Ok(Json(response))
}

/// What MySIMKARI calls this satker. `None` when it is unknown or integrasi does not
/// answer quickly: the page then shows the code, and never waits for a name.
async fn satker_name(state: &IamApiState, code: &str) -> Option<String> {
    let client = state.integrasi_client.as_ref()?;
    if code.trim().is_empty() {
        return None;
    }
    let lookup = client.get_satker_by_code(code);
    match tokio::time::timeout(std::time::Duration::from_secs(2), lookup).await {
        Ok(Ok(satker)) => satker
            .map(|s| s.nama_satker)
            .filter(|name| !name.trim().is_empty()),
        Ok(Err(e)) => {
            tracing::warn!("satker name lookup failed: {e}");
            None
        }
        Err(_) => {
            tracing::warn!("satker name lookup timed out");
            None
        }
    }
}

/// PUT /api/v1/iam/users/{id} - Switch an account on or off, or make its user choose
/// a new password.
pub async fn update_user(
    State(state): State<Arc<IamApiState>>,
    Extension(admin): Extension<AdminUser>,
    Extension(addr): Extension<ClientAddr>,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateUserRequest>,
) -> ApiResult<Json<UserResponse>> {
    req.refuse_identity_fields()
        .map_err(crate::error::ApiError)?;
    // An administrator must not be able to lock themselves out of the console —
    // and thereby, if they are the last one, everybody: disabling one's own
    // account is refused (create a second admin first, and let *them* do it).
    if id == admin.user_id && req.enabled == Some(false) {
        return Err(crate::error::ApiError(AuthencError::validation(
            "Anda tidak dapat menonaktifkan akun Anda sendiri.",
        )));
    }
    // Names of the fields this request carries, for the audit row (no values).
    let audit_fields = changed_fields(&[
        ("enabled", req.enabled.is_some()),
        (
            "require_password_change",
            req.require_password_change.is_some(),
        ),
    ]);
    let audit_enabled = req.enabled;
    let update_req = authenc_types::domain::UpdateUserRequest {
        enabled: req.enabled,
        require_password_change: req.require_password_change,
        ..Default::default()
    };

    // Disabling an admin removes them from the roster. The deferred database
    // invariant (migration 008) is the race guard; this check gives the caller
    // a clear 409 in the common case.
    if req.enabled == Some(false) {
        let target = state
            .database
            .query(
                r#"SELECT 1 FROM user_roles ur
                   JOIN users u ON u.id = ur.user_id AND u.enabled AND u.deleted_at IS NULL
                   WHERE ur.user_id = $1
                     AND ur.role_id = (SELECT id FROM roles WHERE name = 'admin' AND deleted_at IS NULL)
                     AND ur.valid_until IS NULL
                     AND authenc.role_grant_active(ur.valid_from, ur.valid_until)"#,
                &[&id],
            )
            .await
            .map_err(crate::error::ApiError)?;
        if !target.is_empty() {
            let row = state
                .database
                .query_one(
                    r#"SELECT COUNT(*) AS n FROM user_roles ur
                       JOIN users u ON u.id = ur.user_id AND u.enabled AND u.deleted_at IS NULL
                       WHERE ur.role_id = (SELECT id FROM roles WHERE name = 'admin' AND deleted_at IS NULL)
                         AND ur.user_id <> $1
                         AND ur.valid_until IS NULL
                         AND authenc.role_grant_active(ur.valid_from, ur.valid_until)"#,
                    &[&id],
                )
                .await
                .map_err(crate::error::ApiError)?;
            let remaining: i64 = row.get("n");
            if remaining == 0 {
                return Err(crate::error::ApiError(AuthencError::conflict(
                    "Tidak dapat menonaktifkan administrator permanen terakhir.",
                )));
            }
        }
    }

    let user = state
        .user_service
        .update_user(UserId::from_uuid(id), update_req)
        .await
        .map_err(|e| crate::error::ApiError(map_admin_invariant(e)))?;

    // Disabling an account must cut its live sessions, not wait for expiry.
    if audit_enabled == Some(false) {
        state.revoke_user_sessions(id, "user disabled").await;
    }

    record_admin_action(
        &state,
        &admin,
        addr,
        AdminAction {
            event: "USER_UPDATE",
            resource_type: "user",
            resource_id: Some(id),
            details: serde_json::json!({
                "fields": audit_fields,
                "enabled": audit_enabled,
            }),
        },
    )
    .await;

    Ok(Json(user_to_response(&user)))
}

/// DELETE /api/v1/iam/users/{id} - Delete user (soft delete)
pub async fn delete_user(
    State(state): State<Arc<IamApiState>>,
    Extension(admin): Extension<AdminUser>,
    Extension(addr): Extension<ClientAddr>,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    if id == admin.user_id {
        return Err(crate::error::ApiError(AuthencError::validation(
            "Anda tidak dapat menghapus akun Anda sendiri.",
        )));
    }

    // Deleting an admin removes them from the roster. The deferred database
    // invariant (migration 008) is the race guard; this check gives a clear 409.
    let target = state
        .database
        .query(
            r#"SELECT 1 FROM user_roles ur
               JOIN users u ON u.id = ur.user_id AND u.enabled AND u.deleted_at IS NULL
               WHERE ur.user_id = $1
                 AND ur.role_id = (SELECT id FROM roles WHERE name = 'admin' AND deleted_at IS NULL)
                 AND ur.valid_until IS NULL
                 AND authenc.role_grant_active(ur.valid_from, ur.valid_until)"#,
            &[&id],
        )
        .await
        .map_err(crate::error::ApiError)?;
    if !target.is_empty() {
        let row = state
            .database
            .query_one(
                r#"SELECT COUNT(*) AS n FROM user_roles ur
                   JOIN users u ON u.id = ur.user_id AND u.enabled AND u.deleted_at IS NULL
                   WHERE ur.role_id = (SELECT id FROM roles WHERE name = 'admin' AND deleted_at IS NULL)
                     AND ur.user_id <> $1
                     AND ur.valid_until IS NULL
                     AND authenc.role_grant_active(ur.valid_from, ur.valid_until)"#,
                &[&id],
            )
            .await
            .map_err(crate::error::ApiError)?;
        let remaining: i64 = row.get("n");
        if remaining == 0 {
            return Err(crate::error::ApiError(AuthencError::conflict(
                "Tidak dapat menghapus administrator permanen terakhir.",
            )));
        }
    }

    state
        .user_service
        .delete_user(UserId::from_uuid(id))
        .await
        .map_err(|e| crate::error::ApiError(map_admin_invariant(e)))?;

    state.revoke_user_sessions(id, "user deleted").await;

    record_admin_action(
        &state,
        &admin,
        addr,
        AdminAction {
            event: "USER_DELETE",
            resource_type: "user",
            resource_id: Some(id),
            details: serde_json::json!({ "soft_delete": true }),
        },
    )
    .await;

    Ok(StatusCode::NO_CONTENT)
}

/// POST /api/v1/iam/users/{id}/password/reset - Reset user password
pub async fn reset_user_password(
    State(state): State<Arc<IamApiState>>,
    Extension(admin): Extension<AdminUser>,
    Extension(addr): Extension<ClientAddr>,
    Path(id): Path<Uuid>,
    Json(req): Json<ResetPasswordRequest>,
) -> ApiResult<StatusCode> {
    let update_req = authenc_types::domain::UpdateUserRequest {
        username: None,
        email: None,
        satker_code: None,
        first_name: None,
        last_name: None,
        nip: None,
        nama: None,
        jabatan: None,
        phone_number: None,
        phone_verified: None,
        require_password_change: Some(true),
        password: Some(req.new_password),
        enabled: None,
        email_verified: None,
        mfa_enabled: None,
        attributes: None,
    };

    state
        .user_service
        .update_user(UserId::from_uuid(id), update_req)
        .await
        .map_err(crate::error::ApiError)?;

    // Whoever held the old password must lose their sessions with it.
    state
        .revoke_user_sessions(id, "password reset by administrator")
        .await;

    // The new password is deliberately NOT in the row — only the fact of the
    // reset and that the user is forced to change it.
    record_admin_action(
        &state,
        &admin,
        addr,
        AdminAction {
            event: "PASSWORD_RESET",
            resource_type: "user",
            resource_id: Some(id),
            details: serde_json::json!({ "require_password_change": true }),
        },
    )
    .await;

    Ok(StatusCode::NO_CONTENT)
}

/// POST /api/v1/iam/users/{id}/mfa/enable - Enable MFA for user
pub async fn enable_user_mfa(
    State(state): State<Arc<IamApiState>>,
    Extension(admin): Extension<AdminUser>,
    Extension(addr): Extension<ClientAddr>,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<serde_json::Value>> {
    state
        .user_service
        .enable_mfa(UserId::from_uuid(id))
        .await
        .map_err(crate::error::ApiError)?;

    record_admin_action(
        &state,
        &admin,
        addr,
        AdminAction {
            event: "MFA_ENABLE",
            resource_type: "user",
            resource_id: Some(id),
            details: serde_json::json!({}),
        },
    )
    .await;

    Ok(Json(serde_json::json!({
        "message": "MFA enabled successfully"
    })))
}

/// POST /api/v1/iam/users/{id}/mfa/disable - Disable MFA for user
///
/// Switching off somebody's second factor is the single most account-takeover-
/// shaped thing this API can do, so it is audited like nothing else here.
pub async fn disable_user_mfa(
    State(state): State<Arc<IamApiState>>,
    Extension(admin): Extension<AdminUser>,
    Extension(addr): Extension<ClientAddr>,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    state
        .user_service
        .disable_mfa(UserId::from_uuid(id))
        .await
        .map_err(crate::error::ApiError)?;

    record_admin_action(
        &state,
        &admin,
        addr,
        AdminAction {
            event: "MFA_DISABLE",
            resource_type: "user",
            resource_id: Some(id),
            details: serde_json::json!({ "self": id == admin.user_id }),
        },
    )
    .await;

    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::UpdateUserRequest;

    fn refused(body: serde_json::Value) -> bool {
        serde_json::from_value::<UpdateUserRequest>(body)
            .unwrap()
            .refuse_identity_fields()
            .is_err()
    }

    #[test]
    fn an_identity_field_is_refused_whatever_it_is_called() {
        for field in [
            "nip",
            "nama",
            "email",
            "jabatan",
            "satker_code",
            "first_name",
            "last_name",
            "username",
            "phone_number",
        ] {
            let mut body = serde_json::json!({ "enabled": true });
            body[field] = "x".into();
            assert!(refused(body), "{field} must not be typed");
        }
    }

    #[test]
    fn what_an_administrator_decides_goes_through() {
        assert!(!refused(serde_json::json!({ "enabled": false })));
        assert!(!refused(
            serde_json::json!({ "require_password_change": true })
        ));
        // The list page of an older console sends the fields it leaves alone as null.
        assert!(!refused(
            serde_json::json!({ "enabled": true, "email": null, "first_name": null })
        ));
    }
}

#[cfg(test)]
mod admin_invariant_tests {
    use super::map_admin_invariant;
    use authenc_types::AuthencError;

    #[test]
    fn trigger_rejection_maps_to_conflict() {
        let mapped = map_admin_invariant(AuthencError::database(
            "Query execution failed: P0001: permanent_admin_required",
        ));
        assert!(matches!(mapped, AuthencError::Conflict(_)));
    }

    #[test]
    fn other_database_errors_stay_database_errors() {
        let mapped = map_admin_invariant(AuthencError::database("connection reset"));
        assert!(matches!(mapped, AuthencError::DatabaseError(_)));
    }
}
