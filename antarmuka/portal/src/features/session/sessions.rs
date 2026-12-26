//! Active Sessions Page
//!
//! View and manage active login sessions.
//! REQ-PORTAL-008

use crate::components::feedback::{EmptyPanel, ErrorBanner, LoadingPanel, SuccessBanner};
use crate::components::layout::{KepalaHalaman, MainLayout};
use crate::utils::app_state::use_api_client;
use crate::utils::authenc_api::SessionInfo;
use leptos::prelude::*;
use leptos::task::spawn_local;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{DESKTOP, DEVICE_MOBILE};

/// Active sessions management page
#[component]
pub fn SessionsPage() -> impl IntoView {
    let api = use_api_client();

    let (sessions, set_sessions) = signal(Vec::<SessionInfo>::new());
    let (loading, set_loading) = signal(true);
    let (error, set_error) = signal(Option::<String>::None);
    let (success, set_success) = signal(Option::<String>::None);
    let (terminating, set_terminating) = signal(Option::<String>::None);

    // Trigger signal for session termination
    let (terminate_trigger, set_terminate_trigger) = signal(Option::<String>::None);

    // Load sessions on mount
    {
        let api = api.clone();
        Effect::new(move || {
            let api = api.clone();
            spawn_local(async move {
                match api.list_sessions().await {
                    Ok(list) => set_sessions.set(list),
                    Err(e) => set_error.set(Some(format!("Gagal memuat sesi: {}", e))),
                }
                set_loading.set(false);
            });
        });
    }

    // Terminate session effect
    {
        let api = api.clone();
        Effect::new(move || {
            let session_id = terminate_trigger.get();
            if let Some(session_id) = session_id {
                let api = api.clone();
                set_terminating.set(Some(session_id.clone()));
                set_error.set(None);
                set_success.set(None);

                spawn_local(async move {
                    match api.terminate_session(&session_id).await {
                        Ok(()) => {
                            set_sessions.update(|list| list.retain(|s| s.id != session_id));
                            set_success.set(Some("Sesi berhasil dihentikan".to_string()));
                        }
                        Err(e) => set_error.set(Some(format!("Gagal menghentikan sesi: {}", e))),
                    }
                    set_terminating.set(None);
                });
            }
        });
    }

    view! {
        <MainLayout>
            <KepalaHalaman
                judul="Sesi aktif"
                keterangan="Perangkat yang sedang masuk dengan akun Anda. Bila ada yang tidak Anda kenali, hentikan sesinya lalu ubah kata sandi."
            />

            {move || success.get().map(|msg| view! { <SuccessBanner message=msg /> })}
            {move || error.get().map(|msg| view! { <ErrorBanner message=msg /> })}

            <Show
                when=move || !loading.get()
                fallback=|| view! { <LoadingPanel message="Memuat sesi…" /> }
            >
                <Show
                    when=move || !sessions.get().is_empty()
                    fallback=|| {
                        view! {
                            <EmptyPanel
                                title="Tidak ada sesi aktif"
                                message="Sesi yang sedang berjalan akan tampil di sini."
                            />
                        }
                    }
                >
                    <div class="kartu divide-y divide-garis">
                        <For
                            each=move || sessions.get()
                            key=|s| s.id.clone()
                            children=move |session_info| {
                                view! {
                                    <BarisSesi
                                        sesi=session_info
                                        terminating=terminating
                                        set_terminate_trigger=set_terminate_trigger
                                    />
                                }
                            }
                        />
                    </div>
                </Show>
            </Show>
        </MainLayout>
    }
}

#[component]
fn BarisSesi(
    sesi: SessionInfo,
    terminating: ReadSignal<Option<String>>,
    set_terminate_trigger: WriteSignal<Option<String>>,
) -> impl IntoView {
    let sid = sesi.id.clone();
    let sid_proses = sesi.id.clone();
    let is_current = sesi.is_current;
    let perangkat = sesi
        .user_agent
        .as_deref()
        .map(lib_ui::utils::formatters::device_label)
        .unwrap_or_else(|| "Perangkat tidak dikenal".to_string());
    let huruf_kecil = perangkat.to_lowercase();
    let ponsel = ["mobile", "android", "iphone", "tablet", "ipad"]
        .iter()
        .any(|k| huruf_kecil.contains(k));
    let ikon = if ponsel { DEVICE_MOBILE } else { DESKTOP };
    let ip = sesi.ip_address.clone().map(|ip| format!(" · IP {ip}"));
    let sedang_dihentikan =
        Memo::new(move |_| terminating.get().as_deref() == Some(sid_proses.as_str()));

    view! {
        <div data-session-id=sesi.id class="flex flex-wrap items-center gap-x-4 gap-y-3 px-4 py-3.5">
            <span class="inline-flex w-5 shrink-0 justify-center text-slate-500">
                <AppIcon icon=ikon size=20 />
            </span>
            <div class="min-w-0 flex-1">
                <div class="flex flex-wrap items-center gap-2">
                    <h3 class="truncate text-sm font-medium text-slate-50">{perangkat}</h3>
                    {is_current
                        .then(|| {
                            view! { <span class="lencana lencana-baik">"Sesi ini"</span> }
                        })}
                </div>
                <p class="mt-0.5 text-sm tabular-nums text-slate-400">
                    "Aktif terakhir " {lib_ui::utils::format_iso_local(&sesi.last_active)}
                    " · masuk " {lib_ui::utils::format_iso_local(&sesi.created_at)} {ip}
                </p>
            </div>
            {(!is_current)
                .then(|| {
                    view! {
                        <button
                            type="button"
                            on:click=move |_| set_terminate_trigger.set(Some(sid.clone()))
                            disabled=move || sedang_dihentikan.get()
                            class="tombol tombol-garis tombol-kecil"
                        >
                            {move || {
                                if sedang_dihentikan.get() { "Menghentikan…" } else { "Hentikan" }
                            }}
                        </button>
                    }
                })}
        </div>
    }
}
