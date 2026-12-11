//! Which Bank Aset surfaces a caller may open.
//!
//! The dashboard, list, map and QR page are independently grantable. A page
//! must not offer a cross-link to a sibling the caller cannot open: the route
//! guard would answer "Akses Ditolak" after the click. Keeping the decision in
//! one small value makes the per-page rules testable without mounting Leptos.

use lib_core::authz::{Feature, FeatureSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AksiBankAset {
    pub dashboard: bool,
    pub daftar: bool,
    pub sebaran: bool,
    pub qrcode: bool,
}

impl AksiBankAset {
    pub fn dari(features: &FeatureSet) -> Self {
        Self {
            dashboard: features.contains(Feature::BankAsetDashboard),
            daftar: features.contains(Feature::BankAsetDaftar),
            sebaran: features.contains(Feature::BankAsetSebaran),
            qrcode: features.contains(Feature::BankAsetQrcode),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(keys: &[&str]) -> FeatureSet {
        FeatureSet::from_keys(keys.iter().copied())
    }

    #[test]
    fn a_dashboard_only_grant_offers_no_sibling_links() {
        let aksi = AksiBankAset::dari(&set(&["bank_aset_dashboard"]));
        assert!(aksi.dashboard);
        assert!(!aksi.daftar);
        assert!(!aksi.sebaran);
        assert!(!aksi.qrcode);
    }

    #[test]
    fn a_list_only_grant_offers_no_dashboard_or_qr_links() {
        let aksi = AksiBankAset::dari(&set(&["bank_aset_daftar"]));
        assert!(!aksi.dashboard);
        assert!(aksi.daftar);
        assert!(!aksi.sebaran);
        assert!(!aksi.qrcode);
    }

    #[test]
    fn each_bank_aset_surface_is_independent() {
        for (key, expected) in [
            (
                "bank_aset_dashboard",
                AksiBankAset {
                    dashboard: true,
                    daftar: false,
                    sebaran: false,
                    qrcode: false,
                },
            ),
            (
                "bank_aset_daftar",
                AksiBankAset {
                    dashboard: false,
                    daftar: true,
                    sebaran: false,
                    qrcode: false,
                },
            ),
            (
                "bank_aset_sebaran",
                AksiBankAset {
                    dashboard: false,
                    daftar: false,
                    sebaran: true,
                    qrcode: false,
                },
            ),
            (
                "bank_aset_qrcode",
                AksiBankAset {
                    dashboard: false,
                    daftar: false,
                    sebaran: false,
                    qrcode: true,
                },
            ),
        ] {
            assert_eq!(AksiBankAset::dari(&set(&[key])), expected, "{key}");
        }
    }
}
