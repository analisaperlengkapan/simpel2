-- ============================================================================
-- Rollback guard for migration 007 (applied BY HAND, never by the replay check)
-- ============================================================================
-- A pre-007 authenc binary reads `user_roles` without checking `valid_from` /
-- `valid_until`, so every temporary grant would become permanent the moment
-- that binary starts serving tokens. Fail closed before such a rollback by
-- revoking every grant that has a window. Permanent grants (both bounds NULL)
-- are kept, so the rollback does not erase ordinary assignments.
--
-- The replay check skips `*_rollback.sql`; run this explicitly:
--
--   kubectl -n <ns> exec -i postgres-0 -c postgres -- \
--     sh -c 'psql -U "$POSTGRES_USER" -d dbsimpelv2' \
--     < 007_role_validity_window_rollback.sql

-- Dynamic SQL so the guard is a no-op on a pre-007 schema (no such columns)
-- and only parses the DELETE once they exist. The deploy pipeline runs this
-- unconditionally before every automatic rollback.
DO $$
BEGIN
    IF EXISTS (
        SELECT 1
        FROM information_schema.columns
        WHERE table_schema = 'authenc'
          AND table_name = 'user_roles'
          AND column_name = 'valid_until'
    ) THEN
        -- The 008 trigger refuses to remove the last permanent admin. An
        -- emergency rollback to a pre-007 image must remove windowed grants
        -- anyway: that image ignores the expiry, so keeping the grant would
        -- leave a permanent bypass. The console is then locked; a person must
        -- grant a fresh permanent admin.
        PERFORM set_config('authenc.allow_last_admin_removal', 'on', true);
        EXECUTE 'DELETE FROM authenc.user_roles
                 WHERE valid_until IS NOT NULL
                    OR (valid_from IS NOT NULL AND valid_from > now())';
    END IF;
END $$;
