//! Audit log HTTP handlers
//!
//! Reads the real `authenc.audit_logs` table (written by the API's security
//! monitoring middleware). The response contract matches the portal's
//! `AuditLogEntry` / `PaginatedResponse` shapes — the previous handler was a
//! silent-empty stub, so the portal defined the contract first.

use axum::{
    Json,
    extract::{Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio_postgres::types::ToSql;
use uuid::Uuid;

use crate::error::ApiResult;
use crate::state::IamApiState;
use authenc_types::AuthencError;

/// Hard cap on export size — the export endpoint streams a single response,
/// not a cursor, so it must be bounded.
const EXPORT_ROW_LIMIT: i64 = 10_000;

/// Query parameters (field names are the portal's `AuditLogQuery`)
#[derive(Debug, Deserialize)]
pub struct ListAuditLogsQuery {
    // `deserialize_with`: this type is `#[serde(flatten)]`ed into `ExportQuery`,
    // and flatten strips the type hint serde_urlencoded needs for numbers —
    // `GET /audit/export?page=2` would answer 400. See `lib_core::serde_query`.
    #[serde(
        default = "default_page",
        deserialize_with = "lib_core::serde_query::de_u32"
    )]
    pub page: u32,
    #[serde(
        default = "default_page_size",
        deserialize_with = "lib_core::serde_query::de_u32"
    )]
    pub per_page: u32,
    pub event_type: Option<String>,
    pub user_id: Option<Uuid>,
    /// Cari akun: username atau ID, baik sebagai PELAKU maupun sebagai akun yang TERKENA peristiwa. Peristiwa
    /// otomatis (penguncian, rekonsiliasi MySIMKARI) tak punya pelaku dan hanya mencatat akun yang terkena,
    /// jadi `user_id` (khusus pelaku, dipertahankan untuk pemakai lama) tak pernah menemukannya.
    pub akun: Option<String>,
    /// ISO 8601 lower bound (inclusive)
    pub from_date: Option<chrono::DateTime<chrono::Utc>>,
    /// ISO 8601 upper bound (inclusive)
    pub to_date: Option<chrono::DateTime<chrono::Utc>>,
}

fn default_page() -> u32 {
    1
}
fn default_page_size() -> u32 {
    50
}

/// Audit log entry (portal `AuditLogEntry` shape)
#[derive(Debug, Serialize)]
pub struct AuditLogEntry {
    pub id: Uuid,
    pub event_type: String,
    pub user_id: Option<Uuid>,
    pub username: Option<String>,
    /// Akun yang TERKENA peristiwa, terpisah dari pelaku (`user_id`). Penguncian dan penyesuaian otomatis
    /// dilakukan sistem (`user_id` kosong) dan hanya mencatat akun yang terkena di `resource_id`; tanpa
    /// kolom ini konsol dan ekspor tak bisa menyebut akun mana yang dikunci atau dipindah.
    pub target_user_id: Option<Uuid>,
    pub target_username: Option<String>,
    pub ip_address: Option<String>,
    pub details: Option<String>,
    pub realm: Option<String>,
    pub timestamp: chrono::DateTime<chrono::Utc>,
    pub success: bool,
}

/// Paginated audit logs (portal `PaginatedResponse` shape)
#[derive(Debug, Serialize)]
pub struct PaginatedAuditLogs {
    pub data: Vec<AuditLogEntry>,
    pub total: u64,
    pub page: u32,
    pub per_page: u32,
    pub total_pages: u32,
}

/// Export format query parameter
#[derive(Debug, Deserialize)]
pub struct ExportQuery {
    /// Export format: "csv" or "json"
    #[serde(default = "default_format")]
    pub format: String,

    #[serde(flatten)]
    pub filters: ListAuditLogsQuery,
}

fn default_format() -> String {
    "json".to_string()
}

/// Build the WHERE clause + owned params for the shared filter set.
fn build_filters(q: &ListAuditLogsQuery) -> (String, Vec<Box<dyn ToSql + Sync + Send>>) {
    let mut clauses: Vec<String> = Vec::new();
    let mut params: Vec<Box<dyn ToSql + Sync + Send>> = Vec::new();

    if let Some(ref et) = q.event_type {
        params.push(Box::new(et.clone()));
        clauses.push(format!("a.event_type = ${}", params.len()));
    }
    if let Some(uid) = q.user_id {
        params.push(Box::new(uid));
        clauses.push(format!("a.user_id = ${}", params.len()));
    }
    if let Some(akun) = q.akun.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        // Dua cara mencari, satu masukan. ID: dibaca lebih dulu menjadi UUID bertipe (huruf besar dan tanpa
        // tanda hubung sah), bukan dibandingkan sebagai teks dengan penulisan kanonik Postgres; kolom pelaku dan
        // akun terkena dibandingkan langsung, jadi akun yang sudah dihapus tetap ditemukan lewat ID-nya.
        // Username: penulisan PERSIS menang. Username dibedakan huruf besar/kecilnya (indeks unik dan
        // `username_exists`), jadi `Budi` dan `budi` bisa menjadi dua akun; mencari `Budi` tak boleh membawa
        // riwayat `budi`. Hanya bila tak ada yang persis, pencarian tanpa beda huruf dipakai, dan hanya bila
        // tepat satu akun yang cocok; bila ambigu tak ada yang cocok, dan pencari memakai ID akunnya. Semua langkah
        // username (kandidat, deteksi yang persis, hitungan ambigu) hanya melihat akun yang BELUM dihapus: akun terhapus
        // menyimpan barisnya dan username-nya boleh dipakai ulang, jadi ia tak boleh menghalangi akun yang aktif.
        // Pencarian lewat ID tak bergantung pada ini, sehingga akun terhapus tetap bisa ditelusuri.
        // Predikat yang sama dipakai daftar, hitungan, dan ekspor.
        params.push(Box::new(Uuid::parse_str(akun).ok()));
        let id_n = params.len();
        params.push(Box::new(akun.to_string()));
        let nama_n = params.len();
        clauses.push(format!(
            "(((${id_n}::uuid IS NOT NULL) \
               AND (a.user_id = ${id_n}::uuid \
                    OR (a.resource_type = 'user' AND a.resource_id = ${id_n}::uuid))) \
              OR EXISTS (SELECT 1 FROM users su \
                         WHERE su.deleted_at IS NULL \
                           AND (su.username = ${nama_n} \
                                OR (NOT EXISTS (SELECT 1 FROM users ex \
                                                 WHERE ex.deleted_at IS NULL AND ex.username = ${nama_n}) \
                                    AND lower(su.username) = lower(${nama_n}) \
                                    AND (SELECT count(*) FROM users ci \
                                          WHERE ci.deleted_at IS NULL \
                                            AND lower(ci.username) = lower(${nama_n})) = 1)) \
                           AND (a.user_id = su.id OR (a.resource_type = 'user' AND a.resource_id = su.id))))"
        ));
    }
    if let Some(from) = q.from_date {
        params.push(Box::new(from));
        clauses.push(format!("a.\"timestamp\" >= ${}", params.len()));
    }
    if let Some(to) = q.to_date {
        params.push(Box::new(to));
        clauses.push(format!("a.\"timestamp\" <= ${}", params.len()));
    }

    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    (where_sql, params)
}

fn row_to_entry(row: &tokio_postgres::Row) -> AuditLogEntry {
    let details: Option<serde_json::Value> = row.get("details");
    let ip: Option<std::net::IpAddr> = row.get("ip_address");
    let status: String = row.get("status");
    AuditLogEntry {
        id: row.get("id"),
        event_type: row.get("event_type"),
        user_id: row.get("user_id"),
        username: row.get("username"),
        target_user_id: row.get("target_user_id"),
        target_username: row.get("target_username"),
        ip_address: ip.map(|i| i.to_string()),
        details: details.map(|d| d.to_string()),
        realm: None,
        timestamp: row.get("timestamp"),
        success: status == "success",
    }
}

const ENTRY_SELECT: &str = r#"
    SELECT a.id, a.event_type, a.user_id, u.username, a.ip_address,
           a.details, a."timestamp", a.status,
           CASE WHEN a.resource_type = 'user' THEN a.resource_id END AS target_user_id,
           tu.username AS target_username
    FROM audit_logs a
    LEFT JOIN users u ON u.id = a.user_id
    LEFT JOIN users tu ON a.resource_type = 'user' AND tu.id = a.resource_id
"#;

pub async fn query_entries(
    database: &authenc_storage::Database,
    filters: &ListAuditLogsQuery,
    limit: i64,
    offset: i64,
) -> Result<Vec<AuditLogEntry>, AuthencError> {
    let (where_sql, params) = build_filters(filters);
    let sql = format!(
        "{ENTRY_SELECT} {where_sql} ORDER BY a.\"timestamp\" DESC LIMIT ${} OFFSET ${}",
        params.len() + 1,
        params.len() + 2,
    );
    let mut refs: Vec<&(dyn ToSql + Sync)> = params
        .iter()
        .map(|p| p.as_ref() as &(dyn ToSql + Sync))
        .collect();
    refs.push(&limit);
    refs.push(&offset);

    let rows = database.query(&sql, &refs).await?;
    Ok(rows.iter().map(row_to_entry).collect())
}

/// GET /api/v1/iam/audit-logs - List audit logs with filters
pub async fn list_audit_logs(
    State(state): State<Arc<IamApiState>>,
    Query(params): Query<ListAuditLogsQuery>,
) -> ApiResult<Json<PaginatedAuditLogs>> {
    let per_page = params.per_page.clamp(1, 200);
    let page = params.page.max(1);

    let (where_sql, count_params) = build_filters(&params);
    let count_sql = format!("SELECT COUNT(*) FROM audit_logs a {where_sql}");
    let count_refs: Vec<&(dyn ToSql + Sync)> = count_params
        .iter()
        .map(|p| p.as_ref() as &(dyn ToSql + Sync))
        .collect();
    let total: i64 = state
        .database
        .query_one(&count_sql, &count_refs)
        .await
        .map_err(crate::error::ApiError)?
        .get(0);

    let data = query_entries(
        &state.database,
        &params,
        per_page as i64,
        ((page - 1) * per_page) as i64,
    )
    .await
    .map_err(crate::error::ApiError)?;

    Ok(Json(PaginatedAuditLogs {
        data,
        total: total as u64,
        page,
        per_page,
        total_pages: (total as u32).div_ceil(per_page),
    }))
}

/// GET /api/v1/iam/audit-logs/export - Export audit logs (CSV/JSON)
pub async fn export_audit_logs(
    State(state): State<Arc<IamApiState>>,
    Query(params): Query<ExportQuery>,
) -> ApiResult<Response> {
    let entries = query_entries(&state.database, &params.filters, EXPORT_ROW_LIMIT, 0)
        .await
        .map_err(crate::error::ApiError)?;

    match params.format.as_str() {
        "csv" => Ok((
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/csv")],
            entries_to_csv(&entries),
        )
            .into_response()),
        "json" => {
            let body = serde_json::json!({
                "logs": entries,
                "exported_at": chrono::Utc::now(),
            });
            Ok((
                StatusCode::OK,
                [(header::CONTENT_TYPE, "application/json")],
                serde_json::to_string(&body).unwrap_or_else(|_| "{}".to_string()),
            )
                .into_response())
        }
        _ => Err(crate::error::ApiError(AuthencError::validation(
            "Invalid format. Use 'csv' or 'json'",
        ))),
    }
}

/// Satu sel CSV: dikutip, tanda kutip digandakan, dan dinetralkan terhadap injeksi rumus. Spreadsheet
/// menafsirkan sel yang diawali `=`, `+`, `-`, `@` (atau tab/CR) sebagai rumus; nama pengguna boleh diawali
/// tanda hubung, jadi sel seperti itu diberi awalan `'` supaya tampil sebagai teks.
fn csv_cell(value: &str) -> String {
    let aman = if value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{value}")
    } else {
        value.to_string()
    };
    format!("\"{}\"", aman.replace('"', "\"\""))
}

/// CSV ekspor audit. Semua sel teks lewat [`csv_cell`]; kolom lama tetap di tempatnya dan kolom akun
/// terkena ditambahkan di ujung.
pub fn entries_to_csv(entries: &[AuditLogEntry]) -> String {
    let mut csv = String::from(
        "timestamp,event_type,user_id,username,ip_address,success,details,target_user_id,target_username\n",
    );
    for e in entries {
        csv.push_str(&format!(
            "{},{},{},{},{},{},{},{},{}\n",
            e.timestamp.to_rfc3339(),
            csv_cell(&e.event_type),
            e.user_id.map(|u| u.to_string()).unwrap_or_default(),
            csv_cell(e.username.as_deref().unwrap_or_default()),
            csv_cell(e.ip_address.as_deref().unwrap_or_default()),
            e.success,
            csv_cell(e.details.as_deref().unwrap_or_default()),
            e.target_user_id.map(|u| u.to_string()).unwrap_or_default(),
            csv_cell(e.target_username.as_deref().unwrap_or_default()),
        ));
    }
    csv
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entri(username: &str, target: &str) -> AuditLogEntry {
        AuditLogEntry {
            id: Uuid::nil(),
            event_type: "user.auto_disabled".into(),
            user_id: None,
            username: Some(username.into()),
            target_user_id: None,
            target_username: Some(target.into()),
            ip_address: None,
            details: Some("{\"alasan\":\"x\"}".into()),
            realm: None,
            timestamp: chrono::DateTime::from_timestamp(0, 0).unwrap(),
            success: true,
        }
    }

    #[test]
    fn account_names_that_start_like_a_formula_are_written_as_text() {
        let csv = entries_to_csv(&[entri("-cmd|calc", "=HYPERLINK(\"x\")")]);
        let baris = csv.lines().nth(1).unwrap();
        assert!(baris.contains("\"'-cmd|calc\""), "{baris}");
        assert!(baris.contains("\"'=HYPERLINK(\"\"x\"\")\""), "{baris}");
        assert!(
            !baris.contains(",-cmd") && !baris.contains(",=HYPERLINK"),
            "{baris}"
        );
    }

    #[test]
    fn a_name_with_a_comma_stays_one_cell() {
        let csv = entries_to_csv(&[entri("a,b", "c")]);
        assert!(csv.lines().nth(1).unwrap().contains("\"a,b\""));
    }
}
