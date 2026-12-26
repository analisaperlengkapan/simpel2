//! Kebutuhan BMN Form Component
//!
//! Form for creating and editing BMN needs analysis requests.

use crate::api::{
    CreateKebutuhanBmnRequest, PilihanSatker, UpdateKebutuhanBmnRequest, create_kebutuhan_bmn,
    fetch_kebutuhan_bmn_detail, update_kebutuhan_bmn,
};
use crate::components::feature_access::use_features;
use crate::components::layout::{FormField, LoadingState, PageLayout, SectionCard};
use crate::routes;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_meta::Title;
use leptos_router::hooks::{use_navigate, use_params_map};
use lib_core::authz::Feature;
use lib_ui::components::DateInput;
use lib_ui::components::icon::AppIcon;
use lib_ui::hooks::{LatestOnly, use_form, use_toast::use_toast};
use phosphor_leptos::{ARROW_LEFT, CIRCLE_NOTCH};

#[derive(Clone, PartialEq, Default)]
pub enum FormMode {
    #[default]
    Create,
    Edit(String),
}

/// Form data for BMN needs analysis request.
#[derive(Clone)]
struct KebutuhanFormData {
    nama: String,
    deskripsi: Option<String>,
    tahun: i32,
    tgl_mulai: String,
    tgl_selesai: String,
    pilihan_satker: PilihanSatker,
    satker_ids: Vec<String>,
    version: i32,
}

impl Default for KebutuhanFormData {
    fn default() -> Self {
        Self {
            nama: String::new(),
            deskripsi: None,
            tahun: crate::tahun::tahun_berjalan(),
            tgl_mulai: String::new(),
            tgl_selesai: String::new(),
            pilihan_satker: PilihanSatker::Semua,
            satker_ids: vec![],
            version: 0,
        }
    }
}

/// `use_navigate` already applies the router base (`/perlengkapan/simpel`), so
/// these must stay router-relative. Passing a full `routes::path` constant would
/// prepend the base twice and land on a page that does not exist.
fn after_save_path(has_daftar: bool) -> &'static str {
    if has_daftar {
        "/kebutuhan-bmn/daftar"
    } else {
        "/dashboard"
    }
}

#[component]
pub fn KebutuhanBmnForm() -> impl IntoView {
    let params = use_params_map();
    let id = Memo::new(move |_| params.read().get("id"));

    let mode = Memo::new(move |_| match id.get() {
        Some(id_val) if !id_val.is_empty() && id_val != "baru" => FormMode::Edit(id_val),
        _ => FormMode::Create,
    });

    let form = use_form(KebutuhanFormData::default());
    let toast = use_toast();
    let navigate = use_navigate();
    let features = use_features();
    let (loading, set_loading) = signal(false);

    // Load existing data if editing. Pindah record (atau ke mode buat) selagi muatan
    // sebelumnya jalan tak boleh mengisi form dengan record lama — pengguna lalu
    // menyunting dan menyimpan record yang salah. Tiket diambil di awal, juga untuk
    // cabang non-edit. Lihat `lib_ui::hooks::use_latest`.
    let latest = LatestOnly::new();
    let _load_effect = Effect::new(move || {
        let ticket = latest.ticket();
        if let FormMode::Edit(edit_id) = mode.get() {
            set_loading.set(true);
            spawn_local(async move {
                let result = fetch_kebutuhan_bmn_detail(&edit_id).await;
                if !latest.is_current(ticket) {
                    return;
                }
                match result {
                    Ok(response) => {
                        let p = response.data.pengajuan;
                        let ids: Vec<String> = response
                            .data
                            .satkers
                            .iter()
                            .map(|s| s.satker_id.clone())
                            .collect();
                        // Use `load()` (not `set()`) so the form isn't
                        // marked dirty just from populating server data.
                        form.load(KebutuhanFormData {
                            nama: p.nama,
                            deskripsi: p.deskripsi,
                            tahun: p.tahun,
                            tgl_mulai: p.tgl_mulai,
                            tgl_selesai: p.tgl_selesai,
                            pilihan_satker: p.pilihan_satker,
                            satker_ids: ids,
                            version: p.version,
                        });
                    }
                    Err(e) => {
                        form.set_error(e.user_message());
                        toast.error(e.user_message());
                    }
                }
                set_loading.set(false);
            });
        }
    });

    // Form validation
    let is_valid = Memo::new(move |_| {
        let d = form.get();
        !d.nama.is_empty()
            && d.nama.len() >= 3
            && !d.tgl_mulai.is_empty()
            && !d.tgl_selesai.is_empty()
    });

    // Submit handler — wrapped in Callback so the surrounding PageLayout
    // children render closure (required to be `Fn`) can copy this handler
    // on each re-render without consuming it.
    let on_submit = Callback::new(move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();

        if !is_valid.get() {
            let msg = "Mohon lengkapi semua field yang wajib diisi";
            form.set_error(msg);
            toast.error(msg);
            return;
        }

        let data = form.begin_submit();
        let current_mode = mode.get();
        let navigate = navigate.clone();
        let after_save =
            after_save_path(features.get_untracked().contains(Feature::KebutuhanDaftar));

        spawn_local(async move {
            let result = match current_mode {
                FormMode::Create => {
                    let request = CreateKebutuhanBmnRequest {
                        nama: data.nama,
                        deskripsi: data.deskripsi,
                        tahun: data.tahun,
                        tgl_mulai: data.tgl_mulai,
                        tgl_selesai: data.tgl_selesai,
                        pilihan_satker: Some(match data.pilihan_satker {
                            PilihanSatker::Semua => "semua".to_string(),
                            PilihanSatker::Sebagian => "sebagian".to_string(),
                        }),
                        satker_ids: data.satker_ids,
                        asset_types: vec![],
                    };
                    create_kebutuhan_bmn(request).await
                }
                FormMode::Edit(edit_id) => {
                    let request = UpdateKebutuhanBmnRequest {
                        nama: Some(data.nama),
                        deskripsi: data.deskripsi,
                        tgl_mulai: Some(data.tgl_mulai),
                        tgl_selesai: Some(data.tgl_selesai),
                        pilihan_satker: Some(match data.pilihan_satker {
                            PilihanSatker::Semua => "semua".to_string(),
                            PilihanSatker::Sebagian => "sebagian".to_string(),
                        }),
                        version: data.version,
                    };
                    update_kebutuhan_bmn(&edit_id, request).await
                }
            };

            match result {
                Ok(_) => {
                    // Show toast immediately, but keep `submitting=true` during
                    // the navigation delay to prevent double-submission. Only
                    // call `finish_ok()` inside the timeout, right before we
                    // navigate away — matching the pattern in analisis_form.rs
                    // and penghapusan_form.rs.
                    //
                    // `navigate` was captured at component level (not inside
                    // spawn_local) to stay within the reactive scope.
                    toast.success("Data berhasil disimpan!");
                    gloo_timers::callback::Timeout::new(1500, move || {
                        form.finish_ok();
                        // Relative path supaya Leptos Router base tidak double-prefix.
                        navigate(after_save, Default::default());
                    })
                    .forget();
                }
                Err(e) => {
                    form.finish_err(e.user_message());
                    toast.error(e.user_message());
                }
            }
        });
    });

    let current_year = crate::tahun::tahun_berjalan();
    let years: Vec<i32> = (2020..=current_year + 2).rev().collect();
    let years = StoredValue::new(years);

    let page_title = match mode.get_untracked() {
        FormMode::Create => "Buat pengajuan kebutuhan BMN",
        FormMode::Edit(_) => "Edit pengajuan kebutuhan BMN",
    };

    view! {
        <Title text=format!("{} — SIMPEL", page_title) />
        <PageLayout
            title=page_title
            description="Periode, sasaran satker, dan jenis aset yang diminta"
            actions=Box::new(move || {
                view! {
                    <a
                        href=move || {
                            if features.get().contains(Feature::KebutuhanDaftar) {
                                routes::path::KEBUTUHAN_DAFTAR
                            } else {
                                routes::path::DASHBOARD
                            }
                        }
                        class="tombol tombol-garis tombol-kecil"
                    >
                        <AppIcon icon=ARROW_LEFT />
                        {move || {
                            if features.get().contains(Feature::KebutuhanDaftar) {
                                "Kembali ke daftar"
                            } else {
                                "Kembali ke Dasbor"
                            }
                        }}
                    </a>
                }
                    .into_any()
            })
        >

            // Loading state
            <Show when=move || loading.get()>
                <LoadingState message="Memuat data pengajuan…".to_string() />
            </Show>

            // Form
            <Show when=move || !loading.get()>
                <SectionCard title="Detail pengajuan">
                    <form on:submit=move |ev| on_submit.run(ev) class="flex flex-col gap-5">
                        // Nama pengajuan
                        <FormField label="Nama pengajuan" required=true full_width=true>
                            <input
                                type="text"
                                required
                                minlength="3"
                                maxlength="255"
                                class="isian w-full"
                                placeholder="Contoh: Pengajuan Kebutuhan BMN Tahun 2025"
                                on:input=move |ev| form.update(|f| f.nama = event_target_value(&ev))
                                prop:value=move || form.get().nama.clone()
                            />
                        </FormField>

                        // Deskripsi
                        <FormField label="Deskripsi" full_width=true>
                            <textarea
                                rows="3"
                                class="isian w-full min-h-[80px] resize-y"
                                placeholder="Deskripsi pengajuan (opsional)"
                                on:input=move |ev| {
                                    let v = event_target_value(&ev);
                                    form.update(|f| {
                                        f.deskripsi = if v.is_empty() { None } else { Some(v) };
                                    });
                                }
                                prop:value=move || form.get().deskripsi.clone().unwrap_or_default()
                            ></textarea>
                        </FormField>

                        // Tahun & Periode
                        <div class="grid grid-cols-1 gap-5 sm:grid-cols-3">
                            <FormField label="Tahun anggaran" required=true>
                                <select
                                    class="isian w-full"
                                    on:change=move |ev| {
                                        if let Ok(v) = event_target_value(&ev).parse() {
                                            form.update(|f| f.tahun = v);
                                        }
                                    }
                                >
                                    {move || {
                                        years
                                            .get_value()
                                            .into_iter()
                                            .map(|y| {
                                                view! {
                                                    <option
                                                        value=y.to_string()
                                                        selected=move || form.get().tahun == y
                                                    >
                                                        {y}
                                                    </option>
                                                }
                                            })
                                            .collect_view()
                                    }}
                                </select>
                            </FormField>
                            <FormField label="Tanggal mulai" required=true>
                                <DateInput
                                    required=true
                                    aria_label="Tanggal mulai"
                                    data_testid="kebutuhan-tgl-mulai"
                                    value=move || form.get().tgl_mulai.clone()
                                    on_change=move |v: String| form.update(|f| f.tgl_mulai = v)
                                />
                            </FormField>
                            <FormField label="Tanggal selesai" required=true>
                                <DateInput
                                    required=true
                                    aria_label="Tanggal selesai"
                                    data_testid="kebutuhan-tgl-selesai"
                                    value=move || form.get().tgl_selesai.clone()
                                    on_change=move |v: String| form.update(|f| f.tgl_selesai = v)
                                />
                            </FormField>
                        </div>

                        // Pilihan Satker
                        <FormField label="Pilihan satker" required=true full_width=true>
                            <div class="flex gap-6">
                                <label class="flex cursor-pointer items-center gap-2 text-sm text-slate-200">
                                    <input
                                        type="radio"
                                        name="pilihan_satker"
                                        class="h-4 w-4"
                                        checked=move || {
                                            form.get().pilihan_satker == PilihanSatker::Semua
                                        }
                                        on:change=move |_| {
                                            form.update(|f| f.pilihan_satker = PilihanSatker::Semua)
                                        }
                                    />
                                    "Semua satker"
                                </label>
                                <label class="flex cursor-pointer items-center gap-2 text-sm text-slate-200">
                                    <input
                                        type="radio"
                                        name="pilihan_satker"
                                        class="h-4 w-4"
                                        checked=move || {
                                            form.get().pilihan_satker == PilihanSatker::Sebagian
                                        }
                                        on:change=move |_| {
                                            form.update(|f| f.pilihan_satker = PilihanSatker::Sebagian)
                                        }
                                    />
                                    "Sebagian satker"
                                </label>
                            </div>
                        </FormField>

                        // Action buttons
                        <div class="flex justify-end gap-3 border-t border-garis pt-5">
                            <a
                                href=move || {
                                    if features.get().contains(Feature::KebutuhanDaftar) {
                                        routes::path::KEBUTUHAN_DAFTAR
                                    } else {
                                        routes::path::DASHBOARD
                                    }
                                }
                                class="tombol tombol-garis"
                            >
                                "Batal"
                            </a>
                            <button
                                type="submit"
                                class="tombol tombol-utama"
                                disabled=move || form.submitting.get() || !is_valid.get()
                            >
                                <Show when=move || form.submitting.get()>
                                    <span class="inline-flex animate-spin">
                                        <AppIcon icon=CIRCLE_NOTCH />
                                    </span>
                                </Show>
                                {move || {
                                    if form.submitting.get() { "Menyimpan…" } else { "Simpan" }
                                }}
                            </button>
                        </div>
                    </form>
                </SectionCard>
            </Show>
        </PageLayout>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_post_save_destination_is_router_relative() {
        assert_eq!(after_save_path(true), "/kebutuhan-bmn/daftar");
        assert_eq!(after_save_path(false), "/dashboard");
        assert!(!after_save_path(true).starts_with("/perlengkapan"));
        assert!(!after_save_path(false).starts_with("/perlengkapan"));
    }
}
