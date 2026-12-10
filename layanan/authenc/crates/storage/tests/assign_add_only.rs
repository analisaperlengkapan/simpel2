//! The Portal's Add button must not erase a scheduled window. It sends
//! `mode=add_only`, which skips the DO UPDATE when the grant exists.
//!
//!   DATABASE_URL=postgres://... cargo test -p authenc-storage \
//!     --test assign_add_only -- --ignored

use authenc_storage::Database;
use uuid::Uuid;

const UPSERT: &str = "INSERT INTO user_roles (user_id, role_id, valid_from, valid_until) \
     VALUES ($1, $2, NULL, NULL) \
     ON CONFLICT (user_id, role_id) DO UPDATE \
     SET valid_from = EXCLUDED.valid_from, valid_until = EXCLUDED.valid_until \
     WHERE (NOT $3 \
            OR (user_roles.valid_until IS NOT NULL AND user_roles.valid_until <= now())) \
       AND (user_roles.valid_from IS DISTINCT FROM EXCLUDED.valid_from \
            OR user_roles.valid_until IS DISTINCT FROM EXCLUDED.valid_until)";

async fn bounds(db: &Database, user_id: Uuid, role: Uuid) -> (bool, bool) {
    let row = db
        .query_one(
            "SELECT valid_from IS NOT NULL AS from_set, valid_until IS NOT NULL AS until_set \
             FROM user_roles WHERE user_id = $1 AND role_id = $2",
            &[&user_id, &role],
        )
        .await
        .expect("bounds");
    (row.get("from_set"), row.get("until_set"))
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing at a migrated authenc database"]
async fn add_only_keeps_a_scheduled_window() {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let db = Database::new(&url, 1).await.expect("connect");
    let user_id = Uuid::new_v4();
    let role: Uuid = db
        .query_one(
            "SELECT id FROM roles WHERE name = 'operator_satker' AND deleted_at IS NULL",
            &[],
        )
        .await
        .expect("role")
        .get(0);
    db.execute(
        "INSERT INTO users (id, username, email, enabled) VALUES ($1, $2, $3, true)",
        &[
            &user_id,
            &format!("add_only_{user_id}"),
            &format!("{user_id}@test.invalid"),
        ],
    )
    .await
    .expect("user");
    db.execute(
        "INSERT INTO user_roles (user_id, role_id, valid_from, valid_until) \
         VALUES ($1, $2, now() + interval '1 day', now() + interval '2 days')",
        &[&user_id, &role],
    )
    .await
    .expect("scheduled grant");

    db.execute(UPSERT, &[&user_id, &role, &true])
        .await
        .expect("add only");
    assert_eq!(
        bounds(&db, user_id, role).await,
        (true, true),
        "add_only must leave the scheduled window alone"
    );

    db.execute(UPSERT, &[&user_id, &role, &false])
        .await
        .expect("replace");
    assert_eq!(
        bounds(&db, user_id, role).await,
        (false, false),
        "an explicit replace still clears the window"
    );

    db.execute(
        "UPDATE user_roles SET valid_from = now() - interval '2 days', \
         valid_until = now() - interval '1 day' WHERE user_id = $1 AND role_id = $2",
        &[&user_id, &role],
    )
    .await
    .expect("expire");
    db.execute(UPSERT, &[&user_id, &role, &true])
        .await
        .expect("add only expired");
    assert_eq!(
        bounds(&db, user_id, role).await,
        (false, false),
        "add_only must replace an expired grant, not leave it dead"
    );
    let active: bool = db
        .query_one(
            "SELECT authenc.role_grant_active(valid_from, valid_until) \
             FROM user_roles WHERE user_id = $1 AND role_id = $2",
            &[&user_id, &role],
        )
        .await
        .expect("active")
        .get(0);
    assert!(active, "the replaced grant takes effect");

    db.execute("DELETE FROM user_roles WHERE user_id = $1", &[&user_id])
        .await
        .ok();
    db.execute("DELETE FROM users WHERE id = $1", &[&user_id])
        .await
        .ok();
}
