//! Pemeriksaan berkas Excel pengisian ukuran satu satker.
//!
//! Murni: menerima sel-sel yang sudah dibaca (`xlsx_ukuran::baca_lembar`), roster satker, dan
//! aturan grup ukuran; mengembalikan baris yang sah dan DAFTAR SEMUA KESALAHAN. Tak ada akses
//! basis data di sini, supaya setiap aturan bisa diuji dengan data kecil, dan supaya pemeriksaan
//! dan penyimpanan tak bisa saling menyimpang: penyimpan hanya menerima hasil pemeriksa ini.
//!
//! Kebijakan:
//!
//! * **Semua atau tidak sama sekali.** Satu kesalahan di mana pun berarti tak ada yang disimpan;
//!   operator memperbaiki berkasnya lalu mengunggah ulang, dan tak pernah berakhir dengan separuh
//!   satker terisi tanpa tahu separuh yang mana.
//! * **Kesalahan menyebut tempatnya**: baris Excel, NIP, dan nama kolom, dengan kalimat yang
//!   menjelaskan apa yang salah dan apa pilihannya.
//! * **Sel kosong tidak mengubah apa pun.** Berkas unduhan sudah berisi ukuran yang tersimpan,
//!   jadi sel kosong hanya berarti "belum diisi"; menghapus ukuran tetap lewat layar pengisian.
//!   Dengan begitu berkas yang hanya memuat sebagian pegawai atau kolom pun aman diunggah.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use uuid::Uuid;

use crate::pakaian_dinas::models::{
    PengajuanPakaianItem, RosterPegawai, RosterPengisian, UkuranGrup,
};
use crate::pakaian_dinas::validasi_ukuran::validasi_ukuran;
use crate::pakaian_dinas::xlsx_ukuran::{
    BarisLembar, KOLOM_HIJAB, KOLOM_JENIS_KELAMIN, KOLOM_NAMA, KOLOM_NIP, berlaku_untuk,
    judul_kolom_unik,
};

/// Paling banyak galat yang dikembalikan; sisanya hanya dihitung. Berkas yang salah seluruhnya
/// (kolom bergeser) menghasilkan ribuan galat serupa yang tak membantu siapa pun.
pub const MAKS_GALAT: usize = 100;

/// Satu kesalahan, dengan tempatnya.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GalatImpor {
    /// Nomor baris di Excel (dari 1); `0` untuk kesalahan yang menyangkut seluruh berkas.
    pub baris: u32,
    pub nip: Option<String>,
    /// Judul kolom (sebagaimana tertulis di berkas), atau kosong bila bukan soal satu kolom.
    pub kolom: String,
    pub pesan: String,
}

/// Jawaban unggah, untuk layar. `diterapkan = false` bukan kegagalan teknis: berkasnya diperiksa
/// dan ditolak utuh, dan `galat` menyebut tempat tiap kesalahan.
#[derive(Debug, Clone, Serialize)]
pub struct HasilImporUkuran {
    pub diterapkan: bool,
    pub baris_dibaca: usize,
    pub pegawai_diperbarui: usize,
    pub pegawai_tetap: usize,
    pub galat: Vec<GalatImpor>,
    pub galat_total: usize,
}

/// Satu pegawai yang akan disimpan: seluruh keadaan akhirnya (bukan selisih), siap diganti.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PegawaiImpor {
    pub nip: String,
    pub with_hijab: bool,
    pub ukuran: Vec<(Uuid, String)>,
}

#[derive(Debug, Default)]
pub struct HasilPeriksa {
    /// Hanya yang BERUBAH dari yang tersimpan, dan hanya bila tidak ada galat sama sekali.
    pub diubah: Vec<PegawaiImpor>,
    pub galat: Vec<GalatImpor>,
    /// Jumlah galat sebenarnya (`galat` dipotong di [`MAKS_GALAT`]).
    pub galat_total: usize,
    /// Baris pegawai yang dibaca (di luar judul dan baris kosong).
    pub baris_dibaca: usize,
    /// Baris yang isinya sama dengan yang sudah tersimpan.
    pub tetap: usize,
}

struct Pencatat {
    galat: Vec<GalatImpor>,
    total: usize,
}

impl Pencatat {
    fn tambah(&mut self, baris: u32, nip: Option<&str>, kolom: &str, pesan: String) {
        self.total += 1;
        if self.galat.len() < MAKS_GALAT {
            self.galat.push(GalatImpor {
                baris,
                nip: nip.map(str::to_string),
                kolom: kolom.to_string(),
                pesan,
            });
        }
    }
}

fn norm(s: &str) -> String {
    s.trim().to_lowercase()
}

/// Y/T dari sel hijab. `Ok(None)` = kosong (tak diubah).
fn baca_hijab(sel: &str) -> Result<Option<bool>, ()> {
    match norm(sel).as_str() {
        "" => Ok(None),
        "y" | "ya" | "yes" | "1" | "true" | "benar" => Ok(Some(true)),
        "t" | "tidak" | "no" | "0" | "false" | "salah" | "-" => Ok(Some(false)),
        _ => Err(()),
    }
}

/// NIP dari sel. Excel menyimpan angka 18 digit sebagai bilangan desimal 15 digit, jadi NIP yang
/// terbaca sebagai angka (`1.99203142014031E+17`) sudah rusak dan tak bisa dipulihkan.
fn baca_nip(sel: &str) -> Result<String, String> {
    let nip = sel.trim();
    if nip.is_empty() {
        return Err("NIP kosong".to_string());
    }
    if nip.contains(['E', 'e', '.', ',']) && nip.chars().any(|c| c.is_ascii_digit()) {
        return Err(format!(
            "NIP \"{nip}\" terbaca sebagai angka sehingga digitnya hilang. Format kolom NIP sebagai Teks, lalu ketik ulang"
        ));
    }
    if !nip.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("NIP \"{nip}\" harus berupa angka saja"));
    }
    Ok(nip.to_string())
}

/// Daftar pilihan untuk pesan kesalahan, dipotong agar pesan tetap terbaca.
fn pilihan_ringkas(daftar: &[String]) -> String {
    const BATAS: usize = 12;
    if daftar.len() <= BATAS {
        daftar.join(", ")
    } else {
        format!(
            "{}, … ({} pilihan)",
            daftar[..BATAS].join(", "),
            daftar.len()
        )
    }
}

/// Periksa seluruh berkas terhadap roster dan aturan grup.
pub fn periksa_impor(
    lembar: &[BarisLembar],
    roster: &RosterPengisian,
    aturan: &HashMap<String, (UkuranGrup, Vec<String>)>,
) -> HasilPeriksa {
    let mut cat = Pencatat {
        galat: Vec::new(),
        total: 0,
    };
    let selesai = |cat: Pencatat, mut hasil: HasilPeriksa| {
        hasil.galat = cat.galat;
        hasil.galat_total = cat.total;
        hasil
    };

    let Some(kepala) = lembar.first() else {
        cat.tambah(
            0,
            None,
            "",
            "Berkas kosong: tidak ada baris judul.".to_string(),
        );
        return selesai(cat, HasilPeriksa::default());
    };

    // ── Judul kolom → indeks
    let judul_pakaian = judul_kolom_unik(&roster.pakaian);
    let per_judul: HashMap<String, usize> = judul_pakaian
        .iter()
        .enumerate()
        .map(|(i, j)| (norm(j), i))
        .collect();
    let mut kol_nip: Option<usize> = None;
    let mut kol_hijab: Option<usize> = None;
    let mut kol_ukuran: Vec<(usize, usize)> = Vec::new(); // (kolom di berkas, indeks pakaian)
    let mut terlihat: HashSet<String> = HashSet::new();
    for (c, teks) in kepala.sel.iter().enumerate() {
        let h = norm(teks);
        if h.is_empty() {
            continue;
        }
        if !terlihat.insert(h.clone()) {
            cat.tambah(
                kepala.nomor,
                None,
                teks.trim(),
                format!("Judul kolom \"{}\" muncul lebih dari sekali.", teks.trim()),
            );
            continue;
        }
        if h == norm(KOLOM_NIP) {
            kol_nip = Some(c);
        } else if h == norm(KOLOM_NAMA) || h == norm(KOLOM_JENIS_KELAMIN) {
            // Informasi saja; yang dipakai NIP.
        } else if h.starts_with("berhijab") || h == norm(KOLOM_HIJAB) {
            kol_hijab = Some(c);
        } else if let Some(&i) = per_judul.get(&h) {
            kol_ukuran.push((c, i));
        } else {
            cat.tambah(
                kepala.nomor,
                None,
                teks.trim(),
                format!(
                    "Kolom \"{}\" tidak dikenal pada pengajuan ini. Gunakan berkas hasil unduhan dari halaman pengisian ini tanpa mengubah judul kolom.",
                    teks.trim()
                ),
            );
        }
    }
    let Some(kol_nip) = kol_nip else {
        cat.tambah(
            kepala.nomor,
            None,
            KOLOM_NIP,
            "Kolom NIP tidak ditemukan pada baris judul. Gunakan berkas hasil unduhan dari halaman ini."
                .to_string(),
        );
        return selesai(cat, HasilPeriksa::default());
    };
    if kol_ukuran.is_empty() && kol_hijab.is_none() {
        cat.tambah(
            kepala.nomor,
            None,
            "",
            "Berkas tidak memuat satu pun kolom ukuran yang dikenal. Gunakan berkas hasil unduhan dari halaman ini."
                .to_string(),
        );
        return selesai(cat, HasilPeriksa::default());
    }

    // ── Pegawai yang boleh diisi
    let per_nip: HashMap<&str, &RosterPegawai> =
        roster.pegawai.iter().map(|p| (p.nip.as_str(), p)).collect();

    let mut hasil = HasilPeriksa::default();
    let mut sudah_dibaca: HashMap<String, u32> = HashMap::new();
    let mut diubah: Vec<PegawaiImpor> = Vec::new();

    for baris in &lembar[1..] {
        let sel = |c: usize| baris.sel.get(c).map(String::as_str).unwrap_or("");
        hasil.baris_dibaca += 1;

        let nip = match baca_nip(sel(kol_nip)) {
            Ok(n) => n,
            Err(pesan) => {
                cat.tambah(baris.nomor, None, KOLOM_NIP, pesan);
                continue;
            }
        };
        if let Some(awal) = sudah_dibaca.get(&nip) {
            cat.tambah(
                baris.nomor,
                Some(&nip),
                KOLOM_NIP,
                format!("NIP ini sudah ada di baris {awal}. Setiap pegawai cukup satu baris."),
            );
            continue;
        }
        sudah_dibaca.insert(nip.clone(), baris.nomor);

        let Some(pegawai) = per_nip.get(nip.as_str()) else {
            cat.tambah(
                baris.nomor,
                Some(&nip),
                KOLOM_NIP,
                "NIP tidak terdaftar pada satker ini. Pastikan berkas ini untuk satker yang sama dengan halaman pengisian."
                    .to_string(),
            );
            continue;
        };
        if pegawai.dikeluarkan {
            cat.tambah(
                baris.nomor,
                Some(&nip),
                KOLOM_NIP,
                "Pegawai ini dikeluarkan dari pengajuan. Masukkan kembali di halaman pengisian bila memang memerlukan pakaian dinas."
                    .to_string(),
            );
            continue;
        }
        let jk = pegawai.jenis_kelamin.to_uppercase();
        if jk != "L" && jk != "P" {
            cat.tambah(
                baris.nomor,
                Some(&nip),
                KOLOM_JENIS_KELAMIN,
                "Jenis kelamin pegawai ini tidak tercatat di data kepegawaian, sehingga ukurannya belum dapat disimpan."
                    .to_string(),
            );
            continue;
        }

        // Keadaan sekarang, lalu diubah oleh sel-sel yang terisi.
        let mut ukuran_baru: HashMap<Uuid, String> = pegawai
            .ukuran
            .iter()
            .map(|u| (u.pakaian_id, u.ukuran.clone()))
            .collect();
        let mut hijab_baru = pegawai.with_hijab;
        let galat_sebelum = cat.total;

        if let Some(c) = kol_hijab {
            match baca_hijab(sel(c)) {
                Ok(None) => {}
                Ok(Some(true)) if jk == "L" => cat.tambah(
                    baris.nomor,
                    Some(&nip),
                    KOLOM_HIJAB,
                    "Pilihan berhijab hanya untuk pegawai perempuan.".to_string(),
                ),
                Ok(Some(v)) => hijab_baru = v,
                Err(()) => cat.tambah(
                    baris.nomor,
                    Some(&nip),
                    KOLOM_HIJAB,
                    format!(
                        "\"{}\" tidak dikenal. Isi Y (ya) atau T (tidak).",
                        sel(c).trim()
                    ),
                ),
            }
        }

        for &(c, i) in &kol_ukuran {
            let item: &PengajuanPakaianItem = &roster.pakaian[i];
            let judul = &judul_pakaian[i];
            let nilai = sel(c).trim();
            if nilai.is_empty() || nilai == "-" {
                continue;
            }
            if !berlaku_untuk(item, &jk) {
                cat.tambah(
                    baris.nomor,
                    Some(&nip),
                    judul,
                    format!(
                        "Kolom ini tidak berlaku untuk pegawai {}. Kosongkan selnya.",
                        if jk == "L" { "laki-laki" } else { "perempuan" }
                    ),
                );
                continue;
            }
            let kode = item.spesifikasi_ukuran_group.to_uppercase();
            let sah = match aturan.get(&kode) {
                Some((grup, daftar)) => validasi_ukuran(grup, daftar, nilai).map_err(|e| {
                    // Pesan dari aturan bersama menyebut kode grup; operator perlu pilihannya.
                    if grup.is_teks() {
                        e
                    } else {
                        format!(
                            "Ukuran \"{nilai}\" tidak ada di daftar. Pilihan: {}",
                            pilihan_ringkas(daftar)
                        )
                    }
                }),
                // Grup yang sudah tak ada (kolom kampanye lama): diterima apa adanya, seperti
                // pada penyimpanan per pegawai.
                None => Ok(nilai.to_string()),
            };
            match sah {
                Ok(v) => {
                    ukuran_baru.insert(item.id, v);
                }
                Err(pesan) => cat.tambah(baris.nomor, Some(&nip), judul, pesan),
            }
        }

        if cat.total > galat_sebelum {
            continue;
        }

        // Bandingkan dengan yang tersimpan: hanya yang berubah yang ditulis.
        let mut baru: Vec<(Uuid, String)> = ukuran_baru.into_iter().collect();
        baru.sort_by_key(|(id, _)| *id);
        let mut lama: Vec<(Uuid, String)> = pegawai
            .ukuran
            .iter()
            .map(|u| (u.pakaian_id, u.ukuran.clone()))
            .collect();
        lama.sort_by_key(|(id, _)| *id);
        if baru == lama && hijab_baru == pegawai.with_hijab {
            hasil.tetap += 1;
        } else {
            diubah.push(PegawaiImpor {
                nip,
                with_hijab: hijab_baru,
                ukuran: baru,
            });
        }
    }

    if cat.total == 0 {
        hasil.diubah = diubah;
    }
    selesai(cat, hasil)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pakaian_dinas::models::UkuranPegawaiItem;

    const NIP_A: &str = "199203142014031001"; // L
    const NIP_B: &str = "199203142014031002"; // P

    fn item(spek: &str, grup: &str, gender: Option<&str>) -> PengajuanPakaianItem {
        PengajuanPakaianItem {
            id: Uuid::new_v4(),
            jenis_pakaian_nama: "PDH".to_string(),
            spesifikasi_id: Uuid::new_v4(),
            spesifikasi_nama: spek.to_string(),
            spesifikasi_ukuran_group: grup.to_string(),
            subspesifikasi_id: None,
            subspesifikasi_nama: None,
            subspesifikasi_gender: gender.map(str::to_string),
            gambar_versi: None,
        }
    }

    fn pegawai(nip: &str, jk: &str, ukuran: Vec<UkuranPegawaiItem>) -> RosterPegawai {
        RosterPegawai {
            nip: nip.to_string(),
            nama: format!("Pegawai {nip}"),
            jabatan: None,
            pangkat: None,
            gol_kd: None,
            eselon: None,
            jenis_kelamin: jk.to_string(),
            jenis: None,
            foto: None,
            with_hijab: false,
            ukuran,
            saran: Vec::new(),
            sudah_diisi: false,
            dikeluarkan: false,
        }
    }

    struct Dunia {
        roster: RosterPengisian,
        aturan: HashMap<String, (UkuranGrup, Vec<String>)>,
        baju: PengajuanPakaianItem,
        muslimah: PengajuanPakaianItem,
        nama_dada: PengajuanPakaianItem,
    }

    fn dunia() -> Dunia {
        let baju = item("Baju", "BAJU", None);
        let muslimah = item("Baju Muslimah", "BAJU", Some("P"));
        let nama_dada = item("Nama Dada", "NAMA_DADA", None);
        // Dari JSON, bukan literal struct: tes ini tak boleh pecah setiap kali grup ukuran
        // mendapat kolom baru.
        let g = |kode: &str, tipe: &str| -> UkuranGrup {
            serde_json::from_value(serde_json::json!({
                "kode": kode, "nama": kode, "tipe": tipe, "urutan": 1, "is_active": true
            }))
            .unwrap()
        };
        let aturan = HashMap::from([
            (
                "BAJU".to_string(),
                (
                    g("BAJU", "PILIHAN"),
                    ["S", "M", "L", "XL"].map(str::to_string).to_vec(),
                ),
            ),
            (
                "NAMA_DADA".to_string(),
                (g("NAMA_DADA", "TEKS"), Vec::new()),
            ),
        ]);
        let mut dikeluarkan = pegawai("199203142014031003", "L", Vec::new());
        dikeluarkan.dikeluarkan = true;
        let roster = RosterPengisian {
            pengajuan_satker_id: Uuid::new_v4(),
            pengajuan_nama: "P".to_string(),
            satker_kode: "SKR001".to_string(),
            satker_nama: None,
            aktivitas_id: 1000,
            dapat_diubah: true,
            roster_snapshot_at: None,
            pakaian: vec![baju.clone(), muslimah.clone(), nama_dada.clone()],
            pegawai: vec![
                pegawai(
                    NIP_A,
                    "L",
                    vec![UkuranPegawaiItem {
                        pakaian_id: baju.id,
                        ukuran: "M".to_string(),
                    }],
                ),
                pegawai(NIP_B, "P", Vec::new()),
                dikeluarkan,
            ],
        };
        Dunia {
            roster,
            aturan,
            baju,
            muslimah,
            nama_dada,
        }
    }

    fn baris(nomor: u32, sel: &[&str]) -> BarisLembar {
        BarisLembar {
            nomor,
            sel: sel.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn kepala() -> BarisLembar {
        baris(
            1,
            &[
                "NIP",
                "Nama",
                "Jenis Kelamin",
                "Berhijab (Y/T)",
                "Baju",
                "Baju Muslimah",
                "Nama Dada",
            ],
        )
    }

    fn periksa(d: &Dunia, isi: Vec<BarisLembar>) -> HasilPeriksa {
        let mut l = vec![kepala()];
        l.extend(isi);
        periksa_impor(&l, &d.roster, &d.aturan)
    }

    #[test]
    fn a_valid_file_yields_the_changed_employees_in_their_final_state() {
        let d = dunia();
        let h = periksa(
            &d,
            vec![
                baris(2, &[NIP_A, "x", "L", "", "XL", "-", "BUDI"]),
                baris(3, &[NIP_B, "x", "P", "Y", "s", "m", ""]),
            ],
        );
        assert!(h.galat.is_empty(), "{:?}", h.galat);
        assert_eq!(h.diubah.len(), 2);
        let a = h.diubah.iter().find(|p| p.nip == NIP_A).unwrap();
        assert!(a.ukuran.contains(&(d.baju.id, "XL".to_string())), "diganti");
        assert!(a.ukuran.contains(&(d.nama_dada.id, "BUDI".to_string())));
        let b = h.diubah.iter().find(|p| p.nip == NIP_B).unwrap();
        assert!(b.with_hijab);
        assert!(
            b.ukuran.contains(&(d.baju.id, "S".to_string())),
            "ejaan dari daftar, bukan dari berkas (s → S)"
        );
        assert!(b.ukuran.contains(&(d.muslimah.id, "M".to_string())));
    }

    #[test]
    fn an_empty_cell_changes_nothing_and_an_unchanged_row_is_not_written() {
        let d = dunia();
        // NIP_A sudah M; berkas mengulang M dan mengosongkan sisanya.
        let h = periksa(&d, vec![baris(2, &[NIP_A, "x", "L", "", "M", "-", ""])]);
        assert!(h.galat.is_empty(), "{:?}", h.galat);
        assert!(h.diubah.is_empty());
        assert_eq!(h.tetap, 1);
        // Sel kosong tidak menghapus ukuran yang sudah ada.
        let h = periksa(&d, vec![baris(2, &[NIP_A, "x", "L", "", "", "", "ANI"])]);
        let a = &h.diubah[0];
        assert!(
            a.ukuran.contains(&(d.baju.id, "M".to_string())),
            "ukuran Baju yang sudah tersimpan tetap: {a:?}"
        );
    }

    #[test]
    fn errors_name_the_row_the_nip_and_the_column() {
        let d = dunia();
        let h = periksa(
            &d,
            vec![
                baris(2, &[NIP_A, "x", "L", "", "XXXL", "", ""]),
                baris(3, &[NIP_B, "x", "P", "mungkin", "", "", ""]),
            ],
        );
        assert_eq!(h.galat_total, 2, "{:?}", h.galat);
        let g = &h.galat[0];
        assert_eq!(
            (g.baris, g.nip.as_deref(), g.kolom.as_str()),
            (2, Some(NIP_A), "Baju")
        );
        assert!(
            g.pesan.contains("XXXL") && g.pesan.contains("S, M, L, XL"),
            "{}",
            g.pesan
        );
        let g = &h.galat[1];
        assert_eq!((g.baris, g.kolom.as_str()), (3, KOLOM_HIJAB));
        assert!(
            g.pesan.contains("Y") && g.pesan.contains("T"),
            "{}",
            g.pesan
        );
        assert!(
            h.diubah.is_empty(),
            "satu galat pun berarti tak ada yang disimpan"
        );
    }

    #[test]
    fn every_error_is_reported_not_just_the_first() {
        let d = dunia();
        let h = periksa(
            &d,
            vec![
                baris(2, &[NIP_A, "", "", "", "ZZ", "", ""]),
                baris(3, &["199999999999999999", "", "", "", "M", "", ""]),
                baris(4, &["", "", "", "", "M", "", ""]),
                baris(5, &[NIP_A, "", "", "", "M", "", ""]),
            ],
        );
        let pesan: Vec<_> = h
            .galat
            .iter()
            .map(|g| (g.baris, g.pesan.as_str()))
            .collect();
        assert_eq!(h.galat_total, 4, "{pesan:?}");
        assert!(pesan[0].1.contains("tidak ada di daftar"));
        assert!(pesan[1].1.contains("tidak terdaftar"));
        assert!(pesan[2].1.contains("NIP kosong"));
        assert!(
            pesan[3].1.contains("baris 2"),
            "NIP kembar menunjuk baris pertama: {}",
            pesan[3].1
        );
    }

    #[test]
    fn a_column_that_does_not_apply_to_the_gender_is_refused_when_filled() {
        let d = dunia();
        let h = periksa(&d, vec![baris(2, &[NIP_A, "", "L", "", "", "M", ""])]);
        assert_eq!(h.galat.len(), 1, "{:?}", h.galat);
        assert_eq!(h.galat[0].kolom, "Baju Muslimah");
        assert!(h.galat[0].pesan.contains("laki-laki"));
        // Berhijab untuk laki-laki juga ditolak.
        let h = periksa(&d, vec![baris(2, &[NIP_A, "", "L", "Y", "", "", ""])]);
        assert_eq!(h.galat[0].kolom, KOLOM_HIJAB);
    }

    #[test]
    fn an_excluded_employee_and_a_stranger_are_refused() {
        let d = dunia();
        let h = periksa(
            &d,
            vec![baris(2, &["199203142014031003", "", "", "", "M", "", ""])],
        );
        assert!(
            h.galat[0].pesan.contains("dikeluarkan"),
            "{}",
            h.galat[0].pesan
        );
        let h = periksa(
            &d,
            vec![baris(2, &["111111111111111111", "", "", "", "M", "", ""])],
        );
        assert!(h.galat[0].pesan.contains("tidak terdaftar"));
    }

    #[test]
    fn a_nip_that_excel_turned_into_a_number_is_named_as_such() {
        let d = dunia();
        let h = periksa(
            &d,
            vec![baris(2, &["1.99203142014031E+17", "", "", "", "M", "", ""])],
        );
        assert!(
            h.galat[0].pesan.contains("terbaca sebagai angka"),
            "{}",
            h.galat[0].pesan
        );
        let h = periksa(
            &d,
            vec![baris(2, &["19920314201403100a", "", "", "", "M", "", ""])],
        );
        assert!(
            h.galat[0].pesan.contains("angka saja"),
            "{}",
            h.galat[0].pesan
        );
    }

    #[test]
    fn a_wrong_template_is_refused_as_a_whole_with_a_sentence() {
        let d = dunia();
        // Judul kolom asing.
        let mut l = vec![baris(1, &["NIP", "Sepatu PDL"])];
        l.push(baris(2, &[NIP_A, "42"]));
        let h = periksa_impor(&l, &d.roster, &d.aturan);
        assert!(h.galat[0].pesan.contains("tidak dikenal"), "{:?}", h.galat);
        assert!(h.diubah.is_empty());
        // Tanpa kolom NIP.
        let l = vec![baris(1, &["Nama", "Baju"]), baris(2, &["x", "M"])];
        let h = periksa_impor(&l, &d.roster, &d.aturan);
        assert!(h.galat[0].pesan.contains("Kolom NIP"));
        // Kosong.
        let h = periksa_impor(&[], &d.roster, &d.aturan);
        assert!(h.galat[0].pesan.contains("kosong"));
    }

    #[test]
    fn a_text_column_takes_free_text_up_to_its_limit() {
        let d = dunia();
        let h = periksa(
            &d,
            vec![baris(2, &[NIP_A, "", "", "", "", "", &"A".repeat(101)])],
        );
        assert_eq!(h.galat.len(), 1);
        assert_eq!(h.galat[0].kolom, "Nama Dada");
        assert!(h.galat[0].pesan.contains("100"), "{}", h.galat[0].pesan);
    }

    #[test]
    fn the_error_list_is_capped_but_the_total_is_true() {
        let d = dunia();
        let isi: Vec<_> = (0..250u32)
            .map(|i| baris(i + 2, &[&format!("9{i:017}"), "", "", "", "M", "", ""]))
            .collect();
        let h = periksa(&d, isi);
        assert_eq!(h.galat.len(), MAKS_GALAT);
        assert_eq!(h.galat_total, 250);
    }

    #[test]
    fn a_file_with_only_some_columns_is_fine() {
        let d = dunia();
        let l = vec![baris(1, &["NIP", "Nama Dada"]), baris(2, &[NIP_A, "BUDI"])];
        let h = periksa_impor(&l, &d.roster, &d.aturan);
        assert!(h.galat.is_empty(), "{:?}", h.galat);
        let a = &h.diubah[0];
        assert!(
            a.ukuran.contains(&(d.baju.id, "M".to_string())),
            "kolom yang tak ada di berkas tak disentuh"
        );
        assert!(a.ukuran.contains(&(d.nama_dada.id, "BUDI".to_string())));
    }
}
