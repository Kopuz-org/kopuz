use super::*;

impl Session {
    pub(super) async fn handle_command(
        &mut self,
        command: SessionCmd,
        state_tx: &watch::Sender<PlayerState>,
    ) {
        match command {
            SessionCmd::Player(command, reply) => {
                let result = self.handle_player_command(command, state_tx);
                let _ = reply.send(result);
            }
            SessionCmd::SetQueue(request, reply) => {
                let result = self.handle_set_queue(request, state_tx).await;
                let _ = reply.send(result);
            }
            SessionCmd::Window(page, reply) => {
                let _ = reply.send(Ok(self.window(page)));
            }
            SessionCmd::Edit(edit, reply) => {
                let result = self.handle_queue_edit(edit, state_tx).await;
                let _ = reply.send(result);
            }
            SessionCmd::RadioMetadata {
                token,
                title,
                artist,
            } => self.apply_radio_metadata(token, title, artist, state_tx),
            SessionCmd::RadioTopUp {
                feed,
                cursor,
                result,
            } => self.apply_radio_page(feed, cursor, *result, state_tx),
            SessionCmd::RestoreQueue(snapshot, reply) => {
                self.replaced = None;
                let result = Ok::<_, ApiError>(self.handle_restore(*snapshot, state_tx));
                let _ = reply.send(result);
            }
            SessionCmd::AdoptQueue {
                snapshot,
                source,
                queue_rev,
                reply,
            } => {
                let current = self.queue_rev == queue_rev && self.sources.active == source;
                let result = match current {
                    true => {
                        self.replaced = None;
                        let ack = self.handle_restore(*snapshot, state_tx);
                        // Unlike a restore from disk, nothing has stored this queue here yet.
                        self.queue_dirty = true;
                        Ok(Some(ack))
                    }
                    false => Ok(None),
                };
                let _ = reply.send(result);
            }
            SessionCmd::SetSettings {
                settings,
                changed,
                revision,
            } => self.apply_settings(*settings, changed, revision, state_tx),
            SessionCmd::SetSources { sources, adopted } => {
                if sources.active != self.sources.active {
                    self.swap_queue(&sources, state_tx).await;
                }
                self.sources = sources;
                let _ = self.sources_tx.send(self.sources.clone());
                if let Some(adopted) = adopted {
                    let _ = adopted.send(());
                }
            }
            SessionCmd::QueueUnread => self.queue_unread = true,
            SessionCmd::AutoplayRadio {
                queue_rev,
                seed,
                result,
            } => self.handle_autoplay_radio(queue_rev, &seed, result, state_tx),
            SessionCmd::PreviewEqualizer(equalizer) => self.player.set_equalizer(equalizer),
            SessionCmd::PreviewReplayGain(replay_gain) => self.player.set_replay_gain(replay_gain),
            SessionCmd::Emit(event) => self.relay(*event),
            SessionCmd::AttachExternal(player) => {
                self.attach_external_now(player);
                self.publish(state_tx, false);
            }
            SessionCmd::SetExternalSink(player) => self.sink = Some(player),
            SessionCmd::TargetLink(reply) => {
                let link = self.player.target_link();
                self.target_route.pick(link.id());
                let _ = reply.send(Ok(link));
            }
            SessionCmd::PlayOn(link, sink) => {
                if self.target_route.connected(link.id()) {
                    self.player.play_on(&link, sink);
                } else {
                    tracing::debug!("a newer output pick overtook this target; dropping it");
                }
            }
            SessionCmd::PlayHere => {
                self.target_route.home();
                self.player.play_here();
            }
            SessionCmd::DetachExternal => {
                if self.external.take().is_some() {
                    self.stop_playback();
                    self.last_recent_key = None;
                    self.push_external_now_playing();
                    self.publish(state_tx, false);
                }
            }
            SessionCmd::DetachExternalIf(player) => {
                if self
                    .external
                    .as_ref()
                    .is_some_and(|attached| Arc::ptr_eq(&attached.player, &player))
                {
                    self.external = None;
                    self.stop_playback();
                    self.last_recent_key = None;
                    self.push_external_now_playing();
                    self.publish(state_tx, false);
                }
            }
            SessionCmd::ExternalReport(report) => self.apply_external_report(*report, state_tx),
            SessionCmd::ExternalArtworkFetched(path) => {
                if let Some(external) = self.external.as_mut()
                    && external.track.is_some()
                {
                    external.artwork = Some(path);
                    self.push_external_now_playing();
                }
            }
            SessionCmd::SetStationRegistry(registry) => {
                self.keep_queued_stations();
                self.station_registry = registry;
            }
            SessionCmd::SetActiveSource(source) => self.active_source = source,
            SessionCmd::ClearError => {
                self.error = None;
                self.publish(state_tx, false);
            }
            SessionCmd::QueueMirror(reply) => {
                let (tracks, shuffle_order) = self.model.play_order();
                let _ = reply.send(QueueMirrorSnapshot {
                    rev: self.queue_rev,
                    tracks,
                    shuffle_order,
                    position: self.model.current_position(),
                    shuffle: self.model.shuffle(),
                    context: self.origin.clone(),
                });
            }
            SessionCmd::Persist(reply) => {
                self.settle_persists().await;
                if let Some(store) = self.queue_store.clone()
                    && !self.queue_unread
                {
                    let snapshot = self.snapshot();
                    self.queue_dirty = false;
                    store.save(&self.sources.active, snapshot).await;
                }
                if self.push_remote_queue(true) {
                    let (done, flushed) = oneshot::channel();
                    let _ = self.remote_writer.send(RemoteQueueJob::Flush(done));
                    // A quit waits on this, so a dead server costs only the timeout.
                    let _ = tokio::time::timeout(REMOTE_PUSH_TIMEOUT, flushed).await;
                }
                let _ = reply.send(());
            }
            SessionCmd::LoadPrepared(result) => self.handle_prepared_load(*result, state_tx),
            SessionCmd::LoadFinished(result) => self.handle_load_finished(result, state_tx),
            SessionCmd::BufferProgress(event) => self.handle_buffer_progress(event, state_tx),
            SessionCmd::TrackMetadata { source, tracks } => {
                if source == self.sources.active {
                    for index in 0..self.model.len() {
                        if let Some(queued) = self.model.track_at_mut(index)
                            && let Some(updated) = tracks.iter().find(|track| track.id == queued.id)
                        {
                            *queued = updated.clone();
                        }
                    }
                    let token = self.intent.token();
                    if let Some(track) = self.model.current_track() {
                        self.player.update_metadata(
                            token,
                            NowPlayingMeta {
                                title: track.title.clone(),
                                artist: track.artist.clone(),
                                album: track.album.clone(),
                                duration: Duration::from_secs(track.duration),
                                artwork: load::now_playing_artwork(
                                    self.sources.server.as_ref(),
                                    track,
                                ),
                            },
                        );
                    }
                    self.publish(state_tx, true);
                }
            }
            SessionCmd::AlbumCovers { source, covers } => {
                self.apply_album_covers(source, covers, state_tx)
            }
            SessionCmd::ArtworkFetched { token, meta } => {
                if self.intent.token() == token || self.is_outgoing(token) {
                    self.player.update_metadata(token, *meta);
                }
            }
            SessionCmd::CounterpartFound { uid, counterpart } => {
                self.counterparts
                    .insert(uid.clone(), Some(counterpart.as_ref().clone()));
                if self.learn_counterpart(&uid, *counterpart) {
                    self.publish(state_tx, true);
                }
            }
            SessionCmd::MixPlanned {
                token,
                revision,
                pair,
                answer,
            } => self.handle_mix_planned(token, revision, pair, *answer, state_tx),
            SessionCmd::MixAskAgain { pair } => self.ask_mix_again(pair),
            SessionCmd::MixAheadReady => {
                self.prefetch_mix();
                self.fetch_playing_ahead(self.player.get_position());
            }
        }
    }

    pub(super) fn handle_player_command(
        &mut self,
        command: PlayerCommand,
        state_tx: &watch::Sender<PlayerState>,
    ) -> Result<CommandAck, ApiError> {
        // Media keys, MPRIS and every frontend send the same commands whoever
        // is playing; while an integration owns playback they go to it, since
        // the engine has nothing to act on. Toggle resolves here because only
        // the daemon knows the current phase.
        // Next and previous stay with Kopuz's queue when it owns a multi-track
        // queue matching what is playing, and otherwise forward to a remote
        // player that manages its own queue (such as a Jellyfin session).
        let forward_to_external = if let Some(ext) = self.external.as_ref() {
            if matches!(command, PlayerCommand::Next | PlayerCommand::Previous) {
                let local_queue_drives = self.model.len() > 1
                    && self.model.current_track().is_some_and(|local| {
                        ext.track
                            .as_ref()
                            .is_none_or(|remote| remote.id.key() == local.id.key())
                    });
                ext.player.has_remote_queue() && !local_queue_drives
            } else {
                true
            }
        } else {
            false
        };
        if forward_to_external {
            let command = match command {
                PlayerCommand::Toggle if self.phase == ApiPhase::Playing => PlayerCommand::Pause,
                PlayerCommand::Toggle => PlayerCommand::Play,
                other => other,
            };
            if let PlayerCommand::SetMode { shuffle, loop_mode } = command {
                if let Some(on) = shuffle {
                    self.model.set_shuffle(on);
                }
                if let Some(mode) = loop_mode {
                    self.model.set_loop_mode(mode);
                }
                return Ok(self.publish(state_tx, shuffle.is_some()));
            }
            let command = match command {
                PlayerCommand::SetVolume { volume } => {
                    self.set_volume(volume);
                    PlayerCommand::SetVolume {
                        volume: self.output_volume(),
                    }
                }
                PlayerCommand::SetMuted { muted } => {
                    self.muted = muted;
                    PlayerCommand::SetVolume {
                        volume: self.output_volume(),
                    }
                }
                other => other,
            };
            self.dispatch_external(command);
            return Ok(self.publish(state_tx, false));
        }
        let mut queue_changed = false;
        match command {
            PlayerCommand::Play => self.resume(state_tx),
            PlayerCommand::Pause => self.pause(state_tx),
            PlayerCommand::Toggle => {
                if self.phase == ApiPhase::Playing {
                    self.pause(state_tx);
                } else {
                    self.resume(state_tx);
                }
            }
            PlayerCommand::Next => self.play_next(false, state_tx)?,
            PlayerCommand::Previous => self.play_previous(state_tx)?,
            PlayerCommand::Stop => self.stop(state_tx),
            PlayerCommand::Seek { position_ms } => self.seek(position_ms, state_tx)?,
            PlayerCommand::SetVolume { volume } => {
                self.set_volume(volume);
                self.player.set_volume(self.output_volume());
            }
            PlayerCommand::SetMuted { muted } => {
                self.muted = muted;
                self.player.set_volume(self.output_volume());
            }
            PlayerCommand::SetSpeed { speed } => {
                self.speed = speed.clamp(0.5, 2.0);
                self.player.set_speed(self.speed);
                let playing = self.phase == ApiPhase::Playing;
                self.publish_position_anchor(state_tx, None, None, playing);
            }
            PlayerCommand::SetVersion { version } => {
                queue_changed = self.set_version(version, state_tx)?;
            }
            PlayerCommand::SetMode { shuffle, loop_mode } => {
                queue_changed = shuffle.is_some();
                if let Some(on) = shuffle {
                    // Toggling rebuilds the permutation around the outgoing
                    // track, so a pending crossfade target has to be re-found
                    // by the physical index it held before the rebuild.
                    let target = match self.pending_transition.as_ref() {
                        Some(pending) => self.model.physical_index_of(pending.to_position),
                        None => None,
                    };
                    self.model.set_shuffle(on);
                    if let Some(physical) = target {
                        let position = if self.model.shuffle() {
                            self.model.shuffle_position_of(physical)
                        } else {
                            Some(physical)
                        };
                        if let (Some(pending), Some(position)) =
                            (self.pending_transition.as_mut(), position)
                        {
                            pending.to_position = position;
                        }
                    }
                }
                if let Some(mode) = loop_mode {
                    self.model.set_loop_mode(mode);
                }
                self.rearm_gapless();
            }
        }
        Ok(self.publish(state_tx, queue_changed))
    }

    /// First play-order position the upcoming edits own: past the playing track, and past the one a crossfade is already fading into. Also reports whether an inaudible transition was reverted.
    pub(super) fn upcoming_from(&mut self) -> (usize, bool) {
        if self.model.is_empty() {
            return (0, false);
        }
        let current = self.model.current_position();
        match self
            .pending_transition
            .as_ref()
            .filter(|pending| !pending.gapless)
            .map(|pending| (pending.to_position, pending.stage))
        {
            Some((to, _)) if to > current => (to + 1, false),
            // A loop back to the top is not after the playing track, so undo it while it is still inaudible.
            Some((_, TransitionStage::Loading)) => {
                let reverted = self.revert_transition().is_some();
                (current + 1, reverted)
            }
            _ => (current + 1, false),
        }
    }

    pub(super) async fn materialize_keys(
        &self,
        keys: Vec<String>,
    ) -> Result<Vec<reader::Track>, ApiError> {
        let tracks = tokio::time::timeout(
            MATERIALIZE_TIMEOUT,
            self.materializer
                .materialize(&QueueContext::Tracks { keys }),
        )
        .await
        .map_err(|_| {
            ApiError::new(
                api::ErrorCode::SourceUnreachable,
                "timed out resolving the tracks to queue",
            )
        })??;
        if tracks.is_empty() {
            return Err(ApiError::not_found("none of those keys are in the library"));
        }
        let (tracks, _) = self.allowed(tracks, None)?;
        Ok(tracks)
    }

    pub(super) async fn handle_queue_edit(
        &mut self,
        edit: QueueEdit,
        state_tx: &watch::Sender<PlayerState>,
    ) -> Result<CommandAck, ApiError> {
        let len = self.model.len();
        match edit {
            QueueEdit::JumpPhysical { index } => {
                let index = index as usize;
                if self.model.items().get(index).is_none() {
                    return Err(ApiError::invalid_input("no track at that queue position"));
                }
                let mut candidate = self.model.clone();
                let position = candidate.jump_to(index);
                self.start_immediate_load(candidate, position)?;
                Ok(self.publish(state_tx, true))
            }
            QueueEdit::Insert { index, keys } => {
                let index = index as usize;
                if index > len {
                    return Err(ApiError::invalid_input("queue position out of range"));
                }
                let tracks = self.materialize_keys(keys).await?;
                let count = tracks.len();
                self.model.insert_at(index, tracks);
                if let Some(pending) = self.pending_transition.as_mut()
                    && index <= pending.to_position
                {
                    pending.to_position += count;
                }
                self.rearm_gapless();
                Ok(self.publish(state_tx, true))
            }
            QueueEdit::ClearUpcoming => {
                let (from, reverted) = self.upcoming_from();
                if !self.model.clear_from(from) {
                    return Ok(if reverted {
                        self.publish(state_tx, false)
                    } else {
                        CommandAck {
                            rev: self.rev,
                            basis: None,
                        }
                    });
                }
                self.rearm_gapless();
                Ok(self.publish(state_tx, true))
            }
            QueueEdit::ReplaceUpcoming { keys } => {
                let (from, reverted) = self.upcoming_from();
                if keys.is_empty() {
                    if !self.model.clear_from(from) {
                        return Ok(if reverted {
                            self.publish(state_tx, false)
                        } else {
                            CommandAck {
                                rev: self.rev,
                                basis: None,
                            }
                        });
                    }
                    self.rearm_gapless();
                    return Ok(self.publish(state_tx, true));
                }
                let tracks = self.materialize_keys(keys).await?;
                self.model.replace_from(from, tracks);
                self.rearm_gapless();
                Ok(self.publish(state_tx, true))
            }
            QueueEdit::ShuffleUpcoming => {
                let (from, reverted) = self.upcoming_from();
                if len <= from + 1 {
                    return Ok(if reverted {
                        self.publish(state_tx, false)
                    } else {
                        CommandAck {
                            rev: self.rev,
                            basis: None,
                        }
                    });
                }
                self.model.shuffle_from(from);
                self.rearm_gapless();
                Ok(self.publish(state_tx, true))
            }
            QueueEdit::UndoReplace => self.undo_replace(state_tx),
            QueueEdit::Jump { index } => {
                let mut candidate = self.model.clone();
                let position = candidate
                    .jump_to_position(index as usize)
                    .ok_or_else(|| ApiError::invalid_input("no track at that queue position"))?;
                self.start_immediate_load(candidate, position)?;
                Ok(self.publish(state_tx, true))
            }
            QueueEdit::Move { from, to } => {
                let (from, to) = (from as usize, to as usize);
                if from >= len || to >= len {
                    return Err(ApiError::invalid_input("queue position out of range"));
                }
                self.model.move_item(from, to);
                if let Some(pending) = self.pending_transition.as_mut() {
                    pending.to_position =
                        QueueModel::remap_queue_index(pending.to_position, from, to);
                }
                self.rearm_gapless();
                Ok(self.publish(state_tx, true))
            }
            QueueEdit::Remove { index } => {
                let index = index as usize;
                if index >= len {
                    return Err(ApiError::invalid_input("queue position out of range"));
                }
                if index == self.model.current_position() {
                    return Err(ApiError::invalid_input(
                        "cannot remove the playing position; skip or stop first",
                    ));
                }
                // The track a crossfade is already fading into is as much "the
                // playing position" as the outgoing one; removing it would land
                // the commit on its neighbour while its audio keeps running.
                if self
                    .pending_transition
                    .as_ref()
                    .is_some_and(|pending| !pending.gapless && pending.to_position == index)
                {
                    return Err(ApiError::invalid_input(
                        "cannot remove the track being faded into; skip or stop first",
                    ));
                }
                self.model.remove(index);
                if let Some(pending) = self.pending_transition.as_mut()
                    && index < pending.to_position
                {
                    pending.to_position -= 1;
                }
                self.rearm_gapless();
                Ok(self.publish(state_tx, true))
            }
        }
    }

    /// Restore the held queue through the same path a startup restore takes, then pick its exact place and play state back up.
    pub(super) fn undo_replace(
        &mut self,
        state_tx: &watch::Sender<PlayerState>,
    ) -> Result<CommandAck, ApiError> {
        let Some(replaced) = self.replaced.take() else {
            return Err(ApiError::new(
                api::ErrorCode::NotFound,
                "no replaced queue to put back",
            ));
        };
        let Replaced {
            mut snapshot,
            position_ms,
            playing,
        } = *replaced;
        snapshot.progress_secs = position_ms / 1000;
        self.materializer.register_restored(&snapshot.queue);
        let mut ack = self.handle_restore(snapshot, state_tx);
        if let Some(pending) = self.pending_resume.as_mut() {
            pending.position_ms = position_ms;
        }
        // Unlike a restore from disk, nothing has stored this queue, locally or on the server.
        self.queue_dirty = true;
        self.remote_loaded = None;
        if playing {
            ack = self.handle_player_command(PlayerCommand::Play, state_tx)?;
        }
        Ok(ack)
    }

    pub(super) async fn handle_set_queue(
        &mut self,
        request: SetQueueRequest,
        state_tx: &watch::Sender<PlayerState>,
    ) -> Result<CommandAck, ApiError> {
        if request.mode != QueueMode::Replace
            && (request.start_index.is_some() || request.shuffle.is_some())
        {
            return Err(ApiError::invalid_input(
                "start_index and shuffle apply to mode \"replace\" only",
            ));
        }
        // Bounded so a hanging materializer (a slow source resolve) cannot
        // wedge the whole session command loop.
        let RadioPage {
            tracks,
            more,
            basis,
        } = tokio::time::timeout(
            MATERIALIZE_TIMEOUT,
            self.materializer.materialize_queue(&request.context),
        )
        .await
        .map_err(|_| {
            ApiError::new(
                api::ErrorCode::SourceUnreachable,
                "queue materialization timed out",
            )
        })??;
        let (tracks, start_index) =
            self.allowed(tracks, request.start_index.map(|index| index as usize))?;
        let origin = request
            .context
            .names_container()
            .then(|| request.context.clone());
        let was_empty = self.model.is_empty();
        let replacing = (request.mode == QueueMode::Replace && !was_empty).then(|| Replaced {
            snapshot: self.snapshot(),
            position_ms: self.resume_ms(),
            playing: self.phase == ApiPhase::Playing,
        });
        match request.mode {
            QueueMode::Replace => {
                let mut candidate = self.model.clone();
                candidate.replace(tracks);
                if let Some(on) = request.shuffle {
                    candidate.set_shuffle(on);
                }
                let len = candidate.len();
                if len > 0 {
                    let start = start_index.unwrap_or_else(|| {
                        if candidate.shuffle() {
                            use rand::RngExt;
                            rand::rng().random_range(0..len)
                        } else {
                            0
                        }
                    });
                    let idx = candidate.jump_to(start.min(len - 1));
                    if self.radio_keeps_playing(&request.context, &candidate, idx) {
                        self.model = candidate;
                        self.prefetch_next();
                    } else {
                        self.start_immediate_load(candidate, idx)?;
                    }
                    self.set_radio_feed(more);
                    self.origin = origin.clone();
                    self.replaced = replacing.map(Box::new);
                } else {
                    self.model = candidate;
                    self.replaced = None;
                    self.stop_playback();
                    self.set_radio_feed(None);
                    self.origin = None;
                }
            }
            // Appending lands past every existing position, so a pending
            // crossfade target needs no remap.
            QueueMode::Append => self.model.add(tracks),
            QueueMode::PlayNext => match self.pending_transition.as_ref() {
                // Mid-crossfade the queue still reads as the outgoing track,
                // but "next" means after the one already fading in, or the
                // insertion would be skipped the moment the fade commits.
                Some(pending) if !pending.gapless => {
                    self.model.insert_at(pending.to_position + 1, tracks)
                }
                _ => self.model.insert_next(tracks),
            },
        }
        if request.mode != QueueMode::Replace {
            self.rearm_gapless();
        }
        // Adding to a queue is an edit that keeps its origin; only an empty one becomes what was added.
        if request.mode != QueueMode::Replace && was_empty && !self.model.is_empty() {
            self.origin = origin;
        }
        let mut ack = self.publish(state_tx, true);
        ack.basis = basis.map(api_basis);
        Ok(ack)
    }

    pub(super) fn apply_radio_metadata(
        &mut self,
        token: u64,
        title: String,
        artist: Option<String>,
        state_tx: &watch::Sender<PlayerState>,
    ) {
        if token != self.current_token || title.trim().is_empty() {
            return;
        }
        let position = self.model.current_position();
        let Some(track) = self.model.track_at_mut(position) else {
            return;
        };
        if track.duration != u64::MAX {
            return;
        }
        track.title = title;
        if let Some(artist) = artist.filter(|artist| !artist.trim().is_empty()) {
            track.artist = artist;
        }
        self.publish(state_tx, false);
    }
}
