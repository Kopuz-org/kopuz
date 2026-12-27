-- A remote play-count backfill has one timestamp for many plays; keep them in one row
-- with `plays` instead of repeating the row so listening time is not multiplied by count.
ALTER TABLE listen_events ADD COLUMN plays INTEGER NOT NULL DEFAULT 1;

CREATE TEMP TABLE collapsed_listen_events AS
SELECT MIN(id) AS id, source, track_key, played_at, SUM(plays) AS plays
FROM listen_events
GROUP BY source, track_key, played_at;

DELETE FROM listen_events;

INSERT INTO listen_events (id, source, track_key, played_at, plays)
SELECT id, source, track_key, played_at, plays FROM collapsed_listen_events;

DROP TABLE collapsed_listen_events;
