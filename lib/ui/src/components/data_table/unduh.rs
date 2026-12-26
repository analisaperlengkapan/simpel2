//! Sisi peramban dari ekspor: menyerahkan berkas ke pengguna dan mencetak.
//!
//! Satu pembantu menggantikan salinan "blob → tautan unduh" yang tadinya ditulis ulang di tiap halaman.
//! Di luar WASM (tes host) semuanya menolak dengan pesan yang jelas, bukan diam-diam tidak melakukan apa-apa.

use super::ekspor::TabelEkspor;

pub const MIME_CSV: &str = "text/csv;charset=utf-8";
pub const MIME_XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

/// `id` elemen yang dipakai untuk mencetak. Aturan cetaknya ada di `styles/` tiap aplikasi: elemen ini
/// anak PERTAMA `<body>`, dan `#area-cetak ~ *` menyembunyikan semua saudara sesudahnya (aplikasi,
/// modal, toast). Tanpa elemen ini tak ada yang disembunyikan, sehingga `window.print()` dari tempat
/// lain (label QR, kode cadangan) tetap mencetak dokumen yang tampil.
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

/// Cetak tabel sebagai dokumen sendiri: salinan tabel diletakkan di `#area-cetak` (anak PERTAMA
/// `<body>`), aturan cetak menyembunyikan saudara-saudaranya, lalu dialog cetak dibuka dan pengguna
/// memilih "Simpan sebagai PDF". Tabel layar (kolom pilihan, kotak isian, gulir) tak pernah ikut tercetak.
#[cfg(target_arch = "wasm32")]
pub fn cetak_tabel(tabel: &TabelEkspor, sebelum_cetak: impl FnOnce()) -> Result<(), String> {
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
    // Di depan semua yang lain: aturan cetak menyembunyikan saudara SESUDAH area ini, jadi urutannya
    // adalah syarat, bukan selera.
    badan
        .insert_before(&area, badan.first_child().as_ref())
        .map_err(|_| GAGAL.to_string())?;

    pasang_pembersih(&window);
    // `window.print()` blocks until the dialog closes on some browsers. Report
    // the request here, then queue the dialog in a later task so the report's
    // fetch can start before the dialog holds the event loop.
    sebelum_cetak();
    let cetak = window.clone();
    // The report callback queues its fetch first; this task runs after it, so
    // the request is in flight before the dialog can block the event loop.
    wasm_bindgen_futures::spawn_local(async move {
        if cetak.print().is_err() {
            leptos::logging::error!("dialog cetak gagal dibuka");
        }
    });
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn cetak_tabel(_tabel: &TabelEkspor, _sebelum_cetak: impl FnOnce()) -> Result<(), String> {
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
        assert!(cetak_tabel(&TabelEkspor::default(), || {}).is_err());
    }

    /// Semua berkas dengan akhiran `ext` di bawah `dir`, rekursif.
    fn berkas(dir: &std::path::Path, ext: &str, hasil: &mut Vec<std::path::PathBuf>) {
        let Ok(isi) = std::fs::read_dir(dir) else {
            return;
        };
        for e in isi.flatten() {
            let p = e.path();
            let nama = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if p.is_dir() {
                if nama != "node_modules" && nama != "target" && nama != "dist" {
                    berkas(&p, ext, hasil);
                }
            } else if p.extension().is_some_and(|x| x == ext) {
                hasil.push(p);
            }
        }
    }

    /// Lembar yang ditarik `@import '…';` di berkas ini, relatif terhadap berkasnya.
    fn lembar_impor(css: &std::path::Path) -> Vec<std::path::PathBuf> {
        let isi = std::fs::read_to_string(css).unwrap_or_default();
        isi.lines()
            .filter_map(|b| b.trim().strip_prefix("@import '")?.strip_suffix("';"))
            .filter_map(|rel| css.parent()?.join(rel).canonicalize().ok())
            .collect()
    }

    /// Aturan cetak tidak boleh menyembunyikan halaman bila tak ada salinan tabel untuk dicetak:
    /// `window.print()` juga dipanggil dari tempat lain (label QR, kode cadangan) yang mencetak
    /// dokumen yang sedang tampil. Cakupan diturunkan dari repo, bukan daftar tulis-tangan: setiap
    /// aplikasi yang memakai `ExportBar` wajib membawa aturan cetaknya, dan setiap aturan yang ada wajib bersyarat
    /// (portal membawanya lebih awal walau belum memakai tombolnya).
    #[test]
    fn the_print_rules_hide_the_page_only_while_a_table_copy_exists() {
        let akar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../antarmuka");
        let mut aplikasi = 0;
        for app in std::fs::read_dir(&akar).expect("antarmuka/").flatten() {
            if !app.path().join("Cargo.toml").exists() {
                continue;
            }
            aplikasi += 1;
            let nama = app.file_name().to_string_lossy().into_owned();
            let mut rs = Vec::new();
            berkas(&app.path().join("src"), "rs", &mut rs);
            let memakai = rs
                .iter()
                .any(|f| std::fs::read_to_string(f).is_ok_and(|t| t.contains("ExportBar")));
            let mut css = Vec::new();
            berkas(&app.path().join("styles"), "css", &mut css);
            // Aturannya ditulis sekali di `lib/ui/styles` dan ditarik lewat `@import`: yang dihitung hanya
            // lembar yang benar-benar diimpor aplikasi ini, bukan setiap lembar yang ada di lib/ui.
            let impor: Vec<_> = css.iter().flat_map(|f| lembar_impor(f)).collect();
            css.extend(impor);
            let aturan: Vec<String> = css
                .iter()
                .filter_map(|f| std::fs::read_to_string(f).ok())
                .filter(|t| t.contains(&format!("#{ID_AREA_CETAK}")))
                .collect();
            assert!(
                !memakai || !aturan.is_empty(),
                "{nama}: aplikasi yang memakai ExportBar harus membawa aturan cetak #{ID_AREA_CETAK}, \
                 kalau tidak tombol PDF mencetak seluruh layar"
            );
            for t in &aturan {
                assert!(
                    !t.contains(&format!("body > *:not(#{ID_AREA_CETAK})")),
                    "{nama}: aturan ini menyembunyikan SELURUH halaman walau tak ada salinan tabel, \
                     sehingga label QR dan kode cadangan tercetak kosong"
                );
                assert!(
                    t.contains(&format!("#{ID_AREA_CETAK} ~ *")),
                    "{nama}: halaman disembunyikan hanya lewat saudara setelah #{ID_AREA_CETAK}"
                );
                for (i, _) in t.match_indices("@page") {
                    let sesudah = t[i + "@page".len()..].trim_start();
                    assert!(
                        !sesudah.starts_with('{'),
                        "{nama}: `@page` tanpa nama berlaku untuk SETIAP cetakan (potret jadi lanskap); beri nama"
                    );
                }
                assert!(
                    t.contains("page: tabel"),
                    "{nama}: #{ID_AREA_CETAK} memakai halaman bernama"
                );
            }
        }
        assert!(aplikasi >= 2, "antarmuka/ tak terbaca: {aplikasi} aplikasi");
    }
}
