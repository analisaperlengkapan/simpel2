-- First-release menu grants.
--
-- What a role sees is data (`rbac_role_features`), not code. The code default
-- (`lib_core::authz::FeatureSet::default_for_role`) is "everything" for an
-- administrator and "nothing" for every other role, so a role that has no row
-- sees no menu until it is granted one. This migration is that first grant:
--
--   * the four Pakaian Dinas screens for the roles that use them
--     (operator_satker, validator_satker, approver_satker, validator_wilayah);
--   * EVERY business screen (all but the administration pages) for
--     validator_pusat, so the central validator can try the whole application
--     while the other modules are being tested.
--
-- An administrator widens or narrows any role afterwards from the matrix
-- (Administrasi > Otorisasi); until then the other modules stay hidden from the
-- operational roles.
--
-- Idempotent and non-destructive: `ON CONFLICT DO NOTHING` never overwrites a
-- row an administrator already saved, and a replay after an administrator has
-- edited or reset a role re-seeds only a role that has no row at all.
-- (A reset deletes the row, so a replay can bring the seed back for a role the
-- administrator reset on purpose; the migration runs once per environment, so
-- this only matters for a restored database.)
--
-- The revision counter lives in `rbac_role_revisions` and a missing row there
-- is revision 0, so seeded rows start at revision 0 and the first save by an
-- administrator moves to 1 like any other.
--
-- Additive (expand): data only, no schema change. `helm rollback` to the
-- previous application version keeps working (it ignores these rows).
--
-- Held to the code by `rbac_seed_test` in layanan/perlengkapan: the first list
-- is `lib_core::authz::PAKAIAN_DINAS_FEATURES`, the second is every feature that
-- is not an administration surface.
INSERT INTO perlengkapan.rbac_role_features (role_key, features)
SELECT role_key,
       ARRAY['pakaian_jenis', 'pakaian_pengajuan', 'pakaian_referensi_ukuran', 'pakaian_laporan']::TEXT[]
FROM (VALUES
    ('operator_satker'),
    ('validator_satker'),
    ('approver_satker'),
    ('validator_wilayah')
) AS r(role_key)
ON CONFLICT (role_key) DO NOTHING;

INSERT INTO perlengkapan.rbac_role_features (role_key, features)
VALUES (
    'validator_pusat',
    ARRAY[
        'bank_aset_dashboard', 'bank_aset_daftar', 'bank_aset_sebaran', 'bank_aset_qrcode',
        'kebutuhan_daftar', 'kebutuhan_buat', 'kebutuhan_laporan',
        'pakaian_jenis', 'pakaian_pengajuan', 'pakaian_referensi_ukuran', 'pakaian_laporan',
        'pengelolaan_pemakaian', 'pengelolaan_penghapusan',
        'analitik_roadmap', 'bantuan_panduan', 'bantuan_faq', 'bantuan_helpdesk'
    ]::TEXT[]
)
ON CONFLICT (role_key) DO NOTHING;
