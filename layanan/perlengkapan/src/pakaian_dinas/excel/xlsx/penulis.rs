//! Penulis: daftar pegawai satu satker menjadi berkas `.xlsx` isian (lihat `super`).

use std::collections::HashMap;

use rust_xlsxwriter::{DataValidation, Format, FormatAlign, Formula, Workbook, XlsxError};

use super::{
    JUMLAH_KOLOM_TETAP, KOLOM_HIJAB, KOLOM_JENIS_KELAMIN, KOLOM_NAMA, KOLOM_NIP, NAMA_LEMBAR,
    NAMA_LEMBAR_PENANDA, berlaku_untuk, col_huruf, judul_kolom_unik,
};
use crate::pakaian_dinas::models::{RosterPengisian, UkuranGrup};
use crate::shared::error::{AppError, AppResult};

fn xlsx_err(e: XlsxError) -> AppError {
    AppError::Internal(format!("Gagal membuat Excel: {e}"))
}

/// Berkas isian untuk `roster`: pegawai yang masih diikutkan, dengan ukuran yang sudah tersimpan.
/// `aturan` = aturan tiap grup ukuran (tipe dan daftar pilihan), untuk daftar pilihan Excel.
pub fn buat_template(
    roster: &RosterPengisian,
    aturan: &HashMap<String, (UkuranGrup, Vec<String>)>,
) -> AppResult<Vec<u8>> {
    let judul = judul_kolom_unik(&roster.pakaian);
    let aktif: Vec<_> = roster.pegawai.iter().filter(|p| !p.dikeluarkan).collect();
    let terakhir = aktif.len() as u32; // baris data terakhir (baris 0 = judul)

    let kepala = Format::new()
        .set_bold()
        .set_align(FormatAlign::Center)
        .set_background_color(0xD9E2EC)
        .set_border(rust_xlsxwriter::FormatBorder::Thin);
    let teks = Format::new().set_num_format("@");
    let tidak_berlaku = Format::new()
        .set_background_color(0xEEEEEE)
        .set_font_color(0x888888)
        .set_align(FormatAlign::Center);

    let mut buku = Workbook::new();

    // Daftar pilihan per grup berpilihan, di lembar sendiri: batas 255 karakter pada daftar
    // di-dalam-sel tak cukup untuk grup beranggota banyak (sepatu 36–48, topi 52–64).
    let mut grup_dipakai: Vec<String> = Vec::new();
    for item in &roster.pakaian {
        let kode = item.spesifikasi_ukuran_group.to_uppercase();
        if aturan.get(&kode).is_some_and(|(g, _)| !g.is_teks()) && !grup_dipakai.contains(&kode) {
            grup_dipakai.push(kode);
        }
    }
    let rentang_grup: HashMap<String, String> = grup_dipakai
        .iter()
        .enumerate()
        .map(|(i, kode)| {
            let jumlah = aturan.get(kode).map(|(_, d)| d.len()).unwrap_or(0).max(1);
            let kolom = col_huruf(i);
            (
                kode.clone(),
                format!("='Daftar Ukuran'!${kolom}$2:${kolom}${}", jumlah + 1),
            )
        })
        .collect();

    // ── Lembar 1: Ukuran
    {
        let ws = buku.add_worksheet();
        ws.set_name(NAMA_LEMBAR).map_err(xlsx_err)?;
        ws.set_freeze_panes(1, 2).map_err(xlsx_err)?;

        let tetap = [KOLOM_NIP, KOLOM_NAMA, KOLOM_JENIS_KELAMIN, KOLOM_HIJAB];
        for (c, h) in tetap.iter().enumerate() {
            ws.write_string_with_format(0, c as u16, *h, &kepala)
                .map_err(xlsx_err)?;
        }
        for (i, h) in judul.iter().enumerate() {
            ws.write_string_with_format(0, (JUMLAH_KOLOM_TETAP + i) as u16, h, &kepala)
                .map_err(xlsx_err)?;
        }
        ws.set_column_width(0, 22).map_err(xlsx_err)?;
        ws.set_column_width(1, 32).map_err(xlsx_err)?;
        ws.set_column_width(2, 14).map_err(xlsx_err)?;
        ws.set_column_width(3, 15).map_err(xlsx_err)?;
        // NIP berformat teks: 18 digit tak muat di angka Excel (15 digit presisi) dan akan rusak
        // begitu sel diketik ulang.
        ws.set_column_format(0, &teks).map_err(xlsx_err)?;

        for (r, p) in aktif.iter().enumerate() {
            let baris = (r + 1) as u32;
            ws.write_string_with_format(baris, 0, &p.nip, &teks)
                .map_err(xlsx_err)?;
            ws.write_string(baris, 1, &p.nama).map_err(xlsx_err)?;
            ws.write_string(baris, 2, &p.jenis_kelamin)
                .map_err(xlsx_err)?;
            // Hanya pilihan yang SUDAH tersimpan pada pengajuan ini. Saran dari profil pegawai bukan
            // pilihan: menampilkannya sebagai Y/T membuat operator mengira ia sudah dicatat, dan
            // mengunggah berkas apa adanya akan menetapkannya.
            if p.jenis_kelamin.eq_ignore_ascii_case("P") && p.hijab_tersimpan {
                ws.write_string(baris, 3, if p.with_hijab { "Y" } else { "T" })
                    .map_err(xlsx_err)?;
            }
            for (i, item) in roster.pakaian.iter().enumerate() {
                let kolom = (JUMLAH_KOLOM_TETAP + i) as u16;
                if !berlaku_untuk(item, &p.jenis_kelamin) {
                    ws.write_string_with_format(baris, kolom, "-", &tidak_berlaku)
                        .map_err(xlsx_err)?;
                    continue;
                }
                if let Some(ukuran) = p
                    .ukuran
                    .iter()
                    .find(|u| u.pakaian_id == item.id)
                    .map(|u| u.ukuran.as_str())
                {
                    ws.write_string(baris, kolom, ukuran).map_err(xlsx_err)?;
                }
            }
        }

        // Pilihan Excel: membantu mengisi, bukan penjaga — yang menjaga adalah pemeriksaan saat
        // unggah (berkas bisa saja diubah di luar Excel).
        if terakhir > 0 {
            let hijab = DataValidation::new()
                .allow_list_strings(&["Y", "T"])
                .map_err(xlsx_err)?;
            ws.add_data_validation(1, 3, terakhir, 3, &hijab)
                .map_err(xlsx_err)?;
            for (i, item) in roster.pakaian.iter().enumerate() {
                let kode = item.spesifikasi_ukuran_group.to_uppercase();
                if let Some(rumus) = rentang_grup.get(&kode) {
                    let v = DataValidation::new().allow_list_formula(Formula::new(rumus));
                    let kolom = (JUMLAH_KOLOM_TETAP + i) as u16;
                    ws.add_data_validation(1, kolom, terakhir, kolom, &v)
                        .map_err(xlsx_err)?;
                }
            }
        }
        for (i, h) in judul.iter().enumerate() {
            let lebar = (h.chars().count() as f64 + 4.0).clamp(14.0, 40.0);
            ws.set_column_width((JUMLAH_KOLOM_TETAP + i) as u16, lebar)
                .map_err(xlsx_err)?;
        }
    }

    // ── Lembar 2: Daftar Ukuran
    {
        let ws = buku.add_worksheet();
        ws.set_name("Daftar Ukuran").map_err(xlsx_err)?;
        for (i, kode) in grup_dipakai.iter().enumerate() {
            if let Some((grup, daftar)) = aturan.get(kode) {
                ws.write_string_with_format(0, i as u16, &grup.nama, &kepala)
                    .map_err(xlsx_err)?;
                for (r, u) in daftar.iter().enumerate() {
                    ws.write_string((r + 1) as u32, i as u16, u)
                        .map_err(xlsx_err)?;
                }
                ws.set_column_width(i as u16, 22).map_err(xlsx_err)?;
            }
        }
    }

    // ── Lembar 3: Petunjuk
    {
        let ws = buku.add_worksheet();
        ws.set_name("Petunjuk").map_err(xlsx_err)?;
        ws.set_column_width(0, 110).map_err(xlsx_err)?;
        let judul_petunjuk = Format::new().set_bold();
        let nama_pengajuan = format!("Pengajuan: {}", roster.pengajuan_nama);
        let satker = format!(
            "Satker: {} ({})",
            roster.satker_nama.as_deref().unwrap_or(&roster.satker_kode),
            roster.satker_kode
        );
        ws.write_string_with_format(0, 0, "Cara mengisi", &judul_petunjuk)
            .map_err(xlsx_err)?;
        let baris: [&str; 12] = [
            &nama_pengajuan,
            &satker,
            "",
            "1. Isi kolom ukuran pada lembar \"Ukuran\". Kolom berpilihan menyediakan daftar pilihan; ketik persis salah satunya (huruf besar/kecil tidak dibedakan).",
            "2. Jangan mengubah kolom NIP dan jangan mengubah judul kolom: keduanya dipakai untuk mencocokkan baris dan kolom saat diunggah.",
            "3. Kolom bertanda \"-\" tidak berlaku bagi pegawai itu (mis. pakaian khusus perempuan); biarkan.",
            "4. Berhijab: Y atau T, hanya untuk pegawai perempuan.",
            "5. Sel yang dikosongkan TIDAK mengubah apa pun. Untuk menghapus ukuran, ubah di halaman pengisian.",
            "6. Pegawai yang tidak ada di berkas tidak diubah. NIP yang tak terdaftar pada satker ini, atau pegawai yang dikeluarkan dari pengajuan, ditolak.",
            "7. Seluruh berkas diperiksa lebih dulu. Bila ada satu saja yang salah, TIDAK ADA yang disimpan, dan daftar kesalahan menyebut baris dan kolomnya.",
            "8. Unggah berkas .xlsx ini lewat tombol \"Unggah Excel\" di halaman pengisian. Pengajuan yang sudah diajukan tidak dapat diubah lagi.",
            "9. Jangan menghapus atau mengubah lembar tersembunyi \"Meta\": ia menandai berkas ini untuk pengajuan dan satker yang mana. Berkas tanpa penanda, atau yang diunduh dari pengajuan lain, ditolak; unduh ulang dari halaman pengisian pengajuan yang dituju.",
        ];
        for (i, teks) in baris.iter().enumerate() {
            ws.write_string((i + 1) as u32, 0, *teks)
                .map_err(xlsx_err)?;
        }
    }

    // ── Lembar 4: Meta (tersembunyi) — untuk pengajuan-satker mana berkas ini diunduh
    {
        let ws = buku.add_worksheet();
        ws.set_name(NAMA_LEMBAR_PENANDA).map_err(xlsx_err)?;
        ws.set_hidden(true);
        let isi = [
            (
                "pengajuan_satker_id",
                roster.pengajuan_satker_id.to_string(),
            ),
            ("satker_kode", roster.satker_kode.clone()),
            ("pengajuan_nama", roster.pengajuan_nama.clone()),
            ("versi", "1".to_string()),
        ];
        for (r, (kunci, nilai)) in isi.iter().enumerate() {
            ws.write_string(r as u32, 0, *kunci).map_err(xlsx_err)?;
            ws.write_string(r as u32, 1, nilai).map_err(xlsx_err)?;
        }
    }

    buku.save_to_buffer().map_err(xlsx_err)
}
