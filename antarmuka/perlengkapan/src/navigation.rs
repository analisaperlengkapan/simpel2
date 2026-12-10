//! Centralized navigation registry for Perlengkapan sidebar.

use crate::routes;
use lib_core::authz::{Feature, FeatureSet};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NavItem {
    pub href: &'static str,
    pub icon: &'static str,
    pub label: &'static str,
    /// The configurable surface this entry belongs to. `None` means the entry
    /// is always visible (the dashboard home).
    pub feature: Option<Feature>,
}

#[derive(Clone, Copy)]
pub struct NavGroup {
    pub icon: &'static str,
    pub label: &'static str,
    pub accent: &'static str,
    /// Shown only when the active role is `admin` (pages are additionally
    /// guarded server-side + by `AdminLayout`; this only declutters the nav).
    pub admin_only: bool,
    pub items: &'static [NavItem],
}

#[derive(Clone, Copy)]
pub struct NavSection {
    pub title: &'static str,
    pub groups: &'static [NavGroup],
}

pub const DASHBOARD_ITEM: NavItem = NavItem {
    href: routes::path::DASHBOARD,
    icon: "fas fa-home",
    label: "Dashboard",
    feature: None,
};

const MODUL_UTAMA_GROUPS: &[NavGroup] = &[
    NavGroup {
        icon: "fas fa-boxes",
        label: "Bank Aset",
        accent: "rgb(var(--success-400))",
        admin_only: false,
        items: &[
            NavItem {
                href: routes::path::BANK_ASET_DASHBOARD,
                icon: "fas fa-chart-simple",
                label: "Dashboard",
                feature: Some(Feature::BankAsetDashboard),
            },
            NavItem {
                href: routes::path::BANK_ASET_DAFTAR,
                icon: "fas fa-list",
                label: "Daftar Aset",
                feature: Some(Feature::BankAsetDaftar),
            },
            NavItem {
                href: routes::path::BANK_ASET_SEBARAN,
                icon: "fas fa-map-location-dot",
                label: "Sebaran",
                feature: Some(Feature::BankAsetSebaran),
            },
            NavItem {
                href: routes::path::BANK_ASET_QRCODE,
                icon: "fas fa-qrcode",
                label: "Cetak QR Code",
                feature: Some(Feature::BankAsetQrcode),
            },
        ],
    },
    NavGroup {
        icon: "fas fa-clipboard-list",
        label: "Kebutuhan BMN",
        accent: "rgb(var(--orange-400))",
        admin_only: false,
        items: &[
            NavItem {
                href: routes::path::KEBUTUHAN_DAFTAR,
                icon: "fas fa-list",
                label: "Daftar",
                feature: Some(Feature::KebutuhanDaftar),
            },
            NavItem {
                href: routes::path::KEBUTUHAN_BUAT,
                icon: "fas fa-plus-circle",
                label: "Buat Baru",
                feature: Some(Feature::KebutuhanBuat),
            },
            NavItem {
                href: routes::path::KEBUTUHAN_LAPORAN,
                icon: "fas fa-chart-bar",
                label: "Laporan",
                feature: Some(Feature::KebutuhanLaporan),
            },
        ],
    },
    NavGroup {
        icon: "fas fa-tshirt",
        label: "Pakaian Dinas",
        accent: "rgb(var(--purple-400))",
        admin_only: false,
        items: &[
            NavItem {
                href: routes::path::PAKAIAN_JENIS,
                icon: "fas fa-tags",
                label: "Jenis",
                feature: Some(Feature::PakaianJenis),
            },
            NavItem {
                href: routes::path::PAKAIAN_PENGAJUAN,
                icon: "fas fa-paper-plane",
                label: "Pengajuan",
                feature: Some(Feature::PakaianPengajuan),
            },
            NavItem {
                href: routes::path::PAKAIAN_REFERENSI_UKURAN,
                icon: "fas fa-ruler",
                label: "Referensi Ukuran",
                feature: Some(Feature::PakaianReferensiUkuran),
            },
            NavItem {
                href: routes::path::PAKAIAN_LAPORAN,
                icon: "fas fa-chart-bar",
                label: "Laporan",
                feature: Some(Feature::PakaianLaporan),
            },
        ],
    },
    NavGroup {
        icon: "fas fa-cogs",
        label: "Pengelolaan BMN",
        accent: "rgb(var(--info-400))",
        admin_only: false,
        items: &[
            NavItem {
                href: routes::path::PENGELOLAAN_PEMAKAIAN,
                icon: "fas fa-file-signature",
                label: "Pemakaian BMN",
                feature: Some(Feature::PengelolaanPemakaian),
            },
            NavItem {
                href: routes::path::PENGELOLAAN_PENGHAPUSAN,
                icon: "fas fa-trash-alt",
                label: "Penghapusan",
                feature: Some(Feature::PengelolaanPenghapusan),
            },
        ],
    },
];

const ANALITIK_GROUPS: &[NavGroup] = &[NavGroup {
    icon: "fas fa-chart-line",
    label: "Analitik",
    accent: "rgb(var(--teal-400))",
    admin_only: false,
    items: &[NavItem {
        href: routes::path::ANALITIK_ROADMAP,
        icon: "fas fa-road",
        label: "Analisis Kebutuhan",
        feature: Some(Feature::AnalitikRoadmap),
    }],
}];

const ADMINISTRASI_GROUPS: &[NavGroup] = &[
    NavGroup {
        icon: "fas fa-shield-alt",
        label: "Admin",
        accent: "rgb(var(--danger-400))",
        admin_only: true,
        items: &[
            // No "Pengguna" entry: that page was removed (user administration
            // lives in portal, against authenc).
            NavItem {
                href: routes::path::ADMIN_ROLES,
                icon: "fas fa-user-tag",
                label: "Otorisasi",
                feature: Some(Feature::AdminOtorisasi),
            },
            NavItem {
                href: routes::path::ADMIN_AUDIT,
                icon: "fas fa-history",
                label: "Audit Log",
                feature: Some(Feature::AdminAudit),
            },
            NavItem {
                href: routes::path::ADMIN_MASTER,
                icon: "fas fa-database",
                label: "Master Data",
                feature: Some(Feature::AdminMaster),
            },
            NavItem {
                href: routes::path::ADMIN_TEMPLATES,
                icon: "fas fa-file-alt",
                label: "Template Dokumen",
                feature: Some(Feature::AdminTemplates),
            },
            NavItem {
                href: routes::path::ADMIN_WORKFLOW,
                icon: "fas fa-project-diagram",
                label: "Konfigurasi Workflow",
                feature: Some(Feature::AdminWorkflow),
            },
            NavItem {
                href: routes::path::ADMIN_WORKFLOW_MONITORING,
                icon: "fas fa-wave-square",
                label: "Monitoring Workflow",
                feature: Some(Feature::AdminWorkflowMonitoring),
            },
            NavItem {
                href: routes::path::ADMIN_SYNC_STATUS,
                icon: "fas fa-sync-alt",
                label: "Status Sinkronisasi",
                feature: Some(Feature::AdminSyncStatus),
            },
        ],
    },
    NavGroup {
        icon: "fas fa-life-ring",
        label: "Bantuan",
        accent: "rgb(var(--slate-400))",
        admin_only: false,
        items: &[
            NavItem {
                href: routes::path::BANTUAN_PANDUAN,
                icon: "fas fa-book",
                label: "Panduan",
                feature: Some(Feature::BantuanPanduan),
            },
            NavItem {
                href: routes::path::BANTUAN_FAQ,
                icon: "fas fa-question-circle",
                label: "FAQ",
                feature: Some(Feature::BantuanFaq),
            },
            NavItem {
                href: routes::path::BANTUAN_HELPDESK,
                icon: "fas fa-headset",
                label: "Helpdesk",
                feature: Some(Feature::BantuanHelpdesk),
            },
        ],
    },
];

pub const SIDEBAR_SECTIONS: &[NavSection] = &[
    NavSection {
        title: "MODUL UTAMA",
        groups: MODUL_UTAMA_GROUPS,
    },
    NavSection {
        title: "ANALITIK",
        groups: ANALITIK_GROUPS,
    },
    NavSection {
        title: "ADMINISTRASI",
        groups: ADMINISTRASI_GROUPS,
    },
];

/// Does `path` belong to the menu entry at `href`? The entry's own page and
/// everything below it: `/pakaian-dinas/pengajuan/<id>/satker` is part of
/// "Pengajuan". A bare prefix test would also claim
/// `/pakaian-dinas/pengajuan-lama`, so the next character must be a `/`.
pub fn belongs_to(path: &str, href: &str) -> bool {
    let path = path.trim_end_matches('/');
    path == href
        || path
            .strip_prefix(href)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Which configurable feature a URL belongs to, or `None` for a page that is
/// always reachable (dashboard, notifications, unknown routes).
///
/// Detail, edit and create pages inherit the feature of the list they are
/// reached from, so hiding "Daftar Kebutuhan" also closes a deep link to
/// `/kebutuhan-bmn/detail/<id>`.
pub fn feature_for_path(path: &str) -> Option<Feature> {
    use routes::path::*;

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
    if let Some((modul, _)) = KEBUTUHAN_DAFTAR.rsplit_once('/') {
        if belongs_to(path, modul) {
            return Some(if path.trim_end_matches('/').ends_with("/edit") {
                Feature::KebutuhanBuat
            } else {
                Feature::KebutuhanDaftar
            });
        }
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
/// Perlengkapan screen. Query and fragment are stripped first; a notification
/// may point at `/bank-aset/daftar?kode_siman=...`.
pub fn feature_for_notification_url(url: &str) -> Option<Feature> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    feature_for_path(path)
}

/// Whether a resolved notification URL may be opened with `features`.
///
/// URLs outside the known Perlengkapan routes (the portal, the inbox itself,
/// unknown screens) have no feature and stay reachable. A known screen whose
/// grant is missing must not be followed, because the route guard would show
/// "Akses Ditolak" after the click.
pub fn notification_allowed(url: &str, features: &FeatureSet) -> bool {
    feature_for_notification_url(url).is_none_or(|feature| features.contains(feature))
}

#[cfg(test)]
mod feature_path_tests {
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

    #[test]
    fn a_disabled_destination_is_not_allowed() {
        let campaign = "/perlengkapan/simpel/pakaian-dinas/pengajuan/4f28/satker";
        let no_pakaian = FeatureSet::from_keys(["pakaian_jenis"]);
        assert!(!notification_allowed(campaign, &no_pakaian));

        let with_pakaian = FeatureSet::from_keys(["pakaian_pengajuan"]);
        assert!(notification_allowed(campaign, &with_pakaian));
    }

    #[test]
    fn a_module_relative_notification_is_resolved_before_the_check() {
        let resolved =
            lib_ui::utils::notification_url::resolve_action_url("/pakaian-dinas/pengajuan/4f28")
                .expect("a module-relative notification path resolves");
        let no_pakaian = FeatureSet::from_keys(["pakaian_jenis"]);
        assert!(!notification_allowed(&resolved, &no_pakaian));
    }

    #[test]
    fn portal_and_unknown_notification_urls_stay_reachable() {
        let no_features = FeatureSet::default();
        assert!(notification_allowed("/portal/notifications", &no_features));
        assert!(notification_allowed(
            "/perlengkapan/simpel/notifikasi",
            &no_features
        ));
    }

    #[test]
    fn always_on_pages_have_no_feature() {
        assert_eq!(f("/dashboard"), None);
        assert_eq!(f("/notifikasi"), None);
    }

    #[test]
    fn a_lookalike_name_does_not_match() {
        assert_eq!(f("/pakaian-dinas/pengajuan-lama"), None);
    }
}
