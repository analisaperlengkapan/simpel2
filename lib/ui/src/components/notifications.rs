//! Notification components for all microfrontends
//!
//! Provides reusable notification UI components

use crate::components::floating::Popover;
use crate::components::icon::AppIcon;
use crate::hooks::use_notifications::{Notification, SyncState, use_notifications};
use crate::utils::notification_url::resolve_action_url;
use leptos::prelude::*;
use leptos_node_ref::AnyNodeRef;
use phosphor_leptos::BELL;

/// Notification bell component with dropdown
///
/// Shows a bell icon with unread count badge. Clicking it opens a panel listing the latest
/// notifications; clicking one marks it read and opens the page it is about. The panel closes on
/// Escape, on a click outside it, and when a notification is opened.
///
/// Open/close, positioning and the outside-click handling come from [`Popover`]. This component
/// used to carry its own document-level "close when clicking outside" listener, installed from an
/// `Effect` that ran on the very click that opened the panel: the same click then closed it again,
/// a millisecond later, before anything was painted. The bell never opened.
///
/// Can be used in any microfrontend navbar.
///
/// # Example
/// ```rust
/// use lib_ui::components::NotificationBell;
/// use leptos::prelude::*;
///
/// #[component]
/// pub fn Navbar() -> impl IntoView {
///     view! {
///         <nav>
///             // ... other nav items
///             <NotificationBell />
///         </nav>
///     }
/// }
/// ```
#[component]
pub fn NotificationBell(
    /// Optional: Maximum notifications to show in dropdown (default: 10)
    #[prop(optional)]
    max_display: Option<usize>,
    /// Optional: Custom CSS class
    #[prop(optional)]
    class: Option<String>,
    /// Where "Lihat semua notifikasi" leads (default: the portal's history page)
    #[prop(into, default = "/portal/notifications".to_string())]
    all_href: String,
    /// Whether a notification's resolved destination may be opened. `None`
    /// keeps every stored link, which is the safe default for hosts without a
    /// feature matrix.
    #[prop(optional)]
    destination_allowed: Option<Callback<String, bool>>,
) -> impl IntoView {
    let notif_ctx = use_notifications();
    let is_open = RwSignal::new(false);
    let trigger_ref = AnyNodeRef::new();
    let max_display = max_display.unwrap_or(10);
    let all_href = StoredValue::new(all_href);
    let destination_allowed = StoredValue::new(destination_allowed);

    // The inbox is fetched once when the bell mounts; a notification raised since then would be
    // missing from the panel. Opening it asks again, so what is listed is what is there now.
    Effect::new(move |was_open: Option<bool>| {
        let open = is_open.get();
        if open && was_open != Some(true) {
            notif_ctx.refresh();
        }
        open
    });

    let base_class = class.unwrap_or_default();

    view! {
        <div class=base_class>
            <button
                node_ref=trigger_ref
                type="button"
                on:click=move |_| is_open.update(|open| *open = !*open)
                class="tombol tombol-hantu tombol-ikon relative"
                title="Notifikasi"
                aria-label=move || {
                    match notif_ctx.unread_count() {
                        0 => "Notifikasi".to_string(),
                        n => format!("Notifikasi, {n} belum dibaca"),
                    }
                }
                aria-haspopup="dialog"
                aria-expanded=move || is_open.get().to_string()
            >
                <AppIcon icon=BELL />
                {move || {
                    let count = notif_ctx.unread_count();
                    (count > 0)
                        .then(|| {
                            view! {
                                <span
                                    aria-hidden="true"
                                    class="absolute -right-0.5 -top-0.5 flex h-[1.125rem] min-w-[1.125rem] items-center justify-center rounded-full bg-danger-600 px-1 text-[0.6875rem] font-medium leading-none tabular-nums text-white"
                                >
                                    {if count > 99 { "99+".to_string() } else { count.to_string() }}
                                </span>
                            }
                        })
                }}
            </button>

            <Popover
                open=is_open.read_only()
                set_open=is_open.write_only()
                trigger_ref=trigger_ref
                class="menu-melayang flex max-h-[calc(100vh-5rem)] w-[360px] max-w-[calc(100vw-1rem)] flex-col"
                    .to_string()
            >
                <NotificationPanel
                    max_display=max_display
                    all_href=all_href
                    set_open=is_open.write_only()
                    destination_allowed=destination_allowed.get_value()
                />
            </Popover>
        </div>
    }
}

/// The panel behind the bell: header, the latest notifications, and the way to the full list.
#[component]
fn NotificationPanel(
    max_display: usize,
    all_href: StoredValue<String>,
    set_open: WriteSignal<bool>,
    destination_allowed: Option<Callback<String, bool>>,
) -> impl IntoView {
    let notif_ctx = use_notifications();
    let destination_allowed = StoredValue::new(destination_allowed);

    // Opening a notification reads it and closes the panel; the link it carries (if any) does the
    // rest, as an ordinary navigation.
    let open_one = Callback::new(move |id: String| {
        notif_ctx.mark_as_read(&id);
        set_open.set(false);
    });

    view! {
        <div class="flex shrink-0 items-center justify-between border-b border-garis px-4 py-3">
            <h3 class="text-sm font-medium text-slate-100">"Notifikasi"</h3>
            <Show when=move || notif_ctx.unread_count() != 0>
                <button
                    type="button"
                    on:click=move |_| notif_ctx.mark_all_as_read()
                    class="tautan rounded-sm text-[0.8125rem]"
                >
                    "Tandai semua dibaca"
                </button>
            </Show>
        </div>

        <div class="min-h-0 flex-1 max-h-[26rem] overflow-y-auto">
            {move || {
                let notifs: Vec<Notification> = notif_ctx
                    .notifications
                    .get()
                    .into_iter()
                    .take(max_display)
                    .collect();
                if !notifs.is_empty() {
                    return notifs
                        .into_iter()
                        .map(|notif| {
                            view! {
                                <NotificationRow
                                    notif=notif
                                    on_open=open_one
                                    destination_allowed=destination_allowed.get_value()
                                />
                            }
                        })
                        .collect_view()
                        .into_any();
                }
                match notif_ctx.sync_state.get() {
                    SyncState::Loading => {
                        view! {
                            <p role="status" class="px-4 py-8 text-center text-sm text-slate-400">
                                "Memuat notifikasi…"
                            </p>
                        }
                            .into_any()
                    }
                    SyncState::Unavailable => {
                        view! {
                            <div class="px-4 py-8 text-center">
                                <p class="text-sm text-slate-400">"Notifikasi tidak tersedia"</p>
                                <button
                                    type="button"
                                    on:click=move |_| notif_ctx.refresh()
                                    class="tombol tombol-garis tombol-kecil mt-3"
                                >
                                    "Coba lagi"
                                </button>
                            </div>
                        }
                            .into_any()
                    }
                    SyncState::Ready => {
                        view! {
                            <p class="px-4 py-8 text-center text-sm text-slate-400">
                                "Tidak ada notifikasi"
                            </p>
                        }
                            .into_any()
                    }
                }
            }}
        </div>

        <a
            href=move || all_href.get_value()
            on:click=move |_| set_open.set(false)
            class="tautan block shrink-0 border-t border-garis py-3 text-center text-sm font-medium"
        >
            "Lihat semua notifikasi"
        </a>
    }
}

/// One row of the panel. A link when the notification points somewhere the
/// destination predicate allows, otherwise a button that only marks it read.
#[component]
fn NotificationRow(
    notif: Notification,
    /// Called with the notification's id when the row is opened.
    #[prop(into)]
    on_open: Callback<String>,
    destination_allowed: Option<Callback<String, bool>>,
) -> impl IntoView {
    let raw_href = notif.action_url.as_deref().and_then(resolve_action_url);
    let href = Memo::new(move |_| {
        raw_href.clone().filter(|url| {
            destination_allowed
                .as_ref()
                .is_none_or(|allowed| allowed.run(url.clone()))
        })
    });
    let id = notif.id.clone();
    let unread = !notif.read;
    // Belum dibaca: garis kuningan di sisi kiri dan judul tebal, sama dengan lonceng Perlengkapan.
    let row_class = format!(
        "block w-full border-b border-l-2 border-b-garis px-4 py-3 text-left no-underline transition-colors hover:bg-surface-muted focus-visible:bg-surface-muted {}",
        if unread {
            "border-l-kuningan"
        } else {
            "border-l-transparent"
        },
    );
    let title = notif.title.clone();
    let message = notif.message.clone();
    let timestamp = notif.timestamp.clone();
    let body = move || {
        view! {
            <span class="block text-sm font-medium text-slate-200">
                {title.clone()}
                {unread.then(|| view! { <span class="sr-only">" (belum dibaca)"</span> })}
            </span>
            <span class="mt-1 block text-sm leading-snug text-slate-300">{message.clone()}</span>
            <span class="mt-1 block text-xs text-slate-500">
                {crate::utils::formatters::format_iso_local(&timestamp)}
            </span>
        }
    };

    view! {
        {move || {
            let row_class = row_class.clone();
            let id = id.clone();
            match href.get() {
                Some(href) => {
                    view! {
                        <a href=href class=row_class on:click=move |_| on_open.run(id.clone())>
                            {body()}
                        </a>
                    }
                        .into_any()
                }
                None => {
                    view! {
                        <button
                            type="button"
                            class=row_class
                            on:click=move |_| on_open.run(id.clone())
                        >
                            {body()}
                        </button>
                    }
                        .into_any()
                }
            }
        }}
    }
}

/// The full inbox: ONE list of the signed-in user's notifications, newest first, unread ones marked "Baru".
///
/// The inbox is the same one the Perlengkapan app shows (both read `/api/v1/perlengkapan/notifikasi`), so a
/// handover raised there appears here and in the bell, and reading it in either place reads it in both. There is
/// no category filter: the services raise their notifications as category `info` (4 330 of 4 331 rows on staging),
/// so Info, Peringatan, Error and Sukses filtered a list that never had more than one kind in it. The inbox is
/// fetched again when the page opens, so what was raised since the app loaded is there.
///
/// The summary and "Tandai semua dibaca" follow the inbox-wide unread count
/// (`/notifikasi/unread-count`), not the unread rows on this page: the page holds the newest 50, and an
/// unread row older than that must still offer the action that clears it.
///
/// # Example
/// ```rust,ignore
/// #[component]
/// pub fn NotificationsPage() -> impl IntoView {
///     view! { <NotificationList /> }
/// }
/// ```
#[component]
pub fn NotificationList(
    /// Whether a notification's resolved destination may be opened. `None`
    /// keeps every stored link.
    #[prop(optional)]
    destination_allowed: Option<Callback<String, bool>>,
) -> impl IntoView {
    let notif_ctx = use_notifications();
    let destination_allowed = StoredValue::new(destination_allowed);

    // The page may be opened long after the app loaded: ask the server again.
    Effect::new(move |_| notif_ctx.refresh());

    view! {
        <div class="space-y-4">
            <div class="flex min-h-9 flex-wrap items-center justify-between gap-3">
                <p class="text-sm text-slate-400" data-testid="notifikasi-ringkas">
                    {move || {
                        let belum = notif_ctx.unread_count();
                        if belum == 0 {
                            "Semua sudah dibaca".to_string()
                        } else {
                            format!("{belum} belum dibaca")
                        }
                    }}
                </p>
                <Show when=move || notif_ctx.unread_count() != 0>
                    <button
                        type="button"
                        on:click=move |_| notif_ctx.mark_all_as_read()
                        class="tombol tombol-garis"
                    >
                        "Tandai semua dibaca"
                    </button>
                </Show>
            </div>

            {move || {
                let notifs = notif_ctx.notifications.get();
                if notifs.is_empty() {
                    // "Unavailable" (inbox unreachable) is not "nothing was raised".
                    let unavailable = notif_ctx.sync_state.get()
                        == crate::hooks::use_notifications::SyncState::Unavailable;
                    view! {
                        <div class="kartu px-6 py-12 text-center">
                            <h2 class="text-base font-semibold text-slate-50">
                                {if unavailable {
                                    "Notifikasi tidak tersedia"
                                } else {
                                    "Tidak ada notifikasi"
                                }}
                            </h2>
                            <p class="mx-auto mt-1 max-w-md text-sm text-slate-400">
                                {if unavailable {
                                    "Layanan notifikasi sedang tidak dapat dihubungi. Coba lagi beberapa saat lagi."
                                } else {
                                    "Kabar serah terima, pengajuan yang menunggu pemeriksaan, dan tiket bantuan akan tampil di sini."
                                }}
                            </p>
                        </div>
                    }
                        .into_any()
                } else {
                    view! {
                        <div class="kartu divide-y divide-garis overflow-hidden">
                            {notifs
                                .into_iter()
                                .map(|notif| {
                                    view! {
                                        <BarisKotakMasuk
                                            notif=notif
                                            destination_allowed=destination_allowed.get_value()
                                        />
                                    }
                                })
                                .collect_view()}
                        </div>
                    }
                        .into_any()
                }
            }}
        </div>
    }
}

/// One entry of the full inbox, with its own "Buka" and "Tandai dibaca".
#[component]
fn BarisKotakMasuk(
    notif: Notification,
    destination_allowed: Option<Callback<String, bool>>,
) -> impl IntoView {
    let notif_ctx = use_notifications();
    let notif_id = notif.id.clone();
    let open_id = notif.id.clone();
    let unread = !notif.read;
    let raw_href = notif.action_url.as_deref().and_then(resolve_action_url);
    let href = Memo::new(move |_| {
        raw_href.clone().filter(|url| {
            destination_allowed
                .as_ref()
                .is_none_or(|allowed| allowed.run(url.clone()))
        })
    });

    view! {
        <div
            data-testid="notifikasi-baris"
            class="flex flex-col gap-x-6 gap-y-2 border-l-2 px-4 py-3.5 sm:flex-row sm:items-start"
            class=("border-l-kuningan", unread)
            class=("border-l-transparent", !unread)
        >
            <div class="min-w-0 flex-1">
                <h3 class="flex flex-wrap items-center gap-2 text-sm font-medium text-slate-50">
                    {notif.title.clone()}
                    {unread.then(|| view! { <span class="lencana lencana-info">"Baru"</span> })}
                </h3>
                <p class="mt-1 text-sm text-slate-300">{notif.message.clone()}</p>
                <p class="mt-1 text-xs tabular-nums text-slate-500">
                    {crate::utils::formatters::format_iso_local(&notif.timestamp)}
                </p>
            </div>
            <div class="flex shrink-0 items-center gap-2">
                {unread
                    .then(|| {
                        view! {
                            <button
                                type="button"
                                on:click=move |_| notif_ctx.mark_as_read(&notif_id)
                                class="tombol tombol-hantu tombol-kecil"
                            >
                                "Tandai dibaca"
                            </button>
                        }
                    })}
                {move || {
                    href.get()
                        .map(|href| {
                            let open_id = open_id.clone();
                            view! {
                                <a
                                    href=href
                                    on:click=move |_| notif_ctx.mark_as_read(&open_id)
                                    class="tombol tombol-garis tombol-kecil"
                                >
                                    "Buka"
                                </a>
                            }
                        })
                }}
            </div>
        </div>
    }
}
