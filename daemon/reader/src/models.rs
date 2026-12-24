use config::MusicService;
use serde::{Deserialize, Deserializer, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Album {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub genre: String,
    pub year: u16,
    pub cover_path: Option<PathBuf>,
    #[serde(default)]
    pub manual_cover: bool,
    #[serde(default)]
    pub artist_id: Option<String>,
    /// The key the library files the billed artist under, for an album read back from the library.
    #[serde(skip)]
    pub artist_key: Option<String>,
}

/// A source-agnostic artist photo reference: a local file path or a remote URL.
/// A custom user override is handled separately (it's a priority concern, not a source one).
#[derive(Debug, Clone, PartialEq)]
pub enum ArtistImageRef {
    /// A local filesystem path (from the local scan).
    Local(PathBuf),
    /// A remote URL (from a server sync).
    Remote(String),
}

/// Typed in-memory form of the cover references persisted by older databases
/// and source adapters.
///
/// Storage remains string-based for backwards compatibility. All interpretation
/// of those strings happens here so callers never need to split service prefixes
/// or decode embedded URLs themselves.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CoverRef {
    Local(PathBuf),
    JellyfinItem {
        item_id: String,
        tag: Option<String>,
    },
    /// A `getCoverArt` id, signed when it is resolved so no credential is ever stored.
    SubsonicItem {
        item_id: String,
    },
    /// A Plex server-relative artwork path, signed with `X-Plex-Token` only at fetch time.
    PlexThumb {
        path: String,
    },
    EmbeddedUrl(String),
    None,
}

/// Typed track identity. Local tracks are a filesystem path; server tracks are a service + item id.
/// The cover reference is a separate `Track.cover` field, NOT part of identity.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum TrackId {
    Local(PathBuf),
    Server {
        service: config::MusicService,
        item_id: String,
    },
}

impl TrackId {
    /// The bare key within its source — the file-path string (local) or the
    /// item/video id (server). This is the DB `track_key`.
    pub fn key(&self) -> std::borrow::Cow<'_, str> {
        match self {
            TrackId::Local(p) => p.to_string_lossy(),
            TrackId::Server { item_id, .. } => std::borrow::Cow::Borrowed(item_id),
        }
    }

    /// The filesystem path, if this is a local track.
    pub fn local_path(&self) -> Option<&Path> {
        match self {
            TrackId::Local(p) => Some(p),
            TrackId::Server { .. } => None,
        }
    }

    /// The media service, if this is a server track.
    pub fn service(&self) -> Option<config::MusicService> {
        match self {
            TrackId::Server { service, .. } => Some(*service),
            TrackId::Local(_) => None,
        }
    }

    /// A stable, source-qualified identity string (no cover): the file path for
    /// local, or `"<service-prefix>:<item_id>"` for server. For logging /
    /// cross-source string keys.
    pub fn uid(&self) -> String {
        match self {
            TrackId::Local(p) => p.to_string_lossy().into_owned(),
            TrackId::Server { service, item_id } => {
                format!("{}:{}", service.id(), item_id)
            }
        }
    }

    /// Parse a legacy `Track.path` string (`"service:id[:cover]"` or a real
    /// path). Used ONLY by the migration importer; the 3rd cover segment is
    /// dropped here (the importer sets `Track.cover` separately).
    pub fn from_legacy_path(s: &str) -> Self {
        if let Some((prefix, rest)) = s.split_once(':')
            && let Some(service) = MusicService::from_id(prefix)
        {
            let item_id = if service == MusicService::Smb {
                rest
            } else {
                rest.split(':').next().unwrap_or_default()
            };
            return Self::Server {
                service,
                item_id: item_id.to_string(),
            };
        }
        TrackId::Local(PathBuf::from(s))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Track {
    pub id: TrackId,
    /// Cover art reference (URL for server, path for local) — out of identity.
    #[serde(default)]
    pub cover: Option<String>,
    pub album_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: u64,
    pub khz: u32,
    #[serde(default)]
    pub bitrate: u16,
    /// Bits per sample of a lossless stream; 0 for lossy audio or when the source does not say.
    #[serde(default)]
    pub bit_depth: u8,
    /// Tempo as tagged, in beats per minute; may be rounded, halved or doubled.
    #[serde(default)]
    pub bpm: Option<f32>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    #[serde(default)]
    pub musicbrainz_release_id: Option<String>,
    #[serde(default)]
    pub musicbrainz_recording_id: Option<String>,
    #[serde(default)]
    pub musicbrainz_track_id: Option<String>,
    /// Only set on a row fetched as a playlist entry; it is stored with the entry, never the track.
    #[serde(default)]
    pub playlist_item_id: Option<String>,
    #[serde(default)]
    pub artists: Vec<String>,
    /// Every credit in billing order; a queue stored before credits existed has only `artists`.
    #[serde(default)]
    pub credits: Vec<ArtistCredit>,
    /// ReplayGain values the source reported. Media servers publish them so a
    /// transcoded stream still levels; local files leave this empty, since the
    /// player reads their tags off the file it is decoding.
    #[serde(default)]
    pub replay_gain: config::ReplayGainInfo,
    #[serde(default)]
    pub explicit: bool,
    /// As the listing that served it wrote it ("1.2B plays").
    #[serde(default)]
    pub plays: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterpart: Option<Box<Counterpart>>,
}

/// The music video of an album track, or the album track of a music video.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Counterpart {
    pub item_id: String,
    /// The counterpart is the video, which makes the row carrying it the song.
    pub video: bool,
    pub duration_ms: Option<u64>,
    /// Stretches both cuts share. A music video often adds an intro or an
    /// interlude the album track does not have, so offsets do not line up.
    #[serde(default)]
    pub segments: Vec<SharedSegment>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct SharedSegment {
    /// Where the stretch starts in the row that carries the counterpart.
    pub start_ms: u64,
    pub counterpart_start_ms: u64,
    pub duration_ms: u64,
}

impl Counterpart {
    /// `position_ms` mapped onto the counterpart: through the stretch it falls in or the
    /// nearest one, else in proportion to the two lengths, else at the same offset.
    pub fn map_position(&self, position_ms: u64, own_duration_ms: Option<u64>) -> u64 {
        let distance = |s: &&SharedSegment| {
            if position_ms < s.start_ms {
                s.start_ms - position_ms
            } else {
                position_ms.saturating_sub(s.start_ms + s.duration_ms)
            }
        };
        let mapped = match self.segments.iter().min_by_key(distance) {
            Some(s) => (position_ms + s.counterpart_start_ms).saturating_sub(s.start_ms),
            None => match (own_duration_ms, self.duration_ms) {
                (Some(own), Some(other)) if own > 0 => {
                    (position_ms as u128 * other as u128 / own as u128) as u64
                }
                _ => position_ms,
            },
        };
        match self.duration_ms {
            Some(other) => mapped.min(other),
            None => mapped,
        }
    }

    /// The same pair seen from the counterpart's side.
    fn mirrored(&self, item_id: String, duration_ms: Option<u64>) -> Counterpart {
        Counterpart {
            item_id,
            video: !self.video,
            duration_ms,
            segments: self
                .segments
                .iter()
                .map(|s| SharedSegment {
                    start_ms: s.counterpart_start_ms,
                    counterpart_start_ms: s.start_ms,
                    duration_ms: s.duration_ms,
                })
                .collect(),
        }
    }
}

impl Track {
    /// The counterpart as a row of its own, carrying this one as its
    /// counterpart, so switching back maps the position the other way.
    pub fn counterpart_track(&self) -> Option<Track> {
        let counterpart = self.counterpart.as_deref()?;
        let TrackId::Server { service, item_id } = &self.id else {
            return None;
        };
        let own_ms = (self.duration > 0).then(|| self.duration.saturating_mul(1000));
        let mut other = self.clone();
        other.id = TrackId::Server {
            service: *service,
            item_id: counterpart.item_id.clone(),
        };
        other.duration = counterpart
            .duration_ms
            .map_or(self.duration, |ms| ms.div_ceil(1000));
        other.khz = 0;
        other.bitrate = 0;
        other.bit_depth = 0;
        other.playlist_item_id = None;
        other.replay_gain = config::ReplayGainInfo::default();
        other.counterpart = Some(Box::new(counterpart.mirrored(item_id.clone(), own_ms)));
        Some(other)
    }
}

/// One credited artist, and the source whose listing it came from, since an id means nothing to another.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ArtistCredit {
    pub name: String,
    #[serde(default)]
    pub id: Option<String>,
    /// The source that listed this credit, stamped as the row leaves it; `None` for one whose origin is unknown.
    #[serde(default)]
    pub source: Option<config::Source>,
    /// The key the library files this artist under, for a credit read back from it; a linked artist's is its `id`.
    #[serde(default)]
    pub key: Option<String>,
}

impl ArtistCredit {
    pub fn unlinked(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            id: None,
            source: None,
            key: None,
        }
    }

    pub fn linked(name: impl Into<String>, id: impl Into<String>) -> Self {
        let id = id.into();
        Self {
            name: name.into(),
            id: Some(id.clone()),
            source: None,
            key: Some(id),
        }
    }
}

impl CoverRef {
    /// The persisted sentinel for "the source reported no cover for this item".
    pub const NO_COVER: &'static str = "none";

    /// Parse a persisted cover reference without consulting the active source.
    pub fn parse(stored: &str) -> Self {
        if stored.is_empty() || stored == Self::NO_COVER {
            return Self::None;
        }
        if let Some(url) = Self::decode_embedded(stored) {
            return Self::EmbeddedUrl(url);
        }

        let path = Path::new(stored);
        if path.is_absolute() {
            return Self::Local(path.to_path_buf());
        }

        let mut parts = stored.splitn(3, ':');
        let prefix = parts.next().unwrap_or_default();
        let item_id = parts.next().unwrap_or_default();
        let value = parts.next();
        match prefix {
            "jellyfin" if !item_id.is_empty() => {
                Self::remote_item(MusicService::Jellyfin, item_id, value)
            }
            // The cover id can hold a colon itself (Navidrome's per-disc
            // `dc-<album>:<disc>`); only a legacy embedded URL is a third segment.
            "subsonic" | "custom" if !item_id.is_empty() => {
                match value.and_then(Self::decode_embedded) {
                    Some(url) => Self::EmbeddedUrl(url),
                    None => Self::SubsonicItem {
                        item_id: stored[prefix.len() + 1..].to_string(),
                    },
                }
            }
            "plex" if stored["plex:".len()..].starts_with('/') => Self::PlexThumb {
                path: stored["plex:".len()..].to_string(),
            },
            // YT Music, SoundCloud and Apple Music refs only carry
            // self-contained artwork — a URL, or an Apple artwork template.
            // Their item identity is irrelevant to cover resolution.
            // Nextcloud too: an img tag won't send the Basic auth its previews
            // need, so the sync caches art to disk and the ref carries a path.
            // A plugin's covers are self-contained too: it cannot rely on the
            // host knowing how to sign a URL for a service the host never saw.
            "ytmusic" | "soundcloud" | "applemusic" | "spotify" | "nextcloud" | "clippsly"
            | "smb" | "cdda" | "plugin" => value.map_or(Self::None, Self::parse),
            _ => Self::None,
        }
    }

    /// Build a cover ref when the service and item identity are already typed.
    pub fn remote_item(service: MusicService, item_id: &str, cover: Option<&str>) -> Self {
        if let Some(value) = cover {
            if value == Self::NO_COVER {
                return Self::None;
            }

            match Self::parse(value) {
                Self::None | Self::Local(_) => {}
                typed => return typed,
            }
        }

        match service {
            MusicService::Jellyfin => Self::JellyfinItem {
                item_id: item_id.to_string(),
                tag: cover.map(str::to_string),
            },
            MusicService::Subsonic | MusicService::Custom => Self::SubsonicItem {
                item_id: item_id.to_string(),
            },
            MusicService::YtMusic
            | MusicService::SoundCloud
            | MusicService::AppleMusic
            | MusicService::Spotify
            | MusicService::Plex
            | MusicService::Nextcloud
            | MusicService::Clippsly
            | MusicService::Smb
            | MusicService::AudioCd => cover.map_or(Self::None, Self::parse),
            MusicService::Plugin => cover.map_or(Self::None, Self::parse),
        }
    }

    /// Encode an item-scoped cover ref in the persisted `service:item[:value]`
    /// form [`parse`](Self::parse) reads back — the one place a service prefix
    /// is written. Hand-rolled `format!`s are how a Subsonic row ended up
    /// carrying a `jellyfin:` ref.
    ///
    /// `parse` splits on the first two colons, so pass `None` for `cover` when
    /// the item id can hold one itself (a remote path): the third segment would
    /// otherwise start mid-id and resolve to nothing.
    pub fn stored_item_ref(service: MusicService, item_id: &str, cover: Option<&str>) -> String {
        let prefix = service.id();
        match cover {
            Some(value) => format!("{prefix}:{item_id}:{value}"),
            None => format!("{prefix}:{item_id}"),
        }
    }

    /// Resolve the cover candidate and fallback encoded by a typed track.
    pub fn for_track(track: &Track) -> Self {
        let Some(service) = track.id.service() else {
            return track.cover.as_deref().map_or(Self::None, Self::parse);
        };
        let item_id = track.id.key();

        match service {
            MusicService::Jellyfin => match track.cover.as_deref() {
                Some(cover) => Self::remote_item(service, &item_id, Some(cover)),
                None if track.album_id.starts_with("jellyfin:") => Self::parse(&track.album_id),
                None => Self::remote_item(service, &item_id, None),
            },
            MusicService::YtMusic => match track.cover.as_deref() {
                Some(cover) => Self::remote_item(service, &item_id, Some(cover)),
                None => Self::parse(&track.album_id),
            },
            // The sync found no cover key for this song, but its own art is still worth asking for.
            MusicService::Subsonic | MusicService::Custom
                if track.cover.as_deref() == Some(Self::NO_COVER) =>
            {
                Self::SubsonicItem {
                    item_id: item_id.into_owned(),
                }
            }
            MusicService::Subsonic | MusicService::Custom => {
                Self::remote_item(service, &item_id, track.cover.as_deref())
            }
            MusicService::SoundCloud
            | MusicService::AppleMusic
            | MusicService::Spotify
            | MusicService::Plex
            | MusicService::Nextcloud
            | MusicService::Clippsly
            | MusicService::Smb
            | MusicService::AudioCd => track.cover.as_deref().map_or(Self::None, Self::parse),
            MusicService::Plugin => track.cover.as_deref().map_or(Self::None, Self::parse),
        }
    }

    /// Encode a URL for persisted fields that still use the `urlhex_…` form.
    pub fn encode_url(url: &str) -> String {
        let mut encoded = String::with_capacity(7 + url.len() * 2);
        encoded.push_str("urlhex_");
        for byte in url.as_bytes() {
            use std::fmt::Write as _;
            let _ = write!(encoded, "{byte:02x}");
        }
        encoded
    }

    fn decode_embedded(stored: &str) -> Option<String> {
        if let Some(url) = stored.strip_prefix("directurl:") {
            return (!url.is_empty()).then(|| url.to_string());
        }

        if stored.starts_with("http://")
            || stored.starts_with("https://")
            || stored.starts_with("artwork://")
        {
            return Some(stored.to_string());
        }

        let hex = stored.strip_prefix("urlhex_")?;
        if hex.len() % 2 != 0 {
            return None;
        }
        let mut bytes = Vec::with_capacity(hex.len() / 2);
        for pair in hex.as_bytes().as_chunks::<2>().0 {
            let pair = std::str::from_utf8(pair).ok()?;
            bytes.push(u8::from_str_radix(pair, 16).ok()?);
        }
        String::from_utf8(bytes).ok()
    }
}

/// What to do with the track's embedded front-cover picture on save.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum CoverChange {
    /// Leave the existing picture untouched.
    #[default]
    Keep,
    /// Strip the front-cover picture from the file.
    Remove,
    /// Replace the front cover with these image bytes (format auto-detected).
    Set(Vec<u8>),
}

/// User-supplied edits to a track's tags. A text left `None` keeps its tag and
/// an empty one removes it; a number left `None` is removed unless its `keep_*`
/// flag is set, and a first title turns the numbers in the file name into tags.
/// Produced by the metadata editor UI and consumed by [`crate::metadata::write_tags`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackEdits {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub track_number: Option<u32>,
    pub keep_track_number: bool,
    pub disc_number: Option<u32>,
    pub keep_disc_number: bool,
    pub cover: CoverChange,
    /// Optional album artist(s) (`;` separates multiple values). `None` leaves untouched, `Some("")` clears.
    pub album_artist: Option<String>,
    pub track_total: Option<u32>,
    pub clear_track_total: bool,
    pub disc_total: Option<u32>,
    pub clear_disc_total: bool,
    pub composer: Option<String>,
    pub publisher: Option<String>,
    pub isrc: Option<String>,
    pub comment: Option<String>,
    /// Full ISO release date (`YYYY-MM-DD`, `YYYY-MM`, or `YYYY`). `None` leaves untouched, `Some("")` clears.
    pub release_date: Option<String>,
    /// Preserve the file's original modification time after rewriting tags.
    pub keep_dates: bool,
}

#[derive(Debug, Serialize, Deserialize, Default, Clone)]
pub struct Library {
    #[serde(
        default,
        alias = "root_path",
        deserialize_with = "deserialize_root_paths"
    )]
    pub root_paths: Vec<PathBuf>,
    pub tracks: Vec<Track>,
    pub albums: Vec<Album>,
    #[serde(default)]
    pub jellyfin_tracks: Vec<Track>,
    #[serde(default)]
    pub jellyfin_albums: Vec<Album>,
    #[serde(default)]
    pub jellyfin_genres: Vec<(String, String)>,
    /// Unix timestamp (seconds) of the last successful YT library sync.
    /// `None` means "never synced" → the Favorites page kicks off an
    /// initial fetch on next mount. Cleared by the manual refresh
    /// button to force a re-fetch.
    #[serde(default)]
    pub last_yt_sync_at: Option<u64>,
    /// Companion to `last_yt_sync_at` for the YT playlists list.
    /// Tracked separately because the favorites page and the playlists
    /// page are independent — one synced doesn't imply the other.
    #[serde(default)]
    pub last_yt_playlists_sync_at: Option<u64>,
    #[serde(default)]
    pub server_artist_images: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub local_artist_images: std::collections::HashMap<String, PathBuf>,
    /// User-set custom artist photos, keyed by normalized (trim+lowercase) artist name.
    /// Overrides both local_artist_images and server_artist_images when present.
    #[serde(default)]
    pub custom_artist_images: std::collections::HashMap<String, PathBuf>,
}

fn deserialize_root_paths<'de, D>(deserializer: D) -> Result<Vec<PathBuf>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(PathBuf),
        Many(Vec<PathBuf>),
    }
    match OneOrMany::deserialize(deserializer)? {
        OneOrMany::One(p) => Ok(vec![p]),
        OneOrMany::Many(v) => Ok(v),
    }
}

impl Library {
    pub fn new(root_paths: Vec<PathBuf>) -> Self {
        Self {
            root_paths,
            ..Default::default()
        }
    }

    pub fn add_track(&mut self, track: Track) {
        if let Some(index) = self.tracks.iter().position(|t| t.id == track.id) {
            self.tracks[index] = track;
        } else {
            self.tracks.push(track);
        }
    }

    pub fn add_album(&mut self, album: Album) {
        if let Some(index) = self.albums.iter().position(|a| a.id == album.id) {
            let mut new_album = album;
            let existing = &self.albums[index];
            if new_album.cover_path.is_none() || existing.manual_cover {
                new_album.cover_path = existing.cover_path.clone();
            }
            if existing.manual_cover {
                new_album.manual_cover = true;
            }
            self.albums[index] = new_album;
        } else {
            self.albums.push(album);
        }
    }

    pub fn remove_track(&mut self, id: &TrackId) {
        self.tracks.retain(|t| &t.id != id);
    }

    pub fn remove_album(&mut self, album_id: &str) {
        self.albums.retain(|a| a.id != album_id);
        self.tracks.retain(|t| t.album_id != album_id);
    }
}

#[cfg(test)]
mod tests {
    use super::{CoverRef, Library, Track, TrackId};
    use config::MusicService;
    use std::path::PathBuf;

    #[test]
    fn smb_track_ids_preserve_colons_and_unicode() {
        let id = TrackId::Server {
            service: MusicService::Smb,
            item_id: "Özel/Vol 1: Deluxe/01.flac".into(),
        };
        assert_eq!(TrackId::from_legacy_path(&id.uid()), id);
        assert_eq!(id.key(), "Özel/Vol 1: Deluxe/01.flac");
        assert_eq!(
            serde_json::from_str::<TrackId>(&serde_json::to_string(&id).unwrap()).unwrap(),
            id
        );
    }

    /// The stored queue is read with `unwrap_or_default` over the whole `Vec`,
    /// so one `Track` that will not parse silently empties it.
    #[test]
    fn a_track_stored_before_credits_still_deserializes() {
        let json = r#"{
            "id": { "Local": "/music/a.flac" },
            "album_id": "al-1",
            "title": "A",
            "artist": "Ada",
            "album": "One",
            "duration": 60,
            "khz": 44,
            "track_number": null,
            "disc_number": null,
            "artists": ["Ada"]
        }"#;

        let track: Track = serde_json::from_str(json).expect("an older track still reads");

        assert_eq!(track.artists, vec!["Ada".to_string()]);
        assert!(track.credits.is_empty());
    }

    #[test]
    fn library_deserializes_legacy_root_path() {
        let json = r#"{
            "root_path": "/music",
            "tracks": [],
            "albums": []
        }"#;

        let library: Library = serde_json::from_str(json).unwrap();

        assert_eq!(library.root_paths, vec![PathBuf::from("/music")]);
    }

    #[test]
    fn cover_ref_parses_every_persisted_shape() {
        assert_eq!(
            CoverRef::parse("/music/album/cover.jpg"),
            CoverRef::Local(PathBuf::from("/music/album/cover.jpg"))
        );
        assert_eq!(
            CoverRef::parse("jellyfin:album-1:tag-1"),
            CoverRef::JellyfinItem {
                item_id: "album-1".to_string(),
                tag: Some("tag-1".to_string())
            }
        );
        assert_eq!(
            CoverRef::parse("subsonic:cover-1"),
            CoverRef::SubsonicItem {
                item_id: "cover-1".to_string(),
            }
        );
        assert_eq!(
            CoverRef::parse("directurl:https://img.example/cover.jpg"),
            CoverRef::EmbeddedUrl("https://img.example/cover.jpg".to_string())
        );

        let url = "https://img.example/a:b.jpg";
        let encoded = CoverRef::encode_url(url);
        assert_eq!(
            CoverRef::parse(&format!("ytmusic:_:{encoded}")),
            CoverRef::EmbeddedUrl(url.to_string())
        );
        assert_eq!(CoverRef::parse("jellyfin:album-1:none"), CoverRef::None);
        assert_eq!(CoverRef::parse("urlhex_not-hex"), CoverRef::None);
    }

    fn track(service: MusicService, item_id: &str, cover: Option<&str>, album_id: &str) -> Track {
        Track {
            id: TrackId::Server {
                service,
                item_id: item_id.to_string(),
            },
            cover: cover.map(str::to_string),
            album_id: album_id.to_string(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            duration: 0,
            khz: 0,
            bitrate: 0,
            bit_depth: 0,
            bpm: None,
            track_number: None,
            disc_number: None,
            musicbrainz_release_id: None,
            musicbrainz_recording_id: None,
            musicbrainz_track_id: None,
            playlist_item_id: None,
            artists: Vec::new(),
            replay_gain: config::ReplayGainInfo::default(),
            counterpart: None,
            credits: Vec::new(),
            explicit: false,
            plays: None,
        }
    }

    #[test]
    fn jellyfin_track_uses_typed_album_fallback() {
        let with_tag = track(
            MusicService::Jellyfin,
            "track-1",
            None,
            "jellyfin:album-1:album-tag",
        );
        assert_eq!(
            CoverRef::for_track(&with_tag),
            CoverRef::JellyfinItem {
                item_id: "album-1".to_string(),
                tag: Some("album-tag".to_string())
            }
        );

        let bare = track(MusicService::Jellyfin, "track-1", None, "jellyfin:album-1");
        assert_eq!(
            CoverRef::for_track(&bare),
            CoverRef::JellyfinItem {
                item_id: "album-1".to_string(),
                tag: None
            }
        );

        let orphan = track(MusicService::Jellyfin, "track-1", None, "");
        assert_eq!(
            CoverRef::for_track(&orphan),
            CoverRef::JellyfinItem {
                item_id: "track-1".to_string(),
                tag: None
            }
        );
    }

    /// The regression the type exists to prevent: an album's whole ref landing
    /// in a track's `cover` slot must not be sent as that *track's* image tag.
    #[test]
    fn a_ref_in_the_cover_slot_resolves_as_that_ref() {
        assert_eq!(
            CoverRef::remote_item(
                MusicService::Jellyfin,
                "track-1",
                Some("jellyfin:album-1:album-tag")
            ),
            CoverRef::JellyfinItem {
                item_id: "album-1".to_string(),
                tag: Some("album-tag".to_string())
            }
        );

        assert_eq!(
            CoverRef::remote_item(MusicService::Jellyfin, "track-1", Some("d41d8cd98f00b204")),
            CoverRef::JellyfinItem {
                item_id: "track-1".to_string(),
                tag: Some("d41d8cd98f00b204".to_string())
            }
        );
    }

    #[test]
    fn subsonic_track_without_a_cover_key_asks_for_its_own_art() {
        assert_eq!(
            CoverRef::for_track(&track(
                MusicService::Subsonic,
                "song-1",
                Some(CoverRef::NO_COVER),
                ""
            )),
            CoverRef::SubsonicItem {
                item_id: "song-1".to_string(),
            }
        );
        assert_eq!(
            CoverRef::for_track(&track(MusicService::Custom, "song-1", None, "")),
            CoverRef::SubsonicItem {
                item_id: "song-1".to_string(),
            }
        );
    }

    #[test]
    fn a_navidrome_disc_cover_id_keeps_its_disc_number() {
        let cover = CoverRef::stored_item_ref(MusicService::Subsonic, "dc-02cunk:1", None);
        assert_eq!(
            CoverRef::for_track(&track(MusicService::Subsonic, "song-1", Some(&cover), "")),
            CoverRef::SubsonicItem {
                item_id: "dc-02cunk:1".to_string(),
            }
        );
    }

    #[test]
    fn a_subsonic_cover_art_id_in_the_cover_slot_names_that_art() {
        let cover = CoverRef::stored_item_ref(MusicService::Custom, "al-7_0", None);
        assert_eq!(
            CoverRef::for_track(&track(MusicService::Custom, "song-1", Some(&cover), "")),
            CoverRef::SubsonicItem {
                item_id: "al-7_0".to_string(),
            }
        );
    }

    #[test]
    fn soundcloud_track_covers_are_self_contained() {
        let url = "https://i1.sndcdn.com/artworks-1:2-large.jpg";
        for stored in [url.to_string(), format!("directurl:{url}")] {
            assert_eq!(
                CoverRef::for_track(&track(MusicService::SoundCloud, "sc-1", Some(&stored), "")),
                CoverRef::EmbeddedUrl(url.to_string())
            );
        }
    }

    #[test]
    fn stored_item_refs_round_trip_through_parse() {
        let stored = CoverRef::stored_item_ref(MusicService::Jellyfin, "item-1", Some("tag-1"));
        assert_eq!(
            CoverRef::parse(&stored),
            CoverRef::JellyfinItem {
                item_id: "item-1".to_string(),
                tag: Some("tag-1".to_string()),
            }
        );
        assert_eq!(
            CoverRef::parse(&CoverRef::stored_item_ref(
                MusicService::Jellyfin,
                "item-1",
                Some(CoverRef::NO_COVER)
            )),
            CoverRef::None,
            "the no-cover sentinel survives the round trip"
        );
        for service in [MusicService::Subsonic, MusicService::Custom] {
            let stored = CoverRef::stored_item_ref(service, "item-1", None);
            assert_eq!(
                CoverRef::parse(&stored),
                CoverRef::SubsonicItem {
                    item_id: "item-1".to_string(),
                },
                "{stored}"
            );
            let url = "https://img.example/a:b.jpg";
            let legacy =
                CoverRef::stored_item_ref(service, "al-1", Some(&CoverRef::encode_url(url)));
            assert_eq!(
                CoverRef::parse(&legacy),
                CoverRef::EmbeddedUrl(url.to_string()),
                "a legacy embedded cover still resolves: {legacy}"
            );
        }

        let url = "https://img.example/a:b.jpg";
        let stored =
            CoverRef::stored_item_ref(MusicService::YtMusic, "_", Some(&CoverRef::encode_url(url)));
        assert_eq!(CoverRef::parse(&stored), CoverRef::EmbeddedUrl(url.into()));
    }

    /// Apple Music writes its album covers as `applemusic:<id>:<url>`, where the
    /// URL is an artwork template still holding its `{w}`/`{h}` placeholders and
    /// — being a URL — its own colons. Without a parser arm the whole ref read
    /// back as `None` and no Apple Music album had a cover.
    #[test]
    fn apple_music_album_covers_round_trip() {
        let url = "https://is1-ssl.mzstatic.com/image/thumb/a/b/600x600bb.jpg";
        for stored in [
            format!("applemusic:1234567890:{url}"),
            CoverRef::stored_item_ref(MusicService::AppleMusic, "1234567890", Some(url)),
        ] {
            assert_eq!(
                CoverRef::parse(&stored),
                CoverRef::EmbeddedUrl(url.to_string()),
                "{stored}"
            );
        }

        assert_eq!(CoverRef::parse("applemusic:1234567890"), CoverRef::None);
    }
}

/// One playlist. `tracks` are opaque refs — a filesystem path string for local
/// playlists, an item/video id for a server. Which source these belong to is
/// context (the active source the store was loaded for), not per-row state, so
/// there's no source field and no local/server type split. The path↔file
/// conversion happens only at the player's resolve boundary, not here.
#[derive(Debug, Clone, PartialEq)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub tracks: Vec<String>,
    /// Server cover-version tag (server playlists only; `None` for local).
    pub image_tag: Option<String>,
    pub cover_path: Option<PathBuf>,
}

/// One playlist entry: its track, and the entry's own id where the source numbers entries.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlaylistEntry {
    pub key: String,
    pub item_id: Option<String>,
}

impl PlaylistEntry {
    pub fn of(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            item_id: None,
        }
    }

    pub fn from_track(track: &Track) -> Self {
        Self {
            key: track.id.key().into_owned(),
            item_id: track.playlist_item_id.clone(),
        }
    }
}

impl From<&str> for PlaylistEntry {
    fn from(key: &str) -> Self {
        Self::of(key)
    }
}

impl From<String> for PlaylistEntry {
    fn from(key: String) -> Self {
        Self::of(key)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlaylistFolder {
    pub id: String,
    pub name: String,
    pub playlist_ids: Vec<String>,
}

/// The in-memory playlist read model for the active source (built by the DB
/// layer, never serialized). One uniform list — local vs server is the active
/// source context, not a per-row split.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlaylistStore {
    pub playlists: Vec<Playlist>,
    pub folders: Vec<PlaylistFolder>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct FavoritesStore {
    #[serde(default)]
    pub local_favorites: Vec<PathBuf>,
    #[serde(default)]
    pub jellyfin_favorites: Vec<String>,
}

impl FavoritesStore {}

#[cfg(test)]
mod counterpart_tests {
    use super::*;

    fn song(counterpart: Counterpart) -> Track {
        Track {
            id: TrackId::Server {
                service: MusicService::YtMusic,
                item_id: "song".into(),
            },
            cover: Some("cover".into()),
            album_id: "album".into(),
            title: "Take On Me".into(),
            artist: "a-ha".into(),
            album: "Hunting High and Low".into(),
            duration: 226,
            khz: 48,
            bitrate: 128,
            bit_depth: 0,
            bpm: None,
            track_number: Some(1),
            disc_number: None,
            musicbrainz_release_id: None,
            musicbrainz_recording_id: None,
            musicbrainz_track_id: None,
            playlist_item_id: Some("entry".into()),
            artists: vec!["a-ha".into()],
            credits: Vec::new(),
            replay_gain: config::ReplayGainInfo::default(),
            explicit: false,
            plays: None,
            counterpart: Some(Box::new(counterpart)),
        }
    }

    /// The music video opens on an intro the album track does not have, and
    /// cuts an interlude: a place in the song lands at the same note.
    fn video() -> Counterpart {
        Counterpart {
            item_id: "video".into(),
            video: true,
            duration_ms: Some(244_000),
            segments: vec![
                SharedSegment {
                    start_ms: 0,
                    counterpart_start_ms: 18_000,
                    duration_ms: 120_000,
                },
                SharedSegment {
                    start_ms: 130_000,
                    counterpart_start_ms: 150_000,
                    duration_ms: 90_000,
                },
            ],
        }
    }

    #[test]
    fn a_position_maps_through_the_stretch_it_falls_in() {
        let video = video();
        assert_eq!(video.map_position(60_000, Some(226_000)), 78_000);
        assert_eq!(video.map_position(140_000, Some(226_000)), 160_000);
        // Between stretches, the nearest one decides.
        assert_eq!(video.map_position(122_000, Some(226_000)), 140_000);
        assert_eq!(video.map_position(129_000, Some(226_000)), 149_000);
        // Never past the counterpart's own end.
        assert_eq!(video.map_position(225_000, Some(226_000)), 244_000);
    }

    #[test]
    fn without_stretches_a_position_maps_in_proportion_or_stays() {
        let mut video = video();
        video.segments.clear();
        assert_eq!(video.map_position(113_000, Some(226_000)), 122_000);
        assert_eq!(video.map_position(113_000, None), 113_000);
        video.duration_ms = None;
        assert_eq!(video.map_position(113_000, Some(226_000)), 113_000);
    }

    #[test]
    fn the_counterpart_row_maps_back_to_where_it_came_from() {
        let track = song(video());
        let other = track.counterpart_track().expect("the video as a row");
        assert_eq!(other.id.key(), "video");
        assert_eq!(other.duration, 244);
        assert_eq!(
            (other.title.as_str(), other.album_id.as_str()),
            ("Take On Me", "album")
        );
        assert_eq!(other.playlist_item_id, None);
        assert_eq!((other.khz, other.bitrate), (0, 0));

        let back = other
            .counterpart
            .as_deref()
            .expect("the song as its counterpart");
        assert_eq!(back.item_id, "song");
        assert!(!back.video);
        assert_eq!(back.duration_ms, Some(226_000));
        let there = track
            .counterpart
            .as_deref()
            .unwrap()
            .map_position(60_000, Some(226_000));
        assert_eq!(back.map_position(there, Some(244_000)), 60_000);

        let round_trip = other.counterpart_track().unwrap();
        assert_eq!(round_trip.id, track.id);
        assert_eq!(round_trip.counterpart, track.counterpart);
    }

    #[test]
    fn a_local_file_has_no_counterpart_row() {
        let mut track = song(video());
        track.id = TrackId::Local(PathBuf::from("/music/take-on-me.flac"));
        assert!(track.counterpart_track().is_none());
    }
}
