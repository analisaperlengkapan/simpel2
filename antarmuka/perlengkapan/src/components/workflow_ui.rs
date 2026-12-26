//! # Reusable Workflow UI Components (Fase 2.5)
//!
//! Komponen workflow approval yang dipakai bersama oleh empat modul
//! perlengkapan (Kebutuhan BMN, Pakaian Dinas, Pemakaian BMN, Penghapusan
//! BMN). Sebelumnya tiap modul menyalin sendiri timeline, dialog catatan,
//! dan tombol aksi — komponen di sini menggantikan duplikasi tersebut.
//!
//! Tiga primitive:
//! - [`WorkflowTimeline`] — riwayat/tahapan workflow (data-driven, tiap modul
//!   merakit `Vec<WorkflowStep>` dari status + field catatannya sendiri).
//! - [`ApprovalDialog`] — modal input catatan/alasan untuk aksi approve/return,
//!   dengan validasi "catatan wajib".
//! - [`WorkflowActions`] — deretan tombol aksi dari `Vec<WorkflowAction>`.

use leptos::prelude::*;

// ============================================================================
// Shared tone → Tailwind class mapping
// ============================================================================

/// Nuansa visual tombol/aksi workflow.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActionTone {
    Primary,
    Success,
    Danger,
}

impl ActionTone {
    /// Kelas tombol solid (untuk `WorkflowActions` & tombol konfirmasi dialog).
    pub fn btn_class(self) -> &'static str {
        match self {
            ActionTone::Primary | ActionTone::Success => "tombol tombol-utama",
            ActionTone::Danger => "tombol tombol-bahaya",
        }
    }
}

// ============================================================================
// WorkflowTimeline
// ============================================================================

/// Status satu tahapan dalam timeline. Timeline dirakit event-log style —
/// hanya tahapan yang sudah terjadi yang ditambahkan, jadi tidak ada varian
/// "belum tercapai".
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    /// Tahapan sudah dilewati / selesai.
    Done,
    /// Tahapan yang sedang berjalan.
    Current,
    /// Tahapan terminal penolakan.
    Rejected,
}

impl StepStatus {
    fn dot_class(self) -> &'static str {
        match self {
            StepStatus::Done => "bg-success-500 border-success-500",
            StepStatus::Current => "border-info-500 bg-surface-panel",
            StepStatus::Rejected => "bg-danger-500 border-danger-500",
        }
    }

    fn label_class(self) -> &'static str {
        match self {
            StepStatus::Done => "text-slate-100",
            StepStatus::Current => "text-info-300 font-semibold",
            StepStatus::Rejected => "text-danger-300 font-semibold",
        }
    }
}

/// Satu langkah/tahapan untuk [`WorkflowTimeline`]. Setiap modul merakit ini
/// dari status workflow + field catatan (`catatan_operator`, dst).
#[derive(Clone)]
pub struct WorkflowStep {
    pub label: String,
    pub status: StepStatus,
    pub actor: Option<String>,
    pub timestamp: Option<String>,
    pub note: Option<String>,
}

impl WorkflowStep {
    /// Helper ringkas untuk membuat langkah tanpa metadata.
    pub fn new(label: impl Into<String>, status: StepStatus) -> Self {
        Self {
            label: label.into(),
            status,
            actor: None,
            timestamp: None,
            note: None,
        }
    }

    pub fn with_actor(mut self, actor: impl Into<String>) -> Self {
        self.actor = Some(actor.into());
        self
    }

    pub fn with_timestamp(mut self, ts: impl Into<String>) -> Self {
        // Formatted here rather than at each call site: the four modules that
        // build a timeline all pass a raw RFC 3339 string straight from the API,
        // so any one of them could have shipped `2026-09-24T19:42:10.591175Z`
        // to the screen — and one did. Normalising in the builder makes that
        // impossible to reintroduce one module at a time.
        self.timestamp = Some(lib_ui::utils::formatters::format_iso_local(&ts.into()));
        self
    }

    pub fn with_note(mut self, note: Option<String>) -> Self {
        self.note = note.filter(|n| !n.trim().is_empty());
        self
    }
}

/// Timeline vertikal tahapan workflow.
///
/// The `dark` prop is gone. It existed because Pemakaian and Penghapusan were
/// light-themed pages while Kebutuhan BMN and Pakaian Dinas were not; both of
/// those pages are dark now, so the light arm had no callers left — and once
/// the palette was converted, two of its four arms had become identical to
/// their dark twin anyway. Both call sites passed `dark=true`.
#[component]
pub fn WorkflowTimeline(#[prop(into)] steps: Vec<WorkflowStep>) -> impl IntoView {
    let last = steps.len().saturating_sub(1);
    let line_class = "bg-garis-kuat";
    let actor_class = "text-xs text-slate-400";
    let ts_class = "text-xs text-slate-500";
    let note_class = "mt-1 border-l-2 border-garis-kuat pl-2.5 text-xs leading-5 text-slate-300";
    view! {
        <ol class="relative">
            {steps
                .into_iter()
                .enumerate()
                .map(|(idx, step)| {
                    let is_last = idx == last;
                    view! {
                        <li class="relative flex gap-4 pb-6">
                            // Connector line (kecuali langkah terakhir)
                            {(!is_last)
                                .then(|| {
                                    view! {
                                        <span class=format!(
                                            "absolute left-[7px] top-4 -bottom-0 w-px {}",
                                            line_class,
                                        )></span>
                                    }
                                })} // Dot
                            <span class=format!(
                                "relative z-10 mt-1 h-4 w-4 flex-shrink-0 rounded-full border-2 {}",
                                step.status.dot_class(),
                            )>// Body
                            </span> <div class="min-w-0 flex-1">
                                <p class=format!(
                                    "text-sm {}",
                                    step.status.label_class(),
                                )>{step.label}</p>
                                {step
                                    .actor
                                    .map(|a| {
                                        view! { <p class=actor_class>{a}</p> }
                                    })}
                                {step
                                    .timestamp
                                    .map(|t| {
                                        view! { <p class=ts_class>{t}</p> }
                                    })}
                                {step
                                    .note
                                    .map(|n| {
                                        view! { <p class=note_class>{n}</p> }
                                    })}
                            </div>
                        </li>
                    }
                })
                .collect_view()}
        </ol>
    }
}

// ============================================================================
// ApprovalDialog
// ============================================================================

/// Esc closes the dialog, unless a request is on its way: closing then would hide its answer.
pub fn tutup_dengan_esc(on_close: Callback<()>, busy: Option<Signal<bool>>) {
    let handle = window_event_listener(leptos::ev::keydown, move |e| {
        if e.key() == "Escape" && !busy.is_some_and(|s| s.get_untracked()) {
            on_close.run(());
        }
    });
    on_cleanup(move || handle.remove());
}

/// Amber advisory box shared by the dialogs. `None` renders nothing.
fn kotak_peringatan(text: Option<String>) -> AnyView {
    match text {
        Some(t) => view! {
            <p data-testid="dialog-peringatan" class="pesan pesan-awas mb-4">
                <strong class="font-semibold">"Perhatian: "</strong>
                {t}
            </p>
        }
        .into_any(),
        None => ().into_any(),
    }
}

/// Modal input catatan/alasan untuk aksi approve/return/reject workflow.
///
/// `on_confirm` menerima teks catatan (sudah di-trim). Bila `require_note`
/// aktif dan catatan kosong, dialog menampilkan error dan tidak memanggil
/// `on_confirm`.
#[component]
pub fn ApprovalDialog(
    #[prop(into)] title: String,
    #[prop(optional, into)] description: Option<String>,
    /// Advisory warning shown above the note — e.g. "12 satker belum mengajukan".
    /// `None` = nothing outstanding; the dialog then looks exactly as before.
    #[prop(optional_no_strip, into)]
    warning: Option<String>,
    #[prop(optional, into)] note_label: Option<String>,
    #[prop(optional, into)] note_placeholder: Option<String>,
    #[prop(optional)] require_note: bool,
    /// Panjang minimum catatan (karakter). `None` = tanpa batas minimum.
    #[prop(optional)]
    min_note_len: Option<usize>,
    #[prop(optional, into)] confirm_label: Option<String>,
    #[prop(optional)] confirm_tone: Option<ActionTone>,
    #[prop(into)] on_confirm: Callback<String>,
    #[prop(into)] on_close: Callback<()>,
    #[prop(optional, into)] busy: Option<Signal<bool>>,
) -> impl IntoView {
    let (note, set_note) = signal(String::new());
    let (error, set_error) = signal::<Option<String>>(None);

    let note_label = note_label.unwrap_or_else(|| {
        if require_note {
            "Catatan (wajib)".to_string()
        } else {
            "Catatan (opsional)".to_string()
        }
    });
    let confirm_label = confirm_label.unwrap_or_else(|| "Konfirmasi".to_string());
    let confirm_class = confirm_tone.unwrap_or(ActionTone::Primary).btn_class();

    let is_busy = move || busy.is_some_and(|s| s.get());
    tutup_dengan_esc(on_close, busy);

    let on_submit = move |_| {
        let text = note.get().trim().to_string();
        if require_note && text.is_empty() {
            set_error.set(Some("Catatan wajib diisi.".to_string()));
            return;
        }
        if let Some(min) = min_note_len {
            if text.chars().count() < min {
                set_error.set(Some(format!("Catatan minimal {} karakter.", min)));
                return;
            }
        }
        set_error.set(None);
        on_confirm.run(text);
    };

    view! {
        <div
            class="tirai"
            role="dialog"
            aria-modal="true"
            on:click=move |e| {
                if e.target() == e.current_target() && !is_busy() {
                    on_close.run(());
                }
            }
        >
            <div class="dialog max-w-md">
                <h3 class="mb-2 text-lg font-semibold text-slate-100">{title}</h3>
                {description
                    .map(|d| {
                        view! { <p class="mb-4 text-sm text-slate-400">{d}</p> }
                    })}

                {kotak_peringatan(warning)}

                <div class="mb-4">
                    <label class="label-isian mb-1">{note_label}</label>
                    <textarea
                        class="isian w-full"
                        rows="3"
                        placeholder=note_placeholder.unwrap_or_default()
                        prop:value=move || note.get()
                        on:input=move |ev| set_note.set(event_target_value(&ev))
                    />
                    {move || {
                        error
                            .get()
                            .map(|msg| {
                                view! { <p class="galat-isian mt-1">{msg}</p> }
                            })
                    }}
                </div>

                <div class="flex justify-end gap-2">
                    <button
                        type="button"
                        class="tombol tombol-garis"
                        prop:disabled=move || is_busy()
                        on:click=move |_| on_close.run(())
                    >
                        "Batal"
                    </button>
                    <button
                        type="button"
                        class=confirm_class
                        prop:disabled=move || is_busy()
                        on:click=on_submit
                    >
                        {move || {
                            if is_busy() {
                                "Memproses…".to_string()
                            } else {
                                confirm_label.clone()
                            }
                        }}
                    </button>
                </div>
            </div>
        </div>
    }
}

// ============================================================================
// ConfirmDialog
// ============================================================================

/// Simple confirmation modal (no note field) for a step whose only question is
/// "continue or cancel" — e.g. submitting a satker's sizes before every employee
/// is filled. An advisory `warning` turns it into a "are you sure?" prompt.
#[component]
pub fn ConfirmDialog(
    #[prop(into)] title: String,
    #[prop(into)] message: String,
    /// Advisory warning shown above the buttons. `None` = a plain confirmation.
    #[prop(optional_no_strip, into)]
    warning: Option<String>,
    #[prop(optional, into)] confirm_label: Option<String>,
    #[prop(optional, into)] confirm_tone: Option<ActionTone>,
    #[prop(into)] on_confirm: Callback<()>,
    #[prop(into)] on_close: Callback<()>,
    #[prop(optional, into)] busy: Option<Signal<bool>>,
) -> impl IntoView {
    let confirm_label = confirm_label.unwrap_or_else(|| "Ya, lanjutkan".to_string());
    let confirm_class = confirm_tone.unwrap_or(ActionTone::Primary).btn_class();
    let is_busy = move || busy.is_some_and(|s| s.get());
    tutup_dengan_esc(on_close, busy);

    view! {
        <div
            data-testid="dialog-konfirmasi"
            class="tirai"
            role="dialog"
            aria-modal="true"
            on:click=move |e| {
                if e.target() == e.current_target() && !is_busy() {
                    on_close.run(());
                }
            }
        >
            <div class="dialog max-w-md">
                <h3 class="mb-2 text-lg font-semibold text-slate-100">{title}</h3>
                <p class="mb-4 text-sm text-slate-400">{message}</p>

                {kotak_peringatan(warning)}

                <div class="flex justify-end gap-2">
                    <button
                        type="button"
                        data-testid="konfirmasi-batal"
                        class="tombol tombol-garis"
                        prop:disabled=move || is_busy()
                        on:click=move |_| on_close.run(())
                    >
                        "Batal"
                    </button>
                    <button
                        type="button"
                        data-testid="konfirmasi-lanjut"
                        class=confirm_class
                        prop:disabled=move || is_busy()
                        on:click=move |_| on_confirm.run(())
                    >
                        {move || {
                            if is_busy() {
                                "Memproses…".to_string()
                            } else {
                                confirm_label.clone()
                            }
                        }}
                    </button>
                </div>
            </div>
        </div>
    }
}

// ============================================================================
// WorkflowActions
// ============================================================================

/// Satu tombol aksi workflow untuk [`WorkflowActions`].
#[derive(Clone)]
pub struct WorkflowAction {
    pub label: String,
    pub tone: ActionTone,
    pub on_click: Callback<()>,
}

impl WorkflowAction {
    pub fn new(label: impl Into<String>, tone: ActionTone, on_click: Callback<()>) -> Self {
        Self {
            label: label.into(),
            tone,
            on_click,
        }
    }
}

/// Deretan tombol aksi workflow. `busy` mendisable seluruh tombol saat ada
/// transition yang sedang berjalan.
#[component]
pub fn WorkflowActions(
    #[prop(into)] actions: Vec<WorkflowAction>,
    #[prop(optional, into)] busy: Option<Signal<bool>>,
) -> impl IntoView {
    let is_busy = move || busy.is_some_and(|s| s.get());
    view! {
        <div class="flex flex-wrap gap-3">
            {actions
                .into_iter()
                .map(|action| {
                    let cb = action.on_click;
                    view! {
                        <button
                            type="button"
                            class=action.tone.btn_class()
                            prop:disabled=move || is_busy()
                            on:click=move |_| cb.run(())
                        >
                            {action.label}
                        </button>
                    }
                })
                .collect_view()}
        </div>
    }
}
