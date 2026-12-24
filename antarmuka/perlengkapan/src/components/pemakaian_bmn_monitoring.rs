//! # Pemakaian BMN Monitoring Dashboard
//!
//! Monitoring dashboard for BMN usage statistics.
//! Requirements: REQ-P011, REQ-P012, REQ-P013

use crate::api::pemakaian_bmn::{
    MonitoringSummaryCards, PemakaianBmnMonitoringPage, PemakaianBmnMonitoringRow,
    PermitHistoryEntry, fetch_monitoring_summary, fetch_pemakaian_monitoring,
};
use crate::api::{
    BmnUsageStats, IzinPemakaianBmn, PegawaiUsageStats, fetch_bmn_usage_history,
    fetch_expiring_permits, fetch_pegawai_usage_history,
};
use crate::components::layout::{
    EmptyState, LoadingState, PageBreadcrumb, PageLayout, SectionCard, StatCard, StatTone,
};
use crate::components::pagination_controls::PaginationControls;
use crate::components::status_badge::status_badge_classes;
use crate::routes::{path, url};
use leptos::prelude::*;
use leptos_fetch::QueryClient;
use lib_ui::utils::{format_iso_local, format_tanggal};

/// Phase 6 pilot — leptos-fetch query for the expiring-permits widget.
///
/// Defined as a free `async fn` (instead of an inline closure inside
/// `LocalResource::new`) so the `QueryClient` can build a `QueryScope`
/// from it. The single tunable is the lookahead window in days,
/// which doubles as the cache key — switching to 60 days here will
/// dedupe with any other call that asks for 60 days while leaving
/// the 30-day cache entry untouched.
async fn query_expiring_permits(days: i32) -> Option<Vec<IzinPemakaianBmn>> {
    fetch_expiring_permits(days)
        .await
        .ok()
        .map(|response| response.data)
}

/// Read-only ringkasan tiga kartu headline (Fase 2.6): sedang dipakai /
/// tidak dipakai / akan expired.
///
/// Tanpa argumen satker: batas visibilitas diturunkan backend dari klaim
/// pemanggil, jadi frontend tidak perlu — dan tidak boleh — memintanya. Kunci
/// unit = satu entri cache global.
async fn query_monitoring_summary(_: ()) -> Option<MonitoringSummaryCards> {
    fetch_monitoring_summary(None, None)
        .await
        .ok()
        .map(|response| response.data)
}

/// Daftar pemakaian BMN yang boleh dilihat pemanggil. Kuncinya `(halaman,
/// pencarian)` sehingga ganti halaman/kata kunci memakai entri cache sendiri.
async fn query_pemakaian_monitoring(key: (i64, String)) -> Option<PemakaianBmnMonitoringPage> {
    let (page, search) = key;
    fetch_pemakaian_monitoring(page, 20, Some(search))
        .await
        .ok()
        .map(|response| response.data)
}

const TAK_KETEMU: &str = "Tidak ada riwayat untuk nomor itu. Periksa penulisannya, lalu cari lagi.";

#[component]
pub fn PemakaianBmnMonitoring() -> impl IntoView {
    // State for search
    let (search_type, set_search_type) = signal("bmn".to_string());
    let (search_query, set_search_query) = signal("".to_string());
    let (search_result, set_search_result) = signal(None::<SearchResult>);
    let (searching, set_searching) = signal(false);

    // Phase 6 pilot — keyed cache + dedup for expiring permits via
    // leptos-fetch. The keyer signal returns the lookahead window
    // (30 days). Multiple components asking for the same window
    // share a single in-flight request and a single cached result.
    // Daftar pemakaian: halaman + kata kunci pencarian.
    let (pemakaian_page, set_pemakaian_page) = signal(1i64);
    let (pemakaian_search, set_pemakaian_search) = signal(String::new());

    let client: QueryClient = expect_context();
    let expiring_permits = client.local_resource(query_expiring_permits, || 30);
    let monitoring_summary = client.local_resource(query_monitoring_summary, || ());
    let pemakaian_rows = client.local_resource(query_pemakaian_monitoring, move || {
        (pemakaian_page.get(), pemakaian_search.get())
    });

    let handle_search = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let query = search_query.get().trim().to_string();
        if query.is_empty() {
            return;
        }

        set_searching.set(true);
        set_search_result.set(None);

        let search_type_val = search_type.get();

        leptos::task::spawn_local(async move {
            if search_type_val == "bmn" {
                match fetch_bmn_usage_history(&query).await {
                    Ok(response) => {
                        set_search_result.set(Some(SearchResult::Bmn(response.data)));
                    }
                    Err(_) => {
                        set_search_result.set(Some(SearchResult::Error(TAK_KETEMU.to_string())));
                    }
                }
            } else {
                match fetch_pegawai_usage_history(&query).await {
                    Ok(response) => {
                        set_search_result.set(Some(SearchResult::Pegawai(response.data)));
                    }
                    Err(_) => {
                        set_search_result.set(Some(SearchResult::Error(TAK_KETEMU.to_string())));
                    }
                }
            }
            set_searching.set(false);
        });
    };

    let breadcrumbs = vec![
        PageBreadcrumb::new("Dasbor", path::DASHBOARD),
        PageBreadcrumb::new("Pemakaian BMN", path::PENGELOLAAN_PEMAKAIAN),
        PageBreadcrumb::leaf("Pemantauan"),
    ];
    let halaman = Signal::derive(move || pemakaian_page.get() as i32);

    view! {
        <PageLayout
            title="Pemantauan pemakaian BMN"
            description="Barang yang sedang dipakai, siapa pemakainya, dan izin yang hampir berakhir"
            breadcrumbs=breadcrumbs
        >
            <div class="space-y-6">
                <Suspense fallback=|| view! { <LoadingState message="Memuat ringkasan…" /> }>
                    {move || kartu_ringkasan(monitoring_summary.get().flatten())}
                </Suspense>

                <SectionCard title="Daftar pemakaian">
                    <input
                        type="search"
                        class="isian mb-4 w-full sm:w-80"
                        placeholder="Cari nama barang, NUP, atau pegawai"
                        aria-label="Cari pemakaian BMN"
                        prop:value=move || pemakaian_search.get()
                        on:input=move |ev| {
                            set_pemakaian_page.set(1);
                            set_pemakaian_search.set(event_target_value(&ev));
                        }
                    />
                    <Suspense fallback=|| view! { <LoadingState message="Memuat pemakaian BMN…" /> }>
                        {move || {
                            match pemakaian_rows.get().flatten() {
                                None => gagal_dimuat().into_any(),
                                Some(hasil) if hasil.data.is_empty() => {
                                    view! {
                                        <EmptyState
                                            title="Tidak ada pemakaian BMN"
                                            description="Belum ada izin pada cakupan Anda, atau tidak ada yang cocok dengan pencarian."
                                        />
                                    }
                                        .into_any()
                                }
                                Some(hasil) => {
                                    let jumlah_halaman = hasil.total_pages.max(1) as i32;
                                    let total = hasil.total;
                                    view! {
                                        {tabel_pemakaian(hasil.data)}
                                        <PaginationControls
                                            current_page=halaman
                                            total_pages=Signal::derive(move || jumlah_halaman)
                                            total_items=Some(total)
                                            on_prev=Callback::new(move |()| {
                                                set_pemakaian_page.update(|p| *p = (*p - 1).max(1))
                                            })
                                            on_next=Callback::new(move |()| {
                                                set_pemakaian_page.update(|p| *p += 1)
                                            })
                                        />
                                    }
                                        .into_any()
                                }
                            }
                        }}
                    </Suspense>
                </SectionCard>

                <SectionCard title="Izin yang berakhir dalam 30 hari">
                    <Suspense fallback=|| view! { <LoadingState message="Memuat izin…" /> }>
                        {move || {
                            match expiring_permits.get().flatten() {
                                None => gagal_dimuat().into_any(),
                                Some(izin) if izin.is_empty() => {
                                    view! {
                                        <p class="text-sm text-slate-400">
                                            "Tidak ada izin yang berakhir dalam 30 hari."
                                        </p>
                                    }
                                        .into_any()
                                }
                                Some(izin) => tabel_hampir_berakhir(izin).into_any(),
                            }
                        }}
                    </Suspense>
                </SectionCard>

                <SectionCard title="Riwayat pemakaian">
                    <form on:submit=handle_search class="flex flex-wrap gap-2">
                        <select
                            class="isian"
                            aria-label="Cari berdasarkan"
                            prop:value=move || search_type.get()
                            on:change=move |ev| set_search_type.set(event_target_value(&ev))
                        >
                            <option value="bmn">"NUP barang"</option>
                            <option value="pegawai">"NIP pegawai"</option>
                        </select>
                        <input
                            type="search"
                            class="isian w-full sm:w-72"
                            aria-label="Nomor yang dicari"
                            placeholder=move || {
                                if search_type.get() == "bmn" { "NUP barang" } else { "NIP pegawai" }
                            }
                            prop:value=move || search_query.get()
                            on:input=move |ev| set_search_query.set(event_target_value(&ev))
                        />
                        <button
                            type="submit"
                            class="tombol tombol-garis"
                            prop:disabled=move || {
                                searching.get() || search_query.get().trim().is_empty()
                            }
                        >
                            {move || if searching.get() { "Mencari…" } else { "Cari" }}
                        </button>
                    </form>
                    {move || {
                        search_result
                            .get()
                            .map(|hasil| {
                                let isi = match hasil {
                                    SearchResult::Bmn(r) => riwayat_barang(r).into_any(),
                                    SearchResult::Pegawai(r) => riwayat_pegawai(r).into_any(),
                                    SearchResult::Error(pesan) => {
                                        view! { <p class="pesan">{pesan}</p> }.into_any()
                                    }
                                };
                                view! { <div class="mt-5">{isi}</div> }
                            })
                    }}
                </SectionCard>
            </div>
        </PageLayout>
    }
}

fn gagal_dimuat() -> impl IntoView {
    view! {
        <p class="pesan pesan-bahaya" role="alert">
            "Data gagal dimuat. Periksa jaringan Anda, lalu muat ulang halaman."
        </p>
    }
}

fn kartu_ringkasan(ringkasan: Option<MonitoringSummaryCards>) -> impl IntoView {
    let angka = |nilai: Option<String>| nilai.unwrap_or_else(|| "—".to_string());
    let sedang = angka(ringkasan.as_ref().map(|c| c.sedang_dipakai.to_string()));
    let tidak = ringkasan
        .as_ref()
        .and_then(|c| c.tidak_dipakai)
        .map(|n| n.to_string());
    let ket_tidak = if tidak.is_some() {
        "Kondisi baik, tanpa izin aktif"
    } else {
        "Data SIMAN tidak tersedia"
    };
    let berakhir = angka(ringkasan.as_ref().map(|c| c.akan_expired_30d.to_string()));
    view! {
        <div class="grid gap-4 sm:grid-cols-3">
            <StatCard label="Sedang dipakai" value=sedang caption="Izin pemakaian aktif" />
            <StatCard label="Tidak dipakai" value=angka(tidak) caption=ket_tidak />
            <StatCard
                label="Hampir berakhir"
                value=berakhir
                caption="Izin berakhir dalam 30 hari"
                tone=StatTone::Warning
            />
        </div>
    }
}

fn tabel_pemakaian(baris: Vec<PemakaianBmnMonitoringRow>) -> impl IntoView {
    view! {
        <div class="overflow-x-auto">
            <table class="tabel" data-testid="tabel-pemakaian-bmn">
                <thead>
                    <tr>
                        <th scope="col">"Satker"</th>
                        <th scope="col">"Nama barang"</th>
                        <th scope="col">"NUP"</th>
                        <th scope="col">"Pegawai pemakai"</th>
                        <th scope="col">"Jangka waktu"</th>
                        <th scope="col">"Status"</th>
                        <th scope="col">
                            <span class="sr-only">"Aksi"</span>
                        </th>
                    </tr>
                </thead>
                <tbody>{baris.into_iter().map(baris_pemakaian).collect_view()}</tbody>
            </table>
        </div>
    }
}

fn baris_pemakaian(row: PemakaianBmnMonitoringRow) -> impl IntoView {
    let satker = row
        .satker_nama
        .clone()
        .or_else(|| row.satker_code.clone())
        .unwrap_or_else(|| "-".to_string());
    // merk/tipe = label bebas operator SIMAN, di baris kedua supaya tidak tertukar dengan nama resmi.
    let kedua =
        |isi: Option<String>| isi.map(|t| view! { <div class="text-xs text-slate-500">{t}</div> });
    let sisa = row.sisa_hari;
    let sisa_label = if sisa < 0 {
        format!("lewat {} hari", -sisa)
    } else {
        format!("sisa {sisa} hari")
    };
    let sisa_warna = if sisa < 0 {
        "text-danger-300"
    } else if sisa <= 30 {
        "text-warning-300"
    } else {
        "text-slate-500"
    };
    let periode = format!(
        "{} s.d. {}",
        format_tanggal(&row.tanggal_mulai),
        format_tanggal(&row.tanggal_selesai)
    );
    view! {
        <tr>
            <td>{satker} {kedua(row.satker_code.clone())}</td>
            <td>
                <span class="text-slate-50">{row.nama_barang.clone()}</span>
                {kedua(Some(row.kode_barang.clone()))}
                {kedua(row.merk_tipe.clone())}
            </td>
            <td class="whitespace-nowrap tabular-nums">{row.nup.clone()}</td>
            <td>
                {row.pegawai_nama.clone()} {kedua(Some(row.pegawai_nip.clone()))}
                {kedua(row.pegawai_jabatan.clone())}
            </td>
            <td class="whitespace-nowrap tabular-nums">
                {periode} <div class="text-xs text-slate-500">
                    {format!("{} hari, ", row.durasi_hari)}
                    <span class=sisa_warna>{sisa_label}</span>
                </div>
            </td>
            <td>
                <span class=status_badge_classes(&row.status_tone)>{row.status_label.clone()}</span>
            </td>
            <td>
                <a href=url::pemakaian_detail(&row.id) class="tautan">
                    "Detail"
                </a>
            </td>
        </tr>
    }
}

fn tabel_hampir_berakhir(izin: Vec<IzinPemakaianBmn>) -> impl IntoView {
    view! {
        <div class="overflow-x-auto">
            <table class="tabel">
                <thead>
                    <tr>
                        <th scope="col">"Nomor izin"</th>
                        <th scope="col">"Pemohon"</th>
                        <th scope="col">"BMN"</th>
                        <th scope="col">"Berakhir"</th>
                        <th scope="col">
                            <span class="sr-only">"Aksi"</span>
                        </th>
                    </tr>
                </thead>
                <tbody>
                    {izin
                        .into_iter()
                        .map(|p| {
                            view! {
                                <tr>
                                    <td>{p.nomor_izin.clone().unwrap_or_else(|| "-".to_string())}</td>
                                    <td>{p.pegawai_nama.clone()}</td>
                                    <td>{p.ringkasan_bmn()}</td>
                                    <td class="tabular-nums">{format_tanggal(&p.tanggal_selesai)}</td>
                                    <td>
                                        <a href=url::pemakaian_detail(&p.id) class="tautan">
                                            "Detail"
                                        </a>
                                    </td>
                                </tr>
                            }
                        })
                        .collect_view()}
                </tbody>
            </table>
        </div>
    }
}

/// Satu angka hasil pencarian riwayat: label di atas, nilai di bawah.
fn angka_riwayat(label: &'static str, nilai: String) -> impl IntoView {
    view! {
        <div class="kotak px-4 py-3">
            <dt class="text-sm text-slate-400">{label}</dt>
            <dd class="mt-0.5 break-words text-lg font-semibold tabular-nums text-slate-50">{nilai}</dd>
        </div>
    }
}

fn riwayat_barang(r: BmnUsageStats) -> impl IntoView {
    view! {
        <dl class="mb-5 grid grid-cols-2 gap-3 lg:grid-cols-4">
            {angka_riwayat("Pemegang saat ini", r.current_holder.unwrap_or_else(|| "-".to_string()))}
            {angka_riwayat("Total izin", r.total_permits.to_string())}
            {angka_riwayat("Izin aktif", r.active_permits.to_string())}
            {angka_riwayat("Total hari dipakai", r.total_days_used.to_string())}
        </dl>
        {tabel_riwayat(r.permit_history)}
    }
}

fn riwayat_pegawai(r: PegawaiUsageStats) -> impl IntoView {
    view! {
        <dl class="mb-5 grid grid-cols-2 gap-3 lg:grid-cols-3">
            {angka_riwayat("Pegawai", r.pegawai_nama)}
            {angka_riwayat("Total izin", r.total_permits.to_string())}
            {angka_riwayat("Izin aktif", r.active_permits.to_string())}
        </dl>
        {tabel_riwayat(r.permit_history)}
    }
}

fn tabel_riwayat(riwayat: Vec<PermitHistoryEntry>) -> impl IntoView {
    view! {
        <div class="overflow-x-auto">
            <table class="tabel">
                <thead>
                    <tr>
                        <th scope="col">"Nomor izin"</th>
                        <th scope="col">"Periode"</th>
                        <th scope="col">"Status"</th>
                        <th scope="col">"Dibuat"</th>
                    </tr>
                </thead>
                <tbody>
                    {riwayat
                        .into_iter()
                        .map(|h| {
                            view! {
                                <tr>
                                    <td>{h.nomor_izin.clone().unwrap_or_else(|| "-".to_string())}</td>
                                    <td class="tabular-nums">
                                        {format_tanggal(&h.tanggal_mulai)} " s.d. " {format_tanggal(&h.tanggal_selesai)}
                                    </td>
                                    <td>
                                        <span class=status_badge_classes(
                                            &h.status_tone,
                                        )>{h.status_label.clone()}</span>
                                    </td>
                                    <td class="tabular-nums">{format_iso_local(&h.created_at)}</td>
                                </tr>
                            }
                        })
                        .collect_view()}
                </tbody>
            </table>
        </div>
    }
}

#[derive(Clone)]
enum SearchResult {
    Bmn(BmnUsageStats),
    Pegawai(PegawaiUsageStats),
    Error(String),
}
