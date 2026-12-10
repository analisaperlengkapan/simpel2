//! The storage wrapper must keep the PostgreSQL server message: the IAM API
//! maps a trigger rejection like `permanent_admin_required` to a 409 by
//! inspecting it. `tokio_postgres::Error`'s `Display` alone is just "db error".
//!
//! Run against a migrated database:
//!   DATABASE_URL=postgres://... cargo test -p authenc-storage \
//!     --test database_error -- --ignored

use authenc_storage::Database;

#[tokio::test]
#[ignore = "requires DATABASE_URL pointing at a migrated authenc database"]
async fn server_message_survives_the_database_wrapper() {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let db = Database::new(&url, 1).await.expect("connect");
    let err = db
        .execute(
            "DO $$ BEGIN RAISE EXCEPTION 'permanent_admin_required'; END $$;",
            &[],
        )
        .await
        .expect_err("the DO block must raise");
    assert!(
        err.to_string().contains("permanent_admin_required"),
        "server message was lost: {err}"
    );
}
