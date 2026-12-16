//! Read-through cache for aggregates over the big SIMAN table.
//!
//! The Bank Aset analytics, the spread map, the filter options, the list count and the dashboard's asset figures
//! each read all 624 533 rows of `integrasi.siman_aset` (0.2-2.3 s apiece on an idle database, measured on
//! staging) and were recomputed on EVERY request, although the data only changes when SIMAN is synced.
//!
//! A cached value is served only while the data it was computed from is unchanged. "Unchanged" is the
//! `integrasi.data_versi` counters (bumped by statement triggers, visible at the writer's commit, see migration
//! 016) plus the file node of the materialized satker code map (a REFRESH makes a new one). Not a TTL: a TTL
//! would serve stale numbers to a test that seeds rows and asks again. A TTL still caps the age as a safety net
//! for a change this version cannot see.
//!
//! Safe by construction in three ways:
//!   * the version is read BEFORE the value is computed, so a write that lands in between makes the stored value
//!     look older than the data (recomputed next time), never newer;
//!   * a version that cannot be read (migration 016 not applied yet, a database error) means NO caching: the
//!     value is computed as it always was;
//!   * an error is never stored, and the key always carries the caller's complete scope and filter, so one
//!     caller's value is never another's.

use deadpool_postgres::Pool;
use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Mutex as AsyncMutex;

/// Keys carry user filters, so the map is bounded: when full it starts over (an in-flight computation keeps its
/// own slot alive and still stores its value there).
const MAX_ENTRIES: usize = 512;
/// The longest a value is served whatever its version says.
const MAX_AGE: Duration = Duration::from_secs(600);
/// The longest reading the data version may take before the caller goes on without the cache.
const VERSION_WAIT: Duration = Duration::from_secs(2);

struct Slot {
    version: String,
    at: Instant,
    value: Arc<dyn Any + Send + Sync>,
}

/// One slot per key, behind its own async lock: concurrent callers for the same key wait for the first
/// computation and reuse it instead of each scanning the table.
#[derive(Default)]
pub struct AggCache {
    slots: Mutex<HashMap<String, Arc<AsyncMutex<Option<Slot>>>>>,
}

impl AggCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// The value for `key` at `version`, computed by `compute` unless a value of that version and younger than
    /// `max_age` is held.
    pub async fn get_or_compute<T, E, F, Fut>(
        &self,
        key: &str,
        version: &str,
        max_age: Duration,
        compute: F,
    ) -> Result<T, E>
    where
        T: Clone + Send + Sync + 'static,
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        let cell = {
            let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            if slots.len() >= MAX_ENTRIES && !slots.contains_key(key) {
                slots.clear();
            }
            slots.entry(key.to_string()).or_default().clone()
        };
        let mut slot = cell.lock().await;
        if let Some(s) = slot.as_ref()
            && s.version == version
            && s.at.elapsed() < max_age
            && let Some(v) = s.value.downcast_ref::<T>()
        {
            return Ok(v.clone());
        }
        let value = compute().await?;
        *slot = Some(Slot {
            version: version.to_string(),
            at: Instant::now(),
            value: Arc::new(value.clone()),
        });
        Ok(value)
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.slots.lock().unwrap().len()
    }
}

/// The process-wide cache (repositories are built per request, so the cache cannot live in one).
pub fn global() -> &'static AggCache {
    static CACHE: OnceLock<AggCache> = OnceLock::new();
    CACHE.get_or_init(AggCache::new)
}

/// The version of everything the cached aggregates read; `None` when it cannot be read. It starts with the
/// database name: one process can talk to several (the integration tests build one per test), and two
/// databases must never share a stored value just because their counters happen to match.
pub async fn data_version(pool: &Pool) -> Option<String> {
    // Bounded: a pool that has no slot to spare must cost the caller a moment, not the 30 s checkout timeout.
    tokio::time::timeout(VERSION_WAIT, read_version(pool))
        .await
        .ok()
        .flatten()
}

async fn read_version(pool: &Pool) -> Option<String> {
    let client = pool.get().await.ok()?;
    let row = client
        .query_one(
            "SELECT current_database() || '|' \
                    || COALESCE(string_agg(tabel || '=' || counter::text, ',' ORDER BY tabel), '') || '|' \
                    || COALESCE(pg_relation_filenode(to_regclass('integrasi.mv_satker_code_map_auto'))::text, '') \
               FROM integrasi.data_versi",
            &[],
        )
        .await
        .ok()?;
    row.try_get::<_, String>(0).ok()
}

/// `compute`d through the global cache under `key` when the data version can be read, directly otherwise.
pub async fn cached<T, E, F, Fut>(pool: &Pool, key: String, compute: F) -> Result<T, E>
where
    T: Clone + Send + Sync + 'static,
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<T, E>>,
{
    match data_version(pool).await {
        Some(version) => {
            global()
                .get_or_compute(&key, &version, MAX_AGE, compute)
                .await
        }
        None => compute().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const AGE: Duration = Duration::from_secs(60);

    async fn value(
        cache: &AggCache,
        key: &str,
        version: &str,
        calls: &AtomicUsize,
        n: i64,
    ) -> Result<i64, String> {
        cache
            .get_or_compute(key, version, AGE, || async {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok::<_, String>(n)
            })
            .await
    }

    #[tokio::test]
    async fn the_same_version_is_computed_once() {
        let (cache, calls) = (AggCache::new(), AtomicUsize::new(0));
        assert_eq!(value(&cache, "k", "v1", &calls, 7).await, Ok(7));
        assert_eq!(
            value(&cache, "k", "v1", &calls, 999).await,
            Ok(7),
            "the stored value, not a new one"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_new_version_recomputes() {
        let (cache, calls) = (AggCache::new(), AtomicUsize::new(0));
        assert_eq!(value(&cache, "k", "v1", &calls, 1).await, Ok(1));
        assert_eq!(value(&cache, "k", "v2", &calls, 2).await, Ok(2));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(value(&cache, "k", "v2", &calls, 3).await, Ok(2));
    }

    #[tokio::test]
    async fn keys_never_share_a_value() {
        // the scope and the filter are part of the key: one caller's numbers must never reach another
        let (cache, calls) = (AggCache::new(), AtomicUsize::new(0));
        assert_eq!(value(&cache, "All|f", "v", &calls, 1).await, Ok(1));
        assert_eq!(
            value(&cache, "Satker(\"A\")|f", "v", &calls, 2).await,
            Ok(2)
        );
        assert_eq!(value(&cache, "All|f", "v", &calls, 9).await, Ok(1));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn an_old_value_is_not_served_past_its_age() {
        let cache = AggCache::new();
        let get = |n: i64| {
            cache.get_or_compute("k", "v", Duration::ZERO, move || async move {
                Ok::<_, String>(n)
            })
        };
        assert_eq!(get(1).await, Ok(1));
        assert_eq!(get(2).await, Ok(2), "a zero age holds nothing");
    }

    #[tokio::test]
    async fn an_error_is_not_stored() {
        let cache = AggCache::new();
        let failed: Result<i64, String> = cache
            .get_or_compute("k", "v", AGE, || async { Err("db down".to_string()) })
            .await;
        assert_eq!(failed, Err("db down".to_string()));
        let calls = AtomicUsize::new(0);
        assert_eq!(
            value(&cache, "k", "v", &calls, 5).await,
            Ok(5),
            "the next call computes"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_value_of_another_type_under_the_same_key_is_recomputed_not_misread() {
        let cache = AggCache::new();
        let n: Result<i64, String> = cache
            .get_or_compute("k", "v", AGE, || async { Ok(1_i64) })
            .await;
        assert_eq!(n, Ok(1));
        let s: Result<String, String> = cache
            .get_or_compute("k", "v", AGE, || async { Ok("x".to_string()) })
            .await;
        assert_eq!(s, Ok("x".to_string()));
    }

    #[tokio::test]
    async fn concurrent_callers_of_one_key_share_one_computation() {
        let cache = Arc::new(AggCache::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let mut tasks = Vec::new();
        for _ in 0..8 {
            let (cache, calls) = (cache.clone(), calls.clone());
            tasks.push(tokio::spawn(async move {
                cache
                    .get_or_compute("k", "v", AGE, || async {
                        calls.fetch_add(1, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        Ok::<_, String>(42_i64)
                    })
                    .await
            }));
        }
        for t in tasks {
            assert_eq!(t.await.unwrap(), Ok(42));
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "the other seven waited for the first"
        );
    }

    #[tokio::test]
    async fn the_map_is_bounded() {
        let (cache, calls) = (AggCache::new(), AtomicUsize::new(0));
        for i in 0..(MAX_ENTRIES + 10) {
            value(&cache, &format!("key{i}"), "v", &calls, 1)
                .await
                .unwrap();
        }
        assert!(cache.len() <= MAX_ENTRIES, "{} entries", cache.len());
    }
}
