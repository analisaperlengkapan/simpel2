//! App shell chrome — header, sidebar mount, footer.
//!
//! Extracted from `lib.rs` so the root component only wires routing
//! and the chrome owns its own markup. All inline styles were replaced
//! with Tailwind classes that reference the design tokens declared in
//! `tailwind.config.js`.

use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_node_ref::AnyNodeRef;
use lib_ui::components::floating::Popover;
use lib_ui::components::icon::AppIcon;
use lib_ui::utils::formatters::format_iso_local;
use lib_ui::utils::notification_url::resolve_action_url;
use phosphor_leptos::{BELL, LIST, SIDEBAR_SIMPLE};
use wasm_bindgen::JsCast;

use crate::APP_VERSION;
use crate::api::integrasi::{IntegrasiCircuitStatus, fetch_circuit_status};
use crate::api::notifikasi::{
    NotifikasiItem, fetch_unread_count, list_notifikasi, mark_all_read, mark_read,
};
use crate::components::feature_access::use_features;
use crate::components::logo::LogoSimpel;
use crate::components::profile_menu::ProfileMenu;
use crate::components::sidebar::simpan_sidebar_tersembunyi;
use crate::components::tema::PengalihTema;
use crate::navigation::notification_allowed;
use crate::routes;

#[component]
pub fn AppHeader(
    #[prop(into)] on_toggle_sidebar: Callback<()>,
    tersembunyi: RwSignal<bool>,
) -> impl IntoView {
    let ganti_tersembunyi = move |_| {
        tersembunyi.update(|t| *t = !*t);
        simpan_sidebar_tersembunyi(tersembunyi.get_untracked());
    };
    view! {
        <header class="sticky top-0 z-50 h-14 border-b border-t-2 border-b-garis border-t-kuningan bg-surface-panel">
            <div class="flex h-full items-center justify-between px-3 sm:px-4">
                <div class="flex items-center gap-1 sm:gap-2">
                    <button
                        type="button"
                        data-testid="sidebar-ganti"
                        on:click=ganti_tersembunyi
                        class="tombol tombol-hantu tombol-ikon hidden lg:inline-flex"
                        aria-label=move || {
                            if tersembunyi.get() { "Tampilkan menu" } else { "Sembunyikan menu" }
                        }
                        aria-controls="sidebar-utama"
                        aria-expanded=move || (!tersembunyi.get()).to_string()
                    >
                        <AppIcon icon=SIDEBAR_SIMPLE />
                    </button>
                    <button
                        type="button"
                        on:click=move |_| on_toggle_sidebar.run(())
                        class="tombol tombol-hantu tombol-ikon lg:hidden"
                        aria-label="Buka menu"
                    >
                        <AppIcon icon=LIST />
                    </button>
                    <LogoSimpel />
                </div>
                <div class="flex items-center gap-1">
                    <PengalihTema />
                    <NotifikasiBadge />
                    <ProfileMenu />
                </div>
            </div>
        </header>
    }
}

/// Toolbar bell + unread count. Polls `GET /notifikasi/unread-count` every
/// 30s; clicking the bell opens a panel with the latest notifications (the
/// full inbox is one link away at `/notifikasi`). It used to jump straight to
/// the inbox page, so the bell offered no list at all. Failures are
/// swallowed silently so a transient backend hiccup doesn't blow up the
/// shell — the count just stays at its last known value.
#[component]
fn NotifikasiBadge() -> impl IntoView {
    let (count, set_count) = signal::<i64>(0);

    let load = move || {
        spawn_local(async move {
            if let Ok(n) = fetch_unread_count().await {
                set_count.set(n);
            }
        });
    };

    // Initial fetch + 30s polling.
    Effect::new(move |_| {
        load();
    });

    // Set up the interval once. Leptos has no built-in interval helper,
    // so call into `web_sys::Window::set_interval_with_callback_and_timeout`.
    Effect::new(move |handle: Option<i32>| {
        if let Some(id) = handle {
            return id;
        }
        let window = match web_sys::window() {
            Some(w) => w,
            None => return 0,
        };
        let closure = wasm_bindgen::closure::Closure::wrap(Box::new(move || {
            load();
        }) as Box<dyn Fn()>);
        let func: &::js_sys::Function = closure.as_ref().unchecked_ref();
        let id = window
            .set_interval_with_callback_and_timeout_and_arguments_0(func, 30_000)
            .unwrap_or(0);
        // The interval owns the closure for the page lifetime, so leak it.
        closure.forget();
        id
    });

    let is_open = RwSignal::new(false);
    let trigger_ref = AnyNodeRef::new();

    view! {
        <button
            node_ref=trigger_ref
            type="button"
            on:click=move |_| is_open.update(|open| *open = !*open)
            class="tombol tombol-hantu tombol-ikon relative"
            title="Notifikasi"
            aria-label=move || {
                match count.get() {
                    0 => "Notifikasi".to_string(),
                    n => format!("Notifikasi, {n} belum dibaca"),
                }
            }
            aria-haspopup="dialog"
            aria-expanded=move || is_open.get().to_string()
        >
            <AppIcon icon=BELL />
            <Show when=move || { count.get() > 0_i64 }>
                <span
                    aria-hidden="true"
                    class="absolute -right-0.5 -top-0.5 flex h-[1.125rem] min-w-[1.125rem] items-center justify-center rounded-full bg-danger-600 px-1 text-[0.6875rem] font-medium leading-none tabular-nums text-white"
                >
                    {move || {
                        let n = count.get();
                        if n > 99 { "99+".to_string() } else { n.to_string() }
                    }}
                </span>
            </Show>
        </button>

        <Popover
            open=is_open.read_only()
            set_open=is_open.write_only()
            trigger_ref=trigger_ref
            offset=10.0
            class="menu-melayang flex max-h-[calc(100vh-5rem)] w-[360px] max-w-[calc(100vw-1rem)] flex-col"
                .to_string()
        >
            <NotifikasiPanel set_open=is_open.write_only() count=count set_count=set_count />
        </Popover>
    }
}

/// How many notifications the bell's panel lists; the rest are in the inbox.
const PANEL_SIZE: i64 = 8;

#[derive(Clone, Copy, PartialEq)]
enum PanelState {
    Loading,
    Ready,
    Failed,
}

/// The list behind the bell. The [`Popover`] renders its children only while it is open, so this
/// component is mounted afresh on every opening and that is when it fetches: what the panel lists
/// is what is there now, not what was there when the page loaded.
#[component]
fn NotifikasiPanel(
    set_open: WriteSignal<bool>,
    count: ReadSignal<i64>,
    set_count: WriteSignal<i64>,
) -> impl IntoView {
    let items = RwSignal::new(Vec::<NotifikasiItem>::new());
    let state = RwSignal::new(PanelState::Loading);

    let load = move || {
        state.set(PanelState::Loading);
        spawn_local(async move {
            match list_notifikasi(PANEL_SIZE, 0, false).await {
                Ok(rows) => {
                    items.set(rows);
                    state.set(PanelState::Ready);
                }
                Err(_) => state.set(PanelState::Failed),
            }
        });
    };
    Effect::new(move |_| load());

    // Opening a row reads it and closes the panel; the link it carries (if any) does the rest.
    let open_one = Callback::new(move |(id, was_unread): (String, bool)| {
        set_open.set(false);
        if was_unread {
            set_count.update(|c| *c = (*c - 1).max(0));
            spawn_local(async move {
                let _ = mark_read(&id).await;
            });
        }
    });

    let on_mark_all = move |_| {
        spawn_local(async move {
            if mark_all_read().await.is_ok() {
                items.update(|rows| rows.iter_mut().for_each(|r| r.read = true));
                set_count.set(0);
            }
        });
    };

    view! {
        <div class="flex shrink-0 items-center justify-between border-b border-garis px-4 py-3">
            <h3 class="text-sm font-medium text-slate-100">"Notifikasi"</h3>
            <Show when=move || { count.get() > 0_i64 }>
                <button
                    type="button"
                    on:click=on_mark_all
                    class="tautan rounded-sm text-[0.8125rem]"
                >
                    "Tandai semua dibaca"
                </button>
            </Show>
        </div>

        <div class="min-h-0 flex-1 max-h-[26rem] overflow-y-auto">
            {move || match (state.get(), items.with(|rows| rows.is_empty())) {
                (PanelState::Loading, true) => {
                    view! {
                        <p
                            role="status"
                            class="px-4 py-8 text-center text-sm text-slate-400"
                        >
                            "Memuat notifikasi…"
                        </p>
                    }
                        .into_any()
                }
                (PanelState::Failed, true) => {
                    view! {
                        <div class="px-4 py-8 text-center">
                            <p class="text-sm text-slate-400">
                                "Notifikasi tidak dapat dimuat."
                            </p>
                            <button
                                type="button"
                                on:click=move |_| load()
                                class="tombol tombol-garis tombol-kecil mt-3"
                            >
                                "Coba lagi"
                            </button>
                        </div>
                    }
                        .into_any()
                }
                (_, true) => {
                    view! {
                        <p class="px-4 py-8 text-center text-sm text-slate-400">
                            "Belum ada notifikasi."
                        </p>
                    }
                        .into_any()
                }
                (_, false) => {
                    view! {
                        <For
                            each=move || items.get()
                            key=|n| (n.id.clone(), n.read)
                            children=move |n| view! { <NotifikasiRow n=n on_open=open_one /> }
                        />
                    }
                        .into_any()
                }
            }}
        </div>

        <a
            href=routes::path::NOTIFIKASI
            on:click=move |_| set_open.set(false)
            class="tautan block shrink-0 border-t border-garis py-3 text-center text-sm font-medium"
        >
            "Lihat semua notifikasi"
        </a>
    }
}

fn notifikasi_body(n: &NotifikasiItem, is_unread: bool) -> impl IntoView {
    view! {
        <span class="block text-sm font-medium text-slate-200">
            {n.title.clone()}
            {is_unread.then(|| view! { <span class="sr-only">" (belum dibaca)"</span> })}
        </span>
        <span class="mt-1 block text-sm leading-snug text-slate-300">
            {n.message.clone()}
        </span>
        <span class="mt-1 block text-xs text-slate-500">
            {format_iso_local(&n.created_at)}
        </span>
    }
}

/// One row of the panel: a link when the notification points somewhere (see
/// [`resolve_action_url`]) and the caller can open it; otherwise a button that
/// only marks it read. The route guard must not be the first thing that says
/// "Akses Ditolak" after the click, so a blocked destination gets no link.
#[component]
fn NotifikasiRow(
    n: NotifikasiItem,
    /// `(id, was_unread)` of the row that was opened.
    #[prop(into)]
    on_open: Callback<(String, bool)>,
) -> impl IntoView {
    let features = use_features();
    let href = n.action_url.as_deref().and_then(resolve_action_url);
    let href_for_check = href.clone();
    let allowed = Signal::derive(move || {
        href_for_check
            .as_ref()
            .is_none_or(|url| notification_allowed(url, &features.get()))
    });
    let id = n.id.clone();
    let is_unread = !n.read;
    let row_class = format!(
        "block w-full border-b border-l-2 border-b-garis px-4 py-3 text-left hover:bg-surface-muted focus-visible:bg-surface-muted {}",
        if is_unread {
            "border-l-kuningan"
        } else {
            "border-l-transparent"
        },
    );
    let id_for_fallback = id.clone();
    let id_for_link = id;
    let row_class_for_fallback = row_class.clone();
    let row_class_for_link = row_class;
    let href_for_link = href;

    view! {
        {move || {
            if allowed.get() {
                match href_for_link.clone() {
                    Some(href) => {
                        let id = id_for_link.clone();
                        view! {
                            <a
                                href=href
                                class=row_class_for_link.clone()
                                on:click=move |_| on_open.run((id.clone(), is_unread))
                            >
                                {notifikasi_body(&n, is_unread)}
                            </a>
                        }
                            .into_any()
                    }
                    None => {
                        let id = id_for_link.clone();
                        view! {
                            <button
                                type="button"
                                class=row_class_for_link.clone()
                                on:click=move |_| on_open.run((id.clone(), is_unread))
                            >
                                {notifikasi_body(&n, is_unread)}
                            </button>
                        }
                            .into_any()
                    }
                }
            } else {
                let id = id_for_fallback.clone();
                view! {
                    <button
                        type="button"
                        class=row_class_for_fallback.clone()
                        on:click=move |_| on_open.run((id.clone(), is_unread))
                    >
                        {notifikasi_body(&n, is_unread)}
                        {is_unread
                            .then(|| {
                                view! {
                                    <span class="mt-1 block text-xs text-warning-300">
                                        "Halaman tujuan tidak lagi tersedia. Tandai dibaca untuk membersihkan."
                                    </span>
                                }
                            })}
                    </button>
                }
                    .into_any()
            }
        }}
    }
}

/// Global banner warning when an integrasi data source (SIMAN / MySIMKARI /
/// MonSAKTI) has tripped its circuit breaker (Fase 2.2). Polls
/// `GET /integrasi/circuit-status` every 60s; renders nothing while all
/// sources are healthy, so it stays invisible in the common case. Failures
/// are swallowed — a flaky status probe must not itself raise an alarm.
#[component]
pub fn IntegrasiHealthBanner() -> impl IntoView {
    let (degraded, set_degraded) = signal::<Vec<IntegrasiCircuitStatus>>(Vec::new());

    let load = move || {
        spawn_local(async move {
            if let Ok(list) = fetch_circuit_status().await {
                let down: Vec<IntegrasiCircuitStatus> =
                    list.into_iter().filter(|s| !s.healthy).collect();
                set_degraded.set(down);
            }
        });
    };

    Effect::new(move |_| {
        load();
    });

    // Poll every 60s — breaker state changes on the order of tens of seconds
    // (open_duration 30s), so a minute is responsive enough without noise.
    Effect::new(move |handle: Option<i32>| {
        if let Some(id) = handle {
            return id;
        }
        let window = match web_sys::window() {
            Some(w) => w,
            None => return 0,
        };
        let closure = wasm_bindgen::closure::Closure::wrap(Box::new(move || {
            load();
        }) as Box<dyn Fn()>);
        let func: &::js_sys::Function = closure.as_ref().unchecked_ref();
        let id = window
            .set_interval_with_callback_and_timeout_and_arguments_0(func, 60_000)
            .unwrap_or(0);
        closure.forget();
        id
    });

    view! {
        <Show when=move || {
            !degraded.get().is_empty()
        }>
            {move || {
                let list = degraded.get();
                let names = list
                    .iter()
                    .map(|s| format!("{} ({})", s.source_display(), s.label))
                    .collect::<Vec<_>>()
                    .join(", ");
                view! {
                    <div
                        role="status"
                        class="border-b border-warning-400/30 bg-warning-400/10 px-4 py-2 text-sm text-warning-300 sm:px-6"
                    >
                        <span class="font-medium">"Integrasi terganggu: "</span>
                        {names}
                        ". Data dari sumber tersebut mungkin belum yang terbaru."
                    </div>
                }
            }}
        </Show>
    }
}

#[component]
pub fn AppFooter() -> impl IntoView {
    view! {
        <footer class="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 border-t border-garis px-4 py-3 text-xs text-slate-500 sm:px-6">
            <span>"SIMPEL v" {APP_VERSION} " · Kejaksaan Agung RI"</span>
            <span>{format!("© {} Biro Perlengkapan", crate::tahun::tahun_berjalan())}</span>
        </footer>
    }
}
