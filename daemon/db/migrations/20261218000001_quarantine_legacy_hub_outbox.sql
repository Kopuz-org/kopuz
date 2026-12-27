CREATE TABLE hub_sync_unattributed_ops AS
SELECT client_seq, hlc_ms, namespace, payload_json, created_at
FROM hub_sync_outbox WHERE key_fingerprint = '';

DELETE FROM hub_sync_outbox WHERE key_fingerprint = '';
