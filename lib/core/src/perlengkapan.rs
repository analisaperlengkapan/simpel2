//! Perlengkapan route ownership.
//!
//! The Perlengkapan microfrontend and the Portal must agree on which screen a
//! URL opens and which feature guards it. Keeping the mapping here means a
//! Portal notification cannot link to a page that the Perlengkapan route guard
//! would refuse.

use crate::authz::{Feature, FeatureSet};

pub mod path {
    pub const DASHBOARD: &str = "/perlengkapan/simpel/dashboard";

    pub const BANK_ASET_DASHBOARD: &str = "/perlengkapan/simpel/bank-aset/dashboard";
    pub const BANK_ASET_DAFTAR: &str = "/perlengkapan/simpel/bank-aset/daftar";
    pub const BANK_ASET_SEBARAN: &str = "/perlengkapan/simpel/bank-aset/sebaran";
    pub const BANK_ASET_QRCODE: &str = "/perlengkapan/simpel/bank-aset/qrcode";

    pub const KEBUTUHAN_DAFTAR: &str = "/perlengkapan/simpel/kebutuhan-bmn/daftar";
    pub const KEBUTUHAN_BUAT: &str = "/perlengkapan/simpel/kebutuhan-bmn/buat";
    pub const KEBUTUHAN_LAPORAN: &str = "/perlengkapan/simpel/kebutuhan-bmn/laporan";

    pub const PAKAIAN_JENIS: &str = "/perlengkapan/simpel/pakaian-dinas/jenis";
    pub const PAKAIAN_PENGAJUAN: &str = "/perlengkapan/simpel/pakaian-dinas/pengajuan";
    pub const PAKAIAN_REFERENSI_UKURAN: &str =
        "/perlengkapan/simpel/pakaian-dinas/referensi-ukuran";
    pub const PAKAIAN_LAPORAN: &str = "/perlengkapan/simpel/pakaian-dinas/laporan";

    pub const PENGELOLAAN_PEMAKAIAN: &str = "/perlengkapan/simpel/pengelolaan/pemakaian";
    pub const PENGELOLAAN_PENGHAPUSAN: &str = "/perlengkapan/simpel/pengelolaan/penghapusan";
    pub const PENGELOLAAN_PEMAKAIAN_BUAT: &str = "/perlengkapan/simpel/pengelolaan/pemakaian/buat";
    pub const PENGELOLAAN_PENGHAPUSAN_BUAT: &str =
        "/perlengkapan/simpel/pengelolaan/penghapusan/buat";

    pub const ANALITIK_ROADMAP: &str = "/perlengkapan/simpel/analitik/roadmap";
    pub const ANALITIK_ROADMAP_BUAT: &str = "/perlengkapan/simpel/analitik/roadmap/buat";

    pub const ADMIN_ROLES: &str = "/perlengkapan/simpel/admin/roles";
    pub const ADMIN_AUDIT: &str = "/perlengkapan/simpel/admin/audit";
    /// Every authenticated user's own activity trail. Not under `/admin` and not a configurable
    /// feature: the server scopes it to the caller, so nobody needs a grant to read their own.
    pub const AKTIVITAS: &str = "/perlengkapan/simpel/aktivitas";
    pub const ADMIN_MASTER: &str = "/perlengkapan/simpel/admin/master";
    pub const ADMIN_TEMPLATES: &str = "/perlengkapan/simpel/admin/templates";
    pub const ADMIN_SYNC_STATUS: &str = "/perlengkapan/simpel/admin/status-sinkronisasi";
    pub const NOTIFIKASI: &str = "/perlengkapan/simpel/notifikasi";
    pub const ADMIN_WORKFLOW: &str = "/perlengkapan/simpel/admin/workflow";
    pub const ADMIN_WORKFLOW_MONITORING: &str = "/perlengkapan/simpel/admin/workflow-monitoring";

    pub const BANTUAN_PANDUAN: &str = "/perlengkapan/simpel/bantuan/panduan";
    pub const BANTUAN_FAQ: &str = "/perlengkapan/simpel/bantuan/faq";
    pub const BANTUAN_HELPDESK: &str = "/perlengkapan/simpel/bantuan/helpdesk";
}

fn belongs_to(path: &str, href: &str) -> bool {
    path == href
        || path
            .strip_prefix(href)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Which configurable feature a Perlengkapan URL belongs to.
///
/// Detail, edit and create pages inherit the feature of the list they are
/// reached from, so hiding "Daftar Kebutuhan" also closes a deep link to
/// `/kebutuhan-bmn/detail/<id>`.
pub fn feature_for_path(path: &str) -> Option<Feature> {
    use path::*;

    // Administrasi
    if belongs_to(path, ADMIN_ROLES) {
        return Some(Feature::AdminOtorisasi);
    }
    if belongs_to(path, ADMIN_AUDIT) {
        return Some(Feature::AdminAudit);
    }
    if belongs_to(path, ADMIN_MASTER) {
        return Some(Feature::AdminMaster);
    }
    if belongs_to(path, ADMIN_TEMPLATES) {
        return Some(Feature::AdminTemplates);
    }
    if belongs_to(path, ADMIN_WORKFLOW_MONITORING) {
        return Some(Feature::AdminWorkflowMonitoring);
    }
    if belongs_to(path, ADMIN_WORKFLOW) {
        return Some(Feature::AdminWorkflow);
    }
    if belongs_to(path, ADMIN_SYNC_STATUS) {
        return Some(Feature::AdminSyncStatus);
    }

    // Beranda: the dashboard home is a configurable menu entry like any other.
    if belongs_to(path, DASHBOARD) {
        return Some(Feature::Dashboard);
    }

    // Bank Aset
    if belongs_to(path, BANK_ASET_DASHBOARD) {
        return Some(Feature::BankAsetDashboard);
    }
    if belongs_to(path, BANK_ASET_DAFTAR) {
        return Some(Feature::BankAsetDaftar);
    }
    if belongs_to(path, BANK_ASET_SEBARAN) {
        return Some(Feature::BankAsetSebaran);
    }
    if belongs_to(path, BANK_ASET_QRCODE) {
        return Some(Feature::BankAsetQrcode);
    }

    // Kebutuhan BMN: edit belongs to "Buat", detail/satker/periode to "Daftar".
    if belongs_to(path, KEBUTUHAN_LAPORAN) {
        return Some(Feature::KebutuhanLaporan);
    }
    if belongs_to(path, KEBUTUHAN_BUAT) {
        return Some(Feature::KebutuhanBuat);
    }
    if let Some((modul, _)) = KEBUTUHAN_DAFTAR.rsplit_once('/')
        && belongs_to(path, modul)
    {
        return Some(if path.trim_end_matches('/').ends_with("/edit") {
            Feature::KebutuhanBuat
        } else {
            Feature::KebutuhanDaftar
        });
    }

    // Pakaian Dinas
    if belongs_to(path, PAKAIAN_JENIS) {
        return Some(Feature::PakaianJenis);
    }
    if belongs_to(path, PAKAIAN_PENGAJUAN) {
        return Some(Feature::PakaianPengajuan);
    }
    if belongs_to(path, PAKAIAN_REFERENSI_UKURAN) {
        return Some(Feature::PakaianReferensiUkuran);
    }
    if belongs_to(path, PAKAIAN_LAPORAN) {
        return Some(Feature::PakaianLaporan);
    }

    // Pengelolaan BMN
    if belongs_to(path, PENGELOLAAN_PEMAKAIAN) {
        return Some(Feature::PengelolaanPemakaian);
    }
    if belongs_to(path, PENGELOLAAN_PENGHAPUSAN) {
        return Some(Feature::PengelolaanPenghapusan);
    }

    // Analitik
    if belongs_to(path, ANALITIK_ROADMAP) {
        return Some(Feature::AnalitikRoadmap);
    }

    // Bantuan
    if belongs_to(path, BANTUAN_PANDUAN) {
        return Some(Feature::BantuanPanduan);
    }
    if belongs_to(path, BANTUAN_FAQ) {
        return Some(Feature::BantuanFaq);
    }
    if belongs_to(path, BANTUAN_HELPDESK) {
        return Some(Feature::BantuanHelpdesk);
    }

    None
}

/// The feature a resolved notification URL belongs to, if it is a known
/// Perlengkapan screen. Query and fragment are stripped first.
pub fn feature_for_notification_url(url: &str) -> Option<Feature> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    feature_for_path(path)
}

/// Whether a resolved notification URL may be opened with `features`.
///
/// URLs outside the known Perlengkapan routes (the portal, the inbox itself,
/// unknown screens) have no feature and stay reachable.
pub fn notification_allowed(url: &str, features: &FeatureSet) -> bool {
    feature_for_notification_url(url).is_none_or(|feature| features.contains(feature))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(path: &str) -> Option<Feature> {
        feature_for_path(&format!("/perlengkapan/simpel{path}"))
    }

    #[test]
    fn list_pages_map_to_their_menu_entry() {
        assert_eq!(f("/bank-aset/daftar"), Some(Feature::BankAsetDaftar));
        assert_eq!(f("/kebutuhan-bmn/daftar"), Some(Feature::KebutuhanDaftar));
        assert_eq!(f("/pakaian-dinas/jenis"), Some(Feature::PakaianJenis));
        assert_eq!(
            f("/pakaian-dinas/referensi-ukuran"),
            Some(Feature::PakaianReferensiUkuran)
        );
        assert_eq!(
            f("/pengelolaan/penghapusan"),
            Some(Feature::PengelolaanPenghapusan)
        );
        assert_eq!(f("/bantuan/helpdesk"), Some(Feature::BantuanHelpdesk));
    }

    #[test]
    fn deep_links_inherit_the_list_feature() {
        assert_eq!(f("/bank-aset/daftar/123"), Some(Feature::BankAsetDaftar));
        assert_eq!(
            f("/pakaian-dinas/pengajuan/abc/satker/0200010/isi"),
            Some(Feature::PakaianPengajuan)
        );
        assert_eq!(
            f("/pakaian-dinas/jenis/42/spesifikasi"),
            Some(Feature::PakaianJenis)
        );
        assert_eq!(
            f("/pengelolaan/pemakaian/detail/abc"),
            Some(Feature::PengelolaanPemakaian)
        );
    }

    #[test]
    fn edit_and_period_pages_are_not_orphans() {
        assert_eq!(f("/kebutuhan-bmn/abc/edit"), Some(Feature::KebutuhanBuat));
        assert_eq!(
            f("/kebutuhan-bmn/detail/abc"),
            Some(Feature::KebutuhanDaftar)
        );
        assert_eq!(f("/kebutuhan-bmn/periode"), Some(Feature::KebutuhanDaftar));
    }

    #[test]
    fn a_notification_link_follows_the_effective_grants() {
        // The grant the first-release seed gives an operator: Pakaian Dinas only.
        let operator = FeatureSet::new(crate::authz::PAKAIAN_DINAS_FEATURES.iter().copied());
        assert!(notification_allowed(
            "/perlengkapan/simpel/pakaian-dinas/pengajuan/1/satker",
            &operator
        ));
        assert!(!notification_allowed(
            "/perlengkapan/simpel/bank-aset/daftar?kode_siman=01",
            &operator
        ));
        // Unknown destinations and the portal itself are not gated here.
        assert!(notification_allowed("/portal/notifications", &operator));
    }

    #[test]
    fn a_notification_url_strips_query_and_fragment_before_mapping() {
        assert_eq!(
            feature_for_notification_url(
                "/perlengkapan/simpel/pakaian-dinas/pengajuan/4f28/satker?page=2#rekap"
            ),
            Some(Feature::PakaianPengajuan)
        );
        assert_eq!(
            feature_for_notification_url("/perlengkapan/simpel/bank-aset/daftar?kode_siman=01"),
            Some(Feature::BankAsetDaftar)
        );
    }
}
