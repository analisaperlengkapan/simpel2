//! Login page for Perlengkapan microfrontend.
//!
//! This page is shown when the user has not authenticated yet.
//! Authentication is delegated to Portal, then redirected back here.
//!
//! The look is the Portal's login page on purpose (the logo above one card on the plain page
//! background), so someone who arrives here and is sent on to the Portal sees one continuous
//! design instead of two unrelated ones.
//!
//! The page looks the same in the light and the dark theme, like the Portal's:
//! `kunci_tema_terang` pins `<html>` to the light theme while the page is mounted (the stored
//! choice is untouched and comes back when the user leaves).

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
        <Title text="Masuk — SIMPEL Perlengkapan" />
        // Bukan <main>: `App` (lib.rs) sudah menyediakan satu-satunya landmark utama, dan rute masuk
        // dirender DI DALAMNYA. Landmark kedua membuat pembaca layar menemukan dua "utama" tanpa nama.
        <div class="flex min-h-screen flex-col border-t-2 border-t-kuningan bg-surface">
            <div class="flex w-full flex-1 items-center justify-center px-4 py-10">
                <div class="w-full max-w-sm">
                    <img
                        src=crate::assets::LOGO_BESAR_TERANG
                        alt="SIMPEL v2"
                        data-testid="logo-login"
                        class="mx-auto block h-14 w-auto"
                    />
                    <div class="kartu mt-8 p-6 sm:p-8">
                        <h1 class="text-xl font-semibold text-slate-50">
                            "Masuk ke SIMPEL Perlengkapan"
                        </h1>
                        <p class="mt-2 text-sm leading-6 text-slate-400">
                            "Satu akun untuk semua layanan SIMPEL. Anda akan masuk lewat Portal, lalu kembali ke halaman ini."
                        </p>
                        <a
                            href=routes::path::PORTAL_LOGIN_WITH_REDIRECT
                            class="tombol tombol-utama mt-6 w-full"
                        >
                            <AppIcon icon=SIGN_IN />
                            "Masuk via Portal"
                        </a>
                    </div>
                </div>
            </div>
            <footer class="shrink-0 px-4 pb-6 text-center text-xs text-slate-500" role="contentinfo">
                "© 2026 Kejaksaan Republik Indonesia"
            </footer>
        </div>
    }
}
