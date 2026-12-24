//! Home page - Landing page for public access

use crate::components::layout::{AuthLayout, LogoMasuk};
use leptos::prelude::*;

/// Home page component - public landing page
#[component]
pub fn HomePage() -> impl IntoView {
    view! {
        <AuthLayout>
            <div class="mx-auto max-w-lg text-center">
                <LogoMasuk />
                <h1 class="mt-8 text-2xl font-semibold leading-snug text-slate-50 sm:text-[1.75rem]">
                    "Sistem Informasi Manajemen Perlengkapan"
                </h1>
                <p class="mt-3 text-base text-slate-300">"Kejaksaan Republik Indonesia"</p>
                <p class="mx-auto mt-3 max-w-md text-sm leading-6 text-slate-400">
                    "Pengelolaan aset, kebutuhan barang milik negara, dan pakaian dinas untuk seluruh satuan kerja."
                </p>
                <a href="/portal/login" class="tombol tombol-utama mt-8 px-6">
                    "Masuk ke aplikasi"
                </a>
            </div>
        </AuthLayout>
    }
}
