-- The validator-action endpoint recorded `submit` under the generic `update`
-- verb, so the personal activity page's `submit` filter could not find an
-- operator's "Ajukan". New rows use `submit`; this backfill fixes only the
-- historical validator-action rows whose own metadata says the action was
-- submit.
UPDATE perlengkapan.audit_log
SET action = 'submit'
WHERE action = 'update'
  AND module = 'pakaian_dinas'
  AND action_name = 'pakaian_dinas.validator_action'
  AND metadata IS NOT NULL
  AND metadata->>'aksi' = 'submit';
