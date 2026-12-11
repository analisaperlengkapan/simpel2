-- Dynamic feature/menu authorization per role.
--
-- `lib_core::authz::Capability` answers "may this role perform this kind of
-- action" and is a compile-time table. This table answers a different question:
-- "which application screens does this role see", and is meant to be edited by
-- an administrator while modules are still under construction.
--
-- A role with NO row here uses the code default computed in
-- `lib_core::authz::FeatureSet::default_for_role`: administrators see every
-- feature and every other role sees nothing. What the other roles see is the
-- rows of this table; V027 seeds the first release (Pakaian Dinas) and an
-- administrator edits them from the matrix. A row with an empty array is an
-- explicit "no features" and is not the same as no row (for a non-administrator
-- the two read the same today, but "reset" deletes the row while "save none"
-- keeps it).
--
-- Additive (expand): one new table, no existing object altered. Replay-safe.
CREATE TABLE IF NOT EXISTS perlengkapan.rbac_role_features (
    role_key   TEXT PRIMARY KEY,
    features   TEXT[] NOT NULL DEFAULT '{}',
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_by UUID
);

COMMENT ON TABLE perlengkapan.rbac_role_features IS
    'Override fitur/menu per role. Tanpa baris = bawaan kode (admin: semua fitur; role lain: tanpa menu). Isi awal (V027): fitur Pakaian Dinas untuk lima role. Array kosong = sengaja tanpa fitur.';

COMMENT ON COLUMN perlengkapan.rbac_role_features.features IS
    'Kunci fitur dari lib_core::authz::Feature (mis. pakaian_jenis, bank_aset_daftar).';
