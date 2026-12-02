//! What the session writes down: recents, listen counts, the queue snapshot and the remote queue.

use super::*;

impl Session {
    /// Record an externally played track as recently played.
    pub(super) fn record_recent_track(&mut self, track: Track) {
        let uid = track.id.uid();
        if self.last_recent_key.as_deref() == Some(uid.as_str()) {
            return;
        }
        self.last_recent_key = Some(uid);
        if let Some(recorder) = self.recorder.clone() {
            let events = self.events.clone();
            let source = self.active_source.clone();
            tokio::spawn(async move {
                recorder.record_recent(source.as_ref(), &track).await;
                announce_history(&events);
            });
        }
    }

    /// Record the committed track as recently played, once per session track.
    pub(super) fn maybe_record_recent(&mut self) {
        let Some(recorder) = self.recorder.clone() else {
            return;
        };
        let Some(track) = self.model.current_track() else {
            return;
        };
        let uid = track.id.uid();
        if self.last_recent_key.as_deref() == Some(uid.as_str()) {
            return;
        }
        self.last_recent_key = Some(uid);
        let track = track.clone();
        let events = self.events.clone();
        let source = self.active_source.clone();
        tokio::spawn(async move {
            recorder.record_recent(source.as_ref(), &track).await;
            announce_history(&events);
        });
    }

    /// Count a listen once the committed track has played long enough, by the
    /// scrobbler's rule, so a skip after most of a song still counts and a
    /// skip after a few seconds does not. Never for radio.
    pub(super) fn count_listen_after_playtime(&self, track: Track, token: u64) {
        let (Some(recorder), Some(published)) = (self.recorder.clone(), self.published.clone())
        else {
            return;
        };
        if track.duration == u64::MAX {
            return;
        }
        let threshold = crate::scrobbler::listen_threshold(track.duration);
        let events = self.events.clone();
        let source = self.active_source.clone();
        tokio::spawn(async move {
            let state = || published.borrow().clone();
            let uid = track.id.uid();
            if !crate::scrobbler::accumulate_playtime(state, threshold, token, &uid).await {
                return;
            }
            recorder.bump_listen_count(source.as_ref(), &track).await;
            announce_history(&events);
        });
    }

    /// Port of the app's `restore_queue_state`: stop, restore the model,
    /// seed a paused resume point at the saved progress.
    pub(super) fn handle_restore(
        &mut self,
        mut snapshot: db::QueueSnapshot,
        state_tx: &watch::Sender<PlayerState>,
    ) -> Result<CommandAck, ApiError> {
        // A restore replaces whatever is playing, an integration's device included.
        self.release_external();
        self.stop_playback();
        self.position = None;
        self.position_token = None;
        self.last_recent_key = None;

        self.adopt_station_records(&mut snapshot);
        self.set_radio_feed(snapshot.radio_cursor);
        let restored = self.model.restore(
            snapshot.queue,
            snapshot.current_queue_index,
            snapshot.shuffle_order,
            snapshot.shuffle_enabled,
        );
        self.origin = snapshot
            .origin
            .as_deref()
            .filter(|_| !self.model.is_empty())
            .and_then(origin::decode);
        if let Some(position) = restored
            && let Some(track) = self.model.track_at(position).cloned()
        {
            let progress_secs = snapshot.progress_secs.min(track.duration);
            if track.duration != u64::MAX {
                self.pending_resume = Some(PendingResumeState {
                    track_key: track.id.uid(),
                    position_ms: progress_secs.saturating_mul(1000),
                });
            }
            self.publish_position_anchor(
                state_tx,
                None,
                Some(Duration::from_secs(progress_secs)),
                false,
            );
        }
        let ack = self.publish(state_tx, true);
        self.queue_dirty = false;
        self.remote_loaded = Some(self.remote_mark());
        Ok(ack)
    }

    pub(super) fn snapshot(&self) -> db::QueueSnapshot {
        let progress_secs = if self.phase == ApiPhase::Playing {
            let secs = self.displayed_position().as_secs();
            (secs / PROGRESS_STEP_SECS) * PROGRESS_STEP_SECS
        } else {
            self.position
                .map(|anchor| anchor.ms / 1000)
                .unwrap_or_default()
        };
        db::QueueSnapshot {
            version: 1,
            queue: self.model.items().to_vec(),
            current_queue_index: self.model.current_position(),
            progress_secs,
            shuffle_order: self.model.shuffle_order().to_vec(),
            shuffle_enabled: self.model.shuffle(),
            radio_cursor: self.radio_cursor(),
            origin: self.origin.as_ref().and_then(origin::encode),
            stations: self.station_records(),
        }
    }

    /// Fire-and-forget save off the actor thread; overlapping writes are
    /// last-write-wins on one SQLite row.
    pub(super) fn persist_async(&mut self) {
        self.queue_dirty = false;
        let Some(store) = self.queue_store.clone() else {
            return;
        };
        if self.queue_unread {
            return;
        }
        let snapshot = self.snapshot();
        let source = self.sources.active.clone();
        let before = self.persisting.take();
        self.persisting = Some(tokio::spawn(async move {
            if let Some(before) = before {
                let _ = before.await;
            }
            store.save(&source, snapshot).await;
        }));
    }

    /// Wait out every queue save already started.
    pub(super) async fn settle_persists(&mut self) {
        if let Some(pending) = self.persisting.take() {
            let _ = pending.await;
        }
    }

    /// Park the queue under the source being left, or drop it when that source is gone, and resume the one being entered.
    pub(super) async fn swap_queue(
        &mut self,
        next: &server::sources::Sources,
        state_tx: &watch::Sender<PlayerState>,
    ) {
        let (resumed, unread) = match self.queue_store.clone() {
            Some(store) => {
                self.settle_persists().await;
                let leaving = self.sources.active.clone();
                if !next.has_source(&self.settings.library.local_sources, &leaving) {
                    store.forget(&leaving).await;
                } else if !self.queue_unread {
                    store.save(&leaving, self.snapshot()).await;
                }
                match store.load(&next.active).await {
                    Ok(resumed) => (resumed, false),
                    Err(error) => {
                        tracing::warn!(%error, "the queue of the source switched to could not be read");
                        (db::QueueSnapshot::default(), true)
                    }
                }
            }
            None => (db::QueueSnapshot::default(), false),
        };
        self.materializer.register_restored(&resumed.queue);
        let _ = self.handle_restore(resumed, state_tx);
        self.queue_unread = unread;
    }

    /// The queue as the server would store it, and the place in it.
    pub(super) fn remote_mark(&self) -> (RemoteQueueMark, u64) {
        use std::hash::{Hash, Hasher};
        let mut tracks = std::hash::DefaultHasher::new();
        for position in 0..self.model.len() {
            if let Some(track) = self.model.track_at(position) {
                track.id.key().hash(&mut tracks);
            }
        }
        let mark = RemoteQueueMark {
            tracks: tracks.finish(),
            current_key: self.model.current_track().map(|track| track.id.uid()),
            playing: self.phase == ApiPhase::Playing,
        };
        let position_ms =
            crate::persistence::whole_seconds(self.displayed_position().as_millis() as u64) * 1000;
        (mark, position_ms)
    }

    /// Hand the queue to the remote writer, unless the server already took this
    /// mark or nothing moved since a restore; `force` skips the first check, for
    /// the flush on quit. Whether it was sent.
    pub(super) fn push_remote_queue(&mut self, force: bool) -> bool {
        let Some(source) = self.active_source.clone() else {
            return false;
        };
        if !source.capabilities().play_queue {
            return false;
        }
        let (mark, position_ms) = self.remote_mark();
        // Between ticks only the mark counts, as for a synced push; the flush on quit also owes a moved place.
        let untouched = self
            .remote_loaded
            .as_ref()
            .is_some_and(|(loaded, at)| *loaded == mark && (!force || *at == position_ms));
        let synced = self
            .remote_synced
            .lock()
            .is_ok_and(|synced| synced.as_ref() == Some(&mark));
        if untouched || (!force && synced) {
            return false;
        }
        self.remote_loaded = None;
        // Play order, not storage order: another client reading this queue
        // plays it top to bottom and has no shuffle permutation to apply.
        let queue: Vec<Track> = (0..self.model.len())
            .filter_map(|position| self.model.track_at(position).cloned())
            .collect();
        let push = RemoteQueuePush {
            source,
            store_key: self.sources.active.clone(),
            queue,
            current_index: self.model.current_position(),
            position_ms,
            mark,
        };
        self.remote_writer.send(RemoteQueueJob::Push(push)).is_ok()
    }
}
