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
-- Additive (expand): data only, no schema change. Rolling the application back to the version
-- before this one keeps serving: it drops the key it does not know when it reads a list. One
-- caveat: a matrix SAVE made on that older version replaces the stored list with the keys it knows
-- and so drops `dashboard`; redeploying does not bring it back, an administrator grants it again
-- in the matrix. From this release on a save keeps stored keys the running version does not know
-- (see `rbac.rs`), so the next added feature does not have this caveat.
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
