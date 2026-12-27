//! MusicBrainz lookups: the page a track has there, found from what its
//! tags name. Daemon-side, because finding one leaves the machine.

use std::sync::OnceLock;
use std::time::Duration;

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use tokio::sync::Mutex;

pub(crate) const USER_AGENT: &str = concat!(
    "Kopuz/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/Kopuz-org/kopuz)"
);

const RATE_LIMIT_INTERVAL: Duration = Duration::from_millis(1100);

static MB_LAST_REQUEST: Mutex<Option<tokio::time::Instant>> = Mutex::const_new(None);

pub(crate) fn shared_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        utils::http::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| utils::http::client())
    })
}

/// Serialize all MusicBrainz WS/2 requests across the daemon to respect their
/// 1 req/s rate limit.
pub(crate) async fn wait_rate_limit() {
    let mut last = MB_LAST_REQUEST.lock().await;
    if let Some(at) = *last {
        tokio::time::sleep_until(at + RATE_LIMIT_INTERVAL).await;
    }
    *last = Some(tokio::time::Instant::now());
}

fn valid_mbid(id: &str) -> Option<&str> {
    let id = id.trim();
    uuid::Uuid::parse_str(id).ok().map(|_| id)
}

/// A shareable MusicBrainz page for a track: its release when the tags name
/// one, else the recording a search resolves to.
pub async fn track_page_url(release_id: Option<&str>, artist: &str, title: &str) -> Option<String> {
    if let Some(id) = release_id.and_then(valid_mbid) {
        return Some(format!("https://musicbrainz.org/release/{id}"));
    }

    let recording_id = search_recording_id(artist, title).await?;
    Some(format!("https://musicbrainz.org/recording/{recording_id}"))
}

/// The Lucene query naming one recording.
fn recording_query(artist: &str, title: &str) -> String {
    let mut query = format!("recording:\"{}\"", escape_lucene(title.trim()));
    let artist = artist.trim();
    if !artist.is_empty() {
        query.push_str(&format!(" AND artist:\"{}\"", escape_lucene(artist)));
    }
    query
}

fn escape_lucene(input: &str) -> String {
    input.replace('\\', "\\\\").replace('"', "\\\"")
}

pub async fn search_recording_id(artist: &str, title: &str) -> Option<String> {
    let title = title.trim();
    if title.is_empty() {
        return None;
    }

    let url = format!(
        "https://musicbrainz.org/ws/2/recording?query={}&fmt=json&limit=1",
        utf8_percent_encode(&recording_query(artist, title), NON_ALPHANUMERIC)
    );

    let json = get_json(&url, true).await.ok()?;
    json.get("recordings")?
        .as_array()?
        .first()?
        .get("id")?
        .as_str()
        .map(|s| s.to_string())
}

const SIMILAR_ALGORITHM: &str =
    "session_based_days_7500_session_300_contribution_5_threshold_10_limit_100_filter_True_skip_30";

async fn get_json(url: &str, rate_limited: bool) -> Result<serde_json::Value, String> {
    if rate_limited {
        wait_rate_limit().await;
    }
    if utils::http::offline() {
        return Err("offline mode is enabled".to_string());
    }
    let response = shared_client()
        .get(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.status().is_success() {
        return Err(format!("{url} answered {}", response.status()));
    }
    response.json().await.map_err(|error| error.to_string())
}

async fn artist_id(name: &str) -> Result<Option<String>, String> {
    let query = format!("artist:\"{}\"", escape_lucene(name.trim()));
    let url = format!(
        "https://musicbrainz.org/ws/2/artist/?query={}&fmt=json&limit=1",
        utf8_percent_encode(&query, NON_ALPHANUMERIC)
    );
    let json = get_json(&url, true).await?;
    Ok(json
        .get("artists")
        .and_then(|artists| artists.as_array()?.first().cloned())
        .filter(|artist| artist.get("score").and_then(|score| score.as_u64()) >= Some(90))
        .and_then(|artist| artist.get("id")?.as_str().map(str::to_string)))
}

pub async fn similar_artists(name: &str, limit: usize) -> Result<Vec<String>, String> {
    let Some(id) = artist_id(name).await? else {
        return Ok(Vec::new());
    };
    let url = format!(
        "https://labs.api.listenbrainz.org/similar-artists/json?artist_mbids={id}&algorithm={SIMILAR_ALGORITHM}"
    );
    let json = get_json(&url, false).await?;
    Ok(similar_names(&json, limit))
}

fn similar_names(json: &serde_json::Value, limit: usize) -> Vec<String> {
    json.as_array()
        .into_iter()
        .flatten()
        .filter_map(|artist| artist.get("name")?.as_str())
        .map(str::to_string)
        .take(limit)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn similar_artists_are_read_in_order_up_to_the_limit() {
        let json = serde_json::json!([
            {"artist_mbid": "a", "name": "Nirvana", "score": 8788},
            {"artist_mbid": "b", "name": "System of a Down", "score": 7783},
            {"artist_mbid": "c", "score": 7000},
            {"artist_mbid": "d", "name": "Red Hot Chili Peppers", "score": 7752}
        ]);
        assert_eq!(similar_names(&json, 2), ["Nirvana", "System of a Down"]);
        assert_eq!(
            similar_names(&serde_json::json!({}), 5),
            Vec::<String>::new()
        );
    }

    #[test]
    fn valid_mbid_accepts_uuid_and_rejects_path_injection() {
        let valid = "123e4567-e89b-12d3-a456-426614174000";
        assert_eq!(valid_mbid(valid), Some(valid));
        assert_eq!(valid_mbid(&format!("  {valid}  ")), Some(valid));
        assert_eq!(valid_mbid("../evil?x=1"), None);
        assert_eq!(valid_mbid("not-a-uuid"), None);
        assert_eq!(valid_mbid(""), None);
    }

    #[test]
    fn user_agent_references_current_repository() {
        assert!(USER_AGENT.contains("https://github.com/Kopuz-org/kopuz"));
    }

    #[tokio::test]
    #[ignore = "asks MusicBrainz and ListenBrainz; run by hand"]
    async fn live_similar_artists() {
        let found = similar_artists("Metallica", 5).await.expect("answer");
        assert_eq!(found.len(), 5, "{found:?}");
    }
}
