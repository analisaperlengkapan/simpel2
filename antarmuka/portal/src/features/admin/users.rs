//! Users Management Page (Admin)
//!
//! CRUD operations for user accounts with search, pagination, and filters.
//! An account is created for a MySIMKARI employee, named by NIP; see `pegawai`.
//! REQ-PORTAL-010

use crate::components::feedback::{EmptyPanel, ErrorBanner, LoadingPanel, SuccessBanner};
use crate::components::halaman::Halaman;
use crate::components::layout::{KepalaHalaman, MainLayout, RemahAdmin};
use crate::features::admin::pegawai::{CariPegawai, halangan, pesan_server};
use crate::features::admin::temp_password;
use crate::utils::app_state::{use_api_client, use_main_layout_session_and_logout};
use crate::utils::authenc_api::{CreateUserRequest, IamUser, PegawaiLookup, UpdateUserRequest};
use leptos::prelude::*;
use leptos::task::spawn_local;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::PLUS;

/// Users management page
#[component]
pub fn UsersManagementPage() -> impl IntoView {
    let api = use_api_client();

    let (users, set_users) = signal(Vec::<IamUser>::new());
    let (loading, set_loading) = signal(true);
    let (error, set_error) = signal(Option::<String>::None);
    let (success, set_success) = signal(Option::<String>::None);
    let (search_query, set_search_query) = signal(String::new());
    let (page, set_page) = signal(1u32);
    let (total_pages, set_total_pages) = signal(1u32);
    // Perbandingan dihitung di sini, bukan di dalam `view!`: tanda `>` pada atribut merusak markup
    // tanpa pesan galat (antarmuka/AGENTS.md).
    let has_multiple_pages = Memo::new(move |_| total_pages.get() > 1);
    let (show_create_modal, set_show_create_modal) = signal(false);

    // The password of the account just created. It exists only here, in memory:
    // shown once, never stored, gone when the admin closes the panel or leaves.
    let (temp_credential, set_temp_credential) = signal(Option::<TempCredential>::None);

    // Load users
    let load_users = {
        let api = api.clone();
        move || {
            let api = api.clone();
            set_loading.set(true);
            spawn_local(async move {
                let q = search_query.get();
                let search = if q.is_empty() { None } else { Some(q.as_str()) };
                match api.iam_list_users(page.get(), 20, search).await {
                    Ok(paginated) => {
                        set_users.set(paginated.data);
                        set_total_pages.set(paginated.total_pages);
                    }
                    Err(e) => set_error.set(Some(format!("Gagal memuat pengguna: {}", e))),
                }
                set_loading.set(false);
            });
        }
    };

    // Initial load
    {
        let load = load_users.clone();
        Effect::new(move || {
            let _ = page.get();
            load();
        });
    }

    let handle_search = {
        let load = load_users.clone();
        move |ev: web_sys::SubmitEvent| {
            ev.prevent_default();

            // Only explicitly load if we are already on page 1.
            // If page > 1, setting page to 1 will trigger the Effect above.
            if page.get() == 1 {
                load();
            } else {
                set_page.set(1);
            }
        }
    };

    let (toggle_trigger, set_toggle_trigger) = signal(Option::<(String, bool)>::None);

    // Toggle user effect
    {
        let api = api.clone();
        let load = load_users.clone();
        Effect::new(move || {
            let trigger = toggle_trigger.get();
            if let Some((user_id, enable)) = trigger {
                let api = api.clone();
                let load = load.clone();
                spawn_local(async move {
                    let req = UpdateUserRequest {
                        enabled: Some(enable),
                        ..Default::default()
                    };
                    match api.iam_update_user(&user_id, &req).await {
                        Ok(_) => {
                            set_success.set(Some(if enable {
                                "Pengguna diaktifkan".to_string()
                            } else {
                                "Pengguna dinonaktifkan".to_string()
                            }));
                            load();
                        }
                        Err(e) => set_error.set(Some(format!("Gagal: {}", e))),
                    }
                });
            }
        });
    }

    let (session, on_logout) = use_main_layout_session_and_logout();

    view! {
        <MainLayout user_session=session.clone() on_logout=on_logout>
            <RemahAdmin halaman="Pengguna" />
            <KepalaHalaman
                judul="Manajemen pengguna"
                keterangan="Akun yang bisa masuk ke Portal dan aplikasi SIMPEL."
            >
                <button
                    type="button"
                    on:click=move |_| set_show_create_modal.set(true)
                    disabled=move || temp_credential.get().is_some()
                    title=move || {
                        if temp_credential.get().is_some() {
                            "Tutup panel kata sandi sementara dulu"
                        } else {
                            ""
                        }
                    }
                    class="tombol tombol-utama"
                >
                    <AppIcon icon=PLUS />
                    "Tambah pengguna"
                </button>
            </KepalaHalaman>

            {move || success.get().map(|msg| view! { <SuccessBanner message=msg /> })}
            {move || error.get().map(|msg| view! { <ErrorBanner message=msg /> })}
            {move || {
                temp_credential
                    .get()
                    .map(|c| {
                        view! {
                            <TempPasswordPanel
                                credential=c
                                on_close=Callback::new(move |_| set_temp_credential.set(None))
                            />
                        }
                    })
            }}

            <form on:submit=handle_search class="mb-4 flex max-w-md gap-2" role="search">
                <input
                    type="search"
                    prop:value=search_query
                    on:input=move |ev| set_search_query.set(event_target_value(&ev))
                    placeholder="Cari nama, NIP, atau email"
                    aria-label="Cari pengguna"
                    class="isian min-w-0 flex-1"
                />
                <button type="submit" class="tombol tombol-garis">
                    "Cari"
                </button>
            </form>

            <Show
                when=move || !loading.get()
                fallback=|| view! { <LoadingPanel message="Memuat data pengguna…" /> }
            >
                <Show
                    when=move || !users.get().is_empty()
                    fallback=|| {
                        view! {
                            <EmptyPanel
                                title="Tidak ada pengguna yang cocok"
                                message="Periksa ejaannya, atau kosongkan pencarian lalu tekan Cari."
                            />
                        }
                    }
                >
                    <div class="kartu overflow-hidden">
                        <div class="overflow-x-auto">
                            <table class="tabel">
                                <thead>
                                    <tr>
                                        <th scope="col">"Nama"</th>
                                        <th scope="col">"Nama pengguna"</th>
                                        <th scope="col">"Email"</th>
                                        <th scope="col">"Status"</th>
                                        <th scope="col" class="text-right">
                                            "Aksi"
                                        </th>
                                    </tr>
                                </thead>
                                <tbody>
                                    <For
                                        each=move || users.get()
                                        key=|u| u.id.clone()
                                        children=move |user| {
                                            let uid = user.id.clone();
                                            let is_enabled = user.enabled;
                                            let nama = user.nama_tampil();
                                            // Akun tanpa NIP tak ikut diperbarui dari MySIMKARI.
                                            let terhubung = user
                                                .nip
                                                .as_deref()
                                                .is_some_and(|nip| !nip.trim().is_empty());
                                            let jabatan = user.jabatan.clone().unwrap_or_default();
                                            view! {
                                                <tr>
                                                    <td>
                                                        <a
                                                            href=format!("/portal/admin/users/{}", user.id)
                                                            class="tautan font-medium"
                                                        >
                                                            {nama}
                                                        </a>
                                                        <span class="block text-xs leading-5 text-slate-400">
                                                            {if terhubung {
                                                                jabatan
                                                            } else {
                                                                "Belum terhubung ke MySIMKARI".to_string()
                                                            }}
                                                        </span>
                                                    </td>
                                                    <td class="tabular-nums">{user.username.clone()}</td>
                                                    <td>{user.email.clone()}</td>
                                                    <td>
                                                        <span class=if is_enabled {
                                                            "lencana lencana-baik"
                                                        } else {
                                                            "lencana"
                                                        }>{if is_enabled { "Aktif" } else { "Nonaktif" }}</span>
                                                    </td>
                                                    <td class="text-right">
                                                        <button
                                                            type="button"
                                                            on:click=move |_| {
                                                                set_toggle_trigger
                                                                    .set(Some((uid.clone(), !is_enabled)));
                                                            }
                                                            class="tombol tombol-garis tombol-kecil"
                                                        >
                                                            {if is_enabled { "Nonaktifkan" } else { "Aktifkan" }}
                                                        </button>
                                                    </td>
                                                </tr>
                                            }
                                        }
                                    />
                                </tbody>
                            </table>
                        </div>
                        <Show when=move || has_multiple_pages.get()>
                            <Halaman page=page total=total_pages on_page=set_page />
                        </Show>
                    </div>
                </Show>
            </Show>

            <Show when=move || show_create_modal.get()>
                <DialogTambah
                    on_batal=Callback::new(move |_| set_show_create_modal.set(false))
                    on_dibuat={
                        let load = load_users.clone();
                        Callback::new(move |c: TempCredential| {
                            set_show_create_modal.set(false);
                            set_error
                                .set(
                                    (!c.enforced)
                                        .then(|| {
                                            "Akun dibuat, tetapi pengguna belum diwajibkan mengganti kata sandinya. Buka detail pengguna lalu reset kata sandinya."
                                                .to_string()
                                        }),
                                );
                            set_success.set(Some("Pengguna berhasil dibuat".to_string()));
                            set_temp_credential.set(Some(c));
                            load();
                        })
                    }
                />
            </Show>
        </MainLayout>
    }
}

/// The one form for a new account: a NIP. Everything about the person comes from
/// MySIMKARI on the server, so there is no field to type it in.
#[component]
fn DialogTambah(on_batal: Callback<()>, on_dibuat: Callback<TempCredential>) -> impl IntoView {
    let api = use_api_client();
    let pilihan = RwSignal::new(Option::<PegawaiLookup>::None);
    let galat = RwSignal::new(Option::<String>::None);
    let membuat = RwSignal::new(false);
    let siap = Memo::new(move |_| {
        !membuat.get() && pilihan.get().is_some_and(|p| halangan(&p, None).is_none())
    });
    // A refusal is about the employee it was given for, not about the next one.
    Effect::new(move || {
        pilihan.track();
        galat.set(None);
    });

    let buat = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let Some(pegawai) = pilihan.get_untracked().filter(|_| siap.get_untracked()) else {
            return;
        };
        // One random password per account. No browser randomness, no account: see
        // `temp_password` for why there is no fallback.
        let Some(password) = temp_password::generate() else {
            galat.set(Some(
                "Peramban ini tidak menyediakan pengacak yang aman, jadi kata sandi sementara tidak \
                 dapat dibuat. Gunakan peramban yang lebih baru."
                    .to_string(),
            ));
            return;
        };
        membuat.set(true);
        galat.set(None);
        let api = api.clone();
        spawn_local(async move {
            let req = CreateUserRequest {
                nip: pegawai.nip,
                password: password.clone(),
            };
            match api.iam_create_user(&req).await {
                Ok(akun) => {
                    // The account now has a password the admin has seen. Make it
                    // temporary: the user picks their own at the first login.
                    let wajib_ganti = UpdateUserRequest {
                        require_password_change: Some(true),
                        ..Default::default()
                    };
                    let enforced = api.iam_update_user(&akun.id, &wajib_ganti).await.is_ok();
                    on_dibuat.run(TempCredential {
                        username: akun.username,
                        password,
                        enforced,
                    });
                }
                Err(e) => {
                    galat.set(Some(pesan_server(&e)));
                    membuat.set(false);
                }
            }
        });
    };

    view! {
        <div class="tirai">
            <div
                class="dialog max-h-[90dvh] max-w-lg overflow-y-auto"
                role="dialog"
                aria-modal="true"
                aria-labelledby="tambah-pengguna-judul"
                on:keydown=move |ev: web_sys::KeyboardEvent| {
                    // Not while the account is being made: its password would be lost.
                    if ev.key() == "Escape" && !membuat.get_untracked() {
                        on_batal.run(());
                    }
                }
            >
                <h2 id="tambah-pengguna-judul" class="mb-4 text-base font-semibold text-slate-50">
                    "Tambah pengguna"
                </h2>
                <form on:submit=buat class="space-y-4">
                    <CariPegawai pilihan=pilihan fokus=true />
                    <Show when=move || siap.get() || membuat.get()>
                        <p class="text-sm text-slate-400">
                            "NIP menjadi nama pengguna. Kata sandi sementara dibuat otomatis, ditampilkan sekali, dan wajib diganti saat pertama kali masuk."
                        </p>
                    </Show>
                    {move || {
                        galat
                            .get()
                            .map(|pesan| {
                                view! {
                                    <p class="pesan pesan-bahaya" role="alert">
                                        {pesan}
                                    </p>
                                }
                            })
                    }}
                    <div class="flex justify-end gap-2 pt-2">
                        <button
                            type="button"
                            on:click=move |_| on_batal.run(())
                            disabled=membuat
                            class="tombol tombol-garis"
                        >
                            "Batal"
                        </button>
                        <button
                            type="submit"
                            disabled=move || !siap.get()
                            class="tombol tombol-utama"
                        >
                            {move || if membuat.get() { "Membuat…" } else { "Buat pengguna" }}
                        </button>
                    </div>
                </form>
            </div>
        </div>
    }
}

/// The account just created (or reset) and the password the admin has to pass on.
#[derive(Clone)]
pub struct TempCredential {
    pub username: String,
    pub password: String,
    /// Whether the account was marked "must change at first login".
    pub enforced: bool,
}

/// Shows the one-time password. Deliberately stays until the admin dismisses it:
/// a banner that fades out would take the only copy with it.
#[component]
pub fn TempPasswordPanel(credential: TempCredential, on_close: Callback<()>) -> impl IntoView {
    let TempCredential {
        username,
        password,
        enforced,
    } = credential;
    view! {
        <div
            class="kartu mb-4 border-l-2 border-l-warning-500 p-4"
            role="alert"
            data-testid="temp-password-panel"
        >
            <h2 class="text-base font-semibold text-slate-50">
                "Kata sandi sementara untuk " <span class="tabular-nums">{username}</span>
            </h2>
            <p class="mt-1 text-sm text-slate-300">
                "Salin dan sampaikan kepada pengguna sekarang. Kata sandi ini tidak dapat dilihat lagi setelah panel ditutup."
            </p>
            <code
                data-testid="temp-password"
                class="mt-3 inline-block select-all rounded-md border border-garis bg-surface-muted px-3 py-2 font-mono text-lg text-slate-50"
            >
                {password}
            </code>
            <p class="mt-3 text-sm text-slate-400">
                {if enforced {
                    "Pengguna wajib menggantinya saat pertama kali masuk."
                } else {
                    "Akun ini belum diwajibkan mengganti kata sandinya. Ingatkan pengguna untuk menggantinya sendiri."
                }}
            </p>
            <button
                type="button"
                on:click=move |_| on_close.run(())
                class="tombol tombol-garis tombol-kecil mt-3"
            >
                "Saya sudah menyalin, tutup"
            </button>
        </div>
    }
}
