//! MFA Backup Codes Management
//!
//! Provides UI for generating, displaying, and managing MFA backup codes.

use super::{IsianKode, pesan_galat_mfa};
use crate::components::feedback::ErrorBanner;
use crate::components::layout::{KepalaHalaman, MainLayout};
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::{Deserialize, Serialize};

/// Backup codes response from API
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupCodesResponse {
    /// List of backup codes
    pub codes: Vec<String>,
    /// Total number of codes
    pub count: usize,
    /// Warning message about backup codes
    pub warning: String,
}

/// Backup code status response from API
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupCodeStatusResponse {
    /// Whether backup codes are available
    pub available: bool,
    /// Number of remaining backup codes
    pub remaining_codes: usize,
    /// Timestamp of last code generation
    pub last_generated: Option<String>,
}

/// MFA Backup Codes Management Page Component — reads session from context
#[component]
pub fn MfaBackupCodesPage() -> impl IntoView {
    let (backup_codes, set_backup_codes) = signal(None::<BackupCodesResponse>);
    let (status, set_status) = signal(None::<BackupCodeStatusResponse>);
    let (loading, set_loading) = signal(false);
    let (error_message, set_error_message) = signal(None::<String>);
    let (show_codes, set_show_codes) = signal(false);
    // Step-up: replacing the recovery factor re-asks for a current TOTP code.
    let (totp_code, set_totp_code) = signal(String::new());

    // Load backup code status on component mount
    Effect::new(move |_| {
        spawn_local(async move {
            match get_backup_code_status().await {
                Ok(status_data) => set_status.set(Some(status_data)),
                Err(e) => set_error_message.set(Some(pesan_galat_mfa(&e.to_string()))),
            }
        });
    });

    let generate_codes = move || {
        let code = totp_code.get_untracked().trim().to_string();
        if code.is_empty() {
            set_error_message.set(Some(
                "Isi kode autentikator dulu, lalu buat kode cadangan baru.".to_string(),
            ));
            return;
        }
        set_loading.set(true);
        set_error_message.set(None);

        spawn_local(async move {
            match generate_backup_codes(code).await {
                Ok(codes_data) => {
                    set_backup_codes.set(Some(codes_data));
                    set_show_codes.set(true);
                    set_totp_code.set(String::new());
                    // Refresh status
                    if let Ok(status_data) = get_backup_code_status().await {
                        set_status.set(Some(status_data));
                    }
                }
                Err(e) => set_error_message.set(Some(pesan_galat_mfa(&e.to_string()))),
            }
            set_loading.set(false);
        });
    };

    let download_codes = move || {
        if let Some(codes) = backup_codes.get() {
            let _content = format!(
                "SIMPEL Kejaksaan RI: kode cadangan verifikasi dua langkah\n\
                Dibuat: {}\n\
                \n\
                Setiap kode hanya berlaku sekali. Simpan di tempat yang aman dan jangan\n\
                bagikan kepada siapa pun.\n\
                \n\
                {}\n\
                \n\
                Cara memakai: masuk seperti biasa, lalu pilih \"Pakai kode cadangan\" saat\n\
                diminta kode autentikator.",
                lib_ui::utils::format_iso_local(&chrono::Utc::now().to_rfc3339()),
                codes.codes.join("\n")
            );

            #[cfg(target_arch = "wasm32")]
            {
                use wasm_bindgen::JsCast;

                if let Some(window) = web_sys::window()
                    && let Some(document) = window.document()
                {
                    // Create blob and download
                    let array = js_sys::Array::new();
                    array.push(&wasm_bindgen::JsValue::from_str(&_content));

                    if let Ok(blob) = web_sys::Blob::new_with_str_sequence(&array)
                        && let Ok(url) = web_sys::Url::create_object_url_with_blob(&blob)
                        && let Ok(link) = document.create_element("a")
                    {
                        let _ = link.set_attribute("href", &url);
                        let _ = link.set_attribute("download", "simpel-kode-cadangan.txt");

                        if let Some(body) = document.body() {
                            let _ = body.append_child(&link);
                            if let Some(html_link) = link.dyn_ref::<web_sys::HtmlElement>() {
                                html_link.click();
                            }
                            let _ = body.remove_child(&link);
                        }

                        let _ = web_sys::Url::revoke_object_url(&url);
                    }
                }
            }
        }
    };

    let print_codes = move || {
        #[cfg(target_arch = "wasm32")]
        {
            if backup_codes.get().is_some()
                && let Some(window) = web_sys::window()
            {
                let _ = window.print();
            }
        }
    };

    let sisa = Memo::new(move |_| {
        status
            .get()
            .map(|s| if s.available { s.remaining_codes } else { 0 })
    });
    let ada_kode_lama = move || sisa.get().is_some_and(|n| n > 0);

    view! {
        <MainLayout>
            <KepalaHalaman
                judul="Kode cadangan"
                keterangan="Kode sekali pakai untuk masuk saat ponsel dengan aplikasi autentikator tidak ada."
            />

            <div class="max-w-2xl space-y-6">
                {move || error_message.get().map(|msg| view! { <ErrorBanner message=msg /> })}

                {move || {
                    sisa.get()
                        .map(|n| {
                            if n > 0 {
                                view! {
                                    <p class="pesan pesan-info">
                                        {format!("Anda masih punya {n} kode cadangan yang belum dipakai.")}
                                    </p>
                                }
                            } else {
                                view! {
                                    <p class="pesan pesan-awas">
                                        {"Anda belum punya kode cadangan. Buat sekarang supaya tetap bisa masuk bila ponsel hilang."
                                            .to_string()}
                                    </p>
                                }
                            }
                        })
                }}

                <Show when=move || show_codes.get()>
                    {move || {
                        backup_codes
                            .get()
                            .map(|codes| {
                                view! {
                                    <section class="kartu p-5">
                                        <div class="flex flex-wrap items-center justify-between gap-3">
                                            <h2 class="text-base font-semibold text-slate-50">
                                                "Kode cadangan baru"
                                            </h2>
                                            <div class="flex gap-2 print:hidden">
                                                <button
                                                    type="button"
                                                    on:click=move |_| download_codes()
                                                    class="tombol tombol-garis tombol-kecil"
                                                >
                                                    "Unduh"
                                                </button>
                                                <button
                                                    type="button"
                                                    on:click=move |_| print_codes()
                                                    class="tombol tombol-garis tombol-kecil"
                                                >
                                                    "Cetak"
                                                </button>
                                            </div>
                                        </div>
                                        <p class="pesan pesan-awas mt-3">{codes.warning.clone()}</p>
                                        <ol class="mt-4 grid gap-2 sm:grid-cols-2">
                                            {codes
                                                .codes
                                                .iter()
                                                .map(|code| {
                                                    view! {
                                                        <li class="rounded-md border border-garis bg-surface-muted px-3 py-2">
                                                            <code class="select-all font-mono text-base text-slate-50">
                                                                {code.clone()}
                                                            </code>
                                                        </li>
                                                    }
                                                })
                                                .collect_view()}
                                        </ol>
                                    </section>
                                }
                            })
                    }}
                </Show>

                <section class="kartu p-5 print:hidden">
                    <h2 class="text-base font-semibold text-slate-50">"Buat kode baru"</h2>
                    <p class="mt-1 text-sm text-slate-400">
                        {move || {
                            if ada_kode_lama() {
                                "Kode yang lama langsung tidak berlaku begitu kode baru dibuat."
                            } else {
                                "Anda akan mendapat beberapa kode sekaligus."
                            }
                        }}
                    </p>
                    <form
                        class="mt-4 flex flex-wrap items-end gap-3"
                        on:submit=move |ev| {
                            ev.prevent_default();
                            generate_codes();
                        }
                    >
                        <div class="w-48">
                            <IsianKode
                                id="mfa-stepup-code"
                                label="Kode autentikator saat ini"
                                digit=6
                                nilai=totp_code
                                set_nilai=set_totp_code
                                disabled=loading
                            />
                        </div>
                        <button
                            type="submit"
                            disabled=move || loading.get()
                            class="tombol tombol-utama"
                        >
                            {move || if loading.get() { "Membuat…" } else { "Buat kode baru" }}
                        </button>
                    </form>
                </section>
            </div>
        </MainLayout>
    }
}

// ============================================================================
// API FUNCTIONS
// ============================================================================

/// Request payload for backup codes management
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)]
struct MfaBackupCodesRequest {
    /// Action to perform (generate, list)
    action: String,
    /// Current TOTP code — required by the server for `generate` (step-up).
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<String>,
}

/// Response payload from authenc backup codes API
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(dead_code)]
struct MfaBackupCodesApiResponse {
    /// Success message
    message: String,
    /// Backup codes (for generate action)
    #[serde(skip_serializing_if = "Option::is_none")]
    codes: Option<Vec<String>>,
    /// Number of remaining codes (for list action)
    #[serde(skip_serializing_if = "Option::is_none")]
    remaining: Option<i32>,
}

/// Get authentication token from storage
#[cfg(target_arch = "wasm32")]
fn get_auth_token() -> Option<String> {
    use crate::features::auth::AuthService;

    // Try to get access_token first (for authenticated users)
    AuthService::get_token()
}

/// Generate new backup codes via authenc API
async fn generate_backup_codes(
    totp_code: String,
) -> Result<BackupCodesResponse, Box<dyn std::error::Error>> {
    #[cfg(not(target_arch = "wasm32"))]
    let _ = &totp_code;
    #[cfg(target_arch = "wasm32")]
    {
        // Get authentication token
        let token =
            get_auth_token().ok_or("No authentication token found. Please log in again.")?;

        // Prepare request body
        let request_body = MfaBackupCodesRequest {
            action: "generate".to_string(),
            code: Some(totp_code),
        };

        // Make API request — the access token travels in the Authorization
        // header, which is the only credential path authenc accepts.
        let response = gloo_net::http::Request::post("/api/v1/auth/mfa/backup-codes")
            .header("Authorization", &format!("Bearer {token}"))
            .json(&request_body)?
            .send()
            .await?;

        if response.ok() {
            let api_response: MfaBackupCodesApiResponse = response.json().await?;

            // Convert to frontend response format
            let codes = api_response.codes.unwrap_or_default();
            let count = codes.len();
            Ok(BackupCodesResponse {
                codes,
                count,
                warning: "Simpan kode ini sekarang. Kode tidak akan ditampilkan lagi, dan masing-masing hanya berlaku sekali.".to_string(),
            })
        } else {
            let error_text = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());
            Err(format!(
                "Failed to generate backup codes: {} - {}",
                response.status(),
                error_text
            )
            .into())
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        Err("Backup code generation not available in non-WASM environment".into())
    }
}

/// Get backup code status via authenc API
async fn get_backup_code_status() -> Result<BackupCodeStatusResponse, Box<dyn std::error::Error>> {
    #[cfg(target_arch = "wasm32")]
    {
        // Get authentication token
        let token =
            get_auth_token().ok_or("No authentication token found. Please log in again.")?;

        // Prepare request body
        let request_body = MfaBackupCodesRequest {
            action: "list".to_string(),
            code: None,
        };

        // Make API request — see `generate_backup_codes` for why the token goes
        // in the header rather than the body.
        let response = gloo_net::http::Request::post("/api/v1/auth/mfa/backup-codes")
            .header("Authorization", &format!("Bearer {token}"))
            .json(&request_body)?
            .send()
            .await?;

        if response.ok() {
            let api_response: MfaBackupCodesApiResponse = response.json().await?;

            // Convert to frontend response format
            let remaining = api_response.remaining.unwrap_or(0);
            Ok(BackupCodeStatusResponse {
                available: remaining > 0,
                remaining_codes: remaining as usize,
                last_generated: None, // Backend doesn't provide this yet
            })
        } else {
            let error_text = response
                .text()
                .await
                .unwrap_or_else(|_| "Unknown error".to_string());
            Err(format!(
                "Failed to get backup code status: {} - {}",
                response.status(),
                error_text
            )
            .into())
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        Err("Backup code status not available in non-WASM environment".into())
    }
}
