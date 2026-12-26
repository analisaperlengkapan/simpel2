//! Profile page - User profile with data from /api/v1/auth/me

use crate::components::feedback::{LoadingPanel, Rincian};
use crate::components::layout::{KepalaHalaman, MainLayout};
use crate::features::auth::AuthService;
use crate::routes;
use leptos::prelude::*;
use leptos_fetch::QueryClient;
use lib_ui::components::{Avatar, AvatarSize, foto_pegawai_url};
use serde::Deserialize;

/// `()`-keyed wrapper around `fetch_profile` so the profile page,
/// the navbar header, and any future consumer of /me share a
/// single in-flight request and a single cached payload.
pub(crate) async fn query_profile(_: ()) -> Result<ProfileData, String> {
    fetch_profile().await
}

/// Profile response from /api/v1/auth/me
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct ProfileData {
    #[allow(dead_code)]
    id: String,
    username: String,
    email: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    nip: Option<String>,
    #[serde(default)]
    nama: Option<String>,
    #[serde(default)]
    jabatan: Option<String>,
    #[serde(default)]
    phone: Option<String>,
    #[allow(dead_code)]
    #[serde(default)]
    satker_code: Option<String>,
    #[serde(default)]
    satuan_kerja: Option<String>,
    /// MySIMKARI photo file name, resolved by authenc from integrasi at read
    /// time. `#[serde(default)]` because a user with no NIP has no photo and
    /// authenc omits the field entirely.
    #[serde(default)]
    foto: Option<String>,
    role: String,
    #[serde(default)]
    email_verified: bool,
    #[serde(default)]
    mfa_enabled: bool,
    #[allow(dead_code)]
    #[serde(default)]
    require_password_change: bool,
}

async fn fetch_profile() -> Result<ProfileData, String> {
    let token = AuthService::get_token().ok_or("Tidak terautentikasi")?;

    #[cfg(target_arch = "wasm32")]
    {
        let origin = web_sys::window()
            .and_then(|w| w.location().origin().ok())
            .unwrap_or_else(|| "http://localhost:8080".to_string());
        let url = format!("{}/api/v1/auth/me", origin);

        let resp = gloo_net::http::Request::get(&url)
            .header("Authorization", &format!("Bearer {}", token))
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if !resp.ok() {
            return Err(format!("Gagal memuat profil ({})", resp.status()));
        }

        resp.json::<ProfileData>().await.map_err(|e| e.to_string())
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = token;
        Err("Profile fetch not supported outside WASM".into())
    }
}

/// The signed-in employee's MySIMKARI photo, falling back to their initials.
///
/// Mounted by both the profile header and the navbar. It reads the SAME
/// `()`-keyed `/me` query they already share, so putting the photo in the
/// navbar costs no extra request — and the URL is built by
/// `lib_ui::foto_pegawai_url`, the one place that knows the media host (which
/// is also where `check-csp-allows-referenced-hosts.py` derives the CSP
/// allow-list from).
#[component]
pub(crate) fn PegawaiAvatar(
    /// Rendered size; the navbar uses a small circle, the profile header a
    /// large one.
    #[prop(default = AvatarSize::Medium)]
    size: AvatarSize,
    /// Extra classes for the circle.
    #[prop(optional, into)]
    class: Option<String>,
) -> impl IntoView {
    let client: QueryClient = expect_context();
    let profile = client.local_resource(query_profile, || ());
    let class = StoredValue::new(class.unwrap_or_default());

    view! {
        <Suspense fallback=move || {
            view! {
                <Avatar
                    name="".to_string()
                    size=size
                    class=class.get_value()
                />
            }
        }>
            {move || {
                let (foto, nama) = profile
                    .get()
                    .and_then(|r| r.ok())
                    .map(|d| {
                        let nama = d
                            .nama
                            .clone()
                            .or(d.name.clone())
                            .unwrap_or_else(|| d.username.clone());
                        (d.foto.clone(), nama)
                    })
                    .unwrap_or((None, String::new()));

                view! {
                    <Avatar
                        src=foto_pegawai_url(foto.as_deref()).unwrap_or_default()
                        name=nama
                        size=size
                        class=class.get_value()
                    />
                }
            }}
        </Suspense>
    }
}

#[component]
pub fn ProfilePage() -> impl IntoView {
    let client: QueryClient = expect_context();
    let profile = client.local_resource(query_profile, || ());

    view! {
        <MainLayout>
            <KepalaHalaman
                judul="Profil pengguna"
                keterangan="Data akun dan kepegawaian Anda. Data kepegawaian berasal dari MySIMKARI."
            />
            <Suspense fallback=|| view! { <LoadingPanel message="Memuat profil…" /> }>
                {move || {
                    profile
                        .get()
                        .map(|result| match result {
                            Ok(data) => isi_profil(data).into_any(),
                            Err(err) => {
                                view! {
                                    <p class="pesan pesan-bahaya" role="alert">
                                        {format!("Profil tidak dapat dimuat: {err}")}
                                    </p>
                                }
                                    .into_any()
                            }
                        })
                }}
            </Suspense>
        </MainLayout>
    }
}

fn isi_profil(data: ProfileData) -> impl IntoView {
    let nama = data
        .nama
        .clone()
        .or(data.name.clone())
        .unwrap_or_else(|| data.username.clone());
    let nip = data.nip.clone().unwrap_or_else(|| data.username.clone());
    let atau_strip = |v: Option<String>| {
        v.filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| "—".to_string())
    };

    view! {
        <div class="max-w-3xl space-y-8">
            <section class="kartu flex items-center gap-4 p-4 sm:p-5">
                <PegawaiAvatar size=AvatarSize::XLarge />
                <div class="min-w-0">
                    <p class="truncate text-lg font-semibold text-slate-50">{nama.clone()}</p>
                    <p class="mt-0.5 text-sm tabular-nums text-slate-400">"NIP " {nip.clone()}</p>
                </div>
            </section>

            <BagianProfil judul="Kepegawaian">
                <Rincian label="Nama lengkap">{nama}</Rincian>
                <Rincian label="NIP">
                    <span class="tabular-nums">{nip}</span>
                </Rincian>
                <Rincian label="Jabatan">{atau_strip(data.jabatan)}</Rincian>
                <Rincian label="Satuan kerja">{atau_strip(data.satuan_kerja)}</Rincian>
            </BagianProfil>

            <BagianProfil judul="Akun">
                <Rincian label="Email">
                    <span class="flex flex-wrap items-center gap-x-2 gap-y-1">
                        <span class="min-w-0 break-all">{data.email}</span>
                        {if data.email_verified {
                            view! { <span class="lencana lencana-baik">"Terverifikasi"</span> }
                        } else {
                            view! { <span class="lencana lencana-awas">"Belum terverifikasi"</span> }
                        }}
                    </span>
                </Rincian>
                <Rincian label="Telepon">{atau_strip(data.phone)}</Rincian>
                <Rincian label="Peran">
                    {lib_core::auth::UserRole::from_string(&data.role).display_name()}
                </Rincian>
                <Rincian label="Verifikasi dua langkah (MFA)">
                    {if data.mfa_enabled {
                        view! { <span class="lencana lencana-baik">"Aktif"</span> }
                    } else {
                        view! { <span class="lencana lencana-awas">"Belum aktif"</span> }
                    }}
                </Rincian>
            </BagianProfil>

            <p class="text-sm text-slate-400">
                "Kata sandi, MFA, dan passkey diatur di "
                <a href=routes::path::SETTINGS class="tautan">
                    "Pengaturan"
                </a> "."
            </p>
        </div>
    }
}

#[component]
fn BagianProfil(judul: &'static str, children: Children) -> impl IntoView {
    view! {
        <section>
            <h2 class="mb-3 text-base font-semibold text-slate-50">{judul}</h2>
            <dl class="kartu divide-y divide-garis">{children()}</dl>
        </section>
    }
}
