//! Tiered RBAC data-visibility scope for SIMAN asset (`bank_aset`) queries.
//!
//! SIMAN assets live in `integrasi.siman_aset`, keyed by the SIMAN finance code
//! `kdsatker_keu`. The caller identity carried in the JWT is a MySIMKARI
//! `kode_satker` ([`Claims::satker_code`]) — a DIFFERENT code system (the two
//! are disjoint; only `nama_satker` overlaps — see integrasi migration
//! `003_satker_code_mapping.sql`). The tier predicates therefore map the caller
//! `kode_satker` → SIMAN `kdsatker_keu` / `wilayah_kode` via the cross-reference
//! view `integrasi.v_satker_code_map`.
//!
//! Tiers:
//! - [`AsetScope::All`]     — admin / pusat / validator_pusat (cross-satker
//!   roles, see [`Claims::is_cross_satker_role`]): no row restriction.
//! - [`AsetScope::Wilayah`] — `validator_wilayah`: every satker whose wilayah
//!   matches the caller's wilayah(s).
//! - [`AsetScope::Satker`]  — `operator_satker` / `validator_satker` (and any
//!   other satker-bound role): only the caller's own satker.
//! - [`AsetScope::Denied`]  — authenticated but no usable satker identity, or a
//!   satker that has no mapping: FAIL CLOSED (zero rows).
//!
//! Fail-closed note: when the caller's `kode_satker` has no row in
//! `v_satker_code_map` (e.g. an unmapped/unverified satker), the `Satker`/
//! `Wilayah` subqueries return the empty set, so `IN (…)` yields no rows. This
//! is intentional — an unmapped satker sees nothing rather than everything.
//!
//! WILAYAH MEANS THE SAME THING HERE AS EVERYWHERE ELSE — but it is spelled
//! differently, and that is deliberate. Every MySIMKARI-side scope resolves the
//! tier through `integrasi.v_satker_wilayah` (the Kejaksaan Tinggi above a
//! satker). This one keeps reading SIMAN's own `wilayah_kode`, because the two
//! are a measured bijection: across the 488 staging satkers carrying both, no
//! Kejati splits across two `wilayah_kode` and no `wilayah_kode` is shared by
//! two Kejati. Joining the view in here instead would add a join to the exact
//! predicate that caused the 11 s → sub-second incident in integrasi migration
//! 004, buying nothing today.
//!
//! That equivalence is a premise, so it is pinned by a test rather than left to
//! hold by luck: `wilayah_kode_and_kejati_are_the_same_partition` in
//! `tests/integration/satker_wilayah_test.rs` fails the build if MySIMKARI's
//! hierarchy and SIMAN's regional code ever stop agreeing. Without it, a
//! divergence would surface only as two different populations counted side by
//! side on the monitoring summary — silently.
//!
//! Keeping the prefix form also keeps SIMAN-only satkers visible: rows whose
//! `kdsatker_keu` is in the region but whose `kode_satker` MySIMKARI does not
//! know (65 such rows on staging) still belong to the wilayah's asset picture.

use crate::shared::middleware::Claims;

/// Boxed bind parameter compatible with the repository's dynamic-SQL builders.
type BoxedParam = Box<dyn tokio_postgres::types::ToSql + Sync + Send>;

/// Data-visibility scope for a single request against `integrasi.siman_aset`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AsetScope {
    /// No row restriction (cross-satker roles).
    All,
    /// Restrict to the caller's wilayah. Holds the caller MySIMKARI `kode_satker`.
    Wilayah(String),
    /// Restrict to ONE region by its SIMAN `wilayah_kode` (digits 6-9 of
    /// `kdsatker_keu`). Produced only by [`AsetScope::narrowed_to_wilayah`];
    /// never derived from claims.
    WilayahKode(String),
    /// Restrict to the caller's own satker. Holds the caller MySIMKARI `kode_satker`.
    Satker(String),
    /// Restrict to ONE satker's assets inside ONE region: its MySIMKARI `kode_satker` and a SIMAN
    /// `wilayah_kode`. A satker can hold assets under several SIMAN codes in different regions
    /// (staging has one spanning 0100 and 9999), so "this satker, in this region" is not "this
    /// satker". Produced only by [`AsetScope::narrowed_to_satker_in_wilayah`]; never derived from
    /// claims.
    SatkerDiWilayah(String, String),
    /// Fail closed — no satker identity. Yields zero rows.
    Denied,
}

/// Wilayah SIMAN pusat: unit Kejaksaan Agung dan atase. Tak punya Kejati, jadi tak ada `validator_wilayah`
/// di sana; jalurnya langsung dari operator satker ke `validator_pusat`.
pub const WILAYAH_PUSAT: &str = "0199";

/// Syarat sebuah baris `v_satker_code_map` (alias `m`) menjadi wilayah milik PENELEPON bertingkat wilayah:
/// kodenya ada, bukan wilayah pusat, dan satkernya sendiri punya Kejati penaung. Syarat terakhir menutup
/// satker yang kode keuangannya jatuh di wilayah biasa tetapi tak punya Kejati (Rumah Sakit Adhyaksa):
/// sisi Perlengkapan (`SatkerScope`) sudah menolaknya, sisi SIMAN harus sama. Dipakai oleh kueri aset
/// dan oleh penurunan wilayah penelepon, supaya keduanya tak pernah berbeda.
pub const WILAYAH_SAH_PENELEPON: &str = "m.wilayah_kode IS NOT NULL AND m.wilayah_kode <> '0199' \
     AND EXISTS (SELECT 1 FROM integrasi.v_satker_wilayah w WHERE w.kode_satker = m.kode_satker)";

impl AsetScope {
    /// Derive the visibility scope from the authenticated caller's claims.
    pub fn from_claims(claims: &Claims) -> Self {
        // Cross-satker roles (admin / admin_pusat / superadmin / validator_pusat)
        // see everything.
        if claims.is_cross_satker_role() {
            return Self::All;
        }
        // Everyone else needs a satker identity; without one, fail closed.
        let Some(code) = claims
            .satker_code
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Self::Denied;
        };
        // Widest held role wins — same rule as `SatkerScope::from_claims`, so the
        // two halves of a dashboard describe the same population.
        if claims.holds_role("validator_wilayah") {
            Self::Wilayah(code.to_string())
        } else {
            // operator_satker, validator_satker, and any other satker-bound role.
            Self::Satker(code.to_string())
        }
    }

    /// Narrow to a SINGLE satker for a drill-down. Mirrors
    /// [`crate::shared::satker_scope::SatkerScope::narrowed_to`] so the two
    /// halves of a filtered dashboard cannot end up describing different
    /// populations.
    ///
    /// `code` is a MySIMKARI `kode_satker`; the mapping to `kdsatker_keu`
    /// happens in the predicate, as it does for the untouched tiers.
    pub fn narrowed_to(&self, code: &str, in_scope: bool) -> Self {
        let allowed = match self {
            Self::All => true,
            Self::Denied => false,
            Self::Satker(own) => own == code,
            // Already one satker in one region: the same satker keeps its region, any other is out.
            Self::SatkerDiWilayah(own, _) => {
                return if own == code {
                    self.clone()
                } else {
                    Self::Denied
                };
            }
            Self::Wilayah(_) | Self::WilayahKode(_) => in_scope,
        };
        if allowed {
            Self::Satker(code.to_string())
        } else {
            Self::Denied
        }
    }

    /// Narrow to one region by SIMAN `wilayah_kode`. Only a reader who already
    /// sees everything may pick an arbitrary region; a regional validator may
    /// pick only their own, and a satker-tier reader may not widen to one.
    pub fn narrowed_to_wilayah(&self, wilayah_kode: &str, caller_wilayah: &[String]) -> Self {
        match self {
            Self::All => Self::WilayahKode(wilayah_kode.to_string()),
            Self::Wilayah(_) if caller_wilayah.iter().any(|w| w == wilayah_kode) => {
                Self::WilayahKode(wilayah_kode.to_string())
            }
            _ => Self::Denied,
        }
    }

    /// Narrow to ONE satker AND ONE region at once, the intersection: the satker's assets that sit
    /// in `wilayah_kode`.
    ///
    /// The satker is checked exactly as [`Self::narrowed_to`] does. The region is a second gate,
    /// and it may only narrow: a reader who sees everything may name any region; a regional
    /// validator only their own (`caller_wilayah`: every SIMAN code of it, since a satker can map
    /// to several regions and each one is theirs), because the satker's
    /// assets in another region are not theirs; a satker-tier reader may name any region, since
    /// it cuts their own satker down. Anything else is [`AsetScope::Denied`].
    pub fn narrowed_to_satker_in_wilayah(
        &self,
        code: &str,
        in_scope: bool,
        wilayah_kode: &str,
        caller_wilayah: &[String],
    ) -> Self {
        let region_allowed = match self {
            Self::All | Self::Satker(_) => true,
            Self::Wilayah(_) => caller_wilayah.iter().any(|w| w == wilayah_kode),
            Self::WilayahKode(own) | Self::SatkerDiWilayah(_, own) => own == wilayah_kode,
            Self::Denied => false,
        };
        if !region_allowed {
            return Self::Denied;
        }
        match self.narrowed_to(code, in_scope) {
            Self::Satker(satker) => Self::SatkerDiWilayah(satker, wilayah_kode.to_string()),
            other => other,
        }
    }

    /// The one satker this scope is bound to, for a reader who is bound to one (a satker-tier
    /// caller, or a drill-down to one satker). `None` for the tiers that span several.
    pub fn satker_terikat(&self) -> Option<&str> {
        match self {
            Self::Satker(code) | Self::SatkerDiWilayah(code, _) => Some(code),
            Self::All | Self::Wilayah(_) | Self::WilayahKode(_) | Self::Denied => None,
        }
    }

    /// Append this scope as a SQL condition over `integrasi.siman_aset` (bare
    /// `kdsatker_keu` column). Pushes the bind parameter (when any) onto
    /// `params` and returns the condition string, or `None` when no restriction
    /// applies ([`AsetScope::All`]).
    ///
    /// The returned condition is safe to splice into a `WHERE`/`AND` clause: it
    /// uses only positional placeholders (`$n`) for caller-supplied values and
    /// otherwise references fixed column/view names.
    pub fn push_condition(&self, params: &mut Vec<BoxedParam>) -> Option<String> {
        match self {
            Self::All => None,
            Self::Denied => Some("FALSE".to_string()),
            Self::Satker(code) => {
                params.push(Box::new(code.clone()));
                let i = params.len();
                Some(format!(
                    "kdsatker_keu IN (SELECT kdsatker_keu FROM integrasi.v_satker_code_map \
                     WHERE kode_satker = ${i} AND kdsatker_keu IS NOT NULL)"
                ))
            }
            Self::SatkerDiWilayah(code, wilayah) => {
                params.push(Box::new(code.clone()));
                let i = params.len();
                params.push(Box::new(wilayah.clone()));
                let j = params.len();
                Some(format!(
                    "(kdsatker_keu IN (SELECT kdsatker_keu FROM integrasi.v_satker_code_map \
                      WHERE kode_satker = ${i} AND kdsatker_keu IS NOT NULL) \
                     AND substring(kdsatker_keu FROM 6 FOR 4) = ${j})"
                ))
            }
            Self::Wilayah(code) => {
                params.push(Box::new(code.clone()));
                let i = params.len();
                Some(format!(
                    "substring(kdsatker_keu FROM 6 FOR 4) IN \
                     (SELECT m.wilayah_kode FROM integrasi.v_satker_code_map m \
                      WHERE m.kode_satker = ${i} AND {WILAYAH_SAH_PENELEPON})"
                ))
            }
            Self::WilayahKode(wilayah) => {
                params.push(Box::new(wilayah.clone()));
                let i = params.len();
                // The region compared directly, which is what the tier above
                // resolves to anyway — one less subquery for the same rows.
                Some(format!("substring(kdsatker_keu FROM 6 FOR 4) = ${i}"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn claims(role: &str, satker: Option<&str>) -> Claims {
        let mut c = Claims::with_roles(Uuid::nil(), "u", [role]);
        c.satker_code = satker.map(|s| s.to_string());
        c
    }

    #[test]
    fn cross_satker_roles_are_unrestricted() {
        for role in ["admin", "admin_pusat", "superadmin", "validator_pusat"] {
            // Even with a satker_code present, cross-satker roles see all.
            assert_eq!(
                AsetScope::from_claims(&claims(role, Some("02.28"))),
                AsetScope::All,
                "role {role} should be All"
            );
        }
    }

    #[test]
    fn a_wilayah_validator_never_gets_the_central_region_or_a_satker_without_a_kejati() {
        // Instansi pusat (wilayah 0199) tak punya validator wilayah: jalurnya operator satker -> validator
        // pusat. Satker tanpa Kejati penaung (RS Adhyaksa) juga tak boleh menurunkan wilayah dari kode
        // keuangannya. Kedua syarat ada di SATU konstanta yang dipakai kueri aset dan penurunan wilayah.
        let mut params = Vec::new();
        let sql = AsetScope::Wilayah("419344".to_string())
            .push_condition(&mut params)
            .expect("wilayah tier restricts");
        assert!(
            sql.contains("<> '0199'"),
            "wilayah pusat dikecualikan: {sql}"
        );
        assert!(
            sql.contains("v_satker_wilayah"),
            "satker tanpa Kejati tak punya wilayah: {sql}"
        );
        assert_eq!(WILAYAH_PUSAT, "0199");
        assert!(WILAYAH_SAH_PENELEPON.contains(WILAYAH_PUSAT));
    }

    #[test]
    fn the_central_region_stays_available_as_a_filter_for_cross_satker_readers() {
        // Yang dibatasi hanya wilayah MILIK penelepon bertingkat wilayah. Admin dan validator pusat tetap
        // boleh memilih 0199 sebagai filter untuk melihat cakupan instansi pusat.
        assert_eq!(
            AsetScope::All.narrowed_to_wilayah(WILAYAH_PUSAT, &[]),
            AsetScope::WilayahKode(WILAYAH_PUSAT.to_string())
        );
        // Penelepon bertingkat wilayah tak punya 0199 di daftarnya, jadi memilihnya ditolak.
        assert_eq!(
            AsetScope::Wilayah("02".to_string())
                .narrowed_to_wilayah(WILAYAH_PUSAT, &["0107".to_string()]),
            AsetScope::Denied
        );
    }

    #[test]
    fn validator_wilayah_is_wilayah_scoped() {
        assert_eq!(
            AsetScope::from_claims(&claims("validator_wilayah", Some("02.28"))),
            AsetScope::Wilayah("02.28".to_string())
        );
    }

    #[test]
    fn operator_and_validator_satker_are_satker_scoped() {
        for role in ["operator_satker", "validator_satker", "operator"] {
            assert_eq!(
                AsetScope::from_claims(&claims(role, Some("02.28"))),
                AsetScope::Satker("02.28".to_string()),
                "role {role} should be Satker"
            );
        }
    }

    #[test]
    fn missing_or_blank_satker_fails_closed() {
        assert_eq!(
            AsetScope::from_claims(&claims("operator_satker", None)),
            AsetScope::Denied
        );
        assert_eq!(
            AsetScope::from_claims(&claims("operator_satker", Some("   "))),
            AsetScope::Denied
        );
    }

    #[test]
    fn role_matching_is_case_insensitive() {
        assert_eq!(
            AsetScope::from_claims(&claims("Validator_Wilayah", Some("02.28"))),
            AsetScope::Wilayah("02.28".to_string())
        );
    }

    #[test]
    fn push_condition_all_adds_nothing() {
        let mut params: Vec<BoxedParam> = Vec::new();
        assert!(AsetScope::All.push_condition(&mut params).is_none());
        assert_eq!(params.len(), 0);
    }

    #[test]
    fn push_condition_denied_is_false_constant_no_param() {
        let mut params: Vec<BoxedParam> = Vec::new();
        let cond = AsetScope::Denied.push_condition(&mut params).unwrap();
        assert_eq!(cond, "FALSE");
        assert_eq!(params.len(), 0);
    }

    #[test]
    fn push_condition_satker_uses_next_placeholder() {
        // Simulate one pre-existing param so the scope must bind to $2.
        let mut params: Vec<BoxedParam> = vec![Box::new(1i64)];
        let cond = AsetScope::Satker("02.28".to_string())
            .push_condition(&mut params)
            .unwrap();
        assert!(cond.contains("kdsatker_keu IN"));
        assert!(cond.contains("kode_satker = $2"));
        assert_eq!(params.len(), 2);
    }

    #[test]
    fn push_condition_wilayah_decodes_region() {
        let mut params: Vec<BoxedParam> = Vec::new();
        let cond = AsetScope::Wilayah("02.28".to_string())
            .push_condition(&mut params)
            .unwrap();
        assert!(cond.contains("substring(kdsatker_keu FROM 6 FOR 4)"));
        assert!(cond.contains("wilayah_kode"));
        assert!(cond.contains("$1"));
        assert_eq!(params.len(), 1);
    }
    #[test]
    fn push_condition_satker_in_wilayah_binds_both_values_after_existing_params() {
        let mut params: Vec<BoxedParam> = vec![Box::new(1i64)];
        let cond = AsetScope::SatkerDiWilayah("02.28".to_string(), "0100".to_string())
            .push_condition(&mut params)
            .unwrap();
        assert!(cond.contains("kode_satker = $2"), "{cond}");
        assert!(
            cond.contains("substring(kdsatker_keu FROM 6 FOR 4) = $3"),
            "{cond}"
        );
        assert!(
            cond.contains(" AND "),
            "an intersection, not a union: {cond}"
        );
        assert_eq!(params.len(), 3);
    }

    /// A satker and a region together are an intersection, and the region may only narrow.
    #[test]
    fn a_satker_and_a_region_intersect_and_the_region_never_widens() {
        let satker_in_region = AsetScope::SatkerDiWilayah("S".into(), "0100".into());
        let kode = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();

        // Reads everything: any region.
        assert_eq!(
            AsetScope::All.narrowed_to_satker_in_wilayah("S", true, "0100", &[]),
            satker_in_region
        );
        // A satker-tier reader may cut their own satker by region, never another satker.
        let own = AsetScope::Satker("S".into());
        assert_eq!(
            own.narrowed_to_satker_in_wilayah("S", true, "0100", &[]),
            satker_in_region
        );
        assert_eq!(
            own.narrowed_to_satker_in_wilayah("T", true, "0100", &[]),
            AsetScope::Denied
        );
        // A regional validator: their own region only. The satker's assets in another region are
        // not theirs even when the satker is.
        let wilayah = AsetScope::Wilayah("W".into());
        assert_eq!(
            wilayah.narrowed_to_satker_in_wilayah("S", true, "0100", &kode(&["0100"])),
            satker_in_region
        );
        assert_eq!(
            wilayah.narrowed_to_satker_in_wilayah("S", true, "9999", &kode(&["0100"])),
            AsetScope::Denied,
            "a region that is not theirs"
        );
        assert_eq!(
            wilayah.narrowed_to_satker_in_wilayah("S", true, "0100", &[]),
            AsetScope::Denied,
            "a caller whose own region is unknown fails closed"
        );
        // A satker outside the caller's scope stays out whatever the region.
        assert_eq!(
            wilayah.narrowed_to_satker_in_wilayah("S", false, "0100", &kode(&["0100"])),
            AsetScope::Denied
        );
        assert_eq!(
            AsetScope::Denied.narrowed_to_satker_in_wilayah("S", true, "0100", &[]),
            AsetScope::Denied
        );
        // Narrowing what is already narrowed keeps the region and never swaps the satker.
        assert_eq!(satker_in_region.narrowed_to("S", true), satker_in_region);
        assert_eq!(satker_in_region.narrowed_to("T", true), AsetScope::Denied);
    }

    /// A satker can map to several SIMAN regions (0200010 on staging: 0100 and 9999), and the
    /// regional scope covers every one of them, so "the caller's region" is a SET and each member
    /// is theirs. Reading it as one value is what refused a legitimate request with a 500.
    #[test]
    fn a_regional_caller_owns_every_region_their_satker_maps_to() {
        let wilayah = AsetScope::Wilayah("W".into());
        let dua = vec!["0100".to_string(), "9999".to_string()];
        for w in ["0100", "9999"] {
            assert_eq!(
                wilayah.narrowed_to_wilayah(w, &dua),
                AsetScope::WilayahKode(w.to_string()),
                "{w} is one of their regions"
            );
            assert_eq!(
                wilayah.narrowed_to_satker_in_wilayah("S", true, w, &dua),
                AsetScope::SatkerDiWilayah("S".into(), w.to_string())
            );
        }
        assert_eq!(
            wilayah.narrowed_to_wilayah("1100", &dua),
            AsetScope::Denied,
            "a third region is not"
        );
    }

    #[test]
    fn only_the_satker_bound_scopes_name_a_satker() {
        assert_eq!(AsetScope::Satker("S".into()).satker_terikat(), Some("S"));
        assert_eq!(
            AsetScope::SatkerDiWilayah("S".into(), "0100".into()).satker_terikat(),
            Some("S")
        );
        for s in [
            AsetScope::All,
            AsetScope::Wilayah("W".into()),
            AsetScope::WilayahKode("0100".into()),
            AsetScope::Denied,
        ] {
            assert_eq!(s.satker_terikat(), None, "{s:?}");
        }
    }
}
