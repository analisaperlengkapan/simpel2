//! # authenc-types
//!
//! Shared types, traits, and interfaces for the Authenc authentication system.
//!
//! This crate provides the foundational types and trait definitions used across
//! all Authenc crates, enabling dependency injection and modular architecture.

// Re-export commonly used types
pub use chrono::{DateTime, Utc};
pub use uuid::Uuid;

// Module declarations
pub mod config;
pub mod domain; // Domain models (user, realm, role, etc.)
pub mod domain_types; // Strongly-typed IDs and auth results
pub mod error;
pub mod result;
pub mod traits;

#[cfg(test)]
mod domain_tests;

// Re-export key types for convenience
pub use config::*;
pub use domain::*; // Re-export all domain models
// Re-export strongly-typed IDs and auth result types from domain_types
// Note: OidcClient, AuthorizationRequest, TokenResponse are NOT re-exported here
// because they also exist in domain/ modules (would cause ambiguous glob re-exports).
// Use authenc_types::domain_types::OidcClient etc. for the domain_types versions,
// or authenc_types::OidcClient (resolved from domain::* which takes precedence).
pub use domain_types::{
    AuthFailureReason, AuthResult, AuthorizationCode, AuthorizationResponse, ClientId, Credentials,
    OAuth2Error, RealmId, RefreshToken, RoleId, SessionId, TokenRequest, UserId,
};
pub use error::AuthencError;
pub use result::Result;
pub use traits::*;

/// Canonical employee number: grouping whitespace is not part of the identity.
pub fn normalize_nip(nip: &str) -> String {
    nip.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Keep only the last four digits of an employee number. Service logs must not
/// carry a full NIP; the IAM audit row is the authorized record.
pub fn mask_nip(nip: &str) -> String {
    let digits: String = nip.chars().filter(|c| c.is_ascii_digit()).collect();
    let start = digits.len().saturating_sub(4);
    format!("****{}", &digits[start..])
}

#[cfg(test)]
mod redact_tests {
    use super::{mask_nip, normalize_nip};

    #[test]
    fn masks_all_but_the_last_four_digits() {
        assert_eq!(mask_nip("200000000000000009"), "****0009");
        assert_eq!(mask_nip(" 2000 0000 0000 0009 "), "****0009");
        assert_eq!(mask_nip(""), "****");
        assert_eq!(mask_nip("abc"), "****");
    }

    #[test]
    fn normalizes_grouped_employee_numbers() {
        assert_eq!(normalize_nip("20000000 000000 0009"), "200000000000000009");
        assert_eq!(normalize_nip(" 200000000000000009 "), "200000000000000009");
        assert_eq!(normalize_nip(""), "");
    }
}
