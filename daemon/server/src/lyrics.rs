//! The lyric provider chain. The data model it yields is `utils::lyrics`,
//! which the frontend renders.

use percent_encoding::NON_ALPHANUMERIC;
use serde::Deserialize;
use std::collections::{HashSet, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

mod apple_music;
mod cache;
mod local;
mod lrc;
mod request;
pub mod romanize;
mod server;
mod title;

pub use cache::prime;
use cache::{LyricsInflightGuard, lyrics_cache, remember_lyrics, try_begin_lyrics_fetch};
use local::fetch_local_lrc;
use lrc::{extract_line_timestamps, parse_enhanced_words, parse_lrc};
pub use request::{AppleMusicLyricsAuth, LyricsRequest, LyricsServerAuth};
use server::{fetch_jellyfin_lyrics, fetch_subsonic_lyrics};
pub use utils::lyrics::{LyricChunk, LyricLine, Lyrics};

const LRCLIB_TIMEOUT: Duration = Duration::from_secs(5);
const SERVER_LYRICS_TIMEOUT: Duration = Duration::from_secs(5);
const LYRICS_INFLIGHT_POLL_INTERVAL: Duration = Duration::from_millis(50);
const LYRICS_INFLIGHT_WAIT_TIMEOUT: Duration = Duration::from_secs(20);

/// Whether every provider in a run got as far as an answer.
///
/// A request that never left the machine has said nothing about the track, so
/// it must not read as one. Only a failure to *send* counts: a reply that
/// arrives and will not parse is the provider answering badly, and the rest of
/// the chain still had its say.
#[derive(Clone, Default)]
struct ProviderReach(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl ProviderReach {
    fn unreachable(&self) {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    fn every_provider_answered(&self) -> bool {
        !self.0.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// A finished lookup.
pub struct LyricsFetch {
    pub lyrics: Option<Lyrics>,
    /// Whether an absence is the answer. False when a provider could not be
    /// reached, and then the caller must not store the miss: a track silenced
    /// by one dropped request would stay silent for as long as the entry
    /// lives, long after the network came back.
    pub conclusive: bool,
}

macro_rules! lyrics_debug {
    ($($arg:tt)*) => {
        if $crate::lyrics::lyrics_terminal_debug_enabled() {
            tracing::debug!("[lyrics] {}", format_args!($($arg)*));
        }
    };
}

mod genius;
mod kugou;
mod netease;
mod paxsenix;
mod unison;

use genius::fetch_from_genius;
use kugou::fetch_from_kugou;
use netease::fetch_from_netease;
use paxsenix::fetch_from_paxsenix_apple_music;
use unison::fetch_from_unison;

#[derive(Debug, Deserialize)]
struct LrcLibResponse {
    #[serde(rename = "syncedLyrics")]
    synced_lyrics: Option<String>,
    #[serde(rename = "plainLyrics")]
    plain_lyrics: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ItunesSearchResponse {
    #[serde(default)]
    results: Vec<ItunesSong>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItunesSong {
    track_id: u64,
    track_name: String,
    artist_name: String,
    #[serde(default)]
    track_time_millis: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct PaxsenixAppleLyricsResponse {
    #[serde(default)]
    content: Vec<PaxsenixAppleLyricLine>,
    #[serde(default)]
    lrc: Option<String>,
    #[serde(default)]
    plain: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PaxsenixAppleLyricLine {
    #[serde(default)]
    text: Vec<PaxsenixAppleLyricPart>,
    #[serde(default, rename = "backgroundText")]
    background_text: Vec<PaxsenixAppleLyricPart>,
    timestamp: u64,
    #[serde(default)]
    endtime: Option<u64>,
    #[serde(default)]
    background: bool,
    #[serde(default, rename = "oppositeTurn")]
    opposite_turn: bool,
}

#[derive(Debug, Deserialize)]
struct PaxsenixAppleLyricPart {
    text: String,
    #[serde(default)]
    timestamp: Option<u64>,
    #[serde(default)]
    part: bool,
}

/// Lyrics from LRC text, word-timed where it carries `<mm:ss.xx>` tags; plain
/// text when no line is timed. Nothing for text with no words.
pub fn from_lrc(text: &str) -> Option<Lyrics> {
    let lines = parse_lrc(text);
    if !lines.is_empty() && lrc_has_usable_timing(text) {
        return Some(Lyrics::Synced(lines));
    }
    // Timing that goes nowhere is words with no timing.
    let plain = text
        .lines()
        .map(untagged)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    (!plain.is_empty()).then_some(Lyrics::Plain(plain))
}

/// A line of LRC without its `[..]` and `<..>` tags.
fn untagged(line: &str) -> String {
    let mut words = String::new();
    let mut rest = line;
    while let Some(at) = rest.find(['[', '<']) {
        let close = if rest[at..].starts_with('[') {
            ']'
        } else {
            '>'
        };
        let Some(length) = rest[at + 1..].find(close) else {
            break;
        };
        let inner = &rest[at + 1..at + 1 + length];
        words.push_str(&rest[..at]);
        // Only a time, or a `[tag:value]` like `[ar:Artist]`, is LRC's; "<3" and "[Chorus]" are words.
        if !is_lrc_tag(inner, close == ']') {
            words.push_str(&rest[at..at + 2 + length]);
        }
        rest = &rest[at + 2 + length..];
    }
    words.push_str(rest);
    words.trim().to_string()
}

/// Whether `inner`, what a pair of brackets holds, is an LRC time or, in square
/// brackets, an LRC metadata tag.
fn is_lrc_tag(inner: &str, square: bool) -> bool {
    let time = !inner.is_empty()
        && inner.contains(':')
        && inner
            .chars()
            .all(|character| character.is_ascii_digit() || matches!(character, ':' | '.'));
    let metadata = square
        && inner.split_once(':').is_some_and(|(name, _)| {
            !name.is_empty()
                && name
                    .chars()
                    .all(|character| character.is_ascii_alphabetic())
        });
    time || metadata
}

/// Fetch lyrics from local files, source APIs and external providers, preferring
/// word timing over line timing and plain text. Source-specific lyrics precede
/// the concurrent Apple Music, NetEase and LRCLIB fallbacks.
#[tracing::instrument(name = "lyrics.fetch", skip_all, fields(artist = %request.artist, title = %request.title))]
pub async fn fetch_lyrics_for_request(request: &LyricsRequest) -> LyricsFetch {
    let reach = ProviderReach::default();
    let lyrics = fetch_lyrics_with_progress(request, true, &reach, |_| {}).await;
    LyricsFetch {
        conclusive: lyrics.is_some() || reach.every_provider_answered(),
        lyrics,
    }
}

async fn fetch_lyrics_with_progress<F>(
    request: &LyricsRequest,
    allow_lrclib: bool,
    reach: &ProviderReach,
    mut on_progress: F,
) -> Option<Lyrics>
where
    F: FnMut(Lyrics),
{
    let cache_key = request.cache_key();
    let artist = request.artist.as_str();
    let title = request.title.as_str();
    let album = request.album.as_str();
    let duration = request.duration;
    let track_path = request.track_path.as_str();
    let server_url = request.server.as_ref().map(|server| server.url.as_str());
    let server_token = request
        .server
        .as_ref()
        .and_then(|server| server.token.as_deref());
    let server_user_id = request
        .server
        .as_ref()
        .and_then(|server| server.user_id.as_deref());
    let prefer_local = request.prefer_local;
    let cache_key_hash = log_lyrics_key_hash(&cache_key);
    let total_start = Instant::now();
    lyrics_debug!(
        "fetch start key_hash={} artist={:?} title={:?} duration={} prefer_local={}",
        cache_key_hash,
        request.artist,
        request.title,
        request.duration,
        request.prefer_local
    );
    if !request.refresh
        && let Some(cached) = lyrics_cache()
            .lock()
            .ok()
            .and_then(|mut cache| cache.get_cloned(&cache_key))
    {
        tracing::info!(
            target: "kopuz::lyrics",
            "cache hit key_hash={} kind={}",
            log_lyrics_key_hash(&cache_key),
            lyrics_kind(cached.as_ref())
        );
        lyrics_debug!(
            "cache hit key_hash={} kind={}",
            cache_key_hash,
            lyrics_kind(cached.as_ref())
        );
        return cached;
    }

    let _inflight_guard = if try_begin_lyrics_fetch(&cache_key) {
        lyrics_debug!("inflight acquired key_hash={}", cache_key_hash);
        Some(LyricsInflightGuard {
            key: cache_key.clone(),
        })
    } else {
        lyrics_debug!(
            "inflight wait key_hash={} timeout_ms={}",
            cache_key_hash,
            LYRICS_INFLIGHT_WAIT_TIMEOUT.as_millis()
        );
        let wait_start = Instant::now();
        while wait_start.elapsed() < LYRICS_INFLIGHT_WAIT_TIMEOUT {
            tokio::time::sleep(LYRICS_INFLIGHT_POLL_INTERVAL).await;
            if let Some(cached) = lyrics_cache()
                .lock()
                .ok()
                .and_then(|mut cache| cache.get_cloned(&cache_key))
            {
                lyrics_debug!(
                    "inflight resolved from cache key_hash={} elapsed_ms={} kind={}",
                    cache_key_hash,
                    wait_start.elapsed().as_millis(),
                    lyrics_kind(cached.as_ref())
                );
                return cached;
            }
        }

        if try_begin_lyrics_fetch(&cache_key) {
            lyrics_debug!(
                "inflight timed out, acquired retry key_hash={} waited_ms={}",
                cache_key_hash,
                wait_start.elapsed().as_millis()
            );
            Some(LyricsInflightGuard {
                key: cache_key.clone(),
            })
        } else {
            if let Some(cached) = lyrics_cache()
                .lock()
                .ok()
                .and_then(|mut cache| cache.get_cloned(&cache_key))
            {
                lyrics_debug!(
                    "inflight final cache hit key_hash={} kind={}",
                    cache_key_hash,
                    lyrics_kind(cached.as_ref())
                );
                return cached;
            }
            lyrics_debug!(
                "inflight unresolved key_hash={} waited_ms={}",
                cache_key_hash,
                wait_start.elapsed().as_millis()
            );
            reach.unreachable();
            return None;
        }
    };

    let is_server = is_remote_track(track_path);
    let mut fallback: Option<Lyrics> = None;

    if !is_server {
        let started = Instant::now();
        let local = fetch_local_lrc(track_path).await;
        tracing::info!(
            target: "kopuz::lyrics",
            "local_lrc key_hash={} elapsed_ms={} kind={}",
            log_lyrics_key_hash(&cache_key),
            started.elapsed().as_millis(),
            lyrics_kind(local.as_ref())
        );
        lyrics_debug!(
            "provider=local_lrc elapsed_ms={} kind={}",
            started.elapsed().as_millis(),
            lyrics_kind(local.as_ref())
        );
        if let Some(lyrics) = local {
            if has_word_timestamps(&lyrics) {
                remember_lyrics(&cache_key, &Some(lyrics.clone()));
                tracing::info!(
                    target: "kopuz::lyrics",
                    "selected key_hash={} source=local_lrc kind={} total_ms={}",
                    log_lyrics_key_hash(&cache_key),
                    lyrics_kind(Some(&lyrics)),
                    total_start.elapsed().as_millis()
                );
                lyrics_debug!(
                    "selected source=local_lrc key_hash={} kind={} total_ms={}",
                    cache_key_hash,
                    lyrics_kind(Some(&lyrics)),
                    total_start.elapsed().as_millis()
                );
                return Some(lyrics);
            }
            fallback = Some(lyrics);
        }
    }

    if prefer_local && !is_server {
        remember_lyrics(&cache_key, &fallback);
        tracing::info!(
            target: "kopuz::lyrics",
            "selected key_hash={} source=prefer_local kind={} total_ms={}",
            log_lyrics_key_hash(&cache_key),
            lyrics_kind(fallback.as_ref()),
            total_start.elapsed().as_millis()
        );
        lyrics_debug!(
            "selected source=prefer_local key_hash={} kind={} total_ms={}",
            cache_key_hash,
            lyrics_kind(fallback.as_ref()),
            total_start.elapsed().as_millis()
        );
        return fallback;
    }

    if let Some(server_url) = server_url {
        if track_path.starts_with("jellyfin:") {
            if let (Some(item_id), Some(token)) =
                (extract_server_id(track_path, "jellyfin:"), server_token)
            {
                let started = Instant::now();
                let server_lyrics = fetch_jellyfin_lyrics(&item_id, server_url, token, reach).await;
                tracing::info!(
                    target: "kopuz::lyrics",
                    "server_jellyfin key_hash={} elapsed_ms={} kind={}",
                    log_lyrics_key_hash(&cache_key),
                    started.elapsed().as_millis(),
                    lyrics_kind(server_lyrics.as_ref())
                );
                lyrics_debug!(
                    "provider=jellyfin elapsed_ms={} kind={}",
                    started.elapsed().as_millis(),
                    lyrics_kind(server_lyrics.as_ref())
                );
                if let Some(lyrics) = server_lyrics {
                    if has_word_timestamps(&lyrics) {
                        remember_lyrics(&cache_key, &Some(lyrics.clone()));
                        tracing::info!(
                            target: "kopuz::lyrics",
                            "selected key_hash={} source=jellyfin kind={} total_ms={}",
                            log_lyrics_key_hash(&cache_key),
                            lyrics_kind(Some(&lyrics)),
                            total_start.elapsed().as_millis()
                        );
                        lyrics_debug!(
                            "selected source=jellyfin key_hash={} kind={} total_ms={}",
                            cache_key_hash,
                            lyrics_kind(Some(&lyrics)),
                            total_start.elapsed().as_millis()
                        );
                        return Some(lyrics);
                    }
                    fallback.get_or_insert(lyrics);
                }
            }
        } else if track_path.starts_with("subsonic:") || track_path.starts_with("custom:") {
            let prefix = if track_path.starts_with("subsonic:") {
                "subsonic:"
            } else {
                "custom:"
            };
            if let (Some(song_id), Some(username), Some(password)) = (
                extract_server_id(track_path, prefix),
                server_user_id,
                server_token,
            ) {
                let started = Instant::now();
                let server_lyrics = fetch_subsonic_lyrics(
                    &song_id, server_url, username, password, artist, title, reach,
                )
                .await;
                tracing::info!(
                    target: "kopuz::lyrics",
                    "server_subsonic key_hash={} elapsed_ms={} kind={}",
                    log_lyrics_key_hash(&cache_key),
                    started.elapsed().as_millis(),
                    lyrics_kind(server_lyrics.as_ref())
                );
                lyrics_debug!(
                    "provider=subsonic elapsed_ms={} kind={}",
                    started.elapsed().as_millis(),
                    lyrics_kind(server_lyrics.as_ref())
                );
                if let Some(lyrics) = server_lyrics {
                    if has_word_timestamps(&lyrics) {
                        remember_lyrics(&cache_key, &Some(lyrics.clone()));
                        tracing::info!(
                            target: "kopuz::lyrics",
                            "selected key_hash={} source=subsonic kind={} total_ms={}",
                            log_lyrics_key_hash(&cache_key),
                            lyrics_kind(Some(&lyrics)),
                            total_start.elapsed().as_millis()
                        );
                        lyrics_debug!(
                            "selected source=subsonic key_hash={} kind={} total_ms={}",
                            cache_key_hash,
                            lyrics_kind(Some(&lyrics)),
                            total_start.elapsed().as_millis()
                        );
                        return Some(lyrics);
                    }
                    fallback.get_or_insert(lyrics);
                }
            }
        }
    }

    if let Some(am_auth) = &request.apple_music_auth
        && track_path.starts_with("applemusic:")
    {
        let started = Instant::now();
        let am_lyrics = apple_music::fetch_apple_music_lyrics(am_auth, reach).await;
        tracing::info!(
            target: "kopuz::lyrics",
            "apple_music key_hash={} elapsed_ms={} kind={}",
            log_lyrics_key_hash(&cache_key),
            started.elapsed().as_millis(),
            lyrics_kind(am_lyrics.as_ref())
        );
        lyrics_debug!(
            "provider=apple_music elapsed_ms={} kind={}",
            started.elapsed().as_millis(),
            lyrics_kind(am_lyrics.as_ref())
        );
        if let Some(lyrics) = am_lyrics {
            if has_word_timestamps(&lyrics) {
                remember_lyrics(&cache_key, &Some(lyrics.clone()));
                tracing::info!(
                    target: "kopuz::lyrics",
                    "selected key_hash={} source=apple_music kind={} total_ms={}",
                    log_lyrics_key_hash(&cache_key),
                    lyrics_kind(Some(&lyrics)),
                    total_start.elapsed().as_millis()
                );
                lyrics_debug!(
                    "selected source=apple_music key_hash={} kind={} total_ms={}",
                    cache_key_hash,
                    lyrics_kind(Some(&lyrics)),
                    total_start.elapsed().as_millis()
                );
                return Some(lyrics);
            }
            fallback.get_or_insert(lyrics);
        }
    }

    // Query enabled external providers concurrently, returning early once the
    // highest possible tier is won by a provider whose higher-priority
    // predecessors have all completed (avoiding stalling on slow tail providers).
    let mut enabled_providers: Vec<String> = request
        .providers
        .iter()
        .map(|id| id.trim().to_ascii_lowercase())
        .filter(|id| {
            config::DEFAULT_LYRICS_PROVIDERS.contains(&id.as_str())
                && (allow_lrclib || id != "lrclib")
        })
        .collect();
    let mut seen = HashSet::new();
    enabled_providers.retain(|id| seen.insert(id.clone()));

    let mut set: tokio::task::JoinSet<(usize, &'static str, Option<Lyrics>)> =
        tokio::task::JoinSet::new();
    for (rank, provider) in enabled_providers.iter().enumerate() {
        let artist = artist.to_string();
        let title = title.to_string();
        let album = album.to_string();
        let track_path = track_path.to_string();
        let reach = reach.clone();
        match provider.as_str() {
            "paxsenix" => {
                set.spawn(async move {
                    let res =
                        fetch_from_paxsenix_apple_music(&artist, &title, duration, &reach).await;
                    (rank, "paxsenix", res)
                });
            }
            "unison" => {
                set.spawn(async move {
                    let res =
                        fetch_from_unison(&artist, &title, &album, duration, &track_path, &reach)
                            .await;
                    (rank, "unison", res)
                });
            }
            "netease" => {
                set.spawn(async move {
                    let res = fetch_from_netease(&artist, &title, duration, &reach).await;
                    (rank, "netease", res)
                });
            }
            "kugou" => {
                set.spawn(async move {
                    let res = fetch_from_kugou(&artist, &title, duration, &reach).await;
                    (rank, "kugou", res)
                });
            }
            "lrclib" if allow_lrclib => {
                set.spawn(async move {
                    let res = fetch_from_lrclib(&artist, &title, &album, duration, &reach).await;
                    (rank, "lrclib", res)
                });
            }
            "genius" => {
                set.spawn(async move {
                    let res = fetch_from_genius(&artist, &title, &reach).await;
                    (rank, "genius", res)
                });
            }
            _ => {}
        }
    }

    let max_tier: u8 = if request.prefer_word_sync { 2 } else { 1 };
    let mut done = vec![false; enabled_providers.len()];
    let mut results: Vec<(&'static str, Option<Lyrics>)> = Vec::new();
    let mut best_max_tier_rank: Option<usize> = None;

    while let Some(joined) = set.join_next().await {
        let Ok((rank, name, res)) = joined else {
            continue;
        };
        if rank < done.len() {
            done[rank] = true;
        }
        if let Some(ref lyrics) = res {
            let tier = lyrics_quality(lyrics);
            let effective_tier = if request.prefer_word_sync {
                tier
            } else {
                tier.min(1)
            };
            if effective_tier >= max_tier {
                best_max_tier_rank = Some(best_max_tier_rank.map_or(rank, |cur| cur.min(rank)));
            }
        }
        results.push((name, res));

        if let Some(winner_rank) = best_max_tier_rank
            && done[..winner_rank].iter().all(|&finished| finished)
        {
            set.abort_all();
            break;
        }
    }

    if let Some(best_remote) =
        select_best_provider_lyrics(&enabled_providers, results, request.prefer_word_sync)
    {
        let should_replace = fallback
            .as_ref()
            .map(|current| lyrics_quality(&best_remote) > lyrics_quality(current))
            .unwrap_or(true);
        if should_replace {
            fallback = Some(best_remote.clone());
            on_progress(best_remote);
        }
    }

    let fetched = fallback;
    if fetched.is_some() || reach.every_provider_answered() {
        remember_lyrics(&cache_key, &fetched);
    }
    tracing::info!(
        target: "kopuz::lyrics",
        "selected key_hash={} source=final kind={} total_ms={}",
        log_lyrics_key_hash(&cache_key),
        lyrics_kind(fetched.as_ref()),
        total_start.elapsed().as_millis()
    );
    lyrics_debug!(
        "selected source=final key_hash={} kind={} total_ms={}",
        cache_key_hash,
        lyrics_kind(fetched.as_ref()),
        total_start.elapsed().as_millis()
    );
    fetched
}

pub fn cached_lyrics_for_request(request: &LyricsRequest) -> Option<Option<Lyrics>> {
    let cache_key = request.cache_key();
    lyrics_cache()
        .lock()
        .ok()
        .and_then(|mut cache| cache.get_cloned(&cache_key))
}

/// The words a file on disk carries, beside it or embedded, without asking any provider and without caching the answer.
pub async fn local_lyrics_for_request(request: &LyricsRequest) -> Option<Lyrics> {
    if is_remote_track(&request.track_path) {
        return None;
    }
    fetch_local_lrc(&request.track_path).await
}

/// Whether any line carries timing for its words, not only for itself.
pub fn has_word_timestamps(lyrics: &Lyrics) -> bool {
    match lyrics {
        Lyrics::Synced(lines) => lines.iter().any(|line| line.chunks.len() > 1),
        Lyrics::Plain(_) => false,
    }
}

/// Whether `track_path` names a track a service streams rather than a file on
/// disk. Any service missed here would have its `.lrc` looked up beside a path
/// that was never one, and with local lyrics preferred, never reach a remote
/// provider at all.
fn is_remote_track(track_path: &str) -> bool {
    crate::playback_ref::PlaybackItemRef::parse(track_path).is_server()
}

/// Select the best remote lyrics according to provider priority and quality.
/// When `prefer_word_sync` is on, word-synced (2) > line-synced (1) > plain (0)
/// breaks ties by provider priority; otherwise synced (>=1) beats plain (0) and
/// the configured provider order decides within each tier.
fn select_best_provider_lyrics<'a>(
    priority: &[String],
    results: impl IntoIterator<Item = (&'a str, Option<Lyrics>)>,
    prefer_word_sync: bool,
) -> Option<Lyrics> {
    let mut best: Option<(u8, usize, Lyrics)> = None;
    for (id, lyrics) in results {
        let Some(lyrics) = lyrics else {
            continue;
        };
        let Some(rank) = priority.iter().position(|entry| entry == id) else {
            continue;
        };
        let quality = lyrics_quality(&lyrics);
        let tier = if prefer_word_sync {
            quality
        } else {
            u8::from(quality > 0)
        };
        let better = match &best {
            None => true,
            Some((best_tier, best_rank, _)) => {
                tier > *best_tier || (tier == *best_tier && rank < *best_rank)
            }
        };
        if better {
            best = Some((tier, rank, lyrics));
        }
    }
    best.map(|(_, _, lyrics)| lyrics)
}

fn lyrics_quality(lyrics: &Lyrics) -> u8 {
    match lyrics {
        Lyrics::Synced(lines) if lines.iter().any(|line| line.chunks.len() > 1) => 2,
        Lyrics::Synced(_) => 1,
        Lyrics::Plain(_) => 0,
    }
}

fn lyrics_kind(lyrics: Option<&Lyrics>) -> &'static str {
    match lyrics {
        Some(Lyrics::Synced(lines)) if lines.iter().any(|line| line.chunks.len() > 1) => {
            "synced_word"
        }
        Some(Lyrics::Synced(_)) => "synced_line",
        Some(Lyrics::Plain(_)) => "plain",
        None => "none",
    }
}

fn timed_line_count(lines: &[LyricLine]) -> usize {
    lines.iter().filter(|line| !line.chunks.is_empty()).count()
}

fn timed_part_count(lines: &[LyricLine]) -> usize {
    lines.iter().map(|line| line.chunks.len()).sum()
}

fn has_usable_line_timing(lines: &[LyricLine]) -> bool {
    match lines {
        [] => false,
        [_] => true,
        _ => lines
            .windows(2)
            .any(|pair| pair[1].start_time > pair[0].start_time),
    }
}

fn lrc_has_usable_timing(lrc_text: &str) -> bool {
    let mut timestamps = Vec::new();

    for raw_line in lrc_text.lines() {
        let (line_timestamps, content) = extract_line_timestamps(raw_line);
        if !line_timestamps.is_empty() && !content.trim().is_empty() {
            timestamps.extend(line_timestamps);
            continue;
        }

        let (_, chunks) = parse_enhanced_words(content);
        if !chunks.is_empty() {
            timestamps.extend(chunks.into_iter().map(|chunk| chunk.start_time));
        }
    }

    match timestamps.as_slice() {
        [] => false,
        [_] => true,
        _ => timestamps.windows(2).any(|pair| pair[1] > pair[0]),
    }
}

fn log_lyrics_key_hash(key: &str) -> String {
    let mut hasher = DefaultHasher::new();
    key.trim().hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn lyrics_terminal_debug_enabled() -> bool {
    std::env::var_os("KOPUZ_LYRICS_DEBUG").is_some()
}

/// Bumped whenever the chain gains a provider or reads one better, so what was
/// remembered before that is not served in place of asking again.
const PROVIDER_REVISION: u32 = 5;

fn lyrics_cache_key(
    artist: &str,
    title: &str,
    album: &str,
    duration: u64,
    track_path: &str,
    prefer_word_sync: bool,
    providers: &[String],
) -> String {
    let mut normalized_providers: Vec<String> = Vec::new();
    for provider in providers {
        let id = provider.trim().to_ascii_lowercase();
        if !id.is_empty() && !normalized_providers.contains(&id) {
            normalized_providers.push(id);
        }
    }
    let custom_providers = if normalized_providers
        .iter()
        .map(String::as_str)
        .eq(config::DEFAULT_LYRICS_PROVIDERS)
    {
        String::new()
    } else {
        format!("prov:{}|", normalized_providers.join(","))
    };
    // Its own key, so turning it on asks again for every track rather than reading old answers.
    let provider_policy = format!(
        "{}{}p{PROVIDER_REVISION}",
        custom_providers,
        if prefer_word_sync { "ws:on|" } else { "" }
    );
    if !track_path.trim().is_empty() {
        return format!("{}|{}", track_path.trim(), provider_policy);
    }

    format!(
        "{}|{}|{}|{}|{}",
        artist.trim().to_lowercase(),
        title.trim().to_lowercase(),
        album.trim().to_lowercase(),
        duration,
        provider_policy
    )
}

fn extract_server_id(path: &str, prefix: &str) -> Option<String> {
    path.strip_prefix(prefix)
        .and_then(|rest| rest.split(':').next())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

fn lyrics_match_score(candidate: &str, query: &str) -> f64 {
    let candidate_tokens = normalized_lyric_match_tokens(candidate);
    let query_tokens = normalized_lyric_match_tokens(query);
    if candidate_tokens.is_empty() || query_tokens.is_empty() {
        return 0.0;
    }

    let shared = candidate_tokens
        .iter()
        .filter(|token| query_tokens.contains(*token))
        .count();
    (2 * shared) as f64 * 100.0 / (candidate_tokens.len() + query_tokens.len()) as f64
}

/// How much of the shorter text's words the other one holds, from 0 to 1.
fn word_overlap(a: &str, b: &str) -> f64 {
    let (a, b) = (
        normalized_lyric_match_tokens(a),
        normalized_lyric_match_tokens(b),
    );
    let shorter = a.len().min(b.len());
    if shorter == 0 {
        return 0.0;
    }
    a.intersection(&b).count() as f64 / shorter as f64
}

fn normalized_lyric_match_tokens(value: &str) -> HashSet<String> {
    value
        .to_lowercase()
        .replace("(feat.", " ")
        .replace("(ft.", " ")
        .replace("(featuring", " ")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(ToString::to_string)
        .collect()
}

async fn fetch_from_lrclib(
    artist: &str,
    title: &str,
    album: &str,
    duration: u64,
    reach: &ProviderReach,
) -> Option<Lyrics> {
    let mut url = format!(
        "https://lrclib.net/api/get?artist_name={}&track_name={}",
        percent_encoding::utf8_percent_encode(artist, NON_ALPHANUMERIC),
        percent_encoding::utf8_percent_encode(title, NON_ALPHANUMERIC)
    );

    if !album.is_empty() {
        url.push_str(&format!(
            "&album_name={}",
            percent_encoding::utf8_percent_encode(album, NON_ALPHANUMERIC)
        ));
    }
    if duration > 0 {
        url.push_str(&format!("&duration={}", duration));
    }

    let client = utils::http::client();
    let res = match client
        .get(&url)
        .header("User-Agent", concat!("Kopuz/", env!("CARGO_PKG_VERSION")))
        .timeout(LRCLIB_TIMEOUT)
        .send()
        .await
    {
        Ok(res) => res,
        Err(error) => {
            tracing::warn!(
                target: "kopuz::lyrics",
                "lrclib get failed={error}"
            );
            reach.unreachable();
            return None;
        }
    };

    let mut fallback = None;

    if res.status().is_success()
        && let Ok(data) = res.json::<LrcLibResponse>().await
        && let Some(lyrics) = extract_from_lrclib_response(&data)
    {
        if has_word_timestamps(&lyrics) {
            return Some(lyrics);
        }
        fallback = Some(lyrics);
    }

    let search_url = format!(
        "https://lrclib.net/api/search?track_name={}&artist_name={}",
        percent_encoding::utf8_percent_encode(title, NON_ALPHANUMERIC),
        percent_encoding::utf8_percent_encode(artist, NON_ALPHANUMERIC)
    );
    let search_res = match client
        .get(&search_url)
        .header("User-Agent", concat!("Kopuz/", env!("CARGO_PKG_VERSION")))
        .timeout(LRCLIB_TIMEOUT)
        .send()
        .await
    {
        Ok(res) => res,
        Err(error) => {
            tracing::warn!(
                target: "kopuz::lyrics",
                "lrclib search failed={error}"
            );
            reach.unreachable();
            return fallback;
        }
    };

    if search_res.status().is_success()
        && let Ok(results) = search_res.json::<Vec<LrcLibResponse>>().await
    {
        for data in results {
            if let Some(lyrics) = extract_from_lrclib_response(&data) {
                if has_word_timestamps(&lyrics) {
                    return Some(lyrics);
                }
                fallback.get_or_insert(lyrics);
            }
        }
    }

    fallback
}

fn extract_from_lrclib_response(data: &LrcLibResponse) -> Option<Lyrics> {
    if let Some(synced) = &data.synced_lyrics
        && !synced.trim().is_empty()
        && lrc_has_usable_timing(synced)
    {
        return Some(Lyrics::Synced(parse_lrc(synced)));
    }
    if let Some(plain) = &data.plain_lyrics
        && !plain.trim().is_empty()
    {
        return Some(Lyrics::Plain(plain.clone()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::paxsenix::{best_itunes_song, paxsenix_apple_to_lyrics};
    use super::*;

    #[test]
    fn a_run_is_conclusive_until_a_provider_cannot_be_reached() {
        let reach = ProviderReach::default();
        assert!(reach.every_provider_answered());

        reach.unreachable();

        assert!(!reach.every_provider_answered());
    }

    #[test]
    fn parses_regular_lrc_lines() {
        let lines = parse_lrc("[00:01.00]Hello\n[00:02.50]World");

        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].start_time, 1.0);
        assert_eq!(lines[0].text, "Hello");
        assert!(lines[0].chunks.is_empty());
        assert_eq!(lines[1].start_time, 2.5);
        assert_eq!(lines[1].text, "World");
    }

    #[test]
    fn parses_enhanced_lrc_word_timestamps() {
        let lines = parse_lrc("[00:10.00]<00:10.10>Hello <00:10.60>world");

        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].start_time, 10.0);
        assert_eq!(lines[0].text, "Hello world");
        assert_eq!(lines[0].chunks.len(), 2);
        assert_eq!(lines[0].chunks[0].start_time, 10.1);
        assert_eq!(lines[0].chunks[0].text, "Hello ");
        assert_eq!(lines[0].chunks[1].start_time, 10.6);
        assert_eq!(lines[0].chunks[1].text, "world");
    }

    #[test]
    fn duplicate_lrc_timestamps_preserve_chunks() {
        let lines = parse_lrc("[00:10.00]Translation\n[00:10.00]<00:10.10>Hello <00:10.60>world");

        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Translation\n(Hello world)");
        assert_eq!(lines[0].chunks.len(), 2);
        assert_eq!(lines[0].chunks[0].start_time, 10.1);
        assert_eq!(lines[0].chunks[0].text, "Hello ");
        assert_eq!(lines[0].chunks[1].start_time, 10.6);
        assert_eq!(lines[0].chunks[1].text, "world");
    }

    #[test]
    fn detects_word_timed_lyrics() {
        let line_only = Lyrics::Synced(parse_lrc("[00:01.00]Hello"));
        let single_chunk = Lyrics::Synced(parse_lrc("[00:01.00]<00:01.10>Hello"));
        let word_timed = Lyrics::Synced(parse_lrc("[00:01.00]<00:01.10>Hello <00:01.50>world"));

        assert!(!has_word_timestamps(&line_only));
        assert!(!has_word_timestamps(&single_chunk));
        assert!(has_word_timestamps(&word_timed));
    }

    #[test]
    fn lyrics_log_key_is_hashed() {
        let key = "/Users/someone/Music/private-library/song.flac";
        let logged = log_lyrics_key_hash(key);

        assert_eq!(logged.len(), 16);
        assert!(logged.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(!logged.contains("/Users"));
        assert_ne!(logged, key);
    }

    #[test]
    fn a_plugin_answer_reads_as_synced_plain_or_nothing() {
        let synced = from_lrc("[00:01.00]Hello\n[00:02.50]World").expect("words");
        assert!(matches!(synced, Lyrics::Synced(lines) if lines.len() == 2));
        assert_eq!(
            from_lrc("[00:00.00]First\n[00:00.00]Second"),
            Some(Lyrics::Plain("First\nSecond".into()))
        );
        assert_eq!(
            from_lrc("No timing here\n"),
            Some(Lyrics::Plain("No timing here".into()))
        );
        assert_eq!(from_lrc("  \n"), None);
        assert_eq!(
            from_lrc("[ar:Someone]\nI <3 you\n[Chorus]"),
            Some(Lyrics::Plain("I <3 you\n[Chorus]".into())),
            "only LRC's own tags are taken out"
        );
        assert_eq!(
            from_lrc("[ar:Someone]\n[ti:Song]\n"),
            None,
            "metadata alone is no lyrics"
        );
    }

    #[test]
    fn rejects_multi_line_lrc_without_progressing_timestamps() {
        assert!(lrc_has_usable_timing("[00:00.00]Only line"));
        assert!(lrc_has_usable_timing("[00:00.00]First\n[00:01.00]Second"));
        assert!(!lrc_has_usable_timing("[00:00.00]First\n[00:00.00]Second"));
    }

    #[test]
    fn lrclib_falls_back_to_plain_when_synced_lrc_has_no_progressing_timestamps() {
        let response = LrcLibResponse {
            synced_lyrics: Some("[00:00.00]First\n[00:00.00]Second".to_string()),
            plain_lyrics: Some("First\nSecond".to_string()),
        };

        let lyrics = extract_from_lrclib_response(&response).expect("plain lyrics should convert");
        assert_eq!(lyrics, Lyrics::Plain("First\nSecond".to_string()));
    }

    /// A streamed track has no `.lrc` beside it, so taking one for a file would
    /// end the search early whenever local lyrics are preferred.
    #[test]
    fn every_streaming_service_counts_as_remote() {
        for path in [
            "ytmusic:r9jGBwgzEzA",
            "spotify:4uLU6hMCjMI75M1A2tKUQC",
            "soundcloud:123",
            "nextcloud:files/song.mp3",
            "jellyfin:abc",
        ] {
            assert!(super::is_remote_track(path), "{path}");
        }
        assert!(!super::is_remote_track("/music/song.flac"));
        assert!(!super::is_remote_track(r"C:\Music\song.flac"));
    }

    #[test]
    fn converts_paxsenix_apple_syllable_lyrics() {
        let response = PaxsenixAppleLyricsResponse {
            content: vec![PaxsenixAppleLyricLine {
                text: vec![
                    PaxsenixAppleLyricPart {
                        text: "Hel".to_string(),
                        timestamp: Some(10100),
                        part: true,
                    },
                    PaxsenixAppleLyricPart {
                        text: "lo".to_string(),
                        timestamp: Some(10300),
                        part: false,
                    },
                    PaxsenixAppleLyricPart {
                        text: "world".to_string(),
                        timestamp: Some(10600),
                        part: false,
                    },
                ],
                background_text: Vec::new(),
                timestamp: 10000,
                endtime: Some(11000),
                background: false,
                opposite_turn: false,
            }],
            lrc: None,
            plain: None,
        };

        let Lyrics::Synced(lines) =
            paxsenix_apple_to_lyrics(response).expect("lyrics should convert")
        else {
            panic!("apple lyrics should be synced");
        };

        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].start_time, 10.0);
        assert_eq!(lines[0].text, "Hello world");
        assert_eq!(lines[0].chunks.len(), 3);
        assert_eq!(lines[0].chunks[0].start_time, 10.1);
        assert_eq!(lines[0].chunks[0].text, "Hel");
        assert_eq!(lines[0].chunks[2].start_time, 10.6);
        assert_eq!(lines[0].chunks[2].text, " world");
    }

    #[test]
    fn skips_untimed_paxsenix_apple_content() {
        let response = PaxsenixAppleLyricsResponse {
            content: vec![PaxsenixAppleLyricLine {
                text: vec![PaxsenixAppleLyricPart {
                    text: "Untimed".to_string(),
                    timestamp: None,
                    part: false,
                }],
                background_text: Vec::new(),
                timestamp: 0,
                endtime: Some(0),
                background: false,
                opposite_turn: false,
            }],
            lrc: None,
            plain: Some("Untimed".to_string()),
        };

        let lyrics = paxsenix_apple_to_lyrics(response).expect("plain lyrics should convert");
        assert_eq!(lyrics, Lyrics::Plain("Untimed".to_string()));
    }

    #[test]
    fn splits_paxsenix_apple_background_text() {
        let response = PaxsenixAppleLyricsResponse {
            content: vec![
                PaxsenixAppleLyricLine {
                    text: vec![
                        PaxsenixAppleLyricPart {
                            text: "Looking".to_string(),
                            timestamp: Some(10000),
                            part: false,
                        },
                        PaxsenixAppleLyricPart {
                            text: "for".to_string(),
                            timestamp: Some(10500),
                            part: false,
                        },
                    ],
                    background_text: vec![PaxsenixAppleLyricPart {
                        text: "Echo".to_string(),
                        timestamp: Some(10800),
                        part: false,
                    }],
                    timestamp: 10000,
                    endtime: Some(12000),
                    background: true,
                    opposite_turn: true,
                },
                PaxsenixAppleLyricLine {
                    text: vec![PaxsenixAppleLyricPart {
                        text: "Next".to_string(),
                        timestamp: Some(10600),
                        part: false,
                    }],
                    background_text: Vec::new(),
                    timestamp: 10600,
                    endtime: Some(13000),
                    background: false,
                    opposite_turn: true,
                },
            ],
            lrc: None,
            plain: None,
        };

        let Lyrics::Synced(lines) =
            paxsenix_apple_to_lyrics(response).expect("lyrics should convert")
        else {
            panic!("apple lyrics should be synced");
        };

        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text, "Looking for");
        assert!(!lines[0].background);
        assert!(lines[0].opposite_turn);
        assert_eq!(lines[0].parent_line_index, None);
        assert_eq!(lines[1].text, "Echo");
        assert!(lines[1].background);
        assert!(lines[1].opposite_turn);
        assert_eq!(lines[1].parent_line_index, Some(0));
        assert_eq!(lines[1].start_time, 10.8);
        assert_eq!(lines[2].text, "Next");
        assert_eq!(lines[2].parent_line_index, None);
    }

    #[test]
    fn itunes_selector_checks_duration() {
        let songs = vec![
            ItunesSong {
                track_id: 1,
                track_name: "Somebody Told Me".to_string(),
                artist_name: "The Killers".to_string(),
                track_time_millis: Some(230_000),
            },
            ItunesSong {
                track_id: 2,
                track_name: "Somebody Told Me".to_string(),
                artist_name: "The Killers".to_string(),
                track_time_millis: Some(197_200),
            },
        ];

        let selected = best_itunes_song(&songs, "Somebody Told Me The Killers", 198)
            .expect("a duration-matched result should be selected");

        assert_eq!(selected.track_id, 2);
    }

    #[test]
    fn provider_priority_and_word_sync_override_rank_correctly() {
        let word = Lyrics::Synced(vec![LyricLine {
            start_time: 1.0,
            end_time: Some(3.0),
            text: "hello world".into(),
            chunks: vec![
                LyricChunk {
                    start_time: 1.0,
                    text: "hello ".into(),
                },
                LyricChunk {
                    start_time: 2.0,
                    text: "world".into(),
                },
            ],
            parent_line_index: None,
            background: false,
            opposite_turn: false,
        }]);
        let line = Lyrics::Synced(vec![LyricLine {
            start_time: 1.0,
            end_time: None,
            text: "line".into(),
            chunks: Vec::new(),
            parent_line_index: None,
            background: false,
            opposite_turn: false,
        }]);
        let plain = Lyrics::Plain("plain".into());
        let order = vec!["lrclib".into(), "unison".into(), "genius".into()];

        // Without prefer_word_sync, higher-priority synced (lrclib) beats lower-priority word-synced (unison).
        let picked = select_best_provider_lyrics(
            &order,
            [
                ("lrclib", Some(line.clone())),
                ("unison", Some(word.clone())),
                ("genius", Some(plain.clone())),
            ],
            false,
        );
        assert_eq!(picked, Some(line.clone()));

        // With prefer_word_sync, word-synced (unison) beats line-synced (lrclib).
        let picked_ws = select_best_provider_lyrics(
            &order,
            [
                ("lrclib", Some(line)),
                ("unison", Some(word.clone())),
                ("genius", Some(plain)),
            ],
            true,
        );
        assert_eq!(picked_ws, Some(word));
    }
}
