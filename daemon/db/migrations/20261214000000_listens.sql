-- One row per counted listen, for the activity log and recap. The track's names
-- are kept as played, since a streamed track may never be stored in `tracks`, and
-- `utc_offset` is the local offset at the time, so a listen keeps the calendar
-- day it was heard on. `origin` distinguishes local plays (`local`), plays pulled
-- from a cloud provider's account history (`remote`), and plays synced across
-- devices via Kopuzer (`sync`).
CREATE TABLE listens (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    source      TEXT    NOT NULL,
    track_key   TEXT    NOT NULL,
    played_at   INTEGER NOT NULL,
    utc_offset  INTEGER NOT NULL DEFAULT 0,
    duration_ms INTEGER NOT NULL DEFAULT 0,
    title       TEXT    NOT NULL DEFAULT '',
    artist      TEXT    NOT NULL DEFAULT '',
    artist_key  TEXT,
    album       TEXT    NOT NULL DEFAULT '',
    album_id    TEXT    NOT NULL DEFAULT '',
    origin      TEXT    NOT NULL DEFAULT 'local'
);

CREATE INDEX idx_listens_source_played ON listens (source, played_at);
CREATE INDEX idx_listens_played ON listens (played_at);
CREATE UNIQUE INDEX idx_listens_dedup
    ON listens (source, track_key, played_at)
    WHERE origin != 'local';

-- Backfill any listen_events already recorded before this migration.
INSERT OR IGNORE INTO listens (
    source, track_key, played_at, utc_offset, duration_ms,
    title, artist, artist_key, album, album_id, origin
)
SELECT
    le.source,
    le.track_key,
    le.played_at,
    unixepoch('now', 'localtime') - unixepoch('now'),
    COALESCE(CAST(t.duration * 1000 AS INTEGER), 0),
    COALESCE(t.title, ''),
    COALESCE(t.artist, ''),
    NULL,
    COALESCE(t.album, ''),
    COALESCE(t.source_album_id, ''),
    'local'
FROM listen_events le
LEFT JOIN tracks t ON t.source = le.source AND t.track_key = le.track_key;
