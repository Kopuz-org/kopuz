//! Unison (Better Lyrics community database): word- and syllable-timed TTML
//! (or LRC/plain) fetched anonymously from `https://unison.betterlyrics.org/lyrics`.

use std::time::{Duration, Instant};

use serde::Deserialize;

use super::{Lyrics, ProviderReach, apple_music, from_lrc, has_usable_line_timing};

const UNISON_URL: &str = "https://unison.betterlyrics.org/lyrics";
const UNISON_TIMEOUT: Duration = Duration::from_secs(6);

#[derive(Debug, Deserialize)]
struct UnisonResponse {
    #[serde(default)]
    success: bool,
    data: Option<UnisonData>,
}

#[derive(Debug, Deserialize)]
struct UnisonData {
    #[serde(default)]
    lyrics: Option<String>,
    #[serde(default)]
    format: Option<String>,
}

pub(super) async fn fetch_from_unison(
    artist: &str,
    title: &str,
    album: &str,
    duration_secs: u64,
    track_path: &str,
    reach: &ProviderReach,
) -> Option<Lyrics> {
    let started = Instant::now();
    // Fast path: YouTube Music video ID lookup when available.
    if let Some(video_id) = super::extract_server_id(track_path, "ytmusic:")
        && let Some(lyrics) = query_unison(&[("v", video_id.as_str())], reach).await
    {
        tracing::info!(
            target: "kopuz::lyrics",
            "unison video_id elapsed_ms={}",
            started.elapsed().as_millis()
        );
        return Some(lyrics);
    }

    let title = title.trim();
    let artist = artist.trim();
    if title.is_empty() || artist.is_empty() {
        return None;
    }

    let duration_str = duration_secs.to_string();
    let mut params: Vec<(&str, &str)> = vec![("song", title), ("artist", artist)];
    if duration_secs > 0 {
        params.push(("duration", &duration_str));
    }
    let album = album.trim();
    if !album.is_empty() {
        params.push(("album", album));
    }

    let result = query_unison(&params, reach).await;
    tracing::info!(
        target: "kopuz::lyrics",
        "unison metadata elapsed_ms={}",
        started.elapsed().as_millis()
    );
    result
}

async fn query_unison(params: &[(&str, &str)], reach: &ProviderReach) -> Option<Lyrics> {
    let response = utils::http::client()
        .get(UNISON_URL)
        .query(params)
        .timeout(UNISON_TIMEOUT)
        .send()
        .await
        .map_err(|error| {
            tracing::warn!(
                target: "kopuz::lyrics",
                "unison request failed={}",
                error.without_url()
            );
            reach.unreachable();
        })
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let parsed: UnisonResponse = response.json().await.ok()?;
    parse_unison_response(parsed)
}

fn parse_unison_response(resp: UnisonResponse) -> Option<Lyrics> {
    if !resp.success {
        return None;
    }
    let data = resp.data?;
    let raw = data.lyrics?;
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return None;
    }
    let is_ttml = data
        .format
        .as_deref()
        .is_some_and(|fmt| fmt.eq_ignore_ascii_case("ttml"))
        || trimmed.starts_with("<tt")
        || trimmed.starts_with("<?xml");
    if is_ttml {
        let lyrics = apple_music::parse_ttml(trimmed)?;
        if let Lyrics::Synced(ref lines) = lyrics
            && !has_usable_line_timing(lines)
        {
            return None;
        }
        return Some(lyrics);
    }
    from_lrc(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ttml_and_lrc_unison_payloads() {
        let lrc_resp = UnisonResponse {
            success: true,
            data: Some(UnisonData {
                lyrics: Some("[00:01.00]Hello\n[00:04.00]World".into()),
                format: Some("lrc".into()),
            }),
        };
        assert!(matches!(
            parse_unison_response(lrc_resp),
            Some(Lyrics::Synced(lines)) if lines.len() == 2
        ));

        let empty_resp = UnisonResponse {
            success: false,
            data: None,
        };
        assert!(parse_unison_response(empty_resp).is_none());
    }
}
