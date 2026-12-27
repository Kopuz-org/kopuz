//! What an integration plugin may do to kopuz, carried into the daemon's own
//! API, the one the apps use: the plugin host checks each call against the
//! plugin's manifest first.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use api::{
    LibraryApi, Page, PlayerApi, PlayerCommand, PlaylistApi, QueueContext, QueueMode,
    SetQueueRequest, TrackFilter, TrackInfo,
};
use plugin_host::wit::{audio, library, playback};
use plugin_host::{Answer, Bridge};

/// Weak, since the API holds the integrations that hold this.
pub struct ApiBridge<A> {
    api: Weak<A>,
    /// Tempos and the files audio is decoded from.
    library: Arc<crate::LibraryService>,
    /// Where a plugin's own store lives.
    db: db::Db,
}

impl<A> ApiBridge<A> {
    pub fn new(api: Weak<A>, library: Arc<crate::LibraryService>, db: db::Db) -> Self {
        Self { api, library, db }
    }
}

impl<A: Send + Sync + 'static> ApiBridge<A> {
    fn api(&self) -> Result<Arc<A>, String> {
        self.api
            .upgrade()
            .ok_or_else(|| "kopuz is shutting down".to_string())
    }
}

/// Sets the flag when dropped, so work that outlives its caller can tell.
struct CancelOnDrop(Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn track(info: TrackInfo) -> library::Track {
    library::Track {
        key: info.key,
        title: info.title,
        artist: info.artist,
        album: info.album,
        album_id: info.album_id,
        duration_ms: info.duration_ms,
        track_number: info.track_number,
        disc_number: info.disc_number,
        musicbrainz_recording_id: info.musicbrainz_recording_id,
        musicbrainz_release_id: info.musicbrainz_release_id,
    }
}

fn page(offset: u32, limit: u32) -> Page {
    Page {
        offset,
        limit: limit.min(plugin_host::MAX_PAGE),
    }
}

fn command(command: playback::Command) -> PlayerCommand {
    match command {
        playback::Command::Play => PlayerCommand::Play,
        playback::Command::Pause => PlayerCommand::Pause,
        playback::Command::Toggle => PlayerCommand::Toggle,
        playback::Command::Next => PlayerCommand::Next,
        playback::Command::Previous => PlayerCommand::Previous,
        playback::Command::Stop => PlayerCommand::Stop,
        playback::Command::Seek(position_ms) => PlayerCommand::Seek {
            position_ms,
            expected_token: None,
        },
        playback::Command::Volume(volume) => PlayerCommand::SetVolume {
            volume: volume.clamp(0.0, 1.0),
        },
    }
}

/// `keys` the library returned rows for, in the order they were asked, each once.
fn known_keys(keys: Vec<String>, known: &[api::TrackInfo]) -> Vec<String> {
    let held: std::collections::HashSet<&str> =
        known.iter().map(|track| track.key.as_str()).collect();
    let mut seen = std::collections::HashSet::new();
    keys.into_iter()
        .filter(|key| held.contains(key.as_str()) && seen.insert(key.clone()))
        .collect()
}

fn queue_request(keys: Vec<String>, mode: playback::QueueMode) -> SetQueueRequest {
    let (mode, start_index) = match mode {
        playback::QueueMode::Replace => (QueueMode::Replace, Some(0)),
        playback::QueueMode::PlayNext => (QueueMode::PlayNext, None),
        playback::QueueMode::Append => (QueueMode::Append, None),
    };
    SetQueueRequest {
        mode,
        context: QueueContext::Tracks { keys },
        start_index,
        shuffle: None,
    }
}

impl<A> Bridge for ApiBridge<A>
where
    A: PlayerApi + LibraryApi + PlaylistApi + Send + Sync + 'static,
{
    fn control(&self, order: playback::Command) -> Answer<()> {
        let api = self.api();
        Box::pin(async move {
            api?.player_command(command(order))
                .await
                .map(|_| ())
                .map_err(|error| error.message)
        })
    }

    fn queue(&self, keys: Vec<String>, mode: playback::QueueMode) -> Answer<()> {
        let api = self.api();
        Box::pin(async move {
            let api = api?;
            // Only what the library holds: a key it does not would be read as a path on
            // disk or looked up at the source, which is more than reading the library allows.
            let known = api
                .tracks_by_keys(keys.clone())
                .await
                .map_err(|error| error.message)?;
            let keys = known_keys(keys, &known);
            if keys.is_empty() {
                return Err("none of those tracks are in the library".into());
            }
            api.set_queue(queue_request(keys, mode))
                .await
                .map(|_| ())
                .map_err(|error| error.message)
        })
    }

    fn search(&self, query: String, limit: u32) -> Answer<Vec<library::Track>> {
        let api = self.api();
        Box::pin(async move {
            // An empty search filters nothing, which would hand back whatever comes first.
            if query.trim().is_empty() {
                return Ok(Vec::new());
            }
            let filter = TrackFilter {
                search: Some(query),
                ..TrackFilter::default()
            };
            let found = api?
                .tracks(filter, page(0, limit))
                .await
                .map_err(|error| error.message)?;
            Ok(found.items.into_iter().map(track).collect())
        })
    }

    fn tracks(&self, keys: Vec<String>) -> Answer<Vec<library::Track>> {
        let api = self.api();
        Box::pin(async move {
            let found = api?
                .tracks_by_keys(keys)
                .await
                .map_err(|error| error.message)?;
            Ok(found.into_iter().map(track).collect())
        })
    }

    fn album_tracks(&self, album_id: String) -> Answer<Vec<library::Track>> {
        let api = self.api();
        Box::pin(async move {
            let found = api?
                .album_tracks(album_id, page(0, plugin_host::MAX_PAGE))
                .await
                .map_err(|error| error.message)?;
            Ok(found.items.into_iter().map(track).collect())
        })
    }

    fn artist_tracks(&self, artist_key: String) -> Answer<Vec<library::Track>> {
        let api = self.api();
        Box::pin(async move {
            let found = api?
                .artist_tracks(artist_key, page(0, plugin_host::MAX_PAGE))
                .await
                .map_err(|error| error.message)?;
            Ok(found.items.into_iter().map(track).collect())
        })
    }

    fn tracks_page(&self, offset: u32, limit: u32) -> Answer<library::TrackPage> {
        let api = self.api();
        Box::pin(async move {
            let found = api?
                .tracks(TrackFilter::default(), page(offset, limit))
                .await
                .map_err(|error| error.message)?;
            Ok(library::TrackPage {
                total: found.total,
                tracks: found.items.into_iter().map(track).collect(),
            })
        })
    }

    fn playlists(&self) -> Answer<Vec<library::Playlist>> {
        let api = self.api();
        Box::pin(async move {
            let catalog = api?.playlists().await.map_err(|error| error.message)?;
            Ok(catalog
                .playlists
                .into_iter()
                .map(|playlist| library::Playlist {
                    id: playlist.id,
                    name: playlist.name,
                    track_keys: playlist.track_keys,
                })
                .collect())
        })
    }

    fn favorites(&self) -> Answer<Vec<String>> {
        let api = self.api();
        Box::pin(async move { Ok(api?.favorites().await.map_err(|error| error.message)?.refs) })
    }

    fn tempos(&self, keys: Vec<String>) -> Answer<Vec<Option<f32>>> {
        let library = Arc::clone(&self.library);
        Box::pin(async move { library.tempos(&keys).await.map_err(|error| error.message) })
    }

    fn excerpt(&self, key: String, end: audio::End, seconds: f32) -> Answer<audio::Clip> {
        let library = Arc::clone(&self.library);
        Box::pin(async move {
            let path = library
                .audio_file(&key)
                .await
                .map_err(|error| error.message)?
                .ok_or_else(|| "no copy of this track on disk".to_string())?;
            // A call that times out drops this future; the decode, which tokio
            // cannot abort, then sees the flag and stops.
            let cancel = Arc::new(AtomicBool::new(false));
            let _cancel_on_drop = CancelOnDrop(Arc::clone(&cancel));
            // Decoding a file is minutes of CPU at worst, which would stall the runtime.
            tokio::task::spawn_blocking(move || {
                crate::plugin_excerpt::excerpt(&path, end, seconds, &cancel)
            })
            .await
            .map_err(|error| error.to_string())?
        })
    }

    fn store_get(&self, plugin_id: String, key: String) -> Answer<Option<Vec<u8>>> {
        let db = self.db.clone();
        Box::pin(async move {
            db.plugin_store_get(&plugin_id, &key)
                .await
                .map_err(|error| error.to_string())
        })
    }

    fn store_put(&self, plugin_id: String, key: String, value: Vec<u8>) -> Answer<()> {
        let db = self.db.clone();
        Box::pin(async move {
            db.plugin_store_put(&plugin_id, &key, &value)
                .await
                .map_err(|error| error.to_string())
        })
    }

    fn store_remove(&self, plugin_id: String, key: String) -> Answer<()> {
        let db = self.db.clone();
        Box::pin(async move {
            db.plugin_store_remove(&plugin_id, &key)
                .await
                .map_err(|error| error.to_string())
        })
    }

    fn store_trim(&self, plugin_id: String, keep: u32) -> Answer<()> {
        let db = self.db.clone();
        Box::pin(async move {
            db.plugin_store_trim(&plugin_id, keep)
                .await
                .map_err(|error| error.to_string())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugins_command_is_the_players() {
        assert_eq!(command(playback::Command::Next), PlayerCommand::Next);
        assert_eq!(
            command(playback::Command::Seek(30_000)),
            PlayerCommand::Seek {
                position_ms: 30_000,
                expected_token: None,
            }
        );
        assert_eq!(
            command(playback::Command::Volume(7.0)),
            PlayerCommand::SetVolume { volume: 1.0 },
            "a volume past full is full"
        );
    }

    #[test]
    fn only_keys_the_library_holds_are_queued() {
        let held = |key: &str| api::TrackInfo {
            key: key.into(),
            ..Default::default()
        };
        let asked = ["b", "/etc/passwd", "a", "b"].map(String::from).to_vec();
        assert_eq!(known_keys(asked, &[held("a"), held("b")]), ["b", "a"]);
    }

    #[test]
    fn replacing_the_queue_plays_its_first_track_and_adding_does_not() {
        let keys = vec!["a".to_string(), "b".to_string()];
        let replace = queue_request(keys.clone(), playback::QueueMode::Replace);
        assert_eq!(replace.mode, QueueMode::Replace);
        assert_eq!(replace.start_index, Some(0));
        assert_eq!(replace.context, QueueContext::Tracks { keys: keys.clone() });
        let next = queue_request(keys, playback::QueueMode::PlayNext);
        assert_eq!(next.mode, QueueMode::PlayNext);
        assert_eq!(next.start_index, None);
    }
}
