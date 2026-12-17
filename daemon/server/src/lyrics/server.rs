use serde::Deserialize;
use serde::de::DeserializeOwned;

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

/// Timed lines when their timing is usable, otherwise the joined text.
fn lyrics_from_entries(entries: &[(Option<i64>, &str)], ticks_per_sec: f64) -> Option<Lyrics> {
    let mut lines: Vec<LyricLine> = entries
        .iter()
        .filter(|(_, text)| !text.trim().is_empty())
        .filter_map(|(start, text)| {
            start.map(|ticks| LyricLine {
                start_time: ticks as f64 / ticks_per_sec,
                end_time: None,
                text: (*text).to_string(),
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

    let text = entries
        .iter()
        .map(|(_, text)| *text)
        .collect::<Vec<_>>()
        .join("\n");
    (!text.trim().is_empty()).then_some(Lyrics::Plain(text))
}

pub(super) async fn fetch_jellyfin_lyrics(
    item_id: &str,
    server_url: &str,
    token: &str,
    reach: &ProviderReach,
) -> Option<Lyrics> {
    let url = format!(
        "{}/Items/{}/Lyrics",
        server_url.trim_end_matches('/'),
        item_id
    );
    let client = utils::http::client();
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

    if !resp.status().is_success() {
        return None;
    }

    let data: JellyfinLyricsResponse = resp.json().await.ok()?;
    if data.lyrics.is_empty() {
        return None;
    }

    let entries: Vec<(Option<i64>, &str)> = data
        .lyrics
        .iter()
        .map(|line| (line.start, line.text.as_str()))
        .collect();
    lyrics_from_entries(&entries, 10_000_000.0)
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
    let base_url = server_url.trim_end_matches('/');
    let client = utils::http::client();
    let auth = crate::subsonic::auth_params(username, password);

    if let Some(lyrics) = subsonic_get_by_id(&client, base_url, &auth, song_id, reach).await {
        return Some(lyrics);
    }

    subsonic_get_by_title(&client, base_url, &auth, artist, title, reach).await
}

async fn subsonic_get<T: DeserializeOwned>(
    client: &reqwest::Client,
    base_url: &str,
    endpoint: &str,
    params: &[(String, String)],
    reach: &ProviderReach,
) -> Option<T> {
    let url = format!("{base_url}/rest/{endpoint}");
    let resp = client
        .get(&url)
        .query(params)
        .timeout(SERVER_LYRICS_TIMEOUT)
        .send()
        .await
        .map_err(|_| reach.unreachable())
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json().await.ok()
}

async fn subsonic_get_by_id(
    client: &reqwest::Client,
    base_url: &str,
    auth: &[(String, String)],
    song_id: &str,
    reach: &ProviderReach,
) -> Option<Lyrics> {
    let mut params = auth.to_vec();
    params.push(("id".to_string(), song_id.to_string()));

    let data: SubsonicSongLyricsEnvelope =
        subsonic_get(client, base_url, "getLyricsBySongId.view", &params, reach).await?;
    if !data.response.status.eq_ignore_ascii_case("ok") {
        return None;
    }

    let structured = data
        .response
        .lyrics_list?
        .structured_lyrics
        .into_iter()
        .next()?;
    let entries: Vec<(Option<i64>, &str)> = structured
        .line
        .iter()
        .map(|line| {
            let start = structured.synced.then_some(line.start).flatten();
            (start, line.value.as_str())
        })
        .collect();
    lyrics_from_entries(&entries, 1000.0)
}

async fn subsonic_get_by_title(
    client: &reqwest::Client,
    base_url: &str,
    auth: &[(String, String)],
    artist: &str,
    title: &str,
    reach: &ProviderReach,
) -> Option<Lyrics> {
    let mut params = auth.to_vec();
    params.push(("artist".to_string(), artist.to_string()));
    params.push(("title".to_string(), title.to_string()));

    let data: SubsonicPlainLyricsEnvelope =
        subsonic_get(client, base_url, "getLyrics.view", &params, reach).await?;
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
