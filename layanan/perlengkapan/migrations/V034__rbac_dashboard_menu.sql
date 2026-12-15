-- The dashboard home becomes a configurable menu entry (`lib_core::authz::Feature::Dashboard`,
-- key `dashboard`).
--
-- Until now the "Dashboard" entry carried no feature, so every role saw it. From this release it
-- is granted like any other entry, from the matrix (Administrasi > Otorisasi). For now only the
-- administrator roles and the central validator keep it; every other role stops seeing it and is
-- sent to the first menu entry it is granted.
--
-- An administrator with no saved row sees everything by code default, so that needs no row. This
-- migration therefore only has to add the key to rows that already exist:
--
--   * `validator_pusat`, seeded by V027 with every business screen, which now includes `dashboard`;
--   * the administrator roles, in case one of them was saved to an explicit list before this
--     release (such a list would otherwise hide the dashboard from an administrator).
--
-- The revision of each changed role is moved on, the same way a save from the matrix does, so a
-- matrix that was open before this migration cannot save a stale list over the new grant (it gets
-- the "outdated" refusal and reloads). A missing revision row is revision 0.
--
-- Idempotent: a role that already holds `dashboard` is left alone, so a replay changes nothing.
-- Additive (expand): data only, no schema change; the previous application version ignores the
-- unknown key (`FeatureSet::from_keys` drops keys it does not know), so `helm rollback` keeps
-- working.
--
-- Held to the code by `rbac_seed_test` in layanan/perlengkapan.
WITH granted AS (
    UPDATE perlengkapan.rbac_role_features
       SET features = array_append(features, 'dashboard'),
           updated_at = now()
     WHERE role_key IN ('admin', 'superadmin', 'admin_pusat', 'validator_pusat')
       AND NOT ('dashboard' = ANY (features))
 RETURNING role_key
)
INSERT INTO perlengkapan.rbac_role_revisions (role_key, revision, updated_at, updated_by)
SELECT role_key, 1, now(), NULL
FROM granted
ON CONFLICT (role_key) DO UPDATE
   SET revision = perlengkapan.rbac_role_revisions.revision + 1,
       updated_at = now();
