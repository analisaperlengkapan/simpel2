-- Optimistic concurrency for the dynamic feature matrix.
--
-- Two administrators can open the same role, edit different checkboxes, and
-- save in sequence. Without a revision, the second save replaces the whole
-- array and silently discards the first administrator's change. Every row now
-- carries a revision; the client sends the revision its draft was based on and
-- the server refuses a stale write with 409 Conflict.
--
-- No row means the built-in default and has revision 0. An explicit override
-- starts at revision 1. Additive and replay-safe.
ALTER TABLE perlengkapan.rbac_role_features
    ADD COLUMN IF NOT EXISTS revision BIGINT NOT NULL DEFAULT 1;

COMMENT ON COLUMN perlengkapan.rbac_role_features.revision IS
    'Revisi optimistic-lock. Baris baru mulai 1; setiap simpan menaikkannya. Tanpa baris = bawaan kode (revisi 0).';
