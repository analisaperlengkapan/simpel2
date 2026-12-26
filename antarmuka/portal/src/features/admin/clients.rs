//! OAuth2 Clients Management Page (Admin)
//!
//! Manage OAuth2/OIDC client applications.
//! REQ-PORTAL-012

use crate::components::feedback::{EmptyPanel, ErrorBanner, LoadingPanel};
use crate::components::layout::{KepalaHalaman, MainLayout, RemahAdmin};
use crate::utils::app_state::{use_api_client, use_main_layout_session_and_logout};
use crate::utils::async_load::load_vec_once;
use crate::utils::authenc_api::ClientInfo;
use leptos::prelude::*;
use lib_ui::components::data_table::{BarisTabel, TableSearch, TableToolbar, search_haystack};

/// OAuth2 clients management page
#[component]
pub fn ClientsManagementPage() -> impl IntoView {
    let api = use_api_client();

    let (clients, set_clients) = signal(Vec::<ClientInfo>::new());
    let (loading, set_loading) = signal(true);
    let (error, set_error) = signal(Option::<String>::None);
    let pencarian = TableSearch::new();

    {
        let api = api.clone();
        Effect::new(move || {
            let api = api.clone();
            load_vec_once(
                move || {
                    let api = api.clone();
                    async move { api.iam_list_clients().await }
                },
                set_clients,
                set_error,
                set_loading,
                "Gagal memuat klien",
            );
        });
    }

    let (session, on_logout) = use_main_layout_session_and_logout();

    view! {
        <MainLayout user_session=session.clone() on_logout=on_logout>
            <RemahAdmin halaman="Klien OAuth2" />
            <KepalaHalaman
                judul="Manajemen klien OAuth2"
                keterangan="Aplikasi yang masuk lewat akun Portal."
            />

            {move || error.get().map(|msg| view! { <ErrorBanner message=msg /> })}

            <Show
                when=move || !loading.get()
                fallback=|| view! { <LoadingPanel message="Memuat data klien…" /> }
            >
                {move || {
                    let daftar = clients.get();
                    if daftar.is_empty() {
                        view! {
                            <EmptyPanel
                                title="Belum ada klien OAuth2"
                                message="Aplikasi yang didaftarkan akan tampil di sini."
                            />
                        }
                            .into_any()
                    } else {
                        tabel_klien(daftar, pencarian).into_any()
                    }
                }}
            </Show>
        </MainLayout>
    }
}

const KOLOM: [&str; 5] = ["ID klien", "Nama", "Tipe", "Status", "Alamat kembali"];

fn status_klien(aktif: bool) -> &'static str {
    if aktif { "Aktif" } else { "Nonaktif" }
}

fn baris_klien(c: &ClientInfo) -> BarisTabel {
    let nama = c.name.clone().unwrap_or_default();
    BarisTabel::new(
        search_haystack([Some(c.client_id.as_str()), Some(nama.as_str())]),
        [
            c.client_id.clone(),
            nama.clone(),
            c.client_type.clone(),
            status_klien(c.enabled).to_string(),
            c.redirect_uris.join(", "),
        ],
    )
}

fn tabel_klien(daftar: Vec<ClientInfo>, pencarian: TableSearch) -> impl IntoView {
    let baris: Vec<BarisTabel> = daftar.iter().map(baris_klien).collect();
    let bahan: Vec<String> = baris.iter().map(|b| b.bahan.clone()).collect();
    view! {
        <div class="space-y-3">
            <TableToolbar
                search=pencarian
                judul="Klien OAuth2"
                kolom=KOLOM.map(str::to_string).to_vec()
                baris=baris
                placeholder="Cari ID atau nama klien"
                noun="klien"
                testid_cari="klien-cari"
                testid_ekspor="klien-ekspor"
            />
            <div class="kartu overflow-x-auto">
                <table class="tabel">
                    <thead>
                        <tr>
                            {KOLOM
                                .into_iter()
                                .map(|k| view! { <th scope="col">{k}</th> })
                                .collect_view()}
                        </tr>
                    </thead>
                    <tbody>
                        {daftar
                            .into_iter()
                            .zip(bahan)
                            .map(|(client, bahan)| {
                                let cocok = pencarian.row_matches(bahan);
                                let alamat = client.redirect_uris.join(", ");
                                view! {
                                    <tr class:hidden=move || !cocok.get()>
                                        <td>
                                            <a
                                                href=format!("/portal/admin/clients/{}", client.id)
                                                class="tautan font-mono"
                                            >
                                                {client.client_id}
                                            </a>
                                        </td>
                                        <td>{client.name.unwrap_or_default()}</td>
                                        <td>{client.client_type}</td>
                                        <td>
                                            <span class=if client.enabled {
                                                "lencana lencana-baik"
                                            } else {
                                                "lencana"
                                            }>{status_klien(client.enabled)}</span>
                                        </td>
                                        <td
                                            class="max-w-xs truncate text-slate-400"
                                            title=alamat.clone()
                                        >
                                            {alamat.clone()}
                                        </td>
                                    </tr>
                                }
                            })
                            .collect_view()}
                    </tbody>
                </table>
            </div>
        </div>
    }
}
