//! Bilah di atas tabel baca-saja: kotak cari, tombol ekspor, dan pesan "tidak ada yang cocok".
//!
//! Dipakai bersama [`BarisTabel`]: pemakai menyerahkan barisnya satu kali, bilah ini yang menghitung
//! "n cocok", menyaring berkas ekspor, dan menampilkan pesan kosong dari bahan cari yang sama. Pemakai
//! hanya menyembunyikan barisnya sendiri di layar dengan `TableSearch::row_matches(baris.bahan)`.
//! Tabel yang barisnya punya keadaan memakai potongan-potongannya (`SearchBox`, `ExportBar`) langsung.

use leptos::prelude::*;

use super::baris::{BarisTabel, jumlah_cocok, tabel_tersaring};
use super::ekspor::TabelEkspor;
use super::export_bar::ExportBar;
use super::search::{SearchBox, SearchEmpty, TableSearch, TableTone};

#[component]
pub fn TableToolbar(
    search: TableSearch,
    /// Nama berkas dan judul lembar, mis. "Progres pakaian dinas per wilayah".
    #[prop(into)]
    judul: String,
    #[prop(into)] kolom: Vec<String>,
    baris: Vec<BarisTabel>,
    /// Indeks kolom (mulai 0) berisi angka untuk dijumlahkan; di Excel ditulis sebagai angka, bukan teks.
    #[prop(optional, into)]
    kolom_angka: Vec<usize>,
    /// Mis. "Cari nama wilayah".
    #[prop(into)]
    placeholder: String,
    /// Nama barisnya untuk pesan kosong, mis. "wilayah": "Tidak ada wilayah yang cocok dengan …".
    #[prop(into)]
    noun: String,
    #[prop(optional)] tone: TableTone,
    /// Dasar `data-testid`: kotak cari (`<dasar>`, `<dasar>-hasil`, `<dasar>-kosong`).
    #[prop(default = "tabel-cari")]
    testid_cari: &'static str,
    /// Dasar `data-testid` tombol ekspor (`<dasar>-excel`, `-csv`, `-pdf`).
    #[prop(default = "tabel-ekspor")]
    testid_ekspor: &'static str,
    /// Dipanggil setelah berkas dibuat atau dialog cetak dibuka, dengan token
    /// `excel`, `csv`, atau `print`. Pemakai yang punya jejak audit meneruskan
    /// ini ke server; tabel yang tidak meneruskannya tidak mencatat ekspor.
    #[prop(optional)]
    on_export: Option<Callback<String, ()>>,
) -> impl IntoView {
    let baris = StoredValue::new(baris);
    let cocok = Memo::new(move |_| {
        let kueri = search.query().get();
        baris.with_value(|b| jumlah_cocok(b, &kueri))
    });
    let ambil = Callback::new(move |()| -> TabelEkspor {
        let kueri = search.query().get_untracked();
        baris
            .with_value(|b| tabel_tersaring(&judul, kolom.iter().cloned(), b, &kueri))
            .dengan_kolom_angka(kolom_angka.iter().copied())
    });
    let tidak_ada = Memo::new(move |_| search.is_active() && cocok.get() == 0);
    view! {
        <div class="space-y-3">
            <div class="flex flex-wrap items-start justify-between gap-3">
                <div class="min-w-[16rem] flex-1">
                    <SearchBox
                        search=search
                        placeholder=placeholder
                        count=Signal::derive(move || cocok.get())
                        tone=tone
                        testid=testid_cari
                    />
                </div>
                <ExportBar
                    ambil=ambil
                    nonaktif=Signal::derive(move || cocok.get() == 0)
                    tone=tone
                    testid=testid_ekspor
                    on_export=on_export.unwrap_or_else(|| Callback::new(|_: String| {}))
                />
            </div>
            <Show when=move || tidak_ada.get()>
                <SearchEmpty search=search noun=noun.clone() tone=tone testid=testid_cari />
            </Show>
        </div>
    }
}
