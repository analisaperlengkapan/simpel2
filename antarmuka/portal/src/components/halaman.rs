//! Navigasi halaman di kaki tabel yang dipaginasi server.

use leptos::prelude::*;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{CARET_LEFT, CARET_RIGHT};

#[component]
pub fn Halaman(
    #[prop(into)] page: Signal<u32>,
    #[prop(into)] total: Signal<u32>,
    on_page: WriteSignal<u32>,
) -> impl IntoView {
    let di_awal = Memo::new(move |_| page.get() <= 1);
    let di_akhir = Memo::new(move |_| page.get() >= total.get());
    view! {
        <div class="flex items-center justify-between gap-3 border-t border-garis px-4 py-3">
            <span class="text-sm tabular-nums text-slate-400">
                "Halaman " {move || page.get()} " dari " {move || total.get()}
            </span>
            <div class="flex gap-2">
                <button
                    type="button"
                    on:click=move |_| on_page.set(page.get().saturating_sub(1).max(1))
                    disabled=move || di_awal.get()
                    class="tombol tombol-garis tombol-kecil"
                >
                    <AppIcon icon=CARET_LEFT size=14 />
                    "Sebelumnya"
                </button>
                <button
                    type="button"
                    on:click=move |_| on_page.set((page.get() + 1).min(total.get()))
                    disabled=move || di_akhir.get()
                    class="tombol tombol-garis tombol-kecil"
                >
                    "Selanjutnya"
                    <AppIcon icon=CARET_RIGHT size=14 />
                </button>
            </div>
        </div>
    }
}
