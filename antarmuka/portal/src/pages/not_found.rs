//! 404 Not Found page

use crate::components::layout::AuthLayout;
use leptos::prelude::*;

/// 404 page
#[component]
pub fn NotFoundPage() -> impl IntoView {
    view! {
        <AuthLayout>
            <div class="mx-auto max-w-md text-center">
                <p class="text-sm font-medium tabular-nums text-slate-500">"404"</p>
                <h1 class="mt-2 text-2xl font-semibold text-slate-50">
                    "Halaman tidak ditemukan"
                </h1>
                <p class="mt-2 text-sm leading-6 text-slate-400">
                    "Alamat ini tidak ada atau sudah dipindahkan. Periksa kembali alamatnya, atau mulai lagi dari beranda."
                </p>
                <a href="/portal/" class="tombol tombol-utama mt-6">
                    "Ke beranda"
                </a>
            </div>
        </AuthLayout>
    }
}
