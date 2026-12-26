//! # authenc-iam-api
//!
//! IAM administration for the Authenc identity provider: the admin REST API
//! and the gRPC `IamAdminService`, behind one admin guard.
//!
//! Admin HTTP endpoints:
//! - User management (list, read, update, delete, password reset, MFA on/off)
//! - Role listing and user-role assignment
//! - OAuth2 client inspection (read-only; clients are seeded config)
//! - Audit log access and export
//! - System statistics
//!
//! Over gRPC, for the domain backend that serves the portal (#1214):
//! - Creating an account and looking an employee up by NIP ([`provisioning`])

// Re-export types from authenc-types
pub use authenc_types::*;

pub mod audit_trail;
pub mod error;
pub mod grpc;
pub mod handlers;
pub mod middleware;
pub mod provisioning;
pub mod router;
pub mod state;

// Re-export the main router creation function for convenience
pub use router::create_iam_router;

#[cfg(test)]
mod tests {
    #[test]
    fn it_works() {
        assert_eq!(2 + 2, 4);
    }
}
