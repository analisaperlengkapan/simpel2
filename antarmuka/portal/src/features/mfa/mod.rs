//! MFA feature (F0-B feature-first): TOTP setup/verification and backup codes.

pub mod backup_codes;
pub mod backup_verification;
pub mod setup;
pub mod verification;

pub use backup_codes::*;
pub use backup_verification::*;
pub use setup::*;
pub use verification::*;

use crate::components::layout::LogoMasuk;
use leptos::prelude::*;

/// Kerangka halaman MFA: logo, judul, satu kalimat penjelas, lalu kartu isi.
#[component]
fn KartuMfa(
    judul: &'static str,
    keterangan: &'static str,
    /// Lebar maksimum isi (kelas Tailwind)
    #[prop(default = "max-w-sm")]
    lebar: &'static str,
    children: Children,
) -> impl IntoView {
    view! {
        <div class=format!("mx-auto {lebar}")>
            <LogoMasuk />
            <div class="kartu mt-6 p-6 sm:p-8">
                <h1 class="text-center text-xl font-semibold text-slate-50">{judul}</h1>
                <p class="mt-2 text-center text-sm text-slate-400">{keterangan}</p>
                <div class="mt-6">{children()}</div>
            </div>
            <p class="mt-5 text-center text-sm text-slate-400">
                "Ponsel hilang atau berganti? Hubungi administrator satuan kerja Anda."
            </p>
        </div>
    }
}

/// Satu isian kode angka, dipakai kode autentikator (6 digit) dan kode cadangan (8 digit).
#[component]
fn IsianKode(
    id: &'static str,
    label: &'static str,
    digit: usize,
    nilai: ReadSignal<String>,
    set_nilai: WriteSignal<String>,
    #[prop(into)] disabled: Signal<bool>,
) -> impl IntoView {
    view! {
        <label class="label-isian" for=id>
            {label}
        </label>
        <input
            id=id
            type="text"
            inputmode="numeric"
            autocomplete="one-time-code"
            maxlength=digit
            class="isian w-full text-center font-mono text-lg tracking-widest"
            prop:value=nilai
            disabled=disabled
            on:input=move |ev| {
                let angka: String = event_target_value(&ev)
                    .chars()
                    .filter(|c| c.is_ascii_digit())
                    .take(digit)
                    .collect();
                set_nilai.set(angka);
            }
        />
    }
}

/// Pesan galat server/jaringan menjadi kalimat yang memberi tahu apa yang terjadi dan apa yang harus dilakukan.
/// Teks aslinya berbahasa Inggris dan ditulis untuk pengembang.
fn pesan_galat_mfa(mentah: &str) -> String {
    let kecil = mentah.to_lowercase();
    let salah_satu = |kata: &[&str]| kata.iter().any(|k| kecil.contains(k));
    if salah_satu(&["network error"]) {
        "Tidak ada sambungan ke server. Periksa jaringan Anda, lalu coba lagi.".to_string()
    } else if salah_satu(&["no authentication token", "token expired", "invalid token"]) {
        "Sesi verifikasi sudah berakhir. Kembali ke halaman masuk dan ulangi dari awal.".to_string()
    } else if salah_satu(&["too many", "locked", "429"]) {
        "Terlalu banyak percobaan. Tunggu 15 menit, lalu coba lagi.".to_string()
    } else if salah_satu(&["http 5", "failed to parse", "failed to decode", "- 5"]) {
        "Layanan masuk sedang bermasalah. Coba lagi beberapa saat lagi.".to_string()
    } else {
        "Kode tidak diterima. Pastikan kodenya benar dan belum kedaluwarsa, lalu coba lagi."
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::pesan_galat_mfa;

    #[test]
    fn a_connection_problem_is_not_reported_as_a_wrong_code() {
        assert!(pesan_galat_mfa("Network error: failed to fetch").contains("sambungan"));
        assert!(pesan_galat_mfa("MFA verification failed: HTTP 502").contains("Layanan"));
    }

    #[test]
    fn an_expired_attempt_sends_the_person_back_to_the_start() {
        let pesan = pesan_galat_mfa("No authentication token found. Please log in again.");
        assert!(pesan.contains("halaman masuk"));
    }

    #[test]
    fn anything_else_is_a_rejected_code_without_the_raw_text() {
        let pesan = pesan_galat_mfa("Invalid MFA code");
        assert!(pesan.contains("Kode tidak diterima"));
        assert!(!pesan.contains("Invalid"));
    }
}
