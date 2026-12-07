//! Penghapusan BMN detail — review, konsep SK, unggah SK tertandatangan.

use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::use_params_map;
use lib_ui::components::icon::AppIcon;
use lib_ui::hooks::LatestOnly;
use lib_ui::utils::formatters::format_iso_local_opt;
use phosphor_leptos::{ARROW_LEFT, CLOCK, FILE_ARROW_UP, FILE_TEXT, MAGIC_WAND, WARNING, X};
use wasm_bindgen::JsCast;
use web_sys::{Event, HtmlInputElement, HtmlTextAreaElement};

use crate::api::common::{
    PenghapusanBmnDetailResponse, PenghapusanBmnWorkflow, PenghapusanTransitionInfo,
    UploadSignedSKRequest,
};
use crate::api::error::AppError;
use crate::api::penghapusan_bmn;
use crate::components::layout::{
    EmptyState, ErrorState, LoadingState, PageBreadcrumb, PageLayout, SectionCard,
};
use crate::components::status_badge::status_tone_classes;
use crate::routes::path;

#[component]
pub fn PenghapusanBmnDetailPage() -> impl IntoView {
    let params = use_params_map();
    let id_signal = Signal::derive(move || params.with(|p| p.get("id").unwrap_or_default()));

    let (detail, set_detail) = signal::<Option<PenghapusanBmnDetailResponse>>(None);
    let (loading, set_loading) = signal(true);
    let (error, set_error) = signal::<Option<AppError>>(None);
    let (reload_tick, set_reload_tick) = signal(0_u32);
    let (action_msg, set_action_msg) = signal::<Option<(bool, String)>>(None);
    let (show_upload, set_show_upload) = signal(false);
    let (sk_url, set_sk_url) = signal::<String>(String::new());
    let (submitting, set_submitting) = signal(false);
    // Pindah dari satu id ke id lain selagi permintaan pertama belum selesai tak boleh
    // menampilkan record pertama di bawah URL yang kedua. Tiket diambil di AWAL efek,
    // sebelum cabang id kosong, supaya cabang itu pun membatalkan jawaban yang tertunda.
    // Lihat `lib_ui::hooks::use_latest`.
    let latest = LatestOnly::new();

    Effect::new(move |_| {
        let _ = reload_tick.get();
        let id = id_signal.get();
        let ticket = latest.ticket();
        if id.is_empty() {
            set_loading.set(false);
            set_error.set(Some(AppError::not_found(
                "Id usulan penghapusan tidak diberikan.",
            )));
            return;
        }
        set_loading.set(true);
        set_error.set(None);
        spawn_local(async move {
            let result = penghapusan_bmn::fetch_penghapusan_bmn_detail(&id).await;
            if !latest.is_current(ticket) {
                return;
            }
            match result {
                Ok(resp) => set_detail.set(Some(resp.data)),
                Err(e) => set_error.set(Some(e)),
            }
            set_loading.set(false);
        });
    });

    let reload = move || set_reload_tick.update(|t| *t += 1);

    let open_upload = move |_| {
        set_sk_url.set(String::new());
        set_show_upload.set(true);
    };
    let close_upload = move |_| set_show_upload.set(false);

    let submit_upload = move |_| {
        let id = id_signal.get();
        let url = sk_url.get();
        if url.trim().is_empty() {
            set_action_msg.set(Some((
                false,
                "URL SK tertandatangan wajib diisi.".to_string(),
            )));
            return;
        }
        set_submitting.set(true);
        spawn_local(async move {
            match penghapusan_bmn::upload_penghapusan_signed_sk(
                &id,
                UploadSignedSKRequest {
                    signed_sk_pdf_url: url,
                },
            )
            .await
            {
                Ok(_) => {
                    set_action_msg.set(Some((
                        true,
                        "SK tertandatangan berhasil diunggah.".to_string(),
                    )));
                    set_show_upload.set(false);
                    set_reload_tick.update(|t| *t += 1);
                }
                Err(e) => set_action_msg.set(Some((false, e.user_message()))),
            }
            set_submitting.set(false);
        });
    };

    let generate_sk = move |_| {
        let id = id_signal.get();
        set_submitting.set(true);
        spawn_local(async move {
            match penghapusan_bmn::generate_penghapusan_konsep_sk(&id).await {
                Ok(_) => {
                    set_action_msg.set(Some((true, "Konsep SK berhasil digenerate.".to_string())));
                    set_reload_tick.update(|t| *t += 1);
                }
                Err(e) => set_action_msg.set(Some((false, e.user_message()))),
            }
            set_submitting.set(false);
        });
    };

    let breadcrumbs = vec![
        PageBreadcrumb::new("Dashboard", path::DASHBOARD),
        PageBreadcrumb::new("Penghapusan BMN", path::PENGELOLAAN_PENGHAPUSAN),
        PageBreadcrumb::leaf("Detail"),
    ];

    view! {
        <PageLayout
            title="Detail Usulan Penghapusan"
            description="Pantau workflow, konsep SK, dan status SK tertandatangan."
            icon="fas fa-trash-can"
            breadcrumbs=breadcrumbs
            actions=Box::new(move || {
                view! {
                    <A
                        href=path::PENGELOLAAN_PENGHAPUSAN
                        attr:class="focus-ring inline-flex items-center gap-2 rounded-lg border border-tinta/10 bg-tinta/[0.04] px-3 py-1.5 text-xs font-medium text-slate-100 transition hover:bg-tinta/[0.08]"
                    >
                        <span class="text-[0.7rem]">
                            <AppIcon icon=ARROW_LEFT />
                        </span>
                        "Kembali"
                    </A>
                }
                    .into_any()
            })
        >
            {move || {
                if let Some((ok, msg)) = action_msg.get() {
                    let tone = if ok {
                        "border-success-500/30 bg-success-500/10 text-success-200"
                    } else {
                        "border-danger-500/30 bg-danger-500/10 text-danger-200"
                    };
                    view! {
                        <div class=format!(
                            "rounded-lg border px-4 py-2 text-xs {}",
                            tone,
                        )>{msg}</div>
                    }
                        .into_any()
                } else {
                    view! { <div class="hidden"></div> }.into_any()
                }
            }}

            {move || {
                if loading.get() && detail.get().is_none() {
                    view! { <LoadingState message="Memuat detail usulan..." /> }.into_any()
                } else if let Some(err) = error.get() {
                    view! { <ErrorState error=err on_retry=Box::new(move || reload()) /> }
                        .into_any()
                } else if let Some(d) = detail.get() {
                    view! {
                        <DetailBody
                            detail=d
                            submitting=submitting
                            set_submitting=set_submitting
                            set_action_msg=set_action_msg
                            set_reload_tick=set_reload_tick
                            on_generate=generate_sk
                            on_upload=open_upload
                        />
                    }
                        .into_any()
                } else {
                    view! {
                        <EmptyState
                            title="Usulan tidak ditemukan"
                            description="Data usulan penghapusan tidak tersedia dalam basis data."
                            icon="fas fa-folder-open"
                        />
                    }
                        .into_any()
                }
            }}

            <Show when=move || show_upload.get()>
                <UploadSignedSKModal
                    url=sk_url
                    set_url=set_sk_url
                    submitting=submitting
                    on_close=close_upload
                    on_submit=submit_upload
                />
            </Show>
        </PageLayout>
    }
}

#[component]
fn DetailBody(
    detail: PenghapusanBmnDetailResponse,
    submitting: ReadSignal<bool>,
    set_submitting: WriteSignal<bool>,
    set_action_msg: WriteSignal<Option<(bool, String)>>,
    set_reload_tick: WriteSignal<u32>,
    on_generate: impl Fn(web_sys::MouseEvent) + 'static + Copy + Send + Sync,
    on_upload: impl Fn(web_sys::MouseEvent) + 'static + Copy + Send + Sync,
) -> impl IntoView {
    let p = detail.penghapusan.clone();
    let status = p.status.clone();
    let can_generate_sk = detail.can_generate_sk;
    let can_upload_signed_sk = detail.can_upload_signed_sk;
    let transitions = detail.allowed_transitions.clone();

    let metode = p.metode_penghapusan.clone();
    let alasan = p.alasan.clone();
    let tanggal = p.tanggal_penghapusan.clone();
    let kode_barang = p.kode_barang.clone();
    let nama_barang = p.nama_barang.clone();
    let nup = p.nup.clone();
    let nilai_perolehan = p
        .nilai_perolehan
        .map(format_rupiah)
        .unwrap_or_else(|| "-".to_string());
    let nilai_perolehan_legacy = p.nilai_perolehan_dari_backfill;
    // Every asset on the usulan, in SK order. The response has always carried
    // them; this page printed the first one only, so a validator approved a
    // usulan whose second to last assets were on no screen — though they are
    // exactly what the SK lists.
    let items = detail.items.clone();
    let jumlah_item = items.len();
    let total_nilai: f64 = items.iter().filter_map(|i| i.nilai_perolehan).sum();
    let catatan_operator = p
        .catatan_operator
        .clone()
        .unwrap_or_else(|| "-".to_string());

    view! {
        <StatusSummary
            status_label=p.status_label.clone()
            status_tone=p.status_tone.clone()
            stage_hint=p.status_hint.clone()
        />

        <SectionCard
            title="Informasi Usulan"
            description="Data penghapusan dan konteks BMN."
            icon="fas fa-circle-info"
        >
            <div class="grid gap-4 md:grid-cols-2 lg:grid-cols-3">
                <InfoField label="Kode Barang" value=kode_barang />
                <InfoField label="Nama BMN" value=nama_barang />
                <InfoField label="NUP" value=nup />
                <InfoField label="Tanggal Rencana" value=tanggal />
                <InfoField label="Metode" value=metode />
                <InfoField label="Nilai Perolehan" value=nilai_perolehan />
            </div>
            {nilai_perolehan_legacy
                .then(|| {
                    view! {
                        <div class="mt-2 rounded-md border border-amber-500/30 bg-amber-500/10 p-2">
                            <p class="text-xs text-amber-200">
                                "Nilai perolehan diisi otomatis dari data lama (nilai residu) — perlu diverifikasi."
                            </p>
                        </div>
                    }
                })}
            <div class="mt-4 rounded-lg border border-tinta/[0.05] bg-tinta/[0.02] p-3">
                <p class="text-[0.65rem] uppercase tracking-wide text-slate-500">
                    "Alasan Penghapusan"
                </p>
                <p class="mt-1 text-sm text-slate-200">{alasan}</p>
            </div>
            <div class="mt-3 rounded-lg border border-tinta/[0.05] bg-tinta/[0.02] p-3">
                <p class="text-[0.65rem] uppercase tracking-wide text-slate-500">
                    "Catatan Operator"
                </p>
                <p class="mt-1 text-sm text-slate-300">{catatan_operator}</p>
            </div>
        </SectionCard>

        <SectionCard
            title="Daftar BMN"
            description="BMN yang diusulkan untuk dihapus. Nama dan nilai perolehan diambil dari SIMAN."
            icon="fas fa-boxes-stacked"
        >
            <div class="overflow-x-auto">
                <table data-testid="tabel-bmn-usulan" class="w-full text-sm">
                    <thead>
                        <tr class="border-b border-tinta/[0.06] text-left text-xs uppercase tracking-wide text-slate-500">
                            <th class="px-3 py-2">"No"</th>
                            <th class="px-3 py-2">"BMN"</th>
                            <th class="px-3 py-2">"Kode Barang / NUP"</th>
                            <th class="px-3 py-2 text-right">"Nilai Perolehan"</th>
                        </tr>
                    </thead>
                    <tbody>
                        {items
                            .into_iter()
                            .map(|it| {
                                view! {
                                    <tr class="border-b border-tinta/[0.04] text-slate-200">
                                        <td class="px-3 py-2 tabular-nums">{it.urutan}</td>
                                        <td class="px-3 py-2">{it.nama_barang.clone()}</td>
                                        <td class="px-3 py-2 tabular-nums">
                                            {format!("{} / {}", it.kode_barang, it.nup)}
                                        </td>
                                        <td class="px-3 py-2 text-right tabular-nums">
                                            {it.nilai_perolehan.map(format_rupiah).unwrap_or_else(|| "-".to_string())}
                                        </td>
                                    </tr>
                                }
                            })
                            .collect_view()}
                    </tbody>
                    {(jumlah_item > 1)
                        .then(|| {
                            view! {
                                <tfoot>
                                    <tr class="text-slate-100">
                                        <td colspan="3" class="px-3 py-2 text-right text-xs uppercase tracking-wide text-slate-500">
                                            {format!("Total {jumlah_item} BMN")}
                                        </td>
                                        <td
                                            data-testid="total-nilai-usulan"
                                            class="px-3 py-2 text-right font-semibold tabular-nums"
                                        >
                                            {format_rupiah(total_nilai)}
                                        </td>
                                    </tr>
                                </tfoot>
                            }
                        })}
                </table>
            </div>
        </SectionCard>

        <WorkflowActions
            id=p.id.clone()
            transitions=transitions
            submitting=submitting
            set_submitting=set_submitting
            set_action_msg=set_action_msg
            set_reload_tick=set_reload_tick
        />

        <ValidatorPanel p=p.clone() />

        <SkPanel
            p=p.clone()
            status=status.clone()
            can_generate_sk=can_generate_sk
            can_upload_signed_sk=can_upload_signed_sk
            submitting=submitting
            on_generate=on_generate
            on_upload=on_upload
        />
    }
}

/// The approval chain, rendered from whatever the backend says this caller may
/// do next.
///
/// The button list is NOT decided here: `allowed_transitions` already arrives
/// narrowed to the current state AND the caller's role, and each entry carries
/// its own label. So this component never asks "is the user a validator?" —
/// asking would mean keeping a second copy of the RBAC rules in the browser,
/// which is exactly how a UI drifts out of step with the API it drives.
///
/// The two SK states are deliberately absent: generating a konsep and uploading
/// a signed PDF are document flows with their own controls in [`SkPanel`], not
/// comment-and-confirm actions.
#[component]
fn WorkflowActions(
    id: String,
    transitions: Vec<PenghapusanTransitionInfo>,
    submitting: ReadSignal<bool>,
    set_submitting: WriteSignal<bool>,
    set_action_msg: WriteSignal<Option<(bool, String)>>,
    set_reload_tick: WriteSignal<u32>,
) -> impl IntoView {
    use crate::api::common::PenghapusanBmnStatusKode as Kode;

    let actionable: Vec<PenghapusanTransitionInfo> = transitions
        .into_iter()
        .filter(|t| !Kode::is_document_flow(t.status_kode))
        .collect();

    let (catatan, set_catatan) = signal(String::new());
    let needs_comment = actionable.iter().any(|t| t.requires_comment);

    if actionable.is_empty() {
        return ().into_any();
    }

    view! {
        <SectionCard
            title="Tindakan Workflow"
            description="Aksi yang tersedia untuk Anda pada tahap ini."
            icon="fas fa-diagram-project"
        >
            <Show when=move || needs_comment>
                <div class="mb-3">
                    <label
                        for="catatan-workflow"
                        class="text-[0.65rem] uppercase tracking-wide text-slate-500"
                    >
                        "Catatan"
                    </label>
                    <textarea
                        id="catatan-workflow"
                        rows="2"
                        placeholder="Wajib diisi saat mengembalikan atau menolak usulan."
                        prop:value=move || catatan.get()
                        on:input=move |ev| {
                            let el = ev.target().unwrap().unchecked_into::<HtmlTextAreaElement>();
                            set_catatan.set(el.value());
                        }
                        class="focus-ring mt-1 w-full rounded-lg border border-tinta/10 bg-tinta/[0.04] px-3 py-2 text-sm text-slate-100 placeholder:text-slate-500"
                    />
                </div>
            </Show>

            <div class="flex flex-wrap gap-2">
                <For each=move || actionable.clone() key=|t| t.status_kode let:transition>
                    {
                        let id = id.clone();
                        let kode = transition.status_kode;
                        let to_state = transition.to_state.clone();
                        let requires_comment = transition.requires_comment;
                        let on_click = move |_| {
                            let catatan = catatan.get();
                            if requires_comment && catatan.trim().is_empty() {
                                set_action_msg
                                    .set(
                                        Some((
                                            false,
                                            "Catatan wajib diisi untuk tindakan ini.".to_string(),
                                        )),
                                    );
                                return;
                            }
                            let catatan = if catatan.trim().is_empty() {
                                None
                            } else {
                                Some(catatan)
                            };
                            let (id, to_state) = (id.clone(), to_state.clone());
                            set_submitting.set(true);
                            spawn_local(async move {
                                let result = dispatch_transition(&id, kode, &to_state, catatan)
                                    .await;
                                match result {
                                    Ok(msg) => {
                                        set_action_msg.set(Some((true, msg)));
                                        set_catatan.set(String::new());
                                        set_reload_tick.update(|t| *t += 1);
                                    }
                                    Err(e) => set_action_msg.set(Some((false, e.user_message()))),
                                }
                                set_submitting.set(false);
                            });
                        };
                        view! {
                            <button
                                type="button"
                                on:click=on_click
                                disabled=move || submitting.get()
                                class="focus-ring inline-flex items-center gap-1.5 rounded-lg bg-gold-gradient px-3 py-1.5 text-xs font-bold text-navy-950 shadow-sm transition hover:opacity-90 disabled:opacity-40"
                            >
                                {transition.action_label.clone()}
                            </button>
                        }
                    }
                </For>
            </div>
        </SectionCard>
    }
        .into_any()
}

/// Route a transition to the endpoint that owns it.
///
/// Most moves have a purpose-built endpoint carrying extra semantics (the
/// wilayah one distinguishes forward from return); the rest go through the
/// generic `/transition`, which is why `to_state` travels with each entry
/// instead of being reconstructed from the code here.
async fn dispatch_transition(
    id: &str,
    status_kode: i32,
    to_state: &str,
    catatan: Option<String>,
) -> Result<String, AppError> {
    use crate::api::common::PenghapusanBmnStatusKode as Kode;

    if status_kode == Kode::SUBMIT_WILAYAH {
        penghapusan_bmn::submit_penghapusan_to_wilayah(id, catatan).await?;
        Ok("Usulan berhasil diajukan ke Validator Wilayah.".to_string())
    } else if status_kode == Kode::SUBMIT_PUSAT {
        penghapusan_bmn::validator_wilayah_penghapusan_action(id, "forward", catatan).await?;
        Ok("Usulan berhasil diteruskan ke Validator Pusat.".to_string())
    } else if status_kode == Kode::RETURNED_TO_OPERATOR {
        penghapusan_bmn::validator_wilayah_penghapusan_action(id, "return", catatan).await?;
        Ok("Usulan dikembalikan ke Operator Satker.".to_string())
    } else if status_kode == Kode::VERIFIKASI_PUSAT {
        penghapusan_bmn::verifikasi_penghapusan_pusat(id, catatan).await?;
        Ok("Usulan berhasil diverifikasi.".to_string())
    } else {
        penghapusan_bmn::transition_penghapusan_bmn(id, to_state, catatan).await?;
        Ok("Status usulan berhasil diperbarui.".to_string())
    }
}

#[component]
fn StatusSummary(status_label: String, status_tone: String, stage_hint: String) -> impl IntoView {
    let status_tone = status_tone_classes(&status_tone);

    view! {
        <SectionCard
            title="Status Workflow"
            description="Fase saat ini dan petunjuk tindakan berikutnya."
            icon="fas fa-gauge-high"
        >
            <div class="flex flex-wrap items-center gap-3">
                <span class=format!(
                    "inline-flex rounded-full px-3 py-1 text-xs font-semibold ring-1 {}",
                    status_tone,
                )>{status_label}</span>
                <p class="text-xs text-slate-400">{stage_hint}</p>
            </div>
        </SectionCard>
    }
}

#[component]
fn ValidatorPanel(p: PenghapusanBmnWorkflow) -> impl IntoView {
    let wilayah_catatan = p
        .catatan_validator_wilayah
        .clone()
        .unwrap_or_else(|| "Belum ada catatan.".to_string());
    // The server sends UTC ISO-8601; the reader gets "21 Nov 2026, 11:53" in their own zone, as
    // every other page shows a moment, not `2026-11-21T04:53:52.532011Z`.
    let wilayah_tgl = format_iso_local_opt(p.tanggal_verifikasi_wilayah.as_deref());
    let pusat_catatan = p
        .catatan_validator_pusat
        .clone()
        .unwrap_or_else(|| "Belum ada catatan.".to_string());
    let pusat_tgl = format_iso_local_opt(p.tanggal_verifikasi_pusat.as_deref());

    view! {
        <SectionCard
            title="Review Validator"
            description="Catatan validator wilayah dan pusat."
            icon="fas fa-user-shield"
        >
            <div class="grid gap-4 md:grid-cols-2">
                <div class="rounded-lg border border-tinta/[0.05] bg-tinta/[0.02] p-3">
                    <p class="text-[0.65rem] uppercase tracking-wide text-slate-500">
                        "Validator Wilayah"
                    </p>
                    <p class="mt-1 text-sm text-slate-100">{wilayah_catatan}</p>
                    <p class="mt-2 text-[0.65rem] text-slate-500">
                        <span class="mr-1">
                            <AppIcon icon=CLOCK />
                        </span>
                        {wilayah_tgl}
                    </p>
                </div>
                <div class="rounded-lg border border-tinta/[0.05] bg-tinta/[0.02] p-3">
                    <p class="text-[0.65rem] uppercase tracking-wide text-slate-500">
                        "Validator Pusat"
                    </p>
                    <p class="mt-1 text-sm text-slate-100">{pusat_catatan}</p>
                    <p class="mt-2 text-[0.65rem] text-slate-500">
                        <span class="mr-1">
                            <AppIcon icon=CLOCK />
                        </span>
                        {pusat_tgl}
                    </p>
                </div>
            </div>
        </SectionCard>
    }
}

#[component]
fn SkPanel(
    p: PenghapusanBmnWorkflow,
    status: String,
    can_generate_sk: bool,
    can_upload_signed_sk: bool,
    submitting: ReadSignal<bool>,
    on_generate: impl Fn(web_sys::MouseEvent) + 'static + Copy + Send + Sync,
    on_upload: impl Fn(web_sys::MouseEvent) + 'static + Copy + Send + Sync,
) -> impl IntoView {
    let konsep_url = p.konsep_sk_url.clone();
    let konsep_generated_at = format_iso_local_opt(p.konsep_sk_generated_at.as_deref());
    let signed_url = p.signed_sk_pdf_url.clone();
    let signed_uploaded_at = format_iso_local_opt(p.signed_sk_pdf_uploaded_at.as_deref());
    let needs_upload = status == "KONSEP_SK_GENERATED" && signed_url.is_none();

    view! {
        <SectionCard
            title="Surat Keputusan"
            description="Alur khusus penghapusan: generate konsep SK, lalu unggah SK tertandatangan."
            icon="fas fa-file-signature"
            actions=Box::new(move || {
                view! {
                    <button
                        type="button"
                        on:click=on_generate
                        disabled=move || !can_generate_sk || submitting.get()
                        class="focus-ring inline-flex items-center gap-1.5 rounded-lg border border-tinta/10 bg-tinta/[0.04] px-3 py-1.5 text-xs font-semibold text-slate-100 transition hover:bg-tinta/[0.08] disabled:opacity-40"
                    >
                        <span class="text-[0.6rem]">
                            <AppIcon icon=MAGIC_WAND />
                        </span>
                        {move || {
                            if submitting.get() { "Memproses..." } else { "Generate Konsep SK" }
                        }}
                    </button>
                    <button
                        type="button"
                        on:click=on_upload
                        disabled=!can_upload_signed_sk
                        class="focus-ring inline-flex items-center gap-1.5 rounded-lg bg-gold-gradient px-3 py-1.5 text-xs font-bold text-navy-950 shadow-sm transition hover:opacity-90 disabled:opacity-40"
                    >
                        <span class="text-[0.6rem]">
                            <AppIcon icon=FILE_ARROW_UP />
                        </span>
                        "Unggah SK Tertandatangan"
                    </button>
                }
                    .into_any()
            })
        >
            {if needs_upload {
                Some(
                    view! {
                        <div class="mb-3 flex items-start gap-2 rounded-lg border border-warning-500/30 bg-warning-500/10 px-3 py-2 text-xs text-warning-200">
                            <span class="mt-0.5 text-warning-300">
                                <AppIcon icon=WARNING />
                            </span>
                            <span>
                                "Konsep SK sudah digenerate. Silakan cetak, tandatangani, lalu unggah SK yang telah ditandatangani untuk melanjutkan ke fase penyelesaian."
                            </span>
                        </div>
                    },
                )
            } else {
                None
            }}

            <div class="grid gap-4 md:grid-cols-2">
                <div class="rounded-lg border border-tinta/[0.05] bg-tinta/[0.02] p-3">
                    <p class="text-[0.65rem] uppercase tracking-wide text-slate-500">"Konsep SK"</p>
                    {match konsep_url {
                        Some(url) => {
                            view! {
                                <p class="mt-1">
                                    <a
                                        href=url.clone()
                                        target="_blank"
                                        class="inline-flex items-center gap-1.5 text-sm font-medium text-gold-300 hover:underline"
                                    >
                                        <span class="text-[0.6rem]">
                                            <AppIcon icon=FILE_TEXT />
                                        </span>
                                        "Lihat dokumen konsep"
                                    </a>
                                </p>
                                <p class="mt-2 text-[0.65rem] text-slate-500">
                                    <span class="mr-1">
                                        <AppIcon icon=CLOCK />
                                    </span>
                                    "Digenerate: "
                                    {konsep_generated_at.clone()}
                                </p>
                            }
                                .into_any()
                        }
                        None => {
                            view! { <p class="mt-1 text-sm text-slate-400">"Belum digenerate."</p> }
                                .into_any()
                        }
                    }}
                </div>
                <div class="rounded-lg border border-tinta/[0.05] bg-tinta/[0.02] p-3">
                    <p class="text-[0.65rem] uppercase tracking-wide text-slate-500">
                        "SK Tertandatangan"
                    </p>
                    {match signed_url {
                        Some(url) => {
                            view! {
                                <p class="mt-1">
                                    <a
                                        href=url.clone()
                                        target="_blank"
                                        class="inline-flex items-center gap-1.5 text-sm font-medium text-success-300 hover:underline"
                                    >
                                        <span class="text-[0.6rem]">
                                            <AppIcon icon=FILE_TEXT />
                                        </span>
                                        "Lihat dokumen tertandatangan"
                                    </a>
                                </p>
                                <p class="mt-2 text-[0.65rem] text-slate-500">
                                    <span class="mr-1">
                                        <AppIcon icon=CLOCK />
                                    </span>
                                    "Diunggah: "
                                    {signed_uploaded_at.clone()}
                                </p>
                            }
                                .into_any()
                        }
                        None => {
                            view! { <p class="mt-1 text-sm text-slate-400">"Belum diunggah."</p> }
                                .into_any()
                        }
                    }}
                </div>
            </div>
        </SectionCard>
    }
}

#[component]
fn InfoField(#[prop(into)] label: String, #[prop(into)] value: String) -> impl IntoView {
    view! {
        <div class="rounded-lg border border-tinta/[0.05] bg-tinta/[0.02] p-3">
            <dt class="text-[0.65rem] uppercase tracking-wide text-slate-500">{label}</dt>
            <dd class="mt-1 text-sm text-slate-100">{value}</dd>
        </div>
    }
}

#[component]
fn UploadSignedSKModal(
    url: ReadSignal<String>,
    set_url: WriteSignal<String>,
    submitting: ReadSignal<bool>,
    on_close: impl Fn(web_sys::MouseEvent) + 'static + Copy + Send + Sync,
    on_submit: impl Fn(web_sys::MouseEvent) + 'static + Copy + Send + Sync,
) -> impl IntoView {
    let on_url = move |ev: Event| {
        if let Some(target) = ev
            .target()
            .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
        {
            set_url.set(target.value());
        }
    };
    view! {
        <div class="fixed inset-0 z-modal flex items-center justify-center bg-black/60 backdrop-blur-sm">
            <div class="w-[95vw] max-w-md rounded-2xl border border-tinta/[0.06] bg-surface-panel p-5 shadow-2xl">
                <header class="flex items-start justify-between gap-3">
                    <div>
                        <h2 class="text-base font-semibold text-slate-50">
                            "Unggah SK Tertandatangan"
                        </h2>
                        <p class="mt-1 text-xs text-slate-400">
                            "Masukkan URL dokumen SK (PDF) yang sudah ditandatangani. Dokumen ini akan mengunci usulan ke fase SK_SIGNED."
                        </p>
                    </div>
                    <button
                        type="button"
                        on:click=on_close
                        class="focus-ring rounded-lg border border-tinta/10 bg-tinta/[0.04] px-2 py-1 text-xs text-slate-300 transition hover:bg-tinta/[0.08]"
                    >
                        <AppIcon icon=X />
                    </button>
                </header>
                <label class="mt-4 flex flex-col gap-1">
                    <span class="text-[0.65rem] uppercase tracking-wide text-slate-400">
                        "URL PDF"
                    </span>
                    <input
                        type="url"
                        placeholder="https://storage.example.com/sk/..."
                        class="focus-ring rounded-lg border border-tinta/10 bg-tinta/[0.04] px-3 py-2 text-sm text-slate-100 placeholder-slate-500"
                        on:input=on_url
                        prop:value=move || url.get()
                    />
                </label>
                <div class="mt-4 flex justify-end gap-2">
                    <button
                        type="button"
                        on:click=on_close
                        class="focus-ring inline-flex items-center gap-1.5 rounded-lg border border-tinta/10 bg-tinta/[0.04] px-3 py-1.5 text-xs text-slate-200 transition hover:bg-tinta/[0.08]"
                    >
                        "Batal"
                    </button>
                    <button
                        type="button"
                        on:click=on_submit
                        disabled=move || submitting.get()
                        class="focus-ring inline-flex items-center gap-1.5 rounded-lg bg-gold-gradient px-3 py-1.5 text-xs font-bold text-navy-950 shadow-sm transition hover:opacity-90 disabled:opacity-50"
                    >
                        <span class="text-[0.6rem]">
                            <AppIcon icon=FILE_ARROW_UP />
                        </span>
                        {move || if submitting.get() { "Mengunggah..." } else { "Unggah" }}
                    </button>
                </div>
            </div>
        </div>
    }
}

fn format_rupiah(n: f64) -> String {
    let truncated = n.round() as i128;
    let s = truncated.abs().to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(*b as char);
    }
    if truncated < 0 {
        format!("-Rp {out}")
    } else {
        format!("Rp {out}")
    }
}
