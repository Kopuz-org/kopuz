//! A signed-in connection to a plugin's service. An instance runs one call at
//! a time and a sync can hold one for minutes, so a session keeps a small pool
//! and the next stream never waits behind it. The plugin under a session can
//! be swapped while it runs: calls already going finish on the instance they
//! started on, and every later call opens on the new code.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use tokio::sync::{Mutex, Semaphore};
use wasmtime::component::ResourceAny;

use crate::plugin::{Instance, Plugin, Source};
use crate::v01::{self, Modern};
use crate::{PluginError, wit};

const MAX_INSTANCES: usize = 4;

/// Calls running at once across every session, since each instance's memory
/// can grow to the per-plugin limit while it runs.
const MAX_RUNNING: usize = 8;

static RUNNING: Semaphore = Semaphore::const_new(MAX_RUNNING);

const MAX_BIT_DEPTHS: usize = 1_000_000;
const MAX_BPMS: usize = 1_000_000;

/// CDN URLs are signed per resolve, so old entries are never asked for again.
const MAX_DECRYPTIONS: usize = 256;

/// Requests time out on their own; this stops a plugin that never returns.
/// A first sync of a large library is one call.
pub(crate) const CALL_LIMIT: std::time::Duration = std::time::Duration::from_secs(30 * 60);

struct Live {
    /// The code this instance runs, which may no longer be the session's.
    plugin: Arc<Plugin>,
    instance: Instance,
    session: ResourceAny,
}

pub struct Session {
    plugin: RwLock<Arc<Plugin>>,
    connection: wit::Connection,
    idle: Mutex<Vec<Live>>,
    slots: Semaphore,
    /// Every bit depth a call reported, kept for whichever later read converts its track.
    bit_depths: std::sync::Mutex<HashMap<String, u8>>,
    /// Every tempo a call reported, kept like `bit_depths`.
    bpms: std::sync::Mutex<HashMap<String, f32>>,
    /// How to decrypt the streams a call resolved, by URL, until each is opened.
    decryptions: std::sync::Mutex<HashMap<String, crate::Decryption>>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("plugin", &self.plugin().id())
            .field("service", &self.connection.service)
            .finish_non_exhaustive()
    }
}

impl Session {
    pub fn new(plugin: Arc<Plugin>, connection: wit::Connection) -> Self {
        Self {
            plugin: RwLock::new(plugin),
            connection,
            idle: Mutex::new(Vec::new()),
            slots: Semaphore::new(MAX_INSTANCES),
            bit_depths: std::sync::Mutex::default(),
            bpms: std::sync::Mutex::default(),
            decryptions: std::sync::Mutex::default(),
        }
    }

    /// The bit depth the plugin reported for `item_id`, 0 when it reported none.
    pub fn bit_depth(&self, item_id: &str) -> u8 {
        self.bit_depths
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(item_id)
            .copied()
            .unwrap_or(0)
    }

    /// The tempo the plugin reported for `item_id`, if any.
    pub fn bpm(&self, item_id: &str) -> Option<f32> {
        self.bpms
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(item_id)
            .copied()
    }

    /// How to decrypt the stream at `url`, if the plugin said it is encrypted.
    /// Kept for further reads of the same URL.
    pub fn decryption(&self, url: &str) -> Option<crate::Decryption> {
        self.decryptions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(url)
            .copied()
    }

    fn keep_details(&self, live: &mut Live) {
        let decryptions = std::mem::take(&mut live.instance.store.data_mut().decryptions);
        if !decryptions.is_empty() {
            let mut kept = self
                .decryptions
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if kept.len() >= MAX_DECRYPTIONS {
                kept.clear();
            }
            kept.extend(decryptions);
        }
        let bpms = std::mem::take(&mut live.instance.store.data_mut().bpms);
        if !bpms.is_empty() {
            let mut kept = self
                .bpms
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if kept.len() >= MAX_BPMS {
                kept.clear();
            }
            kept.extend(bpms);
        }
        let reported = std::mem::take(&mut live.instance.store.data_mut().bit_depths);
        if reported.is_empty() {
            return;
        }
        let mut kept = self
            .bit_depths
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // Starting over beats growing without bound; the next sync reports them again.
        if kept.len() >= MAX_BIT_DEPTHS {
            kept.clear();
        }
        kept.extend(reported);
    }

    /// The plugin new calls run on.
    pub fn plugin(&self) -> Arc<Plugin> {
        Arc::clone(
            &self
                .plugin
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
    }

    /// Run every later call on `plugin`. Idle instances of the old code are
    /// dropped; busy ones finish their call and are dropped then.
    pub fn swap(&self, plugin: Arc<Plugin>) {
        *self
            .plugin
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = plugin;
        // A call holding the lock is about to check the plugin itself.
        if let Ok(mut idle) = self.idle.try_lock() {
            let current = self.plugin();
            idle.retain(|live| Arc::ptr_eq(&live.plugin, &current));
        }
    }

    /// Drops the instances waiting for a call. A wasm memory never shrinks,
    /// so one that grew to hold an upload would otherwise keep it.
    pub async fn release_idle(&self) {
        self.idle.lock().await.clear();
    }

    pub fn service(&self) -> &str {
        &self.connection.service
    }

    async fn open(&self, plugin: Arc<Plugin>) -> Result<Live, PluginError> {
        let mut instance = plugin
            .instantiate(&self.connection.url, &self.connection.folders)
            .await?;
        let guest = plugin.guest_connection(&self.connection);
        let constructed = plugin
            .starting("opening a session", async {
                match &instance.bindings {
                    Source::Current(source) => {
                        source
                            .kopuz_plugin_source()
                            .session()
                            .call_constructor(&mut instance.store, &guest)
                            .await
                    }
                    Source::Legacy(source) => {
                        source
                            .kopuz_plugin_source()
                            .session()
                            .call_constructor(&mut instance.store, &guest)
                            .await
                    }
                    Source::V01(source) => {
                        source
                            .kopuz_plugin_source()
                            .session()
                            .call_constructor(&mut instance.store, &v01::connection(&guest))
                            .await
                    }
                }
            })
            .await?;
        let session = constructed.map_err(|error| plugin.trapped(error))?;
        Ok(Live {
            plugin,
            instance,
            session,
        })
    }

    /// An idle instance of the current plugin, or a new one.
    async fn checkout(&self) -> Result<Live, PluginError> {
        let current = self.plugin();
        let idle = {
            let mut idle = self.idle.lock().await;
            idle.retain(|live| Arc::ptr_eq(&live.plugin, &current));
            idle.pop()
        };
        match idle {
            Some(live) => Ok(live),
            None => self.open(current).await,
        }
    }

    /// Pool `live` again, unless the plugin was swapped while it ran.
    async fn checkin(&self, live: Live) {
        let mut idle = self.idle.lock().await;
        if Arc::ptr_eq(&live.plugin, &self.plugin()) {
            idle.push(live);
        }
    }
}

macro_rules! legacy_call {
    ($guest:expr, $store:expr, $session:expr, call_upload_track, $file:expr, $data:expr, $album:expr) => {
        if $album.is_some() {
            Ok(Err(wit::SourceError::Unsupported("uploading into an album".into())))
        } else {
            $guest.call_upload_track($store, $session, $file, $data).await
        }
    };
    ($guest:expr, $store:expr, $session:expr, call_upload_album, $($arg:expr),*) => {
        Ok(Err(wit::SourceError::Unsupported("uploading albums".into())))
    };
    ($guest:expr, $store:expr, $session:expr, call_upload_targets) => {
        Ok(Ok(wit::UploadTargets { albums: Vec::new(), new_albums: false }))
    };
    ($guest:expr, $store:expr, $session:expr, $call:ident $(, $arg:expr)*) => {
        $guest.$call($store, $session, $($arg),*).await
    };
}

/// A call to a source built against 0.1, answering for the calls it lacks.
macro_rules! v01_call {
    ($guest:expr, $store:expr, $session:expr, call_upload_track, $file:expr, $data:expr, $album:expr) => {
        if $album.is_some() {
            Ok(Err(wit::SourceError::Unsupported("uploading into an album".into())))
        } else {
            $guest.call_upload_track($store, $session, $file, $data).await.map(Modern::modern)
        }
    };
    ($guest:expr, $store:expr, $session:expr, call_upload_targets) => {
        Ok(Ok(wit::UploadTargets { albums: Vec::new(), new_albums: false }))
    };
    ($guest:expr, $store:expr, $session:expr, call_upload_album, $($arg:expr),*) => {
        v01_call!(@lacks "uploading albums")
    };
    ($guest:expr, $store:expr, $session:expr, call_set_rating, $($arg:expr),*) => {
        v01_call!(@lacks "ratings")
    };
    ($guest:expr, $store:expr, $session:expr, call_start_mix, $($arg:expr),*) => {
        v01_call!(@lacks "mixes")
    };
    ($guest:expr, $store:expr, $session:expr, call_sonic_path, $($arg:expr),*) => {
        v01_call!(@lacks "sonic paths")
    };
    ($guest:expr, $store:expr, $session:expr, call_fetch_artist_info, $($arg:expr),*) => {
        v01_call!(@lacks "artist details")
    };
    ($guest:expr, $store:expr, $session:expr, call_fetch_radio_stations) => {
        v01_call!(@lacks "radio stations")
    };
    ($guest:expr, $store:expr, $session:expr, call_remove_from_playlist, $playlist:expr, $entry:expr, $position:expr) => {
        $guest
            .call_remove_from_playlist($store, $session, $playlist, &v01::entry($entry), $position)
            .await
            .map(Modern::modern)
    };
    ($guest:expr, $store:expr, $session:expr, call_reorder_playlist, $playlist:expr, $ordered:expr, $moved:expr, $index:expr) => {
        $guest
            .call_reorder_playlist($store, $session, $playlist, &v01::entries($ordered), &v01::entry($moved), $index)
            .await
            .map(Modern::modern)
    };
    ($guest:expr, $store:expr, $session:expr, call_resolve_stream, $item:expr, $quality:expr) => {
        $guest
            .call_resolve_stream($store, $session, $item, v01::quality($quality))
            .await
            .map(Modern::modern)
    };
    (@lacks $what:literal) => {
        Ok(Err(wit::SourceError::Unsupported(concat!($what, " in a plugin built for API 0.1").into())))
    };
    ($guest:expr, $store:expr, $session:expr, $call:ident $(, $arg:expr)*) => {
        $guest.$call($store, $session, $($arg),*).await.map(Modern::modern)
    };
}

/// One method per session call. An instance that trapped is dropped, since
/// its memory may be half-written.
macro_rules! calls {
    ($(
        $(#[$meta:meta])*
        fn $name:ident => $call:ident ( $( $arg:ident : $ty:ty => $pass:expr ),* ) -> $ret:ty;
    )*) => {
        impl Session {
            $(
                $(#[$meta])*
                pub async fn $name(&self, $( $arg: $ty ),*) -> Result<$ret, PluginError> {
                    let _slot = self
                        .slots
                        .acquire()
                        .await
                        .map_err(|_| PluginError::Runtime("the session is closed".into()))?;
                    let _running = RUNNING
                        .acquire()
                        .await
                        .map_err(|_| PluginError::Runtime("plugins have stopped".into()))?;
                    let mut live = self.checkout().await?;
                    let call = async {
                        let store = &mut live.instance.store;
                        match &live.instance.bindings {
                            Source::Current(source) => source.kopuz_plugin_source().session().$call(store, live.session, $( $pass ),*).await,
                            Source::Legacy(_source) => legacy_call!(_source.kopuz_plugin_source().session(), store, live.session, $call $(, $pass)*),
                            Source::V01(_source) => v01_call!(_source.kopuz_plugin_source().session(), store, live.session, $call $(, $pass)*),
                        }
                    };
                    match tokio::time::timeout(CALL_LIMIT, call).await {
                        Ok(Ok(value)) => {
                            self.keep_details(&mut live);
                            self.checkin(live).await;
                            Ok(value)
                        }
                        Ok(Err(error)) => Err(live.plugin.trapped(error)),
                        Err(_) => {
                            tracing::error!(plugin = %live.plugin.id(), "plugin call timed out");
                            Err(PluginError::TimedOut)
                        }
                    }
                }
            )*
        }
    };
}

type Fallible<T> = Result<T, wit::SourceError>;

calls! {
    fn validate => call_validate() -> wit::AuthOutcome;
    fn diagnose => call_diagnose() -> Fallible<Vec<wit::Check>>;
    fn keepalive => call_keepalive() -> Fallible<()>;
    fn user_id => call_user_id() -> Fallible<Option<String>>;

    fn fetch_library => call_fetch_library() -> Fallible<wit::LibrarySnapshot>;
    fn fetch_artists => call_fetch_artists() -> Fallible<Vec<wit::ArtistListing>>;
    fn fetch_album_tracks => call_fetch_album_tracks(album_id: &str => album_id) -> Fallible<Vec<wit::Track>>;
    fn fetch_track => call_fetch_track(item_id: &str => item_id) -> Fallible<Option<wit::Track>>;
    fn search => call_search(query: &str => query) -> Fallible<wit::SearchResults>;

    fn fetch_playlists => call_fetch_playlists() -> Fallible<Vec<wit::PlaylistMeta>>;
    fn fetch_playlist_entries => call_fetch_playlist_entries(playlist_id: &str => playlist_id) -> Fallible<Vec<wit::Track>>;
    fn fetch_playlist_page => call_fetch_playlist_page(
        playlist_id: &str => playlist_id,
        cursor: Option<&str> => cursor
    ) -> Fallible<wit::TrackPage>;
    fn add_to_playlist => call_add_to_playlist(
        playlist_id: &str => playlist_id,
        item_refs: &[String] => item_refs
    ) -> Fallible<Vec<String>>;
    fn create_playlist => call_create_playlist(
        name: &str => name,
        item_refs: &[String] => item_refs
    ) -> Fallible<String>;
    fn remove_from_playlist => call_remove_from_playlist(
        playlist_id: &str => playlist_id,
        entry: &wit::PlaylistEntry => entry,
        position: u32 => position
    ) -> Fallible<()>;
    fn reorder_playlist => call_reorder_playlist(
        playlist_id: &str => playlist_id,
        ordered: &[wit::PlaylistEntry] => ordered,
        moved: &wit::PlaylistEntry => moved,
        new_index: u32 => new_index
    ) -> Fallible<()>;
    fn set_playlist_image => call_set_playlist_image(
        playlist_id: &str => playlist_id,
        image: &[u8] => image,
        content_type: &str => content_type
    ) -> Fallible<()>;
    fn delete_remote_playlist => call_delete_remote_playlist(playlist_id: &str => playlist_id) -> Fallible<()>;

    fn fetch_favorites => call_fetch_favorites() -> Fallible<Vec<String>>;
    fn fetch_favorites_page => call_fetch_favorites_page(cursor: Option<&str> => cursor) -> Fallible<wit::TrackPage>;
    fn push_favorite => call_push_favorite(item_id: &str => item_id, on: bool => on) -> Fallible<()>;

    fn set_rating => call_set_rating(item_id: &str => item_id, stars: u8 => stars) -> Fallible<()>;

    fn resolve_stream => call_resolve_stream(
        item_id: &str => item_id,
        quality: wit::StreamQuality => quality
    ) -> Fallible<wit::StreamInfo>;
    fn download_track => call_download_track(item_id: &str => item_id) -> Fallible<Vec<u8>>;
    fn upload_track => call_upload_track(
        filename: &str => filename,
        content: &[u8] => content,
        album: Option<&str> => album
    ) -> Fallible<()>;
    fn upload_album => call_upload_album(
        title: &str => title,
        artist: Option<&str> => artist,
        files: &[wit::UploadFile] => files
    ) -> Fallible<()>;
    fn upload_targets => call_upload_targets() -> Fallible<wit::UploadTargets>;
    fn storage_quota => call_storage_quota() -> Fallible<wit::StorageQuota>;

    fn start_radio => call_start_radio(seed_ref: &str => seed_ref) -> Fallible<wit::TrackPage>;
    fn start_playlist_radio => call_start_playlist_radio(playlist_ref: &str => playlist_ref) -> Fallible<wit::TrackPage>;
    fn more_radio => call_more_radio(cursor: &str => cursor) -> Fallible<wit::TrackPage>;
    fn start_mix => call_start_mix(
        seed: wit::MixSeed => seed,
        refs: &[String] => refs
    ) -> Fallible<wit::TrackPage>;
    fn sonic_path => call_sonic_path(
        from_id: &str => from_id,
        to_id: &str => to_id,
        count: u32 => count
    ) -> Fallible<wit::TrackPage>;

    fn fetch_artist_info => call_fetch_artist_info(artist_id: &str => artist_id) -> Fallible<Option<wit::ArtistInfo>>;
    fn fetch_radio_stations => call_fetch_radio_stations() -> Fallible<Vec<wit::RadioStation>>;

    fn save_play_queue => call_save_play_queue(
        item_ids: &[String] => item_ids,
        current_index: u32 => current_index,
        position_ms: u64 => position_ms
    ) -> Fallible<bool>;
    fn get_play_queue => call_get_play_queue() -> Fallible<Option<wit::RemotePlayQueue>>;

    fn scrobble_now_playing => call_scrobble_now_playing(item_id: &str => item_id) -> Fallible<()>;
    fn scrobble => call_scrobble(item_id: &str => item_id) -> Fallible<()>;
    fn report_playback_start => call_report_playback_start(item_id: &str => item_id) -> Fallible<()>;
    fn report_playback_stopped => call_report_playback_stopped(
        item_id: &str => item_id,
        position_ticks: u64 => position_ticks
    ) -> Fallible<()>;
    fn report_playback_progress => call_report_playback_progress(
        item_id: &str => item_id,
        position_ticks: u64 => position_ticks,
        is_paused: bool => is_paused
    ) -> Fallible<()>;
}
