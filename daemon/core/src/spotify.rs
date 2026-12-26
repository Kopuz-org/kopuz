//! Spotify as a playback sink.
//!
//! Spotify does not hand out decodable audio, so it plays itself: either in a
//! browser tab running the Web Playback SDK, via Soloist, or on a Connect
//! device the account already owns. All are driven from here, because they
//! need the account's token and local playback may spawn a helper or browser.
//!
//! It is a sink, not a player. It holds one track, and kopuz's queue decides
//! what follows: an end-of-track report advances the session, which loads the
//! next track into whichever of the engine and this can play it.
//!
//! Android has no browser that runs the SDK, so there the phone's own Spotify
//! app is the Connect device and the browser host is never built.
#![cfg_attr(target_os = "android", allow(dead_code))]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use api::{ApiError, ExternalDevice};
use reader::Track;
use server::spotify::host::{HostEvent, SpotifyHost};
use server::spotify::soloist::{Launcher, Soloist, Updates};

use crate::external::{ExternalPlayer, ExternalReport};
use crate::session::SessionHandle;
use crate::sources::SourceService;

/// How often a selected Connect device is asked what it is doing. It is a
/// remote poll, so it is slow enough not to be rude and fast enough that a
/// scrub on the phone shows up here.
const CONNECT_POLL: Duration = Duration::from_millis(1500);

/// A refused token is refreshed at most this often, so a burst of auth errors
/// does not become a burst of token requests.
const REFRESH_BACKOFF: Duration = Duration::from_secs(60);

/// The SDK keeps reporting the outgoing track for a beat after a skip; a
/// report older than this is no longer held back.
const COMMAND_GRACE: Duration = Duration::from_secs(3);

pub struct SpotifySink {
    me: std::sync::OnceLock<std::sync::Weak<SpotifySink>>,
    session: SessionHandle,
    sources: Arc<SourceService>,
    launcher: tokio::sync::Mutex<Launcher>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    local: Option<Soloist>,
    local_identity: Option<(String, Option<String>)>,
    generation: u64,
    /// Generation for the Connect polling loop, kept separate from `generation`
    /// so returning to local playback does not invalidate a retained `pump_local`.
    poll_gen: u64,
    /// Generation for in-flight `select_device` calls so stale transfers cannot
    /// overwrite a newer device pick.
    select_gen: u64,
    /// Incremented only on explicit Stop / remote takeover, never on route
    /// retirement inside `local()` (key rotation or Browser-only override).
    cancel: u64,
    volume: Option<f32>,
    pairing: Option<u64>,
    last_track: Option<(Track, Option<String>)>,
    host: Option<SpotifyHost>,
    starting: bool,
    /// The tab has had its play gesture; before that the SDK refuses to start.
    activated: bool,
    /// The SDK's own Connect device, once it registers.
    device: Option<String>,
    /// A Connect device the user picked instead of this app's.
    selected: Option<String>,
    /// Whether the user has picked at all, which suppresses adoption.
    chosen: bool,
    /// A track asked for before the tab could take it.
    pending_uri: Option<String>,
    /// What was last asked for, so a stale report can be ignored.
    commanded: Option<(String, Instant)>,
    /// What the sink believes is playing, to make a repeated load a no-op.
    playing_key: Option<String>,
    last_refresh: Option<Instant>,
    poll: Option<tokio::task::JoinHandle<()>>,
}

/// The Web API access token `sources` hold for an active Spotify source.
fn access_of(sources: &server::sources::Sources) -> Option<String> {
    let server = sources.server.as_ref()?;
    if server.service != config::MusicService::Spotify {
        return None;
    }
    let packed = server.access_token.clone()?;
    let access = server::spotify::auth::unpack_token(&packed).0;
    (!access.is_empty()).then_some(access)
}

impl SpotifySink {
    pub fn new(session: SessionHandle, sources: Arc<SourceService>) -> Arc<Self> {
        let sink = Arc::new(Self {
            me: std::sync::OnceLock::new(),
            session,
            sources,
            launcher: Default::default(),
            state: Mutex::new(State::default()),
        });
        let _ = sink.me.set(Arc::downgrade(&sink));
        sink
    }

    /// Stop what plays here for good, as the daemon exits.
    pub async fn close(&self) {
        let (poll, host, local) = self.with_state(|state| {
            state.generation += 1;
            state.poll_gen += 1;
            state.select_gen += 1;
            state.cancel += 1;
            state.selected = None;
            state.playing_key = None;
            state.pending_uri = None;
            state.commanded = None;
            state.local_identity = None;
            (state.poll.take(), state.host.take(), state.local.take())
        });
        if let Some(task) = poll {
            task.abort();
        }
        if let Some(host) = host {
            host.disconnect();
        }
        if let Some(local) = local {
            let _ = local.pause().await;
        }
        // A Soloist still starting holds the launcher; quitting does not wait for it.
        if let Ok(mut launcher) =
            tokio::time::timeout(Duration::from_secs(2), self.launcher.lock()).await
        {
            launcher.stop().await;
        }
    }

    /// The shared handle to this sink, for the paths that spawn work outliving
    /// the call: the trait's methods only take `&self`.
    fn arc(&self) -> Option<Arc<Self>> {
        self.me.get()?.upgrade()
    }

    fn with_state<T>(&self, edit: impl FnOnce(&mut State) -> T) -> T {
        match self.state.lock() {
            Ok(mut state) => edit(&mut state),
            Err(poisoned) => edit(&mut poisoned.into_inner()),
        }
    }

    fn detach(&self) {
        if let Some(sink) = self.arc() {
            self.session.detach_external_if(sink);
        }
    }

    /// The account's access token, when Spotify is the active server.
    fn access(&self) -> Option<String> {
        access_of(&self.session.sources())
    }

    fn require_access(&self) -> Result<String, ApiError> {
        self.access().ok_or_else(|| {
            ApiError::new(
                api::ErrorCode::SourceAuthExpired,
                "Spotify is not signed in",
            )
        })
    }

    /// The Connect devices that are this app: its browser player and its Soloist.
    async fn own_devices(&self) -> Vec<String> {
        let browser = self.with_state(|state| state.device.clone());
        let soloist = match self.session.sources().active.server_id() {
            Some(source) => server::spotify::soloist::device_id(source).await,
            None => None,
        };
        browser.into_iter().chain(soloist).collect()
    }

    /// The devices the account can play on, for a picker.
    pub async fn devices(&self) -> Result<Vec<ExternalDevice>, ApiError> {
        let access = self.require_access()?;
        let own = self.own_devices().await;
        let selected = self.with_state(|state| state.selected.clone());
        let devices = server::spotify::api::devices(&access)
            .await
            .map_err(crate::sources::source_error)?;
        Ok(devices
            .into_iter()
            .filter(|device| !own.contains(&device.id))
            .map(|device| ExternalDevice {
                active: selected.as_deref() == Some(device.id.as_str()) || device.is_active,
                id: device.id,
                name: device.name,
                icon: device_icon(&device.kind),
                kind: device.kind,
                output: None,
                picker: None,
            })
            .collect())
    }

    /// Route playback to a Connect device, or back to this app's own.
    pub async fn select_device(
        self: &Arc<Self>,
        device_id: Option<String>,
    ) -> Result<(), ApiError> {
        let (my_select, my_cancel) = self.with_state(|state| {
            state.select_gen += 1;
            (state.select_gen, state.cancel)
        });
        let pick = self.session.current_device_pick();
        if let Some(target) = device_id.as_ref() {
            let access = self.require_access()?;
            let playing = self.session.state().phase == api::Phase::Playing;
            server::spotify::api::transfer_playback(&access, target, playing)
                .await
                .map_err(crate::sources::source_error)?;
            let prev_local = self.with_state(|state| {
                if state.select_gen != my_select || self.session.current_device_pick() != pick {
                    return None;
                }
                state.generation += 1;
                state.poll_gen += 1;
                state.cancel += 1;
                state.local_identity = None;
                state.pending_uri = None;
                state.chosen = true;
                state.selected = device_id;
                Some(state.local.take())
            });
            let Some(prev_local) = prev_local else {
                return Ok(());
            };
            if let Some(local) = prev_local {
                let _ = local.pause().await;
            }
            self.session.attach_external_for_pick(self.clone(), pick);
            self.restart_poll(true);
        } else {
            #[cfg(not(target_os = "android"))]
            {
                let local = {
                    let mut launcher = self.launcher.lock().await;
                    self.local(&mut launcher, Some(my_cancel), Some(my_select))
                        .await?
                };
                if self.with_state(|state| state.select_gen != my_select) {
                    return Ok(());
                }
                if let Some(local) = local {
                    local.activate().await.map_err(ApiError::internal)?;
                } else if let Some(target) = self.with_state(|state| state.device.clone()) {
                    let playing = self.session.state().phase == api::Phase::Playing;
                    server::spotify::api::transfer_playback(
                        &self.require_access()?,
                        &target,
                        playing,
                    )
                    .await
                    .map_err(crate::sources::source_error)?;
                }
            }
            let current = self.with_state(|state| {
                if state.select_gen != my_select {
                    return false;
                }
                // Bump only `poll_gen` so a retained `state.local` keeps its
                // active `pump_local` task and Soloist command receiver alive.
                state.poll_gen += 1;
                state.chosen = true;
                state.selected = None;
                true
            });
            if current {
                self.restart_poll(false);
            }
        }
        Ok(())
    }

    /// Adopt a device that is already playing on its own, which is how a
    /// session started from the phone becomes the one this app shows. The
    /// setting that turns this off is read here rather than at the poll, so
    /// changing it takes effect on the next device seen.
    fn adopt(self: &Arc<Self>, device_id: String) {
        let wanted = self
            .session
            .settings_watch()
            .borrow()
            .spotify
            .spotify_prefer_active_device;
        let adopt = self.with_state(|state| {
            let prefer = wanted && !state.chosen && state.selected.is_none();
            if prefer {
                state.selected = Some(device_id.clone());
            }
            prefer
        });
        if adopt {
            self.session.attach_external(self.clone());
            self.restart_poll(true);
        }
    }

    /// Start, or stop, the loop that follows a Connect device.
    fn restart_poll(self: &Arc<Self>, run: bool) {
        let (previous, poll_gen) = self.with_state(|state| {
            state.poll_gen += 1;
            (state.poll.take(), state.poll_gen)
        });
        if let Some(task) = previous {
            task.abort();
        }
        if !run {
            return;
        }
        let sink = self.clone();
        let handle = tokio::spawn(async move { sink.poll_connect(poll_gen).await });
        self.with_state(|state| state.poll = Some(handle));
    }

    /// Follow the selected Connect device: its position, its play state, and
    /// the track it moved on to.
    async fn poll_connect(self: Arc<Self>, poll_gen: u64) {
        let mut was_playing = false;
        let mut last_position = 0u64;
        let mut last_duration = 0u64;
        loop {
            tokio::time::sleep(CONNECT_POLL).await;
            if self.with_state(|state| state.selected.is_none() || state.poll_gen != poll_gen) {
                return;
            }
            let Some(access) = self.access() else {
                let detached = self.with_state(|state| {
                    if state.poll_gen == poll_gen {
                        state.selected = None;
                        state.playing_key = None;
                        true
                    } else {
                        false
                    }
                });
                if detached {
                    self.detach();
                }
                return;
            };
            let ended_before =
                was_playing && last_duration > 0 && last_position + 5000 >= last_duration;
            let state = match server::spotify::api::player_state(&access).await {
                Ok(Some(state)) => state,
                Ok(None) => continue,
                Err(error) => {
                    tracing::debug!(%error, "spotify player state poll failed");
                    continue;
                }
            };
            if self.with_state(|state| state.selected.is_none() || state.poll_gen != poll_gen) {
                return;
            }
            let at_end = state.progress_ms == 0
                || (state.duration_ms > 0 && state.progress_ms + 1500 >= state.duration_ms);
            let completed = !state.is_playing && ended_before && at_end;
            self.report(ExternalReport {
                track: state.track.clone(),
                position_ms: state.progress_ms,
                playing: state.is_playing,
                completed,
                device: state.device_id.clone(),
                cover_url: state.track.as_ref().and_then(|track| track.cover.clone()),
                route: None,
            });
            if completed {
                was_playing = false;
                last_position = 0;
                continue;
            }
            was_playing = state.is_playing;
            last_position = state.progress_ms;
            last_duration = state.duration_ms;
        }
    }

    async fn local(
        &self,
        launcher: &mut Launcher,
        cancel: Option<u64>,
        expected_select: Option<u64>,
    ) -> Result<Option<Soloist>, ApiError> {
        if self.with_state(|state| {
            cancel.is_some_and(|expected| state.cancel != expected)
                || expected_select.is_some_and(|expected| state.select_gen != expected)
        }) {
            return Ok(None);
        }
        if !cfg!(target_os = "android")
            && self
                .session
                .settings_watch()
                .borrow()
                .spotify
                .spotify_browser
                .is_some()
        {
            if let Some(local) = self.with_state(|state| {
                state.generation += 1;
                state.local_identity = None;
                state.local.take()
            }) {
                let _ = local.pause().await;
            }
            return Ok(None);
        }
        let sink = self
            .arc()
            .ok_or_else(|| ApiError::internal("Spotify player unavailable"))?;
        let sources = self.session.sources();
        let id = sources
            .active
            .server_id()
            .ok_or_else(|| ApiError::invalid_input("Select a Spotify source first"))?;
        let key = self.sources.soloist_key(id).await?;
        let identity = (id.to_string(), key.clone());
        let cached = self.with_state(|state| {
            if state.local_identity.as_ref() == Some(&identity) {
                return Ok(state.local.clone());
            }
            if state.local.is_some() {
                state.generation += 1;
                state.local_identity = None;
                return Err(state.local.take());
            }
            Ok(None)
        });
        match cached {
            Ok(Some(local)) => return Ok(Some(local)),
            Ok(None) => {}
            Err(Some(stale)) => {
                let _ = stale.pause().await;
            }
            Err(None) => {}
        }
        let has_key = key.as_deref().map(str::trim).is_some_and(|s| !s.is_empty())
            || std::env::var("SOLOIST_API_KEY")
                .ok()
                .as_deref()
                .map(str::trim)
                .is_some_and(|s| !s.is_empty());
        let connected = match launcher.connect(id, key).await {
            Ok(connected) => connected,
            Err(error) if !has_key => {
                tracing::debug!(
                    error,
                    "opportunistic Soloist probe failed; using browser fallback"
                );
                None
            }
            Err(error) => return Err(ApiError::internal(error)),
        };
        let Some((local, updates)) = connected else {
            return Ok(None);
        };
        let published = self.with_state(|state| {
            if cancel.is_some_and(|expected| state.cancel != expected)
                || expected_select.is_some_and(|expected| state.select_gen != expected)
            {
                return None;
            }
            state.generation += 1;
            state.pending_uri = None;
            state.commanded = None;
            state.playing_key = None;
            if let Some(host) = &state.host {
                host.pause();
            }
            state.local = Some(local.clone());
            state.local_identity = Some(identity);
            Some(state.generation)
        });
        let Some(generation) = published else {
            let _ = local.pause().await;
            return Ok(None);
        };
        tokio::spawn(sink.pump_local(updates, generation));
        Ok(Some(local))
    }

    async fn pump_local(self: Arc<Self>, mut updates: Updates, generation: u64) {
        if !updates.paired {
            self.with_state(|state| {
                if state.generation == generation {
                    state.pairing = Some(generation);
                    self.pairing_notice("spotify_pairing");
                }
            });
            let result = updates.wait_for_pairing().await;
            let current = self.with_state(|state| {
                if state.pairing == Some(generation) {
                    state.pairing = None;
                    self.pairing_notice("spotify_pairing_done");
                }
                state.generation == generation
            });
            if !current {
                return;
            }
            match result {
                Ok(true) => {}
                Ok(false) => return,
                Err(error) => {
                    self.fail_local(generation, error);
                    return;
                }
            }
        }
        loop {
            let result = updates.next().await;
            if !self.with_state(|state| state.generation == generation) {
                // Keep draining while Updates::next yields items so any Pause
                // command queued by Stop is delivered to Soloist before exit.
                if matches!(result, Ok(Some(_))) {
                    continue;
                }
                return;
            }
            match result {
                Ok(Some(update)) if self.with_state(|state| state.selected.is_none()) => {
                    self.session.report_external(ExternalReport {
                        position_ms: update.position_ms,
                        playing: update.playing,
                        completed: update.completed,
                        device: None,
                        cover_url: update.track.cover.clone(),
                        track: Some(update.track),
                        route: Some(generation),
                    });
                }
                Ok(Some(_)) => {}
                Ok(None) => return,
                Err(error) => {
                    self.fail_local(generation, error);
                    // Left running, it would play on with nothing here able to stop it.
                    let mut launcher = self.launcher.lock().await;
                    if self.with_state(|state| state.local.is_none()) {
                        launcher.stop().await;
                    }
                    return;
                }
            }
        }
    }

    fn fail_local(&self, generation: u64, error: &str) {
        tracing::warn!(error, "Soloist playback ended");
        self.with_state(|state| {
            if state.generation == generation {
                state.local = None;
                state.local_identity = None;
                self.notice(error.to_owned());
                self.detach();
            }
        });
    }

    fn pairing_notice(&self, code: &str) {
        self.session.emit_event(api::ApiEvent::Notice {
            level: api::NoticeLevel::Info,
            code: code.into(),
            message: None,
        });
    }

    /// Verify that the selected Connect device is still the account's active
    /// device before issuing unscoped Web API transport commands (pause, seek,
    /// volume) so playback on another device is never interrupted.
    async fn selected_device_is_active(
        &self,
        access: &str,
        device: &str,
    ) -> Result<bool, ApiError> {
        let state = server::spotify::api::player_state(access)
            .await
            .map_err(ApiError::internal)?;
        Ok(state
            .and_then(|ps| ps.device_id)
            .is_some_and(|active| active == device))
    }

    fn report(&self, report: ExternalReport) {
        if let Some(track) = report.track.as_ref() {
            // A finished track is no longer playing, so asking for it again starts it.
            let key = (!report.completed).then(|| track.id.key().into_owned());
            self.with_state(|state| state.playing_key = key);
        }
        self.session.report_external(report);
    }

    /// Start the browser tab that hosts the SDK, once.
    fn ensure_host(self: &Arc<Self>) {
        let start = self.with_state(|state| {
            let idle = state.host.is_none() && !state.starting;
            if idle {
                state.starting = true;
            }
            idle
        });
        if !start {
            return;
        }
        let Some(access) = self.access() else {
            self.with_state(|state| state.starting = false);
            return;
        };
        let browser = self
            .session
            .settings_watch()
            .borrow()
            .spotify
            .spotify_browser
            .clone()
            .filter(|id| id != "browser");
        let sink = self.clone();
        tokio::spawn(async move {
            match SpotifyHost::start(access, browser).await {
                Ok(host) => {
                    sink.with_state(|state| {
                        state.host = Some(host.clone());
                        state.starting = false;
                    });
                    sink.clone().pump(host).await;
                }
                Err(error) => {
                    tracing::warn!(%error, "spotify playback host would not start");
                    sink.with_state(|state| state.starting = false);
                    sink.notice(error);
                    sink.session.detach_external();
                }
            }
        });
    }

    /// The tab's event stream: what the SDK is doing, and what the person did
    /// to the tab's own media controls.
    async fn pump(self: Arc<Self>, host: SpotifyHost) {
        use tokio::sync::broadcast::error::RecvError;
        let mut events = host.subscribe();
        loop {
            let event = match events.recv().await {
                Ok(event) => event,
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            };
            match event {
                HostEvent::Ready { device_id } => {
                    self.with_state(|state| state.device = Some(device_id.clone()));
                    self.start_pending().await;
                }
                HostEvent::NotReady => self.with_state(|state| state.device = None),
                HostEvent::Activated => {
                    self.with_state(|state| state.activated = true);
                    self.start_pending().await;
                }
                HostEvent::BrowserDisconnected => {
                    tracing::info!("spotify playback tab closed");
                    self.with_state(|state| {
                        state.host = None;
                        state.device = None;
                        state.activated = false;
                        state.pending_uri = None;
                        state.commanded = None;
                        state.playing_key = None;
                    });
                    if self.with_state(|state| state.local.is_none() && state.selected.is_none()) {
                        self.session.detach_external();
                    }
                    break;
                }
                _ if self.with_state(|state| state.local.is_some() || state.selected.is_some()) => {
                    continue;
                }
                HostEvent::Media {
                    action,
                    position_ms,
                } => self.media_key(&action, position_ms).await,
                HostEvent::State {
                    paused,
                    position_ms,
                    duration_ms,
                    track_id,
                    track,
                    ended,
                    ..
                } => {
                    if self.stale(track_id.as_deref()) {
                        continue;
                    }
                    let _ = duration_ms;
                    self.report(ExternalReport {
                        track: track.map(|track| *track),
                        position_ms,
                        playing: !paused,
                        completed: ended,
                        device: self.with_state(|state| state.device.clone()),
                        cover_url: None,
                        route: None,
                    });
                }
                HostEvent::Error { kind, message } => self.host_error(&kind, message).await,
            }
        }
    }

    /// A media key pressed on the tab: the queue is kopuz's, so it is answered
    /// as an ordinary player command rather than by the SDK.
    async fn media_key(&self, action: &str, position_ms: Option<u64>) {
        let command = match action {
            "play" => api::PlayerCommand::Play,
            "pause" => api::PlayerCommand::Pause,
            "next" => api::PlayerCommand::Next,
            "prev" => api::PlayerCommand::Previous,
            "seek" => match position_ms {
                Some(position_ms) => api::PlayerCommand::Seek {
                    position_ms,
                    expected_token: None,
                },
                None => return,
            },
            _ => return,
        };
        if let Err(error) = self.session.player_command(command).await {
            tracing::warn!(%error, action, "a media key from the Spotify tab failed");
        }
    }

    /// Whether a report is about the track we just skipped away from.
    fn stale(&self, reported: Option<&str>) -> bool {
        self.with_state(|state| {
            let Some((commanded, at)) = state.commanded.clone() else {
                return false;
            };
            if at.elapsed() > COMMAND_GRACE || reported == Some(commanded.as_str()) {
                state.commanded = None;
                return false;
            }
            true
        })
    }

    /// Play whatever was asked for before the tab was ready.
    async fn start_pending(&self) {
        let ready = self.with_state(|state| {
            if !state.activated || state.local.is_some() || state.selected.is_some() {
                return None;
            }
            let device = state.device.clone()?;
            let uri = state.pending_uri.take()?;
            Some((device, uri, state.cancel))
        });
        let Some((device, uri, cancel)) = ready else {
            return;
        };
        let _ = self.start_uri(device, uri, cancel).await;
    }

    /// Android has no Web Playback SDK, so the official Spotify app on the phone
    /// plays as a Connect device that this follows like any other.
    #[cfg(target_os = "android")]
    async fn play_on_phone(&self, uri: String, cancel: u64) -> Result<(), ApiError> {
        let Some(sink) = self.arc() else {
            return Err(ApiError::internal("Spotify player unavailable"));
        };
        let Some(access) = self.access() else {
            self.notice("Spotify session expired, sign in again from settings.".to_string());
            return Err(ApiError::new(
                api::ErrorCode::SourceAuthExpired,
                "Spotify is not signed in",
            ));
        };
        let Some(device) = self.phone_device(&access, &uri).await else {
            if self.with_state(|state| state.cancel == cancel) {
                sink.session.detach_external();
            }
            return Err(ApiError::new(
                api::ErrorCode::SourceUnreachable,
                "Spotify app did not register as a Connect device",
            ));
        };
        let still_owned = self.with_state(|state| {
            if state.cancel != cancel {
                return false;
            }
            state.generation += 1;
            state.selected = Some(device.clone());
            true
        });
        if !still_owned {
            return Ok(());
        }
        sink.restart_poll(true);
        self.start_uri(device, uri, cancel).await
    }

    /// The phone's Spotify app as a Connect device, woken in the background
    /// first and opened on the track only if that registers nothing.
    #[cfg(target_os = "android")]
    async fn phone_device(&self, access: &str, uri: &str) -> Option<String> {
        if let Some(device) = phone_of(access).await {
            return Some(device);
        }
        if !player::systemint::spotify_installed() {
            self.notice(
                "Spotify plays through the Spotify app on Android. Install it, sign in, and play the track again."
                    .to_string(),
            );
            return None;
        }
        if player::systemint::spotify_wake_quietly()
            && let Some(device) = await_phone(access, PHONE_QUIET_WAIT).await
        {
            return Some(device);
        }
        tracing::info!("spotify did not register in the background; opening it");
        player::systemint::spotify_open(uri);
        let device = await_phone(access, PHONE_OPEN_WAIT).await;
        if device.is_none() {
            self.notice(
                "The Spotify app did not show up as a device. Open it, sign in with the same account, and play the track again."
                    .to_string(),
            );
        }
        device
    }

    async fn start_uri(&self, device: String, uri: String, cancel: u64) -> Result<(), ApiError> {
        let access = self.require_access()?;
        let uris = [uri];
        let result = server::spotify::api::start_playback(&access, &device, &uris).await;
        let err = match result {
            Ok(()) => return Ok(()),
            Err(err) => err,
        };
        if err.contains("401") && self.refresh_due() && self.refresh().await.is_ok() {
            if self.with_state(|state| state.cancel != cancel) {
                return Ok(());
            }
            let refreshed = self.require_access()?;
            match server::spotify::api::start_playback(&refreshed, &device, &uris).await {
                Ok(()) => return Ok(()),
                Err(retry_err) => {
                    tracing::warn!(error = %retry_err, "spotify would not start the track");
                    self.notice(retry_err.clone());
                    return Err(ApiError::new(api::ErrorCode::SourceUnreachable, retry_err));
                }
            }
        }
        tracing::warn!(error = %err, "spotify would not start the track");
        self.notice(err.clone());
        Err(ApiError::new(api::ErrorCode::SourceUnreachable, err))
    }

    /// An error from the SDK. An expired token is refreshed once and the play
    /// retried by the next load; everything else is said out loud.
    async fn host_error(&self, kind: &str, message: String) {
        if kind == "auth" && self.refresh_due() {
            match self.refresh().await {
                Ok(()) => return,
                Err(error) => tracing::warn!(%error, "spotify token refresh failed"),
            }
        }
        let message = match kind {
            "account" => "Spotify playback needs a Premium account.".to_string(),
            "auth" => "Spotify session expired, sign in again from settings.".to_string(),
            "widevine" => "This browser cannot play Spotify: it has no Widevine DRM.".to_string(),
            "license" => message,
            _ => format!("Spotify player error: {message}"),
        };
        self.notice(message);
    }

    fn refresh_due(&self) -> bool {
        self.with_state(|state| {
            let due = state
                .last_refresh
                .is_none_or(|at| at.elapsed() > REFRESH_BACKOFF);
            if due {
                state.last_refresh = Some(Instant::now());
            }
            due
        })
    }

    /// Swap the stored token for a fresh one; the credential never leaves the daemon, so only it can make this write.
    async fn refresh(&self) -> Result<(), ApiError> {
        let (packed, client_id) = {
            let sources = self.session.sources();
            let server = sources
                .server
                .as_ref()
                .filter(|server| server.service == config::MusicService::Spotify)
                .ok_or_else(|| {
                    ApiError::new(
                        api::ErrorCode::SourceAuthExpired,
                        "Spotify is not the active source",
                    )
                })?;
            (
                server.access_token.clone().ok_or_else(|| {
                    ApiError::new(
                        api::ErrorCode::SourceAuthExpired,
                        "Spotify is not signed in",
                    )
                })?,
                server.url.clone(),
            )
        };
        let refreshed = server::spotify::auth::refresh_packed(&packed, client_id.clone())
            .await
            .map_err(ApiError::internal)?;
        let saved = self
            .sources
            .mutate(move |sources| {
                if let Some(server) = sources.server.as_mut()
                    && server.service == config::MusicService::Spotify
                    && server.url == client_id
                {
                    server.access_token = Some(refreshed);
                }
            })
            .await?;

        if let Some(host) = self.with_state(|state| state.host.clone())
            && let Some(access) = access_of(&saved)
        {
            host.set_token(access).await;
        }
        Ok(())
    }

    fn notice(&self, message: String) {
        self.session.emit_event(api::ApiEvent::Notice {
            level: api::NoticeLevel::Error,
            code: "spotify".to_string(),
            message: Some(message),
        });
    }

    /// Watch for a Connect device that starts playing on its own, so a session
    /// begun on the phone becomes the one this app shows. Stops looking once
    /// the user has picked a device themselves.
    pub fn spawn_discovery(self: &Arc<Self>) {
        let sink = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(CONNECT_POLL * 4).await;
                let looking = sink.with_state(|state| !state.chosen && state.selected.is_none());
                if !looking {
                    continue;
                }
                let Some(access) = sink.access() else {
                    continue;
                };
                let own = sink.own_devices().await;
                if let Ok(Some(state)) = server::spotify::api::player_state(&access).await
                    && state.is_playing
                    && let Some(device) = state.device_id
                    && !own.contains(&device)
                {
                    sink.adopt(device);
                }
            }
        });
    }
}

#[async_trait::async_trait]
impl ExternalPlayer for SpotifySink {
    fn kind(&self) -> &'static str {
        "spotify"
    }

    fn service(&self) -> config::MusicService {
        config::MusicService::Spotify
    }

    async fn load(&self, track: &Track, artwork: Option<String>) -> Result<(), ApiError> {
        let key = track.id.key().into_owned();

        let uri = format!("spotify:track:{key}");
        let cancel = self.with_state(|state| {
            state.chosen = true;
            state.last_track = Some((track.clone(), artwork.clone()));
            state.cancel
        });
        if let Some(device) = self.with_state(|state| state.selected.clone()) {
            return self.start_uri(device, uri, cancel).await;
        }
        #[cfg(target_os = "android")]
        {
            let _ = artwork;
            return self.play_on_phone(uri, cancel).await;
        }
        #[cfg(not(target_os = "android"))]
        {
            let local_result = {
                let mut launcher = self.launcher.lock().await;
                self.local(&mut launcher, Some(cancel), None).await
            };
            match local_result {
                Ok(Some(local)) => {
                    if self.with_state(|state| state.cancel != cancel) {
                        return Ok(());
                    }
                    if let Some(volume) = self.with_state(|state| state.volume) {
                        local.set_volume(volume).await.map_err(ApiError::internal)?;
                    }
                    return local.play(&uri).await.map_err(ApiError::internal);
                }
                Err(error) => {
                    if self.with_state(|state| state.cancel != cancel) {
                        return Ok(());
                    }
                    self.notice(error.message.clone());
                    self.detach();
                    return Err(error);
                }
                Ok(None) => {
                    if self.with_state(|state| state.cancel != cancel) {
                        return Ok(());
                    }
                }
            }
            if self.with_state(|state| {
                state.playing_key.as_deref() == Some(key.as_str()) && state.activated
            }) {
                return Ok(());
            }
            self.with_state(|state| state.commanded = Some((key, Instant::now())));
            if let Some(host) = self.with_state(|state| state.host.clone()) {
                host.set_now_playing(track, artwork.as_deref().unwrap_or_default());
            }
            let ready = self.with_state(|state| {
                let ready = state.activated.then(|| state.device.clone()).flatten();
                if ready.is_none() {
                    state.pending_uri = Some(uri.clone());
                }
                ready
            });
            match ready {
                Some(device) => self.start_uri(device, uri, cancel).await?,
                None => {
                    if let Some(sink) = self.arc() {
                        sink.ensure_host();
                    }
                }
            }
            Ok(())
        }
    }

    async fn resume(&self) -> Result<(), ApiError> {
        if let Some(device) = self.with_state(|state| state.selected.clone()) {
            let access = self.require_access()?;
            let active = self.selected_device_is_active(&access, &device).await?;
            if self.with_state(|state| state.selected.as_deref() != Some(device.as_str())) {
                return Ok(());
            }
            if active {
                return server::spotify::api::player_resume(&access)
                    .await
                    .map_err(ApiError::internal);
            }
            return server::spotify::api::transfer_playback(&access, &device, true)
                .await
                .map_err(crate::sources::source_error);
        }
        if !cfg!(target_os = "android")
            && self
                .session
                .settings_watch()
                .borrow()
                .spotify
                .spotify_browser
                .is_some()
            && let Some(local) = self.with_state(|state| {
                state.local.as_ref()?;
                state.generation += 1;
                state.local_identity = None;
                state.local.take()
            })
        {
            let _ = local.pause().await;
            if let Some((track, artwork)) = self.with_state(|state| state.last_track.clone()) {
                return self.load(&track, artwork).await;
            }
        }
        if let Some(local) = self.with_state(|state| state.local.clone()) {
            local.resume().await.map_err(ApiError::internal)?;
        } else if let Some(host) = self.with_state(|state| state.host.clone()) {
            host.resume();
        } else if let Some((track, artwork)) = self.with_state(|state| state.last_track.clone()) {
            return self.load(&track, artwork).await;
        }
        Ok(())
    }

    async fn pause(&self) -> Result<(), ApiError> {
        if let Some(device) = self.with_state(|state| state.selected.clone()) {
            let access = self.require_access()?;
            if !self.selected_device_is_active(&access, &device).await? {
                return Ok(());
            }
            return server::spotify::api::player_pause(&access)
                .await
                .map_err(ApiError::internal);
        }
        if let Some(local) = self.with_state(|state| state.local.clone()) {
            local.pause().await.map_err(ApiError::internal)?;
        } else if let Some(host) = self.with_state(|state| state.host.clone()) {
            host.pause();
        }
        Ok(())
    }

    async fn seek(&self, position_ms: u64) -> Result<(), ApiError> {
        if let Some(device) = self.with_state(|state| state.selected.clone()) {
            let access = self.require_access()?;
            if !self.selected_device_is_active(&access, &device).await? {
                return Err(ApiError::new(
                    api::ErrorCode::SourceUnreachable,
                    "selected Spotify device is no longer active",
                ));
            }
            return server::spotify::api::player_seek(&access, position_ms)
                .await
                .map_err(ApiError::internal);
        }
        if let Some(local) = self.with_state(|state| state.local.clone()) {
            local.seek(position_ms).await.map_err(ApiError::internal)?;
        } else if let Some(host) = self.with_state(|state| state.host.clone()) {
            host.seek(position_ms);
        }
        Ok(())
    }

    async fn set_volume(&self, volume: f32) -> Result<(), ApiError> {
        let volume = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if let Some(device) = self.with_state(|state| state.selected.clone()) {
            let access = self.require_access()?;
            if !self.selected_device_is_active(&access, &device).await? {
                return Err(ApiError::new(
                    api::ErrorCode::SourceUnreachable,
                    "selected Spotify device is no longer active",
                ));
            }
            let percent = (volume * 100.0).round() as u8;
            return server::spotify::api::player_volume(&access, percent)
                .await
                .map_err(ApiError::internal);
        }
        self.with_state(|state| state.volume = Some(volume));
        if let Some(local) = self.with_state(|state| state.local.clone()) {
            local.set_volume(volume).await.map_err(ApiError::internal)?;
        } else if let Some(host) = self.with_state(|state| state.host.clone()) {
            host.set_volume(volume);
        }
        Ok(())
    }

    async fn stop(&self) -> Result<(), ApiError> {
        let (local, selected) = self.with_state(|state| {
            state.pending_uri = None;
            state.commanded = None;
            state.playing_key = None;
            state.generation += 1;
            state.poll_gen += 1;
            state.select_gen += 1;
            state.cancel += 1;
            state.local_identity = None;
            if state.pairing.take().is_some() {
                self.pairing_notice("spotify_pairing_done");
            }
            self.detach();
            (state.local.take(), state.selected.take())
        });
        if let Some(sink) = self.arc() {
            sink.restart_poll(false);
        }
        if let Some(local) = local {
            return local.pause().await.map_err(ApiError::internal);
        }
        if let Some(device) = selected {
            if let Some(access) = self.access() {
                match self.selected_device_is_active(&access, &device).await {
                    Ok(true) => {
                        return server::spotify::api::player_pause(&access)
                            .await
                            .map_err(ApiError::internal);
                    }
                    Ok(false) => {}
                    Err(error) => {
                        tracing::warn!(%error, "could not verify active Spotify device on stop");
                    }
                }
            }
            return Ok(());
        }
        if let Some(host) = self.with_state(|state| state.host.clone()) {
            host.pause();
        }
        Ok(())
    }

    fn accepts_report(&self, route: Option<u64>) -> bool {
        match route {
            Some(generation) => {
                self.with_state(|state| state.generation == generation && state.selected.is_none())
            }
            None => true,
        }
    }
}

#[async_trait::async_trait]
impl crate::external::ExternalDeviceController for SpotifySink {
    async fn devices(&self) -> Result<Vec<ExternalDevice>, ApiError> {
        SpotifySink::devices(self).await
    }

    async fn select_device(&self, device_id: Option<String>) -> Result<(), ApiError> {
        let sink = self
            .arc()
            .ok_or_else(|| ApiError::internal("Spotify sink is no longer available"))?;
        SpotifySink::select_device(&sink, device_id).await
    }

    // No device here means Spotify on this computer, so letting go is a stop.
    async fn release(&self) -> Result<(), ApiError> {
        let attached = self
            .session
            .state()
            .external
            .is_some_and(|external| external.kind == ExternalPlayer::kind(self));
        if attached {
            return ExternalPlayer::stop(self).await;
        }
        // If Spotify no longer owns the session, clear stale Connect selection
        // and stop polling locally without issuing an untargeted account-wide
        // pause that could interrupt another Spotify device on the account.
        let had_remote = self.with_state(|state| {
            let had = state.selected.take().is_some() || state.poll.is_some();
            if had {
                state.pending_uri = None;
                state.commanded = None;
                state.playing_key = None;
                state.poll_gen += 1;
                state.select_gen += 1;
                state.cancel += 1;
            }
            had
        });
        if had_remote && let Some(sink) = self.arc() {
            sink.restart_poll(false);
        }
        Ok(())
    }
}

/// How long a background wake of the Spotify app gets to register its device.
#[cfg(target_os = "android")]
const PHONE_QUIET_WAIT: Duration = Duration::from_secs(8);

/// How long the opened Spotify app gets, which includes it starting cold.
#[cfg(target_os = "android")]
const PHONE_OPEN_WAIT: Duration = Duration::from_secs(20);

/// This phone among the account's Connect devices: the active smartphone, else any.
#[cfg(target_os = "android")]
async fn phone_of(access: &str) -> Option<String> {
    let devices = server::spotify::api::devices(access)
        .await
        .map_err(|error| tracing::debug!(%error, "spotify device list failed"))
        .ok()?;
    pick_phone(&devices)
}

#[cfg(any(target_os = "android", test))]
fn pick_phone(devices: &[server::spotify::api::ConnectDevice]) -> Option<String> {
    let phones = || devices.iter().filter(|device| device.kind == "Smartphone");
    phones()
        .find(|device| device.is_active)
        .or_else(|| phones().next())
        .map(|device| device.id.clone())
}

#[cfg(target_os = "android")]
async fn await_phone(access: &str, within: Duration) -> Option<String> {
    let deadline = Instant::now() + within;
    while Instant::now() < deadline {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if let Some(device) = phone_of(access).await {
            return Some(device);
        }
    }
    None
}

/// A glyph for one of Spotify's device kinds, so a client renders the picker
/// without knowing that vocabulary.
fn device_icon(kind: &str) -> api::schema::Icon {
    api::schema::Icon::Class(
        match kind {
            "Smartphone" | "Tablet" => "fa-solid fa-mobile-screen",
            "Speaker" | "AVR" | "STB" | "AudioDongle" => "fa-solid fa-volume-high",
            "TV" | "CastVideo" => "fa-solid fa-tv",
            _ => "fa-solid fa-computer",
        }
        .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::pick_phone;
    use server::spotify::api::ConnectDevice;

    fn device(id: &str, kind: &str, active: bool) -> ConnectDevice {
        ConnectDevice {
            id: id.into(),
            name: id.into(),
            kind: kind.into(),
            is_active: active,
        }
    }

    #[test]
    fn the_phone_is_a_smartphone_and_the_active_one_wins() {
        assert_eq!(pick_phone(&[]), None);
        assert_eq!(pick_phone(&[device("mac", "Computer", true)]), None);
        let devices = [
            device("mac", "Computer", true),
            device("old", "Smartphone", false),
            device("this", "Smartphone", true),
        ];
        assert_eq!(pick_phone(&devices).as_deref(), Some("this"));
        assert_eq!(pick_phone(&devices[..2]).as_deref(), Some("old"));
    }

    #[tokio::test]
    async fn stop_and_release_clear_selected_and_abort_poll() {
        use crate::external::{ExternalDeviceController, ExternalPlayer};

        struct EmptyMat;
        #[async_trait::async_trait]
        impl crate::session::QueueMaterializer for EmptyMat {
            async fn materialize(
                &self,
                _context: &api::QueueContext,
            ) -> Result<Vec<reader::Track>, api::ApiError> {
                Ok(Vec::new())
            }
        }

        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("sp.db")).await.expect("db");
        let sources_snapshot = std::sync::Arc::new(server::sources::Sources::default());
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::default()))
                .expect("headless player");
        let session = crate::session::SessionHandle::spawn_with_player(
            std::sync::Arc::new(EmptyMat),
            player,
            crate::session::PlaybackServices {
                sources: sources_snapshot.clone(),
                ..Default::default()
            },
        );
        let config = std::sync::Arc::new(crate::config_service::ConfigService::new(
            database.clone(),
            dir.path().join("settings.toml"),
            config::Settings::default(),
        ));
        let sources =
            crate::sources::SourceService::new(database, session.clone(), config, sources_snapshot);
        let sink = super::SpotifySink::new(session, sources);

        sink.with_state(|state| {
            state.selected = Some("dev-1".to_string());
        });
        sink.restart_poll(true);
        assert!(sink.with_state(|s| s.selected.is_some() && s.poll.is_some()));

        sink.release().await.expect("release");
        assert!(
            sink.with_state(|s| s.selected.is_none() && s.poll.is_none()),
            "release() must clear selected and abort poll_connect"
        );

        sink.set_volume(f32::NAN).await.expect("nan volume");
        assert_eq!(sink.with_state(|s| s.volume), Some(0.0));
        sink.set_volume(2.5).await.expect("high volume");
        assert_eq!(sink.with_state(|s| s.volume), Some(1.0));
    }
}
