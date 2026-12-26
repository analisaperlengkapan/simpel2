//! Users Management Page (Admin)
//!
//! CRUD operations for user accounts with search, pagination, and filters.
//! REQ-PORTAL-010

use crate::components::feedback::{EmptyPanel, ErrorBanner, LoadingPanel, SuccessBanner};
use crate::components::halaman::Halaman;
use crate::components::layout::{KepalaHalaman, MainLayout, RemahAdmin};
use crate::features::admin::temp_password;
use crate::utils::app_state::{use_api_client, use_main_layout_session_and_logout};
use crate::utils::authenc_api::{CreateUserRequest, IamUser, PegawaiLookup, UpdateUserRequest};
use leptos::prelude::*;
use leptos::task::spawn_local;
use lib_ui::components::icon::AppIcon;
use lib_ui::components::{Avatar, AvatarSize, foto_pegawai_url};
use lib_ui::hooks::use_latest::LatestOnly;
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

    // Form fields for new user
    let (new_username, set_new_username) = signal(String::new());
    let (new_email, set_new_email) = signal(String::new());
    let (new_first_name, set_new_first_name) = signal(String::new());
    let (new_last_name, set_new_last_name) = signal(String::new());
    let (new_nip, set_new_nip) = signal(String::new());
    let (new_jabatan, set_new_jabatan) = signal(String::new());
    let (new_satker, set_new_satker) = signal(String::new());
    // Empty the identity fields a previous lookup filled. Without this,
    // clearing the preview or a failed re-lookup would leave employee A's
    // name, email and satker next to employee B's NIP.
    let reset_lookup_fields = move || {
        set_new_username.set(String::new());
        set_new_email.set(String::new());
        set_new_first_name.set(String::new());
        set_new_last_name.set(String::new());
        set_new_jabatan.set(String::new());
        set_new_satker.set(String::new());
    };
    // The MySIMKARI record fetched by NIP. When present, the identity fields
    // below are read-only and the request is built from this record, not from
    // what the admin typed; `None` keeps the manual fallback for people who
    // are not in MySIMKARI.
    let (lookup_result, set_lookup_result) = signal(Option::<PegawaiLookup>::None);
    let (looking_up, set_looking_up) = signal(false);
    let (lookup_error, set_lookup_error) = signal(Option::<String>::None);
    // Create failures must be visible inside the open modal, not on the page
    // behind its overlay.
    let (create_error, set_create_error) = signal(Option::<String>::None);
    // A retired/inactive employee must not become an active account.
    let pegawai_nonaktif = Memo::new(move |_| {
        lookup_result.get().is_some_and(|p| {
            let status = p.status.trim().to_ascii_lowercase();
            !status.is_empty() && status != "aktif"
        })
    });
    // An unresolved satker join leaves `satker_code` empty; a scoped account
    // without a work unit cannot be provisioned safely.
    let pegawai_tanpa_satker = Memo::new(move |_| {
        lookup_result
            .get()
            .is_some_and(|p| p.satker_code.trim().is_empty())
    });
    // A lookup answer may arrive after the admin edited the NIP or closed the
    // form. Only the newest ticket may publish; older answers are dropped
    // before they touch any signal.
    let lookup_latest = LatestOnly::new();
    let (creating, set_creating) = signal(false);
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

    // NIP → MySIMKARI employee data. The lookup fills the identity fields and
    // locks them; the admin only confirms. A failed lookup leaves the form
    // usable for the manual fallback (an account that is not a pegawai).
    let do_lookup = {
        let api = api.clone();
        move || {
            let nip = new_nip.get().trim().to_string();
            if nip.is_empty() {
                set_lookup_error.set(Some("Isi NIP terlebih dahulu.".to_string()));
                return;
            }
            if lookup_result.get_untracked().is_some() {
                reset_lookup_fields();
            }
            let ticket = lookup_latest.ticket();
            let api = api.clone();
            set_looking_up.set(true);
            set_lookup_error.set(None);
            set_lookup_result.set(None);
            spawn_local(async move {
                let result = api.iam_lookup_pegawai(&nip).await;
                if !lookup_latest.is_current(ticket) {
                    return;
                }
                match result {
                    Ok(p) => {
                        set_new_username.set(p.nip.clone());
                        // MySIMKARI sometimes has no email; the institutional
                        // `<nip>@kejaksaan.go.id` is the same fallback the seed uses.
                        set_new_email.set(if p.email.trim().is_empty() {
                            format!("{}@kejaksaan.go.id", p.nip)
                        } else {
                            p.email.clone()
                        });
                        let (first, last) = split_nama(&p.nama);
                        set_new_first_name.set(first);
                        set_new_last_name.set(last.unwrap_or_default());
                        set_new_jabatan.set(p.jabatan.clone());
                        set_new_satker.set(p.satker_code.clone());
                        set_lookup_result.set(Some(p));
                    }
                    Err(e) => set_lookup_error.set(Some(lookup_error_message(&e))),
                }
                set_looking_up.set(false);
            });
        }
    };
    let handle_lookup = {
        let do_lookup = do_lookup.clone();
        move |_| do_lookup()
    };
    // Enter in the NIP field searches, it does not submit the account form.
    let handle_lookup_key = move |ev: web_sys::KeyboardEvent| {
        if ev.key() == "Enter" {
            ev.prevent_default();
            do_lookup();
        }
    };

    // Trigger signals for create and toggle
    let (create_trigger, set_create_trigger) = signal(0u32);
    let (toggle_trigger, set_toggle_trigger) = signal(Option::<(String, bool)>::None);

    // Create user effect
    {
        let api = api.clone();
        let load = load_users.clone();
        Effect::new(move || {
            let count = create_trigger.get();
            if count == 0 {
                return;
            }
            let api = api.clone();
            let load = load.clone();
            set_creating.set(true);
            set_error.set(None);
            set_create_error.set(None);

            // The panel holds the ONLY copy of the previous account's password. It
            // is never replaced behind the admin's back: a second account cannot be
            // created until they have confirmed they copied it (the Add button is
            // disabled meanwhile, and this guards the form that was already open).
            if temp_credential.get_untracked().is_some() {
                set_creating.set(false);
                set_error.set(Some(
                    "Salin dulu kata sandi sementara di atas dan tutup panelnya, baru tambah pengguna lain."
                        .to_string(),
                ));
                return;
            }

            spawn_local(async move {
                let lookup = lookup_result.get_untracked();
                if lookup.as_ref().is_some_and(|p| {
                    let status = p.status.trim().to_ascii_lowercase();
                    !status.is_empty() && status != "aktif"
                }) {
                    set_error.set(Some(
                        "Pegawai ini berstatus tidak aktif di MySIMKARI; akun tidak dibuat."
                            .to_string(),
                    ));
                    set_creating.set(false);
                    return;
                }

                // A NIP that already has an account is not a second account,
                // even when that account uses a custom username. The lookup
                // finds it by the stored NIP; the create endpoint re-checks a
                // known roster NIP as well, so clearing the preview cannot
                // bypass this.
                if let Some(p) = lookup.as_ref().filter(|p| p.sudah_terdaftar) {
                    set_error.set(Some(if p.nip_account_count > 1 {
                        format!(
                            "NIP ini sudah dipakai {} akun. Bereskan duplikatnya sebelum membuat akun baru.",
                            p.nip_account_count
                        )
                    } else {
                        "NIP ini sudah memiliki akun. Buka detail pengguna yang ada.".to_string()
                    }));
                    set_creating.set(false);
                    return;
                }

                // The NIP-shaped username may belong to a different account.
                // Creating with `username = NIP` would fail, so explain it now.
                if lookup.as_ref().is_some_and(|p| p.username_taken) {
                    set_error.set(Some(
                        "NIP ini sudah dipakai sebagai nama pengguna akun lain. Buka detail pengguna \
                         tersebut atau kosongkan data dan isi manual dengan username lain."
                            .to_string(),
                    ));
                    set_creating.set(false);
                    return;
                }

                // An employee whose satker did not resolve cannot become a
                // scoped account: the user store would persist the empty code.
                if lookup
                    .as_ref()
                    .is_some_and(|p| p.satker_code.trim().is_empty())
                {
                    set_error.set(Some(
                        "Satker pegawai belum terpetakan di MySIMKARI; akun tidak dibuat. \
                         Perbaiki data roster atau kosongkan data dan isi manual."
                            .to_string(),
                    ));
                    set_creating.set(false);
                    return;
                }

                // One random password per account. No browser randomness, no
                // account: see `temp_password` for why there is no fallback.
                let Some(password) = temp_password::generate() else {
                    set_error.set(Some(
                        "Gagal membuat pengguna: browser ini tidak menyediakan pengacak yang aman, \
                         jadi kata sandi sementara tidak dapat dibuat. Gunakan peramban yang lebih baru."
                            .to_string(),
                    ));
                    set_creating.set(false);
                    return;
                };
                // When the employee came from MySIMKARI, its identity wins over
                // the (read-only) inputs: the account is tied to that NIP, post
                // and satker, not to whatever was left in the form.
                let username = lookup
                    .as_ref()
                    .map(|p| p.nip.clone())
                    .unwrap_or_else(|| new_username.get());
                // `nama` is the authoritative MySIMKARI spelling. A manual
                // account keeps only first/last, so a later rename cannot
                // leave a stale full name matching searches.
                let nama = lookup.as_ref().map(|p| p.nama.clone());
                let req = CreateUserRequest {
                    username: username.clone(),
                    email: new_email.get(),
                    password: password.clone(),
                    first_name: if new_first_name.get().is_empty() {
                        None
                    } else {
                        Some(new_first_name.get())
                    },
                    last_name: if new_last_name.get().is_empty() {
                        None
                    } else {
                        Some(new_last_name.get())
                    },
                    enabled: true,
                    nama,
                    nip: lookup
                        .as_ref()
                        .map(|p| p.nip.clone())
                        .or_else(|| non_empty(&new_nip.get())),
                    jabatan: lookup
                        .as_ref()
                        .map(|p| p.jabatan.clone())
                        .or_else(|| non_empty(&new_jabatan.get())),
                    satker_code: lookup
                        .as_ref()
                        .map(|p| p.satker_code.clone())
                        .or_else(|| non_empty(&new_satker.get())),
                };

                match api.iam_create_user(&req).await {
                    Ok(created) => {
                        // The account now has a password that only the admin has
                        // seen. Make it temporary: the user must pick their own
                        // at the first login.
                        let must_change = UpdateUserRequest {
                            require_password_change: Some(true),
                            ..Default::default()
                        };
                        let enforced = match api.iam_update_user(&created.id, &must_change).await {
                            Ok(_) => true,
                            Err(e) => {
                                set_error.set(Some(format!(
                                    "Pengguna dibuat, tetapi kewajiban mengganti kata sandi gagal \
                                     ditetapkan ({e}). Nonaktifkan akun ini lalu buat ulang."
                                )));
                                false
                            }
                        };
                        set_temp_credential.set(Some(TempCredential {
                            username,
                            password,
                            enforced,
                        }));
                        set_success.set(Some("Pengguna berhasil dibuat".to_string()));
                        set_show_create_modal.set(false);
                        set_new_username.set(String::new());
                        set_new_email.set(String::new());
                        set_new_first_name.set(String::new());
                        set_new_last_name.set(String::new());
                        set_new_nip.set(String::new());
                        set_new_jabatan.set(String::new());
                        set_new_satker.set(String::new());
                        set_lookup_result.set(None);
                        set_lookup_error.set(None);
                        set_create_error.set(None);
                        load();
                    }
                    Err(e) => set_create_error.set(Some(format!(
                        "Gagal membuat pengguna: {}",
                        lookup_error_message(&e)
                    ))),
                }
                set_creating.set(false);
            });
        });
    }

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
                    on:click=move |_| {
                        set_lookup_result.set(None);
                        set_lookup_error.set(None);
                        set_create_error.set(None);
                        set_show_create_modal.set(true);
                    }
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
                                            let nama = format!(
                                                "{} {}",
                                                user.first_name.as_deref().unwrap_or(""),
                                                user.last_name.as_deref().unwrap_or(""),
                                            )
                                                .trim()
                                                .to_string();
                                            let nama = if nama.is_empty() {
                                                user.username.clone()
                                            } else {
                                                nama
                                            };
                                            view! {
                                                <tr>
                                                    <td>
                                                        <a
                                                            href=format!("/portal/admin/users/{}", user.id)
                                                            class="tautan font-medium"
                                                        >
                                                            {nama}
                                                        </a>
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

            // Create user modal
            <Show when=move || show_create_modal.get()>
                <div class="tirai">
                    <div
                        class="dialog max-h-[90dvh] max-w-lg overflow-y-auto"
                        role="dialog"
                        aria-modal="true"
                        aria-labelledby="tambah-pengguna-judul"
                    >
                        <h2
                            id="tambah-pengguna-judul"
                            class="mb-4 text-base font-semibold text-slate-50"
                        >
                            "Tambah pengguna baru"
                        </h2>
                        <form
                            on:submit=move |ev: web_sys::SubmitEvent| {
                                ev.prevent_default();
                                set_create_trigger.set(create_trigger.get() + 1);
                            }
                            class="space-y-4"
                        >
                            <div class="rounded-lg border border-garis bg-surface-muted p-4">
                                <label class="label-isian">
                                    "Cari pegawai dari MySIMKARI"
                                </label>
                                <div class="flex gap-2">
                                    <input
                                        type="text"
                                        inputmode="numeric"
                                        data-testid="new-user-nip"
                                        prop:value=new_nip
                                        on:input=move |ev| {
                                            set_new_nip.set(event_target_value(&ev));
                                            set_lookup_error.set(None);
                                            // A changed NIP supersedes an in-flight answer.
                                            lookup_latest.ticket();
                                            set_looking_up.set(false);
                                            // A changed NIP no longer belongs to the record
                                            // that was fetched; drop it so no stale identity
                                            // can be submitted under the new number.
                                            if lookup_result.get_untracked().is_some() {
                                                set_lookup_result.set(None);
                                                reset_lookup_fields();
                                            }
                                        }
                                        on:keydown={
                                            let handle_lookup_key = handle_lookup_key.clone();
                                            move |ev| handle_lookup_key(ev)
                                        }
                                        placeholder="NIP pegawai"
                                            aria-label="NIP pegawai"
                                        class="isian flex-1"
                                    />
                                    <button
                                        type="button"
                                        data-testid="lookup-pegawai"
                                        on:click={
                                            let handle_lookup = handle_lookup.clone();
                                            move |ev| handle_lookup(ev)
                                        }
                                        disabled=move || looking_up.get()
                                        class="tombol tombol-garis"
                                    >
                                        {move || {
                                            if looking_up.get() { "Mencari…" } else { "Cari" }
                                        }}
                                    </button>
                                </div>
                                <p class="petunjuk-isian">
                                    "Nama, jabatan, dan satuan kerja diisi otomatis dari MySIMKARI."
                                </p>
                            </div>
                            {move || {
                                lookup_error
                                    .get()
                                    .map(|msg| view! {
                                        <p class="pesan pesan-bahaya" role="alert">
                                            {msg}
                                        </p>
                                    })
                            }}
                            {move || {
                                lookup_result
                                    .get()
                                    .map(|p| {
                                        let sudah = p.sudah_terdaftar;
                                        let username_taken = p.username_taken;
                                        let account_count = p.nip_account_count;
                                        let satker_missing = p.satker_code.trim().is_empty();
                                        let satker_label =
                                            match (p.nama_satker.trim(), p.satker_code.trim()) {
                                                ("", "") => "Satker belum terpetakan".to_string(),
                                                (name, "") => name.to_string(),
                                                ("", code) => code.to_string(),
                                                (name, code) => format!("{name} ({code})"),
                                            };
                                        let user_id = p.user_id.clone();
                                        let username_owner_id = p.username_owner_id.clone();
                                        let foto = p.foto.clone();
                                        let nama = p.nama.clone();
                                        let status_label = status_pegawai_label(&p.status);
                                        let detail_link = |id: Option<String>| {
                                            id.map(|id| {
                                                view! {
                                                    <a
                                                        href=format!("/portal/admin/users/{}", id)
                                                        class="tautan"
                                                    >
                                                        "Buka detail pengguna"
                                                    </a>
                                                }
                                                .into_any()
                                            })
                                        };
                                        view! {
                                            <div
                                                class="kartu p-4"
                                                data-testid="pegawai-preview"
                                            >
                                                <div class="flex items-start gap-3">
                                                    <Avatar
                                                        src=foto_pegawai_url(foto.as_deref())
                                                            .unwrap_or_default()
                                                        name=nama.clone()
                                                        size=AvatarSize::Large
                                                    />
                                                    <div class="min-w-0 flex-1">
                                                        <p class="font-semibold text-slate-50 break-words">
                                                            {nama.clone()}
                                                        </p>
                                                        <p class="text-sm text-slate-300 break-words">
                                                            {p.jabatan.clone()}
                                                        </p>
                                                        <p class="text-sm text-slate-400 break-words">
                                                            {satker_label}
                                                        </p>
                                                        <p class="petunjuk-isian">
                                                            "Pangkat: " {p.pangkat.clone()} " / "
                                                            {p.golongan.clone()}
                                                        </p>
                                                        <p class="petunjuk-isian">
                                                            {status_label}
                                                        </p>
                                                    </div>
                                                </div>
                                                {if sudah {
                                                    view! {
                                                        <div class="pesan pesan-awas mt-3">
                                                            <p>
                                                                "NIP ini sudah memiliki akun."
                                                                {if account_count > 1 {
                                                                    format!(
                                                                        " Ditemukan {account_count} akun dengan NIP ini; bereskan duplikatnya sebelum membuat akun baru."
                                                                    )
                                                                } else {
                                                                    String::new()
                                                                }}
                                                                " "
                                                                {detail_link(user_id.clone())}
                                                            </p>
                                                            {username_owner_id
                                                                .clone()
                                                                .map(|id| {
                                                                    view! {
                                                                        <p class="mt-1">
                                                                            "NIP ini dipakai sebagai nama pengguna akun lain: "
                                                                            {detail_link(Some(id))}
                                                                        </p>
                                                                    }
                                                                })}
                                                        </div>
                                                    }
                                                        .into_any()
                                                } else if username_taken {
                                                    view! {
                                                        <div class="pesan pesan-awas mt-3">
                                                            <p>
                                                                "NIP ini sudah dipakai sebagai nama pengguna akun lain. "
                                                                {detail_link(user_id.clone())}
                                                            </p>
                                                        </div>
                                                    }
                                                        .into_any()
                                                } else if satker_missing {
                                                    view! {
                                                        <div
                                                            class="pesan pesan-bahaya mt-3"
                                                            role="alert"
                                                        >
                                                            "Satker pegawai ini belum terpetakan di MySIMKARI. "
                                                            "Akun tidak dapat dibuat sampai data roster diperbaiki; "
                                                            "atau kosongkan data dan isi manual dengan kode satker yang benar."
                                                        </div>
                                                    }
                                                        .into_any()
                                                } else {
                                                    view! {
                                                        <p class="mt-3 text-sm text-slate-300">
                                                            "Data di atas diambil dari MySIMKARI dan akan "
                                                            "disimpan apa adanya. Periksa, lalu tekan Buat pengguna."
                                                        </p>
                                                    }
                                                        .into_any()
                                                }}
                                                <button
                                                    type="button"
                                                    on:click=move |_| {
                                                        lookup_latest.ticket();
                                                        set_looking_up.set(false);
                                                        set_lookup_result.set(None);
                                                        set_lookup_error.set(None);
                                                        reset_lookup_fields();
                                                    }
                                                    class="tombol tombol-hantu tombol-kecil mt-3"
                                                >
                                                    "Kosongkan dan isi manual"
                                                </button>
                                            </div>
                                        }
                                    })
                            }}
                            <div>
                                <label class="label-isian">
                                    "Nama pengguna (wajib)"
                                </label>
                                <input
                                    type="text"
                                    data-testid="new-user-username"
                                    prop:value=new_username
                                    on:input=move |ev| {
                                        set_new_username.set(event_target_value(&ev))
                                    }
                                    readonly=move || lookup_result.get().is_some()
                                    required=true
                                    class="isian w-full"
                                />
                                <p class="petunjuk-isian">
                                    "Diisi NIP bila datanya diambil dari MySIMKARI."
                                </p>
                            </div>
                            <div>
                                <label class="label-isian">
                                    "Email (wajib)"
                                </label>
                                <input
                                    type="email"
                                    data-testid="new-user-email"
                                    prop:value=new_email
                                    on:input=move |ev| {
                                        set_new_email.set(event_target_value(&ev))
                                    }
                                    readonly=move || lookup_result.get().is_some()
                                    required=true
                                    class="isian w-full"
                                />
                            </div>
                            <div class="grid gap-4 sm:grid-cols-2">
                                <div>
                                    <label class="label-isian">
                                        "Nama depan"
                                    </label>
                                    <input
                                        type="text"
                                        data-testid="new-user-first-name"
                                        prop:value=new_first_name
                                        on:input=move |ev| {
                                            set_new_first_name.set(event_target_value(&ev))
                                        }
                                        readonly=move || lookup_result.get().is_some()
                                        class="isian w-full"
                                    />
                                </div>
                                <div>
                                    <label class="label-isian">
                                        "Nama belakang"
                                    </label>
                                    <input
                                        type="text"
                                        data-testid="new-user-last-name"
                                        prop:value=new_last_name
                                        on:input=move |ev| {
                                            set_new_last_name.set(event_target_value(&ev))
                                        }
                                        readonly=move || lookup_result.get().is_some()
                                        class="isian w-full"
                                    />
                                </div>
                            </div>
                            <div class="grid gap-4 sm:grid-cols-2">
                                <div>
                                    <label class="label-isian">
                                        "Jabatan"
                                    </label>
                                    <input
                                        type="text"
                                        data-testid="new-user-jabatan"
                                        prop:value=new_jabatan
                                        on:input=move |ev| {
                                            set_new_jabatan.set(event_target_value(&ev))
                                        }
                                        readonly=move || lookup_result.get().is_some()
                                        class="isian w-full"
                                    />
                                </div>
                                <div>
                                    <label class="label-isian">
                                        "Kode satker"
                                    </label>
                                    <input
                                        type="text"
                                        data-testid="new-user-satker"
                                        prop:value=new_satker
                                        on:input=move |ev| {
                                            set_new_satker.set(event_target_value(&ev))
                                        }
                                        readonly=move || lookup_result.get().is_some()
                                        class="isian w-full"
                                    />
                                </div>
                            </div>
                            <p class="text-xs text-slate-400">
                                "Kode satker menentukan data yang dapat dilihat akun. Saat memakai data "
                                "MySIMKARI, kode ini terisi otomatis."
                            </p>
                            <p class="text-sm text-slate-400">
                                "Kata sandi sementara dibuat otomatis dan ditampilkan sekali. Pengguna wajib menggantinya saat pertama kali masuk."
                            </p>
                            {move || {
                                create_error
                                    .get()
                                    .map(|msg| view! {
                                        <p class="pesan pesan-bahaya" role="alert">
                                            {msg}
                                        </p>
                                    })
                            }}
                            <div class="flex justify-end gap-2 pt-2">
                                <button
                                    type="button"
                                    on:click=move |_| {
                                        lookup_latest.ticket();
                                        set_looking_up.set(false);
                                        // A canceled lookup must not leave its identity
                                        // fields behind for the next NIP. Manually typed
                                        // values (no lookup) are kept as a draft.
                                        if lookup_result.get_untracked().is_some() {
                                            reset_lookup_fields();
                                        }
                                        set_lookup_result.set(None);
                                        set_lookup_error.set(None);
                                        set_create_error.set(None);
                                        set_show_create_modal.set(false);
                                    }
                                    class="tombol tombol-garis"
                                >
                                    "Batal"
                                </button>
                                <button
                                    type="submit"
                                    disabled=move || {
                                        creating.get()
                                            || looking_up.get()
                                            || lookup_result.get().is_some_and(|p| {
                                                p.sudah_terdaftar || p.username_taken
                                            })
                                            || pegawai_nonaktif.get()
                                            || pegawai_tanpa_satker.get()
                                    }
                                    class="tombol tombol-utama"
                                >
                                    {move || {
                                        if creating.get() { "Membuat…" } else { "Buat pengguna" }
                                    }}
                                </button>
                            </div>
                        </form>
                    </div>
                </div>
            </Show>
        </MainLayout>
    }
}

/// A form field as an optional value: blank (or only spaces) means "not given", so
/// the backend never stores an empty string where it expects NULL.
pub(crate) fn non_empty(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// Split a MySIMKARI full name into the display pair the users table renders.
/// The full name is sent in `nama` only for a roster record; a manual account
/// keeps first/last as the single copy, so a later rename cannot leave a
/// stale full name matching searches.
pub(crate) fn split_nama(nama: &str) -> (String, Option<String>) {
    let nama = nama.trim();
    match nama.split_once(char::is_whitespace) {
        Some((first, rest)) => {
            let rest = rest.trim();
            (
                first.to_string(),
                (!rest.is_empty()).then(|| rest.to_string()),
            )
        }
        None => (nama.to_string(), None),
    }
}

/// `parse_response` wraps a non-2xx body as `HTTP <status>: <json>`. Show the
/// backend's `message` (the sentence written for a person) when there is one.
pub(crate) fn lookup_error_message(raw: &str) -> String {
    if let Some((_, body)) = raw.split_once(": ")
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(body)
        && let Some(message) = value.get("message").and_then(|m| m.as_str())
    {
        return message.to_string();
    }
    raw.to_string()
}

/// Label for the employee status shown in the lookup preview.
pub(crate) fn status_pegawai_label(status: &str) -> String {
    match status.trim().to_ascii_lowercase().as_str() {
        "" | "aktif" => "Status pegawai: aktif".to_string(),
        "nonaktif" => "Status pegawai: nonaktif".to_string(),
        other => format!("Status pegawai: {other}"),
    }
}

/// A form field as the value to send on an edit: only what the admin actually
/// changed. The form is filled from the profile as it was when the page opened, so
/// sending an untouched field would put that old value back over anything someone
/// else saved in the meantime (a satker move, say). Blank still means "leave as it
/// is", which also makes a field the admin emptied a no-op.
pub(crate) fn changed(edited: &str, original: &str) -> Option<String> {
    non_empty(edited).filter(|value| value != original.trim())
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

#[cfg(test)]
mod tests {
    use super::{changed, lookup_error_message, non_empty, split_nama, status_pegawai_label};

    #[test]
    fn blank_form_fields_are_not_given() {
        assert_eq!(non_empty(""), None);
        assert_eq!(non_empty("   "), None);
        assert_eq!(non_empty("\t\n"), None);
    }

    #[test]
    fn an_untouched_field_is_not_sent_back() {
        assert_eq!(changed("006019999010001KD", "006019999010001KD"), None);
        // Same value up to surrounding spaces is still untouched.
        assert_eq!(changed(" 006019999010001KD ", "006019999010001KD"), None);
        assert_eq!(changed("006019999010001KD", " 006019999010001KD"), None);
    }

    #[test]
    fn a_changed_field_is_sent_trimmed() {
        assert_eq!(
            changed(" 006019999020001KD ", "006019999010001KD"),
            Some("006019999020001KD".to_string())
        );
        // A field that was empty and is now filled is a change.
        assert_eq!(
            changed("Kepala Seksi", ""),
            Some("Kepala Seksi".to_string())
        );
    }

    #[test]
    fn an_emptied_field_is_left_alone() {
        assert_eq!(changed("", "006019999010001KD"), None);
        assert_eq!(changed("   ", "Kepala Seksi"), None);
    }

    #[test]
    fn given_form_fields_are_trimmed() {
        assert_eq!(
            non_empty("  199203142014031001 "),
            Some("199203142014031001".to_string())
        );
        assert_eq!(non_empty("Kepala Seksi"), Some("Kepala Seksi".to_string()));
    }

    #[test]
    fn a_full_name_splits_into_the_display_pair() {
        assert_eq!(
            split_nama("EFFENDI MARUAPEY, S.H., M.H."),
            (
                "EFFENDI".to_string(),
                Some("MARUAPEY, S.H., M.H.".to_string())
            )
        );
        assert_eq!(
            split_nama("  BUDI   SANTOSO "),
            ("BUDI".to_string(), Some("SANTOSO".to_string()))
        );
        assert_eq!(split_nama("SUDIRMAN"), ("SUDIRMAN".to_string(), None));
        assert_eq!(split_nama("   "), (String::new(), None));
    }

    #[test]
    fn a_backend_message_is_shown_instead_of_the_http_envelope() {
        let raw =
            r#"HTTP 404: {"error":"NotFound","message":"NIP 1 tidak ditemukan di MySIMKARI."}"#;
        assert_eq!(
            lookup_error_message(raw),
            "NIP 1 tidak ditemukan di MySIMKARI."
        );
        assert_eq!(
            lookup_error_message("Network error: offline"),
            "Network error: offline"
        );
    }

    #[test]
    fn employee_status_is_labelled() {
        assert_eq!(status_pegawai_label("aktif"), "Status pegawai: aktif");
        assert_eq!(status_pegawai_label(""), "Status pegawai: aktif");
        assert_eq!(status_pegawai_label("nonaktif"), "Status pegawai: nonaktif");
    }
}
