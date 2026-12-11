-- Normalize employee numbers written before normalization was enforced.
-- Grouping whitespace is not part of the identity. The explicit Unicode set
-- mirrors `authenc_types::normalize_nip` (Rust `char::is_whitespace`), because
-- PostgreSQL's `\s` can miss U+00A0 under a libc locale such as en_US.UTF-8.
UPDATE authenc.users
SET nip = translate(
    nip,
    E'\u0009\u000A\u000B\u000C\u000D\u0020\u0085\u00A0\u1680\u2000\u2001\u2002\u2003\u2004\u2005\u2006\u2007\u2008\u2009\u200A\u2028\u2029\u202F\u205F\u3000',
    ''
)
WHERE nip IS NOT NULL
  AND nip <> translate(
      nip,
      E'\u0009\u000A\u000B\u000C\u000D\u0020\u0085\u00A0\u1680\u2000\u2001\u2002\u2003\u2004\u2005\u2006\u2007\u2008\u2009\u200A\u2028\u2029\u202F\u205F\u3000',
      ''
  );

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
