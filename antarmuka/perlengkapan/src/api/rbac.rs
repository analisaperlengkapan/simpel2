//! Feature/menu authorization endpoints.
//!
//! `GET /authz/features` is the read every session makes to decide which
//! sidebar entries and routes it may use. The `/admin/rbac` calls back the
//! admin matrix that edits the per-role overrides.

use serde::{Deserialize, Serialize};

use crate::api::client::{API_BASE, api_delete, api_get, api_put};
use crate::api::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RbacFeature {
    pub key: String,
    pub label: String,
    pub group: String,
    pub group_label: String,
    pub admin_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RbacRole {
    pub role: String,
    pub label: String,
    pub description: String,
    pub is_admin: bool,
    pub configured: bool,
    /// 0 = built-in default, >=1 = explicit override revision.
    pub revision: i64,
    pub features: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RbacMatrix {
    pub features: Vec<RbacFeature>,
    pub roles: Vec<RbacRole>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RbacUpdateRequest {
    pub features: Vec<String>,
    pub expected_revision: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MyFeatures {
    pub features: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct Wrap<T> {
    pub success: bool,
    pub data: T,
    #[serde(default)]
    pub message: String,
}

fn unwrap_response<T>(resp: Wrap<T>) -> AppResult<T> {
    if resp.success {
        Ok(resp.data)
    } else {
        Err(AppError::server(resp.message))
    }
}

pub async fn fetch_my_features() -> AppResult<MyFeatures> {
    let url = format!("{API_BASE}/authz/features");
    let resp: Wrap<MyFeatures> = api_get(&url).await?;
    unwrap_response(resp)
}

pub async fn fetch_rbac_matrix() -> AppResult<RbacMatrix> {
    let url = format!("{API_BASE}/admin/rbac");
    let resp: Wrap<RbacMatrix> = api_get(&url).await?;
    unwrap_response(resp)
}

pub async fn update_rbac_role(
    role: &str,
    features: Vec<String>,
    expected_revision: i64,
) -> AppResult<RbacMatrix> {
    let url = format!("{API_BASE}/admin/rbac/{role}");
    let body = RbacUpdateRequest {
        features,
        expected_revision,
    };
    let resp: Wrap<RbacMatrix> = api_put(&url, &body).await?;
    unwrap_response(resp)
}

pub async fn reset_rbac_role(role: &str, expected_revision: i64) -> AppResult<RbacMatrix> {
    let url = format!("{API_BASE}/admin/rbac/{role}?expected_revision={expected_revision}");
    let resp: Wrap<RbacMatrix> = api_delete(&url).await?;
    unwrap_response(resp)
}
