-- kopuz's own play count when `play_count` was read from the server, so plays since then add to it.
ALTER TABLE server_track_stats ADD COLUMN local_base INTEGER NOT NULL DEFAULT 0;
