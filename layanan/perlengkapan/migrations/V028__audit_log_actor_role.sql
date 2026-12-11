-- The authority a person acted under. The trail already records WHO (id + name/NIP)
-- and WHAT; an auditor also needs WHICH role the action was taken with, especially
-- when one account holds several roles (e.g. operator_satker + validator_wilayah).
--
-- Nullable on purpose: an event with no person (a scheduler, the workflow engine's
-- internal actor) has no human role. New writers set it; the sink also fills it from
-- the request's own identity for writers that only hand over an actor id.
ALTER TABLE perlengkapan.audit_log
    ADD COLUMN IF NOT EXISTS actor_role character varying(64);

COMMENT ON COLUMN perlengkapan.audit_log.actor_role IS
    'Authority the actor acted under (operator_satker, validator_pusat, admin, ...). NULL for events no person caused.';

-- The validator action has always put the deciding role in `metadata.role`;
-- backfill it so the rows that predate the column show it too. Scoped to the
-- module (and its action) so the migration does not scan the whole trail.
UPDATE perlengkapan.audit_log
SET actor_role = metadata->>'role'
WHERE actor_role IS NULL
  AND module = 'pakaian_dinas'
  AND action_name = 'pakaian_dinas.validator_action'
  AND metadata IS NOT NULL
  AND metadata ? 'role'
  AND length(metadata->>'role') > 0;

CREATE INDEX IF NOT EXISTS idx_audit_log_actor_role
    ON perlengkapan.audit_log (actor_role, occurred_at DESC);
