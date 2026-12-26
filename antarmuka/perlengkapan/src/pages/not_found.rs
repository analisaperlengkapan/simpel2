//! 404 Not Found page

use crate::routes;
use leptos::prelude::*;

#[component]
pub fn NotFound() -> impl IntoView {
    view! {
        <div
            data-testid="halaman-404"
            class="flex min-h-[70vh] flex-col items-center justify-center px-4 text-center"
        >
            <p class="text-sm font-medium tabular-nums text-slate-500">"404"</p>
            <h1 class="mt-2 text-2xl font-semibold text-slate-50">"Halaman tidak ditemukan"</h1>
            <p class="mt-2 max-w-md text-sm leading-6 text-slate-400">
                "Alamat ini tidak ada atau sudah dipindahkan. Periksa kembali alamatnya, atau mulai lagi dari dasbor."
            </p>
            <a href=routes::path::DASHBOARD class="tombol tombol-utama mt-6">
                "Ke dasbor"
            </a>
        </div>
    }
}
