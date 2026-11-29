//! Native Subsonic / OpenSubsonic [`MediaSource`].
//!
//! Serves both `subsonic` and `custom`: both speak the same API, and the
//! service variant only decides the prefix the host files their items under.

use std::collections::HashSet;
use std::path::PathBuf;

use async_trait::async_trait;
use config::{MusicService, Source, StreamQuality};
use db::Db;
use reader::{Album, ArtistCredit, CoverRef, PlaylistEntry, Track, TrackId};

use crate::server_ops::ServerConn;
use crate::subsonic::{Similar, SubsonicClient, SubsonicPlaylist, SubsonicSong};

use super::{
    AlbumType, ArtistInfo, ArtistView, AuthOutcome, Capabilities, FavoritesSync, LibraryActions,
    LibrarySnapshot, MediaSource, MixBasis, MixSeed, PlaylistMeta, PlaylistOps, RadioPage,
    RadioSeeds, RadioStation, RemotePlayQueue, SourceError, StreamInfo, mirror_added,
    mirror_created,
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

const CAPABILITIES: Capabilities = Capabilities {
    edit_tags: false,
    delete_from_disk: false,
    scan_folders: false,
    folders: false,
    browse_folders: false,
    external_devices: false,
    browser_playback: false,
    accounts: false,
    sync: true,
    downloads: true,
    uploads: false,
    storage_quota: false,
    discover: false,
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
    stream_quality: false,
    explicit_flags: false,
    watch_history: false,
    complete_play_history: false,
    ratings: true,
    artist_info: true,
    radio_stations: true,
    sonic_path: true,
    library_actions: LibraryActions::NONE,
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
}

/// The artists a song credits. An OpenSubsonic server lists them one by one, so
/// a collaboration files under each artist; a plain Subsonic server only names
/// the joined `billed` string, which stays one credit.
fn credits_of(song: &SubsonicSong, billed: &str) -> Vec<ArtistCredit> {
    let listed: Vec<ArtistCredit> = song
        .artists
        .iter()
        .filter(|artist| !artist.name.trim().is_empty())
        .map(|artist| match artist.id.is_empty() {
            true => ArtistCredit::unlinked(&artist.name),
            false => ArtistCredit::linked(&artist.name, &artist.id),
        })
        .collect();
    if !listed.is_empty() {
        return listed;
    }
    match song.artist_id.as_deref().filter(|id| !id.is_empty()) {
        Some(id) => vec![ArtistCredit::linked(billed, id)],
        None => vec![ArtistCredit::unlinked(billed)],
    }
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

/// The tempo the server states for a song; OpenSubsonic sends 0 when unknown.
fn tagged_bpm(song: &SubsonicSong) -> Option<f32> {
    song.bpm.filter(|&bpm| bpm > 0).map(|bpm| bpm as f32)
}

/// A song as a track, its album and artist falling back to the album it was
/// listed under when the song itself leaves them out.
fn song_to_track(
    service: MusicService,
    song: SubsonicSong,
    album: Option<(&str, &str, &str)>,
) -> Track {
    let (fallback_album_id, fallback_album, fallback_artist) = album.unwrap_or_default();
    let album_id = match song.album_id.as_deref().filter(|id| !id.is_empty()) {
        Some(id) => album_ref(service, id),
        None => fallback_album_id.to_string(),
    };
    let artist = song
        .artist
        .clone()
        .unwrap_or_else(|| fallback_artist.to_string());
    let credits = credits_of(&song, &artist);
    let bit_depth = song
        .bit_depth
        .and_then(|bits| u8::try_from(bits).ok())
        .unwrap_or(0);
    let bpm = tagged_bpm(&song);
    let replay_gain = song.replay_gain();
    let cover = Some(cover_ref(service, song.cover_art.as_deref()));
    let artists = credits.iter().map(|credit| credit.name.clone()).collect();
    Track {
        id: TrackId::Server {
            service,
            item_id: song.id,
        },
        cover,
        album_id,
        title: song.title,
        artist,
        album: song.album.unwrap_or_else(|| fallback_album.to_string()),
        duration: song.duration.unwrap_or(0),
        khz: song.sampling_rate.unwrap_or(0),
        bitrate: song.bit_rate.unwrap_or(0).min(u16::MAX as u32) as u16,
        bit_depth,
        bpm,
        track_number: song.track,
        disc_number: song.disc_number,
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        artists,
        credits,
        replay_gain,
        explicit: false,
        plays: None,
        counterpart: None,
    }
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
    async fn mix_of(&self, ids: &[String]) -> RadioPage {
        let excluded: HashSet<String> = ids.iter().cloned().collect();
        let per_seed = SIMILAR_SONGS_COUNT.div_ceil(MIX_SEEDS);

        let mut bases = Vec::new();
        let mut lists = Vec::new();
        for seed in spread(ids, MIX_SEEDS) {
            match self.client.get_similar_songs(seed, per_seed).await {
                Ok(similar) => {
                    bases.push(similar.basis);
                    lists.push(similar.songs);
                }
                Err(e) => tracing::debug!("mix seed {seed} failed: {e}"),
            }
        }

        RadioPage {
            tracks: blend(&excluded, lists, SIMILAR_SONGS_COUNT)
                .into_iter()
                .map(|song| self.track(song))
                .collect(),
            more: None,
            basis: strongest(bases),
        }
    }

    /// The songs of each album, which a mix seeds from; an album that cannot be read is skipped.
    async fn album_song_ids(&self, album_refs: &[String]) -> Vec<String> {
        let mut ids = Vec::new();
        for stored in album_refs {
            let id = album_item_id(stored);
            let songs = self.client.get_album_songs(id).await.unwrap_or_else(|e| {
                tracing::debug!("mix album {id} failed: {e}");
                Vec::new()
            });
            ids.extend(songs.into_iter().map(|song| song.id));
        }
        ids
    }

    /// Songs from a few of each artist's albums, spread over the discography.
    async fn artist_song_ids(&self, artist_ids: &[String]) -> Vec<String> {
        let mut ids = Vec::new();
        for artist_id in artist_ids {
            let albums = match self.client.get_artist_albums(artist_id).await {
                Ok(albums) => albums,
                Err(e) => {
                    tracing::debug!("mix artist {artist_id} failed: {e}");
                    continue;
                }
            };
            let album_refs: Vec<String> = spread(&albums, ARTIST_MIX_ALBUMS)
                .into_iter()
                .map(|album| album.id.clone())
                .collect();
            ids.extend(self.album_song_ids(&album_refs).await);
        }
        ids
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
        CAPABILITIES
    }

    async fn validate(&self) -> AuthOutcome {
        match self.client.ping().await {
            Ok(()) => AuthOutcome::Valid,
            Err(SourceError::Auth) => AuthOutcome::Expired,
            Err(_) => AuthOutcome::Unreachable,
        }
    }

    async fn fetch_library(&self) -> Result<LibrarySnapshot, SourceError> {
        let mut albums = Vec::new();
        let mut tracks = Vec::new();
        let mut track_stats = Vec::new();
        let mut seen = HashSet::new();
        let artists = self.fetch_artists().await.unwrap_or_default();

        let mut offset = 0;
        loop {
            let page = self.client.get_album_list(offset, ALBUM_PAGE).await?;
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

                let songs = self
                    .client
                    .get_album_songs(&album.id)
                    .await
                    .map_err(|e| match e {
                        SourceError::Backend(message) => SourceError::Backend(format!(
                            "failed to fetch songs for album {}: {message}",
                            album.id
                        )),
                        kind => kind,
                    })?;
                for song in songs {
                    if !seen.insert(song.id.clone()) {
                        continue;
                    }
                    let stats = db::ServerTrackStats {
                        track_key: song.id.clone(),
                        play_count: song.play_count,
                        last_played_at: song.last_played(),
                        rating: song.rating(),
                    };
                    if stats.play_count.is_some()
                        || stats.last_played_at.is_some()
                        || stats.rating.is_some()
                    {
                        track_stats.push(stats);
                    }
                    let mut track = song_to_track(
                        self.service,
                        song,
                        Some((&album_id, &album.name, &album_artist)),
                    );
                    track.album_id = album_id.clone();
                    tracks.push(track);
                }
            }
            offset += count;
            if count < ALBUM_PAGE {
                break;
            }
        }

        Ok(LibrarySnapshot {
            albums,
            tracks,
            artists,
            track_stats,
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
        let mut added = Vec::new();
        for id in item_refs {
            if self.client.add_to_playlist(playlist_id, id).await.is_ok() {
                added.push(id.clone());
            }
        }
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
        let Some(info) = self.client.get_artist_info(artist_id).await? else {
            return Ok(None);
        };
        let biography = info
            .biography
            .as_deref()
            .map(plain_biography)
            .filter(|text| !text.is_empty());
        if biography.is_none() {
            return Ok(None);
        }

        let image = [info.large_image_url, info.medium_image_url]
            .into_iter()
            .flatten()
            .find(|url| !url.is_empty());
        Ok(Some(ArtistInfo {
            biography,
            image,
            similar: info
                .similar_artist
                .into_iter()
                .map(|artist| ArtistCredit::linked(artist.name, artist.id))
                .collect(),
            link: info.last_fm_url.filter(|url| !url.is_empty()),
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
        _: StreamQuality,
    ) -> Result<StreamInfo, SourceError> {
        Ok(StreamInfo {
            url: self.client.stream_url(item_id)?,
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
        Ok(self.mix_of(&ids).await)
    }

    async fn start_mix(&self, seed: MixSeed, refs: &[String]) -> Result<RadioPage, SourceError> {
        let ids = match seed {
            MixSeed::Tracks => refs.to_vec(),
            MixSeed::Album => self.album_song_ids(refs).await,
            MixSeed::Artist => self.artist_song_ids(refs).await,
        };
        Ok(self.mix_of(&ids).await)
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
        let current = ids.get(current_index).map(String::as_str);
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
            "bitDepth": 24
        }))
        .expect("valid OpenSubsonic song");
        assert_eq!(song.bit_depth, Some(24));

        let track = song_to_track(MusicService::Subsonic, song, None);
        assert_eq!(track.khz, 96_000);
        assert_eq!(track.bitrate, 2_304);
        assert_eq!(track.bit_depth, 24);
    }

    #[test]
    fn an_open_subsonic_song_reports_its_bpm_unless_it_is_zero_or_missing() {
        let bpm_of = |song: serde_json::Value| {
            let song: SubsonicSong = serde_json::from_value(song).expect("valid song");
            tagged_bpm(&song)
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
}
