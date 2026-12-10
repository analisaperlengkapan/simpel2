//! Migration-level check for legacy NIPs that contain Unicode grouping
//! whitespace (U+00A0 in particular), which `regexp_replace(nip, '\s', ...)`
//! can miss under a libc locale such as en_US.UTF-8.

use tokio_postgres::NoTls;
use uuid::Uuid;

/// The same explicit Unicode White_Space set as `authenc_types::normalize_nip`.
const WHITESPACE: &str = r"E'\u0009\u000A\u000B\u000C\u000D\u0020\u0085\u00A0\u1680\u2000\u2001\u2002\u2003\u2004\u2005\u2006\u2007\u2008\u2009\u200A\u2028\u2029\u202F\u205F\u3000'";

#[tokio::test]
async fn a_nonbreaking_space_nip_cannot_be_reinserted_as_a_second_account() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("skipping: DATABASE_URL is not set");
        return;
    };
    let (client, connection) = match tokio_postgres::connect(&url, NoTls).await {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("skipping: {e}");
            return;
        }
    };
    tokio::spawn(async move {
        let _ = connection.await;
    });

    let table_exists: bool = client
        .query_one("SELECT to_regclass('authenc.users') IS NOT NULL", &[])
        .await
        .map(|row| row.get(0))
        .unwrap_or(false);
    if !table_exists {
        eprintln!("skipping: authenc.users is not present");
        return;
    }

    let realm = Uuid::nil();
    let spaced = "20000000\u{00A0}000000\u{00A0}0009";
    let canonical = "200000000000000009";
    let legacy_id = Uuid::new_v4();
    let second_id = Uuid::new_v4();
    let suffix = legacy_id.simple();

    client
        .execute(
            "INSERT INTO authenc.users (id, username, email, satker_code, realm_id, nip)
             VALUES ($1, $2, $3, '0300010', $4, $5)",
            &[
                &legacy_id,
                &format!("legacy-nbsp-{suffix}"),
                &format!("legacy-nbsp-{suffix}@example.test"),
                &realm,
                &spaced.to_string(),
            ],
        )
        .await
        .expect("seed the legacy row");

    // The migration's normalization step.
    client
        .execute(
            &format!(
                "UPDATE authenc.users SET nip = translate(nip, {WHITESPACE}, '') WHERE id = $1"
            ),
            &[&legacy_id],
        )
        .await
        .expect("normalize the legacy row");

    let second = client
        .execute(
            "INSERT INTO authenc.users (id, username, email, satker_code, realm_id, nip)
             VALUES ($1, $2, $3, '0300010', $4, $5)",
            &[
                &second_id,
                &format!("canonical-{suffix}"),
                &format!("canonical-{suffix}@example.test"),
                &realm,
                &canonical.to_string(),
            ],
        )
        .await;

    let cleanup = client
        .execute(
            "DELETE FROM authenc.users WHERE id = $1 OR id = $2",
            &[&legacy_id, &second_id],
        )
        .await;
    assert!(cleanup.is_ok(), "cleanup failed: {cleanup:?}");

    let err = second.expect_err("the unique index must reject the canonical duplicate");
    assert_eq!(err.code().map(|c| c.code()), Some("23505"));
}
