//! MFA Backup Code Verification page component
//!
//! Handles Multi-Factor Authentication verification using backup codes during login

use super::{IsianKode, KartuMfa, pesan_galat_mfa};
use crate::components::feedback::Pemutar;
use crate::components::layout::AuthLayout;
use crate::features::auth::AuthService;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Backup code verification request body
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupCodeVerificationRequest {
    /// Backup code (8-digit)
    pub code: String,
}

/// Backup code verification response from authenc API
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupCodeVerificationResponse {
    /// Success status
    pub success: bool,
    /// Response data
    pub data: BackupCodeVerificationData,
    /// Response message
    pub message: String,
}

/// Backup code verification data
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupCodeVerificationData {
    /// JWT access token
    pub access_token: String,
    /// User session data
    pub user: serde_json::Value,
    /// Number of remaining backup codes
    pub remaining_codes: i32,
}

/// API error response structure
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupVerificationApiErrorResponse {
    /// Success status (false for errors)
    pub success: bool,
    /// Error details
    pub error: BackupVerificationApiError,
}

/// API error details
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupVerificationApiError {
    /// Error code
    pub code: String,
    /// Error message
    pub message: String,
}

/// MFA Backup Code Verification page
#[component]
pub fn MfaBackupVerificationPage() -> impl IntoView {
    let (backup_code, set_backup_code) = signal(String::new());
    let (error_message, set_error_message) = signal(String::new());
    let (is_loading, set_is_loading) = signal(false);
    let (attempts_remaining, set_attempts_remaining) = signal(5);
    let (is_locked, set_is_locked) = signal(false);
    let (remaining_codes, _set_remaining_codes) = signal(None::<i32>);
    let (verification_success, _set_verification_success) = signal(false);

    let navigate = leptos_router::hooks::use_navigate();
    // Resolved at render time: `app_state_login` runs inside `spawn_local`,
    // after an `.await`, when the reactive Owner is gone — resolving context
    // there panics and blanks the page.
    let app_state = crate::utils::app_state::use_app_state();

    // Obtain the top-level user_session writer so we can update the reactive
    // signal after successful MFA verification.  Without this, route guards
    // that read the signal would still see `None` and redirect to login.
    let set_user_session = use_context::<WriteSignal<Option<crate::features::auth::UserSession>>>();

    // Track whether this component is still mounted so the timer callback
    // inside spawn_local can skip navigation after the user left the page.
    let mounted = Arc::new(AtomicBool::new(true));
    let mounted_cleanup = Arc::clone(&mounted);
    on_cleanup(move || {
        mounted_cleanup.store(false, Ordering::SeqCst);
    });

    // Get temp token from localStorage and store in signal
    let (temp_token_value, _set_temp_token_value) = signal(AuthService::get_temp_token());

    let sisa_percobaan_perlu_tampil =
        Memo::new(move |_| (1..5).contains(&attempts_remaining.get()));
    let form_tersembunyi = move || is_locked.get() || verification_success.get();

    let verifikasi = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let code = backup_code.get_untracked();
        if code.len() != 8 {
            set_error_message.set("Kode cadangan terdiri dari 8 angka.".to_string());
            return;
        }
        let Some(temp_token) = temp_token_value.get_untracked() else {
            set_error_message.set(pesan_galat_mfa("No authentication token"));
            return;
        };
        set_is_loading.set(true);
        set_error_message.set(String::new());
        let nav = navigate.clone();
        let is_mounted = mounted.clone();
        spawn_local(async move {
            match verify_backup_code(&temp_token, &code).await {
                Ok(response) => {
                    #[cfg(target_arch = "wasm32")]
                    {
                        use crate::features::auth::AuthService;
                        AuthService::save_token(&response.data.access_token);
                        match AuthService::decode_jwt_claims(&response.data.access_token) {
                            Ok(mut session) => {
                                session.mfa_enabled = true;
                                session.mfa_setup_required = false;
                                session.access_token = Some(response.data.access_token);
                                AuthService::save_session(&session);
                                crate::utils::app_state::app_state_login(
                                    app_state,
                                    session.clone(),
                                );
                                if let Some(setter) = set_user_session {
                                    setter.set(Some(session.clone()));
                                }
                                AuthService::clear_temp_token();
                                _set_remaining_codes.set(Some(response.data.remaining_codes));
                                _set_verification_success.set(true);
                                set_is_loading.set(false);
                                gloo_timers::future::TimeoutFuture::new(2000).await;
                                if is_mounted.load(Ordering::SeqCst) {
                                    if session.require_password_change {
                                        nav("/password", Default::default());
                                    } else if let Some(target) =
                                        AuthService::take_post_login_redirect()
                                    {
                                        // Same as the authenticator-code page: a
                                        // sign-in that started from Perlengkapan
                                        // returns there.
                                        if let Some(window) = web_sys::window() {
                                            let _ = window.location().set_href(&target);
                                        }
                                    } else {
                                        nav("/dashboard", Default::default());
                                    }
                                }
                            }
                            Err(e) => {
                                set_error_message
                                    .set(pesan_galat_mfa(&format!("Failed to decode token: {e}")));
                                set_is_loading.set(false);
                            }
                        }
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let _ = (response, nav, is_mounted, set_user_session);
                        set_error_message.set(
                            "Session management not available in non-WASM environment".to_string(),
                        );
                        set_is_loading.set(false);
                    }
                }
                Err(e) => {
                    set_error_message.set(pesan_galat_mfa(&e.to_string()));
                    set_is_loading.set(false);
                    let remaining = attempts_remaining.get() - 1;
                    set_attempts_remaining.set(remaining);
                    if remaining == 0 {
                        set_is_locked.set(true);
                    }
                    set_backup_code.set(String::new());
                }
            }
        });
    };

    view! {
        <AuthLayout>
            <KartuMfa
                judul="Masuk dengan kode cadangan"
                keterangan="Masukkan salah satu kode 8 angka yang Anda simpan. Setiap kode hanya berlaku sekali."
            >
                <div class="text-center" class:hidden=move || !is_locked.get()>
                    <p class="pesan pesan-bahaya" role="alert">
                        "Terlalu banyak kode yang salah. Tunggu 15 menit, lalu masuk kembali dari awal."
                    </p>
                    <a href="/portal/login" class="tombol tombol-garis mt-4 w-full">
                        "Kembali ke halaman masuk"
                    </a>
                </div>
                <div class="text-center" class:hidden=move || !verification_success.get()>
                    <p class="pesan pesan-baik" role="status">
                        "Kode diterima. Membuka aplikasi…"
                    </p>
                    <p class="mt-3 text-sm text-slate-300">
                        {move || {
                            remaining_codes
                                .get()
                                .map(|sisa| {
                                    format!(
                                        "Sisa {sisa} kode cadangan. Buat yang baru di Pengaturan bila hampir habis.",
                                    )
                                })
                        }}
                    </p>
                </div>
                <form on:submit=verifikasi class="space-y-4" class:hidden=form_tersembunyi>
                    <div>
                        <IsianKode
                            id="kode-cadangan"
                            label="Kode cadangan"
                            digit=8
                            nilai=backup_code
                            set_nilai=set_backup_code
                            disabled=is_loading
                        />
                        <p
                            class="galat-isian"
                            role="alert"
                            class:hidden=move || error_message.get().is_empty()
                        >
                            {move || error_message.get()}
                        </p>
                        <p
                            class="petunjuk-isian"
                            class:hidden=move || !sisa_percobaan_perlu_tampil.get()
                        >
                            {move || format!("Sisa {} percobaan", attempts_remaining.get())}
                        </p>
                    </div>
                    <button
                        type="submit"
                        disabled=move || backup_code.get().len() != 8 || is_loading.get()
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
                                "Verifikasi".into_any()
                            }
                        }}
                    </button>
                    <div class="grid gap-2 border-t border-garis pt-4">
                        <a href="/portal/mfa/verify" class="tombol tombol-garis w-full">
                            "Pakai aplikasi autentikator"
                        </a>
                        <a href="/portal/login" class="tombol tombol-hantu w-full">
                            "Kembali ke halaman masuk"
                        </a>
                    </div>
                </form>
            </KartuMfa>
        </AuthLayout>
    }
}

// ============================================================================
// API FUNCTIONS
// ============================================================================

/// Get authenc API base URL (origin for same-origin requests via gateway)
#[cfg(target_arch = "wasm32")]
fn get_api_url() -> String {
    web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .unwrap_or_else(|| "http://localhost:8080".to_string())
}

/// Verify backup code with authenc API
async fn verify_backup_code(
    temp_token: &str,
    code: &str,
) -> Result<BackupCodeVerificationResponse, Box<dyn std::error::Error>> {
    #[cfg(target_arch = "wasm32")]
    {
        use gloo_net::http::Request;

        let api_url = get_api_url();
        let verify_url = format!("{}/api/v1/auth/mfa/verify-recovery", api_url);

        // Prepare request body
        let request_body = BackupCodeVerificationRequest {
            code: code.to_string(),
        };

        // Make API request
        let response = Request::post(&verify_url)
            .header("Content-Type", "application/json")
            .header("Authorization", &format!("Bearer {}", temp_token))
            .json(&request_body)?
            .send()
            .await
            .map_err(|e| format!("Network error: {}", e))?;

        if response.ok() {
            // Parse success response
            let verification_response: BackupCodeVerificationResponse = response
                .json()
                .await
                .map_err(|e| format!("Failed to parse response: {}", e))?;

            Ok(verification_response)
        } else {
            // Try to parse error response
            match response.json::<BackupVerificationApiErrorResponse>().await {
                Ok(error_response) => Err(error_response.error.message.into()),
                Err(_) => Err(format!(
                    "Backup code verification failed: HTTP {}",
                    response.status()
                )
                .into()),
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (temp_token, code); // Suppress unused warnings
        Err("Backup code verification not available in non-WASM environment".into())
    }
}
