//! Centralized route constants for perlengkapan frontend.

pub mod path {
    pub use lib_core::perlengkapan::path::*;

    #[cfg(target_arch = "wasm32")]
    pub const LOGIN: &str = "/perlengkapan/simpel/login";
    /// The Portal sign-in. The way back to Perlengkapan travels in the tab, not in this URL: call
    /// `AuthService::ingat_kembali_ke_perlengkapan` before sending the browser here.
    pub const PORTAL_LOGIN: &str = "/portal/login";
    /// Public hand-off page that notes the way back in the tab it loads in, then replaces itself with
    /// [`PORTAL_LOGIN`]. Links point here so that a link opened in a new tab keeps the way back too.
    pub const MASUK_PORTAL: &str = "/perlengkapan/simpel/masuk-portal";
}
pub mod url {
    pub fn kebutuhan_detail(id: &str) -> String {
        format!("/perlengkapan/simpel/kebutuhan-bmn/detail/{}", id)
    }

    pub fn kebutuhan_edit(id: &str) -> String {
        format!("/perlengkapan/simpel/kebutuhan-bmn/{}/edit", id)
    }

    pub fn kebutuhan_satker_detail(satker_id: &str) -> String {
        format!("/perlengkapan/simpel/kebutuhan-bmn/satker/{}", satker_id)
    }

    pub fn pakaian_satker_list(pengajuan_id: &str) -> String {
        format!(
            "/perlengkapan/simpel/pakaian-dinas/pengajuan/{}/satker",
            pengajuan_id
        )
    }

    pub fn bank_aset_detail(id: &str) -> String {
        format!("/perlengkapan/simpel/bank-aset/daftar/{}", id)
    }

    pub fn pakaian_pengisian(pengajuan_id: &str, satker_code: &str) -> String {
        format!(
            "/perlengkapan/simpel/pakaian-dinas/pengajuan/{}/satker/{}/isi",
            pengajuan_id, satker_code
        )
    }

    pub fn pakaian_spesifikasi(jenis_id: impl std::fmt::Display) -> String {
        format!(
            "/perlengkapan/simpel/pakaian-dinas/jenis/{}/spesifikasi",
            jenis_id
        )
    }

    pub fn pemakaian_detail(id: impl std::fmt::Display) -> String {
        format!("/perlengkapan/simpel/pengelolaan/pemakaian/detail/{}", id)
    }

    pub fn penghapusan_detail(id: impl std::fmt::Display) -> String {
        format!("/perlengkapan/simpel/pengelolaan/penghapusan/detail/{}", id)
    }
}
