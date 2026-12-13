//! Import full lifetime listening history from official cloud account exports:
//! - Google Takeout (`watch-history.json`) for YouTube Music
//! - Spotify Extended Streaming History (`Streaming_History_Audio_*.json`) and
//!   Account Data (`StreamingHistory_music_*.json`)
//! - Apple Music Privacy Export (`Apple Music Play Activity.csv`)

use std::collections::HashMap;
use std::path::Path;

use api::ApiError;
use config::{MusicService, Source};
use serde_json::Value;

use super::{LibraryService, db_error};

/// Minimum playback duration (30s) to count a Spotify / Apple Music export row as a real listen.
const MIN_PLAYED_MS: u64 = 30_000;
/// Fallback duration for Google Takeout rows whose video ID is not in the local catalog.
const DEFAULT_TAKEOUT_DURATION_MS: u64 = 180_000;
/// Batch size when writing large multi-year exports into SQLite.
const IMPORT_CHUNK: usize = 2_000;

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
    album_id: String,
    duration_ms: u64,
    played_at: i64,
}

impl LibraryService {
    /// Parse a cloud account history export file on disk and import its plays
    /// into `listens` (and `listen_events`), deduplicated against existing rows.
    pub async fn import_listening_history(&self, path: String) -> Result<u64, ApiError> {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return Err(ApiError::invalid_input("history export path is empty"));
        }
        let path_buf = std::path::PathBuf::from(trimmed);
        let bytes = tokio::fs::read(&path_buf).await.map_err(|err| {
            ApiError::invalid_input(format!("could not read history file: {err}"))
        })?;

        let parsed = tokio::task::spawn_blocking(move || parse_history_export(&path_buf, &bytes))
            .await
            .map_err(|err| ApiError::internal(format!("history parser task failed: {err}")))??;

        if parsed.is_empty() {
            return Ok(0);
        }

        let sources = self.sources_rx.get().map(|rx| rx.borrow().clone());
        let yt_source = find_source_id(sources.as_deref(), MusicService::YtMusic, "ytmusic");
        let sp_source = find_source_id(sources.as_deref(), MusicService::Spotify, "spotify");
        let am_source = find_source_id(sources.as_deref(), MusicService::AppleMusic, "apple_music");

        // Enrich YouTube Music Takeout plays with real durations / albums from local catalog when available.
        let mut yt_meta: HashMap<String, (u64, String, String)> = HashMap::new();
        let yt_keys: Vec<String> = parsed
            .iter()
            .filter(|item| item.provider == ExportProvider::YouTubeMusic)
            .map(|item| item.track_key.clone())
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect();
        if !yt_keys.is_empty() {
            let src = Source::from_column(&yt_source);
            for chunk in yt_keys.chunks(500) {
                if let Ok(tracks) = self.db.tracks_by_keys(&src, chunk).await {
                    for track in tracks {
                        let dur = track.duration.saturating_mul(1000);
                        yt_meta.insert(
                            track.id.key().into_owned(),
                            (dur, track.album.clone(), track.album_id.clone()),
                        );
                    }
                }
            }
        }

        let rows: Vec<db::ListenRow> = parsed
            .into_iter()
            .map(|item| {
                let source = match item.provider {
                    ExportProvider::YouTubeMusic => yt_source.clone(),
                    ExportProvider::Spotify => sp_source.clone(),
                    ExportProvider::AppleMusic => am_source.clone(),
                };
                let (duration_ms, album, album_id) = if item.provider
                    == ExportProvider::YouTubeMusic
                    && let Some((dur, alb, alb_id)) = yt_meta.get(&item.track_key)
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
                    utc_offset: 0,
                    duration_ms,
                    title: item.title,
                    artist: item.artist,
                    artist_key: item.artist_key,
                    album,
                    album_id,
                    origin: "import".to_string(),
                }
            })
            .collect();

        let mut total_inserted = 0u64;
        for chunk in rows.chunks(IMPORT_CHUNK) {
            let inserted = self.db.import_listens(chunk).await.map_err(db_error)?;
            total_inserted = total_inserted.saturating_add(inserted as u64);
        }

        if total_inserted > 0
            && let Some(session) = self.session.get()
        {
            session.invalidate(api::Table::Recents);
        }

        tracing::info!(
            total = rows.len(),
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

fn parse_history_export(path: &Path, bytes: &[u8]) -> Result<Vec<ParsedListen>, ApiError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| ApiError::invalid_input("history export must be UTF-8 JSON or CSV"))?;
    let trimmed = text.trim_start_matches('\u{feff}').trim_start();
    let is_csv = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("csv"))
        || (!trimmed.starts_with('[') && !trimmed.starts_with('{'));

    if is_csv {
        return parse_apple_music_csv(trimmed);
    }

    let json: Value = serde_json::from_str(trimmed)
        .map_err(|err| ApiError::invalid_input(format!("invalid JSON history export: {err}")))?;
    let Some(items) = json.as_array() else {
        return Err(ApiError::invalid_input(
            "expected a JSON array (Google Takeout watch-history.json or Spotify Streaming_History_*.json)",
        ));
    };
    if items.is_empty() {
        return Ok(Vec::new());
    }

    // Detect format by inspecting the first few entries.
    let is_takeout = items
        .iter()
        .take(25)
        .any(|v| v.get("titleUrl").is_some() || v.get("header").is_some());
    if is_takeout {
        return Ok(parse_google_takeout(items));
    }

    let is_spotify = items.iter().take(25).any(|v| {
        v.get("master_metadata_track_name").is_some()
            || v.get("spotify_track_uri").is_some()
            || v.get("trackName").is_some()
            || v.get("endTime").is_some()
    });
    if is_spotify {
        return Ok(parse_spotify_history(items));
    }

    Err(ApiError::invalid_input(
        "unrecognized history export format (supported: Google Takeout watch-history.json, Spotify Streaming_History_*.json, Apple Music Play Activity.csv)",
    ))
}

fn parse_google_takeout(items: &[Value]) -> Vec<ParsedListen> {
    let mut out = Vec::new();
    for item in items {
        let header = item["header"].as_str().unwrap_or_default();
        let url = item["titleUrl"].as_str().unwrap_or_default();
        let is_ytm =
            header.eq_ignore_ascii_case("YouTube Music") || url.contains("music.youtube.com");
        if !is_ytm {
            continue;
        }
        let Some(video_id) = extract_youtube_video_id(url) else {
            continue;
        };
        let Some(played_at) = item["time"].as_str().and_then(parse_iso8601_utc) else {
            continue;
        };
        let raw_title = item["title"].as_str().unwrap_or_default().trim();
        let title = strip_watched_prefix(raw_title).trim();
        if title.is_empty() || title.starts_with("https://") {
            continue;
        }
        let subtitle = item["subtitles"].as_array().and_then(|arr| arr.first());
        let raw_artist = subtitle
            .and_then(|s| s["name"].as_str())
            .unwrap_or_default()
            .trim();
        let artist = raw_artist
            .strip_suffix(" - Topic")
            .unwrap_or(raw_artist)
            .trim()
            .to_string();
        let artist_key = subtitle
            .and_then(|s| s["url"].as_str())
            .and_then(extract_youtube_channel_id);

        out.push(ParsedListen {
            provider: ExportProvider::YouTubeMusic,
            track_key: video_id,
            title: title.to_string(),
            artist,
            artist_key,
            album: String::new(),
            album_id: String::new(),
            duration_ms: DEFAULT_TAKEOUT_DURATION_MS,
            played_at,
        });
    }
    out
}

fn parse_spotify_history(items: &[Value]) -> Vec<ParsedListen> {
    let mut out = Vec::new();
    for item in items {
        // Extended Streaming History (`Streaming_History_Audio_*.json`)
        if let Some(ts) = item["ts"].as_str() {
            let Some(played_at) = parse_iso8601_utc(ts) else {
                continue;
            };
            let ms_played = item["ms_played"].as_u64().unwrap_or(0);
            if ms_played < MIN_PLAYED_MS {
                continue;
            }
            let Some(title) = item["master_metadata_track_name"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let artist = item["master_metadata_album_artist_name"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_string();
            let album = item["master_metadata_album_album_name"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_string();
            let track_key = item["spotify_track_uri"]
                .as_str()
                .and_then(|uri| uri.strip_prefix("spotify:track:"))
                .map(str::to_string)
                .unwrap_or_else(|| synthetic_key(title, &artist));
            out.push(ParsedListen {
                provider: ExportProvider::Spotify,
                track_key,
                title: title.to_string(),
                artist,
                artist_key: None,
                album,
                album_id: String::new(),
                duration_ms: ms_played,
                played_at,
            });
            continue;
        }

        // Standard Account Data (`StreamingHistory_music_*.json`)
        if let Some(end_time) = item["endTime"].as_str() {
            let Some(played_at) = parse_spotify_end_time(end_time) else {
                continue;
            };
            let ms_played = item["msPlayed"].as_u64().unwrap_or(0);
            if ms_played < MIN_PLAYED_MS {
                continue;
            }
            let Some(title) = item["trackName"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let artist = item["artistName"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .to_string();
            out.push(ParsedListen {
                provider: ExportProvider::Spotify,
                track_key: synthetic_key(title, &artist),
                title: title.to_string(),
                artist,
                artist_key: None,
                album: String::new(),
                album_id: String::new(),
                duration_ms: ms_played,
                played_at,
            });
        }
    }
    out
}

fn parse_apple_music_csv(text: &str) -> Result<Vec<ParsedListen>, ApiError> {
    let mut rows = parse_csv_rows(text);
    let Some(header) = rows.next() else {
        return Ok(Vec::new());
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
    let ts_col = col(&[
        "Event Start Timestamp",
        "Event End Timestamp",
        "Event Received Timestamp",
        "Date Played",
    ]);
    let played_ms_col = col(&["Play Duration Milliseconds", "Play Duration"]);
    let media_ms_col = col(&["Media Duration In Milliseconds"]);

    let (Some(title_idx), Some(ts_idx)) = (title_col, ts_col) else {
        return Err(ApiError::invalid_input(
            "CSV does not match Apple Music Play Activity export headers",
        ));
    };

    let mut out = Vec::new();
    for fields in rows {
        let title_raw = fields
            .get(title_idx)
            .map(String::as_str)
            .unwrap_or_default()
            .trim();
        if title_raw.is_empty() {
            continue;
        }
        let ts_raw = fields
            .get(ts_idx)
            .map(String::as_str)
            .unwrap_or_default()
            .trim();
        let Some(played_at) = parse_iso8601_utc(ts_raw).or_else(|| parse_yyyymmdd(ts_raw)) else {
            continue;
        };
        let played_ms = played_ms_col
            .and_then(|i| fields.get(i))
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let media_ms = media_ms_col
            .and_then(|i| fields.get(i))
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        if played_ms > 0 && played_ms < MIN_PLAYED_MS {
            continue;
        }
        let duration_ms = if media_ms > 0 {
            media_ms
        } else if played_ms > 0 {
            played_ms
        } else {
            DEFAULT_TAKEOUT_DURATION_MS
        };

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

        out.push(ParsedListen {
            provider: ExportProvider::AppleMusic,
            track_key: synthetic_key(&title, &artist),
            title,
            artist,
            artist_key: None,
            album,
            album_id: String::new(),
            duration_ms,
            played_at,
        });
    }
    Ok(out)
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
    for pair in query.split('&') {
        if let Some(v) = pair.strip_prefix("v=")
            && !v.is_empty()
        {
            return Some(v.to_string());
        }
    }
    None
}

fn extract_youtube_channel_id(url: &str) -> Option<String> {
    let after = url.split_once("/channel/")?.1;
    let id = after.split(['/', '?', '#']).next()?;
    (!id.is_empty()).then(|| id.to_string())
}

/// Parse RFC-3339 / ISO-8601 UTC timestamps (`YYYY-MM-DDTHH:MM:SS(.fff)Z`).
fn parse_iso8601_utc(s: &str) -> Option<i64> {
    let (date, rest) = s.split_once('T')?;
    let mut dp = date.split('-');
    let year: i64 = dp.next()?.parse().ok()?;
    let month: i64 = dp.next()?.parse().ok()?;
    let day: i64 = dp.next()?.parse().ok()?;
    let time_part = rest.trim_end_matches('Z').split(['.', '+', '-']).next()?;
    let mut tp = time_part.split(':');
    let hour: i64 = tp.next()?.parse().ok()?;
    let min: i64 = tp.next()?.parse().ok()?;
    let sec: i64 = tp.next()?.parse().ok()?;
    ymd_hms_to_unix(year, month, day, hour, min, sec)
}

/// Parse Spotify Account Data `"YYYY-MM-DD HH:MM"` timestamps.
fn parse_spotify_end_time(s: &str) -> Option<i64> {
    let (date, time) = s.trim().split_once(' ')?;
    let mut dp = date.split('-');
    let year: i64 = dp.next()?.parse().ok()?;
    let month: i64 = dp.next()?.parse().ok()?;
    let day: i64 = dp.next()?.parse().ok()?;
    let mut tp = time.split(':');
    let hour: i64 = tp.next()?.parse().ok()?;
    let min: i64 = tp.next()?.parse().ok()?;
    ymd_hms_to_unix(year, month, day, hour, min, 0)
}

/// Parse Apple Music daily CSV `"YYYYMMDD"` dates.
fn parse_yyyymmdd(s: &str) -> Option<i64> {
    if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: i64 = s[0..4].parse().ok()?;
    let month: i64 = s[4..6].parse().ok()?;
    let day: i64 = s[6..8].parse().ok()?;
    ymd_hms_to_unix(year, month, day, 12, 0, 0)
}

fn ymd_hms_to_unix(year: i64, month: i64, day: i64, hour: i64, min: i64, sec: i64) -> Option<i64> {
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&min)
        || !(0..=60).contains(&sec)
    {
        return None;
    }
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = month;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3600 + min * 60 + sec)
}

/// Minimal RFC-4180 CSV row iterator.
fn parse_csv_rows(input: &str) -> impl Iterator<Item = Vec<String>> + '_ {
    let mut chars = input.chars().peekable();
    std::iter::from_fn(move || {
        chars.peek()?;
        let mut row = Vec::new();
        let mut field = String::new();
        let mut in_quotes = false;
        while let Some(c) = chars.next() {
            if in_quotes {
                if c == '"' {
                    if chars.peek() == Some(&'"') {
                        chars.next();
                        field.push('"');
                    } else {
                        in_quotes = false;
                    }
                } else {
                    field.push(c);
                }
            } else {
                match c {
                    '"' if field.is_empty() => in_quotes = true,
                    ',' => {
                        row.push(std::mem::take(&mut field));
                    }
                    '\r' => {
                        if chars.peek() == Some(&'\n') {
                            chars.next();
                        }
                        row.push(std::mem::take(&mut field));
                        return Some(row);
                    }
                    '\n' => {
                        row.push(std::mem::take(&mut field));
                        return Some(row);
                    }
                    _ => field.push(c),
                }
            }
        }
        if !field.is_empty() || !row.is_empty() {
            row.push(field);
            Some(row)
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_google_takeout_ytm_only() {
        let json = r#"[
            {
                "header": "YouTube Music",
                "title": "Watched Euphoria",
                "titleUrl": "https://www.youtube.com/watch?v=abc123XYZ",
                "subtitles": [{"name": "Laur - Topic", "url": "https://www.youtube.com/channel/UC12345"}],
                "time": "2024-11-12T18:34:56.789Z"
            },
            {
                "header": "YouTube",
                "title": "Watched Random Gaming Video",
                "titleUrl": "https://www.youtube.com/watch?v=ignored999",
                "subtitles": [{"name": "Gamer"}],
                "time": "2024-11-12T19:00:00.000Z"
            }
        ]"#;
        let parsed =
            parse_history_export(Path::new("watch-history.json"), json.as_bytes()).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].provider, ExportProvider::YouTubeMusic);
        assert_eq!(parsed[0].track_key, "abc123XYZ");
        assert_eq!(parsed[0].title, "Euphoria");
        assert_eq!(parsed[0].artist, "Laur");
        assert_eq!(parsed[0].artist_key.as_deref(), Some("UC12345"));
        assert_eq!(parsed[0].played_at, 1_731_436_496);
    }

    #[test]
    fn parses_spotify_extended_and_account_exports() {
        let json = r#"[
            {
                "ts": "2023-05-14T20:15:30Z",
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
        let parsed = parse_history_export(
            Path::new("Streaming_History_Audio_2023.json"),
            json.as_bytes(),
        )
        .unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].track_key, "4cOdK2wGLETKBW3PvgPWqT");
        assert_eq!(parsed[0].album, "CELESTIAL");
        assert_eq!(parsed[1].title, "Break Through Myself");
        assert_eq!(parsed[1].artist, "DJ Myosuke");
    }

    #[test]
    fn parses_apple_music_play_activity_csv() {
        let csv = "Song Name,Artist Name,Album Name,Event Start Timestamp,Play Duration Milliseconds,Media Duration In Milliseconds\n\
\"Euphoria\",Laur,\"CELESTIAL\",2025-01-10T12:00:00.000Z,252000,252000\n\
\"Too Short\",Laur,\"CELESTIAL\",2025-01-10T12:05:00.000Z,4000,252000\n";
        let parsed =
            parse_history_export(Path::new("Apple Music Play Activity.csv"), csv.as_bytes())
                .unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].provider, ExportProvider::AppleMusic);
        assert_eq!(parsed[0].title, "Euphoria");
        assert_eq!(parsed[0].artist, "Laur");
        assert_eq!(parsed[0].album, "CELESTIAL");
        assert_eq!(parsed[0].duration_ms, 252_000);
    }
}
