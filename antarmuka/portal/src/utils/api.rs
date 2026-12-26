//! API Client for fetching data from the backend.

use crate::features::auth::AuthService;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// System statistics
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SystemMetrics {
    pub uptime: u64,
    pub memory_usage: MemoryMetrics,
    pub cpu_usage: CpuMetrics,
    pub disk_usage: DiskMetrics,
    pub network: NetworkMetrics,
    pub vault: VaultMetrics,
}

/// Memory usage statistics
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct MemoryMetrics {
    /// Total memory in bytes
    pub total: u64,
    /// Used memory in bytes
    pub used: u64,
    /// Free memory in bytes
    pub free: u64,
    /// Cached memory in bytes
    pub cached: u64,
}

/// CPU usage statistics
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CpuMetrics {
    /// Number of CPU cores
    pub cores: u32,
    /// CPU usage percentage (0-100)
    pub usage_percent: f64,
    /// Load average (1, 5, 15 minutes)
    pub load_average: [f64; 3],
}

/// Disk usage statistics
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct DiskMetrics {
    /// Total disk space in bytes
    pub total: u64,
    /// Used disk space in bytes
    pub used: u64,
    /// Free disk space in bytes
    pub free: u64,
    /// Disk usage percentage (0-100)
    pub usage_percent: f64,
}

/// Network usage statistics
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct NetworkMetrics {
    /// Bytes sent
    pub bytes_sent: u64,
    /// Bytes received
    pub bytes_received: u64,
    /// Packets sent
    pub packets_sent: u64,
    /// Packets received
    pub packets_received: u64,
}

/// Vault/Secreton specific metrics
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct VaultMetrics {
    /// Total number of stored secrets
    pub total_secrets: u64,
    /// Total number of cryptographic keys
    pub total_keys: u64,
    /// Total number of active policies
    pub total_policies: u64,
    /// Number of currently active sessions
    pub active_sessions: u64,
    /// Operations per second (throughput)
    pub operations_per_second: f64,
}

/// Secret list item
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SecretListItem {
    /// Path to the secret
    pub path: String,
    /// Metadata associated with the secret
    pub metadata: SecretMetadata,
    /// Version number of the secret
    pub version: u32,
    /// Creation timestamp (ISO 8601 string)
    pub created_at: String, // ISO string
    /// Last update timestamp (ISO 8601 string)
    pub updated_at: String, // ISO string
}

/// Secret metadata
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct SecretMetadata {
    /// Description of the secret
    pub description: Option<String>,
    /// Tags for categorization
    pub tags: Vec<String>,
    /// Owner of the secret
    pub owner: Option<String>,
    /// Security classification level
    pub classification: Option<String>,
}

/// Secret response
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SecretResponse {
    /// Path to the secret
    pub path: String,
    /// Key-value data of the secret
    pub data: HashMap<String, String>,
    /// Metadata associated with the secret
    pub metadata: SecretMetadata,
    /// Version number of the secret
    pub version: u32,
}

/// API Response wrapper
#[derive(Debug, Serialize, Deserialize)]
struct ApiResponse<T> {
    success: bool,
    data: Option<T>,
    error: Option<ApiError>,
    timestamp: String,
    request_id: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct ApiError {
    code: String,
    message: String,
    details: Option<serde_json::Value>,
}

const API_BASE_URL: &str = "/api/v1";

/// Fetch system metrics
pub async fn get_system_metrics() -> Result<SystemMetrics, String> {
    fetch_api("/admin/metrics").await
}

/// The effective Perlengkapan feature grants for the current caller.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct PerlengkapanFeatures {
    pub features: Vec<String>,
}

/// The success envelope emitted by `layanan-perlengkapan`.
///
/// It carries `message`, not the Portal's `timestamp` and `request_id`, so it
/// needs its own decoder even though both services share the `/api/v1` prefix.
#[derive(Debug, Deserialize)]
pub(crate) struct PerlengkapanResponse<T> {
    success: bool,
    data: T,
    message: String,
}

impl<T> PerlengkapanResponse<T> {
    /// The data, or the service's own sentence about why there is none.
    pub(crate) fn into_data(self) -> Result<T, String> {
        if self.success {
            Ok(self.data)
        } else {
            Err(self.message)
        }
    }
}

fn decode_perlengkapan_response<T: for<'de> Deserialize<'de>>(body: &str) -> Result<T, String> {
    serde_json::from_str::<PerlengkapanResponse<T>>(body)
        .map_err(|e| e.to_string())?
        .into_data()
}

/// Fetch the Perlengkapan feature matrix resolved for the current caller.
pub async fn get_perlengkapan_features() -> Result<PerlengkapanFeatures, String> {
    let resp = get_authed("/perlengkapan/authz/features").await?;
    let body = resp.text().await.map_err(|e| e.to_string())?;
    decode_perlengkapan_response(&body)
}

/// List secrets
pub async fn list_secrets() -> Result<Vec<SecretListItem>, String> {
    fetch_api("/secrets").await
}

/// Get secret details
pub async fn get_secret(path: &str) -> Result<SecretResponse, String> {
    let encoded_path = urlencoding::encode(path);
    fetch_api(&format!("/data/{}", encoded_path)).await
}

/// Create or update secret
pub async fn create_secret(
    path: &str,
    data: HashMap<String, String>,
    metadata: Option<SecretMetadata>,
) -> Result<SecretResponse, String> {
    let encoded_path = urlencoding::encode(path);
    let url = format!("{}/data/{}", API_BASE_URL, encoded_path);

    let body = serde_json::json!({
        "data": data,
        "metadata": metadata
    });

    let token = AuthService::get_token().ok_or("Not authenticated")?;

    let resp = gloo_net::http::Request::post(&url)
        .header("Authorization", &format!("Bearer {}", token))
        .header("Content-Type", "application/json")
        .json(&body)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.ok() {
        return Err(format!("API Error: {}", resp.status()));
    }

    let api_resp: ApiResponse<SecretResponse> = resp.json().await.map_err(|e| e.to_string())?;

    if api_resp.success {
        Ok(api_resp.data.ok_or("No data received")?)
    } else {
        Err(api_resp
            .error
            .map(|e| e.message)
            .unwrap_or_else(|| "Unknown error".to_string()))
    }
}

/// Delete secret
pub async fn delete_secret(path: &str) -> Result<(), String> {
    let encoded_path = urlencoding::encode(path);
    let url = format!("{}/data/{}", API_BASE_URL, encoded_path);

    let token = AuthService::get_token().ok_or("Not authenticated")?;

    let resp = gloo_net::http::Request::delete(&url)
        .header("Authorization", &format!("Bearer {}", token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.ok() {
        return Err(format!("API Error: {}", resp.status()));
    }

    let api_resp: ApiResponse<serde_json::Value> = resp.json().await.map_err(|e| e.to_string())?;

    if api_resp.success {
        Ok(())
    } else {
        Err(api_resp
            .error
            .map(|e| e.message)
            .unwrap_or_else(|| "Unknown error".to_string()))
    }
}

/// Authenticated GET shared by the Portal and Perlengkapan envelopes.
async fn get_authed(endpoint: &str) -> Result<gloo_net::http::Response, String> {
    let url = format!("{}{}", API_BASE_URL, endpoint);
    let token = AuthService::get_token().ok_or("Not authenticated")?;

    let resp = gloo_net::http::Request::get(&url)
        .header("Authorization", &format!("Bearer {}", token))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    if !resp.ok() {
        return Err(format!("API Error: {}", resp.status()));
    }
    Ok(resp)
}

/// Helper to fetch API data
async fn fetch_api<T: for<'de> Deserialize<'de>>(endpoint: &str) -> Result<T, String> {
    let resp = get_authed(endpoint).await?;
    let api_resp: ApiResponse<T> = resp.json().await.map_err(|e| e.to_string())?;

    if api_resp.success {
        Ok(api_resp.data.ok_or("No data received")?)
    } else {
        Err(api_resp
            .error
            .map(|e| e.message)
            .unwrap_or_else(|| "Unknown error".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_core::authz::{Feature, FeatureSet};

    #[test]
    fn a_saved_grant_survives_the_perlengkapan_feature_envelope() {
        let body = r#"{"success":true,"data":{"features":["pengelolaan_pemakaian"]},"message":"Fitur untuk sesi ini dimuat"}"#;
        let decoded: PerlengkapanFeatures =
            decode_perlengkapan_response(body).expect("Perlengkapan envelope must decode");

        let defaults = FeatureSet::default_for_role("approver_satker");
        assert!(defaults.is_empty());

        let granted = FeatureSet::from_keys(decoded.features.iter().map(String::as_str));
        assert!(granted.contains(Feature::PengelolaanPemakaian));
        assert!(lib_core::perlengkapan::notification_allowed(
            "/perlengkapan/simpel/pengelolaan/pemakaian/detail/abc",
            &granted
        ));
    }
}
