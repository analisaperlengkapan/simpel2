//! Period Management Page for Validator Pusat
//!
//! This page allows Validator Pusat to:
//! - Create kebutuhan BMN periods with start/end dates and deadline
//! - Select eligible BMN items (filtered by standar kodefikasi)
//! - Select eligible satkers that can submit
//! - View active periods
//! - Edit/delete periods
//!
//! Requirements: REQ-K001, REQ-K002, REQ-K003

use crate::api::{
    CreateKebutuhanBmnRequest, KebutuhanBmnQuery, KebutuhanBmnStatus, KebutuhanBmnSummary,
    PilihanSatker, UpdateKebutuhanBmnRequest, create_kebutuhan_bmn, fetch_kebutuhan_bmn_list,
    update_kebutuhan_bmn,
};
use crate::components::layout::{EmptyState, LoadingState, PageLayout};
use leptos::callback::Callback;
use leptos::prelude::*;
use leptos::task::spawn_local;
use lib_ui::components::DateInput;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{ARROW_CLOCKWISE, CIRCLE_NOTCH, PENCIL_SIMPLE, PLUS, WARNING_CIRCLE};

#[derive(Clone, PartialEq)]
enum ViewMode {
    List,
    Create,
    Edit(String),
}

#[component]
pub fn PeriodManagement() -> impl IntoView {
    let (view_mode, set_view_mode) = signal(ViewMode::List);
    let (periods, set_periods) = signal::<Vec<KebutuhanBmnSummary>>(vec![]);
    let (loading, set_loading) = signal(false);
    let (error, set_error) = signal::<Option<String>>(None);

    // Load periods on mount
    let load_periods = move || {
        set_loading.set(true);
        set_error.set(None);
        spawn_local(async move {
            let query = KebutuhanBmnQuery {
                tahun: None,
                status_kode: None,
                satker_id: None,
                search: None,
            };
            match fetch_kebutuhan_bmn_list(query, 1, 100).await {
                Ok(response) => {
                    set_periods.set(response.data);
                }
                Err(e) => {
                    set_error.set(Some(e.user_message()));
                }
            }
            set_loading.set(false);
        });
    };

    Effect::new(move || {
        load_periods();
    });

    view! {
        <PageLayout
            title="Periode kebutuhan BMN"
            description="Periode saat satuan kerja mengajukan kebutuhan BMN"
            actions=Box::new(move || {
                view! {
                    <Show when=move || view_mode.get() == ViewMode::List>
                        <button
                            on:click=move |_| set_view_mode.set(ViewMode::Create)
                            class="tombol tombol-utama"
                        >
                            <AppIcon icon=PLUS />
                            "Buat periode"
                        </button>
                    </Show>
                }
                    .into_any()
            })
        >

            // Error message
            <Show when=move || error.get().is_some()>
                <div class="pesan pesan-bahaya">
                    <AppIcon icon=WARNING_CIRCLE />
                    {move || error.get().unwrap_or_default()}
                </div>
            </Show>

            // Content based on view mode
            {move || match view_mode.get() {
                ViewMode::List => {
                    view! {
                        <PeriodList
                            periods=periods
                            loading=loading
                            on_edit=Callback::new(move |id: String| {
                                set_view_mode.set(ViewMode::Edit(id))
                            })
                            on_refresh=Callback::new(move |_| load_periods())
                        />
                    }
                        .into_any()
                }
                ViewMode::Create => {
                    view! {
                        <PeriodForm
                            mode=FormMode::Create
                            on_cancel=Callback::new(move |_| set_view_mode.set(ViewMode::List))
                            on_success=Callback::new(move |_| {
                                set_view_mode.set(ViewMode::List);
                                load_periods();
                            })
                        />
                    }
                        .into_any()
                }
                ViewMode::Edit(id) => {
                    view! {
                        <PeriodForm
                            mode=FormMode::Edit(id)
                            on_cancel=Callback::new(move |_| set_view_mode.set(ViewMode::List))
                            on_success=Callback::new(move |_| {
                                set_view_mode.set(ViewMode::List);
                                load_periods();
                            })
                        />
                    }
                        .into_any()
                }
            }}
        </PageLayout>
    }
}

#[derive(Clone, PartialEq)]
enum FormMode {
    Create,
    Edit(String),
}

#[component]
fn PeriodList(
    periods: ReadSignal<Vec<KebutuhanBmnSummary>>,
    loading: ReadSignal<bool>,
    on_edit: Callback<String>,
    on_refresh: Callback<()>,
) -> impl IntoView {
    view! {
        <div class="kartu p-4 sm:p-5">
            <div class="mb-4 flex items-center justify-between">
                <h2 class="text-base font-semibold text-slate-50">"Daftar periode"</h2>
                <button
                    on:click=move |_| on_refresh.run(())
                    class="tombol tombol-garis tombol-kecil"
                >
                    <AppIcon icon=ARROW_CLOCKWISE />
                    "Muat ulang"
                </button>
            </div>

            <Show
                when=move || loading.get()
                fallback=move || {
                    view! {
                        <Show
                            when=move || !periods.get().is_empty()
                            fallback=|| {
                                view! {
                                    <EmptyState
                                        title="Belum ada periode".to_string()
                                        description="Buat periode supaya satuan kerja dapat mengajukan kebutuhan BMN.".to_string()
                                    />
                                }
                            }
                        >
                            <div class="divide-y divide-garis">
                                <For
                                    each=move || periods.get()
                                    key=|p| p.id.clone()
                                    children=move |period| {
                                        let edit_id = period.id.clone();
                                        view! {
                                            <PeriodCard
                                                period=period
                                                on_edit=Callback::new(move |_| on_edit.run(edit_id.clone()))
                                            />
                                        }
                                    }
                                />
                            </div>
                        </Show>
                    }
                }
            >
                <LoadingState message="Memuat periode…" />
            </Show>
        </div>
    }
}

#[component]
fn PeriodCard(period: KebutuhanBmnSummary, on_edit: Callback<()>) -> impl IntoView {
    // Badge from the shared status enum, not a code range written out here.
    // The range version mislabelled two states and lost two more: 2006
    // (Disetujui) read "Selesai", while 2008 — the state that really is
    // finished — and 2010 fell past `2001..=2005` into a literal "Unknown".
    let status = KebutuhanBmnStatus::from_code(period.status_kode);
    let status_badge = (
        status.map_or("", |s| s.badge_class()),
        status.map_or("Status tidak dikenal", |s| s.label()),
    );

    // "Active" is "not yet terminal", which the enum already knows. The old
    // `2001..=2005` bound happened to name the right five states, but it could
    // not grow: 2010 (Revisi Wilayah) is in progress and fell outside it.
    let is_active = status.is_some_and(|s| !s.is_terminal() && s != KebutuhanBmnStatus::Draft);

    view! {
        <div class="flex flex-wrap items-start justify-between gap-4 py-4 first:pt-0 last:pb-0">
            <div class="min-w-0">
                <h3 class="flex flex-wrap items-center gap-2 text-base font-medium text-slate-50">
                    {period.nama.clone()}
                    <span class=format!("lencana {}", status_badge.0)>{status_badge.1}</span>
                    <Show when=move || is_active>
                        <span class="lencana lencana-baik">"Aktif"</span>
                    </Show>
                </h3>
                <p class="mt-1 text-sm tabular-nums text-slate-400">
                    {format!(
                        "Tahun {} · {} satuan kerja · {} barang",
                        period.tahun,
                        period.total_satker,
                        period.total_barang,
                    )}
                </p>
            </div>
            <button
                type="button"
                on:click=move |_| on_edit.run(())
                class="tombol tombol-garis tombol-kecil shrink-0"
            >
                <AppIcon icon=PENCIL_SIMPLE />
                "Ubah"
            </button>
        </div>
    }
}

#[component]
fn PeriodForm(mode: FormMode, on_cancel: Callback<()>, on_success: Callback<()>) -> impl IntoView {
    // Form state
    let (nama, set_nama) = signal(String::new());
    let (deskripsi, set_deskripsi) = signal::<Option<String>>(None);
    let (tahun, set_tahun) = signal(crate::tahun::tahun_berjalan());
    let (tgl_mulai, set_tgl_mulai) = signal(String::new());
    let (tgl_selesai, set_tgl_selesai) = signal(String::new());
    let (pilihan_satker, set_pilihan_satker) = signal(PilihanSatker::Semua);
    let (satker_ids, set_satker_ids) = signal::<Vec<String>>(vec![]);
    let (version, set_version) = signal(0i32);

    // UI state
    let (loading, set_loading) = signal(false);
    let (submitting, set_submitting) = signal(false);
    let (error, set_error) = signal::<Option<String>>(None);

    // Load existing data if editing
    let mode_clone = mode.clone();
    let _load_effect = Effect::new(move || {
        if let FormMode::Edit(edit_id) = mode_clone.clone() {
            set_loading.set(true);
            spawn_local(async move {
                match crate::api::fetch_kebutuhan_bmn_detail(&edit_id).await {
                    Ok(response) => {
                        let p = response.data.pengajuan;
                        set_nama.set(p.nama);
                        set_deskripsi.set(p.deskripsi);
                        set_tahun.set(p.tahun);
                        set_tgl_mulai.set(p.tgl_mulai);
                        set_tgl_selesai.set(p.tgl_selesai);
                        set_pilihan_satker.set(p.pilihan_satker);
                        set_version.set(p.version);
                        let ids: Vec<String> = response
                            .data
                            .satkers
                            .iter()
                            .map(|s| s.satker_id.clone())
                            .collect();
                        set_satker_ids.set(ids);
                    }
                    Err(e) => {
                        set_error.set(Some(e.user_message()));
                    }
                }
                set_loading.set(false);
            });
        }
    });

    // Form validation
    let is_valid = Memo::new(move |_| {
        let n = nama.get();
        let tm = tgl_mulai.get();
        let ts = tgl_selesai.get();
        !n.is_empty() && n.len() >= 3 && !tm.is_empty() && !ts.is_empty()
    });

    // Submit action
    let mode_for_submit = mode.clone();
    let submit_action = Action::new_local(move |_: &()| {
        let current_mode = mode_for_submit.clone();
        let nama_val = nama.get();
        let deskripsi_val = deskripsi.get();
        let tahun_val = tahun.get();
        let tgl_mulai_val = tgl_mulai.get();
        let tgl_selesai_val = tgl_selesai.get();
        let pilihan_satker_val = pilihan_satker.get();
        let satker_ids_val = satker_ids.get();
        let version_val = version.get();
        let on_success_clone = on_success;

        async move {
            let result = match current_mode {
                FormMode::Create => {
                    let request = CreateKebutuhanBmnRequest {
                        nama: nama_val,
                        deskripsi: deskripsi_val,
                        tahun: tahun_val,
                        tgl_mulai: tgl_mulai_val,
                        tgl_selesai: tgl_selesai_val,
                        pilihan_satker: Some(match pilihan_satker_val {
                            PilihanSatker::Semua => "semua".to_string(),
                            PilihanSatker::Sebagian => "sebagian".to_string(),
                        }),
                        satker_ids: satker_ids_val,
                        asset_types: vec![],
                    };
                    create_kebutuhan_bmn(request).await
                }
                FormMode::Edit(edit_id) => {
                    let request = UpdateKebutuhanBmnRequest {
                        nama: Some(nama_val),
                        deskripsi: deskripsi_val,
                        tgl_mulai: Some(tgl_mulai_val),
                        tgl_selesai: Some(tgl_selesai_val),
                        pilihan_satker: Some(match pilihan_satker_val {
                            PilihanSatker::Semua => "semua".to_string(),
                            PilihanSatker::Sebagian => "sebagian".to_string(),
                        }),
                        version: version_val,
                    };
                    update_kebutuhan_bmn(&edit_id, request).await
                }
            };

            match result {
                Ok(_) => {
                    on_success_clone.run(());
                }
                Err(e) => {
                    set_error.set(Some(e.user_message()));
                }
            }
        }
    });

    // Submit handler
    let on_submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();

        if !is_valid.get() {
            set_error.set(Some(
                "Mohon lengkapi semua field yang wajib diisi".to_string(),
            ));
            return;
        }

        set_submitting.set(true);
        set_error.set(None);
        submit_action.dispatch(());
    };

    let berjalan = crate::tahun::tahun_berjalan();
    let years: Vec<i32> = (berjalan - 5..=berjalan + 2).rev().collect();
    let years = StoredValue::new(years);

    view! {
        <div class="kartu p-4 sm:p-5">
            // Header
            <div class="mb-6">
                <h2 class="text-xl font-semibold text-slate-100">
                    {move || match mode.clone() {
                        FormMode::Create => "Buat periode",
                        FormMode::Edit(_) => "Ubah periode",
                    }}
                </h2>
                <p class="mt-1 text-sm text-slate-400">
                    "Isi informasi periode pengumpulan kebutuhan BMN"
                </p>
            </div>

            // Loading state
            <Show when=move || loading.get()>
                <LoadingState message="Memuat periode…" />
            </Show>

            // Error message
            <Show when=move || error.get().is_some()>
                <div class="pesan pesan-bahaya mb-4">
                    <AppIcon icon=WARNING_CIRCLE />
                    {move || error.get().unwrap_or_default()}
                </div>
            </Show>

            // Form
            <Show when=move || !loading.get()>
                <form on:submit=on_submit class="space-y-6">
                    // Nama periode
                    <div>
                        <label class="label-isian mb-1">
                            "Nama periode " <span class="text-danger-300">"*"</span>
                        </label>
                        <input
                            type="text"
                            required
                            minlength="3"
                            maxlength="255"
                            class="isian w-full"
                            placeholder="Pengajuan kebutuhan BMN tahun 2027"
                            on:input=move |ev| set_nama.set(event_target_value(&ev))
                            prop:value=move || nama.get()
                        />
                    </div>

                    // Deskripsi
                    <div>
                        <label class="label-isian mb-1">
                            "Deskripsi"
                        </label>
                        <textarea
                            rows="3"
                            class="isian w-full"
                            placeholder="Deskripsi periode (opsional)"
                            on:input=move |ev| {
                                let v = event_target_value(&ev);
                                set_deskripsi.set(if v.is_empty() { None } else { Some(v) });
                            }
                            prop:value=move || deskripsi.get().unwrap_or_default()
                        ></textarea>
                    </div>

                    // Tahun & Periode
                    <div class="grid grid-cols-1 gap-4 md:grid-cols-3">
                        <div>
                            <label class="label-isian mb-1">
                                "Tahun anggaran " <span class="text-danger-300">"*"</span>
                            </label>
                            <select
                                class="isian w-full"
                                on:change=move |ev| {
                                    if let Ok(v) = event_target_value(&ev).parse() {
                                        set_tahun.set(v);
                                    }
                                }
                            >
                                <For
                                    each=move || years.get_value()
                                    key=|y| *y
                                    children=move |y| {
                                        view! {
                                            <option
                                                value=y.to_string()
                                                selected=move || tahun.get() == y
                                            >
                                                {y}
                                            </option>
                                        }
                                    }
                                />
                            </select>
                        </div>
                        <div>
                            <label class="label-isian mb-1">
                                "Tanggal mulai " <span class="text-danger-300">"*"</span>
                            </label>
                            <DateInput
                                required=true
                                aria_label="Tanggal mulai"
                                value=move || tgl_mulai.get()
                                on_change=move |v: String| set_tgl_mulai.set(v)
                            />
                        </div>
                        <div>
                            <label class="label-isian mb-1">
                                "Tanggal selesai " <span class="text-danger-300">"*"</span>
                            </label>
                            <DateInput
                                required=true
                                aria_label="Tanggal selesai"
                                value=move || tgl_selesai.get()
                                on_change=move |v: String| set_tgl_selesai.set(v)
                            />
                        </div>
                    </div>

                    // Pilihan Satker
                    <div>
                        <label class="label-isian mb-2">
                            "Satuan kerja yang boleh mengajukan " <span class="text-danger-300">"*"</span>
                        </label>
                        <div class="flex gap-6">
                            <label class="flex cursor-pointer items-center">
                                <input
                                    type="radio"
                                    name="pilihan_satker"
                                    class="h-4 w-4"
                                    checked=move || pilihan_satker.get() == PilihanSatker::Semua
                                    on:change=move |_| set_pilihan_satker.set(PilihanSatker::Semua)
                                />
                                <span class="ml-2 text-slate-300">"Semua satker"</span>
                            </label>
                            <label class="flex cursor-pointer items-center">
                                <input
                                    type="radio"
                                    name="pilihan_satker"
                                    class="h-4 w-4"
                                    checked=move || pilihan_satker.get() == PilihanSatker::Sebagian
                                    on:change=move |_| {
                                        set_pilihan_satker.set(PilihanSatker::Sebagian)
                                    }
                                />
                                <span class="ml-2 text-slate-300">"Sebagian satker"</span>
                            </label>
                        </div>
                        <p class="mt-2 text-xs text-slate-500">
                            "Pilih sebagian bila hanya satker tertentu yang boleh mengajukan pada periode ini"
                        </p>
                    </div>

                    // Info box for eligible BMN and satkers
                    <p class="pesan pesan-info">
                        "Setelah periode dibuat, tentukan barang yang boleh diajukan (menurut standar kodefikasi) dan, bila memilih \"Sebagian satker\", satuan kerja yang boleh mengajukan."
                    </p>

                    // Action buttons
                    <div class="flex justify-end gap-3 border-t border-garis pt-6">
                        <button
                            type="button"
                            on:click=move |_| on_cancel.run(())
                            class="tombol tombol-garis"
                        >
                            "Batal"
                        </button>
                        <button
                            type="submit"
                            class="tombol tombol-utama"
                            disabled=move || submitting.get() || !is_valid.get()
                        >
                            <Show when=move || submitting.get()>
                                <span class="inline-flex animate-spin">
                                    <AppIcon icon=CIRCLE_NOTCH />
                                </span>
                            </Show>
                            {move || {
                                if submitting.get() { "Menyimpan…" } else { "Simpan periode" }
                            }}
                        </button>
                    </div>
                </form>
            </Show>
        </div>
    }
}
