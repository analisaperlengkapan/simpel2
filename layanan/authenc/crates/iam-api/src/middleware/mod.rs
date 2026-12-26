//! IAM API middleware

pub mod admin_auth;

pub use admin_auth::{
    AdminRefusal, AdminUser, admin_auth_middleware, authorize_admin_token, require_permission,
};
