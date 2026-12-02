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
use std::io::{Cursor, Read};

use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};
use rust_xlsxwriter::{DataValidation, Format, FormatAlign, Formula, Workbook, XlsxError};

use super::models::{PengajuanPakaianItem, RosterPengisian, UkuranGrup};
use crate::shared::error::{AppError, AppResult};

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

// ─────────────────────────── penulis ───────────────────────────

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
            if p.jenis_kelamin.eq_ignore_ascii_case("P") {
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
        let baris: [&str; 11] = [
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
        ];
        for (i, teks) in baris.iter().enumerate() {
            ws.write_string((i + 1) as u32, 0, *teks)
                .map_err(xlsx_err)?;
        }
    }

    buku.save_to_buffer().map_err(xlsx_err)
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

// ─────────────────────────── pembaca ───────────────────────────

const GALAT_BUKAN_XLSX: &str = "Berkas bukan Excel (.xlsx) yang sah. Unggah berkas hasil unduhan dari halaman ini, \
     disimpan sebagai .xlsx (bukan .xls, .csv, atau .ods).";

type Zip<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;

/// Isi satu entri zip, dengan batas ukuran. `None` bila entrinya tidak ada.
fn baca_entri(zip: &mut Zip<'_>, nama: &str) -> Result<Option<Vec<u8>>, String> {
    let entri = match zip.by_name(nama) {
        Ok(e) => e,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(_) => return Err(GALAT_BUKAN_XLSX.to_string()),
    };
    if entri.size() > MAKS_BYTE_ENTRI {
        return Err("Berkas terlalu besar setelah dibuka. Kurangi isinya.".to_string());
    }
    let mut isi = Vec::new();
    // `take(+1)`: ukuran yang tertulis di zip bisa bohong; yang dihitung adalah yang benar dibaca.
    entri
        .take(MAKS_BYTE_ENTRI + 1)
        .read_to_end(&mut isi)
        .map_err(|_| GALAT_BUKAN_XLSX.to_string())?;
    if isi.len() as u64 > MAKS_BYTE_ENTRI {
        return Err("Berkas terlalu besar setelah dibuka. Kurangi isinya.".to_string());
    }
    Ok(Some(isi))
}

fn atribut(e: &quick_xml::events::BytesStart<'_>, nama: &[u8]) -> Option<String> {
    e.attributes().flatten().find_map(|a| {
        (a.key.local_name().as_ref() == nama)
            .then(|| {
                a.decoded_and_normalized_value(XmlVersion::Implicit1_0, e.decoder())
                    .ok()
                    .map(|v| v.into_owned())
            })
            .flatten()
    })
}

/// Teks sebuah rujukan entitas (`&amp;`, `&#x26;`): XML yang sah mengirimnya sebagai peristiwa
/// terpisah dari teks biasa.
fn teks_rujukan(r: &quick_xml::events::BytesRef<'_>) -> String {
    if let Ok(Some(c)) = r.resolve_char_ref() {
        return c.to_string();
    }
    match r.decode().as_deref() {
        Ok("amp") => "&".to_string(),
        Ok("lt") => "<".to_string(),
        Ok("gt") => ">".to_string(),
        Ok("quot") => "\"".to_string(),
        Ok("apos") => "'".to_string(),
        _ => String::new(),
    }
}

/// `xl/sharedStrings.xml` → daftar string (indeks = nomor yang dirujuk sel bertipe `s`).
fn baca_shared_strings(zip: &mut Zip<'_>) -> Result<Vec<String>, String> {
    let Some(xml) = baca_entri(zip, "xl/sharedStrings.xml")? else {
        return Ok(Vec::new());
    };
    let mut r = Reader::from_reader(xml.as_slice());
    let mut buf = Vec::new();
    let mut hasil = Vec::new();
    let mut sekarang: Option<String> = None;
    let mut dalam_t = false;
    let mut dalam_fonetik = 0u32;
    loop {
        match r.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"si" => sekarang = Some(String::new()),
                b"t" => dalam_t = true,
                // Teks fonetik (furigana) bukan isi sel.
                b"rPh" => dalam_fonetik += 1,
                _ => {}
            },
            Ok(Event::Empty(e)) if e.local_name().as_ref() == b"si" => hasil.push(String::new()),
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"si" => {
                    if let Some(s) = sekarang.take() {
                        hasil.push(s);
                    }
                }
                b"t" => dalam_t = false,
                b"rPh" => dalam_fonetik = dalam_fonetik.saturating_sub(1),
                _ => {}
            },
            Ok(Event::Text(t)) if dalam_t && dalam_fonetik == 0 => {
                if let (Some(s), Ok(teks)) = (sekarang.as_mut(), t.decode()) {
                    s.push_str(&teks);
                }
            }
            Ok(Event::GeneralRef(g)) if dalam_t && dalam_fonetik == 0 => {
                if let Some(s) = sekarang.as_mut() {
                    s.push_str(&teks_rujukan(&g));
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return Err(GALAT_BUKAN_XLSX.to_string()),
            _ => {}
        }
        buf.clear();
        if hasil.len() > 2_000_000 {
            return Err("Berkas terlalu besar.".to_string());
        }
    }
    Ok(hasil)
}

/// Jalur entri lembar yang dipakai: lembar bernama `Ukuran`, selain itu lembar pertama.
fn cari_lembar(zip: &mut Zip<'_>) -> Result<String, String> {
    let wb = baca_entri(zip, "xl/workbook.xml")?.ok_or_else(|| GALAT_BUKAN_XLSX.to_string())?;
    let mut r = Reader::from_reader(wb.as_slice());
    let mut buf = Vec::new();
    let mut lembar: Vec<(String, String)> = Vec::new(); // (nama, r:id)
    loop {
        match r.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e)) if e.local_name().as_ref() == b"sheet" => {
                if let (Some(nama), Some(id)) = (atribut(&e, b"name"), atribut(&e, b"id")) {
                    lembar.push((nama, id));
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return Err(GALAT_BUKAN_XLSX.to_string()),
            _ => {}
        }
        buf.clear();
    }
    let (_, id) = lembar
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(NAMA_LEMBAR))
        .or_else(|| lembar.first())
        .ok_or_else(|| "Berkas tidak berisi lembar apa pun.".to_string())?;

    let rels = baca_entri(zip, "xl/_rels/workbook.xml.rels")?
        .ok_or_else(|| GALAT_BUKAN_XLSX.to_string())?;
    let mut r = Reader::from_reader(rels.as_slice());
    let mut buf = Vec::new();
    loop {
        match r.read_event_into(&mut buf) {
            Ok(Event::Start(e)) | Ok(Event::Empty(e))
                if e.local_name().as_ref() == b"Relationship" =>
            {
                if atribut(&e, b"Id").as_deref() == Some(id.as_str())
                    && let Some(target) = atribut(&e, b"Target")
                {
                    return Ok(match target.strip_prefix('/') {
                        Some(mutlak) => mutlak.to_string(),
                        None => format!("xl/{target}"),
                    });
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return Err(GALAT_BUKAN_XLSX.to_string()),
            _ => {}
        }
        buf.clear();
    }
    Err(GALAT_BUKAN_XLSX.to_string())
}

/// Baca lembar isian dari berkas `.xlsx`. Galatnya kalimat siap tampil.
pub fn baca_lembar(bytes: &[u8]) -> Result<Vec<BarisLembar>, String> {
    let mut zip =
        zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| GALAT_BUKAN_XLSX.to_string())?;
    let shared = baca_shared_strings(&mut zip)?;
    let jalur = cari_lembar(&mut zip)?;
    let xml = baca_entri(&mut zip, &jalur)?.ok_or_else(|| GALAT_BUKAN_XLSX.to_string())?;
    urai_lembar(&xml, &shared)
}

fn urai_lembar(xml: &[u8], shared: &[String]) -> Result<Vec<BarisLembar>, String> {
    let mut r = Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut baris: Vec<BarisLembar> = Vec::new();

    let mut nomor_baris: u32 = 0;
    let mut sel: Vec<String> = Vec::new();
    let mut di_sel = false;
    let mut tipe = String::new();
    let mut kolom: usize = 0;
    let mut nilai = String::new();
    let mut dalam_v = false;
    let mut dalam_t = false; // <t> di dalam <is> (inline string)
    let mut teks_inline = String::new();
    let mut berikut_kolom: usize = 0;

    loop {
        match r.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"row" => {
                    nomor_baris = atribut(&e, b"r")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(nomor_baris + 1);
                    sel = Vec::new();
                    berikut_kolom = 0;
                }
                b"c" => {
                    di_sel = true;
                    tipe = atribut(&e, b"t").unwrap_or_default();
                    kolom = atribut(&e, b"r")
                        .and_then(|v| indeks_kolom(&v))
                        .unwrap_or(berikut_kolom);
                    nilai.clear();
                    teks_inline.clear();
                }
                b"v" if di_sel => dalam_v = true,
                b"t" if di_sel => dalam_t = true,
                _ => {}
            },
            Ok(Event::Empty(e)) => match e.local_name().as_ref() {
                // <c r="B2" s="3"/> — sel kosong berformat: tak ada isi, tak perlu dicatat.
                b"c" => {
                    let k = atribut(&e, b"r")
                        .and_then(|v| indeks_kolom(&v))
                        .unwrap_or(berikut_kolom);
                    berikut_kolom = k + 1;
                }
                b"row" => {
                    // Baris kosong: dilewati.
                }
                _ => {}
            },
            Ok(Event::Text(t)) => {
                if let Ok(teks) = t.decode() {
                    if dalam_v {
                        nilai.push_str(&teks);
                    } else if dalam_t {
                        teks_inline.push_str(&teks);
                    }
                }
            }
            Ok(Event::GeneralRef(g)) => {
                if dalam_v {
                    nilai.push_str(&teks_rujukan(&g));
                } else if dalam_t {
                    teks_inline.push_str(&teks_rujukan(&g));
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"v" => dalam_v = false,
                b"t" => dalam_t = false,
                b"c" => {
                    di_sel = false;
                    let isi = match tipe.as_str() {
                        "s" => nilai
                            .trim()
                            .parse::<usize>()
                            .ok()
                            .and_then(|i| shared.get(i).cloned())
                            .unwrap_or_default(),
                        "inlineStr" => teks_inline.clone(),
                        "b" => {
                            if nilai.trim() == "1" {
                                "TRUE".to_string()
                            } else {
                                "FALSE".to_string()
                            }
                        }
                        // n, str, e, d: nilainya apa adanya (angka tetap sebagai teks angka).
                        _ => nilai.clone(),
                    };
                    if kolom >= MAKS_KOLOM {
                        if !isi.trim().is_empty() {
                            return Err(format!(
                                "Berkas memuat lebih dari {MAKS_KOLOM} kolom. Gunakan berkas hasil unduhan."
                            ));
                        }
                    } else {
                        if sel.len() <= kolom {
                            sel.resize(kolom + 1, String::new());
                        }
                        sel[kolom] = isi;
                    }
                    berikut_kolom = kolom + 1;
                }
                // Baris yang seluruh selnya kosong (spasi saja) tak dihitung dan tak dibawa.
                b"row" if sel.iter().any(|s| !s.trim().is_empty()) => {
                    if baris.len() >= MAKS_BARIS {
                        return Err(format!(
                            "Berkas memuat lebih dari {MAKS_BARIS} baris. Gunakan berkas hasil unduhan."
                        ));
                    }
                    baris.push(BarisLembar {
                        nomor: nomor_baris,
                        sel: std::mem::take(&mut sel),
                    });
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(_) => return Err(GALAT_BUKAN_XLSX.to_string()),
            _ => {}
        }
        buf.clear();
    }
    Ok(baris)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pakaian_dinas::models::{PengajuanPakaianItem, RosterPegawai, UkuranPegawaiItem};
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
