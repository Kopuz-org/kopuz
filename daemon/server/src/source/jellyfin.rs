//! Native Jellyfin [`MediaSource`].

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use config::{MusicService, Source, StreamQuality};
use db::Db;
use reader::{Album, ArtistCredit, CoverRef, PlaylistEntry, Track, TrackId};

use crate::cover::jellyfin_item_url;
use crate::jellyfin::{Item, JellyfinClient, NamedItem};
use crate::server_ops::ServerConn;

use super::{
    AlbumType, ArtistView, AuthOutcome, Capabilities, FavoritesSync, LibraryActions,
    LibrarySnapshot, MediaSource, PlaylistMeta, PlaylistOps, RadioSeeds, SourceError, StreamInfo,
    mirror_added, mirror_created,
};

/// Items per page while syncing.
const PAGE: usize = 500;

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
    radio: RadioSeeds::NONE,
    play_queue: false,
    playlists: PlaylistOps::Reorder,
    artist_view: ArtistView::Library,
    albums: AlbumType::Standard,
    favorites_sync: FavoritesSync::Instant,
    account_avatar: false,
    stream_quality: false,
    explicit_flags: false,
    watch_history: false,
    complete_play_history: false,
    ratings: false,
    artist_info: false,
    radio_stations: false,
    sonic_path: false,
    library_actions: LibraryActions::NONE,
};

pub(super) struct JellyfinSource {
    db: Db,
    source: Source,
    client: JellyfinClient,
}

impl JellyfinSource {
    pub(super) fn new(db: Db, source: Source, conn: &ServerConn) -> Self {
        Self {
            db,
            source,
            client: JellyfinClient::new(
                &conn.url,
                Some(&conn.token),
                &conn.device_id,
                Some(&conn.user_id),
            ),
        }
    }
}

fn credits_of(items: Option<&[NamedItem]>) -> Vec<ArtistCredit> {
    items
        .unwrap_or_default()
        .iter()
        .filter(|item| !item.name.trim().is_empty())
        .map(|item| match item.id.is_empty() {
            true => ArtistCredit::unlinked(&item.name),
            false => ArtistCredit::linked(&item.name, &item.id),
        })
        .collect()
}

/// A track as a library listing reads it. The cover is the bare image tag,
/// which the cover resolver expands against the item itself.
fn library_track(item: Item) -> Track {
    let artist = item
        .album_artist
        .clone()
        .or_else(|| item.artists.as_ref().map(|artists| artists.join(", ")))
        .unwrap_or_default();
    let sample_rate = item.audio_sample_rate().unwrap_or(0);
    let bit_depth = item.audio_bit_depth().unwrap_or(0);
    let bitrate_kbps = item.audio_bitrate().unwrap_or(0) / 1000;
    let replay_gain = item.replay_gain();
    let cover = item.primary_image();
    let credits = credits_of(item.artist_items.as_deref());
    let artists = item
        .artists
        .clone()
        .unwrap_or_else(|| item.album_artist.clone().into_iter().collect());
    Track {
        id: TrackId::Server {
            service: MusicService::Jellyfin,
            item_id: item.id,
        },
        cover,
        album_id: item
            .album_id
            .as_deref()
            .map(|id| format!("jellyfin:{id}"))
            .unwrap_or_default(),
        title: item.name,
        artist,
        album: item.album.unwrap_or_default(),
        duration: item.run_time_ticks.unwrap_or(0) / 10_000_000,
        khz: sample_rate,
        bitrate: bitrate_kbps.min(u16::MAX as u32) as u16,
        bit_depth,
        bpm: None,
        track_number: item.index_number,
        disc_number: item.parent_index_number,
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: item.playlist_item_id,
        artists,
        credits,
        replay_gain,
        explicit: false,
        plays: None,
        counterpart: None,
    }
}

/// A playlist entry keeps only the artists it lists itself.
fn playlist_track(item: Item) -> Track {
    let artists = item.artists.clone().unwrap_or_default();
    Track {
        artists,
        ..library_track(item)
    }
}

fn image_content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        _ => "image/jpeg",
    }
}

#[async_trait]
impl MediaSource for JellyfinSource {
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

    async fn keepalive(&self) -> Result<(), SourceError> {
        self.client.ping().await
    }

    async fn fetch_library(&self) -> Result<LibrarySnapshot, SourceError> {
        let mut albums = Vec::new();
        let mut tracks = Vec::new();

        for library in self.client.get_music_libraries().await? {
            let mut start = 0;
            loop {
                let page = self
                    .client
                    .get_albums_paginated(&library.id, start, PAGE)
                    .await?;
                if page.is_empty() {
                    break;
                }
                let count = page.len();
                for album in page {
                    let image_tag = album
                        .image_tags
                        .as_ref()
                        .and_then(|tags| tags.get("Primary").cloned());
                    let artist_id = album
                        .album_artists
                        .as_ref()
                        .and_then(|artists| artists.first())
                        .map(|artist| artist.id.clone());
                    let cover = CoverRef::stored_item_ref(
                        MusicService::Jellyfin,
                        &album.id,
                        image_tag.as_deref(),
                    );
                    albums.push(Album {
                        id: format!("jellyfin:{}", album.id),
                        title: album.name,
                        artist: album
                            .album_artist
                            .or_else(|| album.artists.as_ref().map(|x| x.join(", ")))
                            .unwrap_or_default(),
                        genre: album
                            .genres
                            .as_ref()
                            .map(|g| g.join(", "))
                            .unwrap_or_default(),
                        year: album
                            .production_year
                            .map(|y| u16::try_from(y).unwrap_or(u16::MAX))
                            .unwrap_or(0),
                        cover_path: Some(PathBuf::from(cover)),
                        manual_cover: false,
                        artist_key: artist_id.clone(),
                        artist_id,
                    });
                }
                start += count;
                if count < PAGE {
                    break;
                }
            }

            let mut start = 0;
            loop {
                let items = self
                    .client
                    .get_music_library_items_paginated(&library.id, start, PAGE)
                    .await?;
                if items.is_empty() {
                    break;
                }
                let count = items.len();
                tracks.extend(items.into_iter().map(library_track));
                start += count;
                if count < PAGE {
                    break;
                }
            }
        }

        let artists = self.fetch_artists().await.unwrap_or_default();
        Ok(LibrarySnapshot {
            albums,
            tracks,
            artists,
            track_stats: Vec::new(),
        })
    }

    async fn fetch_artists(&self) -> Result<Vec<(ArtistCredit, Option<String>)>, SourceError> {
        Ok(self
            .client
            .get_artists()
            .await?
            .into_iter()
            .map(|artist| {
                let photo = artist.primary_image().map(|tag| {
                    jellyfin_item_url(
                        self.client.base_url(),
                        &artist.id,
                        Some(&tag),
                        self.client.token(),
                        512,
                        90,
                    )
                });
                (ArtistCredit::linked(&artist.name, &artist.id), photo)
            })
            .collect())
    }

    async fn fetch_playlists(&self) -> Result<Vec<PlaylistMeta>, SourceError> {
        Ok(self
            .client
            .get_playlists()
            .await?
            .into_iter()
            .map(|playlist| PlaylistMeta {
                image_tag: playlist.primary_image(),
                id: playlist.id,
                name: playlist.name,
            })
            .collect())
    }

    async fn fetch_playlist_entries(&self, playlist_id: &str) -> Result<Vec<Track>, SourceError> {
        Ok(self
            .client
            .get_playlist_items(playlist_id)
            .await?
            .into_iter()
            .map(playlist_track)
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
        track: &Track,
        position: usize,
    ) -> Result<(), SourceError> {
        let entry_id = track
            .playlist_item_id
            .as_deref()
            .ok_or_else(|| SourceError::InvalidInput("track has no playlist-entry id".into()))?;
        self.client
            .remove_from_playlist(playlist_id, entry_id)
            .await?;
        self.remove_playlist_entry(playlist_id, position).await
    }

    async fn reorder_playlist(
        &self,
        playlist_id: &str,
        ordered: &[PlaylistEntry],
        moved: &Track,
        new_index: usize,
    ) -> Result<(), SourceError> {
        let new_index_u32 = u32::try_from(new_index)
            .map_err(|_| SourceError::InvalidInput("playlist position out of range".into()))?;
        let entry_id = moved
            .playlist_item_id
            .as_deref()
            .ok_or_else(|| SourceError::InvalidInput("track has no playlist-entry id".into()))?;
        self.client
            .move_playlist_item(playlist_id, entry_id, new_index_u32)
            .await?;
        self.db
            .set_playlist_tracks(&self.source, playlist_id, ordered)
            .await
            .map_err(SourceError::from)
    }

    async fn set_playlist_cover(
        &self,
        playlist_id: &str,
        name: &str,
        image_path: &Path,
        image_tag: Option<&str>,
    ) -> Result<(), SourceError> {
        if let Ok(bytes) = tokio::fs::read(image_path).await {
            let content_type = image_content_type(image_path);
            if let Err(error) = self
                .client
                .set_playlist_image(playlist_id, &bytes, content_type)
                .await
            {
                tracing::debug!(%error, %playlist_id, "playlist image upload failed");
            }
        }
        let cover = image_path.to_string_lossy();
        self.db
            .upsert_playlist_meta(&self.source, playlist_id, name, Some(&cover), image_tag)
            .await
            .map_err(SourceError::from)
    }

    async fn fetch_favorites(&self) -> Result<Vec<String>, SourceError> {
        Ok(self
            .client
            .get_favorite_items()
            .await?
            .into_iter()
            .map(|item| item.id)
            .collect())
    }

    async fn push_favorite(&self, item_id: &str, on: bool) -> Result<(), SourceError> {
        self.client.set_favorite(item_id, on).await
    }

    async fn resolve_stream(
        &self,
        item_id: &str,
        _: StreamQuality,
    ) -> Result<StreamInfo, SourceError> {
        Ok(StreamInfo {
            url: self.client.stream_url(item_id),
            guard: None,
            format: None,
            user_agent: None,
            duration_secs: None,
            bitrate: None,
            content_length: None,
            loudness_db: None,
        })
    }

    async fn report_playback_start(&self, item_id: &str) -> Result<(), SourceError> {
        self.client.report_playback_start(item_id).await
    }

    async fn report_playback_stopped(
        &self,
        item_id: &str,
        position_ticks: u64,
    ) -> Result<(), SourceError> {
        self.client
            .report_playback_stopped(item_id, position_ticks)
            .await
    }

    async fn report_playback_progress(
        &self,
        item_id: &str,
        position_ticks: u64,
        is_paused: bool,
    ) -> Result<(), SourceError> {
        self.client
            .report_playback_progress(item_id, position_ticks, is_paused)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(json: serde_json::Value) -> Item {
        serde_json::from_value(json).expect("valid Jellyfin item")
    }

    #[test]
    fn a_library_track_takes_its_album_artist_and_filed_album() {
        let track = library_track(item(serde_json::json!({
            "Name": "One",
            "Id": "t1",
            "Type": "Audio",
            "AlbumId": "a1",
            "AlbumArtist": "Ada",
            "Artists": ["Ada", "Boris"],
            "ArtistItems": [{ "Name": "Ada", "Id": "ar1" }, { "Name": "", "Id": "ar2" }],
            "RunTimeTicks": 1_230_000_000u64,
            "Bitrate": 320_000,
            "ImageTags": { "Primary": "tag1" }
        })));
        assert_eq!(track.album_id, "jellyfin:a1");
        assert_eq!(track.artist, "Ada");
        assert_eq!(track.artists, ["Ada", "Boris"]);
        assert_eq!(track.duration, 123);
        assert_eq!(track.bitrate, 320);
        assert_eq!(track.cover.as_deref(), Some("tag1"));
        assert_eq!(track.credits, [ArtistCredit::linked("Ada", "ar1")]);
    }

    #[test]
    fn a_library_track_reads_its_quality_off_the_audio_stream() {
        let hi_res = item(serde_json::json!({
            "Name": "One",
            "Id": "t1",
            "Type": "Audio",
            "MediaSources": [{
                "Bitrate": 2_304_000,
                "MediaStreams": [
                    { "Type": "EmbeddedImage", "BitDepth": 8 },
                    { "Type": "Audio", "SampleRate": 96_000, "BitDepth": 24 }
                ]
            }]
        }));
        assert_eq!(hi_res.audio_bit_depth(), Some(24));
        let track = library_track(hi_res);
        assert_eq!(track.khz, 96_000);
        assert_eq!(track.bitrate, 2_304);
        assert_eq!(track.bit_depth, 24);

        let lossy = item(serde_json::json!({
            "Name": "Two",
            "Id": "t2",
            "Type": "Audio",
            "MediaSources": [{ "MediaStreams": [{ "Type": "Audio", "SampleRate": 44_100 }] }]
        }));
        assert_eq!(lossy.audio_bit_depth(), None);
        assert_eq!(lossy.audio_sample_rate(), Some(44_100));
    }

    #[test]
    fn a_track_without_listed_artists_falls_back_to_the_album_artist_only_in_the_library() {
        let json =
            serde_json::json!({ "Name": "One", "Id": "t1", "Type": "Audio", "AlbumArtist": "Ada" });
        assert_eq!(library_track(item(json.clone())).artists, ["Ada"]);
        assert!(playlist_track(item(json)).artists.is_empty());
    }

    #[test]
    fn an_artist_photo_url_is_signed_with_the_token() {
        assert_eq!(
            jellyfin_item_url("https://jf.test", "ar1", Some("t"), Some("tok"), 512, 90),
            "https://jf.test/Items/ar1/Images/Primary?maxWidth=512&quality=90&tag=t&api_key=tok"
        );
    }
}
