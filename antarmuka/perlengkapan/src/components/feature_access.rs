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

        Effect::new(move |_| match session.get() {
            Some(s) => {
                features.set(FeatureSet::default_for_roles(
                    s.roles.iter().map(String::as_str),
                ));
                let expected_user = s.user_id.clone();
                spawn_local(async move {
                    if let Ok(resp) = crate::api::rbac::fetch_my_features().await {
                        let still_current = session
                            .get_untracked()
                            .is_some_and(|cur| cur.user_id == expected_user);
                        if still_current {
                            features.set(FeatureSet::from_keys(
                                resp.features.iter().map(String::as_str),
                            ));
                        }
                    }
                });
            }
            None => features.set(FeatureSet::default()),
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
