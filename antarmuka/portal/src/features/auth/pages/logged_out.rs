//! Logged out confirmation page
//!
//! Displayed after successful logout to confirm session termination

use crate::components::layout::{AuthLayout, LogoMasuk};
use leptos::prelude::*;

/// Logged out confirmation page
///
/// Displayed after successful logout to confirm session termination.
/// Provides clear feedback to users and options to login again or return home.
///
/// # Features
/// - Success confirmation message
/// - Security reminder for shared computers
/// - Quick actions (login again, return home)
///
/// # Example
/// ```rust
/// use portal_microfrontend::features::auth::pages::logged_out::LoggedOutPage;
/// use leptos::prelude::*;
/// use leptos_router::{components::{Route, Router, Routes}, StaticSegment};
///
/// #[component]
/// pub fn App() -> impl IntoView {
///     view! {
///         <Router>
///             <Routes fallback=|| "Not Found".into_view()>
///                 <Route path=StaticSegment("/logged-out") view=LoggedOutPage />
///             </Routes>
///         </Router>
///     }
/// }
/// ```
#[component]
pub fn LoggedOutPage() -> impl IntoView {
    view! {
        <AuthLayout>
            <div class="mx-auto max-w-sm">
                <LogoMasuk />
                <div class="kartu mt-6 p-6 text-center sm:p-8">
                    <h1 class="text-xl font-semibold text-slate-50">"Anda telah keluar"</h1>
                    <p class="mt-2 text-sm text-slate-400">
                        "Sesi di perangkat ini sudah berakhir. Bila komputer ini dipakai bersama, tutup juga perambannya."
                    </p>
                    <a href="/portal/login" class="tombol tombol-utama mt-6 w-full">
                        "Masuk kembali"
                    </a>
                    <a href="/portal" class="tombol tombol-hantu mt-2 w-full">
                        "Kembali ke beranda"
                    </a>
                </div>
            </div>
        </AuthLayout>
    }
}
