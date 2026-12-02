//! Committing, reverting and failing a track load, and the buffer progress it reports.

use super::*;

impl Session {
    pub(super) fn commit_transition_model(&mut self, token: u64) -> bool {
        let Some(pending) = self.pending_transition.take() else {
            return false;
        };
        if pending.to_token != token {
            self.pending_transition = Some(pending);
            return false;
        }
        if self.model.jump_to_position(pending.to_position).is_none() {
            tracing::warn!(
                position = pending.to_position,
                queue_len = self.model.len(),
                "the crossfade target left the queue; keeping the current pointer"
            );
        }
        true
    }

    pub(super) fn commit_transition(&mut self, token: u64) -> bool {
        let Some(pending) = self
            .pending_transition
            .as_ref()
            .filter(|pending| pending.to_token == token)
        else {
            return false;
        };
        let outgoing_token = pending.from_token;
        self.armed_transition = Some(outgoing_token);
        if !self.commit_transition_model(token) {
            return false;
        }
        self.player.commit_now_playing(token);
        true
    }

    /// A track shorter than the preload never reaches the next position event.
    pub(super) fn arm_gapless_now(&mut self) -> bool {
        let next = self.peek_next_index();
        let gapless = self.should_play_gapless(next.and_then(|idx| self.model.track_at(idx)));
        let arm = gapless && self.should_arm_transition(self.player.get_position());
        if arm {
            self.arm_transition();
        }
        arm
    }

    pub(super) fn rearm_gapless(&mut self) {
        let Some(pending) = self
            .pending_transition
            .as_ref()
            .filter(|pending| pending.gapless)
        else {
            return;
        };
        let (position, key) = (pending.to_position, pending.to_key.clone());
        let gate = self.offline_gate();
        let next = self.model.peek_next_where(playable(
            self.settings.playback.skip_explicit,
            gate.as_ref(),
        ));
        let still_next = matches!(next, NextOutcome::Play(next) if next == position)
            && self
                .model
                .track_at(position)
                .is_some_and(|track| track.id.uid() == key);
        if still_next {
            return;
        }
        let _ = self.revert_transition();
        if self.should_arm_transition(self.player.get_position()) {
            self.arm_transition();
        }
    }

    /// A committed track is scrobbled and, once it has played long enough by
    /// the same rule, counted as a listen for the source active now.
    pub(super) fn track_committed(&self, track: Track, token: u64) {
        self.count_listen_after_playtime(track.clone(), token);
        if let Some(scrobbler) = self.scrobbler.clone() {
            scrobbler.track_committed(track, token);
        }
    }

    pub(super) fn start_immediate_load(
        &mut self,
        model: QueueModel,
        idx: usize,
    ) -> Result<(), ApiError> {
        self.admit_offline(model.track_at(idx))?;
        let previous = std::mem::replace(&mut self.model, model);
        if !self.start_load(idx, false) {
            self.model = previous;
            return Err(Self::unavailable_track_error());
        }
        Ok(())
    }

    pub(super) fn unavailable_track_error() -> ApiError {
        ApiError::new(
            api::ErrorCode::SourceUnreachable,
            "the selected queue track has no available playback source",
        )
    }

    /// Undo either a resolving crossfade or a running fade. The queue pointer
    /// never left the outgoing track, so dropping the pending target is the
    /// whole undo.
    pub(super) fn revert_transition(&mut self) -> Option<u64> {
        let pending = self.pending_transition.take()?;
        if pending.stage != TransitionStage::Fading {
            self.cancel_load_task();
        }
        self.armed_transition = None;
        self.set_intent(PlaybackIntent::Committed {
            token: pending.from_token,
        });
        Some(pending.from_token)
    }

    pub(super) fn cancel_load_task(&mut self) {
        if let Some((_, task)) = self.load_task.take() {
            task.abort();
        }
        self.player.cancel_pending_load();
        if let Some((token, _)) = self.mixes.loading {
            self.drop_mix_plan(token);
        }
    }

    pub(super) fn allocate_token(&mut self) -> u64 {
        self.next_token = self.next_token.wrapping_add(1);
        self.next_token
    }

    /// Sole writer for playback intent and its plain token mirror.
    pub(super) fn set_intent(&mut self, next: PlaybackIntent) {
        self.current_token = next.token();
        self.intent = next;
    }

    pub(super) fn fail_load(
        &mut self,
        token: u64,
        code: api::ErrorCode,
        error: impl std::fmt::Display,
    ) -> bool {
        self.drop_mix_plan(token);
        let intent = self.intent;
        if intent.token() != token {
            return false;
        }
        self.error = Some(api::ErrorBody {
            code,
            message: format!("couldn't load this track: {error}"),
            reason: None,
        });
        self.buffered.clear();
        match intent {
            PlaybackIntent::Loading {
                deferred: true,
                from_token,
                ..
            } => {
                self.armed_transition = self
                    .pending_transition
                    .take()
                    .filter(|pending| pending.gapless)
                    .map(|_| from_token);
                self.set_intent(PlaybackIntent::Committed { token: from_token });
            }
            _ => {
                self.set_intent(PlaybackIntent::Stopped);
                if self.phase == ApiPhase::Ended {
                    self.player.pause();
                }
            }
        }
        true
    }

    pub(super) fn pending_resume_seek(&self, track: &Track) -> (Option<Duration>, bool) {
        let pending = self.pending_resume.as_ref();
        let position = pending.and_then(|pending| {
            (pending.track_key == track.id.uid()).then(|| {
                // Workaround: When the last track gets replayed/resumed after it ended,
                // it should show progress starting from the start instead of leaving it
                // at the end of the song, while audio is playing in the background.
                if self.phase == ApiPhase::Ended {
                    Duration::ZERO
                } else {
                    let duration = track.duration.saturating_mul(1_000);
                    Duration::from_millis(pending.position_ms.min(duration))
                }
            })
        });
        (position, pending.is_some())
    }

    pub(super) fn store_pending_resume(&mut self) {
        if let Some(track) = self.model.current_track() {
            // The displayed progress, like the hooks progress signal: the live
            // engine position only while audibly playing; otherwise the last
            // published anchor, which is what a restore or a pause seeded.
            let position_ms = if self.phase == ApiPhase::Playing && !self.intent.is_loading() {
                self.displayed_position().as_millis() as u64
            } else {
                self.position
                    .map(|position| position.ms)
                    .unwrap_or_default()
            };
            self.pending_resume = Some(PendingResumeState {
                track_key: track.id.uid(),
                position_ms: position_ms.min(track.duration.saturating_mul(1000)),
            });
        }
    }

    pub(super) fn stamp_probed_stream_info(
        &mut self,
        token: u64,
        idx: usize,
        duration_secs: Option<u64>,
        bitrate: Option<u32>,
    ) {
        // A queue edit may have shifted a crossfade candidate since its load
        // started, so probe results follow the remapped position.
        let idx = self
            .pending_transition
            .as_ref()
            .filter(|pending| pending.to_token == token)
            .map_or(idx, |pending| pending.to_position);
        if let Some(track) = self.model.track_at_mut(idx) {
            if let Some(duration) = duration_secs.filter(|duration| *duration > 0) {
                track.duration = duration;
            }
            if let Some(bitrate) = bitrate {
                track.bitrate = (bitrate / 1000) as u16;
            }
        }
    }

    pub(super) fn handle_buffer_progress(
        &mut self,
        event: BufferProgressEvent,
        state_tx: &watch::Sender<PlayerState>,
    ) {
        if event.token != self.current_token {
            return;
        }
        let Some(total) = event.total.filter(|total| *total > 0) else {
            return;
        };
        merge_buffered_range(
            &mut self.buffered,
            BufferedRange {
                start: event.start,
                end: event.end,
                total: Some(total),
            },
        );
        self.emit(ApiEvent::PlayerBuffered {
            token: event.token,
            ranges: self.buffered.clone(),
        });
        let _ = state_tx.send(self.build_state());
    }
}
