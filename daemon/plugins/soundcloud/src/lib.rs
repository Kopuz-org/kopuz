//! SoundCloud through the public `api-v2` web-player API. With no
//! registerable API key, the web player's `client_id` is lifted from its JS
//! bundles; a failed call forces one re-scrape. Sign-in happens in a browser
//! the host drives; the session only sees the OAuth token.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use kopuz_plugin_sdk::http::{Client, RequestBuilder};
use kopuz_plugin_sdk::{
    Album, ArtistCredit, AuthOutcome, Connection, LibrarySnapshot, PlaylistMeta, Result,
    SearchResults, Source, SourceError, StreamInfo, StreamQuality, Track, TrackPage,
};
use serde_json::Value;

/// SoundCloud's internal web-player API. Keyless apart from the scraped
/// `client_id` query param.
const API_V2: &str = "https://api-v2.soundcloud.com";

/// The public developer API host. Unlike `api-v2` it isn't behind DataDome, so
/// authenticated writes (like/unlike) go through here.
const API_V1: &str = "https://api.soundcloud.com";

/// The web player whose HTML/JS bundles carry the `client_id`.
const WEB_HOST: &str = "https://soundcloud.com";

/// Chrome-on-macOS UA. SoundCloud's api-v2 write endpoints (like/repost) 403 any
/// request that doesn't look like the web player, so every request carries it.
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
    AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";

pub struct SoundCloud {
    http: Client,
    /// OAuth token for the signed-in account; `None` = anonymous (search and
    /// play of public tracks still work with the scraped client id).
    token: Option<String>,
    client_id: RefCell<Option<String>>,
    user_id: RefCell<Option<String>>,
}

kopuz_plugin_sdk::export_source!(SoundCloud);

fn backend(message: impl Into<String>) -> SourceError {
    SourceError::Backend(message.into())
}

/// Read the value of an HTML `attr="…"` from a fragment, if present.
fn extract_attr<'a>(chunk: &'a str, attr: &str) -> Option<&'a str> {
    let key = format!("{attr}=\"");
    let start = chunk.find(&key)? + key.len();
    let rest = &chunk[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

/// Locate a `client_id` literal in a JS bundle. SoundCloud emits it as
/// `client_id:"…"` (and occasionally as a quoted JSON key); both are covered.
fn find_client_id(js: &str) -> Option<String> {
    for marker in ["client_id:\"", "\"client_id\":\"", "client_id=\""] {
        for (pos, _) in js.match_indices(marker) {
            let id: String = js[pos + marker.len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if id.len() >= 16 {
                return Some(id);
            }
        }
    }
    None
}

/// Bump a SoundCloud artwork URL (".../…-large.jpg", 100px) up to a
/// display-friendly 500px. The CDN honours the `-t500x500` size token.
fn upscale_artwork(url: &str) -> String {
    url.replace("-large.", "-t500x500.")
}

fn transcoding_protocol(tc: &Value) -> Option<&str> {
    tc.get("format")?.get("protocol")?.as_str()
}

fn transcoding_mime(tc: &Value) -> Option<&str> {
    tc.get("format")?.get("mime_type")?.as_str()
}

fn mime_essence(tc: &Value) -> Option<&str> {
    transcoding_mime(tc).map(|mime| mime.split(';').next().unwrap_or(mime).trim())
}

fn is_hls_aac(tc: &Value) -> bool {
    transcoding_protocol(tc) == Some("hls")
        && mime_essence(tc).is_some_and(|mime| mime.eq_ignore_ascii_case("audio/mp4"))
}

fn is_hls_mp3(tc: &Value) -> bool {
    transcoding_protocol(tc) == Some("hls")
        && mime_essence(tc).is_some_and(|mime| mime.eq_ignore_ascii_case("audio/mpeg"))
}

fn is_playable(tc: &Value) -> bool {
    transcoding_protocol(tc) == Some("progressive") || is_hls_aac(tc) || is_hls_mp3(tc)
}

fn stream_candidates(transcodings: &[Value]) -> Vec<(&str, bool)> {
    let mut candidates = Vec::new();
    for (pred, hls) in [
        (is_hls_aac as fn(&Value) -> bool, true),
        (
            |tc: &Value| transcoding_protocol(tc) == Some("progressive"),
            false,
        ),
        (is_hls_mp3 as fn(&Value) -> bool, true),
    ] {
        if let Some(url) = transcodings
            .iter()
            .find(|tc| pred(tc))
            .and_then(|tc| tc.get("url")?.as_str())
        {
            candidates.push((url, hls));
        }
    }
    candidates
}

fn hydrate_playlist_tracks<F>(json: &Value, mut fetch_chunk: F) -> Result<Vec<Track>>
where
    F: FnMut(&[u64]) -> Result<Value>,
{
    let mut ids: Vec<u64> = Vec::new();
    let mut by_id: HashMap<u64, Track> = HashMap::new();
    let mut missing: Vec<u64> = Vec::new();
    let mut queued_missing: HashSet<u64> = HashSet::new();

    for item in json
        .get("tracks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(id) = item.get("id").and_then(Value::as_u64) else {
            continue;
        };
        ids.push(id);
        if by_id.contains_key(&id) {
            continue;
        }
        if let Some(track) = parse_track(item) {
            by_id.insert(id, track);
        } else if queued_missing.insert(id) {
            missing.push(id);
        }
    }

    for chunk in missing.chunks(50) {
        let items = fetch_chunk(chunk)?;
        for item in items.as_array().into_iter().flatten() {
            if let Some(id) = item.get("id").and_then(Value::as_u64)
                && let Some(track) = parse_track(item)
            {
                by_id.insert(id, track);
            }
        }
    }

    Ok(ids.iter().filter_map(|id| by_id.get(id).cloned()).collect())
}

const MAX_PLAYLIST_PAGES: usize = 100;

fn parse_playlist_page(json: &Value) -> (Vec<PlaylistMeta>, Option<String>) {
    let playlists = json
        .get("collection")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|playlist| {
            let id = playlist.get("id").and_then(Value::as_u64)?;
            Some(PlaylistMeta {
                id: id.to_string(),
                name: playlist
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                image_tag: playlist
                    .get("artwork_url")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(upscale_artwork),
            })
        })
        .collect();
    (playlists, next_href(json))
}

fn collect_playlist_pages<F>(max_pages: usize, mut fetch_page: F) -> Result<Vec<PlaylistMeta>>
where
    F: FnMut(Option<&str>) -> Result<Value>,
{
    let mut out = Vec::new();
    let mut cursor: Option<String> = None;
    let mut seen_cursors = HashSet::new();
    for _ in 0..max_pages {
        let json = fetch_page(cursor.as_deref())?;
        let (playlists, next) = parse_playlist_page(&json);
        out.extend(playlists);
        match next {
            None => return Ok(out),
            Some(next) if seen_cursors.insert(next.clone()) => cursor = Some(next),
            Some(_) => {
                return Err(backend("SoundCloud playlists pagination repeated a cursor"));
            }
        }
    }
    Err(backend(
        "SoundCloud playlists pagination exceeded page limit; refusing partial result",
    ))
}

fn collect_playlist_groups<F>(
    playlists: Vec<PlaylistMeta>,
    mut fetch_entries: F,
) -> Result<Vec<(PlaylistMeta, Vec<Track>)>>
where
    F: FnMut(&str) -> Result<Vec<Track>>,
{
    let mut playlist_groups = Vec::with_capacity(playlists.len());
    for playlist in playlists {
        let entries = fetch_entries(&playlist.id)?;
        playlist_groups.push((playlist, entries));
    }
    Ok(playlist_groups)
}

fn build_library_snapshot(
    liked_tracks: Vec<Track>,
    playlist_groups: Vec<(PlaylistMeta, Vec<Track>)>,
) -> LibrarySnapshot {
    let mut tracks: Vec<Track> = Vec::new();
    let mut track_index: HashMap<String, usize> = HashMap::new();
    let mut albums: Vec<Album> = Vec::new();
    let mut seen_albums: HashSet<String> = HashSet::new();

    for track in liked_tracks {
        if !track_index.contains_key(&track.item_id) {
            track_index.insert(track.item_id.clone(), tracks.len());
            tracks.push(track);
        }
    }

    for (meta, entries) in playlist_groups {
        let mut lead_index: Option<usize> = None;
        for mut track in entries {
            let idx = if let Some(&idx) = track_index.get(&track.item_id) {
                if tracks[idx].album_id.is_empty() {
                    tracks[idx].album_id = meta.id.clone();
                    tracks[idx].album = meta.name.clone();
                }
                idx
            } else {
                if track.album_id.is_empty() {
                    track.album_id = meta.id.clone();
                    track.album = meta.name.clone();
                }
                let idx = tracks.len();
                track_index.insert(track.item_id.clone(), idx);
                tracks.push(track);
                idx
            };
            if lead_index.is_none() && tracks[idx].album_id == meta.id {
                lead_index = Some(idx);
            }
        }
        if let Some(idx) = lead_index
            && seen_albums.insert(meta.id.clone())
        {
            let lead = &tracks[idx];
            let artist_id = lead.credits.first().and_then(|credit| credit.id.clone());
            let cover = meta.image_tag.clone().or_else(|| lead.cover.clone());
            albums.push(Album {
                id: meta.id.clone(),
                title: meta.name.clone(),
                artist: lead.artist.clone(),
                genre: String::new(),
                year: 0,
                cover,
                artist_id,
            });
        }
    }

    LibrarySnapshot {
        albums,
        tracks,
        artists: Vec::new(),
    }
}

fn parse_track(item: &Value) -> Option<Track> {
    let track_id = item.get("id").and_then(Value::as_u64)?;
    let playable = item
        .get("media")
        .and_then(|m| m.get("transcodings"))
        .and_then(Value::as_array)
        .is_some_and(|arr| arr.iter().any(is_playable));
    if !playable {
        return None;
    }

    let title = item
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let user = item.get("user");
    let artist = user
        .and_then(|u| u.get("username"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    // SoundCloud has no artist entity; the uploader is it.
    let artist_id = user
        .and_then(|u| u.get("id"))
        .and_then(Value::as_u64)
        .map(|id| id.to_string());
    let artwork = item
        .get("artwork_url")
        .and_then(Value::as_str)
        .or_else(|| user?.get("avatar_url")?.as_str())
        .filter(|s| !s.is_empty())
        .map(upscale_artwork);
    let duration = item
        .get("full_duration")
        .and_then(Value::as_u64)
        .or_else(|| item.get("duration").and_then(Value::as_u64))
        .map(|ms| ms / 1000)
        .unwrap_or(0);

    Some(Track {
        item_id: track_id.to_string(),
        cover: artwork,
        title,
        duration_secs: duration,
        credits: match (artist.is_empty(), artist_id) {
            (true, _) => Vec::new(),
            (false, Some(id)) => vec![ArtistCredit::linked(&artist, id)],
            (false, None) => vec![ArtistCredit::unlinked(&artist)],
        },
        artists: if artist.is_empty() {
            Vec::new()
        } else {
            vec![artist.clone()]
        },
        artist,
        ..Track::default()
    })
}

fn next_href(json: &Value) -> Option<String> {
    json.get("next_href")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

impl SoundCloud {
    fn get(&self, url: &str) -> RequestBuilder {
        let request = self.http.get(url);
        match self.token.as_deref() {
            Some(token) => request.header("Authorization", format!("OAuth {token}")),
            None => request,
        }
    }

    fn json(&self, request: RequestBuilder, what: &str) -> Result<Value> {
        let response = request.send()?;
        if !response.is_success() {
            return Err(SourceError::from_status(response.status(), what));
        }
        response
            .json()
            .map_err(|error| backend(format!("{what}: {error}")))
    }

    fn token(&self) -> Result<&str> {
        self.token.as_deref().ok_or(SourceError::Auth)
    }

    /// The web player's `client_id`, scraped on first use or when `force` is
    /// set after a call failed with the old one.
    fn client_id(&self, force: bool) -> Result<String> {
        if !force && let Some(id) = self.client_id.borrow().as_ref() {
            return Ok(id.clone());
        }
        let id = self.scrape_client_id()?;
        *self.client_id.borrow_mut() = Some(id.clone());
        Ok(id)
    }

    /// The homepage references a handful of `*.sndcdn.com/assets/*.js` chunks;
    /// the id lives in one of them, usually a later one, so they are scanned
    /// newest-first.
    fn scrape_client_id(&self) -> Result<String> {
        let response = self.http.get(WEB_HOST).send()?;
        if !response.is_success() {
            // Homepage requests are unauthenticated; a 403/429 here is not an expired user token.
            return Err(backend(format!(
                "SoundCloud homepage returned HTTP {}",
                response.status()
            )));
        }
        let html = response.text();
        let scripts: Vec<&str> = html
            .split("<script")
            .filter_map(|chunk| extract_attr(chunk, "src"))
            .filter(|src| src.contains("sndcdn.com/assets/") && src.ends_with(".js"))
            .collect();
        for src in scripts.iter().rev() {
            if let Ok(response) = self.http.get(src).send()
                && let Some(id) = find_client_id(&response.text())
            {
                return Ok(id);
            }
        }
        Err(backend(
            "SoundCloud: couldn't extract a client_id from the web player",
        ))
    }

    /// Run `call` with the cached client id, and once more with a fresh one if
    /// it fails: the id rotating is the usual reason.
    fn with_client_id<T>(&self, call: impl Fn(&str) -> Result<T>) -> Result<T> {
        match call(&self.client_id(false)?) {
            Ok(value) => Ok(value),
            Err(SourceError::Connectivity) => Err(SourceError::Connectivity),
            Err(_) => call(&self.client_id(true)?),
        }
    }

    fn me(&self) -> Result<Value> {
        self.token()?;
        self.with_client_id(|cid| {
            self.json(
                self.get(&format!("{API_V2}/me"))
                    .query(&[("client_id", cid)]),
                "SoundCloud profile",
            )
        })
    }

    fn signed_in_user(&self) -> Result<String> {
        if let Some(id) = self.user_id.borrow().as_ref() {
            return Ok(id.clone());
        }
        let id = self
            .me()?
            .get("id")
            .and_then(Value::as_u64)
            .map(|id| id.to_string())
            .ok_or_else(|| backend("SoundCloud: couldn't resolve the signed-in user id"))?;
        *self.user_id.borrow_mut() = Some(id.clone());
        Ok(id)
    }

    /// Exchange a transcoding URL for its time-limited CDN media URL (a direct
    /// MP3 for progressive, or an `.m3u8` playlist for HLS).
    fn resolve_media_url(&self, transcoding_url: &str, track_auth: Option<&str>) -> Result<String> {
        self.with_client_id(|cid| {
            let mut request = self.get(transcoding_url).query(&[("client_id", cid)]);
            if let Some(auth) = track_auth {
                request = request.query(&[("track_authorization", auth)]);
            }
            self.json(request, "SoundCloud stream resolve")?
                .get("url")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .ok_or_else(|| backend("SoundCloud returned no stream URL for this track"))
        })
    }

    fn collect_liked_tracks(&self) -> Result<Vec<Track>> {
        const MAX_FAVORITES_PAGES: usize = 100;
        if self.token.is_none() {
            return Ok(Vec::new());
        }
        let mut tracks = Vec::new();
        let mut cursor: Option<String> = None;
        let mut seen_cursors = HashSet::new();
        for _ in 0..MAX_FAVORITES_PAGES {
            let page = self.fetch_favorites_page(cursor.as_deref())?;
            tracks.extend(page.tracks);
            match page.next {
                None => return Ok(tracks),
                Some(next) if seen_cursors.insert(next.clone()) => cursor = Some(next),
                Some(_) => {
                    return Err(backend("SoundCloud likes pagination repeated a cursor"));
                }
            }
        }
        Err(backend(
            "SoundCloud likes pagination exceeded page limit; refusing partial result",
        ))
    }

    fn collect_all_playlists(&self) -> Result<Vec<PlaylistMeta>> {
        if self.token.is_none() {
            return Ok(Vec::new());
        }
        let user_id = self.signed_in_user()?;
        collect_playlist_pages(MAX_PLAYLIST_PAGES, |cursor| {
            match cursor {
            None => self.with_client_id(|cid| {
                let url = format!(
                    "{API_V2}/users/{user_id}/playlists?client_id={cid}&limit=50&linked_partitioning=1"
                );
                self.json(self.get(&url), "SoundCloud playlists")
            }),
            Some(url) => self.with_client_id(|cid| {
                let next = attach_client_id(url, cid);
                self.json(self.get(&next), "SoundCloud playlists")
            }),
        }
        })
    }
}

impl Source for SoundCloud {
    fn open(connection: Connection) -> Self {
        Self {
            http: Client::new()
                .with_timeout(Duration::from_secs(15))
                .with_header("User-Agent", USER_AGENT),
            token: (!connection.token.is_empty()).then_some(connection.token),
            client_id: RefCell::new(None),
            user_id: RefCell::new((!connection.user_id.is_empty()).then_some(connection.user_id)),
        }
    }

    fn validate(&self) -> AuthOutcome {
        if self.token.is_none() {
            // Anonymous mode is always usable (public search and play).
            return AuthOutcome::Valid;
        }
        match self.me() {
            Ok(_) => AuthOutcome::Valid,
            Err(SourceError::Auth) => AuthOutcome::Expired,
            Err(_) => AuthOutcome::Unreachable,
        }
    }

    fn user_id(&self) -> Result<Option<String>> {
        if self.token.is_none() {
            return Ok(None);
        }
        self.signed_in_user().map(Some)
    }

    fn search(&self, query: &str) -> Result<SearchResults> {
        if query.trim().is_empty() {
            return Ok(SearchResults {
                tracks: Vec::new(),
                albums: Vec::new(),
            });
        }
        let response = self.with_client_id(|cid| {
            self.json(
                self.http.get(format!("{API_V2}/search/tracks")).query(&[
                    ("q", query),
                    ("client_id", cid),
                    ("limit", "50"),
                ]),
                "SoundCloud search",
            )
        })?;
        let mut seen = HashSet::new();
        let tracks = response
            .get("collection")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|item| item.get("kind").and_then(Value::as_str) == Some("track"))
            .filter_map(parse_track)
            .filter(|track| seen.insert(track.item_id.clone()))
            .collect();
        Ok(SearchResults {
            tracks,
            albums: Vec::new(),
        })
    }

    fn fetch_library(&self) -> Result<LibrarySnapshot> {
        if self.token.is_none() {
            return Ok(LibrarySnapshot {
                albums: Vec::new(),
                tracks: Vec::new(),
                artists: Vec::new(),
            });
        }
        let liked_tracks = self.collect_liked_tracks()?;
        let playlists = self.collect_all_playlists()?;
        let playlist_groups =
            collect_playlist_groups(playlists, |id| self.fetch_playlist_entries(id))?;
        Ok(build_library_snapshot(liked_tracks, playlist_groups))
    }

    /// Prefers the AAC HLS stream a Go+ session exposes, and falls back to the
    /// progressive MP3 every track has when that cannot be resolved.
    fn resolve_stream(&self, item_id: &str, _: StreamQuality) -> Result<StreamInfo> {
        let track = self.with_client_id(|cid| {
            self.json(
                self.get(&format!("{API_V2}/tracks/{item_id}"))
                    .query(&[("client_id", cid)]),
                "SoundCloud lookup",
            )
        })?;
        let transcodings = track
            .get("media")
            .and_then(|m| m.get("transcodings"))
            .and_then(Value::as_array)
            .ok_or_else(|| backend("SoundCloud track exposes no media transcodings"))?;
        let track_auth = track.get("track_authorization").and_then(Value::as_str);

        let candidates = stream_candidates(transcodings);
        if candidates.is_empty() {
            return Err(backend("SoundCloud track has no playable stream"));
        }
        let mut last_error = None;
        for (url, hls) in candidates {
            match self.resolve_media_url(url, track_auth) {
                Ok(media) => {
                    return Ok(StreamInfo {
                        hls,
                        ..StreamInfo::url(media)
                    });
                }
                Err(error) => {
                    kopuz_plugin_sdk::warn!("SoundCloud stream resolve failed: {error}");
                    last_error = Some(error);
                }
            }
        }
        Err(last_error.unwrap_or_else(|| backend("SoundCloud track has no playable stream")))
    }

    fn fetch_favorites(&self) -> Result<Vec<String>> {
        Ok(self
            .collect_liked_tracks()?
            .into_iter()
            .map(|track| track.item_id)
            .collect())
    }

    /// The `/me/likes/tracks` route 404s, so the web player's
    /// `/users/{id}/track_likes` is walked instead.
    fn fetch_favorites_page(&self, cursor: Option<&str>) -> Result<TrackPage> {
        if self.token.is_none() {
            return Ok(TrackPage::last(Vec::new()));
        }
        let json = match cursor {
            Some(cursor) => self.with_client_id(|cid| {
                let url = attach_client_id(cursor, cid);
                self.json(self.get(&url), "SoundCloud likes")
            })?,
            None => {
                let user_id = self.signed_in_user()?;
                self.with_client_id(|cid| {
                    let url = format!(
                        "{API_V2}/users/{user_id}/track_likes?client_id={cid}&limit=200&linked_partitioning=1"
                    );
                    self.json(self.get(&url), "SoundCloud likes")
                })?
            }
        };
        let tracks = json
            .get("collection")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            // Each entry is `{created_at, kind:"like", track:{…}}`.
            .map(|item| item.get("track").unwrap_or(item))
            .filter_map(parse_track)
            .collect();
        Ok(TrackPage {
            tracks,
            next: next_href(&json),
            basis: None,
        })
    }

    /// Through the public `api.soundcloud.com` endpoint, which unlike `api-v2`
    /// is not behind DataDome, so the OAuth token alone authorizes the write.
    fn push_favorite(&self, item_id: &str, on: bool) -> Result<()> {
        let token = self.token()?;
        let url = format!("{API_V1}/likes/tracks/{item_id}");
        let request = if on {
            self.http.post(url)
        } else {
            self.http.delete(url)
        };
        let response = request
            .header("Accept", "application/json; charset=utf-8")
            .header("Authorization", format!("OAuth {token}"))
            .send()?;
        if response.is_success() {
            Ok(())
        } else {
            Err(SourceError::from_status(
                response.status(),
                "SoundCloud like",
            ))
        }
    }

    /// `/me/playlists` 404s like `/me/likes/tracks`; the web player reads a
    /// user's playlists from `/users/{id}/playlists`.
    fn fetch_playlists(&self) -> Result<Vec<PlaylistMeta>> {
        self.collect_all_playlists()
    }

    /// SoundCloud returns most entries as bare `{id}` stubs, so the ids are
    /// collected in order and hydrated through `/tracks?ids=`, 50 at a time.
    fn fetch_playlist_entries(&self, playlist_id: &str) -> Result<Vec<Track>> {
        if self.token.is_none() {
            return Ok(Vec::new());
        }
        let json = self.with_client_id(|cid| {
            self.json(
                self.get(&format!("{API_V2}/playlists/{playlist_id}"))
                    .query(&[("client_id", cid)]),
                "SoundCloud playlist",
            )
        })?;
        hydrate_playlist_tracks(&json, |chunk| {
            let joined = chunk
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(",");
            self.with_client_id(|cid| {
                self.json(
                    self.get(&format!("{API_V2}/tracks"))
                        .query(&[("ids", joined.as_str()), ("client_id", cid)]),
                    "SoundCloud tracks",
                )
            })
        })
    }
}

/// Ensure `url` carries `client_id={cid}`, replacing any stale `client_id` query parameter.
fn attach_client_id(url: &str, cid: &str) -> String {
    match url.split_once('?') {
        Some((base, query)) => {
            let mut pairs: Vec<&str> = query
                .split('&')
                .filter(|pair| !pair.is_empty() && !pair.starts_with("client_id="))
                .collect();
            let cid_param = format!("client_id={cid}");
            pairs.push(&cid_param);
            format!("{base}?{}", pairs.join("&"))
        }
        None => format!("{url}?client_id={cid}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attach_client_id_adds_or_replaces_query_param() {
        assert_eq!(
            attach_client_id(
                "https://api-v2.soundcloud.com/users/1/track_likes?offset=abc&limit=200",
                "cid123"
            ),
            "https://api-v2.soundcloud.com/users/1/track_likes?offset=abc&limit=200&client_id=cid123"
        );
        assert_eq!(
            attach_client_id(
                "https://api-v2.soundcloud.com/users/1/playlists?client_id=old&offset=2",
                "newcid"
            ),
            "https://api-v2.soundcloud.com/users/1/playlists?offset=2&client_id=newcid"
        );
        assert_eq!(
            attach_client_id("https://api-v2.soundcloud.com/next", "cid"),
            "https://api-v2.soundcloud.com/next?client_id=cid"
        );
    }

    #[test]
    fn find_client_id_from_bundle_forms() {
        assert_eq!(
            find_client_id(r#"foo,client_id:"abcdefghij0123456789",bar"#).as_deref(),
            Some("abcdefghij0123456789")
        );
        assert_eq!(
            find_client_id(r#"{"client_id":"ABCDEFGHIJ0123456789"}"#).as_deref(),
            Some("ABCDEFGHIJ0123456789")
        );
        assert_eq!(find_client_id(r#"client_id:"short""#), None);
        assert_eq!(find_client_id("no id here"), None);
    }

    #[test]
    fn extract_attr_reads_src() {
        let chunk = r#" crossorigin src="https://a-v2.sndcdn.com/assets/0-abc.js"></script>"#;
        assert_eq!(
            extract_attr(chunk, "src"),
            Some("https://a-v2.sndcdn.com/assets/0-abc.js")
        );
        assert_eq!(extract_attr("<div>", "src"), None);
    }

    #[test]
    fn upscale_artwork_swaps_size_token() {
        assert_eq!(
            upscale_artwork("https://i1.sndcdn.com/artworks-xyz-large.jpg"),
            "https://i1.sndcdn.com/artworks-xyz-t500x500.jpg"
        );
        assert_eq!(upscale_artwork("https://x/y.png"), "https://x/y.png");
    }

    #[test]
    fn parse_track_requires_a_playable_transcoding() {
        let mpegurl_only = serde_json::json!({
            "id": 1, "title": "t", "kind": "track",
            "user": {"username": "u"},
            "media": {"transcodings": [{"url": "x", "format": {"protocol": "hls", "mime_type": "audio/mpegurl"}}]}
        });
        assert!(parse_track(&mpegurl_only).is_none());

        // What api-v2 search answers for "snowgrave": AAC HLS only, no progressive.
        let aac_hls = serde_json::json!({
            "id": 7, "title": "SNOWGRAVE", "kind": "track",
            "user": {"username": "u"},
            "media": {"transcodings": [
                {"url": "x", "format": {"protocol": "hls", "mime_type": "audio/mp4; codecs=\"mp4a.40.2\""}},
                {"url": "y", "format": {"protocol": "hls", "mime_type": "audio/mpegurl"}}
            ]}
        });
        assert_eq!(
            parse_track(&aac_hls).map(|track| track.title),
            Some("SNOWGRAVE".to_string())
        );

        let ok = serde_json::json!({
            "id": 42, "title": "Song", "kind": "track",
            "duration": 215000,
            "artwork_url": "https://i1.sndcdn.com/artworks-z-large.jpg",
            "user": {"username": "Artist", "id": 9},
            "media": {"transcodings": [{"url": "x", "format": {"protocol": "progressive"}}]}
        });
        let track = parse_track(&ok).expect("progressive track parses");
        assert_eq!(track.title, "Song");
        assert_eq!(track.artist, "Artist");
        assert_eq!(track.duration_secs, 215);
        assert_eq!(track.item_id, "42");
        assert_eq!(track.credits, [ArtistCredit::linked("Artist", "9")]);
        assert!(
            track
                .cover
                .as_deref()
                .is_some_and(|c| c.contains("t500x500"))
        );
    }

    #[test]
    fn parse_track_and_stream_candidates_support_hls_mp3() {
        let hls_mp3 = serde_json::json!({
            "id": 99,
            "title": "MP3 HLS Only",
            "kind": "track",
            "user": {"username": "Uploader", "id": 5},
            "media": {"transcodings": [
                {"url": "https://cdn/hls-mp3", "format": {"protocol": "hls", "mime_type": "audio/mpeg"}},
                {"url": "https://cdn/mpegurl", "format": {"protocol": "hls", "mime_type": "audio/mpegurl"}}
            ]}
        });
        let parsed = parse_track(&hls_mp3).expect("hls audio/mpeg parses");
        assert_eq!(parsed.item_id, "99");
        assert_eq!(parsed.title, "MP3 HLS Only");

        let transcodings = hls_mp3["media"]["transcodings"].as_array().unwrap();
        assert_eq!(
            stream_candidates(transcodings),
            vec![("https://cdn/hls-mp3", true)]
        );

        let all_three = vec![
            serde_json::json!({"url": "https://cdn/hls-mp3", "format": {"protocol": "hls", "mime_type": "audio/mpeg"}}),
            serde_json::json!({"url": "https://cdn/prog", "format": {"protocol": "progressive", "mime_type": "audio/mpeg"}}),
            serde_json::json!({"url": "https://cdn/hls-aac", "format": {"protocol": "hls", "mime_type": "audio/mp4; codecs=\"mp4a.40.2\""}}),
        ];
        assert_eq!(
            stream_candidates(&all_three),
            vec![
                ("https://cdn/hls-aac", true),
                ("https://cdn/prog", false),
                ("https://cdn/hls-mp3", true),
            ]
        );
    }

    #[test]
    fn hydrate_playlist_tracks_preserves_order_and_propagates_errors() {
        let playlist_json = serde_json::json!({
            "tracks": [
                {
                    "id": 1,
                    "title": "Already Full",
                    "user": {"username": "A", "id": 10},
                    "media": {"transcodings": [{"url": "x", "format": {"protocol": "progressive"}}]}
                },
                {"id": 2},
                {"id": 3}
            ]
        });

        let mut fetched_chunks: Vec<Vec<u64>> = Vec::new();
        let tracks = hydrate_playlist_tracks(&playlist_json, |chunk| {
            fetched_chunks.push(chunk.to_vec());
            Ok(serde_json::json!([
                {
                    "id": 3,
                    "title": "Third",
                    "user": {"username": "C", "id": 30},
                    "media": {"transcodings": [{"url": "z", "format": {"protocol": "hls", "mime_type": "audio/mpeg"}}]}
                },
                {
                    "id": 2,
                    "title": "Second",
                    "user": {"username": "B", "id": 20},
                    "media": {"transcodings": [{"url": "y", "format": {"protocol": "progressive"}}]}
                }
            ]))
        })
        .expect("hydrated");

        assert_eq!(fetched_chunks, vec![vec![2, 3]]);
        assert_eq!(
            tracks
                .iter()
                .map(|t| t.item_id.as_str())
                .collect::<Vec<_>>(),
            vec!["1", "2", "3"]
        );

        let err = hydrate_playlist_tracks(&playlist_json, |_| Err(SourceError::Auth))
            .expect_err("auth error propagates");
        assert_eq!(err, SourceError::Auth);
    }

    #[test]
    fn build_library_snapshot_deduplicates_liked_and_playlist_tracks() {
        let make_track = |id: &str, title: &str, artist: &str| Track {
            item_id: id.into(),
            title: title.into(),
            artist: artist.into(),
            artists: vec![artist.into()],
            credits: vec![ArtistCredit::linked(artist, format!("u-{id}"))],
            cover: Some(format!("https://img/{id}.jpg")),
            ..Track::default()
        };

        let liked = vec![
            make_track("1", "Liked Only", "A"),
            make_track("2", "Shared", "B"),
        ];
        let playlists = vec![(
            PlaylistMeta {
                id: "pl-1".into(),
                name: "Favorites Mix".into(),
                image_tag: Some("https://img/pl.jpg".into()),
            },
            vec![
                make_track("2", "Shared", "B"),
                make_track("3", "Playlist Only", "C"),
            ],
        )];

        let snapshot = build_library_snapshot(liked, playlists);
        assert_eq!(
            snapshot
                .tracks
                .iter()
                .map(|t| t.item_id.as_str())
                .collect::<Vec<_>>(),
            vec!["1", "2", "3"]
        );
        assert_eq!(snapshot.tracks[1].album_id, "pl-1");
        assert_eq!(snapshot.tracks[2].album_id, "pl-1");
        assert_eq!(snapshot.albums.len(), 1);
        assert_eq!(snapshot.albums[0].id, "pl-1");
        assert_eq!(snapshot.albums[0].title, "Favorites Mix");
        assert_eq!(
            snapshot.albums[0].cover.as_deref(),
            Some("https://img/pl.jpg")
        );
    }

    #[test]
    fn build_library_snapshot_skips_empty_albums_when_all_tracks_already_claimed() {
        let make_track = |id: &str, title: &str, artist: &str| Track {
            item_id: id.into(),
            title: title.into(),
            artist: artist.into(),
            artists: vec![artist.into()],
            credits: vec![ArtistCredit::linked(artist, format!("u-{id}"))],
            cover: Some(format!("https://img/{id}.jpg")),
            ..Track::default()
        };

        let playlists = vec![
            (
                PlaylistMeta {
                    id: "pl-1".into(),
                    name: "First".into(),
                    image_tag: Some("https://img/pl-1.jpg".into()),
                },
                vec![make_track("1", "One", "A"), make_track("2", "Two", "B")],
            ),
            (
                PlaylistMeta {
                    id: "pl-2".into(),
                    name: "Duplicate Tracks".into(),
                    image_tag: Some("https://img/pl-2.jpg".into()),
                },
                vec![make_track("1", "One", "A"), make_track("2", "Two", "B")],
            ),
            (
                PlaylistMeta {
                    id: "pl-3".into(),
                    name: "Partial Overlap".into(),
                    image_tag: None,
                },
                vec![make_track("1", "One", "A"), make_track("3", "Three", "C")],
            ),
        ];

        let snapshot = build_library_snapshot(Vec::new(), playlists);
        assert_eq!(
            snapshot
                .albums
                .iter()
                .map(|album| album.id.as_str())
                .collect::<Vec<_>>(),
            vec!["pl-1", "pl-3"]
        );
        assert_eq!(snapshot.albums[1].artist, "C");
        assert_eq!(
            snapshot.albums[1].cover.as_deref(),
            Some("https://img/3.jpg")
        );
    }

    #[test]
    fn collect_playlist_pages_rejects_repeated_cursor_and_page_cap() {
        let pages = [
            serde_json::json!({
                "collection": [{"id": 1, "title": "First"}],
                "next_href": "https://api-v2.soundcloud.com/users/1/playlists?offset=2"
            }),
            serde_json::json!({
                "collection": [{"id": 2, "title": "Second"}],
                "next_href": null
            }),
        ];
        let mut idx = 0;
        let all = collect_playlist_pages(5, |_| {
            let page = pages[idx].clone();
            idx += 1;
            Ok(page)
        })
        .expect("complete playlist listing succeeds");
        assert_eq!(
            all.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            vec!["1", "2"]
        );

        let repeated = collect_playlist_pages(5, |_| {
            Ok(serde_json::json!({
                "collection": [{"id": 1, "title": "Loop"}],
                "next_href": "https://api-v2.soundcloud.com/users/1/playlists?offset=same"
            }))
        })
        .expect_err("repeated cursor must fail");
        assert!(matches!(repeated, SourceError::Backend(msg) if msg.contains("repeated a cursor")));

        let mut page_num = 0usize;
        let capped = collect_playlist_pages(2, |_| {
            page_num += 1;
            Ok(serde_json::json!({
                "collection": [{"id": page_num as u64, "title": "Page"}],
                "next_href": format!("https://api-v2.soundcloud.com/users/1/playlists?offset={page_num}")
            }))
        })
        .expect_err("page cap must fail instead of truncating");
        assert!(matches!(capped, SourceError::Backend(msg) if msg.contains("page limit")));
    }

    #[test]
    fn collect_playlist_groups_propagates_backend_errors() {
        let playlists = vec![
            PlaylistMeta {
                id: "pl-ok".into(),
                name: "OK".into(),
                image_tag: None,
            },
            PlaylistMeta {
                id: "pl-500".into(),
                name: "Transient Error".into(),
                image_tag: None,
            },
        ];

        let err = collect_playlist_groups(playlists, |id| match id {
            "pl-ok" => Ok(Vec::new()),
            _ => Err(SourceError::Backend(
                "SoundCloud playlist failed: HTTP 500".into(),
            )),
        })
        .expect_err("backend failure must propagate");
        assert_eq!(
            err,
            SourceError::Backend("SoundCloud playlist failed: HTTP 500".into())
        );
    }
}
