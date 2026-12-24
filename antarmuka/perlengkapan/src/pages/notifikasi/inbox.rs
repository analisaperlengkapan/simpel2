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

use leptos::prelude::*;
use leptos::task::spawn_local;

use crate::api::AppError;
use crate::api::notifikasi::{NotifikasiItem, list_notifikasi, mark_all_read, mark_read};
use crate::components::feature_access::use_features;
use crate::components::layout::{EmptyState, ErrorState, LoadingState, PageLayout};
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
    // Daftar gagal dimuat: lain dari `error` (satu tindakan gagal, daftarnya tetap tampil).
    let (load_error, set_load_error) = signal::<Option<AppError>>(None);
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
        set_load_error.set(None);
        spawn_local(async move {
            match list_notifikasi(PAGE_SIZE, 0, unread).await {
                Ok(rows) => {
                    if generation.get_value() == mine {
                        set_has_more.set(rows.len() as i64 >= PAGE_SIZE);
                        set_items.set(rows);
                    }
                }
                Err(e) => set_load_error.set(Some(e)),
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
                Err(e) => set_error.set(Some(format!(
                    "Notifikasi gagal dimuat: {}",
                    e.user_message()
                ))),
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
                set_error.set(Some(format!(
                    "Notifikasi gagal ditandai: {}",
                    e.user_message()
                )));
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
                    set_error.set(Some(format!(
                        "Notifikasi gagal ditandai: {}",
                        e.user_message()
                    )));
                }
            }
        });
    };

    // Yang belum dimuat mungkin masih ada yang belum dibaca, jadi tombolnya tetap hidup selama ada lanjutan.
    let ada_belum_dibaca =
        move || has_more.get() || items.with(|rows| rows.iter().any(|r| !r.read));
    let kosong = move || {
        !loading.get() && load_error.with(|e| e.is_none()) && items.with(|rows| rows.is_empty())
    };
    let aksi: Children = Box::new(move || {
        view! {
            <label class="flex min-h-9 cursor-pointer items-center gap-2 text-sm text-slate-300">
                <input
                    type="checkbox"
                    prop:checked=move || unread_only.get()
                    on:change=move |ev| set_unread_only.set(event_target_checked(&ev))
                />
                "Hanya yang belum dibaca"
            </label>
            <button
                type="button"
                class="tombol tombol-garis"
                disabled=move || !ada_belum_dibaca()
                on:click=on_mark_all
            >
                "Tandai semua dibaca"
            </button>
        }
        .into_any()
    });

    view! {
        <PageLayout
            title="Notifikasi"
            description="Kabar alur kerja, tiket bantuan, dan batas waktu, terbaru di atas."
            actions=aksi
        >
            <div class="space-y-4">
                {move || {
                    error.get().map(|pesan| view! { <p class="pesan pesan-bahaya" role="alert">{pesan}</p> })
                }}
                {move || {
                    load_error
                        .get()
                        .map(|e| {
                            view! {
                                <ErrorState
                                    error=e
                                    title="Notifikasi tidak dapat dimuat".to_string()
                                    on_retry=Box::new(reload)
                                />
                            }
                        })
                }}

                <Show when=move || loading.get() && items.with(|rows| rows.is_empty())>
                    <LoadingState message="Memuat notifikasi…".to_string() />
                </Show>

                <Show when=kosong>
                    {move || {
                        if unread_only.get() {
                            view! {
                                <EmptyState
                                    title="Semua notifikasi sudah dibaca"
                                    description="Matikan saringan untuk melihat yang lama.".to_string()
                                    icon="fas fa-bell"
                                />
                            }
                        } else {
                            view! {
                                <EmptyState
                                    title="Belum ada notifikasi"
                                    description="Pengajuan yang menunggu pemeriksaan, hasil persetujuan, dan jawaban tiket akan tampil di sini."
                                        .to_string()
                                    icon="fas fa-bell"
                                />
                            }
                        }
                    }}
                </Show>

                <Show when=move || items.with(|rows| !rows.is_empty())>
                    <ul class="kartu divide-y divide-garis overflow-hidden">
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
                                let href = n.action_url.as_deref().and_then(resolve_action_url);
                                let punya_tujuan = href.is_some();
                                let boleh = {
                                    let href = href.clone();
                                    Memo::new(move |_| {
                                        href.as_ref()
                                            .is_some_and(|h| notification_allowed(h, &features.get()))
                                    })
                                };
                                let id_buka = id.clone();
                                view! {
                                    <li
                                        class="flex flex-col gap-x-6 gap-y-2 border-l-2 px-4 py-3.5 sm:flex-row sm:items-start"
                                        class=("border-l-kuningan", is_unread)
                                        class=("border-l-transparent", !is_unread)
                                    >
                                        <div class="min-w-0 flex-1">
                                            <div class="flex flex-wrap items-center gap-2">
                                                <h2 class="text-sm font-medium text-slate-50">
                                                    {n.title.clone()}
                                                </h2>
                                                {category_chip(&n.category)}
                                                {priority_chip(&n.priority)}
                                            </div>
                                            <p class="mt-1 text-sm text-slate-300">{n.message.clone()}</p>
                                            <p class="mt-1 text-xs tabular-nums text-slate-500">
                                                {format_iso_local(&n.created_at)}
                                                <Show when=move || punya_tujuan && !boleh.get()>
                                                    " · Halaman tujuan tidak lagi tersedia"
                                                </Show>
                                            </p>
                                        </div>
                                        <div class="flex shrink-0 items-center gap-2">
                                            {is_unread
                                                .then(|| {
                                                    view! {
                                                        <button
                                                            type="button"
                                                            class="tombol tombol-hantu tombol-kecil"
                                                            on:click=move |_| dispatch_mark_one(
                                                                id.clone(),
                                                                set_items,
                                                                set_error,
                                                            )
                                                        >
                                                            "Tandai dibaca"
                                                        </button>
                                                    }
                                                })}
                                            {move || {
                                                href.clone()
                                                    .filter(|_| boleh.get())
                                                    .map(|href| {
                                                        let id = id_buka.clone();
                                                        view! {
                                                            <a
                                                                href=href
                                                                class="tombol tombol-garis tombol-kecil"
                                                                on:click=move |_| {
                                                                    if is_unread {
                                                                        dispatch_mark_one(id.clone(), set_items, set_error);
                                                                    }
                                                                }
                                                            >
                                                                "Buka"
                                                            </a>
                                                        }
                                                    })
                                            }}
                                        </div>
                                    </li>
                                }
                            }
                        />
                    </ul>

                    <div
                        data-testid="notifikasi-footer"
                        class="flex min-h-9 flex-wrap items-center justify-between gap-3 text-sm text-slate-400"
                    >
                        <span data-testid="notifikasi-jumlah">
                            {move || format!("Menampilkan {} notifikasi", items.with(|rows| rows.len()))}
                        </span>
                        <Show when=move || has_more.get()>
                            <button
                                type="button"
                                data-testid="notifikasi-muat-lebih"
                                class="tombol tombol-garis"
                                disabled=move || loading_more.get()
                                on:click=load_more
                            >
                                {move || if loading_more.get() { "Memuat…" } else { "Muat lebih banyak" }}
                            </button>
                        </Show>
                    </div>
                </Show>
            </div>
        </PageLayout>
    }
}

/// Jenis kabar, hanya bila menuntut perhatian: "Info" dan "Sistem" di tiap baris tak menambah apa pun.
fn category_chip(category: &str) -> Option<impl IntoView + use<>> {
    let (kelas, label) = match category {
        "warning" => ("lencana lencana-awas", "Peringatan"),
        "error" => ("lencana lencana-bahaya", "Kesalahan"),
        "success" => ("lencana lencana-baik", "Berhasil"),
        _ => return None,
    };
    Some(view! { <span class=kelas>{label}</span> })
}

/// Hanya `high` dan `urgent` yang bertanda; tanda di setiap baris sama dengan tanpa tanda.
fn priority_chip(priority: &str) -> Option<impl IntoView + use<>> {
    let (kelas, label) = match priority {
        "urgent" => ("lencana lencana-bahaya", "Segera"),
        "high" => ("lencana lencana-awas", "Penting"),
        _ => return None,
    };
    Some(view! { <span class=kelas>{label}</span> })
}
