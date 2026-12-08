//! Clippsly, a music locker, as a kopuz plugin.
//!
//! The library is the person's uploads, and its playlists hold only those.
//! Clippsly keeps no favorites, so the plugin leaves them to kopuz.

mod client;
mod tags;

use std::collections::BTreeMap;

use client::ClippslyClient;
use kopuz_plugin_sdk::{
    Album, ArtistCredit, AuthOutcome, AuthSession, Connection, LibrarySnapshot, PlaylistEntry,
    PlaylistMeta, Result, Source, SourceError, StorageQuota, StreamInfo, StreamQuality, Track,
    UploadAlbum, UploadFile, UploadTargets, cover,
};

const SERVICE: &str = "clippsly";

pub struct Clippsly {
    /// A malformed server URL is only reported when something is asked of it.
    client: Result<ClippslyClient>,
}

kopuz_plugin_sdk::export_source!(Clippsly);

impl Clippsly {
    fn client(&self) -> Result<&ClippslyClient> {
        self.client.as_ref().map_err(Clone::clone)
    }

    fn track(&self, row: client::Track) -> Track {
        let cover = row
            .cover_art
            .as_deref()
            .and_then(|url| self.client().ok()?.media_url(url));
        let album_id = row
            .album_id
            .map(|id| id.to_string())
            .unwrap_or_else(|| format!("track-{}", row.id));
        Track {
            item_id: row.id.to_string(),
            cover,
            album_id: cover::item_ref(SERVICE, &album_id, None),
            title: row.title,
            artist: row.artist.clone(),
            album: row.album_title.unwrap_or_default(),
            duration_secs: row.duration_seconds.unwrap_or_default().max(0.0) as u64,
            track_number: row.track_position,
            artists: vec![row.artist.clone()],
            credits: vec![ArtistCredit::unlinked(row.artist)],
            explicit: row.is_explicit.unwrap_or(false),
            ..Track::default()
        }
    }
}

impl Source for Clippsly {
    /// An app password signs in on its own; the account it belongs to is the user id.
    fn login(connection: Connection, _: &str, password: &str) -> Result<AuthSession> {
        let account = ClippslyClient::new(&connection.url, password)?.account()?;
        Ok(AuthSession {
            access_token: password.to_string(),
            user_id: account.id.to_string(),
        })
    }

    fn open(connection: Connection) -> Self {
        Self {
            client: ClippslyClient::new(&connection.url, &connection.token),
        }
    }

    fn validate(&self) -> AuthOutcome {
        let Ok(client) = self.client() else {
            return AuthOutcome::Unreachable;
        };
        match client.account() {
            Ok(_) => AuthOutcome::Valid,
            Err(SourceError::Auth) => AuthOutcome::Expired,
            Err(_) => AuthOutcome::Unreachable,
        }
    }

    fn fetch_library(&self) -> Result<LibrarySnapshot> {
        let rows = self.client()?.tracks()?;
        let mut albums = BTreeMap::new();
        let mut tracks = Vec::with_capacity(rows.len());
        for row in rows {
            let genre = row.genre.clone().unwrap_or_default();
            let year = row.release_date.map_or(0, year_of);
            let track = self.track(row);
            albums
                .entry(track.album_id.clone())
                .or_insert_with(|| Album {
                    id: track.album_id.clone(),
                    title: track.album.clone(),
                    artist: track.artist.clone(),
                    genre,
                    year,
                    cover: track.cover.clone(),
                    artist_id: None,
                });
            tracks.push(track);
        }
        Ok(LibrarySnapshot {
            albums: albums.into_values().collect(),
            tracks,
            artists: Vec::new(),
        })
    }

    fn resolve_stream(&self, item_id: &str, _: StreamQuality) -> Result<StreamInfo> {
        let client = self.client()?;
        let stream = client.stream(item_id)?;
        Ok(StreamInfo {
            duration_secs: stream.duration_seconds.map(|value| value.max(0.0) as u64),
            bitrate: stream.bitrate,
            ..StreamInfo::url(client.stream_url(&stream)?)
        })
    }

    fn storage_quota(&self) -> Result<StorageQuota> {
        let quota = self.client()?.storage()?;
        Ok(StorageQuota {
            used_bytes: quota.used_bytes,
            quota_bytes: quota.quota_bytes,
            remaining_bytes: quota.quota_remaining_bytes,
        })
    }

    fn upload_track(&self, filename: &str, content: Vec<u8>, album: Option<&str>) -> Result<()> {
        let client = self.client()?;
        let chosen = album
            .map(|id| {
                id.parse::<u64>()
                    .map_err(|_| SourceError::InvalidInput("not a Clippsly album".into()))
            })
            .transpose()?;
        let tags = tags::read(&content);
        let track = client.upload(filename, content, &tags)?;
        if let Some(album) = chosen {
            // The file is in the locker by now, so the error says so rather
            // than invite a second upload.
            return track
                .ok_or_else(malformed_upload)
                .and_then(|track| place_in_album(client, album, track, tags.track_number))
                .map_err(|error| {
                    kopuz_plugin_sdk::warn!("Clippsly upload kept out of album {album}: {error:?}");
                    SourceError::Backend(
                        "the track was uploaded, but Clippsly did not add it to the album".into(),
                    )
                });
        }
        // The upload stands whatever happens here; failing the call would
        // only invite a duplicate upload.
        if let (Some(track), Some(album)) = (track, tags.album.as_deref())
            && let Err(error) = file_into_album(client, track, album, &tags)
        {
            kopuz_plugin_sdk::warn!("Clippsly upload kept out of album {album}: {error:?}");
        }
        Ok(())
    }

    fn upload_album(
        &self,
        title: &str,
        artist: Option<&str>,
        files: Vec<UploadFile>,
    ) -> Result<()> {
        let client = self.client()?;
        // The album's cover and, unless one was given, its artist are the first file's.
        let tags = files
            .first()
            .map(|file| tags::read(&file.content))
            .unwrap_or_default();
        let artist = artist.or(tags.album_artist.as_deref().or(tags.artist.as_deref()));
        let files = files
            .into_iter()
            .map(|file| (file.filename, file.content))
            .collect();
        client.upload_album(title, artist, tags.cover.as_ref(), files)
    }

    fn upload_targets(&self) -> Result<UploadTargets> {
        let mut albums: Vec<UploadAlbum> = self
            .client()?
            .albums()?
            .into_iter()
            .map(|album| UploadAlbum {
                id: album.id.to_string(),
                title: album.title,
                artist: album.artist.filter(|artist| !artist.trim().is_empty()),
            })
            .collect();
        albums.sort_by_cached_key(|album| album.title.to_lowercase());
        Ok(UploadTargets {
            albums,
            new_albums: true,
        })
    }

    fn fetch_playlists(&self) -> Result<Vec<PlaylistMeta>> {
        Ok(self
            .client()?
            .playlists()?
            .into_iter()
            .map(|playlist| PlaylistMeta {
                id: playlist.playlist_id.to_string(),
                name: playlist.playlist_name,
                image_tag: None,
            })
            .collect())
    }

    fn fetch_playlist_entries(&self, playlist_id: &str) -> Result<Vec<Track>> {
        Ok(self
            .client()?
            .playlist_tracks(playlist_id)?
            .into_iter()
            .map(|row| self.track(row))
            .collect())
    }

    fn add_to_playlist(&self, playlist_id: &str, item_refs: &[String]) -> Result<Vec<String>> {
        let ids = track_ids(item_refs.iter().map(String::as_str))?;
        if !ids.is_empty() {
            self.client()?.add_playlist_tracks(playlist_id, &ids)?;
        }
        Ok(item_refs.to_vec())
    }

    fn create_playlist(&self, name: &str, item_refs: &[String]) -> Result<String> {
        let ids = track_ids(item_refs.iter().map(String::as_str))?;
        let client = self.client()?;
        let id = client.create_playlist(name)?.to_string();
        if !ids.is_empty()
            && let Err(error) = client.add_playlist_tracks(&id, &ids)
        {
            // An empty playlist left behind would sync back as a stray.
            if let Err(cleanup) = client.delete_playlist(&id) {
                kopuz_plugin_sdk::warn!("Clippsly playlist {id} left behind: {cleanup:?}");
            }
            return Err(error);
        }
        Ok(id)
    }

    fn remove_from_playlist(&self, playlist_id: &str, entry: &PlaylistEntry, _: u32) -> Result<()> {
        let ids = track_ids([entry.key.as_str()])?;
        self.client()?.remove_playlist_tracks(playlist_id, &ids)
    }

    fn reorder_playlist(
        &self,
        playlist_id: &str,
        ordered: &[PlaylistEntry],
        _: &PlaylistEntry,
        _: u32,
    ) -> Result<()> {
        let ids = track_ids(ordered.iter().map(|entry| entry.key.as_str()))?;
        self.client()?.reorder_playlist(playlist_id, &ids)
    }

    fn delete_remote_playlist(&self, playlist_id: &str) -> Result<()> {
        self.client()?.delete_playlist(playlist_id)
    }
}

fn track_ids<'a>(refs: impl IntoIterator<Item = &'a str>) -> Result<Vec<u64>> {
    refs.into_iter()
        .map(|item| {
            item.parse()
                .map_err(|_| SourceError::InvalidInput("not a Clippsly track".into()))
        })
        .collect()
}

/// Clippsly has no call that makes an empty album, so an upload joins one the
/// locker already holds under the same title, at its track number.
fn file_into_album(
    client: &ClippslyClient,
    track: u64,
    album: &str,
    tags: &tags::Tags,
) -> Result<()> {
    let artist = tags.album_artist.as_deref().or(tags.artist.as_deref());
    let Some(id) = album_for(&client.albums()?, album, artist) else {
        return Ok(());
    };
    place_in_album(client, id, track, tags.track_number)
}

fn place_in_album(
    client: &ClippslyClient,
    album: u64,
    track: u64,
    number: Option<u32>,
) -> Result<()> {
    client.add_album_tracks(album, &[track])?;
    let Some(number) = number else {
        return Ok(());
    };
    // The track is in the album by now; only its position is left to lose.
    let ordered =
        client
            .album_track_ids(album)
            .and_then(|current| match placed(&current, track, number) {
                Some(order) => client.reorder_album(album, &order),
                None => Ok(()),
            });
    if let Err(error) = ordered {
        kopuz_plugin_sdk::warn!(
            "Clippsly track {track} left at the end of album {album}: {error:?}"
        );
    }
    Ok(())
}

fn malformed_upload() -> SourceError {
    SourceError::Backend("Clippsly did not name the uploaded track".into())
}

/// The album with this title by this artist. Without an artist on both
/// sides, only a title no other album shares.
fn album_for(rows: &[client::AlbumRow], title: &str, artist: Option<&str>) -> Option<u64> {
    let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
    let titled: Vec<&client::AlbumRow> =
        rows.iter().filter(|row| same(&row.title, title)).collect();
    if let Some(artist) = artist
        && let Some(row) = titled.iter().find(|row| {
            row.artist
                .as_deref()
                .is_some_and(|theirs| same(theirs, artist))
        })
    {
        return Some(row.id);
    }
    match titled.as_slice() {
        [only] if artist.is_none() || only.artist.is_none() => Some(only.id),
        _ => None,
    }
}

/// The album order with `track` moved to its track number, or `None` when it
/// already sits there.
fn placed(current: &[u64], track: u64, number: u32) -> Option<Vec<u64>> {
    let mut order: Vec<u64> = current.iter().copied().filter(|id| *id != track).collect();
    let index = (number as usize).saturating_sub(1).min(order.len());
    order.insert(index, track);
    (order != current).then_some(order)
}

/// The UTC year of a Unix timestamp (Hinnant's civil-from-days).
fn year_of(seconds: i64) -> u16 {
    let days = seconds.div_euclid(86_400) + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let year = year_of_era + era * 400 + i64::from(month_index >= 10);
    u16::try_from(year).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clippsly_tracks_keep_identity_and_artwork() {
        let source = Clippsly {
            client: ClippslyClient::new("https://listener.example.test", "test-password"),
        };
        let row = serde_json::from_value(serde_json::json!({
            "id": 42, "title": "Song", "artist": "Artist", "album_id": 7,
            "album_title": "Album", "cover_art": "/covers/7.jpg", "duration_seconds": 12.5,
            "track_position": 3
        }))
        .unwrap();
        let track = source.track(row);
        assert_eq!(track.item_id, "42");
        assert_eq!(track.album_id, "clippsly:7");
        assert_eq!(track.duration_secs, 12);
        assert_eq!(track.track_number, Some(3));
        assert_eq!(
            track.cover.as_deref(),
            Some("https://listener.example.test/covers/7.jpg")
        );
    }

    #[test]
    fn explicit_and_release_year_carry_over() {
        let source = Clippsly {
            client: ClippslyClient::new("https://listener.example.test", "p"),
        };
        let row = serde_json::from_value(serde_json::json!({
            "id": 9, "title": "Single", "artist": "Artist", "is_explicit": true,
            "release_date": 1_704_067_199
        }))
        .unwrap();
        assert!(source.track(row).explicit);
        assert_eq!(year_of(1_704_067_199), 2023);
        assert_eq!(year_of(1_704_067_200), 2024);
        assert_eq!(year_of(0), 1970);
    }

    #[test]
    fn an_upload_moves_to_its_track_number() {
        assert_eq!(placed(&[1, 2, 9], 9, 2), Some(vec![1, 9, 2]));
        assert_eq!(placed(&[1, 2, 9], 9, 3), None);
        assert_eq!(placed(&[1, 9], 9, 7), None, "past the end stays last");
        assert_eq!(placed(&[9, 1], 9, 0), None);
    }

    #[test]
    fn an_upload_joins_only_an_album_it_clearly_belongs_to() {
        let row = |id, title: &str, artist: Option<&str>| client::AlbumRow {
            id,
            title: title.into(),
            artist: artist.map(Into::into),
        };
        let rows = [
            row(1, "Hits", None),
            row(2, "Hits", Some("Ada")),
            row(3, "Solo", None),
        ];
        assert_eq!(
            album_for(&rows, "hits", Some("ada")),
            Some(2),
            "the artist decides"
        );
        assert_eq!(album_for(&rows, "Hits", Some("Bo")), None);
        assert_eq!(album_for(&rows, "Hits", None), None, "two share the title");
        assert_eq!(album_for(&rows, "Solo", Some("Bo")), Some(3));
        assert_eq!(
            album_for(&[row(4, "Solo", Some("Ada"))], "Solo", None),
            Some(4)
        );
        assert_eq!(album_for(&rows, "Other", None), None);
    }

    #[test]
    fn playlist_refs_must_be_clippsly_ids() {
        assert_eq!(track_ids(["4", "5"]).unwrap(), [4, 5]);
        assert!(track_ids(["/music/a.flac"]).is_err());
    }

    #[test]
    fn a_track_without_an_album_is_its_own() {
        let source = Clippsly {
            client: ClippslyClient::new("https://listener.example.test", "p"),
        };
        let row = serde_json::from_value(serde_json::json!({
            "id": 9, "title": "Single", "artist": "Artist"
        }))
        .unwrap();
        assert_eq!(source.track(row).album_id, "clippsly:track-9");
    }
}
