-- Remove duplicate remote-polled listens caused by hourly anchor / index drift
-- on timestamp-less or shelf-dated cloud history endpoints.
DELETE FROM listens
 WHERE origin = 'remote'
   AND id NOT IN (
       SELECT MIN(id)
         FROM listens
        WHERE origin = 'remote'
        GROUP BY source, track_key, played_at / 86400
   );

DELETE FROM listen_events
 WHERE NOT EXISTS (
       SELECT 1 FROM listens l
        WHERE l.source = listen_events.source
          AND l.track_key = listen_events.track_key
          AND l.played_at = listen_events.played_at
   );
