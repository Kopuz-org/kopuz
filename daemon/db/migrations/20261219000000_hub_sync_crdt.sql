-- Register state for the hub's playlists and playlist_folders op namespaces,
-- one JSON row per playlist, folder or playlist membership.
CREATE TABLE hub_sync_crdt (
    namespace  TEXT NOT NULL,
    entity_key TEXT NOT NULL,
    state_json TEXT NOT NULL,
    PRIMARY KEY (namespace, entity_key)
);
