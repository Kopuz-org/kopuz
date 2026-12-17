use crate::audioscrobbler::{
    AuthTokenResponse, NowPlaying, Scrobble, SessionResponse, TrackMetadata, make_api_sig,
};

const API_URL: &str = "https://libre.fm/2.0/";

/// Libre.fm accepts a fixed client identifier without per-app registration.
pub const API_KEY: &str = "kopuz";
pub const API_SECRET: &str = "kopuz";

pub fn auth_url(api_key: &str, token: &str) -> String {
    format!("https://libre.fm/api/auth/?api_key={api_key}&token={token}")
}

pub async fn get_auth_token(api_key: &str) -> Result<String, reqwest::Error> {
    let client = utils::http::client();

    let resp = client
        .get(API_URL)
        .query(&[
            ("method", "auth.getToken"),
            ("api_key", api_key),
            ("format", "json"),
        ])
        .send()
        .await
        .map_err(reqwest::Error::without_url)?;

    resp.error_for_status_ref()
        .map_err(reqwest::Error::without_url)?;

    let body: AuthTokenResponse = resp.json().await.map_err(reqwest::Error::without_url)?;

    Ok(body.token)
}

pub async fn get_session_key(
    api_key: &str,
    api_secret: &str,
    token: &str,
) -> Result<String, reqwest::Error> {
    let client = utils::http::client();

    let params = [
        ("api_key", api_key),
        ("method", "auth.getSession"),
        ("token", token),
    ];

    let api_sig = make_api_sig(&params, api_secret);

    let resp = client
        .post(API_URL)
        .form(&[
            ("method", "auth.getSession"),
            ("api_key", api_key),
            ("token", token),
            ("api_sig", &api_sig),
            ("format", "json"),
        ])
        .send()
        .await?;

    resp.error_for_status_ref()?;

    let body: SessionResponse = resp.json().await?;

    Ok(body.session.key)
}

async fn submit_signed(
    api_key: &str,
    api_secret: &str,
    session_key: &str,
    method: &'static str,
    track_metadata: &TrackMetadata<'_>,
    timestamp: Option<&str>,
) -> Result<String, reqwest::Error> {
    let api_key = api_key.trim();
    let session_key = session_key.trim();
    let artist = track_metadata.artist_name.trim();
    let track = track_metadata.track_name.trim();
    let mut params: Vec<(&str, &str)> = vec![
        ("api_key", api_key),
        ("artist", artist),
        ("method", method),
        ("sk", session_key),
        ("track", track),
    ];
    if let Some(timestamp) = timestamp {
        params.push(("timestamp", timestamp));
    }
    if let Some(album) = track_metadata.release_name.map(str::trim)
        && !album.is_empty()
    {
        params.push(("album", album));
    }

    let api_sig = make_api_sig(&params, api_secret.trim());
    let mut form = params;
    form.push(("api_sig", &api_sig));
    let resp = utils::http::client()
        .post(format!("{API_URL}?format=json"))
        .form(&form)
        .send()
        .await?
        .error_for_status()?;
    resp.text().await
}

pub async fn submit_scrobble(
    api_key: &str,
    api_secret: &str,
    session_key: &str,
    scrobble: &Scrobble<'_>,
) -> Result<String, reqwest::Error> {
    let timestamp = scrobble.timestamp.to_string();
    submit_signed(
        api_key,
        api_secret,
        session_key,
        "track.scrobble",
        &scrobble.track_metadata,
        Some(&timestamp),
    )
    .await
}

pub async fn submit_now_playing(
    api_key: &str,
    api_secret: &str,
    session_key: &str,
    now_playing: &NowPlaying<'_>,
) -> Result<String, reqwest::Error> {
    submit_signed(
        api_key,
        api_secret,
        session_key,
        "track.updateNowPlaying",
        &now_playing.track_metadata,
        None,
    )
    .await
}

/// A scrobble listened to at `timestamp`, so a queued offline one keeps its
/// original time.
pub fn make_scrobble_at<'a>(
    artist: &'a str,
    track: &'a str,
    release: Option<&'a str>,
    timestamp: i64,
) -> Scrobble<'a> {
    Scrobble {
        timestamp,
        track_metadata: TrackMetadata {
            artist_name: artist,
            track_name: track,
            release_name: release.filter(|s| !s.is_empty()),
        },
    }
}

pub fn make_playing_now<'a>(
    artist: &'a str,
    track: &'a str,
    release: Option<&'a str>,
) -> NowPlaying<'a> {
    NowPlaying {
        track_metadata: TrackMetadata {
            artist_name: artist,
            track_name: track,
            release_name: release.filter(|s| !s.is_empty()),
        },
    }
}
