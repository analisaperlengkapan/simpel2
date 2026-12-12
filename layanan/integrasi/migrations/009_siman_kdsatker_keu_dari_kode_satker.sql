-- Migration 009: siman_aset.kdsatker_keu follows kode_satker on every write.
--
-- The SIMAN sync inserts the JSON keys of each record as columns. The records of the live SIMAN API carry
-- the finance satker code (`006011900008373000KD`) under `kode_satker`; the data loaded before (a copy made
-- on staging, June 2026) carried it in `kdsatker_keu`. Everything that scopes assets by satker reads
-- `kdsatker_keu`: Bank Aset, `v_satker_code_map`, the dashboards. The first complete production pull
-- (2026-12-12) therefore left 596,541 of 675,695 rows without it, and Bank Aset saw 79,154 assets.
--
-- Migration 001 says `kdsatker_keu` is "populated via the satker mapping", but nothing on the pull path did
-- that. A trigger is the guard that covers every writer (the weekly CronJob, an upsert, a manual load):
-- a row that arrives without `kdsatker_keu` and with a `kode_satker` takes it from there. A value that is
-- already set is never overwritten. The one-off backfill below repairs rows written before the trigger.
--
-- EXPAND-ONLY: a function, a trigger and an UPDATE of NULL columns. The code of the previous release ignores
-- all three, so `helm rollback` needs no database restore.
-- Replayed on every deploy (AGENTS.md §0): the function is CREATE OR REPLACE, the trigger is created only
-- when absent (so a replay takes no lock on the 675k-row table), and the backfill matches nothing once done.

SET LOCAL lock_timeout = '15s';

-- `kode_satker` is not in migrations 001-008: the sync adds a column for every key of the SIMAN record it has
-- not seen (that is how production got it). A database built only from these migrations has no such column
-- yet, and the trigger below must be able to read it. Added only when absent, so a replay takes no lock.
DO $do$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = 'integrasi' AND table_name = 'siman_aset' AND column_name = 'kode_satker'
    ) THEN
        ALTER TABLE integrasi.siman_aset ADD COLUMN kode_satker TEXT;
    END IF;
END
$do$;

CREATE OR REPLACE FUNCTION integrasi.siman_aset_kdsatker_keu_dari_kode() RETURNS trigger
    LANGUAGE plpgsql AS $fn$
BEGIN
    IF NEW.kdsatker_keu IS NULL AND NEW.kode_satker IS NOT NULL AND NEW.kode_satker <> '' THEN
        NEW.kdsatker_keu := NEW.kode_satker;
    END IF;
    RETURN NEW;
END
$fn$;

DO $do$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_trigger
        WHERE tgname = 'trg_siman_aset_kdsatker_keu'
          AND tgrelid = 'integrasi.siman_aset'::regclass
    ) THEN
        CREATE TRIGGER trg_siman_aset_kdsatker_keu
            BEFORE INSERT OR UPDATE OF kode_satker, kdsatker_keu ON integrasi.siman_aset
            FOR EACH ROW EXECUTE FUNCTION integrasi.siman_aset_kdsatker_keu_dari_kode();
    END IF;
END
$do$;

UPDATE integrasi.siman_aset
   SET kdsatker_keu = kode_satker
 WHERE kdsatker_keu IS NULL AND kode_satker IS NOT NULL AND kode_satker <> '';
