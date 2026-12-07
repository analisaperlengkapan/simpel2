//! Logo SIMPEL v2, satu berkas per tema.
//!
//! Logo aslinya bertulisan abu-abu gelap dan bertitik biru tua: di atas latar gelap nyaris tak
//! terbaca, jadi tema gelap memakai versi TERBALIK (tulisan hampir putih, "v2" biru muda, titik biru
//! tua dicerahkan; latar transparan) dan tema terang memakai berkas aslinya. Keduanya duduk langsung
//! di header tanpa kotak. Dipilih dengan varian `dark:` (kelas `dark` pada `<html>`), jadi logo dan
//! header berganti bersama.

use crate::{assets, routes};
use leptos::prelude::*;
use leptos_router::components::A;

/// Logo aplikasi di header; menaut ke dashboard. Tautannya (`logo-simpel`) adalah penanda "kerangka
/// aplikasi sudah terpasang" bagi e2e: dulu penandanya kata "SIMPEL" di header, yang digantikan logo.
#[component]
pub fn LogoSimpel() -> impl IntoView {
    view! {
        <A
            href=routes::path::DASHBOARD
            attr:class="focus-ring inline-flex items-center rounded-md no-underline"
            attr:data-testid="logo-simpel"
        >
            <img
                src=assets::LOGO_TERANG
                alt="SIMPEL v2, ke dashboard"
                data-testid="logo-header"
                class="block h-9 w-auto dark:hidden"
            />
            <img
                src=assets::LOGO
                alt="SIMPEL v2, ke dashboard"
                data-testid="logo-header"
                class="hidden h-9 w-auto dark:block"
            />
        </A>
    }
}
