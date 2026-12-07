//! Pencarian tabel di browser: fungsi cocok yang murni, keadaan pencarian, dan kotak pencariannya.

use leptos::prelude::*;
use phosphor_leptos::MAGNIFYING_GLASS;

use crate::components::icon::AppIcon;

/// Memecah kueri menjadi kata kunci huruf kecil. Kueri kosong (atau hanya spasi) tak punya kata.
pub fn search_terms(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

/// Bahan pencarian satu baris: nilai kolom-kolom yang MENGENALI baris itu (nama, kode, NIP, nomor,
/// jabatan, status, …), dipangkas, digabung, huruf kecil. Kolom yang isinya diubah orang di tempat
/// (mis. ukuran di halaman pengisian) tidak ikut: baris yang lenyap dari bawah tangan pengisi tepat
/// saat nilainya diubah membuat pengisian tak karuan.
pub fn search_haystack<'a>(columns: impl IntoIterator<Item = Option<&'a str>>) -> String {
    columns
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Cocok bila SETIAP kata ada di bahan (`"budi santoso"` menemukan `"Santoso, Budi"`; NIP yang ditulis
/// berspasi, `"19920314 201403 1 001"`, tetap ketemu). Tanpa kata, semuanya cocok.
pub fn matches_all(haystack: &str, terms: &[String]) -> bool {
    terms.iter().all(|t| haystack.contains(t.as_str()))
}

/// Tema kotak pencarian. Perlengkapan selalu gelap, portal terang; varian `dark:` Tailwind tak bisa
/// diandalkan karena kedua aplikasi menentukannya dengan cara berbeda, jadi temanya eksplisit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableTone {
    #[default]
    Dark,
    Light,
}

impl TableTone {
    fn input(self) -> &'static str {
        match self {
            Self::Dark => {
                "focus-ring w-full rounded-lg border border-white/10 bg-white/[0.04] py-2 pl-9 pr-3 \
                 text-sm text-slate-100 placeholder:text-slate-500"
            }
            Self::Light => {
                "focus-ring w-full rounded-lg border border-gray-300 bg-white py-2 pl-9 pr-3 \
                 text-sm text-gray-900 placeholder:text-gray-400"
            }
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Dark => "text-slate-500",
            Self::Light => "text-gray-400",
        }
    }

    pub(super) fn quiet(self) -> &'static str {
        match self {
            Self::Dark => "text-xs text-slate-400",
            Self::Light => "text-xs text-gray-500",
        }
    }

    pub(super) fn tombol(self) -> &'static str {
        match self {
            Self::Dark => {
                "focus-ring inline-flex min-h-10 items-center gap-2 rounded-lg border border-white/10 \
                 bg-white/[0.04] px-3 py-2 text-sm text-slate-200 transition-colors \
                 hover:bg-white/[0.08] disabled:cursor-not-allowed disabled:opacity-50"
            }
            Self::Light => {
                "focus-ring inline-flex min-h-10 items-center gap-2 rounded-lg border border-gray-300 \
                 bg-white px-3 py-2 text-sm text-gray-800 transition-colors \
                 hover:bg-gray-50 disabled:cursor-not-allowed disabled:opacity-50"
            }
        }
    }

    pub(super) fn galat(self) -> &'static str {
        match self {
            Self::Dark => "text-xs text-red-300",
            Self::Light => "text-xs text-red-700",
        }
    }

    fn message(self) -> &'static str {
        match self {
            Self::Dark => {
                "rounded-lg border border-white/10 bg-white/[0.02] px-4 py-3 text-sm text-slate-300"
            }
            Self::Light => {
                "rounded-lg border border-gray-200 bg-gray-50 px-4 py-3 text-sm text-gray-600"
            }
        }
    }

    fn link(self) -> &'static str {
        match self {
            Self::Dark => "focus-ring rounded-sm text-slate-200 underline hover:text-slate-50",
            Self::Light => "focus-ring rounded-sm text-gray-800 underline hover:text-gray-950",
        }
    }
}

/// Keadaan pencarian satu tabel. Dipegang di tingkat halaman (bukan di dalam daftar yang dimuat ulang)
/// supaya kueri bertahan ketika daftar dimuat ulang.
#[derive(Clone, Copy)]
pub struct TableSearch {
    query: RwSignal<String>,
    terms: Memo<Vec<String>>,
}

impl TableSearch {
    pub fn new() -> Self {
        let query = RwSignal::new(String::new());
        let terms = Memo::new(move |_| search_terms(&query.get()));
        Self { query, terms }
    }

    /// Kueri yang sedang diketik (mentah).
    pub fn query(&self) -> RwSignal<String> {
        self.query
    }

    /// Ada kata yang dicari? (reaktif)
    pub fn is_active(&self) -> bool {
        self.terms.with(|t| !t.is_empty())
    }

    pub fn clear(&self) {
        self.query.set(String::new());
    }

    /// Apakah baris dengan bahan ini cocok dengan kueri sekarang? Pakai pada barisnya:
    /// `class:hidden=move || !cocok.get()`. Baris disembunyikan, tidak dibuat ulang.
    pub fn row_matches(&self, haystack: String) -> Memo<bool> {
        let terms = self.terms;
        Memo::new(move |_| terms.with(|t| matches_all(&haystack, t)))
    }

    /// Berapa dari bahan-bahan ini yang cocok sekarang? (reaktif)
    pub fn count_matching(&self, haystacks: &[String]) -> usize {
        self.terms
            .with(|t| haystacks.iter().filter(|h| matches_all(h, t)).count())
    }
}

impl Default for TableSearch {
    fn default() -> Self {
        Self::new()
    }
}

/// Kotak pencarian di atas tabel, dan jumlah yang cocok bila sedang mencari.
#[component]
pub fn SearchBox(
    search: TableSearch,
    /// Mis. "Cari nama, NIP, atau jabatan".
    #[prop(into)]
    placeholder: String,
    /// Jumlah baris yang cocok; dihitung pemakai karena hanya ia yang tahu barisnya.
    #[prop(optional, into)]
    count: Option<Signal<usize>>,
    #[prop(optional)] tone: TableTone,
    /// Dasar `data-testid`: kotaknya, `<dasar>-hasil` untuk jumlah.
    #[prop(default = "tabel-cari")]
    testid: &'static str,
) -> impl IntoView {
    let query = search.query();
    let label = placeholder.clone();
    view! {
        <div class="flex flex-wrap items-center gap-x-4 gap-y-2">
            <label class="relative block w-full max-w-sm">
                <span class="sr-only">{label}</span>
                <span class=format!(
                    "pointer-events-none absolute inset-y-0 left-3 flex items-center {}",
                    tone.icon(),
                )>
                    <AppIcon icon=MAGNIFYING_GLASS size=16 />
                </span>
                <input
                    type="search"
                    data-testid=testid
                    autocomplete="off"
                    placeholder=placeholder
                    class=tone.input()
                    prop:value=move || query.get()
                    on:input=move |ev| query.set(event_target_value(&ev))
                    on:keydown=move |ev| {
                        if ev.key() == "Escape" {
                            query.set(String::new());
                        }
                    }
                />
            </label>
            <Show when=move || search.is_active() && count.is_some()>
                <p
                    data-testid=format!("{testid}-hasil")
                    aria-live="polite"
                    class=format!("tabular-nums {}", tone.quiet())
                >
                    {move || format!("{} cocok", count.map(|c| c.get()).unwrap_or(0))}
                </p>
            </Show>
        </div>
    }
}

/// Pesan "tidak ada yang cocok" beserta jalan keluarnya. Tampilkan hanya bila sedang mencari dan
/// tak ada baris yang cocok (`<Show when=move || search.is_active() && cocok == 0>`).
#[component]
pub fn SearchEmpty(
    search: TableSearch,
    /// Nama barisnya, mis. "pegawai": "Tidak ada pegawai yang cocok dengan …".
    #[prop(into)]
    noun: String,
    #[prop(optional)] tone: TableTone,
    #[prop(default = "tabel-cari")] testid: &'static str,
) -> impl IntoView {
    let query = search.query();
    view! {
        <p data-testid=format!("{testid}-kosong") role="status" class=tone.message()>
            "Tidak ada " {noun} " yang cocok dengan “" {move || query.get().trim().to_string()}
            "”. "
            <button type="button" class=tone.link() on:click=move |_| search.clear()>
                "Hapus pencarian"
            </button>
        </p>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bahan(nama: &str, nip: &str, jabatan: Option<&str>, pangkat: Option<&str>) -> String {
        search_haystack([Some(nama), Some(nip), jabatan, pangkat])
    }

    fn cocok(bahan: &str, kueri: &str) -> bool {
        matches_all(bahan, &search_terms(kueri))
    }

    #[test]
    fn an_empty_or_blank_query_matches_everything() {
        let b = bahan("Budi Santoso", "199203142014031001", None, None);
        assert!(search_terms("").is_empty());
        assert!(search_terms("   \t ").is_empty());
        assert!(cocok(&b, ""));
        assert!(cocok(&b, "   "));
    }

    #[test]
    fn matching_ignores_case_and_finds_part_of_a_name_or_a_nip() {
        let b = bahan("Budi Santoso", "199203142014031001", None, None);
        assert!(cocok(&b, "BUDI"));
        assert!(cocok(&b, "santo"));
        assert!(cocok(&b, "0314"), "sebagian NIP");
        assert!(cocok(&b, "199203142014031001"), "NIP utuh");
        assert!(!cocok(&b, "ahmad"));
    }

    #[test]
    fn every_word_must_be_present_in_any_order() {
        let b = bahan(
            "Santoso Budi",
            "199203142014031001",
            Some("Jaksa Madya"),
            None,
        );
        assert!(cocok(&b, "budi santoso"), "urutan kata tak penting");
        assert!(cocok(&b, "budi jaksa"), "kata dari kolom yang berbeda");
        assert!(
            !cocok(&b, "budi ahmad"),
            "satu kata yang tak ada menggugurkan baris"
        );
    }

    #[test]
    fn a_nip_typed_with_spaces_still_matches() {
        let b = bahan("Budi", "199203142014031001", None, None);
        assert!(cocok(&b, "19920314 201403 1 001"));
        assert!(
            !cocok(&b, "19920314 201403 1 009"),
            "satu kelompok yang tak ada menggugurkan baris"
        );
        // Kata sependek satu angka ada di mana-mana: saringan yang lemah, bukan salah.
        assert!(cocok(&b, "2"));
    }

    #[test]
    fn job_title_and_rank_are_searched_and_missing_ones_are_skipped() {
        let b = bahan("Budi", "1", Some("Kepala Seksi"), Some("Penata Muda"));
        assert!(cocok(&b, "kepala seksi"));
        assert!(cocok(&b, "penata muda"));
        let tanpa = bahan("Budi", "1", None, None);
        assert!(!cocok(&tanpa, "kepala"));
        assert_eq!(tanpa, "budi 1", "kolom kosong tak meninggalkan spasi ganda");
    }

    #[test]
    fn text_is_trimmed_and_lowercased_with_unicode() {
        assert_eq!(
            search_haystack([Some("  ÉLAN "), None, Some(""), Some("X")]),
            "élan x"
        );
        assert_eq!(search_terms("ÉLAN  Ünal"), ["élan", "ünal"]);
    }
}
