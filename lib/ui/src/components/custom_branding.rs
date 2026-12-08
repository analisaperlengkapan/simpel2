//! Custom Branding Component
//!
//! Support untuk custom logos dan color schemes per unit kerja dengan accessibility validation.

use codee::string::JsonSerdeCodec;
use leptos::prelude::*;
use leptos_use::storage::{UseStorageOptions, use_local_storage_with_options};
use serde::{Deserialize, Serialize};
use web_sys::window;

// ============================================================================
// BRANDING CONFIGURATION
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BrandingConfig {
    pub unit_name: String,
    pub logo_url: Option<String>,
    pub logo_dark_url: Option<String>, // Logo for dark mode
    pub primary_color: String,
    pub secondary_color: String,
    pub accent_color: String,
    pub tagline: Option<String>,
}

/// Logo SIMPEL v2 bawaan untuk permukaan TERANG: tulisan abu-abu gelap, persis berkas aslinya.
pub const LOGO_BAWAAN_LATAR_TERANG: &str = "/portal/assets/simpel-logo-kecil-terang.png";

/// Logo SIMPEL v2 bawaan untuk permukaan GELAP (header navy): tulisan hampir putih. Di atas putih
/// tulisannya nyaris tak terlihat (kontras ±1,1:1), jadi jangan dipakai di panel terang.
pub const LOGO_BAWAAN_LATAR_GELAP: &str = "/portal/assets/simpel-logo-kecil.png";

/// Logo bawaan SEBELUM #1194 (satu berkas untuk kedua permukaan). Hook penyimpanan menulis nilai awal ke
/// `localStorage` pada kunjungan pertama, jadi pengguna yang sudah membuka portal membawa alamat ini
/// selamanya dan tak pernah melihat logo SIMPEL v2. Berkasnya masih dikirim, supaya alamat tersimpan
/// itu tak berubah menjadi gambar rusak sebelum dipindahkan.
pub const LOGO_BAWAAN_LAMA: &str = "/portal/assets/kejaksaan-logo.png";

/// Memindahkan alamat logo bawaan lama yang tersimpan ke bawaan sekarang. Hanya alamat yang persis
/// bawaan lama yang berpindah; yang diisi pengguna di editor dibiarkan, dan hasilnya idempoten.
pub fn pindahkan_bawaan_lama(mut config: BrandingConfig) -> BrandingConfig {
    if config.logo_url.as_deref() == Some(LOGO_BAWAAN_LAMA) {
        config.logo_url = Some(LOGO_BAWAAN_LATAR_TERANG.to_string());
    }
    if config.logo_dark_url.as_deref() == Some(LOGO_BAWAAN_LAMA) {
        config.logo_dark_url = Some(LOGO_BAWAAN_LATAR_GELAP.to_string());
    }
    config
}

impl Default for BrandingConfig {
    fn default() -> Self {
        Self {
            unit_name: "Kejaksaan Agung RI".to_string(),
            logo_url: Some(LOGO_BAWAAN_LATAR_TERANG.to_string()),
            logo_dark_url: Some(LOGO_BAWAAN_LATAR_GELAP.to_string()),
            primary_color: "#DC2626".to_string(), // Kejaksaan Red
            secondary_color: "#1E40AF".to_string(), // Government Blue
            accent_color: "#F59E0B".to_string(),  // Gold
            tagline: Some("Sistem Informasi Manajemen Pengelolaan BMN".to_string()),
        }
    }
}

impl BrandingConfig {
    /// Create branding for specific unit
    pub fn for_unit(unit: &str) -> Self {
        match unit {
            "badiklat" => Self {
                unit_name: "Badiklat Kejaksaan RI".to_string(),
                tagline: Some("Pusat Pendidikan dan Pelatihan".to_string()),
                ..Default::default()
            },
            "datun" => Self {
                unit_name: "Datun Kejaksaan RI".to_string(),
                tagline: Some("Direktorat Perdata dan Tata Usaha Negara".to_string()),
                ..Default::default()
            },
            "intel" => Self {
                unit_name: "Intel Kejaksaan RI".to_string(),
                tagline: Some("Direktorat Intelijen".to_string()),
                ..Default::default()
            },
            "pidum" => Self {
                unit_name: "Pidum Kejaksaan RI".to_string(),
                tagline: Some("Direktorat Pidana Umum".to_string()),
                ..Default::default()
            },
            "pidsus" => Self {
                unit_name: "Pidsus Kejaksaan RI".to_string(),
                tagline: Some("Direktorat Pidana Khusus".to_string()),
                ..Default::default()
            },
            "pidmil" => Self {
                unit_name: "Pidmil Kejaksaan RI".to_string(),
                tagline: Some("Direktorat Pidana Militer".to_string()),
                ..Default::default()
            },
            "pengawasan" => Self {
                unit_name: "Pengawasan Kejaksaan RI".to_string(),
                tagline: Some("Direktorat Pengawasan".to_string()),
                ..Default::default()
            },
            "pemulihan_aset" => Self {
                unit_name: "Pemulihan Aset Kejaksaan RI".to_string(),
                tagline: Some("Direktorat Pemulihan Aset".to_string()),
                ..Default::default()
            },
            "pembinaan" => Self {
                unit_name: "Pembinaan Kejaksaan RI".to_string(),
                tagline: Some("Direktorat Pembinaan".to_string()),
                ..Default::default()
            },
            _ => Self::default(),
        }
    }

    /// Apply branding to document
    pub fn apply(&self) {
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

        // Set CSS custom properties via setAttribute
        let _ = html.set_attribute(
            "style",
            &format!(
                "--brand-primary: {}; --brand-secondary: {}; --brand-accent: {};",
                self.primary_color, self.secondary_color, self.accent_color
            ),
        );

        // Update document title
        if let Some(title) = document.query_selector("title").ok().flatten() {
            title.set_text_content(Some(&format!("{} - SIMPEL", self.unit_name)));
        }
    }

    /// Validate color contrast for accessibility (WCAG AA: 4.5:1)
    pub fn validate_contrast(&self) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();

        // Check primary color contrast with white
        if !has_sufficient_contrast(&self.primary_color, "#FFFFFF", 4.5) {
            errors.push(format!(
                "Primary color {} does not have sufficient contrast with white text (WCAG AA requires 4.5:1)",
                self.primary_color
            ));
        }

        // Check secondary color contrast with white
        if !has_sufficient_contrast(&self.secondary_color, "#FFFFFF", 4.5) {
            errors.push(format!(
                "Secondary color {} does not have sufficient contrast with white text (WCAG AA requires 4.5:1)",
                self.secondary_color
            ));
        }

        // Check accent color contrast with white
        if !has_sufficient_contrast(&self.accent_color, "#FFFFFF", 4.5) {
            errors.push(format!(
                "Accent color {} does not have sufficient contrast with white text (WCAG AA requires 4.5:1)",
                self.accent_color
            ));
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

/// Check if two colors have sufficient contrast ratio
fn has_sufficient_contrast(color1: &str, color2: &str, min_ratio: f64) -> bool {
    let l1 = calculate_relative_luminance(color1);
    let l2 = calculate_relative_luminance(color2);

    let contrast = if l1 > l2 {
        (l1 + 0.05) / (l2 + 0.05)
    } else {
        (l2 + 0.05) / (l1 + 0.05)
    };

    contrast >= min_ratio
}

/// Calculate relative luminance of a color (WCAG formula)
fn calculate_relative_luminance(hex: &str) -> f64 {
    // Remove # if present
    let hex = hex.trim_start_matches('#');

    // Parse RGB values
    let r = u8::from_str_radix(&hex[0..2], 16).unwrap_or(0) as f64 / 255.0;
    let g = u8::from_str_radix(&hex[2..4], 16).unwrap_or(0) as f64 / 255.0;
    let b = u8::from_str_radix(&hex[4..6], 16).unwrap_or(0) as f64 / 255.0;

    // Apply gamma correction
    let r = if r <= 0.03928 {
        r / 12.92
    } else {
        ((r + 0.055) / 1.055).powf(2.4)
    };
    let g = if g <= 0.03928 {
        g / 12.92
    } else {
        ((g + 0.055) / 1.055).powf(2.4)
    };
    let b = if b <= 0.03928 {
        b / 12.92
    } else {
        ((b + 0.055) / 1.055).powf(2.4)
    };

    // Calculate luminance
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

// ============================================================================
// BRANDING PROVIDER COMPONENT
// ============================================================================

#[component]
pub fn BrandingProvider(
    #[prop(optional)] unit: Option<String>,
    children: Children,
) -> impl IntoView {
    // Load branding config from storage or use default for unit
    let default_config = unit
        .as_ref()
        .map(|u| BrandingConfig::for_unit(u))
        .unwrap_or_default();

    let (branding, set_branding, _) =
        use_local_storage_with_options::<BrandingConfig, JsonSerdeCodec>(
            format!("simpelv2_branding_{}", unit.as_deref().unwrap_or("default")),
            UseStorageOptions::default().initial_value(default_config),
        );

    // Bawaan lama yang tersimpan oleh versi sebelumnya dipindahkan ke bawaan sekarang. Bergantung pada
    // `branding` (bukan sekali saat dipasang) karena nilai tersimpan baru terbaca sesudah efek ini dibuat;
    // aman diulang: hasil `pindahkan_bawaan_lama` tak berubah lagi, jadi tak ada putaran.
    Effect::new(move |_| {
        let tersimpan = branding.get();
        let baru = pindahkan_bawaan_lama(tersimpan.clone());
        if baru != tersimpan {
            set_branding.set(baru);
        }
    });

    // Apply branding on mount and when it changes
    Effect::new(move || {
        branding.get().apply();
    });

    // Provide branding context
    provide_context(branding);
    provide_context(set_branding);

    view! { {children()} }
}

/// Hook to access branding configuration
pub fn use_branding() -> (Signal<BrandingConfig>, WriteSignal<BrandingConfig>) {
    let branding =
        use_context::<Signal<BrandingConfig>>().expect("BrandingProvider not found in context");
    let set_branding = use_context::<WriteSignal<BrandingConfig>>()
        .expect("BrandingProvider not found in context");

    (branding, set_branding)
}

// ============================================================================
// BRANDED LOGO COMPONENT
// ============================================================================

/// Permukaan tempat logo dipasang; menentukan berkas mana yang dipakai.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogoSurface {
    /// Mengikuti tema aplikasi (kelas `dark` pada `<html>`, yang juga menggerakkan varian `dark:`
    /// pada panel di sekelilingnya): `logo_url` di tema terang, `logo_dark_url` di tema gelap.
    /// Bukan preferensi warna sistem operasi: panel dan logo harus berganti bersama.
    #[default]
    FollowTheme,
    /// Permukaan yang selalu gelap, mis. navbar navy. Memakai logo latar gelap, di tema mana pun, KECUALI
    /// pengguna mengisi `logo_url` sendiri: isian itu tetap berlaku di tema terang dan `logo_dark_url`
    /// di tema gelap, supaya kedua isian editor bekerja sesuai labelnya (lihat [`logo_sources_for`]).
    Dark,
}

/// Alamat gambar logo untuk tiap permukaan. `None` bila logo tak dikonfigurasi (tampil huruf awal).
/// Alamat yang diisi pengguna dipakai apa adanya; hanya bawaan yang berbeda menurut permukaan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogoSources {
    pub light: String,
    pub dark: String,
}

pub fn logo_sources(config: &BrandingConfig) -> Option<LogoSources> {
    let light = config.logo_url.clone().filter(|u| !u.is_empty())?;
    let dark = config
        .logo_dark_url
        .clone()
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| light.clone());
    Some(LogoSources { light, dark })
}

/// Alamat gambar untuk `surface`. `FollowTheme` = [`logo_sources`] apa adanya.
///
/// `Dark` (navbar navy): berkas bawaan untuk permukaan terang bertulisan gelap dan tak terbaca di
/// atas navy, jadi bila `logo_url` masih bawaan, tema terang pun memakai logo latar gelap. Bila
/// pengguna mengisi `logo_url` sendiri, isian itu dihormati di tema terang: ia yang tahu logonya
/// terbaca di navbar, dan mengabaikannya membuat kolom "Logo URL (Light Mode)" tak berfungsi.
pub fn logo_sources_for(config: &BrandingConfig, surface: LogoSurface) -> Option<LogoSources> {
    let dasar = logo_sources(config)?;
    match surface {
        LogoSurface::FollowTheme => Some(dasar),
        LogoSurface::Dark => {
            let isian_terang = config
                .logo_url
                .as_deref()
                .filter(|u| !u.is_empty() && *u != LOGO_BAWAAN_LATAR_TERANG)
                .map(str::to_string);
            Some(LogoSources {
                light: isian_terang.unwrap_or_else(|| dasar.dark.clone()),
                dark: dasar.dark,
            })
        }
    }
}

/// Logo yang benar-benar dipasang: `sumber` kecuali alamat persis itu sudah gagal dimuat, dan dalam
/// kasus itu `None` (huruf awal). Gambar yang gagal dimuat menampilkan teks alternatif mentah di
/// tengah header ("Kejaksaan Agung RI Logo" terpotong); huruf awal selalu rapi. Alamat baru
/// (editor branding diubah) mendapat kesempatan baru karena dibandingkan dengan alamat yang gagal.
pub fn logo_yang_ditampilkan(
    sumber: Option<LogoSources>,
    gagal: Option<&LogoSources>,
) -> Option<LogoSources> {
    match (sumber, gagal) {
        (Some(s), Some(g)) if &s == g => None,
        (s, _) => s,
    }
}

#[component]
pub fn BrandedLogo(
    #[prop(optional)] size: BrandedLogoSize,
    #[prop(optional)] surface: LogoSurface,
    #[prop(optional)] class: String,
) -> impl IntoView {
    let (branding, _) = use_branding();
    // Alamat yang gagal dimuat di peramban ini (galat `error` pada `<img>`).
    let gagal = RwSignal::new(Option::<LogoSources>::None);

    let size_class = match size {
        BrandedLogoSize::Small => "h-8",
        BrandedLogoSize::Medium => "h-12",
        BrandedLogoSize::Large => "h-16",
        BrandedLogoSize::ExtraLarge => "h-24",
    }
    .to_string();

    let size_class_clone = size_class.clone();

    view! {
        <div class=format!("flex items-center gap-3 {}", class)>
            {move || match logo_yang_ditampilkan(
                logo_sources_for(&branding.get(), surface),
                gagal.get().as_ref(),
            ) {
                None => {
                    view! {
                        <div class=format!(
                            "bg-primary text-white font-bold rounded-lg flex items-center justify-center {}",
                            size_class_clone,
                        )>{branding.get().unit_name.chars().next().unwrap_or('K')}</div>
                    }
                        .into_any()
                }
                Some(logo) if logo.light == logo.dark => {
                    let alt = format!("{} Logo", branding.get().unit_name);
                    let ini = logo.clone();
                    view! {
                        <img
                            src=logo.dark
                            alt=alt
                            class=format!("object-contain {}", size_class)
                            on:error=move |_| gagal.set(Some(ini.clone()))
                        />
                    }
                        .into_any()
                }
                Some(logo) => {
                    let alt = format!("{} Logo", branding.get().unit_name);
                    let ini_terang = logo.clone();
                    let ini_gelap = logo.clone();
                    view! {
                        <img
                            src=logo.light
                            alt=alt.clone()
                            class=format!("object-contain dark:hidden {}", size_class)
                            on:error=move |_| gagal.set(Some(ini_terang.clone()))
                        />
                        <img
                            src=logo.dark
                            alt=alt
                            class=format!("hidden object-contain dark:block {}", size_class)
                            on:error=move |_| gagal.set(Some(ini_gelap.clone()))
                        />
                    }
                        .into_any()
                }
            }}

            <Show when=move || matches!(size, BrandedLogoSize::Large | BrandedLogoSize::ExtraLarge)>
                <div class="flex flex-col">
                    <span class="font-bold text-gray-900 dark:text-white text-lg">
                        {move || branding.get().unit_name}
                    </span>
                    <Show when=move || branding.get().tagline.is_some()>
                        <span class="text-sm text-gray-600 dark:text-gray-400">
                            {move || branding.get().tagline.clone().unwrap_or_default()}
                        </span>
                    </Show>
                </div>
            </Show>
        </div>
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum BrandedLogoSize {
    Small,
    #[default]
    Medium,
    Large,
    ExtraLarge,
}

// ============================================================================
// BRANDING EDITOR COMPONENT
// ============================================================================

#[component]
pub fn BrandingEditor(#[prop(optional)] on_close: Option<Callback<()>>) -> impl IntoView {
    let (branding, set_branding) = use_branding();

    // Local state for editing
    let (editing, set_editing) = signal(branding.get());

    // Validation errors
    let validation_errors = Memo::new(move |_| editing.get().validate_contrast().err());

    // Save branding
    let save_branding = move |_| {
        let config = editing.get();

        // Validate before saving
        if config.validate_contrast().is_ok() {
            set_branding.set(config.clone());
            config.apply();

            if let Some(on_close) = on_close {
                on_close.run(());
            }
        }
    };

    // Cancel editing
    let cancel = move |_| {
        set_editing.set(branding.get());

        if let Some(on_close) = on_close {
            on_close.run(());
        }
    };

    view! {
        <div class="fixed inset-0 bg-black bg-opacity-50 flex items-center justify-center z-modal p-4">
            <div class="bg-white dark:bg-gray-800 rounded-lg shadow-xl max-w-2xl w-full max-h-[90vh] overflow-y-auto">
                // Header
                <div class="px-6 py-4 border-b border-gray-200 dark:border-gray-700 flex items-center justify-between">
                    <h2 class="text-xl font-semibold text-gray-900 dark:text-white">
                        "Custom Branding"
                    </h2>
                    <button
                        on:click=move |_| {
                            if let Some(on_close) = on_close {
                                on_close.run(());
                            }
                        }
                        class="text-gray-400 hover:text-gray-600 dark:hover:text-gray-300"
                        aria-label="Close"
                    >
                        <svg class="w-6 h-6" fill="none" stroke="currentColor" viewBox="0 0 24 24">
                            <path
                                stroke-linecap="round"
                                stroke-linejoin="round"
                                stroke-width="2"
                                d="M6 18L18 6M6 6l12 12"
                            />
                        </svg>
                    </button>
                </div>

                // Body
                <div class="p-6 space-y-6">
                    // Unit Name
                    <div>
                        <label class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-2">
                            "Unit Name"
                        </label>
                        <input
                            type="text"
                            prop:value=move || editing.get().unit_name
                            on:input=move |ev| {
                                set_editing.update(|e| e.unit_name = event_target_value(&ev));
                            }
                            class="w-full px-3 py-2 border border-gray-300 dark:border-gray-600 rounded-lg bg-white dark:bg-gray-700 text-gray-900 dark:text-white"
                            placeholder="Nama Unit Kerja"
                        />
                    </div>

                    // Tagline
                    <div>
                        <label class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-2">
                            "Tagline (Optional)"
                        </label>
                        <input
                            type="text"
                            prop:value=move || editing.get().tagline.unwrap_or_default()
                            on:input=move |ev| {
                                let value = event_target_value(&ev);
                                set_editing
                                    .update(|e| {
                                        e.tagline = if value.is_empty() {
                                            None
                                        } else {
                                            Some(value)
                                        };
                                    });
                            }
                            class="w-full px-3 py-2 border border-gray-300 dark:border-gray-600 rounded-lg bg-white dark:bg-gray-700 text-gray-900 dark:text-white"
                            placeholder="Tagline atau deskripsi singkat"
                        />
                    </div>

                    // Logo URLs
                    <div class="grid grid-cols-2 gap-4">
                        <div>
                            <label class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-2">
                                "Logo URL (Light Mode)"
                            </label>
                            <input
                                type="url"
                                prop:value=move || editing.get().logo_url.unwrap_or_default()
                                on:input=move |ev| {
                                    let value = event_target_value(&ev);
                                    set_editing
                                        .update(|e| {
                                            e.logo_url = if value.is_empty() {
                                                None
                                            } else {
                                                Some(value)
                                            };
                                        });
                                }
                                class="w-full px-3 py-2 border border-gray-300 dark:border-gray-600 rounded-lg bg-white dark:bg-gray-700 text-gray-900 dark:text-white text-sm"
                                placeholder="/assets/logo.svg"
                            />
                        </div>
                        <div>
                            <label class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-2">
                                "Logo URL (Dark Mode)"
                            </label>
                            <input
                                type="url"
                                prop:value=move || editing.get().logo_dark_url.unwrap_or_default()
                                on:input=move |ev| {
                                    let value = event_target_value(&ev);
                                    set_editing
                                        .update(|e| {
                                            e.logo_dark_url = if value.is_empty() {
                                                None
                                            } else {
                                                Some(value)
                                            };
                                        });
                                }
                                class="w-full px-3 py-2 border border-gray-300 dark:border-gray-600 rounded-lg bg-white dark:bg-gray-700 text-gray-900 dark:text-white text-sm"
                                placeholder="/assets/logo-dark.svg"
                            />
                        </div>
                    </div>

                    // Color Scheme
                    <div class="grid grid-cols-3 gap-4">
                        <div>
                            <label class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-2">
                                "Primary Color"
                            </label>
                            <div class="flex items-center gap-2">
                                <input
                                    type="color"
                                    prop:value=move || editing.get().primary_color
                                    on:input=move |ev| {
                                        set_editing
                                            .update(|e| e.primary_color = event_target_value(&ev));
                                    }
                                    class="w-12 h-12 rounded border border-gray-300 dark:border-gray-600 cursor-pointer"
                                />
                                <input
                                    type="text"
                                    prop:value=move || editing.get().primary_color
                                    on:input=move |ev| {
                                        set_editing
                                            .update(|e| e.primary_color = event_target_value(&ev));
                                    }
                                    class="flex-1 px-2 py-1 border border-gray-300 dark:border-gray-600 rounded bg-white dark:bg-gray-700 text-gray-900 dark:text-white text-xs font-mono"
                                />
                            </div>
                        </div>
                        <div>
                            <label class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-2">
                                "Secondary Color"
                            </label>
                            <div class="flex items-center gap-2">
                                <input
                                    type="color"
                                    prop:value=move || editing.get().secondary_color
                                    on:input=move |ev| {
                                        set_editing
                                            .update(|e| e.secondary_color = event_target_value(&ev));
                                    }
                                    class="w-12 h-12 rounded border border-gray-300 dark:border-gray-600 cursor-pointer"
                                />
                                <input
                                    type="text"
                                    prop:value=move || editing.get().secondary_color
                                    on:input=move |ev| {
                                        set_editing
                                            .update(|e| e.secondary_color = event_target_value(&ev));
                                    }
                                    class="flex-1 px-2 py-1 border border-gray-300 dark:border-gray-600 rounded bg-white dark:bg-gray-700 text-gray-900 dark:text-white text-xs font-mono"
                                />
                            </div>
                        </div>
                        <div>
                            <label class="block text-sm font-medium text-gray-700 dark:text-gray-300 mb-2">
                                "Accent Color"
                            </label>
                            <div class="flex items-center gap-2">
                                <input
                                    type="color"
                                    prop:value=move || editing.get().accent_color
                                    on:input=move |ev| {
                                        set_editing
                                            .update(|e| e.accent_color = event_target_value(&ev));
                                    }
                                    class="w-12 h-12 rounded border border-gray-300 dark:border-gray-600 cursor-pointer"
                                />
                                <input
                                    type="text"
                                    prop:value=move || editing.get().accent_color
                                    on:input=move |ev| {
                                        set_editing
                                            .update(|e| e.accent_color = event_target_value(&ev));
                                    }
                                    class="flex-1 px-2 py-1 border border-gray-300 dark:border-gray-600 rounded bg-white dark:bg-gray-700 text-gray-900 dark:text-white text-xs font-mono"
                                />
                            </div>
                        </div>
                    </div>

                    // Validation Errors
                    <Show when=move || validation_errors.get().is_some()>
                        <div class="bg-red-50 dark:bg-red-900/20 border border-red-200 dark:border-red-800 rounded-lg p-4">
                            <div class="flex items-start">
                                <svg
                                    class="w-5 h-5 text-red-600 dark:text-red-500 mt-0.5 mr-3"
                                    fill="currentColor"
                                    viewBox="0 0 20 20"
                                >
                                    <path
                                        fill-rule="evenodd"
                                        d="M10 18a8 8 0 100-16 8 8 0 000 16zM8.707 7.293a1 1 0 00-1.414 1.414L8.586 10l-1.293 1.293a1 1 0 101.414 1.414L10 11.414l1.293 1.293a1 1 0 001.414-1.414L11.414 10l1.293-1.293a1 1 0 00-1.414-1.414L10 8.586 8.707 7.293z"
                                        clip-rule="evenodd"
                                    />
                                </svg>
                                <div class="flex-1">
                                    <h3 class="text-sm font-medium text-red-800 dark:text-red-200 mb-1">
                                        "Accessibility Errors"
                                    </h3>
                                    <ul class="text-sm text-red-700 dark:text-red-300 space-y-1">
                                        {move || {
                                            validation_errors
                                                .get()
                                                .unwrap_or_default()
                                                .into_iter()
                                                .map(|error| {
                                                    view! { <li>"• " {error}</li> }
                                                })
                                                .collect_view()
                                        }}
                                    </ul>
                                </div>
                            </div>
                        </div>
                    </Show>

                    // Preview
                    <div class="border border-gray-200 dark:border-gray-700 rounded-lg p-4">
                        <h3 class="text-sm font-medium text-gray-700 dark:text-gray-300 mb-3">
                            "Preview"
                        </h3>
                        <div class="flex items-center gap-4">
                            <BrandedLogo size=BrandedLogoSize::Large />
                        </div>
                    </div>
                </div>

                // Footer
                <div class="px-6 py-4 border-t border-gray-200 dark:border-gray-700 flex items-center justify-end gap-2">
                    <button
                        on:click=cancel
                        class="px-4 py-2 text-sm font-medium text-gray-700 dark:text-gray-300 bg-gray-100 dark:bg-gray-700 hover:bg-gray-200 dark:hover:bg-gray-600 rounded-lg"
                    >
                        "Cancel"
                    </button>
                    <button
                        on:click=save_branding
                        disabled=move || validation_errors.get().is_some()
                        class="px-4 py-2 text-sm font-medium text-white bg-primary hover:bg-primary-dark rounded-lg disabled:opacity-50 disabled:cursor-not-allowed"
                    >
                        "Save Branding"
                    </button>
                </div>
            </div>
        </div>
    }
}

#[cfg(test)]
mod logo_tests {
    use super::*;

    fn config(light: Option<&str>, dark: Option<&str>) -> BrandingConfig {
        BrandingConfig {
            logo_url: light.map(str::to_string),
            logo_dark_url: dark.map(str::to_string),
            ..BrandingConfig::default()
        }
    }

    #[test]
    fn the_bundled_default_uses_a_different_file_on_each_surface() {
        let logo = logo_sources(&BrandingConfig::default()).expect("bawaan punya logo");
        assert_eq!(logo.light, LOGO_BAWAAN_LATAR_TERANG);
        assert_eq!(logo.dark, LOGO_BAWAAN_LATAR_GELAP);
        // Berkas latar gelap bertulisan terang: di atas putih nyaris tak terbaca. Harus bukan berkas
        // yang dipakai di permukaan terang (panel pratinjau editor branding).
        assert_ne!(logo.light, logo.dark);
    }

    #[test]
    fn addresses_a_user_supplied_are_kept_exactly_as_given() {
        let logo = logo_sources(&config(Some("/x/terang.png"), Some("/x/gelap.png"))).unwrap();
        assert_eq!(logo.light, "/x/terang.png");
        assert_eq!(logo.dark, "/x/gelap.png");
    }

    #[test]
    fn a_single_user_logo_serves_both_surfaces() {
        let logo = logo_sources(&config(Some("/x/satu.png"), None)).unwrap();
        assert_eq!(
            (logo.light.as_str(), logo.dark.as_str()),
            ("/x/satu.png", "/x/satu.png")
        );
        let kosong = logo_sources(&config(Some("/x/satu.png"), Some(""))).unwrap();
        assert_eq!(
            kosong.dark, "/x/satu.png",
            "alamat gelap kosong bukan alamat"
        );
    }

    #[test]
    fn no_logo_configured_means_the_initial_letter_badge() {
        assert_eq!(logo_sources(&config(None, Some("/x/gelap.png"))), None);
        assert_eq!(logo_sources(&config(Some(""), Some("/x/gelap.png"))), None);
    }

    #[test]
    fn a_dark_surface_keeps_the_bundled_dark_logo_in_both_themes_by_default() {
        let logo = logo_sources_for(&BrandingConfig::default(), LogoSurface::Dark).unwrap();
        assert_eq!(logo.light, LOGO_BAWAAN_LATAR_GELAP);
        assert_eq!(logo.dark, LOGO_BAWAAN_LATAR_GELAP);
    }

    #[test]
    fn a_custom_light_url_is_honoured_on_the_dark_surface_in_the_light_theme() {
        let c = config(Some("/x/terang.png"), Some(LOGO_BAWAAN_LATAR_GELAP));
        let logo = logo_sources_for(&c, LogoSurface::Dark).unwrap();
        assert_eq!(logo.light, "/x/terang.png");
        assert_eq!(logo.dark, LOGO_BAWAAN_LATAR_GELAP);
    }

    #[test]
    fn a_custom_dark_url_alone_is_used_by_the_dark_surface_in_both_themes() {
        let c = config(Some(LOGO_BAWAAN_LATAR_TERANG), Some("/x/gelap.png"));
        let logo = logo_sources_for(&c, LogoSurface::Dark).unwrap();
        assert_eq!(
            (logo.light.as_str(), logo.dark.as_str()),
            ("/x/gelap.png", "/x/gelap.png")
        );
    }

    #[test]
    fn following_the_theme_is_unchanged_by_the_dark_surface_rule() {
        let c = config(Some("/x/terang.png"), Some("/x/gelap.png"));
        assert_eq!(
            logo_sources_for(&c, LogoSurface::FollowTheme),
            logo_sources(&c)
        );
    }

    #[test]
    fn both_bundled_files_are_shipped_with_the_portal() {
        for url in [LOGO_BAWAAN_LATAR_TERANG, LOGO_BAWAAN_LATAR_GELAP] {
            let berkas = url.trim_start_matches("/portal/");
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../antarmuka/portal")
                .join(berkas);
            assert!(path.is_file(), "logo bawaan tak ada: {}", path.display());
        }
    }

    // Pengguna yang membuka portal pada v0.1.1 membawa bawaan lama di localStorage: hook penyimpanan
    // menulis nilai awal pada kunjungan pertama, jadi bawaan baru (#1194) tak pernah menjangkau mereka.
    #[test]
    fn the_old_bundled_logo_stored_by_an_earlier_version_becomes_the_new_bundled_logo() {
        let lama = config(Some(LOGO_BAWAAN_LAMA), Some(LOGO_BAWAAN_LAMA));
        let baru = pindahkan_bawaan_lama(lama);
        assert_eq!(baru.logo_url.as_deref(), Some(LOGO_BAWAAN_LATAR_TERANG));
        assert_eq!(baru.logo_dark_url.as_deref(), Some(LOGO_BAWAAN_LATAR_GELAP));
    }

    #[test]
    fn a_logo_the_user_chose_is_never_replaced_by_the_migration() {
        let c = config(Some("/x/terang.png"), Some("/x/gelap.png"));
        assert_eq!(pindahkan_bawaan_lama(c.clone()), c);
        // Satu sisi bawaan lama, sisi lain pilihan pengguna: hanya sisi bawaan lama yang berpindah.
        let campur = pindahkan_bawaan_lama(config(Some(LOGO_BAWAAN_LAMA), Some("/x/gelap.png")));
        assert_eq!(campur.logo_url.as_deref(), Some(LOGO_BAWAAN_LATAR_TERANG));
        assert_eq!(campur.logo_dark_url.as_deref(), Some("/x/gelap.png"));
    }

    #[test]
    fn the_migration_leaves_the_current_default_and_a_missing_logo_alone_and_is_idempotent() {
        let bawaan = BrandingConfig::default();
        assert_eq!(pindahkan_bawaan_lama(bawaan.clone()), bawaan);
        let tanpa = config(None, None);
        assert_eq!(pindahkan_bawaan_lama(tanpa.clone()), tanpa);
        let sekali = pindahkan_bawaan_lama(config(Some(LOGO_BAWAAN_LAMA), None));
        assert_eq!(pindahkan_bawaan_lama(sekali.clone()), sekali);
    }

    #[test]
    fn an_image_that_failed_to_load_is_replaced_by_the_initial_letter_badge() {
        let c = config(Some("/x/rusak.png"), Some("/x/rusak-gelap.png"));
        let sumber = logo_sources_for(&c, LogoSurface::FollowTheme);
        assert!(sumber.is_some());
        assert_eq!(logo_yang_ditampilkan(sumber.clone(), sumber.as_ref()), None);
    }

    #[test]
    fn a_new_address_gets_a_fresh_chance_after_an_earlier_one_failed() {
        let rusak = logo_sources(&config(Some("/x/rusak.png"), None));
        let baru = logo_sources(&config(Some("/x/benar.png"), None));
        assert_eq!(logo_yang_ditampilkan(baru.clone(), rusak.as_ref()), baru);
    }

    #[test]
    fn with_no_failure_the_logo_is_shown_as_configured() {
        let s = logo_sources(&BrandingConfig::default());
        assert_eq!(logo_yang_ditampilkan(s.clone(), None), s);
        assert_eq!(logo_yang_ditampilkan(None, None), None);
    }
}
