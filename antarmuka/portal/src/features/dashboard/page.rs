//! Dashboard page - Main user dashboard after login
//!
//! Shows real data from /api/v1/iam/admin/stats (admin) or user session info.

use crate::components::feedback::{AngkaRingkas, LoadingPanel};
use crate::components::layout::{KepalaHalaman, MainLayout};
use crate::features::apps::DaftarAplikasi;
use crate::features::auth::{AuthService, UserSession};
use crate::features::microfrontends::MicrofrontendRegistry;
use crate::features::profile::page::PegawaiAvatar;
use crate::routes;
use leptos::prelude::*;
use leptos_fetch::QueryClient;
use lib_ui::components::AvatarSize;
use lib_ui::components::charts::format_id;
use serde::{Deserialize, Serialize};

/// Admin-stats query — keyed by `is_admin: bool` so the non-admin
/// path resolves to `None` instantly without hitting the network,
/// and a single cache slot serves any admin user that opens the
/// dashboard.
async fn query_admin_stats(is_admin: bool) -> Option<AdminStats> {
    if is_admin {
        fetch_admin_stats().await.ok()
    } else {
        None
    }
}

/// `()`-keyed wrapper around `fetch_me()` so the dashboard, the
/// profile page, and any future consumer of /me share a single
/// in-flight request and a single cached payload.
async fn query_me(_: ()) -> Option<MeResponse> {
    fetch_me().await.ok()
}

// ============================================================================
// API DATA STRUCTURES (matching real backend responses)
// ============================================================================

/// Admin stats from /api/v1/iam/admin/stats
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AdminStats {
    #[serde(default)]
    pub total_users: i64,
    #[serde(default)]
    pub active_users: i64,
    #[serde(default)]
    pub total_sessions: i64,
    #[serde(default)]
    pub active_sessions: i64,
    #[serde(default)]
    pub total_realms: i64,
    #[serde(default)]
    pub total_policies: i64,
    #[serde(default)]
    pub security_events_today: i64,
    #[serde(default)]
    pub failed_login_attempts: i64,
}

/// Profile from /api/v1/auth/me
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct MeResponse {
    #[serde(default)]
    id: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    role: String,
    #[serde(default)]
    mfa_enabled: bool,
    #[serde(default)]
    email_verified: bool,
}

async fn fetch_admin_stats() -> Result<AdminStats, String> {
    let token = AuthService::get_token().ok_or("Not authenticated")?;
    let resp = gloo_net::http::Request::get("/api/v1/iam/admin/stats")
        .header("Authorization", &format!("Bearer {}", token))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(format!("HTTP {}", resp.status()));
    }
    resp.json::<AdminStats>().await.map_err(|e| e.to_string())
}

async fn fetch_me() -> Result<MeResponse, String> {
    let token = AuthService::get_token().ok_or("Not authenticated")?;
    let resp = gloo_net::http::Request::get("/api/v1/auth/me")
        .header("Authorization", &format!("Bearer {}", token))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(format!("HTTP {}", resp.status()));
    }
    resp.json::<MeResponse>().await.map_err(|e| e.to_string())
}

/// Dashboard page component — reads session from context
#[component]
pub fn DashboardPage() -> impl IntoView {
    let user_session = use_context::<ReadSignal<Option<UserSession>>>()
        .and_then(|sig| sig.get_untracked())
        .unwrap_or_default();
    let is_admin = user_session.can_administer_iam();
    let client: QueryClient = expect_context();
    let admin_stats = client.local_resource(query_admin_stats, move || is_admin);
    let me_data = client.local_resource(query_me, || ());

    let nip = user_session.nip.clone().filter(|n| !n.trim().is_empty());
    let jabatan = user_session
        .jabatan
        .clone()
        .filter(|j| !j.trim().is_empty());

    let aplikasi: Vec<_> = MicrofrontendRegistry::get_all_apps()
        .into_iter()
        .filter(|a| a.status.is_available())
        .collect();

    view! {
        <MainLayout>
            <KepalaHalaman judul="Dasbor" />

            <div class="space-y-8">
                <section class="kartu flex flex-wrap items-center gap-4 p-4 sm:p-5">
                    <PegawaiAvatar size=AvatarSize::Large />
                    <div class="min-w-0 flex-1">
                        <p class="truncate text-base font-semibold text-slate-50">
                            {user_session.name.clone()}
                        </p>
                        <p class="mt-0.5 text-sm text-slate-400">
                            {user_session.role.display_name()}
                            {jabatan.map(|j| format!(" · {j}"))}
                            {nip.map(|n| format!(" · NIP {n}"))}
                        </p>
                    </div>
                    <a href=routes::path::PROFILE class="tombol tombol-garis">
                        "Lihat profil"
                    </a>
                </section>

                <section>
                    <JudulBagian label="Aplikasi" />
                    <DaftarAplikasi aplikasi=aplikasi />
                </section>

                <section>
                    <JudulBagian label="Ringkasan akun" />
                    <Suspense fallback=|| view! { <LoadingPanel message="Memuat data akun…" /> }>
                        {move || {
                            me_data
                                .get()
                                .map(|me_opt| match me_opt {
                                    Some(me) => ringkasan_akun(me).into_any(),
                                    None => {
                                        view! {
                                            <p class="pesan pesan-awas">
                                                "Data akun tidak dapat dimuat. Muat ulang halaman untuk mencoba lagi."
                                            </p>
                                        }
                                            .into_any()
                                    }
                                })
                        }}
                    </Suspense>
                </section>

                {is_admin
                    .then(|| {
                        view! {
                            <section>
                                <JudulBagian label="Statistik sistem" />
                                <Suspense fallback=|| {
                                    view! { <LoadingPanel message="Memuat statistik sistem…" /> }
                                }>
                                    {move || {
                                        admin_stats
                                            .get()
                                            .map(|stats| match stats {
                                                Some(stats) => statistik_sistem(&stats).into_any(),
                                                None => {
                                                    view! {
                                                        <p class="pesan pesan-awas">
                                                            "Statistik tidak dapat dimuat. Muat ulang halaman untuk mencoba lagi."
                                                        </p>
                                                    }
                                                        .into_any()
                                                }
                                            })
                                    }}
                                </Suspense>
                            </section>
                        }
                    })}
            </div>
        </MainLayout>
    }
}

#[component]
fn JudulBagian(label: &'static str) -> impl IntoView {
    view! { <h2 class="mb-3 text-base font-semibold text-slate-50">{label}</h2> }
}

/// Email, verifikasi, dan MFA. Yang belum beres membawa tautan ke tempat membereskannya.
fn ringkasan_akun(me: MeResponse) -> impl IntoView {
    view! {
        <dl class="kartu divide-y divide-garis text-sm">
            <div class="flex flex-wrap items-center justify-between gap-x-6 gap-y-1 px-4 py-3">
                <dt class="text-slate-400">"Email"</dt>
                <dd class="flex flex-wrap items-center gap-2 text-slate-50">
                    {me.email}
                    {if me.email_verified {
                        view! { <span class="lencana lencana-baik">"Terverifikasi"</span> }
                    } else {
                        view! { <span class="lencana lencana-awas">"Belum terverifikasi"</span> }
                    }}
                </dd>
            </div>
            <div class="flex flex-wrap items-center justify-between gap-x-6 gap-y-1 px-4 py-3">
                <dt class="text-slate-400">"Verifikasi dua langkah (MFA)"</dt>
                <dd class="flex items-center gap-3">
                    {if me.mfa_enabled {
                        view! { <span class="lencana lencana-baik">"Aktif"</span> }.into_any()
                    } else {
                        view! {
                            <span class="lencana lencana-awas">"Belum aktif"</span>
                            <a href=routes::path::SETTINGS class="tautan">
                                "Aktifkan"
                            </a>
                        }
                            .into_any()
                    }}
                </dd>
            </div>
        </dl>
    }
}

fn statistik_sistem(stats: &AdminStats) -> impl IntoView {
    let angka = |n: i64| format_id(n as f64);
    view! {
        <div class="grid grid-cols-2 gap-4 lg:grid-cols-4">
            <AngkaRingkas label="Total pengguna" value=angka(stats.total_users) />
            <AngkaRingkas label="Pengguna aktif" value=angka(stats.active_users) />
            <AngkaRingkas label="Sesi aktif" value=angka(stats.active_sessions) />
            <AngkaRingkas label="Total realm" value=angka(stats.total_realms) />
            {(stats.security_events_today > 0 || stats.failed_login_attempts > 0)
                .then(|| {
                    view! {
                        <AngkaRingkas
                            label="Peristiwa keamanan hari ini"
                            value=angka(stats.security_events_today)
                        />
                        <AngkaRingkas
                            label="Login gagal"
                            value=angka(stats.failed_login_attempts)
                        />
                    }
                })}
        </div>
    }
}
