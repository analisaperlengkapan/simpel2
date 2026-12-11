//! The deferred trigger's invariant query must treat a past start with no
//! expiry as permanent, and must not count a disabled user's grant. These are
//! the two false-conflict cases the API precheck used to reject.
//!
//!   DATABASE_URL=postgres://... cargo test -p authenc-storage \
//!     --test permanent_admin_predicates -- --ignored

use authenc_storage::Database;
use uuid::Uuid;

async fn counted(db: &Database, user_id: Uuid, admin: Uuid) -> i64 {
    let row = db
        .query_one(
            "SELECT count(*) AS n FROM user_roles ur \
             JOIN users u ON u.id = ur.user_id AND u.enabled AND u.deleted_at IS NULL \
             WHERE ur.user_id = $1 AND ur.role_id = $2 \
               AND ur.valid_until IS NULL \
               AND authenc.role_grant_active(ur.valid_from, ur.valid_until)",
            &[&user_id, &admin],
        )
        .await
        .expect("count");
    row.get("n")
}

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing at a migrated authenc database"]
async fn past_start_and_disabled_targets_stay_out_of_the_conflict() {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let db = Database::new(&url, 1).await.expect("connect");
    let user_id = Uuid::new_v4();
    let admin: Uuid = db
        .query_one(
            "SELECT id FROM roles WHERE name = 'admin' AND deleted_at IS NULL",
            &[],
        )
        .await
        .expect("admin role")
        .get(0);
    db.execute(
        "INSERT INTO users (id, username, email, enabled) VALUES ($1, $2, $3, true)",
        &[
            &user_id,
            &format!("perm_pred_{user_id}"),
            &format!("{user_id}@test.invalid"),
        ],
    )
    .await
    .expect("user");
    db.execute(
        "INSERT INTO user_roles (user_id, role_id, valid_from, valid_until) \
         VALUES ($1, $2, now() - interval '1 day', NULL)",
        &[&user_id, &admin],
    )
    .await
    .expect("grant");

    assert_eq!(
        counted(&db, user_id, admin).await,
        1,
        "a past start with no expiry stays permanent"
    );
    db.execute(
        "UPDATE users SET enabled = false WHERE id = $1",
        &[&user_id],
    )
    .await
    .expect("disable");
    assert_eq!(
        counted(&db, user_id, admin).await,
        0,
        "a disabled user's grant is not counted"
    );

    db.execute("DELETE FROM user_roles WHERE user_id = $1", &[&user_id])
        .await
        .ok();
    db.execute("DELETE FROM users WHERE id = $1", &[&user_id])
        .await
        .ok();
}
