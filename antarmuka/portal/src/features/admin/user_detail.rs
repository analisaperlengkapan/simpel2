//! User Detail Page (Admin)
//!
//! Tabbed interface for viewing and managing a single user.
//! 4 tabs: Details, Attributes, Credentials, Role Mappings — the old
//! Groups/Sessions tabs rendered hard-coded "empty" claims about real
//! data and were deleted with the #45 IAM trim. Role Mappings is a real
//! manager: assign/remove against /api/v1/iam/users/{id}/roles/{role_id}.
//! REQ-PORTAL-016

use crate::components::feedback::{EmptyPanel, ErrorBanner, LoadingPanel, SuccessBanner};
use crate::components::layout::{MainLayout, RemahAdmin};
use crate::features::admin::peran_baris::BarisPeran;
use crate::features::admin::temp_password;
use crate::features::admin::users::{TempCredential, TempPasswordPanel, changed};
use crate::utils::app_state::{use_api_client, use_main_layout_session_and_logout};
use crate::utils::async_load::load_value_once;
use crate::utils::authenc_api::{
    AssignOutcome, IamUser, RoleGrantInfo, RoleInfo, UpdateUserRequest,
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
/// Nilai `enabled` yang dikirim saat menyimpan profil: hanya bila admin mengubahnya. Server memperlakukan
/// penyimpanan `enabled` (walau sama) sebagai keputusan admin dan menghapus penanda "dimatikan otomatis".
fn changed_flag(edit: bool, orig: bool) -> Option<bool> {
    (edit != orig).then_some(edit)
}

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

    // Editable fields (synced from user signal on load)
    let (edit_email, set_edit_email) = signal(String::new());
    let (edit_first_name, set_edit_first_name) = signal(String::new());
    let (edit_last_name, set_edit_last_name) = signal(String::new());
    let (edit_enabled, set_edit_enabled) = signal(true);
    let (edit_nip, set_edit_nip) = signal(String::new());
    let (edit_jabatan, set_edit_jabatan) = signal(String::new());
    let (edit_satker, set_edit_satker) = signal(String::new());
    // The values as loaded: the save sends only what differs from them.
    let (orig_nip, set_orig_nip) = signal(String::new());
    let (orig_jabatan, set_orig_jabatan) = signal(String::new());
    let (orig_satker, set_orig_satker) = signal(String::new());
    // Status akun saat dimuat: `enabled` hanya dikirim bila admin mengubahnya. Menyimpan `enabled` (walau
    // nilainya sama) dianggap keputusan admin oleh server dan menghapus penanda "dimatikan otomatis"; tanpa
    // pembedaan ini, mengoreksi email akun yang dimatikan umpan MySIMKARI membuatnya tak pulih otomatis.
    let (orig_enabled, set_orig_enabled) = signal(true);
    let (saving, set_saving) = signal(false);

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

    // Keep form fields in sync with loaded user data.
    Effect::new(move || {
        if let Some(u) = user.get() {
            set_edit_email.set(u.email);
            set_edit_first_name.set(u.first_name.unwrap_or_default());
            set_edit_last_name.set(u.last_name.unwrap_or_default());
            set_edit_enabled.set(u.enabled);
            set_orig_enabled.set(u.enabled);
            let nip = u.nip.unwrap_or_default();
            let jabatan = u.jabatan.unwrap_or_default();
            set_edit_nip.set(nip.clone());
            set_orig_nip.set(nip);
            set_edit_jabatan.set(jabatan.clone());
            set_orig_jabatan.set(jabatan);
            set_edit_satker.set(u.satker_code.clone());
            set_orig_satker.set(u.satker_code);
        }
    });

    // Initial load
    {
        let load = load_user.clone();
        Effect::new(move || {
            let _ = user_id();
            load();
        });
    }

    // Save handler
    let (save_trigger, set_save_trigger) = signal(0u32);
    {
        let api = api.clone();
        let load = load_user.clone();
        Effect::new(move || {
            let count = save_trigger.get();
            if count == 0 {
                return;
            }
            let api = api.clone();
            // Id dibaca TANPA berlangganan parameter rute: efek ini berjalan karena pemicunya naik, bukan karena
            // halaman berpindah ke pengguna lain (komponen yang sama dipakai ulang untuk id baru).
            let uid = untrack(user_id);
            let load = load.clone();
            set_saving.set(true);
            set_error.set(None);

            spawn_local(async move {
                let req = UpdateUserRequest {
                    email: Some(edit_email.get()),
                    first_name: Some(edit_first_name.get()),
                    last_name: Some(edit_last_name.get()),
                    enabled: changed_flag(edit_enabled.get(), orig_enabled.get()),
                    // Only what the admin changed: an untouched field would put the
                    // value from page-open back over a newer save. Blank means
                    // "leave as it is", so the form cannot clear these.
                    nip: changed(&edit_nip.get(), &orig_nip.get()),
                    jabatan: changed(&edit_jabatan.get(), &orig_jabatan.get()),
                    satker_code: changed(&edit_satker.get(), &orig_satker.get()),
                    ..Default::default()
                };
                match api.iam_update_user(&uid, &req).await {
                    Ok(_) => {
                        set_success.set(Some("Pengguna berhasil diperbarui".to_string()));
                        load();
                    }
                    Err(e) => set_error.set(Some(format!("Gagal memperbarui: {}", e))),
                }
                set_saving.set(false);
            });
        });
    }

    // Skors tegas: akun yang sudah nonaktif (mis. dimatikan otomatis karena pegawainya tak aktif di MySIMKARI)
    // ditetapkan nonaktif OLEH ADMIN, supaya tak menyala sendiri saat pegawai itu kembali. Hanya ini (bukan
    // simpan profil) yang mengirim `enabled: false` untuk akun yang memang sudah nonaktif.
    // Action, bukan pemicu + efek: id akun diambil SAAT tombol diklik dan dibawa sebagai masukan. Efek yang
    // membaca `user_id()` berlangganan parameter rute; komponen ini dipakai ulang saat riwayat peramban
    // melompat ke pengguna lain, dan pemicu yang sudah naik akan mengirim skors lagi untuk akun yang
    // tak pernah diklik.
    let tegaskan = {
        let api = api.clone();
        let load = load_user.clone();
        Action::new_local(move |uid: &String| {
            let uid = uid.clone();
            let api = api.clone();
            let load = load.clone();
            async move {
                set_saving.set(true);
                set_error.set(None);
                let req = UpdateUserRequest {
                    enabled: Some(false),
                    ..Default::default()
                };
                match api.iam_update_user(&uid, &req).await {
                    Ok(_) => {
                        set_success.set(Some(
                            "Akun ditetapkan nonaktif oleh admin; tidak akan menyala otomatis"
                                .to_string(),
                        ));
                        load();
                    }
                    Err(e) => set_error.set(Some(format!("Gagal menetapkan nonaktif: {}", e))),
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
    let display_name = move || {
        user.get()
            .map(|u| {
                let n = format!(
                    "{} {}",
                    u.first_name.clone().unwrap_or_default(),
                    u.last_name.clone().unwrap_or_default()
                )
                .trim()
                .to_string();
                if n.is_empty() { u.username.clone() } else { n }
            })
            .unwrap_or_default()
    };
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
            .map(|t| lib_ui::utils::format_iso_local(&t))
            .unwrap_or_else(|| "belum pernah".to_string())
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
                            {user_username} " · " {user_email} " · terakhir masuk " {user_last_login}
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
                        <form
                            on:submit=move |ev: web_sys::SubmitEvent| {
                                ev.prevent_default();
                                set_save_trigger.set(save_trigger.get() + 1);
                            }
                            class="max-w-3xl space-y-6"
                        >
                            <div class="kartu p-5">
                                <div class="grid gap-4 sm:grid-cols-2">
                                    <label class="block">
                                        <span class="label-isian">"Nama depan"</span>
                                        <input
                                            type="text"
                                            prop:value=edit_first_name
                                            on:input=move |ev| set_edit_first_name.set(event_target_value(&ev))
                                            class="isian w-full"
                                        />
                                    </label>
                                    <label class="block">
                                        <span class="label-isian">"Nama belakang"</span>
                                        <input
                                            type="text"
                                            prop:value=edit_last_name
                                            on:input=move |ev| set_edit_last_name.set(event_target_value(&ev))
                                            class="isian w-full"
                                        />
                                    </label>
                                    <label class="block">
                                        <span class="label-isian">"Nama pengguna"</span>
                                        <input
                                            type="text"
                                            prop:value=user_username
                                            disabled=true
                                            class="isian w-full"
                                        />
                                    </label>
                                    <label class="block">
                                        <span class="label-isian">"Email"</span>
                                        <input
                                            type="email"
                                            prop:value=edit_email
                                            on:input=move |ev| set_edit_email.set(event_target_value(&ev))
                                            class="isian w-full"
                                        />
                                    </label>
                                    <label class="block">
                                        <span class="label-isian">"NIP"</span>
                                        <input
                                            type="text"
                                            data-testid="edit-user-nip"
                                            inputmode="numeric"
                                            prop:value=edit_nip
                                            on:input=move |ev| set_edit_nip.set(event_target_value(&ev))
                                            class="isian w-full"
                                        />
                                    </label>
                                    <label class="block">
                                        <span class="label-isian">"Jabatan"</span>
                                        <input
                                            type="text"
                                            data-testid="edit-user-jabatan"
                                            prop:value=edit_jabatan
                                            on:input=move |ev| set_edit_jabatan.set(event_target_value(&ev))
                                            class="isian w-full"
                                        />
                                    </label>
                                    <label class="block">
                                        <span class="label-isian">"Kode satker"</span>
                                        <input
                                            type="text"
                                            data-testid="edit-user-satker"
                                            prop:value=edit_satker
                                            on:input=move |ev| set_edit_satker.set(event_target_value(&ev))
                                            class="isian w-full"
                                        />
                                        <span class="petunjuk-isian">"Menentukan data satuan kerja mana yang bisa dilihat akun ini."</span>
                                    </label>
                                </div>
                                <label class="mt-5 flex items-start gap-2.5">
                                    <input
                                        type="checkbox"
                                        prop:checked=edit_enabled
                                        on:change=move |ev| {
                                            set_edit_enabled.set(event_target_checked(&ev));
                                        }
                                        class="mt-0.5 h-4 w-4"
                                    />
                                    <span>
                                        <span class="block text-sm font-medium text-slate-50">
                                            "Akun aktif"
                                        </span>
                                        <span class="block text-sm text-slate-400">
                                            "Akun yang tidak aktif tidak bisa masuk ke aplikasi mana pun."
                                        </span>
                                    </span>
                                </label>
                                <div class="mt-5 flex flex-wrap items-center gap-2">
                                    <button
                                        type="submit"
                                        disabled=move || saving.get()
                                        class="tombol tombol-utama"
                                    >
                                        {move || if saving.get() { "Menyimpan…" } else { "Simpan" }}
                                    </button>
                                    <Show when=move || !orig_enabled.get()>
                                        <button
                                            type="button"
                                            data-testid="suspend-user-explicit"
                                            disabled=move || saving.get()
                                            on:click=move |_| {
                                                tegaskan.dispatch_local(untrack(user_id));
                                            }
                                            class="tombol tombol-garis"
                                            title="Menetapkan akun nonaktif oleh admin: akun yang dimatikan otomatis tak akan menyala sendiri saat pegawainya kembali aktif di MySIMKARI"
                                        >
                                            "Tetapkan nonaktif oleh admin"
                                        </button>
                                    </Show>
                                </div>
                            </div>
                            <p class="text-sm text-slate-400">
                                "Akun dibuat " {user_created} " · ID internal "
                                <code class="break-all font-mono text-xs">{user_id_str}</code>
                            </p>
                        </form>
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

#[cfg(test)]
mod tests {
    use super::changed_flag;

    #[test]
    fn enabled_is_sent_only_when_the_admin_changed_it() {
        assert_eq!(
            changed_flag(false, false),
            None,
            "profil saja pada akun nonaktif: tak ada enabled"
        );
        assert_eq!(changed_flag(true, true), None);
        assert_eq!(changed_flag(true, false), Some(true));
        assert_eq!(changed_flag(false, true), Some(false));
    }
}
