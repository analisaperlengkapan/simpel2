//! Foto pegawai yang sedang masuk, untuk ikon profil di pojok kanan atas.
//!
//! Fotonya data kepegawaian milik integrasi; authenc menyelesaikannya saat dibaca (`GET /api/v1/auth/me`, bidang
//! `foto` = NAMA BERKAS MySIMKARI, bukan alamat). Portal membacanya dari jalan yang sama; alamatnya dibangun
//! `lib_ui::foto_pegawai_url`, satu-satunya tempat yang tahu host medianya. Token sesi Perlengkapan adalah token
//! authenc yang sama, jadi tak ada layanan baru yang dipanggil.

#[cfg(target_arch = "wasm32")]
use serde::Deserialize;

use crate::api::error::AppResult;

/// Nama berkas foto pegawai yang sedang masuk; `None` bila akunnya tak ber-NIP atau fotonya tak ada.
#[cfg(target_arch = "wasm32")]
pub async fn fetch_foto_profil() -> AppResult<Option<String>> {
    #[derive(Deserialize)]
    struct Profil {
        #[serde(default)]
        foto: Option<String>,
    }
    let profil: Profil = crate::api::client::auth_get_json("/api/v1/auth/me").await?;
    Ok(profil.foto.filter(|f| !f.trim().is_empty()))
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_foto_profil() -> AppResult<Option<String>> {
    Ok(None)
}
