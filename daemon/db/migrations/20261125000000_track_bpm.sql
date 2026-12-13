-- Beats per minute as the file or server tags state it; NULL when untagged. May be rounded, halved or doubled.
ALTER TABLE tracks ADD COLUMN bpm REAL;
