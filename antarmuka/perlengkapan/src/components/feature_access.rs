//! Reactive feature/menu access for the current session.
//!
//! What a role sees is data kept on the server (`rbac_role_features`), so the
//! browser cannot know it from the JWT alone: the only thing it can compute
//! synchronously is [`FeatureSet::default_for_roles`], which is *everything*
//! for an administrator and *nothing* for any other role. The first render
//! therefore shows the administrators' full menu and a non-administrator's
//! empty one, and `GET /authz/features` replaces it with the real grants.
//!
//! Until that answer arrives the set is not yet known, which is not the same as
//! "known to be empty": [`use_features_loaded`] tells a gate to wait instead of
//! showing "Akses Ditolak" for a page the role is in fact granted. If the
//! request fails the set stays at the code default (nothing for a
//! non-administrator) and the state becomes loaded, so the gate fails closed
//! instead of waiting forever; reloading retries. The server remains the
//! authority on data access either way.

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

/// A refresh handle that already owns the session and request generation.
///
/// `spawn_local` does not carry a Leptos owner, so looking the feature signal up
/// with `use_context` after an HTTP request returns nothing. The admin page
/// resolves this handle during setup instead, then calls [`refresh`](Self::refresh)
/// from the request task. The call uses the same identity and generation checks
/// as the initial load, so an answer for a superseded session is discarded.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
#[derive(Clone, Copy)]
pub struct FeatureRefresh {
    session: ReadSignal<Option<UserSession>>,
    features: RwSignal<FeatureSet>,
    loaded: RwSignal<bool>,
    generation: RwSignal<u32>,
}

/// Ask the server for the caller's grants and publish the answer, unless the
/// session or the request was superseded in the meantime.
///
/// Whatever the outcome (answer or failure) the set counts as loaded once it is
/// still the current request: a failure keeps the code default, which fails
/// closed for a non-administrator, rather than leaving a gate waiting forever.
#[cfg(target_arch = "wasm32")]
fn spawn_load(
    session: ReadSignal<Option<UserSession>>,
    features: RwSignal<FeatureSet>,
    loaded: RwSignal<bool>,
    generation: RwSignal<u32>,
    request: u32,
    id: (String, Vec<String>),
) {
    use leptos::task::spawn_local;

    spawn_local(async move {
        let answer = crate::api::rbac::fetch_my_features().await;
        if generation.get_untracked() != request {
            return;
        }
        let still_current = session
            .get_untracked()
            .as_ref()
            .is_some_and(|cur| identity(cur) == id);
        if !still_current {
            return;
        }
        if let Ok(resp) = answer {
            features.set(FeatureSet::from_keys(
                resp.features.iter().map(String::as_str),
            ));
        }
        loaded.set(true);
    });
}

impl FeatureRefresh {
    pub fn refresh(&self) {
        #[cfg(target_arch = "wasm32")]
        {
            let Some(current) = self.session.get_untracked() else {
                return;
            };
            let request = self.generation.get_untracked().wrapping_add(1);
            self.generation.set(request);
            spawn_load(
                self.session,
                self.features,
                self.loaded,
                self.generation,
                request,
                identity(&current),
            );
        }
    }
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
    // False from the moment a session is seen until the server has answered
    // (or failed) for it; see the module docs.
    let loaded = RwSignal::new(false);
    // Monotonic request id: a slower answer from an older session must not
    // overwrite the features of the session that replaced it.
    let generation = RwSignal::new(0_u32);
    provide_context(features);
    provide_context(FeaturesLoaded(loaded));
    provide_context(FeatureRefresh {
        session,
        features,
        loaded,
        generation,
    });

    #[cfg(target_arch = "wasm32")]
    {
        let mut last_identity: Option<(String, Vec<String>)> = None;

        Effect::new(move |_| {
            let current = session.get();
            let request = generation.get_untracked().wrapping_add(1);
            generation.set(request);
            match current {
                Some(s) => {
                    let id = identity(&s);
                    if last_identity.as_ref() != Some(&id) {
                        features.set(FeatureSet::default_for_roles(
                            s.roles.iter().map(String::as_str),
                        ));
                        loaded.set(false);
                        last_identity = Some(id.clone());
                    }
                    spawn_load(session, features, loaded, generation, request, id);
                }
                None => {
                    last_identity = None;
                    features.set(FeatureSet::default());
                    loaded.set(false);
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

/// Newtype so the "grants are known" flag has its own context type; a bare
/// `RwSignal<bool>` would collide with any other boolean signal in context.
#[derive(Clone, Copy)]
struct FeaturesLoaded(RwSignal<bool>);

/// Whether the server has answered (or failed) for the current session.
///
/// A gate must not conclude "not granted" before this is true, because until
/// then a non-administrator's set is only the empty code default. A missing
/// context resolves to `true`: a component outside the app root fails closed
/// instead of waiting for an answer that will never come.
pub fn use_features_loaded() -> Signal<bool> {
    match use_context::<FeaturesLoaded>() {
        Some(FeaturesLoaded(signal)) => Signal::derive(move || signal.get()),
        None => Signal::derive(|| true),
    }
}

/// The refresh handle for a page that changes the matrix (the admin Otorisasi
/// page), resolved during setup so it survives into `spawn_local`.
pub fn use_feature_refresh() -> Option<FeatureRefresh> {
    use_context::<FeatureRefresh>()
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
            ..Default::default()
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
