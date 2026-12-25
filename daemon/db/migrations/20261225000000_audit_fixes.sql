-- Scope offline downloads and cache entries by source, preserve BPM in saved queues,
-- persist local file stamps for incremental rescans, and drop the unused artist_cover_albums view.

CREATE TABLE offline_cache_new (
    source TEXT NOT NULL,
    track_key TEXT NOT NULL,
    path TEXT NOT NULL,
    size INTEGER NOT NULL,
    content_type TEXT NOT NULL,
    cached_at INTEGER NOT NULL,
    last_played_at INTEGER NOT NULL,
    PRIMARY KEY (source, track_key)
);

INSERT OR REPLACE INTO offline_cache_new
    (source, track_key, path, size, content_type, cached_at, last_played_at)
SELECT source, track_key, path, size, content_type, cached_at, last_played_at
  FROM offline_cache;

DROP TABLE offline_cache;
ALTER TABLE offline_cache_new RENAME TO offline_cache;
CREATE INDEX offline_cache_last_played ON offline_cache (last_played_at);

CREATE TABLE offline_tracks_new (
    source TEXT NOT NULL DEFAULT '',
    item_id TEXT NOT NULL,
    path TEXT NOT NULL,
    PRIMARY KEY (source, item_id)
);

-- Keep legacy unscoped rows under source = '' so migration runs in O(N) without
-- scanning tracks and never assigns deletion authority over a legacy file to a
-- different source that happens to share the item_id.
INSERT OR REPLACE INTO offline_tracks_new (source, item_id, path)
SELECT '', o.item_id, o.path
  FROM offline_tracks o;

DROP TABLE offline_tracks;
ALTER TABLE offline_tracks_new RENAME TO offline_tracks;

ALTER TABLE queue_tracks ADD COLUMN bpm REAL;
ALTER TABLE tracks ADD COLUMN file_mtime INTEGER;
ALTER TABLE tracks ADD COLUMN file_size INTEGER;

DROP VIEW IF EXISTS artist_cover_albums;
