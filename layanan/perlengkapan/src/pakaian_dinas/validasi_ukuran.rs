//! Aturan nilai ukuran per grup (V019).
//!
//! Sebuah grup adalah `PILIHAN` (nilainya harus salah satu dari daftar `ms_ukuran` grup
//! itu) atau `TEKS` (isian bebas, mis. nama dada). Aturan ini dipakai di SATU tempat oleh
//! semua jalur yang menyimpan ukuran (pengisian kampanye, profil pegawai, impor), supaya
//! jalur-jalur itu tidak bisa menyimpang: sebelum ini daftar ukuran hanya dijaga oleh
//! pilihan di layar, sehingga permintaan langsung ke API menyimpan nilai apa pun.

use super::models::UkuranGrup;

/// Panjang maksimum isian teks bebas.
pub const MAKS_TEKS: usize = 100;

/// Periksa dan kanonkan satu nilai ukuran terhadap aturan grupnya.
///
/// `daftar` = ukuran yang sah untuk grup `PILIHAN` (diabaikan untuk `TEKS`). Hasilnya nilai
/// yang akan disimpan: untuk `PILIHAN` penulisan dari daftar (jadi `xl` tersimpan `XL`),
/// untuk `TEKS` nilai yang sudah dirapikan spasinya.
pub fn validasi_ukuran(
    grup: &UkuranGrup,
    daftar: &[String],
    nilai: &str,
) -> Result<String, String> {
    let nilai = nilai.trim();
    if nilai.is_empty() {
        return Err("ukuran kosong".to_string());
    }
    if grup.is_teks() {
        if nilai.chars().count() > MAKS_TEKS {
            return Err(format!(
                "isian \"{}\" melebihi {MAKS_TEKS} karakter",
                grup.nama
            ));
        }
        return Ok(nilai.to_string());
    }
    daftar
        .iter()
        .find(|u| u.eq_ignore_ascii_case(nilai))
        // Excel menyimpan `39` yang diketik sebagai ANGKA, dan `42,5` sebagai 42.5: sama nilainya
        // dengan entri daftar, walau penulisannya lain. Hanya bila nilai itu menunjuk SATU entri:
        // bila dua entri sama nilainya (`42,5` dan `42.50`), memilih yang pertama diam-diam
        // menukar pilihan seseorang; label yang persis sama sudah menang di atas.
        .or_else(|| {
            let angka = angka_ukuran(nilai)?;
            let mut cocok = daftar
                .iter()
                .filter(|u| angka_ukuran(u).as_deref() == Some(angka.as_str()));
            let satu = cocok.next()?;
            cocok.next().is_none().then_some(satu)
        })
        .cloned()
        .ok_or_else(|| format!("ukuran \"{nilai}\" tidak ada di daftar grup {}", grup.kode))
}

/// Bentuk pembanding sebuah ukuran yang berupa angka desimal sederhana: hanya angka dan paling banyak
/// satu pemisah desimal (`.` atau `,`), tanpa tanda, eksponen, atau nol di depan (`007` adalah teks),
/// dengan nol di belakang pecahan dibuang (`39,0` menjadi `39`). `None` bila bukan angka seperti itu.
/// Sengaja sempit: `1e1`, `inf`, `NaN`, `0x27`, dan angka Arab bukan ukuran.
pub fn angka_ukuran(teks: &str) -> Option<String> {
    let t = teks.trim();
    let (bulat, pecahan) = match t.split_once(['.', ',']) {
        Some((b, p)) => (b, Some(p)),
        None => (t, None),
    };
    let angka = |s: &str, maks: usize| {
        !s.is_empty() && s.len() <= maks && s.bytes().all(|c| c.is_ascii_digit())
    };
    if !angka(bulat, 9) || (bulat.len() > 1 && bulat.starts_with('0')) {
        return None;
    }
    match pecahan {
        None => Some(bulat.to_string()),
        Some(p) if angka(p, 6) => {
            let p = p.trim_end_matches('0');
            Some(if p.is_empty() {
                bulat.to_string()
            } else {
                format!("{bulat}.{p}")
            })
        }
        Some(_) => None,
    }
}

/// Normalkan kode grup: HURUF BESAR, spasi menjadi `_`, hanya huruf, angka, dan `_`.
pub fn normalisasi_kode_grup(kode: &str) -> Result<String, String> {
    let k = kode.trim().to_uppercase().replace([' ', '-'], "_");
    if k.is_empty() {
        return Err("Kode grup harus diisi".to_string());
    }
    if !k
        .chars()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    {
        return Err("Kode grup hanya boleh huruf, angka, dan garis bawah".to_string());
    }
    Ok(k)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grup(tipe: &str) -> UkuranGrup {
        UkuranGrup {
            kode: "BAJU".into(),
            nama: "Baju".into(),
            tipe: tipe.into(),
            urutan: 1,
            is_active: true,
            deskripsi: None,
        }
    }

    fn daftar() -> Vec<String> {
        ["S", "M", "L", "XL", "2XL"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    #[test]
    fn a_choice_must_be_on_the_groups_list() {
        assert_eq!(
            validasi_ukuran(&grup("PILIHAN"), &daftar(), "L"),
            Ok("L".into())
        );
        assert!(validasi_ukuran(&grup("PILIHAN"), &daftar(), "XXXL").is_err());
        assert!(validasi_ukuran(&grup("PILIHAN"), &daftar(), "").is_err());
    }

    #[test]
    fn the_stored_spelling_is_the_lists_not_the_callers() {
        assert_eq!(
            validasi_ukuran(&grup("PILIHAN"), &daftar(), "  xl "),
            Ok("XL".into())
        );
        assert_eq!(
            validasi_ukuran(&grup("PILIHAN"), &daftar(), "2xl"),
            Ok("2XL".into())
        );
    }

    #[test]
    fn free_text_is_trimmed_and_bounded_but_not_matched_against_a_list() {
        assert_eq!(
            validasi_ukuran(&grup("TEKS"), &[], "  E. SILALAHI "),
            Ok("E. SILALAHI".into())
        );
        let panjang = "A".repeat(MAKS_TEKS + 1);
        assert!(validasi_ukuran(&grup("TEKS"), &[], &panjang).is_err());
        assert!(validasi_ukuran(&grup("TEKS"), &[], "   ").is_err());
    }

    #[test]
    fn a_group_code_is_normalised_or_refused() {
        assert_eq!(normalisasi_kode_grup(" nama dada "), Ok("NAMA_DADA".into()));
        assert_eq!(normalisasi_kode_grup("sepatu-pdl"), Ok("SEPATU_PDL".into()));
        assert!(normalisasi_kode_grup("").is_err());
        assert!(normalisasi_kode_grup("topi;DROP").is_err());
    }

    fn daftar_sepatu() -> Vec<String> {
        ["38", "39", "40", "42.5"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    /// Excel menyimpan angka yang diketik sebagai angka (`39`, `42.5`), bukan teks. Nilai yang sama
    /// dengan satu entri daftar harus dikenali, dan yang tersimpan adalah penulisan daftar.
    #[test]
    fn a_number_typed_in_excel_matches_the_list_entry_it_equals() {
        let g = grup("PILIHAN");
        let d = daftar_sepatu();
        assert_eq!(validasi_ukuran(&g, &d, "39").unwrap(), "39");
        assert_eq!(validasi_ukuran(&g, &d, "39.0").unwrap(), "39");
        assert_eq!(validasi_ukuran(&g, &d, "39,0").unwrap(), "39");
        assert_eq!(validasi_ukuran(&g, &d, "42,5").unwrap(), "42.5");
        // Daftar yang ditulis dengan koma desimal, angka yang diketik dengan titik.
        let koma = vec!["42,5".to_string()];
        assert_eq!(validasi_ukuran(&g, &koma, "42.5").unwrap(), "42,5");
    }

    #[test]
    fn numeric_tolerance_lets_nothing_else_in() {
        let g = grup("PILIHAN");
        let d = daftar_sepatu();
        for salah in [
            "1e1", "inf", "NaN", "039", "+39", "39 40", "3 9", "39.5", "0x27", "-39", "39.", ".5",
            "39,5,1",
        ] {
            assert!(
                validasi_ukuran(&g, &d, salah).is_err(),
                "{salah:?} diterima"
            );
        }
        // Penulisan dengan angka nol di depan adalah teks, bukan angka: hanya cocok persis.
        let nol = vec!["007".to_string()];
        assert_eq!(validasi_ukuran(&g, &nol, "007").unwrap(), "007");
        assert!(validasi_ukuran(&g, &nol, "7").is_err());
        // Daftar huruf tak berubah: tak peka huruf besar/kecil, tetap penulisan daftar.
        assert_eq!(validasi_ukuran(&g, &daftar(), "xl").unwrap(), "XL");
    }

    #[test]
    fn only_plain_decimal_numbers_get_a_comparison_form() {
        let ok = |t: &str, k: &str| assert_eq!(angka_ukuran(t).as_deref(), Some(k), "{t:?}");
        ok("39", "39");
        ok(" 39 ", "39");
        ok("39,0", "39");
        ok("39.00", "39");
        ok("42,50", "42.5");
        ok("0", "0");
        ok("0,5", "0.5");
        for bukan in [
            "", " ", "007", "00", "+1", "-1", "1e1", "inf", "NaN", "39.", ".5", "1.2.3", "XL",
            "38/39", "1 2",
        ] {
            assert_eq!(angka_ukuran(bukan), None, "{bukan:?}");
        }
        // Panjang seperti NIP bukan ukuran: tak boleh dipaksa jadi angka (presisi f64 hanya 15 digit).
        assert_eq!(angka_ukuran("199203142014031001"), None);
        assert_eq!(angka_ukuran("1,1234567"), None);
    }

    /// Bila dua entri daftar sama nilainya (`42,5` dan `42.50`), angka yang diketik tak menunjuk satu
    /// pilihan: tak boleh diam-diam memilih yang pertama. Label yang persis sama tetap menang.
    #[test]
    fn a_number_that_fits_two_list_entries_is_refused_unless_a_label_matches_exactly() {
        let g = grup("PILIHAN");
        let kembar = vec!["42,5".to_string(), "42.50".to_string(), "40".to_string()];
        assert!(
            validasi_ukuran(&g, &kembar, "42.5").is_err(),
            "ambigu diterima"
        );
        assert!(
            validasi_ukuran(&g, &kembar, "42,50").is_err(),
            "ambigu diterima"
        );
        assert_eq!(validasi_ukuran(&g, &kembar, "42,5").unwrap(), "42,5");
        assert_eq!(validasi_ukuran(&g, &kembar, "42.50").unwrap(), "42.50");
        assert_eq!(validasi_ukuran(&g, &kembar, "40.0").unwrap(), "40");
    }
}
