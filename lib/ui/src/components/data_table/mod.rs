//! Tabel standar SIMPEL: satu tempat untuk pencarian, ekspor, dan keadaan tabel, dipakai semua halaman.
//!
//! Aturan dan inventaris: `antarmuka/AGENTS.md` → "Tabel dan daftar: pencarian dan ekspor" dan
//! `docs/FE_TABEL_INVENTARIS.md`. Setiap tabel atau daftar baris data punya kotak pencarian dan tombol
//! ekspor Excel, CSV, PDF tepat di atasnya.
//!
//! Komponen ini dibuat berlapis supaya semua jenis tabel bisa memakainya, termasuk yang barisnya punya
//! keadaan (suntingan, status simpan) dan karena itu TIDAK boleh dibuat ulang saat disaring:
//!
//! - [`TableSearch`] + [`SearchBox`] + [`SearchEmpty`]: pencarian tanpa tabel. Dipasang sendiri pada
//!   tabel mana pun; barisnya disembunyikan (`class:hidden`), tidak dibuat ulang.
//! - [`ExportBar`] + [`TabelEkspor`]: tombol Excel, CSV, PDF; yang diekspor adalah isi yang tampil.
//! - [`TableToolbar`] + [`BarisTabel`]: kotak cari, ekspor, dan pesan kosong sekaligus untuk tabel baca-saja.
//!   Bahan cari tiap baris dipakai untuk menyembunyikan baris, menghitung, dan menyaring berkas, jadi berkas
//!   tak bisa menyimpang dari layar. Tabel yang barisnya punya keadaan memakai dua potongan di atas langsung.
//! - (menyusul) `DataTable<T>` yang juga menggambar tabelnya.
//!
//! Komponen tabel lama `components::display::Table` dan `components::data_table_v2` tak punya pengguna
//! dan akan digantikan oleh modul ini.
//!
//! ## Mode pencarian
//!
//! [`TableSearch`] menyaring di BROWSER, jadi hanya benar bila **seluruh** baris sudah dimuat. Data
//! berhalaman dari server dicari dan diekspor di server (parameter `q` yang sama): menyaring satu halaman
//! di browser menyembunyikan hasil yang ada di halaman lain.

mod baris;
mod ekspor;
mod export_bar;
mod search;
mod toolbar;
mod unduh;

pub use baris::{BarisTabel, jumlah_cocok, tabel_tersaring};
pub use ekspor::{PEMISAH_CSV, TabelEkspor, csv, nama_berkas, nama_lembar, netralkan_rumus, xlsx};
pub use export_bar::ExportBar;
pub use search::{
    SearchBox, SearchEmpty, TableSearch, TableTone, matches_all, search_haystack, search_terms,
};
pub use toolbar::TableToolbar;
pub use unduh::{
    ID_AREA_CETAK, MIME_CSV, MIME_XLSX, cetak_tabel, tanggal_hari_ini, tanggal_iso, tanggal_tampil,
    unduh_berkas,
};
