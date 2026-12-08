//! Baris tabel baca-saja: bahan cari dan sel yang tampil, dalam satu bentuk.
//!
//! Tabel yang barisnya hanya dibaca (tanpa isian, tanpa status simpan) tidak perlu menyusun ekspor sendiri.
//! Pemakai membangun satu [`BarisTabel`] per baris, lalu **bahan cari yang sama** dipakai tiga kali:
//! menyembunyikan baris di layar (`TableSearch::row_matches`), menghitung "n cocok", dan menyaring ekspor
//! ([`tabel_tersaring`]). Dengan begitu isi berkas tak bisa menyimpang dari yang tampak di layar: baris yang
//! disembunyikan kotak cari pasti tak ikut berkas, dan sebaliknya. Penyimpangan semacam itu pernah terjadi
//! sekali (kata status ikut dicari di layar tetapi tak ikut berkas) dan ditangkap review, bukan tes.
//!
//! Tabel yang barisnya punya keadaan (suntingan yang belum tersimpan) tetap menyusun [`TabelEkspor`] sendiri
//! pada saat tombol ditekan, supaya berkas memuat nilai yang sedang terpampang; lihat konsumen pertama,
//! `pakaian_dinas_pengisian.rs`.

use super::ekspor::TabelEkspor;
use super::search::{matches_all, search_terms};

/// Satu baris tabel baca-saja.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BarisTabel {
    /// Teks yang dicari kotak cari untuk baris ini (huruf kecil, lihat `search_haystack`). Isi hanya
    /// kolom yang masuk akal dicari: angka pendek ("2") cocok di mana-mana dan membuat saringan lemah.
    pub bahan: String,
    /// Sel seperti tampil di layar, sebagai teks, urutan sama dengan kolom ekspor.
    pub sel: Vec<String>,
}

impl BarisTabel {
    pub fn new<S: Into<String>>(
        bahan: impl Into<String>,
        sel: impl IntoIterator<Item = S>,
    ) -> Self {
        Self {
            bahan: bahan.into(),
            sel: sel.into_iter().map(Into::into).collect(),
        }
    }
}

/// Berapa baris yang lolos kueri ini. Kueri kosong meloloskan semuanya.
pub fn jumlah_cocok(baris: &[BarisTabel], kueri: &str) -> usize {
    let kata = search_terms(kueri);
    baris
        .iter()
        .filter(|b| matches_all(&b.bahan, &kata))
        .count()
}

/// Tabel ekspor berisi baris yang lolos `kueri`, dengan urutan layar. Semua baris, bukan hanya yang
/// kebetulan terbuka di layar: ringkasan "tampilkan semua" dan potongan awal adalah bantuan tampilan,
/// bukan saringan.
pub fn tabel_tersaring<S: Into<String>>(
    judul: &str,
    kolom: impl IntoIterator<Item = S>,
    baris: &[BarisTabel],
    kueri: &str,
) -> TabelEkspor {
    let kata = search_terms(kueri);
    let mut tabel = TabelEkspor::new(judul, kolom);
    for b in baris.iter().filter(|b| matches_all(&b.bahan, &kata)) {
        tabel.tambah(b.sel.iter().cloned());
    }
    tabel
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::data_table::search_haystack;

    fn wilayah() -> Vec<BarisTabel> {
        vec![
            BarisTabel::new(
                search_haystack([Some("Kejati Jawa Barat")]),
                ["Kejati Jawa Barat", "12"],
            ),
            BarisTabel::new(search_haystack([Some("Kejati Bali")]), ["Kejati Bali", "7"]),
            BarisTabel::new(
                search_haystack([Some("Kejati Jawa Timur")]),
                ["Kejati Jawa Timur", "9"],
            ),
        ]
    }

    fn nama(t: &TabelEkspor) -> Vec<&str> {
        t.baris.iter().map(|b| b[0].as_str()).collect()
    }

    #[test]
    fn an_empty_query_exports_every_row_in_screen_order() {
        let t = tabel_tersaring("Progres", ["Wilayah", "Satker"], &wilayah(), "");
        assert_eq!(
            nama(&t),
            ["Kejati Jawa Barat", "Kejati Bali", "Kejati Jawa Timur"]
        );
        assert_eq!(t.kolom, ["Wilayah", "Satker"]);
        assert_eq!(t.judul, "Progres");
    }

    #[test]
    fn a_query_keeps_only_the_rows_the_search_box_leaves_visible() {
        let t = tabel_tersaring("x", ["Wilayah", "Satker"], &wilayah(), "jawa");
        assert_eq!(nama(&t), ["Kejati Jawa Barat", "Kejati Jawa Timur"]);
        let satu = tabel_tersaring("x", ["Wilayah", "Satker"], &wilayah(), "JAWA timur");
        assert_eq!(
            nama(&satu),
            ["Kejati Jawa Timur"],
            "huruf besar dan banyak kata, seperti kotak cari"
        );
    }

    #[test]
    fn the_count_and_the_file_agree_for_every_query() {
        let baris = wilayah();
        for kueri in [
            "",
            "  ",
            "jawa",
            "bali",
            "zzz",
            "kejati",
            "jawa barat timur",
        ] {
            assert_eq!(
                jumlah_cocok(&baris, kueri),
                tabel_tersaring("x", ["a", "b"], &baris, kueri).baris.len(),
                "kueri {kueri:?}: yang dihitung kotak cari harus yang masuk berkas"
            );
        }
    }

    #[test]
    fn only_the_search_text_is_searched_not_the_other_cells() {
        // Angka ada di sel tetapi bukan di bahan cari: mencari "12" tak boleh menemukan Jawa Barat.
        let t = tabel_tersaring("x", ["a", "b"], &wilayah(), "12");
        assert!(t.baris.is_empty());
    }

    #[test]
    fn a_query_with_no_match_gives_an_empty_table_that_still_has_its_header() {
        let t = tabel_tersaring("x", ["Wilayah", "Satker"], &wilayah(), "zzz");
        assert!(t.baris.is_empty());
        assert_eq!(t.kolom, ["Wilayah", "Satker"]);
    }

    #[test]
    fn a_row_shorter_than_the_header_is_padded_not_dropped() {
        let baris = vec![BarisTabel::new("a", ["satu"])];
        let t = tabel_tersaring("x", ["A", "B", "C"], &baris, "");
        assert_eq!(
            t.baris,
            [vec!["satu".to_string(), String::new(), String::new()]]
        );
    }

    #[test]
    fn a_long_table_is_exported_whole_not_cut_at_what_fits_on_a_screen() {
        let banyak: Vec<BarisTabel> = (1..=40)
            .map(|i| BarisTabel::new(format!("kejati nomor {i}"), [format!("Kejati Nomor {i}")]))
            .collect();
        assert_eq!(tabel_tersaring("x", ["a"], &banyak, "").baris.len(), 40);
        assert_eq!(jumlah_cocok(&banyak, ""), 40);
        let satu = tabel_tersaring("x", ["a"], &banyak, "nomor 40");
        assert_eq!(satu.baris, [vec!["Kejati Nomor 40".to_string()]]);
    }
}
