//! Authentication layout component
//!
//! Layout wrapper for public/authentication pages (login, home, 404, etc.): the page surface with
//! the brass line on top, the content in the middle, and one line of footer.

use leptos::prelude::*;

/// Layout for authentication pages (login, register, etc.)
///
/// Selalu terang, apa pun tema pilihan pengguna: `data-theme` di sini menetapkan ulang token warna hanya
/// untuk isi halaman ini, tanpa menyentuh `<html>`.
#[component]
pub fn AuthLayout(
    /// Page content
    children: Children,
) -> impl IntoView {
    view! {
        <div
            data-theme="light"
            class="flex min-h-screen flex-col overflow-x-hidden border-t-2 border-t-kuningan bg-surface text-slate-300"
        >
            <main
                class="flex w-full flex-1 items-center justify-center px-4 py-8 sm:py-12"
                role="main"
            >
                <div class="w-full">{children()}</div>
            </main>

            <footer
                class="shrink-0 px-4 pb-6 text-center text-xs text-slate-500"
                role="contentinfo"
            >
                "© 2026 Kejaksaan Republik Indonesia"
            </footer>
        </div>
    }
}

/// Logo aplikasi di atas kartu halaman masuk dan halaman publik lain.
#[component]
pub fn LogoMasuk() -> impl IntoView {
    view! {
        <img
            src="/portal/assets/simpel-logo-terang.png"
            alt="SIMPEL v2"
            data-testid="logo-login"
            class="mx-auto block h-14 w-auto"
        />
    }
}
