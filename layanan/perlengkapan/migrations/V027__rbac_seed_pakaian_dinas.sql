-- First-release menu grants: Pakaian Dinas for the roles that work with it.
--
-- What a role sees is data (`rbac_role_features`), not code. The code default
-- (`lib_core::authz::FeatureSet::default_for_role`) is "everything" for an
-- administrator and "nothing" for every other role, so a role that has no row
-- sees no menu until it is granted one. This migration is that first grant:
-- the four Pakaian Dinas screens, for the five roles that use them. An
-- administrator widens or narrows any role afterwards from the matrix
-- (Administrasi > Otorisasi); the other modules stay hidden until someone
-- grants them there.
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
-- Held to the code by a test: `pakaian_dinas_feature_seed` in
-- layanan/perlengkapan compares this list with
-- `lib_core::authz::PAKAIAN_DINAS_FEATURES`.
INSERT INTO perlengkapan.rbac_role_features (role_key, features)
SELECT role_key,
       ARRAY['pakaian_jenis', 'pakaian_pengajuan', 'pakaian_referensi_ukuran', 'pakaian_laporan']::TEXT[]
FROM (VALUES
    ('operator_satker'),
    ('validator_satker'),
    ('approver_satker'),
    ('validator_wilayah'),
    ('validator_pusat')
) AS r(role_key)
ON CONFLICT (role_key) DO NOTHING;
