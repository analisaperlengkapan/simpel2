//! Password Change Page
//!
//! Self-service password change for authenticated users.
//! REQ-PORTAL-006

use crate::components::feedback::{ErrorBanner, SuccessBanner};
use crate::components::layout::{KepalaHalaman, MainLayout};
use crate::utils::app_state::{use_api_client, use_app_state};
use crate::utils::authenc_api::ChangePasswordRequest;
use leptos::prelude::*;
use leptos::task::spawn_local;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{CHECK_CIRCLE, CIRCLE, EYE, EYE_SLASH};

/// Password strength level
#[derive(Clone, Copy, PartialEq)]
enum PasswordStrength {
    Weak,
    Fair,
    Good,
    Strong,
}

impl PasswordStrength {
    fn label(&self) -> &'static str {
        match self {
            Self::Weak => "Lemah",
            Self::Fair => "Cukup",
            Self::Good => "Baik",
            Self::Strong => "Kuat",
        }
    }

    fn color(&self) -> &'static str {
        match self {
            Self::Weak => "bg-danger-500",
            Self::Fair => "bg-warning-500",
            Self::Good => "bg-info-500",
            Self::Strong => "bg-success-500",
        }
    }

    fn width(&self) -> &'static str {
        match self {
            Self::Weak => "w-1/4",
            Self::Fair => "w-2/4",
            Self::Good => "w-3/4",
            Self::Strong => "w-full",
        }
    }
}

/// Calculate password strength
fn calculate_strength(password: &str) -> PasswordStrength {
    let mut score = 0;
    if password.len() >= 8 {
        score += 1;
    }
    if password.len() >= 12 {
        score += 1;
    }
    if password.chars().any(|c| c.is_uppercase()) {
        score += 1;
    }
    if password.chars().any(|c| c.is_lowercase()) {
        score += 1;
    }
    if password.chars().any(|c| c.is_ascii_digit()) {
        score += 1;
    }
    if password.chars().any(|c| !c.is_alphanumeric()) {
        score += 1;
    }

    match score {
        0..=2 => PasswordStrength::Weak,
        3 => PasswordStrength::Fair,
        4..=5 => PasswordStrength::Good,
        _ => PasswordStrength::Strong,
    }
}

/// Satu syarat kata sandi: teksnya, dan apakah sandi yang diketik sudah memenuhinya.
type Syarat = (&'static str, fn(&str) -> bool);

/// Password change page
#[component]
pub fn PasswordChangePage() -> impl IntoView {
    let api = use_api_client();
    // Resolved here, at render time, so the async submit handler can move it
    // into its task: the reactive Owner is gone after the first `.await`.
    let app_state = use_app_state();

    // Obtain the top-level user_session writer so we can update the reactive
    // signal after a successful password change.  Without this, route guards
    // that read the signal would still see `require_password_change = true`
    // and redirect the user back here in a loop.
    let set_user_session = use_context::<WriteSignal<Option<crate::features::auth::UserSession>>>();

    let (current_password, set_current_password) = signal(String::new());
    let (new_password, set_new_password) = signal(String::new());
    let (confirm_password, set_confirm_password) = signal(String::new());
    let (loading, set_loading) = signal(false);
    let (error, set_error) = signal(Option::<String>::None);
    let (success, set_success) = signal(Option::<String>::None);
    let (show_current, set_show_current) = signal(false);
    let (show_new, set_show_new) = signal(false);

    let password_strength = Signal::derive(move || {
        let pw = new_password.get();
        if pw.is_empty() {
            None
        } else {
            Some(calculate_strength(&pw))
        }
    });

    let passwords_match = Signal::derive(move || {
        let np = new_password.get();
        let cp = confirm_password.get();
        np == cp
    });

    let can_submit = Signal::derive(move || {
        !current_password.get().is_empty()
            && new_password.get().len() >= 8
            && passwords_match.get()
            && !loading.get()
    });

    let handle_submit = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let api = api.clone();
        // `RwSignal` is `Copy`, so the render-time handle travels into the
        // async task without dragging the (already disposed) Owner along.
        let app_state = app_state;
        set_loading.set(true);
        set_error.set(None);
        set_success.set(None);

        spawn_local(async move {
            let req = ChangePasswordRequest {
                current_password: current_password.get(),
                new_password: new_password.get(),
            };

            match api.change_password(&req).await {
                Ok(()) => {
                    set_success.set(Some(
                        "Kata sandi berhasil diubah. Mengalihkan ke halaman utama…".to_string(),
                    ));
                    set_current_password.set(String::new());
                    set_new_password.set(String::new());
                    set_confirm_password.set(String::new());

                    // Clear the require_password_change flag from the local
                    // session so the user is no longer redirected back here.
                    // The backend already cleared the flag in the DB; a token
                    // refresh will eventually embed the updated claim, but we
                    // update localStorage immediately for a responsive UX.
                    if let Some(mut session) = crate::features::auth::AuthService::load_session() {
                        session.require_password_change = false;

                        // Immediately refresh the JWT so the new token embeds
                        // `require_password_change: false`.  Without this, the
                        // stale JWT still carries the old claim and backend
                        // endpoints like GET /me will return 403.
                        if let Some(ref refresh_token) = session.refresh_token {
                            match crate::features::auth::AuthService::refresh_token(refresh_token)
                                .await
                            {
                                Ok(token_response) => {
                                    crate::features::auth::AuthService::update_session_token(
                                        &token_response,
                                    );
                                    // Reload the session which now has the fresh JWT
                                    if let Some(refreshed) =
                                        crate::features::auth::AuthService::load_session()
                                    {
                                        session = refreshed;
                                        // Ensure the flag is cleared even if the
                                        // new JWT hasn't propagated the DB change
                                        // yet (edge case with replication lag).
                                        session.require_password_change = false;
                                    }
                                }
                                Err(e) => {
                                    // Token refresh failed — continue with the
                                    // local-only flag clear.  The next automatic
                                    // refresh cycle will pick up the new JWT.
                                    leptos::logging::warn!(
                                        "Token refresh after password change failed: {}",
                                        e
                                    );
                                }
                            }
                        }

                        crate::features::auth::AuthService::save_session(&session);

                        // Also update the reactive user_session signal so that
                        // route guards (WithAuth, WithAdminAuth, inline guards)
                        // see the updated flag immediately without waiting for
                        // a token refresh or page reload.
                        if let Some(setter) = set_user_session {
                            setter.set(Some(session.clone()));
                        }
                        crate::utils::app_state::app_state_login(app_state, session);
                    }

                    // Pesan sukses disimpan lintas halaman, lalu pengguna dialihkan. Memperbarui sinyal
                    // sesi di atas membuat penjaga rute merender ulang dan MEMBONGKAR halaman ini, jadi
                    // pesan di halaman ini bisa hilang tanpa
                    // pengguna pernah tahu kata sandinya sudah berubah. Pengalihan penuh juga memuat
                    // ulang token yang baru.
                    crate::utils::catatan_sekali::simpan(
                        "Kata sandi berhasil diubah. Anda sekarang masuk dengan kata sandi baru.",
                    );
                    let target = crate::features::auth::AuthService::take_post_login_redirect()
                        .unwrap_or_else(|| "/portal/dashboard".to_string());
                    if let Some(window) = web_sys::window() {
                        let _ = window.location().set_href(&target);
                    }
                }
                Err(e) => set_error.set(Some(format!("Gagal mengubah kata sandi: {}", e))),
            }
            set_loading.set(false);
        });
    };

    // authenc's policy requires a lower-case letter too (see `PasswordPolicyConfig::default`); the list
    // used to omit it, so a password that ticked every box could be refused.
    let syarat: [Syarat; 5] = [
        ("Minimal 8 karakter", |p| p.len() >= 8),
        ("Huruf besar", |p| p.chars().any(|c| c.is_uppercase())),
        ("Huruf kecil", |p| p.chars().any(|c| c.is_lowercase())),
        ("Angka", |p| p.chars().any(|c| c.is_ascii_digit())),
        ("Karakter khusus", |p| {
            p.chars().any(|c| !c.is_alphanumeric())
        }),
    ];

    view! {
        <MainLayout>
            <KepalaHalaman
                judul="Ubah kata sandi"
                keterangan="Jangan memakai kata sandi yang sama dengan aplikasi lain."
            />

            <div class="max-w-lg">
                {move || success.get().map(|msg| view! { <SuccessBanner message=msg /> })}
                {move || error.get().map(|msg| view! { <ErrorBanner message=msg /> })}

                <form on:submit=handle_submit class="kartu space-y-5 p-5">
                    <IsianSandi
                        id="sandi-sekarang"
                        label="Kata sandi saat ini"
                        autocomplete="current-password"
                        nilai=current_password
                        set_nilai=set_current_password
                        tampak=show_current
                        set_tampak=set_show_current
                    />

                    <div>
                        <IsianSandi
                            id="sandi-baru"
                            label="Kata sandi baru"
                            autocomplete="new-password"
                            nilai=new_password
                            set_nilai=set_new_password
                            tampak=show_new
                            set_tampak=set_show_new
                        />
                        {move || {
                            password_strength
                                .get()
                                .map(|strength| {
                                    view! {
                                        <div class="mt-2.5 flex items-center gap-3">
                                            <div class="h-1.5 flex-1 overflow-hidden rounded-sm bg-grafik-jalur">
                                                <div class=format!(
                                                    "h-full rounded-sm {} {}",
                                                    strength.color(),
                                                    strength.width(),
                                                )></div>
                                            </div>
                                            <p class="shrink-0 text-xs text-slate-400">
                                                "Kekuatan: "
                                                <span class="font-medium text-slate-200">
                                                    {strength.label()}
                                                </span>
                                            </p>
                                        </div>
                                    }
                                })
                        }}
                        <ul class="mt-2.5 grid gap-1 text-sm sm:grid-cols-2">
                            {syarat
                                .into_iter()
                                .map(|(teks, lulus)| {
                                    let sudah = Memo::new(move |_| lulus(&new_password.get()));
                                    view! {
                                        <li
                                            class="flex items-center gap-2"
                                            class=("text-success-400", move || sudah.get())
                                            class=("text-slate-400", move || !sudah.get())
                                        >
                                            {move || {
                                                if sudah.get() {
                                                    view! { <AppIcon icon=CHECK_CIRCLE /> }
                                                } else {
                                                    view! { <AppIcon icon=CIRCLE /> }
                                                }
                                            }}
                                            {teks}
                                            <span class="sr-only">
                                                {move || {
                                                    if sudah.get() { "(terpenuhi)" } else { "(belum)" }
                                                }}
                                            </span>
                                        </li>
                                    }
                                })
                                .collect_view()}
                        </ul>
                    </div>

                    <div>
                        <label class="label-isian" for="sandi-ulang">
                            "Ulangi kata sandi baru"
                        </label>
                        <input
                            id="sandi-ulang"
                            type="password"
                            autocomplete="new-password"
                            prop:value=confirm_password
                            on:input=move |ev| set_confirm_password.set(event_target_value(&ev))
                            required=true
                            class="isian w-full"
                        />
                        {move || {
                            (!confirm_password.get().is_empty() && !passwords_match.get())
                                .then(|| {
                                    view! {
                                        <p class="galat-isian">"Belum sama dengan kata sandi baru"</p>
                                    }
                                })
                        }}
                    </div>

                    <button
                        type="submit"
                        disabled=move || !can_submit.get()
                        class="tombol tombol-utama"
                    >
                        {move || if loading.get() { "Menyimpan…" } else { "Ubah kata sandi" }}
                    </button>
                </form>
            </div>
        </MainLayout>
    }
}

/// Isian kata sandi dengan tombol lihat/sembunyikan.
#[component]
fn IsianSandi(
    id: &'static str,
    label: &'static str,
    autocomplete: &'static str,
    nilai: ReadSignal<String>,
    set_nilai: WriteSignal<String>,
    tampak: ReadSignal<bool>,
    set_tampak: WriteSignal<bool>,
) -> impl IntoView {
    view! {
        <div>
            <label class="label-isian" for=id>
                {label}
            </label>
            <div class="relative">
                <input
                    id=id
                    type=move || if tampak.get() { "text" } else { "password" }
                    autocomplete=autocomplete
                    prop:value=nilai
                    on:input=move |ev| set_nilai.set(event_target_value(&ev))
                    required=true
                    class="isian w-full !pr-11"
                />
                <button
                    type="button"
                    on:click=move |_| set_tampak.update(|t| *t = !*t)
                    class="tombol tombol-hantu tombol-ikon tombol-kecil absolute right-1 top-1/2 -translate-y-1/2"
                    aria-label=move || {
                        if tampak.get() { "Sembunyikan kata sandi" } else { "Tampilkan kata sandi" }
                    }
                >
                    {move || {
                        if tampak.get() {
                            view! { <AppIcon icon=EYE_SLASH /> }
                        } else {
                            view! { <AppIcon icon=EYE /> }
                        }
                    }}
                </button>
            </div>
        </div>
    }
}
