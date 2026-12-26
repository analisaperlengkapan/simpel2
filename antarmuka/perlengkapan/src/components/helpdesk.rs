//! Helpdesk — support contact page and ticket tracking.
//!
//! "Kirim pesan" files a real ticket via `POST /bantuan/tiket` and the page
//! then lists the caller's tickets with their live status. It previously just
//! flipped a local `submitted` signal and told the user "Tim helpdesk akan
//! merespons dalam 1×24 jam kerja" while discarding the message — see #98.
//!
//! The same list doubles as the staff queue: the backend widens
//! `GET /bantuan/tiket` to *all* tickets for helpdesk staff, and staff get a
//! status-transition control per row (`PUT /bantuan/tiket/{id}/status`,
//! server-enforced). Every ticket row can expand into its comment thread.

use crate::api::bantuan::{
    CreateTicketRequest, PRIORITY_OPTIONS, SupportTicket, add_comment, create_ticket, get_ticket,
    list_comments, list_tickets, priority_label, status_label, update_status,
};
use crate::components::layout::{FormField, PageLayout, SectionCard};
use crate::components::session_authz::use_authz;
#[cfg(target_arch = "wasm32")]
use crate::features::auth::HELPDESK_DRAF_KEY;
use leptos::prelude::*;
use leptos::task::spawn_local;
use lib_core::authz::Capability;
use lib_ui::components::icon::AppIcon;
use lib_ui::utils::formatters::format_iso_local;
use phosphor_leptos::{
    ARROW_CLOCKWISE, CHAT_CIRCLE, CHECK_CIRCLE, CLOCK, PAPER_PLANE_TILT, WARNING_CIRCLE,
    WHATSAPP_LOGO,
};

/// Tailwind classes per status, so a ticket's state is legible at a glance.
fn status_class(status: &str) -> &'static str {
    match status {
        "open" => "lencana-info",
        "in_progress" => "lencana-awas",
        "resolved" => "lencana-baik",
        "closed" => "",
        _ => "",
    }
}

/// Client-side mirror of the backend's `can_transition_to` — offered options
/// only; the server independently rejects anything else (403/422).
fn allowed_transitions(from: &str) -> &'static [&'static str] {
    match from {
        "open" => &["in_progress", "resolved", "closed"],
        "in_progress" => &["resolved", "closed", "open"],
        "resolved" => &["closed", "open"],
        _ => &[],
    }
}

/// Draf pesan di `sessionStorage`: per tab dan hilang saat tab ditutup, bertahan saat halaman dimuat ulang
/// (mis. sesudah ganti peran). Draf milik SATU akun: nilainya diawali id pemilik, dan draf akun lain dibuang
/// alih-alih dipulihkan, jadi akun berikutnya di tab yang sama tak melihat ketikan akun sebelumnya. Keluar
/// (`AuthService::clear_session`) juga menghapusnya.
#[cfg(target_arch = "wasm32")]
fn draf_penyimpanan() -> Option<web_sys::Storage> {
    web_sys::window()?.session_storage().ok().flatten()
}

#[cfg(target_arch = "wasm32")]
fn pemilik_draf() -> String {
    crate::features::auth::AuthService::load_session()
        .map(|s| s.user_id)
        .unwrap_or_default()
}

/// Draf tersimpan `(prioritas, subjek, pesan)`; nilai bawaan bila tak ada, bukan milik akun ini, atau rusak.
fn baca_draf() -> (String, String, String) {
    #[cfg(target_arch = "wasm32")]
    if let Some(st) = draf_penyimpanan()
        && let Some(isi) = st.get_item(HELPDESK_DRAF_KEY).ok().flatten()
    {
        let bagian: Vec<&str> = isi.splitn(4, '\u{1f}').collect();
        if let [pemilik, prioritas, subjek, pesan] = bagian[..]
            && !pemilik.is_empty()
            && pemilik == pemilik_draf()
        {
            let prioritas = if PRIORITY_OPTIONS.iter().any(|(v, _)| *v == prioritas) {
                prioritas
            } else {
                "normal"
            };
            return (prioritas.to_string(), subjek.to_string(), pesan.to_string());
        }
        // Milik akun lain (atau rusak): dibuang, tidak dipulihkan.
        let _ = st.remove_item(HELPDESK_DRAF_KEY);
    }
    ("normal".to_string(), String::new(), String::new())
}

/// Simpan draf; tanpa subjek dan pesan, draf dihapus (prioritas saja bukan draf).
fn simpan_draf(prioritas: &str, subjek: &str, pesan: &str) {
    #[cfg(target_arch = "wasm32")]
    if let Some(st) = draf_penyimpanan() {
        let pemilik = pemilik_draf();
        if (subjek.is_empty() && pesan.is_empty()) || pemilik.is_empty() {
            let _ = st.remove_item(HELPDESK_DRAF_KEY);
        } else {
            let _ = st.set_item(
                HELPDESK_DRAF_KEY,
                &format!("{pemilik}\u{1f}{prioritas}\u{1f}{subjek}\u{1f}{pesan}"),
            );
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = (prioritas, subjek, pesan);
}

#[component]
pub fn HelpdeskPage() -> impl IntoView {
    let (draf_prioritas, draf_subjek, draf_pesan) = baca_draf();
    let subject = RwSignal::new(draf_subjek);
    let message = RwSignal::new(draf_pesan);
    let priority = RwSignal::new(draf_prioritas);
    // Setiap ketikan dan pilihan prioritas disimpan; kiriman yang berhasil mengosongkan kolom, jadi draf ikut terhapus.
    Effect::new(move |_| simpan_draf(&priority.get(), &subject.get(), &message.get()));
    let submitting = RwSignal::new(false);
    let submit_error = RwSignal::new(None::<String>);
    let last_created = RwSignal::new(None::<SupportTicket>);

    let tickets = RwSignal::new(Vec::<SupportTicket>::new());
    let tickets_loading = RwSignal::new(true);
    let tickets_error = RwSignal::new(None::<String>);

    // Which ticket's comment thread is expanded (one at a time).
    let expanded = RwSignal::new(None::<String>);
    // Error from a staff status transition, shown above the table.
    let action_error = RwSignal::new(None::<String>);
    // Staff controls follow the caller's token-derived capability. The server
    // independently derives the same thing from the JWT, so this only
    // shows/hides UI — but it must *agree* with the server, which is why it
    // asks for a capability rather than comparing role strings.
    let authz = use_authz();
    let is_staff = move || authz.get().can(Capability::ManageTickets);

    let reload = move || {
        spawn_local(async move {
            tickets_loading.set(true);
            tickets_error.set(None);
            match list_tickets(None, 20, 0).await {
                Ok(rows) => tickets.set(rows),
                Err(e) => tickets_error.set(Some(e.to_string())),
            }
            tickets_loading.set(false);
        });
    };

    // Load the caller's tickets on mount.
    Effect::new(move |_| {
        reload();
    });

    let submit = move |_| {
        // Client-side guard mirrors the server's validation so the common
        // mistake costs no round-trip; the server still enforces it.
        if subject.get().trim().is_empty() {
            submit_error.set(Some("Subjek wajib diisi.".to_string()));
            return;
        }
        if message.get().trim().is_empty() {
            submit_error.set(Some("Pesan wajib diisi.".to_string()));
            return;
        }
        spawn_local(async move {
            submitting.set(true);
            submit_error.set(None);
            let req = CreateTicketRequest {
                subject: subject.get_untracked().trim().to_string(),
                description: message.get_untracked().trim().to_string(),
                priority: priority.get_untracked(),
            };
            match create_ticket(&req).await {
                Ok(ticket) => {
                    last_created.set(Some(ticket));
                    subject.set(String::new());
                    message.set(String::new());
                    priority.set("normal".to_string());
                    reload();
                }
                Err(e) => submit_error.set(Some(e.to_string())),
            }
            submitting.set(false);
        });
    };

    view! {
        <PageLayout
            title="Helpdesk"
            description="Hubungi layanan bantuan Biro Perlengkapan (LAPAK) lewat WhatsApp"
        >
            // Kontak: layanan resmi Biro Perlengkapan lewat WhatsApp Business (LAPAK). Tidak ada surel
            // atau telepon kantor; nomor, nama layanan, dan jam layanan dari profil bisnis LAPAK
            // (Nota Dinas B-1775/C.6/Cpl.1/12/2026).
            <div class="grid grid-cols-1 gap-4 sm:grid-cols-3">
                <SectionCard title="WhatsApp (LAPAK)" dense=true>
                    <div class="flex items-start gap-3">
                        <span class="mt-0.5 shrink-0 text-slate-500">
                            <AppIcon icon=WHATSAPP_LOGO />
                        </span>
                        <div class="text-sm text-slate-300">
                            <a
                                data-testid="helpdesk-whatsapp"
                                href="https://wa.me/628980452009"
                                target="_blank"
                                rel="noopener noreferrer"
                                class="tautan font-medium"
                            >
                                "+62 898-0452-009"
                            </a>
                            <p class="mt-1 text-xs text-slate-400">
                                "Layanan Bantuan Analisis Kebutuhan, Biro Perlengkapan Kejaksaan Agung RI"
                            </p>
                        </div>
                    </div>
                </SectionCard>
                <SectionCard title="Jam layanan" dense=true>
                    <div class="flex items-start gap-3">
                        <span class="mt-0.5 shrink-0 text-slate-500">
                            <AppIcon icon=CLOCK />
                        </span>
                        <div class="text-sm text-slate-300">
                            "Senin–Jumat, 08.00–16.30 WIB"
                            <p class="mt-1 text-xs text-slate-400">
                                "Sabtu, Minggu, dan hari libur nasional tutup; pesan diproses pada hari kerja berikutnya."
                            </p>
                        </div>
                    </div>
                </SectionCard>
                <SectionCard title="Sertakan dalam pesan" dense=true>
                    <div class="flex items-start gap-3">
                        <span class="mt-0.5 shrink-0 text-slate-500">
                            <AppIcon icon=CHAT_CIRCLE />
                        </span>
                        <span class="text-sm text-slate-300">
                            "Nama satker, nama PIC, kontak, dan ringkasan kebutuhan Anda, supaya layanan lebih cepat."
                        </span>
                    </div>
                </SectionCard>
            </div>

            // Contact form
            <SectionCard title="Kirim pesan">
                <div class="flex flex-col gap-5">
                    {move || {
                        last_created
                            .get()
                            .map(|t| {
                                view! {
                                    <div
                                        class="pesan pesan-baik"
                                        data-testid="helpdesk-success"
                                    >
                                        <AppIcon icon=CHECK_CIRCLE />
                                        <div>
                                            <p class="text-sm font-medium text-slate-50">
                                                "Tiket terkirim"
                                            </p>
                                            <p class="mt-1 text-sm text-slate-400">
                                                "Tiket \"" {t.subject.clone()}
                                                "\" telah tercatat dan tampil pada daftar di bawah."
                                            </p>
                                        </div>
                                    </div>
                                }
                            })
                    }}
                    {move || {
                        submit_error
                            .get()
                            .map(|e| {
                                view! {
                                    <div
                                        class="pesan pesan-bahaya"
                                        data-testid="helpdesk-error"
                                    >
                                        <AppIcon icon=WARNING_CIRCLE />
                                        <p>{e}</p>
                                    </div>
                                }
                            })
                    }} <FormField label="Subjek" required=true full_width=true>
                        <input
                            type="text"
                            placeholder="Judul pesan…"
                            data-testid="helpdesk-subject"
                            prop:value=move || subject.get()
                            class="isian w-full"
                            on:input=move |ev| subject.set(event_target_value(&ev))
                        />
                    </FormField> <FormField label="Prioritas" full_width=true>
                        <select
                            data-testid="helpdesk-priority"
                            prop:value=move || priority.get()
                            class="isian w-full"
                            on:change=move |ev| priority.set(event_target_value(&ev))
                        >
                            {PRIORITY_OPTIONS
                                .iter()
                                .map(|(value, label)| {
                                    view! { <option value=*value>{label.to_string()}</option> }
                                })
                                .collect_view()}
                        </select>
                    </FormField> <FormField label="Pesan" required=true full_width=true>
                        <textarea
                            placeholder="Jelaskan kendala atau pertanyaan Anda…"
                            data-testid="helpdesk-message"
                            prop:value=move || message.get()
                            class="isian w-full min-h-[120px] resize-y"
                            on:input=move |ev| message.set(event_target_value(&ev))
                        ></textarea>
                    </FormField> <div class="flex justify-end border-t border-garis pt-4">
                        <button
                            type="button"
                            data-testid="helpdesk-submit"
                            disabled=move || submitting.get()
                            class="tombol tombol-utama"
                            on:click=submit
                        >
                            <AppIcon icon=PAPER_PLANE_TILT />
                            {move || {
                                if submitting.get() { "Mengirim…" } else { "Kirim pesan" }
                            }}
                        </button>
                    </div>
                </div>
            </SectionCard>

            // Server-scoped ticket list: reporters see their own tickets,
            // helpdesk staff see every ticket (widening happens server-side).
            <div>
                <SectionCard
                    title="Tiket saya"
                    description="Tiket bantuan yang pernah Anda kirim beserta statusnya. Staf helpdesk melihat semua tiket dan dapat mengubah statusnya."
                    actions=Box::new(move || {
                        view! {
                            <button
                                type="button"
                                data-testid="helpdesk-refresh"
                                class="tombol tombol-garis tombol-kecil"
                                on:click=move |_| reload()
                            >
                                <AppIcon icon=ARROW_CLOCKWISE />
                                "Muat ulang"
                            </button>
                        }
                            .into_any()
                    })
                >
                    {move || {
                        action_error
                            .get()
                            .map(|e| {
                                view! {
                                    <p
                                        class="mb-2 text-sm text-danger-300"
                                        data-testid="staff-status-error"
                                    >
                                        {e}
                                    </p>
                                }
                            })
                    }}
                    {move || {
                        if let Some(e) = tickets_error.get() {
                            view! {
                                <p
                                    class="py-6 text-center text-sm text-danger-300"
                                    data-testid="helpdesk-list-error"
                                >
                                    {e}
                                </p>
                            }
                                .into_any()
                        } else if tickets_loading.get() {
                            view! {
                                <p class="py-6 text-center text-sm text-slate-400">
                                    "Memuat tiket…"
                                </p>
                            }
                                .into_any()
                        } else if tickets.get().is_empty() {
                            view! {
                                <p
                                    class="py-6 text-center text-sm text-slate-400"
                                    data-testid="helpdesk-empty"
                                >
                                    "Belum ada tiket bantuan."
                                </p>
                            }
                                .into_any()
                        } else {
                            view! {
                                <div class="overflow-x-auto">
                                    <table
                                        class="tabel"
                                        data-testid="helpdesk-tickets"
                                    >
                                        <thead>
                                            <tr>
                                                <th>"Subjek"</th>
                                                <th>"Prioritas"</th>
                                                <th>"Status"</th>
                                                <th>"Satker"</th>
                                                <th>"Dibuat"</th>
                                                <th>"Aksi"</th>
                                            </tr>
                                        </thead>
                                        <tbody>
                                            {tickets
                                                .get()
                                                .into_iter()
                                                .map(|t| {
                                                    let status = t.status.clone();
                                                    let status_for_select = t.status.clone();
                                                    let tid_toggle = t.id.clone();
                                                    let tid_status = t.id.clone();
                                                    let satker = t
                                                        .satker_code
                                                        .clone()
                                                        .unwrap_or_else(|| "-".to_string());
                                                    let transitions = allowed_transitions(&status);
                                                    view! {
                                                        <tr
                                                            data-testid="helpdesk-ticket-row"
                                                            data-ticket-id=t.id.clone()
                                                            data-status=status.clone()
                                                        >
                                                            <td>{t.subject}</td>
                                                            <td class="text-slate-400">{priority_label(&t.priority)}</td>
                                                            <td>
                                                                <span class=format!(
                                                                    "lencana {}",
                                                                    status_class(&status),
                                                                )>{status_label(&status)}</span>
                                                            </td>
                                                            <td class="text-slate-400">{satker}</td>
                                                            <td class="text-slate-400">{format_iso_local(&t.created_at)}</td>
                                                            <td>
                                                                <div class="flex items-center gap-2">
                                                                    <button
                                                                        type="button"
                                                                        data-testid="ticket-comments-toggle"
                                                                        data-ticket-id=t.id.clone()
                                                                        class="tombol tombol-garis tombol-kecil"
                                                                        on:click=move |_| {
                                                                            expanded
                                                                                .update(|e| {
                                                                                    if e.as_deref() == Some(tid_toggle.as_str()) {
                                                                                        *e = None;
                                                                                    } else {
                                                                                        *e = Some(tid_toggle.clone());
                                                                                    }
                                                                                });
                                                                        }
                                                                    >
                                                                        <AppIcon icon=CHAT_CIRCLE />
                                                                        "Komentar"
                                                                    </button>
                                                                    <Show when=is_staff>
                                                                        {
                                                                            let tid = tid_status.clone();
                                                                            let cur = status_for_select.clone();
                                                                            view! {
                                                                                <select
                                                                                    data-testid="staff-status-select"
                                                                                    data-ticket-id=tid.clone()
                                                                                    class="isian"
                                                                                    prop:value=""
                                                                                    on:change=move |ev| {
                                                                                        let next = event_target_value(&ev);
                                                                                        if next.is_empty() || next == cur {
                                                                                            return;
                                                                                        }
                                                                                        let tid = tid.clone();
                                                                                        spawn_local(async move {
                                                                                            action_error.set(None);
                                                                                            match update_status(&tid, &next).await {
                                                                                                Ok(_) => reload(),
                                                                                                Err(e) => action_error.set(Some(e.to_string())),
                                                                                            }
                                                                                        });
                                                                                    }
                                                                                >
                                                                                    <option value="">"Ubah status"</option>
                                                                                    {transitions
                                                                                        .iter()
                                                                                        .map(|s| {
                                                                                            view! { <option value=*s>{status_label(s)}</option> }
                                                                                        })
                                                                                        .collect_view()}
                                                                                </select>
                                                                            }
                                                                        }
                                                                    </Show>
                                                                </div>
                                                            </td>
                                                        </tr>
                                                    }
                                                })
                                                .collect_view()}
                                        </tbody>
                                    </table>
                                </div>
                            }
                                .into_any()
                        }
                    }}
                    {move || {
                        expanded
                            .get()
                            .map(|id| {
                                view! { <TicketComments ticket_id=id /> }
                            })
                    }}
                </SectionCard>
            </div>
        </PageLayout>
    }
}

/// Comment thread + fresh detail for one ticket. Reporters can only reach
/// this for their own tickets (the backend 404s otherwise); staff for any.
#[component]
fn TicketComments(ticket_id: String) -> impl IntoView {
    use crate::api::bantuan::TicketComment;

    let detail = RwSignal::new(None::<SupportTicket>);
    let comments = RwSignal::new(Vec::<TicketComment>::new());
    let loading = RwSignal::new(true);
    let error = RwSignal::new(None::<String>);
    let new_comment = RwSignal::new(String::new());
    let sending = RwSignal::new(false);

    let tid_load = ticket_id.clone();
    let load = move || {
        let tid = tid_load.clone();
        spawn_local(async move {
            loading.set(true);
            error.set(None);
            match get_ticket(&tid).await {
                Ok(t) => detail.set(Some(t)),
                Err(e) => error.set(Some(e.to_string())),
            }
            match list_comments(&tid).await {
                Ok(c) => comments.set(c),
                Err(e) => error.set(Some(e.to_string())),
            }
            loading.set(false);
        });
    };
    let load_on_mount = load.clone();
    Effect::new(move |_| {
        load_on_mount();
    });

    let tid_submit = ticket_id.clone();
    let submit = move |_| {
        let content = new_comment.get().trim().to_string();
        if content.is_empty() {
            return;
        }
        let tid = tid_submit.clone();
        let load = load.clone();
        spawn_local(async move {
            sending.set(true);
            match add_comment(&tid, &content).await {
                Ok(_) => {
                    new_comment.set(String::new());
                    load();
                }
                Err(e) => error.set(Some(e.to_string())),
            }
            sending.set(false);
        });
    };

    view! {
        <div
            class="kotak mt-4 p-4"
            data-testid="ticket-comments"
        >
            {move || {
                error
                    .get()
                    .map(|e| {
                        view! {
                            <p class="mb-2 text-sm text-danger-300" data-testid="comments-error">
                                {e}
                            </p>
                        }
                    })
            }}
            {move || {
                detail
                    .get()
                    .map(|d| {
                        let pelapor: String = d.user_id.chars().take(8).collect();
                        let meta = format!(
                            "Pelapor {} · Satker {} · Diperbarui {}{}",
                            pelapor,
                            d.satker_code.unwrap_or_else(|| "-".to_string()),
                            d.updated_at,
                            d.closed_at.map(|c| format!(" · Ditutup {}", c)).unwrap_or_default(),
                        );
                        view! {
                            <div class="mb-3" data-testid="ticket-detail">
                                <p class="text-sm font-medium text-slate-50">{d.subject}</p>
                                <p class="mt-1 text-sm text-slate-300">
                                    {d.description.unwrap_or_default()}
                                </p>
                                <p class="mt-1 text-xs text-slate-500">{meta}</p>
                            </div>
                        }
                    })
            }}
            {move || {
                if loading.get() {
                    view! { <p class="text-sm text-slate-400">"Memuat komentar…"</p> }.into_any()
                } else if comments.get().is_empty() {
                    view! {
                        <p class="text-sm text-slate-400" data-testid="comments-empty">
                            "Belum ada komentar."
                        </p>
                    }
                        .into_any()
                } else {
                    view! {
                        <div class="flex flex-col gap-2">
                            {comments
                                .get()
                                .into_iter()
                                .map(|c| {
                                    let who: String = c.user_id.chars().take(8).collect();
                                    view! {
                                        <div
                                            class="rounded-lg bg-surface-muted p-3"
                                            data-testid="comment-row"
                                            data-comment-id=c.id.clone()
                                        >
                                            <p class="text-xs text-slate-500">
                                                {who} " · " {format_iso_local(&c.created_at)}
                                            </p>
                                            <p class="mt-1 text-sm text-slate-200">{c.content}</p>
                                        </div>
                                    }
                                })
                                .collect_view()}
                        </div>
                    }
                        .into_any()
                }
            }}
            <div class="mt-3 flex gap-2">
                <input
                    type="text"
                    placeholder="Tulis komentar…"
                    data-testid="comment-input"
                    prop:value=move || new_comment.get()
                    class="isian w-full"
                    on:input=move |ev| new_comment.set(event_target_value(&ev))
                />
                <button
                    type="button"
                    data-testid="comment-submit"
                    disabled=move || sending.get()
                    class="tombol tombol-garis"
                    on:click=submit
                >
                    {move || if sending.get() { "Mengirim…" } else { "Kirim" }}
                </button>
            </div>
        </div>
    }
}
