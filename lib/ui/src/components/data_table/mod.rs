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
//! - (menyusul) `DataTable<T>` untuk tabel baca biasa dan `ExportBar` untuk ekspor.
//!
//! Komponen tabel lama `components::display::Table` dan `components::data_table_v2` tak punya pengguna
//! dan akan digantikan oleh modul ini.
//!
//! ## Mode pencarian
//!
//! [`TableSearch`] menyaring di BROWSER, jadi hanya benar bila **seluruh** baris sudah dimuat. Data
//! berhalaman dari server dicari dan diekspor di server (parameter `q` yang sama): menyaring satu halaman
//! di browser menyembunyikan hasil yang ada di halaman lain.

mod search;

pub use search::{
    SearchBox, SearchEmpty, TableSearch, TableTone, matches_all, search_haystack, search_terms,
};
