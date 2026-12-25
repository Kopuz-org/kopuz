//! Native Subsonic / OpenSubsonic [`MediaSource`].
//!
//! Serves both `subsonic` and `custom`: both speak the same API, and the
//! service variant only decides the prefix the host files their items under.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use config::{MusicService, Source, StreamQuality};
use db::Db;
use futures_util::StreamExt;
use reader::{Album, ArtistCredit, CoverRef, PlaylistEntry, Track, TrackId};

use crate::cover::subsonic_cover_art_url;
use crate::server_ops::ServerConn;
use crate::subsonic::{
    Similar, SubsonicAlbum, SubsonicArtist, SubsonicClient, SubsonicPlaylist, SubsonicSong,
};
use crate::ytmusic::discover::{
    BrowsePage, DiscoverHome, DiscoverItem, DiscoverShelf, ItemActions, PageHeader, Privacy,
    ShelfLayout, YtArtist,
};

use super::{
    AlbumType, ArtistInfo, ArtistView, AuthOutcome, Capabilities, Check, CheckStep, FavoritesSync,
    LibraryActions, LibrarySnapshot, MediaSource, MixBasis, MixSeed, PlaylistDetails, PlaylistMeta,
    PlaylistOps, RadioPage, RadioSeeds, RadioStation, ReleaseKind, RemoteAlbum, RemotePlayQueue,
    RemotePlayRecord, SourceError, StreamInfo, mirror_added, mirror_created,
};

/// How many neighbours a radio start asks for.
const SIMILAR_SONGS_COUNT: usize = 50;

/// How many songs seed a playlist radio or mix. Each is one similarity
/// lookup, and the metadata fallback can take seconds per lookup.
const MIX_SEEDS: usize = 3;

/// How many of an artist's albums an artist mix reads songs from, spread over the discography.
const ARTIST_MIX_ALBUMS: usize = 5;

/// Albums per `getAlbumList2` page during a sync.
const ALBUM_PAGE: usize = 250;

/// Songs per `search3` page when the server supports empty-query dumps.
const SONG_PAGE: usize = 1000;

/// Concurrent `getAlbum.view` requests when falling back to per-album sync.
const ALBUM_SYNC_CONCURRENCY: usize = 8;

/// Items per Discover shelf.
const DISCOVER_SHELF_LIMIT: usize = 20;

const GENRE_PAGE_PREFIX: &str = "sub:genre:";

const CAPABILITIES: Capabilities = Capabilities {
    edit_tags: false,
    delete_from_disk: false,
    scan_folders: false,
    folders: false,
    browse_folders: false,
    external_devices: true,
    browser_playback: false,
    accounts: false,
    sync: true,
    downloads: true,
    uploads: false,
    storage_quota: false,
    discover: true,
    dont_recommend: false,
    music_videos: false,
    radio: RadioSeeds {
        track: true,
        playlist: true,
        search: false,
        album: true,
        artist: true,
        tracks: true,
    },
    play_queue: true,
    playlists: PlaylistOps::Reorder,
    artist_view: ArtistView::Library,
    albums: AlbumType::Standard,
    favorites_sync: FavoritesSync::Instant,
    account_avatar: false,
    stream_quality: true,
    explicit_flags: true,
    watch_history: false,
    complete_play_history: false,
    ratings: true,
    artist_info: true,
    radio_stations: true,
    sonic_path: true,
    library_actions: LibraryActions {
        playlist_details: true,
        ..LibraryActions::NONE
    },
};

pub(super) struct SubsonicSource {
    db: Db,
    source: Source,
    service: MusicService,
    client: SubsonicClient,
}

impl SubsonicSource {
    pub(super) fn new(db: Db, source: Source, conn: &ServerConn) -> Self {
        Self {
            db,
            source,
            service: conn.service,
            client: SubsonicClient::new(&conn.url, &conn.user_id, &conn.token),
        }
    }

    fn track(&self, song: SubsonicSong) -> Track {
        song_to_track(self.service, song, None)
    }

    fn cover_url(&self, cover_art: Option<&str>, size: u32) -> Option<String> {
        let id = cover_art.filter(|id| !id.is_empty())?;
        subsonic_cover_art_url(
            self.client.base_url(),
            self.client.username(),
            self.client.password(),
            id,
            Some(size),
        )
        .ok()
    }

    fn album_tile(&self, album: SubsonicAlbum) -> DiscoverItem {
        let artist = album.artist.unwrap_or_default();
        let subtitle = match (artist, album.year.filter(|y| *y > 0)) {
            (artist, Some(year)) if !artist.is_empty() => format!("{artist} • {year}"),
            (artist, _) => artist,
        };
        let thumbnail = self.cover_url(album.cover_art.as_deref(), 512);
        DiscoverItem::Album {
            browse_id: album_ref(self.service, &album.id),
            title: album.name,
            subtitle,
            thumbnail,
            actions: ItemActions::default(),
            explicit: false,
        }
    }

    fn artist_tile(&self, artist: SubsonicArtist) -> DiscoverItem {
        let thumbnail = self.cover_url(artist.cover_art.as_deref(), 512);
        DiscoverItem::Artist {
            channel_id: artist.id,
            name: artist.name,
            subtitle: None,
            thumbnail,
            actions: ItemActions::default(),
        }
    }

    /// Fetch every song via OpenSubsonic `search3.view?query=""`. Returns `None`
    /// when the server does not support empty-query dumps so the caller falls
    /// back to per-album fetches.
    async fn fetch_all_songs_via_search(
        &self,
        album_fallbacks: &HashMap<String, (String, String, String)>,
        on_progress: &Arc<dyn Fn(String) + Send + Sync>,
    ) -> Result<Option<(Vec<Track>, Vec<db::ServerTrackStats>, Vec<RemotePlayRecord>)>, SourceError>
    {
        let mut tracks = Vec::new();
        let mut track_stats = Vec::new();
        let mut play_history = Vec::new();
        let mut seen = HashSet::new();
        let mut offset = 0;
        let page_size = if self.client.bandcamp { 100 } else { SONG_PAGE };
        loop {
            let page = match self.client.search_all_songs_page(offset, page_size).await {
                Ok(page) => page,
                Err(SourceError::Auth) => return Err(SourceError::Auth),
                Err(_) if offset == 0 => return Ok(None),
                Err(error) => return Err(error),
            };
            if page.is_empty() {
                break;
            }
            let count = page.len();
            let previous = tracks.len();
            for song in page {
                if !seen.insert(song.id.clone()) {
                    continue;
                }
                if let Some(stats) = song_stats(&song) {
                    track_stats.push(stats);
                }
                if let Some(record) = song_play_record(&song) {
                    play_history.push(record);
                }
                let fallback = song
                    .album_id
                    .as_deref()
                    .and_then(|id| album_fallbacks.get(id))
                    .map(|(aid, name, artist)| (aid.as_str(), name.as_str(), artist.as_str()));
                tracks.push(song_to_track(self.service, song, fallback));
            }
            offset += count;
            on_progress(format!("Synced {} tracks", tracks.len()));
            if count < page_size {
                break;
            }
            if tracks.len() == previous {
                return Err(SourceError::Backend(
                    "Subsonic search repeated a full page".into(),
                ));
            }
        }
        Ok((!tracks.is_empty()).then_some((tracks, track_stats, play_history)))
    }
}

fn song_stats(song: &SubsonicSong) -> Option<db::ServerTrackStats> {
    let stats = db::ServerTrackStats {
        track_key: song.id.clone(),
        play_count: song.play_count,
        last_played_at: song.last_played(),
        rating: song.rating(),
    };
    (stats.play_count.is_some() || stats.last_played_at.is_some() || stats.rating.is_some())
        .then_some(stats)
}

fn song_play_record(song: &SubsonicSong) -> Option<RemotePlayRecord> {
    let count = song.play_count.filter(|count| *count > 0)?;
    Some(RemotePlayRecord {
        track_key: song.id.clone(),
        count: u64::from(count),
        last_played_at: song.last_played(),
    })
}

fn release_kind(types: &[String]) -> Option<ReleaseKind> {
    for raw in types {
        let lower = raw.to_ascii_lowercase();
        if lower == "single" {
            return Some(ReleaseKind::Single);
        }
        if lower == "ep" {
            return Some(ReleaseKind::Ep);
        }
        if lower == "audiobook" {
            return Some(ReleaseKind::Audiobook);
        }
        if lower == "album" {
            return Some(ReleaseKind::Album);
        }
    }
    None
}

fn album_ref(service: MusicService, album_id: &str) -> String {
    CoverRef::stored_item_ref(service, album_id, None)
}

fn cover_ref(service: MusicService, cover_art: Option<&str>) -> String {
    match cover_art.filter(|id| !id.is_empty()) {
        Some(id) => CoverRef::stored_item_ref(service, id, None),
        None => CoverRef::NO_COVER.to_string(),
    }
}

fn album_item_id(stored: &str) -> &str {
    ["subsonic:", "custom:"]
        .into_iter()
        .find_map(|prefix| stored.strip_prefix(prefix))
        .and_then(|rest| rest.split(':').next())
        .filter(|id| !id.is_empty())
        .unwrap_or(stored)
}

/// A song as a track, its album and artist falling back to the album it was
/// listed under when the song itself leaves them out.
fn song_to_track(
    service: MusicService,
    song: SubsonicSong,
    album: Option<(&str, &str, &str)>,
) -> Track {
    crate::subsonic::song_to_track(service, song, album)
}

fn playlist_meta(service: MusicService, playlist: SubsonicPlaylist) -> PlaylistMeta {
    let image_tag = playlist
        .cover_art
        .as_deref()
        .filter(|id| !id.is_empty())
        .map(|id| CoverRef::stored_item_ref(service, id, None));
    PlaylistMeta {
        id: playlist.id,
        name: playlist.name,
        image_tag,
    }
}

/// `count` songs spread over the whole list, so a long playlist is not seeded by its opening alone.
fn spread<T>(items: &[T], count: usize) -> Vec<&T> {
    let seeds = count.min(items.len());
    (0..seeds)
        .map(|seed| &items[seed * items.len() / seeds])
        .collect()
}

/// Each seed's neighbours interleaved by rank, without the seed songs and without repeats.
fn blend(
    playlist: &HashSet<String>,
    lists: Vec<Vec<SubsonicSong>>,
    limit: usize,
) -> Vec<SubsonicSong> {
    let mut seen = playlist.clone();
    let mut lists: Vec<_> = lists.into_iter().map(Vec::into_iter).collect();
    let mut blended = Vec::new();
    while blended.len() < limit {
        let round: Vec<SubsonicSong> = lists.iter_mut().filter_map(Iterator::next).collect();
        if round.is_empty() {
            break;
        }
        for song in round {
            if seen.insert(song.id.clone()) {
                blended.push(song);
            }
        }
    }
    blended.truncate(limit);
    blended
}

/// The strongest basis of several lookups: sonic if any was, else metadata if any was, else none.
fn strongest(bases: impl IntoIterator<Item = Option<MixBasis>>) -> Option<MixBasis> {
    let bases: Vec<MixBasis> = bases.into_iter().flatten().collect();
    if bases.contains(&MixBasis::Sonic) {
        return Some(MixBasis::Sonic);
    }
    bases.first().copied()
}

/// Host of the "Read more" link a Last.fm biography ends with.
const READ_MORE_HOST: &str = "last.fm";

/// Tags that end a line or paragraph, so their text must not run into the next.
const LINE_BREAK_TAGS: [&str; 6] = ["p", "br", "div", "li", "ul", "ol"];

/// Whether a tag's inside, such as `/p` or `br /`, is one of [`LINE_BREAK_TAGS`].
fn breaks_line(tag: &str) -> bool {
    let name: String = tag
        .trim_start_matches('/')
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect();
    LINE_BREAK_TAGS.contains(&name.to_ascii_lowercase().as_str())
}

/// Plain text of a Last.fm biography: its "Read more" anchor goes with its label, other tags only lose their markup.
fn plain_biography(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        text.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>') else {
            // Not a tag: a lone `<` in the text.
            text.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let tag = &rest[open + 1..open + close];
        rest = &rest[open + close + 1..];
        if breaks_line(tag) && !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        if !tag.starts_with(['a', 'A'])
            || tag.len() > 1 && !tag[1..].starts_with(char::is_whitespace)
            || !tag.to_ascii_lowercase().contains(READ_MORE_HOST)
        {
            continue;
        }
        // Skip the anchor's label up to its closing tag.
        let lower = rest.to_ascii_lowercase();
        rest = lower
            .find("</a>")
            .map_or("", |end| &rest[end + "</a>".len()..]);
    }
    text.push_str(rest);

    text.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .trim()
        .to_string()
}

impl SubsonicSource {
    /// Songs like the seeds', blended by rank and without the seeds themselves.
    async fn mix_of(&self, ids: &[String]) -> Result<RadioPage, SourceError> {
        let excluded: HashSet<String> = ids.iter().cloned().collect();
        let per_seed = SIMILAR_SONGS_COUNT.div_ceil(MIX_SEEDS);

        let mut bases = Vec::new();
        let mut lists = Vec::new();
        let mut any_ok = false;
        let mut first_err: Option<SourceError> = None;
        for seed in spread(ids, MIX_SEEDS) {
            match self.client.get_similar_songs(seed, per_seed).await {
                Ok(similar) => {
                    any_ok = true;
                    bases.push(similar.basis);
                    lists.push(similar.songs);
                }
                Err(SourceError::Auth) => return Err(SourceError::Auth),
                Err(e) => {
                    tracing::debug!("mix seed {seed} failed: {e}");
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                }
            }
        }
        if !any_ok && let Some(err) = first_err {
            return Err(err);
        }

        Ok(RadioPage {
            tracks: blend(&excluded, lists, SIMILAR_SONGS_COUNT)
                .into_iter()
                .map(|song| self.track(song))
                .collect(),
            more: None,
            basis: strongest(bases),
        })
    }

    /// The songs of each album, which a mix seeds from; an album that cannot be read is skipped.
    async fn album_song_ids(&self, album_refs: &[String]) -> Result<Vec<String>, SourceError> {
        let mut ids = Vec::new();
        let mut any_ok = false;
        let mut first_err: Option<SourceError> = None;
        for stored in album_refs {
            let id = album_item_id(stored);
            match self.client.get_album_songs(id).await {
                Ok(songs) => {
                    any_ok = true;
                    ids.extend(songs.into_iter().map(|song| song.id));
                }
                Err(SourceError::Auth) => return Err(SourceError::Auth),
                Err(e) => {
                    tracing::debug!("mix album {id} failed: {e}");
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                }
            }
        }
        if !any_ok && let Some(err) = first_err {
            return Err(err);
        }
        Ok(ids)
    }

    /// Songs from a few of each artist's albums, spread over the discography.
    async fn artist_song_ids(&self, artist_ids: &[String]) -> Result<Vec<String>, SourceError> {
        let mut ids = Vec::new();
        let mut any_ok = false;
        let mut first_err: Option<SourceError> = None;
        for artist_id in artist_ids {
            let albums = match self.client.get_artist_albums(artist_id).await {
                Ok(albums) => {
                    any_ok = true;
                    albums
                }
                Err(SourceError::Auth) => return Err(SourceError::Auth),
                Err(e) => {
                    tracing::debug!("mix artist {artist_id} failed: {e}");
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                    continue;
                }
            };
            let album_refs: Vec<String> = spread(&albums, ARTIST_MIX_ALBUMS)
                .into_iter()
                .map(|album| album.id.clone())
                .collect();
            ids.extend(self.album_song_ids(&album_refs).await?);
        }
        if !any_ok && let Some(err) = first_err {
            return Err(err);
        }
        Ok(ids)
    }
}

#[async_trait]
impl MediaSource for SubsonicSource {
    fn source(&self) -> &Source {
        &self.source
    }

    fn db(&self) -> &Db {
        &self.db
    }

    fn capabilities(&self) -> Capabilities {
        if self.client.bandcamp {
            return Capabilities {
                play_queue: false,
                external_devices: false,
                stream_quality: false,
                ratings: false,
                radio: RadioSeeds::NONE,
                radio_stations: false,
                sonic_path: false,
                ..CAPABILITIES
            };
        }
        CAPABILITIES
    }

    async fn validate(&self) -> AuthOutcome {
        match self.client.ping().await {
            Ok(()) => AuthOutcome::Valid,
            Err(SourceError::Auth) => AuthOutcome::Expired,
            Err(_) => AuthOutcome::Unreachable,
        }
    }

    async fn diagnose(&self) -> Vec<Check> {
        match self.client.server_info().await {
            Ok(info) => {
                let server_desc = match (&info.server_type, &info.server_version) {
                    (Some(kind), Some(ver)) => format!("{kind} {ver}"),
                    (Some(kind), None) => kind.clone(),
                    (None, Some(ver)) => format!("Subsonic {ver}"),
                    (None, None) => "Subsonic".to_string(),
                };
                let reach = if info.open_subsonic {
                    format!("{server_desc} (OpenSubsonic)")
                } else {
                    server_desc
                };
                vec![
                    Check::of(CheckStep::Reach, Ok(()), |()| reach),
                    Check::of(CheckStep::Session, Ok(()), |()| "accepted".to_string()),
                ]
            }
            Err(SourceError::Auth) => vec![
                Check::of(CheckStep::Reach, Ok(()), |()| "reachable".to_string()),
                Check::of(
                    CheckStep::Session,
                    Err("the sign-in is no longer accepted".to_string()),
                    |()| String::new(),
                ),
            ],
            Err(error) => vec![
                Check::of(CheckStep::Reach, Err(error.to_string()), |()| String::new()),
                Check::skipped(CheckStep::Session, "server could not be reached"),
            ],
        }
    }

    async fn fetch_library(&self) -> Result<LibrarySnapshot, SourceError> {
        self.fetch_library_with_progress(Arc::new(|_| {})).await
    }

    async fn fetch_library_with_progress(
        &self,
        on_progress: Arc<dyn Fn(String) + Send + Sync>,
    ) -> Result<LibrarySnapshot, SourceError> {
        let mut albums = Vec::new();
        let mut album_entries: Vec<(String, String, String, String)> = Vec::new();
        let artists = self.fetch_artists().await.unwrap_or_default();

        let mut offset = 0;
        let mut album_error = None;
        loop {
            let page = match self.client.get_album_list(offset, ALBUM_PAGE).await {
                Ok(page) => page,
                Err(error @ SourceError::Backend(_)) if self.client.bandcamp && offset == 0 => {
                    album_error = Some(error);
                    break;
                }
                Err(error) => return Err(error),
            };
            if page.is_empty() {
                break;
            }
            let count = page.len();
            for album in page {
                let album_id = album_ref(self.service, &album.id);
                let album_artist = album.artist.clone().unwrap_or_default();
                let cover = cover_ref(self.service, album.cover_art.as_deref());
                albums.push(Album {
                    id: album_id.clone(),
                    title: album.name.clone(),
                    artist: album_artist.clone(),
                    genre: album.genre.clone().unwrap_or_default(),
                    year: album.year.unwrap_or(0),
                    cover_path: Some(PathBuf::from(cover)),
                    manual_cover: false,
                    artist_key: album.artist_id.clone(),
                    artist_id: album.artist_id.clone(),
                });
                album_entries.push((album.id, album_id, album.name, album_artist));
            }
            offset += count;
            on_progress(format!("Synced {} albums", albums.len()));
            if count < ALBUM_PAGE {
                break;
            }
        }

        let fallbacks: HashMap<String, (String, String, String)> = album_entries
            .iter()
            .map(|(raw, stored, name, artist)| {
                (raw.clone(), (stored.clone(), name.clone(), artist.clone()))
            })
            .collect();

        if let Some((tracks, track_stats, play_history)) = self
            .fetch_all_songs_via_search(&fallbacks, &on_progress)
            .await?
        {
            if self.client.bandcamp {
                let listed: HashSet<_> = fallbacks.values().map(|(id, _, _)| id.as_str()).collect();
                let mut synthesized = HashMap::<&str, usize>::new();
                for track in &tracks {
                    if track.album_id.is_empty() || listed.contains(track.album_id.as_str()) {
                        continue;
                    }
                    let artist_id = track.credits.first().and_then(|credit| credit.id.clone());
                    if let Some(&index) = synthesized.get(track.album_id.as_str()) {
                        let album = &mut albums[index];
                        if album.title.trim().is_empty() {
                            album.title.clone_from(&track.album);
                        }
                        if album.artist.trim().is_empty() && !track.artist.trim().is_empty() {
                            album.artist.clone_from(&track.artist);
                            album.artist_key = artist_id.clone();
                            album.artist_id = artist_id;
                        }
                        continue;
                    }
                    synthesized.insert(&track.album_id, albums.len());
                    albums.push(Album {
                        id: track.album_id.clone(),
                        title: track.album.clone(),
                        artist: track.artist.clone(),
                        genre: String::new(),
                        year: 0,
                        cover_path: track.cover.as_ref().map(PathBuf::from),
                        manual_cover: false,
                        artist_key: artist_id.clone(),
                        artist_id,
                    });
                }
            }
            return Ok(LibrarySnapshot {
                albums,
                tracks,
                artists,
                track_stats,
                play_history,
            });
        }
        if let Some(error) = album_error {
            return Err(error);
        }

        // Plain Subsonic servers reject or ignore empty search3 queries, so fetch
        // album tracklists concurrently instead.
        let results: Vec<Result<(String, String, String, Vec<SubsonicSong>), SourceError>> =
            futures_util::stream::iter(album_entries.into_iter().map(
                |(raw_id, album_id, album_name, album_artist)| async move {
                    let songs =
                        self.client
                            .get_album_songs(&raw_id)
                            .await
                            .map_err(|e| match e {
                                SourceError::Backend(message) => SourceError::Backend(format!(
                                    "failed to fetch songs for album {raw_id}: {message}"
                                )),
                                kind => kind,
                            })?;
                    Ok((album_id, album_name, album_artist, songs))
                },
            ))
            .buffered(ALBUM_SYNC_CONCURRENCY)
            .collect()
            .await;

        let mut tracks = Vec::new();
        let mut track_stats = Vec::new();
        let mut play_history = Vec::new();
        let mut seen = HashSet::new();
        for result in results {
            let (album_id, album_name, album_artist, songs) = result?;
            for song in songs {
                if !seen.insert(song.id.clone()) {
                    continue;
                }
                if let Some(stats) = song_stats(&song) {
                    track_stats.push(stats);
                }
                if let Some(record) = song_play_record(&song) {
                    play_history.push(record);
                }
                let mut track = song_to_track(
                    self.service,
                    song,
                    Some((&album_id, &album_name, &album_artist)),
                );
                track.album_id = album_id.clone();
                tracks.push(track);
            }
        }

        Ok(LibrarySnapshot {
            albums,
            tracks,
            artists,
            track_stats,
            play_history,
        })
    }

    async fn fetch_artists(&self) -> Result<Vec<(ArtistCredit, Option<String>)>, SourceError> {
        Ok(self
            .client
            .get_artists()
            .await?
            .into_iter()
            .map(|artist| {
                let photo = artist
                    .cover_art
                    .as_deref()
                    .filter(|id| !id.is_empty())
                    .map(|id| cover_ref(self.service, Some(id)));
                (ArtistCredit::linked(&artist.name, &artist.id), photo)
            })
            .collect())
    }

    async fn fetch_album_tracks(&self, album_id: &str) -> Result<Vec<Track>, SourceError> {
        Ok(self
            .client
            .get_album_songs(album_item_id(album_id))
            .await?
            .into_iter()
            .map(|song| self.track(song))
            .collect())
    }

    async fn fetch_album(&self, browse_id: &str) -> Result<RemoteAlbum, SourceError> {
        let raw_id = album_item_id(browse_id);
        let (detail, info) = tokio::join!(
            self.client.get_album_detail(raw_id),
            self.client.get_album_info(raw_id),
        );
        let detail = detail?
            .ok_or_else(|| SourceError::Backend(format!("Subsonic album not found: {raw_id}")))?;
        let album_id = album_ref(self.service, &detail.id);
        let artist_name = detail.artist.clone().unwrap_or_default();
        let tracks = detail
            .song
            .into_iter()
            .map(|song| {
                song_to_track(
                    self.service,
                    song,
                    Some((&album_id, &detail.name, &artist_name)),
                )
            })
            .collect();
        let info = info.ok().flatten();
        let thumbnail = self
            .cover_url(detail.cover_art.as_deref(), 800)
            .or_else(|| info.as_ref().and_then(|i| i.large_image_url.clone()));
        Ok(RemoteAlbum {
            browse_id: album_id,
            title: detail.name,
            artist: detail.artist,
            artist_id: detail.artist_id,
            year: detail.year.filter(|y| *y > 0).map(|y| y.to_string()),
            kind: release_kind(&detail.release_types),
            description: info.and_then(|i| i.notes),
            thumbnail,
            audio_playlist_id: None,
            tracks,
            actions: ItemActions::default(),
        })
    }

    async fn fetch_album_by_ref(&self, id: &str) -> Result<Option<RemoteAlbum>, SourceError> {
        let album = self.fetch_album(id).await?;
        Ok((!album.tracks.is_empty()).then_some(album))
    }

    async fn fetch_artist(&self, channel_id: &str) -> Result<YtArtist, SourceError> {
        let (detail, info) = tokio::join!(
            self.client.get_artist(channel_id),
            self.client.get_artist_info(channel_id, 12),
        );
        let detail = detail?.ok_or_else(|| {
            SourceError::Backend(format!("Subsonic artist not found: {channel_id}"))
        })?;
        let top_songs = self
            .client
            .get_top_songs(&detail.name, 10)
            .await
            .unwrap_or_default();
        let info = info.ok().flatten();

        let mut sections = Vec::new();
        if !top_songs.is_empty() {
            sections.push(DiscoverShelf {
                title: "Top songs".to_string(),
                strapline: None,
                more: None,
                items: top_songs
                    .into_iter()
                    .map(|song| {
                        DiscoverItem::Song(Box::new(self.track(song)), ItemActions::default())
                    })
                    .collect(),
                layout: ShelfLayout::List,
                continuation: None,
                search_filter: None,
            });
        }
        if !detail.album.is_empty() {
            sections.push(DiscoverShelf {
                title: "Albums".to_string(),
                strapline: None,
                more: None,
                items: detail
                    .album
                    .into_iter()
                    .map(|a| self.album_tile(a))
                    .collect(),
                layout: ShelfLayout::Carousel,
                continuation: None,
                search_filter: None,
            });
        }
        if let Some(similar) = info.as_ref().map(|i| &i.similar_artist)
            && !similar.is_empty()
        {
            sections.push(DiscoverShelf {
                title: "Similar artists".to_string(),
                strapline: None,
                more: None,
                items: similar
                    .iter()
                    .cloned()
                    .map(|a| self.artist_tile(a))
                    .collect(),
                layout: ShelfLayout::Carousel,
                continuation: None,
                search_filter: None,
            });
        }

        let banner_thumbnail = info
            .as_ref()
            .and_then(|i| i.large_image_url.clone())
            .or_else(|| self.cover_url(detail.cover_art.as_deref(), 1024));
        Ok(YtArtist {
            channel_id: detail.id,
            name: detail.name,
            subscribers: None,
            monthly_listeners: None,
            description: info
                .and_then(|i| i.biography)
                .map(|bio| plain_biography(&bio))
                .filter(|bio| !bio.is_empty()),
            banner_thumbnail,
            shuffle_ref: None,
            mix_ref: None,
            sections,
            actions: ItemActions::default(),
        })
    }

    async fn discover_home(&self) -> Result<DiscoverHome, SourceError> {
        let (newest, recent, frequent, highest, random, genres) = tokio::join!(
            self.client
                .get_album_list_by("newest", 0, DISCOVER_SHELF_LIMIT),
            self.client
                .get_album_list_by("recent", 0, DISCOVER_SHELF_LIMIT),
            self.client
                .get_album_list_by("frequent", 0, DISCOVER_SHELF_LIMIT),
            self.client
                .get_album_list_by("highest", 0, DISCOVER_SHELF_LIMIT),
            self.client
                .get_album_list_by("random", 0, DISCOVER_SHELF_LIMIT),
            self.client.get_genres(),
        );

        let mut any_ok = false;
        let mut first_err: Option<SourceError> = None;
        let mut record_err = |err: SourceError| -> Result<(), SourceError> {
            if matches!(err, SourceError::Auth) {
                return Err(SourceError::Auth);
            }
            tracing::debug!(%err, "Subsonic discover shelf failed");
            if first_err.is_none() {
                first_err = Some(err);
            }
            Ok(())
        };

        let mut shelves = Vec::new();
        for (title, list) in [
            ("Recently added", newest),
            ("Recently played", recent),
            ("Most played", frequent),
            ("Highest rated", highest),
            ("Rediscover", random),
        ] {
            match list {
                Ok(albums) => {
                    any_ok = true;
                    if !albums.is_empty() {
                        shelves.push(DiscoverShelf {
                            title: title.to_string(),
                            strapline: None,
                            more: None,
                            items: albums.into_iter().map(|a| self.album_tile(a)).collect(),
                            layout: ShelfLayout::Carousel,
                            continuation: None,
                            search_filter: None,
                        });
                    }
                }
                Err(err) => record_err(err)?,
            }
        }

        match genres {
            Ok(mut genres) => {
                any_ok = true;
                genres.retain(|g| {
                    !g.value.trim().is_empty() && (g.song_count > 0 || g.album_count > 0)
                });
                genres.sort_by_key(|b| std::cmp::Reverse(b.song_count));
                genres.truncate(24);
                if !genres.is_empty() {
                    shelves.push(DiscoverShelf {
                        title: "Genres".to_string(),
                        strapline: None,
                        more: None,
                        items: genres
                            .into_iter()
                            .map(|genre| DiscoverItem::Mood {
                                browse_id: format!("{GENRE_PAGE_PREFIX}{}", genre.value),
                                title: genre.value,
                                thumbnail: None,
                                accent: None,
                            })
                            .collect(),
                        layout: ShelfLayout::Carousel,
                        continuation: None,
                        search_filter: None,
                    });
                }
            }
            Err(err) => record_err(err)?,
        }

        if !any_ok && let Some(err) = first_err {
            return Err(err);
        }

        Ok(DiscoverHome {
            shelves,
            continuation: None,
        })
    }

    async fn browse_page(
        &self,
        id: &str,
        _continuation: Option<&str>,
    ) -> Result<BrowsePage, SourceError> {
        let Some(genre) = id.strip_prefix(GENRE_PAGE_PREFIX) else {
            return Err(SourceError::InvalidInput(format!(
                "unknown Subsonic catalog page: {id}"
            )));
        };
        let songs = self.client.get_songs_by_genre(genre, 50).await?;
        let mut shelves = Vec::new();
        if !songs.is_empty() {
            shelves.push(DiscoverShelf {
                title: "Tracks".to_string(),
                strapline: None,
                more: None,
                items: songs
                    .into_iter()
                    .map(|song| {
                        DiscoverItem::Song(Box::new(self.track(song)), ItemActions::default())
                    })
                    .collect(),
                layout: ShelfLayout::List,
                continuation: None,
                search_filter: None,
            });
        }
        Ok(BrowsePage {
            header: PageHeader::Title,
            title: genre.to_string(),
            shelves,
            ..BrowsePage::default()
        })
    }

    async fn related(&self, item_id: &str) -> Result<BrowsePage, SourceError> {
        let songs = self
            .client
            .get_similar_songs(item_id, DISCOVER_SHELF_LIMIT)
            .await?
            .songs;
        let mut shelves = Vec::new();
        if !songs.is_empty() {
            shelves.push(DiscoverShelf {
                title: "Similar tracks".to_string(),
                strapline: None,
                more: None,
                items: songs
                    .into_iter()
                    .map(|song| {
                        DiscoverItem::Song(Box::new(self.track(song)), ItemActions::default())
                    })
                    .collect(),
                layout: ShelfLayout::List,
                continuation: None,
                search_filter: None,
            });
        }
        Ok(BrowsePage {
            shelves,
            ..BrowsePage::default()
        })
    }

    async fn fetch_track(&self, item_id: &str) -> Result<Option<Track>, SourceError> {
        Ok(self
            .client
            .get_song(item_id)
            .await?
            .map(|song| self.track(song)))
    }

    async fn fetch_playlists(&self) -> Result<Vec<PlaylistMeta>, SourceError> {
        Ok(self
            .client
            .get_playlists()
            .await?
            .into_iter()
            .map(|playlist| playlist_meta(self.service, playlist))
            .collect())
    }

    async fn fetch_playlist_entries(&self, playlist_id: &str) -> Result<Vec<Track>, SourceError> {
        Ok(self
            .client
            .get_playlist_entries(playlist_id)
            .await?
            .into_iter()
            .map(|song| self.track(song))
            .collect())
    }

    async fn add_to_playlist(
        &self,
        playlist_id: &str,
        item_refs: &[String],
    ) -> Result<Vec<String>, SourceError> {
        let added = self.client.add_to_playlist(playlist_id, item_refs).await?;
        mirror_added(&self.db, &self.source, playlist_id, &added).await?;
        Ok(added)
    }

    async fn create_playlist(
        &self,
        name: &str,
        item_refs: &[String],
    ) -> Result<String, SourceError> {
        let id = self.client.create_playlist(name, item_refs).await?;
        mirror_created(&self.db, &self.source, &id, name, item_refs).await?;
        Ok(id)
    }

    async fn edit_playlist(
        &self,
        playlist_id: &str,
        details: &PlaylistDetails,
    ) -> Result<(), SourceError> {
        let public = details
            .privacy
            .map(|privacy| matches!(privacy, Privacy::Public));
        self.client
            .update_playlist_details(
                playlist_id,
                details.name.as_deref(),
                details.description.as_deref(),
                public,
            )
            .await
    }

    async fn remove_from_playlist(
        &self,
        playlist_id: &str,
        _: &Track,
        position: usize,
    ) -> Result<(), SourceError> {
        let position_u32 = u32::try_from(position)
            .map_err(|_| SourceError::InvalidInput("playlist position out of range".into()))?;
        self.client
            .remove_from_playlist(playlist_id, position_u32)
            .await?;
        self.remove_playlist_entry(playlist_id, position).await
    }

    async fn reorder_playlist(
        &self,
        playlist_id: &str,
        ordered: &[PlaylistEntry],
        _: &Track,
        _: usize,
    ) -> Result<(), SourceError> {
        let ids: Vec<&str> = ordered.iter().map(|entry| entry.key.as_str()).collect();
        self.client
            .reorder_playlist(playlist_id, &ids, ids.len())
            .await?;
        self.db
            .set_playlist_tracks(&self.source, playlist_id, ordered)
            .await
            .map_err(SourceError::from)
    }

    async fn delete_remote_playlist(&self, playlist_id: &str) -> Result<(), SourceError> {
        self.client.delete_playlist(playlist_id).await
    }

    async fn fetch_favorites(&self) -> Result<Vec<String>, SourceError> {
        self.client.get_starred_song_ids().await
    }

    async fn push_favorite(&self, item_id: &str, on: bool) -> Result<(), SourceError> {
        if on {
            self.client.star(item_id).await
        } else {
            self.client.unstar(item_id).await
        }
    }

    async fn set_rating(&self, item_id: &str, stars: u8) -> Result<(), SourceError> {
        self.client.set_rating(item_id, stars).await
    }

    async fn fetch_artist_info(&self, artist_id: &str) -> Result<Option<ArtistInfo>, SourceError> {
        let Some(info) = self.client.get_artist_info(artist_id, 20).await? else {
            return Ok(None);
        };
        let biography = info
            .biography
            .as_deref()
            .map(plain_biography)
            .filter(|text| !text.is_empty());
        let image = [info.large_image_url, info.medium_image_url]
            .into_iter()
            .flatten()
            .find(|url| !url.is_empty());
        let similar: Vec<ArtistCredit> = info
            .similar_artist
            .into_iter()
            .map(|artist| ArtistCredit::linked(artist.name, artist.id))
            .collect();
        let link = info.last_fm_url.filter(|url| !url.is_empty());
        if biography.is_none() && image.is_none() && similar.is_empty() && link.is_none() {
            return Ok(None);
        }

        Ok(Some(ArtistInfo {
            biography,
            image,
            similar,
            link,
        }))
    }

    async fn fetch_radio_stations(&self) -> Result<Vec<RadioStation>, SourceError> {
        Ok(self
            .client
            .get_radio_stations()
            .await?
            .into_iter()
            .map(|station| RadioStation {
                id: station.id,
                name: station.name,
                stream_url: station.stream_url,
                homepage: station.home_page_url.filter(|url| !url.is_empty()),
            })
            .collect())
    }

    async fn resolve_stream(
        &self,
        item_id: &str,
        quality: StreamQuality,
    ) -> Result<StreamInfo, SourceError> {
        Ok(StreamInfo {
            url: self.client.stream_url_for_quality(item_id, quality)?,
            guard: None,
            format: None,
            user_agent: None,
            duration_secs: None,
            bitrate: None,
            content_length: None,
            loudness_db: None,
        })
    }

    async fn start_radio(&self, seed_ref: &str) -> Result<RadioPage, SourceError> {
        let Similar { songs, basis } = self
            .client
            .get_similar_songs(seed_ref, SIMILAR_SONGS_COUNT)
            .await?;
        let similar: Vec<_> = songs
            .into_iter()
            .filter(|song| song.id != seed_ref)
            .collect();
        if similar.is_empty() {
            return Ok(RadioPage::last(Vec::new()));
        }

        let seed = self.client.get_song(seed_ref).await.unwrap_or_else(|e| {
            tracing::debug!("radio seed {seed_ref} lookup failed: {e}");
            None
        });
        Ok(RadioPage {
            tracks: seed
                .into_iter()
                .chain(similar)
                .map(|song| self.track(song))
                .collect(),
            more: None,
            basis,
        })
    }

    async fn start_playlist_radio(&self, playlist_ref: &str) -> Result<RadioPage, SourceError> {
        let ids: Vec<String> = self
            .client
            .get_playlist_entries(playlist_ref)
            .await?
            .into_iter()
            .map(|song| song.id)
            .collect();
        self.mix_of(&ids).await
    }

    async fn start_mix(&self, seed: MixSeed, refs: &[String]) -> Result<RadioPage, SourceError> {
        let ids = match seed {
            MixSeed::Tracks => refs.to_vec(),
            MixSeed::Album => self.album_song_ids(refs).await?,
            MixSeed::Artist => self.artist_song_ids(refs).await?,
        };
        self.mix_of(&ids).await
    }

    async fn sonic_path(
        &self,
        from_id: &str,
        to_id: &str,
        count: u32,
    ) -> Result<RadioPage, SourceError> {
        let songs = self
            .client
            .find_sonic_path(from_id, to_id, count as usize)
            .await?;
        Ok(RadioPage {
            tracks: songs.into_iter().map(|song| self.track(song)).collect(),
            more: None,
            basis: Some(MixBasis::Sonic),
        })
    }

    async fn save_play_queue(
        &self,
        queue: &[Track],
        current_index: usize,
        position_ms: u64,
    ) -> Result<bool, SourceError> {
        let mut ids = Vec::with_capacity(queue.len());
        for track in queue {
            match &track.id {
                TrackId::Server { service, item_id } if *service == self.service => {
                    ids.push(item_id.clone())
                }
                _ => return Ok(false),
            }
        }
        let current = (!ids.is_empty() && current_index < ids.len()).then_some(current_index);
        let position = (!ids.is_empty()).then_some(position_ms);
        self.client.save_play_queue(&ids, current, position).await?;
        Ok(true)
    }

    async fn get_play_queue(&self) -> Result<Option<RemotePlayQueue>, SourceError> {
        let Some(queue) = self.client.get_play_queue().await? else {
            return Ok(None);
        };
        Ok(Some(RemotePlayQueue {
            tracks: queue
                .entry
                .into_iter()
                .map(|song| self.track(song))
                .collect(),
            current_id: queue.current,
            position_ms: queue.position.unwrap_or(0),
            changed_by: queue.changed_by,
        }))
    }

    async fn scrobble_now_playing(&self, item_id: &str) -> Result<(), SourceError> {
        self.client.scrobble(item_id, false).await
    }

    async fn scrobble(&self, item_id: &str) -> Result<(), SourceError> {
        self.client.scrobble(item_id, true).await
    }

    async fn push_play(&self, item_id: &str, played_at: Option<i64>) -> Result<bool, SourceError> {
        let time_ms = played_at.and_then(|secs| secs.checked_mul(1000));
        self.client.scrobble_at(item_id, true, time_ms).await?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;
    use crate::subsonic::credits_of;

    fn subsonic_ok(data: serde_json::Value) -> (u16, String) {
        let mut response = serde_json::json!({
            "status": "ok",
            "version": "1.16.1",
            "type": "navidrome",
            "serverVersion": "0.55.0",
            "openSubsonic": true
        });
        if let (Some(response), Some(data)) = (response.as_object_mut(), data.as_object()) {
            response.extend(data.clone());
        }
        (
            200,
            serde_json::json!({ "subsonic-response": response }).to_string(),
        )
    }

    async fn fake_subsonic(
        routes: HashMap<&'static str, (u16, String)>,
    ) -> (String, Arc<Mutex<Vec<(String, String, String)>>>) {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let requests = Arc::clone(&seen);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buffer = vec![0u8; 32 * 1024];
                let read = stream.read(&mut buffer).await.unwrap_or(0);
                let raw = String::from_utf8_lossy(&buffer[..read]).into_owned();
                let (head, body_part) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
                let mut words = head.split_whitespace();
                let method = words.next().unwrap_or_default().to_string();
                let target = words.next().unwrap_or_default().to_string();
                requests
                    .lock()
                    .unwrap()
                    .push((method, target.clone(), body_part.to_string()));
                let path = target.split('?').next().unwrap_or_default();
                let (status, body) = routes.get(path).cloned().unwrap_or((404, String::new()));
                let reply = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes()).await;
            }
        });
        (format!("http://{address}"), seen)
    }

    async fn source_for(url: &str) -> SubsonicSource {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = db::init(&dir.path().join("test.db")).await.expect("db");
        std::mem::forget(dir);
        SubsonicSource::new(
            db,
            Source::Server("sub-1".into()),
            &ServerConn {
                service: MusicService::Subsonic,
                url: url.to_string(),
                token: "pw".into(),
                user_id: "alice".into(),
                device_id: "dev".into(),
                apple_music_storefront: String::new(),
                apple_music_language: String::new(),
                account: None,
                folders: Vec::new(),
                plugin_service: None,
            },
        )
    }

    #[test]
    fn spread_takes_as_many_seeds_as_it_can() {
        let four = [0, 1, 2, 3];
        let ten: Vec<usize> = (0..10).collect();

        assert_eq!(spread(&four, 3), [&0, &1, &2]);
        assert_eq!(spread(&ten, 3), [&0, &3, &6]);
        assert_eq!(spread(&four[..2], 3), [&0, &1]);
        assert!(spread(&four, 0).is_empty());
        assert!(spread::<usize>(&[], 3).is_empty());
    }

    fn song(id: &str, album_id: Option<&str>) -> SubsonicSong {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "title": "Song",
            "album": "Album",
            "albumId": album_id,
            "artist": "Ada",
            "coverArt": "al-1_5f3a",
        }))
        .expect("valid Subsonic song")
    }

    #[test]
    fn a_mix_is_sonic_if_any_seed_was_else_metadata_else_none() {
        let (sonic, meta) = (Some(MixBasis::Sonic), Some(MixBasis::Metadata));
        assert_eq!(strongest([meta, sonic, None]), sonic);
        assert_eq!(strongest([None, meta]), meta);
        assert_eq!(strongest([None, None]), None);
        assert_eq!(strongest([]), None);
    }

    #[test]
    fn seeds_spread_over_the_whole_list() {
        let items: Vec<u32> = (0..10).collect();
        assert_eq!(spread(&items, 3), [&0, &3, &6]);
        assert_eq!(spread(&items[..2], 3), [&0, &1]);
    }

    #[test]
    fn a_blend_leaves_out_its_seeds_and_repeats() {
        let seeds: HashSet<String> = ["a".to_string()].into();
        let lists = vec![
            vec![song("a", None), song("b", None), song("c", None)],
            vec![song("b", None), song("d", None)],
        ];
        let ids: Vec<String> = blend(&seeds, lists, 10).into_iter().map(|s| s.id).collect();
        assert_eq!(ids, ["b", "d", "c"]);
    }

    #[test]
    fn a_biography_loses_its_markup_and_read_more_anchor() {
        let html = "Ada &amp; Co play <b>jazz</b>. <a target=\"_blank\" href=\"https://www.last.fm/music/Ada\" rel=\"nofollow\">Read more on Last.fm</a>";
        assert_eq!(plain_biography(html), "Ada & Co play jazz.");
        assert_eq!(plain_biography("<abbr>x</abbr> 1 < 2"), "x 1 < 2");
    }

    #[test]
    fn a_biography_keeps_block_and_line_breaks_apart() {
        assert_eq!(
            plain_biography("<p>First.</p><p>Second.</p>"),
            "First.\nSecond."
        );
        assert_eq!(plain_biography("a<br>b<br/>c"), "a\nb\nc");
        assert_eq!(plain_biography("<p>One</p><br><p>Two</p>"), "One\nTwo");
        assert_eq!(plain_biography("<b>bo</b>ld"), "bold");
    }

    #[test]
    fn a_biography_keeps_the_label_of_other_links() {
        let html = "Formed in <a href=\"/places/Paris\">Paris</a>.";
        assert_eq!(plain_biography(html), "Formed in Paris.");
    }

    #[test]
    fn blend_interleaves_seeds_by_rank() {
        let ids = |songs: Vec<SubsonicSong>| songs.into_iter().map(|s| s.id).collect::<Vec<_>>();
        let lists = vec![
            vec![song("a1", None), song("a2", None)],
            vec![song("b1", None), song("b2", None)],
        ];

        assert_eq!(
            ids(blend(&HashSet::new(), lists, 10)),
            ["a1", "b1", "a2", "b2"]
        );
    }

    #[test]
    fn an_album_keeps_one_id_and_its_cover_stays_an_unsigned_ref() {
        let first = song_to_track(MusicService::Custom, song("s1", Some("al-1")), None);
        let again = song_to_track(MusicService::Custom, song("s1", Some("al-1")), None);
        let sibling = song_to_track(MusicService::Custom, song("s2", Some("al-1")), None);
        assert_eq!(first.album_id, "custom:al-1");
        assert_eq!(first.album_id, again.album_id);
        assert_eq!(first.album_id, sibling.album_id);
        assert_eq!(first.cover, again.cover);
        assert_eq!(first.cover.as_deref(), Some("custom:al-1_5f3a"));
        assert_eq!(album_item_id(&first.album_id), "al-1");
    }

    #[test]
    fn a_song_without_an_album_is_filed_under_no_album() {
        let track = song_to_track(MusicService::Subsonic, song("s1", None), None);
        assert_eq!(track.album_id, "");
    }

    #[test]
    fn stored_album_refs_are_reduced_to_provider_ids() {
        assert_eq!(album_item_id("subsonic:album-42:urlhex_00"), "album-42");
        assert_eq!(album_item_id("custom:album-7"), "album-7");
        assert_eq!(album_item_id("already-raw"), "already-raw");
    }

    #[test]
    fn playlist_cover_art_is_kept_as_an_id() {
        let playlist: SubsonicPlaylist = serde_json::from_value(serde_json::json!({
            "id": "playlist-1",
            "name": "Mix",
            "songCount": 3,
            "coverArt": "playlist-cover-1"
        }))
        .expect("valid Subsonic playlist");
        let meta = playlist_meta(MusicService::Subsonic, playlist);
        assert_eq!(meta.image_tag.as_deref(), Some("subsonic:playlist-cover-1"));

        let bare = playlist_meta(
            MusicService::Subsonic,
            SubsonicPlaylist {
                id: "playlist-2".into(),
                name: "Mix".into(),
                cover_art: None,
            },
        );
        assert!(bare.image_tag.is_none());
    }

    #[test]
    fn open_subsonic_artists_credit_each_collaborator() {
        let song: SubsonicSong = serde_json::from_value(serde_json::json!({
            "id": "song-1",
            "title": "Collab",
            "artist": "Ada feat. Boris",
            "artistId": "joined",
            "artists": [{ "id": "ar-1", "name": "Ada" }, { "id": "ar-2", "name": "Boris" }]
        }))
        .expect("valid OpenSubsonic song");

        let credits = credits_of(&song, "Ada feat. Boris");
        let named: Vec<_> = credits
            .iter()
            .map(|credit| (credit.name.as_str(), credit.id.as_deref()))
            .collect();
        assert_eq!(named, [("Ada", Some("ar-1")), ("Boris", Some("ar-2"))]);
    }

    #[test]
    fn plain_subsonic_song_keeps_its_one_credit() {
        let song: SubsonicSong = serde_json::from_value(serde_json::json!({
            "id": "song-1",
            "title": "Collab",
            "artist": "Ada feat. Boris",
            "artistId": "ar-9"
        }))
        .expect("valid Subsonic song");

        let credits = credits_of(&song, "Ada feat. Boris");
        assert_eq!(credits.len(), 1);
        assert_eq!(credits[0].name, "Ada feat. Boris");
        assert_eq!(credits[0].id.as_deref(), Some("ar-9"));
    }

    #[test]
    fn an_open_subsonic_song_carries_its_sample_rate_and_bitrate() {
        let song: SubsonicSong = serde_json::from_value(serde_json::json!({
            "id": "song-1",
            "title": "Hi-res",
            "bitRate": 2_304,
            "samplingRate": 96_000,
            "bitDepth": 24,
            "playCount": 9
        }))
        .expect("valid OpenSubsonic song");
        assert_eq!(song.bit_depth, Some(24));

        let track = song_to_track(MusicService::Subsonic, song, None);
        assert_eq!(track.khz, 96_000);
        assert_eq!(track.bitrate, 2_304);
        assert_eq!(track.bit_depth, 24);
        assert_eq!(track.plays.as_deref(), Some("9"));
    }

    #[test]
    fn release_types_map_to_release_kind() {
        assert_eq!(release_kind(&["Single".into()]), Some(ReleaseKind::Single));
        assert_eq!(release_kind(&["EP".into()]), Some(ReleaseKind::Ep));
        assert_eq!(release_kind(&["Album".into()]), Some(ReleaseKind::Album));
        assert_eq!(release_kind(&[]), None);
    }

    #[tokio::test]
    async fn bandcamp_fills_missing_album_fields_only_for_unlisted_albums() {
        let (url, _) = fake_subsonic(HashMap::from([
            ("/rest/getAlbumList2.view", subsonic_ok(serde_json::json!({
                "albumList2": {"album": [{"id": "a", "name": "Listed"}]}
            }))),
            ("/rest/search3.view", subsonic_ok(serde_json::json!({
                "searchResult3": {"song": [
                    {"id": "1", "title": "First", "albumId": "b"},
                    {"id": "2", "title": "Second", "albumId": "b", "album": "Found"},
                    {"id": "3", "title": "Third", "albumId": "b", "album": "Other", "artist": "Ada", "artistId": "ar"},
                    {"id": "4", "title": "Fourth", "albumId": "a", "album": "Other", "artist": "Guest"}
                ]}
            }))),
        ])).await;
        let mut source = source_for(&url).await;
        source.client.bandcamp = true;
        let albums = source.fetch_library().await.unwrap().albums;
        assert_eq!(albums.len(), 2);
        assert_eq!(albums[0].title, "Listed");
        assert!(albums[0].artist.is_empty());
        assert_eq!(albums[1].title, "Found");
        assert_eq!(albums[1].artist, "Ada");
        assert_eq!(albums[1].artist_id.as_deref(), Some("ar"));
        assert_eq!(albums[1].artist_key, albums[1].artist_id);
    }

    #[tokio::test]
    async fn bandcamp_sync_survives_an_album_list_error_and_keeps_playlist_entries() {
        let song = serde_json::json!({
            "id": "s-1", "title": "Track", "albumId": "al-1", "album": "One",
            "artist": "Ada", "artistId": "ar-1", "coverArt": "art"
        });
        let (url, seen) = fake_subsonic(HashMap::from([
            ("/api/subsonic/rest/ping.view", subsonic_ok(serde_json::json!({}))),
            ("/api/subsonic/rest/getAlbumList2.view", (500, String::new())),
            ("/api/subsonic/rest/search3.view", subsonic_ok(serde_json::json!({
                "searchResult3": { "song": [song, { "id": "s-2", "title": "Two", "albumId": "al-1" }] }
            }))),
            ("/api/subsonic/rest/getPlaylists.view", subsonic_ok(serde_json::json!({
                "playlists": { "playlist": [{"id": "pl-1", "name": "Mix"}] }
            }))),
            ("/api/subsonic/rest/getPlaylist.view", subsonic_ok(serde_json::json!({
                "playlist": { "entry": [song] }
            }))),
        ])).await;
        let mut source = source_for(&format!("{url}/api/subsonic")).await;
        source.client.bandcamp = true;
        assert!(matches!(source.validate().await, AuthOutcome::Valid));
        let snapshot = source.fetch_library().await.unwrap();
        assert_eq!(snapshot.tracks.len(), 2);
        assert_eq!(snapshot.albums.len(), 1);
        assert_eq!(snapshot.albums[0].title, "One");
        assert_eq!(snapshot.tracks[0].album_id, snapshot.albums[0].id);
        let playlists = source.fetch_playlists().await.unwrap();
        let entries = source
            .fetch_playlist_entries(&playlists[0].id)
            .await
            .unwrap();
        assert_eq!(entries[0].id, snapshot.tracks[0].id);
        let requests = seen.lock().unwrap();
        let (_, search, _) = requests
            .iter()
            .find(|(_, path, _)| path.contains("/search3.view?"))
            .unwrap();
        let url = reqwest::Url::parse(&format!("{url}{search}")).unwrap();
        let params: HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(params["query"], "");
        assert_eq!(params["artistOffset"], "0");
        assert_eq!(params["albumOffset"], "0");
        assert_eq!(params["songOffset"], "0");
        assert_eq!(params["f"], "json");
    }

    #[tokio::test]
    async fn an_empty_search_cannot_erase_the_collection_after_a_failed_album_listing() {
        let (url, _) = fake_subsonic(HashMap::from([
            ("/rest/getAlbumList2.view", (500, String::new())),
            (
                "/rest/search3.view",
                subsonic_ok(serde_json::json!({"searchResult3": {}})),
            ),
        ]))
        .await;
        let mut source = source_for(&url).await;
        source.client.bandcamp = true;
        assert!(matches!(
            source.fetch_library().await,
            Err(SourceError::Backend(_))
        ));
    }

    #[tokio::test]
    async fn fast_sync_uses_search3_and_skips_per_album_requests() {
        let (url, seen) = fake_subsonic(HashMap::from([
            (
                "/rest/getArtists.view",
                subsonic_ok(serde_json::json!({ "artists": { "index": [] } })),
            ),
            (
                "/rest/getAlbumList2.view",
                subsonic_ok(serde_json::json!({
                    "albumList2": { "album": [{ "id": "al-1", "name": "One", "artist": "Ada" }] }
                })),
            ),
            (
                "/rest/search3.view",
                subsonic_ok(serde_json::json!({
                    "searchResult3": {
                        "song": [{ "id": "s-1", "title": "Track", "albumId": "al-1" }]
                    }
                })),
            ),
        ]))
        .await;
        let source = source_for(&url).await;

        let snapshot = source.fetch_library().await.expect("library");
        assert_eq!(snapshot.albums.len(), 1);
        assert_eq!(snapshot.tracks.len(), 1);
        assert_eq!(snapshot.tracks[0].artist, "Ada");
        assert_eq!(snapshot.tracks[0].album, "One");

        let requests = seen.lock().unwrap().clone();
        assert!(
            requests
                .iter()
                .any(|(_, path, _)| path.starts_with("/rest/search3.view"))
        );
        assert!(
            !requests
                .iter()
                .any(|(_, path, _)| path.starts_with("/rest/getAlbum.view")),
            "search3 avoided per-album getAlbum calls"
        );
    }

    #[tokio::test]
    async fn form_post_and_index_queue_extensions_are_honored() {
        let (url, seen) = fake_subsonic(HashMap::from([
            (
                "/rest/getOpenSubsonicExtensions.view",
                subsonic_ok(serde_json::json!({
                    "openSubsonicExtensions": [
                        { "name": "formPost", "versions": [1] },
                        { "name": "indexBasedQueue", "versions": [1] }
                    ]
                })),
            ),
            (
                "/rest/savePlayQueueByIndex.view",
                subsonic_ok(serde_json::json!({})),
            ),
            (
                "/rest/getPlayQueueByIndex.view",
                subsonic_ok(serde_json::json!({
                    "playQueueByIndex": {
                        "currentIndex": 1,
                        "position": 4200,
                        "entry": [
                            { "id": "s-1", "title": "First" },
                            { "id": "s-2", "title": "Second" }
                        ]
                    }
                })),
            ),
            (
                "/rest/updatePlaylist.view",
                subsonic_ok(serde_json::json!({})),
            ),
            ("/rest/ping.view", subsonic_ok(serde_json::json!({}))),
        ]))
        .await;
        let source = source_for(&url).await;

        let tracks = vec![
            song_to_track(MusicService::Subsonic, song("s-1", None), None),
            song_to_track(MusicService::Subsonic, song("s-2", None), None),
        ];
        let saved = source
            .save_play_queue(&tracks, 1, 4200)
            .await
            .expect("save queue");
        assert!(saved);

        let loaded = source
            .get_play_queue()
            .await
            .expect("get queue")
            .expect("queue present");
        assert_eq!(loaded.current_id.as_deref(), Some("s-2"));
        assert_eq!(loaded.position_ms, 4200);

        source
            .edit_playlist(
                "pl-1",
                &PlaylistDetails {
                    name: Some("Fresh".into()),
                    description: Some("Desc".into()),
                    privacy: Some(Privacy::Public),
                },
            )
            .await
            .expect("edit playlist");

        let checks = source.diagnose().await;
        assert_eq!(checks[0].detail, "navidrome 0.55.0 (OpenSubsonic)");

        let requests = seen.lock().unwrap().clone();
        assert!(requests.iter().any(|(method, path, body)| {
            method == "POST"
                && path == "/rest/savePlayQueueByIndex.view"
                && body.contains("currentIndex=1")
        }));
        assert!(requests.iter().any(|(method, path, body)| {
            method == "POST"
                && path == "/rest/updatePlaylist.view"
                && body.contains("name=Fresh")
                && body.contains("comment=Desc")
        }));
    }

    #[test]
    fn an_open_subsonic_song_reports_its_bpm_unless_it_is_zero_or_missing() {
        let bpm_of = |song: serde_json::Value| {
            let song: SubsonicSong = serde_json::from_value(song).expect("valid song");
            crate::subsonic::tagged_bpm(&song)
        };
        assert_eq!(
            bpm_of(serde_json::json!({ "id": "a", "title": "A", "bpm": 128 })),
            Some(128.0)
        );
        assert_eq!(
            bpm_of(serde_json::json!({ "id": "b", "title": "B", "bpm": 0 })),
            None
        );
        assert_eq!(bpm_of(serde_json::json!({ "id": "c", "title": "C" })), None);
    }

    #[tokio::test]
    async fn sync_extracts_play_history_and_push_play_scrobbles_with_timestamp() {
        let (url, seen) = fake_subsonic(HashMap::from([
            (
                "/rest/getArtists.view",
                subsonic_ok(serde_json::json!({ "artists": { "index": [] } })),
            ),
            (
                "/rest/getAlbumList2.view",
                subsonic_ok(serde_json::json!({
                    "albumList2": { "album": [{ "id": "al-1", "name": "One", "artist": "Ada" }] }
                })),
            ),
            (
                "/rest/search3.view",
                subsonic_ok(serde_json::json!({
                    "searchResult3": {
                        "song": [{
                            "id": "s-1",
                            "title": "Track",
                            "albumId": "al-1",
                            "playCount": 4,
                            "played": "2025-03-14T15:09:26Z"
                        }]
                    }
                })),
            ),
            ("/rest/scrobble.view", subsonic_ok(serde_json::json!({}))),
        ]))
        .await;
        let source = source_for(&url).await;

        let snapshot = source.fetch_library().await.expect("library");
        assert_eq!(snapshot.play_history.len(), 1);
        assert_eq!(snapshot.play_history[0].track_key, "s-1");
        assert_eq!(snapshot.play_history[0].count, 4);
        assert_eq!(snapshot.play_history[0].last_played_at, Some(1_741_964_966));

        let pushed = source
            .push_play("s-1", Some(1_741_964_966))
            .await
            .expect("push play");
        assert!(pushed);

        let requests = seen.lock().unwrap().clone();
        assert!(requests.iter().any(|(method, target, _)| {
            method == "GET"
                && target.starts_with("/rest/scrobble.view?")
                && target.contains("id=s-1")
                && target.contains("submission=true")
                && target.contains("time=1741964966000")
        }));
    }

    #[tokio::test]
    async fn artist_strips_html_and_keeps_photo_when_bio_missing() {
        let (url, _) = fake_subsonic(HashMap::from([
            (
                "/rest/getArtist.view",
                subsonic_ok(serde_json::json!({
                    "artist": { "id": "ar-1", "name": "Ada", "album": [] }
                })),
            ),
            (
                "/rest/getArtistInfo2.view",
                subsonic_ok(serde_json::json!({
                    "artistInfo2": {
                        "biography": "Bio &amp; notes <a href=\"https://www.last.fm/music/Ada\">Read more on Last.fm</a>",
                        "largeImageUrl": "https://img.example/ada.jpg",
                        "similarArtist": [{ "id": "ar-2", "name": "Boris" }]
                    }
                })),
            ),
            (
                "/rest/getTopSongs.view",
                subsonic_ok(serde_json::json!({ "topSongs": { "song": [] } })),
            ),
        ]))
        .await;
        let source = source_for(&url).await;
        let artist = source.fetch_artist("ar-1").await.expect("artist");
        assert_eq!(artist.description.as_deref(), Some("Bio & notes"));

        let (no_bio_url, _) = fake_subsonic(HashMap::from([(
            "/rest/getArtistInfo2.view",
            subsonic_ok(serde_json::json!({
                "artistInfo2": {
                    "biography": "",
                    "largeImageUrl": "https://img.example/nobio.jpg",
                    "similarArtist": [{ "id": "ar-2", "name": "Boris" }]
                }
            })),
        )]))
        .await;
        let no_bio_source = source_for(&no_bio_url).await;
        let info = no_bio_source
            .fetch_artist_info("ar-1")
            .await
            .expect("artist info")
            .expect("present without bio");
        assert_eq!(info.biography, None);
        assert_eq!(info.image.as_deref(), Some("https://img.example/nobio.jpg"));
        assert_eq!(info.similar.len(), 1);
    }

    #[tokio::test]
    async fn extensions_404_is_cached_and_large_get_playlists_batch() {
        let initial_entries: Vec<serde_json::Value> = (0..150)
            .map(|i| serde_json::json!({ "id": format!("s-{i}"), "title": format!("Song {i}") }))
            .collect();
        let (url, seen) = fake_subsonic(HashMap::from([
            (
                "/rest/getOpenSubsonicExtensions.view",
                (404, "Not Found".to_string()),
            ),
            (
                "/rest/createPlaylist.view",
                subsonic_ok(serde_json::json!({
                    "playlist": { "id": "pl-big", "name": "Big" }
                })),
            ),
            (
                "/rest/getPlaylist.view",
                subsonic_ok(serde_json::json!({
                    "playlist": {
                        "id": "pl-big",
                        "name": "Big",
                        "songCount": 150,
                        "entry": initial_entries
                    }
                })),
            ),
            (
                "/rest/updatePlaylist.view",
                subsonic_ok(serde_json::json!({})),
            ),
        ]))
        .await;
        let client_a = SubsonicClient::new(&url, "alice", "pw");
        let ext_a = client_a.extensions().await;
        assert!(!ext_a.form_post);
        // Second client against the same server reuses the cached 404 probe result.
        let client_b = SubsonicClient::new(&url, "alice", "pw");
        let ext_b = client_b.extensions().await;
        assert!(!ext_b.form_post);

        let ids: Vec<String> = (0..150).map(|i| format!("s-{i}")).collect();
        let created_id = client_b
            .create_playlist("Big", &ids)
            .await
            .expect("batched create");
        assert_eq!(created_id, "pl-big");

        let id_refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        client_b
            .reorder_playlist("pl-big", &id_refs, 150)
            .await
            .expect("batched reorder");

        let requests = seen.lock().unwrap().clone();
        let ext_probes = requests
            .iter()
            .filter(|(_, p, _)| p.starts_with("/rest/getOpenSubsonicExtensions.view"))
            .count();
        assert_eq!(ext_probes, 1, "HTTP 404 probe should be cached once");
        assert!(
            requests
                .iter()
                .filter(|(m, p, _)| m == "GET" && p.starts_with("/rest/updatePlaylist.view"))
                .count()
                >= 4,
            "large GET create + reorder should batch into multiple requests"
        );
    }
}
