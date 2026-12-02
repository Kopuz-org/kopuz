//! Moving through the queue: next, previous, autoplay, pause, resume, stop and seek.

use super::*;

impl Session {
    /// A radio seeded from the song already playing grows around it instead of starting it over.
    pub(super) fn radio_keeps_playing(
        &self,
        context: &QueueContext,
        candidate: &QueueModel,
        idx: usize,
    ) -> bool {
        matches!(
            context,
            QueueContext::TrackRadio { .. } | QueueContext::PlaylistRadio { .. }
        ) && self.pending_transition.is_none()
            && matches!(self.intent, PlaybackIntent::Committed { .. })
            && self
                .model
                .current_track()
                .zip(candidate.track_at(idx))
                .is_some_and(|(playing, first)| playing.id.uid() == first.id.uid())
    }

    pub(super) fn play_next(
        &mut self,
        allow_crossfade: bool,
        state_tx: &watch::Sender<PlayerState>,
    ) -> Result<(), ApiError> {
        let gate = self.offline_gate();
        let playable = playable(self.settings.playback.skip_explicit, gate.as_ref());
        if allow_crossfade {
            if let NextOutcome::Play(idx) = self.model.peek_next_where(playable)
                && !self.start_load(idx, true)
            {
                return Err(Self::unavailable_track_error());
            }
            return Ok(());
        }

        if self.pending_transition.is_some() {
            let _ = self.revert_transition();
        }
        let mut candidate = self.model.clone();
        match candidate.advance_next_where(playable) {
            NextOutcome::Play(idx) => {
                self.start_immediate_load(candidate, idx)?;
            }
            NextOutcome::EndOfQueue => {
                self.model = candidate;
                // End of queue: kill an in-flight load so it cannot restart
                // playback later; the stale-Loaded rule catches a promoted one.
                self.cancel_load_task();
                self.pending_transition = None;
                self.set_intent(PlaybackIntent::Stopped);
                self.player.pause();
                if self.phase != ApiPhase::Ended {
                    self.phase = ApiPhase::Paused;
                }
                self.publish_position_anchor(state_tx, None, None, false);
                // A radio tops itself up; autoplay starts one only for a
                // queue that is not one already.
                if self.radio_feed.is_some() {
                    self.resume_radio_when_extended();
                } else {
                    self.start_autoplay();
                }
            }
            NextOutcome::Empty => {}
        }
        Ok(())
    }

    /// Refused when nothing is left, since an empty queue would read as a stop
    /// the caller never asked for.
    pub(super) fn allowed(
        &self,
        tracks: Vec<Track>,
        start: Option<usize>,
    ) -> Result<(Vec<Track>, Option<usize>), ApiError> {
        let skip = self.settings.playback.skip_explicit;
        let gate = self.offline_gate();
        if (!skip && gate.is_none()) || tracks.is_empty() {
            return Ok((tracks, start));
        }
        let nothing_offline = gate
            .as_ref()
            .is_some_and(|gate| !tracks.iter().any(|track| gate.admits(track)));
        // Dropping the chosen song would start whichever one follows it in its place.
        let chosen_offline = start
            .and_then(|index| tracks.get(index))
            .is_none_or(|track| gate.as_ref().is_none_or(|gate| gate.admits(track)));
        let (kept, start) =
            crate::queue_model::keep_where(tracks, start, playable(skip, gate.as_ref()));
        if nothing_offline || !chosen_offline {
            return Err(offline_refusal());
        }
        if kept.is_empty() {
            return Err(ApiError::invalid_input(
                "every track here is explicit, and explicit tracks are skipped",
            ));
        }
        Ok((kept, start))
    }

    /// Refuse a jump to a song offline mode cannot play, before anything playing is touched.
    pub(super) fn admit_offline(&self, track: Option<&Track>) -> Result<(), ApiError> {
        match (self.offline_gate(), track) {
            (Some(gate), Some(track)) if !gate.admits(track) => Err(offline_refusal()),
            _ => Ok(()),
        }
    }

    /// What offline mode keeps the queue to, or `None` while it is off.
    pub(super) fn offline_gate(&self) -> Option<OfflineGate> {
        self.offline.offline_mode().then(|| OfflineGate {
            index: self.offline.clone(),
            needs_internet: crate::network::needs_internet(&self.sources),
        })
    }

    /// Keep the song after this one in the offline cache ahead of time, in play order, so shuffle's.
    pub(super) fn prefetch_next(&mut self) {
        self.prefetch_mix();
        self.fetch_mix_ahead();
        let cache = self.offline.cache().clone();
        if !cache.enabled()
            || self.offline.offline_mode()
            || self.external.is_some()
            || !crate::network::cacheable(&self.sources)
        {
            return;
        }
        let skip = self.settings.playback.skip_explicit;
        let NextOutcome::Play(idx) = self.model.peek_next_where(playable(skip, None)) else {
            return;
        };
        if idx == self.model.current_position() {
            return;
        }
        let Some(track) = self.model.track_at(idx) else {
            return;
        };
        if self.sink_for(track).is_some() {
            return;
        }
        let uid = track.id.uid();
        let item_ref = PlaybackItemRef::parse(&uid);
        let Some(item_id) = item_ref.primary_id().filter(|_| item_ref.is_server()) else {
            return;
        };
        if self.offline.has_copy(item_id) {
            return;
        }
        cache.prefetch(crate::offline_cache::PrefetchRequest {
            item_id: item_id.to_string(),
            source_id: self.sources.active.as_str().to_string(),
            source: self.active_source.clone(),
            quality: self.settings.playback.stream_quality,
        });
    }

    /// The mix is a network round trip, so it is fetched off the actor and
    /// lands as a command. A plugin that provides radio is asked first, since
    /// the person turned it on; the source's own radio is the fallback.
    fn start_autoplay(&mut self) {
        let radio = self
            .active_source
            .as_ref()
            .is_some_and(|source| source.capabilities().radio.track);
        if !self.settings.playback.autoplay_radio
            || self.offline.offline_mode()
            || self.current_track_is_radio()
            || self
                .autoplay_task
                .as_ref()
                .is_some_and(|task| !task.is_finished())
        {
            return;
        }
        let Some(seed) = self
            .model
            .current_track()
            .map(|track| track.id.key().into_owned())
        else {
            return;
        };
        // In the order it played, which shuffle makes other than the queue's own.
        let items = self.model.items();
        let order: Vec<usize> = match self.model.shuffle() && !self.model.shuffle_order().is_empty()
        {
            true => self.model.shuffle_order().to_vec(),
            false => (0..items.len()).collect(),
        };
        let played: Vec<String> = order
            .iter()
            .filter_map(|&index| items.get(index))
            .map(|track| track.id.key().into_owned())
            .collect();
        let recent = played[played.len().saturating_sub(RADIO_RECENT)..].to_vec();
        let materializer = self.materializer.clone();
        let tx = self.cmd_tx.clone();
        let queue_rev = self.queue_rev;
        self.autoplay_task = Some(tokio::spawn(async move {
            let from_plugin = materializer.plugin_radio(&seed, &recent).await;
            if !from_plugin.is_empty() || !radio {
                let _ = tx.send(SessionCmd::AutoplayRadio {
                    queue_rev,
                    seed,
                    result: Ok(RadioPage::last(from_plugin)),
                });
                return;
            }
            let context = QueueContext::TrackRadio { key: seed.clone() };
            let result = match tokio::time::timeout(
                MATERIALIZE_TIMEOUT,
                materializer.materialize_queue(&context),
            )
            .await
            {
                Ok(result) => result,
                Err(_) => Err(ApiError::new(
                    api::ErrorCode::SourceUnreachable,
                    "timed out building the autoplay radio",
                )),
            };
            let _ = tx.send(SessionCmd::AutoplayRadio {
                queue_rev,
                seed,
                result,
            });
        }));
    }

    /// Dropped when the queue changed or something started playing meanwhile.
    pub(super) fn handle_autoplay_radio(
        &mut self,
        queue_rev: u64,
        seed: &str,
        result: Result<RadioPage, ApiError>,
        state_tx: &watch::Sender<PlayerState>,
    ) {
        self.autoplay_task = None;
        if queue_rev != self.queue_rev
            || self.intent != PlaybackIntent::Stopped
            || self
                .model
                .current_track()
                .map(|track| track.id.key())
                .as_deref()
                != Some(seed)
        {
            return;
        }
        let page = match result {
            Ok(page) => page,
            Err(error) => {
                tracing::warn!(%error, "autoplay radio failed; the queue stays ended");
                return;
            }
        };
        let skip = self.settings.playback.skip_explicit;
        let tracks: Vec<Track> = page
            .tracks
            .into_iter()
            .filter(|track| track.id.key() != seed && !(skip && track.explicit))
            .collect();
        if tracks.is_empty() {
            return;
        }
        self.model.add(tracks);
        // From here it tops itself up like any radio queue.
        self.set_radio_feed(page.more);
        let mut candidate = self.model.clone();
        if let NextOutcome::Play(idx) = candidate.advance_next_where(playable(skip, None))
            && let Err(error) = self.start_immediate_load(candidate, idx)
        {
            tracing::warn!(%error, "autoplay radio would not start");
        }
        self.publish(state_tx, true);
    }

    pub(super) fn play_previous(
        &mut self,
        state_tx: &watch::Sender<PlayerState>,
    ) -> Result<(), ApiError> {
        let idx = self.model.current_position();
        let gapless = self
            .pending_transition
            .as_ref()
            .is_some_and(|pending| pending.gapless);
        if self.revert_transition().is_some() && !gapless {
            let candidate = self.model.clone();
            self.start_immediate_load(candidate, idx)?;
            return Ok(());
        }

        if self.settings.playback.back_behavior == config::BackBehavior::RewindThenPrev
            && self.displayed_position().as_secs() > 3
        {
            if self.external.is_some() {
                self.dispatch_external(PlayerCommand::Seek { position_ms: 0 });
            } else {
                let _ = self.seek(0, state_tx);
            }
            return Ok(());
        }

        let mut candidate = self.model.clone();
        if let Some(idx) = candidate.previous_position() {
            self.start_immediate_load(candidate, idx)?;
        }
        Ok(())
    }

    pub(super) fn pause(&mut self, state_tx: &watch::Sender<PlayerState>) {
        let is_radio = self.current_track_is_radio();

        // Pausing mid-load cancels it, else a cancelled reply leaves intent
        // stuck Loading. Resolving crossfades revert whole; immediate loads
        // record a resume point. A running fade is merely frozen.
        let queued = self
            .pending_transition
            .as_ref()
            .is_some_and(|pending| pending.stage == TransitionStage::Queued);
        if (self.intent.is_loading() || queued) && self.revert_transition().is_none() {
            self.cancel_load_task();
            if !is_radio {
                self.store_pending_resume();
            }
            self.set_intent(PlaybackIntent::Stopped);
        }

        if is_radio {
            self.player.stop_for_transition();
            self.phase = ApiPhase::Idle;
        } else {
            self.player.pause();
            if self.phase != ApiPhase::Ended {
                self.phase = ApiPhase::Paused;
            }
        }
        self.publish_position_anchor(state_tx, None, None, false);
    }

    pub(super) fn resume(&mut self, state_tx: &watch::Sender<PlayerState>) {
        let idx = self.model.current_position();
        let is_radio = self.current_track_is_radio();
        if is_radio || !self.player.can_resume() || self.engine_released {
            if self.model.track_at(idx).is_some() {
                // A released engine already left the swapped cut's place.
                if !is_radio && !self.engine_released {
                    self.store_pending_resume();
                }
                self.start_load(idx, false);
            }
            return;
        }

        // Re-adopt a live engine session after a flow that quiesced playback
        // but kept it resumable, or the stale-session rule would stop it.
        let engine_token = self.player.session_token();
        if engine_token != 0 {
            self.set_intent(PlaybackIntent::Committed {
                token: engine_token,
            });
        }
        self.player.play_resume();
        self.phase = ApiPhase::Playing;
        self.maybe_record_recent();
        self.publish_position_anchor(state_tx, Some(engine_token), None, true);
    }

    pub(super) fn stop(&mut self, state_tx: &watch::Sender<PlayerState>) {
        self.stop_playback();
        self.publish_position_anchor(state_tx, Some(0), Some(Duration::ZERO), false);
    }

    pub(super) fn stop_playback(&mut self) {
        self.cancel_load_task();
        self.cancel_radio_task();
        if let Some(task) = self.autoplay_task.take() {
            task.abort();
        }
        self.pending_transition = None;
        self.armed_transition = None;
        self.pending_resume = None;
        self.set_intent(PlaybackIntent::Stopped);
        self.player.stop();
        self.phase = ApiPhase::Idle;
        self.buffered.clear();
        self.position = Some(PositionAnchor {
            ms: 0,
            at_ms: self.now_ms(),
            playing: false,
        });
        self.position_token = Some(0);
    }

    pub(super) fn seek(
        &mut self,
        position_ms: u64,
        state_tx: &watch::Sender<PlayerState>,
    ) -> Result<(), ApiError> {
        if self.current_track_is_radio() {
            return Err(ApiError::invalid_input("radio tracks are not seekable"));
        }

        let position = Duration::from_millis(position_ms);
        let token = if let Some(from_token) = self.revert_transition() {
            self.player.seek_for_session(position, from_token);
            from_token
        } else {
            self.player.seek(position);
            self.current_token
        };
        self.armed_transition = None;
        self.publish_position_anchor(
            state_tx,
            Some(token),
            Some(position),
            self.phase == ApiPhase::Playing,
        );
        Ok(())
    }
}
