//! Tombol ekspor Excel, CSV, dan PDF di atas tabel.
//!
//! Tombol hanya meminta isi pada saat ditekan (`ambil`), jadi yang diekspor selalu yang tampil di
//! layar saat itu: baris yang lolos pencarian, nilai yang sedang terpampang. Komponen ini tidak tahu
//! apa pun tentang barisnya.
//!
//! PDF di sini berarti cetak dari peramban (A4 lanskap, "Simpan sebagai PDF"): tabel yang datanya
//! sudah termuat penuh tak perlu berkas PDF dari server. Data berhalaman diekspor di server, bukan di sini.

use leptos::prelude::*;

use super::ekspor::{TabelEkspor, csv, nama_berkas, xlsx};
use super::search::TableTone;
use super::unduh::{MIME_CSV, MIME_XLSX, cetak_tabel, tanggal_hari_ini, unduh_berkas};

#[derive(Clone, Copy)]
enum Format {
    Excel,
    Csv,
    Pdf,
}

impl Format {
    fn label(self) -> &'static str {
        match self {
            Self::Excel => "Excel",
            Self::Csv => "CSV",
            Self::Pdf => "PDF",
        }
    }

    /// Token for audit callbacks. PDF is `print`, not `pdf`: this button only
    /// opens the browser print dialog, and the user may cancel it.
    fn audit_format(self) -> &'static str {
        match self {
            Self::Excel => "excel",
            Self::Csv => "csv",
            Self::Pdf => "print",
        }
    }
}

/// Susun keluaran lalu serahkan ke pengguna. Galat teknis dicatat di konsol; pengguna dapat kalimat
/// yang bilang apa yang gagal dan apa yang bisa dicoba.
fn jalankan(
    format: Format,
    tabel: &TabelEkspor,
    on_export: Option<Callback<String, ()>>,
) -> Result<(), String> {
    let lapor = |token: &'static str| {
        if let Some(cb) = on_export {
            cb.run(token.to_string());
        }
    };
    let gagal = |e: String| {
        leptos::logging::error!("ekspor {} gagal: {e}", format.label());
        match format {
            Format::Pdf => {
                "Halaman cetak tidak bisa dibuka. Coba lagi, atau pakai Excel.".to_string()
            }
            _ => format!(
                "Berkas {} tidak bisa dibuat. Coba format lain, atau muat ulang halaman.",
                format.label()
            ),
        }
    };
    let tanggal = tanggal_hari_ini();
    match format {
        Format::Excel => {
            let isi = xlsx(tabel).map_err(gagal)?;
            unduh_berkas(
                &nama_berkas(&tabel.judul, &tanggal, "xlsx"),
                MIME_XLSX,
                &isi,
            )
            .map_err(gagal)?;
            lapor(Format::Excel.audit_format());
            Ok(())
        }
        Format::Csv => {
            unduh_berkas(
                &nama_berkas(&tabel.judul, &tanggal, "csv"),
                MIME_CSV,
                csv(tabel).as_bytes(),
            )
            .map_err(gagal)?;
            lapor(Format::Csv.audit_format());
            Ok(())
        }
        Format::Pdf => cetak_tabel(tabel, || lapor(Format::Pdf.audit_format())).map_err(gagal),
    }
}

/// Tiga tombol ekspor. Letakkan sebaris dengan kotak pencarian, tepat di atas tabelnya.
#[component]
pub fn ExportBar(
    /// Dipanggil saat tombol ditekan; menyusun tabel dari baris yang sedang tampil.
    #[prop(into)]
    ambil: Callback<(), TabelEkspor>,
    /// Matikan tombol bila tak ada baris yang bisa diekspor (mis. pencarian tanpa hasil).
    #[prop(optional, into)]
    nonaktif: Signal<bool>,
    #[prop(optional)] tone: TableTone,
    /// Dasar `data-testid`: grupnya, `<dasar>-excel`, `<dasar>-csv`, `<dasar>-pdf`.
    #[prop(default = "tabel-ekspor")]
    testid: &'static str,
    /// Dipanggil setelah berkas berhasil dibuat atau dialog cetak dibuka, dengan
    /// token `excel`, `csv`, atau `print`. `print` hanya berarti dialog dibuka;
    /// pengguna masih bisa membatalkannya, jadi jangan dicatat sebagai PDF.
    #[prop(optional)]
    on_export: Option<Callback<String, ()>>,
) -> impl IntoView {
    let galat = RwSignal::new(None::<String>);
    // Tanpa ikon: labelnya sudah jelas, dan ikon berkas 16 px tak terbaca. PDF juga bukan unduhan.
    let tombol = move |format: Format| {
        view! {
            <button
                type="button"
                class=tone.tombol()
                data-testid=format!("{testid}-{}", format.label().to_lowercase())
                title=match format {
                    Format::Pdf => "Buka dialog cetak, lalu pilih Simpan sebagai PDF",
                    _ => "",
                }
                disabled=move || nonaktif.get()
                on:click=move |_| {
                    galat.set(None);
                    match jalankan(format, &ambil.run(()), on_export) {
                        Ok(()) => {}
                        Err(pesan) => galat.set(Some(pesan)),
                    }
                }
            >
                {format.label()}
            </button>
        }
    };
    // Kata "Ekspor" di depan tombol membedakannya dari tombol templat ("Unduh Excel") di halaman yang
    // punya keduanya. Komentar ini di luar `view!` (lihat antarmuka/AGENTS.md).
    view! {
        <div class="flex flex-col gap-2">
            <div
                role="group"
                aria-label="Ekspor tabel"
                data-testid=testid
                class="flex flex-wrap items-center gap-2"
            >
                <span class=tone.quiet()>"Ekspor"</span> {tombol(Format::Excel)}
                {tombol(Format::Csv)} {tombol(Format::Pdf)}
            </div>
            <Show when=move || galat.get().is_some()>
                <p
                    role="alert"
                    data-testid=format!("{testid}-galat")
                    class=tone.galat()
                >
                    {move || galat.get().unwrap_or_default()}
                </p>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pdf_button_reports_a_print_request_not_a_pdf_file() {
        assert_eq!(Format::Excel.audit_format(), "excel");
        assert_eq!(Format::Csv.audit_format(), "csv");
        assert_eq!(
            Format::Pdf.audit_format(),
            "print",
            "window.print does not report whether the user saved or canceled"
        );
    }

    #[test]
    fn an_export_that_fails_is_not_reported_as_activity() {
        for format in [Format::Excel, Format::Csv, Format::Pdf] {
            let reported = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let flag = reported.clone();
            let callback = Callback::new(move |_: String| {
                flag.store(true, std::sync::atomic::Ordering::SeqCst)
            });
            // Outside a browser every output path fails before it can run the
            // print hook, so nothing must reach the audit callback.
            assert!(jalankan(format, &TabelEkspor::default(), Some(callback)).is_err());
            assert!(
                !std::sync::atomic::AtomicBool::load(
                    reported.as_ref(),
                    std::sync::atomic::Ordering::SeqCst
                ),
                "{} reported a failed export",
                format.label()
            );
        }
    }
}
