-- The dashboard home becomes a configurable menu entry (`lib_core::authz::Feature::Dashboard`,
-- key `dashboard`).
--
-- Until now the "Dashboard" entry carried no feature, so every role saw it. From this release it
-- is granted like any other entry, from the matrix (Administrasi > Otorisasi). For now only the
-- administrator roles and the central validator keep it; every other role stops seeing it and is
-- sent to the first menu entry it is granted.
--
-- Three cases keep the roles that must keep the dashboard:
--
--   1. a saved list for `validator_pusat` (seeded by V027 with every business screen) or for an
--      administrator role gets the key appended;
--   2. `validator_pusat` with NO row (an administrator reset it in Otorisasi) gets a row holding
--      only `dashboard`. Before this release such a role still opened the dashboard, because the
--      entry was always on, and nothing else: the row preserves exactly that and does not re-seed
--      the screens the reset removed on purpose;
--   3. an administrator role with no row sees everything by code default, so it needs no row, but
--      its revision still moves on (below).
--
-- The revision of every role whose effective list changed is moved on, the same way a save from
-- the matrix does, so a matrix tab opened before this migration cannot save a stale list over the
-- new grant: it gets the "outdated" refusal and reloads. That includes the administrator roles
-- without a row, whose effective list gained `dashboard` through the code default. A missing
-- revision row is revision 0. All four roles are in the built-in role catalogue, so a new revision
-- row adds no role to the matrix.
--
-- Idempotent for the grants: a role that already holds `dashboard` is not appended again and an
-- existing `validator_pusat` row is never replaced. A replay (a restored database) only moves the
-- revisions on once more, which at worst asks an open matrix to reload.
--
-- Older application versions do not know the key. Reading, they drop it from the editor; saving through
-- them REPLACES the stored list with the keys they know, which would delete the grant, both during the
-- rolling deploy (old pods still serve Otorisasi after this migration committed) and after a rollback.
-- The trigger at the end closes that at the source: an update that removes `dashboard` is undone
-- unless the writer says it means it (`SET LOCAL perlengkapan.rbac_exact_write = 'on'`), which only
-- this version's `update_rbac_role` does. A version that does not know the setting cannot remove the
-- grant by accident; this version still removes it when an administrator unchecks it. The trigger can
-- be dropped in a later release, once no version without it is a rollback target.
--
-- Additive (expand): the trigger and its function are new objects, no existing column changes.
--
-- Concurrency: during a rolling deploy the old pods still serve Otorisasi while the new pod migrates.
-- A reset or a first save of an override can be in flight when this runs, and the grants below read the
-- table as it was at their own snapshot. The migration therefore takes the SAME advisory lock the matrix
-- writers hold (`RBAC_WRITE_LOCK` in `rbac.rs`) in a statement of its own, before any data statement, so
-- those statements take their snapshot only after an in-flight reset or save has committed. The lock is
-- released with the migration's transaction. The seed insert also tolerates a row that appeared anyway.
--
-- Held to the code by `rbac_seed_test` in layanan/perlengkapan.
SELECT pg_advisory_xact_lock(hashtext('perlengkapan.rbac_role_features')::bigint);

WITH appended AS (
    UPDATE perlengkapan.rbac_role_features
       SET features = array_append(features, 'dashboard'),
           updated_at = now()
     WHERE role_key IN ('admin', 'superadmin', 'admin_pusat', 'validator_pusat')
       AND NOT ('dashboard' = ANY (features))
 RETURNING role_key
), seeded AS (
    INSERT INTO perlengkapan.rbac_role_features (role_key, features, updated_at)
    SELECT 'validator_pusat', ARRAY['dashboard']::TEXT[], now()
     WHERE NOT EXISTS (
        SELECT 1 FROM perlengkapan.rbac_role_features WHERE role_key = 'validator_pusat'
     )
    ON CONFLICT (role_key) DO NOTHING
 RETURNING role_key
), moved AS (
    SELECT role_key FROM appended
    UNION
    SELECT role_key FROM seeded
    UNION
    SELECT unnest(ARRAY['admin', 'superadmin', 'admin_pusat', 'validator_pusat'])
)
INSERT INTO perlengkapan.rbac_role_revisions (role_key, revision, updated_at, updated_by)
SELECT role_key, 1, now(), NULL
FROM moved
ON CONFLICT (role_key) DO UPDATE
   SET revision = perlengkapan.rbac_role_revisions.revision + 1,
       updated_at = now();

-- Keep `dashboard` against writers that do not know it (see the header).
CREATE OR REPLACE FUNCTION perlengkapan.rbac_keep_dashboard() RETURNS trigger
    LANGUAGE plpgsql AS $fn$
BEGIN
    IF current_setting('perlengkapan.rbac_exact_write', true) IS DISTINCT FROM 'on'
       AND 'dashboard' = ANY (OLD.features)
       AND NOT ('dashboard' = ANY (NEW.features)) THEN
        NEW.features := array_append(NEW.features, 'dashboard');
    END IF;
    RETURN NEW;
END
$fn$;

DROP TRIGGER IF EXISTS trg_rbac_keep_dashboard ON perlengkapan.rbac_role_features;
CREATE TRIGGER trg_rbac_keep_dashboard
    BEFORE UPDATE OF features ON perlengkapan.rbac_role_features
    FOR EACH ROW EXECUTE FUNCTION perlengkapan.rbac_keep_dashboard();
