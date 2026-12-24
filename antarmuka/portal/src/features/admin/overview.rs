//! Admin Overview / Dashboard Page
//!
//! Summary stats, quick actions, and health indicators for administrators.
//! REQ-PORTAL-016

use crate::components::feedback::{AngkaRingkas, ErrorBanner, LoadingPanel};
use crate::components::layout::{KepalaHalaman, MainLayout};
use crate::routes;
use crate::utils::app_state::{use_api_client, use_main_layout_session_and_logout};
use crate::utils::async_load::load_value_once;
use crate::utils::authenc_api::AdminStats;
use leptos::prelude::*;
use lib_ui::components::charts::format_id;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{CARET_RIGHT, CLOCK_COUNTER_CLOCKWISE, IconData, KEY, SHIELD_CHECK, USERS};

/// Admin overview dashboard
#[component]
pub fn AdminOverviewPage() -> impl IntoView {
    let api = use_api_client();

    let (stats, set_stats) = signal(Option::<AdminStats>::None);
    let (loading, set_loading) = signal(true);
    let (error, set_error) = signal(Option::<String>::None);

    {
        let api = api.clone();
        Effect::new(move || {
            let api = api.clone();
            load_value_once(
                move || {
                    let api = api.clone();
                    async move { api.iam_admin_stats().await.map(Some) }
                },
                set_stats,
                set_error,
                set_loading,
                "Gagal memuat statistik",
            );
        });
    }

    let (session, on_logout) = use_main_layout_session_and_logout();

    view! {
        <MainLayout user_session=session.clone() on_logout=on_logout>
            <KepalaHalaman
                judul="Ringkasan administrasi"
                keterangan="Akun pengguna, peran, aplikasi klien, dan jejak audit."
            />

            {move || error.get().map(|msg| view! { <ErrorBanner message=msg /> })}

            // Stats cards
            <Show
                when=move || !loading.get()
                fallback=|| view! { <LoadingPanel message="Memuat statistik sistem…" /> }
            >
                {move || {
                    stats
                        .get()
                        .map(|s| {
                            view! {
                                <div class="grid grid-cols-2 gap-4 lg:grid-cols-4">
                                    <AngkaRingkas
                                        label="Total pengguna"
                                        value=format_id(s.total_users as f64)
                                    />
                                    <AngkaRingkas
                                        label="Pengguna aktif"
                                        value=format_id(s.active_users as f64)
                                    />
                                    <AngkaRingkas
                                        label="Sesi aktif"
                                        value=format_id(s.active_sessions as f64)
                                    />
                                    <AngkaRingkas
                                        label="Klien OAuth2"
                                        value=format_id(s.total_clients as f64)
                                    />
                                </div>
                            }
                        })
                }}
            </Show>

            // Quick navigation
            <div class="kartu mt-6 divide-y divide-garis">
                <TautanBaris
                    ikon=USERS
                    judul="Manajemen pengguna"
                    keterangan="Buat akun, ubah data, reset kata sandi, atur peran"
                    href=routes::path::ADMIN_USERS
                />
                <TautanBaris
                    ikon=SHIELD_CHECK
                    judul="Peran & hak akses"
                    keterangan="Lihat peran yang tersedia dan siapa yang memakainya"
                    href=routes::path::ADMIN_ROLES
                />
                <TautanBaris
                    ikon=KEY
                    judul="Klien OAuth2"
                    keterangan="Lihat aplikasi yang terdaftar"
                    href=routes::path::ADMIN_CLIENTS
                />
                <TautanBaris
                    ikon=CLOCK_COUNTER_CLOCKWISE
                    judul="Jejak audit"
                    keterangan="Lihat riwayat login dan perubahan akun"
                    href=routes::path::ADMIN_AUDIT
                />
            </div>
        </MainLayout>
    }
}

/// Satu baris tautan: ikon, judul, keterangan, panah. Dipakai di dalam `kartu divide-y`.
#[component]
pub fn TautanBaris(
    ikon: IconData,
    judul: &'static str,
    keterangan: &'static str,
    href: &'static str,
) -> impl IntoView {
    view! {
        <a
            href=href
            class="flex items-center gap-3.5 px-4 py-3 no-underline transition-colors first:rounded-t-xl last:rounded-b-xl hover:bg-surface-muted"
        >
            <span class="inline-flex w-5 shrink-0 justify-center text-slate-500">
                <AppIcon icon=ikon size=18 />
            </span>
            <span class="min-w-0 flex-1">
                <span class="block text-sm font-medium text-slate-50">{judul}</span>
                <span class="block text-sm text-slate-400">{keterangan}</span>
            </span>
            <span class="inline-flex shrink-0 text-slate-500">
                <AppIcon icon=CARET_RIGHT size=14 />
            </span>
        </a>
    }
}
