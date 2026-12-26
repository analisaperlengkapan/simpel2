use crate::api::{AnalisisKebutuhan, AppError, PaginatedResponse, fetch_analisis};
use crate::components::layout::{EmptyState, ErrorState, LoadingState, PageLayout, SectionCard};
use crate::components::pagination_controls::PaginationControls;
use crate::pages::bank_aset::format_rupiah;
use crate::routes;
use leptos::prelude::*;
use leptos_fetch::QueryClient;
use lib_ui::components::icon::AppIcon;
use lib_ui::utils::formatters::format_iso_local;
use phosphor_leptos::PLUS;

/// leptos-fetch query — keyed by page number (`i32`). Pages 1, 2,
/// 3 each cache independently, so flipping back and forth keeps
/// already-loaded pages instantly visible.
async fn query_analisis_page(page: i32) -> Result<PaginatedResponse<AnalisisKebutuhan>, AppError> {
    fetch_analisis(page, 20).await
}

/// `sedang` → `Sedang`: the server stores the form's lowercase values.
fn huruf_awal_besar(nilai: &str) -> String {
    let mut huruf = nilai.chars();
    huruf.next().map_or_else(String::new, |awal| {
        awal.to_uppercase().chain(huruf).collect()
    })
}

#[component]
pub fn AnalisisList() -> impl IntoView {
    let (page, set_page) = signal(1);

    // Per-page leptos-fetch cache — switching pages re-uses cached
    // pages without a network round-trip.
    let client: QueryClient = expect_context();
    let data_resource = client.local_resource(query_analisis_page, move || page.get());

    view! {
        <PageLayout
            title="Analisis kebutuhan"
            description="Usulan kebutuhan beserta prioritas dan perkiraan biayanya"
            actions=Box::new(move || {
                view! {
                    <a href=routes::path::ANALITIK_ROADMAP_BUAT class="tombol tombol-utama">
                        <AppIcon icon=PLUS />
                        "Buat analisis baru"
                    </a>
                }
                    .into_any()
            })
        >
            <Suspense fallback=|| {
                view! { <LoadingState message="Memuat analisis kebutuhan…" /> }
            }>
                {move || {
                    data_resource
                        .get()
                        .map(|hasil| match hasil {
                            Err(e) => {
                                let coba_lagi: Box<dyn Fn()> = Box::new(move || {
                                    data_resource.refetch();
                                });
                                view! {
                                    <ErrorState
                                        error=e
                                        title="Analisis kebutuhan gagal dimuat"
                                        on_retry=coba_lagi
                                    />
                                }
                                    .into_any()
                            }
                            Ok(response) if response.data.is_empty() => {
                                view! {
                                    <EmptyState
                                        title="Belum ada analisis kebutuhan"
                                        description="Tekan Buat analisis baru untuk mencatat usulan pertama."
                                    />
                                }
                                    .into_any()
                            }
                            Ok(response) => {
                                let total_pages = response.total_pages;
                                view! {
                                    <SectionCard title="Daftar analisis">
                                        {tabel_analisis(response.data)}
                                        <PaginationControls
                                            current_page=page
                                            total_pages=Signal::derive(move || total_pages)
                                            total_items=None
                                            on_prev=Callback::new(move |_| set_page.update(|p| *p -= 1))
                                            on_next=Callback::new(move |_| set_page.update(|p| *p += 1))
                                        />
                                    </SectionCard>
                                }
                                    .into_any()
                            }
                        })
                }}
            </Suspense>
        </PageLayout>
    }
}

fn tabel_analisis(items: Vec<AnalisisKebutuhan>) -> impl IntoView {
    view! {
        <div class="overflow-x-auto">
            <table class="tabel">
                <thead>
                    <tr>
                        <th>"Judul"</th>
                        <th>"Kategori"</th>
                        <th>"Prioritas"</th>
                        <th class="text-right">"Estimasi biaya"</th>
                        <th>"Status"</th>
                        <th>"Dibuat"</th>
                    </tr>
                </thead>
                <tbody>
                    {items
                        .into_iter()
                        .map(|item| {
                            let warna = match item.prioritas.to_lowercase().as_str() {
                                "tinggi" => "lencana-bahaya",
                                "sedang" => "lencana-awas",
                                _ => "",
                            };
                            let biaya = item
                                .estimasi_biaya
                                .map(format_rupiah)
                                .unwrap_or_else(|| "-".to_string());
                            view! {
                                <tr>
                                    <td class="font-medium text-slate-50">{item.judul}</td>
                                    <td>{item.kategori}</td>
                                    <td>
                                        <span class=format!(
                                            "lencana {warna}",
                                        )>{huruf_awal_besar(&item.prioritas)}</span>
                                    </td>
                                    <td class="text-right tabular-nums">{biaya}</td>
                                    <td>{huruf_awal_besar(&item.status)}</td>
                                    <td class="tabular-nums text-slate-400">
                                        {format_iso_local(&item.created_at)}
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
