//! Centralized route constants for perlengkapan frontend.

pub mod path {
    pub use lib_core::perlengkapan::path::*;

    #[cfg(target_arch = "wasm32")]
    pub const LOGIN: &str = "/perlengkapan/simpel/login";
    /// The Portal sign-in, with the dashboard as the validated way back. The Portal login saves this
    /// target before the request so MFA verification and a required password change still return here.
    pub const PORTAL_LOGIN_WITH_REDIRECT: &str =
        "/portal/login?redirect_uri=%2Fperlengkapan%2Fsimpel%2Fdashboard";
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
