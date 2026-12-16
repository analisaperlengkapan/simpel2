//! Foto pegawai yang sedang masuk, untuk ikon profil di pojok kanan atas.
//!
//! Fotonya data kepegawaian milik integrasi. Frontend tidak membacanya dari authenc: hanya konsol admin IAM
//! Portal yang boleh memanggil authenc langsung, jadi permintaan ini lewat backend domain Perlengkapan
//! (`GET /api/v1/perlengkapan/profil/foto`). Backend mengambil NIP dari token yang sudah divalidasi dan
//! mengembalikan `foto` (NAMA BERKAS MySIMKARI, bukan alamat). Alamatnya dibangun `lib_ui::foto_pegawai_url`,
//! satu-satunya tempat yang tahu host medianya.

#[cfg(target_arch = "wasm32")]
use serde::Deserialize;

use crate::api::error::AppResult;

/// Nama berkas foto pegawai yang sedang masuk; `None` bila akunnya tak ber-NIP atau fotonya tak ada.
#[cfg(target_arch = "wasm32")]
pub async fn fetch_foto_profil() -> AppResult<Option<String>> {
    #[derive(Deserialize)]
    struct FotoProfil {
        #[serde(default)]
        foto: Option<String>,
    }
    let resp: crate::api::ApiResponse<FotoProfil> =
        crate::api::client::api_get("/profil/foto").await?;
    Ok(resp.data.foto.filter(|f| !f.trim().is_empty()))
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn fetch_foto_profil() -> AppResult<Option<String>> {
    Ok(None)
}
