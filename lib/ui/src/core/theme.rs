//! Simple theming system untuk aplikasi Kejaksaan RI
//!
//! Focused pada light/dark mode dengan government branding.

use serde::{Deserialize, Serialize};
use web_sys::window;

use super::constants::STORAGE_KEY_THEME;

// ============================================================================
// THEME VARIANT
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    Light,
    Dark,
    System,
}

impl ThemeMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::System => "system",
        }
    }
}

impl std::str::FromStr for ThemeMode {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "dark" => Self::Dark,
            "system" => Self::System,
            _ => Self::Light,
        })
    }
}

// ============================================================================
// THEME MANAGEMENT
// ============================================================================

/// Tema yang sudah dipilih pengguna, bila ada. Tidak jatuh ke preferensi sistem: aplikasi yang punya
/// tema awal sendiri (Perlengkapan: terang) memakai ini dengan `unwrap_or` miliknya.
pub fn stored_theme() -> Option<ThemeMode> {
    use std::str::FromStr;
    let storage = window()?.local_storage().ok().flatten()?;
    let value = storage.get_item(STORAGE_KEY_THEME).ok().flatten()?;
    ThemeMode::from_str(&value).ok()
}

/// Get current theme from localStorage or system preference
pub fn get_theme() -> ThemeMode {
    stored_theme().unwrap_or_else(|| {
        if prefers_dark_mode() {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        }
    })
}

/// Set theme and persist to localStorage
pub fn set_theme(mode: ThemeMode) {
    let window = match window() {
        Some(w) => w,
        None => return,
    };

    // Save to localStorage
    if let Ok(Some(storage)) = window.local_storage() {
        let _ = storage.set_item(STORAGE_KEY_THEME, mode.as_str());
    }

    // Apply to document
    apply_theme(mode);
}

/// Apply theme to document root
pub fn apply_theme(mode: ThemeMode) {
    let window = match window() {
        Some(w) => w,
        None => return,
    };

    let document = match window.document() {
        Some(d) => d,
        None => return,
    };

    let html = match document.document_element() {
        Some(e) => e,
        None => return,
    };

    // Remove existing theme classes
    let _ = html.class_list().remove_2("light", "dark");

    // Add new theme class
    let theme_class = match mode {
        ThemeMode::System => {
            if prefers_dark_mode() {
                "dark"
            } else {
                "light"
            }
        }
        ThemeMode::Dark => "dark",
        ThemeMode::Light => "light",
    };

    let _ = html.class_list().add_1(theme_class);

    // Set data-theme attribute for CSS targeting
    let _ = html.set_attribute("data-theme", theme_class);
}

/// Tema yang dipasang pada `<html>` sebelum dikunci, supaya bisa dikembalikan persis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemaTerkunci {
    punya_dark: bool,
    punya_light: bool,
    data_theme: Option<String>,
}

/// Kelas `<html>` setelah dikunci terang: `dark` dibuang, `light` ada, kelas lain tak disentuh.
pub fn kelas_terkunci_terang(kelas: &str) -> String {
    let mut sisa: Vec<&str> = kelas
        .split_whitespace()
        .filter(|k| *k != "dark" && *k != "light")
        .collect();
    sisa.push("light");
    sisa.join(" ")
}

/// Kelas `<html>` sesudah kunci dilepas: hanya `dark`/`light` yang dikembalikan ke keadaan semula;
/// kelas lain yang ditambahkan selama terkunci (mis. `high-contrast`) dibiarkan.
pub fn kelas_dilepas(kelas: &str, punya_dark: bool, punya_light: bool) -> String {
    let mut sisa: Vec<&str> = kelas
        .split_whitespace()
        .filter(|k| *k != "dark" && *k != "light")
        .collect();
    if punya_light {
        sisa.push("light");
    }
    if punya_dark {
        sisa.push("dark");
    }
    sisa.join(" ")
}

/// Kunci tampilan terang untuk halaman yang rancangannya tidak boleh berubah mengikuti tema
/// (halaman masuk). Tema pilihan pengguna TIDAK diubah di penyimpanan: hanya `<html>` yang
/// dipasang terang selama halaman terpasang, dan `lepas` mengembalikannya persis.
///
/// Komponen di dalam halaman (mis. CAPTCHA) memakai kelas `dark:` dan token tema, jadi mengunci
/// `<html>` menjaga semuanya sekaligus; membuang `dark:` satu per satu dari tiap komponen tidak.
pub fn kunci_tema_terang() -> TemaTerkunci {
    let kosong = TemaTerkunci {
        punya_dark: false,
        punya_light: false,
        data_theme: None,
    };
    let Some(html) = window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
    else {
        return kosong;
    };
    let kelas = html.class_name();
    let terkunci = TemaTerkunci {
        punya_dark: kelas.split_whitespace().any(|k| k == "dark"),
        punya_light: kelas.split_whitespace().any(|k| k == "light"),
        data_theme: html.get_attribute("data-theme"),
    };
    html.set_class_name(&kelas_terkunci_terang(&kelas));
    let _ = html.set_attribute("data-theme", "light");
    terkunci
}

impl TemaTerkunci {
    /// Kembalikan `<html>` ke tema sebelum dikunci.
    pub fn lepas(self) {
        let Some(html) = window()
            .and_then(|w| w.document())
            .and_then(|d| d.document_element())
        else {
            return;
        };
        html.set_class_name(&kelas_dilepas(
            &html.class_name(),
            self.punya_dark,
            self.punya_light,
        ));
        match self.data_theme {
            Some(nilai) => {
                let _ = html.set_attribute("data-theme", &nilai);
            }
            None => {
                let _ = html.remove_attribute("data-theme");
            }
        }
    }
}

/// Check if user prefers dark mode (system setting)
pub fn prefers_dark_mode() -> bool {
    let window = match window() {
        Some(w) => w,
        None => return false,
    };

    window
        .match_media("(prefers-color-scheme: dark)")
        .ok()
        .flatten()
        .map(|mql| mql.matches())
        .unwrap_or(false)
}

/// Toggle between light and dark mode
pub fn toggle_theme() {
    let current = get_theme();
    let new_theme = match current {
        ThemeMode::Light | ThemeMode::System => ThemeMode::Dark,
        ThemeMode::Dark => ThemeMode::Light,
    };
    set_theme(new_theme);
}

// ============================================================================
// ACCESSIBILITY
// ============================================================================

/// Check if user prefers reduced motion
pub fn prefers_reduced_motion() -> bool {
    let window = match window() {
        Some(w) => w,
        None => return false,
    };

    window
        .match_media("(prefers-reduced-motion: reduce)")
        .ok()
        .flatten()
        .map(|mql| mql.matches())
        .unwrap_or(false)
}

/// Check if user prefers high contrast
pub fn prefers_high_contrast() -> bool {
    let window = match window() {
        Some(w) => w,
        None => return false,
    };

    window
        .match_media("(prefers-contrast: high)")
        .ok()
        .flatten()
        .map(|mql| mql.matches())
        .unwrap_or(false)
}

// ============================================================================
// CSS VARIABLES
// ============================================================================

/// Generate CSS custom properties based on theme
///
/// Uses navy + gold government branding palette shared across all SIMPEL microfrontends.
pub fn generate_css_vars(mode: ThemeMode) -> String {
    let is_dark = matches!(mode, ThemeMode::Dark)
        || (matches!(mode, ThemeMode::System) && prefers_dark_mode());

    if is_dark {
        r#"
            --color-primary: #60a5fa;
            --color-primary-hover: #3b82f6;
            --color-accent: #fbbf24;
            --color-accent-hover: #f59e0b;
            --color-background: #0f172a;
            --color-surface: #1e293b;
            --color-surface-elevated: #334155;
            --color-text: #f1f5f9;
            --color-text-secondary: #94a3b8;
            --color-text-muted: #64748b;
            --color-border: #334155;
            --color-border-subtle: #1e293b;
            --color-sidebar-bg: #0f172a;
            --color-header-bg: #1e293b;
            --color-success: #34d399;
            --color-warning: #fbbf24;
            --color-danger: #f87171;
            --color-info: #60a5fa;
        "#
    } else {
        r#"
            --color-primary: #1e3a5f;
            --color-primary-hover: #15304f;
            --color-accent: #d4a843;
            --color-accent-hover: #b8860b;
            --color-background: #f8fafc;
            --color-surface: #ffffff;
            --color-surface-elevated: #ffffff;
            --color-text: #1e293b;
            --color-text-secondary: #64748b;
            --color-text-muted: #94a3b8;
            --color-border: #e2e8f0;
            --color-border-subtle: #f1f5f9;
            --color-sidebar-bg: #0f172a;
            --color-header-bg: #1e3a5f;
            --color-success: #10b981;
            --color-warning: #f59e0b;
            --color-danger: #ef4444;
            --color-info: #3b82f6;
        "#
    }
    .to_string()
}

// ============================================================================
// THEME HOOK FOR LEPTOS
// ============================================================================

use leptos::prelude::*;

/// Hook for managing theme in Leptos components
pub fn use_theme() -> (ReadSignal<ThemeMode>, impl Fn(ThemeMode) + Clone + 'static) {
    let (theme, set_theme_signal) = signal(get_theme());

    // Apply theme on mount
    Effect::new(move |_| {
        apply_theme(theme.get());
    });

    // Custom setter that also applies the theme
    let set_theme_with_apply = move |new_theme: ThemeMode| {
        set_theme(new_theme);
        set_theme_signal.set(new_theme);
    };

    (theme, set_theme_with_apply)
}

/// Hook for toggling theme
pub fn use_theme_toggle() -> impl Fn() + Clone {
    let (theme, set_theme) = use_theme();

    move || {
        let new_theme = match theme.get() {
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::System => {
                if prefers_dark_mode() {
                    ThemeMode::Light
                } else {
                    ThemeMode::Dark
                }
            }
        };
        set_theme(new_theme);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locking_removes_dark_and_adds_light_and_keeps_other_classes() {
        assert_eq!(
            kelas_terkunci_terang("dark high-contrast"),
            "high-contrast light"
        );
        assert_eq!(kelas_terkunci_terang(""), "light");
        assert_eq!(kelas_terkunci_terang("light"), "light");
    }

    #[test]
    fn releasing_restores_only_the_theme_classes() {
        // Gelap sebelum dikunci, dan satu kelas lain ditambahkan selama terkunci.
        assert_eq!(
            kelas_dilepas("light enhanced-focus", true, false),
            "enhanced-focus dark"
        );
        // Terang sebelum dikunci.
        assert_eq!(kelas_dilepas("light", false, true), "light");
        // Tak ada kelas tema sama sekali sebelumnya: tak ada yang ditambahkan.
        assert_eq!(kelas_dilepas("light", false, false), "");
    }

    #[test]
    fn lock_then_release_is_a_round_trip_for_every_starting_theme() {
        for awal in [
            "",
            "light",
            "dark",
            "dark reduce-motion",
            "reduce-motion light",
        ] {
            let punya_dark = awal.split_whitespace().any(|k| k == "dark");
            let punya_light = awal.split_whitespace().any(|k| k == "light");
            let terkunci = kelas_terkunci_terang(awal);
            assert!(!terkunci.split_whitespace().any(|k| k == "dark"));
            let kembali = kelas_dilepas(&terkunci, punya_dark, punya_light);
            let mut a: Vec<_> = awal.split_whitespace().collect();
            let mut b: Vec<_> = kembali.split_whitespace().collect();
            a.sort();
            b.sort();
            assert_eq!(a, b, "dari {awal:?}");
        }
    }
}
