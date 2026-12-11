-- 008_permanent_admin_invariant.sql
--
-- At least one enabled, active, non-expiring `admin` grant must exist at
-- transaction commit. Deferred constraint triggers run at commit, so a
-- transaction may temporarily remove the last admin as long as it restores one
-- before committing. The advisory lock (same key as the API) serializes
-- concurrent roster changes, so two edits cannot each count the other admin and
-- together leave nobody able to use the IAM console.
--
-- The emergency rollback guard (007_role_validity_window_rollback.sql) sets
-- `authenc.allow_last_admin_removal = on` for its transaction: removing a
-- windowed last admin is the security-correct choice before a pre-007 image
-- (which ignores the expiry) starts, even though the console is then locked.

CREATE OR REPLACE FUNCTION authenc.enforce_permanent_admin()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    admin_role_id uuid;
    affected boolean;
BEGIN
    IF current_setting('authenc.allow_last_admin_removal', true) = 'on' THEN
        RETURN NULL;
    END IF;

    SELECT id INTO admin_role_id
    FROM authenc.roles
    WHERE name = 'admin' AND deleted_at IS NULL;

    IF admin_role_id IS NULL THEN
        RETURN NULL;
    END IF;

    IF TG_TABLE_NAME = 'user_roles' THEN
        affected := CASE TG_OP
            WHEN 'DELETE' THEN OLD.role_id = admin_role_id
            WHEN 'UPDATE' THEN OLD.role_id = admin_role_id OR NEW.role_id = admin_role_id
            ELSE NEW.role_id = admin_role_id
        END;
    ELSE
        affected := EXISTS (
            SELECT 1 FROM authenc.user_roles
            WHERE user_id = OLD.id AND role_id = admin_role_id
        );
    END IF;

    IF NOT affected THEN
        RETURN NULL;
    END IF;

    PERFORM pg_advisory_xact_lock(28772997619311);

    IF NOT EXISTS (
        SELECT 1
        FROM authenc.user_roles ur
        JOIN authenc.users u ON u.id = ur.user_id AND u.enabled AND u.deleted_at IS NULL
        WHERE ur.role_id = admin_role_id
          AND ur.valid_until IS NULL
          AND authenc.role_grant_active(ur.valid_from, ur.valid_until)
    ) THEN
        RAISE EXCEPTION 'permanent_admin_required'
            USING ERRCODE = 'P0001',
                  HINT = 'Grant the admin role to another enabled user before removing the last one.';
    END IF;

    RETURN NULL;
END;
$$;

DROP TRIGGER IF EXISTS user_roles_permanent_admin ON authenc.user_roles;
CREATE CONSTRAINT TRIGGER user_roles_permanent_admin
    AFTER INSERT OR UPDATE OR DELETE ON authenc.user_roles
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW EXECUTE FUNCTION authenc.enforce_permanent_admin();

DROP TRIGGER IF EXISTS users_permanent_admin ON authenc.users;
CREATE CONSTRAINT TRIGGER users_permanent_admin
    AFTER UPDATE OF enabled, deleted_at OR DELETE ON authenc.users
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW EXECUTE FUNCTION authenc.enforce_permanent_admin();
