use deadpool_postgres::Pool;
use uuid::Uuid;

use crate::shared::error::{AppError, AppResult};
use crate::shared::repo::PoolExt;

/// The caller's CURRENT MySIMKARI photo FILE NAME, resolved through their
/// identity row.
///
/// `user_id` is the stable token subject. `authenc.users.nip` is the current
/// link to an employee, so an IAM NIP correction moves the lookup with the
/// account. Reading the photo for the token's NIP instead would keep serving
/// the former employee's photo to an old session.
///
/// `nip` is UNIQUE in `integrasi.mysimkari_pegawai`, so the join yields at most
/// one employee. The account must still be enabled and not deleted: a token
/// whose revocation has not caught up must not disclose a photo either.
pub async fn foto_pegawai_pengguna(pool: &Pool, user_id: Uuid) -> AppResult<Option<String>> {
    let client = pool.client().await?;
    let row = client
        .query_opt(
            "SELECT p.foto
               FROM authenc.users u
               JOIN integrasi.mysimkari_pegawai p ON p.nip = u.nip
              WHERE u.id = $1
                AND u.enabled
                AND u.deleted_at IS NULL
              LIMIT 1",
            &[&user_id],
        )
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(row
        .and_then(|r| r.try_get::<_, Option<String>>("foto").ok())
        .flatten()
        .map(|f| f.trim().to_string())
        .filter(|f| !f.is_empty()))
}
