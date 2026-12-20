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
        "INSERT INTO hub_sync_outbox (client_seq, hlc_ms, namespace, payload_json, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )
    .bind(next)
    .bind(hlc_ms)
    .bind(namespace)
    .bind(payload_json)
    .bind(created_at)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(next as u64)
}

pub async fn pending_ops(pool: &SqlitePool, limit: u32) -> Result<Vec<HubOutboxOp>, DbError> {
    let rows: Vec<(i64, i64, String, String)> = sqlx::query_as(
        "SELECT client_seq, hlc_ms, namespace, payload_json \
         FROM hub_sync_outbox ORDER BY client_seq ASC LIMIT ?1",
    )
    .bind(i64::from(limit.max(1)))
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(client_seq, hlc_ms, namespace, payload_json)| HubOutboxOp {
                client_seq: client_seq.max(0) as u64,
                hlc_ms,
                namespace,
                payload_json,
            },
        )
        .collect())
}

pub async fn pending_count(pool: &SqlitePool) -> Result<u64, DbError> {
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM hub_sync_outbox")
        .fetch_one(pool)
        .await?;
    Ok(count.max(0) as u64)
}

pub async fn ack_outbox(pool: &SqlitePool, max_client_seq: u64) -> Result<(), DbError> {
    sqlx::query("DELETE FROM hub_sync_outbox WHERE client_seq <= ?1")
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

/// Every stored entity of one register namespace, as `(entity_key, state_json)`.
pub async fn crdt_load(
    pool: &SqlitePool,
    namespace: &str,
) -> Result<Vec<(String, String)>, DbError> {
    Ok(sqlx::query_as(
        "SELECT entity_key, state_json FROM hub_sync_crdt WHERE namespace = ?1 ORDER BY entity_key",
    )
    .bind(namespace)
    .fetch_all(pool)
    .await?)
}

/// Upserts the given entities of one register namespace in one transaction.
pub async fn crdt_store(
    pool: &SqlitePool,
    namespace: &str,
    entities: &[(String, String)],
) -> Result<(), DbError> {
    let mut tx = super::begin_immediate(pool).await?;
    for (entity_key, state_json) in entities {
        sqlx::query(
            "INSERT INTO hub_sync_crdt (namespace, entity_key, state_json) VALUES (?1, ?2, ?3) \
             ON CONFLICT(namespace, entity_key) DO UPDATE SET state_json = excluded.state_json",
        )
        .bind(namespace)
        .bind(entity_key)
        .bind(state_json)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Replaces one folder's membership with `playlist_refs`, in that order,
/// taking each playlist out of any other folder first.
pub async fn set_folder_playlists(
    pool: &SqlitePool,
    folder_id: &str,
    playlist_refs: &[String],
) -> Result<(), DbError> {
    let mut tx = super::begin_immediate(pool).await?;
    sqlx::query("DELETE FROM folder_playlists WHERE folder_id = ?1")
        .bind(folder_id)
        .execute(&mut *tx)
        .await?;
    for (position, playlist_ref) in playlist_refs.iter().enumerate() {
        sqlx::query("DELETE FROM folder_playlists WHERE playlist_ref = ?1")
            .bind(playlist_ref)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO folder_playlists (folder_id, playlist_ref, position) VALUES (?1, ?2, ?3)",
        )
        .bind(folder_id)
        .bind(playlist_ref)
        .bind(position as i64)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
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

    #[tokio::test]
    async fn outbox_cursor_and_lww_converge_deterministically() {
        let pool = pool().await;
        let initial = cursor(&pool, "u1", "https://kopuz.moe").await.unwrap();
        assert_eq!(initial.last_server_seq, 0);
        assert_eq!(initial.next_client_seq, 1);

        let s1 = enqueue_op(&pool, "u1", "https://kopuz.moe", "favorites", 100, "{}", 10)
            .await
            .unwrap();
        let s2 = enqueue_op(&pool, "u1", "https://kopuz.moe", "favorites", 105, "{}", 11)
            .await
            .unwrap();
        assert_eq!((s1, s2), (1, 2));
        assert_eq!(pending_count(&pool).await.unwrap(), 2);

        let ops = pending_ops(&pool, 10).await.unwrap();
        assert_eq!(ops.len(), 2);
        assert_eq!(ops[0].client_seq, 1);

        ack_outbox(&pool, 1).await.unwrap();
        assert_eq!(pending_count(&pool).await.unwrap(), 1);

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
