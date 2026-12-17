//! Hand-off from Perlengkapan to the Portal sign-in.
//!
//! The "Masuk via Portal" link points here, not at `/portal/login` itself. This page runs in the tab
//! that will do the sign-in, notes the way back in that tab
//! ([`AuthService::ingat_kembali_ke_perlengkapan`]), then replaces itself with the plain Portal login.
//! Noting it from a click handler on the link missed every way of opening a link that dispatches no
//! click on the page (open in new tab, middle click, a copied address): the new tab signed in and
//! stayed on the Portal.

use crate::features::auth::AuthService;
use leptos::prelude::*;

#[component]
pub fn MasukPortalPage() -> impl IntoView {
    AuthService::ingat_kembali_ke_perlengkapan();
    #[cfg(target_arch = "wasm32")]
    {
        // `replace`, not `assign`: Back from the Portal login returns to the page before this one
        // instead of bouncing through the hand-off again.
        if let Some(window) = web_sys::window() {
            let _ = window.location().replace(crate::routes::path::PORTAL_LOGIN);
        }
    }
    view! {
        <p class="p-8 text-center text-sm text-slate-300">"Mengalihkan ke halaman login Portal..."</p>
    }
}
