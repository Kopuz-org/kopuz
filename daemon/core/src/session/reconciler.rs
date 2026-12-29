//! Engine-event reconciliation: token gating, auto-advance, crossfade and
//! gapless arming, and the sparse position-anchor projection.

use std::time::Duration;

use api::{ApiEvent, Phase as ApiPhase, PlayerState, PositionAnchor};
use player::engine::{Event as EngineEvent, Phase as EnginePhase};
use tokio::sync::watch;

use super::mix_plan::StagedMix;
use super::smart_fade::{self, MixArming, PlannedMix};
use super::state::engine_phase;
use super::{PlaybackIntent, Session, TransitionStage};
use crate::queue_model::NextOutcome;

/// Enough for a remote stream to resolve and probe before the current one drains.
const GAPLESS_PRELOAD: Duration = Duration::from_secs(10);

impl Session {
    pub(super) fn handle_engine_event(
        &mut self,
        event: EngineEvent,
        state_tx: &watch::Sender<PlayerState>,
    ) {
        if let EngineEvent::Position { token, position } = &event
            && *token == self.intent.token()
        {
            self.fetch_playing_ahead(*position);
        }
        match event {
            EngineEvent::Stalled { token } => {
                self.stalled = Some(token);
                if token == self.visible_token() {
                    self.publish_position_anchor(state_tx, Some(token), None, false);
                }
            }
            EngineEvent::Resumed { token } if self.stalled == Some(token) => {
                self.stalled = None;
                if token == self.visible_token() {
                    let playing = self.phase == ApiPhase::Playing;
                    self.publish_position_anchor(state_tx, Some(token), None, playing);
                }
            }
            EngineEvent::PhaseChanged {
                token,
                phase: phase @ (EnginePhase::Playing | EnginePhase::Paused),
            } => {
                if token == self.intent.token() {
                    if phase == EnginePhase::Playing {
                        self.clear_auto_skip_state();
                    }
                    let next_phase = engine_phase(phase);
                    if self.phase != next_phase {
                        self.phase = next_phase;
                        let _ = self.arm_gapless_now();
                        self.publish(state_tx, false);
                        self.publish_position_anchor(
                            state_tx,
                            None,
                            None,
                            phase == EnginePhase::Playing,
                        );
                    }
                } else if phase == EnginePhase::Playing
                    && self.player.session_token() == token
                    && !self.is_outgoing(token)
                {
                    // A session no longer intended is audibly live. Guard on
                    // the live token so a revert seek that outran this event
                    // is not stopped.
                    self.player.stop_for_transition();
                }
            }
            EngineEvent::PhaseChanged {
                token,
                phase: EnginePhase::Idle,
            } if token == self.intent.token() => {
                // Idle from a superseded session must not flicker the state
                // while the intended session keeps playing; the stale-session
                // arms above already handle tearing those down.
                self.phase = ApiPhase::Idle;
                self.publish(state_tx, false);
            }
            EngineEvent::PhaseChanged {
                token,
                phase: EnginePhase::Ended,
            }
            | EngineEvent::Ended { token }
                if token == self.intent.token() || self.waiting_from(token) =>
            {
                if matches!(self.sleep, Some(super::Sleep::EndOfTrack(_))) {
                    self.sleep = None;
                    self.set_intent(PlaybackIntent::Stopped);
                    self.phase = ApiPhase::Ended;
                    self.pause(state_tx);
                    self.publish(state_tx, false);
                    return;
                }
                if let Some(pending) = self.pending_transition.as_ref().filter(|pending| {
                    pending.from_token == token && pending.stage == TransitionStage::Loading
                }) {
                    let (next_token, idx) = (pending.to_token, pending.to_position);
                    // A slow preload can finish as an ordinary load without restarting its I/O.
                    self.commit_transition_model(next_token);
                    self.set_intent(PlaybackIntent::Loading {
                        token: next_token,
                        idx,
                        deferred: false,
                        from_token: token,
                        auto_advance: true,
                    });
                    self.phase = ApiPhase::Ended;
                    self.publish(state_tx, false);
                    self.publish_position_anchor(
                        state_tx,
                        Some(next_token),
                        Some(Duration::ZERO),
                        false,
                    );
                    return;
                }
                // The engine let go of the queued track (an output rebuild),
                // so the outgoing one ended the ordinary way.
                if token != self.intent.token() {
                    let _ = self.revert_transition();
                }
                self.phase = ApiPhase::Ended;
                let _ = self.play_next(false, true, state_tx);
                self.publish(state_tx, false);
            }
            EngineEvent::TrackSwitched { token, .. }
                if self
                    .pending_transition
                    .as_ref()
                    .is_some_and(|pending| pending.to_token == token) =>
            {
                let gapless = self
                    .pending_transition
                    .as_ref()
                    .is_some_and(|pending| pending.gapless);
                let committed = self.commit_transition(token);
                debug_assert!(committed);
                self.clear_auto_skip_state();
                if gapless && let Some(track) = self.model.current_track().cloned() {
                    self.track_committed(track, token);
                }
                // An output change can pause the engine while it switches.
                let playing = !self.player.is_paused();
                self.phase = if playing {
                    ApiPhase::Playing
                } else {
                    ApiPhase::Paused
                };
                self.maybe_record_recent();
                let _ = self.arm_gapless_now();
                self.prefetch_next();
                let position = self.displayed_position();
                let anchor_playing = playing && self.stalled != Some(token);
                self.position = Some(PositionAnchor {
                    ms: position.as_millis() as u64,
                    at_ms: self.now_ms(),
                    playing: anchor_playing,
                });
                self.position_token = Some(token);
                self.publish(state_tx, false);
                self.publish_position_anchor(state_tx, Some(token), Some(position), playing);
            }
            // A seek back into the outgoing track reached the engine after the fade
            // it undid had finished (an output move finishes a fade at once), so the
            // engine dropped the seek and plays the incoming track. The session shows
            // the outgoing one: load it again where the seek asked.
            EngineEvent::TrackSwitched { token, from_token }
                if from_token == self.intent.token()
                    && self.pending_transition.is_none()
                    && self.player.session_token() == token =>
            {
                let recovery_ms = if let (Some(track), Some(position)) =
                    (self.model.current_track(), self.position)
                {
                    self.pending_resume = Some(super::PendingResumeState {
                        track_key: track.id.uid(),
                        position_ms: position.ms,
                    });
                    Some(position.ms)
                } else {
                    None
                };
                let idx = self.model.current_position();
                if self.start_load(idx, false, false) {
                    if let Some(position_ms) = recovery_ms {
                        self.pending_seek_notify = Some((self.intent.token(), position_ms));
                    }
                } else {
                    self.fail_unresolvable(idx);
                }
                self.publish(state_tx, false);
            }
            EngineEvent::Loaded { token }
                if token != self.intent.token()
                    && self.player.session_token() == token
                    && !self.is_outgoing(token) =>
            {
                // A promoted load was superseded or cancelled (including the
                // end-of-queue race). Stop only if it is still the live token.
                self.player.stop_for_transition();
            }
            EngineEvent::Error { token, message }
                if self.pending_transition.as_ref().is_some_and(|pending| {
                    pending.stage == TransitionStage::Queued && pending.to_token == token
                }) =>
            {
                // Nothing of it was heard; the outgoing track plays out and the
                // end-of-track advance retries it and reports a failure.
                tracing::warn!(%message, "the queued gapless track failed");
                self.armed_transition = self.revert_transition();
                self.publish(state_tx, false);
            }
            EngineEvent::Error { token, message } if token == self.intent.token() => {
                tracing::warn!(%message, "engine reported a playback error");
                if self.fail_load(
                    token,
                    super::load::engine_failure_code(message.kind),
                    message,
                    state_tx,
                ) {
                    self.publish(state_tx, false);
                }
            }
            EngineEvent::Position { token, position }
                if token == self.intent.token() && self.try_arm_mix(position) =>
            {
                self.publish(state_tx, false);
            }
            EngineEvent::Position { token, position }
                if token == self.intent.token() && self.should_arm_transition(position) =>
            {
                self.arm_transition();
                self.publish(state_tx, false);
            }
            EngineEvent::Silent { token, position }
                if token == self.intent.token() && self.should_arm_on_silence(position) =>
            {
                self.arm_transition();
                self.publish(state_tx, false);
            }
            EngineEvent::Seeked { token, position } if token == self.visible_token() => {
                if self
                    .pending_seek_notify
                    .is_some_and(|(notify_token, _)| notify_token == token)
                {
                    self.pending_seek_notify = None;
                }
                let playing = self.phase == ApiPhase::Playing;
                self.publish_position_anchor(state_tx, Some(token), Some(position), playing);
                #[cfg(target_os = "linux")]
                player::systemint::notify_seeked(position.as_secs_f64());
            }
            EngineEvent::OutputChanged => {
                if !self.settings.playback.equalizer.device_profiles.is_empty() {
                    let route = self.player.output_route();
                    self.player.set_equalizer(
                        self.settings
                            .playback
                            .equalizer
                            .resolved_for_device(route.as_ref().map(|r| r.id.as_str())),
                    );
                }
                self.publish(state_tx, false);
            }
            // A live stream starts over on the new output, unless a pause got in
            // first; a paused one reloads when it resumes, as radio always does.
            // Its load may still be landing, and the engine dropped any track
            // queued behind it, so the reload replaces both.
            EngineEvent::Interrupted { token, resume }
                if token == self.intent.token() || self.waiting_from(token) =>
            {
                if token != self.intent.token() {
                    let _ = self.revert_transition();
                }
                if resume && matches!(self.phase, ApiPhase::Playing | ApiPhase::Ended) {
                    let idx = self.model.current_position();
                    if !self.start_load(idx, false, false) {
                        self.fail_unresolvable(idx);
                    }
                }
                self.publish(state_tx, false);
            }
            // The output moved and the engine let go of the queued gapless track:
            // the current one is intended again, so a pause the move applied
            // shows, and the next track arms anew.
            EngineEvent::Unqueued { token }
                if self.pending_transition.as_ref().is_some_and(|pending| {
                    pending.stage == TransitionStage::Queued && pending.to_token == token
                }) =>
            {
                let _ = self.revert_transition();
                self.publish(state_tx, false);
            }
            EngineEvent::TargetLost { target, message } => {
                tracing::warn!(%message, "playback target lost");
                if self.target_route.lost(target) {
                    // The engine settled the fallback before reporting the loss.
                    let code = if self.intent.is_loading() || self.phase == ApiPhase::Playing {
                        "output_target_lost"
                    } else if self.phase == ApiPhase::Paused {
                        "output_target_lost_paused"
                    } else {
                        "output_target_lost_stopped"
                    };
                    self.relay(ApiEvent::Notice {
                        level: api::NoticeLevel::Error,
                        code: code.to_string(),
                        message: None,
                    });
                }
                self.publish(state_tx, false);
            }
            EngineEvent::TargetRefused { target, staying } => {
                if self.target_route.refused(target, staying) {
                    self.relay(ApiEvent::Notice {
                        level: api::NoticeLevel::Error,
                        code: "output_target_refused".to_string(),
                        message: None,
                    });
                }
                self.publish(state_tx, false);
            }
            EngineEvent::MixMissed { token } => {
                // A load already sent is refused; the crossfade window takes over.
                tracing::debug!(token, "the planned mix will not play");
                self.mixes.missed = Some(token);
            }
            _ => {}
        }
    }

    /// Its events can trail the arming of the next track.
    pub(super) fn is_outgoing(&self, token: u64) -> bool {
        self.pending_transition
            .as_ref()
            .is_some_and(|pending| pending.from_token == token)
    }

    fn waiting_from(&self, token: u64) -> bool {
        self.pending_transition.as_ref().is_some_and(|pending| {
            pending.stage != TransitionStage::Fading && pending.from_token == token
        })
    }

    /// Nothing is in the way of arming the next track.
    fn can_arm_transition(&self) -> bool {
        self.phase == ApiPhase::Playing
            && !matches!(self.sleep, Some(super::Sleep::EndOfTrack(_)))
            && !self.intent.is_loading()
            && self.pending_transition.is_none()
            && !self.current_track_is_radio()
            && self.model.has_next_track()
            && self.armed_transition != Some(self.current_token)
    }

    /// A track gone silent near its end starts the crossfade early, so the fade
    /// does not wait out dead air. Only a crossfade moves up; gapless would
    /// still play the silence.
    fn should_arm_on_silence(&mut self, position: Duration) -> bool {
        if !self.settings.playback.smart_crossfade || !self.can_arm_transition() {
            return false;
        }
        // A planned mix already places the fade.
        if self.pending_mix().is_some() {
            return false;
        }
        let next = self.peek_next_index();
        let next = next.and_then(|idx| self.model.track_at(idx));
        if !self.should_crossfade(next) || next.is_some_and(|track| self.sink_for(track).is_some())
        {
            return false;
        }

        let Some(track) = self.model.current_track() else {
            return false;
        };
        super::smart_fade::in_tail(Duration::from_secs(track.duration), position)
    }

    pub(super) fn should_arm_transition(&mut self, position: Duration) -> bool {
        if !self.can_arm_transition() {
            return false;
        }
        // A planned mix arms itself, ahead of the crossfade window.
        if self.pending_mix().is_some() {
            return false;
        }
        let next = self.peek_next_index();
        let next = next.and_then(|idx| self.model.track_at(idx));
        let window = if self.should_crossfade(next) {
            Duration::from_secs(self.settings.playback.crossfade_seconds as u64)
        } else if self.should_play_gapless(next) {
            GAPLESS_PRELOAD
        } else {
            return false;
        };
        // Handing a track to an integration stops the engine, so it waits for
        // the end of this one rather than cutting it short.
        if next.is_some_and(|track| self.sink_for(track).is_some()) {
            return false;
        }

        let Some(track) = self.model.current_track() else {
            return false;
        };
        let duration = Duration::from_secs(track.duration);
        let remaining = duration.saturating_sub(position);
        !duration.is_zero() && position < duration && remaining <= window
    }

    /// The plan for mixing into the next track, while it can still be armed.
    fn pending_mix(&mut self) -> Option<(usize, PlannedMix)> {
        let token = self.intent.token();
        if !self.can_arm_transition()
            || self.mixes.missed == Some(token)
            || self.mixes.late == Some(token)
        {
            return None;
        }
        let (idx, pair) = self.mix_pair()?;
        let next = self.model.track_at(idx);
        // An integration plays the next track itself; the engine cannot mix into it.
        if !self.should_crossfade(next) || next.is_some_and(|track| self.sink_for(track).is_some())
        {
            return None;
        }
        let mix = self.mixes.plan(&pair)?.clone();
        // A plan past the end of this track would never start.
        let duration = Duration::from_secs(self.model.current_track()?.duration);
        if mix.start >= duration {
            return None;
        }
        Some((idx, mix))
    }

    /// Arm the planned mix once its preload is reached; true when it was armed.
    /// A plan too late to install is dropped, and the crossfade window takes over.
    pub(super) fn try_arm_mix(&mut self, position: Duration) -> bool {
        let Some((idx, mix)) = self.pending_mix() else {
            return false;
        };
        match smart_fade::plan_arming(position, mix.start) {
            MixArming::Wait => false,
            MixArming::Drop => {
                tracing::info!(?position, start = ?mix.start, "the planned mix came too late; crossfading instead");
                self.mixes.late = Some(self.intent.token());
                false
            }
            MixArming::Arm => self.arm_mix(idx, mix),
        }
    }

    /// Load the next track carrying the incoming deck, then plan the outgoing one.
    /// The plan ends this track, so it is only installed once that load is on its way.
    fn arm_mix(&mut self, idx: usize, mix: PlannedMix) -> bool {
        let Some(key) = self
            .model
            .track_at(idx)
            .map(|track| track.id.key().into_owned())
        else {
            return false;
        };
        let from_token = self.intent.token();
        self.mixes.staged = Some(StagedMix {
            key,
            entry: mix.entry,
            length: mix.length,
            deck: mix.incoming,
        });
        let loading = self.start_load(idx, true, true);
        self.mixes.staged = None;

        let carried = self
            .mixes
            .incoming
            .as_ref()
            .is_some_and(|(token, _)| *token == self.intent.token());
        if loading && carried {
            self.player
                .plan_outgoing(from_token, mix.start, mix.outgoing);
        }
        loading
    }

    pub(super) fn arm_transition(&mut self) {
        let Some(idx) = self.peek_next_index() else {
            return;
        };
        self.start_load(idx, true, true);
    }

    /// The queue position that plays next, skipping what cannot play.
    pub(super) fn peek_next_index(&mut self) -> Option<usize> {
        let gate = self.offline_gate();
        let playable = super::playable(
            self.settings.playback.skip_explicit,
            self.settings.playback.block_ai_music,
            gate.as_ref(),
        );
        match self.model.peek_next_where(playable) {
            NextOutcome::Play(idx) => Some(idx),
            _ => None,
        }
    }

    pub(super) fn peek_next_auto_skip_index(&mut self) -> Option<usize> {
        let gate = self.offline_gate();
        let base_playable = super::playable(
            self.settings.playback.skip_explicit,
            self.settings.playback.block_ai_music,
            gate.as_ref(),
        );
        let failed = &self.auto_skip_failed;
        match self
            .model
            .peek_next_where(|track| base_playable(track) && !failed.contains(&track.id.uid()))
        {
            NextOutcome::Play(idx) => Some(idx),
            _ => None,
        }
    }
}
