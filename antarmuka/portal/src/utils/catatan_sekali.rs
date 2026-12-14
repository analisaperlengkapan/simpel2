//! Catatan sekali tampil lintas halaman.
//!
//! Dipakai bila sebuah aksi berhasil lalu pengguna dialihkan: pesan sukses yang hanya hidup di
//! halaman asal ikut hilang ketika halaman itu dibongkar (mis. karena sesi diperbarui dan penjaga
//! rute merender ulang), sehingga pengguna tak pernah melihat bahwa aksinya berhasil. Pesan
//! disimpan di `sessionStorage` dan dibaca sekali oleh `MainLayout` di halaman tujuan.

const KUNCI: &str = "catatan_sekali";

/// Simpan satu pesan untuk ditampilkan di halaman berikutnya. Tanpa efek di luar peramban.
pub fn simpan(pesan: &str) {
    #[cfg(target_arch = "wasm32")]
    if let Some(s) = web_sys::window().and_then(|w| w.session_storage().ok().flatten()) {
        let _ = s.set_item(KUNCI, pesan);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = pesan;
}

/// Ambil dan hapus pesan yang tersimpan (sekali tampil).
pub fn ambil() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let s = web_sys::window().and_then(|w| w.session_storage().ok().flatten())?;
        let pesan = s.get_item(KUNCI).ok().flatten().filter(|p| !p.is_empty())?;
        let _ = s.remove_item(KUNCI);
        Some(pesan)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}
