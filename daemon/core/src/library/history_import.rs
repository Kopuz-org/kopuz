//! Streaming import of lifetime listening history from official cloud exports:
//! - Google Takeout (`watch-history.json`) for YouTube Music
//! - Spotify Extended Streaming History (`Streaming_History_Audio_*.json`) and
//!   Account Data (`StreamingHistory_music_*.json`)
//! - Apple Music Privacy Export (`Apple Music Play Activity.csv`)

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use api::ApiError;
use config::{MusicService, Source};
use serde::Deserialize;
use serde::de::{DeserializeSeed, SeqAccess, Visitor};

use super::{LibraryService, db_error};

/// Minimum playback duration (30s) to count a Spotify / Apple Music export row as a real listen.
const MIN_PLAYED_MS: u64 = 30_000;
/// Fallback duration for Google Takeout rows whose video ID is not in the local catalog.
const DEFAULT_TAKEOUT_DURATION_MS: u64 = 180_000;
/// Bounded batch size when streaming large multi-year exports into SQLite.
const IMPORT_CHUNK: usize = 1_000;
/// Channel depth bounding in-flight parsed batches in memory.
const CHANNEL_BOUND: usize = 4;
/// Upper bound for a single CSV row in bytes so an unclosed quote cannot OOM.
const MAX_CSV_ROW_BYTES: usize = 1024 * 1024;
/// Upper bound for the in-memory YouTube metadata enrichment cache.
const MAX_YT_META_CACHE: usize = 20_000;
/// Upper bound when expanding an aggregated Apple Music daily `Play Count` row.
const MAX_DAILY_PLAY_COUNT: u64 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExportProvider {
    YouTubeMusic,
    Spotify,
    AppleMusic,
}

#[derive(Debug, Clone)]
struct ParsedListen {
    provider: ExportProvider,
    track_key: String,
    title: String,
    artist: String,
    artist_key: Option<String>,
    album: String,
    album_artist: String,
    album_id: String,
    duration_ms: u64,
    played_at: i64,
    utc_offset: i64,
}

impl LibraryService {
    /// Stream-parse a cloud account history export file on disk in bounded batches
    /// and import its plays into `listens` (and `listen_events`), deduplicated against
    /// existing rows.
    pub async fn import_listening_history(&self, path: String) -> Result<u64, ApiError> {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return Err(ApiError::invalid_input("history export path is empty"));
        }
        let path_buf = std::path::PathBuf::from(trimmed);
        let file = File::open(&path_buf).map_err(|err| {
            ApiError::invalid_input(format!("could not open history file: {err}"))
        })?;

        let sources = self.sources_rx.get().map(|rx| rx.borrow().clone());
        let yt_source = find_source_id(sources.as_deref(), MusicService::YtMusic, "ytmusic");
        let sp_source = find_source_id(sources.as_deref(), MusicService::Spotify, "spotify");
        let am_source = find_source_id(sources.as_deref(), MusicService::AppleMusic, "apple_music");

        let (tx, mut rx) = tokio::sync::mpsc::channel::<Vec<ParsedListen>>(CHANNEL_BOUND);
        let parser_handle = tokio::task::spawn_blocking(move || {
            stream_parse_export(&path_buf, BufReader::new(file), &tx)
        });

        let mut total_parsed = 0u64;
        let mut total_inserted = 0u64;
        let yt_src = Source::from_column(&yt_source);
        let mut yt_meta_cache: HashMap<String, Option<(u64, String, String)>> = HashMap::new();

        while let Some(chunk) = rx.recv().await {
            total_parsed = total_parsed.saturating_add(chunk.len() as u64);

            if yt_meta_cache.len() > MAX_YT_META_CACHE {
                yt_meta_cache.clear();
            }
            // Enrich any unseen YouTube Music video IDs in this batch from the local catalog.
            let missing_yt: Vec<String> = chunk
                .iter()
                .filter(|item| item.provider == ExportProvider::YouTubeMusic)
                .map(|item| item.track_key.clone())
                .filter(|key| !yt_meta_cache.contains_key(key))
                .collect::<HashSet<_>>()
                .into_iter()
                .collect();
            if !missing_yt.is_empty() {
                for key in &missing_yt {
                    yt_meta_cache.insert(key.clone(), None);
                }
                for sub in missing_yt.chunks(500) {
                    if let Ok(tracks) = self.db.tracks_by_keys(&yt_src, sub).await {
                        for track in tracks {
                            let dur = track.duration.saturating_mul(1000);
                            yt_meta_cache.insert(
                                track.id.key().into_owned(),
                                Some((dur, track.album.clone(), track.album_id.clone())),
                            );
                        }
                    }
                }
            }

            let rows: Vec<db::ListenRow> = chunk
                .into_iter()
                .map(|item| {
                    let source = match item.provider {
                        ExportProvider::YouTubeMusic => yt_source.clone(),
                        ExportProvider::Spotify => sp_source.clone(),
                        ExportProvider::AppleMusic => am_source.clone(),
                    };
                    let (duration_ms, album, album_id) = if item.provider
                        == ExportProvider::YouTubeMusic
                        && let Some(Some((dur, alb, alb_id))) = yt_meta_cache.get(&item.track_key)
                    {
                        (
                            if *dur > 0 { *dur } else { item.duration_ms },
                            if !alb.is_empty() {
                                alb.clone()
                            } else {
                                item.album
                            },
                            if !alb_id.is_empty() {
                                alb_id.clone()
                            } else {
                                item.album_id
                            },
                        )
                    } else {
                        (item.duration_ms, item.album, item.album_id)
                    };
                    db::ListenRow {
                        id: 0,
                        source,
                        track_key: item.track_key,
                        played_at: item.played_at,
                        utc_offset: item.utc_offset,
                        duration_ms,
                        title: item.title,
                        artist: item.artist,
                        artist_key: item.artist_key,
                        album,
                        album_artist: item.album_artist,
                        album_id,
                        origin: "import".to_string(),
                        source_label: String::new(),
                        undated: false,
                    }
                })
                .collect();

            let inserted = self.db.import_listens(&rows).await.map_err(db_error)?;
            total_inserted = total_inserted.saturating_add(inserted as u64);
        }

        parser_handle
            .await
            .map_err(|err| ApiError::internal(format!("history parser task failed: {err}")))??;

        if total_inserted > 0
            && let Some(session) = self.session.get()
        {
            session.invalidate(api::Table::Recents);
        }

        tracing::info!(
            total = total_parsed,
            inserted = total_inserted,
            "imported listening history export"
        );
        Ok(total_inserted)
    }
}

fn find_source_id(
    sources: Option<&server::sources::Sources>,
    service: MusicService,
    fallback: &str,
) -> String {
    sources
        .and_then(|s| s.servers.iter().find(|srv| srv.service == service))
        .map(|srv| Source::Server(srv.id.clone()).as_str().to_string())
        .unwrap_or_else(|| fallback.to_string())
}

fn stream_parse_export<R: BufRead>(
    path: &Path,
    mut reader: R,
    tx: &tokio::sync::mpsc::Sender<Vec<ParsedListen>>,
) -> Result<(), ApiError> {
    // Strip optional UTF-8 BOM and peek first non-whitespace byte without loading the whole file.
    let mut skipped_bom = false;
    let first_byte = loop {
        let buf = reader
            .fill_buf()
            .map_err(|e| ApiError::invalid_input(format!("failed reading history file: {e}")))?;
        if buf.is_empty() {
            break None;
        }
        if !skipped_bom {
            skipped_bom = true;
            if buf.starts_with(&[0xEF, 0xBB, 0xBF]) {
                reader.consume(3);
                continue;
            }
        }
        if let Some(pos) = buf.iter().position(|b| !b.is_ascii_whitespace()) {
            let b = buf[pos];
            reader.consume(pos);
            break Some(b);
        }
        let len = buf.len();
        reader.consume(len);
    };

    let Some(first) = first_byte else {
        return Ok(());
    };
    let is_csv = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("csv"))
        || (first != b'[' && first != b'{');

    if is_csv {
        stream_parse_apple_music_csv(reader, tx)
    } else {
        stream_parse_json_export(reader, tx)
    }
}

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Deserialize)]
struct TakeoutSubtitle {
    #[serde(default)]
    name: Option<String>,
}

/// Compact per-row deserialization target covering Google Takeout, Spotify Extended,
/// and Spotify Account exports without constructing a full `serde_json::Value` DOM.
#[derive(Debug, Default, Deserialize)]
struct JsonExportItem {
    // Google Takeout
    #[serde(default)]
    header: Option<String>,
    #[serde(default, rename = "titleUrl")]
    title_url: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    time: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    subtitles: Vec<TakeoutSubtitle>,

    // Spotify Extended Streaming History
    #[serde(default)]
    ts: Option<String>,
    #[serde(default)]
    ms_played: Option<i64>,
    #[serde(default)]
    master_metadata_track_name: Option<String>,
    #[serde(default)]
    master_metadata_album_artist_name: Option<String>,
    #[serde(default)]
    master_metadata_album_album_name: Option<String>,
    #[serde(default)]
    spotify_track_uri: Option<String>,

    // Spotify Standard Account Data
    #[serde(default, rename = "endTime")]
    end_time: Option<String>,
    #[serde(default, rename = "msPlayed")]
    ms_played_account: Option<i64>,
    #[serde(default, rename = "trackName")]
    track_name: Option<String>,
    #[serde(default, rename = "artistName")]
    artist_name: Option<String>,
}

impl JsonExportItem {
    fn is_recognized_shape(&self) -> bool {
        self.header.is_some()
            || self.title_url.is_some()
            || self.master_metadata_track_name.is_some()
            || self.spotify_track_uri.is_some()
            || self.track_name.is_some()
            || self.end_time.is_some()
            || self.ts.is_some()
    }

    fn into_parsed(self) -> Option<ParsedListen> {
        // 1) Google Takeout
        if self.header.is_some() || self.title_url.is_some() {
            let header = self.header.as_deref().unwrap_or_default();
            let url = self.title_url.as_deref().unwrap_or_default();
            let is_ytm =
                header.eq_ignore_ascii_case("YouTube Music") || url.contains("music.youtube.com");
            if !is_ytm {
                return None;
            }
            let video_id = extract_youtube_video_id(url)?;
            let ts = self.time.as_deref().and_then(utils::time::parse_rfc3339)?;
            let raw_title = self.title.as_deref().unwrap_or_default().trim();
            let title = strip_watched_prefix(raw_title).trim();
            if title.is_empty() || title.starts_with("https://") {
                return None;
            }
            let subtitle = self.subtitles.first();
            let raw_artist = subtitle
                .and_then(|s| s.name.as_deref())
                .unwrap_or_default()
                .trim();
            let artist = raw_artist
                .strip_suffix(" - Topic")
                .unwrap_or(raw_artist)
                .trim()
                .to_string();
            let utc_offset = ts
                .explicit_offset_secs
                .unwrap_or_else(|| utils::time::local_utc_offset_secs_at(ts.utc_secs));
            return Some(ParsedListen {
                provider: ExportProvider::YouTubeMusic,
                track_key: video_id,
                title: title.to_string(),
                artist,
                // YouTube channel IDs are external IDs, not Kopuz's local `artists.key`.
                artist_key: None,
                album: String::new(),
                album_artist: String::new(),
                album_id: String::new(),
                duration_ms: DEFAULT_TAKEOUT_DURATION_MS,
                played_at: ts.utc_secs,
                utc_offset,
            });
        }

        // 2) Spotify Extended Streaming History
        if let Some(ts_raw) = self.ts.as_deref() {
            let ts = utils::time::parse_rfc3339(ts_raw)?;
            let ms_played = u64::try_from(self.ms_played.unwrap_or(0)).unwrap_or(0);
            if ms_played < MIN_PLAYED_MS {
                return None;
            }
            let title = self
                .master_metadata_track_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())?;
            let artist = self
                .master_metadata_album_artist_name
                .as_deref()
                .unwrap_or_default()
                .trim()
                .to_string();
            let album = self
                .master_metadata_album_album_name
                .as_deref()
                .unwrap_or_default()
                .trim()
                .to_string();
            let track_key = self
                .spotify_track_uri
                .as_deref()
                .and_then(|uri| uri.strip_prefix("spotify:track:"))
                .map(str::to_string)
                .unwrap_or_else(|| synthetic_key(title, &artist));
            let utc_offset = ts
                .explicit_offset_secs
                .unwrap_or_else(|| utils::time::local_utc_offset_secs_at(ts.utc_secs));
            return Some(ParsedListen {
                provider: ExportProvider::Spotify,
                track_key,
                title: title.to_string(),
                artist: artist.clone(),
                artist_key: None,
                album,
                album_artist: artist,
                album_id: String::new(),
                duration_ms: ms_played,
                played_at: ts.utc_secs,
                utc_offset,
            });
        }

        // 3) Spotify Standard Account Data (`StreamingHistory_music_*.json`)
        if let Some(end_time) = self.end_time.as_deref() {
            let played_at = parse_spotify_end_time(end_time)?;
            let ms_played = u64::try_from(self.ms_played_account.unwrap_or(0)).unwrap_or(0);
            if ms_played < MIN_PLAYED_MS {
                return None;
            }
            let title = self
                .track_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())?;
            let artist = self
                .artist_name
                .as_deref()
                .unwrap_or_default()
                .trim()
                .to_string();
            return Some(ParsedListen {
                provider: ExportProvider::Spotify,
                track_key: synthetic_key(title, &artist),
                title: title.to_string(),
                artist,
                artist_key: None,
                album: String::new(),
                album_artist: String::new(),
                album_id: String::new(),
                duration_ms: ms_played,
                played_at,
                utc_offset: utils::time::local_utc_offset_secs_at(played_at),
            });
        }

        None
    }
}

struct StreamArraySeed<'a> {
    tx: &'a tokio::sync::mpsc::Sender<Vec<ParsedListen>>,
}

struct StreamStats {
    total_elements: usize,
    recognized: bool,
}

impl<'de> DeserializeSeed<'de> for StreamArraySeed<'_> {
    type Value = StreamStats;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct ArrayVisitor<'a> {
            tx: &'a tokio::sync::mpsc::Sender<Vec<ParsedListen>>,
        }

        impl<'de> Visitor<'de> for ArrayVisitor<'_> {
            type Value = StreamStats;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a JSON array of history entries")
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut total_elements = 0usize;
                let mut recognized = false;
                let mut batch = Vec::with_capacity(IMPORT_CHUNK);
                while let Some(item) = seq.next_element::<JsonExportItem>()? {
                    total_elements += 1;
                    if !recognized && item.is_recognized_shape() {
                        recognized = true;
                    }
                    if let Some(parsed) = item.into_parsed() {
                        batch.push(parsed);
                        if batch.len() >= IMPORT_CHUNK {
                            let send =
                                std::mem::replace(&mut batch, Vec::with_capacity(IMPORT_CHUNK));
                            if self.tx.blocking_send(send).is_err() {
                                break;
                            }
                        }
                    }
                }
                if !batch.is_empty() {
                    let _ = self.tx.blocking_send(batch);
                }
                Ok(StreamStats {
                    total_elements,
                    recognized,
                })
            }
        }

        deserializer.deserialize_seq(ArrayVisitor { tx: self.tx })
    }
}

fn stream_parse_json_export<R: Read>(
    reader: R,
    tx: &tokio::sync::mpsc::Sender<Vec<ParsedListen>>,
) -> Result<(), ApiError> {
    let mut de = serde_json::Deserializer::from_reader(reader);
    let stats = StreamArraySeed { tx }
        .deserialize(&mut de)
        .map_err(|err| ApiError::invalid_input(format!("invalid JSON history export: {err}")))?;
    if stats.total_elements > 0 && !stats.recognized {
        return Err(ApiError::invalid_input(
            "unrecognized history export format (supported: Google Takeout watch-history.json, Spotify Streaming_History_*.json, Apple Music Play Activity.csv)",
        ));
    }
    Ok(())
}

fn stream_parse_apple_music_csv<R: BufRead>(
    mut reader: R,
    tx: &tokio::sync::mpsc::Sender<Vec<ParsedListen>>,
) -> Result<(), ApiError> {
    let Some(header) = read_csv_row(&mut reader)? else {
        return Ok(());
    };
    let col = |names: &[&str]| -> Option<usize> {
        header.iter().position(|h| {
            let trimmed = h.trim();
            names.iter().any(|n| trimmed.eq_ignore_ascii_case(n))
        })
    };

    let title_col = col(&["Song Name", "Track Description", "Title"]);
    let artist_col = col(&["Artist Name", "Artist"]);
    let album_col = col(&["Album Name", "Album"]);
    // Collect ALL present timestamp columns in priority order so each row falls back individually.
    let ts_cols: Vec<usize> = [
        "Event Start Timestamp",
        "Event End Timestamp",
        "Event Received Timestamp",
        "Date Played",
    ]
    .iter()
    .filter_map(|name| col(&[name]))
    .collect();
    let played_ms_col = col(&["Play Duration Milliseconds", "Play Duration"]);
    let media_ms_col = col(&["Media Duration In Milliseconds"]);
    let utc_offset_col = col(&["UTC Offset In Seconds"]);
    let event_type_col = col(&["Event Type"]);
    let play_count_col = col(&["Play Count"]);

    let Some(title_idx) = title_col else {
        return Err(ApiError::invalid_input(
            "CSV does not match Apple Music Play Activity export headers",
        ));
    };
    if ts_cols.is_empty() {
        return Err(ApiError::invalid_input(
            "CSV does not match Apple Music Play Activity export headers",
        ));
    }

    let mut batch = Vec::with_capacity(IMPORT_CHUNK);
    while let Some(fields) = read_csv_row(&mut reader)? {
        if let Some(ev_idx) = event_type_col {
            let ev = fields
                .get(ev_idx)
                .map(String::as_str)
                .unwrap_or_default()
                .trim();
            if !ev.is_empty()
                && !ev.eq_ignore_ascii_case("PLAY_END")
                && !ev.eq_ignore_ascii_case("PLAY_START")
            {
                continue;
            }
        }
        let title_raw = fields
            .get(title_idx)
            .map(String::as_str)
            .unwrap_or_default()
            .trim();
        if title_raw.is_empty() {
            continue;
        }
        let csv_utc_offset = utc_offset_col
            .and_then(|i| fields.get(i))
            .and_then(|s| s.trim().parse::<i64>().ok())
            .filter(|&off| (-64_800..=64_800).contains(&off));
        let Some((played_at, utc_offset)) = ts_cols.iter().find_map(|&idx| {
            let raw = fields.get(idx)?.trim();
            if raw.is_empty() {
                return None;
            }
            if let Some(ts) = utils::time::parse_rfc3339(raw) {
                let off = ts
                    .explicit_offset_secs
                    .or(csv_utc_offset)
                    .unwrap_or_else(|| utils::time::local_utc_offset_secs_at(ts.utc_secs));
                return Some((ts.utc_secs, off));
            }
            let day_ts = parse_yyyymmdd(raw)?;
            let off =
                csv_utc_offset.unwrap_or_else(|| utils::time::local_utc_offset_secs_at(day_ts));
            Some((day_ts, off))
        }) else {
            continue;
        };

        let media_ms = media_ms_col
            .and_then(|i| fields.get(i))
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);

        let play_count = play_count_col
            .and_then(|i| fields.get(i))
            .and_then(|s| s.trim().parse::<u64>().ok())
            .filter(|&n| n > 0)
            .unwrap_or(1)
            .min(MAX_DAILY_PLAY_COUNT);

        // When `Play Duration Milliseconds` is present in the header, skip any row
        // with `played_ms < 30_000` (including `0` / empty skips) and prefer `played_ms`
        // over `media_ms` for listened duration.
        let total_duration_ms = if let Some(play_idx) = played_ms_col {
            let played_ms = fields
                .get(play_idx)
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(0);
            if played_ms < MIN_PLAYED_MS {
                continue;
            }
            played_ms
        } else if media_ms > 0 {
            media_ms.saturating_mul(play_count)
        } else {
            DEFAULT_TAKEOUT_DURATION_MS.saturating_mul(play_count)
        };
        let per_play_duration_ms = (total_duration_ms / play_count).max(1);

        // `Track Description` in daily CSVs is often `"Artist - Title"`.
        let (title, artist) = if let Some(artist_idx) = artist_col {
            (
                title_raw.to_string(),
                fields
                    .get(artist_idx)
                    .map(String::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
            )
        } else if let Some((a, t)) = title_raw.split_once(" - ") {
            (t.trim().to_string(), a.trim().to_string())
        } else {
            (title_raw.to_string(), String::new())
        };
        let album = album_col
            .and_then(|i| fields.get(i))
            .map(String::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let track_key = synthetic_key(&title, &artist);

        for n in 0..play_count {
            batch.push(ParsedListen {
                provider: ExportProvider::AppleMusic,
                track_key: track_key.clone(),
                title: title.clone(),
                artist: artist.clone(),
                artist_key: None,
                album: album.clone(),
                album_artist: String::new(),
                album_id: String::new(),
                duration_ms: per_play_duration_ms,
                // Space aggregated daily plays by 1s so each keeps a distinct dedup timestamp.
                played_at: played_at.saturating_add(n as i64),
                utc_offset,
            });
            if batch.len() >= IMPORT_CHUNK {
                let send = std::mem::replace(&mut batch, Vec::with_capacity(IMPORT_CHUNK));
                if tx.blocking_send(send).is_err() {
                    return Ok(());
                }
            }
        }
    }
    if !batch.is_empty() {
        let _ = tx.blocking_send(batch);
    }
    Ok(())
}

/// Read one RFC-4180 CSV row from a buffered byte stream, tolerating non-UTF-8
/// bytes, bare `\r` line endings, quoted commas, and embedded newlines while
/// bounding memory per row so malformed unclosed quotes cannot OOM.
fn read_csv_row<R: BufRead>(reader: &mut R) -> Result<Option<Vec<String>>, ApiError> {
    let mut row = Vec::new();
    let mut field = Vec::new();
    let mut in_quotes = false;
    let mut saw_any = false;
    let mut row_bytes = 0usize;

    loop {
        let buf = reader
            .fill_buf()
            .map_err(|e| ApiError::invalid_input(format!("failed reading CSV row: {e}")))?;
        if buf.is_empty() {
            if !saw_any {
                return Ok(None);
            }
            row.push(String::from_utf8_lossy(&field).into_owned());
            return Ok(Some(row));
        }
        saw_any = true;

        let mut i = 0usize;
        while i < buf.len() {
            let b = buf[i];
            i += 1;
            row_bytes += 1;
            if row_bytes > MAX_CSV_ROW_BYTES {
                reader.consume(i);
                return Err(ApiError::invalid_input(
                    "CSV row exceeds maximum allowed size (possible unclosed quote)",
                ));
            }
            if in_quotes {
                if b == b'"' {
                    if i < buf.len() {
                        if buf[i] == b'"' {
                            i += 1;
                            field.push(b'"');
                        } else {
                            in_quotes = false;
                        }
                    } else {
                        // Quote at buffer boundary: consume up to here and peek next byte.
                        reader.consume(i);
                        let next = reader.fill_buf().map_err(|e| {
                            ApiError::invalid_input(format!("failed reading CSV row: {e}"))
                        })?;
                        if next.first() == Some(&b'"') {
                            reader.consume(1);
                            field.push(b'"');
                        } else {
                            in_quotes = false;
                        }
                        i = 0;
                        break;
                    }
                } else {
                    field.push(b);
                }
            } else {
                match b {
                    b'"' if field.is_empty() => in_quotes = true,
                    b',' => {
                        row.push(String::from_utf8_lossy(&field).into_owned());
                        field.clear();
                    }
                    b'\r' => {
                        reader.consume(i);
                        let next = reader.fill_buf().map_err(|e| {
                            ApiError::invalid_input(format!("failed reading CSV row: {e}"))
                        })?;
                        if next.first() == Some(&b'\n') {
                            reader.consume(1);
                        }
                        row.push(String::from_utf8_lossy(&field).into_owned());
                        return Ok(Some(row));
                    }
                    b'\n' => {
                        reader.consume(i);
                        row.push(String::from_utf8_lossy(&field).into_owned());
                        return Ok(Some(row));
                    }
                    _ => field.push(b),
                }
            }
        }
        if i > 0 {
            reader.consume(i);
        }
    }
}

fn synthetic_key(title: &str, artist: &str) -> String {
    format!(
        "import:{}:{}",
        title.trim().to_lowercase(),
        artist.trim().to_lowercase()
    )
}

fn strip_watched_prefix(title: &str) -> &str {
    let mut s = title;
    for prefix in [
        "Watched ",
        "Listened to ",
        "İzlediğiniz video: ",
        "Regardé ",
        "Angesehen: ",
        "Visto: ",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
            break;
        }
    }
    for suffix in [
        " adlı videoyu izlediniz",
        " videosunu izlediniz",
        " adlı şarkıyı dinlediniz",
    ] {
        if let Some(rest) = s.strip_suffix(suffix) {
            s = rest;
            break;
        }
    }
    s
}

fn extract_youtube_video_id(url: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    let query = query.split('#').next().unwrap_or(query);
    for pair in query.split('&') {
        if let Some(v) = pair.strip_prefix("v=")
            && !v.is_empty()
        {
            return Some(v.to_string());
        }
    }
    None
}

/// Parse Spotify Account Data `"YYYY-MM-DD HH:MM[:SS]"` timestamps (UTC).
fn parse_spotify_end_time(s: &str) -> Option<i64> {
    let (date, time) = s.trim().split_once(' ')?;
    let mut dp = date.split('-');
    let year: i64 = dp.next()?.parse().ok()?;
    let month: i64 = dp.next()?.parse().ok()?;
    let day: i64 = dp.next()?.parse().ok()?;
    if dp.next().is_some() {
        return None;
    }
    let mut tp = time.split(':');
    let hour: i64 = tp.next()?.parse().ok()?;
    let min: i64 = tp.next()?.parse().ok()?;
    let sec: i64 = match tp.next() {
        Some(sec_s) => sec_s.parse().ok()?,
        None => 0,
    };
    if tp.next().is_some() {
        return None;
    }
    utils::time::ymd_hms_to_unix(year, month, day, hour, min, sec)
}

/// Parse Apple Music daily CSV `"YYYYMMDD"` dates.
fn parse_yyyymmdd(s: &str) -> Option<i64> {
    if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: i64 = s[0..4].parse().ok()?;
    let month: i64 = s[4..6].parse().ok()?;
    let day: i64 = s[6..8].parse().ok()?;
    utils::time::ymd_hms_to_unix(year, month, day, 12, 0, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_all(path: &str, bytes: &[u8]) -> Result<Vec<ParsedListen>, ApiError> {
        let (tx, mut rx) = tokio::sync::mpsc::channel(16);
        let reader = BufReader::new(std::io::Cursor::new(bytes));
        stream_parse_export(Path::new(path), reader, &tx)?;
        drop(tx);
        let mut out = Vec::new();
        while let Ok(chunk) = rx.try_recv() {
            out.extend(chunk);
        }
        Ok(out)
    }

    #[test]
    fn parses_google_takeout_ytm_only_and_preserves_signed_offsets() {
        let json = r#"[
            {
                "header": "YouTube Music",
                "title": "Watched Euphoria",
                "titleUrl": "https://www.youtube.com/watch?v=abc123XYZ",
                "subtitles": [{"name": "Laur - Topic", "url": "https://www.youtube.com/channel/UC12345"}],
                "time": "2024-11-12T21:34:56.789+03:00"
            },
            {
                "header": "YouTube",
                "title": "Watched Random Gaming Video",
                "titleUrl": "https://www.youtube.com/watch?v=ignored999",
                "subtitles": [{"name": "Gamer"}],
                "time": "2024-11-12T19:00:00.000Z"
            }
        ]"#;
        let parsed = parse_all("watch-history.json", json.as_bytes()).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].provider, ExportProvider::YouTubeMusic);
        assert_eq!(parsed[0].track_key, "abc123XYZ");
        assert_eq!(parsed[0].title, "Euphoria");
        assert_eq!(parsed[0].artist, "Laur");
        assert_eq!(parsed[0].artist_key, None);
        assert_eq!(parsed[0].played_at, 1_731_436_496);
        assert_eq!(parsed[0].utc_offset, 3 * 3600);
    }

    #[test]
    fn parses_spotify_extended_and_account_exports() {
        let json = r#"[
            {
                "ts": "2023-05-14T15:15:30-05:00",
                "ms_played": 215400,
                "master_metadata_track_name": "Euphoria",
                "master_metadata_album_artist_name": "Laur",
                "master_metadata_album_album_name": "CELESTIAL",
                "spotify_track_uri": "spotify:track:4cOdK2wGLETKBW3PvgPWqT"
            },
            {
                "ts": "2023-05-14T20:16:00Z",
                "ms_played": 5000,
                "master_metadata_track_name": "Skipped Track",
                "master_metadata_album_artist_name": "Someone",
                "spotify_track_uri": "spotify:track:skip"
            },
            {
                "endTime": "2023-05-15 10:30",
                "artistName": "DJ Myosuke",
                "trackName": "Break Through Myself",
                "msPlayed": 180000
            }
        ]"#;
        let parsed = parse_all("Streaming_History_Audio_2023.json", json.as_bytes()).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].track_key, "4cOdK2wGLETKBW3PvgPWqT");
        assert_eq!(parsed[0].album, "CELESTIAL");
        assert_eq!(parsed[0].album_artist, "Laur");
        assert_eq!(parsed[0].utc_offset, -5 * 3600);
        assert_eq!(
            parsed[0].played_at,
            utils::time::parse_rfc3339_utc("2023-05-14T20:15:30Z").unwrap()
        );
        assert_eq!(parsed[1].title, "Break Through Myself");
        assert_eq!(parsed[1].artist, "DJ Myosuke");
    }

    #[test]
    fn apple_music_csv_skips_zero_ms_prefers_played_ms_and_falls_back_per_row() {
        let csv = "Song Name,Artist Name,Album Name,Event Start Timestamp,Event End Timestamp,Event Received Timestamp,Date Played,Play Duration Milliseconds,Media Duration In Milliseconds\n\
\"Euphoria\",Laur,\"CELESTIAL\",2025-01-10T12:00:00.000Z,,,,95000,252000\n\
\"Zero Skip\",Laur,\"CELESTIAL\",2025-01-10T12:03:00.000Z,,,,0,252000\n\
\"Blank Play Dur\",Laur,\"CELESTIAL\",2025-01-10T12:04:00.000Z,,,,,252000\n\
\"Too Short\",Laur,\"CELESTIAL\",2025-01-10T12:05:00.000Z,,,,4000,252000\n\
\"End Fallback\",Laur,\"CELESTIAL\",,2025-01-10T15:30:00+03:00,,,120000,252000\n\
\"Date Fallback\",Laur,\"CELESTIAL\",,,,20250111,180000,252000\n";
        let parsed = parse_all("Apple Music Play Activity.csv", csv.as_bytes()).unwrap();
        assert_eq!(parsed.len(), 3);

        assert_eq!(parsed[0].title, "Euphoria");
        assert_eq!(
            parsed[0].duration_ms, 95_000,
            "prefers played_ms over media_ms"
        );

        assert_eq!(parsed[1].title, "End Fallback");
        assert_eq!(parsed[1].utc_offset, 3 * 3600);
        assert_eq!(
            parsed[1].played_at,
            utils::time::parse_rfc3339_utc("2025-01-10T12:30:00Z").unwrap()
        );

        assert_eq!(parsed[2].title, "Date Fallback");
        assert_eq!(parsed[2].duration_ms, 180_000);
    }
}
