//! MFA Verification page component
//!
//! Handles Multi-Factor Authentication verification during login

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

/// MFA verification request body
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MfaVerificationRequest {
    /// OTP code from authenticator
    pub code: String,
}

/// MFA verification response from authenc API
///
/// Flat, matching `MfaVerifyResponse` on the authenc side — authenc does not
/// wrap handler payloads in a `{success, data, message}` envelope (see
/// `LoginResponse`). The previous envelope expectation made every successful
/// MFA login fail with "missing field `success`", so the second factor could
/// never be completed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MfaVerificationResponse {
    /// JWT access token
    pub access_token: String,
    /// Token type (always "Bearer")
    #[serde(default)]
    pub token_type: Option<String>,
    /// Token lifetime in seconds
    #[serde(default)]
    pub expires_in: Option<u64>,
    /// Refresh token for session renewal
    #[serde(default)]
    pub refresh_token: Option<String>,
}

/// API error response structure
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiErrorResponse {
    /// Success status (false for errors)
    pub success: bool,
    /// Error details
    pub error: ApiError,
}

/// API error details
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiError {
    /// Error code
    pub code: String,
    /// Error message
    pub message: String,
}

/// MFA Verification page
#[component]
pub fn MfaVerificationPage() -> impl IntoView {
    let (otp_code, set_otp_code) = signal(String::new());
    let (error_message, set_error_message) = signal(String::new());
    let (is_loading, set_is_loading) = signal(false);
    let (attempts_remaining, set_attempts_remaining) = signal(3);
    let (is_locked, set_is_locked) = signal(false);

    let navigate = leptos_router::hooks::use_navigate();
    // Resolved at render time: `app_state_login` runs inside `spawn_local`,
    // after an `.await`, when the reactive Owner is gone — resolving context
    // there panics and blanks the page.
    let app_state = crate::utils::app_state::use_app_state();

    // Track whether this component is still mounted so the timer callback
    // inside spawn_local can skip navigation after the user left the page.
    let mounted = Arc::new(AtomicBool::new(true));
    let mounted_cleanup = Arc::clone(&mounted);
    on_cleanup(move || {
        mounted_cleanup.store(false, Ordering::SeqCst);
    });

    // Obtain the top-level user_session writer so we can update the reactive
    // signal after successful MFA verification.  Without this, route guards
    // that read the signal would still see `None` and redirect to login.
    let set_user_session = use_context::<WriteSignal<Option<crate::features::auth::UserSession>>>();

    // Get temp token from localStorage and store in signal
    let (temp_token_value, _set_temp_token_value) = signal(AuthService::get_temp_token());

    let sisa_percobaan_perlu_tampil =
        Memo::new(move |_| (1..3).contains(&attempts_remaining.get()));

    let verifikasi = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        let code = otp_code.get_untracked();
        if code.len() != 6 {
            set_error_message.set("Kode autentikator terdiri dari 6 angka.".to_string());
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
            match verify_mfa_code(&temp_token, &code).await {
                Ok(response) => {
                    #[cfg(target_arch = "wasm32")]
                    {
                        use crate::features::auth::AuthService;
                        AuthService::save_token(&response.access_token);
                        // The login flow persists the refresh token;
                        // dropping it here meant an MFA user was
                        // silently unable to refresh their session and
                        // got logged out at access-token expiry.
                        if let Some(refresh) = &response.refresh_token {
                            AuthService::save_refresh_token(refresh);
                        }
                        match AuthService::decode_jwt_claims(&response.access_token) {
                            Ok(mut session) => {
                                session.mfa_enabled = true;
                                session.mfa_setup_required = false;
                                session.access_token = Some(response.access_token);
                                session.refresh_token = response.refresh_token.clone();
                                AuthService::save_session(&session);
                                crate::utils::app_state::app_state_login(
                                    app_state,
                                    session.clone(),
                                );
                                if let Some(setter) = set_user_session {
                                    setter.set(Some(session.clone()));
                                }
                                AuthService::clear_temp_token();
                                if is_mounted.load(Ordering::SeqCst) {
                                    if session.require_password_change {
                                        nav("/password", Default::default());
                                    } else if let Some(target) =
                                        AuthService::take_post_login_redirect()
                                    {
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
                    set_otp_code.set(String::new());
                }
            }
        });
    };

    view! {
        <AuthLayout>
            <KartuMfa
                judul="Verifikasi dua langkah"
                keterangan="Buka aplikasi autentikator di ponsel Anda, lalu masukkan kode 6 angka untuk SIMPEL."
            >
                <div class="text-center" class:hidden=move || !is_locked.get()>
                    <p class="pesan pesan-bahaya" role="alert">
                        "Terlalu banyak kode yang salah. Tunggu 15 menit, lalu masuk kembali dari awal."
                    </p>
                    <a href="/portal/login" class="tombol tombol-garis mt-4 w-full">
                        "Kembali ke halaman masuk"
                    </a>
                </div>
                <form on:submit=verifikasi class="space-y-4" class:hidden=move || is_locked.get()>
                    <div>
                        <IsianKode
                            id="kode-autentikator"
                            label="Kode autentikator"
                            digit=6
                            nilai=otp_code
                            set_nilai=set_otp_code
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
                        disabled=move || otp_code.get().len() != 6 || is_loading.get()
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
                        <a href="/portal/mfa/backup-verify" class="tombol tombol-garis w-full">
                            "Pakai kode cadangan"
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

/// Verify MFA code with authenc API
async fn verify_mfa_code(
    temp_token: &str,
    code: &str,
) -> Result<MfaVerificationResponse, Box<dyn std::error::Error>> {
    #[cfg(target_arch = "wasm32")]
    {
        use gloo_net::http::Request;

        let api_url = get_api_url();
        let verify_url = format!("{}/api/v1/auth/mfa/verify", api_url);

        // Prepare request body
        let request_body = MfaVerificationRequest {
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
            let verification_response: MfaVerificationResponse = response
                .json()
                .await
                .map_err(|e| format!("Failed to parse response: {}", e))?;

            Ok(verification_response)
        } else {
            // Try to parse error response
            match response.json::<ApiErrorResponse>().await {
                Ok(error_response) => Err(error_response.error.message.into()),
                Err(_) => {
                    Err(format!("MFA verification failed: HTTP {}", response.status()).into())
                }
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (temp_token, code); // Suppress unused warnings
        Err("MFA verification not available in non-WASM environment".into())
    }
}
