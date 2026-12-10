-- Normalize employee numbers written before normalization was enforced.
-- Grouping spaces are not part of the identity, so `2000 0000 ...` and
-- `2000...` must collapse to one value before the unique index is built.
UPDATE authenc.users
SET nip = regexp_replace(nip, '\s', '', 'g')
WHERE nip IS NOT NULL
  AND nip <> regexp_replace(nip, '\s', '', 'g');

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
