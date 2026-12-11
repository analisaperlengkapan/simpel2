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
use crate::handlers::pegawai::pegawai_aktif;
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
    pub satker_code: String,
    pub require_password_change: bool,
    /// Role names from the user_roles → roles relation (the same set the
    /// login flow embeds in `realm_access.roles`)
    pub roles: Vec<String>,
    pub last_login_at: Option<chrono::DateTime<chrono::Utc>>,
    pub realm_id: Option<Uuid>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

/// Create user request
#[derive(Debug, Deserialize)]
pub struct CreateUserRequest {
    pub username: String,
    pub email: String,
    pub password: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub enabled: Option<bool>,
    pub realm_id: Option<Uuid>,
    pub nip: Option<String>,
    pub nama: Option<String>,
    pub jabatan: Option<String>,
    pub satker_code: Option<String>,
}

/// Update user request
#[derive(Debug, Deserialize)]
pub struct UpdateUserRequest {
    pub email: Option<String>,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub enabled: Option<bool>,
    pub nip: Option<String>,
    pub nama: Option<String>,
    pub jabatan: Option<String>,
    pub satker_code: Option<String>,
    pub require_password_change: Option<bool>,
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
        satker_code: user.satker_code.clone(),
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

/// POST /api/v1/iam/users - Create user
pub async fn create_user(
    State(state): State<Arc<IamApiState>>,
    Extension(admin): Extension<AdminUser>,
    Extension(addr): Extension<ClientAddr>,
    Json(req): Json<CreateUserRequest>,
) -> ApiResult<(StatusCode, Json<UserResponse>)> {
    // Normalize the employee number once: validation, persistence, and later
    // exact lookups must all use the same value.
    let nip = req
        .nip
        .as_deref()
        .map(authenc_types::normalize_nip)
        .filter(|n| !n.is_empty());
    let mut satker_code = req
        .satker_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    // A known roster employee must pass the same eligibility checks as the
    // lookup, even when the admin cleared the preview and typed the NIP by
    // hand. Otherwise a rejected preview can be bypassed with a different
    // username and email, creating an enabled account for an inactive
    // employee or a second account for the same NIP.
    if let Some(nip_str) = nip.as_deref() {
        let realm_id = RealmId::from_uuid(req.realm_id.unwrap_or(MASTER_REALM_ID));
        // A NIP is an employee identity, not a login name: a second account
        // with the same stored NIP is a duplicate even when the NIP is not in
        // the current roster.
        let existing = state
            .user_service
            .get_users_by_nip(nip_str, realm_id)
            .await
            .map_err(crate::error::ApiError)?;
        if !existing.is_empty() {
            return Err(crate::error::ApiError(AuthencError::conflict(
                "NIP ini sudah memiliki akun. Buka detail pengguna yang ada.",
            )));
        }
        if let Some(client) = state.integrasi_client.as_ref()
            && let Some(p) = client
                .get_pegawai_by_nip(nip_str)
                .await
                .map_err(crate::error::ApiError)?
        {
            if !pegawai_aktif(&p) {
                return Err(crate::error::ApiError(AuthencError::validation(
                    "Pegawai ini berstatus tidak aktif di MySIMKARI; akun tidak dibuat.",
                )));
            }
            // The roster is authoritative for a known employee: a satker
            // captured before a transfer must not survive into the account.
            // Only an unmapped roster row needs (and accepts) the admin's
            // manual code.
            let roster_satker = p.kode_satker.trim();
            if !roster_satker.is_empty() {
                satker_code = Some(roster_satker.to_string());
            }
            if satker_code.is_none() {
                return Err(crate::error::ApiError(AuthencError::validation(
                    "Satker pegawai belum terpetakan di MySIMKARI; isi kode satker atau perbaiki data roster.",
                )));
            }
        }
    }

    // Captured before `req` is moved into the domain request. Names and codes
    // only — never the password.
    let audit_username = req.username.clone();
    let audit_satker = satker_code.clone();
    let audit_enabled = req.enabled;
    let create_req = authenc_types::domain::CreateUserRequest {
        username: req.username,
        email: req.email,
        password: req.password,
        realm_id: Some(req.realm_id.unwrap_or(MASTER_REALM_ID)),
        satker_code: satker_code.unwrap_or_default(),
        first_name: req.first_name,
        last_name: req.last_name,
        nip,
        nama: req.nama,
        jabatan: req.jabatan,
        phone_number: None,
        organization_id: None,
        roles: None,
        attributes: None,
        enabled: req.enabled,
    };

    let user = state
        .user_service
        .create_user(create_req)
        .await
        .map_err(crate::error::ApiError)?;

    record_admin_action(
        &state,
        &admin,
        addr,
        AdminAction {
            event: "USER_CREATE",
            resource_type: "user",
            resource_id: Some(user.id),
            details: serde_json::json!({
                "username": audit_username,
                "satker_code": audit_satker,
                "enabled": audit_enabled,
            }),
        },
    )
    .await;

    Ok((StatusCode::CREATED, Json(user_to_response(&user))))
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

    Ok(Json(user_to_response(&user)))
}

/// Whether an update moved the account to another satker. `before` is `None` when the
/// request did not touch the satker at all, which is not a move.
fn satker_moved(before: Option<&str>, after: &str) -> bool {
    before.is_some_and(|before| before != after)
}

/// PUT /api/v1/iam/users/{id} - Update user
pub async fn update_user(
    State(state): State<Arc<IamApiState>>,
    Extension(admin): Extension<AdminUser>,
    Extension(addr): Extension<ClientAddr>,
    Path(id): Path<Uuid>,
    Json(mut req): Json<UpdateUserRequest>,
) -> ApiResult<Json<UserResponse>> {
    // An administrator must not be able to lock themselves out of the console —
    // and thereby, if they are the last one, everybody: disabling one's own
    // account is refused (create a second admin first, and let *them* do it).
    if id == admin.user_id && req.enabled == Some(false) {
        return Err(crate::error::ApiError(AuthencError::validation(
            "Anda tidak dapat menonaktifkan akun Anda sendiri.",
        )));
    }
    // Normalize a NIP update the same way as create; a padded value must not
    // become a second exact-lookup miss.
    if let Some(nip) = req.nip.as_deref() {
        let normalized = authenc_types::normalize_nip(nip);
        req.nip = (!normalized.is_empty()).then_some(normalized);
    }
    // Names of the fields this request carries, for the audit row (no values).
    let audit_fields = changed_fields(&[
        ("email", req.email.is_some()),
        ("first_name", req.first_name.is_some()),
        ("last_name", req.last_name.is_some()),
        ("enabled", req.enabled.is_some()),
        ("nip", req.nip.is_some()),
        ("nama", req.nama.is_some()),
        ("jabatan", req.jabatan.is_some()),
        ("satker_code", req.satker_code.is_some()),
        (
            "require_password_change",
            req.require_password_change.is_some(),
        ),
    ]);
    let audit_enabled = req.enabled;
    let audit_satker = req.satker_code.clone();
    // Read before the change, to know afterwards whether the account moved.
    let satker_before = if req.satker_code.is_some() {
        Some(
            state
                .user_service
                .get_user(UserId::from_uuid(id))
                .await
                .map_err(crate::error::ApiError)?
                .satker_code,
        )
    } else {
        None
    };
    // A move to another satker is a narrowing of what the account may see, so it is
    // fail-closed: the sessions are cut BEFORE the change and the request is refused
    // if that cannot be done, leaving everything as it was and the same request safe
    // to repeat. (Afterwards the same revoke runs again, below, to also cover a token
    // issued in between.) Revoking only after the change would leave a move reported
    // as done with the old satker's data still open to the old token, and a retry
    // would not repair it, since the satker would no longer be changing.
    //
    // The price of this order, accepted on purpose: if the update is then rejected
    // (a taken e-mail address in the same request, say) the account's sessions are
    // already cut and its user signs in again although nothing moved. That costs one
    // login; the other order can leave the old scope open. Making the two atomic
    // would take one transaction around the revocation store and the user update,
    // which neither takes today.
    let moving = req
        .satker_code
        .as_deref()
        .is_some_and(|after| satker_moved(satker_before.as_deref(), after));
    if moving {
        state
            .try_revoke_user_sessions(id, "satker changing")
            .await
            .map_err(crate::error::ApiError)?;
    }
    let update_req = authenc_types::domain::UpdateUserRequest {
        username: None,
        email: req.email,
        satker_code: req.satker_code,
        first_name: req.first_name,
        last_name: req.last_name,
        nip: req.nip,
        nama: req.nama,
        jabatan: req.jabatan,
        phone_number: None,
        phone_verified: None,
        require_password_change: req.require_password_change,
        password: None,
        enabled: req.enabled,
        email_verified: None,
        mfa_enabled: None,
        attributes: None,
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
    // Moving an account to another satker must do the same. The satker code is a
    // claim in the access token and the data scoping reads it from there, so a token
    // issued before the move would keep showing the old satker's data until it
    // expired. The user signs in again and gets the new code.
    if satker_moved(satker_before.as_deref(), &user.satker_code) {
        state.revoke_user_sessions(id, "satker changed").await;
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
                "satker_code": audit_satker,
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
    use super::satker_moved;

    #[test]
    fn a_different_satker_is_a_move() {
        assert!(satker_moved(Some("006019999010001KD"), "006019999020001KD"));
        // From no satker at all to one is a move too: the old tokens carry no scope.
        assert!(satker_moved(Some(""), "006019999020001KD"));
    }

    #[test]
    fn the_same_satker_or_none_given_is_not_a_move() {
        assert!(!satker_moved(
            Some("006019999010001KD"),
            "006019999010001KD"
        ));
        // The request did not carry a satker, so nothing was read beforehand.
        assert!(!satker_moved(None, "006019999010001KD"));
        assert!(!satker_moved(None, ""));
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
