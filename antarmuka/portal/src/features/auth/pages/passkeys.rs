//! Passkeys Management Page (MANDATORY)
//!
//! Allows users to view, add, delete, and rename their WebAuthn passkeys.
//! This is a PRIMARY authentication method per REQ-PORTAL-009 / REQ-WEBAUTHN-003.

use crate::components::feedback::{EmptyPanel, ErrorBanner, LoadingPanel, Pemutar, SuccessBanner};
use crate::components::layout::{KepalaHalaman, MainLayout};
use crate::utils::app_state::use_api_client;
use crate::utils::authenc_api::{PasskeyInfo, UpdatePasskeyRequest};
use crate::utils::webauthn;
use leptos::prelude::*;
use leptos::task::spawn_local;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{FINGERPRINT, KEY, PLUS};

/// Passkeys management page
#[component]
pub fn PasskeysPage() -> impl IntoView {
    let api = use_api_client();

    let (passkeys, set_passkeys) = signal(Vec::<PasskeyInfo>::new());
    let (loading, set_loading) = signal(true);
    let (error, set_error) = signal(Option::<String>::None);
    let (registering, set_registering) = signal(false);
    let (editing_id, set_editing_id) = signal(Option::<String>::None);
    let (edit_nickname, set_edit_nickname) = signal(String::new());
    let (success_msg, set_success_msg) = signal(Option::<String>::None);
    let (confirm_delete, set_confirm_delete) = signal(Option::<String>::None);

    let webauthn_supported = webauthn::is_webauthn_supported();

    // Trigger signals to replace closures that cause FnOnce issues
    let (register_trigger, set_register_trigger) = signal(0u32);
    let (delete_trigger, set_delete_trigger) = signal(Option::<String>::None);
    let (save_nick_trigger, set_save_nick_trigger) = signal(Option::<String>::None);

    // Load passkeys
    let api_load = api.clone();
    let load_passkeys = move || {
        let api = api_load.clone();
        spawn_local(async move {
            set_loading.set(true);
            set_error.set(None);
            match api.webauthn_list_credentials().await {
                Ok(creds) => set_passkeys.set(creds),
                Err(e) => set_error.set(Some(format!("Gagal memuat passkey: {}", e))),
            }
            set_loading.set(false);
        });
    };

    // Initial load
    load_passkeys();

    // Register effect - triggered by register_trigger signal
    {
        let api = api.clone();
        let reload = load_passkeys.clone();
        Effect::new(move || {
            let count = register_trigger.get();
            if count == 0 {
                return;
            } // skip initial
            let api = api.clone();
            let reload = reload.clone();
            set_registering.set(true);
            set_error.set(None);
            set_success_msg.set(None);

            spawn_local(async move {
                match api.webauthn_register_start().await {
                    Ok(start_resp) => {
                        // Pass challenge to browser WebAuthn API
                        match webauthn::create_credential(&start_resp.challenge).await {
                            Ok(credential) => {
                                // Send session_id + credential to finish endpoint
                                match api
                                    .webauthn_register_finish(&start_resp.session_id, &credential)
                                    .await
                                {
                                    Ok(()) => {
                                        set_success_msg.set(Some(
                                            "Passkey baru berhasil didaftarkan!".to_string(),
                                        ));
                                        reload();
                                    }
                                    Err(e) => {
                                        set_error.set(Some(format!(
                                            "Gagal mendaftarkan passkey: {}",
                                            e
                                        )));
                                    }
                                }
                            }
                            Err(e) => {
                                set_error.set(Some(format!("Pendaftaran dibatalkan: {}", e)));
                            }
                        }
                    }
                    Err(e) => {
                        set_error.set(Some(format!("Gagal memulai pendaftaran: {}", e)));
                    }
                }
                set_registering.set(false);
            });
        });
    }

    // Delete effect - triggered by delete_trigger signal
    {
        let api = api.clone();
        let reload = load_passkeys.clone();
        Effect::new(move || {
            let id = delete_trigger.get();
            if let Some(id) = id {
                let api = api.clone();
                let reload = reload.clone();
                set_confirm_delete.set(None);
                set_error.set(None);

                spawn_local(async move {
                    match api.webauthn_delete_credential(&id).await {
                        Ok(()) => {
                            set_success_msg.set(Some("Passkey berhasil dihapus".to_string()));
                            reload();
                        }
                        Err(e) => set_error.set(Some(format!("Gagal menghapus passkey: {}", e))),
                    }
                });
            }
        });
    }

    // Save nickname effect - triggered by save_nick_trigger signal
    {
        let api = api.clone();
        let reload = load_passkeys.clone();
        Effect::new(move || {
            let id = save_nick_trigger.get();
            if let Some(id) = id {
                let api = api.clone();
                let reload = reload.clone();
                let nickname = edit_nickname.get();
                set_editing_id.set(None);
                set_error.set(None);

                spawn_local(async move {
                    match api
                        .webauthn_update_credential(&id, &UpdatePasskeyRequest { nickname })
                        .await
                    {
                        Ok(()) => {
                            set_success_msg
                                .set(Some("Nama passkey berhasil diperbarui".to_string()));
                            reload();
                        }
                        Err(e) => set_error.set(Some(format!("Gagal memperbarui nama: {}", e))),
                    }
                });
            }
        });
    }

    let tambah = move |_| set_register_trigger.set(register_trigger.get() + 1);
    let label_tambah = move || {
        if registering.get() {
            view! {
                <Pemutar />
                "Mendaftarkan…"
            }
            .into_any()
        } else {
            view! {
                <AppIcon icon=PLUS />
                "Tambah passkey"
            }
            .into_any()
        }
    };

    view! {
        <MainLayout>
            <KepalaHalaman
                judul="Kelola passkey"
                keterangan="Masuk tanpa kata sandi, dengan sidik jari, wajah, PIN perangkat, atau kunci keamanan."
            >
                {webauthn_supported
                    .then(|| {
                        view! {
                            <button
                                type="button"
                                on:click=tambah
                                disabled=registering
                                class="tombol tombol-utama"
                            >
                                {label_tambah}
                            </button>
                        }
                    })}
            </KepalaHalaman>

            {(!webauthn_supported)
                .then(|| {
                    view! {
                        <p class="pesan pesan-awas mb-4">
                            "Peramban ini tidak mendukung passkey. Gunakan Chrome, Edge, Firefox, atau Safari versi terbaru."
                        </p>
                    }
                })}
            {move || success_msg.get().map(|msg| view! { <SuccessBanner message=msg /> })}
            {move || error.get().map(|msg| view! { <ErrorBanner message=msg /> })}

            {move || {
                if loading.get() {
                    return view! { <LoadingPanel message="Memuat passkey…" /> }.into_any();
                }
                let daftar = passkeys.get();
                if daftar.is_empty() {
                    return view! {
                        <EmptyPanel
                            title="Belum ada passkey"
                            message="Tambahkan passkey di perangkat yang Anda pakai sehari-hari."
                        />
                    }
                        .into_any();
                }
                view! {
                    <div class="kartu divide-y divide-garis">
                        {daftar
                            .into_iter()
                            .map(|pk| {
                                view! {
                                    <BarisPasskey
                                        pk=pk
                                        editing_id=editing_id
                                        set_editing_id=set_editing_id
                                        edit_nickname=edit_nickname
                                        set_edit_nickname=set_edit_nickname
                                        simpan=Callback::new(move |id| {
                                            set_save_nick_trigger.set(Some(id))
                                        })
                                        hapus=Callback::new(move |id| {
                                            set_confirm_delete.set(Some(id))
                                        })
                                    />
                                }
                            })
                            .collect_view()}
                    </div>
                }
                    .into_any()
            }}

            <p class="mt-5 max-w-2xl text-sm text-slate-400">
                "Daftarkan sedikitnya dua passkey, misalnya di komputer kantor dan di ponsel, supaya Anda tetap bisa masuk bila salah satunya hilang."
            </p>

            {move || {
                confirm_delete
                    .get()
                    .map(|id| {
                        view! {
                            <div class="tirai">
                                <div
                                    class="dialog max-w-sm"
                                    role="alertdialog"
                                    aria-modal="true"
                                    aria-labelledby="hapus-passkey-judul"
                                >
                                    <h2
                                        id="hapus-passkey-judul"
                                        class="text-base font-semibold text-slate-50"
                                    >
                                        "Hapus passkey ini?"
                                    </h2>
                                    <p class="mt-2 text-sm text-slate-300">
                                        "Perangkat itu tidak bisa lagi dipakai masuk. Tindakan ini tidak dapat dibatalkan."
                                    </p>
                                    <div class="mt-5 flex justify-end gap-2">
                                        <button
                                            type="button"
                                            on:click=move |_| set_confirm_delete.set(None)
                                            class="tombol tombol-garis"
                                        >
                                            "Batal"
                                        </button>
                                        <button
                                            type="button"
                                            on:click=move |_| set_delete_trigger.set(Some(id.clone()))
                                            class="tombol tombol-bahaya"
                                        >
                                            "Hapus"
                                        </button>
                                    </div>
                                </div>
                            </div>
                        }
                    })
            }}
        </MainLayout>
    }
}

/// Satu passkey: namanya (bisa diubah di tempat), jenis, dan kapan terakhir dipakai.
#[component]
fn BarisPasskey(
    pk: PasskeyInfo,
    editing_id: ReadSignal<Option<String>>,
    set_editing_id: WriteSignal<Option<String>>,
    edit_nickname: ReadSignal<String>,
    set_edit_nickname: WriteSignal<String>,
    simpan: Callback<String>,
    hapus: Callback<String>,
) -> impl IntoView {
    let id = StoredValue::new(pk.id.clone());
    let nama = StoredValue::new(pk.nickname.clone().unwrap_or_else(|| "Passkey".to_string()));
    let sedang_diubah = Memo::new(move |_| editing_id.get() == Some(id.get_value()));
    let (ikon, jenis) = if pk.is_platform {
        (FINGERPRINT, "Perangkat ini")
    } else {
        (KEY, "Kunci keamanan")
    };
    let dibuat = lib_ui::utils::format_iso_local(&pk.created_at);
    let terakhir = pk.last_used.as_deref().map(lib_ui::utils::format_iso_local);

    view! {
        <div class="flex flex-wrap items-center gap-x-4 gap-y-3 px-4 py-3.5">
            <span class="inline-flex w-5 shrink-0 justify-center text-slate-500">
                <AppIcon icon=ikon size=20 />
            </span>
            <div class="min-w-0 flex-1 basis-60">
                <Show
                    when=move || sedang_diubah.get()
                    fallback=move || {
                        view! {
                            <h3 class="truncate text-sm font-medium text-slate-50">
                                {nama.get_value()}
                            </h3>
                        }
                    }
                >
                    <form
                        class="flex flex-wrap items-center gap-2"
                        on:submit=move |ev| {
                            ev.prevent_default();
                            simpan.run(id.get_value());
                        }
                    >
                        <input
                            type="text"
                            aria-label="Nama passkey"
                            prop:value=edit_nickname
                            on:input=move |ev| set_edit_nickname.set(event_target_value(&ev))
                            class="isian isian-rapat w-56"
                            autofocus=true
                        />
                        <button type="submit" class="tombol tombol-utama tombol-kecil">
                            "Simpan"
                        </button>
                        <button
                            type="button"
                            on:click=move |_| set_editing_id.set(None)
                            class="tombol tombol-hantu tombol-kecil"
                        >
                            "Batal"
                        </button>
                    </form>
                </Show>
                <p class="mt-0.5 text-sm text-slate-400">
                    {jenis} " · dibuat " {dibuat}
                    {terakhir.map(|t| format!(" · terakhir dipakai {t}"))}
                </p>
            </div>
            <div class="flex shrink-0 items-center gap-1" class:hidden=move || sedang_diubah.get()>
                <button
                    type="button"
                    on:click=move |_| {
                        set_edit_nickname.set(nama.get_value());
                        set_editing_id.set(Some(id.get_value()));
                    }
                    class="tombol tombol-hantu tombol-kecil"
                >
                    "Ubah nama"
                </button>
                <button
                    type="button"
                    on:click=move |_| hapus.run(id.get_value())
                    class="tombol tombol-hantu tombol-kecil"
                >
                    "Hapus"
                </button>
            </div>
        </div>
    }
}
