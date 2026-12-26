use std::time::{Duration, Instant};

use api::{
    ApiEvent, BufferedRange, ExternalPlayback, Intent, LoopMode, Phase, PlayerCommand, PlayerState,
    PositionAnchor, SponsorSegment, TrackInfo, TrackKind,
};
use gpui_kit::{App, Context, Entity, Subscription, Task};
use link::Link;

// Fast enough for a seek bar's second labels; lyrics request their own frames.
const PLAYHEAD_TICK: Duration = Duration::from_millis(250);

/// The daemon's player, mirrored from `PlayerState` events with the position interpolated locally.
pub struct PlayerModel {
    state: PlayerState,
    // This process's instant at which the daemon clock read `state.now_ms`.
    observed_at: Instant,
    optimistic_playing: Option<bool>,
    /// Number of in-flight optimistic playback commands (toggle/play/pause);
    /// keeps `optimistic_playing` intact until the newest command settles.
    pending_playback_cmds: usize,
    /// Minimum state revision that reflects the last optimistic playback command.
    optimistic_until_rev: Option<u64>,
    revision: Option<u64>,
    // The unknown token already resynced for, so a stream of stale positions cannot spin on refetch.
    resynced_for: Option<u64>,
    // A seek asked for and not yet seen land; positions from before it are the old place.
    seeking: Option<Seek>,
    // The failure the user closed, keyed with its track so the next failure still shows.
    dismissed_error: Option<String>,
    // Track key whose SponsorBlock segments are currently being watched.
    sponsor_key: Option<String>,
    _sponsor_task: Option<Task<()>>,
    _fetch: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// A seek the daemon has been told about but has not yet reported back from.
#[derive(Debug, Clone, Copy)]
struct Seek {
    to_ms: u64,
    /// The daemon clock when it was asked for: anything stamped earlier predates it.
    at_ms: u64,
    since: Instant,
}

/// How near the target a reported position has to be to count as the seek having landed.
const SEEK_LANDED_MS: u64 = 1_500;
/// How long a seek is waited for before the daemon is believed whatever it says.
const SEEK_GRACE: Duration = Duration::from_secs(2);

/// Whether a reported position should replace a seek that has not been seen to land.
fn landed(seek: &Seek, position_ms: u64, at_ms: u64, waited: Duration) -> bool {
    waited >= SEEK_GRACE
        || (at_ms >= seek.at_ms && position_ms.abs_diff(seek.to_ms) <= SEEK_LANDED_MS)
}

impl PlayerModel {
    pub fn global(cx: &App) -> Entity<Self> {
        crate::handle(cx)
    }

    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let connection = Link::connection(cx);
        let subscriptions = vec![
            cx.subscribe(&connection, |this, _, event: &ApiEvent, cx| {
                this.apply_event(event, cx)
            }),
            cx.observe(&crate::LayoutModel::global(cx), |this, _, cx| {
                this.sync_sponsors(cx)
            }),
        ];
        Self {
            state: PlayerState::default(),
            observed_at: Instant::now(),
            optimistic_playing: None,
            pending_playback_cmds: 0,
            optimistic_until_rev: None,
            revision: None,
            resynced_for: None,
            seeking: None,
            dismissed_error: None,
            sponsor_key: None,
            _sponsor_task: None,
            _fetch: None,
            _subscriptions: subscriptions,
        }
    }

    fn apply_event(&mut self, event: &ApiEvent, cx: &mut Context<Self>) {
        match event {
            ApiEvent::PlayerState(state) => self.apply_state((**state).clone(), cx),
            ApiEvent::PlayerPosition {
                token,
                position_ms,
                at_ms,
                playing,
            } => {
                // Only a position for the track we are showing may move our clock anchor.
                if Some(*token) == self.visible_token() {
                    // A seek in flight means the daemon is still reporting where it was.
                    match self.seeking {
                        Some(seek)
                            if !landed(&seek, *position_ms, *at_ms, seek.since.elapsed()) => {}
                        _ => {
                            self.seeking = None;
                            self.observed_at = Instant::now();
                            self.state.now_ms = *at_ms;
                            self.state.position = Some(PositionAnchor {
                                ms: *position_ms,
                                at_ms: *at_ms,
                                playing: *playing,
                            });
                        }
                    }
                } else if self.resynced_for != Some(*token) {
                    self.resynced_for = Some(*token);
                    self.refetch(cx);
                }
                crate::notify(cx);
            }
            ApiEvent::PlayerBuffered { token, ranges } if Some(*token) == self.token() => {
                self.state.buffered = ranges.clone();
                crate::notify(cx);
            }
            ApiEvent::QueueChanged { .. } => self.refetch(cx),
            ApiEvent::Resync => {
                self.revision = None;
                self.resynced_for = None;
                self.optimistic_until_rev = None;
                if self.pending_playback_cmds == 0 {
                    self.optimistic_playing = None;
                }
                self.refetch(cx);
            }
            _ => {}
        }
    }

    fn refetch(&mut self, cx: &mut Context<Self>) {
        if self._fetch.is_some() {
            return;
        }
        let call = Link::global(cx).call(|api| async move { api.player_state().await });
        self._fetch = Some(cx.spawn(async move |this, cx| {
            let state = call.await;
            this.update(cx, |this, cx| {
                this._fetch = None;
                if let Ok(state) = state {
                    this.apply_state(state, cx);
                }
            })
            .ok();
        }));
    }

    fn apply_state(&mut self, state: PlayerState, cx: &mut Context<Self>) {
        if !adopt_state(&mut self.state, &mut self.revision, state) {
            return;
        }
        self.observed_at = Instant::now();
        if self.pending_playback_cmds == 0
            && self
                .optimistic_until_rev
                .is_none_or(|rev| self.revision.is_some_and(|cur| cur >= rev))
        {
            self.optimistic_playing = None;
            self.optimistic_until_rev = None;
        }
        // A whole state is the daemon's own answer, so there is nothing left to wait for.
        self.seeking = None;
        self.sync_sponsors(cx);
        crate::notify(cx);
    }

    fn sync_sponsors(&mut self, cx: &mut Context<Self>) {
        let enabled = crate::layout(cx).player.skip_sponsors;
        let target = enabled
            .then(|| self.track())
            .flatten()
            .filter(|track| track.seekable && self.state.external.is_none())
            .map(|track| track.key.clone());
        if target == self.sponsor_key {
            return;
        }
        self.sponsor_key = target.clone();
        self._sponsor_task = target.map(|key| {
            cx.spawn(async move |this, cx| {
                const FETCH_BACKOFF: [Option<Duration>; 3] = [
                    Some(Duration::from_secs(2)),
                    Some(Duration::from_secs(5)),
                    None,
                ];
                const MAX_SKIP_RETRIES: u8 = 3;

                let mut segments = None;
                for delay in FETCH_BACKOFF {
                    let fetch = cx.update(|cx| {
                        let key = key.clone();
                        Link::global(cx)
                            .call(move |api| async move { api.sponsor_segments(key).await })
                    });
                    match fetch.await {
                        Ok(found) => {
                            segments = Some(found);
                            break;
                        }
                        Err(_) => match delay {
                            Some(wait) => cx.background_executor().timer(wait).await,
                            None => {
                                // Leave the track eligible for a retry on the next state sync/reconnect.
                                this.update(cx, |this, _| {
                                    if this.sponsor_key.as_deref() == Some(key.as_str()) {
                                        this.sponsor_key = None;
                                    }
                                })
                                .ok();
                                return;
                            }
                        },
                    }
                }
                let mut segments: Vec<(SponsorSegment, u8)> = match segments {
                    Some(found) if !found.is_empty() => found.into_iter().map(|s| (s, 0)).collect(),
                    _ => return,
                };
                while !segments.is_empty() {
                    enum Action {
                        Wait(Duration),
                        Seek {
                            idx: usize,
                            target_ms: u64,
                            token: u64,
                        },
                    }
                    let action = this
                        .update(cx, |this, cx| {
                            if !crate::layout(cx).player.skip_sponsors
                                || this.sponsor_key.as_deref() != Some(key.as_str())
                                || this.state.external.is_some()
                            {
                                return None;
                            }
                            let playing = this.is_playing();
                            if playing && let Some(token) = this.visible_token() {
                                let pos = this.position_ms();
                                let dur = this.duration_ms().unwrap_or(0);
                                if let Some(idx) = segments
                                    .iter()
                                    .position(|(seg, _)| should_skip_sponsor(*seg, pos, dur))
                                {
                                    return Some(Action::Seek {
                                        idx,
                                        target_ms: segments[idx].0.end_ms.min(dur),
                                        token,
                                    });
                                }
                            }
                            Some(Action::Wait(if playing {
                                Duration::from_millis(300)
                            } else {
                                Duration::from_secs(1)
                            }))
                        })
                        .ok()
                        .flatten();
                    let Some(action) = action else {
                        return;
                    };
                    match action {
                        Action::Wait(wait) => cx.background_executor().timer(wait).await,
                        Action::Seek {
                            idx,
                            target_ms,
                            token,
                        } => {
                            let seek = cx.update(|cx| {
                                Link::global(cx).call(move |api| async move {
                                    api.player_command(PlayerCommand::Seek {
                                        position_ms: target_ms,
                                        expected_token: Some(token),
                                    })
                                    .await
                                })
                            });
                            match seek.await {
                                Ok(_) => {
                                    // Drop only after acceptance so an intentional seek back still works.
                                    segments.remove(idx);
                                    this.update(cx, |this, cx| {
                                        if this.visible_token() == Some(token) {
                                            let at_ms = this.daemon_now_ms();
                                            this.seeking = Some(Seek {
                                                to_ms: target_ms,
                                                at_ms,
                                                since: Instant::now(),
                                            });
                                            this.state.position = Some(PositionAnchor {
                                                ms: target_ms,
                                                at_ms,
                                                playing: this.is_playing(),
                                            });
                                            crate::notify(cx);
                                        }
                                    })
                                    .ok();
                                    cx.background_executor()
                                        .timer(Duration::from_millis(300))
                                        .await;
                                }
                                Err(_) => {
                                    segments[idx].1 = segments[idx].1.saturating_add(1);
                                    if segments[idx].1 >= MAX_SKIP_RETRIES {
                                        segments.remove(idx);
                                    }
                                    this.update(cx, |this, cx| this.refetch(cx)).ok();
                                    cx.background_executor().timer(Duration::from_secs(1)).await;
                                }
                            }
                        }
                    }
                }
            })
        });
    }

    fn token(&self) -> Option<u64> {
        match self.state.intent {
            Intent::Stopped => None,
            Intent::Loading { token, .. } | Intent::Committed { token } => Some(token),
        }
    }

    /// The token whose position the daemon anchors: the outgoing track's while a crossfade runs.
    fn visible_token(&self) -> Option<u64> {
        match &self.state.fading {
            Some(fading) => Some(fading.from_token),
            None => self.token(),
        }
    }

    fn daemon_now_ms(&self) -> u64 {
        self.state.now_ms + self.observed_at.elapsed().as_millis() as u64
    }

    pub fn state(&self) -> &PlayerState {
        &self.state
    }

    /// What to show as playing: the outgoing track during a crossfade, else the current one.
    pub fn track(&self) -> Option<&TrackInfo> {
        match &self.state.fading {
            Some(fading) => Some(&fading.track),
            None => self.state.track.as_ref(),
        }
    }

    pub fn is_playing(&self) -> bool {
        self.optimistic_playing.unwrap_or(match self.state.intent {
            Intent::Loading { .. } => true,
            Intent::Committed { .. } => self.state.phase == Phase::Playing,
            Intent::Stopped => false,
        })
    }

    pub fn is_loading(&self) -> bool {
        is_foreground_loading(&self.state)
    }

    pub fn is_radio(&self) -> bool {
        self.track()
            .is_some_and(|track| track.kind == TrackKind::Radio)
    }

    pub fn duration_ms(&self) -> Option<u64> {
        self.track().and_then(|track| track.duration_ms)
    }

    pub fn position_ms(&self) -> u64 {
        let Some(anchor) = self.state.position else {
            return 0;
        };
        let position = if anchor.playing {
            let elapsed = self.daemon_now_ms().saturating_sub(anchor.at_ms) as f64;
            anchor.ms + (elapsed * f64::from(self.state.rate())) as u64
        } else {
            anchor.ms
        };
        self.duration_ms()
            .map_or(position, |duration| position.min(duration))
    }

    pub fn buffered(&self) -> &[BufferedRange] {
        &self.state.buffered
    }

    pub fn volume(&self) -> f32 {
        self.state.volume
    }

    pub fn shuffle(&self) -> bool {
        self.state.queue.shuffle
    }

    pub fn loop_mode(&self) -> LoopMode {
        self.state.queue.loop_mode
    }

    /// The container the daemon says the queue was built from, for "playing from".
    pub fn queue_context(&self) -> Option<&api::QueueContext> {
        self.state.queue.context.as_ref()
    }

    /// The playback failure to show, unless it was dismissed.
    pub fn error(&self) -> Option<&api::ErrorBody> {
        let error = self.state.error.as_ref()?;
        match self.dismissed_error == self.occurrence() {
            true => None,
            false => Some(error),
        }
    }

    /// Close the failure now showing; a different one, or the same one on another track, shows again.
    pub fn dismiss_error(&mut self, cx: &mut Context<Self>) {
        self.dismissed_error = self.occurrence();
        crate::notify(cx);
    }

    fn occurrence(&self) -> Option<String> {
        let message = &self.state.error.as_ref()?.message;
        let track = self.track().map_or("", |track| track.key.as_str());
        Some(format!("{track}\u{1}{message}"))
    }

    pub fn external(&self) -> Option<&ExternalPlayback> {
        self.state.external.as_ref()
    }

    pub fn output_latency_ms(&self) -> Option<u64> {
        self.state.output_latency_ms
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        let target = !self.is_playing();
        self.optimistic_playing = Some(target);
        crate::notify(cx);
        // Send the daemon's loading-aware Toggle so rapid clicks stay strictly
        // parity-preserving even when earlier state events arrive mid-flight.
        self.playback_command(PlayerCommand::Toggle, cx);
    }

    pub fn play(&mut self, cx: &mut Context<Self>) {
        self.optimistic_playing = Some(true);
        crate::notify(cx);
        self.playback_command(PlayerCommand::Play, cx);
    }

    pub fn pause(&mut self, cx: &mut Context<Self>) {
        self.optimistic_playing = Some(false);
        crate::notify(cx);
        self.playback_command(PlayerCommand::Pause, cx);
    }

    fn playback_command(&mut self, command: PlayerCommand, cx: &mut Context<Self>) {
        self.pending_playback_cmds += 1;
        self.optimistic_until_rev = None;
        let call =
            Link::global(cx).call(move |api| async move { api.player_command(command).await });
        cx.spawn(async move |this, cx| {
            let outcome = call.await;
            let mut failed = None;
            this.update(cx, |this, cx| {
                this.pending_playback_cmds = this.pending_playback_cmds.saturating_sub(1);
                match outcome {
                    Ok(ack) => {
                        if this.pending_playback_cmds == 0 {
                            if this.revision.is_some_and(|cur| cur >= ack.rev) {
                                this.optimistic_playing = None;
                                this.optimistic_until_rev = None;
                            } else {
                                this.optimistic_until_rev = Some(ack.rev);
                            }
                            crate::notify(cx);
                        }
                    }
                    Err(error) => {
                        if this.pending_playback_cmds == 0 {
                            this.optimistic_playing = None;
                            this.optimistic_until_rev = None;
                            this.seeking = None;
                            this.refetch(cx);
                            crate::notify(cx);
                        }
                        failed = Some(error);
                    }
                }
            })
            .ok();
            if let Some(error) = failed {
                cx.update(|cx| crate::Notices::failed(&error, cx));
            }
        })
        .detach();
    }

    pub fn next(&mut self, cx: &mut Context<Self>) {
        self.command(PlayerCommand::Next, cx);
    }

    pub fn previous(&mut self, cx: &mut Context<Self>) {
        self.command(PlayerCommand::Previous, cx);
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.command(PlayerCommand::Stop, cx);
    }

    /// Send a command the model has already shown; a refusal reloads what the daemon really holds.
    fn command(&mut self, command: PlayerCommand, cx: &mut Context<Self>) {
        let call =
            Link::global(cx).call(move |api| async move { api.player_command(command).await });
        cx.spawn(async move |this, cx| {
            let Err(error) = call.await else { return };
            this.update(cx, |this, cx| {
                this.optimistic_playing = None;
                this.seeking = None;
                this.refetch(cx);
                crate::notify(cx);
            })
            .ok();
            cx.update(|cx| crate::Notices::failed(&error, cx));
        })
        .detach();
    }

    pub fn seek(&mut self, position_ms: u64, cx: &mut Context<Self>) {
        let at_ms = self.daemon_now_ms();
        self.seeking = Some(Seek {
            to_ms: position_ms,
            at_ms,
            since: Instant::now(),
        });
        self.state.position = Some(PositionAnchor {
            ms: position_ms,
            at_ms,
            playing: self.is_playing(),
        });
        crate::notify(cx);
        self.command(
            PlayerCommand::Seek {
                position_ms,
                expected_token: None,
            },
            cx,
        );
    }

    /// `volume` is 0.0..=1.0; the daemon persists it, and setting a level unmutes.
    pub fn speed(&self) -> f32 {
        self.state.rate()
    }

    pub fn sleep_remaining_ms(&self) -> Option<u64> {
        match self.state.sleep {
            Some(api::SleepTimer::At { at_ms, .. }) => {
                Some(at_ms.saturating_sub(self.daemon_now_ms()))
            }
            _ => None,
        }
    }

    pub fn set_sleep_timer(&mut self, after: Option<api::SleepAfter>, cx: &mut Context<Self>) {
        self.command(PlayerCommand::SetSleepTimer { after }, cx);
    }

    pub fn set_speed(&mut self, speed: f32, cx: &mut Context<Self>) {
        self.state.speed = speed.clamp(0.5, 2.0);
        crate::notify(cx);
        self.command(
            PlayerCommand::SetSpeed {
                speed: self.state.speed,
            },
            cx,
        );
    }

    pub fn set_volume(&mut self, volume: f32, cx: &mut Context<Self>) {
        self.state.volume = volume.clamp(0.0, 1.0);
        self.state.muted = false;
        crate::notify(cx);
        self.command(
            PlayerCommand::SetVolume {
                volume: self.state.volume,
            },
            cx,
        );
    }

    /// Silenced while the level is kept, so unmuting returns to it.
    pub fn is_muted(&self) -> bool {
        self.state.muted
    }

    pub fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        let muted = !self.state.muted;
        self.state.muted = muted;
        crate::notify(cx);
        self.command(PlayerCommand::SetMuted { muted }, cx);
    }

    /// Nudge by `step`, for a wheel over a volume control.
    pub fn nudge_volume(&mut self, step: f32, cx: &mut Context<Self>) {
        self.set_volume(self.volume() + step, cx);
    }

    pub fn set_shuffle(&mut self, shuffle: bool, cx: &mut Context<Self>) {
        self.state.queue.shuffle = shuffle;
        crate::notify(cx);
        self.command(
            PlayerCommand::SetMode {
                shuffle: Some(shuffle),
                loop_mode: None,
            },
            cx,
        );
    }

    pub fn cycle_loop_mode(&mut self, cx: &mut Context<Self>) {
        let loop_mode = self.state.queue.loop_mode.next();
        self.state.queue.loop_mode = loop_mode;
        crate::notify(cx);
        self.command(
            PlayerCommand::SetMode {
                shuffle: None,
                loop_mode: Some(loop_mode),
            },
            cx,
        );
    }
}

/// Whether `position` falls inside a skippable SponsorBlock `segment` for a track of `duration`.
fn should_skip_sponsor(segment: SponsorSegment, position: u64, duration: u64) -> bool {
    duration > 0
        && position >= segment.start_ms
        && position.saturating_add(150) < segment.end_ms
        && segment.end_ms <= duration.saturating_add(500)
}

/// A delayed snapshot must not restore the previous song after a newer stream event.
fn adopt_state(
    current: &mut PlayerState,
    revision: &mut Option<u64>,
    incoming: PlayerState,
) -> bool {
    if revision.is_some_and(|rev| incoming.rev < rev) {
        return false;
    }
    *revision = Some(incoming.rev);
    *current = incoming;
    true
}

impl PlayerModel {
    /// Redraws `cx`'s view when the loaded track or play-pause changes, and not on the position and
    /// buffering events between, which a page that only marks the playing row has no use for.
    pub fn observe_now_playing<T: 'static>(cx: &mut Context<T>) -> Subscription {
        let player = Self::global(cx);
        let mut shown = player.read(cx).now_playing();
        cx.observe(&player, move |_, player, cx| {
            let now = player.read(cx).now_playing();
            if now != shown {
                shown = now;
                cx.notify();
            }
        })
    }

    fn now_playing(&self) -> (Option<String>, bool, bool) {
        (
            self.track().map(|track| track.key.clone()),
            self.is_playing(),
            self.is_loading(),
        )
    }
}

/// Notifies a few times a second while playback runs; observe it (not [`PlayerModel`]) for anything that tracks the position.
pub struct Playhead {
    playing: bool,
    visible: bool,
    _ticker: Option<Task<()>>,
    _visibility: Option<Subscription>,
    _subscription: Subscription,
}

impl Playhead {
    pub fn global(cx: &App) -> Entity<Self> {
        crate::handle(cx)
    }

    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let player = PlayerModel::global(cx);
        let subscription = cx.observe(&player, |this, player, cx| {
            this.playing = player.read(cx).is_playing();
            this.retick(cx);
            crate::notify(cx);
        });
        Self {
            playing: false,
            visible: true,
            _ticker: None,
            _visibility: None,
            _subscription: subscription,
        }
    }

    /// The tick runs only while something is moving and someone can see it.
    fn retick(&mut self, cx: &mut Context<Self>) {
        match (self.playing && self.visible, self._ticker.is_some()) {
            (true, false) => self._ticker = Some(Self::tick(cx)),
            (false, true) => self._ticker = None,
            _ => {}
        }
    }

    fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        self.retick(cx);
        // Back on screen the position is up to a tick behind: catch it up rather than wait.
        if visible {
            crate::notify(cx);
        }
    }

    fn tick(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PLAYHEAD_TICK).await;
                let unwatched = this.update(cx, |this, cx| {
                    if this.visible {
                        crate::notify(cx);
                    }
                    this._visibility.is_none()
                });
                match unwatched {
                    Ok(true) => Self::watch_window(&this, cx),
                    Ok(false) => {}
                    Err(_) => return,
                }
            }
        })
    }

    /// Installed on the first tick that finds a window, since the models are built before there is one.
    fn watch_window(this: &gpui_kit::WeakEntity<Self>, cx: &mut gpui_kit::AsyncApp) {
        let Some(playhead) = this.upgrade() else {
            return;
        };
        cx.update(|cx| {
            let Some(handle) = cx.windows().first().copied() else {
                return;
            };
            handle
                .update(cx, |_, window, cx| {
                    playhead.update(cx, |this, cx| {
                        this.visible = window.is_visible();
                        tracing::debug!(visible = this.visible, "playhead watching the window");
                        this._visibility = Some(cx.observe_window_visibility(
                            window,
                            |this, visibility, _, cx| {
                                this.set_visible(visibility.is_visible(), cx);
                            },
                        ));
                    });
                })
                .ok();
        });
    }
}

/// Whether `state` represents a foreground load that should display the
/// transport loading spinner. A background preload (`from_token: Some`) while
/// the outgoing track is actively playing suppresses the spinner, whereas a
/// fresh load, a foreground remote switch (`Phase::Idle`), or a slow preload
/// promoted after the outgoing track ended (`Phase::Ended`) shows it.
fn is_foreground_loading(state: &PlayerState) -> bool {
    match state.intent {
        Intent::Loading {
            from_token: None, ..
        } => true,
        Intent::Loading {
            from_token: Some(_),
            ..
        } => state.phase != Phase::Playing,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seek_at(to_ms: u64, at_ms: u64) -> Seek {
        Seek {
            to_ms,
            at_ms,
            since: Instant::now(),
        }
    }

    #[test]
    fn a_position_from_before_the_seek_is_where_it_used_to_be() {
        let seek = seek_at(180_000, 5_000);
        assert!(!landed(&seek, 12_000, 4_900, Duration::ZERO));
    }

    #[test]
    fn a_position_at_the_target_is_the_seek_landing() {
        let seek = seek_at(180_000, 5_000);
        assert!(landed(&seek, 180_400, 5_100, Duration::ZERO));
        assert!(landed(&seek, 178_600, 5_100, Duration::ZERO));
    }

    #[test]
    fn a_later_stamp_somewhere_else_entirely_is_still_not_the_seek() {
        let seek = seek_at(180_000, 5_000);
        assert!(!landed(&seek, 12_000, 6_000, Duration::ZERO));
    }

    #[test]
    fn a_seek_that_never_lands_gives_the_daemon_the_last_word() {
        let seek = seek_at(180_000, 5_000);
        assert!(landed(&seek, 12_000, 4_900, SEEK_GRACE));
    }

    fn state(rev: u64, title: &str) -> PlayerState {
        PlayerState {
            rev,
            track: Some(TrackInfo {
                title: title.into(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn an_old_snapshot_cannot_replace_the_new_song() {
        let mut current = state(12, "new song");
        let mut revision = Some(12);
        assert!(!adopt_state(
            &mut current,
            &mut revision,
            state(11, "old song")
        ));
        assert_eq!(current.track.as_ref().unwrap().title, "new song");
        assert!(adopt_state(
            &mut current,
            &mut revision,
            state(13, "next song")
        ));
        assert_eq!(current.track.as_ref().unwrap().title, "next song");
    }

    #[test]
    fn reconnect_accepts_a_restarted_daemons_lower_revision() {
        let mut current = state(120, "previous daemon");
        let mut revision = None;
        assert!(adopt_state(
            &mut current,
            &mut revision,
            state(1, "restarted daemon")
        ));
        assert_eq!(current.track.as_ref().unwrap().title, "restarted daemon");
    }

    #[test]
    fn loading_indicator_distinguishes_foreground_loads_from_active_background_preloads() {
        let mut s = PlayerState {
            intent: Intent::Loading {
                token: 2,
                from_token: None,
            },
            phase: Phase::Idle,
            ..Default::default()
        };
        assert!(is_foreground_loading(&s));

        // Foreground remote track switch retains from_token but silences the engine (Idle).
        s.intent = Intent::Loading {
            token: 3,
            from_token: Some(2),
        };
        s.phase = Phase::Idle;
        assert!(is_foreground_loading(&s));

        // Slow preload promoted to foreground after outgoing track ends.
        s.phase = Phase::Ended;
        assert!(is_foreground_loading(&s));

        // Background preload while outgoing track is actively playing suppresses spinner.
        s.phase = Phase::Playing;
        assert!(!is_foreground_loading(&s));

        // Committed playback never shows the spinner.
        s.intent = Intent::Committed { token: 3 };
        s.phase = Phase::Idle;
        assert!(!is_foreground_loading(&s));
    }

    #[test]
    fn sponsor_skip_matches_active_segment_within_duration() {
        let seg = SponsorSegment {
            start_ms: 10_000,
            end_ms: 25_000,
        };
        assert!(!should_skip_sponsor(seg, 9_999, 60_000));
        assert!(should_skip_sponsor(seg, 10_000, 60_000));
        assert!(should_skip_sponsor(seg, 24_800, 60_000));
        assert!(!should_skip_sponsor(seg, 24_900, 60_000));
        assert!(!should_skip_sponsor(seg, 15_000, 0));
        assert!(!should_skip_sponsor(seg, 15_000, 20_000));
    }
}
