//! Source construction, credentials, switching, and browser sign-in.
//! Clients receive `SourceInfo` with authentication status, never credentials.

mod removable;

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

mod connectivity;
mod lifecycle;
mod recovery;
mod servers;
mod uploads;

use api::{
    ApiError, ApiEvent, BrowserSession, CredentialProvision, ErrorCode, ErrorReason, NetworkStatus,
    OfflineMode, SourceCapabilities, SourceDraft, SourceFolderEntry, SourceInfo,
    SourceLoginRequest, SourceState, Table,
};
use server::source::{AuthOutcome, MediaSource};
use server::sources::Sources;

use crate::config_service::ConfigService;
use crate::error::db_error;
pub(crate) use crate::error::{source_error, source_error_code};
use crate::network::{self, Verdict};
use crate::recovery::{Recovery, once_more};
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
    /// Serializes Soloist key/profile writes with source deletion.
    soloist_keys: tokio::sync::Mutex<()>,
    /// Held by every write of a source's credentials, so a refresh that read
    /// them before a sign-out or sign-in cannot write them back after it.
    credentials: tokio::sync::Mutex<()>,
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
            let account = ytmusic_account(server);
            resume_from_profiles(browser, id, server.yt_profile.as_deref(), |cookies| {
                server::ytmusic::same_account(&account, cookies)
            })
            .await
        }
    }
}

pub(crate) type SessionRepair = std::sync::OnceLock<std::sync::Weak<SourceService>>;

pub(crate) async fn recovering_through<T, A>(
    recovery: &SessionRepair,
    mut attempt: impl FnMut() -> A,
) -> Result<T, ApiError>
where
    A: Future<Output = Result<T, ApiError>>,
{
    match recovery.get().and_then(std::sync::Weak::upgrade) {
        Some(sources) => sources.recovering(attempt).await,
        None => attempt().await,
    }
}

fn auth_expired<T>(result: &Result<T, ApiError>) -> bool {
    matches!(result, Err(error) if error.code == ErrorCode::SourceAuthExpired)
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
                landing: page.landing,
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

/// A plugin holds an upload in its sandbox, which can grow to hold the
/// largest; one at a time keeps several from adding up.
async fn upload_turn() -> Result<tokio::sync::SemaphorePermit<'static>, ApiError> {
    static ONE_AT_A_TIME: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    ONE_AT_A_TIME
        .acquire()
        .await
        .map_err(|_| ApiError::internal("uploads have stopped"))
}

impl SourceService {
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
            soloist_keys: tokio::sync::Mutex::new(()),
            credentials: tokio::sync::Mutex::new(()),
        })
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
                    if let Some(field) = info
                        .settings
                        .iter_mut()
                        .find(|f| f.key == crate::services::SOLOIST_KEY)
                        && self
                            .soloist_key(id)
                            .await
                            .map_err(|error| {
                                tracing::warn!(%error, source = id, "could not check saved Soloist key");
                            })
                            .ok()
                            .flatten()
                            .is_some()
                    {
                        field.placeholder = Some(api::schema::Text::key("secret_saved"));
                    }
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
}

/// Whether a replay on `now` lands where the first attempt on `served` did:
/// the same source and brand account, signed in to the same Google account.
/// The session may have been renewed in between, by the repair or by upkeep.
fn replays_on(served: &Sources, now: &Sources) -> bool {
    let (Some(before), Some(after)) = (served.server.as_ref(), now.server.as_ref()) else {
        return false;
    };
    if served.active != now.active
        || before.id != after.id
        || before.service != after.service
        || before.account != after.account
        || before.yt_anonymous != after.yt_anonymous
    {
        return false;
    }
    match (before.service, after.access_token.as_deref()) {
        (config::MusicService::YtMusic, Some(token)) => {
            server::ytmusic::same_account(&ytmusic_account(before), token)
        }
        (config::MusicService::YtMusic, None) => false,
        _ => before.access_token == after.access_token,
    }
}

fn ytmusic_rotation(sources: &server::sources::Sources) -> Option<(String, String)> {
    let cookies = sources.server.as_ref()?.ytmusic_cookies()?.to_string();
    let id = sources.active.server_id()?.to_string();
    Some((cookies, id))
}

/// Accept cookies YouTube does not call signed out, else try one keepalive
/// rotation before giving up on them.
async fn try_resume_ytmusic(seed: Option<String>) -> Option<String> {
    use server::ytmusic::SessionCheck;
    let cookies = seed?;
    match server::provider::check_ytmusic_session(&cookies).await {
        SessionCheck::Valid => return Some(cookies),
        SessionCheck::Unknown(error) => {
            tracing::warn!(%error, "YouTube Music gave no verdict on the stored session; keeping it");
            return Some(cookies);
        }
        SessionCheck::SignedOut => {}
    }
    let rotated = server::ytmusic::verify_session_keepalive::tick(&cookies)
        .await
        .ok()??;
    server::provider::check_ytmusic_session(&rotated)
        .await
        .is_usable()
        .then_some(rotated)
}

/// Resume from stored cookies, then from the isolated browser profile, and
/// only then force a full sign-in -- which must validate before it is
/// trusted. Skipping the resume steps would demand a password and 2FA on
/// every transient network error. The flag is true when a new sign-in ran.
#[cfg(not(target_os = "android"))]
async fn ensure_ytmusic_signed_in(
    stored: Option<String>,
    browser: config::Browser,
    server_id: &str,
    imported: Option<&str>,
) -> Result<(String, bool), String> {
    if let Some(cookies) = try_resume_ytmusic(stored).await {
        return Ok((cookies, false));
    }
    if let Some(cookies) = resume_from_profiles(browser, server_id, imported, |_| true).await {
        return Ok((cookies, false));
    }
    let cookies = server::ytmusic::isolated_profile::launch_signin_and_extract(
        browser,
        server_id,
        SIGNIN_TIMEOUT,
    )
    .await?;
    match server::provider::check_ytmusic_session(&cookies).await {
        server::ytmusic::SessionCheck::SignedOut => {
            return Err(
                "sign-in finished but YouTube Music still answers as signed out".to_string(),
            );
        }
        server::ytmusic::SessionCheck::Unknown(error) => {
            tracing::warn!(%error, "YouTube Music gave no verdict on the new session; keeping it");
        }
        server::ytmusic::SessionCheck::Valid => {}
    }
    Ok((cookies, true))
}

/// The isolated sign-in profile first, else the imported browser profile.
/// Cookies `accept` turns down are never sent, so a profile signed in to
/// another account is not even asked whether its session works.
#[cfg(not(target_os = "android"))]
async fn resume_from_profiles(
    browser: config::Browser,
    server_id: &str,
    imported: Option<&str>,
    accept: impl Fn(&str) -> bool,
) -> Option<String> {
    let isolated = server::ytmusic::isolated_profile::profile_dir(server_id);
    if isolated.is_dir() {
        let from_profile = server::ytmusic::cookies::extract_from(browser, &isolated)
            .await
            .ok()
            .filter(|cookies| accept(cookies));
        if let Some(cookies) = try_resume_ytmusic(from_profile).await {
            return Some(cookies);
        }
    }
    let scratch = server::cookies::scratch_dir();
    let (_, cookies) = server::ytmusic::browser_sessions::import(imported?, &scratch)
        .await
        .ok()?;
    try_resume_ytmusic(Some(cookies).filter(|cookies| accept(cookies))).await
}

/// The account a YouTube Music source is signed in to, as
/// [`server::ytmusic::account_ids`] gives it: the ids its stored cookies name,
/// else a stored id of the same shape. A source saved with a pasted secret
/// stores the placeholder `me`, which names no account.
fn ytmusic_account(server: &config::MusicServer) -> Vec<String> {
    let from_cookies = server
        .access_token
        .as_deref()
        .map(server::ytmusic::account_ids)
        .unwrap_or_default();
    if !from_cookies.is_empty() {
        return from_cookies;
    }
    server
        .user_id
        .clone()
        .filter(|id| server::ytmusic::is_derived_user_id(id))
        .into_iter()
        .collect()
}

/// Opens the page a plugin's sign-in sends the person to.
#[cfg(not(target_os = "android"))]
pub(crate) fn plugin_browser() -> plugin_host::Opener {
    std::sync::Arc::new(|url: &str| webbrowser::open(url).map_err(|error| error.to_string()))
}

#[cfg(test)]
mod tests;
