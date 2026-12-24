//! Batch Operations Toolbar Component
//!
//! Provides batch action buttons and confirmation dialogs for multi-select operations.
//! Requirements: REQ-K004

use leptos::prelude::*;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{CHECK, CHECK_CIRCLE, DOTS_THREE, SPINNER, WARNING, X};
use uuid::Uuid;

use crate::api::{batch_approve_kebutuhan, batch_reject_kebutuhan};

#[derive(Debug, Clone)]
pub struct BatchOperationResult {
    pub batch_id: String,
    pub total_items: usize,
    pub successful_items: usize,
    pub failed_items: usize,
}

#[component]
pub fn BatchOperationsToolbar(
    /// List of selected kebutuhan IDs
    selected_ids: ReadSignal<Vec<Uuid>>,
    /// Callback to clear selection after operation
    on_operation_complete: Callback<BatchOperationResult>,
) -> impl IntoView {
    let (show_approve_dialog, set_show_approve_dialog) = signal(false);
    let (show_reject_dialog, set_show_reject_dialog) = signal(false);
    let (_show_status_dialog, set_show_status_dialog) = signal(false);
    let (reject_reason, set_reject_reason) = signal(String::new());
    let (is_processing, set_is_processing) = signal(false);
    let (error_message, set_error_message) = signal::<Option<String>>(None);

    let selected_count = Memo::new(move |_| selected_ids.get().len());

    // Handle batch approve
    let handle_approve = Action::new_local(move |_: &()| {
        let ids = selected_ids.get();
        async move {
            set_is_processing.set(true);
            set_error_message.set(None);

            match batch_approve_kebutuhan(ids, None).await {
                Ok(response) => {
                    set_show_approve_dialog.set(false);
                    on_operation_complete.run(BatchOperationResult {
                        batch_id: response.batch_id,
                        total_items: response.total_items,
                        successful_items: response.successful_items,
                        failed_items: response.failed_items,
                    });
                }
                Err(e) => {
                    set_error_message.set(Some(format!("Persetujuan gagal: {}", e.user_message())));
                }
            }

            set_is_processing.set(false);
        }
    });

    // Handle batch reject
    let handle_reject = Action::new_local(move |_: &()| {
        let ids = selected_ids.get();
        let reason = reject_reason.get();
        async move {
            if reason.len() < 10 {
                set_error_message.set(Some("Alasan penolakan minimal 10 karakter".to_string()));
                return;
            }

            set_is_processing.set(true);
            set_error_message.set(None);

            match batch_reject_kebutuhan(ids, reason).await {
                Ok(response) => {
                    set_show_reject_dialog.set(false);
                    set_reject_reason.set(String::new());
                    on_operation_complete.run(BatchOperationResult {
                        batch_id: response.batch_id,
                        total_items: response.total_items,
                        successful_items: response.successful_items,
                        failed_items: response.failed_items,
                    });
                }
                Err(e) => {
                    set_error_message.set(Some(format!("Penolakan gagal: {}", e.user_message())));
                }
            }

            set_is_processing.set(false);
        }
    });

    view! {
        <Show when=move || selected_count.get() != 0>
            <div class="fixed inset-x-4 bottom-6 z-popover mx-auto w-fit max-w-full">
                <div class="menu-melayang flex flex-wrap items-center gap-4 px-4 py-3">
                    // Selection count
                    <p class="text-sm font-medium tabular-nums text-slate-50">
                        {move || selected_count.get()} " dipilih"
                    </p>

                    // Action buttons
                    <div class="flex gap-2">
                        // Approve button
                        <button
                            class="tombol tombol-utama"
                            on:click=move |_| set_show_approve_dialog.set(true)
                            disabled=move || is_processing.get()
                        >
                            <AppIcon icon=CHECK />
                            "Setujui"
                        </button>

                        // Reject button
                        <button
                            class="tombol tombol-bahaya"
                            on:click=move |_| set_show_reject_dialog.set(true)
                            disabled=move || is_processing.get()
                        >
                            <AppIcon icon=X />
                            "Tolak"
                        </button>

                        // More actions button
                        <button
                            class="tombol tombol-garis"
                            on:click=move |_| set_show_status_dialog.set(true)
                            disabled=move || is_processing.get()
                        >
                            <AppIcon icon=DOTS_THREE />
                            "Lainnya"
                        </button>
                    </div>
                </div>
            </div>

            // Approve confirmation dialog
            <Show when=move || show_approve_dialog.get()>
                <BatchApproveDialog
                    selected_count=selected_count
                    is_processing=is_processing
                    error_message=error_message
                    on_confirm=Callback::new(move |_| {
                        handle_approve.dispatch(());
                    })
                    on_cancel=Callback::new(move |_| set_show_approve_dialog.set(false))
                />
            </Show>

            // Reject confirmation dialog
            <Show when=move || show_reject_dialog.get()>
                <BatchRejectDialog
                    selected_count=selected_count
                    is_processing=is_processing
                    error_message=error_message
                    reject_reason=reject_reason
                    set_reject_reason=set_reject_reason
                    on_confirm=Callback::new(move |_| {
                        handle_reject.dispatch(());
                    })
                    on_cancel=Callback::new(move |_| {
                        set_show_reject_dialog.set(false);
                        set_reject_reason.set(String::new());
                    })
                />
            </Show>
        </Show>
    }
}

#[component]
fn BatchApproveDialog(
    selected_count: Memo<usize>,
    is_processing: ReadSignal<bool>,
    error_message: ReadSignal<Option<String>>,
    on_confirm: Callback<()>,
    on_cancel: Callback<()>,
) -> impl IntoView {
    view! {
        <div class="tirai">
            <div class="dialog max-w-md">
                <h3 class="mb-2 text-lg font-semibold text-slate-50">"Setujui pengajuan"</h3>

                <p class="text-slate-200 mb-6">
                    "Anda akan menyetujui "
                    <span class="font-semibold">{move || selected_count.get()}</span>
                    " pengajuan kebutuhan BMN. Tindakan ini tidak dapat dibatalkan."
                </p>

                <Show when=move || error_message.get().is_some()>
                    <div class="pesan pesan-bahaya mb-4">
                        {move || error_message.get().unwrap_or_default()}
                    </div>
                </Show>

                <div class="flex gap-3 justify-end">
                    <button
                        class="tombol tombol-garis"
                        on:click=move |_| on_cancel.run(())
                        disabled=move || is_processing.get()
                    >
                        "Batal"
                    </button>
                    <button
                        class="tombol tombol-utama"
                        on:click=move |_| on_confirm.run(())
                        disabled=move || is_processing.get()
                    >
                        <Show when=move || is_processing.get()>
                            <span class="fa-spin mr-2">
                                <AppIcon icon=SPINNER />
                            </span>
                        </Show>
                        "Ya, setujui"
                    </button>
                </div>
            </div>
        </div>
    }
}

#[component]
fn BatchRejectDialog(
    selected_count: Memo<usize>,
    is_processing: ReadSignal<bool>,
    error_message: ReadSignal<Option<String>>,
    reject_reason: ReadSignal<String>,
    set_reject_reason: WriteSignal<String>,
    on_confirm: Callback<()>,
    on_cancel: Callback<()>,
) -> impl IntoView {
    view! {
        <div class="tirai">
            <div class="dialog max-w-md">
                <h3 class="mb-2 text-lg font-semibold text-slate-50">"Tolak pengajuan"</h3>

                <p class="text-slate-200 mb-4">
                    "Anda akan menolak "
                    <span class="font-semibold">{move || selected_count.get()}</span>
                    " pengajuan kebutuhan BMN."
                </p>

                <div class="mb-4">
                    <label class="label-isian mb-1">
                        "Alasan penolakan " <span class="text-danger-400">"*"</span>
                    </label>
                    <textarea
                        class="isian w-full"
                        rows="4"
                        placeholder="Jelaskan apa yang harus diperbaiki"
                        on:input=move |ev| set_reject_reason.set(event_target_value(&ev))
                        prop:value=move || reject_reason.get()
                    />
                    <p class="text-xs text-slate-500 mt-1">
                        {move || reject_reason.get().len()} " / 10 karakter minimum"
                    </p>
                </div>

                <Show when=move || error_message.get().is_some()>
                    <div class="pesan pesan-bahaya mb-4">
                        {move || error_message.get().unwrap_or_default()}
                    </div>
                </Show>

                <div class="flex gap-3 justify-end">
                    <button
                        class="tombol tombol-garis"
                        on:click=move |_| on_cancel.run(())
                        disabled=move || is_processing.get()
                    >
                        "Batal"
                    </button>
                    <button
                        class="tombol tombol-bahaya"
                        on:click=move |_| on_confirm.run(())
                        disabled=move || is_processing.get() || reject_reason.get().len() < 10
                    >
                        <Show when=move || is_processing.get()>
                            <span class="fa-spin mr-2">
                                <AppIcon icon=SPINNER />
                            </span>
                        </Show>
                        "Ya, tolak"
                    </button>
                </div>
            </div>
        </div>
    }
}

#[component]
pub fn BatchResultSummary(
    result: ReadSignal<Option<BatchOperationResult>>,
    on_close: Callback<()>,
) -> impl IntoView {
    view! {
        <Show when=move || {
            result.get().is_some()
        }>
            {move || {
                let r = result.get().unwrap();
                let is_success = r.failed_items == 0;
                let kelas = if is_success {
                    "pesan pesan-baik mb-6"
                } else {
                    "pesan pesan-awas mb-6"
                };
                let icon = if is_success { CHECK_CIRCLE } else { WARNING };

                view! {
                    <div class=kelas>
                        <div class="flex items-start justify-between">
                            <div class="flex items-start gap-3">
                                <span class="mt-0.5 inline-flex">
                                    <AppIcon icon=icon size=20 />
                                </span>
                                <div>
                                    <h4 class="font-semibold text-slate-100 mb-1">
                                        {if is_success {
                                            "Semua pengajuan diproses"
                                        } else {
                                            "Sebagian pengajuan gagal diproses"
                                        }}
                                    </h4>
                                    <p class="text-sm text-slate-200 mb-2">
                                        "Nomor proses: "
                                        <code class="lencana">
                                            {r.batch_id.to_string()}
                                        </code>
                                    </p>
                                    <div class="flex gap-4 text-sm">
                                        <div>
                                            <span class="text-slate-400">"Total: "</span>
                                            <span class="font-semibold">{r.total_items}</span>
                                        </div>
                                        <div>
                                            <span class="text-slate-400">"Berhasil: "</span>
                                            <span class="font-semibold text-success-400">
                                                {r.successful_items}
                                            </span>
                                        </div>
                                        <Show when=move || r.failed_items != 0>
                                            <div>
                                                <span class="text-slate-400">"Gagal: "</span>
                                                <span class="font-semibold text-danger-400">
                                                    {r.failed_items}
                                                </span>
                                            </div>
                                        </Show>
                                    </div>
                                </div>
                            </div>
                            <button
                                class="text-slate-500 hover:text-slate-300"
                                on:click=move |_| on_close.run(())
                            >
                                <AppIcon icon=X />
                            </button>
                        </div>
                    </div>
                }
            }}
        </Show>
    }
}
