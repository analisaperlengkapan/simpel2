//! Pengaturan: keamanan akun dan tema tampilan. Data diri ada di halaman Profil, tidak diulang di sini.

use crate::components::layout::{KepalaHalaman, MainLayout};
use crate::features::auth::UserSession;
use crate::routes;
use leptos::prelude::*;
use lib_ui::core::theme::{ThemeMode, set_theme, stored_theme};

/// Settings page component — reads session from context
#[component]
pub fn SettingsPage() -> impl IntoView {
    let user_session = use_context::<ReadSignal<Option<UserSession>>>()
        .and_then(|sig| sig.get_untracked())
        .unwrap_or_default();
    let mfa_enabled = user_session.mfa_enabled;

    view! {
        <MainLayout>
            <KepalaHalaman judul="Pengaturan" keterangan="Keamanan akun dan tampilan aplikasi." />

            <div class="max-w-3xl space-y-8">
                <section>
                    <h2 class="mb-3 text-base font-semibold text-slate-50">"Keamanan"</h2>
                    <div class="kartu divide-y divide-garis">
                        <BarisPengaturan
                            judul="Verifikasi dua langkah (MFA)"
                            keterangan="Kode dari aplikasi autentikator diminta setiap kali masuk."
                        >
                            {if mfa_enabled {
                                view! { <span class="lencana lencana-baik">"Aktif"</span> }
                                    .into_any()
                            } else {
                                view! {
                                    <a
                                        href="/portal/mfa/setup"
                                        class="tombol tombol-utama tombol-kecil"
                                    >
                                        "Aktifkan"
                                    </a>
                                }
                                    .into_any()
                            }}
                        </BarisPengaturan>
                        {mfa_enabled
                            .then(|| {
                                view! {
                                    <BarisPengaturan
                                        judul="Kode cadangan"
                                        keterangan="Dipakai masuk saat ponsel Anda tidak ada."
                                    >
                                        <a
                                            href="/portal/mfa/backup-codes"
                                            class="tombol tombol-garis tombol-kecil"
                                        >
                                            "Lihat kode"
                                        </a>
                                    </BarisPengaturan>
                                }
                            })}
                        <BarisPengaturan
                            judul="Passkey"
                            keterangan="Masuk dengan sidik jari, wajah, atau PIN perangkat."
                        >
                            <a href=routes::path::PASSKEYS class="tombol tombol-garis tombol-kecil">
                                "Kelola"
                            </a>
                        </BarisPengaturan>
                        <BarisPengaturan
                            judul="Kata sandi"
                            keterangan="Ganti berkala, dan segera bila ada yang mengetahuinya."
                        >
                            <a href=routes::path::PASSWORD class="tombol tombol-garis tombol-kecil">
                                "Ubah"
                            </a>
                        </BarisPengaturan>
                        <BarisPengaturan
                            judul="Sesi aktif"
                            keterangan="Perangkat yang sedang masuk dengan akun Anda."
                        >
                            <a href=routes::path::SESSIONS class="tombol tombol-garis tombol-kecil">
                                "Lihat"
                            </a>
                        </BarisPengaturan>
                    </div>
                </section>

                <section>
                    <h2 class="mb-3 text-base font-semibold text-slate-50">"Tampilan"</h2>
                    <div class="kartu">
                        <BarisPengaturan
                            judul="Tema"
                            keterangan="Berlaku di Portal dan Perlengkapan pada peramban ini."
                        >
                            <PilihanTema />
                        </BarisPengaturan>
                    </div>
                </section>
            </div>
        </MainLayout>
    }
}

/// Satu baris pengaturan: apa, untuk apa, dan kendalinya di kanan.
#[component]
fn BarisPengaturan(
    judul: &'static str,
    keterangan: &'static str,
    children: Children,
) -> impl IntoView {
    view! {
        <div class="flex flex-wrap items-center justify-between gap-x-6 gap-y-3 px-4 py-3.5">
            <div class="min-w-0 flex-1 basis-60">
                <h3 class="text-sm font-medium text-slate-50">{judul}</h3>
                <p class="mt-0.5 text-sm text-slate-400">{keterangan}</p>
            </div>
            <div class="shrink-0">{children()}</div>
        </div>
    }
}

/// Terang atau gelap; disimpan di kunci yang sama dengan Perlengkapan, dan dipasang lagi saat aplikasi
/// dibuka oleh skrip di `index.html`. Belum memilih berarti terang, apa pun tema sistem operasinya.
#[component]
fn PilihanTema() -> impl IntoView {
    let gelap = RwSignal::new(stored_theme() == Some(ThemeMode::Dark));
    let pilih = move |mode: ThemeMode| {
        set_theme(mode);
        gelap.set(mode == ThemeMode::Dark);
    };
    view! {
        <div class="flex gap-2" role="group" aria-label="Tema">
            <button
                type="button"
                class="saringan"
                aria-pressed=move || (!gelap.get()).to_string()
                on:click=move |_| pilih(ThemeMode::Light)
            >
                "Terang"
            </button>
            <button
                type="button"
                class="saringan"
                aria-pressed=move || gelap.get().to_string()
                on:click=move |_| pilih(ThemeMode::Dark)
            >
                "Gelap"
            </button>
        </div>
    }
}
