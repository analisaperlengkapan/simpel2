//! Logo SIMPEL v2 untuk latar gelap.
//!
//! Logo aslinya bertulisan abu-abu gelap dan bertitik biru tua: langsung di atas latar navy aplikasi
//! ini nyaris tak terbaca. Berkas yang dipasang di sini adalah versi TERBALIK untuk latar gelap (tulisan
//! hampir putih, "v2" biru muda, titik biru tua dicerahkan; latar tetap transparan), jadi logo duduk
//! langsung di header tanpa kotak.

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
                src=assets::LOGO
                alt="SIMPEL v2, ke dashboard"
                data-testid="logo-header"
                class="block h-9 w-auto"
            />
        </A>
    }
}
