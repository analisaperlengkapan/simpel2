//! MFA Setup page component
//!
//! Handles initial Multi-Factor Authentication setup for users

use super::{IsianKode, KartuMfa, pesan_galat_mfa};
use crate::components::feedback::{LoadingPanel, Pemutar};
use crate::components::layout::AuthLayout;
use leptos::prelude::*;
use leptos::task::spawn_local;
use lib_ui::components::captcha::Captcha;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// MFA setup data from API
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MfaSetupData {
    /// QR code URL for authenticator app
    pub qr_code_url: String,
    /// Secret key for manual entry
    pub secret_key: String,
    /// Generated backup codes
    pub backup_codes: Vec<String>,
}

/// MFA Setup page
#[component]
pub fn MfaSetupPage() -> impl IntoView {
    let (mfa_data, set_mfa_data) = signal(None::<MfaSetupData>);
    let (otp_code, set_otp_code) = signal(String::new());
    let (setup_complete, set_setup_complete) = signal(false);
    let (error_message, set_error_message) = signal(String::new());
    let (is_loading, set_is_loading) = signal(false);
    let (is_generating, set_is_generating) = signal(true);
    let (_remaining_codes, _set_remaining_codes) = signal(None::<i32>);
    let (_verification_success, _set_verification_success) = signal(false);
    let (captcha_token, setcaptcha_token) = signal(None::<String>);
    let (show_captcha, set_show_captcha) = signal(false);
    let (_risk_score, setrisk_score) = signal(0.0f64);

    let navigate = leptos_router::hooks::use_navigate();

    // Track whether this component is still mounted so the timer callback
    // inside spawn_local can skip navigation after the user left the page.
    let mounted = Arc::new(AtomicBool::new(true));
    let mounted_cleanup = Arc::clone(&mounted);
    on_cleanup(move || {
        mounted_cleanup.store(false, Ordering::SeqCst);
    });

    // Generate MFA setup data on component mount
    Effect::new(move |_| {
        spawn_local(async move {
            // Check risk score to determine if CAPTCHA is needed
            match check_mfa_setup_risk().await {
                Ok(score) => {
                    setrisk_score.set(score);
                    // Show CAPTCHA if risk score > 0.5 (medium risk or higher)
                    if score > 0.5 {
                        set_show_captcha.set(true);
                        set_is_generating.set(false);
                    } else {
                        // Low risk - proceed directly to MFA setup
                        match generate_mfa_setup(None).await {
                            Ok(data) => {
                                set_mfa_data.set(Some(data));
                                set_is_generating.set(false);
                            }
                            Err(e) => {
                                set_error_message.set(galat_menyiapkan(&e.to_string()));
                                set_is_generating.set(false);
                            }
                        }
                    }
                }
                Err(_) => {
                    // On error, default to showing CAPTCHA for safety
                    set_show_captcha.set(true);
                    set_is_generating.set(false);
                }
            }
        });
    });

    // Suppress unused warning for captcha_token until it's used
    let _ = captcha_token;

    // Handle CAPTCHA completion for high-risk scenarios
    let handle_captcha_success = move |token: String| {
        setcaptcha_token.set(Some(token.clone()));
        set_error_message.set(String::new());
        set_is_generating.set(true);

        // Generate MFA setup with CAPTCHA token
        spawn_local(async move {
            match generate_mfa_setup(Some(&token)).await {
                Ok(data) => {
                    set_mfa_data.set(Some(data));
                    set_is_generating.set(false);
                    set_show_captcha.set(false);
                }
                Err(e) => {
                    set_error_message.set(galat_menyiapkan(&e.to_string()));
                    set_is_generating.set(false);
                }
            }
        });
    };

    let handle_captcha_failure = move |error: String| {
        set_error_message.set(format!("Verifikasi keamanan gagal: {error}"));
        setcaptcha_token.set(None);
    };

    let siap = Memo::new(move |_| mfa_data.with(|d| d.is_some()));
    let isian_mati = Signal::derive(move || is_loading.get() || !siap.get());

    let selesaikan = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let code = otp_code.get_untracked();
        if code.len() != 6 {
            set_error_message.set("Kode autentikator terdiri dari 6 angka.".to_string());
            return;
        }
        set_is_loading.set(true);
        set_error_message.set(String::new());
        let nav = navigate.clone();
        let is_mounted = mounted.clone();
        spawn_local(async move {
            match verify_mfa_setup(&code).await {
                Ok(_) => {
                    set_setup_complete.set(true);
                    crate::features::auth::AuthService::update_session_mfa_enabled();
                    crate::features::auth::AuthService::clear_temp_token();
                    gloo_timers::future::TimeoutFuture::new(2000).await;
                    if is_mounted.load(Ordering::SeqCst) {
                        nav("/login", Default::default());
                    }
                }
                Err(e) => {
                    set_error_message.set(pesan_galat_mfa(&e.to_string()));
                    set_is_loading.set(false);
                }
            }
        });
    };

    view! {
        <AuthLayout>
            <KartuMfa
                judul="Aktifkan verifikasi dua langkah"
                keterangan="Setelah aktif, masuk memerlukan kata sandi dan kode dari ponsel Anda."
                lebar="max-w-lg"
            >
                <p
                    class="pesan pesan-baik"
                    role="status"
                    class:hidden=move || !setup_complete.get()
                >
                    "Verifikasi dua langkah sudah aktif. Membuka halaman masuk…"
                </p>

                <div class="space-y-8" class:hidden=move || setup_complete.get()>
                    <Show when=move || show_captcha.get()>
                        <div>
                            <p class="mb-3 text-sm text-slate-300">
                                "Selesaikan verifikasi keamanan ini untuk melanjutkan."
                            </p>
                            <div class="rounded-lg border border-garis bg-surface-muted p-3">
                                <Captcha
                                    on_success=Callback::new(handle_captcha_success)
                                    on_failure=Callback::new(handle_captcha_failure)
                                    difficulty=5u8
                                    accessibility_enabled=true
                                    behavioral_analysis=true
                                    class="captcha-mfa-setup"
                                />
                            </div>
                        </div>
                    </Show>

                    <section>
                        <h2 class="text-sm font-semibold text-slate-50">"1. Pindai kode QR"</h2>
                        <p class="mt-1 text-sm text-slate-400">
                            "Pakai Google Authenticator, Microsoft Authenticator, FreeOTP, atau Authy."
                        </p>
                        <Show when=move || is_generating.get()>
                            <LoadingPanel message="Menyiapkan kode QR…" />
                        </Show>
                        {move || {
                            mfa_data
                                .get()
                                .map(|data| {
                                    view! {
                                        <div class="mx-auto mt-4 w-56 rounded-lg border border-garis bg-surface-panel p-3">
                                            <img
                                                src=data.qr_code_url
                                                alt="Kode QR untuk aplikasi autentikator"
                                                class="block aspect-square w-full object-contain"
                                                style="image-rendering: pixelated;"
                                            />
                                        </div>
                                        <details class="mt-4 text-sm">
                                            <summary class="tautan cursor-pointer">
                                                "Tidak bisa memindai? Ketik kuncinya"
                                            </summary>
                                            <p class="mt-3 text-slate-400">"Kunci rahasia"</p>
                                            <code class="mt-1 block select-all break-all rounded-md border border-garis bg-surface-muted px-3 py-2 font-mono text-slate-50">
                                                {data.secret_key}
                                            </code>
                                        </details>
                                    }
                                })
                        }}
                    </section>

                    <section>
                        <h2 class="text-sm font-semibold text-slate-50">
                            "2. Masukkan kode yang tampil di aplikasi"
                        </h2>
                        <form on:submit=selesaikan class="mt-3 space-y-4">
                            <div>
                                <IsianKode
                                    id="kode-autentikator"
                                    label="Kode autentikator"
                                    digit=6
                                    nilai=otp_code
                                    set_nilai=set_otp_code
                                    disabled=isian_mati
                                />
                                <p
                                    class="galat-isian"
                                    role="alert"
                                    class:hidden=move || error_message.get().is_empty()
                                >
                                    {move || error_message.get()}
                                </p>
                            </div>
                            <button
                                type="submit"
                                disabled=move || otp_code.get().len() != 6 || isian_mati.get()
                                class="tombol tombol-utama w-full"
                            >
                                {move || {
                                    if is_loading.get() {
                                        view! {
                                            <Pemutar />
                                            "Memeriksa…"
                                        }
                                            .into_any()
                                    } else {
                                        "Aktifkan".into_any()
                                    }
                                }}
                            </button>
                        </form>
                        <p class="mt-4 text-sm text-slate-400">
                            "Sesudah aktif, buat kode cadangan di Pengaturan untuk berjaga-jaga bila ponsel hilang."
                        </p>
                    </section>
                </div>
            </KartuMfa>
        </AuthLayout>
    }
}

/// Gagal menyiapkan kode QR: berbeda dari kode yang salah, jadi kalimatnya juga berbeda.
fn galat_menyiapkan(mentah: &str) -> String {
    let pesan = pesan_galat_mfa(mentah);
    if pesan.starts_with("Kode tidak diterima") {
        "Kode QR tidak dapat dibuat. Muat ulang halaman, atau masuk kembali dari awal.".to_string()
    } else {
        pesan
    }
}

// ============================================================================
// API FUNCTIONS
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)]
struct MfaVerifyData {
    mfa_enabled: bool,
    setup_completed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)]
struct ApiErrorResponse {
    success: bool,
    error: ApiError,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)]
struct ApiError {
    code: String,
    message: String,
}

/// Get authenc API base URL (origin for same-origin requests via gateway)
#[allow(dead_code)]
fn get_authenc_api_url() -> String {
    web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .unwrap_or_else(|| "http://localhost:8080".to_string())
}

/// Get authentication token from storage
#[cfg(target_arch = "wasm32")]
fn get_auth_token() -> Option<String> {
    use crate::features::auth::AuthService;

    // Try to get temp_token first (for MFA flow), then fall back to access_token
    AuthService::get_temp_token().or_else(AuthService::get_token)
}

/// Check risk score for MFA setup
/// TODO: Add /api/v1/auth/mfa/setup/risk endpoint to authenc-api when risk service is implemented
async fn check_mfa_setup_risk() -> Result<f64, Box<dyn std::error::Error>> {
    #[cfg(target_arch = "wasm32")]
    {
        use gloo_net::http::Request;

        let api_url = get_authenc_api_url();
        let risk_url = format!("{}/api/v1/auth/mfa/status", api_url);

        // Get authentication token
        let token =
            get_auth_token().ok_or("No authentication token found. Please log in again.")?;

        // Check MFA status as a proxy for risk assessment
        // If user has no MFA configured, higher risk; if configured, lower risk
        let response = Request::get(&risk_url)
            .header("Authorization", &format!("Bearer {}", token))
            .send()
            .await
            .map_err(|e| format!("Network error: {}", e))?;

        if response.ok() {
            // User authenticated successfully - low risk
            Ok(0.2)
        } else {
            // Default moderate risk - proceed with standard MFA setup flow
            Ok(0.5)
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        Ok(0.0) // Low risk in non-WASM environment
    }
}

/// Generate MFA setup data from authenc API
async fn generate_mfa_setup(
    #[allow(unused_variables)] captcha_token: Option<&str>,
) -> Result<MfaSetupData, Box<dyn std::error::Error>> {
    #[cfg(target_arch = "wasm32")]
    {
        use gloo_net::http::Request;

        let api_url = get_authenc_api_url();
        let setup_url = format!("{}/api/v1/auth/mfa/setup", api_url);

        // Get authentication token
        let token =
            get_auth_token().ok_or("No authentication token found. Please log in again.")?;

        // Prepare request body with optional CAPTCHA token
        let body = if let Some(captcha) = captcha_token {
            serde_json::json!({
                "captcha_token": captcha
            })
        } else {
            serde_json::json!({})
        };

        // Make API request
        let response = Request::post(&setup_url)
            .header("Authorization", &format!("Bearer {}", token))
            .header("Content-Type", "application/json")
            .json(&body)?
            .send()
            .await
            .map_err(|e| format!("Network error: {}", e))?;

        if response.ok() {
            // `POST /api/v1/auth/mfa/setup` returns the setup payload FLAT —
            // `{qr_code_url, secret_key, backup_codes}` — the way every other
            // authenc handler does (see `LoginResponse`). This used to be parsed
            // as a `{success, data, message}` envelope that authenc never sends,
            // so setup ALWAYS failed with "missing field `success`" and the user
            // could never enrol.
            let setup_response: MfaSetupData = response
                .json()
                .await
                .map_err(|e| format!("Failed to parse response: {}", e))?;

            Ok(setup_response)
        } else {
            // Try to parse error response
            let error_text = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());

            if let Ok(error_response) = serde_json::from_str::<ApiErrorResponse>(&error_text) {
                Err(error_response.error.message.into())
            } else {
                Err(format!("MFA setup failed: HTTP {}", response.status()).into())
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        Err("MFA setup not available in non-WASM environment".into())
    }
}

/// Verify MFA setup with authenc API
async fn verify_mfa_setup(code: &str) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_arch = "wasm32")]
    {
        use gloo_net::http::Request;

        let api_url = get_authenc_api_url();
        let verify_url = format!("{}/api/v1/auth/mfa/verify-setup", api_url);

        // Get authentication token
        let token =
            get_auth_token().ok_or("No authentication token found. Please log in again.")?;

        // Prepare request body
        let request_body = serde_json::json!({
            "code": code
        });

        // Make API request
        let response = Request::post(&verify_url)
            .header("Authorization", &format!("Bearer {}", token))
            .header("Content-Type", "application/json")
            .json(&request_body)?
            .send()
            .await
            .map_err(|e| format!("Network error: {}", e))?;

        if response.ok() {
            // `POST /api/v1/auth/mfa/verify-setup` answers `200 OK` with NO body
            // (the handler returns `StatusCode`), so parsing it as JSON always
            // failed and reported a successful enrolment as an error. Status is
            // the whole signal here.
            Ok(())
        } else {
            // Try to parse error response
            let error_text = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());

            if let Ok(error_response) = serde_json::from_str::<ApiErrorResponse>(&error_text) {
                Err(error_response.error.message.into())
            } else {
                Err(format!("Verification failed: HTTP {}", response.status()).into())
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = code; // Suppress unused warning
        Err("MFA verification not available in non-WASM environment".into())
    }
}
