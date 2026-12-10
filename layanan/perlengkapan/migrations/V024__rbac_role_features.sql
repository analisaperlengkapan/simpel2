-- Dynamic feature/menu authorization per role.
--
-- `lib_core::authz::Capability` answers "may this role perform this kind of
-- action" and is a compile-time table. This table answers a different question:
-- "which application screens does this role see", and is meant to be edited by
-- an administrator while modules are still under construction.
--
-- A role with NO row here uses the default computed in
-- `lib_core::authz::FeatureSet::default_for_role`: administrators see every
-- feature, `validator_pusat` sees every business feature, and every other role
-- sees only Pakaian Dinas. A row with an empty array is an explicit "no
-- features" and is not the same as no row.
--
-- Storing only overrides keeps new features available to the default roles
-- without a migration; the first time an administrator saves a role, its exact
-- feature list is written here.
--
-- Additive (expand): one new table, no existing object altered. Replay-safe.
CREATE TABLE IF NOT EXISTS perlengkapan.rbac_role_features (
    role_key   TEXT PRIMARY KEY,
    features   TEXT[] NOT NULL DEFAULT '{}',
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_by UUID
);

COMMENT ON TABLE perlengkapan.rbac_role_features IS
    'Override fitur/menu per role. Tanpa baris = pakai bawaan kode (admin & validator_pusat luas, role lain hanya Pakaian Dinas). Array kosong = sengaja tanpa fitur.';

COMMENT ON COLUMN perlengkapan.rbac_role_features.features IS
    'Kunci fitur dari lib_core::authz::Feature (mis. pakaian_jenis, bank_aset_daftar).';
