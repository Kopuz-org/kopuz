-- When kopuz last set the rating (unix seconds), so a sync that read the server earlier does not undo it.
ALTER TABLE server_track_stats ADD COLUMN rated_at INTEGER NOT NULL DEFAULT 0;
