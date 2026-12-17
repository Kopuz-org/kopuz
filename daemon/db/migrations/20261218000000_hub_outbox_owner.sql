CREATE TABLE hub_sync_outbox_new (
    client_seq      INTEGER NOT NULL,
    hlc_ms          INTEGER NOT NULL,
    namespace       TEXT NOT NULL,
    payload_json    TEXT NOT NULL,
    created_at      INTEGER NOT NULL,
    user_id         TEXT NOT NULL,
    hub_url         TEXT NOT NULL,
    key_fingerprint TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (user_id, hub_url, client_seq)
);

INSERT INTO hub_sync_outbox_new
    (client_seq, hlc_ms, namespace, payload_json, created_at, user_id, hub_url, key_fingerprint)
SELECT
    client_seq,
    hlc_ms,
    namespace,
    payload_json,
    created_at,
    COALESCE((SELECT user_id FROM hub_sync_state ORDER BY rowid LIMIT 1), ''),
    COALESCE((SELECT hub_url FROM hub_sync_state ORDER BY rowid LIMIT 1), ''),
    ''
FROM hub_sync_outbox;

DROP TABLE hub_sync_outbox;
ALTER TABLE hub_sync_outbox_new RENAME TO hub_sync_outbox;
