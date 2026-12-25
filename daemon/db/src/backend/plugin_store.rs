//! A plugin's own key/value store: runtime queries, entries least recently used leave first.

use sqlx::SqlitePool;

/// Milliseconds, so entries used in the same second still order.
pub fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

use crate::{DbError, MAX_PLUGIN_STORE_BYTES, MAX_PLUGIN_VALUE_BYTES};

/// Reading an entry counts as a use; a miss stays read-only with no write transaction.
pub async fn get(
    pool: &SqlitePool,
    plugin_id: &str,
    key: &str,
    at: i64,
) -> Result<Option<Vec<u8>>, DbError> {
    let found: Option<(Vec<u8>, i64)> =
        sqlx::query_as("SELECT value, used_at FROM plugin_store WHERE plugin_id = ?1 AND key = ?2")
            .bind(plugin_id)
            .bind(key)
            .fetch_optional(pool)
            .await?;
    let Some((value, used_at)) = found else {
        return Ok(None);
    };
    if at > used_at {
        sqlx::query(
            "UPDATE plugin_store SET used_at = ?3 WHERE plugin_id = ?1 AND key = ?2 AND used_at < ?3",
        )
        .bind(plugin_id)
        .bind(key)
        .bind(at)
        .execute(pool)
        .await?;
    }
    Ok(Some(value))
}

pub async fn put(
    pool: &SqlitePool,
    plugin_id: &str,
    key: &str,
    value: &[u8],
    at: i64,
) -> Result<(), DbError> {
    if value.len() > MAX_PLUGIN_VALUE_BYTES {
        return Err(DbError::Backend(format!(
            "a stored value is at most {MAX_PLUGIN_VALUE_BYTES} bytes"
        )));
    }
    // Even alone, the entry must fit, or eviction could never get under the cap.
    if key.len() + value.len() > MAX_PLUGIN_STORE_BYTES {
        return Err(DbError::Backend(format!(
            "a stored entry is at most {MAX_PLUGIN_STORE_BYTES} bytes"
        )));
    }
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO plugin_store (plugin_id, key, value, used_at) VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT(plugin_id, key) DO UPDATE SET value = ?3, used_at = ?4",
    )
    .bind(plugin_id)
    .bind(key)
    .bind(value)
    .bind(at)
    .execute(&mut *tx)
    .await?;

    let mut total: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(LENGTH(value) + LENGTH(CAST(key AS BLOB))), 0) \
           FROM plugin_store WHERE plugin_id = ?1",
    )
    .bind(plugin_id)
    .fetch_one(&mut *tx)
    .await?;

    if total > MAX_PLUGIN_STORE_BYTES as i64 {
        // Oldest first, the entry just written last among equal stamps, so it is the one that stays.
        let rows: Vec<(String, i64)> = sqlx::query_as(
            "SELECT key, LENGTH(value) + LENGTH(CAST(key AS BLOB)) FROM plugin_store WHERE plugin_id = ?1 \
              ORDER BY used_at, key = ?2, key",
        )
        .bind(plugin_id)
        .bind(key)
        .fetch_all(&mut *tx)
        .await?;
        for (old, size) in rows {
            if total <= MAX_PLUGIN_STORE_BYTES as i64 {
                break;
            }
            // The entry just written stays, wherever its stamp sorts.
            if old == key {
                continue;
            }
            sqlx::query("DELETE FROM plugin_store WHERE plugin_id = ?1 AND key = ?2")
                .bind(plugin_id)
                .bind(&old)
                .execute(&mut *tx)
                .await?;
            total -= size;
        }
    }
    tx.commit().await?;
    Ok(())
}

pub async fn remove(pool: &SqlitePool, plugin_id: &str, key: &str) -> Result<(), DbError> {
    sqlx::query("DELETE FROM plugin_store WHERE plugin_id = ?1 AND key = ?2")
        .bind(plugin_id)
        .bind(key)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn trim(pool: &SqlitePool, plugin_id: &str, keep: u32) -> Result<(), DbError> {
    sqlx::query(
        "DELETE FROM plugin_store WHERE plugin_id = ?1 AND key NOT IN \
           (SELECT key FROM plugin_store WHERE plugin_id = ?1 ORDER BY used_at DESC, key LIMIT ?2)",
    )
    .bind(plugin_id)
    .bind(i64::from(keep))
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn pool() -> SqlitePool {
        let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
        super::super::migrations::run_migrations(&pool, None)
            .await
            .unwrap();
        pool
    }

    async fn keys(pool: &SqlitePool, plugin: &str) -> Vec<String> {
        sqlx::query_scalar("SELECT key FROM plugin_store WHERE plugin_id = ?1 ORDER BY key")
            .bind(plugin)
            .fetch_all(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn a_value_comes_back_and_is_replaced() {
        let pool = pool().await;
        assert_eq!(get(&pool, "p", "k", 1).await.unwrap(), None);
        put(&pool, "p", "k", b"one", 2).await.unwrap();
        put(&pool, "p", "k", b"two", 3).await.unwrap();
        assert_eq!(
            get(&pool, "p", "k", 4).await.unwrap(),
            Some(b"two".to_vec())
        );
        remove(&pool, "p", "k").await.unwrap();
        assert_eq!(get(&pool, "p", "k", 5).await.unwrap(), None);
    }

    #[tokio::test]
    async fn plugins_do_not_see_each_others_keys() {
        let pool = pool().await;
        put(&pool, "a", "k", b"mine", 1).await.unwrap();
        assert_eq!(get(&pool, "b", "k", 2).await.unwrap(), None);
        put(&pool, "b", "k", b"yours", 3).await.unwrap();
        remove(&pool, "b", "k").await.unwrap();
        trim(&pool, "b", 0).await.unwrap();
        assert_eq!(
            get(&pool, "a", "k", 4).await.unwrap(),
            Some(b"mine".to_vec())
        );
    }

    #[tokio::test]
    async fn a_value_past_the_cap_is_refused() {
        let pool = pool().await;
        let big = vec![0u8; MAX_PLUGIN_VALUE_BYTES + 1];
        assert!(put(&pool, "p", "k", &big, 1).await.is_err());
        let fits = vec![0u8; MAX_PLUGIN_VALUE_BYTES];
        put(&pool, "p", "k", &fits, 1).await.unwrap();
    }

    #[tokio::test]
    async fn trim_drops_the_least_recently_used() {
        let pool = pool().await;
        for (at, key) in [(1, "a"), (2, "b"), (3, "c")] {
            put(&pool, "p", key, b"v", at).await.unwrap();
        }
        // Reading `a` makes `b` the oldest.
        get(&pool, "p", "a", 4).await.unwrap();
        trim(&pool, "p", 2).await.unwrap();
        assert_eq!(keys(&pool, "p").await, ["a", "c"]);
        trim(&pool, "p", 5).await.unwrap();
        assert_eq!(keys(&pool, "p").await, ["a", "c"]);
    }

    #[tokio::test]
    async fn a_store_past_its_cap_loses_its_oldest_entries() {
        let pool = pool().await;
        let value = vec![0u8; MAX_PLUGIN_VALUE_BYTES];
        let fit = MAX_PLUGIN_STORE_BYTES / (MAX_PLUGIN_VALUE_BYTES + 1);
        for at in 0..=fit as i64 {
            put(&pool, "p", &format!("{at:04}"), &value, at)
                .await
                .unwrap();
        }
        put(&pool, "other", "k", b"v", 0).await.unwrap();
        let held = keys(&pool, "p").await;
        assert!(held.len() <= fit, "{} entries held", held.len());
        assert!(!held.contains(&"0000".to_string()), "the oldest is dropped");
        assert!(held.contains(&format!("{fit:04}")), "the newest stays");
        assert_eq!(keys(&pool, "other").await, ["k"]);
    }

    /// What the store holds in bytes, the way the quota counts it.
    async fn stored_bytes(pool: &SqlitePool, plugin: &str) -> i64 {
        sqlx::query_scalar(
            "SELECT COALESCE(SUM(LENGTH(CAST(key AS BLOB)) + LENGTH(value)), 0) \
               FROM plugin_store WHERE plugin_id = ?1",
        )
        .bind(plugin)
        .fetch_one(pool)
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn a_key_with_a_nul_is_charged_in_full() {
        let pool = pool().await;
        let tail = "x".repeat(1024 * 1024);
        for at in 0..20 {
            // SQLite's LENGTH of a TEXT stops at the NUL, so the tail was free.
            put(&pool, "p", &format!("\0{at:02}{tail}"), b"", at)
                .await
                .unwrap();
        }
        let held = stored_bytes(&pool, "p").await;
        assert!(held <= MAX_PLUGIN_STORE_BYTES as i64, "{held} bytes held");
    }

    #[tokio::test]
    async fn an_entry_past_the_quota_is_refused() {
        let pool = pool().await;
        let key = "k".repeat(MAX_PLUGIN_STORE_BYTES + 1);
        assert!(put(&pool, "p", &key, b"", 1).await.is_err());
        assert_eq!(stored_bytes(&pool, "p").await, 0);
    }

    #[tokio::test]
    async fn a_write_stamped_before_the_rest_still_fits_the_quota() {
        let pool = pool().await;
        let value = vec![0u8; MAX_PLUGIN_VALUE_BYTES];
        let fit = MAX_PLUGIN_STORE_BYTES / (MAX_PLUGIN_VALUE_BYTES + 4);
        for at in 0..fit as i64 {
            put(&pool, "p", &format!("{at:04}"), &value, 100 + at)
                .await
                .unwrap();
        }
        // The clock stepped back: the new entry looks older than all others.
        put(&pool, "p", "late", &value, 1).await.unwrap();

        let held = stored_bytes(&pool, "p").await;
        assert!(held <= MAX_PLUGIN_STORE_BYTES as i64, "{held} bytes held");
        assert!(keys(&pool, "p").await.contains(&"late".to_string()));
    }
}
