-- ============================================================================
-- Rollback guard for migration 007 (applied BY HAND, never by the replay check)
-- ============================================================================
-- A pre-007 authenc binary reads `user_roles` without checking `valid_from` /
-- `valid_until`, so every temporary grant would become permanent the moment
-- that binary starts serving tokens. Fail closed before such a rollback by
-- revoking every grant that has a window and every token issued before now for
-- the affected users. Permanent grants (both bounds NULL) are kept, so the
-- rollback does not erase ordinary assignments.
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
        -- Deleting the grant is not enough: the pre-007 IAM guard trusts the
        -- token's admin claim. Revoke every token issued before now for the
        -- affected users (8 days covers the refresh token lifetime).
        EXECUTE 'INSERT INTO authenc.token_revocations (kind, value, revoked_at, expires_at, reason)
                 SELECT ''user'', ur.user_id::text, now(), now() + interval ''8 days'',
                        ''role window rollback: temporary grant removed''
                 FROM authenc.user_roles ur
                 WHERE (ur.valid_until IS NOT NULL
                        OR (ur.valid_from IS NOT NULL AND ur.valid_from > now()))
                   AND NOT EXISTS (
                       SELECT 1 FROM authenc.token_revocations r
                       WHERE r.kind = ''user'' AND r.value = ur.user_id::text
                         AND r.expires_at > now()
                   )';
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
