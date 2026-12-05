//! Sisi peramban dari ekspor: menyerahkan berkas ke pengguna dan mencetak.
//!
//! Satu pembantu menggantikan salinan "blob → tautan unduh" yang tadinya ditulis ulang di tiap halaman.
//! Di luar WASM (tes host) semuanya menolak dengan pesan yang jelas, bukan diam-diam tidak melakukan apa-apa.

use super::ekspor::TabelEkspor;

pub const MIME_CSV: &str = "text/csv;charset=utf-8";
pub const MIME_XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

/// `id` elemen yang dipakai untuk mencetak. Aturan cetaknya (menyembunyikan seluruh halaman selain ini)
/// ada di `styles/` tiap aplikasi: `body > *:not(#area-cetak)`.
pub const ID_AREA_CETAK: &str = "area-cetak";

/// `2026-12-05`: urut sebagai teks, aman di nama berkas.
pub fn tanggal_iso(tahun: i32, bulan: u32, hari: u32) -> String {
    format!("{tahun:04}-{bulan:02}-{hari:02}")
}

/// `05/12/2026`: bentuk yang dibaca orang di layar dan di kertas.
pub fn tanggal_tampil(tahun: i32, bulan: u32, hari: u32) -> String {
    format!("{hari:02}/{bulan:02}/{tahun:04}")
}

#[cfg(target_arch = "wasm32")]
fn hari_ini() -> (i32, u32, u32) {
    let d = js_sys::Date::new_0();
    (d.get_full_year() as i32, d.get_month() + 1, d.get_date())
}

#[cfg(not(target_arch = "wasm32"))]
fn hari_ini() -> (i32, u32, u32) {
    (1970, 1, 1)
}

/// Tanggal hari ini menurut jam peramban, untuk nama berkas.
pub fn tanggal_hari_ini() -> String {
    let (t, b, h) = hari_ini();
    tanggal_iso(t, b, h)
}

#[cfg(target_arch = "wasm32")]
pub fn unduh_berkas(nama: &str, mime: &str, isi: &[u8]) -> Result<(), String> {
    use wasm_bindgen::JsCast;
    use web_sys::{Blob, BlobPropertyBag, HtmlAnchorElement, Url};

    const GAGAL: &str = "Berkas tidak bisa disiapkan di peramban ini.";
    let bagian = js_sys::Array::new();
    bagian.push(&js_sys::Uint8Array::from(isi));
    let opsi = BlobPropertyBag::new();
    opsi.set_type(mime);
    let blob = Blob::new_with_u8_array_sequence_and_options(&bagian, &opsi).map_err(|_| GAGAL)?;
    let url = Url::create_object_url_with_blob(&blob).map_err(|_| GAGAL)?;
    let dokumen = web_sys::window().and_then(|w| w.document()).ok_or(GAGAL)?;
    let badan = dokumen.body().ok_or(GAGAL)?;
    let tautan: HtmlAnchorElement = dokumen
        .create_element("a")
        .map_err(|_| GAGAL)?
        .unchecked_into();
    tautan.set_href(&url);
    tautan.set_download(nama);
    tautan.set_hidden(true);
    // Firefox lama hanya menanggapi klik pada tautan yang sudah ada di dokumen.
    badan.append_child(&tautan).map_err(|_| GAGAL)?;
    tautan.click();
    tautan.remove();
    // Dicabut belakangan: mencabutnya saat itu juga membatalkan unduhan besar di sebagian peramban.
    gloo::timers::callback::Timeout::new(30_000, move || {
        let _ = Url::revoke_object_url(&url);
    })
    .forget();
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn unduh_berkas(_nama: &str, _mime: &str, _isi: &[u8]) -> Result<(), String> {
    Err("Unduhan hanya tersedia di peramban.".to_string())
}

/// Pasang SEKALI pembersih yang membuang area cetak sesudah dialog cetak ditutup. Satu pendengar
/// untuk seumur halaman: pendengar sekali-pakai per cetak menumpuk dan, pada cetak kedua, memanggil
/// penutupan yang sudah dibuang.
#[cfg(target_arch = "wasm32")]
fn pasang_pembersih(window: &web_sys::Window) {
    use std::cell::Cell;
    use wasm_bindgen::{JsCast, closure::Closure};

    thread_local! {
        static TERPASANG: Cell<bool> = const { Cell::new(false) };
    }
    if TERPASANG.with(|t| t.replace(true)) {
        return;
    }
    let bersihkan = Closure::<dyn FnMut()>::new(|| {
        if let Some(area) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id(ID_AREA_CETAK))
        {
            area.remove();
        }
    });
    let _ =
        window.add_event_listener_with_callback("afterprint", bersihkan.as_ref().unchecked_ref());
    bersihkan.forget();
}

/// Cetak tabel sebagai dokumen sendiri: salinan tabel diletakkan di `#area-cetak` (anak langsung
/// `<body>`), aturan cetak menyembunyikan sisa halaman, lalu dialog cetak dibuka dan pengguna memilih
/// "Simpan sebagai PDF". Tabel layar (kolom pilihan, kotak isian, gulir) tak pernah ikut tercetak.
#[cfg(target_arch = "wasm32")]
pub fn cetak_tabel(tabel: &TabelEkspor) -> Result<(), String> {
    const GAGAL: &str = "Halaman cetak tidak bisa disiapkan di peramban ini.";
    let window = web_sys::window().ok_or(GAGAL)?;
    let dokumen = window.document().ok_or(GAGAL)?;
    let badan = dokumen.body().ok_or(GAGAL)?;
    if let Some(lama) = dokumen.get_element_by_id(ID_AREA_CETAK) {
        lama.remove();
    }
    let buat = |tag: &str, teks: Option<&str>| -> Result<web_sys::Element, String> {
        let e = dokumen.create_element(tag).map_err(|_| GAGAL.to_string())?;
        if let Some(t) = teks {
            e.set_text_content(Some(t));
        }
        Ok(e)
    };
    let tambah = |induk: &web_sys::Element, anak: &web_sys::Element| -> Result<(), String> {
        induk
            .append_child(anak)
            .map(|_| ())
            .map_err(|_| GAGAL.to_string())
    };

    let area = buat("div", None)?;
    area.set_id(ID_AREA_CETAK);
    tambah(&area, &buat("h1", Some(&tabel.judul))?)?;
    let (t, b, h) = hari_ini();
    let meta = format!(
        "Dicetak {} · {} baris",
        tanggal_tampil(t, b, h),
        tabel.baris.len()
    );
    tambah(&area, &buat("p", Some(&meta))?)?;

    let tabel_el = buat("table", None)?;
    let kepala = buat("thead", None)?;
    let baris_kepala = buat("tr", None)?;
    for k in &tabel.kolom {
        tambah(&baris_kepala, &buat("th", Some(k))?)?;
    }
    tambah(&kepala, &baris_kepala)?;
    tambah(&tabel_el, &kepala)?;
    let isi = buat("tbody", None)?;
    for baris in &tabel.baris {
        let tr = buat("tr", None)?;
        for sel in baris {
            tambah(&tr, &buat("td", Some(sel))?)?;
        }
        tambah(&isi, &tr)?;
    }
    tambah(&tabel_el, &isi)?;
    tambah(&area, &tabel_el)?;
    badan.append_child(&area).map_err(|_| GAGAL.to_string())?;

    pasang_pembersih(&window);
    window.print().map_err(|_| GAGAL.to_string())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn cetak_tabel(_tabel: &TabelEkspor) -> Result<(), String> {
    Err("Cetak hanya tersedia di peramban.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_date_sorts_as_text_and_the_printed_date_reads_day_first() {
        assert_eq!(tanggal_iso(2026, 12, 5), "2026-12-05");
        assert_eq!(tanggal_tampil(2026, 12, 5), "05/12/2026");
        assert!(tanggal_iso(2026, 9, 30) < tanggal_iso(2026, 10, 1));
    }

    #[test]
    fn outside_a_browser_the_helpers_refuse_instead_of_doing_nothing() {
        assert!(unduh_berkas("a.csv", MIME_CSV, b"x").is_err());
        assert!(cetak_tabel(&TabelEkspor::default()).is_err());
    }
}
