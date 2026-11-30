//! The Kopuz daemon core: playback session, queue state, library, config, and
//! job services, with a [`LocalApi`] over them. Pure tokio -- no Dioxus, no
//! wire, no socket. Whoever hosts it decides how (or whether) to serve it:
//! `kopuz-kopuzd` puts it behind gRPC, the app calls it in-process.

#[cfg(any(target_os = "android", test))]
mod android_auto;
#[cfg(any(target_os = "android", test))]
mod android_signin;
mod artist_row;
pub mod artwork;
pub mod auto_sync;
pub mod boot;
pub mod catalog;
pub mod config_service;
pub mod credentials;
pub mod downloads;
mod error;
pub mod external;
pub mod favorites;
pub mod folder_scan;
pub mod integrations;
pub mod jobs;
pub mod library;
pub mod listen_link;
mod m3u;
pub mod mix_ahead;
pub mod mutations;
mod network;
mod nightly_seed;
pub mod offline;
pub mod offline_cache;
pub mod os_media;
pub mod ownership;
pub mod persistence;
mod playback;
pub mod playlist_import;
pub mod playlists;
pub mod plugin_audio;
pub mod plugin_bridge;
mod plugin_excerpt;
pub mod plugin_integrations;
pub mod plugin_listeners;
pub mod plugin_ticks;
pub mod plugins;
pub mod prefs;
pub mod queue_model;
pub mod radio;
mod recovery;
pub mod script_engine;
pub mod scrobbler;
pub mod services;
pub mod session;
pub mod sources;
pub mod spotify;
pub mod transition;
pub mod url_download;
pub mod video;
mod wire;

pub use artwork::ArtworkService;
pub use catalog::CatalogService;
pub use config_service::ConfigService;
pub use credentials::CredentialStore;
pub use downloads::DownloadsService;
pub use external::{ExternalPlayer, ExternalReport};
pub use favorites::FavoritesService;
pub use integrations::IntegrationService;
pub use integrations::PresencePause;
pub use integrations::SourceRecorder;
pub use jobs::JobRunner;
pub use library::LibraryService;
pub use mutations::MutationService;
pub use offline::OfflineIndex;
pub use offline_cache::OfflineCache;
pub use ownership::DatabaseLease;
pub use persistence::{DbQueueStore, QueueStore};
pub use playlists::PlaylistService;
pub use plugins::PluginService;
pub use prefs::PrefsService;
pub use queue_model::{NextOutcome, QueueModel};
pub use radio::RadioService;
pub use scrobbler::Scrobbler;
pub use session::{LocalApi, PlaybackServices, QueueMaterializer, SessionHandle};
pub use sources::SourceService;
pub use spotify::SpotifySink;
pub use url_download::UrlDownloadService;
pub use video::VideoService;
