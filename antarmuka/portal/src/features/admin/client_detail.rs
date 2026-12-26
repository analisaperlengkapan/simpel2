//! Client Detail Page (Admin)
//!
//! Read-only inspection of a single OAuth2/OIDC client, backed by
//! `GET /api/v1/iam/clients/{id}`. The old page mirrored Keycloak's 7-tab
//! console where five tabs were hard-coded "not configured" placeholders
//! and the credentials tab called a regenerate-secret endpoint that was a
//! NotImplemented stub — all removed with the #45 IAM trim. Clients are
//! seeded configuration; their secret never leaves the backend.
//! REQ-PORTAL-017

use crate::components::feedback::{ErrorBanner, LoadingPanel, Rincian};
use crate::components::layout::{MainLayout, RemahAdmin};
use crate::utils::app_state::{use_api_client, use_main_layout_session_and_logout};
use crate::utils::async_load::load_value_once;
use crate::utils::authenc_api::ClientInfo;
use leptos::prelude::*;

/// Client detail page — takes client ID from path
#[component]
pub fn ClientDetailPage() -> impl IntoView {
    let api = use_api_client();

    let params = leptos_router::hooks::use_params_map();
    let client_id = move || params.get().get("id").unwrap_or_default();

    let (client, set_client) = signal(Option::<ClientInfo>::None);
    let (loading, set_loading) = signal(true);
    let (error, set_error) = signal(Option::<String>::None);

    // Load client
    {
        let api = api.clone();
        Effect::new(move || {
            let api = api.clone();
            let cid = client_id();
            load_value_once(
                move || {
                    let api = api.clone();
                    async move { api.iam_get_client(&cid).await.map(Some) }
                },
                set_client,
                set_error,
                set_loading,
                "Gagal memuat detail klien",
            );
        });
    }

    // Derived signals
    let client_name = move || {
        client
            .get()
            .and_then(|c| c.name.clone())
            .unwrap_or_else(|| "Klien tanpa nama".to_string())
    };
    let client_client_id = move || {
        client
            .get()
            .map(|c| c.client_id.clone())
            .unwrap_or_default()
    };
    let client_type = move || {
        client
            .get()
            .map(|c| c.client_type.clone())
            .unwrap_or_default()
    };
    let client_enabled = move || client.get().map(|c| c.enabled).unwrap_or(false);
    let client_created = move || {
        lib_ui::utils::format_iso_local(
            &client
                .get()
                .map(|c| c.created_at.clone())
                .unwrap_or_default(),
        )
    };
    let client_uris = move || {
        client
            .get()
            .map(|c| c.redirect_uris.clone())
            .unwrap_or_default()
    };
    let client_id_display = move || client.get().map(|c| c.id.clone()).unwrap_or_default();

    let (session, on_logout) = use_main_layout_session_and_logout();

    view! {
        <MainLayout user_session=session.clone() on_logout=on_logout>
            <RemahAdmin halaman="Detail klien" induk=("Klien OAuth2", "/portal/admin/clients") />
            {move || error.get().map(|msg| view! { <ErrorBanner message=msg /> })}

            <Show
                when=move || !loading.get()
                fallback=|| view! { <LoadingPanel message="Memuat detail klien…" /> }
            >
                <Show when=move || client.get().is_some()>
                    <div class="mb-6 flex flex-wrap items-center gap-3">
                        <h1 class="text-xl font-semibold text-slate-50">{client_name}</h1>
                        {move || {
                            if client_enabled() {
                                view! { <span class="lencana lencana-baik">"Aktif"</span> }
                            } else {
                                view! { <span class="lencana lencana-bahaya">"Nonaktif"</span> }
                            }
                        }}
                    </div>

                    <section class="max-w-3xl">
                        <h2 class="mb-3 text-base font-semibold text-slate-50">
                            "Konfigurasi klien"
                        </h2>
                        <dl class="kartu divide-y divide-garis text-sm">
                            <Rincian label="ID klien">
                                <code class="font-mono">{client_client_id}</code>
                            </Rincian>
                            <Rincian label="Tipe">{client_type}</Rincian>
                            <Rincian label="Dibuat">{client_created}</Rincian>
                            <Rincian label="ID internal">
                                <code class="break-all font-mono text-slate-300">{client_id_display}</code>
                            </Rincian>
                            <Rincian label="Alamat kembali setelah masuk">
                                {move || {
                                    let uris = client_uris();
                                    if uris.is_empty() {
                                        view! {
                                            <span class="text-slate-400">"Belum ada alamat terdaftar"</span>
                                        }
                                            .into_any()
                                    } else {
                                        view! {
                                            <ul class="space-y-1">
                                                {uris
                                                    .into_iter()
                                                    .map(|uri| {
                                                        view! {
                                                            <li class="break-all font-mono">{uri}</li>
                                                        }
                                                    })
                                                    .collect_view()}
                                            </ul>
                                        }
                                            .into_any()
                                    }
                                }}
                            </Rincian>
                        </dl>
                        <p class="mt-3 text-sm text-slate-400">
                            "Klien didaftarkan lewat migrasi, jadi hanya bisa dilihat di sini. Rahasia klien tidak pernah ditampilkan."
                        </p>
                    </section>
                </Show>
            </Show>
        </MainLayout>
    }
}
