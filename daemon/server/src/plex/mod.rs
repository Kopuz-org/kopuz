//! Plex Media Server client.

use std::collections::HashMap;
use std::time::Duration;

use config::MusicService;
use reader::{Album, ArtistCredit, Track, TrackId};
use serde_json::Value;

use crate::source::SourceError;

/// `type` values of a section listing.
const ARTISTS: u8 = 8;
const ALBUMS: u8 = 9;
const TRACKS: u8 = 10;

/// How many items one listing request asks for, so no answer takes a server long to begin.
const PAGE: usize = 1000;

/// A client that gives up on a server which accepts but never answers.
fn http_client() -> reqwest::Client {
    utils::http::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
        .unwrap_or_else(|_| utils::http::client())
}

/// Everything the music sections of a server hold.
#[derive(Default)]
pub struct PlexLibrary {
    pub albums: Vec<Album>,
    pub tracks: Vec<Track>,
    /// Each artist and the stored reference of its photo.
    pub artists: Vec<(ArtistCredit, Option<String>)>,
}

pub struct PlexClient {
    http: reqwest::Client,
    base_url: String,
    token: String,
}

fn text<'a>(item: &'a Value, key: &str) -> Option<&'a str> {
    item.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

/// An unsigned server-relative cover ref, so `X-Plex-Token` is never persisted in SQLite.
fn cover_ref(path: &str) -> Option<String> {
    (path.starts_with('/') && !path.starts_with("//")).then(|| format!("plex:{path}"))
}

/// Library artists by folded name; two of the same name have no id.
fn artist_ids(artists: &[(ArtistCredit, Option<String>)]) -> HashMap<String, Option<String>> {
    let mut ids = HashMap::new();
    for (artist, _) in artists {
        ids.entry(utils::artist::normalize_artist_key(&artist.name))
            .and_modify(|id| *id = None)
            .or_insert_with(|| artist.id.clone());
    }
    ids
}

fn parse_artist(item: &Value) -> Option<(ArtistCredit, Option<String>)> {
    let artist = ArtistCredit::linked(text(item, "title")?, text(item, "ratingKey")?);
    Some((artist, text(item, "thumb").and_then(cover_ref)))
}

fn parse_album(item: &Value) -> Option<Album> {
    let genres: Vec<&str> = item
        .get("Genre")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|genre| text(genre, "tag"))
        .collect();
    Some(Album {
        id: format!("plex:{}", text(item, "ratingKey")?),
        title: text(item, "title").unwrap_or("Unknown").to_string(),
        artist: text(item, "parentTitle").unwrap_or_default().to_string(),
        genre: genres.join(", "),
        year: item
            .get("year")
            .and_then(Value::as_u64)
            .and_then(|year| u16::try_from(year).ok())
            .unwrap_or(0),
        cover_path: text(item, "thumb").and_then(cover_ref).map(Into::into),
        manual_cover: false,
        artist_id: text(item, "parentRatingKey").map(String::from),
        artist_key: None,
    })
}

fn parse_track(
    item: &Value,
    server_id: &str,
    artist_ids: &HashMap<String, Option<String>>,
) -> Option<Track> {
    // Without a media part there is nothing to stream.
    item.pointer("/Media/0/Part/0/key")
        .and_then(Value::as_str)?;
    let rating_key = text(item, "ratingKey")?;
    let album_artist = text(item, "grandparentTitle");
    let artist = text(item, "originalTitle")
        .or(album_artist)
        .unwrap_or("Unknown Artist");
    let same = |other: &str| {
        utils::artist::normalize_artist_key(other) == utils::artist::normalize_artist_key(artist)
    };
    // `grandparentRatingKey` is the album's artist, who need not be the one the track names.
    let credit = match (album_artist, text(item, "grandparentRatingKey")) {
        (Some(name), Some(id)) if same(name) => ArtistCredit::linked(name, id),
        _ => match artist_ids.get(&utils::artist::normalize_artist_key(artist)) {
            Some(Some(id)) => ArtistCredit::linked(artist, id),
            _ => ArtistCredit::unlinked(artist),
        },
    };
    Some(Track {
        id: TrackId::Server {
            service: MusicService::Plex,
            // The rating key outlives a change of the file, and downloads of every source share one table.
            item_id: format!("{server_id}-{rating_key}"),
        },
        cover: text(item, "thumb")
            .or_else(|| text(item, "parentThumb"))
            .and_then(cover_ref),
        album_id: text(item, "parentRatingKey")
            .map(|id| format!("plex:{id}"))
            .unwrap_or_default(),
        title: text(item, "title").unwrap_or("Unknown").to_string(),
        artist: artist.to_string(),
        album: text(item, "parentTitle").unwrap_or_default().to_string(),
        duration: item.get("duration").and_then(Value::as_u64).unwrap_or(0) / 1000,
        // A listing does not say either.
        khz: 0,
        bit_depth: 0,
        bitrate: item
            .pointer("/Media/0/bitrate")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(u64::from(u16::MAX)) as u16,
        bpm: None,
        track_number: item.get("index").and_then(Value::as_u64).map(|n| n as u32),
        disc_number: item
            .get("parentIndex")
            .and_then(Value::as_u64)
            .map(|n| n as u32),
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        credits: vec![credit],
        artists: vec![artist.to_string()],
        replay_gain: config::ReplayGainInfo::default(),
        explicit: false,
        plays: None,
        counterpart: None,
    })
}

impl PlexClient {
    pub fn new(base_url: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            http: http_client(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            token: token.into().trim().to_string(),
        }
    }

    async fn get_json(&self, path: &str) -> Result<Value, SourceError> {
        let url = format!("{}{path}", self.base_url);
        let resp = self
            .http
            .get(&url)
            .header("X-Plex-Token", &self.token)
            .header("Accept", "application/json")
            .header("X-Plex-Product", "Kopuz")
            .send()
            .await
            .map_err(SourceError::from_request)?;
        if !resp.status().is_success() {
            return Err(SourceError::from_status(resp.status(), path));
        }
        resp.json().await.map_err(SourceError::from_request)
    }

    /// Check the token and return the server's `machineIdentifier`. The root, not `/identity`, which answers without a token.
    pub async fn ping(&self) -> Result<String, SourceError> {
        let val = self.get_json("/").await?;
        val.get("MediaContainer")
            .and_then(|root| text(root, "machineIdentifier"))
            .map(str::to_string)
            .ok_or_else(|| SourceError::Backend("this is not a Plex server".into()))
    }

    /// Discover music library section keys (`type == "artist"`).
    pub async fn music_sections(&self) -> Result<Vec<String>, SourceError> {
        let val = self.get_json("/library/sections").await?;
        Ok(val
            .pointer("/MediaContainer/Directory")
            .and_then(Value::as_array)
            .map(|dirs| {
                dirs.iter()
                    .filter(|d| d.get("type").and_then(Value::as_str) == Some("artist"))
                    .filter_map(|d| d.get("key").and_then(Value::as_str).map(String::from))
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Every item of `kind` in a library section.
    async fn section_items(&self, section: &str, kind: u8) -> Result<Vec<Value>, SourceError> {
        let mut items = Vec::new();
        loop {
            let mut val = self
                .get_json(&format!(
                    "/library/sections/{section}/all?type={kind}\
                     &X-Plex-Container-Start={}&X-Plex-Container-Size={PAGE}",
                    items.len()
                ))
                .await?;
            // A server that ignored the page answered with everything and no total.
            let total = val
                .pointer("/MediaContainer/totalSize")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let page = match val.pointer_mut("/MediaContainer/Metadata") {
                Some(Value::Array(page)) => std::mem::take(page),
                _ => Vec::new(),
            };
            let last = page.is_empty();
            items.extend(page);
            if last || items.len() as u64 >= total {
                return Ok(items);
            }
        }
    }

    /// Fetch the artists, albums and tracks of every music library section.
    pub async fn library(&self) -> Result<PlexLibrary, SourceError> {
        let server_id = self.ping().await?;
        let mut library = PlexLibrary::default();
        let mut tracks = Vec::new();
        for section in self.music_sections().await? {
            let artists = self.section_items(&section, ARTISTS).await?;
            library
                .artists
                .extend(artists.iter().filter_map(parse_artist));
            let albums = self.section_items(&section, ALBUMS).await?;
            library.albums.extend(albums.iter().filter_map(parse_album));
            tracks.extend(self.section_items(&section, TRACKS).await?);
        }
        let artist_ids = artist_ids(&library.artists);
        library.tracks = tracks
            .iter()
            .filter_map(|item| parse_track(item, &server_id, &artist_ids))
            .collect();
        Ok(library)
    }

    /// Search tracks and albums across the Plex server (`/hubs/search`).
    pub async fn search(&self, query: &str) -> Result<(Vec<Track>, Vec<Album>), SourceError> {
        let path = format!("/hubs/search?query={}&limit=30", urlencoding::encode(query));
        let (server_id, val) = tokio::try_join!(self.ping(), self.get_json(&path))?;
        let hubs = val.pointer("/MediaContainer/Hub").and_then(Value::as_array);
        let items = |kind: &'static str| {
            hubs.into_iter()
                .flatten()
                .filter(move |hub| text(hub, "type") == Some(kind))
                .filter_map(|hub| hub.get("Metadata").and_then(Value::as_array))
                .flatten()
        };
        Ok((
            items("track")
                .filter_map(|item| parse_track(item, &server_id, &HashMap::new()))
                .collect(),
            items("album").filter_map(parse_album).collect(),
        ))
    }

    /// Direct-play stream URL for a track, by the media part it has right now.
    pub async fn track_stream_url(&self, item_id: &str) -> Result<String, SourceError> {
        let rating_key = item_id.rsplit('-').next().unwrap_or(item_id);
        let val = self
            .get_json(&format!(
                "/library/metadata/{}",
                urlencoding::encode(rating_key)
            ))
            .await?;
        val.pointer("/MediaContainer/Metadata/0/Media/0/Part/0/key")
            .and_then(Value::as_str)
            .map(|part| self.stream_url(part))
            .ok_or_else(|| SourceError::Backend("the track has no media file".into()))
    }

    /// Direct-play stream URL for a Plex media part key.
    fn stream_url(&self, part: &str) -> String {
        format!("{}{part}?X-Plex-Token={}", self.base_url, self.token)
    }
}

/// Signs in with a plex.tv PIN and answers with the token the server itself takes.
pub mod signin {
    use std::time::{Duration, Instant};

    use serde_json::Value;

    const PINS_URL: &str = "https://plex.tv/api/v2/pins";
    const AUTH_BASE: &str = "https://app.plex.tv/auth#?";
    const RESOURCES_URL: &str = "https://plex.tv/api/v2/resources";

    #[cfg(not(target_os = "android"))]
    pub async fn launch_signin_and_extract(
        server_url: &str,
        client_id: &str,
        timeout: Duration,
    ) -> Result<String, String> {
        authorize_with(server_url, client_id, timeout, |url| {
            crate::open_url::open_url(url)
                .map_err(|err| format!("couldn't open the browser: {err}"))
        })
        .await
    }

    pub async fn authorize_with(
        server_url: &str,
        client_id: &str,
        timeout: Duration,
        open: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<String, String> {
        let http = super::http_client();
        let resp = http
            .post(PINS_URL)
            .query(&[("strong", "true")])
            .header("Accept", "application/json")
            .header("X-Plex-Product", "Kopuz")
            .header("X-Plex-Client-Identifier", client_id)
            .header("X-Plex-Platform", std::env::consts::OS)
            .header("X-Plex-Device", "Kopuz")
            .send()
            .await
            .map_err(|e| format!("plex PIN request failed: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("plex PIN request failed: HTTP {}", resp.status()));
        }
        let val: Value = resp
            .json()
            .await
            .map_err(|e| format!("invalid plex PIN response: {e}"))?;
        let pin_id = val
            .get("id")
            .and_then(Value::as_u64)
            .ok_or_else(|| "plex PIN response missing id".to_string())?;
        let code = val
            .get("code")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "plex PIN response missing code".to_string())?
            .to_string();

        let auth_url = format!(
            "{AUTH_BASE}clientID={}&code={}&context%5Bdevice%5D%5Bproduct%5D=Kopuz",
            urlencoding::encode(client_id),
            urlencoding::encode(&code),
        );
        open(&auth_url)?;

        let deadline = Instant::now() + timeout;
        let poll_url = format!("{PINS_URL}/{pin_id}");
        loop {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            if Instant::now() > deadline {
                return Err(format!(
                    "Plex sign-in timed out after {}s. Complete the sign-in in your browser and try again.",
                    timeout.as_secs()
                ));
            }
            let Ok(reply) = http
                .get(&poll_url)
                .query(&[("code", code.as_str())])
                .header("Accept", "application/json")
                .header("X-Plex-Product", "Kopuz")
                .header("X-Plex-Client-Identifier", client_id)
                .send()
                .await
            else {
                continue;
            };
            if !reply.status().is_success() {
                continue;
            }
            let Ok(body) = reply.json::<Value>().await else {
                continue;
            };
            if let Some(token) = body
                .get("authToken")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|t| !t.is_empty())
            {
                return Ok(server_token(&http, server_url, client_id, token)
                    .await
                    .unwrap_or_else(|| token.to_string()));
            }
        }
    }

    /// The token of `server_url` for this account: a server someone else shared takes only the one plex.tv lists for it.
    async fn server_token(
        http: &reqwest::Client,
        server_url: &str,
        client_id: &str,
        account_token: &str,
    ) -> Option<String> {
        let json = async |request: reqwest::RequestBuilder| -> Result<Value, reqwest::Error> {
            request
                .header("Accept", "application/json")
                .send()
                .await?
                .error_for_status()?
                .json()
                .await
        };
        let failed = |error: reqwest::Error| {
            tracing::warn!(error = %error.without_url(), "could not look up the Plex server's own token");
        };
        let identity = format!("{}/identity", server_url.trim_end_matches('/'));
        let identity = json(http.get(identity)).await.map_err(failed).ok()?;
        let machine_id = identity
            .pointer("/MediaContainer/machineIdentifier")?
            .as_str()?;
        let resources = json(
            http.get(RESOURCES_URL)
                .query(&[("includeHttps", "1")])
                .header("X-Plex-Product", "Kopuz")
                .header("X-Plex-Client-Identifier", client_id)
                .header("X-Plex-Token", account_token),
        )
        .await
        .map_err(failed)
        .ok()?;
        access_token(&resources, machine_id)
    }

    pub(super) fn access_token(resources: &Value, machine_id: &str) -> Option<String> {
        resources
            .as_array()?
            .iter()
            .find(|resource| super::text(resource, "clientIdentifier") == Some(machine_id))
            .and_then(|resource| super::text(resource, "accessToken"))
            .map(str::to_string)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    use super::*;

    /// A server answering each path with what `reply` makes of it, and the paths it was asked for.
    async fn fake_server(reply: fn(&str) -> Value) -> (PlexClient, Arc<Mutex<Vec<String>>>) {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let requests = Arc::clone(&seen);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buffer = vec![0u8; 4096];
                let read = stream.read(&mut buffer).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]).into_owned();
                let path = request.split_whitespace().nth(1).unwrap_or_default();
                requests.lock().unwrap().push(path.to_string());
                let body = reply(path).to_string();
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes()).await;
            }
        });
        (PlexClient::new(format!("http://{address}/"), "tok"), seen)
    }

    #[tokio::test]
    async fn an_address_that_is_not_plex_is_refused() {
        let (client, _) = fake_server(|_| serde_json::json!({ "name": "router" })).await;
        assert!(matches!(client.ping().await, Err(SourceError::Backend(_))));
    }

    fn track_item(original: Value, album_artist: &str) -> Value {
        serde_json::json!({
            "ratingKey": "4201",
            "title": "Paranoid Android",
            "originalTitle": original,
            "grandparentTitle": album_artist,
            "grandparentRatingKey": "900",
            "parentTitle": "OK Computer",
            "parentRatingKey": "901",
            "thumb": "/library/metadata/901/thumb/1",
            "duration": 383000,
            "index": 2,
            "parentIndex": 1,
            "Media": [{ "bitrate": 1024, "Part": [{ "key": "/library/parts/77/1690000000/file.flac" }] }]
        })
    }

    /// A film section and a music one that hands out a track per page.
    fn plex_reply(path: &str) -> Value {
        let metadata = |items: Value, total: u64| serde_json::json!({ "MediaContainer": { "totalSize": total, "Metadata": items } });
        let track = |key: &str| {
            let mut item = track_item(Value::Null, "Radiohead");
            item["ratingKey"] = key.into();
            item
        };
        let album = serde_json::json!({ "ratingKey": "901", "title": "OK Computer" });
        if path == "/" {
            return serde_json::json!({ "MediaContainer": { "machineIdentifier": "machine" } });
        }
        if path == "/library/sections" {
            return serde_json::json!({ "MediaContainer": { "Directory": [
                { "type": "movie", "key": "1" },
                { "type": "artist", "key": "3" }
            ] } });
        }
        if path.starts_with("/hubs/search?") {
            return serde_json::json!({ "MediaContainer": { "Hub": [
                { "type": "artist", "Metadata": [{ "ratingKey": "900", "title": "Radiohead" }] },
                { "type": "track", "Metadata": [track("1")] },
                { "type": "album", "Metadata": [album] }
            ] } });
        }
        if path.starts_with("/library/metadata/") {
            return metadata(serde_json::json!([track("1")]), 1);
        }
        if path.contains("type=10&") {
            return match path.contains("X-Plex-Container-Start=0&") {
                true => metadata(serde_json::json!([track("1")]), 2),
                false => metadata(serde_json::json!([track("2")]), 2),
            };
        }
        if path.contains("type=9&") {
            return metadata(serde_json::json!([album]), 1);
        }
        metadata(serde_json::json!([]), 0)
    }

    #[tokio::test]
    async fn a_library_holds_every_page_of_the_music_sections_only() {
        let (client, seen) = fake_server(plex_reply).await;
        let library = client.library().await.expect("library");
        let keys: Vec<_> = library.tracks.iter().map(|track| track.id.key()).collect();
        assert_eq!(keys, ["machine-1", "machine-2"]);
        assert_eq!(library.albums.len(), 1);
        let seen = seen.lock().unwrap();
        assert!(!seen.iter().any(|path| path.contains("/sections/1/")));
    }

    #[tokio::test]
    async fn a_search_answers_tracks_and_albums() {
        let (client, _) = fake_server(plex_reply).await;
        let (tracks, albums) = client.search("ok computer").await.expect("search");
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].id.key(), "machine-1");
        assert_eq!(albums.len(), 1);
        assert_eq!(albums[0].id, "plex:901");
    }

    #[tokio::test]
    async fn a_track_streams_the_part_it_has_now() {
        let (client, seen) = fake_server(plex_reply).await;
        let url = client.track_stream_url("machine-1").await.expect("url");
        assert!(url.ends_with("/library/parts/77/1690000000/file.flac?X-Plex-Token=tok"));
        assert_eq!(*seen.lock().unwrap(), ["/library/metadata/1"]);
    }

    #[test]
    fn a_track_is_known_by_its_rating_key() {
        let item = track_item(Value::Null, "Radiohead");
        let track = parse_track(&item, "machine", &HashMap::new()).expect("track");
        assert_eq!(track.title, "Paranoid Android");
        assert_eq!(track.id.key(), "machine-4201");
        assert_eq!(
            track.cover.as_deref(),
            Some("plex:/library/metadata/901/thumb/1")
        );
        assert_eq!((track.bitrate, track.khz, track.bit_depth), (1024, 0, 0));
    }

    #[test]
    fn a_guest_never_takes_the_album_artists_id() {
        let known = artist_ids(&[
            (ArtistCredit::linked("Guest", "7"), None),
            (ArtistCredit::linked("Twin", "8"), None),
            (ArtistCredit::linked("twin", "9"), None),
        ]);
        for (original, name, id) in [
            (Value::Null, "Radiohead", Some("900")),
            ("".into(), "Radiohead", Some("900")),
            ("radiohead".into(), "Radiohead", Some("900")),
            ("Someone Else".into(), "Someone Else", None),
            ("Guest".into(), "Guest", Some("7")),
            ("Twin".into(), "Twin", None),
        ] {
            let item = track_item(original, "Radiohead");
            let track = parse_track(&item, "machine", &known).expect("track");
            let credit = &track.credits[0];
            assert_eq!((credit.name.as_str(), credit.id.as_deref()), (name, id));
        }
    }

    #[test]
    fn an_album_keeps_its_own_artist_year_and_genres() {
        let album = parse_album(&serde_json::json!({
            "ratingKey": "901",
            "title": "Hits",
            "parentTitle": "Various Artists",
            "parentRatingKey": "1",
            "year": 2001,
            "thumb": "/library/metadata/901/thumb/2",
            "Genre": [{ "tag": "Rock" }, { "tag": "Pop" }]
        }))
        .expect("album");
        assert_eq!(album.id, "plex:901");
        assert_eq!(album.artist, "Various Artists");
        assert_eq!(album.artist_id.as_deref(), Some("1"));
        assert_eq!((album.year, album.genre.as_str()), (2001, "Rock, Pop"));
    }

    #[test]
    fn a_shared_server_signs_in_with_its_own_token() {
        let resources = serde_json::json!([
            { "clientIdentifier": "mine", "accessToken": "a", "owned": true },
            { "clientIdentifier": "shared", "accessToken": "b", "owned": false },
            { "clientIdentifier": "phone", "accessToken": null }
        ]);
        let token = |machine_id| signin::access_token(&resources, machine_id);
        assert_eq!(token("shared").as_deref(), Some("b"));
        assert_eq!(token("phone"), None);
        assert_eq!(token("unknown"), None);
    }
}
