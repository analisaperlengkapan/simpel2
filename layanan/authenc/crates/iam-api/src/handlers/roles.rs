//! Role management HTTP handlers
//!
//! The platform's role model is fixed and seeded (admin + operator_satker +
//! validator_wilayah + validator_pusat, `002_seed.sql`); login builds
//! `realm_access.roles` from the same `user_roles` → `roles` relation these
//! handlers manage. The surface is therefore read + assignment only — role
//! CRUD would drift the seeded model and had no real implementation or
//! consumer anyway.

use axum::{
    Extension, Json,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio_postgres::types::ToSql;
use uuid::Uuid;

use crate::audit_trail::{AdminAction, record_admin_action};
use crate::error::ApiResult;
use crate::middleware::admin_auth::{AdminUser, ClientAddr};
use crate::state::IamApiState;
use authenc_types::AuthencError;
use lib_core::authz::RoleWindow;

/// Optional body for role assignment.
///
/// Absent or empty means a permanent grant, so the original
/// `POST .../roles/{role_id}` callers (which send `{}` or no body) keep working.
/// Supplying `valid_until` turns it into a time-boxed grant.
#[derive(Debug, Default, Deserialize)]
pub struct AssignRoleBody {
    #[serde(default)]
    pub valid_from: Option<DateTime<Utc>>,
    #[serde(default)]
    pub valid_until: Option<DateTime<Utc>>,
}

/// Role response DTO (shape shared with the portal `RoleInfo`)
#[derive(Debug, Serialize)]
pub struct RoleResponse {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
    /// `permission@resource` pairs from `role_permissions`
    pub permissions: Vec<String>,
    /// Number of users currently holding this role
    pub user_count: u64,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

/// GET /api/v1/iam/roles - List roles with permissions and user counts
pub async fn list_roles(
    State(state): State<Arc<IamApiState>>,
) -> ApiResult<Json<Vec<RoleResponse>>> {
    let rows = state
        .database
        .query(
            r#"
            SELECT r.id,
                   r.name,
                   r.description,
                   r.created_at,
                   COALESCE(p.permissions, '{}') AS permissions,
                   COALESCE(u.user_count, 0)    AS user_count
            FROM roles r
            LEFT JOIN (
                SELECT role_id,
                       array_agg(permission || '@' || COALESCE(resource, '*')
                                 ORDER BY resource) AS permissions
                FROM role_permissions
                GROUP BY role_id
            ) p ON p.role_id = r.id
            LEFT JOIN (
                SELECT role_id, COUNT(*) AS user_count
                FROM user_roles
                WHERE authenc.role_grant_active(valid_from, valid_until)
                GROUP BY role_id
            ) u ON u.role_id = r.id
            WHERE r.deleted_at IS NULL
            ORDER BY r.name
            "#,
            &[],
        )
        .await
        .map_err(crate::error::ApiError)?;

    let roles = rows
        .into_iter()
        .map(|row| RoleResponse {
            id: row.get("id"),
            name: row.get("name"),
            description: row.get("description"),
            permissions: row.get("permissions"),
            user_count: row.get::<_, i64>("user_count") as u64,
            created_at: row.get("created_at"),
        })
        .collect();

    Ok(Json(roles))
}

/// POST /api/v1/iam/users/{user_id}/roles/{role_id} - Assign role to user
///
/// The body is optional. Without `valid_until` the grant is permanent; with it
/// the grant lapses on its own. Re-assigning updates the window (so a temporary
/// grant can be made permanent, or extended, without a revoke first).
pub async fn assign_role_to_user(
    State(state): State<Arc<IamApiState>>,
    Extension(admin): Extension<AdminUser>,
    Extension(addr): Extension<ClientAddr>,
    Path((user_id, role_id)): Path<(Uuid, Uuid)>,
    body: Bytes,
) -> ApiResult<StatusCode> {
    // Role and user must both exist — a nonexistent pair must 404, not
    // silently insert a dangling row (user_roles has no FK to roles).
    let role_rows = state
        .database
        .query(
            "SELECT name FROM roles WHERE id = $1 AND deleted_at IS NULL",
            &[&role_id],
        )
        .await
        .map_err(crate::error::ApiError)?;
    let Some(role_row) = role_rows.first() else {
        return Err(crate::error::ApiError(AuthencError::not_found("role")));
    };
    let role_name: String = role_row.get("name");
    let user_exists = state
        .database
        .query("SELECT 1 FROM users WHERE id = $1", &[&user_id])
        .await
        .map_err(crate::error::ApiError)?;
    if user_exists.is_empty() {
        return Err(crate::error::ApiError(AuthencError::not_found("user")));
    }

    // Empty body (or `{}`) is a permanent grant: the original callers send no
    // body at all. Parsing `Bytes` rather than `Json` keeps that working
    // regardless of whether the caller set a Content-Type.
    let window = if body.is_empty() {
        RoleWindow::default()
    } else {
        let requested: AssignRoleBody = serde_json::from_slice(&body).map_err(|e| {
            crate::error::ApiError(AuthencError::validation(format!(
                "Body permintaan tidak valid: {e}"
            )))
        })?;
        RoleWindow {
            valid_from: requested.valid_from,
            valid_until: requested.valid_until,
        }
    };
    window
        .validate(Utc::now())
        .map_err(|e| crate::error::ApiError(AuthencError::validation(e.to_string())))?;

    // Upsert so re-assignment can widen, shorten, or clear a window. The
    // `WHERE` on DO UPDATE keeps a repeat of the identical grant a no-op (zero
    // rows), which is what makes the audit call below "changed only".
    let inserted = state
        .database
        .execute(
            r#"
            INSERT INTO user_roles (user_id, role_id, valid_from, valid_until)
            VALUES ($1, $2, $3, $4)
            ON CONFLICT (user_id, role_id) DO UPDATE
            SET valid_from = EXCLUDED.valid_from,
                valid_until = EXCLUDED.valid_until
            WHERE user_roles.valid_from IS DISTINCT FROM EXCLUDED.valid_from
               OR user_roles.valid_until IS DISTINCT FROM EXCLUDED.valid_until
            "#,
            &[&user_id, &role_id, &window.valid_from, &window.valid_until],
        )
        .await
        .map_err(crate::error::ApiError)?;

    // Only an assignment that actually changed something is an audit event; a
    // repeat of an existing grant is a no-op, not a privilege change.
    if inserted > 0 {
        record_admin_action(
            &state,
            &admin,
            addr,
            AdminAction {
                event: "ROLE_ASSIGN",
                resource_type: "user",
                resource_id: Some(user_id),
                details: serde_json::json!({
                    "role": role_name,
                    "role_id": role_id,
                    "self": user_id == admin.user_id,
                    "valid_from": window.valid_from,
                    "valid_until": window.valid_until,
                }),
            },
        )
        .await;
    }

    Ok(StatusCode::NO_CONTENT)
}

/// DELETE /api/v1/iam/users/{user_id}/roles/{role_id} - Remove role from user
///
/// Refuses to strip the administrator role from the **last** administrator: the
/// console would then have nobody who can use it, and recovery would be a
/// database edit. Removing *your own* admin role is allowed only while another
/// administrator exists, for the same reason.
pub async fn remove_role_from_user(
    State(state): State<Arc<IamApiState>>,
    Extension(admin): Extension<AdminUser>,
    Extension(addr): Extension<ClientAddr>,
    Path((user_id, role_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<StatusCode> {
    let role_rows = state
        .database
        .query("SELECT name FROM roles WHERE id = $1", &[&role_id])
        .await
        .map_err(crate::error::ApiError)?;
    let role_name: String = role_rows.first().map(|r| r.get("name")).unwrap_or_default();

    if lib_core::authz::is_iam_admin_role(&role_name) {
        let others = state
            .database
            .query(
                r#"SELECT COUNT(*) AS n
                   FROM user_roles ur
                   JOIN users u ON u.id = ur.user_id AND u.enabled AND u.deleted_at IS NULL
                   WHERE ur.role_id = $1 AND ur.user_id <> $2
                     AND authenc.role_grant_active(ur.valid_from, ur.valid_until)"#,
                &[&role_id, &user_id],
            )
            .await
            .map_err(crate::error::ApiError)?;
        let remaining: i64 = others.first().map(|r| r.get("n")).unwrap_or(0);
        if remaining == 0 {
            return Err(crate::error::ApiError(AuthencError::conflict(
                "Tidak dapat mencabut role admin dari administrator terakhir.",
            )));
        }
    }

    let affected = state
        .database
        .execute(
            "DELETE FROM user_roles WHERE user_id = $1 AND role_id = $2",
            &[&user_id, &role_id],
        )
        .await
        .map_err(crate::error::ApiError)?;

    if affected == 0 {
        return Err(crate::error::ApiError(AuthencError::not_found(
            "role assignment",
        )));
    }

    // A revoked role must stop working now, not when the access token expires.
    state.revoke_user_sessions(user_id, "role revoked").await;

    record_admin_action(
        &state,
        &admin,
        addr,
        AdminAction {
            event: "ROLE_REVOKE",
            resource_type: "user",
            resource_id: Some(user_id),
            details: serde_json::json!({
                "role": role_name,
                "role_id": role_id,
                "self": user_id == admin.user_id,
            }),
        },
    )
    .await;

    Ok(StatusCode::NO_CONTENT)
}

/// Bulk role grant request.
///
/// `satker_code` (all enabled users of a satker) and `user_ids` (an explicit
/// list) are mutually exclusive. The window is optional and applies to every
/// grant in the call.
#[derive(Debug, Deserialize)]
pub struct BulkAssignRoleBody {
    pub role_id: Uuid,
    #[serde(default)]
    pub satker_code: Option<String>,
    #[serde(default)]
    pub user_ids: Option<Vec<Uuid>>,
    #[serde(default)]
    pub valid_from: Option<DateTime<Utc>>,
    #[serde(default)]
    pub valid_until: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize)]
pub struct BulkAssignRoleResponse {
    pub role: String,
    pub assigned: u64,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_until: Option<DateTime<Utc>>,
}

/// One role grant with its window, including grants that have lapsed.
#[derive(Debug, Serialize)]
pub struct RoleGrantInfo {
    pub role_id: Uuid,
    pub role: String,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_until: Option<DateTime<Utc>>,
    /// Whether the grant is in force *now*.
    pub active: bool,
}

/// GET /api/v1/iam/users/{user_id}/role-grants - every grant and its window
///
/// Returns lapsed grants too (with `active: false`) so an administrator can see
/// what was granted temporarily and when it ended, not just what is live.
pub async fn list_user_role_grants(
    State(state): State<Arc<IamApiState>>,
    Path(user_id): Path<Uuid>,
) -> ApiResult<Json<Vec<RoleGrantInfo>>> {
    let rows = state
        .database
        .query(
            r#"
            SELECT r.id AS role_id,
                   r.name AS role,
                   ur.valid_from,
                   ur.valid_until,
                   authenc.role_grant_active(ur.valid_from, ur.valid_until) AS active
            FROM user_roles ur
            JOIN roles r ON r.id = ur.role_id
            WHERE ur.user_id = $1 AND r.deleted_at IS NULL
            ORDER BY r.name
            "#,
            &[&user_id],
        )
        .await
        .map_err(crate::error::ApiError)?;

    let grants = rows
        .iter()
        .map(|row| RoleGrantInfo {
            role_id: row.get("role_id"),
            role: row.get("role"),
            valid_from: row.get("valid_from"),
            valid_until: row.get("valid_until"),
            active: row.get("active"),
        })
        .collect();

    Ok(Json(grants))
}

/// POST /api/v1/iam/role-grants/bulk - grant one role to many users at once
///
/// One statement, so the whole batch succeeds or fails together. Users that
/// already hold the role are updated to the requested window (or left alone if
/// it is identical), which is what makes "re-run with a later `valid_until`"
/// extend a temporary grant in place.
pub async fn bulk_assign_role(
    State(state): State<Arc<IamApiState>>,
    Extension(admin): Extension<AdminUser>,
    Extension(addr): Extension<ClientAddr>,
    Json(req): Json<BulkAssignRoleBody>,
) -> ApiResult<Json<BulkAssignRoleResponse>> {
    let window = RoleWindow {
        valid_from: req.valid_from,
        valid_until: req.valid_until,
    };
    window
        .validate(Utc::now())
        .map_err(|e| crate::error::ApiError(AuthencError::validation(e.to_string())))?;

    let role_rows = state
        .database
        .query(
            "SELECT name FROM roles WHERE id = $1 AND deleted_at IS NULL",
            &[&req.role_id],
        )
        .await
        .map_err(crate::error::ApiError)?;
    let Some(role_row) = role_rows.first() else {
        return Err(crate::error::ApiError(AuthencError::not_found("role")));
    };
    let role_name: String = role_row.get("name");

    let by_satker = match (req.satker_code.as_deref(), req.user_ids.as_deref()) {
        (Some(code), None) if !code.trim().is_empty() => true,
        (None, Some(ids)) if !ids.is_empty() => false,
        (Some(_), Some(_)) => {
            return Err(crate::error::ApiError(AuthencError::validation(
                "Pilih salah satu: satker_code atau user_ids, bukan keduanya.",
            )));
        }
        _ => {
            return Err(crate::error::ApiError(AuthencError::validation(
                "Sertakan satker_code atau user_ids yang tidak kosong.",
            )));
        }
    };

    let (sql, params): (&str, Vec<&(dyn ToSql + Sync)>) = if by_satker {
        (
            r#"
            INSERT INTO user_roles (user_id, role_id, valid_from, valid_until)
            SELECT u.id, $1, $2, $3
            FROM users u
            WHERE u.enabled AND u.deleted_at IS NULL AND u.satker_code = $4
            ON CONFLICT (user_id, role_id) DO UPDATE
            SET valid_from = EXCLUDED.valid_from,
                valid_until = EXCLUDED.valid_until
            WHERE user_roles.valid_from IS DISTINCT FROM EXCLUDED.valid_from
               OR user_roles.valid_until IS DISTINCT FROM EXCLUDED.valid_until
            "#,
            vec![
                &req.role_id,
                &window.valid_from,
                &window.valid_until,
                &req.satker_code,
            ],
        )
    } else {
        (
            r#"
            INSERT INTO user_roles (user_id, role_id, valid_from, valid_until)
            SELECT u.id, $1, $2, $3
            FROM users u
            WHERE u.enabled AND u.deleted_at IS NULL AND u.id = ANY($4)
            ON CONFLICT (user_id, role_id) DO UPDATE
            SET valid_from = EXCLUDED.valid_from,
                valid_until = EXCLUDED.valid_until
            WHERE user_roles.valid_from IS DISTINCT FROM EXCLUDED.valid_from
               OR user_roles.valid_until IS DISTINCT FROM EXCLUDED.valid_until
            "#,
            vec![
                &req.role_id,
                &window.valid_from,
                &window.valid_until,
                &req.user_ids,
            ],
        )
    };

    let assigned = state
        .database
        .execute(sql, &params)
        .await
        .map_err(crate::error::ApiError)?;

    record_admin_action(
        &state,
        &admin,
        addr,
        AdminAction {
            event: "ROLE_BULK_ASSIGN",
            resource_type: "role",
            resource_id: Some(req.role_id),
            details: serde_json::json!({
                "role": &role_name,
                "satker_code": &req.satker_code,
                "user_ids": &req.user_ids,
                "assigned": assigned,
                "valid_from": window.valid_from,
                "valid_until": window.valid_until,
            }),
        },
    )
    .await;

    Ok(Json(BulkAssignRoleResponse {
        role: role_name,
        assigned,
        valid_from: window.valid_from,
        valid_until: window.valid_until,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The route predates the window: `{}` and a missing body must both mean a
    /// permanent grant, not a validation error.
    #[test]
    fn empty_assign_body_means_permanent() {
        for raw in [&b""[..], &b"{}"[..]] {
            let window = if raw.is_empty() {
                RoleWindow::default()
            } else {
                let b: AssignRoleBody = serde_json::from_slice(raw).unwrap();
                RoleWindow {
                    valid_from: b.valid_from,
                    valid_until: b.valid_until,
                }
            };
            assert_eq!(window, RoleWindow::permanent());
        }
    }

    #[test]
    fn temporary_assign_body_parses_the_window() {
        let b: AssignRoleBody = serde_json::from_str(
            r#"{"valid_from":"2026-12-11T00:00:00Z","valid_until":"2026-12-31T23:59:59Z"}"#,
        )
        .unwrap();
        assert_eq!(b.valid_from, Some("2026-12-11T00:00:00Z".parse().unwrap()));
        assert_eq!(b.valid_until, Some("2026-12-31T23:59:59Z".parse().unwrap()));
    }
}
