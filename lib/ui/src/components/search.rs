//! Kotak pencarian aplikasi: mengetik menampilkan halaman dan aplikasi yang cocok di bawahnya.

use crate::components::icon::AppIcon;
use crate::hooks::use_search::{SearchResult, use_debounced_search, use_search};
use leptos::prelude::*;
use phosphor_leptos::MAGNIFYING_GLASS;

/// Search box with its results in a floating list under it. Results are ordinary links, so the router
/// handles pages of this app, and middle-click / copy-address work. Esc and a click elsewhere close the list.
///
/// # Example
/// ```rust
/// use lib_ui::components::GlobalSearchBar;
/// use leptos::prelude::*;
///
/// #[component]
/// pub fn Navbar() -> impl IntoView {
///     view! {
///         <nav>
///             <GlobalSearchBar />
///         </nav>
///     }
/// }
/// ```
#[component]
pub fn GlobalSearchBar(
    /// Optional: Placeholder text, also the field's accessible name
    #[prop(optional)]
    placeholder: Option<String>,
    /// Optional: Custom CSS class
    #[prop(optional)]
    class: Option<String>,
    /// Optional: Debounce delay in milliseconds (default: 200)
    #[prop(optional)]
    debounce_ms: Option<u32>,
) -> impl IntoView {
    let search_ctx = use_search();
    let debounced_search = use_debounced_search(debounce_ms.unwrap_or(200));
    let (is_open, set_is_open) = signal(false);
    let (input_value, set_input_value) = signal(String::new());
    let wadah = NodeRef::<leptos::html::Div>::new();

    let placeholder = placeholder.unwrap_or_else(|| "Cari halaman atau aplikasi".to_string());
    let nama = placeholder.clone();

    let handle_input = move |ev| {
        let value = event_target_value(&ev);
        set_is_open.set(!value.trim().is_empty());
        set_input_value.set(value.clone());
        debounced_search(value);
    };

    let tutup = Callback::new(move |()| {
        set_input_value.set(String::new());
        search_ctx.clear();
        set_is_open.set(false);
    });

    // `query` baru terisi sesudah jeda ketik; sebelum itu "tidak ada" belum tentu benar.
    let sudah_dicari = move || {
        !input_value.get().trim().is_empty()
            && search_ctx.query.get().trim() == input_value.get().trim()
    };

    let _ = leptos_use::on_click_outside(wadah, move |_| set_is_open.set(false));

    view! {
        <div
            node_ref=wadah
            class=format!("relative {}", class.unwrap_or_default())
            on:keydown=move |ev| {
                if ev.key() == "Escape" {
                    set_is_open.set(false);
                }
            }
        >
            <span class="pointer-events-none absolute inset-y-0 left-3 flex items-center text-slate-500">
                <AppIcon icon=MAGNIFYING_GLASS />
            </span>
            <input
                type="search"
                placeholder=placeholder
                aria-label=nama
                autocomplete="off"
                class="isian w-full !pl-9"
                prop:value=move || input_value.get()
                on:input=handle_input
                on:focus=move |_| {
                    if !input_value.get_untracked().trim().is_empty() {
                        set_is_open.set(true);
                    }
                }
            />
            <Show when=move || is_open.get() && sudah_dicari()>
                <div class="menu-melayang absolute left-0 right-0 top-full z-popover mt-1.5 max-h-96 overflow-y-auto p-1">
                    {move || {
                        let results = search_ctx.results.get();
                        if results.is_empty() {
                            return view! {
                                <p class="px-3 py-4 text-center text-sm text-slate-400" role="status">
                                    "Tidak ada yang cocok"
                                </p>
                            }
                                .into_any();
                        }
                        results
                            .into_iter()
                            .map(|hasil| view! { <BarisHasil hasil=hasil on_open=tutup /> })
                            .collect_view()
                            .into_any()
                    }}
                </div>
            </Show>
        </div>
    }
}

#[component]
fn BarisHasil(hasil: SearchResult, on_open: Callback<()>) -> impl IntoView {
    let tab_baru = hasil.url.starts_with("http");
    view! {
        <a
            href=hasil.url
            target=tab_baru.then_some("_blank")
            rel=tab_baru.then_some("noopener noreferrer")
            on:click=move |_| on_open.run(())
            class="block rounded-lg px-3 py-2 no-underline transition-colors hover:bg-surface-muted focus-visible:bg-surface-muted"
        >
            <span class="flex items-baseline justify-between gap-3">
                <span class="truncate text-sm font-medium text-slate-50">{hasil.title}</span>
                <span class="shrink-0 text-xs text-slate-500">{hasil.category.display_name()}</span>
            </span>
            <span class="mt-0.5 block truncate text-sm text-slate-400">{hasil.description}</span>
        </a>
    }
}
