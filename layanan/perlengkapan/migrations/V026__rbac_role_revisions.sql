-- Durable optimistic-lock revision per role.
--
-- V025 put `revision` on the override row, but a reset deletes that row. The
-- next save then started again at revision 1, so an editor still holding the
-- old revision 1 could silently replace a different override written after the
-- reset. Keep the counter in its own row so reset advances it instead of
-- erasing it.
--
-- No row means revision 0 (the built-in default). A reset keeps the row and
-- advances it, so a stale save/reset from before the reset gets 409 Conflict.
-- The old `rbac_role_features.revision` column is left in place for rollout
-- compatibility; new code reads and writes this table instead.
CREATE TABLE IF NOT EXISTS perlengkapan.rbac_role_revisions (
    role_key   TEXT PRIMARY KEY,
    revision   BIGINT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_by UUID
);

COMMENT ON TABLE perlengkapan.rbac_role_revisions IS
    'Revisi optimistic-lock per role yang bertahan setelah reset. Tanpa baris = revisi 0 (bawaan kode).';

COMMENT ON COLUMN perlengkapan.rbac_role_revisions.revision IS
    'Bertambah pada setiap simpan/reset yang mengubah keadaan role.';

INSERT INTO perlengkapan.rbac_role_revisions (role_key, revision, updated_at, updated_by)
SELECT role_key, revision, updated_at, updated_by
FROM perlengkapan.rbac_role_features
ON CONFLICT (role_key) DO NOTHING;
