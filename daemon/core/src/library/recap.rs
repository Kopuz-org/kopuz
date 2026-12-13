//! The listening recap and unified listening log, with artwork and best-effort
//! cloud-account history ingestion (Spotify, YouTube Music, Apple Music, Jellyfin, Subsonic).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use api::{
    ApiError, ArtworkRef, ListenLogEntry, ListeningRecap, RecapEntry, RecapPeriod, RecapUnit,
};
use config::Source;

use super::{LibraryService, db_error};

const TOP: u32 = 10;
const DAY: i64 = 86_400;
const REMOTE_LISTEN_TTL: Duration = Duration::from_secs(300);
const REMOTE_LISTEN_TIMEOUT: Duration = Duration::from_secs(120);
const REMOTE_LISTEN_INLINE_WAIT: Duration = Duration::from_secs(3);

/// The window `period` reads, ending at `now` (Unix seconds) inclusive.
fn window(period: RecapPeriod, now: i64) -> db::RecapWindow {
    let days = match period {
        RecapPeriod::Day => Some(1),
        RecapPeriod::Week => Some(7),
        RecapPeriod::Month => Some(30),
        RecapPeriod::Year => Some(365),
        RecapPeriod::AllTime => None,
    };
    db::RecapWindow {
        since: days.map(|days| now - days * DAY),
        until: now + 1,
        bucket: match period.peak_unit() {
            RecapUnit::Hour => db::RecapBucket::Hour,
            RecapUnit::Day => db::RecapBucket::Day,
            RecapUnit::Month => db::RecapBucket::Month,
        },
    }
}

fn local_utc_offset_secs() -> i64 {
    0
}

impl LibraryService {
    /// Pull recent account listening history from cloud providers (throttled per
    /// source) and ingest any dated server play_history rows into `listens`.
    pub(super) async fn refresh_remote_listens(&self, all_sources: bool) {
        let Some(sources) = self.sources_rx.get().map(|rx| rx.borrow().clone()) else {
            return;
        };
        let mut targets: Vec<Source> = Vec::new();
        if all_sources {
            for saved in &sources.servers {
                targets.push(Source::Server(saved.id.clone()));
            }
        } else {
            let active = self.query_source();
            if matches!(active, Source::Server(_)) {
                targets.push(active);
            }
        }
        if targets.is_empty() {
            return;
        }

        let now = Instant::now();
        let due: Vec<Source> = {
            let Ok(mut sweeps) = self.remote_listen_sweeps.lock() else {
                return;
            };
            let mut due = Vec::new();
            for src in targets {
                let key = src.as_str().to_string();
                let stale = sweeps
                    .get(&key)
                    .is_none_or(|last| now.duration_since(*last) >= REMOTE_LISTEN_TTL);
                if stale {
                    sweeps.insert(key, now);
                    due.push(src);
                }
            }
            due
        };
        if due.is_empty() {
            return;
        }

        let utc_offset = local_utc_offset_secs();
        let session = self.session.get().cloned();
        let mut handles = Vec::with_capacity(due.len());
        for src in due {
            let db = self.db.clone();
            let sources = sources.clone();
            let session = session.clone();
            handles.push(tokio::spawn(async move {
                let media = server::source::resolve(db.clone(), &sources, &src);
                let mut rows: Vec<db::ListenRow> = Vec::new();

                // 1) Direct cloud provider account history (Spotify, YTM, Apple Music).
                match tokio::time::timeout(REMOTE_LISTEN_TIMEOUT, media.remote_listens()).await {
                    Ok(Ok(remote)) => {
                        for item in remote {
                            rows.push(db::ListenRow {
                                id: 0,
                                source: src.as_str().to_string(),
                                track_key: item.track_key,
                                played_at: item.played_at,
                                utc_offset,
                                duration_ms: item.duration_ms,
                                title: item.title,
                                artist: item.artist,
                                artist_key: item.artist_key,
                                album: item.album,
                                album_id: item.album_id,
                                origin: if item.approximate_time {
                                    "remote_approx".to_string()
                                } else {
                                    "remote".to_string()
                                },
                            });
                        }
                    }
                    Ok(Err(err)) => {
                        tracing::debug!(source = src.as_str(), %err, "remote_listens failed");
                    }
                    Err(_) => {
                        tracing::debug!(source = src.as_str(), "remote_listens timed out");
                    }
                }

                // 2) Dated server play_history rows (Jellyfin, Subsonic, etc.) already synced to DB.
                if let Ok(history) = db.play_history(&src).await {
                    let dated: Vec<_> = history
                        .into_iter()
                        .filter_map(|rec| rec.last_played_at.map(|ts| (rec.track_key, ts)))
                        .take(500)
                        .collect();
                    if !dated.is_empty() {
                        let keys: Vec<String> = dated.iter().map(|(k, _)| k.clone()).collect();
                        if let Ok(tracks) = db.tracks_by_keys(&src, &keys).await {
                            let by_key: HashMap<String, reader::Track> = tracks
                                .into_iter()
                                .map(|t| (t.id.key().into_owned(), t))
                                .collect();
                            for (key, played_at) in dated {
                                if let Some(track) = by_key.get(&key) {
                                    rows.push(db::ListenRow {
                                        id: 0,
                                        source: src.as_str().to_string(),
                                        track_key: key,
                                        played_at,
                                        utc_offset,
                                        duration_ms: track.duration.saturating_mul(1000),
                                        title: track.title.clone(),
                                        artist: track.artist.clone(),
                                        artist_key: None,
                                        album: track.album.clone(),
                                        album_id: track.album_id.clone(),
                                        origin: "remote".to_string(),
                                    });
                                }
                            }
                        }
                    }
                }

                if !rows.is_empty() {
                    match db.import_listens(&rows).await {
                        Ok(inserted) if inserted > 0 => {
                            if let Some(session) = &session {
                                session.invalidate(api::Table::Recents);
                            }
                        }
                        Ok(_) => {}
                        Err(err) => {
                            tracing::debug!(source = src.as_str(), %err, "import_listens failed");
                        }
                    }
                }
            }));
        }
        // Wait briefly for fast providers so the first render already includes fresh
        // listens, while letting deep multi-year backfills finish in the background
        // and invalidate `Table::Recents` once imported.
        let join_all = async move {
            for handle in handles {
                let _ = handle.await;
            }
        };
        let _ = tokio::time::timeout(REMOTE_LISTEN_INLINE_WAIT, join_all).await;
    }

    async fn source_labels(&self) -> HashMap<String, String> {
        let mut labels = HashMap::new();
        labels.insert(Source::default().as_str().to_string(), "Local".to_string());
        if let Some(sources) = self.sources_rx.get().map(|rx| rx.borrow().clone()) {
            for saved in &sources.servers {
                let key = Source::Server(saved.id.clone()).as_str().to_string();
                let label = if !saved.name.trim().is_empty() {
                    saved.name.clone()
                } else {
                    format!("{:?}", saved.service)
                };
                labels.insert(key, label);
            }
        }
        labels
    }

    pub async fn listening_recap(
        &self,
        period: RecapPeriod,
        all_sources: bool,
    ) -> Result<ListeningRecap, ApiError> {
        self.refresh_remote_listens(all_sources).await;

        let active_source = self.query_source();
        let scope = (!all_sources).then_some(&active_source);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs() as i64);
        let recap = self
            .db
            .listening_recap(scope, window(period, now), TOP)
            .await
            .map_err(db_error)?;

        let keys: Vec<String> = recap
            .top_tracks
            .iter()
            .filter_map(|entry| entry.key.clone())
            .collect();
        let track_art: HashMap<String, ArtworkRef> = match keys.is_empty() {
            true => HashMap::new(),
            false => self
                .db
                .tracks_by_keys(&active_source, &keys)
                .await
                .map_err(db_error)?
                .iter()
                .filter_map(|track| {
                    let artwork = crate::artwork::track_ref(track)?;
                    Some((track.id.key().into_owned(), artwork))
                })
                .collect(),
        };
        let top_tracks = recap
            .top_tracks
            .into_iter()
            .map(|entry| {
                let artwork = entry
                    .key
                    .as_ref()
                    .and_then(|key| track_art.get(key))
                    .cloned();
                wire_entry(entry, artwork)
            })
            .collect();

        let mut top_albums = Vec::with_capacity(recap.top_albums.len());
        for entry in recap.top_albums {
            let artwork = match &entry.key {
                Some(id) => self
                    .db
                    .album(&active_source, id)
                    .await
                    .map_err(db_error)?
                    .as_ref()
                    .and_then(crate::artwork::album_ref),
                None => None,
            };
            top_albums.push(wire_entry(entry, artwork));
        }

        let mut top_artists = Vec::with_capacity(recap.top_artists.len());
        for entry in recap.top_artists {
            let artwork = match &entry.key {
                Some(key) => self.artist_artwork(key).await?,
                None => None,
            };
            top_artists.push(wire_entry(entry, artwork));
        }

        let labels = self.source_labels().await;
        let by_source = recap
            .by_source
            .into_iter()
            .map(|s| {
                let source_name = labels
                    .get(&s.source)
                    .cloned()
                    .unwrap_or_else(|| s.source.clone());
                api::RecapSourceShare {
                    source: s.source,
                    source_name,
                    plays: s.plays,
                    listened_ms: s.listened_ms,
                }
            })
            .collect();
        let timeline = recap
            .timeline
            .into_iter()
            .map(|p| api::RecapPoint {
                label: p.label,
                plays: p.plays,
                listened_ms: p.listened_ms,
            })
            .collect();

        Ok(ListeningRecap {
            period,
            listened_ms: recap.listened_ms,
            plays: recap.plays,
            tracks: recap.tracks,
            artists: recap.artists,
            albums: recap.albums,
            top_tracks,
            top_artists,
            top_albums,
            peak: recap.peak.map(|peak| api::RecapPeak {
                unit: period.peak_unit(),
                year: u16::try_from(peak.year).unwrap_or_default(),
                month: peak.month,
                day: peak.day,
                hour: peak.hour,
                plays: peak.plays,
            }),
            longest_streak_days: recap.longest_streak_days,
            active_days: recap.active_days,
            by_hour: recap.by_hour,
            by_weekday: recap.by_weekday,
            timeline,
            by_source,
        })
    }

    pub async fn listening_log(
        &self,
        all_sources: bool,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<ListenLogEntry>, ApiError> {
        if offset == 0 {
            self.refresh_remote_listens(all_sources).await;
        }
        let active_source = self.query_source();
        let scope = (!all_sources).then_some(&active_source);
        let rows = self
            .db
            .recent_listens(scope, limit.clamp(1, 200), offset)
            .await
            .map_err(db_error)?;
        let labels = self.source_labels().await;

        let active_keys: Vec<String> = rows
            .iter()
            .filter(|r| r.source == active_source.as_str())
            .map(|r| r.track_key.clone())
            .collect();
        let track_art: HashMap<String, ArtworkRef> = if active_keys.is_empty() {
            HashMap::new()
        } else {
            self.db
                .tracks_by_keys(&active_source, &active_keys)
                .await
                .map_err(db_error)?
                .iter()
                .filter_map(|track| {
                    let artwork = crate::artwork::track_ref(track)?;
                    Some((track.id.key().into_owned(), artwork))
                })
                .collect()
        };

        Ok(rows
            .into_iter()
            .map(|row| {
                let source_name = labels
                    .get(&row.source)
                    .cloned()
                    .unwrap_or_else(|| row.source.clone());
                let artwork = (row.source == active_source.as_str())
                    .then(|| track_art.get(&row.track_key).cloned())
                    .flatten();
                ListenLogEntry {
                    id: row.id,
                    source: row.source,
                    source_name,
                    track_key: row.track_key,
                    title: row.title,
                    artist: row.artist,
                    album: row.album,
                    album_id: row.album_id,
                    duration_ms: row.duration_ms,
                    played_at: row.played_at,
                    origin: row.origin,
                    artwork,
                }
            })
            .collect())
    }
}

fn wire_entry(entry: db::RecapEntry, artwork: Option<ArtworkRef>) -> RecapEntry {
    RecapEntry {
        key: entry.key,
        title: entry.title,
        subtitle: entry.subtitle,
        plays: entry.plays,
        listened_ms: entry.listened_ms,
        artwork,
    }
}
