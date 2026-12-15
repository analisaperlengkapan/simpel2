//! Route guards that reflect the JWT-backed session.
//!
//! Thin wrappers over the shared [`lib_ui::components::guards::AuthGate`]
//! primitive (F0-B dedup): `AuthGate` owns the "authenticated → (authorized →
//! children | forbidden) | unauthenticated" skeleton; this module supplies the
//! Perlengkapan-specific bits — session source (`user_session` context or
//! `AuthService::load_session()`), the external-login **redirect** as the
//! unauthenticated view, and the Perlengkapan-styled forbidden page. Behavior is
//! preserved exactly; only the shared skeleton is factored out.
//!
//! ## Layout Guards (recommended)
//! ```rust,ignore
//! <ParentRoute path=path!("/") view=AuthenticatedLayout>
//!     <Route path=path!("/dashboard") view=DashboardHome />
//! </ParentRoute>
//! <ParentRoute path=path!("/admin") view=AdminLayout>
//!     <Route path=path!("/users") view=AdminUsersPage />
//! </ParentRoute>
//! ```

use crate::components::feature_access::{use_features, use_features_loaded};
use crate::components::session_authz::use_authz;
use crate::features::auth::{AuthService, UserSession};
use crate::routes;
use leptos::prelude::*;
use leptos_router::components::A;
use leptos_router::hooks::use_location;
use lib_core::authz::{Capability, Feature, FeatureSet};
use lib_ui::components::guards::AuthGate;

/// Resolve the active session: prefer the reactive context signal (so logout /
/// cross-tab storage events re-evaluate guards), fall back to localStorage.
fn current_session(ctx: Option<ReadSignal<Option<UserSession>>>) -> Option<UserSession> {
    match ctx {
        Some(sig) => sig.get(),
        None => AuthService::load_session(),
    }
}

fn redirect_view() -> ViewFn {
    ViewFn::from(|| view! { <RedirectToPerlengkapanLogin /> })
}

fn forbidden_view() -> ViewFn {
    ViewFn::from(|| view! { <ForbiddenPage /> })
}

// ============================================================================
// LAYOUT GUARDS — wrap all child routes automatically (Next.js / Laravel style)
// ============================================================================

/// Authenticated layout guard. Unauthenticated visitors are redirected to login.
#[component]
pub fn AuthenticatedLayout() -> impl IntoView {
    let ctx = use_context::<ReadSignal<Option<UserSession>>>();
    let authed = Signal::derive(move || current_session(ctx).is_some());

    view! {
        <AuthGate authenticated=authed unauthenticated=redirect_view()>
            <FeatureGate>
                <leptos_router::components::Outlet />
            </FeatureGate>
        </AuthGate>
    }
}

/// Blocks a route whose menu entry the caller's role is not granted.
///
/// This is the second half of the dynamic feature matrix: hiding a sidebar
/// entry is not enough, because a bookmarked or pasted URL would still open the
/// page. Pages that are always reachable (notifications) map to `None` and
/// pass. The dashboard home is a menu entry like any other: a role that is not
/// granted it is sent to the first page it may open instead of a refusal. The server remains authoritative for the data each endpoint
/// returns; this gate only decides which screen the browser may open.
///
/// What a role is granted is only known once `GET /authz/features` has
/// answered, so a gated page waits (a short loading panel) instead of showing
/// "Akses Ditolak" for a page the role will turn out to have.
#[component]
fn FeatureGate(children: ChildrenFn) -> impl IntoView {
    let location = use_location();
    let features = use_features();
    let loaded = use_features_loaded();
    let authz = use_authz();
    // A memo, so the page is rebuilt only when the decision itself changes: an
    // unrelated update of the feature set must not remount the open page.
    let decision = Memo::new(move |_| {
        let granted = features.get();
        gate_decision(
            crate::navigation::feature_for_path(&location.pathname.get()),
            &granted,
            loaded.get(),
            crate::navigation::first_allowed_path(
                &granted,
                authz.get().can(Capability::Administer),
            ),
        )
    });

    move || match decision.get() {
        GateDecision::Allow => children().into_any(),
        GateDecision::Wait => view! { <FeatureLoadingPanel /> }.into_any(),
        GateDecision::Deny => view! { <ForbiddenPage /> }.into_any(),
        GateDecision::Redirect(path) => view! { <GoToFirstAllowedPage path=path /> }.into_any(),
    }
}

/// Replaces the current history entry with the first page the role may open.
///
/// `path` is a full path (`/perlengkapan/simpel/...`); the router navigates
/// relative to its base, so the base is stripped first (see the note on the
/// `/login` route in `lib.rs`). `replace` keeps the Back button from returning
/// to the dashboard it just left.
#[component]
fn GoToFirstAllowedPage(path: &'static str) -> impl IntoView {
    let navigate = leptos_router::hooks::use_navigate();
    let relative = path.strip_prefix(ROUTER_BASE).unwrap_or(path);
    Effect::new(move |_| {
        navigate(
            relative,
            leptos_router::NavigateOptions {
                replace: true,
                ..Default::default()
            },
        );
    });
    view! { <FeatureLoadingPanel /> }
}

/// The router base the app is mounted under (`<Router base=...>` in `lib.rs`).
const ROUTER_BASE: &str = "/perlengkapan/simpel";

/// What a feature-gated route should do right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GateDecision {
    /// The page is always reachable, or the role holds its feature.
    Allow,
    /// The grants are not known yet; neither open nor refuse.
    Wait,
    /// The grants are known and do not include this page.
    Deny,
    /// The grants do not include the dashboard home: open this page instead.
    Redirect(&'static str),
}

/// A page with no feature always opens. A page with one opens when it is in the
/// set, is refused only once the set is known, and waits before that.
///
/// `landing` is the first page the role may open. It is used only when the page
/// refused is the dashboard home, the page every login and the bare app URL
/// lead to; a role with no page at all gets the refusal.
fn gate_decision(
    feature: Option<Feature>,
    features: &FeatureSet,
    loaded: bool,
    landing: Option<&'static str>,
) -> GateDecision {
    match feature {
        None => GateDecision::Allow,
        Some(feature) if features.contains(feature) => GateDecision::Allow,
        Some(_) if !loaded => GateDecision::Wait,
        Some(Feature::Dashboard) => landing.map_or(GateDecision::Deny, GateDecision::Redirect),
        Some(_) => GateDecision::Deny,
    }
}

#[component]
fn FeatureLoadingPanel() -> impl IntoView {
    view! {
        <div
            class="flex min-h-[280px] items-center justify-center rounded-xl border border-slate-700/60 bg-slate-900/80 p-6 text-slate-300"
            role="status"
            data-testid="fitur-memuat"
        >
            "Memuat akses..."
        </div>
    }
}

/// The admin page predicate: capability plus the feature matrix.
///
/// Otorisasi is always allowed for an administrator. It is the recovery path
/// when a role loses its admin surfaces; the backend still refuses a save that
/// leaves every administrator without it.
fn admin_path_allowed(path: &str, features: &FeatureSet) -> bool {
    if path.trim_end_matches('/') == routes::path::ADMIN_ROLES {
        return true;
    }
    crate::navigation::feature_for_path(path).is_none_or(|feature| features.contains(feature))
}

/// Admin layout guard. Non-admins see a forbidden page; unauthenticated visitors
/// are redirected to login.
///
/// The predicate is [`Capability::Administer`] rather than the role name
/// "admin", so adding an administrative role is a one-line change in
/// `lib_core::authz` instead of an edit here. It also means the guard agrees
/// with the backend by construction: both consult the same allowlist.
///
/// A second predicate applies the feature matrix to the admin pages, matching
/// the sidebar: an administrator whose role lost Master Data can no longer open
/// `/admin/master` from a bookmark or dashboard shortcut. Otorisasi is the
/// deliberate exception: it stays reachable for every administrator so a role
/// that loses every other admin surface still has a way back to configuration.
#[component]
pub fn AdminLayout() -> impl IntoView {
    let ctx = use_context::<ReadSignal<Option<UserSession>>>();
    let location = use_location();
    let features = use_features();
    let authed = Signal::derive(move || current_session(ctx).is_some());
    let authorized = Signal::derive(move || {
        let Some(session) = current_session(ctx) else {
            return false;
        };
        if !session.can(Capability::Administer) {
            return false;
        }
        admin_path_allowed(&location.pathname.get(), &features.get())
    });

    view! {
        <AuthGate
            authenticated=authed
            authorized=authorized
            unauthenticated=redirect_view()
            forbidden=forbidden_view()
        >
            <leptos_router::components::Outlet />
        </AuthGate>
    }
}

#[component]
fn RedirectToPerlengkapanLogin() -> impl IntoView {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(window) = web_sys::window() {
            let _ = window.location().set_href(routes::path::LOGIN);
        }
    }

    view! {
        <div class="flex min-h-[280px] items-center justify-center rounded-xl border border-slate-700/60 bg-slate-900/80 p-6 text-slate-200">
            "Mengalihkan ke halaman login Perlengkapan..."
        </div>
    }
}

#[component]
fn ForbiddenPage() -> impl IntoView {
    view! {
        <div class="flex min-h-[280px] items-center justify-center rounded-xl border border-red-500/20 bg-slate-900/80 p-6 text-center text-slate-200">
            <div>
                <p class="text-lg font-semibold text-red-300">"Akses Ditolak"</p>
                <p class="mt-2 text-sm text-slate-300">
                    "Anda tidak memiliki izin untuk membuka halaman ini."
                </p>
                <A
                    href=routes::path::DASHBOARD
                    attr:class="mt-4 inline-flex rounded-lg bg-slate-700 px-4 py-2 text-sm font-medium text-slate-100 hover:bg-slate-600"
                >
                    "Kembali ke Dashboard"
                </A>
            </div>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lib_core::authz::Feature;

    #[test]
    fn a_gated_page_waits_for_the_grants_then_opens_or_refuses() {
        let none = FeatureSet::default();
        let granted = FeatureSet::from_keys(["pakaian_laporan"]);
        let page = Some(Feature::PakaianLaporan);

        // Not known yet: a role that will turn out to be granted must not see a refusal.
        assert_eq!(gate_decision(page, &none, false, None), GateDecision::Wait);
        // Known and granted.
        assert_eq!(
            gate_decision(page, &granted, true, None),
            GateDecision::Allow
        );
        // Known and not granted (also what a failed request ends as).
        assert_eq!(gate_decision(page, &none, true, None), GateDecision::Deny);
        // Granted before the flag flips (an administrator's default).
        assert_eq!(
            gate_decision(page, &granted, false, None),
            GateDecision::Allow
        );
        // A page with no feature never waits.
        assert_eq!(gate_decision(None, &none, false, None), GateDecision::Allow);
    }

    #[test]
    fn a_role_without_the_dashboard_is_sent_to_its_first_page() {
        let landing = Some(routes::path::PAKAIAN_PENGAJUAN);
        let without = FeatureSet::from_keys(["pakaian_pengajuan"]);
        let with = FeatureSet::from_keys(["dashboard"]);
        let dashboard = Some(Feature::Dashboard);

        // Not known yet: wait, do not bounce a role that will turn out to have it.
        assert_eq!(
            gate_decision(dashboard, &FeatureSet::default(), false, landing),
            GateDecision::Wait
        );
        assert_eq!(
            gate_decision(dashboard, &without, true, landing),
            GateDecision::Redirect(routes::path::PAKAIAN_PENGAJUAN)
        );
        assert_eq!(
            gate_decision(dashboard, &with, true, landing),
            GateDecision::Allow
        );
        // A role with no page at all gets the refusal, not a redirect loop.
        assert_eq!(
            gate_decision(dashboard, &FeatureSet::default(), true, None),
            GateDecision::Deny
        );
        // Any other refused page stays a refusal even when a landing page exists.
        assert_eq!(
            gate_decision(Some(Feature::PakaianLaporan), &without, true, landing),
            GateDecision::Deny
        );
    }

    #[test]
    fn a_disabled_admin_feature_is_blocked_by_url() {
        let features = FeatureSet::from_keys(["admin_audit"]);
        assert!(admin_path_allowed(routes::path::ADMIN_AUDIT, &features));
        assert!(!admin_path_allowed(routes::path::ADMIN_MASTER, &features));
    }

    #[test]
    fn otorisasi_stays_open_as_the_recovery_path() {
        assert!(admin_path_allowed(
            routes::path::ADMIN_ROLES,
            &FeatureSet::default()
        ));
        assert!(admin_path_allowed(
            &format!("{}/", routes::path::ADMIN_ROLES),
            &FeatureSet::default()
        ));
    }

    #[test]
    fn a_granted_admin_feature_still_opens() {
        let features = FeatureSet::from_keys([Feature::AdminMaster.key()]);
        assert!(admin_path_allowed(routes::path::ADMIN_MASTER, &features));
    }
}
