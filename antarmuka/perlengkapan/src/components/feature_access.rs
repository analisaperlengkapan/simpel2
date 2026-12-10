//! Reactive feature/menu access for the current session.
//!
//! The session's roles are known synchronously from the JWT, so the first
//! render uses [`FeatureSet::default_for_roles`] — the same default the backend
//! applies for a role with no override. An effect then asks
//! `GET /authz/features` for the administrator's overrides and replaces the
//! set. If that request fails the defaults stay in place: the UI keeps working
//! and the server remains the authority on data access.

use leptos::prelude::*;
use lib_core::authz::FeatureSet;

use crate::features::auth::UserSession;

/// The identity that decides whether a cached feature set is still valid.
///
/// A routine token renewal publishes a new session with the same user and the
/// same roles; that must not reset the resolved matrix, or an open form granted
/// by an override would unmount and lose its edits. A different user or role
/// set does reset it.
fn identity(session: &UserSession) -> (String, Vec<String>) {
    let mut roles: Vec<String> = session
        .roles
        .iter()
        .map(|role| role.trim().to_ascii_lowercase())
        .collect();
    roles.sort();
    roles.dedup();
    (session.user_id.clone(), roles)
}

/// Create the app-wide feature signal from the session signal.
///
/// Call once at the app root. Children read it through [`use_features`].
pub fn provide_feature_access(session: ReadSignal<Option<UserSession>>) -> RwSignal<FeatureSet> {
    let initial = session
        .get_untracked()
        .map(|s| FeatureSet::default_for_roles(s.roles.iter().map(String::as_str)))
        .unwrap_or_default();
    let features = RwSignal::new(initial);
    provide_context(features);

    #[cfg(target_arch = "wasm32")]
    {
        use leptos::task::spawn_local;
        use std::cell::Cell;
        use std::rc::Rc;

        let mut last_identity: Option<(String, Vec<String>)> = None;
        // Monotonic request id: a slower answer from an older session must not
        // overwrite the features of the session that replaced it.
        let generation = Rc::new(Cell::new(0_u64));

        Effect::new(move |_| {
            let current = session.get();
            generation.set(generation.get().wrapping_add(1));
            let request = generation.get();
            match current {
                Some(s) => {
                    let id = identity(&s);
                    if last_identity.as_ref() != Some(&id) {
                        features.set(FeatureSet::default_for_roles(
                            s.roles.iter().map(String::as_str),
                        ));
                        last_identity = Some(id.clone());
                    }
                    let generation = Rc::clone(&generation);
                    spawn_local(async move {
                        let Ok(resp) = crate::api::rbac::fetch_my_features().await else {
                            return;
                        };
                        if generation.get() != request {
                            return;
                        }
                        let still_current = session
                            .get_untracked()
                            .as_ref()
                            .is_some_and(|cur| identity(cur) == id);
                        if still_current {
                            features.set(FeatureSet::from_keys(
                                resp.features.iter().map(String::as_str),
                            ));
                        }
                    });
                }
                None => {
                    last_identity = None;
                    features.set(FeatureSet::default());
                }
            }
        });
    }

    features
}

/// The caller's current feature set, reactive to login/logout and to the
/// server answer. A missing context (a component rendered outside the app
/// root, e.g. in a narrow host test) resolves to no features — fail closed.
pub fn use_features() -> Signal<FeatureSet> {
    match use_context::<RwSignal<FeatureSet>>() {
        Some(signal) => Signal::derive(move || signal.get()),
        None => Signal::derive(FeatureSet::default),
    }
}

/// The writable feature signal, for a page that changes the matrix (the admin
/// Otorisasi page) and wants the change reflected without a reload.
pub fn feature_signal() -> Option<RwSignal<FeatureSet>> {
    use_context::<RwSignal<FeatureSet>>()
}

/// Re-read the server's answer after an administrator saves the matrix, so the
/// change is visible without a reload for the person who made it.
pub fn refresh_features_from_server(features: RwSignal<FeatureSet>) {
    #[cfg(target_arch = "wasm32")]
    {
        use leptos::task::spawn_local;
        spawn_local(async move {
            if let Ok(resp) = crate::api::rbac::fetch_my_features().await {
                features.set(FeatureSet::from_keys(
                    resp.features.iter().map(String::as_str),
                ));
            }
        });
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = features;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(user_id: &str, roles: &[&str]) -> UserSession {
        UserSession {
            user_id: user_id.to_string(),
            username: String::new(),
            name: String::new(),
            email: None,
            nip: None,
            jabatan: None,
            satker_code: None,
            satker_id: None,
            satker_nama: None,
            roles: roles.iter().map(|r| r.to_string()).collect(),
            role: String::new(),
            expires_at: None,
        }
    }

    #[test]
    fn a_token_renewal_for_the_same_principal_keeps_the_same_identity() {
        let first = session("u1", &["operator_satker", "validator_wilayah"]);
        let renewed = session("u1", &["Validator_Wilayah", " operator_satker "]);
        assert_eq!(identity(&first), identity(&renewed));
    }

    #[test]
    fn a_new_user_or_role_set_changes_the_identity() {
        let base = session("u1", &["operator_satker"]);
        assert_ne!(
            identity(&base),
            identity(&session("u2", &["operator_satker"]))
        );
        assert_ne!(
            identity(&base),
            identity(&session("u1", &["validator_pusat"]))
        );
    }
}
