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

/// Coming back to Perlengkapan after signing in at the Portal.
///
/// Perlengkapan has no sign-in of its own: its login page and its Keluar button send the browser to
/// `/portal/login`. Before leaving, Perlengkapan writes where to come back to under [`KUNCI`] in
/// `sessionStorage` (per tab, and the Portal is the same origin), so the Portal login needs nothing in
/// its URL. The Portal keeps the value across MFA verification and a required password change, and
/// consumes it once the sign-in completes. A `redirect_uri` query parameter is still honoured for links
/// made before this existed.
pub mod kembali {
    /// `sessionStorage` key holding the Perlengkapan path to open after the Portal sign-in.
    pub const KUNCI: &str = "post_login_redirect";

    /// `candidate` if it is a Perlengkapan path that is safe to open after sign-in: on this origin
    /// (one leading slash, no `//` or backslash that a browser could read as another host) and inside
    /// `/perlengkapan`.
    pub fn tujuan_sah(candidate: &str) -> Option<&str> {
        let di_perlengkapan =
            candidate == "/perlengkapan" || candidate.starts_with("/perlengkapan/");
        let satu_asal = !candidate.contains("//")
            && !candidate.contains('\\')
            && !candidate.chars().any(char::is_control);
        (di_perlengkapan && satu_asal).then_some(candidate)
    }

    /// How long a saved way back stays good, in milliseconds. Long enough to sign in (password, MFA
    /// code, a required password change), short enough that a Portal login started much later in the
    /// same tab, by someone who meant the Portal, is not sent to Perlengkapan.
    pub const BERLAKU_MS: u64 = 15 * 60 * 1000;

    /// The value to keep under [`KUNCI`]: the destination and when it was saved (`<path>|<ms>`).
    /// `None` for a destination that [`tujuan_sah`] rejects.
    pub fn nilai_tersimpan(tujuan: &str, sekarang_ms: u64) -> Option<String> {
        tujuan_sah(tujuan).map(|tujuan| format!("{tujuan}|{sekarang_ms}"))
    }

    /// The destination in a value written by [`nilai_tersimpan`], if it is still good at
    /// `sekarang_ms`: saved at most [`BERLAKU_MS`] ago (and not more than a minute in the future, for
    /// clock changes). A value without a time, from before the time was added, is not trusted.
    pub fn baca_tersimpan(nilai: &str, sekarang_ms: u64) -> Option<&str> {
        let (tujuan, disimpan) = nilai.rsplit_once('|')?;
        let disimpan: u64 = disimpan.parse().ok()?;
        let masih_berlaku = sekarang_ms.saturating_sub(disimpan) <= BERLAKU_MS
            && disimpan <= sekarang_ms.saturating_add(60_000);
        masih_berlaku.then_some(())?;
        tujuan_sah(tujuan)
    }

    /// Where to go after the Portal sign-in: the `redirect_uri` query parameter, then the legacy
    /// `redirect=perlengkapan` flag, then the value Perlengkapan saved in the tab. `None` stays on the
    /// Portal.
    pub fn pilih(
        redirect_uri: Option<&str>,
        redirect: Option<&str>,
        tersimpan: Option<&str>,
    ) -> Option<String> {
        if let Some(tujuan) = redirect_uri.and_then(tujuan_sah) {
            return Some(tujuan.to_string());
        }
        if redirect == Some("perlengkapan") {
            return Some(super::path::DASHBOARD.to_string());
        }
        tersimpan.and_then(tujuan_sah).map(str::to_string)
    }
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

    #[test]
    fn kembali_only_accepts_perlengkapan_paths_on_this_origin() {
        use super::kembali::tujuan_sah;
        assert_eq!(tujuan_sah(path::DASHBOARD), Some(path::DASHBOARD));
        assert_eq!(
            tujuan_sah("/perlengkapan/simpel/bank-aset/daftar?halaman=2"),
            Some("/perlengkapan/simpel/bank-aset/daftar?halaman=2")
        );
        for buruk in [
            "",
            "/portal/dashboard",
            "/perlengkapanx",
            "//evil.example/perlengkapan",
            "/perlengkapan//evil.example",
            "/perlengkapan/\\evil.example",
            "https://evil.example/perlengkapan",
            "/perlengkapan/\nx",
        ] {
            assert_eq!(tujuan_sah(buruk), None, "{buruk:?}");
        }
    }

    #[test]
    fn kembali_prefers_the_query_then_the_flag_then_the_saved_tab_value() {
        use super::kembali::pilih;
        let tersimpan = Some("/perlengkapan/simpel/notifikasi");
        assert_eq!(
            pilih(Some("/perlengkapan/simpel/aktivitas"), None, tersimpan).as_deref(),
            Some("/perlengkapan/simpel/aktivitas")
        );
        assert_eq!(
            pilih(None, Some("perlengkapan"), tersimpan).as_deref(),
            Some(path::DASHBOARD)
        );
        // Nothing in the URL: the value Perlengkapan saved before sending the tab to the Portal.
        assert_eq!(
            pilih(None, None, tersimpan).as_deref(),
            Some("/perlengkapan/simpel/notifikasi")
        );
        // A rejected query value does not hide a good saved one, and a bad saved one is ignored.
        assert_eq!(
            pilih(Some("//evil.example"), None, tersimpan).as_deref(),
            Some("/perlengkapan/simpel/notifikasi")
        );
        assert_eq!(pilih(None, None, Some("/portal/admin")), None);
        assert_eq!(pilih(None, None, None), None);
    }

    #[test]
    fn kembali_saved_value_expires_so_a_later_portal_login_stays_on_the_portal() {
        use super::kembali::{BERLAKU_MS, baca_tersimpan, nilai_tersimpan};
        let saat_simpan = 1_700_000_000_000;
        let nilai = nilai_tersimpan(path::DASHBOARD, saat_simpan).expect("sah");
        assert_eq!(nilai, format!("{}|{saat_simpan}", path::DASHBOARD));

        assert_eq!(baca_tersimpan(&nilai, saat_simpan), Some(path::DASHBOARD));
        assert_eq!(
            baca_tersimpan(&nilai, saat_simpan + BERLAKU_MS),
            Some(path::DASHBOARD)
        );
        // Too old: someone signing in to the Portal later in the same tab stays on the Portal.
        assert_eq!(baca_tersimpan(&nilai, saat_simpan + BERLAKU_MS + 1), None);
        // Saved "in the future" (clock moved back by more than a minute): not trusted.
        assert_eq!(baca_tersimpan(&nilai, saat_simpan - 60_001), None);
        // No time (the old format), a bad time, or a path outside Perlengkapan: not trusted.
        assert_eq!(baca_tersimpan(path::DASHBOARD, saat_simpan), None);
        assert_eq!(
            baca_tersimpan("/perlengkapan/simpel/dashboard|kemarin", saat_simpan),
            None
        );
        assert_eq!(
            baca_tersimpan(&format!("/portal/admin|{saat_simpan}"), saat_simpan),
            None
        );
        assert_eq!(nilai_tersimpan("//evil.example", saat_simpan), None);
    }
}
