//! Route Guard Components
//!
//! `PortalAuthLayout` and `PortalAdminLayout` are `ParentRoute` views that
//! protect all nested children automatically — like Next.js `layout.tsx`
//! or Laravel `Route::middleware('auth')->group(...)`.

use crate::features::auth::LoginPage;
use crate::features::auth::UserSession;
use crate::routes;
use leptos::prelude::*;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::LOCK_KEY;

// ============================================================================
// LAYOUT GUARDS — wrap all child routes automatically (Next.js / Laravel style)
// ============================================================================

/// Authenticated layout guard for portal. Reads `user_session` from context
/// (provided in App root). Unauthenticated visitors see the login page
/// rendered inline at the originally-requested URL — this is intentional so
/// that after a successful login the reactive signal update re-renders the
/// guard into the protected `<Outlet />` at the same URL, preserving the
/// user's intended destination without needing return-URL plumbing.
/// Password-change redirect is enforced automatically.
#[component]
pub fn PortalAuthLayout(
    /// Current user session signal
    user_session: ReadSignal<Option<UserSession>>,
    /// Login success writer for fallback login page
    on_login_success: WriteSignal<Option<UserSession>>,
) -> impl IntoView {
    // Capture router hooks at component render time (inside a reactive Owner
    // scope). Reading them inside the lazy guard closure would be fragile if
    // the Owner has been disposed.
    let location = leptos_router::hooks::use_location();
    let navigate = leptos_router::hooks::use_navigate();

    move || match user_session.get() {
        Some(session) => {
            if session.require_password_change {
                // Allow the password-change page itself through to avoid an
                // infinite redirect loop (the password route is a child of
                // this same layout guard). Use the router's reactive
                // `use_location()` rather than `window.location.pathname` —
                // the former is updated synchronously during SPA navigation
                // and is less fragile to path-structure changes.
                let is_password_page = location.pathname.with(|p| {
                    let normalized = p.trim_end_matches('/');
                    normalized.ends_with(&format!("/{}", routes::segment::PASSWORD))
                });

                if !is_password_page {
                    navigate(
                        &format!("/{}", routes::segment::PASSWORD),
                        Default::default(),
                    );
                    return view! { <div /> }.into_any();
                }
            }
            view! { <leptos_router::components::Outlet /> }.into_any()
        }
        None => view! { <LoginPage on_login_success=on_login_success /> }.into_any(),
    }
}

/// Admin layout guard for portal. Enforces the IAM-administrator role (exact `admin`,
/// `Capability::AdministerIam`) + password-change policy.
#[component]
pub fn PortalAdminLayout(
    /// Current user session signal
    user_session: ReadSignal<Option<UserSession>>,
    /// Login success writer for fallback login page
    on_login_success: WriteSignal<Option<UserSession>>,
) -> impl IntoView {
    // Capture navigate at render time so the closure below doesn't depend on
    // a reactive Owner scope that may be disposed during rapid navigation.
    let navigate = leptos_router::hooks::use_navigate();

    move || match user_session.get() {
        Some(session) => {
            if session.require_password_change {
                navigate(
                    &format!("/{}", routes::segment::PASSWORD),
                    Default::default(),
                );
                return view! { <div /> }.into_any();
            }
            if session.can_administer_iam() {
                view! { <leptos_router::components::Outlet /> }.into_any()
            } else {
                view! { <ForbiddenPage /> }.into_any()
            }
        }
        None => view! { <LoginPage on_login_success=on_login_success /> }.into_any(),
    }
}

/// Forbidden page for non-admin users trying to access admin routes
#[component]
pub fn ForbiddenPage() -> impl IntoView {
    // Capture `use_navigate()` at component render time (inside a reactive
    // Owner scope). Calling it inside the `on:click` closure directly would
    // be fragile — if the reactive Owner has been disposed (e.g. during
    // rapid navigation), `use_context` inside `use_navigate` would panic.
    let nav = leptos_router::hooks::use_navigate();

    view! {
        <div class="flex min-h-screen items-center justify-center border-t-2 border-t-kuningan bg-surface">
            <div class="max-w-md px-4 text-center">
                <span class="inline-flex text-slate-500">
                    <AppIcon icon=LOCK_KEY size=32 />
                </span>
                <h1 class="mt-4 text-xl font-semibold text-slate-50">"Akses Ditolak"</h1>
                <p class="mb-6 mt-2 text-sm text-slate-400">
                    "Halaman ini hanya untuk administrator. Hubungi administrator SIMPEL bila Anda memerlukan akses."
                </p>
                <a
                    href="/portal/dashboard"
                    on:click=move |ev| {
                        ev.prevent_default();
                        // navigate() resolves against the router base ("/portal"),
                        // so the path here must be base-relative — a "/portal/…"
                        // path would navigate to /portal/portal/… (404).
                        nav("/dashboard", Default::default());
                    }
                    class="tombol tombol-utama"
                >
                    "Kembali ke Dasbor"
                </a>
            </div>
        </div>
    }
}
