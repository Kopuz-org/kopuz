//! Kugou Music: anonymous LRC lookup via `krcs.kugou.com`.

use base64::Engine as _;
use serde::Deserialize;
use std::time::{Duration, Instant};

use super::{Lyrics, ProviderReach, from_lrc, lyrics_match_score};

const SEARCH_URL: &str = "https://krcs.kugou.com/search";
const DOWNLOAD_URL: &str = "https://krcs.kugou.com/download";
const KUGOU_TIMEOUT: Duration = Duration::from_secs(5);
const DURATION_SLACK_MS: u64 = 10_000;

#[derive(Debug, Deserialize)]
struct KugouSearchResponse {
    #[serde(default)]
    candidates: Vec<KugouCandidate>,
}

#[derive(Debug, Deserialize)]
struct KugouCandidate {
    #[serde(default)]
    id: String,
    #[serde(default)]
    accesskey: String,
    #[serde(default)]
    song: String,
    #[serde(default)]
    singer: String,
    #[serde(default)]
    duration: u64,
}

#[derive(Debug, Deserialize)]
struct KugouDownloadResponse {
    #[serde(default)]
    content: String,
}

pub(super) async fn fetch_from_kugou(
    artist: &str,
    title: &str,
    duration_secs: u64,
    reach: &ProviderReach,
) -> Option<Lyrics> {
    let query = search_keyword(artist, title)?;
    let query = query.as_str();
    let started = Instant::now();
    let duration_ms = duration_secs.saturating_mul(1000);
    let duration_str = duration_ms.to_string();
    let client = utils::http::client();
    let mut params = vec![
        ("ver", "1"),
        ("man", "yes"),
        ("client", "mobi"),
        ("keyword", query),
    ];
    if duration_ms > 0 {
        params.push(("duration", &duration_str));
    }

    let search: KugouSearchResponse = client
        .get(SEARCH_URL)
        .query(&params)
        .timeout(KUGOU_TIMEOUT)
        .send()
        .await
        .map_err(|error| {
            tracing::warn!(
                target: "kopuz::lyrics",
                "kugou search failed={}",
                error.without_url()
            );
            reach.unreachable();
        })
        .ok()?
        .json()
        .await
        .ok()?;

    let candidate = best_candidate(&search.candidates, query, duration_ms)?;
    let download: KugouDownloadResponse = client
        .get(DOWNLOAD_URL)
        .query(&[
            ("ver", "1"),
            ("client", "pc"),
            ("id", candidate.id.as_str()),
            ("accesskey", candidate.accesskey.as_str()),
            ("fmt", "lrc"),
            ("charset", "utf8"),
        ])
        .timeout(KUGOU_TIMEOUT)
        .send()
        .await
        .map_err(|error| {
            tracing::warn!(
                target: "kopuz::lyrics",
                "kugou download failed={}",
                error.without_url()
            );
            reach.unreachable();
        })
        .ok()?
        .json()
        .await
        .ok()?;

    tracing::info!(
        target: "kopuz::lyrics",
        "kugou request elapsed_ms={}",
        started.elapsed().as_millis()
    );
    decode_kugou_lrc(&download.content)
}

/// Kugou names a song `Artist - Title`, and finds next to nothing asked in any other order.
fn search_keyword(artist: &str, title: &str) -> Option<String> {
    match (artist.trim(), title.trim()) {
        (_, "") => None,
        ("", title) => Some(title.to_string()),
        (artist, title) => Some(format!("{artist} - {title}")),
    }
}

fn best_candidate<'a>(
    candidates: &'a [KugouCandidate],
    query: &str,
    duration_ms: u64,
) -> Option<&'a KugouCandidate> {
    candidates
        .iter()
        .filter(|c| !c.id.is_empty() && !c.accesskey.is_empty())
        .filter_map(|candidate| {
            if duration_ms > 0
                && candidate.duration > 0
                && candidate.duration.abs_diff(duration_ms) > DURATION_SLACK_MS
            {
                return None;
            }
            let text = format!("{} {}", candidate.song, candidate.singer);
            let score = lyrics_match_score(&text, query);
            (score >= 55.0).then_some((score, candidate))
        })
        // A tie goes to the earlier candidate: Kugou lists its best guess first.
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(_, candidate)| candidate)
}

fn decode_kugou_lrc(encoded: &str) -> Option<Lyrics> {
    let trimmed = encoded.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(trimmed)
        .ok()?;
    let text = String::from_utf8(bytes).ok()?;
    from_lrc(text.trim_start_matches('\u{feff}'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_base64_lrc_content() {
        let lrc = "[00:05.00]First line\n[00:10.00]Second line";
        let encoded = base64::engine::general_purpose::STANDARD.encode(lrc);
        assert!(matches!(
            decode_kugou_lrc(&encoded),
            Some(Lyrics::Synced(lines)) if lines.len() == 2
        ));
    }

    #[test]
    fn the_keyword_puts_the_artist_first() {
        let keyword = |artist, title| search_keyword(artist, title);
        assert_eq!(
            keyword("Adele ", " Hello").as_deref(),
            Some("Adele - Hello")
        );
        assert_eq!(keyword("", "Hello").as_deref(), Some("Hello"));
        assert_eq!(keyword("Adele", " "), None);
    }

    #[test]
    fn a_tie_goes_to_the_candidate_listed_first() {
        let candidate = |id: &str, duration| KugouCandidate {
            id: id.into(),
            accesskey: "abc".into(),
            song: "晴天".into(),
            singer: "周杰伦".into(),
            duration,
        };
        let candidates = [candidate("best", 269_000), candidate("other", 265_000)];
        let picked = best_candidate(&candidates, "周杰伦 - 晴天", 270_000).expect("a candidate");
        assert_eq!(picked.id, "best");
    }

    #[test]
    fn rejects_candidates_outside_duration_window() {
        let candidates = vec![KugouCandidate {
            id: "1".into(),
            accesskey: "abc".into(),
            song: "Hello".into(),
            singer: "Adele".into(),
            duration: 300_000,
        }];
        assert!(best_candidate(&candidates, "Hello Adele", 180_000).is_none());
        assert!(best_candidate(&candidates, "Hello Adele", 298_000).is_some());
    }
}
