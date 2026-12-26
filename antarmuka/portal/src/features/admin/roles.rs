//! Roles Management Page (Admin)
//!
//! Read-only view of the platform's fixed, seeded role model (admin +
//! operator_satker + validator_wilayah + validator_pusat), backed by
//! `GET /api/v1/iam/roles`. Role create/delete was removed with the #45
//! IAM trim — the role set is seeded configuration, and per-user
//! assignment lives on the user detail page ("Pemetaan Peran").
//! REQ-PORTAL-013

use crate::components::feedback::{EmptyPanel, ErrorBanner, LoadingPanel};
use crate::components::layout::{KepalaHalaman, MainLayout, RemahAdmin};
use crate::utils::app_state::{use_api_client, use_main_layout_session_and_logout};
use crate::utils::async_load::load_vec_once;
use crate::utils::authenc_api::RoleInfo;
use leptos::prelude::*;

/// Roles management page
#[component]
pub fn RolesManagementPage() -> impl IntoView {
    let api = use_api_client();

    let (roles, set_roles) = signal(Vec::<RoleInfo>::new());
    let (loading, set_loading) = signal(true);
    let (error, set_error) = signal(Option::<String>::None);

    {
        let api = api.clone();
        Effect::new(move || {
            let api = api.clone();
            load_vec_once(
                move || {
                    let api = api.clone();
                    async move { api.iam_list_roles().await }
                },
                set_roles,
                set_error,
                set_loading,
                "Gagal memuat peran",
            );
        });
    }

    let (session, on_logout) = use_main_layout_session_and_logout();

    view! {
        <MainLayout user_session=session.clone() on_logout=on_logout>
            <RemahAdmin halaman="Peran" />
            <KepalaHalaman
                judul="Manajemen peran & hak akses"
                keterangan="Peran sudah ditetapkan sistem. Penetapan peran per pengguna dilakukan dari halaman detail pengguna."
            />

            {move || error.get().map(|msg| view! { <ErrorBanner message=msg /> })}

            <Show
                when=move || !loading.get()
                fallback=|| view! { <LoadingPanel message="Memuat data peran…" /> }
            >
                <div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-4">
                    <For
                        each=move || roles.get()
                        key=|r| r.id.clone()
                        children=move |role| {
                            let perm_count = role.permissions.len();
                            let user_count = role.user_count.unwrap_or(0);
                            view! {
                                <div
                                    class="kartu p-5"
                                    data-role-name=role.name.clone()
                                >
                                    // The label is what a person reads; the identifier is
                                    // what a token carries and a policy names, so both stay
                                    // on screen (it is also the `data-role-name` hook).
                                    <h3 class="text-base font-semibold text-slate-50">
                                        {lib_core::authz::role_label(&role.name)}
                                    </h3>
                                    <p class="mt-0.5 font-mono text-xs text-slate-500">
                                        {role.name.clone()}
                                    </p>
                                    <p class="mt-3 text-sm leading-6 text-slate-300">
                                        {role
                                            .description
                                            .clone()
                                            .unwrap_or_else(|| "Tanpa deskripsi".to_string())}
                                    </p>
                                    <p class="mt-3 text-xs tabular-nums text-slate-500">
                                        {format!("{user_count} pengguna · {perm_count} izin")}
                                    </p>
                                </div>
                            }
                        }
                    />
                </div>

                <Show when=move || roles.get().is_empty()>
                    <EmptyPanel
                        title="Belum ada peran"
                        message="Data peran belum tersedia."
                    />
                </Show>
            </Show>
        </MainLayout>
    }
}
