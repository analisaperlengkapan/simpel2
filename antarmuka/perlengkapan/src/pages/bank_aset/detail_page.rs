//! Bank Aset detail page — shows SIMAN record + riwayat tabs.

use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::components::A;
use leptos_router::hooks::use_params_map;
use lib_ui::components::icon::AppIcon;
use lib_ui::hooks::LatestOnly;
use lib_ui::utils::formatters::{format_iso_local, format_tanggal};
use phosphor_leptos::ARROW_LEFT;

use super::akses::AksiBankAset;
use super::dashboard_page::format_rupiah;
use crate::api::bank_aset::{self, BankAsetDetail, RiwayatEntry};
use crate::api::error::AppError;
use crate::components::feature_access::use_features;
use crate::components::layout::{
    EmptyState, ErrorState, InfoField, LoadingState, PageBreadcrumb, PageLayout, SectionCard,
};
use crate::routes::path;
use lib_core::authz::Feature;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Pemakaian,
    Penghapusan,
    Kebutuhan,
}

#[component]
pub fn BankAsetDetailPage() -> impl IntoView {
    let params = use_params_map();
    let id_signal = Signal::derive(move || params.with(|p| p.get("id").unwrap_or_default()));

    let (detail, set_detail) = signal::<Option<BankAsetDetail>>(None);
    let (loading, set_loading) = signal(true);
    let (error, set_error) = signal::<Option<AppError>>(None);
    let (tab, set_tab) = signal(Tab::Pemakaian);
    let (reload_tick, set_reload_tick) = signal(0_u32);
    let features = use_features();
    let aksi = Signal::derive(move || AksiBankAset::dari(&features.get()));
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
            set_error.set(Some(AppError::not_found("Id aset tidak diberikan.")));
            return;
        }
        set_loading.set(true);
        set_error.set(None);
        spawn_local(async move {
            let result = bank_aset::fetch_detail(&id).await;
            if !latest.is_current(ticket) {
                return;
            }
            match result {
                Ok(d) => {
                    set_detail.set(Some(d));
                }
                Err(e) => {
                    set_error.set(Some(e));
                }
            }
            set_loading.set(false);
        });
    });

    let breadcrumbs = vec![
        PageBreadcrumb::new("Dasbor", path::DASHBOARD),
        PageBreadcrumb::gated(
            "Bank aset",
            path::BANK_ASET_DASHBOARD,
            Feature::BankAsetDashboard,
        ),
        PageBreadcrumb::gated("Daftar", path::BANK_ASET_DAFTAR, Feature::BankAsetDaftar),
        PageBreadcrumb::leaf("Detail"),
    ];

    view! {
        <PageLayout
            title="Detail aset"
            description="Informasi lengkap aset beserta riwayat pemakaian, penghapusan, dan kebutuhan."
            breadcrumbs=breadcrumbs
            actions=Box::new(move || {
                view! {
                    <Show when=move || aksi.get().daftar>
                        <A
                            href=path::BANK_ASET_DAFTAR
                            attr:class="tombol tombol-garis tombol-kecil"
                        >
                            <AppIcon icon=ARROW_LEFT />
                            "Kembali ke daftar"
                        </A>
                    </Show>
                }
                    .into_any()
            })
        >
            {move || {
                if loading.get() && detail.get().is_none() {
                    view! { <LoadingState message="Memuat detail aset…" /> }.into_any()
                } else if let Some(err) = error.get() {
                    view! {
                        <ErrorState
                            error=err
                            on_retry=Box::new(move || {
                                set_reload_tick.update(|t| *t += 1);
                            })
                        />
                    }
                        .into_any()
                } else if let Some(d) = detail.get() {
                    view! { <DetailBody detail=d tab=tab set_tab=set_tab /> }.into_any()
                } else {
                    view! {
                        <EmptyState
                            title="Aset tidak ditemukan"
                            description="Data aset tidak tersedia di basis data SIMAN."
                            icon="fas fa-box-open"
                        />
                    }
                        .into_any()
                }
            }}
        </PageLayout>
    }
}

#[component]
fn DetailBody(
    detail: BankAsetDetail,
    tab: ReadSignal<Tab>,
    set_tab: WriteSignal<Tab>,
) -> impl IntoView {
    let item = detail.item.clone();
    let nama = item.nama_aset.clone().unwrap_or_else(|| "-".to_string());
    let kategori = item.kategori_aset.clone();
    let no_aset = item.no_aset.clone();
    let nilai = item
        .nilai_perolehan
        .map(format_rupiah)
        .unwrap_or_else(|| "-".to_string());
    let kondisi = item.kondisi.clone().unwrap_or_else(|| "-".to_string());

    let pemakaian = detail.riwayat_pemakaian.clone();
    let penghapusan = detail.riwayat_penghapusan.clone();
    let kebutuhan = detail.riwayat_kebutuhan.clone();

    view! {
        <SectionCard
            title=nama.clone()
            description=format!("{} · No. Aset {}", kategori, no_aset)
        >
            <dl class="rincian">
                <InfoField
                    label="Kode barang"
                    value=item.kode_barang.clone().unwrap_or_else(|| "-".to_string())
                />
                <InfoField label="NUP" value=item.nup.clone().unwrap_or_else(|| "-".to_string()) />
                <InfoField
                    label="Merk"
                    value=item.merk.clone().unwrap_or_else(|| "-".to_string())
                />
                <InfoField
                    label="Tipe"
                    value=item.tipe.clone().unwrap_or_else(|| "-".to_string())
                />
                <InfoField label="Kondisi" value=kondisi />
                <InfoField
                    label="Tanggal perolehan"
                    value=item.tgl_perolehan.as_deref().map(format_tanggal).unwrap_or_else(|| "-".to_string())
                />
                <InfoField label="Nilai perolehan" value=nilai />
                <InfoField
                    label="Satker"
                    value=item.satker.clone().unwrap_or_else(|| "-".to_string())
                />
                <InfoField
                    label="Kode satker"
                    value=item.kode_satker.clone().unwrap_or_else(|| "-".to_string())
                />
                <InfoField
                    label="Lokasi"
                    value=item.lokasi.clone().unwrap_or_else(|| "-".to_string())
                />
                <InfoField label="Diperbarui" value=format_iso_local(&item.updated_at) />
            </dl>
        </SectionCard>

        <SectionCard
            title="Riwayat"
            description="Izin pemakaian, usulan penghapusan, dan pengajuan kebutuhan yang memuat aset ini."
        >
            <div class="flex gap-5 overflow-x-auto border-b border-garis">
                <TabButton
                    current=tab
                    value=Tab::Pemakaian
                    label="Pemakaian"
                    set_tab=set_tab
                />
                <TabButton
                    current=tab
                    value=Tab::Penghapusan
                    label="Penghapusan"
                    set_tab=set_tab
                />
                <TabButton
                    current=tab
                    value=Tab::Kebutuhan
                    label="Kebutuhan"
                    set_tab=set_tab
                />
            </div>
            <div class="mt-4">
                {move || match tab.get() {
                    Tab::Pemakaian => {
                        render_riwayat(&pemakaian, "Belum ada riwayat pemakaian untuk aset ini.")
                            .into_any()
                    }
                    Tab::Penghapusan => {
                        render_riwayat(&penghapusan, "Belum ada usulan penghapusan untuk aset ini.")
                            .into_any()
                    }
                    Tab::Kebutuhan => {
                        render_riwayat(
                                &kebutuhan,
                                "Belum ada pengajuan kebutuhan yang terkait aset ini.",
                            )
                            .into_any()
                    }
                }}
            </div>
        </SectionCard>
    }
}

#[component]
fn TabButton(
    current: ReadSignal<Tab>,
    value: Tab,
    #[prop(into)] label: String,
    set_tab: WriteSignal<Tab>,
) -> impl IntoView {
    let is_active = move || current.get() == value;
    view! {
        <button
            type="button"
            on:click=move |_| set_tab.set(value)
            class=move || if is_active() { "tab tab-aktif" } else { "tab" }
        >
            {label}
        </button>
    }
}

fn render_riwayat(entries: &[RiwayatEntry], empty_msg: &str) -> impl IntoView {
    if entries.is_empty() {
        let msg = empty_msg.to_string();
        return view! { <EmptyState title="Belum ada riwayat" description=msg icon="fas fa-clock" /> }
        .into_any();
    }
    let rows: Vec<_> = entries.iter().map(|e| {
        let ref_no = e.ref_no.clone().unwrap_or_else(|| "-".to_string());
        let status = e.status.clone().unwrap_or_else(|| "-".to_string());
        let deskripsi = e.deskripsi.clone().unwrap_or_else(|| "-".to_string());
        let tanggal = e.tanggal.clone().unwrap_or_else(|| "-".to_string());
        view! {
            <li class="kotak flex flex-col gap-1 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
                <div>
                    <p class="text-sm font-medium text-slate-100">{ref_no}</p>
                    <p class="mt-0.5 text-xs text-slate-400">{deskripsi}</p>
                </div>
                <div class="flex flex-col items-start sm:items-end">
                    <span class="lencana">
                        {status}
                    </span>
                    <span class="mt-1 text-xs text-slate-500">{tanggal}</span>
                </div>
            </li>
        }
    }).collect();
    view! { <ul class="flex flex-col gap-2">{rows}</ul> }.into_any()
}
