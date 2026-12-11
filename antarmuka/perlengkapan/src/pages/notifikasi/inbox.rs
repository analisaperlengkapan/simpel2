//! `/notifikasi` — in-app notification inbox.
//!
//! Lists notifications written by the backend `NotifikasiService::send`
//! into `notifikasi.in_app_notifications`. Two filters: all / unread.
//! Each row exposes a "Tandai dibaca" button (calls
//! `PATCH /notifikasi/{id}/read`) and the page header has a
//! "Tandai semua dibaca" action (`POST /notifikasi/read-all`).
//!
//! Naming: keep the user-facing label to plain "Notifikasi" — "Center" /
//! "Pusat" was an English-ism that didn't fit the Indonesian context.
//!
//! Styling: this page was written against Tailwind's light palette (`bg-white`,
//! `text-gray-*`) while the app is navy. The consequence was not merely
//! inconsistent: the title `<span>` carried no colour class, so it inherited
//! the app's light body colour and rendered white-on-white — every title on
//! the page was invisible, as were both action buttons. The palette below is
//! the one the dashboard and laporan pages use.

use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::notifikasi::{NotifikasiItem, list_notifikasi, mark_all_read, mark_read};
use crate::components::feature_access::use_features;
use crate::navigation::notification_allowed;
// Shared with the helpdesk tickets and the bank-aset dashboard, which
// printed the same stored format the same wrong way.
use lib_ui::utils::formatters::format_iso_local;
// Where a notification's `action_url` really points: the producer writes paths inside the module
// (`/pakaian-dinas/...`), which as a bare `href` leave the app for a blank 404.
use lib_ui::utils::notification_url::resolve_action_url;

const PAGE_SIZE: i64 = 50;

#[component]
pub fn NotifikasiInboxPage() -> impl IntoView {
    let (items, set_items) = signal::<Vec<NotifikasiItem>>(Vec::new());
    let (unread_only, set_unread_only) = signal(false);
    let (loading, set_loading) = signal(false);
    let (error, set_error) = signal::<Option<String>>(None);
    // A full page back means there may be more behind it; a short one means that
    // was the end. The page used to load ONE page and stop, so a user with more
    // notifications than the page size could never reach the older ones.
    let (has_more, set_has_more) = signal(false);
    let (loading_more, set_loading_more) = signal(false);
    let features = use_features();
    // Every (re)load bumps this. A "load more" that was started before the
    // filter changed must not append rows of the OLD filter to the new list.
    let generation = StoredValue::new(0u64);

    let reload = move || {
        let unread = unread_only.get();
        generation.set_value(generation.get_value() + 1);
        let mine = generation.get_value();
        set_loading.set(true);
        set_error.set(None);
        spawn_local(async move {
            match list_notifikasi(PAGE_SIZE, 0, unread).await {
                Ok(rows) => {
                    if generation.get_value() == mine {
                        set_has_more.set(rows.len() as i64 >= PAGE_SIZE);
                        set_items.set(rows);
                    }
                }
                Err(e) => set_error.set(Some(format!("Gagal memuat notifikasi: {}", e))),
            }
            set_loading.set(false);
        });
    };

    // Next page: everything already on screen is the offset. Rows that arrived
    // meanwhile shift the window, so ids already shown are skipped, not shown twice.
    let load_more = move |_| {
        let unread = unread_only.get_untracked();
        let offset = items.with_untracked(|r| r.len()) as i64;
        let mine = generation.get_value();
        set_loading_more.set(true);
        set_error.set(None);
        spawn_local(async move {
            match list_notifikasi(PAGE_SIZE, offset, unread).await {
                Ok(rows) => {
                    if generation.get_value() == mine {
                        set_has_more.set(rows.len() as i64 >= PAGE_SIZE);
                        set_items.update(|cur| {
                            for r in rows {
                                if !cur.iter().any(|c| c.id == r.id) {
                                    cur.push(r);
                                }
                            }
                        });
                    }
                }
                Err(e) => set_error.set(Some(format!("Gagal memuat notifikasi: {}", e))),
            }
            set_loading_more.set(false);
        });
    };

    // Initial load + reload whenever `unread_only` toggles.
    Effect::new(move |_| {
        let _ = unread_only.get();
        reload();
    });

    // Helper kept in scope; each row's button closes over its own
    // `id.clone()` and re-invokes this fn via spawn_local.
    fn dispatch_mark_one(
        id: String,
        set_items: WriteSignal<Vec<NotifikasiItem>>,
        set_error: WriteSignal<Option<String>>,
    ) {
        let id_for_set = id.clone();
        spawn_local(async move {
            if let Err(e) = mark_read(&id).await {
                set_error.set(Some(format!("Gagal menandai dibaca: {}", e)));
                return;
            }
            set_items.update(|rows| {
                if let Some(row) = rows.iter_mut().find(|r| r.id == id_for_set) {
                    row.read = true;
                }
            });
        });
    }

    let on_mark_all = move |_| {
        spawn_local(async move {
            match mark_all_read().await {
                Ok(_) => {
                    set_items.update(|rows| {
                        for r in rows.iter_mut() {
                            r.read = true;
                        }
                    });
                }
                Err(e) => {
                    set_error.set(Some(format!("Gagal menandai semua dibaca: {}", e)));
                }
            }
        });
    };

    view! {
        <div style="max-width: 900px; margin: 0 auto;">
            <div style="display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; margin-bottom: 20px;">
                <div>
                    <h1 style="font-size: 1.4rem; font-weight: 800; color: rgb(var(--slate-200)); margin: 0;">
                        "Notifikasi"
                    </h1>
                    <p style="font-size: 0.82rem; color: var(--text-dim); margin: 4px 0 0;">
                        "Notifikasi sistem (workflow, tiket bantuan, SLA)."
                    </p>
                </div>
                <div style="display: flex; align-items: center; gap: 12px;">
                    <label style="display: flex; align-items: center; gap: 8px; font-size: 0.8rem; color: rgb(var(--slate-400)); cursor: pointer;">
                        <input
                            type="checkbox"
                            style="accent-color: rgb(var(--warning-400));"
                            prop:checked=move || unread_only.get()
                            on:change=move |ev| set_unread_only.set(event_target_checked(&ev))
                        />
                        "Hanya yang belum dibaca"
                    </label>
                    <button
                        type="button"
                        style="padding: 7px 14px; font-size: 0.78rem; font-weight: 600; color: rgb(var(--slate-200)); background: rgb(var(--tinta) / 0.06); border: 1px solid rgb(var(--tinta) / 0.1); border-radius: 8px; cursor: pointer;"
                        on:click=on_mark_all
                    >
                        "Tandai semua dibaca"
                    </button>
                </div>
            </div>

            <Show when=move || error.get().is_some()>
                <div style="margin-bottom: 12px; padding: 12px 14px; background: rgb(var(--danger-400) / 0.1); border: 1px solid rgb(var(--danger-400) / 0.3); border-radius: 10px; color: rgb(var(--danger-300)); font-size: 0.8rem;">
                    {move || error.get().unwrap_or_default()}
                </div>
            </Show>

            <Show when=move || loading.get()>
                <div style="font-size: 0.82rem; color: var(--text-dim); padding: 8px 0;">
                    "Memuat notifikasi..."
                </div>
            </Show>

            <ul style="list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 8px;">
                <For
                    each=move || items.get()
                    // Keyed on `read` as well as `id`. With the id alone the
                    // row was never re-rendered after "Tandai dibaca", because
                    // `is_unread` below is a plain bool captured at render
                    // time — the signal updated and the card did not.
                    key=|n| (n.id.clone(), n.read)
                    children=move |n| {
                        let id = n.id.clone();
                        let is_unread = !n.read;
                        // Unread is marked by an amber left edge rather than a
                        // filled background: on a dark surface a tinted card
                        // reads as "disabled", the opposite of the intent.
                        let card = format!(
                            "padding: 14px 16px 14px 18px; background: rgb(var(--tinta) / 0.04); \
                             border: 1px solid {}; border-left: 3px solid {}; \
                             border-radius: 12px; display: flex; align-items: flex-start; \
                             justify-content: space-between; gap: 12px;",
                            if is_unread {
                                "rgb(var(--warning-400) / 0.28)"
                            } else {
                                "rgb(var(--tinta) / 0.07)"
                            },
                            if is_unread { "rgb(var(--warning-400))" } else { "transparent" },
                        );
                        let waktu = format_iso_local(&n.created_at);
                        view! {
                            <li style=card>
                                <div style="flex: 1; min-width: 0;">
                                    <div style="display: flex; align-items: center; gap: 8px; flex-wrap: wrap;">
                                        <span style="font-size: 0.85rem; font-weight: 700; color: rgb(var(--slate-200));">
                                            {n.title.clone()}
                                        </span>
                                        {category_chip(n.category.clone())}
                                        {priority_chip(n.priority.clone())}
                                    </div>
                                    <p style="font-size: 0.82rem; color: rgb(var(--slate-300)); margin: 6px 0 0; line-height: 1.5;">
                                        {n.message.clone()}
                                    </p>
                                    <div style="font-size: 0.72rem; color: var(--text-dim); margin-top: 8px;">
                                        {waktu}
                                        {n
                                            .action_url
                                            .as_deref()
                                            .and_then(resolve_action_url)
                                            .map(|href| {
                                                let href_for_check = href.clone();
                                                let allowed = Signal::derive(move || {
                                                    notification_allowed(&href_for_check, &features.get())
                                                });
                                                let href_for_link = href.clone();
                                                let id = id.clone();
                                                view! {
                                                    " · "
                                                    {move || {
                                                        if allowed.get() {
                                                            let id = id.clone();
                                                            view! {
                                                                <a
                                                                    href=href_for_link.clone()
                                                                    on:click=move |_| {
                                                                        if is_unread {
                                                                            dispatch_mark_one(id.clone(), set_items, set_error);
                                                                        }
                                                                    }
                                                                    style="color: rgb(var(--info-400)); text-decoration: none; font-weight: 600;"
                                                                >
                                                                    "Buka"
                                                                </a>
                                                            }
                                                                .into_any()
                                                        } else {
                                                            view! {
                                                                <span style="color: var(--text-dim);">
                                                                    "Halaman tujuan tidak lagi tersedia"
                                                                </span>
                                                            }
                                                                .into_any()
                                                        }
                                                    }}
                                                }
                                            })}
                                    </div>
                                </div>
                                <Show when=move || is_unread>
                                    <button
                                        type="button"
                                        style="flex-shrink: 0; padding: 5px 10px; font-size: 0.72rem; font-weight: 600; color: rgb(var(--warning-400)); background: rgb(var(--warning-400) / 0.12); border: 1px solid rgb(var(--warning-400) / 0.25); border-radius: 7px; cursor: pointer;"
                                        on:click={
                                            let id = id.clone();
                                            move |_| dispatch_mark_one(id.clone(), set_items, set_error)
                                        }
                                    >
                                        "Tandai dibaca"
                                    </button>
                                </Show>
                            </li>
                        }
                    }
                />
            </ul>

            <Show when=move || !loading.get() && items.get().is_empty()>
                <p style="font-size: 0.85rem; color: var(--text-dim); text-align: center; padding: 48px 0;">
                    "Belum ada notifikasi."
                </p>
            </Show>

            <Show when=move || !items.get().is_empty()>
                <div
                    data-testid="notifikasi-footer"
                    style="display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-top: 14px; font-size: 0.78rem; color: var(--text-dim);"
                >
                    <span data-testid="notifikasi-jumlah">
                        {move || format!("Menampilkan {} notifikasi", items.get().len())}
                    </span>
                    <Show when=move || has_more.get()>
                        <button
                            type="button"
                            data-testid="notifikasi-muat-lebih"
                            disabled=move || loading_more.get()
                            style="padding: 7px 14px; font-size: 0.78rem; font-weight: 600; color: rgb(var(--slate-200)); background: rgb(var(--tinta) / 0.06); border: 1px solid rgb(var(--tinta) / 0.12); border-radius: 8px; cursor: pointer;"
                            on:click=load_more
                        >
                            {move || if loading_more.get() { "Memuat…" } else { "Muat lebih banyak" }}
                        </button>
                    </Show>
                </div>
            </Show>
        </div>
    }
}

/// Tinted on the dark surface rather than Tailwind's `-100/-700` pairs, which
/// were built for a white page and washed out here.
fn chip_style(color: &str) -> String {
    format!(
        "font-size: 0.65rem; font-weight: 700; letter-spacing: 0.02em; padding: 2px 8px; border-radius: 6px; background: color-mix(in srgb, {c} 12%, transparent); color: {c}; border: 1px solid color-mix(in srgb, {c} 20%, transparent); white-space: nowrap;",
        c = color
    )
}

fn category_chip(category: String) -> impl IntoView {
    let (color, label) = match category.as_str() {
        "warning" => ("rgb(var(--warning-400))", "Peringatan"),
        "error" => ("rgb(var(--danger-400))", "Kesalahan"),
        "success" => ("rgb(var(--success-400))", "Sukses"),
        "system" => ("rgb(var(--slate-400))", "Sistem"),
        _ => ("rgb(var(--info-400))", "Info"),
    };
    view! { <span style=chip_style(color)>{label}</span> }
}

/// Only `high` and `urgent` get a chip — a badge on every row is a badge on
/// none. Wording is Indonesian like everything else on the page; "URGENT" /
/// "HIGH" were the raw enum values showing through.
fn priority_chip(priority: String) -> impl IntoView {
    let (color, label) = match priority.as_str() {
        "urgent" => ("rgb(var(--rose-400))", "SEGERA"),
        "high" => ("rgb(var(--orange-400))", "PENTING"),
        _ => ("", ""),
    };
    let visible = !label.is_empty();
    let style = chip_style(color);
    view! {
        <Show when=move || visible>
            <span style=style.clone()>{label}</span>
        </Show>
    }
}
