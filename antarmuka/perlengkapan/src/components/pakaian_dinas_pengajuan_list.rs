//! Pengajuan Pakaian Dinas List Component
//!
//! Displays uniform request periods + a working create form (#19). The create
//! form was previously broken against the backend contract; it now sends the
//! full `CreatePengajuanRequest` (periode, jenis, spesifikasi, scope) and
//! supports scope `semua` / `wilayah` (auto-resolves satkers per Kejati).

use crate::api::{
    AppError, CreatePengajuanPakaianDinasRequest, JenisPakaianDinas, PaginatedResponse,
    PengajuanPakaianDinas, SatkerPilihan, SpesifikasiPakaianDinas,
    UpdatePengajuanPakaianDinasRequest, WilayahKejati, create_pengajuan_pakaian_dinas,
    delete_pengajuan_pakaian_dinas, fetch_jenis_pakaian_dinas, fetch_pengajuan_pakaian_dinas,
    fetch_satker_pilihan, fetch_spesifikasi_pakaian, fetch_wilayah_kejati,
    update_pengajuan_pakaian_dinas,
};
use crate::components::layout::{
    ActionError, EmptyState, ErrorState, FormField, LoadingState, PageLayout, SectionCard,
};
use crate::components::pakaian_dinas_progres::progres_ringkas;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_fetch::QueryClient;
use lib_ui::components::DateInput;
use lib_ui::components::date_input::iso_to_dmy;
use lib_ui::components::icon::AppIcon;
use lib_ui::utils::formatters::format_iso_wib;
use phosphor_leptos::{
    BUILDING, CALENDAR_CHECK, CALENDAR_X, PENCIL_SIMPLE, PLUS, TRASH, WARNING_CIRCLE,
};

async fn query_pengajuan_pakaian_dinas_page(
    key: (i32, i32),
) -> Result<PaginatedResponse<PengajuanPakaianDinas>, AppError> {
    let (page, _trigger) = key;
    fetch_pengajuan_pakaian_dinas(page, 20, None).await
}

async fn query_jenis(_: ()) -> Vec<JenisPakaianDinas> {
    fetch_jenis_pakaian_dinas(1, 100)
        .await
        .map(|r| r.data)
        .unwrap_or_default()
}

async fn query_wilayah(_: ()) -> Vec<WilayahKejati> {
    fetch_wilayah_kejati().await.unwrap_or_default()
}

async fn query_satker(cari: String) -> Vec<SatkerPilihan> {
    fetch_satker_pilihan(cari).await.unwrap_or_default()
}

async fn query_spesifikasi(jenis_id: String) -> Vec<SpesifikasiPakaianDinas> {
    let jid = if jenis_id.is_empty() {
        None
    } else {
        Some(jenis_id)
    };
    fetch_spesifikasi_pakaian(1, 200, jid)
        .await
        .map(|r| r.data)
        .unwrap_or_default()
}

/// A campaign date as DD/MM/YYYY, or `-` when the campaign has none (or the server sent something
/// that is not a date: showing it raw would be wrong, hiding it would be a silent gap).
fn tampil_tanggal(iso: Option<&str>) -> String {
    match iso.map(iso_to_dmy) {
        Some(dmy) if !dmy.is_empty() => dmy,
        _ => "-".to_string(),
    }
}

#[component]
pub fn PakaianDinasPengajuanList() -> impl IntoView {
    let (page, set_page) = signal(1);
    let (show_form, set_show_form) = signal(false);
    let (form_nama, set_form_nama) = signal(String::new());
    let (form_tgl_mulai, set_form_tgl_mulai) = signal(String::new());
    let (form_tgl_selesai, set_form_tgl_selesai) = signal(String::new());
    let form_jenis_id = RwSignal::new(String::new());
    let form_spesifikasi_ids = RwSignal::new(Vec::<String>::new());
    let form_scope = RwSignal::new("semua".to_string());
    // Cakupan: satu atau lebih wilayah, atau satker tertentu; pusat boleh dikecualikan di semuanya.
    let form_wilayah_ids = RwSignal::new(Vec::<String>::new());
    let form_satker_ids = RwSignal::new(Vec::<String>::new());
    let form_cari_satker = RwSignal::new(String::new());
    let form_kecualikan_pusat = RwSignal::new(false);
    let form_angkatan = RwSignal::new(String::new());
    let (form_keterangan, set_form_keterangan) = signal(String::new());
    let (is_loading, set_is_loading) = signal(false);
    let (error_message, set_error_message) = signal(Option::<String>::None);
    let refresh_trigger = RwSignal::new(0);
    // Why a delete or an edit was refused; shown above the cards (see `ActionError`).
    let hapus_error = RwSignal::new(Option::<String>::None);
    // Creating, editing and deleting a campaign is the pusat validator's. The
    // server refuses everyone else, so offering the buttons only ever answered 403.
    let can_manage = crate::features::auth::AuthService::load_session()
        .map(|s| s.is_validator_pusat())
        .unwrap_or(false);

    let client: QueryClient = expect_context();
    let data_resource = client.local_resource(query_pengajuan_pakaian_dinas_page, move || {
        (page.get(), refresh_trigger.get())
    });
    let jenis_resource = client.local_resource(query_jenis, || ());
    let wilayah_resource = client.local_resource(query_wilayah, || ());
    let satker_resource = client.local_resource(query_satker, move || form_cari_satker.get());
    let spesifikasi_resource =
        client.local_resource(query_spesifikasi, move || form_jenis_id.get());

    let on_submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        set_error_message.set(None);

        let nama = form_nama.get();
        let tgl_mulai = form_tgl_mulai.get();
        let tgl_selesai = form_tgl_selesai.get();
        let spesifikasi_ids = form_spesifikasi_ids.get();
        let scope = form_scope.get();
        let wilayah_ids = form_wilayah_ids.get();
        let satker_ids = form_satker_ids.get();
        let kecualikan_pusat = form_kecualikan_pusat.get();
        let angkatan_teks = form_angkatan.get();
        let jenis_id = form_jenis_id.get();
        let keterangan = form_keterangan.get();

        // Client-side guards mirroring the backend contract.
        if tgl_mulai.is_empty() || tgl_selesai.is_empty() {
            set_error_message.set(Some(
                "Periode (tanggal mulai & selesai) wajib diisi".to_string(),
            ));
            return;
        }
        if spesifikasi_ids.is_empty() {
            set_error_message.set(Some("Pilih minimal satu spesifikasi pakaian".to_string()));
            return;
        }
        if scope == "wilayah" && wilayah_ids.is_empty() {
            set_error_message.set(Some(
                "Pilih minimal satu wilayah Kejaksaan Tinggi".to_string(),
            ));
            return;
        }
        if scope == "sebagian" && satker_ids.is_empty() {
            set_error_message.set(Some("Pilih minimal satu satuan kerja".to_string()));
            return;
        }

        let angkatan = match urai_angkatan(&angkatan_teks) {
            Ok(daftar) => daftar,
            Err(pesan) => {
                set_error_message.set(Some(pesan));
                return;
            }
        };

        let tahun = tgl_mulai.get(0..4).and_then(|y| y.parse::<i32>().ok());

        set_is_loading.set(true);
        spawn_local(async move {
            let request = CreatePengajuanPakaianDinasRequest {
                nama,
                deskripsi: if keterangan.is_empty() {
                    None
                } else {
                    Some(keterangan)
                },
                tgl_mulai: Some(tgl_mulai),
                tgl_selesai: Some(tgl_selesai),
                is_reguler: true,
                tahun,
                pilihan_satker: scope.clone(),
                dengan_unit_kerja: false,
                jenis_pakaian_dinas_id: if jenis_id.is_empty() {
                    None
                } else {
                    Some(jenis_id)
                },
                spesifikasi_ids,
                satker_ids: (scope == "sebagian").then_some(satker_ids),
                wilayah_id: None,
                angkatan,
                wilayah_ids: if scope == "wilayah" {
                    wilayah_ids
                } else {
                    Vec::new()
                },
                kecualikan_pusat,
            };

            match create_pengajuan_pakaian_dinas(request).await {
                Ok(_) => {
                    set_form_nama.set(String::new());
                    set_form_tgl_mulai.set(String::new());
                    set_form_tgl_selesai.set(String::new());
                    form_jenis_id.set(String::new());
                    form_spesifikasi_ids.set(Vec::new());
                    form_scope.set("semua".to_string());
                    form_wilayah_ids.set(Vec::new());
                    form_satker_ids.set(Vec::new());
                    form_cari_satker.set(String::new());
                    form_kecualikan_pusat.set(false);
                    form_angkatan.set(String::new());
                    set_form_keterangan.set(String::new());
                    set_show_form.set(false);
                    refresh_trigger.update(|v| *v += 1);
                }
                Err(e) => set_error_message.set(Some(e.user_message())),
            }
            set_is_loading.set(false);
        });
    };

    let input_class = "focus-ring w-full rounded-lg border border-tinta/10 bg-tinta/[0.04] px-3.5 py-2.5 text-sm text-slate-100 placeholder-slate-500";

    view! {
        <PageLayout
            title="Pengajuan Pakaian Dinas"
            icon="fas fa-calendar-alt"
            description="Kelola periode pengajuan pakaian dinas per tahun"
        >
            <Show when=move || can_manage>
                <div class="mb-4 flex justify-end">
                    <button
                        class="inline-flex items-center gap-2 rounded-lg bg-gold-gradient px-4 py-2.5 text-sm font-bold text-navy-950 shadow-sm transition hover:opacity-90"
                        on:click=move |_| set_show_form.update(|v| *v = !*v)
                    >
                        <span class="text-xs">
                            <AppIcon icon=PLUS />
                        </span>
                        "Buat Pengajuan"
                    </button>
                </div>
            </Show>

            <Show when=move || show_form.get() && can_manage>
                <SectionCard title="Buat Periode Pengajuan Baru">
                    <Show when=move || error_message.get().is_some()>
                        <div class="mb-4 flex items-center gap-2 rounded-xl border border-danger-500/30 bg-danger-500/[0.08] px-4 py-3 text-sm text-danger-300">
                            <AppIcon icon=WARNING_CIRCLE />
                            {move || error_message.get()}
                        </div>
                    </Show>

                    <form on:submit=on_submit>
                        <div class="grid grid-cols-1 gap-5 sm:grid-cols-2">
                            <FormField label="Nama Pengajuan">
                                <input
                                    type="text"
                                    class=input_class
                                    placeholder="Contoh: Pengajuan PDH Tahun 2027"
                                    prop:value=move || form_nama.get()
                                    on:input=move |ev| set_form_nama.set(event_target_value(&ev))
                                    required=true
                                />
                            </FormField>
                            <FormField label="Jenis Pakaian">
                                <select
                                    class=input_class
                                    prop:value=move || form_jenis_id.get()
                                    on:change=move |ev| {
                                        form_jenis_id.set(event_target_value(&ev));
                                        form_spesifikasi_ids.set(Vec::new());
                                    }
                                >
                                    <option value="">"— Semua / Pilih jenis —"</option>
                                    {move || {
                                        jenis_resource
                                            .get()
                                            .unwrap_or_default()
                                            .into_iter()
                                            .map(|j| {
                                                view! {
                                                    <option value=j.id.clone()>{j.nama.clone()}</option>
                                                }
                                            })
                                            .collect_view()
                                    }}
                                </select>
                            </FormField>
                            <FormField label="Tanggal Mulai">
                                <DateInput
                                    value=move || form_tgl_mulai.get()
                                    on_change=move |v: String| set_form_tgl_mulai.set(v)
                                    aria_label="Tanggal Mulai"
                                    data_testid="pengajuan-tgl-mulai"
                                    required=true
                                />
                            </FormField>
                            <FormField label="Tanggal Selesai">
                                <DateInput
                                    value=move || form_tgl_selesai.get()
                                    on_change=move |v: String| set_form_tgl_selesai.set(v)
                                    aria_label="Tanggal Selesai"
                                    data_testid="pengajuan-tgl-selesai"
                                    required=true
                                />
                            </FormField>
                        </div>

                        // Spesifikasi multi-select
                        <div class="mt-5">
                            <FormField
                                label="Spesifikasi Pakaian (pilih satu atau lebih)"
                                full_width=true
                            >
                                <div class="flex flex-wrap gap-2">
                                    {move || {
                                        let specs = spesifikasi_resource.get().unwrap_or_default();
                                        // With no jenis chosen the list mixes every jenis, and names repeat
                                        // across them ("Celana" and "Sepatu" belong to both PDH and PDL;
                                        // staging showed "Kemeja PDH" four times). Without the jenis beside
                                        // each one there is no telling which one is being ticked.
                                        let campur = form_jenis_id.get().is_empty();
                                        if specs.is_empty() {
                                            view! {
                                                <span class="text-xs text-slate-500">
                                                    "Tidak ada spesifikasi untuk jenis ini."
                                                </span>
                                            }
                                                .into_any()
                                        } else {
                                            specs
                                                .into_iter()
                                                .map(|s| {
                                                    let sid = s.id.clone();
                                                    let sid_check = sid.clone();
                                                    let checked = move || {
                                                        form_spesifikasi_ids.get().contains(&sid_check)
                                                    };
                                                    view! {
                                                        <label class="inline-flex cursor-pointer items-center gap-2 rounded-lg border border-tinta/10 bg-tinta/[0.03] px-3 py-1.5 text-sm text-slate-200">
                                                            <input
                                                                type="checkbox"
                                                                class="h-4 w-4"
                                                                prop:checked=checked
                                                                on:change={
                                                                    let sid = sid.clone();
                                                                    move |_| {
                                                                        form_spesifikasi_ids
                                                                            .update(|v| {
                                                                                if let Some(pos) = v.iter().position(|x| x == &sid) {
                                                                                    v.remove(pos);
                                                                                } else {
                                                                                    v.push(sid.clone());
                                                                                }
                                                                            })
                                                                    }
                                                                }
                                                            />
                                                            {s.nama.clone()}
                                                            {campur
                                                                .then(|| s.jenis_pakaian_nama.clone())
                                                                .flatten()
                                                                .map(|j| {
                                                                    view! {
                                                                        <span class="text-xs text-slate-500">
                                                                            {format!("· {j}")}
                                                                        </span>
                                                                    }
                                                                })}
                                                        </label>
                                                    }
                                                })
                                                .collect_view()
                                                .into_any()
                                        }
                                    }}
                                </div>
                            </FormField>
                        </div>

                        // Lingkup: semua satker, satu atau lebih wilayah, atau satker tertentu.
                        <div class="mt-5">
                            <FormField label="Lingkup Satker" full_width=true>
                                <div class="flex flex-wrap gap-6">
                                    <label class="flex cursor-pointer items-center gap-2 text-sm text-slate-200">
                                        <input
                                            type="radio"
                                            name="scope_satker"
                                            data-testid="lingkup-semua"
                                            class="h-4 w-4"
                                            prop:checked=move || form_scope.get() == "semua"
                                            on:change=move |_| form_scope.set("semua".to_string())
                                        />
                                        "Semua Satker"
                                    </label>
                                    <label class="flex cursor-pointer items-center gap-2 text-sm text-slate-200">
                                        <input
                                            type="radio"
                                            name="scope_satker"
                                            data-testid="lingkup-wilayah"
                                            class="h-4 w-4"
                                            prop:checked=move || form_scope.get() == "wilayah"
                                            on:change=move |_| {
                                                form_scope.set("wilayah".to_string());
                                                // Kotak pengecualian tak berlaku di mode ini (disembunyikan): nilai
                                                // lama tak boleh tinggal diam-diam dan membuang "KEJAKSAAN AGUNG".
                                                form_kecualikan_pusat.set(false);
                                            }
                                        />
                                        "Per Wilayah Hukum (Kejaksaan Agung dan/atau satu atau lebih Kejati)"
                                    </label>
                                    <label class="flex cursor-pointer items-center gap-2 text-sm text-slate-200">
                                        <input
                                            type="radio"
                                            name="scope_satker"
                                            data-testid="lingkup-sebagian"
                                            class="h-4 w-4"
                                            prop:checked=move || form_scope.get() == "sebagian"
                                            on:change=move |_| form_scope.set("sebagian".to_string())
                                        />
                                        "Satuan Kerja Tertentu"
                                    </label>
                                </div>
                                <Show when=move || form_scope.get() != "wilayah">
                                <label class="mt-3 flex cursor-pointer items-start gap-2 text-sm text-slate-200">
                                    <input
                                        type="checkbox"
                                        data-testid="kecualikan-pusat"
                                        class="mt-0.5 h-4 w-4"
                                        prop:checked=move || form_kecualikan_pusat.get()
                                        on:change=move |ev| {
                                            form_kecualikan_pusat.set(event_target_checked(&ev))
                                        }
                                    />
                                    <span>
                                        "Kecualikan Kejaksaan Agung dan unit pusat "
                                        <span class="text-slate-400">
                                            "(satker di luar semua Kejaksaan Tinggi, wilayah 0199): hanya satker daerah yang ikut."
                                        </span>
                                    </span>
                                </label>
                                </Show>
                            </FormField>
                        </div>

                        <Show when=move || form_scope.get() == "wilayah">
                            <div class="mt-3">
                                <FormField label="Wilayah Kejaksaan Tinggi (pilih satu atau lebih)" full_width=true>
                                    <div
                                        data-testid="pilih-wilayah"
                                        class="grid max-h-56 grid-cols-1 gap-1 overflow-y-auto rounded-lg border border-tinta/10 p-3 sm:grid-cols-2"
                                    >
                                        {move || {
                                            wilayah_resource
                                                .get()
                                                .unwrap_or_default()
                                                .into_iter()
                                                .map(|w| {
                                                    let kode = w.kode.clone();
                                                    let kode_cek = w.kode.clone();
                                                    view! {
                                                        <label class="flex cursor-pointer items-center gap-2 text-sm text-slate-200">
                                                            <input
                                                                type="checkbox"
                                                                class="h-4 w-4"
                                                                prop:checked=move || {
                                                                    form_wilayah_ids.get().contains(&kode_cek)
                                                                }
                                                                on:change=move |ev| {
                                                                    let nyala = event_target_checked(&ev);
                                                                    form_wilayah_ids
                                                                        .update(|d| {
                                                                            d.retain(|x| x != &kode);
                                                                            if nyala {
                                                                                d.push(kode.clone());
                                                                            }
                                                                        });
                                                                }
                                                            />
                                                            {w.nama.clone()}
                                                        </label>
                                                    }
                                                })
                                                .collect_view()
                                        }}
                                    </div>
                                    <p class="mt-1 text-xs text-slate-400">
                                        {move || format!("{} wilayah dipilih", form_wilayah_ids.get().len())}
                                    </p>
                                </FormField>
                            </div>
                        </Show>

                        <Show when=move || form_scope.get() == "sebagian">
                            <div class="mt-3">
                                <FormField label="Satuan Kerja (cari dan centang)" full_width=true>
                                    <input
                                        type="search"
                                        data-testid="cari-satker"
                                        class=input_class
                                        placeholder="Cari nama atau kode satker"
                                        prop:value=move || form_cari_satker.get()
                                        on:input=move |ev| form_cari_satker.set(event_target_value(&ev))
                                        // Enter di kolom pencarian mengaktifkan tombol Simpan bawaan formulir dan
                                        // membuat kampanye hanya dengan satker yang sudah dicentang. Pencarian sudah
                                        // reaktif; menyimpan tetap lewat tombol Simpan. (Enter saat menyusun
                                        // karakter dengan IME hanya mengonfirmasi komposisi.)
                                        on:keydown=move |ev| {
                                            if ev.key() == "Enter" && !ev.is_composing() {
                                                ev.prevent_default();
                                            }
                                        }
                                    />
                                    <div
                                        data-testid="pilih-satker"
                                        class="mt-2 max-h-56 space-y-1 overflow-y-auto rounded-lg border border-tinta/10 p-3"
                                    >
                                        {move || {
                                            satker_resource
                                                .get()
                                                .unwrap_or_default()
                                                .into_iter()
                                                .map(|sk| {
                                                    let kode = sk.kode.clone();
                                                    let kode_cek = sk.kode.clone();
                                                    let pusat = sk.pusat;
                                                    // Satu jenis kode untuk semua satker: Kemenkeu 6 digit; kode
                                                    // MySIMKARI hanya bila satkernya belum punya.
                                                    let tampil = sk
                                                        .kode_kemenkeu
                                                        .clone()
                                                        .unwrap_or_else(|| sk.kode.clone());
                                                    view! {
                                                        <label class="flex cursor-pointer items-center gap-2 text-sm text-slate-200">
                                                            <input
                                                                type="checkbox"
                                                                class="h-4 w-4"
                                                                prop:checked=move || {
                                                                    form_satker_ids.get().contains(&kode_cek)
                                                                }
                                                                on:change=move |ev| {
                                                                    let nyala = event_target_checked(&ev);
                                                                    form_satker_ids
                                                                        .update(|d| {
                                                                            d.retain(|x| x != &kode);
                                                                            if nyala {
                                                                                d.push(kode.clone());
                                                                            }
                                                                        });
                                                                }
                                                            />
                                                            <span>{format!("{} · {}", tampil, sk.nama)}</span>
                                                            {pusat
                                                                .then(|| {
                                                                    view! {
                                                                        <span class="rounded bg-gold-400/15 px-1.5 text-xs text-gold-400">
                                                                            "pusat"
                                                                        </span>
                                                                    }
                                                                })}
                                                        </label>
                                                    }
                                                })
                                                .collect_view()
                                        }}
                                    </div>
                                    <p class="mt-1 text-xs text-slate-400">
                                        {move || {
                                            format!(
                                                "{} satker dipilih (pilihan tetap tersimpan saat pencarian diganti; daftar menampilkan paling banyak 100)",
                                                form_satker_ids.get().len(),
                                            )
                                        }}
                                    </p>
                                </FormField>
                            </div>
                        </Show>

                        <div class="mt-5">
                            <FormField label="Angkatan (opsional)" full_width=true>
                                <input
                                    type="text"
                                    data-testid="pengajuan-angkatan"
                                    class=input_class
                                    placeholder="Mis. 202505 (boleh lebih dari satu, pisahkan dengan koma)"
                                    prop:value=move || form_angkatan.get()
                                    on:input=move |ev| form_angkatan.set(event_target_value(&ev))
                                />
                                <p class="mt-1 text-xs text-slate-400">
                                    "Hanya pegawai yang NIP-nya memuat angkatan ini pada digit ke-9 sampai ke-14 (tahun dan bulan TMT CPNS) yang wajib mengisi. Kosongkan untuk semua pegawai."
                                </p>
                            </FormField>
                        </div>

                        <div class="mt-5">
                            <FormField label="Keterangan" full_width=true>
                                <textarea
                                    class=format!("min-h-[80px] resize-y {}", input_class)
                                    placeholder="Keterangan tambahan (opsional)"
                                    prop:value=move || form_keterangan.get()
                                    on:input=move |ev| {
                                        set_form_keterangan.set(event_target_value(&ev))
                                    }
                                ></textarea>
                            </FormField>
                        </div>

                        <div class="mt-5 flex gap-3 border-t border-tinta/[0.04] pt-4">
                            <button
                                type="submit"
                                class="inline-flex items-center gap-2 rounded-lg bg-gold-gradient px-5 py-2.5 text-sm font-bold text-navy-950 shadow-sm transition hover:opacity-90 disabled:opacity-50"
                                prop:disabled=move || is_loading.get()
                            >
                                {move || if is_loading.get() { "Menyimpan..." } else { "Simpan" }}
                            </button>
                            <button
                                type="button"
                                class="rounded-lg border border-tinta/10 bg-tinta/[0.04] px-5 py-2.5 text-sm text-slate-300 transition hover:bg-tinta/[0.08]"
                                on:click=move |_| set_show_form.set(false)
                            >
                                "Batal"
                            </button>
                        </div>
                    </form>
                </SectionCard>
            </Show>

            <ActionError message=hapus_error />

            <Suspense fallback=move || {
                view! { <LoadingState /> }
            }>
                {move || match data_resource.get() {
                    None => view! { <LoadingState /> }.into_any(),
                    Some(Err(e)) => view! { <ErrorState error=e /> }.into_any(),
                    Some(Ok(response)) => {
                        if response.data.is_empty() {
                            view! {
                                <EmptyState
                                    icon="fas fa-calendar-alt"
                                    title="Belum Ada Pengajuan"
                                    description="Klik tombol \"Buat Pengajuan\" untuk membuat periode baru."
                                />
                            }
                                .into_any()
                        } else {
                            render_pengajuan_cards(
                                response.data,
                                response.total,
                                response.total_pages,
                                KartuCtx {
                                    page,
                                    set_page,
                                    refresh_trigger,
                                    hapus_error,
                                    can_manage,
                                },
                            )
                        }
                    }
                }}
            </Suspense>
        </PageLayout>
    }
}

/// Status badge for pengajuan items.
fn status_badge(status: String, is_open: bool, periode: String) -> impl IntoView {
    let (class, text) = if is_open {
        (
            "bg-success-500/15 text-success-300 ring-success-500/25",
            "Dibuka".to_string(),
        )
    } else if periode == "belum_dibuka" {
        (
            "bg-info-500/15 text-info-300 ring-info-500/25",
            "Belum dibuka".to_string(),
        )
    } else if status == "Selesai" {
        (
            "bg-info-500/15 text-info-300 ring-info-500/25",
            "Selesai".to_string(),
        )
    } else {
        // Outside its dates. This used to print the workflow step's own label
        // ("Input"), which says nothing about whether the campaign takes entries.
        (
            "bg-slate-500/15 text-slate-300 ring-slate-500/25",
            "Ditutup".to_string(),
        )
    };
    view! {
        <span class=format!(
            "inline-flex items-center rounded-full px-2 py-0.5 text-xs font-medium ring-1 {}",
            class,
        )>{text}</span>
    }
}

/// Renders the card grid for pengajuan items.
/// What the card grid needs from its page: the paging and refresh signals, where
/// a refused action is reported, and whether this user may change campaigns.
#[derive(Clone, Copy)]
struct KartuCtx {
    page: ReadSignal<i32>,
    set_page: WriteSignal<i32>,
    refresh_trigger: RwSignal<i32>,
    hapus_error: RwSignal<Option<String>>,
    can_manage: bool,
}

fn render_pengajuan_cards(
    data: Vec<PengajuanPakaianDinas>,
    total: i64,
    total_pages: i32,
    ctx: KartuCtx,
) -> AnyView {
    let KartuCtx {
        page,
        set_page,
        refresh_trigger,
        hapus_error,
        can_manage,
    } = ctx;
    let on_delete = move |id: String| {
        let confirmed = web_sys::window()
            .and_then(|w| {
                w.confirm_with_message("Yakin ingin menghapus periode pengajuan ini?")
                    .ok()
            })
            .unwrap_or(false);

        if confirmed {
            spawn_local(async move {
                match delete_pengajuan_pakaian_dinas(id).await {
                    Ok(_) => {
                        hapus_error.set(None);
                        refresh_trigger.update(|v| *v += 1);
                    }
                    Err(e) => hapus_error.set(Some(e.user_message())),
                }
            });
        }
    };
    view! {
        <div class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
            <For
                each=move || data.clone()
                key=|item| item.id.clone()
                children=move |item: PengajuanPakaianDinas| {
                    let item_id = item.id.clone();
                    let item_id_for_delete = item_id.clone();
                    // The inline editor: dates are enforced, so this is how a
                    // closed campaign is extended (and a typo is mended).
                    let editing = RwSignal::new(false);
                    let e_nama = RwSignal::new(item.nama.clone());
                    let e_mulai = RwSignal::new(item.tgl_mulai.clone().unwrap_or_default());
                    let e_selesai = RwSignal::new(item.tgl_selesai.clone().unwrap_or_default());
                    let e_ket = RwSignal::new(item.deskripsi.clone().unwrap_or_default());
                    let e_saving = RwSignal::new(false);
                    // Held in a signal, which is `Copy`: the buttons below sit in
                    // `<Show>`, whose body runs again on every toggle and so cannot
                    // move a `String` out of its environment.
                    let id_edit = RwSignal::new(item_id.clone());
                    let id_del = RwSignal::new(item_id_for_delete.clone());
                    let on_simpan = move |_| {
                        let request = UpdatePengajuanPakaianDinasRequest {
                            nama: Some(e_nama.get()),
                            deskripsi: Some(e_ket.get()),
                            tgl_mulai: Some(e_mulai.get()),
                            tgl_selesai: Some(e_selesai.get()),
                        };
                        let id = id_edit.get_untracked();
                        e_saving.set(true);
                        spawn_local(async move {
                            match update_pengajuan_pakaian_dinas(id, request).await {
                                Ok(_) => {
                                    hapus_error.set(None);
                                    editing.set(false);
                                    refresh_trigger.update(|v| *v += 1);
                                }
                                Err(e) => hapus_error.set(Some(e.user_message())),
                            }
                            e_saving.set(false);
                        });
                    };
                    let status_str = item.aktivitas_label.clone().unwrap_or_default();
                    let is_open = item.is_open;
                    let periode = item.periode.clone();
                    let keterangan = item.deskripsi.clone();
                    let has_keterangan = keterangan.is_some();
                    // How far the campaign has got, in what this user may see.
                    let progres_blok = item.progres.as_ref().map(progres_ringkas);
                    let snapshot_line = item
                        .roster_snapshot_at
                        .clone()
                        .map(|iso| format!("Data pegawai per {}", format_iso_wib(&iso)));
                    let has_snapshot = snapshot_line.is_some();
                    let lingkup_line = lingkup_label(
                        &item.pilihan_satker,
                        &item.wilayah_ids,
                        item.kecualikan_pusat,
                    );
                    let angkatan_line = (!item.angkatan.is_empty())
                        .then(|| format!("Khusus angkatan {}", item.angkatan.join(", ")));
                    view! {
                        <div class="rounded-2xl border border-tinta/[0.06] bg-surface-panel p-5 transition hover:border-tinta/10">
                            <div class="flex items-start justify-between mb-3">
                                <div>
                                    <h3 class="text-sm font-semibold text-slate-100">
                                        {item.nama}
                                    </h3>
                                    <p class="text-xs text-slate-400">
                                        "Tahun: " {item.tahun.to_string()}
                                    </p>
                                    <p
                                        data-testid="pengajuan-lingkup"
                                        class="mt-0.5 text-xs text-slate-400"
                                    >
                                        {lingkup_line}
                                    </p>
                                    {angkatan_line
                                        .map(|teks| {
                                            view! {
                                                <p
                                                    data-testid="pengajuan-angkatan-label"
                                                    class="mt-0.5 text-xs font-medium text-gold-400"
                                                >
                                                    {teks}
                                                </p>
                                            }
                                        })}
                                </div>
                                {status_badge(status_str, is_open, periode)}
                            </div>

                            <div class="space-y-1 text-xs text-slate-400">
                                <p>
                                    <span class="mr-1.5 text-success-400 w-3.5">
                                        <AppIcon icon=CALENDAR_CHECK />
                                    </span>
                                    "Buka: "
                                    {tampil_tanggal(item.tgl_mulai.as_deref())}
                                </p>
                                <p>
                                    <span class="mr-1.5 text-danger-400 w-3.5">
                                        <AppIcon icon=CALENDAR_X />
                                    </span>
                                    "Tutup: "
                                    {tampil_tanggal(item.tgl_selesai.as_deref())}
                                </p>
                            </div>

                            {progres_blok}

                            <Show when=move || has_keterangan>
                                <p class="mt-2 text-xs italic text-slate-500">
                                    {keterangan.clone()}
                                </p>
                            </Show>

                            <Show when=move || has_snapshot>
                                <p
                                    data-testid="kampanye-snapshot-info"
                                    class="mt-2 text-xs text-info-300"
                                >
                                    {snapshot_line.clone()}
                                </p>
                            </Show>

                            <Show when=move || editing.get()>
                                <div class="mt-3 grid gap-2 rounded-lg border border-tinta/10 bg-tinta/[0.03] p-3 text-xs">
                                    <input
                                        data-testid="ubah-nama"
                                        aria-label="Nama kegiatan"
                                        class="focus-ring w-full rounded-lg border border-tinta/10 bg-tinta/[0.04] px-2.5 py-1.5 text-slate-100"
                                        prop:value=move || e_nama.get()
                                        on:input=move |ev| e_nama.set(event_target_value(&ev))
                                    />
                                    <div class="grid grid-cols-2 gap-2">
                                        <DateInput
                                            data_testid="ubah-mulai"
                                            aria_label="Tanggal mulai"
                                            value=move || e_mulai.get()
                                            on_change=move |v: String| e_mulai.set(v)
                                        />
                                        <DateInput
                                            data_testid="ubah-selesai"
                                            aria_label="Tanggal selesai"
                                            value=move || e_selesai.get()
                                            on_change=move |v: String| e_selesai.set(v)
                                        />
                                    </div>
                                    <input
                                        data-testid="ubah-keterangan"
                                        aria-label="Keterangan"
                                        placeholder="Keterangan"
                                        class="focus-ring w-full rounded-lg border border-tinta/10 bg-tinta/[0.04] px-2.5 py-1.5 text-slate-100"
                                        prop:value=move || e_ket.get()
                                        on:input=move |ev| e_ket.set(event_target_value(&ev))
                                    />
                                    <div class="flex gap-2">
                                        <button
                                            type="button"
                                            data-testid="simpan-ubah"
                                            class="rounded-lg bg-gold-gradient px-3 py-1.5 font-bold text-navy-950 disabled:opacity-50"
                                            prop:disabled=move || e_saving.get()
                                            on:click=on_simpan
                                        >
                                            "Simpan"
                                        </button>
                                        <button
                                            type="button"
                                            class="rounded-lg border border-tinta/10 px-3 py-1.5 text-slate-300"
                                            on:click=move |_| editing.set(false)
                                        >
                                            "Batal"
                                        </button>
                                    </div>
                                </div>
                            </Show>

                            <div class="mt-4 flex gap-2 border-t border-tinta/[0.04] pt-3">
                                <a
                                    href=crate::routes::url::pakaian_satker_list(&item_id)
                                    class="flex-1 inline-flex items-center justify-center gap-1.5 rounded-lg border border-info-500/30 bg-info-500/10 px-3 py-1.5 text-xs font-medium text-info-300 transition hover:bg-info-500/20"
                                >
                                    <span class="text-2xs">
                                        <AppIcon icon=BUILDING />
                                    </span>
                                    "Satker"
                                </a>
                                <Show when=move || can_manage>
                                    <button
                                        data-testid="ubah-kegiatan"
                                        aria-label="Ubah kegiatan"
                                        title="Ubah nama, tanggal, keterangan"
                                        class="inline-flex items-center justify-center rounded-lg border border-tinta/10 bg-tinta/[0.04] px-3 py-1.5 text-xs text-slate-200 transition hover:bg-tinta/[0.08]"
                                        on:click=move |_| editing.update(|v| *v = !*v)
                                    >
                                        <span class="text-2xs">
                                            <AppIcon icon=PENCIL_SIMPLE />
                                        </span>
                                    </button>
                                    <button
                                        aria-label="Hapus kegiatan"
                                        class="inline-flex items-center justify-center rounded-lg border border-danger-500/30 bg-danger-500/10 px-3 py-1.5 text-xs text-danger-300 transition hover:bg-danger-500/20"
                                        on:click=move |_| on_delete(id_del.get_untracked())
                                    >
                                        <span class="text-2xs">
                                            <AppIcon icon=TRASH />
                                        </span>
                                    </button>
                                </Show>
                            </div>
                        </div>
                    }
                }
            />
        </div>

        // Pagination
        <div class="mt-4 flex items-center justify-between border-t border-tinta/[0.04] pt-4">
            <p class="text-xs text-slate-400">
                "Total: " <span class="font-medium text-slate-200">{total}</span> " pengajuan"
            </p>
            <div class="flex gap-2">
                <button
                    class="rounded-lg border border-tinta/10 bg-tinta/[0.04] px-3 py-1.5 text-xs text-slate-300 transition hover:bg-tinta/[0.08] disabled:opacity-40"
                    prop:disabled=move || page.get() <= 1
                    on:click=move |_| set_page.update(|p| *p -= 1)
                >
                    "Sebelumnya"
                </button>
                <button
                    class="rounded-lg border border-tinta/10 bg-tinta/[0.04] px-3 py-1.5 text-xs text-slate-300 transition hover:bg-tinta/[0.08] disabled:opacity-40"
                    prop:disabled=move || { page.get() >= total_pages }
                    on:click=move |_| set_page.update(|p| *p += 1)
                >
                    "Selanjutnya"
                </button>
            </div>
        </div>
    }.into_any()
}

/// Teks lingkup kampanye untuk kartu: siapa yang disasar.
fn lingkup_label(pilihan: &str, wilayah_ids: &[String], kecualikan_pusat: bool) -> String {
    let dasar = match pilihan {
        "wilayah" if wilayah_ids.len() == 1 => "Satu wilayah hukum".to_string(),
        "wilayah" => format!("{} wilayah hukum", wilayah_ids.len()),
        "sebagian" => "Satuan kerja tertentu".to_string(),
        _ => "Semua satker".to_string(),
    };
    if kecualikan_pusat {
        format!("{dasar}, tanpa Kejaksaan Agung dan unit pusat")
    } else {
        dasar
    }
}

/// Angkatan dari isian: nilai dipisah koma atau spasi, masing-masing `YYYYMM` (NIP digit 9-14,
/// bulan 01-12). Kosong = tanpa penyaringan. Cermin aturan server (`normalkan_angkatan`), supaya
/// salah ketik terlihat di form, bukan sebagai penolakan sesudah dikirim.
fn urai_angkatan(isian: &str) -> Result<Vec<String>, String> {
    let mut hasil: Vec<String> = Vec::new();
    for a in isian
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|a| !a.is_empty())
    {
        let sah = a.len() == 6
            && a.bytes().all(|b| b.is_ascii_digit())
            && (1..=12).contains(&a[4..6].parse::<u32>().unwrap_or(0))
            && a[..4]
                .parse::<u32>()
                .is_ok_and(|t| (1900..=2100).contains(&t));
        if !sah {
            return Err(format!(
                "Angkatan \"{a}\" tidak sah: tulis tahun dan bulan dalam enam digit, mis. 202505."
            ));
        }
        if !hasil.iter().any(|x| x == a) {
            hasil.push(a.to_string());
        }
    }
    hasil.sort();
    Ok(hasil)
}

#[cfg(test)]
mod angkatan_tests {
    use super::urai_angkatan;

    #[test]
    fn values_may_be_separated_by_commas_or_spaces_and_are_deduplicated() {
        assert_eq!(urai_angkatan("202505").unwrap(), ["202505"]);
        assert_eq!(
            urai_angkatan("202505, 202412  202505;202501").unwrap(),
            ["202412", "202501", "202505"]
        );
        assert!(urai_angkatan("").unwrap().is_empty());
        assert!(urai_angkatan("  , ").unwrap().is_empty());
    }

    #[test]
    fn a_typo_is_refused_in_the_form() {
        for buruk in ["20255", "2025-05", "202513", "202500", "abc", "202505x"] {
            assert!(urai_angkatan(buruk).is_err(), "{buruk}");
        }
        assert!(urai_angkatan("202505, 202513").is_err());
    }
}

#[cfg(test)]
mod lingkup_tests {
    use super::lingkup_label;

    #[test]
    fn the_label_says_who_is_targeted_and_whether_pusat_is_left_out() {
        let dua = vec!["02".to_string(), "10".to_string()];
        assert_eq!(lingkup_label("semua", &[], false), "Semua satker");
        assert_eq!(lingkup_label("all", &[], false), "Semua satker");
        assert_eq!(
            lingkup_label("wilayah", &dua[..1], false),
            "Satu wilayah hukum"
        );
        assert_eq!(lingkup_label("wilayah", &dua, false), "2 wilayah hukum");
        assert_eq!(
            lingkup_label("sebagian", &[], false),
            "Satuan kerja tertentu"
        );
        assert_eq!(
            lingkup_label("semua", &[], true),
            "Semua satker, tanpa Kejaksaan Agung dan unit pusat"
        );
    }
}
