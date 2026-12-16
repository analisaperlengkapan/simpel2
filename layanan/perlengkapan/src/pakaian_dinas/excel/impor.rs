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
    PengajuanPakaianItem, RosterPegawai, RosterPengisian, UkuranGrup, ada_pilihan_hijab,
};
use crate::pakaian_dinas::validasi_ukuran::validasi_ukuran;
use crate::pakaian_dinas::xlsx_ukuran::{
    ALIAS_HIJAB, BarisLembar, KOLOM_HIJAB, KOLOM_JENIS_KELAMIN, KOLOM_NAMA, KOLOM_NIP, Penanda,
    berlaku_untuk, col_huruf, judul_kolom_unik,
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

/// Potongan teks sel untuk pesan galat.
fn ringkas_teks(s: &str) -> String {
    const BATAS: usize = 30;
    let s = s.trim();
    if s.chars().count() <= BATAS {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(BATAS).collect::<String>())
    }
}

/// Pesan untuk sel yang berisi galat Excel (`#N/A`, `#REF!`, ...): bukan isian pengguna.
fn pesan_galat_sel(teks: &str) -> String {
    format!(
        "Sel berisi galat Excel ({}), bukan isian. Perbaiki rumusnya atau ketik isiannya langsung.",
        ringkas_teks(teks)
    )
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

/// Berkas harus memuat penanda dan penanda itu harus menunjuk pengajuan-satker halaman ini.
fn periksa_penanda(penanda: Option<&Penanda>, roster: &RosterPengisian) -> Result<(), String> {
    match penanda {
        None => Err(
            "Berkas ini tidak memuat penanda pengajuan, jadi tidak dapat dipastikan untuk pengajuan \
             mana ia diisi. Unduh berkas dari halaman pengisian ini, isi, lalu unggah kembali \
             (berkas buatan sendiri, atau hasil unduhan versi lama, tidak dapat dipakai)."
                .to_string(),
        ),
        Some(p) if p.pengajuan_satker_id == roster.pengajuan_satker_id => Ok(()),
        Some(p) => Err(format!(
            "Berkas ini diunduh untuk pengajuan \"{}\" satker {}, sedangkan halaman ini untuk \
             pengajuan \"{}\" satker {}. Unduh berkas dari halaman pengisian ini.",
            p.pengajuan_nama, p.satker_kode, roster.pengajuan_nama, roster.satker_kode
        )),
    }
}

/// Periksa seluruh berkas terhadap roster dan aturan grup.
pub fn periksa_impor(
    lembar: &[BarisLembar],
    penanda: Option<&Penanda>,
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
    // Aturan yang sama dengan templat dan layar: kolom Berhijab ada hanya bila kampanye menawarkannya.
    let hijab_berlaku = ada_pilihan_hijab(&roster.pakaian);

    // Berkas ini untuk pengajuan-satker yang mana? Diperiksa PERTAMA dan menolak seluruh berkas:
    // pegawai dan judul kolom yang sama persis bisa ada di dua kampanye.
    if let Err(pesan) = periksa_penanda(penanda, roster) {
        cat.tambah(0, None, "", pesan);
        return selesai(cat, HasilPeriksa::default());
    }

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
    // Kolom yang judulnya terisi (judul yang tak dikenal pun, sudah dilaporkan di bawah). Isi di
    // kolom TANPA judul tak dapat dibaca dan dilaporkan per baris.
    let mut berjudul = vec![false; kepala.sel.len()];
    for (c, teks) in kepala.sel.iter().enumerate() {
        let h = norm(teks);
        if h.is_empty() {
            continue;
        }
        berjudul[c] = true;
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
        } else if h == norm(KOLOM_HIJAB) || ALIAS_HIJAB.iter().any(|a| h == norm(a)) {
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

        // Isi di kolom TANPA judul (judulnya kosong, atau di kanan judul terakhir) tak dapat dibaca.
        // Kolom pemisah yang kosong tak berbahaya; yang berisi berarti ukuran ditaruh di tempat
        // yang salah, dan bila didiamkan berkas "berhasil" tanpa menyimpannya.
        let nip_untuk_galat = baca_nip(sel(kol_nip)).ok();
        for c in 0..baris.sel.len() {
            let isi = sel(c).trim();
            if isi.is_empty() || berjudul.get(c).copied().unwrap_or(false) {
                continue;
            }
            let huruf = col_huruf(c);
            cat.tambah(
                baris.nomor,
                nip_untuk_galat.as_deref(),
                &format!("(kolom {huruf} tanpa judul)"),
                format!(
                    "Ada isi \"{}\" di kolom {huruf} yang tanpa judul, jadi tidak dapat dibaca dan tidak akan disimpan. Pindahkan ke kolom yang berjudul, atau kosongkan sel itu.",
                    ringkas_teks(isi)
                ),
            );
        }

        let nip_dibaca = if baris.galat_sel.contains(&kol_nip) {
            Err(pesan_galat_sel(sel(kol_nip)))
        } else {
            baca_nip(sel(kol_nip))
        };
        let nip = match nip_dibaca {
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
        // Baris yang tak diisi apa pun tak mengubah apa pun: identitasnya sudah diperiksa di atas,
        // dan jenis kelamin yang tak terpakai hanya menghalangi PERUBAHAN, bukan pegawai yang
        // dibiarkan. Tanpa ini satu baris yang tak disentuh menolak ukuran semua pegawai lain.
        let ada_usulan = kol_hijab.is_some_and(|c| !sel(c).trim().is_empty())
            || kol_ukuran.iter().any(|&(c, _)| {
                let nilai = sel(c).trim();
                !nilai.is_empty() && nilai != "-"
            });
        if !ada_usulan {
            hasil.tetap += 1;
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
        // Berkas ini menyatakan pilihan hijab secara EKSPLISIT (sel Y/T yang sah) untuk pegawai
        // perempuan. `with_hijab` pada roster bisa berasal dari saran profil (belum ada pilihan
        // tersimpan pada kampanye ini), jadi pilihan yang sama dengan saran itu tetap harus dicatat.
        let mut hijab_eksplisit = false;
        let galat_sebelum = cat.total;

        // Kampanye tanpa pakaian yang menawarkan pilihan hijab tak punya kolom itu. Berkas hasil unduhan SEBELUM
        // V030 masih membawanya, dan operator yang mengisinya sah: kolom "Berhijab" bawaan dipensiunkan, bukan
        // salah isi. Selnya DIABAIKAN (tak ditolak, tak menimpa jawaban tersimpan) supaya ukuran yang valid
        // di berkas yang sama tetap tersimpan. Kolom ukuran referensi tetap divalidasi seperti biasa.
        if let Some(c) = kol_hijab.filter(|_| hijab_berlaku) {
            let dibaca = if baris.galat_sel.contains(&c) {
                cat.tambah(
                    baris.nomor,
                    Some(&nip),
                    KOLOM_HIJAB,
                    pesan_galat_sel(sel(c)),
                );
                Ok(None)
            } else {
                baca_hijab(sel(c))
            };
            match dibaca {
                Ok(None) => {}
                Ok(Some(true)) if jk == "L" => cat.tambah(
                    baris.nomor,
                    Some(&nip),
                    KOLOM_HIJAB,
                    "Pilihan berhijab hanya untuk pegawai perempuan.".to_string(),
                ),
                Ok(Some(v)) => {
                    hijab_baru = v;
                    // Kolom hijab bukan untuk laki-laki (templat mengosongkannya): "T" yang
                    // diketik di sana tak membuat baris partisipasi tanpa isi.
                    hijab_eksplisit = jk == "P";
                }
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
            if baris.galat_sel.contains(&c) {
                cat.tambah(baris.nomor, Some(&nip), judul, pesan_galat_sel(nilai));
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
        // Pilihan eksplisit yang belum tersimpan adalah perubahan walau nilainya sama dengan saran
        // profil: tanpa itu berkas "berhasil", tak ada baris partisipasi yang dibuat, dan templat
        // berikutnya masih mengosongkan selnya. Setelah tersimpan, mengunggah yang sama lagi no-op.
        let hijab_perlu_dicatat = hijab_eksplisit && !pegawai.hijab_tersimpan;
        if baru == lama && hijab_baru == pegawai.with_hijab && !hijab_perlu_dicatat {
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
            jenis_ada_pilihan_hijab: true,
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
            hijab_tersimpan: false,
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
            jalur_pusat: false,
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
            galat_sel: Vec::new(),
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

    /// Penanda yang dimuat berkas unduhan halaman ini.
    fn penanda_dunia(d: &Dunia) -> Penanda {
        Penanda {
            pengajuan_satker_id: d.roster.pengajuan_satker_id,
            satker_kode: d.roster.satker_kode.clone(),
            pengajuan_nama: d.roster.pengajuan_nama.clone(),
        }
    }

    fn periksa(d: &Dunia, isi: Vec<BarisLembar>) -> HasilPeriksa {
        let mut l = vec![kepala()];
        l.extend(isi);
        periksa_impor(&l, Some(&penanda_dunia(d)), &d.roster, &d.aturan)
    }

    /// Seperti `periksa`, tetapi dengan baris judul sendiri.
    fn periksa_dengan(d: &Dunia, kepala: BarisLembar, isi: Vec<BarisLembar>) -> HasilPeriksa {
        let mut l = vec![kepala];
        l.extend(isi);
        periksa_impor(&l, Some(&penanda_dunia(d)), &d.roster, &d.aturan)
    }

    /// Baris dengan sel-sel yang berisi galat Excel pada indeks `galat`.
    fn baris_galat(nomor: u32, sel: &[&str], galat: &[usize]) -> BarisLembar {
        BarisLembar {
            galat_sel: galat.to_vec(),
            ..baris(nomor, sel)
        }
    }

    fn tanpa_pilihan_hijab(d: &mut Dunia) {
        for p in &mut d.roster.pakaian {
            p.jenis_ada_pilihan_hijab = false;
        }
    }

    #[test]
    fn a_workbook_downloaded_before_the_hijab_column_was_retired_still_imports_its_sizes() {
        // Berkas unduhan sebelum V030 membawa kolom "Berhijab" yang terisi. Kolom itu dipensiunkan: selnya
        // diabaikan (tanpa galat, tanpa menimpa jawaban tersimpan), dan ukuran yang valid tetap tersimpan.
        for nilai in ["Y", "T", "x-bukan-pilihan"] {
            let mut d = dunia();
            tanpa_pilihan_hijab(&mut d);
            let h = periksa(&d, vec![baris(2, &[NIP_B, "", "", nilai, "M", "", ""])]);
            assert_eq!(h.galat_total, 0, "{nilai}: {:?}", h.galat);
            assert_eq!(h.diubah.len(), 1, "ukuran yang valid tetap tersimpan");
        }
    }

    #[test]
    fn a_campaign_without_a_hijab_option_ignores_an_empty_hijab_cell_and_still_saves_the_size() {
        let mut d = dunia();
        tanpa_pilihan_hijab(&mut d);
        let h = periksa(&d, vec![baris(2, &[NIP_B, "", "", "", "M", "", ""])]);
        assert_eq!(h.galat_total, 0, "{:?}", h.galat);
        assert_eq!(h.diubah.len(), 1);
        assert!(!h.diubah[0].with_hijab, "tak ada jawaban hijab yang dibuat");
        assert_eq!(h.diubah[0].ukuran.len(), 1);
    }

    #[test]
    fn a_file_without_the_hijab_column_is_read_by_header_name_on_a_campaign_without_the_option() {
        // Bentuk berkas yang kini dibuat penulis untuk kampanye tanpa pilihan hijab: kolom pakaian
        // bergeser satu ke kiri, dan pembaca tak boleh bergantung pada posisi.
        let mut d = dunia();
        tanpa_pilihan_hijab(&mut d);
        let kepala_baru = baris(
            1,
            &[
                "NIP",
                "Nama",
                "Jenis Kelamin",
                "Baju",
                "Baju Muslimah",
                "Nama Dada",
            ],
        );
        let h = periksa_dengan(
            &d,
            kepala_baru,
            vec![baris(2, &[NIP_B, "", "", "M", "", ""])],
        );
        assert_eq!(h.galat_total, 0, "{:?}", h.galat);
        assert_eq!(h.diubah.len(), 1);
        assert_eq!(h.diubah[0].ukuran.len(), 1);
    }

    #[test]
    fn an_excel_error_in_a_cell_that_would_be_read_is_refused_not_saved_as_text() {
        // `#N/A` dari rumus pencarian lolos aturan nama dada (teks pendek tak kosong) dan tersimpan
        // sebagai nama: berkas ditolak dengan sebutan sel dan galatnya.
        let d = dunia();
        for (sel, galat, kolom) in [
            ([NIP_A, "", "", "", "", "", "#N/A"], [6usize], "Nama Dada"),
            ([NIP_A, "", "", "", "#REF!", "", ""], [4], "Baju"),
            (
                [NIP_B, "", "", "#VALUE!", "", "", ""],
                [3],
                "Berhijab (Y/T)",
            ),
        ] {
            let h = periksa(&d, vec![baris_galat(2, &sel, &galat)]);
            assert_eq!(h.galat_total, 1, "{kolom}: {:?}", h.galat);
            let g = &h.galat[0];
            assert_eq!((g.baris, g.kolom.as_str()), (2, kolom), "{g:?}");
            assert!(
                g.pesan.contains("galat Excel") && g.pesan.contains(sel[galat[0]]),
                "{}",
                g.pesan
            );
            assert!(h.diubah.is_empty());
        }
        // Teks yang kebetulan berbunyi #N/A tetapi BUKAN sel galat tetap isian biasa.
        let h = periksa(&d, vec![baris(2, &[NIP_A, "", "", "", "", "", "#N/A"])]);
        assert_eq!(h.galat_total, 0, "{:?}", h.galat);
    }

    #[test]
    fn sizes_under_a_blank_or_missing_heading_are_reported_not_dropped() {
        let d = dunia();
        // Judul di kolom H kosong; sepatu "XL" ditempel di bawahnya, sedangkan Baju terisi benar.
        let kepala = baris(
            1,
            &[
                "NIP",
                "Nama",
                "Jenis Kelamin",
                "Berhijab (Y/T)",
                "Baju",
                "Baju Muslimah",
                "Nama Dada",
                "",
            ],
        );
        let h = periksa_dengan(
            &d,
            kepala.clone(),
            vec![baris(2, &[NIP_A, "", "", "", "L", "", "", "XL"])],
        );
        assert_eq!(h.galat_total, 1, "{:?}", h.galat);
        let g = &h.galat[0];
        assert_eq!((g.baris, g.nip.as_deref()), (2, Some(NIP_A)));
        assert!(
            g.kolom.contains('H') && g.pesan.contains("tanpa judul"),
            "{g:?}"
        );
        assert!(h.diubah.is_empty(), "Baju yang benar pun tak disimpan");
        // Di kanan judul terakhir (tak ada sel judul sama sekali): kolom I.
        let h = periksa_dengan(
            &d,
            kepala,
            vec![baris(2, &[NIP_A, "", "", "", "L", "", "", "", "M"])],
        );
        assert_eq!(h.galat_total, 1, "{:?}", h.galat);
        assert!(h.galat[0].kolom.contains('I'), "{:?}", h.galat[0]);
        // Kolom pemisah yang KOSONG tetap tak berbahaya.
        let h = periksa_dengan(
            &d,
            baris(1, &["NIP", "", "Baju"]),
            vec![baris(2, &[NIP_A, "", "L"])],
        );
        assert_eq!(h.galat_total, 0, "{:?}", h.galat);
    }

    #[test]
    fn a_row_nobody_edited_does_not_block_the_others_even_with_an_unusable_gender() {
        let mut d = dunia();
        d.roster
            .pegawai
            .push(pegawai("199203142014031004", "", Vec::new()));
        d.roster
            .pegawai
            .push(pegawai("199203142014031005", "X", Vec::new()));
        // Baris itu dibiarkan (sel ukuran kosong), pegawai lain terisi benar.
        let h = periksa(
            &d,
            vec![
                baris(2, &["199203142014031004", "", "", "", "", "", ""]),
                baris(3, &["199203142014031005", "", "", "", "", "", ""]),
                baris(4, &[NIP_A, "", "", "", "L", "", ""]),
            ],
        );
        assert_eq!(h.galat_total, 0, "{:?}", h.galat);
        assert_eq!(h.diubah.len(), 1);
        assert_eq!(h.diubah[0].nip, NIP_A);
        // Mengisi ukuran untuk pegawai yang jenis kelaminnya tak terpakai tetap ditolak.
        let h = periksa(
            &d,
            vec![baris(2, &["199203142014031004", "", "", "", "L", "", ""])],
        );
        assert_eq!(h.galat_total, 1, "{:?}", h.galat);
        assert_eq!(h.galat[0].kolom, "Jenis Kelamin");
        // Begitu pula mengubah pilihan berhijab.
        let h = periksa(
            &d,
            vec![baris(2, &["199203142014031005", "", "", "Y", "", "", ""])],
        );
        assert_eq!(h.galat_total, 1, "{:?}", h.galat);
    }

    #[test]
    fn a_garment_named_berhijab_is_a_garment_column_and_not_the_hijab_field() {
        let mut d = dunia();
        let lengkap = item("Berhijab Lengkap", "BAJU", Some("P"));
        d.roster.pakaian.push(lengkap.clone());
        let kepala = baris(1, &["NIP", "Berhijab (Y/T)", "Baju", "Berhijab Lengkap"]);
        let h = periksa_dengan(&d, kepala, vec![baris(2, &[NIP_B, "Y", "", "L"])]);
        assert_eq!(h.galat_total, 0, "{:?}", h.galat);
        let p = &h.diubah[0];
        assert!(p.with_hijab, "kolom Berhijab (Y/T) tetap kolom hijab");
        assert_eq!(
            p.ukuran,
            vec![(lengkap.id, "L".to_string())],
            "ukuran pakaian 'Berhijab Lengkap' tersimpan sebagai ukuran, bukan dibaca sebagai Y/T"
        );
    }

    #[test]
    fn a_template_for_the_largest_satker_comes_back_untouched() {
        // Kejaksaan Agung: 5.649 pegawai untuk PDH dan PDU-I 2027; unggahan yang tak diubah harus lolos dan
        // tak menulis apa pun. Ujung atas: tepat sebanyak yang batas baris izinkan (judul ikut dihitung).
        use crate::pakaian_dinas::xlsx_ukuran::{
            MAKS_BARIS, baca_lembar, baca_penanda, buat_template,
        };
        for n in [5_649usize, MAKS_BARIS - 1] {
            let mut d = dunia();
            let baju = d.baju.clone();
            d.roster.pegawai = (0..n)
                .map(|i| {
                    let nip = format!("19{i:016}");
                    pegawai(
                        &nip,
                        if i % 2 == 0 { "L" } else { "P" },
                        vec![UkuranPegawaiItem {
                            pakaian_id: baju.id,
                            ukuran: "M".to_string(),
                        }],
                    )
                })
                .collect();
            let bytes = buat_template(&d.roster, &d.aturan).expect("templat");
            let lembar = baca_lembar(&bytes).expect("templat sebesar itu terbaca");
            assert_eq!(lembar.len(), n + 1, "judul + satu baris per pegawai");
            let h = periksa_impor(&lembar, baca_penanda(&bytes).as_ref(), &d.roster, &d.aturan);
            assert_eq!(h.galat_total, 0, "n={n}: {:?}", h.galat);
            assert_eq!(h.baris_dibaca, n);
            assert_eq!(h.diubah.len(), 0, "tak diubah, tak ada yang ditulis");
        }
    }

    #[test]
    fn an_untouched_template_with_a_garment_called_nama_is_accepted() {
        // Pakaian bernama "Nama" bertabrakan dengan judul tetap "Nama": berkas unduhan yang tak
        // diubah ditolak sebagai "judul ganda".
        use crate::pakaian_dinas::xlsx_ukuran::{baca_lembar, baca_penanda, buat_template};
        let mut d = dunia();
        for nama in ["Nama", "NIP", "Jenis Kelamin", "Berhijab (Y/T)", "Hijab"] {
            d.roster.pakaian.push(item(nama, "BAJU", None));
        }
        let bytes = buat_template(&d.roster, &d.aturan).expect("templat");
        let lembar = baca_lembar(&bytes).expect("terbaca");
        let h = periksa_impor(&lembar, baca_penanda(&bytes).as_ref(), &d.roster, &d.aturan);
        assert_eq!(h.galat_total, 0, "{:?}", h.galat);
        assert_eq!(h.diubah.len(), 0, "tak diubah, tak ada yang ditulis");
    }

    #[test]
    fn an_explicit_hijab_choice_equal_to_the_profile_default_is_still_recorded() {
        // Profil menyarankan Y, tetapi kampanye ini belum punya pilihan tersimpan (templat
        // mengosongkan selnya). Operator mengisi Y dan membiarkan ukuran untuk nanti: pilihan itu
        // harus tercatat walau sama dengan saran, kalau tidak berkas "berhasil" tanpa menyimpan
        // apa pun dan templat berikutnya masih kosong.
        let mut d = dunia();
        let atur = |d: &mut Dunia, tersimpan: bool| {
            let sari = d
                .roster
                .pegawai
                .iter_mut()
                .find(|p| p.nip == NIP_B)
                .unwrap();
            sari.with_hijab = true;
            sari.hijab_tersimpan = tersimpan;
        };
        atur(&mut d, false);

        // Sel kosong: tak ada yang diusulkan, tak ada yang berubah.
        let h = periksa(&d, vec![baris(2, &[NIP_B, "", "", "", "", "", ""])]);
        assert_eq!(
            (h.galat_total, h.diubah.len(), h.tetap),
            (0, 0, 1),
            "{:?}",
            h.galat
        );

        // Y eksplisit, sama dengan saran profil: DICATAT (baris partisipasi dibuat, tanpa ukuran).
        let h = periksa(&d, vec![baris(2, &[NIP_B, "", "", "Y", "", "", ""])]);
        assert_eq!(h.galat_total, 0, "{:?}", h.galat);
        assert_eq!(
            h.diubah.len(),
            1,
            "pilihan eksplisit yang sama dengan saran tetap dicatat"
        );
        assert_eq!(h.tetap, 0);
        let p = &h.diubah[0];
        assert_eq!(p.nip, NIP_B);
        assert!(
            p.with_hijab && p.ukuran.is_empty(),
            "hanya pilihan hijab, tanpa ukuran: {p:?}"
        );
        // T eksplisit, beda dari saran: tentu dicatat.
        let h = periksa(&d, vec![baris(2, &[NIP_B, "", "", "T", "", "", ""])]);
        assert_eq!(h.diubah.len(), 1);
        assert!(!h.diubah[0].with_hijab);

        // Sesudah tersimpan, mengunggah pilihan yang SAMA lagi adalah no-op; yang berbeda tidak.
        atur(&mut d, true);
        let h = periksa(&d, vec![baris(2, &[NIP_B, "", "", "Y", "", "", ""])]);
        assert_eq!(
            (h.diubah.len(), h.tetap),
            (0, 1),
            "ulang unggah tak mengubah apa pun"
        );
        let h = periksa(&d, vec![baris(2, &[NIP_B, "", "", "T", "", "", ""])]);
        assert_eq!(
            h.diubah.len(),
            1,
            "mengganti pilihan tersimpan tetap perubahan"
        );

        // Pilihan hijab hanya bermakna bagi perempuan: "T" pada laki-laki tak membuat baris apa pun.
        let h = periksa(&d, vec![baris(2, &[NIP_A, "", "", "T", "", "", ""])]);
        assert_eq!(
            (h.galat_total, h.diubah.len(), h.tetap),
            (0, 0, 1),
            "{:?}",
            h.galat
        );
    }

    #[test]
    fn a_workbook_without_a_marker_or_from_another_campaign_is_refused_whole() {
        // Dua kampanye untuk satu satker memuat pegawai dan judul kolom yang sama: tanpa penanda,
        // berkas kampanye pertama yang diunggah di halaman kampanye kedua menimpa ukuran di sana.
        let d = dunia();
        let isi = vec![kepala(), baris(2, &[NIP_A, "", "", "", "XL", "", ""])];
        let tanpa = periksa_impor(&isi, None, &d.roster, &d.aturan);
        assert_eq!(tanpa.galat_total, 1, "{:?}", tanpa.galat);
        assert_eq!(tanpa.galat[0].baris, 0, "menyangkut seluruh berkas");
        assert!(
            tanpa.galat[0].pesan.contains("penanda") && tanpa.galat[0].pesan.contains("Unduh"),
            "{}",
            tanpa.galat[0].pesan
        );
        assert!(tanpa.diubah.is_empty());

        let lain = Penanda {
            pengajuan_satker_id: Uuid::new_v4(),
            satker_kode: "SKR001".to_string(),
            pengajuan_nama: "PDH 2025".to_string(),
        };
        let h = periksa_impor(&isi, Some(&lain), &d.roster, &d.aturan);
        assert_eq!(h.galat_total, 1, "{:?}", h.galat);
        let pesan = &h.galat[0].pesan;
        assert!(
            pesan.contains("PDH 2025") && pesan.contains(&d.roster.pengajuan_nama),
            "menyebut kedua pengajuan: {pesan}"
        );
        assert!(
            h.diubah.is_empty(),
            "XL tak boleh tertulis di pengajuan yang salah"
        );

        let sama = periksa_impor(&isi, Some(&penanda_dunia(&d)), &d.roster, &d.aturan);
        assert_eq!(sama.galat_total, 0, "{:?}", sama.galat);
        assert_eq!(sama.diubah.len(), 1);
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
        let h = periksa_impor(&l, Some(&penanda_dunia(&d)), &d.roster, &d.aturan);
        assert!(h.galat[0].pesan.contains("tidak dikenal"), "{:?}", h.galat);
        assert!(h.diubah.is_empty());
        // Tanpa kolom NIP.
        let l = vec![baris(1, &["Nama", "Baju"]), baris(2, &["x", "M"])];
        let h = periksa_impor(&l, Some(&penanda_dunia(&d)), &d.roster, &d.aturan);
        assert!(h.galat[0].pesan.contains("Kolom NIP"));
        // Kosong.
        let h = periksa_impor(&[], Some(&penanda_dunia(&d)), &d.roster, &d.aturan);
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
        let h = periksa_impor(&l, Some(&penanda_dunia(&d)), &d.roster, &d.aturan);
        assert!(h.galat.is_empty(), "{:?}", h.galat);
        let a = &h.diubah[0];
        assert!(
            a.ukuran.contains(&(d.baju.id, "M".to_string())),
            "kolom yang tak ada di berkas tak disentuh"
        );
        assert!(a.ukuran.contains(&(d.nama_dada.id, "BUDI".to_string())));
    }
}
