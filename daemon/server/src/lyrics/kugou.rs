//! Kugou Music: anonymous LRC lookup via `krcs.kugou.com`.

use base64::Engine as _;
use serde::Deserialize;
use std::time::{Duration, Instant};

use super::netease::without_credits;
use super::title::search_title;
use super::{Lyrics, ProviderReach, from_lrc, lyrics_match_score, untagged, word_overlap};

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
    decode_kugou_lrc(
        &download.content,
        &format!("{} {}", candidate.song, candidate.singer),
    )
}

/// Kugou names a song `Artist - Title`, and finds little asked in another order or for an edition.
fn search_keyword(artist: &str, title: &str) -> Option<String> {
    match (artist.trim(), search_title(title).as_str()) {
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

/// The LRC without its first line when that only names the song, like `Artist - Title`.
fn without_heading(lrc: &str, song: &str) -> String {
    let heading = lrc.lines().position(|line| !untagged(line).is_empty());
    lrc.lines()
        .enumerate()
        .filter(|(index, line)| {
            let text = untagged(line);
            Some(*index) != heading || !text.contains(" - ") || word_overlap(&text, song) <= 0.5
        })
        .map(|(_, line)| line)
        .collect::<Vec<_>>()
        .join("\n")
}

fn decode_kugou_lrc(encoded: &str, song: &str) -> Option<Lyrics> {
    let trimmed = encoded.trim();
    if trimmed.is_empty() {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(trimmed)
        .ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let text = without_heading(text.trim_start_matches('\u{feff}'), song);
    from_lrc(&without_credits(&text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_base64_lrc_content() {
        let lrc = "[00:05.00]First line\n[00:10.00]Second line";
        let encoded = base64::engine::general_purpose::STANDARD.encode(lrc);
        assert!(matches!(
            decode_kugou_lrc(&encoded, "Hello Adele"),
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
        assert_eq!(
            keyword("Adele", "Hello - Remastered 2011").as_deref(),
            Some("Adele - Hello")
        );
        assert_eq!(keyword("", "Hello").as_deref(), Some("Hello"));
        assert_eq!(keyword("Adele", " "), None);
    }

    fn sung(lrc: &str, song: &str) -> Vec<String> {
        let encoded = base64::engine::general_purpose::STANDARD.encode(lrc);
        match decode_kugou_lrc(&encoded, song) {
            Some(Lyrics::Synced(lines)) => lines.into_iter().map(|line| line.text).collect(),
            other => panic!("expected synced lyrics, got {other:?}"),
        }
    }

    #[test]
    fn the_heading_and_credits_are_not_sung() {
        let lrc = "\u{feff}[ti:Song]\n[offset:0]\n\
            [00:00.00]Song (歌) (Remastered 2011) - Someone (某人)\n\
            [00:01.00]Lyrics by：A. Writer\n[00:02.00]Composed by：B. Writer/C. Writer\n\
            [00:02.50]Produced by：D\n[00:03.00]合声编写：E\n[00:03.50]录音工程：F（G Studio）\n\
            [00:04.00]词：H\n[00:10.00]First sung line\n[00:14.00]Second sung line";
        assert_eq!(
            sung(lrc, "Song Someone"),
            ["First sung line", "Second sung line"]
        );
        assert_eq!(
            sung(
                "[00:00.00]某人 - 歌\n[00:05.00]一二三\n[00:09.00]四五六",
                "歌 某人"
            ),
            ["一二三", "四五六"]
        );
    }

    #[test]
    fn a_first_line_that_is_sung_is_kept() {
        let lrc = "[00:01.00]La la - oh la\n[00:05.00]She said: stay\n[00:09.00]Song - Someone";
        assert_eq!(
            sung(lrc, "Song Someone"),
            ["La la - oh la", "She said: stay", "Song - Someone"]
        );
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
