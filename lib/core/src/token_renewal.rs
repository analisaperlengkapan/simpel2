//! What a browser tab does when renewing its access token fails.
//!
//! # Why this is shared
//!
//! Portal and Perlengkapan run in separate tabs of one origin and share ONE pair of tokens in
//! `localStorage` (`auth_token`, `refresh_token`). Each app renews them on its own schedule, and
//! Perlengkapan also replaces them when the user switches the active role
//! (`POST /api/v1/auth/session/active-role`). That switch **revokes** the refresh token it replaces.
//!
//! A tab that renews with the refresh token it read a moment before the switch therefore gets a
//! `401`. Until this module, both apps answered any failed renewal by signing out: the Portal posts
//! `/api/v1/auth/logout`, which revokes the whole session (`sid`), so the tokens the switch had just
//! issued died with it and the user landed on the login page. A fresh login starts in the default
//! (primary) role, so to the user the switch "did nothing and logged me out". The same happened on
//! a transient failure (network, `429`, `5xx`) while the access token was still good.
//!
//! The rule, in one place for both apps:
//!
//! 1. The shared refresh token changed since the attempt: another tab replaced it (role switch or
//!    its own renewal). Renew again with the new one; the failure says nothing about the session.
//! 2. The server did not reject the token (no answer, `429`, `5xx`) and the access token has not
//!    expired: keep the session and try again later.
//! 3. Otherwise (the token was rejected, or the session has run out): end the session.

use serde::{Deserialize, Serialize};

/// The decision after a failed renewal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AfterFailedRenewal {
    /// Another tab replaced the refresh token; renew again with the one in storage.
    RetryWithStoredToken,
    /// A transient failure while the session is still valid; keep it, renew later.
    KeepSession,
    /// The refresh token was refused (or the session has expired); sign out.
    EndSession,
}

/// Is `status` the server refusing the refresh token itself (as opposed to being unavailable)?
///
/// authenc answers `401` for an invalid, expired or revoked refresh token; `400`/`403` are refusals
/// too. `429` (rate limit) and `5xx` are not: the token may well be fine.
pub fn renewal_rejected(status: Option<u16>) -> bool {
    matches!(status, Some(400 | 401 | 403))
}

/// Decide what to do after renewing with `used` failed.
///
/// * `stored_now` — the shared `refresh_token` as it reads NOW, after the failure.
/// * `status` — the HTTP status of the failed renewal, `None` when no answer came.
/// * `session_still_valid` — the current access token has not expired.
///
/// Pure, so the rule is tested without a browser.
pub fn after_failed_renewal(
    used: &str,
    stored_now: Option<&str>,
    status: Option<u16>,
    session_still_valid: bool,
) -> AfterFailedRenewal {
    let replaced = stored_now
        .map(str::trim)
        .is_some_and(|now| !now.is_empty() && now != used.trim());
    if replaced {
        AfterFailedRenewal::RetryWithStoredToken
    } else if !renewal_rejected(status) && session_still_valid {
        AfterFailedRenewal::KeepSession
    } else {
        AfterFailedRenewal::EndSession
    }
}

/// The order in which a new token pair is written to the shared storage.
///
/// The refresh token goes FIRST. Other tabs react to the `auth_token` storage event (the Portal
/// renews at once when it adopts a token the other app wrote), and they read `refresh_token` while
/// handling it. Written the other way round, a tab could handle the `auth_token` event before the
/// new refresh token reached it, renew with the one the switch had just revoked, get `401` and sign
/// everyone out.
pub fn token_pair_write_order<'a>(
    access_key: &'static str,
    access: &'a str,
    refresh_key: &'static str,
    refresh: Option<&'a str>,
) -> Vec<(&'static str, &'a str)> {
    let mut writes = Vec::with_capacity(2);
    if let Some(refresh) = refresh.filter(|r| !r.is_empty()) {
        writes.push((refresh_key, refresh));
    }
    writes.push((access_key, access));
    writes
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reported case: a Portal tab renewed with the refresh token a role switch in Perlengkapan
    /// had just revoked. The switch already stored the new one, so the Portal renews again instead
    /// of signing the user out (which revoked the new session and sent them to the login page).
    #[test]
    fn a_token_replaced_by_another_tab_is_retried_not_signed_out() {
        assert_eq!(
            after_failed_renewal("lama", Some("baru"), Some(401), true),
            AfterFailedRenewal::RetryWithStoredToken
        );
        // Even when the old access token has already expired: the new pair is in storage.
        assert_eq!(
            after_failed_renewal("lama", Some("baru"), Some(401), false),
            AfterFailedRenewal::RetryWithStoredToken
        );
    }

    #[test]
    fn a_rejected_token_that_nobody_replaced_ends_the_session() {
        for status in [400, 401, 403] {
            assert_eq!(
                after_failed_renewal("rt", Some("rt"), Some(status), true),
                AfterFailedRenewal::EndSession,
                "status {status}"
            );
        }
        // Storage already cleared (another tab signed out): nothing to retry with.
        assert_eq!(
            after_failed_renewal("rt", None, Some(401), true),
            AfterFailedRenewal::EndSession
        );
        assert_eq!(
            after_failed_renewal("rt", Some(""), Some(401), true),
            AfterFailedRenewal::EndSession
        );
    }

    #[test]
    fn a_transient_failure_keeps_a_session_that_is_still_valid() {
        for status in [None, Some(429), Some(500), Some(502), Some(503)] {
            assert_eq!(
                after_failed_renewal("rt", Some("rt"), status, true),
                AfterFailedRenewal::KeepSession,
                "status {status:?}"
            );
            assert_eq!(
                after_failed_renewal("rt", Some("rt"), status, false),
                AfterFailedRenewal::EndSession,
                "an expired session is not kept (status {status:?})"
            );
        }
    }

    #[test]
    fn surrounding_whitespace_is_not_a_new_token() {
        assert_eq!(
            after_failed_renewal("rt", Some(" rt "), Some(401), true),
            AfterFailedRenewal::EndSession
        );
    }

    #[test]
    fn the_refresh_token_is_written_before_the_access_token() {
        assert_eq!(
            token_pair_write_order("auth_token", "akses", "refresh_token", Some("segar")),
            vec![("refresh_token", "segar"), ("auth_token", "akses")]
        );
        // No (or an empty) refresh token in the answer keeps the stored one.
        assert_eq!(
            token_pair_write_order("auth_token", "akses", "refresh_token", None),
            vec![("auth_token", "akses")]
        );
        assert_eq!(
            token_pair_write_order("auth_token", "akses", "refresh_token", Some("")),
            vec![("auth_token", "akses")]
        );
    }
}
