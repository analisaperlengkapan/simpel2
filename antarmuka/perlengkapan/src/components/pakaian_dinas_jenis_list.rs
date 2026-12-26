//! Jenis Pakaian Dinas List Component
//!
//! Displays list of official uniform types with CRUD operations.

use crate::api::{
    AppError, CreateJenisPakaianDinasRequest, JenisPakaianDinas, PaginatedResponse,
    create_jenis_pakaian_dinas, delete_jenis_pakaian_dinas, fetch_jenis_pakaian_dinas,
};
use crate::components::layout::{
    ActionError, EmptyState, ErrorState, FormField, LoadingState, PageLayout, SectionCard,
};
use crate::features::pakaian_dinas::gambar_referensi::{
    GambarReferensi, PemilikGambar, PengelolaGambar, PetunjukGambar,
};
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_fetch::QueryClient;
use lib_ui::components::icon::AppIcon;
use lib_ui::utils::formatters::format_tanggal;
use phosphor_leptos::{LIST, PLUS, TRASH, WARNING_CIRCLE};

/// leptos-fetch query keyed by `(page, refresh_trigger)`. The
/// trigger is folded into the cache key so post-CRUD code can
/// force a refetch via `refresh_trigger.update(|v| *v += 1)`
/// without learning a separate `client.invalidate(...)` API.
async fn query_jenis_pakaian_dinas_page(
    key: (i32, i32),
) -> Result<PaginatedResponse<JenisPakaianDinas>, AppError> {
    let (page, _trigger) = key;
    fetch_jenis_pakaian_dinas(page, 20).await
}

#[component]
pub fn PakaianDinasJenisList() -> impl IntoView {
    let (page, set_page) = signal(1);
    let (show_form, set_show_form) = signal(false);
    let (form_nama, set_form_nama) = signal(String::new());
    let (form_keterangan, set_form_keterangan) = signal(String::new());
    let (is_loading, set_is_loading) = signal(false);
    let (error_message, set_error_message) = signal(Option::<String>::None);
    let refresh_trigger = RwSignal::new(0);
    // Why a delete was refused (a jenis that campaigns still use); shown above the table.
    let hapus_error = RwSignal::new(Option::<String>::None);
    // The master is the administrator's; the server refuses everyone else, so
    // offering the buttons only ever answered 403.
    let can_admin = crate::features::auth::AuthService::load_session()
        .map(|s| s.is_admin())
        .unwrap_or(false);
    // Admin dan validator pusat mengatur gambar jenis; nama dan keterangannya tetap admin saja.
    let boleh_gambar = crate::features::auth::AuthService::load_session()
        .map(|s| s.is_admin() || s.has_role("validator_pusat"))
        .unwrap_or(false);

    let client: QueryClient = expect_context();
    let data_resource = client.local_resource(query_jenis_pakaian_dinas_page, move || {
        (page.get(), refresh_trigger.get())
    });

    let on_submit = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        set_is_loading.set(true);
        set_error_message.set(None);

        let nama = form_nama.get();
        let keterangan = form_keterangan.get();

        spawn_local(async move {
            let request = CreateJenisPakaianDinasRequest {
                nama,
                deskripsi: if keterangan.is_empty() {
                    None
                } else {
                    Some(keterangan)
                },
                ada_pilihan_hijab: None,
            };

            match create_jenis_pakaian_dinas(request).await {
                Ok(_) => {
                    set_form_nama.set(String::new());
                    set_form_keterangan.set(String::new());
                    set_show_form.set(false);
                    refresh_trigger.update(|v| *v += 1);
                }
                Err(e) => {
                    set_error_message.set(Some(e.user_message()));
                }
            }
            set_is_loading.set(false);
        });
    };

    view! {
        <PageLayout
            title="Jenis pakaian dinas"
            description="Jenis pakaian yang dapat dipilih saat membuat pengajuan"
            actions=Box::new(move || {
                view! {
                    <Show when=move || can_admin && !show_form.get()>
                        <button
                            class="tombol tombol-utama"
                            on:click=move |_| set_show_form.set(true)
                        >
                            <AppIcon icon=PLUS />
                            "Tambah jenis"
                        </button>
                    </Show>
                }
                    .into_any()
            })
        >

            // Create form
            <Show when=move || show_form.get() && can_admin>
                <SectionCard title="Tambah jenis pakaian dinas baru">
                    <Show when=move || error_message.get().is_some()>
                        <div class="pesan pesan-bahaya mb-4">
                            <AppIcon icon=WARNING_CIRCLE />
                            {move || error_message.get()}
                        </div>
                    </Show>

                    <form on:submit=on_submit>
                        <div class="grid grid-cols-1 gap-5 sm:grid-cols-2">
                            <FormField label="Nama jenis">
                                <input
                                    type="text"
                                    class="isian w-full"
                                    placeholder="Contoh: PDH, PDL, Toga"
                                    prop:value=move || form_nama.get()
                                    on:input=move |ev| set_form_nama.set(event_target_value(&ev))
                                    required=true
                                />
                            </FormField>
                            <FormField label="Keterangan">
                                <input
                                    type="text"
                                    class="isian w-full"
                                    placeholder="Keterangan (opsional)"
                                    prop:value=move || form_keterangan.get()
                                    on:input=move |ev| {
                                        set_form_keterangan.set(event_target_value(&ev))
                                    }
                                />
                            </FormField>
                        </div>
                        <div class="mt-5 flex gap-3 border-t border-garis pt-4">
                            <button
                                type="submit"
                                class="tombol tombol-utama"
                                prop:disabled=move || is_loading.get()
                            >
                                {move || if is_loading.get() { "Menyimpan…" } else { "Simpan" }}
                            </button>
                            <button
                                type="button"
                                class="tombol tombol-garis"
                                on:click=move |_| set_show_form.set(false)
                            >
                                "Batal"
                            </button>
                        </div>
                    </form>
                </SectionCard>
            </Show>

            <ActionError message=hapus_error />

            // Data table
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
                                    icon="fas fa-tshirt"
                                    title="Belum ada data"
                                    description="Tekan Tambah jenis untuk menambahkan."
                                />
                            }
                                .into_any()
                        } else {
                            render_jenis_table(
                                response,
                                page,
                                set_page,
                                refresh_trigger,
                                hapus_error,
                                can_admin,
                                boleh_gambar,
                            )
                        }
                    }
                }}
            </Suspense>
        </PageLayout>
    }
}

/// Renders the jenis pakaian dinas table with pagination.
fn render_jenis_table(
    response: PaginatedResponse<JenisPakaianDinas>,
    page: ReadSignal<i32>,
    set_page: WriteSignal<i32>,
    refresh_trigger: RwSignal<i32>,
    hapus_error: RwSignal<Option<String>>,
    can_admin: bool,
    boleh_gambar: bool,
) -> AnyView {
    let PaginatedResponse {
        data,
        page: current_page,
        total,
        total_pages,
        ..
    } = response;
    view! {
        <SectionCard title="Daftar jenis">
            {boleh_gambar.then(|| view! { <PetunjukGambar /> })}
            <div>
                <div class="overflow-x-auto">
                    <table class="tabel">
                        <thead>
                            <tr>
                                <th>
                                    "No"
                                </th>
                                <th>
                                    "Gambar"
                                </th>
                                <th>
                                    "Nama jenis"
                                </th>
                                <th>
                                    "Keterangan"
                                </th>
                                <th>
                                    "Dibuat"
                                </th>
                                <th>
                                    "Aksi"
                                </th>
                            </tr>
                        </thead>
                        <tbody>
                            {data
                                .into_iter()
                                .enumerate()
                                .map(|(idx, item)| {
                                    let item_id = item.id.clone();
                                    let item_id_for_delete = item_id.clone();
                                    // A signal is `Copy`, so the `<Show>` around the delete button can run again.
                                    let id_del = RwSignal::new(item_id_for_delete.clone());
                                    let num = ((page.get() - 1) * 20 + idx as i32 + 1).to_string();
                                    let alt_gambar = format!("Gambar jenis {}", item.nama);
                                    let id_gambar = item.id.clone();
                                    let versi_gambar = item.gambar_versi.clone();
                                    let id_pengelola = item.id.clone();
                                    let ada_gambar = item.gambar_versi.is_some();
                                    let ket = item.deskripsi.unwrap_or_else(|| "-".to_string());
                                    let date = format_tanggal(&item.created_at);
                                    view! {
                                        <tr>
                                            <td class="text-slate-400">{num}</td>
                                            <td>
                                                <div class="flex flex-col items-start gap-1.5">
                                                    <GambarReferensi
                                                        pemilik=PemilikGambar::Jenis
                                                        id=id_gambar
                                                        versi=versi_gambar
                                                        alt=alt_gambar
                                                    />
                                                    {boleh_gambar
                                                        .then(|| {
                                                            view! {
                                                                <PengelolaGambar
                                                                    pemilik=PemilikGambar::Jenis
                                                                    id=id_pengelola
                                                                    ada=ada_gambar
                                                                    on_ubah=Callback::new(move |_: ()| {
                                                                        refresh_trigger.update(|v| *v += 1)
                                                                    })
                                                                />
                                                            }
                                                        })}
                                                </div>
                                            </td>
                                            <td class="font-medium text-slate-50">
                                                {item.nama}
                                            </td>
                                            <td class="text-slate-400">{ket}</td>
                                            <td class="tabular-nums text-slate-400">{date}</td>
                                            <td>
                                                <div class="flex items-center gap-1">
                                                    <a
                                                        href=crate::routes::url::pakaian_spesifikasi(&item_id)
                                                        class="tombol tombol-hantu tombol-ikon"
                                                        title="Lihat spesifikasi"
                                                        aria-label="Lihat spesifikasi"
                                                    >
                                                        <AppIcon icon=LIST />
                                                    </a>
                                                    <Show when=move || can_admin>
                                                    <button
                                                        class="tombol tombol-hantu tombol-ikon text-danger-300"
                                                        title="Hapus"
                                                        aria-label="Hapus"
                                                        on:click=move |_| {
                                                            let id = id_del.get_untracked();
                                                            let confirmed = web_sys::window()
                                                                .and_then(|w| {
                                                                    w.confirm_with_message("Yakin ingin menghapus?").ok()
                                                                })
                                                                .unwrap_or(false);
                                                            if confirmed {
                                                                spawn_local(async move {
                                                                    match delete_jenis_pakaian_dinas(id).await {
                                                                        Ok(_) => {
                                                                            hapus_error.set(None);
                                                                            refresh_trigger.update(|v| *v += 1);
                                                                        }
                                                                        Err(e) => hapus_error.set(Some(e.user_message())),
                                                                    }
                                                                });
                                                            }
                                                        }
                                                    >
                                                        <AppIcon icon=TRASH />
                                                    </button>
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
            </div>

            // Pagination
            <div class="mt-4 flex flex-wrap items-center justify-between gap-3 border-t border-garis pt-4">
                <p class="text-xs text-slate-400">
                    "Halaman " <span class="font-medium text-slate-200">{current_page}</span>
                    " dari " <span class="font-medium text-slate-200">{total_pages}</span> " ("
                    <span class="font-medium text-slate-200">{total}</span> " data)"
                </p>
                <div class="flex gap-2">
                    <button
                        class="tombol tombol-garis tombol-kecil"
                        prop:disabled=move || page.get() <= 1
                        on:click=move |_| set_page.update(|p| *p -= 1)
                    >
                        "Sebelumnya"
                    </button>
                    <button
                        class="tombol tombol-garis tombol-kecil"
                        prop:disabled=move || { page.get() >= total_pages }
                        on:click=move |_| set_page.update(|p| *p += 1)
                    >
                        "Selanjutnya"
                    </button>
                </div>
            </div>
        </SectionCard>
    }.into_any()
}
