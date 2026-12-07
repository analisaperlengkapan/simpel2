//! Pengalih tema terang/gelap.
//!
//! Tema dipilih lewat atribut `data-theme` dan kelas `dark`/`light` pada `<html>`; token warnanya
//! ada di `styles/tailwind.css`. Skrip kecil di `index.html` memasang tema tersimpan SEBELUM cat
//! pertama (tanpa itu layar gelap berkedip terang saat memuat), dan komponen ini yang mengubahnya
//! sesudahnya. Keadaan awal gelap: aplikasi ini lahir gelap, dan pengguna yang belum memilih apa
//! pun tidak boleh mendadak melihat tampilan lain karena sistem operasinya terang.

use leptos::prelude::*;
use lib_ui::components::icon::AppIcon;
use lib_ui::core::theme::{ThemeMode, set_theme, stored_theme};
use phosphor_leptos::{MOON, SUN};

/// Tema yang berlaku saat aplikasi dibuka: yang disimpan pengguna, atau gelap.
pub fn tema_awal() -> ThemeMode {
    tema_dari(stored_theme())
}

fn tema_dari(tersimpan: Option<ThemeMode>) -> ThemeMode {
    match tersimpan {
        Some(ThemeMode::Light) => ThemeMode::Light,
        _ => ThemeMode::Dark,
    }
}

/// Tombol di header: gelap ↔ terang. Ikonnya menunjukkan tema TUJUAN (matahari saat sedang gelap).
#[component]
pub fn PengalihTema() -> impl IntoView {
    let terang = RwSignal::new(tema_awal() == ThemeMode::Light);
    let ganti = move |_| {
        let baru = if terang.get_untracked() {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        set_theme(baru);
        terang.set(baru == ThemeMode::Light);
    };
    view! {
        <button
            type="button"
            data-testid="tema-ganti"
            on:click=ganti
            class="focus-ring inline-flex h-10 w-10 items-center justify-center rounded-md text-slate-400 hover:text-slate-100"
            aria-label=move || {
                if terang.get() { "Ganti ke tema gelap" } else { "Ganti ke tema terang" }
            }
            title=move || if terang.get() { "Tema gelap" } else { "Tema terang" }
        >
            <span class="text-xl">
                {move || {
                    if terang.get() {
                        view! { <AppIcon icon=MOON /> }.into_any()
                    } else {
                        view! { <AppIcon icon=SUN /> }.into_any()
                    }
                }}
            </span>
        </button>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_stored_means_dark_not_the_operating_system() {
        assert_eq!(tema_dari(None), ThemeMode::Dark);
    }

    #[test]
    fn only_an_explicit_light_choice_gives_light() {
        assert_eq!(tema_dari(Some(ThemeMode::Light)), ThemeMode::Light);
        assert_eq!(tema_dari(Some(ThemeMode::Dark)), ThemeMode::Dark);
    }

    #[test]
    fn a_stored_system_value_is_still_dark() {
        assert_eq!(tema_dari(Some(ThemeMode::System)), ThemeMode::Dark);
    }
}
