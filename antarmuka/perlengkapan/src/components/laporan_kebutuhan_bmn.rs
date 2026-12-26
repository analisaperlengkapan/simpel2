//! Laporan Kebutuhan BMN — report page with filters and export.
//!
//! Reads the real `/kebutuhan-bmn/laporan/rekap` endpoint (E-5). Previously
//! this page rendered a hard-coded mock list; the filters keyed a cache slot
//! but changed nothing, and the export buttons had no handler at all.
//!
//! Rows are scoped server-side (campaign visibility + row-level satker), so
//! an operator sees only their own satker's items and the exports carry
//! exactly the rows on screen.

use crate::api::{
    RekapLaporanRow, StatusOption, fetch_laporan_status_options, fetch_rekap_laporan,
};
// Only the wasm build downloads a file; the host-target stub below is a no-op,
// so these two are wasm-only imports (see `download_export`).
#[cfg(target_arch = "wasm32")]
use crate::api::export_rekap_laporan;
use crate::api::{AppError, KebutuhanBmnStatus};
use crate::components::layout::{
    EmptyState, ErrorState, LoadingState, PageLayout, SectionCard, StatCard,
};
use leptos::prelude::*;
#[cfg(target_arch = "wasm32")]
use leptos::task::spawn_local;
use leptos_fetch::QueryClient;
use lib_ui::components::charts::format_id;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::DOWNLOAD_SIMPLE;

/// Query wrapper keyed by `(tahun, status_kode)` so flipping either dropdown
/// refetches with the matching server-side filter.
async fn query_rekap_laporan(
    key: (Option<i32>, Option<i32>),
) -> Result<Vec<RekapLaporanRow>, AppError> {
    fetch_rekap_laporan(key.0, key.1).await.map(|r| r.data)
}

/// The filter's options come from the server, not from a list here.
///
/// A `const` array used to hold them, and it had drifted from the workflow it
/// described: it named 2004 "Analisis Kelayakan" when 2004 is "Diajukan ke
/// Validator Pusat", and offered "Penyusunan Prioritas" — a step the workflow
/// config says was merged away and never existed on its own. Choosing it
/// filtered for the items actually under analysis, one row off from what the
/// label promised. `/kebutuhan-bmn/laporan/status-options` reads the same
/// `ms_workflow_status` rows the status column resolves through, so the two
/// cannot disagree again.
async fn query_status_options(_: ()) -> Result<Vec<StatusOption>, String> {
    fetch_laporan_status_options()
        .await
        .map(|r| r.data)
        .map_err(|e| e.to_string())
}

/// The colour the other kebutuhan screens give the same status. A code this build does not know is
/// coloured by outcome: `is_terminal` comes from the same `ms_workflow_status` row as the label, so
/// "still moving" is authoritative.
///
/// Splitting the unknown terminal states into red and green is NOT: `ms_workflow_status`
/// records whether a state is final, not whether it was a good outcome, so this
/// reads the label for the two stems every module uses ("Ditolak", "Dibatalkan").
/// A rejection state named something else would read green. The honest fix is a
/// column on the master; until there is one, this is a stated heuristic and not
/// a claim.
fn status_class(opt: Option<&StatusOption>) -> &'static str {
    if let Some(status) = opt.and_then(|o| KebutuhanBmnStatus::from_code(o.kode)) {
        return status.badge_class();
    }
    match opt {
        Some(o) if o.is_terminal => {
            let n = o.nama.to_lowercase();
            if n.contains("tolak") || n.contains("batal") {
                "lencana-bahaya"
            } else {
                "lencana-baik"
            }
        }
        Some(_) => "lencana-info",
        None => "",
    }
}

/// Fetch an export and hand the bytes to the browser as a download. The
/// endpoint needs the JWT, so a plain `<a href>` cannot be used — fetch with
/// auth, wrap in a blob, then click a synthetic anchor.
#[cfg(target_arch = "wasm32")]
fn download_export(format: &'static str, tahun: Option<i32>, status_kode: Option<i32>) {
    use wasm_bindgen::JsCast;
    use web_sys::{Blob, BlobPropertyBag, Url};

    spawn_local(async move {
        let bytes = match export_rekap_laporan(format, tahun, status_kode).await {
            Ok(b) => b,
            Err(e) => {
                leptos::logging::error!("export {format} gagal: {e}");
                return;
            }
        };
        let mime = if format == "pdf" {
            "application/pdf"
        } else {
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
        };
        let array = js_sys::Uint8Array::from(bytes.as_slice());
        let parts = js_sys::Array::new();
        parts.push(&array);
        let opts = BlobPropertyBag::new();
        opts.set_type(mime);
        let Ok(blob) = Blob::new_with_u8_array_sequence_and_options(&parts, &opts) else {
            return;
        };
        let Ok(url) = Url::create_object_url_with_blob(&blob) else {
            return;
        };
        if let Some(doc) = web_sys::window().and_then(|w| w.document()) {
            if let Ok(a) = doc.create_element("a") {
                let a: web_sys::HtmlAnchorElement = a.unchecked_into();
                a.set_href(&url);
                a.set_download(&format!("Laporan_Kebutuhan_BMN.{}", format));
                a.click();
            }
        }
        let _ = Url::revoke_object_url(&url);
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn download_export(_format: &'static str, _tahun: Option<i32>, _status_kode: Option<i32>) {}

#[component]
pub fn LaporanKebutuhanBmn() -> impl IntoView {
    // `None` = no filter (server returns everything in scope). Defaulting to
    // "all" keeps the page useful without guessing which year has data.
    let tahun = RwSignal::new(None::<i32>);
    let status_filter = RwSignal::new(None::<i32>);
    let client: QueryClient = expect_context();
    let data = client.local_resource(query_rekap_laporan, move || {
        (tahun.get(), status_filter.get())
    });
    // Fetched once (constant key); the option list does not depend on filters.
    let status_options = client.local_resource(query_status_options, || ());

    // Year options span a window around the *actual* current year so a fresh
    // campaign is always selectable — the previous hard-coded 2023–2025 list
    // would have hidden a 2026 campaign entirely, and any fixed list rots.
    let current_year = chrono::Local::now()
        .naive_local()
        .date()
        .format("%Y")
        .to_string();
    let current_year: i32 = current_year.parse().unwrap_or(2026);
    let years: Vec<i32> = ((current_year - 3)..=(current_year + 1)).rev().collect();

    view! {
        <PageLayout
            title="Laporan kebutuhan BMN"
            description="Rekap barang yang diusulkan satuan kerja dan yang disetujui"
            actions=Box::new(move || {
                view! {
                    <button
                        type="button"
                        class="tombol tombol-garis"
                        title="Unduh rekap sebagai Excel"
                        on:click=move |_| download_export("xlsx", tahun.get(), status_filter.get())
                    >
                        <AppIcon icon=DOWNLOAD_SIMPLE />
                        "Excel"
                    </button>
                    <button
                        type="button"
                        class="tombol tombol-garis"
                        title="Unduh rekap dalam bentuk PDF"
                        on:click=move |_| download_export("pdf", tahun.get(), status_filter.get())
                    >
                        <AppIcon icon=DOWNLOAD_SIMPLE />
                        "PDF"
                    </button>
                }
                    .into_any()
            })
        >
            <div class="flex flex-wrap gap-3">
                <select
                    aria-label="Saring menurut tahun"
                    class="isian w-full sm:w-44"
                    on:change=move |ev| {
                        let v = event_target_value(&ev);
                        tahun.set(v.parse::<i32>().ok());
                    }
                >
                    <option value="">"Semua tahun"</option>
                    {years
                        .into_iter()
                        .map(|y| view! { <option value=y.to_string()>{y.to_string()}</option> })
                        .collect_view()}
                </select>
                <select
                    aria-label="Saring menurut status"
                    class="isian w-full sm:w-64"
                    on:change=move |ev| {
                        let v = event_target_value(&ev);
                        status_filter.set(v.parse::<i32>().ok());
                    }
                >
                    <option value="">"Semua status"</option>
                    {move || {
                        status_options
                            .get()
                            .and_then(|r| r.ok())
                            .unwrap_or_default()
                            .into_iter()
                            .map(|o| {
                                view! { <option value=o.kode.to_string()>{o.nama}</option> }
                            })
                            .collect_view()
                    }}
                </select>
            </div>

            <Suspense fallback=move || view! { <LoadingState message="Memuat laporan…" /> }>
                {move || {
                    let opts = status_options.get().and_then(|r| r.ok()).unwrap_or_default();
                    match data.get() {
                        None => view! { <LoadingState message="Memuat laporan…" /> }.into_any(),
                        // A failed load used to read "Tidak ada data untuk filter ini."
                        Some(Err(e)) => view! { <ErrorState error=e /> }.into_any(),
                        Some(Ok(items)) => isi_laporan(items, opts).into_any(),
                    }
                }}
            </Suspense>
        </PageLayout>
    }
}

/// The totals and the table. Totals are over the rows actually returned.
fn isi_laporan(items: Vec<RekapLaporanRow>, opts: Vec<StatusOption>) -> impl IntoView {
    let total_diusulkan: i32 = items.iter().map(|i| i.jumlah).sum();
    let total_disetujui: i32 = items.iter().map(|i| i.jml_setuju).sum();
    let total_baris = items.len();

    view! {
        <div class="grid gap-4 sm:grid-cols-3">
            <StatCard label="Baris usulan" value=format_id(total_baris as f64) />
            <StatCard label="Jumlah diusulkan" value=format_id(f64::from(total_diusulkan)) />
            <StatCard label="Jumlah disetujui" value=format_id(f64::from(total_disetujui)) />
        </div>
        <SectionCard>
            {if items.is_empty() {
                view! {
                    <EmptyState
                        title="Tidak ada usulan yang cocok".to_string()
                        description="Ubah tahun atau status di atas untuk melihat usulan lain.".to_string()
                        icon="fas fa-inbox".to_string()
                    />
                }
                    .into_any()
            } else {
                tabel_laporan(items, opts).into_any()
            }}
        </SectionCard>
    }
}

fn tabel_laporan(items: Vec<RekapLaporanRow>, opts: Vec<StatusOption>) -> impl IntoView {
    view! {
        <div class="overflow-x-auto">
            <table class="tabel">
                <thead>
                    <tr>
                        <th scope="col">"No"</th>
                        <th scope="col">"Nama barang"</th>
                        <th scope="col">"Satuan kerja"</th>
                        <th scope="col">"Status"</th>
                        <th scope="col" class="text-right">
                            "Jumlah"
                        </th>
                    </tr>
                </thead>
                <tbody>
                    {items
                        .into_iter()
                        .enumerate()
                        .map(|(i, item)| {
                            // Label from the row; colour from the option list, so both trace back
                            // to the same master.
                            let kelas = status_class(opts.iter().find(|o| o.kode == item.status_kode));
                            let satker = item.satker_nama.unwrap_or(item.satker_id);
                            let status = item.status_nama.unwrap_or_else(|| "—".to_string());
                            view! {
                                <tr>
                                    <td class="tabular-nums text-slate-500">{i + 1}</td>
                                    <td class="text-slate-100">{item.nama_barang}</td>
                                    <td>{satker}</td>
                                    <td>
                                        <span class=format!("lencana {kelas}")>{status}</span>
                                    </td>
                                    <td class="text-right font-medium tabular-nums text-slate-100">
                                        {format_id(f64::from(item.jumlah))}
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
