//! Applications page — microfrontend launcher. Every entry is a first-class
//! card; the registry is `features/microfrontends.rs`.

use crate::components::feedback::EmptyPanel;
use crate::components::layout::{KepalaHalaman, MainLayout};
use crate::features::microfrontends::{
    AppCategory, AppStatus, MicrofrontendApp, MicrofrontendRegistry,
};
use leptos::prelude::*;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{ARROW_SQUARE_OUT, PACKAGE};

/// Applications page — reads session from context
#[component]
pub fn AppsPage() -> impl IntoView {
    let (search_query, set_search_query) = signal(String::new());
    let (selected_category, set_selected_category) = signal(None::<AppCategory>);

    let all_apps = MicrofrontendRegistry::get_all_apps();
    let categories = MicrofrontendRegistry::get_all_categories();
    // Saringan kategori baru berguna bila ada yang bisa dipilih.
    let beberapa_kategori = categories.len() > 1;

    view! {
        <MainLayout>
            <KepalaHalaman
                judul="Aplikasi"
                keterangan="Layanan SIMPEL yang bisa Anda buka dengan akun ini."
            />

            <div class="mb-5 flex flex-wrap items-center gap-2">
                <input
                    type="search"
                    placeholder="Cari aplikasi"
                    aria-label="Cari aplikasi"
                    class="isian w-full sm:w-72"
                    prop:value=move || search_query.get()
                    on:input=move |ev| set_search_query.set(event_target_value(&ev))
                />
                {beberapa_kategori
                    .then(|| {
                        view! {
                            <button
                                type="button"
                                on:click=move |_| set_selected_category.set(None)
                                class="saringan"
                                aria-pressed=move || {
                                    selected_category.get().is_none().to_string()
                                }
                            >
                                "Semua"
                            </button>
                            {categories
                                .into_iter()
                                .map(|kategori| {
                                    let nama = kategori.display_name();
                                    let pilih = kategori.clone();
                                    let terpilih = Memo::new(move |_| {
                                        selected_category.get().as_ref() == Some(&kategori)
                                    });
                                    view! {
                                        <button
                                            type="button"
                                            on:click=move |_| {
                                                set_selected_category.set(Some(pilih.clone()));
                                            }
                                            class="saringan"
                                            aria-pressed=move || terpilih.get().to_string()
                                        >
                                            {nama}
                                        </button>
                                    }
                                })
                                .collect_view()}
                        }
                    })}
            </div>

            {move || {
                let query = search_query.get().to_lowercase();
                let category = selected_category.get();
                let cocok: Vec<_> = all_apps
                    .iter()
                    .filter(|app| {
                        let matches_search = query.is_empty()
                            || app.name.to_lowercase().contains(&query)
                            || app.description.to_lowercase().contains(&query);
                        let matches_category = category
                            .as_ref()
                            .is_none_or(|cat| &app.category == cat);
                        matches_search && matches_category && app.status.is_available()
                    })
                    .cloned()
                    .collect();
                if cocok.is_empty() {
                    view! {
                        <EmptyPanel
                            title="Tidak ada aplikasi yang cocok"
                            message="Periksa ejaannya, atau kosongkan kotak pencarian."
                        />
                    }
                        .into_any()
                } else {
                    view! { <DaftarAplikasi aplikasi=cocok /> }.into_any()
                }
            }}
        </MainLayout>
    }
}

/// The launch cards: one link per application, opening in a new tab so the portal stays open.
#[component]
pub fn DaftarAplikasi(aplikasi: Vec<MicrofrontendApp>) -> impl IntoView {
    view! {
        <div class="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
            {aplikasi
                .into_iter()
                .map(|app| {
                    let beta = app.status == AppStatus::Beta;
                    let status = app.status.badge_text();
                    view! {
                        <a
                            href=app.url
                            target="_blank"
                            rel="noopener noreferrer"
                            class="kartu flex items-start gap-3.5 p-4 no-underline transition-colors hover:border-garis-kuat hover:bg-surface-muted"
                        >
                            <span class="inline-flex h-10 w-10 shrink-0 items-center justify-center rounded-lg bg-navy-800 text-white">
                                <AppIcon icon=PACKAGE size=20 />
                            </span>
                            <span class="min-w-0 flex-1">
                                <span class="flex items-center gap-2 text-base font-semibold text-slate-50">
                                    {app.name}
                                    {beta
                                        .then(|| {
                                            view! { <span class="lencana lencana-awas">{status}</span> }
                                        })}
                                </span>
                                <span class="mt-0.5 block text-sm leading-5 text-slate-400">
                                    {app.description}
                                </span>
                            </span>
                            <span class="mt-0.5 inline-flex shrink-0 text-slate-500">
                                <AppIcon icon=ARROW_SQUARE_OUT size=16 />
                                <span class="sr-only">"Buka di tab baru"</span>
                            </span>
                        </a>
                    }
                })
                .collect_view()}
        </div>
    }
}
