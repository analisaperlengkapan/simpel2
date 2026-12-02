//! Pembaca: berkas `.xlsx` unggahan menjadi baris-baris sel teks (lihat `super`).
//!
//! Berkasnya datang dari pengguna, jadi tiap langkah dibatasi.

use std::io::{Cursor, Read};

use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};

use super::{
    BarisLembar, MAKS_BARIS, MAKS_BYTE_ENTRI, MAKS_KOLOM, MAKS_TEKS_SEL, MAKS_TOTAL_TEKS,
    NAMA_LEMBAR, NAMA_LEMBAR_PENANDA, Penanda, indeks_kolom,
};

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

/// Jalur entri lembar yang dipakai. `nama = None`: lembar bernama `Ukuran`, selain itu lembar
/// pertama. `nama = Some(n)`: hanya lembar bernama `n` (galat bila tak ada).
fn cari_lembar(zip: &mut Zip<'_>, nama: Option<&str>) -> Result<String, String> {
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
    let dicari = match nama {
        Some(n) => lembar.iter().find(|(l, _)| l.eq_ignore_ascii_case(n)),
        None => lembar
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(NAMA_LEMBAR))
            .or_else(|| lembar.first()),
    };
    let (_, id) = dicari.ok_or_else(|| "Berkas tidak berisi lembar apa pun.".to_string())?;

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
    let jalur = cari_lembar(&mut zip, None)?;
    let xml = baca_entri(&mut zip, &jalur)?.ok_or_else(|| GALAT_BUKAN_XLSX.to_string())?;
    urai_lembar(&xml, &shared)
}

/// Penanda dari lembar tersembunyi `Meta`, atau `None` bila berkas tak memilikinya (berkas buatan
/// sendiri, atau unduhan sebelum penanda ada) atau isinya tak sah.
pub fn baca_penanda(bytes: &[u8]) -> Option<Penanda> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let shared = baca_shared_strings(&mut zip).ok()?;
    let jalur = cari_lembar(&mut zip, Some(NAMA_LEMBAR_PENANDA)).ok()?;
    let xml = baca_entri(&mut zip, &jalur).ok()??;
    let baris = urai_lembar(&xml, &shared).ok()?;
    let nilai = |kunci: &str| {
        baris
            .iter()
            .find(|b| b.sel.first().is_some_and(|k| k.trim() == kunci))
            .and_then(|b| b.sel.get(1))
            .map(|v| v.trim().to_string())
    };
    Some(Penanda {
        pengajuan_satker_id: nilai("pengajuan_satker_id")?.parse().ok()?,
        satker_kode: nilai("satker_kode")?,
        pengajuan_nama: nilai("pengajuan_nama").unwrap_or_default(),
    })
}

/// Catat `panjang` byte teks sebuah sel dan tolak bila melampaui batas per sel atau anggaran
/// seluruh berkas. Dipanggil SEBELUM teksnya disalin: string bersama yang dirujuk banyak sel
/// disalin per rujukan, jadi pemeriksaan sesudah menyalin sudah terlambat.
fn catat_teks(panjang: usize, nomor_baris: u32, total: &mut usize) -> Result<(), String> {
    if panjang > MAKS_TEKS_SEL {
        return Err(format!(
            "Baris {nomor_baris} memuat sel dengan teks terlalu panjang (lebih dari \
             {MAKS_TEKS_SEL} karakter). Gunakan berkas hasil unduhan dan isi sesuai petunjuknya."
        ));
    }
    *total = total.saturating_add(panjang);
    if *total > MAKS_TOTAL_TEKS {
        return Err(format!(
            "Isi berkas terlalu besar: seluruh teks di dalam sel melebihi {} MB (sampai baris \
             {nomor_baris}). Gunakan berkas hasil unduhan.",
            MAKS_TOTAL_TEKS / (1024 * 1024)
        ));
    }
    Ok(())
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
    let mut galat_sel: Vec<usize> = Vec::new();
    let mut total_teks: usize = 0;

    loop {
        match r.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"row" => {
                    nomor_baris = atribut(&e, b"r")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(nomor_baris + 1);
                    sel = Vec::new();
                    galat_sel = Vec::new();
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
                        "s" => {
                            let teks = nilai
                                .trim()
                                .parse::<usize>()
                                .ok()
                                .and_then(|i| shared.get(i))
                                .map(String::as_str)
                                .unwrap_or_default();
                            catat_teks(teks.len(), nomor_baris, &mut total_teks)?;
                            teks.to_string()
                        }
                        "inlineStr" => {
                            catat_teks(teks_inline.len(), nomor_baris, &mut total_teks)?;
                            teks_inline.clone()
                        }
                        "b" => {
                            if nilai.trim() == "1" {
                                "TRUE".to_string()
                            } else {
                                "FALSE".to_string()
                            }
                        }
                        // n, str, e, d: nilainya apa adanya (angka tetap sebagai teks angka).
                        _ => {
                            catat_teks(nilai.len(), nomor_baris, &mut total_teks)?;
                            nilai.clone()
                        }
                    };
                    // Sel galat (`#N/A`, `#REF!`, ...) ditandai: teksnya bukan isian pengguna.
                    if tipe == "e" {
                        galat_sel.push(kolom);
                    }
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
                        galat_sel: std::mem::take(&mut galat_sel),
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
