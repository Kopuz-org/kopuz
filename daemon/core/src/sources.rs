//! Source construction, credentials, switching, and browser sign-in.
//! Clients receive `SourceInfo` with authentication status, never credentials.

mod auth;
mod connectivity;
mod editing;
mod removable;
#[cfg(test)]
mod tests;
mod upkeep;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use api::{
    ApiError, ErrorCode, ErrorReason, NetworkStatus, SourceCapabilities, SourceInfo, SourceState,
    Table,
};
use server::source::{AuthOutcome, MediaSource};
use server::sources::Sources;

#[cfg(not(target_os = "android"))]
use self::upkeep::resume_from_profiles;
use self::upkeep::try_resume_ytmusic;
use crate::config_service::ConfigService;
use crate::network::{self, Verdict};
use crate::recovery::Recovery;
use crate::session::SessionHandle;

/// How long a browser sign-in may sit waiting for a person.
const SIGNIN_TIMEOUT: Duration = Duration::from_secs(300);

const LOCAL_SOURCES: [config::SettingKey; 1] = [config::SettingKey::Library(
    config::LibraryKey::LocalSources,
)];

/// How often an active source that is not online is probed again, so it recovers without a switch.
const RETRY_PROBE: Duration = Duration::from_secs(60);

pub struct SourceService {
    db: db::Db,
    session: SessionHandle,
    config: Arc<ConfigService>,
    /// The authority on the sources; the session's copy follows it.
    current: tokio::sync::Mutex<HeldSources>,
    /// Each source's last probe answer, tagged with the probe that wrote it.
    status: Mutex<HashMap<String, (u64, SourceState)>>,
    probes: AtomicU64,
    upstream: Arc<dyn Upstream>,
    recovery: Recovery,
    /// The core's runtime. The desktop UI calls this service in-process on
    /// its own thread, and work that blocks has to run here instead.
    runtime: tokio::runtime::Handle,
    /// Itself, for the network checks a failed request starts in the background.
    me: Weak<SourceService>,
    network: Mutex<NetworkStatus>,
    checker: network::Checker,
    rechecking: AtomicBool,
    removable: tokio::sync::Mutex<HashMap<String, config::MusicServer>>,
}

struct HeldSources {
    saved: Arc<Sources>,
    temporary: Option<config::MusicServer>,
}

impl HeldSources {
    fn running(&self) -> Arc<Sources> {
        match &self.temporary {
            Some(server) => {
                let mut sources = Sources::clone(&self.saved);
                sources.set_active_server(server.clone());
                Arc::new(sources)
            }
            None => self.saved.clone(),
        }
    }
}

#[async_trait::async_trait]
pub(crate) trait Upstream: Send + Sync {
    async fn validate(&self, source: &dyn MediaSource) -> AuthOutcome;

    /// The stored cookies after one `verify_session` rotation, else a fresh read of
    /// the profile it signed in with.
    async fn recover_ytmusic(&self, server: &config::MusicServer, id: &str) -> Option<String>;

    /// Ask the connectivity check addresses whether the internet is there.
    async fn internet(&self, urls: &[String]) -> Verdict;
}

struct Network;

#[async_trait::async_trait]
impl Upstream for Network {
    async fn validate(&self, source: &dyn MediaSource) -> AuthOutcome {
        source.validate().await
    }

    async fn internet(&self, urls: &[String]) -> Verdict {
        let Some(client) = network::check_client() else {
            return Verdict::Unchecked;
        };
        network::check(urls, |url| {
            let client = client.clone();
            async move { network::probe(&client, url).await }
        })
        .await
    }

    async fn recover_ytmusic(&self, server: &config::MusicServer, id: &str) -> Option<String> {
        let stored = server.access_token.clone();
        if let Some(cookies) = try_resume_ytmusic(stored).await {
            return Some(cookies);
        }
        #[cfg(target_os = "android")]
        {
            let _ = id;
            None
        }
        #[cfg(not(target_os = "android"))]
        {
            let browser = server::cookies::resolve_browser(server.yt_browser).await;
            resume_from_profiles(browser, id, server.yt_profile.as_deref()).await
        }
    }
}

fn auth_expired<T>(result: &Result<T, ApiError>) -> bool {
    matches!(result, Err(error) if error.code == ErrorCode::SourceAuthExpired)
}

fn db_error(error: db::DbError) -> ApiError {
    ApiError::internal(format!("database error: {error}"))
}

/// The stored sources, storing a device id the first time one is made.
pub async fn load(db: &db::Db) -> Result<Sources, db::DbError> {
    let stored = db.load_sources().await?;
    let fresh = stored.device_id.is_none();
    let sources = Sources::from(stored);
    if fresh {
        db.set_device_id(&sources.device_id).await?;
    }
    Ok(sources)
}

/// Write what moved between `before` and `after`; a removed server goes last, once nothing else names it.
async fn persist(db: &db::Db, before: &Sources, after: &Sources) -> Result<(), db::DbError> {
    for saved in &after.servers {
        if before.find_saved_server(&saved.id) != Some(saved) {
            db.save_server(saved).await?;
        }
    }
    if let Some(server) = &after.server
        && before.server.as_ref() != Some(server)
    {
        db.save_active_server(server).await?;
    }
    for (id, folders) in &after.folders {
        if before.folders.get(id) != Some(folders) {
            db.set_server_folders(id, folders).await?;
        }
    }
    for id in before.folders.keys() {
        if !after.folders.contains_key(id) {
            db.set_server_folders(id, &[]).await?;
        }
    }
    if before.active != after.active {
        db.set_active_source(&after.active).await?;
    }
    if before.device_id != after.device_id {
        db.set_device_id(&after.device_id).await?;
    }
    let active_id = after
        .server
        .as_ref()
        .and_then(|server| server.id.as_deref());
    for saved in &before.servers {
        if after.find_saved_server(&saved.id).is_none() && active_id != Some(saved.id.as_str()) {
            db.delete_server(&saved.id).await?;
        }
    }
    Ok(())
}

/// The in-process capability struct, as the wire describes it.
fn capabilities(source: &dyn server::source::MediaSource) -> SourceCapabilities {
    use api::{AlbumPresentation, ArtistPresentation, FavoritesSyncMode, PlaylistCapability};
    use server::source::{AlbumType, ArtistView, FavoritesSync, PlaylistOps};
    let caps = source.capabilities();
    SourceCapabilities {
        edit_tags: caps.edit_tags,
        delete_from_disk: caps.delete_from_disk,
        scan_folders: caps.scan_folders,
        folders: caps.folders,
        browse_folders: caps.browse_folders,
        external_devices: caps.external_devices,
        browser_playback: caps.browser_playback,
        accounts: caps.accounts,
        stream_quality: caps.stream_quality,
        explicit_flags: caps.explicit_flags,
        watch_history: caps.watch_history,
        complete_play_history: caps.complete_play_history,
        ratings: caps.ratings,
        artist_info: caps.artist_info,
        radio_stations: caps.radio_stations,
        sonic_path: caps.sonic_path,
        album_radio: caps.radio.album,
        artist_radio: caps.radio.artist,
        mix_radio: caps.radio.tracks,
        sync: caps.sync,
        downloads: caps.downloads,
        rip_audio: false,
        uploads: caps.uploads,
        storage_quota: caps.storage_quota,
        discover: caps.discover,
        dont_recommend: caps.dont_recommend,
        rate: caps.library_actions.rate,
        follow: caps.library_actions.follow,
        save: caps.library_actions.save,
        remove_from_history: caps.library_actions.remove_from_history,
        playlist_details: caps.library_actions.playlist_details,
        music_videos: caps.music_videos,
        track_radio: caps.radio.track,
        playlist_radio: caps.radio.playlist,
        favorites_playlist: source
            .favorites_playlist()
            .filter(|_| caps.radio.playlist)
            .map(str::to_string),
        search_radio: caps.radio.track && caps.radio.search,
        playlists: match caps.playlists {
            PlaylistOps::None => PlaylistCapability::None,
            PlaylistOps::AddRemove => PlaylistCapability::AddRemove,
            PlaylistOps::Reorder => PlaylistCapability::Reorder,
        },
        artists: match caps.artist_view {
            ArtistView::Library => ArtistPresentation::Library,
            ArtistView::Remote => ArtistPresentation::Remote,
        },
        albums: match caps.albums {
            AlbumType::Standard => AlbumPresentation::Standard,
            AlbumType::YtMusic => AlbumPresentation::Remote,
        },
        favorites_sync: match caps.favorites_sync {
            FavoritesSync::Instant => FavoritesSyncMode::Instant,
            FavoritesSync::Paginated => FavoritesSyncMode::Paginated,
        },
        pages: source
            .catalog_pages()
            .into_iter()
            .map(|page| api::PageEntry {
                id: page.id,
                label: api::Text::key(page.label),
                icon: api::Icon::Class(page.icon.to_string()),
            })
            .collect(),
        search_filters: source
            .search_filters()
            .into_iter()
            .map(|filter| api::SearchFilter {
                id: filter.id.to_string(),
                label: api::Text::key(filter.label),
            })
            .collect(),
    }
}

pub(crate) fn source_error(error: server::source::SourceError) -> ApiError {
    use server::source::SourceError;
    match error {
        SourceError::Unsupported(what) => ApiError::unsupported(what),
        SourceError::InvalidInput(message) => ApiError::invalid_input(message),
        SourceError::Backend(message) => ApiError::internal(message),
        SourceError::Auth | SourceError::Connectivity => {
            ApiError::new(source_error_code(&error), error.to_string())
        }
        SourceError::Refused(_, ref message) => {
            ApiError::new(source_error_code(&error), message.clone())
        }
    }
}

/// The wire code for a source failure, for paths that carry only a code and
/// a message, such as a failed track load.
pub(crate) fn source_error_code(error: &server::source::SourceError) -> ErrorCode {
    use server::source::{Refusal, SourceError};
    match error {
        SourceError::Unsupported(_) => ErrorCode::Unsupported,
        SourceError::InvalidInput(_) => ErrorCode::InvalidInput,
        SourceError::Backend(_) => ErrorCode::Internal,
        SourceError::Auth | SourceError::Refused(Refusal::SessionExpired, _) => {
            ErrorCode::SourceAuthExpired
        }
        SourceError::Connectivity | SourceError::Refused(Refusal::Network, _) => {
            ErrorCode::SourceUnreachable
        }
        SourceError::Refused(Refusal::Challenged, _) => ErrorCode::SourceChallenged,
        SourceError::Refused(Refusal::ServiceRefused, _) => ErrorCode::SourceRefused,
        SourceError::Refused(Refusal::Unavailable, _) => ErrorCode::ItemUnavailable,
    }
}

impl SourceService {
    pub async fn storage_quota(&self, id: &str) -> Result<api::StorageQuota, ApiError> {
        let (_, source) = self.resolve(id).await?;
        let quota = source.storage_quota().await.map_err(source_error)?;
        Ok(api::StorageQuota {
            used_bytes: quota.used_bytes,
            quota_bytes: quota.quota_bytes,
            remaining_bytes: quota.remaining_bytes,
        })
    }

    pub async fn upload_track(&self, upload: api::TrackUpload) -> Result<(), ApiError> {
        if upload.content.is_empty() || upload.content.len() > api::MAX_MUSIC_UPLOAD_BYTES {
            return Err(ApiError::invalid_input(
                "audio files must be between 1 byte and 500 MiB",
            ));
        }
        // A plugin holds an upload in its sandbox, which can grow to hold the
        // largest; one at a time keeps several from adding up.
        static ONE_AT_A_TIME: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let _turn = ONE_AT_A_TIME
            .acquire()
            .await
            .map_err(|_| ApiError::internal("uploads have stopped"))?;
        let (_, source) = self.resolve(&upload.source_id).await?;
        source
            .upload_track(upload.filename, upload.content)
            .await
            .map_err(source_error)
    }

    pub fn new(
        db: db::Db,
        session: SessionHandle,
        config: Arc<ConfigService>,
        sources: Arc<Sources>,
    ) -> Arc<Self> {
        Self::with_upstream(db, session, config, sources, Arc::new(Network))
    }

    pub(crate) fn with_upstream(
        db: db::Db,
        session: SessionHandle,
        config: Arc<ConfigService>,
        sources: Arc<Sources>,
        upstream: Arc<dyn Upstream>,
    ) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            db,
            session,
            config,
            current: tokio::sync::Mutex::new(HeldSources {
                saved: sources,
                temporary: None,
            }),
            status: Mutex::new(HashMap::new()),
            probes: AtomicU64::new(0),
            upstream,
            recovery: Recovery::default(),
            runtime: tokio::runtime::Handle::current(),
            me: me.clone(),
            network: Mutex::new(NetworkStatus::default()),
            checker: network::Checker::default(),
            rechecking: AtomicBool::new(false),
            removable: tokio::sync::Mutex::new(HashMap::new()),
        })
    }

    pub async fn snapshot(&self) -> Arc<Sources> {
        self.current.lock().await.running()
    }

    /// Change the sources, persist what moved, and pass them on while still locked, so the session sees changes in the order they were saved.
    pub async fn mutate(
        &self,
        mutate: impl FnOnce(&mut Sources) + Send,
    ) -> Result<Arc<Sources>, ApiError> {
        self.change_sources(mutate, false).await
    }

    async fn change_sources(
        &self,
        mutate: impl FnOnce(&mut Sources) + Send,
        select_saved: bool,
    ) -> Result<Arc<Sources>, ApiError> {
        let mut held = self.current.lock().await;
        let mut next = Sources::clone(&held.saved);
        mutate(&mut next);
        if next == *held.saved && !(select_saved && held.temporary.is_some()) {
            return Ok(held.running());
        }
        persist(&self.db, &held.saved, &next)
            .await
            .map_err(db_error)?;
        held.saved = Arc::new(next);
        if select_saved {
            held.temporary = None;
        }
        let next = held.running();
        self.session
            .set_active_source(Some(self.build_active(&next)));
        let adopted = self.session.adopt_sources(next.clone());
        drop(held);
        // A caller told of the change reads it back at once, so the library reads have to have moved first.
        let _ = adopted.await;
        Ok(next)
    }

    fn build_active(&self, sources: &Sources) -> server::source::ActiveSource {
        Arc::from(server::source::active(self.db.clone(), sources))
    }

    /// Rebuild the active media source after the folder sources changed beside it.
    async fn refresh_active(&self) {
        let held = self.current.lock().await;
        self.session
            .set_active_source(Some(self.build_active(&held.running())));
    }

    /// A plugin was installed or removed: rebuild the active source, which
    /// may be one it serves.
    pub async fn plugins_changed(&self) {
        self.refresh_active().await;
    }

    /// The last probe answer for `id`, if it has been probed.
    pub fn status(&self, id: &str) -> Option<SourceState> {
        let status = self.status.lock().ok()?;
        status.get(id).map(|(_, state)| *state)
    }

    /// Store a probe's answer unless a later probe of the same source already wrote; announce it when it moved.
    fn record_status(&self, id: &str, probe: u64, state: SourceState) {
        let Ok(mut status) = self.status.lock() else {
            return;
        };
        let previous = status.get(id).copied();
        if previous.is_some_and(|(at, _)| at > probe) {
            return;
        }
        status.insert(id.to_string(), (probe, state));
        drop(status);
        if previous.map(|(_, was)| was) != Some(state) {
            self.session.publish_source_status(id, state);
        }
    }

    async fn current(&self) -> config::Settings {
        self.config.snapshot().await
    }

    /// A source id reserved for local libraries must not be claimed by a
    /// server, or the two namespaces collide.
    fn validate_server_id(id: &str) -> Result<(), ApiError> {
        if id.is_empty()
            || id == "local"
            || id.starts_with("local:")
            || id.starts_with("removable:")
        {
            return Err(ApiError::invalid_input(
                "that id is reserved for local sources",
            ));
        }
        Ok(())
    }

    /// The sources as they would be with `id` active and the source built from them, to describe one without switching to it.
    async fn resolve(&self, id: &str) -> Result<(Sources, server::source::ActiveSource), ApiError> {
        let mut sources = Sources::clone(&*self.snapshot().await);
        match config::Source::from_column(id) {
            config::Source::LocalLibrary(local_id) => {
                if !self
                    .current()
                    .await
                    .library
                    .local_sources
                    .iter()
                    .any(|saved| saved.id == local_id)
                {
                    return Err(ApiError::not_found("no such local source"));
                }
                sources.set_active_local(config::Source::LocalLibrary(local_id));
            }
            config::Source::Server(server_id) => {
                let temporary = self.removable.lock().await.get(&server_id).cloned();
                let server = match temporary {
                    Some(server) => server,
                    None => self
                        .db
                        .load_server(&server_id)
                        .await
                        .map_err(db_error)?
                        .ok_or_else(|| ApiError::not_found("no such server"))?,
                };
                sources.set_active_server(server);
            }
        }
        let active = self.build_active(&sources);
        Ok((sources, active))
    }

    pub async fn sources(&self) -> Result<Vec<SourceInfo>, ApiError> {
        let config = self.current().await;
        let servers = self.snapshot().await;
        let mut ids: Vec<String> = config
            .library
            .local_sources
            .iter()
            .map(|source| source.id.clone())
            .chain(servers.servers.iter().map(|server| server.id.clone()))
            .collect();
        let mut temporary: Vec<_> = self.removable.lock().await.keys().cloned().collect();
        temporary.sort();
        ids.extend(temporary);
        let mut sources = Vec::with_capacity(ids.len());
        for id in ids {
            match self.source_info(&id).await {
                Ok(info) => sources.push(info),
                Err(_) if id.starts_with("removable:") => {}
                Err(error) => return Err(error),
            }
        }
        Ok(sources)
    }

    pub async fn source_info(&self, id: &str) -> Result<SourceInfo, ApiError> {
        let current = self.current().await;
        let active = self.snapshot().await.active.clone();
        let (resolved, source) = self.resolve(id).await?;
        let key = resolved.active.clone();
        let mut info = SourceInfo {
            id: key.as_str().to_string(),
            active: active.as_str() == key.as_str(),
            capabilities: capabilities(source.as_ref()),
            state: self.status(key.as_str()),
            ..Default::default()
        };
        info.temporary = self.removable.lock().await.contains_key(id);
        if info.temporary {
            info.state = Some(SourceState::Online);
        }
        info.capabilities.rip_audio = source.rip_audio();
        match &key {
            config::Source::LocalLibrary(local_id) => {
                let saved = current
                    .library
                    .local_sources
                    .iter()
                    .find(|saved| saved.id == *local_id)
                    .ok_or_else(|| ApiError::not_found("no such local source"))?;
                info.name = saved.name.clone();
                info.service = crate::services::folders_ref();
                info.authenticated = true;
                info.works_offline = true;
                info.permanent = saved.id == config::DEFAULT_LOCAL_ID;
                let paths: Vec<String> = saved
                    .directories
                    .iter()
                    .map(|path| path.to_string_lossy().into_owned())
                    .collect();
                info.settings = vec![crate::services::folder_source_field(&paths)];
            }
            config::Source::Server(server_id) => {
                let server = resolved
                    .server
                    .as_ref()
                    .ok_or_else(|| ApiError::not_found("no such server"))?;
                let view = crate::services::ServerView::from(server);
                let reads_folders = crate::services::server_reads_folders(
                    server.service,
                    server.plugin_service.as_deref(),
                );
                info.name = server.name.clone();
                info.needs_network =
                    server.service != config::MusicService::AudioCd && !reads_folders;
                info.works_offline = server.service == config::MusicService::AudioCd
                    || reads_folders
                    || network::is_local(&key, Some(&server.url));
                info.service =
                    crate::services::server_ref(server.service, server.plugin_service.as_deref());
                // An anonymous source or an audio CD needs no token to be
                // usable, which is why this is not simply "has a token".
                info.authenticated = server.access_token.is_some()
                    || crate::services::sign_in(&view, false) == api::SignInKind::None;
                info.sign_in = crate::services::sign_in(&view, info.authenticated);

                info.reauth = crate::services::sign_in(&view, false);
                info.detail = crate::services::detail(&view);
                info.anonymous = server.yt_anonymous;
                if !info.temporary {
                    info.settings = crate::services::settings(&view, &current);
                }
                let signed_in = server
                    .access_token
                    .as_deref()
                    .is_some_and(|t| !t.is_empty());
                if info.active
                    && signed_in
                    && !server.yt_anonymous
                    && source.capabilities().account_avatar
                {
                    info.avatar = Some(crate::artwork::account_ref(
                        &info.id,
                        server.user_id.as_deref().unwrap_or_default(),
                    ));
                }
                if info.capabilities.browse_folders || reads_folders {
                    info.settings.push(crate::services::directories_field(
                        &resolved.folders_for(server_id),
                    ));
                }
            }
        }
        Ok(info)
    }

    /// Whether a browser sign-in can run here at all. A sandboxed daemon with
    /// no host access cannot spawn one, and a client should say so before
    /// offering a source whose only sign-in is a browser one.
    pub async fn can_open_browser(&self) -> bool {
        #[cfg(target_os = "android")]
        {
            true
        }
        #[cfg(not(target_os = "android"))]
        {
            server::cookies::has_host_spawn().await
        }
    }

    /// Everything a client holds is about to be wrong, so say so once rather
    /// than leaving it to notice per table.
    fn finish_source_change(&self) {
        self.session.clear_error();
        for table in [
            Table::Servers,
            Table::Tracks,
            Table::Albums,
            Table::Playlists,
            Table::Folders,
            Table::Favorites,
            Table::Recents,
        ] {
            self.session.invalidate(table);
        }
    }

    /// A switch someone asked for; while the internet is down, only to a source that works without it.
    pub async fn switch_source(&self, id: &str) -> Result<SourceInfo, ApiError> {
        if self.network_status().internet_down {
            let (target, _) = self.resolve(id).await?;
            if network::needs_internet(&target)
                && self.check_network_spaced(network::NUDGE_SPACING).await == Verdict::Down
            {
                return Err(ApiError::new(
                    ErrorCode::SourceUnreachable,
                    "the internet is down, and only sources on this machine or its network work without it",
                )
                .because(ErrorReason::NetworkDown));
            }
        }
        let info = self.switch_to(id).await?;
        self.forget_left_source(None);
        Ok(info)
    }

    async fn switch_to(&self, id: &str) -> Result<SourceInfo, ApiError> {
        {
            // Serialize acceptance with removal so an ejected disc cannot become active.
            let removable = self.removable.lock().await;
            if let Some(server) = removable.get(id) {
                self.set_temporary_source(server.clone()).await;
                drop(removable);
                self.finish_source_change();
                return self.source_info(id).await;
            }
        }
        let previous = self.snapshot().await.active.clone();
        let (target, _) = self.resolve(id).await?;
        let source = target.active.clone();
        let changed = previous != source;
        let server = target.server.clone();
        self.change_sources(
            move |sources| match source {
                config::Source::LocalLibrary(_) => sources.set_active_local(source),
                config::Source::Server(_) => {
                    if let Some(server) = server {
                        sources.set_active_server(server);
                    }
                }
            },
            true,
        )
        .await?;
        if changed {
            self.finish_source_change();
        }
        self.source_info(id).await
    }
}
