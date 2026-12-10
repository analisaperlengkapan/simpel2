-- Normalize employee numbers written before trimming was enforced. A padded
-- value is the same NIP and must match exact lookups.
UPDATE authenc.users
SET nip = btrim(nip)
WHERE nip IS NOT NULL
  AND nip <> btrim(nip);

-- One employee number per realm among active accounts. Soft-deleted rows are
-- excluded so a deleted account can be recreated.
DO $$
DECLARE
    duplicate_groups integer;
BEGIN
    SELECT count(*) INTO duplicate_groups
    FROM (
        SELECT 1
        FROM authenc.users
        WHERE nip IS NOT NULL
          AND nip <> ''
          AND deleted_at IS NULL
        GROUP BY realm_id, nip
        HAVING count(*) > 1
    ) duplicates;

    IF duplicate_groups > 0 THEN
        RAISE EXCEPTION
            'Cannot enforce unique NIPs: % duplicate (realm, nip) groups exist. Reconcile them first.',
            duplicate_groups;
    END IF;
END $$;

CREATE UNIQUE INDEX IF NOT EXISTS idx_users_realm_nip_unique
ON authenc.users (realm_id, nip)
WHERE nip IS NOT NULL
  AND nip <> ''
  AND deleted_at IS NULL;
