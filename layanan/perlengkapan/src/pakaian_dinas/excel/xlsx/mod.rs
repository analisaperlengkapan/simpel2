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

use crate::pakaian_dinas::models::PengajuanPakaianItem;

/// Nama lembar isian. Pembaca mencarinya dengan nama ini, lalu jatuh ke lembar pertama.
pub const NAMA_LEMBAR: &str = "Ukuran";
pub const KOLOM_NIP: &str = "NIP";
pub const KOLOM_NAMA: &str = "Nama";
pub const KOLOM_JENIS_KELAMIN: &str = "Jenis Kelamin";
pub const KOLOM_HIJAB: &str = "Berhijab (Y/T)";
/// Jumlah kolom tetap sebelum kolom-kolom pakaian.
pub const JUMLAH_KOLOM_TETAP: usize = 4;
/// Judul lain yang dikenali pembaca sebagai kolom hijab (selain [`KOLOM_HIJAB`]). Hanya judul
/// yang PERSIS sama, bukan awalan: pakaian bernama "Berhijab Lengkap" adalah kolom pakaian.
pub const ALIAS_HIJAB: [&str; 2] = ["Berhijab", "Hijab"];
/// Semua judul yang dimiliki kolom tetap: judul kolom pakaian tak boleh sama dengan salah satunya
/// (tanpa membedakan huruf besar/kecil), karena pembaca akan membacanya sebagai kolom tetap.
pub const JUDUL_TETAP: [&str; 6] = [
    KOLOM_NIP,
    KOLOM_NAMA,
    KOLOM_JENIS_KELAMIN,
    KOLOM_HIJAB,
    ALIAS_HIJAB[0],
    ALIAS_HIJAB[1],
];

/// Lembar tersembunyi berisi penanda: berkas unduhan ini untuk baris pengajuan-satker yang mana.
pub const NAMA_LEMBAR_PENANDA: &str = "Meta";

/// Penanda yang ditulis templat di [`NAMA_LEMBAR_PENANDA`]. Yang dipercaya hanya ID baris
/// pengajuan-satker (satu per kampanye dan satker); nama kampanye dan kode satker ada supaya pesan
/// penolakan dapat menyebut berkas itu milik siapa.
///
/// Kebijakan: berkas TANPA penanda tidak didukung. Dua kampanye untuk satu satker bisa memuat
/// pegawai dan judul kolom yang sama persis; tanpa penanda, berkas kampanye pertama yang diunggah
/// di halaman kampanye kedua akan menimpa ukuran di kampanye yang salah tanpa ada yang tahu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Penanda {
    pub pengajuan_satker_id: uuid::Uuid,
    pub satker_kode: String,
    pub pengajuan_nama: String,
}

/// Batas pembacaan. Berkas datang dari pengguna: tanpa batas, sebuah zip kecil bisa mengembang
/// jadi gigabita XML ("zip bomb") dan menghabiskan memori pod.
const MAKS_BYTE_ENTRI: u64 = 32 * 1024 * 1024;
pub const MAKS_BARIS: usize = 20_000;
pub const MAKS_KOLOM: usize = 80;
/// Teks terpanjang yang boleh dimuat SATU sel (byte). Isi sel yang sah: NIP 18 digit, ukuran,
/// satu nama dada (paling banyak 100 karakter). Sel yang lebih panjang bukan isian.
pub const MAKS_TEKS_SEL: usize = 2_000;
/// Jumlah teks SELURUH sel yang boleh dimuat (byte), setelah string bersama dikembangkan. Batas
/// per entri zip di atas tak menahan ini: satu string bersama sepanjang puluhan KB yang dirujuk
/// ratusan ribu sel dikembangkan menjadi gigabita, dan tiap rujukan menyalin isinya.
pub const MAKS_TOTAL_TEKS: usize = 16 * 1024 * 1024;

/// Satu baris lembar: nomor baris di Excel (dari 1) dan sel-selnya sebagai teks, kolom A di
/// indeks 0. Sel kosong adalah string kosong, jadi indeks selalu sama dengan kolomnya.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarisLembar {
    pub nomor: u32,
    pub sel: Vec<String>,
    /// Indeks kolom sel yang berisi GALAT Excel (`#N/A`, `#REF!`, ...: sel bertipe `e`). Teksnya
    /// tetap ada di `sel` supaya dapat disebut dalam pesan, tetapi ia bukan isian: pemeriksa
    /// menolaknya alih-alih menyimpannya sebagai nama atau ukuran.
    pub galat_sel: Vec<usize>,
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

/// Nama berkas unduhan: nama kampanye (disederhanakan), kode satker, dan delapan karakter pertama
/// ID baris pengajuan-satker. Dua kampanye terbuka untuk satu satker memuat pegawai dan judul kolom
/// yang sama, dan peramban menamai unduhan kedua "(1)": operator tak akan tahu mana milik siapa.
/// Hanya karakter aman (ASCII huruf, angka, `_`, `-`) karena nama ini masuk ke header.
pub fn nama_berkas_templat(
    pengajuan_nama: &str,
    satker_kode: &str,
    pengajuan_satker_id: uuid::Uuid,
) -> String {
    let aman = |s: &str| -> String {
        s.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect::<String>()
            .split('_')
            .filter(|bagian| !bagian.is_empty())
            .collect::<Vec<_>>()
            .join("_")
    };
    let mut kampanye = aman(pengajuan_nama);
    kampanye.truncate(30);
    let kampanye = kampanye.trim_matches('_');
    let kampanye = if kampanye.is_empty() {
        "Pakaian_Dinas"
    } else {
        kampanye
    };
    let satker = aman(satker_kode);
    let id = pengajuan_satker_id.simple().to_string();
    format!("Ukuran_{kampanye}_{satker}_{}.xlsx", &id[..8])
}

/// Judul tiap kolom pakaian, DIJAMIN berbeda satu sama lain DAN berbeda dari judul kolom tetap
/// ([`JUDUL_TETAP`]), tanpa membedakan huruf besar/kecil. Nama pakaian bebas diketik admin: dua jenis
/// pakaian bisa berjudul sama ("Sepatu" pada PDH dan PDL), dan satu pakaian bisa bernama "Nama" atau
/// "Hijab". Berkas yang dua kolomnya bernama sama, atau yang kolom pakaiannya terbaca sebagai kolom
/// tetap, tak bisa dibaca balik.
///
/// Yang bertabrakan diberi nama jenis pakaiannya, lalu nomor, dan yang DICATAT adalah judul akhir
/// yang benar-benar dipakai (bukan calonnya): nomor yang dibangkitkan pun tak boleh sama dengan
/// nama asli pakaian lain. Deterministik menurut urutan `pakaian`, yang sama dengan urutan pada
/// pembaca, jadi judul yang ditulis dan yang dicari sama.
pub fn judul_kolom_unik(pakaian: &[PengajuanPakaianItem]) -> Vec<String> {
    let norm = |s: &str| s.trim().to_lowercase();
    let mut terpakai: std::collections::HashSet<String> =
        JUDUL_TETAP.iter().map(|j| norm(j)).collect();
    pakaian
        .iter()
        .map(|item| {
            let dasar = judul_pakaian(item);
            let jenis = item.jenis_pakaian_nama.trim();
            let mut calon = dasar.clone();
            if terpakai.contains(&norm(&calon)) && !jenis.is_empty() {
                calon = format!("{dasar} ({jenis})");
            }
            let akar = calon.clone();
            let mut n = 1;
            while terpakai.contains(&norm(&calon)) {
                n += 1;
                calon = format!("{akar} #{n}");
            }
            terpakai.insert(norm(&calon));
            calon
        })
        .collect()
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

pub use pembaca::{baca_lembar, baca_penanda};
pub use penulis::buat_template;

/// Pembantu uji: berkas `.xlsx` mentah yang isinya ditulis tangan, untuk bentuk yang tak dihasilkan
/// penulis (string bersama raksasa, sel galat, judul kosong).
#[cfg(test)]
pub(crate) mod uji {
    use std::io::{Cursor, Write};

    /// `data_baris` adalah isi `<sheetData>`; `shared` adalah isi `<sst>` bila ada.
    pub fn xlsx_mentah(shared: Option<&str>, data_baris: &str) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opsi = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let ns = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let mut tulis = |nama: &str, isi: &str| {
            zip.start_file(nama, opsi).unwrap();
            zip.write_all(isi.as_bytes()).unwrap();
        };
        tulis(
            "xl/workbook.xml",
            &format!(
                r#"<workbook xmlns="{ns}" xmlns:r="{rel}"><sheets><sheet name="Ukuran" sheetId="1" r:id="rId1"/></sheets></workbook>"#
            ),
        );
        tulis(
            "xl/_rels/workbook.xml.rels",
            &format!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{rel}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#
            ),
        );
        tulis(
            "xl/worksheets/sheet1.xml",
            &format!(r#"<worksheet xmlns="{ns}"><sheetData>{data_baris}</sheetData></worksheet>"#),
        );
        if let Some(s) = shared {
            tulis(
                "xl/sharedStrings.xml",
                &format!(r#"<sst xmlns="{ns}">{s}</sst>"#),
            );
        }
        zip.finish().unwrap().into_inner()
    }

    /// Sel teks inline `<c r=".." t="inlineStr">`.
    pub fn sel_teks(rujukan: &str, teks: &str) -> String {
        format!(r#"<c r="{rujukan}" t="inlineStr"><is><t>{teks}</t></is></c>"#)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pakaian_dinas::models::{
        PengajuanPakaianItem, RosterPegawai, RosterPengisian, UkuranGrup, UkuranPegawaiItem,
        ada_pilihan_hijab,
    };
    use rust_xlsxwriter::Workbook;
    use std::collections::HashMap;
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
            jenis_ada_pilihan_hijab: true,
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
    fn generated_titles_never_collide_with_the_fixed_headings_or_with_each_other() {
        let p = vec![
            item("PDH", "Nama", None, None),
            item("PDH", "nip", None, None),
            item("PDH", "Jenis Kelamin", None, None),
            item("PDH", "Berhijab (Y/T)", None, None),
            item("PDH", "Berhijab", None, None),
            item("PDH", "Hijab", None, None),
            item("PDH", "Sepatu", None, None),
            item("PDL", "Sepatu", None, None),
            // Nama asli yang persis sama dengan judul turunan di atas.
            item("PDH", "Sepatu (PDL)", None, None),
            item("PDL", "Sepatu (PDL)", None, None),
            item("PDL", "Sepatu (PDL) #2", None, None),
        ];
        let t = judul_kolom_unik(&p);
        let tetap: Vec<String> = JUDUL_TETAP.iter().map(|s| s.to_lowercase()).collect();
        let mut lihat = std::collections::HashSet::new();
        for judul in &t {
            let k = judul.trim().to_lowercase();
            assert!(
                !tetap.contains(&k),
                "{judul:?} bertabrakan dengan judul tetap: {t:?}"
            );
            assert!(lihat.insert(k), "{judul:?} muncul dua kali: {t:?}");
        }
        assert_eq!(t[0], "Nama (PDH)", "{t:?}");
    }

    #[test]
    fn the_hijab_cell_shows_a_saved_choice_and_never_a_profile_suggestion() {
        let p1 = item("PDH", "Baju", None, None);
        let orang = |nip: &str, jk: &str, hijab: bool, tersimpan: bool| RosterPegawai {
            nip: nip.to_string(),
            nama: format!("Pegawai {nip}"),
            jabatan: None,
            pangkat: None,
            gol_kd: None,
            eselon: None,
            jenis_kelamin: jk.to_string(),
            jenis: None,
            foto: None,
            with_hijab: hijab,
            hijab_tersimpan: tersimpan,
            ukuran: Vec::new(),
            saran: Vec::new(),
            sudah_diisi: false,
            dikeluarkan: false,
        };
        let roster = RosterPengisian {
            pengajuan_satker_id: Uuid::new_v4(),
            pengajuan_nama: "P".to_string(),
            satker_kode: "0200010".to_string(),
            satker_nama: None,
            aktivitas_id: 1000,
            dapat_diubah: true,
            jalur_pusat: false,
            roster_snapshot_at: None,
            pakaian: vec![p1],
            pegawai: vec![
                orang("1", "P", true, true),   // tersimpan Y
                orang("2", "P", false, true),  // tersimpan T
                orang("3", "P", true, false),  // hanya saran profil: dikosongkan
                orang("4", "L", false, false), // laki-laki: tak ada kolom hijab
            ],
        };
        let bytes = buat_template(&roster, &HashMap::new()).unwrap();
        let baris = baca_lembar(&bytes).unwrap();
        let hijab = |nip: &str| {
            baris
                .iter()
                .find(|b| b.sel[0] == nip)
                .map(|b| b.sel.get(3).cloned().unwrap_or_default())
                .unwrap()
        };
        assert_eq!(hijab("1"), "Y");
        assert_eq!(hijab("2"), "T");
        assert_eq!(hijab("3"), "", "saran profil bukan pilihan yang tersimpan");
        assert_eq!(hijab("4"), "");
    }

    /// Roster dengan satu pegawai perempuan yang sudah memilih hijab dan mengisi satu ukuran.
    fn roster_hijab(pakaian: Vec<PengajuanPakaianItem>) -> RosterPengisian {
        let pegawai = RosterPegawai {
            nip: "1".to_string(),
            nama: "Sari".to_string(),
            jabatan: None,
            pangkat: None,
            gol_kd: None,
            eselon: None,
            jenis_kelamin: "P".to_string(),
            jenis: None,
            foto: None,
            with_hijab: true,
            hijab_tersimpan: true,
            ukuran: vec![UkuranPegawaiItem {
                pakaian_id: pakaian[0].id,
                ukuran: "M".to_string(),
            }],
            saran: Vec::new(),
            sudah_diisi: true,
            dikeluarkan: false,
        };
        RosterPengisian {
            pengajuan_satker_id: Uuid::new_v4(),
            pengajuan_nama: "P".to_string(),
            satker_kode: "0200010".to_string(),
            satker_nama: None,
            aktivitas_id: 1000,
            dapat_diubah: true,
            jalur_pusat: false,
            roster_snapshot_at: None,
            pakaian,
            pegawai: vec![pegawai],
        }
    }

    fn dengan_tanda_hijab(mut p: PengajuanPakaianItem, ada: bool) -> PengajuanPakaianItem {
        p.jenis_ada_pilihan_hijab = ada;
        p
    }

    #[test]
    fn the_hijab_column_exists_only_when_a_campaign_garment_comes_from_a_jenis_that_offers_it() {
        // Hanya jenis tanpa pilihan: tak ada kolom, dan kolom pakaian mulai di kolom keempat.
        let tanpa = roster_hijab(vec![dengan_tanda_hijab(
            item("PDL", "Baju", None, None),
            false,
        )]);
        let baris = baca_lembar(&buat_template(&tanpa, &HashMap::new()).unwrap()).unwrap();
        assert_eq!(baris[0].sel, ["NIP", "Nama", "Jenis Kelamin", "Baju"]);
        assert_eq!(
            baris[1].sel[3], "M",
            "ukuran di kolom keempat, bukan bergeser"
        );

        // Satu jenis bertanda di antara yang lain cukup: kolomnya ada, jawabannya tetap satu.
        let campur = roster_hijab(vec![
            dengan_tanda_hijab(item("PDL", "Baju", None, None), false),
            dengan_tanda_hijab(item("PDH", "Celana", None, None), true),
        ]);
        let baris = baca_lembar(&buat_template(&campur, &HashMap::new()).unwrap()).unwrap();
        assert_eq!(baris[0].sel[3], KOLOM_HIJAB);
        assert_eq!(baris[0].sel.len(), 6);
        assert_eq!(baris[1].sel[3], "Y");
        assert_eq!(baris[1].sel[4], "M");
    }

    #[test]
    fn the_instructions_say_so_when_the_campaign_has_no_hijab_column() {
        let tanpa = roster_hijab(vec![dengan_tanda_hijab(
            item("PDL", "Baju", None, None),
            false,
        )]);
        let bytes = buat_template(&tanpa, &HashMap::new()).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
        let mut semua = String::new();
        std::io::Read::read_to_string(
            &mut zip.by_name("xl/sharedStrings.xml").unwrap(),
            &mut semua,
        )
        .unwrap();
        assert!(semua.contains("tidak memiliki kolom Berhijab"), "{semua}");
        assert!(!semua.contains("Berhijab: Y atau T"));
    }

    #[test]
    fn a_campaign_without_a_hijab_option_round_trips_unchanged_through_writer_and_reader() {
        use crate::pakaian_dinas::excel::impor::periksa_impor;
        let roster = roster_hijab(vec![dengan_tanda_hijab(
            item("PDL", "Baju", None, None),
            false,
        )]);
        let bytes = buat_template(&roster, &HashMap::new()).unwrap();
        let lembar = baca_lembar(&bytes).unwrap();
        let penanda = baca_penanda(&bytes);
        let hasil = periksa_impor(&lembar, penanda.as_ref(), &roster, &HashMap::new());
        assert_eq!(hasil.galat_total, 0, "{:?}", hasil.galat);
        assert!(
            hasil.diubah.is_empty(),
            "berkas apa adanya tak mengubah apa pun"
        );
    }

    #[test]
    fn a_campaign_offers_hijab_only_if_some_garment_does() {
        assert!(!ada_pilihan_hijab(&[]), "tanpa pakaian tak ada kolom");
        let a = dengan_tanda_hijab(item("PDL", "Baju", None, None), false);
        let b = dengan_tanda_hijab(item("PDH", "Baju", None, None), true);
        assert!(!ada_pilihan_hijab(std::slice::from_ref(&a)));
        assert!(ada_pilihan_hijab(&[a, b]));
    }

    fn roster_penanda() -> RosterPengisian {
        RosterPengisian {
            pengajuan_satker_id: Uuid::new_v4(),
            pengajuan_nama: "PDH 2026 <Triwulan & I>".to_string(),
            satker_kode: "0200010".to_string(),
            satker_nama: None,
            aktivitas_id: 1000,
            dapat_diubah: true,
            jalur_pusat: false,
            roster_snapshot_at: None,
            pakaian: vec![item("PDH", "Baju", None, None)],
            pegawai: Vec::new(),
        }
    }

    #[test]
    fn the_template_carries_a_hidden_marker_naming_its_campaign_and_satker() {
        let roster = roster_penanda();
        let bytes = buat_template(&roster, &HashMap::new()).unwrap();
        assert_eq!(
            baca_penanda(&bytes),
            Some(Penanda {
                pengajuan_satker_id: roster.pengajuan_satker_id,
                satker_kode: "0200010".to_string(),
                pengajuan_nama: "PDH 2026 <Triwulan & I>".to_string(),
            })
        );
        // Lembar penanda tersembunyi, dan lembar jawabannya tetap `Ukuran`.
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("xl/workbook.xml").unwrap(), &mut xml)
            .unwrap();
        assert!(
            xml.contains(r#"name="Meta""#) && xml.contains(r#"state="hidden""#),
            "{xml}"
        );
        let lembar = baca_lembar(&bytes).unwrap();
        assert_eq!(lembar[0].sel[0], "NIP", "lembar jawaban bukan lembar Meta");
    }

    #[test]
    fn a_workbook_that_was_not_downloaded_here_has_no_marker() {
        let bytes = uji::xlsx_mentah(
            None,
            &format!(r#"<row r="1">{}</row>"#, uji::sel_teks("A1", "NIP")),
        );
        assert_eq!(baca_penanda(&bytes), None);
        assert_eq!(baca_penanda(b"bukan zip"), None);
        // Penanda yang ID-nya bukan UUID juga dianggap tak ada.
        let mut buku = Workbook::new();
        buku.add_worksheet().set_name(NAMA_LEMBAR).unwrap();
        let meta = buku.add_worksheet();
        meta.set_name(NAMA_LEMBAR_PENANDA).unwrap();
        meta.write_string(0, 0, "pengajuan_satker_id").unwrap();
        meta.write_string(0, 1, "bukan-uuid").unwrap();
        meta.write_string(1, 0, "satker_kode").unwrap();
        meta.write_string(1, 1, "0200010").unwrap();
        assert_eq!(baca_penanda(&buku.save_to_buffer().unwrap()), None);
    }

    #[test]
    fn download_names_tell_two_campaigns_of_one_satker_apart_and_stay_header_safe() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let n1 = nama_berkas_templat("Kebutuhan PDH 2026", "0200010", a);
        let n2 = nama_berkas_templat("Kebutuhan PDH 2026", "0200010", b);
        assert_ne!(n1, n2, "nama kampanye sama, ID berbeda");
        assert_eq!(
            nama_berkas_templat("Kebutuhan PDH 2026", "0200010", a),
            n1,
            "deterministik"
        );
        assert!(n1.starts_with("Ukuran_Kebutuhan_PDH_2026_0200010_") && n1.ends_with(".xlsx"));
        // Karakter yang bisa merusak header atau jalur dibuang; nama kosong/non-ASCII punya cadangan.
        let aneh = nama_berkas_templat("PDH \"2026\"/../ä\r\nX-Injeksi: 1", "02/00;10", a);
        assert!(
            aneh.chars()
                .all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c)),
            "{aneh}"
        );
        assert!(!aneh.contains("..") && aneh.ends_with(".xlsx"), "{aneh}");
        assert!(nama_berkas_templat("日本語", "0200010", a).starts_with("Ukuran_Pakaian_Dinas_"));
        assert!(
            nama_berkas_templat(&"A".repeat(500), "0200010", a).len() < 70,
            "panjang dibatasi"
        );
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

    /// Galat dari `baca_lembar`, atau gagal TANPA mencetak isi berkas yang diterima (`expect_err`
    /// mencetak seluruh hasil, ratusan MB bila batasnya tak bekerja).
    fn galat_dari(bytes: &[u8]) -> String {
        match baca_lembar(bytes) {
            Err(e) => e,
            Ok(baris) => panic!("diterima padahal harus ditolak: {} baris", baris.len()),
        }
    }

    /// Baris `1..=baris` dengan `kolom` sel `t="s"` yang semuanya merujuk string bersama nomor 0.
    fn sel_merujuk_string_bersama(baris: u32, kolom: usize) -> String {
        (1..=baris)
            .map(|r| {
                let sel: String = (0..kolom)
                    .map(|c| format!(r#"<c r="{}{r}" t="s"><v>0</v></c>"#, col_huruf(c)))
                    .collect();
                format!(r#"<row r="{r}">{sel}</row>"#)
            })
            .collect()
    }

    #[test]
    fn one_shared_string_cannot_be_expanded_into_every_cell() {
        // Satu string bersama 100 KB (beberapa ratus byte di zip) yang dirujuk 1000 sel: tiap rujukan
        // menyalin isinya, jadi 100 MB di memori dari berkas beberapa KB. Batas ukuran file dan
        // entri zip tak menahannya; yang menahannya adalah anggaran teks hasil pengembangan.
        let besar = "A".repeat(100_000);
        let bytes = uji::xlsx_mentah(
            Some(&format!("<si><t>{besar}</t></si>")),
            &sel_merujuk_string_bersama(25, 40),
        );
        assert!(
            bytes.len() < 100_000,
            "premise: berkasnya kecil ({} byte)",
            bytes.len()
        );
        let e = galat_dari(&bytes);
        assert!(e.contains("terlalu"), "{e}");
    }

    #[test]
    fn a_cell_longer_than_any_answer_is_refused_with_its_row() {
        let pas = "x".repeat(MAKS_TEKS_SEL);
        let lebih = "x".repeat(MAKS_TEKS_SEL + 1);
        let ok = baca_lembar(&uji::xlsx_mentah(
            None,
            &format!(r#"<row r="1">{}</row>"#, uji::sel_teks("A1", &pas)),
        ))
        .expect("tepat di batas masih sah");
        assert_eq!(ok[0].sel[0].len(), MAKS_TEKS_SEL);
        let e = galat_dari(&uji::xlsx_mentah(
            None,
            &format!(
                r#"<row r="1">{}</row><row r="5">{}</row>"#,
                uji::sel_teks("A1", "NIP"),
                uji::sel_teks("A5", &lebih)
            ),
        ));
        assert!(
            e.contains("Baris 5") && e.contains("terlalu panjang"),
            "{e}"
        );
    }

    #[test]
    fn the_text_of_all_cells_together_is_budgeted() {
        // Tiap sel di bawah batas per sel, tetapi 10.000 sel x 1900 byte = 18 MiB > 16 MiB.
        let teks = "y".repeat(1_900);
        let baris: String = (1..=1_000)
            .map(|r| {
                let sel: String = (0..10)
                    .map(|c| uji::sel_teks(&format!("{}{r}", col_huruf(c)), &teks))
                    .collect();
                format!(r#"<row r="{r}">{sel}</row>"#)
            })
            .collect();
        let e = galat_dari(&uji::xlsx_mentah(None, &baris));
        assert!(e.contains("terlalu"), "{e}");
    }

    /// `jumlah` baris berisi satu sel pendek, nomor 1..=jumlah.
    fn baris_pendek(jumlah: usize) -> String {
        (1..=jumlah)
            .map(|r| {
                format!(
                    r#"<row r="{r}">{}</row>"#,
                    uji::sel_teks(&format!("A{r}"), "x")
                )
            })
            .collect()
    }

    #[test]
    fn exactly_the_row_limit_is_read_and_one_more_is_refused() {
        // Judul dihitung sebagai satu baris: satker dengan 5.649 pegawai (Kejaksaan Agung) memuat 5.650 baris,
        // dan batas lama 5.000 menolaknya dengan "Berkas memuat lebih dari 5000 baris".
        let pas = baca_lembar(&uji::xlsx_mentah(None, &baris_pendek(MAKS_BARIS)))
            .expect("tepat di batas");
        assert_eq!(pas.len(), MAKS_BARIS);
        let e = galat_dari(&uji::xlsx_mentah(None, &baris_pendek(MAKS_BARIS + 1)));
        assert!(e.contains(&format!("lebih dari {MAKS_BARIS} baris")), "{e}");
        const {
            assert!(
                MAKS_BARIS > 5_649 + 1,
                "satker terbesar (Kejaksaan Agung, 5.649 pegawai) harus muat"
            )
        };
    }

    #[test]
    fn an_ordinary_workbook_stays_far_inside_the_budget() {
        let baris: String = (1..=200)
            .map(|r| {
                let sel: String = (0..12)
                    .map(|c| uji::sel_teks(&format!("{}{r}", col_huruf(c)), "contoh isi sel"))
                    .collect();
                format!(r#"<row r="{r}">{sel}</row>"#)
            })
            .collect();
        let hasil = baca_lembar(&uji::xlsx_mentah(None, &baris)).expect("berkas biasa");
        assert_eq!(hasil.len(), 200);
    }

    #[test]
    fn an_excel_error_cell_is_kept_apart_from_literal_text() {
        let baris = format!(
            r#"<row r="1">{}{}</row><row r="2">{}<c r="B2" t="e"><v>#N/A</v></c>{}</row>"#,
            uji::sel_teks("A1", "NIP"),
            uji::sel_teks("B1", "Nama Dada"),
            uji::sel_teks("A2", "199203142014031001"),
            uji::sel_teks("C2", "#N/A"),
        );
        let hasil = baca_lembar(&uji::xlsx_mentah(None, &baris)).unwrap();
        assert_eq!(hasil[1].sel, ["199203142014031001", "#N/A", "#N/A"]);
        assert_eq!(
            hasil[1].galat_sel,
            [1],
            "hanya sel bertipe galat yang ditandai, bukan teks yang kebetulan berbunyi #N/A"
        );
        assert!(hasil[0].galat_sel.is_empty());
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
            hijab_tersimpan: jk == "P",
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
            jalur_pusat: false,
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

    fn grup_pilihan(kode: &str, nama: &str) -> UkuranGrup {
        serde_json::from_value(serde_json::json!({
            "kode": kode, "nama": nama, "tipe": "PILIHAN", "urutan": 1, "is_active": true
        }))
        .unwrap()
    }

    fn entri_xml(bytes: &[u8], nama: &str) -> String {
        use std::io::Read;
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut teks = String::new();
        zip.by_name(nama)
            .unwrap()
            .read_to_string(&mut teks)
            .unwrap();
        teks
    }

    /// Satu elemen sel (`<c r="E2" ...>...</c>`) dari XML lembar, atau "" bila tak ada.
    fn sel_xml(lembar: &str, rujukan: &str) -> String {
        let awal = format!("<c r=\"{rujukan}\"");
        match lembar.find(&awal) {
            Some(i) => {
                let sisa = &lembar[i..];
                let akhir = sisa
                    .find("</c>")
                    .map(|j| j + 4)
                    .or_else(|| sisa.find("/>").map(|j| j + 2));
                sisa[..akhir.unwrap_or(sisa.len())].to_string()
            }
            None => String::new(),
        }
    }

    /// Kolom 1 = Sepatu (ukuran angka), kolom 2 = Baju (ukuran huruf). Budi: sepatu 39, baju L.
    fn templat_ukuran_angka() -> Vec<u8> {
        let mut sepatu = item("PDL", "Sepatu", None, None);
        sepatu.spesifikasi_ukuran_group = "SEPATU".to_string();
        let baju = item("PDH", "Baju", None, None);
        let budi = RosterPegawai {
            nip: "199203142014031001".to_string(),
            nama: "Budi".to_string(),
            jabatan: None,
            pangkat: None,
            gol_kd: None,
            eselon: None,
            jenis_kelamin: "L".to_string(),
            jenis: None,
            foto: None,
            with_hijab: false,
            hijab_tersimpan: false,
            ukuran: vec![
                UkuranPegawaiItem {
                    pakaian_id: sepatu.id,
                    ukuran: "39".to_string(),
                },
                UkuranPegawaiItem {
                    pakaian_id: baju.id,
                    ukuran: "L".to_string(),
                },
            ],
            saran: Vec::new(),
            sudah_diisi: false,
            dikeluarkan: false,
        };
        let roster = RosterPengisian {
            pengajuan_satker_id: Uuid::new_v4(),
            pengajuan_nama: "Pengajuan".to_string(),
            satker_kode: "0200010".to_string(),
            satker_nama: None,
            aktivitas_id: 1000,
            dapat_diubah: true,
            jalur_pusat: false,
            roster_snapshot_at: None,
            pakaian: vec![sepatu, baju],
            pegawai: vec![budi],
        };
        let aturan = HashMap::from([
            (
                "SEPATU".to_string(),
                (
                    grup_pilihan("SEPATU", "Sepatu"),
                    ["38", "39", "40"].iter().map(|s| s.to_string()).collect(),
                ),
            ),
            (
                "BAJU".to_string(),
                (
                    grup_pilihan("BAJU", "Baju"),
                    ["S", "M", "L"].iter().map(|s| s.to_string()).collect(),
                ),
            ),
        ]);
        buat_template(&roster, &aturan).expect("templat dibuat")
    }

    /// Daftar pilihan membantu mengisi, bukan penjaga (penjaganya pemeriksaan saat unggah): Excel tak
    /// boleh MENOLAK isian yang diketik. Jenis "stop" menolak; "warning" bertanya "Lanjutkan?".
    #[test]
    fn the_excel_size_list_warns_instead_of_refusing_what_is_typed() {
        let bytes = templat_ukuran_angka();
        let lembar = entri_xml(&bytes, "xl/worksheets/sheet1.xml");
        let validasi: Vec<&str> = lembar
            .split("<dataValidation ")
            .skip(1)
            .filter(|v| v.contains("Daftar Ukuran"))
            .collect();
        assert_eq!(
            validasi.len(),
            2,
            "satu daftar per kolom berpilihan: {lembar}"
        );
        for v in validasi {
            let tag = &v[..v.find('>').unwrap()];
            assert!(
                tag.contains("errorStyle=\"warning\""),
                "daftar menolak isian (jenis stop): {tag}"
            );
        }
    }

    /// Angka yang diketik di Excel tersimpan sebagai ANGKA; daftar yang berisi teks "39" tak pernah
    /// cocok dengannya. Maka entri daftar yang berupa angka ditulis sebagai angka, begitu pula ukuran
    /// tersimpan di lembar isian.
    #[test]
    fn numeric_sizes_are_written_as_numbers_and_letter_sizes_stay_text() {
        let bytes = templat_ukuran_angka();
        let daftar = entri_xml(&bytes, "xl/worksheets/sheet2.xml");
        let a2 = sel_xml(&daftar, "A2");
        assert!(
            a2.contains("<v>38</v>") && !a2.contains("t=\"s\""),
            "entri daftar 38 harus angka: {a2}"
        );
        let b2 = sel_xml(&daftar, "B2");
        assert!(b2.contains("t=\"s\""), "S tetap teks: {b2}");

        let isian = entri_xml(&bytes, "xl/worksheets/sheet1.xml");
        let sepatu = sel_xml(&isian, "E2");
        assert!(
            sepatu.contains("<v>39</v>") && !sepatu.contains("t=\"s\""),
            "ukuran tersimpan 39 harus angka: {sepatu}"
        );
        let baju = sel_xml(&isian, "F2");
        assert!(baju.contains("t=\"s\""), "L tetap teks: {baju}");

        // Angka berawalan nol adalah teks (`007`): ditulis sebagai angka, nolnya hilang.
        // Daftar Ukuran ditulis dari kolom pakaian kampanye, tak bergantung pada ada-tidaknya pegawai.
        let mut roster = RosterPengisian {
            pengajuan_satker_id: Uuid::new_v4(),
            pengajuan_nama: "P".to_string(),
            satker_kode: "1".to_string(),
            satker_nama: None,
            aktivitas_id: 1,
            dapat_diubah: true,
            jalur_pusat: false,
            roster_snapshot_at: None,
            pakaian: vec![item("PDH", "Baju", None, None)],
            pegawai: Vec::new(),
        };
        roster.pakaian[0].spesifikasi_ukuran_group = "KODE".to_string();
        let aturan = HashMap::from([(
            "KODE".to_string(),
            (
                grup_pilihan("KODE", "Kode"),
                vec!["007".to_string(), "42,5".to_string()],
            ),
        )]);
        let kode = buat_template(&roster, &aturan).expect("templat dibuat");
        let daftar_kode = entri_xml(&kode, "xl/worksheets/sheet2.xml");
        assert!(
            sel_xml(&daftar_kode, "A2").contains("t=\"s\""),
            "007 harus tetap teks: {}",
            sel_xml(&daftar_kode, "A2")
        );
        let desimal = sel_xml(&daftar_kode, "A3");
        assert!(
            desimal.contains("<v>42.5</v>") && !desimal.contains("t=\"s\""),
            "42,5 ditulis sebagai angka 42.5: {desimal}"
        );

        // Pembaca tak peduli bentuknya: yang dibaca tetap teks yang sama.
        let baris = baca_lembar(&bytes).expect("dapat dibaca");
        assert_eq!(baris[1].sel[4], "39");
        assert_eq!(baris[1].sel[5], "L");
    }

    /// Daftar pilihan hanya bahan bagi pilihan Excel: operator tak perlu melihatnya, jadi lembarnya
    /// disembunyikan. Lembar isian (yang harus terbuka dan aktif) dan Petunjuk tetap terlihat.
    #[test]
    fn the_size_list_sheet_is_hidden_and_the_others_are_not() {
        let bytes = templat_ukuran_angka();
        let buku = entri_xml(&bytes, "xl/workbook.xml");
        let tag = |nama: &str| {
            let awal = buku
                .find(&format!("<sheet name=\"{nama}\""))
                .unwrap_or_else(|| panic!("tak ada lembar {nama}: {buku}"));
            buku[awal..awal + buku[awal..].find("/>").unwrap()].to_string()
        };
        assert!(
            tag("Daftar Ukuran").contains("state=\"hidden\""),
            "Daftar Ukuran harus tersembunyi: {}",
            tag("Daftar Ukuran")
        );
        assert!(
            !tag(NAMA_LEMBAR).contains("state="),
            "lembar isian terlihat"
        );
        assert!(!tag("Petunjuk").contains("state="), "Petunjuk terlihat");
        // Pilihan Excel tetap bekerja dari lembar tersembunyi, dan pembaca tak terganggu olehnya.
        let isian = entri_xml(&bytes, "xl/worksheets/sheet1.xml");
        assert!(
            isian.contains("Daftar Ukuran"),
            "validasi merujuk lembar daftar"
        );
        assert_eq!(baca_lembar(&bytes).unwrap()[1].sel[4], "39");
    }

    fn kolom_grup(nama: &str, grup: &str) -> PengajuanPakaianItem {
        let mut i = item("PDH", nama, None, None);
        i.spesifikasi_ukuran_group = grup.to_string();
        i
    }

    fn grup_tipe(kode: &str, tipe: &str) -> UkuranGrup {
        serde_json::from_value(serde_json::json!({
            "kode": kode, "nama": kode, "tipe": tipe, "urutan": 1, "is_active": true
        }))
        .unwrap()
    }

    fn pegawai_isi(nip: &str, ukuran: &[(&PengajuanPakaianItem, &str)]) -> RosterPegawai {
        RosterPegawai {
            nip: nip.to_string(),
            nama: format!("Pegawai {nip}"),
            jabatan: None,
            pangkat: None,
            gol_kd: None,
            eselon: None,
            jenis_kelamin: "L".to_string(),
            jenis: None,
            foto: None,
            with_hijab: false,
            hijab_tersimpan: false,
            ukuran: ukuran
                .iter()
                .map(|(i, u)| UkuranPegawaiItem {
                    pakaian_id: i.id,
                    ukuran: u.to_string(),
                })
                .collect(),
            saran: Vec::new(),
            sudah_diisi: false,
            dikeluarkan: false,
        }
    }

    fn roster_dari(
        pakaian: Vec<PengajuanPakaianItem>,
        pegawai: Vec<RosterPegawai>,
    ) -> RosterPengisian {
        RosterPengisian {
            pengajuan_satker_id: Uuid::new_v4(),
            pengajuan_nama: "Putaran".to_string(),
            satker_kode: "0200010".to_string(),
            satker_nama: None,
            aktivitas_id: 1,
            dapat_diubah: true,
            jalur_pusat: false,
            roster_snapshot_at: None,
            pakaian,
            pegawai,
        }
    }

    /// Unduh templat lalu unggah TANPA mengubah apa pun: hasilnya harus "tak ada yang berubah".
    fn putaran_tanpa_ubah(
        roster: &RosterPengisian,
        aturan: &HashMap<String, (UkuranGrup, Vec<String>)>,
    ) -> (Vec<u8>, crate::pakaian_dinas::excel::impor::HasilPeriksa) {
        let bytes = buat_template(roster, aturan).expect("templat dibuat");
        let lembar = baca_lembar(&bytes).expect("templat terbaca");
        let hasil = crate::pakaian_dinas::excel::impor::periksa_impor(
            &lembar,
            baca_penanda(&bytes).as_ref(),
            roster,
            aturan,
        );
        (bytes, hasil)
    }

    /// Isian teks bebas dan kolom kampanye lama (tanpa aturan grup) disimpan apa adanya, termasuk
    /// `12.50`. Ditulis sebagai angka ia menjadi `12.5` dan mengunggah berkas yang tak diubah akan
    /// menimpa isian yang tersimpan.
    #[test]
    fn free_text_and_columns_without_rules_survive_an_unchanged_round_trip() {
        let teks = kolom_grup("Nama Dada", "NAMA_DADA");
        let lama = kolom_grup("Kolom Lama", "GRUP_YANG_SUDAH_TIADA");
        let roster = roster_dari(
            vec![teks.clone(), lama.clone()],
            vec![pegawai_isi(
                "199203142014031001",
                &[(&teks, "12.50"), (&lama, "12.50")],
            )],
        );
        let aturan = HashMap::from([(
            "NAMA_DADA".to_string(),
            (grup_tipe("NAMA_DADA", "TEKS"), Vec::new()),
        )]);
        let (bytes, hasil) = putaran_tanpa_ubah(&roster, &aturan);
        let isian = entri_xml(&bytes, "xl/worksheets/sheet1.xml");
        assert!(
            sel_xml(&isian, "E2").contains("t=\"s\"") && sel_xml(&isian, "F2").contains("t=\"s\""),
            "teks bebas harus tetap teks: {} / {}",
            sel_xml(&isian, "E2"),
            sel_xml(&isian, "F2")
        );
        assert!(hasil.galat.is_empty(), "galat: {:?}", hasil.galat);
        assert!(
            hasil.diubah.is_empty(),
            "berkas yang tak diubah menimpa isian tersimpan: {:?}",
            hasil.diubah
        );
        assert_eq!(hasil.tetap, 1);
    }

    /// Dua label yang sama nilainya (`39` dan `39.0`) adalah dua pilihan yang berbeda. Keduanya
    /// ditulis sebagai angka akan sama-sama menjadi `39`, dan pilihan `39.0` yang tersimpan
    /// berubah menjadi `39` saat berkas yang tak diubah diunggah.
    #[test]
    fn two_labels_of_equal_value_stay_two_choices_in_an_unchanged_round_trip() {
        let sepatu = kolom_grup("Sepatu", "SEPATU");
        let roster = roster_dari(
            vec![sepatu.clone()],
            vec![
                pegawai_isi("199203142014031001", &[(&sepatu, "39.0")]),
                pegawai_isi("199203142014031002", &[(&sepatu, "39")]),
                pegawai_isi("199203142014031003", &[(&sepatu, "40")]),
            ],
        );
        let aturan = HashMap::from([(
            "SEPATU".to_string(),
            (
                grup_tipe("SEPATU", "PILIHAN"),
                ["39", "39.0", "40"].iter().map(|s| s.to_string()).collect(),
            ),
        )]);
        let (bytes, hasil) = putaran_tanpa_ubah(&roster, &aturan);
        let daftar = entri_xml(&bytes, "xl/worksheets/sheet2.xml");
        assert!(
            sel_xml(&daftar, "A2").contains("t=\"s\"")
                && sel_xml(&daftar, "A3").contains("t=\"s\""),
            "label yang bentrok tetap teks di daftar: {} / {}",
            sel_xml(&daftar, "A2"),
            sel_xml(&daftar, "A3")
        );
        assert!(
            !sel_xml(&daftar, "A4").contains("t=\"s\""),
            "yang tak bentrok (40) tetap angka: {}",
            sel_xml(&daftar, "A4")
        );
        assert!(hasil.galat.is_empty(), "galat: {:?}", hasil.galat);
        assert!(
            hasil.diubah.is_empty(),
            "pilihan tersimpan berubah tanpa disentuh: {:?}",
            hasil.diubah
        );
        assert_eq!(hasil.tetap, 3);
    }

    /// Pilihan yang tak bentrok tetap bisa diketik sebagai angka: putaran biasa tak berubah.
    #[test]
    fn plain_numeric_choices_still_round_trip_unchanged() {
        let sepatu = kolom_grup("Sepatu", "SEPATU");
        let roster = roster_dari(
            vec![sepatu.clone()],
            vec![pegawai_isi("199203142014031001", &[(&sepatu, "42,5")])],
        );
        let aturan = HashMap::from([(
            "SEPATU".to_string(),
            (
                grup_tipe("SEPATU", "PILIHAN"),
                ["39", "42,5"].iter().map(|s| s.to_string()).collect(),
            ),
        )]);
        let (bytes, hasil) = putaran_tanpa_ubah(&roster, &aturan);
        let isian = entri_xml(&bytes, "xl/worksheets/sheet1.xml");
        assert!(
            sel_xml(&isian, "E2").contains("<v>42.5</v>"),
            "{}",
            sel_xml(&isian, "E2")
        );
        assert!(
            hasil.diubah.is_empty() && hasil.galat.is_empty(),
            "{:?} {:?}",
            hasil.diubah,
            hasil.galat
        );
    }
}
