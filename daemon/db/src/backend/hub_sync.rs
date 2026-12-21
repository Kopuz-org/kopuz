//! SQLite persistence for Kopuzer hub E2EE sync cursor, durable outbox, and
//! deterministic last-write-wins (LWW) CRDT merge stamps.

use sqlx::SqlitePool;

use crate::{DbError, HubOutboxOp, HubSyncCursor};

pub async fn cursor(
    pool: &SqlitePool,
    user_id: &str,
    hub_url: &str,
) -> Result<HubSyncCursor, DbError> {
    let row: Option<(i64, i64, i64)> = sqlx::query_as(
        "SELECT last_server_seq, next_client_seq, last_synced_at \
         FROM hub_sync_state WHERE user_id = ?1 AND hub_url = ?2",
    )
    .bind(user_id)
    .bind(hub_url)
    .fetch_optional(pool)
    .await?;
    Ok(match row {
        Some((last_server_seq, next_client_seq, last_synced_at)) => HubSyncCursor {
            last_server_seq: last_server_seq.max(0) as u64,
            next_client_seq: next_client_seq.max(1) as u64,
            last_synced_at,
        },
        None => HubSyncCursor {
            last_server_seq: 0,
            next_client_seq: 1,
            last_synced_at: 0,
        },
    })
}

pub async fn advance_cursor(
    pool: &SqlitePool,
    user_id: &str,
    hub_url: &str,
    last_server_seq: u64,
    last_synced_at: i64,
) -> Result<(), DbError> {
    sqlx::query(
        "INSERT INTO hub_sync_state (user_id, hub_url, last_server_seq, next_client_seq, last_synced_at) \
         VALUES (?1, ?2, ?3, 1, ?4) \
         ON CONFLICT(user_id, hub_url) DO UPDATE SET \
             last_server_seq = MAX(hub_sync_state.last_server_seq, excluded.last_server_seq), \
             last_synced_at = MAX(hub_sync_state.last_synced_at, excluded.last_synced_at)",
    )
    .bind(user_id)
    .bind(hub_url)
    .bind(last_server_seq as i64)
    .bind(last_synced_at)
    .execute(pool)
    .await?;
    Ok(())
}

/// Atomically allocate the next monotonic `client_seq` for `(user_id, hub_url)`
/// and append a pending op to `hub_sync_outbox`.
pub async fn enqueue_op(
    pool: &SqlitePool,
    user_id: &str,
    hub_url: &str,
    namespace: &str,
    hlc_ms: i64,
    payload_json: &str,
    created_at: i64,
    key_fingerprint: &str,
) -> Result<u64, DbError> {
    let mut tx = super::begin_immediate(pool).await?;
    sqlx::query(
        "INSERT INTO hub_sync_state (user_id, hub_url, last_server_seq, next_client_seq, last_synced_at) \
         VALUES (?1, ?2, 0, 1, 0) \
         ON CONFLICT(user_id, hub_url) DO NOTHING",
    )
    .bind(user_id)
    .bind(hub_url)
    .execute(&mut *tx)
    .await?;

    let (seq,): (i64,) = sqlx::query_as(
        "SELECT next_client_seq FROM hub_sync_state WHERE user_id = ?1 AND hub_url = ?2",
    )
    .bind(user_id)
    .bind(hub_url)
    .fetch_one(&mut *tx)
    .await?;
    let next = seq.max(1);

    sqlx::query(
        "UPDATE hub_sync_state SET next_client_seq = ?3 WHERE user_id = ?1 AND hub_url = ?2",
    )
    .bind(user_id)
    .bind(hub_url)
    .bind(next + 1)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO hub_sync_outbox \
         (client_seq, hlc_ms, namespace, payload_json, created_at, user_id, hub_url, key_fingerprint) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )
    .bind(next)
    .bind(hlc_ms)
    .bind(namespace)
    .bind(payload_json)
    .bind(created_at)
    .bind(user_id)
    .bind(hub_url)
    .bind(key_fingerprint)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(next as u64)
}

/// Atomically enqueue a batch of outbox ops and advance a `kv` cursor in the same transaction
/// so partial failures can never re-enqueue already-committed ops.
#[allow(clippy::too_many_arguments)]
pub async fn enqueue_ops_with_meta(
    pool: &SqlitePool,
    user_id: &str,
    hub_url: &str,
    namespace: &str,
    hlc_ms: i64,
    payloads: &[String],
    created_at: i64,
    key_fingerprint: &str,
    meta_name: &str,
    meta_kind: &str,
    meta_value: &str,
) -> Result<usize, DbError> {
    if payloads.is_empty() {
        return Ok(0);
    }
    let mut tx = super::begin_immediate(pool).await?;
    sqlx::query(
        "INSERT INTO hub_sync_state (user_id, hub_url, last_server_seq, next_client_seq, last_synced_at) \
         VALUES (?1, ?2, 0, 1, 0) \
         ON CONFLICT(user_id, hub_url) DO NOTHING",
    )
    .bind(user_id)
    .bind(hub_url)
    .execute(&mut *tx)
    .await?;

    let (seq,): (i64,) = sqlx::query_as(
        "SELECT next_client_seq FROM hub_sync_state WHERE user_id = ?1 AND hub_url = ?2",
    )
    .bind(user_id)
    .bind(hub_url)
    .fetch_one(&mut *tx)
    .await?;
    let mut next = seq.max(1);

    for payload_json in payloads {
        sqlx::query(
            "INSERT INTO hub_sync_outbox \
             (client_seq, hlc_ms, namespace, payload_json, created_at, user_id, hub_url, key_fingerprint) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )
        .bind(next)
        .bind(hlc_ms)
        .bind(namespace)
        .bind(payload_json)
        .bind(created_at)
        .bind(user_id)
        .bind(hub_url)
        .bind(key_fingerprint)
        .execute(&mut *tx)
        .await?;
        next += 1;
    }

    sqlx::query(
        "UPDATE hub_sync_state SET next_client_seq = ?3 WHERE user_id = ?1 AND hub_url = ?2",
    )
    .bind(user_id)
    .bind(hub_url)
    .bind(next)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO kv (name, kind, value, updated_at) VALUES (?1, ?2, ?3, unixepoch()) \
         ON CONFLICT(kind, name) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
    )
    .bind(meta_name)
    .bind(meta_kind)
    .bind(meta_value)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(payloads.len())
}

pub async fn pending_ops(
    pool: &SqlitePool,
    user_id: &str,
    hub_url: &str,
    limit: u32,
) -> Result<Vec<HubOutboxOp>, DbError> {
    let rows: Vec<(i64, i64, String, String, String)> = sqlx::query_as(
        "SELECT client_seq, hlc_ms, namespace, payload_json, key_fingerprint \
         FROM hub_sync_outbox WHERE user_id = ?1 AND hub_url = ?2 \
         ORDER BY client_seq ASC LIMIT ?3",
    )
    .bind(user_id)
    .bind(hub_url)
    .bind(i64::from(limit.max(1)))
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(client_seq, hlc_ms, namespace, payload_json, key_fingerprint)| HubOutboxOp {
                client_seq: client_seq.max(0) as u64,
                hlc_ms,
                namespace,
                payload_json,
                key_fingerprint,
            },
        )
        .collect())
}

pub async fn pending_count(
    pool: &SqlitePool,
    user_id: &str,
    hub_url: &str,
) -> Result<u64, DbError> {
    let (count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM hub_sync_outbox WHERE user_id = ?1 AND hub_url = ?2")
            .bind(user_id)
            .bind(hub_url)
            .fetch_one(pool)
            .await?;
    Ok(count.max(0) as u64)
}

pub async fn ack_outbox(
    pool: &SqlitePool,
    user_id: &str,
    hub_url: &str,
    max_client_seq: u64,
) -> Result<(), DbError> {
    sqlx::query(
        "DELETE FROM hub_sync_outbox WHERE user_id = ?1 AND hub_url = ?2 AND client_seq <= ?3",
    )
    .bind(user_id)
    .bind(hub_url)
    .bind(max_client_seq as i64)
    .execute(pool)
    .await?;
    Ok(())
}

/// Whether an op stamped `(hlc_ms, device_id)` would win
/// [`try_apply_lww`] now, recording nothing. Lets a caller apply the op's
/// change first and only then record the stamp, so a change that fails to
/// apply is not mistaken for one already applied.
pub async fn lww_wins(
    pool: &SqlitePool,
    namespace: &str,
    entity_key: &str,
    hlc_ms: i64,
    device_id: &str,
) -> Result<bool, DbError> {
    let existing: Option<(i64, String)> = sqlx::query_as(
        "SELECT hlc_ms, device_id FROM hub_sync_lww WHERE namespace = ?1 AND entity_key = ?2",
    )
    .bind(namespace)
    .bind(entity_key)
    .fetch_optional(pool)
    .await?;
    Ok(existing
        .is_none_or(|(cur_hlc, cur_device)| (hlc_ms, device_id) > (cur_hlc, cur_device.as_str())))
}

/// Deterministic LWW-Element-Set check: compares `(hlc_ms, device_id)` against
/// the stored stamp for `(namespace, entity_key)`. Returns `true` and records
/// the new stamp only if this op wins; returns `false` for stale/duplicate ops.
pub async fn try_apply_lww(
    pool: &SqlitePool,
    namespace: &str,
    entity_key: &str,
    hlc_ms: i64,
    device_id: &str,
    tombstone: bool,
) -> Result<bool, DbError> {
    let mut tx = super::begin_immediate(pool).await?;
    let existing: Option<(i64, String)> = sqlx::query_as(
        "SELECT hlc_ms, device_id FROM hub_sync_lww WHERE namespace = ?1 AND entity_key = ?2",
    )
    .bind(namespace)
    .bind(entity_key)
    .fetch_optional(&mut *tx)
    .await?;

    if let Some((cur_hlc, cur_device)) = existing
        && (hlc_ms, device_id) <= (cur_hlc, cur_device.as_str())
    {
        tx.commit().await?;
        return Ok(false);
    }

    sqlx::query(
        "INSERT INTO hub_sync_lww (namespace, entity_key, hlc_ms, device_id, tombstone) \
         VALUES (?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT(namespace, entity_key) DO UPDATE SET \
             hlc_ms = excluded.hlc_ms, \
             device_id = excluded.device_id, \
             tombstone = excluded.tombstone",
    )
    .bind(namespace)
    .bind(entity_key)
    .bind(hlc_ms)
    .bind(device_id)
    .bind(i64::from(tombstone))
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(true)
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

    #[tokio::test]
    async fn outbox_cursor_and_lww_converge_deterministically() {
        let pool = pool().await;
        let initial = cursor(&pool, "u1", "https://kopuz.moe").await.unwrap();
        assert_eq!(initial.last_server_seq, 0);
        assert_eq!(initial.next_client_seq, 1);

        let s1 = enqueue_op(
            &pool,
            "u1",
            "https://kopuz.moe",
            "favorites",
            100,
            "{}",
            10,
            "fp-1",
        )
        .await
        .unwrap();
        let s2 = enqueue_op(
            &pool,
            "u1",
            "https://kopuz.moe",
            "favorites",
            105,
            "{}",
            11,
            "fp-1",
        )
        .await
        .unwrap();
        assert_eq!((s1, s2), (1, 2));
        assert_eq!(
            pending_count(&pool, "u1", "https://kopuz.moe")
                .await
                .unwrap(),
            2
        );

        let ops = pending_ops(&pool, "u1", "https://kopuz.moe", 10)
            .await
            .unwrap();
        assert_eq!(ops.len(), 2);
        assert_eq!(ops[0].client_seq, 1);
        assert_eq!(ops[0].key_fingerprint, "fp-1");

        ack_outbox(&pool, "u1", "https://kopuz.moe", 1)
            .await
            .unwrap();
        assert_eq!(
            pending_count(&pool, "u1", "https://kopuz.moe")
                .await
                .unwrap(),
            1
        );

        advance_cursor(&pool, "u1", "https://kopuz.moe", 42, 999)
            .await
            .unwrap();
        // Cursor must be monotonic and never regress.
        advance_cursor(&pool, "u1", "https://kopuz.moe", 10, 500)
            .await
            .unwrap();
        let cur = cursor(&pool, "u1", "https://kopuz.moe").await.unwrap();
        assert_eq!(cur.last_server_seq, 42);
        assert_eq!(cur.last_synced_at, 999);

        // LWW accepts newer HLC or tie-breaking higher device_id, rejects stale/equal.
        assert!(
            try_apply_lww(&pool, "favorites", "local:a", 200, "dev-a", false)
                .await
                .unwrap()
        );
        assert!(
            !try_apply_lww(&pool, "favorites", "local:a", 199, "dev-z", true)
                .await
                .unwrap()
        );
        assert!(
            !try_apply_lww(&pool, "favorites", "local:a", 200, "dev-a", true)
                .await
                .unwrap()
        );
        assert!(
            try_apply_lww(&pool, "favorites", "local:a", 200, "dev-b", true)
                .await
                .unwrap()
        );
    }
}
