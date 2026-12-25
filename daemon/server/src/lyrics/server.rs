use serde::Deserialize;

use super::LyricLine;
use super::{
    Lyrics, ProviderReach, SERVER_LYRICS_TIMEOUT, has_usable_line_timing, lrc::parse_lrc,
    lrc_has_usable_timing,
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct JellyfinLyricsResponse {
    #[serde(default)]
    lyrics: Vec<JellyfinLyricLine>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct JellyfinLyricLine {
    text: String,
    start: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct SubsonicSongLyricsEnvelope {
    #[serde(rename = "subsonic-response")]
    response: SubsonicSongLyricsResponse,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubsonicSongLyricsResponse {
    status: String,
    #[serde(default)]
    lyrics_list: Option<SubsonicLyricsList>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubsonicLyricsList {
    #[serde(default)]
    structured_lyrics: Vec<SubsonicStructuredLyric>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubsonicStructuredLyric {
    synced: bool,
    #[serde(default)]
    line: Vec<SubsonicLyricLine>,
}

#[derive(Debug, Deserialize)]
struct SubsonicLyricLine {
    #[serde(default)]
    start: Option<i64>,
    value: String,
}

#[derive(Debug, Deserialize)]
struct SubsonicPlainLyricsEnvelope {
    #[serde(rename = "subsonic-response")]
    response: SubsonicPlainLyricsResponse,
}

#[derive(Debug, Deserialize)]
struct SubsonicPlainLyricsResponse {
    status: String,
    #[serde(default)]
    lyrics: Option<SubsonicPlainLyricsData>,
}

#[derive(Debug, Deserialize)]
struct SubsonicPlainLyricsData {
    #[serde(default)]
    value: String,
}

fn offline_blocks_url(url: &str) -> bool {
    if !utils::http::offline() {
        return false;
    }
    !reqwest::Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(utils::http::local_host))
        .unwrap_or(false)
}

pub(super) async fn fetch_jellyfin_lyrics(
    item_id: &str,
    server_url: &str,
    token: &str,
    reach: &ProviderReach,
) -> Option<Lyrics> {
    if offline_blocks_url(server_url) {
        return None;
    }
    let url = format!(
        "{}/Items/{}/Lyrics",
        server_url.trim_end_matches('/'),
        urlencoding::encode(item_id)
    );
    let client = super::shared_http();
    let resp = client
        .get(&url)
        .header(
            "Authorization",
            crate::jellyfin::authorization_header("kopuz", Some(token)),
        )
        .timeout(SERVER_LYRICS_TIMEOUT)
        .send()
        .await
        .map_err(|_| reach.unreachable())
        .ok()?;

    if !super::check_provider_status(resp.status(), reach) {
        return None;
    }

    let data: JellyfinLyricsResponse = resp.json().await.ok()?;
    if data.lyrics.is_empty() {
        return None;
    }

    let has_timestamps = data.lyrics.iter().any(|l| l.start.is_some());
    if has_timestamps {
        let mut lines: Vec<LyricLine> = data
            .lyrics
            .iter()
            .filter(|l| !l.text.trim().is_empty())
            .filter_map(|l| {
                l.start.map(|ticks| LyricLine {
                    start_time: ticks as f64 / 10_000_000.0,
                    end_time: None,
                    text: l.text.clone(),
                    chunks: Vec::new(),
                    parent_line_index: None,
                    background: false,
                    opposite_turn: false,
                })
            })
            .collect();
        lines.sort_by(|a, b| {
            a.start_time
                .partial_cmp(&b.start_time)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        if has_usable_line_timing(&lines) {
            return Some(Lyrics::Synced(lines));
        }
    }

    let text: String = data
        .lyrics
        .iter()
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    if !text.trim().is_empty() {
        Some(Lyrics::Plain(text))
    } else {
        None
    }
}

pub(super) async fn fetch_subsonic_lyrics(
    song_id: &str,
    server_url: &str,
    username: &str,
    password: &str,
    artist: &str,
    title: &str,
    reach: &ProviderReach,
) -> Option<Lyrics> {
    if offline_blocks_url(server_url) {
        return None;
    }
    let base_url = server_url.trim_end_matches('/');
    let client = super::shared_http();
    let salt = crate::subsonic::random_salt();
    let token = format!("{:x}", md5::compute(format!("{password}{salt}")));

    if let Some(lyrics) =
        subsonic_get_by_id(client, base_url, username, &token, &salt, song_id, reach).await
    {
        return Some(lyrics);
    }

    subsonic_get_by_title(
        client, base_url, username, &token, &salt, artist, title, reach,
    )
    .await
}

async fn subsonic_get_by_id(
    client: &reqwest::Client,
    base_url: &str,
    username: &str,
    token: &str,
    salt: &str,
    song_id: &str,
    reach: &ProviderReach,
) -> Option<Lyrics> {
    let url = format!("{}/rest/getLyricsBySongId.view", base_url);
    let params = [
        ("u", username),
        ("t", token),
        ("s", salt),
        ("v", "1.16.1"),
        ("c", "kopuz"),
        ("f", "json"),
        ("id", song_id),
    ];

    let resp = client
        .get(&url)
        .query(&params)
        .timeout(SERVER_LYRICS_TIMEOUT)
        .send()
        .await
        .map_err(|_| reach.unreachable())
        .ok()?;
    if !super::check_provider_status(resp.status(), reach) {
        return None;
    }

    let data: SubsonicSongLyricsEnvelope = resp.json().await.ok()?;
    if !data.response.status.eq_ignore_ascii_case("ok") {
        return None;
    }

    select_subsonic_structured_lyrics(data.response.lyrics_list?.structured_lyrics)
}

fn select_subsonic_structured_lyrics(entries: Vec<SubsonicStructuredLyric>) -> Option<Lyrics> {
    let mut plain_fallback: Option<String> = None;
    for structured in entries {
        if structured.synced {
            let mut lines: Vec<LyricLine> = structured
                .line
                .iter()
                .filter(|l| !l.value.trim().is_empty())
                .filter_map(|l| {
                    l.start.map(|ms| LyricLine {
                        start_time: ms as f64 / 1000.0,
                        end_time: None,
                        text: l.value.clone(),
                        chunks: Vec::new(),
                        parent_line_index: None,
                        background: false,
                        opposite_turn: false,
                    })
                })
                .collect();
            lines.sort_by(|a, b| {
                a.start_time
                    .partial_cmp(&b.start_time)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            if has_usable_line_timing(&lines) {
                return Some(Lyrics::Synced(lines));
            }
        }
        if plain_fallback.is_none() {
            let text: String = structured
                .line
                .iter()
                .map(|l| l.value.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            if !text.trim().is_empty() {
                plain_fallback = Some(text);
            }
        }
    }
    plain_fallback.map(Lyrics::Plain)
}

async fn subsonic_get_by_title(
    client: &reqwest::Client,
    base_url: &str,
    username: &str,
    token: &str,
    salt: &str,
    artist: &str,
    title: &str,
    reach: &ProviderReach,
) -> Option<Lyrics> {
    let url = format!("{}/rest/getLyrics.view", base_url);
    let params = [
        ("u", username),
        ("t", token),
        ("s", salt),
        ("v", "1.16.1"),
        ("c", "kopuz"),
        ("f", "json"),
        ("artist", artist),
        ("title", title),
    ];

    let resp = client
        .get(&url)
        .query(&params)
        .timeout(SERVER_LYRICS_TIMEOUT)
        .send()
        .await
        .map_err(|_| reach.unreachable())
        .ok()?;
    if !super::check_provider_status(resp.status(), reach) {
        return None;
    }

    let data: SubsonicPlainLyricsEnvelope = resp.json().await.ok()?;
    if !data.response.status.eq_ignore_ascii_case("ok") {
        return None;
    }

    let value = data.response.lyrics?.value;
    if value.trim().is_empty() {
        return None;
    }

    let parsed = if lrc_has_usable_timing(&value) {
        parse_lrc(&value)
    } else {
        Vec::new()
    };
    if has_usable_line_timing(&parsed) {
        Some(Lyrics::Synced(parsed))
    } else {
        Some(Lyrics::Plain(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subsonic_structured_lyrics_prefers_synced_entry_over_earlier_plain_entry() {
        let entries = vec![
            SubsonicStructuredLyric {
                synced: false,
                line: vec![SubsonicLyricLine {
                    start: None,
                    value: "Plain first".into(),
                }],
            },
            SubsonicStructuredLyric {
                synced: true,
                line: vec![
                    SubsonicLyricLine {
                        start: Some(1000),
                        value: "Synced one".into(),
                    },
                    SubsonicLyricLine {
                        start: Some(2500),
                        value: "Synced two".into(),
                    },
                ],
            },
        ];
        let Lyrics::Synced(lines) =
            select_subsonic_structured_lyrics(entries).expect("synced lyrics")
        else {
            panic!("expected synced lyrics");
        };
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "Synced one");
        assert!((lines[1].start_time - 2.5).abs() < 1e-6);
    }
}
