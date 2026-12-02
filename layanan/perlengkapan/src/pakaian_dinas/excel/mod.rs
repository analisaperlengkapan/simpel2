//! Pengisian ukuran lewat Excel: unduh daftar pegawai satu satker, isi di luar aplikasi, unggah
//! kembali dengan pemeriksaan menyeluruh.
//!
//! * [`xlsx`] — berkasnya: penulis templat dan pembaca unggahan (tanpa pustaka spreadsheet);
//! * [`impor`] — aturan nilai, murni: sel-sel yang sudah dibaca menjadi baris sah atau daftar
//!   SEMUA kesalahan;
//! * [`handlers`] — HTTP: peran, multipart, batas ukuran;
//! * `repository::roster` — SQL: templat dibaca dan impor ditulis dalam satu transaksi.
//!
//! Path lama (`pakaian_dinas::xlsx_ukuran`, `pakaian_dinas::impor_ukuran`) dipertahankan lewat
//! re-export di `pakaian_dinas/mod.rs`.

pub mod handlers;
pub mod impor;
pub mod xlsx;
