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
    http::{HeaderValue, StatusCode},
    response::{IntoResponse, Response},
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

/// Serializes every mutation that can change the IAM admin roster. The same
/// key is used by user disable/delete, so two concurrent edits cannot each
/// count the other admin and together leave nobody able to use the console.
pub(crate) const ADMIN_ROSTER_LOCK: i64 = 0x1A2B_3C4D_5E6F;

/// A deferred invariant trigger may reject the commit; surface it as a 409.
fn commit_error(e: tokio_postgres::Error) -> crate::error::ApiError {
    if e.as_db_error()
        .is_some_and(|db| db.message().contains("permanent_admin_required"))
    {
        crate::error::ApiError(AuthencError::conflict(
            "Setidaknya satu administrator permanen harus tetap ada.",
        ))
    } else {
        crate::error::ApiError(AuthencError::database(e.to_string()))
    }
}

/// A temporary IAM-admin grant must not be able to widen role grants — least of
/// all make its own grant permanent — or it could outlive the window it was
/// given. Only a caller holding `admin` with `valid_until IS NULL` may mutate
/// grants; the middleware already proved the caller has an *active* admin role.
async fn require_permanent_iam_admin(state: &IamApiState, admin: &AdminUser) -> ApiResult<()> {
    let rows = state
        .database
        .query(
            r#"
            SELECT r.name
            FROM user_roles ur
            JOIN roles r ON r.id = ur.role_id
            WHERE ur.user_id = $1
              AND r.deleted_at IS NULL
              AND ur.valid_until IS NULL
              AND authenc.role_grant_active(ur.valid_from, ur.valid_until)
            "#,
            &[&admin.user_id],
        )
        .await
        .map_err(crate::error::ApiError)?;

    if rows.iter().any(|row| {
        let name: String = row.get("name");
        lib_core::authz::is_iam_admin_role(&name)
    }) {
        return Ok(());
    }

    Err(crate::error::ApiError(AuthencError::AuthorizationFailed(
        "Hanya admin permanen yang dapat mengubah peran.".into(),
    )))
}

/// Optional body for role assignment.
///
/// Absent or empty means a permanent grant, so the original
/// `POST .../roles/{role_id}` callers (which send `{}` or no body) keep working.
/// Supplying `valid_until` turns it into a time-boxed grant.
/// How a body-bearing assignment treats an existing grant. `replace` (the
/// default, and what an empty body means) rewrites the window; `add_only`
/// creates the grant if absent and leaves an existing one — including a
/// scheduled future window — untouched.
#[derive(Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AssignMode {
    #[default]
    Replace,
    AddOnly,
    /// Edit the expiry of an EXISTING grant only: the start date in the database is kept (never restored from
    /// a stale copy in a client), the new expiry is validated against it in the same transaction, and a missing
    /// grant is a 404 instead of an insert. `valid_from` must not be sent with it.
    ExpiryOnly,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssignRoleBody {
    #[serde(default)]
    pub valid_from: Option<DateTime<Utc>>,
    #[serde(default)]
    pub valid_until: Option<DateTime<Utc>>,
    #[serde(default)]
    pub mode: AssignMode,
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

/// The outcome of [`apply_expiry_only`].
#[derive(Debug, PartialEq, Eq)]
pub struct ExpiryEdit {
    /// The start date the grant has in the database (never one supplied by a client).
    pub valid_from: Option<DateTime<Utc>>,
    /// 1 when the expiry changed, 0 when the stored expiry already was the requested one.
    pub rows_changed: u64,
}

/// Change only the expiry of an EXISTING grant, inside the caller's transaction.
///
/// The row is read under `FOR UPDATE`, the new expiry is validated against the start date the database holds
/// NOW (a screen's copy can be stale: another administrator may have revoked a scheduled grant and assigned the
/// role immediately in another tab), and only `valid_until` is written. A grant that no longer exists is a
/// `not_found`, never an insert.
pub async fn apply_expiry_only(
    tx: &tokio_postgres::Transaction<'_>,
    user_id: Uuid,
    role_id: Uuid,
    valid_until: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Result<ExpiryEdit, AuthencError> {
    let row = tx
        .query_opt(
            "SELECT valid_from, valid_until FROM user_roles \
             WHERE user_id = $1 AND role_id = $2 FOR UPDATE",
            &[&user_id, &role_id],
        )
        .await
        .map_err(|e| AuthencError::database(e.to_string()))?;
    let Some(row) = row else {
        return Err(AuthencError::not_found("role grant"));
    };
    let current_from: Option<DateTime<Utc>> = row.get("valid_from");
    let current_until: Option<DateTime<Utc>> = row.get("valid_until");
    RoleWindow {
        valid_from: current_from,
        valid_until,
    }
    .validate(now)
    .map_err(|e| AuthencError::validation(e.to_string()))?;
    let rows_changed = if current_until == valid_until {
        0
    } else {
        tx.execute(
            "UPDATE user_roles SET valid_until = $3 WHERE user_id = $1 AND role_id = $2",
            &[&user_id, &role_id, &valid_until],
        )
        .await
        .map_err(|e| AuthencError::database(e.to_string()))?
    };
    Ok(ExpiryEdit {
        valid_from: current_from,
        rows_changed,
    })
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
) -> ApiResult<Response> {
    require_permanent_iam_admin(&state, &admin).await?;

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
    let (window, mode) = if body.is_empty() {
        (RoleWindow::default(), AssignMode::Replace)
    } else {
        let requested: AssignRoleBody = serde_json::from_slice(&body).map_err(|e| {
            crate::error::ApiError(AuthencError::validation(format!(
                "Body permintaan tidak valid: {e}"
            )))
        })?;
        if requested.mode == AssignMode::ExpiryOnly && requested.valid_from.is_some() {
            return Err(crate::error::ApiError(AuthencError::validation(
                "mode expiry_only tidak menerima valid_from: awal masa berlaku yang tersimpan dipertahankan"
                    .to_string(),
            )));
        }
        (
            RoleWindow {
                valid_from: requested.valid_from,
                valid_until: requested.valid_until,
            },
            requested.mode,
        )
    };
    let add_only = mode == AssignMode::AddOnly;
    let expiry_only = mode == AssignMode::ExpiryOnly;
    window
        .validate(Utc::now())
        .map_err(|e| crate::error::ApiError(AuthencError::validation(e.to_string())))?;

    // The deferred database invariant (migration 008) validates the post-update
    // roster: a past start with no expiry stays permanent, and a disabled
    // target is not counted. A real last-admin removal is rejected at commit
    // and mapped to 409 by `commit_error`.
    let mut client = state
        .database
        .get_connection()
        .await
        .map_err(crate::error::ApiError)?;
    let tx = client
        .transaction()
        .await
        .map_err(|e| crate::error::ApiError(AuthencError::database(e.to_string())))?;

    // Same lock order as remove_role_from_user: roster lock, then the row.
    // The deferred 008 trigger re-acquires it (re-entrant) at commit.
    if lib_core::authz::is_iam_admin_role(&role_name) {
        tx.execute("SELECT pg_advisory_xact_lock($1)", &[&ADMIN_ROSTER_LOCK])
            .await
            .map_err(|e| crate::error::ApiError(AuthencError::database(e.to_string())))?;
    }

    // The start date the grant ends up with (audit and the scheduled/activated outcome read it).
    let mut valid_from_final = window.valid_from;
    let inserted = if expiry_only {
        let edit = apply_expiry_only(&tx, user_id, role_id, window.valid_until, Utc::now())
            .await
            .map_err(crate::error::ApiError)?;
        valid_from_final = edit.valid_from;
        edit.rows_changed
    } else {
        // Upsert so re-assignment can widen, shorten, or clear a window. The `WHERE` on DO UPDATE keeps a
        // repeat of the identical grant a no-op (zero rows), which is what makes the audit call below
        // "changed only".
        tx.execute(
            r#"
                INSERT INTO user_roles (user_id, role_id, valid_from, valid_until)
                VALUES ($1, $2, $3, $4)
                ON CONFLICT (user_id, role_id) DO UPDATE
                SET valid_from = EXCLUDED.valid_from,
                    valid_until = EXCLUDED.valid_until
                WHERE (NOT $5
                       OR (user_roles.valid_until IS NOT NULL AND user_roles.valid_until <= now()))
                  AND (user_roles.valid_from IS DISTINCT FROM EXCLUDED.valid_from
                       OR user_roles.valid_until IS DISTINCT FROM EXCLUDED.valid_until)
                "#,
            &[
                &user_id,
                &role_id,
                &window.valid_from,
                &window.valid_until,
                &add_only,
            ],
        )
        .await
        .map_err(|e| crate::error::ApiError(AuthencError::database(e.to_string())))?
    };
    let outcome = if inserted > 0 {
        if valid_from_final.is_some_and(|start| start > Utc::now()) {
            "scheduled"
        } else {
            "activated"
        }
    } else if add_only {
        let row = tx
            .query_one(
                "SELECT valid_from, valid_until FROM user_roles WHERE user_id = $1 AND role_id = $2",
                &[&user_id, &role_id],
            )
            .await
            .map_err(|e| crate::error::ApiError(AuthencError::database(e.to_string())))?;
        let valid_from: Option<DateTime<Utc>> = row.get("valid_from");
        let valid_until: Option<DateTime<Utc>> = row.get("valid_until");
        let now = Utc::now();
        if valid_from.is_some_and(|s| s > now) && valid_until.is_none_or(|e| e > now) {
            "scheduled"
        } else {
            "unchanged"
        }
    } else {
        "unchanged"
    };
    tx.commit().await.map_err(commit_error)?;
    drop(client);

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
                    "valid_from": valid_from_final,
                    "valid_until": window.valid_until,
                }),
            },
        )
        .await;
    }

    let mut resp = StatusCode::NO_CONTENT.into_response();
    resp.headers_mut()
        .insert("x-role-assignment", HeaderValue::from_static(outcome));
    Ok(resp)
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
    require_permanent_iam_admin(&state, &admin).await?;

    let role_rows = state
        .database
        .query("SELECT name FROM roles WHERE id = $1", &[&role_id])
        .await
        .map_err(crate::error::ApiError)?;
    let role_name: String = role_rows.first().map(|r| r.get("name")).unwrap_or_default();

    let mut client = state
        .database
        .get_connection()
        .await
        .map_err(crate::error::ApiError)?;
    let tx = client
        .transaction()
        .await
        .map_err(|e| crate::error::ApiError(AuthencError::database(e.to_string())))?;

    if lib_core::authz::is_iam_admin_role(&role_name) {
        tx.execute("SELECT pg_advisory_xact_lock($1)", &[&ADMIN_ROSTER_LOCK])
            .await
            .map_err(|e| crate::error::ApiError(AuthencError::database(e.to_string())))?;
        let others = tx
            .query(
                r#"SELECT COUNT(*) AS n
                   FROM user_roles ur
                   JOIN users u ON u.id = ur.user_id AND u.enabled AND u.deleted_at IS NULL
                   WHERE ur.role_id = $1 AND ur.user_id <> $2
                     AND ur.valid_until IS NULL
                     AND authenc.role_grant_active(ur.valid_from, ur.valid_until)"#,
                &[&role_id, &user_id],
            )
            .await
            .map_err(|e| crate::error::ApiError(AuthencError::database(e.to_string())))?;
        let remaining: i64 = others.first().map(|r| r.get("n")).unwrap_or(0);
        if remaining == 0 {
            tx.rollback().await.ok();
            return Err(crate::error::ApiError(AuthencError::conflict(
                "Tidak dapat mencabut role admin dari administrator terakhir.",
            )));
        }
    }

    let affected = tx
        .execute(
            "DELETE FROM user_roles WHERE user_id = $1 AND role_id = $2",
            &[&user_id, &role_id],
        )
        .await
        .map_err(|e| crate::error::ApiError(AuthencError::database(e.to_string())))?;

    if affected == 0 {
        tx.rollback().await.ok();
        return Err(crate::error::ApiError(AuthencError::not_found(
            "role assignment",
        )));
    }
    tx.commit().await.map_err(commit_error)?;
    drop(client);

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
#[serde(deny_unknown_fields)]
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
    /// Enabled, non-deleted users the selector matched.
    pub matched: u64,
    /// Grants inserted or changed.
    pub changed: u64,
    /// Matched users whose grant already had exactly this window.
    pub unchanged: u64,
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
/// The `eligible`/`upserted` CTEs run in one statement, so `matched`, `changed`
/// and the returned recipient list all describe the same snapshot. In
/// `user_ids` mode the whole batch is rolled back if any requested user is
/// disabled, deleted, or unknown: a named selection must not silently shrink.
pub async fn bulk_assign_role(
    State(state): State<Arc<IamApiState>>,
    Extension(admin): Extension<AdminUser>,
    Extension(addr): Extension<ClientAddr>,
    Json(req): Json<BulkAssignRoleBody>,
) -> ApiResult<Json<BulkAssignRoleResponse>> {
    require_permanent_iam_admin(&state, &admin).await?;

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
            WITH eligible AS (
                SELECT u.id
                FROM users u
                WHERE u.enabled AND u.deleted_at IS NULL AND u.satker_code = $4
            ),
            upserted AS (
                INSERT INTO user_roles (user_id, role_id, valid_from, valid_until)
                SELECT id, $1, $2, $3 FROM eligible WHERE true
                ON CONFLICT (user_id, role_id) DO UPDATE
                SET valid_from = EXCLUDED.valid_from,
                    valid_until = EXCLUDED.valid_until
                WHERE NOT (
                        user_roles.valid_until IS NULL
                        AND authenc.role_grant_active(user_roles.valid_from, user_roles.valid_until)
                        AND (EXCLUDED.valid_from IS NOT NULL OR EXCLUDED.valid_until IS NOT NULL)
                      )
                  AND (
                        user_roles.valid_from IS DISTINCT FROM EXCLUDED.valid_from
                        OR user_roles.valid_until IS DISTINCT FROM EXCLUDED.valid_until
                      )
                RETURNING user_id
            )
            SELECT (SELECT count(*) FROM eligible) AS matched,
                   (SELECT count(*) FROM upserted) AS changed,
                   (SELECT array_agg(user_id) FROM upserted) AS changed_ids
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
            WITH requested AS (
                SELECT DISTINCT unnest($4::uuid[]) AS id
            ),
            eligible AS (
                SELECT u.id
                FROM users u
                WHERE u.enabled AND u.deleted_at IS NULL
                  AND u.id IN (SELECT id FROM requested)
            ),
            missing AS (
                SELECT id FROM requested EXCEPT SELECT id FROM eligible
            ),
            upserted AS (
                INSERT INTO user_roles (user_id, role_id, valid_from, valid_until)
                SELECT id, $1, $2, $3 FROM eligible WHERE true
                ON CONFLICT (user_id, role_id) DO UPDATE
                SET valid_from = EXCLUDED.valid_from,
                    valid_until = EXCLUDED.valid_until
                WHERE NOT (
                        user_roles.valid_until IS NULL
                        AND authenc.role_grant_active(user_roles.valid_from, user_roles.valid_until)
                        AND (EXCLUDED.valid_from IS NOT NULL OR EXCLUDED.valid_until IS NOT NULL)
                      )
                  AND (
                        user_roles.valid_from IS DISTINCT FROM EXCLUDED.valid_from
                        OR user_roles.valid_until IS DISTINCT FROM EXCLUDED.valid_until
                      )
                RETURNING user_id
            )
            SELECT (SELECT count(*) FROM eligible) AS matched,
                   (SELECT count(*) FROM upserted) AS changed,
                   (SELECT array_agg(user_id) FROM upserted) AS changed_ids,
                   (SELECT array_agg(id) FROM missing) AS missing_ids
            "#,
            vec![
                &req.role_id,
                &window.valid_from,
                &window.valid_until,
                &req.user_ids,
            ],
        )
    };

    let mut client = state
        .database
        .get_connection()
        .await
        .map_err(crate::error::ApiError)?;
    let tx = client
        .transaction()
        .await
        .map_err(|e| crate::error::ApiError(AuthencError::database(e.to_string())))?;

    if lib_core::authz::is_iam_admin_role(&role_name) {
        tx.execute("SELECT pg_advisory_xact_lock($1)", &[&ADMIN_ROSTER_LOCK])
            .await
            .map_err(|e| crate::error::ApiError(AuthencError::database(e.to_string())))?;
    }

    // A bounded bulk grant never shortens an existing permanent grant (the
    // upsert WHERE preserves those), so the permanent-admin set is unchanged.
    // Refuse only the case where there is no permanent admin to begin with:
    // the call would leave the IAM console with nobody who can recover it.
    if lib_core::authz::is_iam_admin_role(&role_name)
        && (window.valid_from.is_some() || window.valid_until.is_some())
    {
        let permanent = tx
            .query(
                r#"SELECT COUNT(*) AS n
                   FROM user_roles ur
                   JOIN users u ON u.id = ur.user_id AND u.enabled AND u.deleted_at IS NULL
                   WHERE ur.role_id = $1
                     AND ur.valid_until IS NULL
                     AND authenc.role_grant_active(ur.valid_from, ur.valid_until)"#,
                &[&req.role_id],
            )
            .await
            .map_err(|e| crate::error::ApiError(AuthencError::database(e.to_string())))?;
        let total: i64 = permanent.first().map(|r| r.get("n")).unwrap_or(0);
        if total == 0 {
            tx.rollback().await.ok();
            return Err(crate::error::ApiError(AuthencError::conflict(
                "Tidak ada administrator permanen; grant sementara akan mengunci konsol IAM.",
            )));
        }
    }

    let row = tx
        .query_one(sql, &params)
        .await
        .map_err(|e| crate::error::ApiError(AuthencError::database(e.to_string())))?;
    drop(params);

    if !by_satker && let Some(mut missing) = row.get::<_, Option<Vec<Uuid>>>("missing_ids") {
        missing.sort();
        tx.rollback().await.ok();
        return Err(crate::error::ApiError(AuthencError::validation(format!(
            "Pengguna berikut tidak aktif atau tidak ditemukan: {}",
            missing
                .iter()
                .map(Uuid::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ))));
    }

    let matched: i64 = row.get("matched");
    if matched == 0 {
        tx.rollback().await.ok();
        return Err(crate::error::ApiError(AuthencError::validation(
            "Tidak ada pegawai aktif yang cocok dengan pilihan.",
        )));
    }

    let changed_ids: Vec<Uuid> = row
        .get::<_, Option<Vec<Uuid>>>("changed_ids")
        .unwrap_or_default();
    tx.commit().await.map_err(commit_error)?;
    drop(client);

    let changed = changed_ids.len() as u64;
    let unchanged = (matched as u64).saturating_sub(changed);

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
                "matched": matched,
                "changed": changed,
                "unchanged": unchanged,
                "affected_user_ids": &changed_ids,
                "valid_from": window.valid_from,
                "valid_until": window.valid_until,
            }),
        },
    )
    .await;

    Ok(Json(BulkAssignRoleResponse {
        role: role_name,
        matched: matched as u64,
        changed,
        unchanged,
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
    fn an_add_only_body_does_not_replace_an_existing_window() {
        let b: AssignRoleBody = serde_json::from_slice(br#"{"mode":"add_only"}"#).unwrap();
        assert_eq!(b.mode, AssignMode::AddOnly);
        let b: AssignRoleBody = serde_json::from_slice(b"{}").unwrap();
        assert_eq!(b.mode, AssignMode::Replace);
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

    /// A misspelled field must not silently turn a temporary grant into a
    /// permanent one.
    #[test]
    fn misspelled_window_field_is_rejected() {
        assert!(
            serde_json::from_slice::<AssignRoleBody>(br#"{"valid_untill":"2027-01-01T00:00:00Z"}"#)
                .is_err()
        );
        assert!(
            serde_json::from_slice::<BulkAssignRoleBody>(
                br#"{"role_id":"00000000-0000-0000-0000-000000000002","satker_code":"02.28","valid_until_":"2027-01-01T00:00:00Z"}"#
            )
            .is_err()
        );
    }
}
