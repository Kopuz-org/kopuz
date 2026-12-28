//! State projection: revisioned publishes, the event stream
//! position anchors, and the wire snapshot.

use super::*;

impl Session {
    pub(super) fn publish(
        &mut self,
        state_tx: &watch::Sender<PlayerState>,
        queue_changed: bool,
    ) -> CommandAck {
        self.check_sleep_track(state_tx);
        self.rev += 1;
        self.top_up_radio();
        if queue_changed {
            self.queue_rev = self.rev;
            self.refresh_album_context();
            if !self.model.items().is_empty() {
                self.queue_unread = false;
            }
        }
        self.queue_dirty = true;
        let state = self.build_state();
        if queue_changed {
            self.emit(ApiEvent::QueueChanged {
                rev: self.queue_rev,
                length: state.queue.length,
                index: state.queue.index,
            });
        }
        let _ = state_tx.send(state.clone());
        self.emit(ApiEvent::PlayerState(Box::new(state)));
        if queue_changed && matches!(self.intent, PlaybackIntent::Committed { .. }) {
            self.prefetch_next();
        }
        CommandAck {
            rev: self.rev,
            basis: None,
        }
    }

    pub(super) fn album_context_for_token(&self, token: u64) -> bool {
        let position = match self.pending_transition.as_ref() {
            Some(pending) if pending.to_token == token => pending.to_position,
            _ => self.model.current_position(),
        };
        self.model
            .track_at(position)
            .is_some_and(|track| self.model.album_context_at(position, &track.album_id))
    }

    fn refresh_album_context(&self) {
        let visible = self.visible_token();
        self.player
            .set_album_context(visible, self.album_context_for_token(visible));
        if let Some(pending) = &self.pending_transition {
            self.player.set_album_context(
                pending.to_token,
                self.album_context_for_token(pending.to_token),
            );
        }
    }

    /// Sole event egress. A subscriber that falls behind the channel is
    /// told to resync rather than silently losing events; there is no
    /// replay log, because a peer that loses this stream has lost the
    /// process that owns it.
    pub(super) fn emit(&self, event: ApiEvent) {
        let _ = self.events.send(event);
    }

    pub(super) fn publish_position_anchor(
        &mut self,
        state_tx: &watch::Sender<PlayerState>,
        token: Option<u64>,
        position: Option<Duration>,
        playing: bool,
    ) {
        let token = token.unwrap_or_else(|| self.visible_token());
        let position = position.unwrap_or_else(|| self.displayed_position());
        let playing = playing && self.stalled != Some(token);
        let anchor = PositionAnchor {
            ms: position.as_millis() as u64,
            at_ms: self.now_ms(),
            playing,
        };
        self.position = Some(anchor);
        self.queue_dirty = true;
        self.position_token = Some(token);
        let _ = state_tx.send(self.build_state());
        self.emit(ApiEvent::PlayerPosition {
            token,
            position_ms: anchor.ms,
            at_ms: anchor.at_ms,
            playing,
        });
    }

    pub(super) fn visible_token(&self) -> u64 {
        self.pending_transition
            .as_ref()
            .map(|pending| pending.from_token)
            .unwrap_or(self.current_token)
    }

    pub(super) fn displayed_position(&self) -> Duration {
        // The engine is idle while an integration plays, so its position is not the track's.
        if self.external.is_some() {
            return Duration::from_millis(self.position.map_or(0, |anchor| {
                let since = if anchor.playing {
                    self.now_ms().saturating_sub(anchor.at_ms)
                } else {
                    0
                };
                anchor.ms.saturating_add(since)
            }));
        }
        if self.pending_transition.is_some()
            && let Some(position) = self.player.fading_position()
        {
            return position;
        }
        self.player.get_position()
    }

    pub(super) fn current_track_is_radio(&self) -> bool {
        self.model
            .current_track()
            .is_some_and(|track| track.duration == u64::MAX)
    }

    pub(super) fn should_crossfade(&self, next: Option<&reader::Track>) -> bool {
        self.sources.active_service() != Some(config::MusicService::AudioCd)
            && self.settings.playback.crossfade_seconds > 0
            && !self.joins_album(next)
            && !self.needs_own_stream(next)
            && self.phase == ApiPhase::Playing
            && self.player.can_resume()
    }

    /// Whether the live stream holds its device alone, which fixes every track
    /// that joins it to the current stream's rate and bit depth.
    fn holds_hardware(&self) -> bool {
        self.player
            .signal_path()
            .is_some_and(|path| path.output_mode.is_exclusive())
    }

    /// Whether tracks play at their own rate and `next` would lose that, or its low bits, on the current track's stream.
    fn needs_own_stream(&self, next: Option<&reader::Track>) -> bool {
        let native = self.holds_hardware()
            || self.settings.playback.sample_rate_mode == config::SampleRateMode::Source;
        let (true, Some(current), Some(next)) = (native, self.model.current_track(), next) else {
            return false;
        };
        let other_rate = current.khz > 0 && next.khz > 0 && current.khz != next.khz;
        let deeper =
            self.holds_hardware() && current.bit_depth > 0 && next.bit_depth > current.bit_depth;
        other_rate || deeper
    }

    /// A smart crossfade fades in music, not the dead air a track may open with.
    pub(super) fn leading_silence_for(&self, transition: Transition) -> LeadingSilence {
        match transition {
            Transition::Crossfade(_) if self.settings.playback.smart_crossfade => {
                LeadingSilence::Trim
            }
            _ => LeadingSilence::Keep,
        }
    }

    pub(super) fn should_play_gapless(&self, next: Option<&reader::Track>) -> bool {
        (self.settings.playback.crossfade_seconds == 0 || self.joins_album(next))
            && self.phase == ApiPhase::Playing
            && self.player.can_resume()
    }

    /// Smart crossfades play the next track of the same album without a fade.
    fn joins_album(&self, next: Option<&reader::Track>) -> bool {
        if !self.settings.playback.smart_crossfade {
            return false;
        }
        let (Some(current), Some(next)) = (self.model.current_track(), next) else {
            return false;
        };
        super::smart_fade::continues_album(current, next)
    }

    pub(super) fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    // Queue edits, manual skips and remote players can change tracks without an engine end event.
    fn check_sleep_track(&mut self, state_tx: &watch::Sender<PlayerState>) {
        let Some(Sleep::EndOfTrack(armed)) = &self.sleep else {
            return;
        };
        let uid = self.shown_track().map(|track| track.id.uid());
        if armed.is_none() {
            self.sleep = Some(Sleep::EndOfTrack(uid));
        } else if *armed != uid {
            self.sleep = None;
            if self.external.is_some() {
                self.dispatch_external(PlayerCommand::Pause);
            } else {
                self.pause(state_tx);
            }
        }
    }

    fn shown_track(&self) -> Option<&Track> {
        match self.external.as_ref() {
            Some(external) => external.track.as_ref(),
            None => self.model.current_track(),
        }
    }

    pub(super) fn build_state(&self) -> PlayerState {
        let shown = self.shown_track();
        let track = shown.map(|track| crate::wire::track_info(track, &self.offline));
        let fading = self.pending_transition.as_ref().and_then(|pending| {
            (pending.stage == TransitionStage::Fading).then(|| FadingState {
                from_token: pending.from_token,
                track: track.clone().unwrap_or_default(),
            })
        });
        PlayerState {
            rev: self.rev,
            now_ms: self.now_ms(),
            phase: self.phase,
            intent: self.intent.into(),
            track,
            position: self.position,
            queue: QueueSummary {
                rev: self.queue_rev,
                length: self.model.len() as u32,
                index: (!self.model.is_empty()).then(|| self.model.current_position() as u32),
                shuffle: self.model.shuffle(),
                loop_mode: self.model.loop_mode(),
                context: self.origin.clone(),
            },
            volume: self.volume,
            muted: self.muted,
            speed: self.speed,
            sleep: self.sleep.as_ref().map(Sleep::timer),
            output_latency_ms: Some(self.player.output_latency().as_millis() as u64),
            output: match self.external {
                Some(_) => None,
                None => self.player.output_route().map(crate::wire::output_route),
            },
            signal_path: match self.external {
                Some(_) => None,
                None => self.player.signal_path().map(crate::wire::signal_path),
            },
            buffered: self.buffered.clone(),
            fading,
            external: self
                .external
                .as_ref()
                .map(|external| api::ExternalPlayback {
                    kind: external.player.kind().to_string(),
                    device: external.device.clone(),
                }),
            error: self.error.clone(),
        }
    }
}

pub(super) fn engine_phase(phase: EnginePhase) -> ApiPhase {
    match phase {
        EnginePhase::Idle => ApiPhase::Idle,
        EnginePhase::Playing => ApiPhase::Playing,
        EnginePhase::Paused => ApiPhase::Paused,
        EnginePhase::Ended => ApiPhase::Ended,
    }
}
