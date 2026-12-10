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

use axum::{
    Json,
    extract::{Path, Query, State},
};
use deadpool_postgres::Pool;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use lib_core::authz::{
    ADMIN_ROLES, Capability, Feature, FeatureSet, ROLE_CATALOG, is_admin_role, role_info,
    role_label,
};
use lib_perlengkapan::response::ApiResponse;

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

/// Refuse an update that would leave every administrator without the
/// Otorisasi page: the page is how the next change is made, so removing it
/// from all admin roles locks the installation out of its own configuration.
fn ensure_admin_retains_otorisasi(overrides: &BTreeMap<String, RoleOverride>) -> AppResult<()> {
    let retained = ADMIN_ROLES
        .iter()
        .any(|role| features_for_role(role, overrides).contains(Feature::AdminOtorisasi));
    if retained {
        Ok(())
    } else {
        Err(AppError::BadRequest(
            "Minimal satu role administrator harus tetap memiliki fitur 'Otorisasi & Fitur'."
                .to_string(),
        ))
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
    claims: Claims,
    Path(role): Path<String>,
    Json(req): Json<RbacUpdateRequest>,
) -> AppResult<Json<ApiResponse<RbacMatrix>>> {
    require_admin(&claims)?;
    let role = normalize_role(&role)?;
    let features = sanitize_features(&role, &req.features)?;
    let keys: Vec<String> = features.iter().map(|f| f.key().to_string()).collect();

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
    hypothetical.insert(
        role.clone(),
        RoleOverride {
            features: keys.clone(),
        },
    );
    ensure_admin_retains_otorisasi(&hypothetical)?;
    save_role_features(&tx, &role, &keys, Some(claims.user_id)).await?;
    save_role_revision(&tx, &role, next_revision, Some(claims.user_id)).await?;
    tx.commit().await?;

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
    let removed = delete_role_features(&tx, &role).await?;
    if removed {
        let next_revision = revision_of(&role, &revisions) + 1;
        save_role_revision(&tx, &role, next_revision, Some(claims.user_id)).await?;
    }
    tx.commit().await?;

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
