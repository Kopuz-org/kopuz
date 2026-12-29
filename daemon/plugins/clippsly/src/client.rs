use std::collections::HashSet;
use std::time::Duration;

use kopuz_plugin_sdk::SourceError;
use kopuz_plugin_sdk::http::{Client, RequestBuilder};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use url::Url;

use crate::tags::{Cover, Tags};

pub const MAX_UPLOAD_BYTES: usize = 500 * 1024 * 1024;

/// Tracks per library page.
const PAGE: usize = 200;

pub struct ClippslyClient {
    http: Client,
    base: Url,
    password: String,
}

#[derive(Deserialize)]
pub struct Account {
    pub id: u64,
}

#[derive(Debug, Deserialize)]
pub struct Track {
    #[serde(alias = "track_id")]
    pub id: u64,
    pub title: String,
    pub artist: String,
    pub genre: Option<String>,
    pub cover_art: Option<String>,
    pub duration_seconds: Option<f64>,
    pub album_id: Option<u64>,
    pub album_title: Option<String>,
    pub track_position: Option<u32>,
    pub is_explicit: Option<bool>,
    /// Unix seconds.
    pub release_date: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct Playlist {
    #[serde(alias = "id")]
    pub playlist_id: u64,
    #[serde(alias = "name")]
    pub playlist_name: String,
}

#[derive(Debug, Deserialize)]
pub struct AlbumRow {
    pub id: u64,
    pub title: String,
    pub artist: Option<String>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct StorageQuota {
    pub used_bytes: u64,
    pub quota_bytes: u64,
    pub quota_remaining_bytes: u64,
}

#[derive(Deserialize)]
pub struct Stream {
    pub url: String,
    pub direct_url: Option<String>,
    pub token: Option<String>,
    pub bitrate: Option<u32>,
    pub duration_seconds: Option<f64>,
}

fn malformed() -> SourceError {
    SourceError::Backend("Clippsly returned an invalid response".into())
}

fn decode<T: DeserializeOwned>(value: Value) -> Result<T, SourceError> {
    serde_json::from_value(value).map_err(|_| malformed())
}

fn field<T: DeserializeOwned>(mut value: Value, key: &str) -> Result<T, SourceError> {
    decode(value.get_mut(key).ok_or_else(malformed)?.take())
}

fn item_id(value: &str) -> Result<u64, SourceError> {
    value
        .parse()
        .map_err(|_| SourceError::InvalidInput("invalid Clippsly item id".into()))
}

pub fn validate_upload(filename: &str, length: usize) -> Result<(), SourceError> {
    if filename.is_empty() || filename.contains(['/', '\\', '\r', '\n', '\0', '"']) {
        return Err(SourceError::InvalidInput("invalid upload filename".into()));
    }
    let Some((stem, ext)) = filename.rsplit_once('.') else {
        return Err(SourceError::InvalidInput("unsupported audio format".into()));
    };
    if stem.is_empty() {
        return Err(SourceError::InvalidInput("invalid upload filename".into()));
    }
    let extension = ext.to_ascii_lowercase();
    if !matches!(
        extension.as_str(),
        "mp3" | "m4a" | "flac" | "wav" | "ogg" | "opus" | "wma" | "aiff"
    ) {
        return Err(SourceError::InvalidInput("unsupported audio format".into()));
    }
    if length == 0 || length > MAX_UPLOAD_BYTES {
        return Err(SourceError::InvalidInput(
            "audio files must be between 1 byte and 500 MiB".into(),
        ));
    }
    Ok(())
}

/// A file part other than the audio, small enough to copy into the head.
pub struct Attachment<'a> {
    pub field: &'a str,
    pub filename: &'a str,
    pub content_type: &'a str,
    pub data: &'a [u8],
}

/// A `multipart/form-data` body: the text `fields`, the `attachments`, and
/// last the audio file, and its content type. Built around `content` itself
/// rather than a copy of it. The boundary is short and fixed in length
/// whatever the file holds: a name drawn from the file's hash, tried again
/// with a counter where any part happens to contain it.
fn multipart(
    fields: &[(&str, &str)],
    attachments: &[Attachment<'_>],
    file_field: &str,
    filename: &str,
    mut content: Vec<u8>,
) -> Result<(Vec<u8>, String), SourceError> {
    let others: Vec<&[u8]> = fields
        .iter()
        .map(|(_, value)| value.as_bytes())
        .chain(attachments.iter().map(|attachment| attachment.data))
        .collect();
    let boundary = boundary_for(&content, &others).ok_or_else(|| {
        SourceError::InvalidInput("the file holds every multipart boundary tried".into())
    })?;
    let mut head = Vec::new();
    for (name, value) in fields {
        head.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    for attachment in attachments {
        head.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: {}\r\n\r\n",
                attachment.field, attachment.filename, attachment.content_type
            )
            .as_bytes(),
        );
        head.extend_from_slice(attachment.data);
        head.extend_from_slice(b"\r\n");
    }
    head.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{file_field}\"; filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    let tail = format!("\r\n--{boundary}--\r\n");
    content.reserve_exact(head.len() + tail.len());
    content.splice(0..0, head);
    content.extend_from_slice(tail.as_bytes());
    Ok((content, format!("multipart/form-data; boundary={boundary}")))
}

/// A `multipart/form-data` body holding several audio files under one field.
/// Each file's buffer is freed right after it is copied in so peak WASM memory
/// stays well below holding both `files` and the full multipart body at once.
fn multipart_files(
    fields: &[(&str, &str)],
    attachments: &[Attachment<'_>],
    file_field: &str,
    mut files: Vec<(String, Vec<u8>)>,
) -> Result<(Vec<u8>, String), SourceError> {
    if files.len() == 1 {
        let (filename, content) = files.remove(0);
        return multipart(fields, attachments, file_field, &filename, content);
    }
    let (first, rest) = files
        .split_first()
        .ok_or_else(|| SourceError::InvalidInput("an album needs at least one file".into()))?;
    let others: Vec<&[u8]> = fields
        .iter()
        .map(|(_, value)| value.as_bytes())
        .chain(attachments.iter().map(|attachment| attachment.data))
        .chain(rest.iter().map(|(_, content)| content.as_slice()))
        .collect();
    let boundary = boundary_for(&first.1, &others).ok_or_else(|| {
        SourceError::InvalidInput("the files hold every multipart boundary tried".into())
    })?;
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .as_bytes(),
        );
    }
    for attachment in attachments {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: {}\r\n\r\n",
                attachment.field, attachment.filename, attachment.content_type
            )
            .as_bytes(),
        );
        body.extend_from_slice(attachment.data);
        body.extend_from_slice(b"\r\n");
    }
    // Consume each file sequentially and drop its buffer immediately instead of
    // pre-reserving the sum of all files while every Vec<u8> is still live.
    for (filename, content) in files {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{file_field}\"; filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(&content);
        drop(content);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok((body, format!("multipart/form-data; boundary={boundary}")))
}

const BOUNDARY_TRIES: u32 = 16;

fn boundary_for(content: &[u8], others: &[&[u8]]) -> Option<String> {
    let hash = content
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        });
    (0..BOUNDARY_TRIES)
        .map(|attempt| format!("kopuz-clippsly-upload-{hash:016x}-{attempt}"))
        .find(|boundary| {
            std::iter::once(content)
                .chain(others.iter().copied())
                .all(|part| {
                    !part
                        .windows(boundary.len())
                        .any(|window| window == boundary.as_bytes())
                })
        })
}

impl ClippslyClient {
    pub fn new(base: &str, password: &str) -> Result<Self, SourceError> {
        let base =
            Url::parse(&format!("{}/", base.trim_end_matches('/'))).map_err(|_| malformed())?;
        if !matches!(base.scheme(), "http" | "https")
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err(SourceError::InvalidInput("invalid Clippsly URL".into()));
        }
        Ok(Self {
            http: Client::new().with_timeout(Duration::from_secs(60)),
            base,
            password: password.to_string(),
        })
    }

    fn request(&self, method: &str, path: &str) -> Result<RequestBuilder, SourceError> {
        let url = self.base.join(path).map_err(|_| malformed())?;
        Ok(self.http.request(method, url).bearer_auth(&self.password))
    }

    fn response(request: RequestBuilder) -> Result<Value, SourceError> {
        let response = request.send()?;
        match response.status() {
            200..=299 => {}
            401 | 403 => return Err(SourceError::Auth),
            413 => {
                return Err(SourceError::InvalidInput(
                    "Clippsly refused the upload size".into(),
                ));
            }
            415 => {
                return Err(SourceError::InvalidInput(
                    "Clippsly refused the audio format".into(),
                ));
            }
            429 => {
                return Err(SourceError::Backend(
                    "Clippsly rate limit reached; try again later".into(),
                ));
            }
            code => {
                return Err(SourceError::Backend(format!(
                    "Clippsly request failed (HTTP {code})"
                )));
            }
        }
        if response.status() == 204 || response.bytes().is_empty() {
            return Ok(Value::Null);
        }
        let value: Value = response.json().map_err(|_| malformed())?;
        if value.get("success") == Some(&Value::Bool(false)) || value.get("error").is_some() {
            return Err(SourceError::Backend("Clippsly rejected the request".into()));
        }
        Ok(value)
    }

    fn get(&self, path: &str) -> Result<Value, SourceError> {
        Self::response(self.request("GET", path)?)
    }

    pub fn account(&self) -> Result<Account, SourceError> {
        field(self.get("v1/account")?, "account")
    }

    pub fn storage(&self) -> Result<StorageQuota, SourceError> {
        decode(self.get("v1/account/storage")?)
    }

    pub fn tracks(&self) -> Result<Vec<Track>, SourceError> {
        let mut tracks = Vec::new();
        let mut seen = HashSet::new();
        let mut offset = 0usize;
        loop {
            let response = self.get(&format!("v1/library/tracks?limit={PAGE}&offset={offset}"))?;
            let page: Vec<Track> = field(response, "tracks")?;
            let count = page.len();
            let mut added = 0usize;
            for track in page {
                if seen.insert(track.id) {
                    tracks.push(track);
                    added += 1;
                }
            }
            offset += count;
            if count < PAGE {
                return Ok(tracks);
            }
            if added == 0 {
                return Err(SourceError::Backend(
                    "Clippsly track pagination repeated without making progress".into(),
                ));
            }
        }
    }

    pub fn stream(&self, id: &str) -> Result<Stream, SourceError> {
        let id = item_id(id)?;
        field(
            self.get(&format!("v1/tracks/{id}/stream?variant=best"))?,
            "stream",
        )
    }

    pub fn media_url(&self, url: &str) -> Option<String> {
        if url.trim().is_empty() {
            return None;
        }
        let url = self.base.join(url).ok()?;
        (matches!(url.scheme(), "http" | "https")
            && url.username().is_empty()
            && url.password().is_none())
        .then(|| url.to_string())
    }

    pub fn stream_url(&self, stream: &Stream) -> Result<String, SourceError> {
        if let Some(direct) = stream.direct_url.as_deref().filter(|url| !url.is_empty()) {
            return self.media_url(direct).ok_or_else(malformed);
        }
        let mut url = Url::parse(&self.media_url(&stream.url).ok_or_else(malformed)?)
            .map_err(|_| malformed())?;
        if let Some(token) = &stream.token
            && !url.query_pairs().any(|(key, _)| key == "token")
        {
            url.query_pairs_mut().append_pair("token", token);
        }
        Ok(url.to_string())
    }

    fn send_json(&self, method: &str, path: &str, body: &Value) -> Result<Value, SourceError> {
        Self::response(self.request(method, path)?.json(body))
    }

    pub fn playlists(&self) -> Result<Vec<Playlist>, SourceError> {
        decode(listing(self.get("v1/playlists")?, "playlists")?)
    }

    pub fn playlist_tracks(&self, id: &str) -> Result<Vec<Track>, SourceError> {
        let id = item_id(id)?;
        let mut value = self.get(&format!("v1/playlists/{id}"))?;
        let playlist = match value.get_mut("playlist") {
            Some(playlist) => playlist.take(),
            None => value,
        };
        match playlist.get("tracks") {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(_) => field(playlist, "tracks"),
        }
    }

    pub fn create_playlist(&self, name: &str) -> Result<u64, SourceError> {
        let created = self.send_json("POST", "v1/playlists", &json!({ "name": name }))?;
        let nested = created.get("playlist").unwrap_or(&Value::Null);
        ["playlist_id", "id"]
            .iter()
            .find_map(|key| number(created.get(*key)).or_else(|| number(nested.get(*key))))
            .ok_or_else(malformed)
    }

    pub fn add_playlist_tracks(&self, id: &str, tracks: &[u64]) -> Result<(), SourceError> {
        let id = item_id(id)?;
        self.send_json(
            "POST",
            &format!("v1/playlists/{id}/tracks"),
            &json!({ "track_ids": tracks }),
        )
        .map(drop)
    }

    pub fn remove_playlist_tracks(&self, id: &str, tracks: &[u64]) -> Result<(), SourceError> {
        let id = item_id(id)?;
        self.send_json(
            "DELETE",
            &format!("v1/playlists/{id}/tracks"),
            &json!({ "track_ids": tracks }),
        )
        .map(drop)
    }

    pub fn reorder_playlist(&self, id: &str, tracks: &[u64]) -> Result<(), SourceError> {
        let id = item_id(id)?;
        self.send_json(
            "PUT",
            &format!("v1/playlists/{id}/reorder"),
            &json!({ "track_ids": tracks }),
        )
        .map(drop)
    }

    pub fn delete_playlist(&self, id: &str) -> Result<(), SourceError> {
        let id = item_id(id)?;
        Self::response(self.request("DELETE", &format!("v1/playlists/{id}"))?).map(drop)
    }

    /// The Singles virtual album has no numeric id and is skipped.
    pub fn albums(&self) -> Result<Vec<AlbumRow>, SourceError> {
        let rows = listing(self.get("v1/library/albums")?, "albums")?;
        let Value::Array(rows) = rows else {
            return Err(malformed());
        };
        Ok(rows
            .into_iter()
            .filter_map(|row| serde_json::from_value(row).ok())
            .collect())
    }

    pub fn album_track_ids(&self, id: u64) -> Result<Vec<u64>, SourceError> {
        let mut value = self.get(&format!("v1/library/albums/{id}"))?;
        let album = match value.get_mut("album") {
            Some(album) => album.take(),
            None => value,
        };
        let tracks: Vec<Track> = field(album, "tracks")?;
        Ok(tracks.into_iter().map(|track| track.id).collect())
    }

    /// Only tracks already in the locker can join an album.
    pub fn add_album_tracks(&self, id: u64, tracks: &[u64]) -> Result<(), SourceError> {
        self.send_json(
            "POST",
            &format!("v1/albums/{id}/tracks"),
            &json!({ "track_ids": tracks }),
        )
        .map(drop)
    }

    pub fn reorder_album(&self, id: u64, tracks: &[u64]) -> Result<(), SourceError> {
        self.send_json(
            "PUT",
            &format!("v1/albums/{id}/reorder"),
            &json!({ "track_ids": tracks }),
        )
        .map(drop)
    }

    /// Uploads one file with what its tags say, and answers the new track's
    /// id when Clippsly names it.
    pub fn upload(
        &self,
        filename: &str,
        content: Vec<u8>,
        tags: &Tags,
    ) -> Result<Option<u64>, SourceError> {
        validate_upload(filename, content.len())?;
        let quota = self.storage()?;
        if content.len() as u64 > quota.quota_remaining_bytes {
            return Err(SourceError::InvalidInput(
                "the file exceeds the remaining Clippsly storage quota".into(),
            ));
        }
        let fields = upload_fields(tags);
        let fields: Vec<(&str, &str)> = fields
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        let attachments: Vec<Attachment<'_>> = tags
            .cover
            .iter()
            .map(|cover| Attachment {
                field: "cover",
                filename: cover.filename,
                content_type: cover.content_type,
                data: &cover.data,
            })
            .collect();
        let (body, content_type) = multipart(&fields, &attachments, "audio", filename, content)?;
        let uploaded = Self::response(
            self.request("POST", "v1/upload")?
                .timeout(Duration::from_secs(600))
                .header("Content-Type", content_type)
                .body(body),
        )?;
        Ok(uploaded_track_id(&uploaded))
    }
}

impl ClippslyClient {
    /// Uploads several files as one new album.
    pub fn upload_album(
        &self,
        title: &str,
        artist: Option<&str>,
        cover: Option<&Cover>,
        files: Vec<(String, Vec<u8>)>,
    ) -> Result<(), SourceError> {
        let mut total: usize = 0;
        for (filename, content) in &files {
            validate_upload(filename, content.len())?;
            total += content.len();
        }
        if total > MAX_UPLOAD_BYTES {
            return Err(SourceError::InvalidInput(
                "an album must be no larger than 500 MiB".into(),
            ));
        }
        if total as u64 > self.storage()?.quota_remaining_bytes {
            return Err(SourceError::InvalidInput(
                "the album exceeds the remaining Clippsly storage quota".into(),
            ));
        }
        let clean = |value: &str| value.replace(['\r', '\n'], " ");
        let (title, artist) = (clean(title), artist.map(clean));
        let mut fields = vec![("album_title", title.as_str())];
        if let Some(artist) = &artist {
            fields.push(("artist", artist.as_str()));
        }
        let attachments: Vec<Attachment<'_>> = cover
            .iter()
            .map(|cover| Attachment {
                field: "cover",
                filename: cover.filename,
                content_type: cover.content_type,
                data: &cover.data,
            })
            .collect();
        // The spec lists `files` as an array; a form carries one as repeated `files[]` parts.
        let (body, content_type) = multipart_files(&fields, &attachments, "files[]", files)?;
        Self::response(
            self.request("POST", "v1/upload/album")?
                .timeout(Duration::from_secs(1800))
                .header("Content-Type", content_type)
                .body(body),
        )
        .map(drop)
    }
}

/// Form fields hold no CR or LF: one would end the part early.
fn upload_fields(tags: &Tags) -> Vec<(&'static str, String)> {
    let clean = |value: &str| value.replace(['\r', '\n'], " ");
    let mut fields = Vec::new();
    for (name, value) in [
        ("title", &tags.title),
        ("artist", &tags.artist),
        ("genre", &tags.genre),
    ] {
        if let Some(value) = value {
            fields.push((name, clean(value)));
        }
    }
    if tags.explicit {
        fields.push(("is_explicit", "true".to_string()));
    }
    fields
}

fn number(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

/// The upload answer is not in the published spec; these are the shapes the
/// rest of the API uses.
fn uploaded_track_id(value: &Value) -> Option<u64> {
    number(value.get("track_id"))
        .or_else(|| number(value.get("id")))
        .or_else(|| {
            let track = value.get("track")?;
            number(track.get("id")).or_else(|| number(track.get("track_id")))
        })
        .or_else(|| number(value.get("track_ids")?.get(0)))
}

/// A collection under `key`, or the body itself when it is the list.
fn listing(mut value: Value, key: &str) -> Result<Value, SourceError> {
    if value.is_array() {
        return Ok(value);
    }
    match value.get_mut(key) {
        Some(list) if list.is_array() => Ok(list.take()),
        _ => Err(malformed()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client() -> ClippslyClient {
        ClippslyClient::new("https://listener.example.test", "test-app-password").unwrap()
    }

    #[test]
    fn a_direct_stream_url_wins_and_a_proxied_one_carries_its_token() {
        let client = client();
        let direct = Stream {
            url: "/proxy/42".into(),
            direct_url: Some("https://cdn.example/song?signature=abc".into()),
            token: None,
            bitrate: None,
            duration_seconds: None,
        };
        assert_eq!(
            client.stream_url(&direct).unwrap(),
            "https://cdn.example/song?signature=abc"
        );
        let proxied = Stream {
            url: "/proxy/42".into(),
            direct_url: None,
            token: Some("t0k".into()),
            bitrate: None,
            duration_seconds: None,
        };
        assert_eq!(
            client.stream_url(&proxied).unwrap(),
            "https://listener.example.test/proxy/42?token=t0k"
        );
    }

    #[test]
    fn media_urls_resolve_relative_and_refuse_other_schemes() {
        let client = client();
        assert!(
            client
                .media_url("/covers/42")
                .unwrap()
                .ends_with("/covers/42")
        );
        assert!(client.media_url("file:///etc/passwd").is_none());
        assert!(client.media_url("  ").is_none());
    }

    #[test]
    fn an_item_id_must_be_a_number() {
        assert!(item_id("42").is_ok());
        assert!(item_id("../account").is_err());
    }

    #[test]
    fn a_url_with_credentials_or_a_query_is_refused() {
        assert!(ClippslyClient::new("https://user:pw@listener.test", "p").is_err());
        assert!(ClippslyClient::new("https://listener.test/?a=b", "p").is_err());
        assert!(ClippslyClient::new("ftp://listener.test", "p").is_err());
    }

    #[test]
    fn clippsly_upload_validation_rejects_paths_empty_files_and_unsupported_formats() {
        assert!(validate_upload("song.FLAC", 1).is_ok());
        for (name, size) in [
            ("song.flac", 0),
            ("song.flac", MAX_UPLOAD_BYTES + 1),
            ("../song.flac", 1),
            ("song.txt", 1),
            ("song\n.flac", 1),
            ("so\"ng.flac", 1),
        ] {
            assert!(validate_upload(name, size).is_err(), "{name}");
        }
    }

    #[test]
    fn the_upload_body_is_one_file_part() {
        let (body, content_type) =
            multipart(&[], &[], "audio", "song.flac", b"fLaC-test".to_vec()).unwrap();
        let body = String::from_utf8(body).unwrap();
        let boundary = content_type
            .strip_prefix("multipart/form-data; boundary=")
            .unwrap();
        assert!(body.starts_with(&format!("--{boundary}\r\n")));
        assert!(body.contains("name=\"audio\"; filename=\"song.flac\""));
        assert!(body.contains("\r\n\r\nfLaC-test\r\n"));
        assert!(body.ends_with(&format!("--{boundary}--\r\n")));
    }

    #[test]
    fn the_boundary_stays_short_and_out_of_the_file() {
        let long_run = [&b"kopuz-clippsly-upload"[..], &[b'x'; 5000]].concat();
        let first = boundary_for(&long_run, &[]).unwrap();
        assert!(
            first.len() < 64,
            "a run in the file does not grow the boundary"
        );

        let mut crafted = b"kopuz-clippsly-upload".to_vec();
        let taken = boundary_for(&crafted, &[]).unwrap();
        crafted.extend_from_slice(taken.as_bytes());
        let chosen = boundary_for(&crafted, &[]).unwrap();
        assert!(
            !crafted
                .windows(chosen.len())
                .any(|window| window == chosen.as_bytes())
        );
    }

    #[test]
    fn the_upload_body_is_built_in_the_files_own_buffer() {
        let mut file = Vec::with_capacity(4096);
        file.extend_from_slice(b"fLaC-test");
        let buffer = file.as_ptr();
        let (body, _) = multipart(&[], &[], "audio", "song.flac", file).unwrap();
        assert_eq!(body.as_ptr(), buffer, "the file was copied");
    }

    #[test]
    fn broken_pages_do_not_decode() {
        for broken in [
            serde_json::json!({"success": true}),
            serde_json::json!({"tracks": [{}]}),
        ] {
            assert!(field::<Vec<Track>>(broken, "tracks").is_err());
        }
    }

    #[test]
    fn the_upload_carries_its_tags_and_cover_before_the_audio() {
        let cover = Attachment {
            field: "cover",
            filename: "cover.jpg",
            content_type: "image/jpeg",
            data: b"JPEGDATA",
        };
        let (body, _) = multipart(
            &[("title", "Song"), ("artist", "Artist")],
            &[cover],
            "audio",
            "song.flac",
            b"fLaC-test".to_vec(),
        )
        .unwrap();
        let body = String::from_utf8(body).unwrap();
        let title = body.find("name=\"title\"\r\n\r\nSong\r\n").unwrap();
        let cover = body
            .find("name=\"cover\"; filename=\"cover.jpg\"\r\nContent-Type: image/jpeg\r\n\r\nJPEGDATA\r\n")
            .unwrap();
        let audio = body.find("name=\"audio\"; filename=\"song.flac\"").unwrap();
        assert!(title < cover && cover < audio);
        assert!(body.contains("\r\n\r\nfLaC-test\r\n--"));
    }

    #[test]
    fn the_boundary_stays_out_of_the_cover_too() {
        let taken = boundary_for(b"audio", &[]).unwrap();
        let chosen = boundary_for(b"audio", &[taken.as_bytes()]).unwrap();
        assert_ne!(taken, chosen);
    }

    #[test]
    fn an_album_body_holds_every_file_under_one_field() {
        let files = vec![
            ("one.flac".to_string(), b"first".to_vec()),
            ("two.flac".to_string(), b"second".to_vec()),
        ];
        let (body, content_type) =
            multipart_files(&[("album_title", "Hits")], &[], "files[]", files).unwrap();
        let boundary = content_type.rsplit_once('=').unwrap().1;
        let body = String::from_utf8(body).unwrap();
        let parts: Vec<&str> = body.split(&format!("--{boundary}")).collect();
        assert_eq!(
            parts.len(),
            5,
            "three parts between the opening and the close"
        );
        assert!(parts[1].contains("name=\"album_title\"\r\n\r\nHits\r\n"));
        assert!(parts[2].contains("name=\"files[]\"; filename=\"one.flac\""));
        assert!(parts[2].ends_with("\r\n\r\nfirst\r\n"));
        assert!(parts[3].contains("name=\"files[]\"; filename=\"two.flac\""));
        assert!(parts[3].ends_with("\r\n\r\nsecond\r\n"));
        assert_eq!(parts[4], "--\r\n");
        assert!(multipart_files(&[], &[], "files[]", Vec::new()).is_err());
    }

    #[test]
    fn upload_fields_skip_missing_tags_and_line_breaks() {
        let tags = Tags {
            title: Some("A\r\nB".into()),
            genre: Some("Jazz".into()),
            explicit: true,
            ..Tags::default()
        };
        assert_eq!(
            upload_fields(&tags),
            [
                ("title", "A  B".to_string()),
                ("genre", "Jazz".to_string()),
                ("is_explicit", "true".to_string()),
            ]
        );
        assert!(upload_fields(&Tags::default()).is_empty());
    }

    #[test]
    fn the_new_track_id_is_found_in_any_documented_shape() {
        for body in [
            json!({"success": true, "track_id": 5}),
            json!({"success": true, "track": {"id": 5}}),
            json!({"success": true, "track_ids": [5]}),
            json!({"id": "5"}),
        ] {
            assert_eq!(uploaded_track_id(&body), Some(5), "{body}");
        }
        assert_eq!(uploaded_track_id(&json!({"success": true})), None);
    }

    #[test]
    fn playlists_decode_from_a_wrapper_or_a_bare_list() {
        let row = json!({"playlist_id": 3, "playlist_name": "Mix", "user_id": 1});
        for body in [
            json!({"success": true, "playlists": [row.clone()]}),
            json!([row]),
        ] {
            let playlists: Vec<Playlist> = decode(listing(body, "playlists").unwrap()).unwrap();
            assert_eq!(playlists[0].playlist_id, 3);
            assert_eq!(playlists[0].playlist_name, "Mix");
        }
        assert!(listing(json!({"success": true}), "playlists").is_err());
    }
}
