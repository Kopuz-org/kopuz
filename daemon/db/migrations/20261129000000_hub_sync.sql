-- End-to-end encrypted Kopuzer hub sync state, durable op outbox, and LWW stamps.
CREATE TABLE hub_sync_state (
    user_id         TEXT NOT NULL,
    hub_url         TEXT NOT NULL,
    last_server_seq INTEGER NOT NULL DEFAULT 0,
    next_client_seq INTEGER NOT NULL DEFAULT 1,
    last_synced_at  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (user_id, hub_url)
);

CREATE TABLE hub_sync_outbox (
    client_seq   INTEGER PRIMARY KEY,
    hlc_ms       INTEGER NOT NULL,
    namespace    TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    created_at   INTEGER NOT NULL
);

CREATE TABLE hub_sync_lww (
    namespace  TEXT NOT NULL,
    entity_key TEXT NOT NULL,
    hlc_ms     INTEGER NOT NULL,
    device_id  TEXT NOT NULL,
    tombstone  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (namespace, entity_key)
);
