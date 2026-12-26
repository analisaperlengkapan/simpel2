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

/// Satu sisi logo dua-tema: gambarnya, atau huruf awal bila alamat itu sudah gagal dimuat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotLogo {
    Gambar(String),
    Huruf,
}

/// Apa yang dipasang `BrandedLogo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TampilanLogo {
    /// Tak ada logo yang dikonfigurasi, atau satu-satunya alamat bersama sudah gagal: huruf awal.
    Huruf,
    /// Satu alamat untuk kedua tema.
    Satu(String),
    /// Dua alamat, satu sisi per tema, masing-masing diurus sendiri.
    Dua { terang: SlotLogo, gelap: SlotLogo },
}

/// Tampilan logo untuk `sumber`, menurut ALAMAT yang sudah gagal dimuat di peramban ini.
///
/// Gambar yang gagal dimuat menampilkan teks alternatif mentah di tengah header ("Kejaksaan Agung RI
/// Logo" terpotong); huruf awal selalu rapi. Kegagalan dicatat PER ALAMAT, dan tiap tema diputuskan
/// sendiri: CSS hanya menyembunyikan gambar tema yang tak sedang dipakai, tetapi gambar itu tetap
/// dimuat, jadi alamat gelap yang rusak memicu galat walau tema terang yang tampil. Mencatat pasangan
/// alamatnya sekaligus (versi pertama) ikut menyingkirkan logo terang yang sehat (temuan review #1204).
/// Alamat baru (editor branding diubah) mendapat kesempatan baru karena tak ada dalam daftar gagal.
pub fn tampilan_logo(sumber: Option<&LogoSources>, gagal: &[String]) -> TampilanLogo {
    let Some(logo) = sumber else {
        return TampilanLogo::Huruf;
    };
    let rusak = |alamat: &str| gagal.iter().any(|g| g == alamat);
    if logo.light == logo.dark {
        return if rusak(&logo.dark) {
            TampilanLogo::Huruf
        } else {
            TampilanLogo::Satu(logo.dark.clone())
        };
    }
    let sisi = |alamat: &str| {
        if rusak(alamat) {
            SlotLogo::Huruf
        } else {
            SlotLogo::Gambar(alamat.to_string())
        }
    };
    TampilanLogo::Dua {
        terang: sisi(&logo.light),
        gelap: sisi(&logo.dark),
    }
}

#[component]
pub fn BrandedLogo(
    #[prop(optional)] size: BrandedLogoSize,
    #[prop(optional)] surface: LogoSurface,
    #[prop(optional)] class: String,
) -> impl IntoView {
    let (branding, _) = use_branding();
    // Alamat yang gagal dimuat di peramban ini (galat `error` pada `<img>`), satu per alamat.
    let gagal = RwSignal::new(Vec::<String>::new());
    let catat_gagal = move |alamat: String| {
        gagal.update(|g| {
            if !g.contains(&alamat) {
                g.push(alamat);
            }
        });
    };

    let size_class = match size {
        BrandedLogoSize::Small => "h-8",
        BrandedLogoSize::Medium => "h-12",
        BrandedLogoSize::Large => "h-16",
        BrandedLogoSize::ExtraLarge => "h-24",
    }
    .to_string();
    let size_class_satu = size_class.clone();

    // Satu sisi tema: gambar, atau huruf awal dengan kelas tema yang sama.
    let sisi_tema = move |slot: SlotLogo,
                          kelas_tema: &'static str,
                          kelas_huruf: &'static str,
                          alt: String| {
        let size_class = size_class.clone();
        match slot {
            SlotLogo::Gambar(alamat) => {
                let ini = alamat.clone();
                view! {
                    <img
                        data-testid="logo-gambar"
                        src=alamat
                        alt=alt
                        class=format!("object-contain {} {}", kelas_tema, size_class)
                        on:error=move |_| catat_gagal(ini.clone())
                    />
                }
                    .into_any()
            }
            SlotLogo::Huruf => {
                view! {
                    <div
                        data-testid="logo-huruf"
                        class=format!(
                            "items-center justify-center rounded-lg bg-navy-800 font-semibold text-white {} {}",
                            kelas_huruf,
                            size_class,
                        )
                    >
                        {branding.get().unit_name.chars().next().unwrap_or('K')}
                    </div>
                }
                    .into_any()
            }
        }
    };

    view! {
        <div class=format!("flex items-center gap-3 {}", class)>
            {move || {
                let sumber = logo_sources_for(&branding.get(), surface);
                let alt = format!("{} Logo", branding.get().unit_name);
                match tampilan_logo(sumber.as_ref(), &gagal.get()) {
                    TampilanLogo::Huruf => {
                        view! {
                            <div
                                data-testid="logo-huruf"
                                class=format!(
                                    "bg-primary text-white font-bold rounded-lg flex items-center justify-center {}",
                                    size_class_satu,
                                )
                            >
                                {branding.get().unit_name.chars().next().unwrap_or('K')}
                            </div>
                        }
                            .into_any()
                    }
                    TampilanLogo::Satu(alamat) => {
                        let ini = alamat.clone();
                        view! {
                            <img
                                data-testid="logo-gambar"
                                src=alamat
                                alt=alt
                                class=format!("object-contain {}", size_class_satu)
                                on:error=move |_| catat_gagal(ini.clone())
                            />
                        }
                            .into_any()
                    }
                    TampilanLogo::Dua { terang, gelap } => {
                        view! {
                            {sisi_tema(terang, "dark:hidden", "flex dark:hidden", alt.clone())}
                            {sisi_tema(gelap, "hidden dark:block", "hidden dark:flex", alt)}
                        }
                            .into_any()
                    }
                }
            }}

            <Show when=move || matches!(size, BrandedLogoSize::Large | BrandedLogoSize::ExtraLarge)>
                <div class="flex flex-col">
                    <span class="font-semibold text-slate-50 text-lg">
                        {move || branding.get().unit_name}
                    </span>
                    <Show when=move || branding.get().tagline.is_some()>
                        <span class="text-sm text-slate-300">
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

    fn urls(daftar: &[&str]) -> Vec<String> {
        daftar.iter().map(|u| u.to_string()).collect()
    }

    fn pasangan(terang: &str, gelap: &str) -> LogoSources {
        LogoSources {
            light: terang.to_string(),
            dark: gelap.to_string(),
        }
    }

    #[test]
    fn two_working_addresses_show_both_images() {
        assert_eq!(
            tampilan_logo(Some(&pasangan("/x/t.png", "/x/g.png")), &[]),
            TampilanLogo::Dua {
                terang: SlotLogo::Gambar("/x/t.png".into()),
                gelap: SlotLogo::Gambar("/x/g.png".into()),
            }
        );
    }

    /// Dua gambar dimuat sekaligus (CSS hanya menyembunyikan yang tak terpakai), jadi alamat yang
    /// rusak di tema yang tak sedang tampil pun memicu galat. Ia tak boleh mengambil logo tema lain.
    #[test]
    fn a_broken_dark_address_leaves_the_working_light_image_alone() {
        assert_eq!(
            tampilan_logo(
                Some(&pasangan("/x/t.png", "/x/rusak.png")),
                &urls(&["/x/rusak.png"])
            ),
            TampilanLogo::Dua {
                terang: SlotLogo::Gambar("/x/t.png".into()),
                gelap: SlotLogo::Huruf,
            }
        );
    }

    #[test]
    fn a_broken_light_address_leaves_the_working_dark_image_alone() {
        assert_eq!(
            tampilan_logo(
                Some(&pasangan("/x/rusak.png", "/x/g.png")),
                &urls(&["/x/rusak.png"])
            ),
            TampilanLogo::Dua {
                terang: SlotLogo::Huruf,
                gelap: SlotLogo::Gambar("/x/g.png".into()),
            }
        );
    }

    #[test]
    fn two_broken_addresses_give_a_badge_in_each_theme() {
        assert_eq!(
            tampilan_logo(
                Some(&pasangan("/x/a.png", "/x/b.png")),
                &urls(&["/x/a.png", "/x/b.png"])
            ),
            TampilanLogo::Dua {
                terang: SlotLogo::Huruf,
                gelap: SlotLogo::Huruf,
            }
        );
    }

    #[test]
    fn one_shared_address_is_one_image_and_when_it_fails_one_badge() {
        let satu = pasangan("/x/satu.png", "/x/satu.png");
        assert_eq!(
            tampilan_logo(Some(&satu), &[]),
            TampilanLogo::Satu("/x/satu.png".into())
        );
        assert_eq!(
            tampilan_logo(Some(&satu), &urls(&["/x/satu.png"])),
            TampilanLogo::Huruf
        );
    }

    #[test]
    fn no_logo_configured_is_the_badge_whatever_failed_before() {
        assert_eq!(tampilan_logo(None, &[]), TampilanLogo::Huruf);
        assert_eq!(
            tampilan_logo(None, &urls(&["/x/a.png"])),
            TampilanLogo::Huruf
        );
    }

    #[test]
    fn a_new_address_gets_a_fresh_chance_after_an_earlier_one_failed() {
        assert_eq!(
            tampilan_logo(
                Some(&pasangan("/x/benar.png", "/x/benar.png")),
                &urls(&["/x/rusak.png"])
            ),
            TampilanLogo::Satu("/x/benar.png".into())
        );
    }
}
