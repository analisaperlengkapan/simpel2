//! Spesifikasi & subspesifikasi for one jenis pakaian dinas.
//!
//! This page used to only LIST. That was a dead end, and a measurable one: a
//! campaign cannot be created without at least one spesifikasi
//! (`pakaian_dinas_pengajuan_list.rs` refuses an empty selection), and nothing
//! anywhere in the frontend could create one — the backend's `POST/PUT/DELETE
//! /pakaian-dinas/spesifikasi` and `/subspesifikasi` had zero callers. Staging
//! showed the consequence: 8 jenis, 0 spesifikasi, 0 subspesifikasi, so the
//! whole pakaian dinas workflow could not be started by anyone.
//!
//! Both levels are admin-only on the server (`require_admin`), so the controls
//! are hidden from everyone else rather than offered and then refused.

use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_fetch::QueryClient;
use leptos_router::hooks::use_params_map;

use crate::api::PaginatedResponse;
use crate::api::pakaian_dinas::{
    CreateSpesifikasiRequest, CreateSubSpesifikasiRequest, SpesifikasiPakaianDinas,
    SubSpesifikasiPakaianDinas, catat_ekspor_spesifikasi, create_spesifikasi_pakaian,
    create_subspesifikasi, delete_spesifikasi_pakaian, delete_subspesifikasi,
    fetch_spesifikasi_pakaian, fetch_subspesifikasi,
};
use crate::components::layout::{
    EmptyState, ErrorState, FormField, LoadingState, PageLayout, SectionCard,
};
use crate::features::auth::AuthService;
use crate::features::pakaian_dinas::api::{UkuranGrup, fetch_ukuran_grup};
use crate::features::pakaian_dinas::gambar_referensi::{
    GambarReferensi, PemilikGambar, PengelolaGambar, PetunjukGambar,
};
use lib_ui::components::data_table::{BarisTabel, TableSearch, TableToolbar, search_haystack};
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{CARET_DOWN, CARET_RIGHT, LIST, PLUS, TRASH, WARNING_CIRCLE};

/// Likewise for gender. `SEMUA` means the item applies to everyone; `L`/`P`
/// narrow it, which is what lets the size form show a person only the items
/// that concern them.
const GENDERS: [(&str, &str); 3] = [("SEMUA", "Semua"), ("L", "Laki-laki"), ("P", "Perempuan")];

const FIELD: &str = "focus-ring w-full rounded-lg border border-tinta/10 bg-tinta/[0.04] \
                     px-3.5 py-2.5 text-sm text-slate-100 placeholder-slate-500";

/// Active size groups, from the reference table (V019): the server accepts only a group that
/// exists there, so they are offered rather than typed, and a group an admin adds shows up
/// here without a release. All groups, active or not, label the table below.
async fn query_grup(_key: ()) -> Result<Vec<UkuranGrup>, crate::api::AppError> {
    fetch_ukuran_grup(false).await
}

fn label_of(table: &[(&str, &str)], code: &str) -> String {
    table
        .iter()
        .find(|(k, _)| *k == code)
        .map(|(_, v)| (*v).to_string())
        .unwrap_or_else(|| code.to_string())
}

/// Kepala kolom berkas ekspor: kolom data tabelnya, tanpa Gambar dan Aksi (bukan teks).
const KOLOM_SPESIFIKASI: [&str; 4] = ["Nama", "Grup Ukuran", "Gender", "Keterangan"];

/// Satu spesifikasi sebagai baris tabel. Yang dicari persis yang tertulis di layar: nama, grup, gender,
/// keterangan. Subspesifikasi tak ikut: ia dimuat saat barisnya dibuka, bukan bersama daftar ini.
/// Keterangan kosong ditulis kosong di berkas; "-" di layar akan dinetralkan menjadi `'-`.
fn baris_tabel_spesifikasi(item: &SpesifikasiPakaianDinas, grup: &str) -> BarisTabel {
    let gender = label_of(&GENDERS, &item.gender);
    let keterangan = item.deskripsi.clone().unwrap_or_default();
    BarisTabel::new(
        search_haystack([
            Some(item.nama.as_str()),
            Some(grup),
            Some(gender.as_str()),
            Some(keterangan.as_str()),
        ]),
        [item.nama.clone(), grup.to_string(), gender, keterangan],
    )
}

/// Judul berkas: menyebut jenisnya, karena tiap jenis punya daftar sendiri.
fn judul_ekspor(items: &[SpesifikasiPakaianDinas]) -> String {
    match items.iter().find_map(|i| i.jenis_pakaian_nama.as_deref()) {
        Some(jenis) if !jenis.trim().is_empty() => format!("Spesifikasi {}", jenis.trim()),
        _ => "Spesifikasi pakaian dinas".to_string(),
    }
}

/// Baris per permintaan; server membatasi satu halaman.
const PER_HALAMAN: i32 = 100;

/// SEMUA spesifikasi satu jenis, bukan halaman pertama. Daftar ini dicari dan diekspor di browser, yang
/// hanya benar bila seluruh baris sudah termuat; layanannya tak membatasi jumlah spesifikasi per jenis,
/// jadi satu halaman 100 baris akan memotong jenis yang punya lebih banyak tanpa kabar (pencarian
/// melaporkan "tidak ada", berkas ekspor kehilangan baris). Satu permintaan gagal membatalkan semuanya:
/// daftar separuh jalan lebih buruk daripada pesan galat.
async fn query_spesifikasi(
    key: (String, i32),
) -> Result<PaginatedResponse<SpesifikasiPakaianDinas>, crate::api::AppError> {
    let (jenis_id, _trigger) = key;
    let mut hasil = fetch_spesifikasi_pakaian(1, PER_HALAMAN, Some(jenis_id.clone())).await?;
    for halaman in 2..=hasil.total_pages {
        let lanjut =
            fetch_spesifikasi_pakaian(halaman, PER_HALAMAN, Some(jenis_id.clone())).await?;
        hasil.data.extend(lanjut.data);
    }
    Ok(hasil)
}

async fn query_subspesifikasi(
    key: (String, i32),
) -> Result<PaginatedResponse<SubSpesifikasiPakaianDinas>, crate::api::AppError> {
    let (spesifikasi_id, _trigger) = key;
    fetch_subspesifikasi(Some(spesifikasi_id)).await
}

#[component]
pub fn SpesifikasiPage() -> impl IntoView {
    let params = use_params_map();
    let jenis_id = move || params.with(|p| p.get("id").unwrap_or_default().to_string());

    let is_admin = AuthService::load_session()
        .map(|s| s.is_admin())
        .unwrap_or(false);
    // Admin dan validator pusat mengatur gambar referensi (jenis dan spesifikasinya sendiri tetap
    // admin saja); server menegakkan hal yang sama.
    let boleh_gambar = AuthService::load_session()
        .map(|s| s.is_admin() || s.has_role("validator_pusat"))
        .unwrap_or(false);
    let refresh = RwSignal::new(0);
    let (show_form, set_show_form) = signal(false);
    let (form_nama, set_form_nama) = signal(String::new());
    let form_group = RwSignal::new(String::new());
    let form_gender = RwSignal::new("SEMUA".to_string());
    let (form_deskripsi, set_form_deskripsi) = signal(String::new());
    let (saving, set_saving) = signal(false);
    let (error, set_error) = signal(Option::<String>::None);
    // Only one row's subspesifikasi is expanded at a time; the table stays
    // readable and only the open row fetches.
    let terbuka = RwSignal::new(Option::<String>::None);
    // Di tingkat halaman: daftar dimuat ulang tiap tambah, hapus, atau ganti gambar, kueri bertahan.
    let pencarian = TableSearch::new();
    let catat_ekspor = Callback::new(move |format: String| {
        let jenis_id = jenis_id();
        let search = pencarian.query().get_untracked();
        let search = (!search.trim().is_empty()).then_some(search);
        spawn_local(async move {
            if let Err(e) = catat_ekspor_spesifikasi(jenis_id, format, search).await {
                leptos::logging::warn!("gagal mencatat ekspor spesifikasi: {e}");
            }
        });
    });

    let client: QueryClient = expect_context();
    let data = client.local_resource(query_spesifikasi, move || (jenis_id(), refresh.get()));
    let grup_ukuran = client.local_resource(query_grup, || ());
    // Grup pertama yang aktif menjadi pilihan awal begitu daftarnya tiba, seperti BAJU dulu.
    Effect::new(move || {
        if !form_group.with_untracked(String::is_empty) {
            return;
        }
        if let Some(Ok(daftar)) = grup_ukuran.get()
            && let Some(pertama) = daftar.iter().find(|g| g.is_active)
        {
            form_group.set(pertama.kode.clone());
        }
    });

    let on_submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        set_saving.set(true);
        set_error.set(None);
        let request = CreateSpesifikasiRequest {
            jenis_pakaian_dinas_id: jenis_id(),
            nama: form_nama.get(),
            gender: form_gender.get(),
            ukuran_group: form_group.get(),
            deskripsi: {
                let d = form_deskripsi.get();
                if d.trim().is_empty() { None } else { Some(d) }
            },
            is_active: true,
        };
        spawn_local(async move {
            match create_spesifikasi_pakaian(request).await {
                Ok(_) => {
                    set_form_nama.set(String::new());
                    set_form_deskripsi.set(String::new());
                    set_show_form.set(false);
                    refresh.update(|v| *v += 1);
                }
                Err(e) => set_error.set(Some(format!("Gagal menyimpan: {e}"))),
            }
            set_saving.set(false);
        });
    };

    view! {
        <PageLayout
            title="Spesifikasi Pakaian Dinas"
            icon="fas fa-list"
            description="Rincian pakaian yang diminta pada satu jenis — tiap baris menjadi satu kolom ukuran saat satker mengisi."
        >
            <Show when=move || is_admin>
                <div class="mb-5 flex justify-end">
                    <button
                        type="button"
                        data-testid="tambah-spesifikasi"
                        class="inline-flex items-center gap-2 rounded-lg bg-gold-gradient px-4 py-2.5 text-sm font-bold text-navy-950 shadow-sm transition hover:opacity-90"
                        on:click=move |_| set_show_form.update(|v| *v = !*v)
                    >
                        <AppIcon icon=PLUS />
                        "Tambah Spesifikasi"
                    </button>
                </div>
            </Show>

            <Show when=move || show_form.get() && is_admin>
                <SectionCard title="Tambah Spesifikasi">
                    <Show when=move || error.get().is_some()>
                        <div class="mb-4 flex items-center gap-2 rounded-xl border border-danger-500/30 bg-danger-500/[0.08] px-4 py-3 text-sm text-danger-300">
                            <AppIcon icon=WARNING_CIRCLE />
                            {move || error.get()}
                        </div>
                    </Show>
                    <form on:submit=on_submit>
                        <div class="grid grid-cols-1 gap-5 sm:grid-cols-2">
                            <FormField label="Nama Spesifikasi" for_id="spek-nama" required=true>
                                <input
                                    id="spek-nama"
                                    type="text"
                                    class=FIELD
                                    placeholder="Contoh: Pakaian Dinas, Celana, Sepatu Dinas"
                                    prop:value=move || form_nama.get()
                                    on:input=move |ev| set_form_nama.set(event_target_value(&ev))
                                    required=true
                                />
                            </FormField>
                            <FormField
                                label="Grup Ukuran"
                                for_id="spek-grup"
                                helper="Menentukan daftar ukuran yang ditawarkan saat pengisian."
                                required=true
                            >
                                <select
                                    id="spek-grup"
                                    class=FIELD
                                    prop:value=move || form_group.get()
                                    on:change=move |ev| form_group.set(event_target_value(&ev))
                                >
                                    {move || {
                                        grup_ukuran
                                            .get()
                                            .and_then(|r| r.ok())
                                            .unwrap_or_default()
                                            .into_iter()
                                            .filter(|g| g.is_active)
                                            .map(|g| {
                                                let keterangan = if g.is_teks() {
                                                    format!("{} (isian teks)", g.nama)
                                                } else {
                                                    g.nama.clone()
                                                };
                                                view! { <option value=g.kode.clone()>{keterangan}</option> }
                                            })
                                            .collect_view()
                                    }}
                                </select>
                            </FormField>
                            <FormField
                                label="Gender"
                                for_id="spek-gender"
                                helper="\"Semua\" berlaku untuk seluruh pegawai; L/P hanya muncul bagi yang sesuai."
                                required=true
                            >
                                <select
                                    id="spek-gender"
                                    class=FIELD
                                    prop:value=move || form_gender.get()
                                    on:change=move |ev| form_gender.set(event_target_value(&ev))
                                >
                                    {GENDERS
                                        .iter()
                                        .map(|(k, v)| view! { <option value=*k>{*v}</option> })
                                        .collect_view()}
                                </select>
                            </FormField>
                            <FormField label="Keterangan" for_id="spek-keterangan">
                                <input
                                    id="spek-keterangan"
                                    type="text"
                                    class=FIELD
                                    placeholder="Opsional"
                                    prop:value=move || form_deskripsi.get()
                                    on:input=move |ev| {
                                        set_form_deskripsi.set(event_target_value(&ev))
                                    }
                                />
                            </FormField>
                        </div>
                        <div class="mt-5 flex gap-3 border-t border-tinta/[0.04] pt-4">
                            <button
                                type="submit"
                                class="inline-flex items-center gap-2 rounded-lg bg-gold-gradient px-5 py-2.5 text-sm font-bold text-navy-950 shadow-sm transition hover:opacity-90 disabled:opacity-50"
                                prop:disabled=move || saving.get()
                            >
                                {move || if saving.get() { "Menyimpan..." } else { "Simpan" }}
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

            <Suspense fallback=move || {
                view! { <LoadingState /> }
            }>
                {move || match data.get() {
                    None => view! { <LoadingState /> }.into_any(),
                    Some(Err(e)) => view! { <ErrorState error=e /> }.into_any(),
                    Some(Ok(response)) => {
                        let items = response.data;
                        // Nama grup dari referensi (semua, aktif atau tidak): yang tak dikenal
                        // jatuh ke kodenya, bukan baris kosong.
                        let nama_grup: std::collections::HashMap<String, String> = grup_ukuran
                            .get()
                            .and_then(|r| r.ok())
                            .unwrap_or_default()
                            .into_iter()
                            .map(|g| (g.kode, g.nama))
                            .collect();
                        let grup: Vec<String> = items
                            .iter()
                            .map(|item| {
                                nama_grup
                                    .get(&item.ukuran_group)
                                    .cloned()
                                    .unwrap_or_else(|| item.ukuran_group.clone())
                            })
                            .collect();
                        let judul = judul_ekspor(&items);
                        let baris: Vec<BarisTabel> = items
                            .iter()
                            .zip(&grup)
                            .map(|(item, grup)| baris_tabel_spesifikasi(item, grup))
                            .collect();
                        let bahan: Vec<String> = baris.iter().map(|b| b.bahan.clone()).collect();
                        if items.is_empty() {
                            view! {
                                <EmptyState
                                    icon="fas fa-list"
                                    title="Belum Ada Spesifikasi"
                                    description="Tanpa spesifikasi, pengajuan pakaian dinas tidak dapat dibuat. Tambahkan minimal satu."
                                />
                            }
                                .into_any()
                        } else {
                            view! {
                                <SectionCard title="Daftar Spesifikasi">
                                    {boleh_gambar.then(|| view! { <PetunjukGambar /> })}
                                    <div class="mb-4">
                                        <TableToolbar
                                            search=pencarian
                                            judul=judul
                                            kolom=KOLOM_SPESIFIKASI.map(str::to_string).to_vec()
                                            baris=baris
                                            placeholder="Cari spesifikasi"
                                            noun="spesifikasi"
                                            testid_cari="spesifikasi-cari"
                                            testid_ekspor="spesifikasi-ekspor"
                                            on_export=catat_ekspor
                                        />
                                    </div>
                                    <div class="overflow-hidden rounded-2xl border border-tinta/[0.06] bg-surface-panel">
                                        <div class="overflow-x-auto">
                                            <table
                                                data-testid="spesifikasi-tabel"
                                                class="min-w-full divide-y divide-tinta/[0.04]"
                                            >
                                                <thead class="bg-tinta/[0.02]">
                                                    <tr>
                                                        <th class="px-4 py-3 text-left text-xs font-semibold uppercase tracking-wide text-slate-400">
                                                            "Nama"
                                                        </th>
                                                        <th class="px-4 py-3 text-left text-xs font-semibold uppercase tracking-wide text-slate-400">
                                                            "Gambar"
                                                        </th>
                                                        <th class="px-4 py-3 text-left text-xs font-semibold uppercase tracking-wide text-slate-400">
                                                            "Grup Ukuran"
                                                        </th>
                                                        <th class="px-4 py-3 text-left text-xs font-semibold uppercase tracking-wide text-slate-400">
                                                            "Gender"
                                                        </th>
                                                        <th class="px-4 py-3 text-left text-xs font-semibold uppercase tracking-wide text-slate-400">
                                                            "Keterangan"
                                                        </th>
                                                        // Kolom aksi hanya ada
                                                        // bila ada aksi: bagi
                                                        // peran baca-saja ia
                                                        // kolom kosong yang
                                                        // tak pernah terisi.
                                                        <Show when=move || is_admin>
                                                            <th class="px-4 py-3 text-right text-xs font-semibold uppercase tracking-wide text-slate-400">
                                                                "Aksi"
                                                            </th>
                                                        </Show>
                                                    </tr>
                                                </thead>
                                                <tbody class="divide-y divide-tinta/[0.04]">
                                                    {items
                                                        .into_iter()
                                                        .zip(grup)
                                                        .zip(bahan)
                                                        .map(|((item, grup), bahan)| {
                                                            let cocok = pencarian.row_matches(bahan);
                                                            baris_spesifikasi(
                                                                item,
                                                                grup,
                                                                is_admin,
                                                                boleh_gambar,
                                                                terbuka,
                                                                refresh,
                                                                cocok,
                                                            )
                                                        })
                                                        .collect_view()}
                                                </tbody>
                                            </table>
                                        </div>
                                    </div>
                                </SectionCard>
                            }
                                .into_any()
                        }
                    }
                }}
            </Suspense>
        </PageLayout>
    }
}

/// One spesifikasi row, plus the subspesifikasi drawer it opens.
fn baris_spesifikasi(
    item: SpesifikasiPakaianDinas,
    grup_label: String,
    is_admin: bool,
    boleh_gambar: bool,
    terbuka: RwSignal<Option<String>>,
    refresh: RwSignal<i32>,
    cocok: Memo<bool>,
) -> AnyView {
    let id = item.id.clone();
    let id_toggle = id.clone();
    let id_hapus = id.clone();
    // `StoredValue` so the predicate stays `Copy` — it is read by both the
    // caret and the drawer's `Show`, and a captured `String` would move into
    // the first of them.
    let id_sv = StoredValue::new(id.clone());
    let nama = item.nama.clone();
    let alt_gambar = format!("Gambar {}", item.nama);
    let id_gambar = item.id.clone();
    let versi_gambar = item.gambar_versi.clone();
    let id_pengelola = item.id.clone();
    let ada_gambar = item.gambar_versi.is_some();
    let is_open =
        move || terbuka.with(|v| id_sv.with_value(|id| v.as_deref() == Some(id.as_str())));

    view! {
        <tr class="transition hover:bg-tinta/[0.02]" class:hidden=move || !cocok.get()>
            <td class="px-4 py-3 text-sm text-slate-100">
                <button
                    type="button"
                    class="inline-flex items-center gap-2 text-left font-medium hover:text-gold-300"
                    on:click=move |_| {
                        terbuka
                            .update(|v| {
                                *v = if v.as_deref() == Some(id_toggle.as_str()) {
                                    None
                                } else {
                                    Some(id_toggle.clone())
                                };
                            })
                    }
                >
                    <span class="text-slate-400">
                        {move || {
                            if is_open() {
                                view! { <AppIcon icon=CARET_DOWN size=14 /> }
                            } else {
                                view! { <AppIcon icon=CARET_RIGHT size=14 /> }
                            }
                        }}
                    </span>
                    {nama}
                </button>
            </td>
            <td class="px-4 py-3">
                <div class="flex flex-col items-start gap-1.5">
                    <GambarReferensi
                        pemilik=PemilikGambar::Spesifikasi
                        id=id_gambar
                        versi=versi_gambar
                        alt=alt_gambar
                    />
                    {boleh_gambar
                        .then(|| {
                            view! {
                                <PengelolaGambar
                                    pemilik=PemilikGambar::Spesifikasi
                                    id=id_pengelola
                                    ada=ada_gambar
                                    on_ubah=Callback::new(move |_: ()| refresh.update(|v| *v += 1))
                                />
                            }
                        })}
                </div>
            </td>
            <td class="px-4 py-3 text-sm text-slate-300">
                {grup_label}
            </td>
            <td class="px-4 py-3 text-sm text-slate-300">{label_of(&GENDERS, &item.gender)}</td>
            <td class="px-4 py-3 text-sm text-slate-400">
                {item.deskripsi.clone().unwrap_or_else(|| "-".to_string())}
            </td>
            <Show when=move || is_admin>
                <td class="px-4 py-3 text-right">
                    <button
                        type="button"
                        aria-label="Hapus spesifikasi"
                        class="text-danger-400 transition hover:text-danger-300"
                        on:click={
                            let id_hapus = id_hapus.clone();
                            move |_| {
                                let id_hapus = id_hapus.clone();
                                spawn_local(async move {
                                    if delete_spesifikasi_pakaian(id_hapus).await.is_ok() {
                                        refresh.update(|v| *v += 1);
                                    }
                                });
                            }
                        }
                    >
                        <AppIcon icon=TRASH />
                    </button>
                </td>
            </Show>
        </tr>
        <Show when=is_open>
            <tr class:hidden=move || !cocok.get()>
                <td colspan=move || if is_admin { "6" } else { "5" } class="bg-tinta/[0.015] px-4 py-4">
                    <SubSpesifikasiPanel spesifikasi_id=id.clone() is_admin=is_admin />
                </td>
            </tr>
        </Show>
    }
    .into_any()
}

/// Subspesifikasi under one spesifikasi — the gendered variants ("Lengan
/// Pendek - L", "Celana Wanita") that simpelv1 has carried since 2023.
#[component]
fn SubSpesifikasiPanel(spesifikasi_id: String, is_admin: bool) -> impl IntoView {
    // `Show` re-invokes its children, so these are stored once and read per
    // call instead of being moved into the first invocation.
    let id_nama = StoredValue::new(format!("sub-nama-{spesifikasi_id}"));
    let id_gender = StoredValue::new(format!("sub-gender-{spesifikasi_id}"));
    let sid = StoredValue::new(spesifikasi_id);
    let refresh = RwSignal::new(0);
    let (nama, set_nama) = signal(String::new());
    let gender = RwSignal::new("SEMUA".to_string());
    let (saving, set_saving) = signal(false);
    let (error, set_error) = signal(Option::<String>::None);

    let client: QueryClient = expect_context();
    let data = client.local_resource(query_subspesifikasi, move || {
        (sid.get_value(), refresh.get())
    });

    let on_submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        set_saving.set(true);
        set_error.set(None);
        let request = CreateSubSpesifikasiRequest {
            spesifikasi_id: sid.get_value(),
            nama: nama.get(),
            gender: gender.get(),
            is_active: true,
        };
        spawn_local(async move {
            match create_subspesifikasi(request).await {
                Ok(_) => {
                    set_nama.set(String::new());
                    refresh.update(|v| *v += 1);
                }
                Err(e) => set_error.set(Some(format!("Gagal menyimpan: {e}"))),
            }
            set_saving.set(false);
        });
    };

    view! {
        <div class="flex flex-col gap-3">
            <p class="flex items-center gap-2 text-xs font-semibold uppercase tracking-wide text-slate-400">
                <AppIcon icon=LIST size=14 />
                "Subspesifikasi"
            </p>

            <Suspense fallback=move || {
                view! { <p class="text-xs text-slate-500">"Memuat…"</p> }
            }>
                {move || match data.get() {
                    None => view! { <p class="text-xs text-slate-500">"Memuat…"</p> }.into_any(),
                    Some(Err(e)) => view! { <ErrorState error=e /> }.into_any(),
                    Some(Ok(resp)) => {
                        let rows = resp.data;
                        if rows.is_empty() {
                            view! {
                                <p class="text-xs text-slate-500 italic">
                                    "Belum ada subspesifikasi. Opsional — hanya perlu bila satu spesifikasi punya varian per gender."
                                </p>
                            }
                                .into_any()
                        } else {
                            view! {
                                <ul
                                    data-testid="subspesifikasi-daftar"
                                    class="flex flex-wrap gap-2"
                                >
                                    {rows
                                        .into_iter()
                                        .map(|sub| {
                                            let sub_id = sub.id.clone();
                                            view! {
                                                <li class="inline-flex items-center gap-2 rounded-lg border border-tinta/10 bg-tinta/[0.04] px-3 py-1.5 text-sm text-slate-200">
                                                    <span>{sub.nama.clone()}</span>
                                                    <span class="text-xs text-slate-500">
                                                        {label_of(&GENDERS, &sub.gender)}
                                                    </span>
                                                    <Show when=move || is_admin>
                                                        <button
                                                            type="button"
                                                            aria-label="Hapus subspesifikasi"
                                                            class="text-danger-400 transition hover:text-danger-300"
                                                            on:click={
                                                                let sub_id = sub_id.clone();
                                                                move |_| {
                                                                    let sub_id = sub_id.clone();
                                                                    spawn_local(async move {
                                                                        if delete_subspesifikasi(sub_id).await.is_ok() {
                                                                            refresh.update(|v| *v += 1);
                                                                        }
                                                                    });
                                                                }
                                                            }
                                                        >
                                                            <AppIcon icon=TRASH size=14 />
                                                        </button>
                                                    </Show>
                                                </li>
                                            }
                                        })
                                        .collect_view()}
                                </ul>
                            }
                                .into_any()
                        }
                    }
                }}
            </Suspense>

            <Show when=move || is_admin>
                <form class="flex flex-wrap items-end gap-3" on:submit=on_submit>
                    <div class="min-w-[16rem] flex-1">
                        <FormField label="Nama Subspesifikasi" for_id=id_nama.get_value()>
                            <input
                                id=id_nama.get_value()
                                type="text"
                                class=FIELD
                                placeholder="Contoh: Lengan Pendek - L"
                                prop:value=move || nama.get()
                                on:input=move |ev| set_nama.set(event_target_value(&ev))
                                required=true
                            />
                        </FormField>
                    </div>
                    <div class="w-44">
                        <FormField label="Gender" for_id=id_gender.get_value()>
                            <select
                                id=id_gender.get_value()
                                class=FIELD
                                prop:value=move || gender.get()
                                on:change=move |ev| gender.set(event_target_value(&ev))
                            >
                                {GENDERS
                                    .iter()
                                    .map(|(k, v)| view! { <option value=*k>{*v}</option> })
                                    .collect_view()}
                            </select>
                        </FormField>
                    </div>
                    <button
                        type="submit"
                        class="rounded-lg border border-tinta/10 bg-tinta/[0.06] px-4 py-2.5 text-sm text-slate-200 transition hover:bg-tinta/[0.1] disabled:opacity-50"
                        prop:disabled=move || saving.get()
                    >
                        {move || if saving.get() { "Menyimpan…" } else { "Tambah" }}
                    </button>
                </form>
                <Show when=move || error.get().is_some()>
                    <p class="text-xs text-danger-300">{move || error.get()}</p>
                </Show>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::{KOLOM_SPESIFIKASI, baris_tabel_spesifikasi, judul_ekspor};
    use crate::api::pakaian_dinas::SpesifikasiPakaianDinas;
    use lib_ui::components::data_table::{matches_all, search_terms, tabel_tersaring};

    fn spek(nama: &str, gender: &str, deskripsi: Option<&str>) -> SpesifikasiPakaianDinas {
        SpesifikasiPakaianDinas {
            id: "9f1c2d3e-0000-4000-8000-000000000001".to_string(),
            jenis_pakaian_dinas_id: "j1".to_string(),
            nama: nama.to_string(),
            gender: gender.to_string(),
            ukuran_group: "BAJU".to_string(),
            deskripsi: deskripsi.map(str::to_string),
            is_active: true,
            jenis_pakaian_nama: Some("PDH".to_string()),
            created_at: String::new(),
            updated_at: String::new(),
            gambar_versi: None,
        }
    }

    #[test]
    fn a_row_carries_the_text_columns_of_the_screen_with_the_group_and_gender_labels() {
        let b =
            baris_tabel_spesifikasi(&spek("Kemeja", "L", Some("Lengan panjang")), "Baju atasan");
        assert_eq!(b.sel.len(), KOLOM_SPESIFIKASI.len());
        assert_eq!(
            b.sel,
            ["Kemeja", "Baju atasan", "Laki-laki", "Lengan panjang"]
        );
    }

    #[test]
    fn a_missing_description_is_an_empty_cell_not_a_dash() {
        // "-" di layar; di berkas "-" di awal sel dinetralkan menjadi `'-`.
        let b = baris_tabel_spesifikasi(&spek("Kemeja", "SEMUA", None), "Baju atasan");
        assert_eq!(b.sel[2], "Semua");
        assert_eq!(b.sel[3], "");
    }

    #[test]
    fn the_name_group_gender_and_description_are_searched_but_not_the_id() {
        let b =
            baris_tabel_spesifikasi(&spek("Kemeja", "P", Some("Lengan panjang")), "Baju atasan");
        let cocok = |q: &str| matches_all(&b.bahan, &search_terms(q));
        assert!(cocok("kemeja"));
        assert!(cocok("atasan"), "label grup yang tampil, bukan kodenya");
        assert!(cocok("perempuan"), "label gender yang tampil, bukan P");
        assert!(cocok("lengan panjang"));
        assert!(!cocok("9f1c2d3e"), "id bukan bahan cari");
    }

    #[test]
    fn the_file_holds_what_the_search_leaves_visible() {
        let baris = vec![
            baris_tabel_spesifikasi(&spek("Kemeja", "L", None), "Baju atasan"),
            baris_tabel_spesifikasi(&spek("Celana", "L", None), "Celana panjang"),
            baris_tabel_spesifikasi(&spek("Rok", "P", None), "Rok"),
        ];
        let t = tabel_tersaring("x", KOLOM_SPESIFIKASI, &baris, "laki-laki");
        assert_eq!(
            t.baris.iter().map(|b| b[0].as_str()).collect::<Vec<_>>(),
            ["Kemeja", "Celana"]
        );
    }

    #[test]
    fn the_file_name_says_which_jenis_the_list_is_of() {
        assert_eq!(
            judul_ekspor(&[spek("Kemeja", "L", None)]),
            "Spesifikasi PDH"
        );
        let mut tanpa = spek("Kemeja", "L", None);
        tanpa.jenis_pakaian_nama = None;
        assert_eq!(judul_ekspor(&[tanpa]), "Spesifikasi pakaian dinas");
        assert_eq!(judul_ekspor(&[]), "Spesifikasi pakaian dinas");
    }
}
