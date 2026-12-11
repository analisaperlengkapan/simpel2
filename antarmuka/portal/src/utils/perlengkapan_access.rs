//! The Portal's view of the Perlengkapan feature matrix.
//!
//! Notifications are shared by the Portal and Perlengkapan. A notification may
//! point at a Perlengkapan screen that the recipient's role cannot open, so the
//! Portal resolves the same effective grants and route mapping before offering
//! the link. The server remains the authority on data access.

use leptos::prelude::*;
use lib_core::authz::FeatureSet;

use crate::features::auth::UserSession;
#[cfg(target_arch = "wasm32")]
use crate::utils::api;

#[cfg(target_arch = "wasm32")]
fn identity(session: &UserSession) -> (String, Vec<String>) {
    let mut roles: Vec<String> = session
        .roles
        .iter()
        .map(|role| role.trim().to_ascii_lowercase())
        .collect();
    roles.sort();
    roles.dedup();
    (session.id.clone(), roles)
}

/// Create the Portal-wide Perlengkapan feature signal from the session signal.
pub fn provide_perlengkapan_features(
    session: ReadSignal<Option<UserSession>>,
) -> RwSignal<FeatureSet> {
    let initial = session
        .get_untracked()
        .map(|s| FeatureSet::default_for_roles(s.roles.iter().map(String::as_str)))
        .unwrap_or_default();
    let features = RwSignal::new(initial);
    provide_context(features);

    #[cfg(target_arch = "wasm32")]
    {
        use leptos::task::spawn_local;

        let generation = RwSignal::new(0_u32);

        let mut last_identity: Option<(String, Vec<String>)> = None;
        Effect::new(move |_| {
            let request = generation.get_untracked().wrapping_add(1);
            generation.set(request);
            match session.get() {
                Some(current) => {
                    let id = identity(&current);
                    if last_identity.as_ref() != Some(&id) {
                        features.set(FeatureSet::default_for_roles(
                            current.roles.iter().map(String::as_str),
                        ));
                        last_identity = Some(id.clone());
                    }
                    spawn_local(async move {
                        let Ok(answer) = api::get_perlengkapan_features().await else {
                            return;
                        };
                        if generation.get_untracked() != request {
                            return;
                        }
                        let still_current = session
                            .get_untracked()
                            .as_ref()
                            .is_some_and(|cur| identity(cur) == id);
                        if still_current {
                            features.set(FeatureSet::from_keys(
                                answer.features.iter().map(String::as_str),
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

/// The effective Perlengkapan grants for the current session.
pub fn use_perlengkapan_features() -> Signal<FeatureSet> {
    match use_context::<RwSignal<FeatureSet>>() {
        Some(signal) => Signal::derive(move || signal.get()),
        None => Signal::derive(FeatureSet::default),
    }
}

/// Predicate for shared notification components: may this URL be opened?
pub fn notification_destination_allowed() -> Callback<String, bool> {
    let features = use_perlengkapan_features();
    Callback::new(move |url: String| {
        lib_core::perlengkapan::notification_allowed(&url, &features.get())
    })
}
