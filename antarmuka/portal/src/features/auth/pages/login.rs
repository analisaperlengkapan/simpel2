//! Login page component
//!
//! Authentication page with WebAuthn/Passkey as PRIMARY login method (MANDATORY),
//! plus traditional username+password with CAPTCHA as fallback.

use crate::components::feedback::Pemutar;
use crate::components::layout::{AuthLayout, LogoMasuk};
use crate::features::auth::{AuthService, LoginCredentials, LoginResult, UserSession};
use crate::utils::app_state::{AppState, use_api_client, use_app_state};
use crate::utils::webauthn;
use gloo_timers::callback::Timeout;
use leptos::prelude::*;
use leptos::task::spawn_local;
use lib_ui::components::captcha::Captcha;
use lib_ui::components::icon::AppIcon;
use phosphor_leptos::{FINGERPRINT, WARNING_CIRCLE};
use web_sys;

/// The validated Perlengkapan target in this visit's URL, if any.
fn resolve_perlengkapan_redirect_target() -> Option<String> {
    let search = web_sys::window()
        .and_then(|w| w.location().search().ok())
        .unwrap_or_default();
    let params = web_sys::UrlSearchParams::new_with_str(&search).ok();
    let param = |name: &str| params.as_ref().and_then(|p| p.get(name));

    lib_core::perlengkapan::kembali::pilih(
        param("redirect_uri").as_deref(),
        param("redirect").as_deref(),
    )
}

/// The Perlengkapan target to open now that the sign-in is complete. Consumes the value saved in the
/// tab (so it fires once), falling back to the one resolved when the form was sent.
fn take_perlengkapan_redirect_target(resolved: Option<String>) -> Option<String> {
    AuthService::take_post_login_redirect().or(resolved)
}

/// Login page
#[component]
pub fn LoginPage(
    /// Callback when login succeeds
    on_login_success: WriteSignal<Option<UserSession>>,
) -> impl IntoView {
    // Halaman masuk tampil sama di tema terang maupun gelap: `<html>` dikunci terang selama halaman
    // terpasang, tema pilihan pengguna dikembalikan saat ia pergi.
    let kunci_tema = lib_ui::core::theme::kunci_tema_terang();
    on_cleanup(move || kunci_tema.lepas());

    // A note left by an earlier, abandoned sign-in must not send this visit to Perlengkapan; the
    // target for this visit comes from the URL. The form writes the target back before the request
    // so the MFA and password-change pages can find it.
    let _ = AuthService::take_post_login_redirect();

    let (username, set_username) = signal(String::new());
    let (password, set_password) = signal(String::new());
    let (error_message, set_error_message) = signal(String::new());
    let (is_loading, set_is_loading) = signal(false);
    let (captcha_token, setcaptcha_token) = signal(None::<String>);
    let (_show_captcha, _set_show_captcha) = signal(true); // Always show CAPTCHA from start
    let (failed_attempts, set_failed_attempts) = signal(0u32);
    // Bumped after a failed login so the CAPTCHA widget fetches a FRESH challenge:
    // the server now redeems the solved challenge single-use (#49), so a retry must
    // solve a new one rather than re-send a consumed token.
    let (captcha_reset, set_captcha_reset) = signal(0u32);

    // WebAuthn / Passkey state
    let (passkey_loading, set_passkey_loading) = signal(false);
    let (show_password_form, set_show_password_form) = signal(false);
    let webauthn_supported = webauthn::is_webauthn_supported();

    let navigate = leptos_router::hooks::use_navigate();
    let api = use_api_client();
    let app_state = use_app_state();

    // ── Passkey authentication trigger ────────────────────────────────────
    let (passkey_trigger, set_passkey_trigger) = signal(0u32);

    {
        let api = api.clone();
        let nav = navigate.clone();
        Effect::new(move || {
            let count = passkey_trigger.get();
            if count == 0 {
                return;
            }
            let redirect_target = resolve_perlengkapan_redirect_target();
            if let Some(ref target) = redirect_target {
                AuthService::save_post_login_redirect(target);
            }
            let api = api.clone();
            let nav = nav.clone();
            set_passkey_loading.set(true);
            set_error_message.set(String::new());

            spawn_local(async move {
                match api.webauthn_authenticate_start().await {
                    Ok(start_resp) => {
                        match webauthn::get_credential(&start_resp.challenge).await {
                            Ok(assertion) => {
                                match api
                                    .webauthn_authenticate_finish(
                                        &start_resp.session_id,
                                        &assertion,
                                    )
                                    .await
                                {
                                    Ok(token_resp) => {
                                        // Store tokens
                                        AuthService::save_token(&token_resp.access_token);
                                        if let Some(refresh) = &token_resp.refresh_token {
                                            AuthService::save_refresh_token(refresh);
                                        }

                                        // Decode JWT and create session
                                        match AuthService::decode_jwt_claims(
                                            &token_resp.access_token,
                                        ) {
                                            Ok(mut session) => {
                                                if let Some(refresh) = &token_resp.refresh_token {
                                                    session.refresh_token = Some(refresh.clone());
                                                }
                                                AuthService::save_session(&session);
                                                app_state
                                                    .set(AppState::from_session(session.clone()));
                                                on_login_success.set(Some(session.clone()));
                                                set_passkey_loading.set(false);
                                                // Navigate to password-change page when
                                                // required, avoiding a double redirect
                                                // via the dashboard route guard.
                                                if session.require_password_change {
                                                    nav("/password", Default::default());
                                                } else if let Some(target) =
                                                    take_perlengkapan_redirect_target(
                                                        redirect_target.clone(),
                                                    )
                                                {
                                                    if let Some(window) = web_sys::window() {
                                                        let _ = window.location().set_href(&target);
                                                    }
                                                } else {
                                                    nav("/dashboard", Default::default());
                                                }
                                            }
                                            Err(e) => {
                                                set_error_message
                                                    .set(format!("Token tidak valid: {}", e));
                                                set_passkey_loading.set(false);
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        leptos::logging::warn!("Passkey finish error: {}", e);
                                        set_error_message
                                            .set("Autentikasi passkey gagal. Silakan coba lagi atau gunakan password.".to_string());
                                        set_passkey_loading.set(false);
                                    }
                                }
                            }
                            Err(e) => {
                                let msg = {
                                    let err_str = e.to_string();
                                    if err_str.contains("NotAllowedError")
                                        || err_str.contains("cancelled")
                                    {
                                        "Autentikasi passkey dibatalkan oleh pengguna.".to_string()
                                    } else if err_str.contains("SecurityError")
                                        || err_str.contains("invalid domain")
                                    {
                                        "Passkey tidak dapat digunakan pada domain ini. Hubungi administrator.".to_string()
                                    } else if err_str.contains("NotSupportedError") {
                                        "Browser Anda tidak mendukung passkey. Silakan gunakan password.".to_string()
                                    } else {
                                        "Autentikasi passkey gagal. Silakan coba lagi atau gunakan password.".to_string()
                                    }
                                };
                                leptos::logging::warn!("Passkey error: {}", e);
                                set_error_message.set(msg);
                                set_passkey_loading.set(false);
                            }
                        }
                    }
                    Err(e) => {
                        leptos::logging::warn!("Passkey start error: {}", e);
                        set_error_message.set(
                            "Gagal memulai autentikasi passkey. Silakan coba lagi.".to_string(),
                        );
                        set_passkey_loading.set(false);
                    }
                }
            });
        });
    }

    // Handle CAPTCHA completion
    let handle_captcha_success = move |token: String| {
        setcaptcha_token.set(Some(token));
        set_error_message.set(String::new());
    };

    let handle_captcha_failure = move |error: String| {
        set_error_message.set(error);
        setcaptcha_token.set(None);
    };

    let handle_submit = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();

        // CAPTCHA is always required
        if captcha_token.get().is_none() {
            set_error_message
                .set("Silakan selesaikan verifikasi keamanan terlebih dahulu.".to_string());
            return;
        }

        set_is_loading.set(true);
        set_error_message.set(String::new());

        // Failsafe: avoid indefinite loading state when network/promise hangs.
        Timeout::new(20_000, {
            move || {
                if is_loading.get_untracked() {
                    set_is_loading.set(false);
                    set_error_message.set(
                        "Permintaan login melebihi batas waktu. Silakan coba lagi.".to_string(),
                    );
                }
            }
        })
        .forget();

        let credentials = LoginCredentials {
            username: username.get(),
            password: password.get(),
            captcha_token: captcha_token.get(),
        };

        // Resolve redirect target here (synchronous, in reactive context) before entering async
        let redirect_target = resolve_perlengkapan_redirect_target();
        // Kept in the tab BEFORE the request: MFA verification and a required password change navigate
        // away from this page and only read the target from there. Without it the user finished the
        // sign-in on the Portal dashboard instead of the Perlengkapan page they came from.
        if let Some(target) = &redirect_target {
            AuthService::save_post_login_redirect(target);
        }

        let nav = navigate.clone();

        spawn_local(async move {
            match AuthService::login(credentials).await {
                LoginResult::Success(session) => {
                    // Reset failed attempts on successful login
                    set_failed_attempts.set(0);

                    // Full authentication complete
                    AuthService::save_session(&session);
                    app_state.set(AppState::from_session((*session).clone()));
                    let needs_password_change = session.require_password_change;
                    on_login_success.set(Some(*session));

                    // Hide loading spinner before navigating
                    set_is_loading.set(false);

                    // Security-critical check first: forced password change
                    // takes priority over any redirect target.
                    if needs_password_change {
                        nav("/password", Default::default());
                    } else if let Some(target) = take_perlengkapan_redirect_target(redirect_target)
                    {
                        // Hard redirect to requested Perlengkapan path
                        if let Some(window) = web_sys::window() {
                            let _ = window.location().set_href(&target);
                        }
                    } else {
                        nav("/dashboard", Default::default());
                    }
                }
                LoginResult::MfaSetupRequired(temp_token) => {
                    // Reset failed attempts
                    set_failed_attempts.set(0);

                    // Store temp token for MFA setup
                    AuthService::save_temp_token(&temp_token);

                    // Hide loading spinner before navigating
                    set_is_loading.set(false);

                    // Redirect to MFA setup
                    nav("/mfa/setup", Default::default());
                }
                LoginResult::MfaVerificationRequired(temp_token) => {
                    // Reset failed attempts
                    set_failed_attempts.set(0);

                    // Store temp token for MFA verification
                    AuthService::save_temp_token(&temp_token);

                    // Hide loading spinner before navigating
                    set_is_loading.set(false);

                    // Redirect to MFA verification
                    nav("/mfa/verify", Default::default());
                }
                LoginResult::PasswordChangeRequired(session) => {
                    // Login succeeded but user must change password first
                    set_failed_attempts.set(0);
                    AuthService::save_session(&session);
                    app_state.set(AppState::from_session((*session).clone()));
                    on_login_success.set(Some(*session));
                    set_is_loading.set(false);

                    // Redirect to password change page
                    nav("/password", Default::default());
                }
                LoginResult::Error(msg) => {
                    // Not signed in: take the way back out of the tab again (this page still holds
                    // it for the next try), so it is not left behind for a later Portal login.
                    let _ = AuthService::take_post_login_redirect();
                    // Increment failed attempts
                    let new_attempts = failed_attempts.get() + 1;
                    set_failed_attempts.set(new_attempts);

                    set_error_message.set(msg);
                    set_is_loading.set(false);
                    setcaptcha_token.set(None); // Reset CAPTCHA on failure
                    set_captcha_reset.update(|n| *n += 1); // fetch a fresh challenge (#49)
                }
            }
        });
    };

    // Tanpa dukungan passkey, form kata sandi satu-satunya jalan: langsung terbuka.
    let form_terbuka = move || !webauthn_supported || show_password_form.get();

    view! {
        <AuthLayout>
            <div class="mx-auto max-w-sm">
                <LogoMasuk />

                <div class="kartu mt-6 p-6 sm:p-8">
                    <h1 class="text-center text-xl font-semibold text-slate-50">"Masuk ke sistem"</h1>

                    <Show when=move || webauthn_supported>
                        <button
                            type="button"
                            on:click=move |_| set_passkey_trigger.set(passkey_trigger.get() + 1)
                            class="tombol tombol-utama mt-6 w-full"
                            disabled=move || passkey_loading.get() || is_loading.get()
                        >
                            {move || {
                                if passkey_loading.get() {
                                    view! {
                                        <Pemutar />
                                        "Memverifikasi passkey…"
                                    }
                                        .into_any()
                                } else {
                                    view! {
                                        <AppIcon icon=FINGERPRINT />
                                        "Masuk dengan passkey"
                                    }
                                        .into_any()
                                }
                            }}
                        </button>
                        <p class="mt-2 text-center text-sm text-slate-400">
                            "Dengan sidik jari, wajah, atau PIN perangkat ini"
                        </p>
                        <button
                            type="button"
                            on:click=move |_| set_show_password_form.update(|t| *t = !*t)
                            class="tombol tombol-garis mt-5 w-full"
                            aria-expanded=move || show_password_form.get().to_string()
                            aria-controls="form-sandi"
                        >
                            {move || {
                                if show_password_form.get() {
                                    "Tutup form kata sandi"
                                } else {
                                    "Atau masuk dengan kata sandi"
                                }
                            }}
                        </button>
                    </Show>

                    <form
                        id="form-sandi"
                        on:submit=handle_submit
                        class="mt-6 space-y-4"
                        class:hidden=move || !form_terbuka()
                    >
                        <div>
                            <label for="username" class="label-isian">
                                "Nama pengguna"
                            </label>
                            <input
                                type="text"
                                id="username"
                                name="username"
                                autocomplete="username"
                                class="isian w-full"
                                prop:value=move || username.get()
                                on:input=move |ev| set_username.set(event_target_value(&ev))
                                required
                                disabled=move || is_loading.get()
                            />
                            <p class="petunjuk-isian">"Biasanya NIP Anda"</p>
                        </div>

                        <div>
                            <label for="password" class="label-isian">
                                "Kata sandi"
                            </label>
                            <input
                                type="password"
                                id="password"
                                name="password"
                                autocomplete="current-password"
                                class="isian w-full"
                                prop:value=move || password.get()
                                on:input=move |ev| set_password.set(event_target_value(&ev))
                                required
                                disabled=move || is_loading.get()
                            />
                        </div>

                        <div class="rounded-lg border border-garis bg-surface-muted p-3">
                            <Captcha
                                on_success=Callback::new(handle_captcha_success)
                                on_failure=Callback::new(handle_captcha_failure)
                                difficulty=3u8
                                accessibility_enabled=true
                                behavioral_analysis=true
                                reset=captcha_reset
                                class="captcha-login"
                            />
                        </div>

                        <div>
                            <button
                                type="submit"
                                class="tombol tombol-utama w-full"
                                disabled=move || is_loading.get() || captcha_token.get().is_none()
                            >
                                {move || {
                                    if is_loading.get() {
                                        view! {
                                            <Pemutar />
                                            "Memeriksa…"
                                        }
                                            .into_any()
                                    } else {
                                        "Masuk ke Portal".into_any()
                                    }
                                }}
                            </button>
                            <p
                                class="petunjuk-isian text-center"
                                class:hidden=move || captcha_token.get().is_some()
                            >
                                "Selesaikan verifikasi keamanan di atas lebih dulu"
                            </p>
                        </div>
                    </form>

                    {move || {
                        let pesan = error_message.get();
                        (!pesan.is_empty())
                            .then(|| {
                                view! {
                                    <div class="pesan pesan-bahaya mt-4" role="alert">
                                        <AppIcon icon=WARNING_CIRCLE />
                                        <span>{pesan}</span>
                                    </div>
                                }
                            })
                    }}
                </div>

                <p class="mt-5 text-center text-sm text-slate-400">
                    "Lupa kata sandi? Hubungi administrator satuan kerja Anda."
                </p>
            </div>
        </AuthLayout>
    }
}
