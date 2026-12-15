-- Extend `listens` with album artist, fallback source label for synced rows,
-- undated flag for timestamp-less cloud history, and lookup/dedup indexes.
ALTER TABLE listens ADD COLUMN album_artist TEXT NOT NULL DEFAULT '';
ALTER TABLE listens ADD COLUMN source_label TEXT NOT NULL DEFAULT '';
ALTER TABLE listens ADD COLUMN undated INTEGER NOT NULL DEFAULT 0;

CREATE INDEX IF NOT EXISTS idx_listens_artist_lookup
    ON listens (lower(artist), source, played_at DESC)
    WHERE artist_key IS NOT NULL AND artist_key != '';

CREATE INDEX IF NOT EXISTS idx_listens_track_dedup
    ON listens (source, track_key, played_at);

-- Normalize any legacy approximate-time rows into undated listens and drop duplicates.
UPDATE listens
   SET origin = 'remote',
       undated = 1
 WHERE origin = 'remote_approx';

DELETE FROM listens
 WHERE undated = 1
   AND id NOT IN (
       SELECT MIN(id)
         FROM listens
        WHERE undated = 1
        GROUP BY source, track_key
   );
