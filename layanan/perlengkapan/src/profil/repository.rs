use deadpool_postgres::Pool;

use crate::shared::error::{AppError, AppResult};
use crate::shared::repo::PoolExt;

/// The MySIMKARI photo FILE NAME for `nip`, if the employee row has one.
///
/// `nip` comes from the validated token, so the row is always the caller's
/// own. `nip` is UNIQUE in `integrasi.mysimkari_pegawai`, so at most one row
/// can match.
pub async fn foto_pegawai(pool: &Pool, nip: &str) -> AppResult<Option<String>> {
    let client = pool.client().await?;
    let row = client
        .query_opt(
            "SELECT foto FROM integrasi.mysimkari_pegawai WHERE nip = $1",
            &[&nip],
        )
        .await
        .map_err(|e| AppError::Database(e.to_string()))?;
    Ok(row
        .and_then(|r| r.try_get::<_, Option<String>>("foto").ok())
        .flatten()
        .map(|f| f.trim().to_string())
        .filter(|f| !f.is_empty()))
}
