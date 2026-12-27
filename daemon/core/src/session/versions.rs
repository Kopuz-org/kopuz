//! A track's other cut: learning it from the source and swapping to it in place.

use super::*;

const MAX_COUNTERPARTS_CACHE: usize = 512;

impl Session {
    /// Ask the source once per track for its counterpart; the answer lands as
    /// [`SessionCmd::CounterpartFound`] or [`SessionCmd::CounterpartAbsent`].
    pub(super) fn ask_counterpart(&mut self, track: &Track) {
        // Unrecorded in offline mode, so the track is asked about again once it is off.
        if track.counterpart.is_some()
            || track.id.service().is_none()
            || self.offline.offline_mode()
        {
            return;
        }
        let Some(source) = self.active_source.clone() else {
            return;
        };
        if !source.capabilities().music_videos {
            return;
        }
        let uid = track.id.uid();
        if let Some(known) = self.counterparts.get(&uid) {
            if let Some(counterpart) = known.clone() {
                let _ = self.cmd_tx.send(SessionCmd::CounterpartFound {
                    uid,
                    counterpart: Box::new(counterpart),
                });
            }
            return;
        }
        if !self.counterparts_in_flight.insert(uid.clone()) {
            return;
        }
        let tx = self.cmd_tx.clone();
        let track = track.clone();
        tokio::spawn(async move {
            match source.counterpart(&track).await {
                Ok(Some(counterpart)) => {
                    let _ = tx.send(SessionCmd::CounterpartFound {
                        uid: track.id.uid(),
                        counterpart: Box::new(counterpart),
                    });
                }
                Ok(None) => {
                    let _ = tx.send(SessionCmd::CounterpartResolved {
                        uid: track.id.uid(),
                        cache_none: true,
                    });
                }
                Err(error) => {
                    tracing::debug!(%error, "no counterpart lookup for this track");
                    let _ = tx.send(SessionCmd::CounterpartResolved {
                        uid: track.id.uid(),
                        cache_none: false,
                    });
                }
            }
        });
    }

    pub(super) fn cache_counterpart(
        &mut self,
        uid: String,
        counterpart: Option<reader::Counterpart>,
    ) {
        self.counterparts_in_flight.remove(&uid);
        if self.counterparts.len() >= MAX_COUNTERPARTS_CACHE
            && !self.counterparts.contains_key(&uid)
        {
            self.counterparts.clear();
        }
        self.counterparts.insert(uid, counterpart);
    }

    /// Record a counterpart on every queued copy of the track that lacks one.
    pub(super) fn learn_counterpart(
        &mut self,
        uid: &str,
        counterpart: reader::Counterpart,
    ) -> bool {
        let mut changed = false;
        for position in 0..self.model.len() {
            if let Some(track) = self.model.track_at_mut(position)
                && track.counterpart.is_none()
                && track.id.uid() == uid
            {
                track.counterpart = Some(Box::new(counterpart.clone()));
                changed = true;
            }
        }
        if changed {
            self.queue_dirty = true;
        }
        changed
    }

    /// Swap the current track for its `version` cut, mapping the position through
    /// the shared stretches. Paused, it waits there for the next play.
    pub(super) fn set_version(
        &mut self,
        version: api::TrackVersion,
        state_tx: &watch::Sender<PlayerState>,
    ) -> Result<bool, ApiError> {
        let idx = self.model.current_position();
        let track = self
            .model
            .track_at(idx)
            .cloned()
            .ok_or_else(|| ApiError::invalid_input("nothing is queued"))?;
        let counterpart = track
            .counterpart
            .as_deref()
            .ok_or_else(|| ApiError::invalid_input("this track has no other version"))?;
        if counterpart.video != (version == api::TrackVersion::Video) {
            return Ok(false);
        }
        let other = track
            .counterpart_track()
            .ok_or_else(|| ApiError::invalid_input("this track has no other version"))?;
        // Validate playability BEFORE mutating `self.model` or reverting any
        // active crossfade, so a rejected swap leaves live playback intact.
        self.admit_offline(Some(&other))?;
        if !self.track_resolvable(&other) {
            return Err(Self::unavailable_track_error());
        }
        // A crossfade into the next track is abandoned: the swap is about
        // the track still playing.
        self.revert_transition();
        let playing = self.phase == ApiPhase::Playing || self.intent.is_loading();
        let position_ms = if self.phase == ApiPhase::Playing && !self.intent.is_loading() {
            self.displayed_position().as_millis() as u64
        } else {
            self.position.map(|anchor| anchor.ms).unwrap_or_default()
        };
        let own_ms = (track.duration > 0 && track.duration != u64::MAX)
            .then(|| track.duration.saturating_mul(1000));
        let mapped_ms = counterpart.map_position(position_ms, own_ms);
        tracing::info!(
            from = %track.id.uid(),
            to = %other.id.uid(),
            position_ms,
            mapped_ms,
            "switching versions"
        );
        let previous_resume = self.pending_resume.clone();
        self.pending_resume = Some(PendingResumeState {
            track_key: other.id.uid(),
            position_ms: mapped_ms,
        });
        let previous_track = self.model.track_at(idx).cloned();
        if let Some(slot) = self.model.track_at_mut(idx) {
            *slot = other;
        }
        if playing {
            if !self.start_load(idx, false, false) {
                if let (Some(slot), Some(prev)) = (self.model.track_at_mut(idx), previous_track) {
                    *slot = prev;
                }
                self.pending_resume = previous_resume;
                return Err(Self::unavailable_track_error());
            }
        } else {
            self.cancel_load_task();
            self.player.stop_for_transition();
            self.set_intent(PlaybackIntent::Stopped);
            self.engine_released = true;
            self.phase = ApiPhase::Idle;
            self.buffered.clear();
            self.publish_position_anchor(
                state_tx,
                Some(0),
                Some(Duration::from_millis(mapped_ms)),
                false,
            );
        }
        self.queue_dirty = true;
        // The swap carries on the listen in progress, so the other cut is not
        // recorded as a play of its own when it commits.
        self.last_recent_key = self.model.current_track().map(|track| track.id.uid());
        Ok(true)
    }
}
