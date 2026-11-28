//! What an integration may ask of kopuz itself, beyond the network. The host
//! supplies it; this crate only checks the manifest allows each call.

use std::future::Future;
use std::pin::Pin;

use crate::wit::{audio, audiomuse, library, playback};

/// A plain-text reason, shown to the plugin and logged.
pub type Answer<T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send>>;

pub trait Bridge: Send + Sync + 'static {
    fn control(&self, command: playback::Command) -> Answer<()>;
    fn queue(&self, keys: Vec<String>, mode: playback::QueueMode) -> Answer<()>;

    fn search(&self, query: String, limit: u32) -> Answer<Vec<library::Track>>;
    fn tracks(&self, keys: Vec<String>) -> Answer<Vec<library::Track>>;
    fn album_tracks(&self, album_id: String) -> Answer<Vec<library::Track>>;
    fn artist_tracks(&self, artist_key: String) -> Answer<Vec<library::Track>>;
    fn tracks_page(&self, offset: u32, limit: u32) -> Answer<library::TrackPage>;
    fn playlists(&self) -> Answer<Vec<library::Playlist>>;
    fn favorites(&self) -> Answer<Vec<String>>;
    fn tempos(&self, keys: Vec<String>) -> Answer<Vec<Option<f32>>>;

    fn excerpt(&self, key: String, end: audio::End, seconds: f32) -> Answer<audio::Clip>;

    /// AudioMuse-AI's plan for a pair, without waiting; a host without it
    /// has none.
    fn audiomuse_mix(&self, outgoing: String, incoming: String) -> Answer<audiomuse::Mix> {
        let _ = (outgoing, incoming);
        Box::pin(async { Ok(audiomuse::Mix::Unavailable) })
    }

    /// The tempos AudioMuse-AI measured, where it has them.
    fn audiomuse_tempos(&self, keys: Vec<String>) -> Answer<Vec<Option<f32>>> {
        Box::pin(async move { Ok(vec![None; keys.len()]) })
    }

    /// The plugin's own store; `plugin_id` keeps each plugin to its own keys.
    fn store_get(&self, plugin_id: String, key: String) -> Answer<Option<Vec<u8>>>;
    fn store_put(&self, plugin_id: String, key: String, value: Vec<u8>) -> Answer<()>;
    fn store_remove(&self, plugin_id: String, key: String) -> Answer<()>;
    fn store_trim(&self, plugin_id: String, keep: u32) -> Answer<()>;
}

/// The most a single library call hands a plugin.
pub const MAX_PAGE: u32 = 500;

/// The longest excerpt of a track a plugin may ask for.
pub const MAX_EXCERPT_SECONDS: f32 = 120.0;
