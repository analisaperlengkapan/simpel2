//! Dynamic feature/menu authorization per role.
//!
//! [`lib_core::authz::Capability`] is a compile-time table answering "may this
//! role perform this kind of action". This module answers a different
//! question — "which application surfaces does this role see" — and lets an
//! administrator edit that answer without a deploy.
//!
//! The catalogue and the default policy live in `lib_core::authz` so the
//! backend, the sidebar and the admin matrix cannot drift apart. This module
//! only stores overrides: a role with no row uses the default, which keeps a
//! newly added feature available to the default roles without a migration.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::{
    Json,
    extract::{Path, Query, State},
};
use deadpool_postgres::Pool;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use lib_core::authz::{
    ADMIN_ROLES, Capability, Feature, FeatureSet, IAM_ADMIN_ROLES, ROLE_CATALOG, is_admin_role,
    role_info, role_label,
};
use lib_perlengkapan::audit::{AuditAction, AuditEvent};
use lib_perlengkapan::response::ApiResponse;

use crate::contracts::AuditSink;
use crate::shared::error::{AppError, AppResult};
use crate::shared::grpc::clients::AuthencClient;
use crate::shared::middleware::Claims;

// ═════════════════════════════════════════════════════════════════════════
// Wire types
// ═════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RbacFeature {
    pub key: String,
    pub label: String,
    pub group: String,
    pub group_label: String,
    /// Administration pages are also gated by [`Capability::Administer`], so a
    /// non-admin role can never reach them however the matrix is set.
    pub admin_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RbacRole {
    pub role: String,
    pub label: String,
    pub description: String,
    pub is_admin: bool,
    /// True when the row exists in `rbac_role_features`; false means the
    /// displayed list is the built-in default.
    pub configured: bool,
    /// Durable optimistic-lock token. 0 means no change has ever been made;
    /// it survives a reset, so a stale editor cannot reuse an old value.
    pub revision: i64,
    pub features: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RbacMatrix {
    pub features: Vec<RbacFeature>,
    pub roles: Vec<RbacRole>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RbacUpdateRequest {
    pub features: Vec<String>,
    pub expected_revision: i64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RbacRevisionQuery {
    pub expected_revision: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MyFeatures {
    pub features: Vec<String>,
}

// ═════════════════════════════════════════════════════════════════════════
// Repository
// ═════════════════════════════════════════════════════════════════════════

const SELECT_ROLE_FEATURES: &str = "SELECT role_key, features FROM perlengkapan.rbac_role_features";
const SELECT_ROLE_REVISIONS: &str =
    "SELECT role_key, revision FROM perlengkapan.rbac_role_revisions";

#[derive(Debug, Clone)]
struct RoleOverride {
    features: Vec<String>,
}

/// Advisory lock held for the whole matrix write. The invariant "at least one
/// administrator keeps Otorisasi" spans different role keys, so a per-role row
/// lock cannot protect it: two concurrent saves for different roles would each
/// read the old matrix and both pass validation.
const RBAC_WRITE_LOCK: &str = "perlengkapan.rbac_role_features";

async fn load_overrides_where<C: deadpool_postgres::GenericClient>(
    client: &C,
    sql: &str,
    params: &[&(dyn tokio_postgres::types::ToSql + Sync)],
) -> AppResult<BTreeMap<String, RoleOverride>> {
    let rows = client.query(sql, params).await?;
    let mut out = BTreeMap::new();
    for row in rows {
        let role: String = row.get("role_key");
        let features: Vec<String> = row.get("features");
        out.insert(role.trim().to_ascii_lowercase(), RoleOverride { features });
    }
    Ok(out)
}

/// Overrides for exactly the roles the caller holds.
async fn load_overrides(
    pool: &Pool,
    roles: &[String],
) -> AppResult<BTreeMap<String, RoleOverride>> {
    if roles.is_empty() {
        return Ok(BTreeMap::new());
    }
    let roles: Vec<String> = roles
        .iter()
        .map(|r| r.trim().to_ascii_lowercase())
        .collect();
    let client = pool.get().await?;
    let sql = format!("{SELECT_ROLE_FEATURES} WHERE role_key = ANY($1)");
    let params: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> = vec![&roles];
    load_overrides_where(&client, &sql, &params).await
}

async fn load_all_overrides<C: deadpool_postgres::GenericClient>(
    client: &C,
) -> AppResult<BTreeMap<String, RoleOverride>> {
    load_overrides_where(client, SELECT_ROLE_FEATURES, &[]).await
}

async fn load_revisions_where<C: deadpool_postgres::GenericClient>(
    client: &C,
    sql: &str,
    params: &[&(dyn tokio_postgres::types::ToSql + Sync)],
) -> AppResult<BTreeMap<String, i64>> {
    let rows = client.query(sql, params).await?;
    let mut out = BTreeMap::new();
    for row in rows {
        let role: String = row.get("role_key");
        let revision: i64 = row.get("revision");
        out.insert(role.trim().to_ascii_lowercase(), revision);
    }
    Ok(out)
}

async fn load_all_revisions<C: deadpool_postgres::GenericClient>(
    client: &C,
) -> AppResult<BTreeMap<String, i64>> {
    load_revisions_where(client, SELECT_ROLE_REVISIONS, &[]).await
}

async fn save_role_features<C: deadpool_postgres::GenericClient>(
    client: &C,
    role: &str,
    features: &[String],
    updated_by: Option<Uuid>,
) -> AppResult<()> {
    let features = features.to_vec();
    let params: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> =
        vec![&role, &features, &updated_by];
    client
        .execute(
            "INSERT INTO perlengkapan.rbac_role_features (role_key, features, updated_at, updated_by) \
             VALUES ($1, $2, NOW(), $3) \
             ON CONFLICT (role_key) DO UPDATE \
             SET features = EXCLUDED.features, updated_at = NOW(), updated_by = EXCLUDED.updated_by",
            &params,
        )
        .await?;
    Ok(())
}

async fn save_role_revision<C: deadpool_postgres::GenericClient>(
    client: &C,
    role: &str,
    revision: i64,
    updated_by: Option<Uuid>,
) -> AppResult<()> {
    let params: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> =
        vec![&role, &revision, &updated_by];
    client
        .execute(
            "INSERT INTO perlengkapan.rbac_role_revisions (role_key, revision, updated_at, updated_by) \
             VALUES ($1, $2, NOW(), $3) \
             ON CONFLICT (role_key) DO UPDATE \
             SET revision = EXCLUDED.revision, updated_at = NOW(), updated_by = EXCLUDED.updated_by",
            &params,
        )
        .await?;
    Ok(())
}

async fn delete_role_features<C: deadpool_postgres::GenericClient>(
    client: &C,
    role: &str,
) -> AppResult<bool> {
    let rows = client
        .execute(
            "DELETE FROM perlengkapan.rbac_role_features WHERE role_key = $1",
            &[&role],
        )
        .await?;
    Ok(rows > 0)
}

/// Effective features for a caller: the union of each role's override or
/// default.
pub async fn effective_features(pool: &Pool, roles: &[String]) -> AppResult<FeatureSet> {
    let overrides = load_overrides(pool, roles).await?;
    let features: BTreeMap<String, Vec<String>> = overrides
        .into_iter()
        .map(|(role, entry)| (role, entry.features))
        .collect();
    Ok(FeatureSet::resolve(
        roles.iter().map(String::as_str),
        &features,
    ))
}

// ═════════════════════════════════════════════════════════════════════════
// Matrix assembly
// ═════════════════════════════════════════════════════════════════════════

fn feature_catalog() -> Vec<RbacFeature> {
    Feature::ALL
        .iter()
        .map(|f| RbacFeature {
            key: f.key().to_string(),
            label: f.label().to_string(),
            group: f.group().key().to_string(),
            group_label: f.group().label().to_string(),
            admin_only: f.is_admin_surface(),
        })
        .collect()
}

/// Role keys in the order the admin page shows them: the shared catalogue
/// first, then any override or revision rows for roles the catalogue does not
/// know yet (a role minted in authenc before `ROLE_CATALOG` caught up).
fn role_keys(
    overrides: &BTreeMap<String, RoleOverride>,
    revisions: &BTreeMap<String, i64>,
    iam_roles: &[String],
) -> Vec<String> {
    let mut keys: Vec<String> = ROLE_CATALOG.iter().map(|r| r.key.to_string()).collect();
    for raw in iam_roles {
        let Ok(key) = normalize_role(raw) else {
            tracing::warn!(role = %raw, "mengabaikan nama role IAM yang tidak valid");
            continue;
        };
        if !keys.iter().any(|k| k == &key) {
            keys.push(key);
        }
    }
    for key in overrides.keys().chain(revisions.keys()) {
        if !keys.iter().any(|k| k == key) {
            keys.push(key.clone());
        }
    }
    keys
}

fn features_for_role(role: &str, overrides: &BTreeMap<String, RoleOverride>) -> FeatureSet {
    let configured = overrides
        .get(&role.trim().to_ascii_lowercase())
        .map(|entry| FeatureSet::from_keys(entry.features.iter().map(String::as_str)))
        .unwrap_or_else(|| FeatureSet::default_for_role(role));

    // Admin pages are unreachable for non-admin roles (AdminLayout), so do not
    // advertise them as grantable in the matrix either.
    let mut set = configured;
    if !is_admin_role(role) {
        set.remove_admin_surfaces();
    }
    set
}

async fn build_matrix(pool: &Pool, authenc: &AuthencClient) -> AppResult<RbacMatrix> {
    // Enrich the compiled catalogue with roles that exist only in IAM. A
    // failure here must not hide the stored matrix: administrators can still
    // edit configured roles while authenc is unreachable.
    let iam_roles = match authenc.list_roles().await {
        Ok(roles) => roles,
        Err(error) => {
            tracing::warn!(%error, "gagal memuat daftar role IAM untuk matriks Otorisasi");
            Vec::new()
        }
    };
    let mut client = pool.get().await?;
    let tx = client.transaction().await?;
    // One snapshot for both tables: a writer committing between the two SELECTs
    // could otherwise pair old features with a newer revision, and the editor
    // would load a token that lets a stale save through.
    tx.execute("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ", &[])
        .await?;
    let overrides = load_all_overrides(&tx).await?;
    let revisions = load_all_revisions(&tx).await?;
    tx.commit().await?;
    let roles = role_keys(&overrides, &revisions, &iam_roles)
        .into_iter()
        .map(|role| {
            let info = role_info(&role);
            RbacRole {
                label: role_label(&role),
                description: info
                    .map(|i| i.description.to_string())
                    .unwrap_or_else(|| "Role dari penyedia identitas".to_string()),
                is_admin: is_admin_role(&role),
                configured: overrides.contains_key(&role.to_ascii_lowercase()),
                revision: revision_of(&role, &revisions),
                features: features_for_role(&role, &overrides)
                    .keys()
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
                role,
            }
        })
        .collect();

    Ok(RbacMatrix {
        features: feature_catalog(),
        roles,
    })
}

// ═════════════════════════════════════════════════════════════════════════
// Validation
// ═════════════════════════════════════════════════════════════════════════

fn normalize_role(raw: &str) -> AppResult<String> {
    let role = raw.trim().to_ascii_lowercase();
    let valid = !role.is_empty()
        && role.len() <= 64
        && role
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if valid {
        Ok(role)
    } else {
        Err(AppError::BadRequest(format!(
            "Nama role tidak valid: '{}'",
            raw.trim()
        )))
    }
}

/// Validate the submitted feature keys and drop administration surfaces for a
/// role that cannot reach them.
fn sanitize_features(role: &str, requested: &[String]) -> AppResult<BTreeSet<Feature>> {
    let mut features = BTreeSet::new();
    for raw in requested {
        let feature = Feature::parse(raw).ok_or_else(|| {
            AppError::BadRequest(format!("Fitur tidak dikenal: '{}'", raw.trim()))
        })?;
        if feature.is_admin_surface() && !is_admin_role(role) {
            continue;
        }
        features.insert(feature);
    }
    Ok(features)
}

/// `keys` (what the editor sent, all known to this version) plus every stored key this version does
/// not recognise. Unknown keys grant nothing here (`FeatureSet::from_keys` drops them) but belong to a
/// version that does know them.
fn with_unknown_keys_kept(mut keys: Vec<String>, stored: &[String]) -> Vec<String> {
    for key in stored {
        if Feature::parse(key).is_none() && !keys.contains(key) {
            keys.push(key.clone());
        }
    }
    keys
}

fn revision_of(role: &str, revisions: &BTreeMap<String, i64>) -> i64 {
    revisions
        .get(&role.trim().to_ascii_lowercase())
        .copied()
        .unwrap_or(0)
}

/// Reject a save built from an outdated matrix. A missing revision row is the
/// built-in default (revision 0); the counter is durable across resets.
fn check_revision(role: &str, expected: i64, revisions: &BTreeMap<String, i64>) -> AppResult<()> {
    if expected == revision_of(role, revisions) {
        Ok(())
    } else {
        Err(AppError::Conflict(format!(
            "Otorisasi role '{}' sudah diubah administrator lain. Muat ulang matriks sebelum menyimpan.",
            role_label(role)
        )))
    }
}

/// Refuse an update that would leave the people who administer the system
/// without the Otorisasi page: the page is how the next change is made, so
/// removing it locks the installation out of its own configuration.
///
/// "The people who administer" are the holders of the roles the identity
/// provider really issues ([`IAM_ADMIN_ROLES`], today `admin`). `ADMIN_ROLES`
/// also lists `superadmin` and `admin_pusat`, which the API accepts but no seed
/// creates and nobody holds; counting them let `PUT /admin/rbac/admin` with an
/// empty list through (200) and left every real administrator with no feature
/// at all (seen on staging v0.1.3-rc1).
fn ensure_admin_retains_otorisasi(overrides: &BTreeMap<String, RoleOverride>) -> AppResult<()> {
    let retained = IAM_ADMIN_ROLES
        .iter()
        .all(|role| features_for_role(role, overrides).contains(Feature::AdminOtorisasi));
    if retained {
        Ok(())
    } else {
        Err(AppError::BadRequest(
            "Role administrator harus tetap memiliki fitur 'Otorisasi & Fitur'.".to_string(),
        ))
    }
}

/// Audit row for a change to the authorization matrix. It names the role and
/// the feature keys that were added or removed, the revision, and who did it;
/// no personal data of the people holding the role.
fn matrix_audit_event(
    claims: &Claims,
    action_name: &str,
    role: &str,
    message: String,
    before: &BTreeSet<String>,
    after: &BTreeSet<String>,
    revision: i64,
) -> AuditEvent {
    let acting_role = claims.acting_role(ADMIN_ROLES);
    let nama = crate::shared::actor::label_of(claims).unwrap_or_else(|| claims.username.clone());
    AuditEvent::new("admin", AuditAction::Update, "rbac_role")
        .actor(claims.user_id, nama)
        .role(acting_role)
        .action_name(action_name)
        .resource_id(role.to_string())
        .message(message)
        .metadata(serde_json::json!({
            "revision": revision,
            "added": after.difference(before).collect::<Vec<_>>(),
            "removed": before.difference(after).collect::<Vec<_>>(),
        }))
}

fn feature_keys(set: &FeatureSet) -> BTreeSet<String> {
    set.keys().into_iter().map(str::to_string).collect()
}

/// The change is already committed when this runs, so a failed audit write is
/// logged loudly instead of turning a saved change into an error response the
/// administrator would retry.
async fn log_matrix_change(audit: &Arc<dyn AuditSink>, event: AuditEvent) {
    if let Err(e) = audit.log(event).await {
        tracing::error!(error = %e, "gagal mencatat perubahan matriks otorisasi ke jejak audit");
    }
}

// ═════════════════════════════════════════════════════════════════════════
// Handlers
// ═════════════════════════════════════════════════════════════════════════

fn require_admin(claims: &Claims) -> AppResult<()> {
    claims.require_capability(Capability::Administer)
}

/// GET /admin/rbac — every role and the features it currently sees.
pub async fn get_rbac_matrix(
    State(pool): State<Pool>,
    State(authenc): State<AuthencClient>,
    claims: Claims,
) -> AppResult<Json<ApiResponse<RbacMatrix>>> {
    require_admin(&claims)?;
    let matrix = build_matrix(&pool, &authenc).await?;
    Ok(Json(ApiResponse::success(
        matrix,
        "Matriks otorisasi dimuat".to_string(),
    )))
}

/// PUT /admin/rbac/{role} — replace one role's feature list.
pub async fn update_rbac_role(
    State(pool): State<Pool>,
    State(authenc): State<AuthencClient>,
    State(audit): State<Arc<dyn AuditSink>>,
    claims: Claims,
    Path(role): Path<String>,
    Json(req): Json<RbacUpdateRequest>,
) -> AppResult<Json<ApiResponse<RbacMatrix>>> {
    require_admin(&claims)?;
    let role = normalize_role(&role)?;
    let features = sanitize_features(&role, &req.features)?;
    let mut keys: Vec<String> = features.iter().map(|f| f.key().to_string()).collect();

    let mut client = pool.get().await?;
    let tx = client.transaction().await?;
    tx.execute(
        "SELECT pg_advisory_xact_lock(hashtext($1)::bigint)",
        &[&RBAC_WRITE_LOCK],
    )
    .await?;

    let mut hypothetical = load_all_overrides(&tx).await?;
    let revisions = load_all_revisions(&tx).await?;
    check_revision(&role, req.expected_revision, &revisions)?;
    let next_revision = revision_of(&role, &revisions) + 1;
    let before = feature_keys(&features_for_role(&role, &hypothetical));
    // Keep what this version cannot read: a stored key that a NEWER version added (and that a
    // rollback therefore cannot show in the editor) must survive an unrelated save, or the grant
    // is silently lost and a later redeploy does not bring it back.
    if let Some(stored) = hypothetical.get(&role) {
        keys = with_unknown_keys_kept(keys, &stored.features);
    }
    hypothetical.insert(
        role.clone(),
        RoleOverride {
            features: keys.clone(),
        },
    );
    if is_admin_role(&role) {
        ensure_admin_retains_otorisasi(&hypothetical)?;
    }
    // This version means exactly the list it writes, including taking `dashboard` away. The trigger of
    // migration V034 undoes a removal of that key by a writer that does not say so (an older pod during
    // a rolling deploy or after a rollback).
    tx.execute(
        "SELECT set_config('perlengkapan.rbac_exact_write', 'on', true)",
        &[],
    )
    .await?;
    save_role_features(&tx, &role, &keys, Some(claims.user_id)).await?;
    save_role_revision(&tx, &role, next_revision, Some(claims.user_id)).await?;
    tx.commit().await?;

    let after = feature_keys(&features_for_role(&role, &hypothetical));
    log_matrix_change(
        &audit,
        matrix_audit_event(
            &claims,
            "admin.rbac.update",
            &role,
            format!("Otorisasi role '{}' diubah", role_label(&role)),
            &before,
            &after,
            next_revision,
        ),
    )
    .await;

    let matrix = build_matrix(&pool, &authenc).await?;
    Ok(Json(ApiResponse::success(
        matrix,
        format!("Otorisasi role '{}' disimpan", role_label(&role)),
    )))
}

/// DELETE /admin/rbac/{role} — drop the override and return to the default.
pub async fn reset_rbac_role(
    State(pool): State<Pool>,
    State(authenc): State<AuthencClient>,
    State(audit): State<Arc<dyn AuditSink>>,
    claims: Claims,
    Path(role): Path<String>,
    Query(revision): Query<RbacRevisionQuery>,
) -> AppResult<Json<ApiResponse<RbacMatrix>>> {
    require_admin(&claims)?;
    let role = normalize_role(&role)?;

    let mut client = pool.get().await?;
    let tx = client.transaction().await?;
    tx.execute(
        "SELECT pg_advisory_xact_lock(hashtext($1)::bigint)",
        &[&RBAC_WRITE_LOCK],
    )
    .await?;
    let revisions = load_all_revisions(&tx).await?;
    check_revision(&role, revision.expected_revision, &revisions)?;
    let before_overrides = load_all_overrides(&tx).await?;
    let before = feature_keys(&features_for_role(&role, &before_overrides));
    let mut after_overrides = before_overrides.clone();
    after_overrides.remove(&role);
    if is_admin_role(&role) {
        ensure_admin_retains_otorisasi(&after_overrides)?;
    }
    let removed = delete_role_features(&tx, &role).await?;
    let mut next_revision = revision_of(&role, &revisions);
    if removed {
        next_revision += 1;
        save_role_revision(&tx, &role, next_revision, Some(claims.user_id)).await?;
    }
    tx.commit().await?;

    if removed {
        let after = feature_keys(&features_for_role(&role, &after_overrides));
        log_matrix_change(
            &audit,
            matrix_audit_event(
                &claims,
                "admin.rbac.reset",
                &role,
                format!(
                    "Otorisasi role '{}' dikembalikan ke bawaan",
                    role_label(&role)
                ),
                &before,
                &after,
                next_revision,
            ),
        )
        .await;
    }

    let matrix = build_matrix(&pool, &authenc).await?;
    let message = if removed {
        format!(
            "Otorisasi role '{}' dikembalikan ke bawaan",
            role_label(&role)
        )
    } else {
        format!("Role '{}' sudah memakai bawaan", role_label(&role))
    };
    Ok(Json(ApiResponse::success(matrix, message)))
}

/// GET /authz/features — the surfaces the caller may see, derived from the
/// roles in the token and the administrator's overrides.
pub async fn get_my_features(
    State(pool): State<Pool>,
    claims: Claims,
) -> AppResult<Json<ApiResponse<MyFeatures>>> {
    let roles: Vec<String> = claims.role_set().iter().map(str::to_string).collect();
    let mut features = effective_features(&pool, &roles).await?;
    if !claims.can(Capability::Administer) {
        features.remove_admin_surfaces();
    }
    Ok(Json(ApiResponse::success(
        MyFeatures {
            features: features.keys().into_iter().map(str::to_string).collect(),
        },
        "Fitur untuk sesi ini dimuat".to_string(),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_core::authz::FeatureGroup;

    fn keys(features: &[&str]) -> Vec<String> {
        features.iter().map(|f| f.to_string()).collect()
    }

    #[test]
    fn a_save_keeps_stored_keys_this_version_does_not_know() {
        // A newer version stored `fitur_masa_depan`; the editor of this version cannot show it.
        let saved = with_unknown_keys_kept(
            keys(&["bantuan_faq"]),
            &keys(&["bantuan_faq", "bantuan_panduan", "fitur_masa_depan"]),
        );
        // The known key the editor unchecked stays removed; the unknown key survives.
        assert_eq!(saved, keys(&["bantuan_faq", "fitur_masa_depan"]));
    }

    #[test]
    fn a_save_does_not_duplicate_or_invent_unknown_keys() {
        assert_eq!(
            with_unknown_keys_kept(keys(&["bantuan_faq"]), &keys(&["bantuan_faq"])),
            keys(&["bantuan_faq"])
        );
        assert_eq!(
            with_unknown_keys_kept(keys(&[]), &keys(&["fitur_masa_depan", "fitur_masa_depan"])),
            keys(&["fitur_masa_depan"])
        );
    }

    fn entry(features: &[&str]) -> RoleOverride {
        RoleOverride {
            features: keys(features),
        }
    }

    #[test]
    fn the_catalogue_covers_every_group_in_order() {
        let catalog = feature_catalog();
        assert_eq!(catalog.len(), Feature::ALL.len());
        let mut groups: Vec<&str> = catalog.iter().map(|f| f.group.as_str()).collect();
        groups.dedup();
        let expected: Vec<&str> = FeatureGroup::ALL.iter().map(|g| g.key()).collect();
        assert_eq!(groups, expected);
    }

    #[test]
    fn an_iam_role_outside_the_catalog_is_offered_and_saves_from_default() {
        let overrides = BTreeMap::new();
        let revisions = BTreeMap::new();
        let roles = role_keys(
            &overrides,
            &revisions,
            &[
                " Auditor_Eksternal ".to_string(),
                "admin".to_string(),
                "operator_satker".to_string(),
            ],
        );

        assert_eq!(
            roles
                .iter()
                .filter(|role| role.as_str() == "auditor_eksternal")
                .count(),
            1
        );
        assert_eq!(
            roles.iter().filter(|role| role.as_str() == "admin").count(),
            1
        );
        assert_eq!(
            roles
                .iter()
                .filter(|role| role.as_str() == "operator_satker")
                .count(),
            1
        );

        // The first save starts from revision 0, exactly like a catalog role.
        assert_eq!(revision_of("auditor_eksternal", &revisions), 0);
        assert!(check_revision("auditor_eksternal", 0, &revisions).is_ok());
        let saved = sanitize_features("auditor_eksternal", &keys(&["bank_aset_daftar"])).unwrap();
        assert!(saved.contains(&Feature::BankAsetDaftar));
    }

    #[test]
    fn a_role_name_is_normalised_and_bad_names_are_refused() {
        assert_eq!(
            normalize_role("  Operator_Satker ").unwrap(),
            "operator_satker"
        );
        let long = "x".repeat(65);
        for bad in ["", "   ", "admin role", "role;drop", long.as_str()] {
            assert!(normalize_role(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn an_unknown_feature_is_refused() {
        let err = sanitize_features("operator_satker", &keys(&["pakaian_jenis", "fitur_typo"]));
        assert!(err.is_err());
    }

    #[test]
    fn admin_surfaces_are_dropped_for_a_non_admin_role() {
        let set = sanitize_features("operator_satker", &keys(&["pakaian_jenis", "admin_master"]))
            .unwrap();
        assert!(set.contains(&Feature::PakaianJenis));
        assert!(!set.contains(&Feature::AdminMaster));
    }

    #[test]
    fn an_admin_role_may_keep_admin_surfaces() {
        let set = sanitize_features("admin", &keys(&["pakaian_jenis", "admin_master"])).unwrap();
        assert!(set.contains(&Feature::AdminMaster));
    }

    #[test]
    fn every_admin_role_cannot_lose_the_otorisasi_page_at_once() {
        let mut overrides = BTreeMap::new();
        for role in ADMIN_ROLES {
            overrides.insert(role.to_string(), entry(&[]));
        }
        assert!(ensure_admin_retains_otorisasi(&overrides).is_err());

        overrides.insert("admin".to_string(), entry(&["admin_otorisasi"]));
        assert!(ensure_admin_retains_otorisasi(&overrides).is_ok());
    }

    // Terbukti di staging v0.1.3-rc1: PUT /admin/rbac/admin dengan daftar kosong dijawab 200 dan
    // pemegang `admin` kehilangan semua fitur, karena penjaga menghitung `superadmin` dan
    // `admin_pusat` (ada di katalog, tak dipegang siapa pun) sebagai administrator yang masih punya
    // halaman Otorisasi.
    #[test]
    fn emptying_the_admin_role_alone_is_refused_even_though_other_admin_keys_exist() {
        let mut overrides = BTreeMap::new();
        overrides.insert("admin".to_string(), entry(&[]));
        assert!(ensure_admin_retains_otorisasi(&overrides).is_err());

        // `admin` tanpa Otorisasi tetapi dengan fitur lain tetap ditolak: yang dijaga halamannya.
        overrides.insert(
            "admin".to_string(),
            entry(&["admin_audit", "bank_aset_daftar"]),
        );
        assert!(ensure_admin_retains_otorisasi(&overrides).is_err());

        // Peran admin lain boleh diubah selama `admin` tetap memilikinya.
        let mut overrides = BTreeMap::new();
        overrides.insert("superadmin".to_string(), entry(&[]));
        overrides.insert("admin_pusat".to_string(), entry(&[]));
        assert!(ensure_admin_retains_otorisasi(&overrides).is_ok());
    }

    // Sebelum perbaikan ini mengubah matriks tidak meninggalkan baris apa pun di
    // `perlengkapan.audit_log` (terbukti di staging v0.1.3-rc1: nol baris setelah PUT dan DELETE).
    #[test]
    fn a_matrix_change_is_audited_with_what_was_added_and_removed_and_who_did_it() {
        let claims = Claims::with_roles(Uuid::from_u128(7), "200000000000000005", ["admin"]);
        let before: BTreeSet<String> = ["bank_aset_daftar", "pakaian_jenis"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let after: BTreeSet<String> = ["pakaian_jenis", "pakaian_laporan"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let event = matrix_audit_event(
            &claims,
            "admin.rbac.update",
            "approver_satker",
            "Otorisasi role 'Approver Satker' diubah".to_string(),
            &before,
            &after,
            3,
        );
        assert_eq!(event.module, "admin");
        assert_eq!(event.resource_type, "rbac_role");
        assert_eq!(event.resource_id.as_deref(), Some("approver_satker"));
        assert_eq!(event.action_name.as_deref(), Some("admin.rbac.update"));
        assert_eq!(event.actor_role.as_deref(), Some("admin"));
        assert_eq!(event.actor_user_id, Some(Uuid::from_u128(7)));
        let meta = event.metadata.as_ref().expect("metadata");
        assert_eq!(meta["revision"], 3);
        assert_eq!(meta["added"], serde_json::json!(["pakaian_laporan"]));
        assert_eq!(meta["removed"], serde_json::json!(["bank_aset_daftar"]));
    }

    #[test]
    fn the_default_has_revision_zero_and_the_counter_is_normalised() {
        let mut revisions = BTreeMap::new();
        assert_eq!(revision_of("operator_satker", &revisions), 0);
        revisions.insert("operator_satker".to_string(), 1);
        assert_eq!(revision_of(" Operator_Satker ", &revisions), 1);
    }

    #[test]
    fn two_editors_from_the_same_revision_cannot_both_save() {
        let mut revisions = BTreeMap::new();
        // Both editors loaded the built-in default (revision 0).
        assert!(check_revision("operator_satker", 0, &revisions).is_ok());

        // The first save creates revision 1.
        revisions.insert("operator_satker".to_string(), 1);

        // The second save still carries revision 0 and must be refused.
        assert!(matches!(
            check_revision("operator_satker", 0, &revisions),
            Err(AppError::Conflict(_))
        ));
        // A fresh editor that loaded revision 1 can save.
        assert!(check_revision("operator_satker", 1, &revisions).is_ok());
    }

    fn advance(revisions: &mut BTreeMap<String, i64>, role: &str) -> i64 {
        let next = revision_of(role, revisions) + 1;
        revisions.insert(role.to_string(), next);
        next
    }

    #[test]
    fn a_save_reset_recreate_advances_past_a_stale_editor() {
        let role = "operator_satker";
        let mut revisions = BTreeMap::new();

        // Ana loads the role after its first save (revision 1).
        assert_eq!(advance(&mut revisions, role), 1);

        // Budi resets it (revision 2), then saves a replacement (revision 3).
        assert_eq!(advance(&mut revisions, role), 2);
        assert_eq!(advance(&mut revisions, role), 3);

        // Ana's stale save AND stale reset must both be refused.
        assert!(matches!(
            check_revision(role, 1, &revisions),
            Err(AppError::Conflict(_))
        ));
        assert!(matches!(
            check_revision(role, 1, &revisions),
            Err(AppError::Conflict(_))
        ));
        // Only an editor that loaded the replacement revision may proceed.
        assert!(check_revision(role, 3, &revisions).is_ok());
    }
}
