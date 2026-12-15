#[cfg(test)]
mod tests {
    // NB: this file is itself included as `auth::tests`, and it opens a second
    // `mod tests` — so `super::*` here resolves to the (empty) outer module, not
    // to `auth`. Import the items under test by absolute path instead.
    use crate::features::auth::{AuthService, UserSession};
    use serde_json::json;

    // We can test the parsing logic directly by using the same structs as defined in the module
    // But since Claims and RealmAccess are private to the module, we cannot access them directly here
    // unless we expose them or use a helper function in the module that is visible to tests.
    // However, we can test `decode_jwt_claims` if we can mock the target architecture or extract the logic.

    // Instead of fighting with cfg attributes, let's extract the core logic into a testable function
    // in the main file that is available on all targets, or create a parallel test here that verifies
    // the serde behavior which is the core of the change.

    use serde::{Deserialize, Serialize};

    // Re-define structs for testing exactly as they are in the implementation
    #[derive(Deserialize, Serialize, Debug, PartialEq)]
    struct Claims {
        sub: String,
        preferred_username: Option<String>,
        name: Option<String>,
        email: Option<String>,
        realm_access: Option<RealmAccess>,
        #[serde(default)]
        mfa_enabled: bool,
        #[serde(default)]
        mfa_setup_required: bool,
        exp: Option<i64>,
    }

    #[derive(Deserialize, Serialize, Debug, PartialEq)]
    struct RealmAccess {
        roles: Vec<String>,
    }

    #[test]
    fn test_claims_deserialization_with_mfa_fields() {
        let json_data = json!({
            "sub": "user123",
            "preferred_username": "testuser",
            "mfa_enabled": true,
            "mfa_setup_required": false,
            "exp": 1700000000
        });

        let claims: Claims = serde_json::from_value(json_data).expect("Failed to deserialize");

        assert!(claims.mfa_enabled);
        assert!(!claims.mfa_setup_required);
        assert_eq!(claims.exp, Some(1700000000));
    }

    #[test]
    fn test_claims_deserialization_defaults() {
        // Test missing fields default to false/None
        let json_data = json!({
            "sub": "user123"
        });

        let claims: Claims = serde_json::from_value(json_data).expect("Failed to deserialize");

        assert!(!claims.mfa_enabled);
        assert!(!claims.mfa_setup_required);
        assert_eq!(claims.exp, None);
    }

    #[test]
    fn test_claims_deserialization_mfa_setup_required() {
        let json_data = json!({
            "sub": "user123",
            "mfa_setup_required": true
        });

        let claims: Claims = serde_json::from_value(json_data).expect("Failed to deserialize");

        assert!(claims.mfa_setup_required);
        // mfa_enabled should default to false
        assert!(!claims.mfa_enabled);
    }

    #[test]
    fn test_jwt_claims_parsing() {
        use crate::features::auth::AuthService;
        use base64::{Engine as _, engine::general_purpose};

        // Create a dummy JWT
        // Header: {"alg":"HS256","typ":"JWT"} -> eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9
        let header = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9";

        // Payload: {"sub":"123","preferred_username":"testuser","name":"Test User","email":"test@example.com","realm_access":{"roles":["user"]},"exp":1704067200,"iat":1704060000,"iss":"https://auth.example.com"}
        let payload_json = r#"{"sub":"123","preferred_username":"testuser","name":"Test User","email":"test@example.com","realm_access":{"roles":["user"]},"exp":1704067200,"iat":1704060000,"iss":"https://auth.example.com"}"#;
        let payload = general_purpose::URL_SAFE_NO_PAD.encode(payload_json);

        // Signature (dummy)
        let signature = "signature";

        let token = format!("{}.{}.{}", header, payload, signature);

        // Test parsing with decode_jwt_claims
        let session = AuthService::decode_jwt_claims(&token).expect("Failed to decode JWT claims");
        assert_eq!(session.username, "testuser");
        assert_eq!(session.expires_at, Some(1704067200));
    }

    /// Build a `UserSession` with only the fields the policy predicates read.
    fn session_with(
        expires_at: Option<i64>,
        password_change: bool,
        mfa_setup: bool,
    ) -> UserSession {
        UserSession {
            id: "u1".into(),
            username: "u1".into(),
            role: crate::features::auth::UserRole::User,
            name: "User One".into(),
            email: "u1@kejaksaan.go.id".into(),
            avatar: None,
            nip: Some("1".into()),
            jabatan: None,
            satker_code: None,
            satuan_kerja: String::new(),
            captcha_validated: true,
            mfa_enabled: false,
            mfa_setup_required: mfa_setup,
            require_password_change: password_change,
            created_at: None,
            access_token: Some("t".into()),
            refresh_token: None,
            expires_at,
            roles: Vec::new(),
            assigned_roles: Vec::new(),
            active_role: None,
            refresh_due: false,
        }
    }

    /// A missing expiry must NOT read as "valid forever".
    ///
    /// `expires_at` is `Option` and `#[serde(default)]`, so `None` is reachable
    /// from `localStorage` alone — an older build's blob, or a hand-edited one.
    /// The old implementation returned `true` for that case, which turned an
    /// absent field into an unbounded session. The negative assertion is the
    /// one that matters: `assert!(is_session_valid(None))` is exactly the bug.
    #[test]
    fn session_without_expiry_is_not_valid() {
        let no_expiry = session_with(None, false, false);
        assert!(
            !AuthService::is_session_valid(&no_expiry),
            "a session with no expiry must fail closed, not be trusted forever"
        );
        // And an unknown expiry must trigger a refresh attempt rather than be
        // silently accepted.
        assert!(AuthService::should_refresh_token(&no_expiry));

        let future = session_with(Some(chrono::Utc::now().timestamp() + 3600), false, false);
        assert!(AuthService::is_session_valid(&future));
        assert!(!AuthService::should_refresh_token(&future));

        let past = session_with(Some(chrono::Utc::now().timestamp() - 1), false, false);
        assert!(!AuthService::is_session_valid(&past));
    }

    /// Both account-policy flags block, and the step names the route that
    /// clears it.
    #[test]
    fn policy_step_names_the_route_that_clears_it() {
        use crate::features::auth::policy_step::{PolicyStep, blocking_policy_step};

        assert_eq!(
            blocking_policy_step(&session_with(None, false, false)),
            None
        );

        assert_eq!(
            blocking_policy_step(&session_with(None, true, false)),
            Some(PolicyStep::PasswordChange)
        );
        assert_eq!(PolicyStep::PasswordChange.route(), "/password");

        // MFA setup also blocks; it is reachable only once authenc starts
        // emitting the claim, so the branch is asserted rather than assumed.
        assert_eq!(
            blocking_policy_step(&session_with(None, false, true)),
            Some(PolicyStep::MfaSetup)
        );
        assert_eq!(PolicyStep::MfaSetup.route(), "/mfa/setup");

        // Password change wins when both are set — it is checked first and
        // either route would clear its own flag, so the order must be stable.
        assert_eq!(
            blocking_policy_step(&session_with(None, true, true)),
            Some(PolicyStep::PasswordChange)
        );
    }

    /// The user switches role in Perlengkapan: the shared access token is replaced but Portal's saved
    /// session still holds the last renewal's roles. The loader must follow the token, not the blob.
    mod peran_dari_token_bersama {
        use super::*;

        fn tersimpan(exp: i64) -> UserSession {
            let mut s = session_with(Some(exp), false, false);
            s.roles = vec!["operator_satker".into()];
            s.assigned_roles = vec!["admin".into(), "operator_satker".into()];
            s.active_role = Some("operator_satker".into());
            s
        }

        fn dari_token(exp: i64, peran: &str) -> UserSession {
            let mut s = session_with(Some(exp), false, false);
            s.access_token = None;
            s.roles = vec![peran.into()];
            s.assigned_roles = vec!["admin".into(), "operator_satker".into()];
            s.active_role = Some(peran.into());
            s
        }

        #[test]
        fn the_shared_token_of_the_same_person_replaces_the_saved_roles() {
            let sekarang = chrono::Utc::now().timestamp();
            let hasil = AuthService::adopt_shared_token(
                tersimpan(sekarang + 600),
                "token-admin",
                dari_token(sekarang + 900, "admin"),
                sekarang,
            );
            assert_eq!(hasil.roles, vec!["admin".to_string()]);
            assert_eq!(hasil.active_role.as_deref(), Some("admin"));
            assert_eq!(hasil.access_token.as_deref(), Some("token-admin"));
        }

        /// How long the adopted token has left is unknown, so it is renewed at once; but it stays VALID
        /// for as long as the token itself is, so closing Portal before the renewal finishes and reopening
        /// it later (the token still alive) does not sign the user out.
        #[test]
        fn an_adopted_token_is_due_for_renewal_but_stays_valid() {
            let sekarang = chrono::Utc::now().timestamp();
            let hasil = AuthService::adopt_shared_token(
                tersimpan(sekarang + 600),
                "token-admin",
                dari_token(sekarang + 900, "admin"),
                sekarang,
            );
            assert!(hasil.refresh_due);
            assert!(AuthService::should_refresh_token(&hasil));
            assert_eq!(hasil.expires_at, Some(sekarang + 900));
            assert!(AuthService::is_session_valid(&hasil));
        }

        /// Reopened after the renewal deadline but before the shared token expires: still a session, still
        /// due for renewal (the review case).
        #[test]
        fn reopening_after_the_renewal_deadline_keeps_the_session() {
            let sekarang = chrono::Utc::now().timestamp();
            let mut hasil = AuthService::adopt_shared_token(
                tersimpan(sekarang + 600),
                "token-admin",
                dari_token(sekarang + 900, "admin"),
                sekarang,
            );
            // Two minutes later (the saved copy is what a reopened tab reads): the token still lives.
            hasil.expires_at = Some(sekarang + 900);
            let dibaca_ulang = AuthService::adopt_shared_token(
                hasil.clone(),
                "token-admin",
                dari_token(sekarang + 900, "admin"),
                sekarang + 120,
            );
            assert_eq!(dibaca_ulang.expires_at, hasil.expires_at);
            assert!(dibaca_ulang.refresh_due);
            assert!(AuthService::is_session_valid(&dibaca_ulang));
        }

        /// A successful renewal clears the mark and stores a device-clock deadline.
        #[test]
        fn a_renewal_clears_the_due_mark() {
            let sekarang = chrono::Utc::now().timestamp();
            let mut sesi = AuthService::adopt_shared_token(
                tersimpan(sekarang + 600),
                "token-admin",
                dari_token(sekarang + 900, "admin"),
                sekarang,
            );
            AuthService::mark_renewed(&mut sesi, sekarang + 900);
            assert!(!sesi.refresh_due);
            assert!(!AuthService::should_refresh_token(&sesi));
        }

        /// The review case: the same shared token read twice, the second read later. The deadline must
        /// stay where the first read put it, not move forward with the clock.
        #[test]
        fn a_second_read_of_the_same_token_changes_nothing() {
            let sekarang = chrono::Utc::now().timestamp();
            let pertama = AuthService::adopt_shared_token(
                tersimpan(sekarang + 600),
                "token-admin",
                dari_token(sekarang + 900, "admin"),
                sekarang,
            );
            let kedua = AuthService::adopt_shared_token(
                pertama.clone(),
                "token-admin",
                dari_token(sekarang + 900, "admin"),
                sekarang + 840,
            );
            assert_eq!(kedua.expires_at, pertama.expires_at);
            assert_eq!(kedua.refresh_due, pertama.refresh_due);
        }

        #[test]
        fn an_expired_shared_token_is_ignored() {
            let sekarang = chrono::Utc::now().timestamp();
            let hasil = AuthService::adopt_shared_token(
                tersimpan(sekarang + 600),
                "token-mati",
                dari_token(sekarang - 5, "admin"),
                sekarang,
            );
            assert_eq!(hasil.roles, vec!["operator_satker".to_string()]);
            assert_eq!(hasil.access_token.as_deref(), Some("t"));
        }

        #[test]
        fn a_token_of_another_person_is_ignored() {
            let sekarang = chrono::Utc::now().timestamp();
            let mut orang_lain = dari_token(sekarang + 3600, "admin");
            orang_lain.email = "lain@kejaksaan.go.id".into();
            let hasil = AuthService::adopt_shared_token(
                tersimpan(sekarang + 600),
                "token-lain",
                orang_lain,
                sekarang,
            );
            assert_eq!(hasil.roles, vec!["operator_satker".to_string()]);
        }

        #[test]
        fn an_expired_saved_session_is_revived_by_a_valid_shared_token() {
            let sekarang = chrono::Utc::now().timestamp();
            let hasil = AuthService::adopt_shared_token(
                tersimpan(sekarang - 10),
                "token-baru",
                dari_token(sekarang + 900, "admin"),
                sekarang,
            );
            assert!(AuthService::is_session_valid(&hasil));
        }

        /// A renewal answered after the access token expired is still written (the stored record is used),
        /// but only for the account it was made for: a delayed response must not restore a replaced session.
        #[test]
        fn a_renewal_response_is_applied_only_to_the_same_account() {
            let sekarang = chrono::Utc::now().timestamp();
            let tersimpan = tersimpan(sekarang - 5);
            let sama = dari_token(sekarang + 900, "admin");
            assert!(AuthService::same_account(&tersimpan, &sama));
            let mut lain = dari_token(sekarang + 900, "admin");
            lain.id = "akun-lain".into();
            assert!(!AuthService::same_account(&tersimpan, &lain));
            // The record itself is expired for the normal loader; the renewal does not depend on that.
            assert!(!AuthService::is_session_valid(&tersimpan));
        }

        #[test]
        fn no_shared_token_leaves_the_saved_session_alone() {
            let sekarang = chrono::Utc::now().timestamp();
            let hasil = AuthService::reconcile_with_shared_token(tersimpan(sekarang + 600), None);
            assert_eq!(hasil.roles, vec!["operator_satker".to_string()]);
        }
    }
}
