//! User Detail Page (Admin)
//!
//! Tabbed interface for viewing and managing a single user.
//! 4 tabs: Details, Attributes, Credentials, Role Mappings — the old
//! Groups/Sessions tabs rendered hard-coded "empty" claims about real
//! data and were deleted with the #45 IAM trim. Role Mappings is a real
//! manager: assign/remove against /api/v1/iam/users/{id}/roles/{role_id}.
//! REQ-PORTAL-016

use crate::components::feedback::{EmptyPanel, ErrorBanner, LoadingPanel, Rincian, SuccessBanner};
use crate::components::layout::{MainLayout, RemahAdmin};
use crate::features::admin::pegawai::{CariPegawai, halangan, label_satker, pesan_server};
use crate::features::admin::peran_baris::BarisPeran;
use crate::features::admin::temp_password;
use crate::features::admin::users::{TempCredential, TempPasswordPanel};
use crate::utils::app_state::{use_api_client, use_main_layout_session_and_logout};
use crate::utils::async_load::load_value_once;
use crate::utils::authenc_api::{
    AssignOutcome, IamUser, PegawaiLookup, RoleGrantInfo, RoleInfo, UpdateUserRequest,
};
use leptos::prelude::*;
use leptos::task::spawn_local;

/// Active tab enum
#[derive(Clone, Copy, PartialEq, Eq)]
enum UserTab {
    Details,
    Credentials,
    RoleMappings,
}

impl UserTab {
    fn label(&self) -> &'static str {
        match self {
            Self::Details => "Data akun",
            Self::Credentials => "Kredensial",
            Self::RoleMappings => "Peran",
        }
    }

    fn all() -> &'static [UserTab] {
        &[Self::Details, Self::Credentials, Self::RoleMappings]
    }
}

/// User detail page — takes user ID from path
#[component]
pub fn UserDetailPage() -> impl IntoView {
    let api = use_api_client();

    // Extract user ID from URL path
    let params = leptos_router::hooks::use_params_map();
    let user_id = move || params.get().get("id").unwrap_or_default();

    let (user, set_user) = signal(Option::<IamUser>::None);
    let (loading, set_loading) = signal(true);
    let (error, set_error) = signal(Option::<String>::None);
    let (success, set_success) = signal(Option::<String>::None);
    let (active_tab, set_active_tab) = signal(UserTab::Details);

    // All platform roles (for the Role Mappings manager) + in-flight flag
    // so the assign/remove buttons can't double-fire.
    let (all_roles, set_all_roles) = signal(Vec::<RoleInfo>::new());
    let (role_busy, set_role_busy) = signal(false);
    // Masa berlaku tiap peran pengguna ini (permanen, sementara, terjadwal, berakhir).
    let (grants, set_grants) = signal(Vec::<RoleGrantInfo>::new());

    // Who the account belongs to is MySIMKARI's to say: this page shows it and can
    // fetch it again, but has no field to type it in. What the admin does decide here
    // is whether the account is active.
    let (saving, set_saving) = signal(false);
    // Linking the account to an employee: on demand, or straight away for an account
    // that has none yet.
    let hubungkan = RwSignal::new(false);
    let pilihan = RwSignal::new(Option::<PegawaiLookup>::None);

    // Load user
    let load_user = {
        let api = api.clone();
        move || {
            let api = api.clone();
            let uid = user_id();
            {
                let api = api.clone();
                let uid = uid.clone();
                spawn_local(async move {
                    match api.iam_list_role_grants(&uid).await {
                        Ok(daftar) => set_grants.set(daftar),
                        Err(e) => {
                            set_error.set(Some(format!("Gagal memuat masa berlaku peran: {e}")))
                        }
                    }
                });
            }
            load_value_once(
                move || {
                    let api = api.clone();
                    async move { api.iam_get_user(&uid).await.map(Some) }
                },
                set_user,
                set_error,
                set_loading,
                "Gagal memuat data pengguna",
            );
        }
    };

    // Initial load
    {
        let load = load_user.clone();
        Effect::new(move || {
            let _ = user_id();
            // The component is reused for the next account: an employee picked for the
            // previous one must not be waiting next to it.
            hubungkan.set(false);
            pilihan.set(None);
            load();
        });
    }

    // Copy the employee's data from MySIMKARI into the account. The account id is taken
    // at the click, as for `ubah_status` below.
    let selaraskan = {
        let api = api.clone();
        let load = load_user.clone();
        Action::new_local(move |(uid, nip): &(String, Option<String>)| {
            let (uid, nip) = (uid.clone(), nip.clone());
            let api = api.clone();
            let load = load.clone();
            async move {
                set_saving.set(true);
                set_error.set(None);
                set_success.set(None);
                match api.iam_sync_user(&uid, nip.as_deref()).await {
                    Ok(_) => {
                        set_success.set(Some(if nip.is_some() {
                            "Akun terhubung ke pegawai MySIMKARI".to_string()
                        } else {
                            "Data akun diperbarui dari MySIMKARI".to_string()
                        }));
                        hubungkan.set(false);
                        pilihan.set(None);
                        load();
                    }
                    Err(e) => set_error.set(Some(pesan_server(&e))),
                }
                set_saving.set(false);
            }
        })
    };

    // Aktifkan atau nonaktifkan akun. Server memperlakukan setiap `enabled` yang dikirim sebagai
    // keputusan admin dan menghapus penanda "dimatikan otomatis", jadi mengirim `false` untuk akun yang
    // memang sudah nonaktif punya arti: ia tak akan menyala sendiri saat pegawainya kembali aktif.
    // Action, bukan pemicu + efek: id akun diambil SAAT tombol diklik dan dibawa sebagai masukan. Efek yang
    // membaca `user_id()` berlangganan parameter rute; komponen ini dipakai ulang saat riwayat peramban
    // melompat ke pengguna lain, dan pemicu yang sudah naik akan mengirim skors lagi untuk akun yang
    // tak pernah diklik.
    let ubah_status = {
        let api = api.clone();
        let load = load_user.clone();
        Action::new_local(move |(uid, aktif): &(String, bool)| {
            let (uid, aktif) = (uid.clone(), *aktif);
            let sudah_nonaktif = !user.get_untracked().map(|u| u.enabled).unwrap_or(true);
            let api = api.clone();
            let load = load.clone();
            async move {
                set_saving.set(true);
                set_error.set(None);
                set_success.set(None);
                let req = UpdateUserRequest {
                    enabled: Some(aktif),
                    ..Default::default()
                };
                match api.iam_update_user(&uid, &req).await {
                    Ok(_) => {
                        set_success.set(Some(
                            if aktif {
                                "Akun diaktifkan"
                            } else if sudah_nonaktif {
                                "Akun ditetapkan nonaktif oleh admin; tidak akan menyala otomatis"
                            } else {
                                "Akun dinonaktifkan"
                            }
                            .to_string(),
                        ));
                        load();
                    }
                    Err(e) => set_error.set(Some(format!(
                        "Status akun gagal diubah: {}",
                        pesan_server(&e)
                    ))),
                }
                set_saving.set(false);
            }
        })
    };

    // Reset password handler.
    //
    // The backend needs the new password in the request, so the portal makes one
    // (random, from `crypto.getRandomValues`, see `temp_password`), sets it, marks
    // the account "must change at first login" and shows it to the admin once.
    // The panel holds the only copy, so a second reset is refused until the admin
    // has closed it.
    let (reset_trigger, set_reset_trigger) = signal(0u32);
    let (resetting, set_resetting) = signal(false);
    let (temp_credential, set_temp_credential) = signal(Option::<TempCredential>::None);
    {
        let api = api.clone();
        Effect::new(move || {
            let count = reset_trigger.get();
            if count == 0 {
                return;
            }
            if resetting.get_untracked() {
                return;
            }
            set_error.set(None);
            set_success.set(None);
            if temp_credential.get_untracked().is_some() {
                set_error.set(Some(
                    "Salin dulu kata sandi sementara di atas dan tutup panelnya, baru reset lagi."
                        .to_string(),
                ));
                return;
            }
            let Some(password) = temp_password::generate() else {
                set_error.set(Some(
                    "Gagal reset password: browser ini tidak menyediakan pengacak yang aman, \
                     jadi password sementara tidak dapat dibuat. Gunakan browser yang lebih baru."
                        .to_string(),
                ));
                return;
            };
            set_resetting.set(true);
            let api = api.clone();
            // Id dibaca TANPA berlangganan parameter rute: efek ini berjalan karena pemicunya naik, bukan karena
            // halaman berpindah ke pengguna lain (komponen yang sama dipakai ulang untuk id baru).
            let uid = untrack(user_id);
            let username = user.get_untracked().map(|u| u.username).unwrap_or_default();
            spawn_local(async move {
                match api.iam_reset_user_password(&uid, &password).await {
                    Ok(_) => {
                        // The password is now known to the admin: make it temporary.
                        let must_change = UpdateUserRequest {
                            require_password_change: Some(true),
                            ..Default::default()
                        };
                        let enforced = match api.iam_update_user(&uid, &must_change).await {
                            Ok(_) => true,
                            Err(e) => {
                                set_error.set(Some(format!(
                                    "Password direset, tetapi kewajiban ganti password gagal \
                                     ditetapkan ({e}). Reset sekali lagi setelah panel ditutup."
                                )));
                                false
                            }
                        };
                        set_temp_credential.set(Some(TempCredential {
                            username,
                            password,
                            enforced,
                        }));
                        set_success.set(Some("Kata sandi berhasil direset".to_string()));
                    }
                    Err(e) => set_error.set(Some(format!("Kata sandi gagal direset: {}", e))),
                }
                set_resetting.set(false);
            });
        });
    }

    // Load the platform role list once (for the Role Mappings manager).
    {
        let api = api.clone();
        Effect::new(move || {
            let api = api.clone();
            spawn_local(async move {
                match api.iam_list_roles().await {
                    Ok(roles) => set_all_roles.set(roles),
                    Err(e) => set_error.set(Some(format!("Gagal memuat daftar peran: {}", e))),
                }
            });
        });
    }

    // Tetapkan/ubah masa berlaku, atau cabut, lalu muat ulang supaya layar menampilkan apa yang
    // benar-benar disimpan server. Callback agar closure tampilan tetap `Fn` (Callback itu Copy).
    let ubah_peran = {
        let api = api.clone();
        let load = load_user.clone();
        move |role_id: String, valid_until: Option<String>, timpa: bool, cabut: bool| {
            if role_busy.get_untracked() {
                return;
            }
            let api = api.clone();
            let load = load.clone();
            // Id dibaca TANPA berlangganan parameter rute: efek ini berjalan karena pemicunya naik, bukan karena
            // halaman berpindah ke pengguna lain (komponen yang sama dipakai ulang untuk id baru).
            let uid = untrack(user_id);
            set_role_busy.set(true);
            set_error.set(None);
            spawn_local(async move {
                let result = if cabut {
                    api.iam_remove_role(&uid, &role_id)
                        .await
                        .map(|_| AssignOutcome::Activated)
                } else {
                    api.iam_assign_role(&uid, &role_id, valid_until.as_deref(), timpa)
                        .await
                };
                match result {
                    Ok(AssignOutcome::Scheduled) => {
                        set_success
                            .set(Some("Peran dijadwalkan; belum aktif sekarang".to_string()));
                        load();
                    }
                    Ok(_) => {
                        set_success.set(Some(if cabut {
                            "Peran berhasil dicabut".to_string()
                        } else if valid_until.is_some() {
                            "Peran sementara berhasil ditetapkan".to_string()
                        } else {
                            "Peran permanen berhasil ditetapkan".to_string()
                        }));
                        load();
                    }
                    Err(e) => set_error.set(Some(format!("Gagal mengubah peran: {}", e))),
                }
                set_role_busy.set(false);
            });
        }
    };
    let tetapkan_peran = {
        let ubah = ubah_peran.clone();
        Callback::new(
            move |(role_id, valid_until, timpa): (String, Option<String>, bool)| {
                ubah(role_id, valid_until, timpa, false)
            },
        )
    };
    let cabut_peran = Callback::new(move |role_id: String| ubah_peran(role_id, None, false, true));

    // Derived signals for user info (avoids FnOnce issue)
    let display_name = move || user.get().map(|u| u.nama_tampil()).unwrap_or_default();
    let user_nip = move || {
        user.get()
            .and_then(|u| u.nip)
            .map(|nip| nip.trim().to_string())
            .filter(|nip| !nip.is_empty())
    };
    // Kolom yang tak ada isinya di MySIMKARI disebut begitu, bukan dikosongkan.
    let atau_belum = |nilai: Option<String>| {
        nilai
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "Belum ada".to_string())
    };
    let user_jabatan = move || atau_belum(user.get().and_then(|u| u.jabatan));
    let user_telepon = move || atau_belum(user.get().and_then(|u| u.phone_number));
    let user_satker = move || {
        user.get()
            .map(|u| label_satker(u.nama_satker.as_deref().unwrap_or(""), &u.satker_code))
            .unwrap_or_default()
    };
    let dapat_dihubungkan = Memo::new(move |_| {
        let akun = user_id();
        pilihan
            .get()
            .is_some_and(|p| halangan(&p, Some(&akun)).is_none())
    });
    let user_username = move || user.get().map(|u| u.username.clone()).unwrap_or_default();
    let user_email = move || user.get().map(|u| u.email.clone()).unwrap_or_default();
    let user_id_str = move || user.get().map(|u| u.id.clone()).unwrap_or_default();
    let user_enabled = move || user.get().map(|u| u.enabled).unwrap_or(false);
    let user_mfa = move || user.get().map(|u| u.mfa_enabled).unwrap_or(false);
    let user_created = move || {
        lib_ui::utils::format_iso_local(
            &user.get().map(|u| u.created_at.clone()).unwrap_or_default(),
        )
    };
    let user_last_login = move || {
        user.get()
            .and_then(|u| u.last_login_at.clone())
            .map(|t| format!("terakhir masuk {}", lib_ui::utils::format_iso_local(&t)))
            .unwrap_or_else(|| "belum pernah masuk".to_string())
    };

    let (session, on_logout) = use_main_layout_session_and_logout();

    view! {
        <MainLayout user_session=session.clone() on_logout=on_logout>
            <RemahAdmin halaman="Detail pengguna" induk=("Pengguna", "/portal/admin/users") />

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

            <Show
                when=move || !loading.get()
                fallback=|| view! { <LoadingPanel message="Memuat detail pengguna…" /> }
            >
                <Show when=move || user.get().is_some()>
                    <div class="mb-5">
                        <div class="flex flex-wrap items-center gap-3">
                            <h1 class="text-xl font-semibold text-slate-50">{display_name}</h1>
                            {move || {
                                if user_enabled() {
                                    view! { <span class="lencana lencana-baik">"Aktif"</span> }
                                } else {
                                    view! { <span class="lencana lencana-bahaya">"Nonaktif"</span> }
                                }
                            }}
                        </div>
                        <p class="mt-1 text-sm text-slate-400">
                            {user_username} " · " {user_email} " · " {user_last_login}
                        </p>
                    </div>

                    <div class="mb-5 flex gap-1 overflow-x-auto border-b border-garis">
                        {UserTab::all()
                            .iter()
                            .map(|tab| {
                                let t = *tab;
                                let aktif = Memo::new(move |_| active_tab.get() == t);
                                view! {
                                    <button
                                        type="button"
                                        on:click=move |_| set_active_tab.set(t)
                                        class="tab"
                                        class:tab-aktif=move || aktif.get()
                                        aria-pressed=move || aktif.get().to_string()
                                    >
                                        {t.label()}
                                    </button>
                                }
                            })
                            .collect_view()}
                    </div>

                    <Show when=move || active_tab.get() == UserTab::Details>
                        <div class="max-w-3xl space-y-6">
                            <section>
                                <div class="mb-3 flex flex-wrap items-end justify-between gap-x-6 gap-y-2">
                                    <div class="min-w-0 flex-1 basis-60">
                                        <h2 class="text-base font-semibold text-slate-50">
                                            "Data pegawai"
                                        </h2>
                                        <p class="text-sm text-slate-400">
                                            {move || {
                                                if user_nip().is_some() {
                                                    "Berasal dari MySIMKARI dan diperbarui otomatis. Bila ada yang keliru, perbaiki di MySIMKARI."
                                                } else {
                                                    "Akun ini belum terhubung ke pegawai MySIMKARI, jadi datanya tidak diperbarui otomatis."
                                                }
                                            }}
                                        </p>
                                    </div>
                                    <Show when=move || user_nip().is_some()>
                                        <button
                                            type="button"
                                            data-testid="perbarui-mysimkari"
                                            disabled=saving
                                            on:click=move |_| {
                                                selaraskan.dispatch_local((untrack(user_id), None));
                                            }
                                            class="tombol tombol-garis"
                                        >
                                            "Perbarui dari MySIMKARI"
                                        </button>
                                    </Show>
                                </div>
                                <dl
                                    class="kartu divide-y divide-garis text-sm"
                                    data-testid="data-pegawai"
                                >
                                    <Rincian label="Nama">{display_name}</Rincian>
                                    <Rincian label="NIP">
                                        <span class="tabular-nums">{move || atau_belum(user_nip())}</span>
                                    </Rincian>
                                    <Rincian label="Jabatan">{user_jabatan}</Rincian>
                                    <Rincian label="Satuan kerja">
                                        {user_satker}
                                        <span class="petunjuk-isian block">
                                            "Menentukan data satuan kerja mana yang bisa dilihat akun ini."
                                        </span>
                                    </Rincian>
                                    <Rincian label="Email">{user_email}</Rincian>
                                    <Rincian label="Telepon">
                                        <span class="tabular-nums">{user_telepon}</span>
                                    </Rincian>
                                </dl>
                                <Show
                                    when=move || hubungkan.get() || user_nip().is_none()
                                    fallback=move || {
                                        view! {
                                            <button
                                                type="button"
                                                data-testid="ganti-pegawai"
                                                on:click=move |_| hubungkan.set(true)
                                                class="tautan mt-3 text-sm"
                                            >
                                                "Hubungkan ke pegawai lain"
                                            </button>
                                        }
                                    }
                                >
                                    <div class="kartu mt-3 space-y-4 p-4">
                                        <h3 class="text-sm font-semibold text-slate-50">
                                            "Hubungkan ke pegawai"
                                        </h3>
                                        <CariPegawai pilihan=pilihan akun=Signal::derive(move || Some(user_id())) />
                                        <div class="flex flex-wrap gap-2">
                                            <button
                                                type="button"
                                                data-testid="hubungkan-akun"
                                                disabled=move || saving.get() || !dapat_dihubungkan.get()
                                                on:click=move |_| {
                                                    if let Some(p) = pilihan.get_untracked() {
                                                        selaraskan
                                                            .dispatch_local((untrack(user_id), Some(p.nip)));
                                                    }
                                                }
                                                class="tombol tombol-utama"
                                            >
                                                "Hubungkan akun"
                                            </button>
                                            <Show when=move || user_nip().is_some()>
                                                <button
                                                    type="button"
                                                    on:click=move |_| {
                                                        pilihan.set(None);
                                                        hubungkan.set(false);
                                                    }
                                                    class="tombol tombol-garis"
                                                >
                                                    "Batal"
                                                </button>
                                            </Show>
                                        </div>
                                        <p class="petunjuk-isian">
                                            "Nama, jabatan, satuan kerja, dan kontak akun diganti dengan data pegawai ini, dan pengguna harus masuk lagi. Nama pengguna dan perannya tetap."
                                        </p>
                                    </div>
                                </Show>
                            </section>

                            <section class="kartu flex flex-wrap items-center justify-between gap-x-6 gap-y-3 p-4">
                                <div class="min-w-0 flex-1 basis-60">
                                    <h2 class="text-sm font-medium text-slate-50">
                                        {move || if user_enabled() { "Akun aktif" } else { "Akun nonaktif" }}
                                    </h2>
                                    <p class="mt-0.5 text-sm text-slate-400">
                                        "Akun yang tidak aktif tidak bisa masuk ke aplikasi mana pun."
                                    </p>
                                </div>
                                <div class="flex flex-wrap gap-2">
                                    <Show when=move || !user_enabled()>
                                        <button
                                            type="button"
                                            data-testid="suspend-user-explicit"
                                            disabled=saving
                                            on:click=move |_| {
                                                ubah_status.dispatch_local((untrack(user_id), false));
                                            }
                                            class="tombol tombol-garis"
                                            title="Menetapkan akun nonaktif oleh admin: akun yang dimatikan otomatis tak akan menyala sendiri saat pegawainya kembali aktif di MySIMKARI"
                                        >
                                            "Tetapkan nonaktif oleh admin"
                                        </button>
                                    </Show>
                                    <button
                                        type="button"
                                        data-testid="ubah-status-akun"
                                        disabled=saving
                                        on:click=move |_| {
                                            ubah_status
                                                .dispatch_local((untrack(user_id), !untrack(user_enabled)));
                                        }
                                        class="tombol tombol-garis"
                                    >
                                        {move || if user_enabled() { "Nonaktifkan" } else { "Aktifkan" }}
                                    </button>
                                </div>
                            </section>

                            <p class="text-sm text-slate-400">
                                "Akun dibuat " {user_created} " · ID internal "
                                <code class="break-all font-mono text-xs">{user_id_str}</code>
                            </p>
                        </div>
                    </Show>

                    <Show when=move || active_tab.get() == UserTab::Credentials>
                        <div class="kartu max-w-3xl divide-y divide-garis">
                            <div class="flex flex-wrap items-center justify-between gap-x-6 gap-y-3 px-4 py-4">
                                <div class="min-w-0 flex-1 basis-60">
                                    <h2 class="text-sm font-medium text-slate-50">"Kata sandi"</h2>
                                    <p class="mt-0.5 text-sm text-slate-400">
                                        "Mengganti kata sandi dengan yang sementara, ditampilkan sekali. Kata sandi lama langsung tidak berlaku, dan pengguna wajib menggantinya saat masuk."
                                    </p>
                                </div>
                                <button
                                    type="button"
                                    on:click=move |_| set_reset_trigger.set(reset_trigger.get() + 1)
                                    disabled=move || resetting.get()
                                    class="tombol tombol-garis"
                                >
                                    "Reset kata sandi"
                                </button>
                            </div>
                            <div class="flex flex-wrap items-center justify-between gap-x-6 gap-y-3 px-4 py-4">
                                <div class="min-w-0 flex-1 basis-60">
                                    <h2 class="text-sm font-medium text-slate-50">
                                        "Verifikasi dua langkah (MFA)"
                                    </h2>
                                    <p class="mt-0.5 text-sm text-slate-400">
                                        "Diaktifkan oleh pengguna sendiri lewat halaman Pengaturan."
                                    </p>
                                </div>
                                {move || {
                                    if user_mfa() {
                                        view! { <span class="lencana lencana-baik">"Aktif"</span> }
                                    } else {
                                        view! { <span class="lencana">"Belum aktif"</span> }
                                    }
                                }}
                            </div>
                        </div>
                    </Show>

                    <Show when=move || active_tab.get() == UserTab::RoleMappings>
                        <p class="mb-3 text-sm text-slate-400">
                            "Perubahan berlaku saat pengguna masuk berikutnya. Peran sementara berakhir pukul 23.59 WIB pada tanggal yang dipilih."
                        </p>
                        {move || {
                            let daftar_grants = grants.get();
                            let roles = all_roles.get();
                            if roles.is_empty() {
                                view! {
                                    <EmptyPanel
                                        title="Daftar peran tidak dapat dimuat"
                                        message="Muat ulang halaman untuk mencoba lagi."
                                    />
                                }
                                    .into_any()
                            } else {
                                view! {
                                    <div class="kartu divide-y divide-garis">
                                        {roles
                                            .into_iter()
                                            .map(|role| {
                                                let catatan = daftar_grants
                                                    .iter()
                                                    .find(|g| g.role_id == role.id)
                                                    .cloned();
                                                view! {
                                                    <BarisPeran
                                                        peran=role
                                                        catatan=catatan
                                                        sibuk=role_busy
                                                        tetapkan=tetapkan_peran
                                                        cabut=cabut_peran
                                                        galat=set_error
                                                    />
                                                }
                                            })
                                            .collect_view()}
                                    </div>
                                }
                                    .into_any()
                            }
                        }}
                    </Show>
                </Show>
            </Show>
        </MainLayout>
    }
}
