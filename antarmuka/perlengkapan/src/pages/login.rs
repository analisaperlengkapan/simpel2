//! Login page for Perlengkapan microfrontend.
//!
//! This page is shown when the user has not authenticated yet.
//! Authentication is delegated to Portal, then redirected back here.
//!
//! The look is the Portal's login page on purpose (navy gradient with a gold bar, logo and
//! heading on the gradient, a white card, gold primary button), so someone who arrives here
//! and is sent on to the Portal sees one continuous design instead of two unrelated ones.
//!
//! The whole page looks the same in the light and the dark theme, exactly like the Portal's:
//! `kunci_tema_terang` pins `<html>` to the light theme while the page is mounted (the stored
//! choice is untouched and comes back when the user leaves). The colours on the backdrop are
//! fixed values (the brand's own navy and gold, `#d4a843`) instead of theme tokens: `gold-*` and
//! `slate-*` turn dark in the light theme, which is right on a light surface and unreadable on
//! this navy one.

use crate::routes;
use leptos::prelude::*;
use leptos_meta::Title;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::SIGN_IN;

#[component]
pub fn LoginPage() -> impl IntoView {
    // Halaman masuk tampil sama di tema terang maupun gelap (sama dengan Portal): `<html>` dikunci
    // terang selama halaman terpasang, dan tema pilihan pengguna dikembalikan saat ia pergi.
    let kunci = lib_ui::core::theme::kunci_tema_terang();
    on_cleanup(move || kunci.lepas());
    view! {
        <Title text="Login — SIMPEL Perlengkapan" />
        <div class="min-h-screen flex flex-col bg-gradient-to-br from-navy-800 via-navy-900 to-navy-950 overflow-x-hidden">
            <div class="h-1 w-full flex-shrink-0 bg-gradient-to-r from-[#e3c162] via-[#d4a843] to-[#e3c162]"></div>

            // Bukan <main>: `App` (lib.rs) sudah menyediakan satu-satunya landmark utama, dan rute masuk
            // dirender DI DALAMNYA. Landmark kedua membuat pembaca layar menemukan dua "utama" tanpa nama.
            <div class="flex-1 flex items-center justify-center px-4 py-8 sm:py-12 w-full">
                <div class="w-full max-w-md mx-auto">
                    <div class="text-center mb-6">
                        <img
                            src=crate::assets::LOGO_BESAR
                            alt="SIMPEL v2"
                            data-testid="logo-login"
                            class="mx-auto mb-4 block h-14 w-auto sm:h-16"
                        />
                        <h1 class="text-2xl font-bold text-white">
                            "Masuk ke " <span class="text-[#d4a843]">"SIMPEL Perlengkapan"</span>
                        </h1>
                        <p class="text-sm text-[#94a3b8]">"Kejaksaan Republik Indonesia"</p>
                    </div>

                    <div class="bg-surface-panel rounded-2xl shadow-xl border border-surface-border p-6 sm:p-8">
                        <h2 class="text-xl font-bold text-center text-slate-50 mb-2">
                            "Masuk ke Sistem"
                        </h2>
                        <p class="text-sm text-center text-slate-300 mb-6">
                            "Untuk masuk ke aplikasi Perlengkapan, autentikasi dilakukan melalui Portal SIMPEL terlebih dahulu."
                        </p>

                        <a
                            href=routes::path::PORTAL_LOGIN
                            on:click=|_| crate::features::auth::AuthService::ingat_kembali_ke_perlengkapan()
                            class="w-full flex items-center justify-center gap-2 py-3 px-6 text-sm font-semibold rounded-xl bg-gradient-to-r from-[#d4a843] to-[#be9231] hover:from-[#be9231] hover:to-[#a07a22] text-[#102a43] shadow-lg hover:shadow-xl transition-all duration-200 focus:outline-none focus:ring-2 focus:ring-offset-2 focus:ring-[#d4a843] focus:ring-offset-surface-panel"
                        >
                            <span class="text-base">
                                <AppIcon icon=SIGN_IN />
                            </span>
                            "Masuk via Portal"
                        </a>

                        <div class="mt-4 p-3 bg-blue-50 dark:bg-blue-900/20 rounded-xl">
                            <p class="text-xs text-blue-700 dark:text-blue-400 text-center">
                                "Setelah login berhasil, Anda akan diarahkan kembali ke dashboard Perlengkapan."
                            </p>
                        </div>
                    </div>
                </div>
            </div>

            <footer class="flex-shrink-0 border-t border-[rgba(255,255,255,0.1)]" role="contentinfo">
                <div class="max-w-7xl mx-auto px-4 py-4">
                    <p class="text-center text-sm text-[#94a3b8]">
                        "© 2026 Kejaksaan Republik Indonesia — Perlengkapan SIMPEL"
                    </p>
                </div>
            </footer>
        </div>
    }
}
