//! Kebutuhan BMN List Component
//!
//! Displays paginated list of BMN needs analysis requests with filtering and batch operations.

use crate::api::{
    AppError, KebutuhanBmnQuery, KebutuhanBmnStatus, KebutuhanBmnSummary, PaginatedResponse,
    fetch_kebutuhan_bmn_list,
};
use crate::components::batch_operations_toolbar::{
    BatchOperationResult, BatchOperationsToolbar, BatchResultSummary,
};
use crate::components::feature_access::use_features;
use crate::components::layout::{EmptyState, ErrorState, LoadingState, PageLayout, SectionCard};
use crate::routes;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_fetch::QueryClient;
use leptos_meta::Title;
use lib_core::authz::{Feature, FeatureSet};
use lib_ui::components::DarkPagination;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{EYE, PENCIL_SIMPLE, PLUS, X};
use uuid::Uuid;

/// Create and edit are the same grant: the edit form posts to the create
/// endpoint, so a role with Daftar but not Buat must not be offered either link.
pub(crate) fn can_create(features: &FeatureSet) -> bool {
    features.contains(Feature::KebutuhanBuat)
}

/// leptos-fetch query keyed by `(query, page, per_page, refresh)`.
/// `KebutuhanBmnQuery` impls Hash + Eq + Clone so leptos-fetch can
/// dedupe on it directly. The trailing `refresh` integer lets
/// post-CRUD code force a refetch via
/// `refresh_trigger.update(|v| *v += 1)` without invalidating the
/// other cached pages.
async fn query_kebutuhan_bmn_page(
    key: (KebutuhanBmnQuery, i32, i32, i32),
) -> Result<PaginatedResponse<KebutuhanBmnSummary>, AppError> {
    let (query, page, per_page, _refresh) = key;
    fetch_kebutuhan_bmn_list(query, page, per_page).await
}

#[component]
pub fn KebutuhanBmnList() -> impl IntoView {
    let features = use_features();
    let (page, set_page) = signal(1);
    let (per_page, _set_per_page) = signal(20);
    let (tahun_filter, set_tahun_filter) = signal::<Option<i32>>(None);
    let (status_filter, set_status_filter) = signal::<Option<i32>>(None);
    // `search_input` mirrors the raw `<input>` value (so the field stays
    // responsive while typing); `search_query` is the debounced value
    // folded into the leptos-fetch cache key. Without the debounce, every
    // keystroke would allocate a fresh cache slot and (once a real backend
    // is wired) issue a network request per character.
    let (search_input, set_search_input) = signal(String::new());
    let (search_query, set_search_query) = signal(String::new());

    // Batch operations state
    let (selected_ids, set_selected_ids) = signal::<Vec<Uuid>>(Vec::new());
    let (batch_result, set_batch_result) = signal::<Option<BatchOperationResult>>(None);
    let (refresh_trigger, set_refresh_trigger) = signal(0);

    let query = Memo::new(move |_| KebutuhanBmnQuery {
        tahun: tahun_filter.get(),
        status_kode: status_filter.get(),
        satker_id: None,
        search: {
            let s = search_query.get();
            if s.is_empty() { None } else { Some(s) }
        },
    });

    let client: QueryClient = expect_context();
    let data_resource = client.local_resource(query_kebutuhan_bmn_page, move || {
        (
            query.get(),
            page.get(),
            per_page.get(),
            refresh_trigger.get(),
        )
    });

    // Debounce `search_input` → `search_query` with a 300ms trailing edge.
    // Pattern mirrors `lib_ui::hooks::use_search::use_debounced_search`:
    // every input change spawns a delayed task; if the input value is the
    // same after the delay (i.e. the user stopped typing), commit it as
    // the actual query. Stale tasks bail out via the equality check.
    Effect::new(move |_| {
        let pending = search_input.get();
        spawn_local(async move {
            gloo_timers::future::TimeoutFuture::new(300).await;
            if search_input.get_untracked() == pending {
                set_search_query.set(pending);
                set_page.set(1);
            }
        });
    });

    // Page reset for the year/status filters is handled atomically inside
    // each `on:change` handler below; search resets via the debounce effect.
    // Doing it in a single `Effect` watching `query` would cause leptos-fetch
    // to evaluate its key tuple twice in quick succession — first with
    // `(new_query, OLD_page)`, then with `(new_query, 1)` after the effect
    // fires — allocating two cache slots and potentially issuing a duplicate
    // network request on every filter change.

    let handle_operation_complete = Callback::new(move |result: BatchOperationResult| {
        set_batch_result.set(Some(result));
        set_selected_ids.set(Vec::new());
        set_refresh_trigger.update(|v| *v += 1);
    });

    let toggle_selection = move |id: Uuid| {
        set_selected_ids.update(|ids| {
            if ids.contains(&id) {
                ids.retain(|&x| x != id);
            } else {
                ids.push(id);
            }
        });
    };

    let select_all = move |items: Vec<Uuid>| {
        set_selected_ids.set(items);
    };

    let current_year = crate::tahun::tahun_berjalan();
    let years: Vec<i32> = (2020..=current_year + 1).rev().collect();

    view! {
        <Title text="Kebutuhan BMN — SIMPEL Perlengkapan" />
        <PageLayout
            title="Analisis kebutuhan BMN"
            description="Pengajuan kebutuhan BMN per tahun anggaran"
            actions=Box::new(move || {
                view! {
                    <Show when=move || can_create(&features.get())>
                        <a href=routes::path::KEBUTUHAN_BUAT class="tombol tombol-utama">
                            <AppIcon icon=PLUS />
                            "Buat pengajuan"
                        </a>
                    </Show>
                }
                    .into_any()
            })
        >
            // Batch result summary
            <BatchResultSummary
                result=batch_result
                on_close=Callback::new(move |_| set_batch_result.set(None))
            />

            // Filters
            <SectionCard title="Filter" dense=true>
                <div class="flex flex-wrap gap-3">
                    // Search
                    <div class="min-w-[200px] flex-1">
                        <input
                            type="text"
                            placeholder="Cari nama pengajuan…"
                            class="isian w-full"
                            on:input=move |ev| set_search_input.set(event_target_value(&ev))
                            prop:value=move || search_input.get()
                        />
                    </div>

                    // Year filter
                    <select
                        class="isian"
                        on:change=move |ev| {
                            let val = event_target_value(&ev);
                            set_tahun_filter.set(val.parse().ok());
                            set_page.set(1);
                        }
                    >
                        <option value="">"Semua tahun"</option>
                        {years
                            .iter()
                            .map(|y| view! { <option value=y.to_string()>{*y}</option> })
                            .collect_view()}
                    </select>

                    // Status filter
                    <select
                        class="isian"
                        on:change=move |ev| {
                            let val = event_target_value(&ev);
                            set_status_filter.set(val.parse().ok());
                            set_page.set(1);
                        }
                    >
                        <option value="">"Semua status"</option>
                        <option value="2000">"Draft"</option>
                        <option value="2001">"Input Barang"</option>
                        <option value="2002">"Diajukan ke Validator"</option>
                        <option value="2003">"Revisi Satker"</option>
                        <option value="2004">"Analisis Kelayakan"</option>
                        <option value="2005">"Penyusunan Prioritas"</option>
                        <option value="2006">"Disetujui"</option>
                        <option value="2007">"Ditolak"</option>
                        <option value="2008">"Selesai"</option>
                        <option value="2009">"Dibatalkan"</option>
                    </select>

                    // Clear selection
                    <Show when=move || !selected_ids.get().is_empty()>
                        <button
                            class="tombol tombol-garis"
                            on:click=move |_| set_selected_ids.set(Vec::new())
                        >
                            <AppIcon icon=X />
                            "Batal pilih"
                        </button>
                    </Show>
                </div>
            </SectionCard>

            // Data table
            <div>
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
                                        icon="fas fa-clipboard-list"
                                        title="Belum ada pengajuan"
                                        description="Tekan Buat pengajuan untuk memulai."
                                    />
                                }
                                    .into_any()
                            } else {
                                let data_for_for = response.data.clone();
                                let data_for_select_all = response.data.clone();
                                let total = response.total;
                                let total_pages = response.total_pages;

                                view! {
                                    <div class="kartu overflow-hidden">
                                        <div class="overflow-x-auto">
                                            <table class="tabel">
                                                <thead>
                                                    <tr>
                                                        <th class="w-12">
                                                            <input
                                                                type="checkbox"
                                                                class="h-4 w-4"
                                                                prop:checked={
                                                                    let data_for_checked = data_for_select_all.clone();
                                                                    move || {
                                                                        let selected = selected_ids.get();
                                                                        let all_ids: Vec<Uuid> = data_for_checked
                                                                            .iter()
                                                                            .filter_map(|item| Uuid::parse_str(&item.id).ok())
                                                                            .collect();
                                                                        !all_ids.is_empty()
                                                                            && all_ids.iter().all(|id| selected.contains(id))
                                                                    }
                                                                }
                                                                on:change=move |_| {
                                                                    let all_ids: Vec<Uuid> = data_for_select_all
                                                                        .iter()
                                                                        .filter_map(|item| Uuid::parse_str(&item.id).ok())
                                                                        .collect();
                                                                    let selected = selected_ids.get();
                                                                    if all_ids.iter().all(|id| selected.contains(id)) {
                                                                        set_selected_ids.set(Vec::new());
                                                                    } else {
                                                                        select_all(all_ids);
                                                                    }
                                                                }
                                                            />
                                                        </th>
                                                        <th>
                                                            "Nama pengajuan"
                                                        </th>
                                                        <th class="text-center">
                                                            "Tahun"
                                                        </th>
                                                        <th class="text-center">
                                                            "Satker"
                                                        </th>
                                                        <th class="text-center">
                                                            "Barang"
                                                        </th>
                                                        <th class="text-right">
                                                            "Diminta"
                                                        </th>
                                                        <th class="text-right">
                                                            "Disetujui"
                                                        </th>
                                                        <th>
                                                            "Status"
                                                        </th>
                                                        <th class="text-center">
                                                            "Aksi"
                                                        </th>
                                                    </tr>
                                                </thead>
                                                <tbody>
                                                    {data_for_for
                                                        .into_iter()
                                                        .map(|item| {
                                                            let status = KebutuhanBmnStatus::from_code(
                                                                item.status_kode,
                                                            );
                                                            let badge_class = status_badge_class(status.as_ref());
                                                            let id_for_link = item.id.clone();
                                                            let id_for_edit = item.id.clone();
                                                            let item_uuid = Uuid::parse_str(&item.id).ok();

                                                            view! {
                                                                <tr>
                                                                    <td>
                                                                        {item_uuid
                                                                            .map(|uuid| {
                                                                                view! {
                                                                                    <input
                                                                                        type="checkbox"
                                                                                        class="h-4 w-4"
                                                                                        prop:checked=move || selected_ids.get().contains(&uuid)
                                                                                        on:change=move |_| toggle_selection(uuid)
                                                                                    />
                                                                                }
                                                                            })}
                                                                    </td>
                                                                    <td>
                                                                        <a
                                                                            href=routes::url::kebutuhan_detail(&id_for_link)
                                                                            class="tautan text-sm font-medium"
                                                                        >
                                                                            {item.nama.clone()}
                                                                        </a>
                                                                    </td>
                                                                    <td class="text-center">
                                                                        {item.tahun}
                                                                    </td>
                                                                    <td class="text-center">
                                                                        <span class="lencana lencana-info">
                                                                            {item.total_satker}
                                                                        </span>
                                                                    </td>
                                                                    <td class="text-center">
                                                                        <span class="lencana">
                                                                            {item.total_barang}
                                                                        </span>
                                                                    </td>
                                                                    <td class="text-right tabular-nums">
                                                                        {item.total_jumlah_diminta}
                                                                    </td>
                                                                    <td class="text-right tabular-nums">
                                                                        {item.total_jumlah_disetujui}
                                                                    </td>
                                                                    <td>
                                                                        <span class=format!(
                                                                            "lencana {}",
                                                                            badge_class,
                                                                        )>{item.status_nama.clone()}</span>
                                                                    </td>
                                                                    <td>
                                                                        <div class="flex justify-center gap-1">
                                                                            <a
                                                                                href=routes::url::kebutuhan_detail(&id_for_edit)
                                                                                class="tombol tombol-hantu tombol-ikon"
                                                                                title="Detail"
                                                                                aria-label="Detail"
                                                                            >
                                                                                <AppIcon icon=EYE />
                                                                            </a>
                                                                            <Show when=move || can_create(&features.get())>
                                                                                <a
                                                                                    href=routes::url::kebutuhan_edit(&item.id)
                                                                                    class="tombol tombol-hantu tombol-ikon"
                                                                                    title="Edit"
                                                                                    aria-label="Edit"
                                                                                >
                                                                                    <AppIcon icon=PENCIL_SIMPLE />
                                                                                </a>
                                                                            </Show>
                                                                        </div>
                                                                    </td>
                                                                </tr>
                                                            }
                                                        })
                                                        .collect_view()}
                                                </tbody>
                                            </table>
                                        </div>

                                        // Pagination
                                        <DarkPagination
                                            current_page=Signal::derive(move || page.get() as i64)
                                            total_pages=total_pages as i64
                                            total_items=total
                                            items_shown=response.data.len()
                                            on_prev=Callback::new(move |_| set_page.update(|p| *p -= 1))
                                            on_next=Callback::new(move |_| set_page.update(|p| *p += 1))
                                        />
                                    </div>
                                }
                                    .into_any()
                            }
                        }
                    }}
                </Suspense>
            </div>

            // Batch operations toolbar (floating at bottom)
            <BatchOperationsToolbar
                selected_ids=selected_ids
                on_operation_complete=handle_operation_complete
            />
        </PageLayout>
    }
}

/// Badge classes for a status, delegating to the enum.
///
/// This used to be a third copy of the mapping (the enum has one, and
/// `period_management` had its own), and it had already drifted: it coloured
/// `PenyusunanPrioritas`, a state the workflow does not have. One definition
/// means one place to be wrong.
fn status_badge_class(status: Option<&KebutuhanBmnStatus>) -> &'static str {
    status.map_or("", |s| s.badge_class())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_and_edit_links_require_the_create_grant() {
        let daftar = FeatureSet::from_keys([Feature::KebutuhanDaftar.key()]);
        let buat = FeatureSet::from_keys([Feature::KebutuhanBuat.key()]);
        assert!(!can_create(&daftar));
        assert!(can_create(&buat));
    }
}
