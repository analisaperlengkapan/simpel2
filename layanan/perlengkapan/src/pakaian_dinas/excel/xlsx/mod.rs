//! Berkas Excel untuk pengisian ukuran satu satker: unduh daftar pegawai, isi di luar aplikasi,
//! unggah kembali.
//!
//! Dua arah, dengan bentuk yang sama:
//!
//! * [`buat_template`] menulis lembar `Ukuran`: satu baris per pegawai yang masih diikutkan, kolom
//!   tetap (NIP, Nama, Jenis Kelamin, Berhijab) lalu satu kolom per jenis pakaian kampanye, berisi
//!   ukuran yang sudah tersimpan. Kolom berpilihan diberi daftar pilihan Excel, dan lembar
//!   `Petunjuk` menjelaskan aturannya.
//! * [`baca_lembar`] membaca lembar itu kembali menjadi baris-baris sel teks. Tak ada pustaka
//!   pembaca Excel di workspace (dan pustaka yang lazim menarik `zip` lama yang rentan, lihat
//!   catatan di `Cargo.toml` akar), jadi berkas `.xlsx` dibaca langsung: ia hanya zip berisi XML.
//!   Pembacanya sengaja sempit — hanya yang diperlukan, dengan batas ukuran di tiap langkah,
//!   karena berkasnya datang dari pengguna.
//!
//! Aturan nilai (ukuran sah, kolom yang berlaku bagi gender) TIDAK ada di sini; itu `impor_ukuran`.

use std::collections::HashMap;

use crate::pakaian_dinas::models::PengajuanPakaianItem;

/// Nama lembar isian. Pembaca mencarinya dengan nama ini, lalu jatuh ke lembar pertama.
pub const NAMA_LEMBAR: &str = "Ukuran";
pub const KOLOM_NIP: &str = "NIP";
pub const KOLOM_NAMA: &str = "Nama";
pub const KOLOM_JENIS_KELAMIN: &str = "Jenis Kelamin";
pub const KOLOM_HIJAB: &str = "Berhijab (Y/T)";
/// Jumlah kolom tetap sebelum kolom-kolom pakaian.
pub const JUMLAH_KOLOM_TETAP: usize = 4;

/// Batas pembacaan. Berkas datang dari pengguna: tanpa batas, sebuah zip kecil bisa mengembang
/// jadi gigabita XML ("zip bomb") dan menghabiskan memori pod.
const MAKS_BYTE_ENTRI: u64 = 32 * 1024 * 1024;
pub const MAKS_BARIS: usize = 5_000;
pub const MAKS_KOLOM: usize = 80;

/// Satu baris lembar: nomor baris di Excel (dari 1) dan sel-selnya sebagai teks, kolom A di
/// indeks 0. Sel kosong adalah string kosong, jadi indeks selalu sama dengan kolomnya.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarisLembar {
    pub nomor: u32,
    pub sel: Vec<String>,
}

// ─────────────────────────── judul kolom ───────────────────────────

/// Judul kolom sebuah jenis pakaian: nama subspesifikasi bila ada, selain itu nama spesifikasi
/// (sama dengan yang tampil di tabel pengisian).
pub fn judul_pakaian(item: &PengajuanPakaianItem) -> String {
    match item.subspesifikasi_nama.as_deref() {
        Some(n) if !n.trim().is_empty() => n.trim().to_string(),
        _ => item.spesifikasi_nama.trim().to_string(),
    }
}

/// Berlaku untuk pegawai berjenis kelamin `jk`? Kolom tanpa gender, atau `SEMUA`, berlaku untuk
/// semua orang. Aturan yang sama dengan layar pengisian.
pub fn berlaku_untuk(item: &PengajuanPakaianItem, jk: &str) -> bool {
    match item.subspesifikasi_gender.as_deref() {
        None | Some("") | Some("SEMUA") => true,
        Some(g) => g.eq_ignore_ascii_case(jk),
    }
}

/// Judul tiap kolom, DIJAMIN berbeda satu sama lain: dua jenis pakaian bisa berjudul sama
/// (mis. "Sepatu" pada PDH dan PDL), dan berkas yang dua kolomnya bernama sama tak bisa dibaca
/// balik tanpa menebak. Yang kedua dan seterusnya diberi nama jenis pakaiannya, lalu nomor.
pub fn judul_kolom_unik(pakaian: &[PengajuanPakaianItem]) -> Vec<String> {
    let dasar: Vec<String> = pakaian.iter().map(judul_pakaian).collect();
    let mut dipakai: HashMap<String, usize> = HashMap::new();
    let mut hasil = Vec::with_capacity(dasar.len());
    for (i, judul) in dasar.iter().enumerate() {
        let kunci = judul.to_lowercase();
        let sudah = dasar[..i].iter().any(|d| d.to_lowercase() == kunci);
        let mut calon = if sudah {
            format!("{judul} ({})", pakaian[i].jenis_pakaian_nama.trim())
        } else {
            judul.clone()
        };
        // Masih kembar (jenis pakaian yang sama juga)? Nomori.
        let n = dipakai.entry(calon.to_lowercase()).or_insert(0);
        *n += 1;
        if *n > 1 {
            calon = format!("{calon} #{n}");
        }
        hasil.push(calon);
    }
    hasil
}

/// Huruf kolom Excel untuk indeks 0-based (0 → A, 25 → Z, 26 → AA).
pub fn col_huruf(mut idx: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (idx % 26) as u8) as char);
        if idx < 26 {
            break;
        }
        idx = idx / 26 - 1;
    }
    s
}

/// Indeks kolom 0-based dari rujukan sel seperti `C12` atau `AB3`; `None` bila bukan rujukan.
fn indeks_kolom(rujukan: &str) -> Option<usize> {
    let huruf: String = rujukan
        .chars()
        .take_while(char::is_ascii_alphabetic)
        .collect();
    if huruf.is_empty() {
        return None;
    }
    let mut n = 0usize;
    for c in huruf.chars() {
        n = n
            .checked_mul(26)?
            .checked_add((c.to_ascii_uppercase() as u8 - b'A') as usize + 1)?;
    }
    Some(n - 1)
}

// ─────────────────────────── penulis dan pembaca ───────────────────────────

mod pembaca;
mod penulis;

pub use pembaca::baca_lembar;
pub use penulis::buat_template;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pakaian_dinas::models::{
        PengajuanPakaianItem, RosterPegawai, RosterPengisian, UkuranGrup, UkuranPegawaiItem,
    };
    use rust_xlsxwriter::Workbook;
    use uuid::Uuid;

    fn item(
        jenis: &str,
        spek: &str,
        sub: Option<&str>,
        gender: Option<&str>,
    ) -> PengajuanPakaianItem {
        PengajuanPakaianItem {
            id: Uuid::new_v4(),
            jenis_pakaian_nama: jenis.to_string(),
            spesifikasi_id: Uuid::new_v4(),
            spesifikasi_nama: spek.to_string(),
            spesifikasi_ukuran_group: "BAJU".to_string(),
            subspesifikasi_id: None,
            subspesifikasi_nama: sub.map(str::to_string),
            subspesifikasi_gender: gender.map(str::to_string),
            gambar_versi: None,
        }
    }

    #[test]
    fn column_letters_round_trip() {
        for (i, s) in [
            (0, "A"),
            (25, "Z"),
            (26, "AA"),
            (27, "AB"),
            (51, "AZ"),
            (52, "BA"),
            (701, "ZZ"),
            (702, "AAA"),
        ] {
            assert_eq!(col_huruf(i), s);
            assert_eq!(indeks_kolom(&format!("{s}7")), Some(i), "{s}");
        }
        assert_eq!(indeks_kolom("7"), None);
        assert_eq!(indeks_kolom(""), None);
    }

    #[test]
    fn titles_are_unique_even_when_two_garments_share_a_name() {
        let p = vec![
            item("PDH", "Sepatu", None, None),
            item("PDL", "Sepatu", None, None),
            item("PDL", "Sepatu", None, None),
            item("PDH", "Baju", Some("Baju Muslimah"), Some("P")),
        ];
        let t = judul_kolom_unik(&p);
        assert_eq!(t[0], "Sepatu");
        assert_eq!(t[1], "Sepatu (PDL)");
        assert_eq!(t[2], "Sepatu (PDL) #2");
        assert_eq!(t[3], "Baju Muslimah");
        let mut unik: Vec<String> = t.iter().map(|s| s.to_lowercase()).collect();
        unik.sort();
        unik.dedup();
        assert_eq!(unik.len(), t.len(), "{t:?}");
    }

    #[test]
    fn a_gendered_column_applies_to_that_gender_only() {
        let khusus_p = item("PDH", "Baju", Some("Muslimah"), Some("P"));
        assert!(berlaku_untuk(&khusus_p, "P"));
        assert!(!berlaku_untuk(&khusus_p, "L"));
        assert!(berlaku_untuk(
            &item("PDH", "Celana", None, Some("SEMUA")),
            "L"
        ));
        assert!(berlaku_untuk(&item("PDH", "Celana", None, None), "P"));
    }

    /// Berkas dibuat dengan penulis yang sama dengan yang dipakai pengunduhan, lalu dibaca balik:
    /// membuktikan pembaca memahami berkas yang benar-benar dihasilkan (shared strings, sel
    /// kosong, angka), tanpa berkas contoh yang ditulis tangan.
    #[test]
    fn what_the_writer_produces_the_reader_reads_back() {
        let mut buku = Workbook::new();
        let ws = buku.add_worksheet();
        ws.set_name(NAMA_LEMBAR).unwrap();
        ws.write_string(0, 0, KOLOM_NIP).unwrap();
        ws.write_string(0, 1, "Baju & Celana <PDH>").unwrap();
        ws.write_string(0, 3, "Sepatu").unwrap();
        ws.write_string(1, 0, "199203142014031001").unwrap();
        ws.write_string(1, 1, "L").unwrap();
        ws.write_number(1, 3, 42.0).unwrap();
        // baris 3 dikosongkan seluruhnya; baris 4 berisi sel di kolom jauh
        ws.write_string(3, 0, "198001010000000002").unwrap();
        ws.write_string(3, 2, "XL").unwrap();
        let bytes = buku.save_to_buffer().unwrap();

        let baris = baca_lembar(&bytes).expect("dapat dibaca");
        assert_eq!(baris.len(), 3, "baris kosong dilewati: {baris:?}");
        assert_eq!(baris[0].nomor, 1);
        assert_eq!(baris[0].sel, ["NIP", "Baju & Celana <PDH>", "", "Sepatu"]);
        assert_eq!(baris[1].nomor, 2);
        assert_eq!(
            baris[1].sel,
            ["199203142014031001", "L", "", "42"],
            "NIP tetap teks utuh, angka tetap angka"
        );
        assert_eq!(baris[2].nomor, 4, "nomor baris asli dipertahankan");
        assert_eq!(baris[2].sel, ["198001010000000002", "", "XL"]);
    }

    #[test]
    fn the_sheet_named_ukuran_is_read_even_when_it_is_not_the_first() {
        let mut buku = Workbook::new();
        let a = buku.add_worksheet();
        a.set_name("Catatan").unwrap();
        a.write_string(0, 0, "bukan ini").unwrap();
        let b = buku.add_worksheet();
        b.set_name("Ukuran").unwrap();
        b.write_string(0, 0, "NIP").unwrap();
        let bytes = buku.save_to_buffer().unwrap();
        let baris = baca_lembar(&bytes).unwrap();
        assert_eq!(baris[0].sel, ["NIP"]);
    }

    #[test]
    fn anything_that_is_not_an_xlsx_is_refused_with_a_sentence() {
        for bad in [&b""[..], b"NIP,Nama\n1,2", b"PK\x03\x04 bukan zip utuh"] {
            let e = baca_lembar(bad).unwrap_err();
            assert!(e.contains("bukan Excel"), "{e}");
        }
    }

    #[test]
    fn a_template_round_trips_through_the_reader() {
        let p1 = item("PDH", "Baju", None, None);
        let p2 = item("PDH", "Baju Muslimah", None, Some("P"));
        let mk = |nip: &str, nama: &str, jk: &str, ukuran: Vec<UkuranPegawaiItem>| RosterPegawai {
            nip: nip.to_string(),
            nama: nama.to_string(),
            jabatan: None,
            pangkat: None,
            gol_kd: None,
            eselon: None,
            jenis_kelamin: jk.to_string(),
            jenis: None,
            foto: None,
            with_hijab: jk == "P",
            ukuran,
            saran: Vec::new(),
            sudah_diisi: false,
            dikeluarkan: false,
        };
        let mut keluar = mk("3", "Dikeluarkan", "L", Vec::new());
        keluar.dikeluarkan = true;
        let roster = RosterPengisian {
            pengajuan_satker_id: Uuid::new_v4(),
            pengajuan_nama: "Pengajuan PDH".to_string(),
            satker_kode: "0200010".to_string(),
            satker_nama: Some("KEJARI X".to_string()),
            aktivitas_id: 1000,
            dapat_diubah: true,
            roster_snapshot_at: None,
            pakaian: vec![p1.clone(), p2.clone()],
            pegawai: vec![
                mk(
                    "199203142014031001",
                    "Budi",
                    "L",
                    vec![UkuranPegawaiItem {
                        pakaian_id: p1.id,
                        ukuran: "L".to_string(),
                    }],
                ),
                mk("199203142014031002", "Sari", "P", Vec::new()),
                keluar,
            ],
        };
        let grup: UkuranGrup = serde_json::from_value(serde_json::json!({
            "kode": "BAJU", "nama": "Baju", "tipe": "PILIHAN", "urutan": 1, "is_active": true
        }))
        .unwrap();
        let aturan = HashMap::from([(
            "BAJU".to_string(),
            (
                grup,
                vec!["S".to_string(), "M".to_string(), "L".to_string()],
            ),
        )]);
        let bytes = buat_template(&roster, &aturan).expect("templat dibuat");
        let baris = baca_lembar(&bytes).expect("templat dapat dibaca");
        assert_eq!(
            baris.len(),
            3,
            "judul + dua pegawai (yang dikeluarkan tak ikut): {baris:?}"
        );
        assert_eq!(
            baris[0].sel,
            [
                "NIP",
                "Nama",
                "Jenis Kelamin",
                "Berhijab (Y/T)",
                "Baju",
                "Baju Muslimah"
            ]
        );
        assert_eq!(baris[1].sel[0], "199203142014031001", "NIP 18 digit utuh");
        assert_eq!(baris[1].sel[4], "L", "ukuran tersimpan ikut");
        // Sel kosong di ujung baris tidak ditulis, jadi barisnya bisa lebih pendek: kosong = "".
        let sel = |b: usize, k: usize| baris[b].sel.get(k).map(String::as_str).unwrap_or("");
        assert_eq!(
            sel(1, 5),
            "-",
            "kolom khusus perempuan tak berlaku bagi laki-laki"
        );
        assert_eq!(
            sel(2, 3),
            "Y",
            "perempuan: pilihan hijab yang tersimpan tertulis"
        );
        assert_eq!(sel(1, 3), "", "laki-laki: tak ada pilihan hijab");
        assert_eq!(sel(2, 5), "", "belum diisi = kosong");
    }
}
