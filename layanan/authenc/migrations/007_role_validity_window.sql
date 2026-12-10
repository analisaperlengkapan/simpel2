-- ============================================================================
-- Migration 007: time-boxed role grants
-- ============================================================================
-- `user_roles` used to be permanent by construction: a row exists ⇒ the role is
-- held, forever, until someone deletes the row. That is the wrong shape for a
-- short operational window ("everyone in this satker may enter pakaian dinas
-- data until 31 Dec"), where the grant must lapse on its own and leave an audit
-- trail of who was allowed what, until when.
--
-- This adds an optional window to the grant. Both columns are nullable, and
-- NULL means "unbounded on that side", so every existing row (both NULL) keeps
-- exactly its current permanent meaning. Nothing is rewritten; an older binary
-- that does not know these columns still reads the rows it always did.
--
-- Enforcement is a filter at read time, not a job: a grant is in force only
-- while `valid_from <= now < valid_until`. Every consumer that turns a row into
-- authority MUST apply `authenc.role_grant_active(...)` — the role list baked
-- into a token at login, the permission check, the IAM counts, and the
-- capability view below. (A periodic cleanup may delete expired rows, but it is
-- not required for correctness; the read filter is what denies.)
--
-- Effective latency: roles are embedded in the access token, whose lifetime is
-- ~15 minutes, so a grant that lapses takes effect at the next token issue. The
-- IAM revoke path already cuts sessions immediately; the temporary path relies
-- on the token lifetime, which is acceptable for a day-scale window.
--
-- ROLLBACK: a pre-007 binary does not know these columns, so it would treat a
-- temporary grant as permanent. Before deploying a pre-007 image, run
-- `007_role_validity_window_rollback.sql` (revokes every grant that has a
-- window; permanent grants are untouched). See infra/helm/RUNBOOK.md §3.

ALTER TABLE authenc.user_roles
    ADD COLUMN IF NOT EXISTS valid_from  timestamptz,
    ADD COLUMN IF NOT EXISTS valid_until timestamptz;

-- A window that ends before it starts grants nothing and is always a mistake.
-- Guard it in the database so a direct INSERT cannot create one either.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint
        WHERE conname = 'user_roles_valid_window_chk'
          AND conrelid = 'authenc.user_roles'::regclass
    ) THEN
        ALTER TABLE authenc.user_roles
            ADD CONSTRAINT user_roles_valid_window_chk
            CHECK (
                valid_until IS NULL
                OR valid_from IS NULL
                OR valid_until > valid_from
            );
    END IF;
END $$;

-- Supports "what lapses soon / what has lapsed" without scanning every grant.
CREATE INDEX IF NOT EXISTS idx_user_roles_valid_until
    ON authenc.user_roles (valid_until)
    WHERE valid_until IS NOT NULL;

COMMENT ON COLUMN authenc.user_roles.valid_from IS
    'Grant becomes effective at this instant; NULL = effective since assignment.';
COMMENT ON COLUMN authenc.user_roles.valid_until IS
    'Grant stops being effective at this instant (exclusive); NULL = permanent.';

-- One predicate for every SQL consumer, so the Rust loaders and the views
-- cannot drift. Half-open on the end: an instant equal to `valid_until` is
-- outside the window.
CREATE OR REPLACE FUNCTION authenc.role_grant_active(
    p_valid_from timestamptz,
    p_valid_until timestamptz,
    p_at timestamptz DEFAULT now()
) RETURNS boolean
LANGUAGE sql
STABLE
AS $$
    SELECT (p_valid_from IS NULL OR p_valid_from <= p_at)
       AND (p_valid_until IS NULL OR p_valid_until > p_at)
$$;

COMMENT ON FUNCTION authenc.role_grant_active(timestamptz, timestamptz, timestamptz) IS
    'TRUE when a user_roles grant is in force at p_at. NULL bound = unbounded on that side.';

-- ----------------------------------------------------------------------------
-- Capability view: an expired grant must stop granting capabilities.
--
-- `CapabilityChecker` reads this view, so without the predicate a temporary
-- role would keep its capabilities after `valid_until` simply because the row
-- still exists. Body mirrors 001_baseline with the validity predicate added;
-- CREATE OR REPLACE keeps it idempotent and preserves the column list.
-- ----------------------------------------------------------------------------
CREATE OR REPLACE VIEW authenc.v_user_effective_capabilities AS
 SELECT DISTINCT u.id AS user_id,
    u.username,
    c.id AS capability_id,
    c.code AS capability_code,
    c.resource_type,
    c.action,
    r.id AS role_id,
    r.name AS role_name,
    'role'::text AS grant_source
   FROM ((((authenc.users u
     JOIN authenc.user_roles ur ON ((u.id = ur.user_id)))
     JOIN authenc.roles r ON ((ur.role_id = r.id)))
     JOIN authenc.role_capabilities rc ON ((r.id = rc.role_id)))
     JOIN authenc.capabilities c ON ((rc.capability_id = c.id)))
  WHERE ((u.deleted_at IS NULL) AND (r.deleted_at IS NULL) AND (c.deleted_at IS NULL) AND ((rc.expires_at IS NULL) OR (rc.expires_at > now())) AND authenc.role_grant_active(ur.valid_from, ur.valid_until))
UNION
 SELECT DISTINCT u.id AS user_id,
    u.username,
    c.id AS capability_id,
    c.code AS capability_code,
    c.resource_type,
    c.action,
    NULL::uuid AS role_id,
    NULL::character varying AS role_name,
    'policy'::text AS grant_source
   FROM ((((authenc.users u
     JOIN authenc.user_policies up ON ((u.id = up.user_id)))
     JOIN authenc.authorization_policies ap ON ((up.policy_id = ap.id)))
     CROSS JOIN LATERAL jsonb_array_elements_text(ap.capabilities) cap_code(value))
     JOIN authenc.capabilities c ON (((c.code)::text = cap_code.value)))
  WHERE ((u.deleted_at IS NULL) AND (ap.deleted_at IS NULL) AND (ap.enabled = true) AND (c.deleted_at IS NULL) AND ((up.expires_at IS NULL) OR (up.expires_at > now())));

COMMENT ON VIEW authenc.v_user_effective_capabilities IS 'Consolidated view of all user capabilities from roles and policies';

-- ----------------------------------------------------------------------------
-- Perlengkapan role view: an expired grant must stop appearing as held.
-- Same body as 001_baseline plus the validity predicate.
-- ----------------------------------------------------------------------------
CREATE OR REPLACE VIEW authenc.v_user_perlengkapan_roles AS
 SELECT u.id AS user_id,
    u.username,
    u.email,
    r.name AS role_name,
    r.description AS role_description,
    ua_satker.value AS satker_code,
    ua_satker_name.value AS satker_name,
    ua_active.value AS active_role
   FROM (((((authenc.users u
     JOIN authenc.user_roles ur ON ((u.id = ur.user_id)))
     JOIN authenc.roles r ON ((ur.role_id = r.id)))
     LEFT JOIN authenc.user_attributes ua_satker ON (((u.id = ua_satker.user_id) AND ((ua_satker.name)::text = 'satker_code'::text))))
     LEFT JOIN authenc.user_attributes ua_satker_name ON (((u.id = ua_satker_name.user_id) AND ((ua_satker_name.name)::text = 'satker_name'::text))))
     LEFT JOIN authenc.user_attributes ua_active ON (((u.id = ua_active.user_id) AND ((ua_active.name)::text = 'active_role'::text))))
  WHERE ((r.name)::text = ANY ((ARRAY['operator_satker'::character varying, 'validator_wilayah'::character varying, 'validator_pusat'::character varying, 'admin'::character varying])::text[]))
    AND authenc.role_grant_active(ur.valid_from, ur.valid_until);
