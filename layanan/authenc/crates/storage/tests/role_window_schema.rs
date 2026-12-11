//! A pre-007 schema has no `valid_from`/`valid_until`. PostgreSQL analyzes a
//! static `CASE` before evaluating it, so the rollback must check
//! `information_schema` first. This test proves the check reports absent
//! columns on a schema shaped like a pre-007 database.
//!
//!   DATABASE_URL=postgres://... cargo test -p authenc-storage \
//!     --test role_window_schema -- --ignored

use authenc_storage::Database;

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing at a migrated authenc database"]
async fn schema_check_reports_absent_columns() {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let db = Database::new(&url, 1).await.expect("connect");
    db.execute("DROP SCHEMA IF EXISTS pre007_test CASCADE", &[])
        .await
        .ok();
    db.execute("CREATE SCHEMA pre007_test", &[])
        .await
        .expect("schema");
    db.execute("CREATE TABLE pre007_test.user_roles (user_id uuid)", &[])
        .await
        .expect("table");
    let row = db
        .query_one(
            "SELECT CASE WHEN count(*) = 2 THEN 1 ELSE 0 END FROM information_schema.columns \
             WHERE table_schema='pre007_test' AND table_name='user_roles' \
             AND column_name IN ('valid_from','valid_until')",
            &[],
        )
        .await
        .expect("schema check");
    let has: i32 = row.get(0);
    db.execute("DROP SCHEMA pre007_test CASCADE", &[])
        .await
        .ok();
    assert_eq!(has, 0);
}
