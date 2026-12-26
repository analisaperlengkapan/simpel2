//! Main authenticated layout component
//!
//! Layout wrapper for authenticated pages: navbar, sidebar, page body, footer.
//!
//! Reads `UserSession` from context (provided by App root) instead of props,
//! enabling use with `ParentRoute` layout guards.

use crate::components::navigation::Navbar;
use crate::components::navigation::SidebarNavigation;
use crate::features::auth::{AuthService, UserSession};
use crate::routes;
use leptos::prelude::*;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{CHECK_CIRCLE, X};

/// Main layout for authenticated pages.
///
/// Reads session from `use_context()` — no props needed in new code.
/// Provides navbar, sidebar and footer, and the page gutters: a page renders its own content only.
///
/// The `user_session` and `on_logout` props are accepted for backward
/// compatibility with pages that haven't migrated to the context-based
/// pattern yet (e.g. most `pages/admin/*.rs`). When supplied, the
/// `user_session` prop overrides the context-provided session and
/// `on_logout` overrides the built-in logout handler.
#[component]
pub fn MainLayout(
    /// Page content
    children: Children,
    /// Legacy: current user session (ignored if `None`; context is used instead).
    #[prop(optional)]
    user_session: Option<UserSession>,
    /// Legacy: logout callback (ignored if `None`; built-in handler is used instead).
    #[prop(optional)]
    on_logout: Option<Box<dyn Fn()>>,
) -> impl IntoView {
    // Prefer the prop when supplied (legacy call sites); otherwise read
    // from context (provided by App root).
    let session = user_session.or_else(|| {
        use_context::<ReadSignal<Option<UserSession>>>().and_then(|sig| sig.get_untracked())
    });

    // Capture the session-timeout writers (provided by App root) so we can
    // dismiss the warning modal before navigating away at logout time —
    // otherwise the modal could flash on the login page. Captured at
    // component render time; the closure below uses them without
    // re-calling `use_context`.
    //
    // NOTE: Leptos context lookup is type-based. These generic `WriteSignal<bool>`
    // / `WriteSignal<i64>` types are only provided once (in `app.rs`), so this
    // lookup is unambiguous today. If another `WriteSignal<bool>` or
    // `WriteSignal<i64>` is ever provided higher in the tree, the lookup could
    // silently shadow. Wrap in a newtype (e.g. `struct ShowTimeoutWarning(...)`)
    // if that becomes a concern.
    let set_show_timeout_warning = use_context::<WriteSignal<bool>>();
    let set_timeout_countdown = use_context::<WriteSignal<i64>>();

    // Capture the session writer at render time as well. `use_context` must
    // run inside a reactive Owner scope, but the logout closure below may
    // fire long after render (e.g. from a click handler), outside that scope.
    // Capturing here ensures the non-WASM branch can always clear the signal.
    #[cfg(not(target_arch = "wasm32"))]
    let set_user_session = use_context::<WriteSignal<Option<UserSession>>>();

    // Build logout handler that broadcasts + clears, then does a full page
    // reload to discard all WASM memory (session signals, provide_context).
    // If a legacy `on_logout` prop was passed, prefer that.
    let on_logout: Option<Box<dyn Fn()>> = on_logout.or_else(|| {
        Some(Box::new(move || {
            // Clear the session-timeout warning first so it cannot flash on
            // the login page after navigation.
            if let Some(setter) = set_show_timeout_warning {
                setter.set(false);
            }
            if let Some(setter) = set_timeout_countdown {
                setter.set(0);
            }

            #[cfg(target_arch = "wasm32")]
            {
                // Explicitly broadcast before `logout()` clears localStorage, to
                // match the pattern used by Perlengkapan's `AuthService::logout()`
                // (which calls `broadcast_logout()` internally). Portal's
                // `AuthService::logout()` does NOT broadcast on its own, so we
                // must do it here — otherwise peer tabs only learn about the
                // logout via the `user_session` removal storage event, which is
                // a weaker signal than the dedicated `logout_event` broadcast.
                AuthService::broadcast_logout();
                AuthService::logout();

                // Full page reload to clear WASM memory — SPA navigation would
                // leave reactive session state in the linear memory.
                if let Some(window) = web_sys::window() {
                    let _ = window.location().set_href("/portal/login");
                }
            }

            #[cfg(not(target_arch = "wasm32"))]
            {
                // logout() membersihkan localStorage + state — under cfg(wasm32) di
                // dalamnya jadi no-op untuk native build, cukup signal state reset.
                AuthService::logout();
                if let Some(set_session) = set_user_session {
                    set_session.set(None);
                }
            }
        }))
    });

    // Catatan sukses dari halaman sebelumnya (mis. kata sandi berhasil diubah), sekali tampil.
    let (catatan, set_catatan) = signal(crate::utils::catatan_sekali::ambil());

    view! {
        <div class="flex min-h-screen flex-col bg-surface">
            <Navbar user_session=session.clone() on_logout=on_logout />
            {move || {
                catatan
                    .get()
                    .map(|pesan| {
                        view! {
                            <div
                                role="status"
                                data-testid="catatan-sukses"
                                class="flex items-center justify-between gap-3 border-b border-success-500/30 bg-success-500/10 px-4 py-2 text-sm text-success-300 sm:px-6"
                            >
                                <span class="flex items-center gap-2">
                                    <AppIcon icon=CHECK_CIRCLE />
                                    {pesan}
                                </span>
                                <button
                                    type="button"
                                    aria-label="Tutup pemberitahuan"
                                    class="tombol tombol-hantu tombol-ikon tombol-kecil"
                                    on:click=move |_| set_catatan.set(None)
                                >
                                    <AppIcon icon=X />
                                </button>
                            </div>
                        }
                    })
            }}

            <div class="flex min-h-0 flex-1">
                <SidebarNavigation user_session=session.clone() />

                <main id="main-content" class="flex min-w-0 flex-1 flex-col" role="main">
                    <div class="mx-auto w-full max-w-7xl flex-1 px-4 py-6 sm:px-6 lg:px-8">
                        {children()}
                    </div>
                    <footer
                        class="border-t border-garis px-4 py-4 text-xs text-slate-500 sm:px-6 lg:px-8"
                        role="contentinfo"
                    >
                        "© 2026 Kejaksaan Republik Indonesia"
                    </footer>
                </main>
            </div>
        </div>
    }
}

/// The head of a page: its title, one line on what the page is for, and the page's own actions at
/// the right. Every authenticated page starts with it, so titles share one size and one position.
#[component]
pub fn KepalaHalaman(
    #[prop(into)] judul: String,
    #[prop(optional, into)] keterangan: Option<String>,
    /// Tombol halaman, di sisi kanan judul.
    #[prop(optional)]
    children: Option<Children>,
) -> impl IntoView {
    view! {
        <div class="mb-6 flex flex-wrap items-start justify-between gap-x-6 gap-y-3">
            <div class="min-w-0">
                <h1 class="text-2xl font-semibold leading-8 text-slate-50">{judul}</h1>
                {keterangan
                    .map(|k| {
                        view! { <p class="mt-1 max-w-3xl text-sm leading-6 text-slate-400">{k}</p> }
                    })}
            </div>
            {children
                .map(|c| {
                    view! { <div class="flex shrink-0 flex-wrap items-center gap-2">{c()}</div> }
                })}
        </div>
    }
}

/// Remah roti halaman administrasi: "Administrasi / (induk) / <halaman>".
#[component]
pub fn RemahAdmin(
    #[prop(into)] halaman: String,
    /// Halaman daftar di atasnya, untuk halaman detail: (nama, alamat).
    #[prop(optional)]
    induk: Option<(&'static str, &'static str)>,
) -> impl IntoView {
    view! {
        <nav aria-label="Lokasi halaman" class="mb-2 flex items-center gap-1.5 text-sm text-slate-500">
            <a href=routes::path::ADMIN class="tautan">
                "Administrasi"
            </a>
            <span aria-hidden="true">"/"</span>
            {induk
                .map(|(nama, alamat)| {
                    view! {
                        <a href=alamat class="tautan">
                            {nama}
                        </a>
                        <span aria-hidden="true">"/"</span>
                    }
                })}
            <span>{halaman}</span>
        </nav>
    }
}
