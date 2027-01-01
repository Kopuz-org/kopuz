//! The load pipeline: classification, source construction on a worker
//! task, and the engine handoff. Extracted from the session actor.

use super::*;
use server::source::Opened;

const SOFT_SWITCH_FADE: Duration = Duration::from_millis(450);

impl Session {
    /// Whether `track` has a playable source right now (offline-admitted and
    /// resolvable to a file, cache copy, radio stream, active server, or sink).
    /// Completely mutation-free.
    pub(super) fn track_resolvable(&self, track: &Track) -> bool {
        if self.sink_for(track).is_some() {
            return true;
        }
        if self
            .factory_override
            .as_ref()
            .is_some_and(|p| p(track).is_some())
        {
            return true;
        }
        let item_ref = PlaybackItemRef::from_id(&track.id);
        let is_radio = item_ref.is_radio();
        let is_server = item_ref.is_server();
        let item_id = item_ref.primary_id().unwrap_or_default();
        let stream_id = item_ref.stream_id().unwrap_or_default();

        if self.offline.offline_mode()
            && (is_radio
                || (is_server
                    && !self.offline.has_copy(item_id)
                    && crate::network::needs_internet(&self.sources)))
        {
            return false;
        }
        if is_server {
            let has_local_copy = self
                .offline
                .present(item_id)
                .map(PathBuf::from)
                .is_some_and(|path| {
                    !matches!(
                        path.extension().and_then(|ext| ext.to_str()),
                        Some("audio") | Some("bin")
                    )
                })
                || self.offline.cache().path(item_id).is_some()
                || self.offline.mix_ahead().path(item_id).is_some();
            has_local_copy || (self.sources.server.is_some() && self.active_source.is_some())
        } else if is_radio {
            self.station(item_id)
                .filter(|_| crate::radio::plays_under(item_id, &self.sources.active))
                .is_some_and(|station| station.streams.iter().any(|s| s.id == stream_id))
        } else {
            track.id.local_path().is_some()
        }
    }

    /// Record an unresolvable-track failure and quiesce playback for callers
    /// that already committed to playing `idx` (e.g. `resume`, natural advance).
    pub(super) fn fail_unresolvable(&mut self, idx: usize) {
        let Some(track) = self.model.track_at(idx) else {
            return;
        };
        let item_ref = PlaybackItemRef::from_id(&track.id);
        let is_radio = item_ref.is_radio();
        let is_server = item_ref.is_server();
        let item_id = item_ref.primary_id().unwrap_or_default();
        let offline_refused = self.offline.offline_mode()
            && (is_radio
                || (is_server
                    && !self.offline.has_copy(item_id)
                    && crate::network::needs_internet(&self.sources)));
        tracing::warn!(
            queue_index = idx,
            title = %track.title,
            radio = is_radio,
            "no source can play this track"
        );
        self.cancel_load_task();
        self.cancel_radio_task();
        self.pending_transition = None;
        self.model.clear_transition_round();
        self.player.stop_for_transition();
        self.engine_released = true;
        self.set_intent(PlaybackIntent::Stopped);
        self.phase = ApiPhase::Idle;
        self.buffered.clear();
        self.position = Some(PositionAnchor {
            ms: 0,
            at_ms: self.now_ms(),
            playing: false,
        });
        let (message, reason) = if offline_refused {
            (
                "couldn't load this track: offline mode is on, and it has no copy here",
                Some(api::ErrorReason::OfflineMode),
            )
        } else if is_radio {
            (
                "couldn't load this track: the radio station or stream is unknown",
                None,
            )
        } else {
            (
                "couldn't load this track: no connected source can provide it",
                None,
            )
        };
        self.error = Some(api::ErrorBody {
            code: api::ErrorCode::SourceUnreachable,
            message: message.to_string(),
            reason,
        });
    }

    /// Two-phase load pipeline. Classification is mutation-free; only after
    /// every early bail do we cancel the old load, allocate a token, and
    /// publish Loading intent.
    /// `idx` is a logical position in the live queue; `allow_crossfade` marks it
    /// as a transition candidate, which means the pointer stays on the outgoing
    /// track until the engine reports the switch.
    pub(super) fn start_load(&mut self, idx: usize, allow_crossfade: bool) -> bool {
        let Some(track) = self.model.track_at(idx).cloned() else {
            return false;
        };
        // A track only an integration can play is handed to it, and one it
        // cannot hands playback back. Both directions run through here, so
        // every way of reaching a track -- next, previous, a jump, a new queue
        // -- switches sides the same way.
        if let Some(sink) = self.sink_for(&track) {
            self.engine_released = false;
            self.moving_on = allow_crossfade.then(HashSet::new);
            self.autoplay_resume = false;
            return self.start_external_load(track, sink);
        }
        let track_key = track.id.uid();
        let (restore_seek, clear_pending_resume) = self.pending_resume_seek(&track);
        let soft_switch = !allow_crossfade
            && self.settings.playback.soft_switch
            && self.phase == ApiPhase::Playing
            && restore_seek.is_none_or(|position| position.is_zero())
            && self.pending_transition.is_none();
        let transition = if soft_switch {
            Transition::Crossfade(SOFT_SWITCH_FADE)
        } else if !allow_crossfade || restore_seek.is_some_and(|position| !position.is_zero()) {
            Transition::Immediate
        } else if self.should_crossfade(Some(&track)) {
            Transition::Crossfade(Duration::from_secs(
                self.settings.playback.crossfade_seconds as u64,
            ))
        } else if self.should_play_gapless(Some(&track)) {
            Transition::Gapless
        } else {
            Transition::Immediate
        };
        let deferred = allow_crossfade && transition != Transition::Immediate;
        let item_ref = PlaybackItemRef::from_id(&track.id);
        let is_radio = item_ref.is_radio();
        let is_server = item_ref.is_server();
        let item_id = item_ref.primary_id().unwrap_or_default().to_string();
        let stream_id = item_ref.stream_id().unwrap_or_default().to_string();

        let factory_override = self
            .factory_override
            .as_ref()
            .and_then(|provider| provider(&track));

        let offline_path = if factory_override.is_none() && is_server {
            // Imported paths are untrusted: one with a placeholder extension streams instead.
            self.offline
                .present(&item_id)
                .map(PathBuf::from)
                .filter(|path| {
                    !matches!(
                        path.extension().and_then(|extension| extension.to_str()),
                        Some("audio") | Some("bin")
                    )
                })
                .or_else(|| {
                    // A cached copy plays online too, which spares the link.
                    let cached = self.offline.cache().path(&item_id)?;
                    self.offline.cache().played(&item_id);
                    Some(cached)
                })
                // Fetched ahead of a mix, which spares a second download.
                .or_else(|| self.offline.mix_ahead().path(&item_id))
        } else {
            None
        };
        let offline_refused = self.offline.offline_mode()
            && (is_radio
                || (is_server
                    && !self.offline.has_copy(&item_id)
                    && crate::network::needs_internet(&self.sources)));

        let mut use_icy = false;
        let remote_ref = if factory_override.is_some() || offline_path.is_some() {
            None
        } else if is_radio {
            // Another source's station needs that source's guard, which is gone.
            let station = self
                .station(&item_id)
                .filter(|_| crate::radio::plays_under(&item_id, &self.sources.active));
            use_icy = station.is_some_and(|station| !station.has_live_metadata());
            let cover = station
                .and_then(|station| match &station.metadata {
                    Some(radio::manifest::MetadataSourceDef::Static(static_meta)) => {
                        static_meta.resolve(&stream_id).2.map(str::to_string)
                    }
                    _ => None,
                })
                .unwrap_or_default();
            station
                .and_then(|station| station.streams.iter().find(|stream| stream.id == stream_id))
                .map(|stream| (stream.url.clone(), cover))
        } else if is_server && self.sources.server.is_some() && self.active_source.is_some() {
            let cover =
                now_playing_artwork(self.sources.server.as_ref(), &track).unwrap_or_default();
            Some((ResolvedStreamRef::pending_marker(&item_id), cover))
        } else {
            None
        };

        let local_path = if factory_override.is_none() && !is_server && !is_radio {
            track.id.local_path().map(PathBuf::from)
        } else {
            None
        };

        if offline_refused
            || (factory_override.is_none()
                && offline_path.is_none()
                && local_path.is_none()
                && remote_ref.is_none())
        {
            // Keep early bail completely mutation-free so callers that roll back
            // `self.model` (e.g. rejected Jump/SetQueue/SetVersion) never kill
            // live playback or desync published state.
            return false;
        }
        // Only now that resolution is guaranteed do we mutate session/engine state.
        self.engine_released = false;
        self.moving_on = allow_crossfade.then(HashSet::new);
        self.autoplay_resume = false;
        if self.external.is_some() {
            self.release_external();
        }
        // A planned mix fades for its own length; the engine refuses it rather
        // than start it otherwise.
        let staged = self
            .mixes
            .take_staged(&track.id.key())
            .filter(|_| allow_crossfade && matches!(transition, Transition::Crossfade(_)));
        let transition = staged
            .as_ref()
            .map_or(transition, |staged| Transition::Crossfade(staged.length));
        let capture =
            if is_server && remote_ref.is_some() && crate::network::cacheable(&self.sources) {
                self.stream_capture(&item_id)
            } else {
                None
            };

        self.error = None;
        if is_server {
            self.ask_counterpart(&track);
        }
        self.cancel_load_task();
        self.cancel_radio_task();
        if !deferred {
            self.pending_transition = None;
            self.model.clear_transition_round();
            self.buffered.clear();
        } else {
            self.model.lock_transition_round();
        }
        let from_token = self.intent.token();
        let token = self.allocate_token();
        let entry = staged.as_ref().map(|staged| staged.entry);
        self.mixes.loading = staged.as_ref().map(|_| (token, from_token));
        self.mixes.incoming = staged.map(|staged| {
            (
                token,
                IncomingMix {
                    mix: staged.deck,
                    from_token,
                },
            )
        });
        self.set_intent(PlaybackIntent::Loading {
            token,
            idx,
            deferred,
            from_token,
        });

        if is_radio
            && let Some(station) = self
                .station(&item_id)
                .filter(|station| station.has_live_metadata())
                .cloned()
        {
            use radio::provider::RadioMetadataProvider;
            let provider = radio::provider::DynamicProvider::new(station);
            let mut metadata_rx = provider.start(&stream_id);
            let cmd_tx = self.cmd_tx.clone();
            let handle = tokio::spawn(async move {
                while let Some(meta) = metadata_rx.recv().await {
                    let _ = cmd_tx.send(SessionCmd::RadioMetadata {
                        token,
                        title: meta.title,
                        artist: Some(meta.artist).filter(|artist| !artist.is_empty()),
                    });
                }
            });
            self.radio_task = Some(handle);
        }

        if deferred {
            self.pending_transition = Some(PendingTransition {
                to_position: idx,
                to_key: track_key,
                to_token: token,
                from_token,
                stage: TransitionStage::Loading,
                gapless: transition == Transition::Gapless,
            });
        }

        let cover_url = if offline_path.is_some() {
            now_playing_artwork(self.sources.server.as_ref(), &track).unwrap_or_default()
        } else {
            remote_ref
                .as_ref()
                .map(|(_, cover)| cover.clone())
                .unwrap_or_default()
        };
        let artwork = if is_server || is_radio {
            Some(cover_url).filter(|cover| !cover.is_empty())
        } else {
            track.cover.clone()
        };

        if !deferred {
            if (is_server || is_radio) && !soft_switch {
                // Remote resolution deliberately silences the old session;
                // local files switch seamlessly inside the engine.
                self.player.stop_for_transition();
                self.phase = ApiPhase::Idle;
            }
            self.position = Some(PositionAnchor {
                ms: restore_seek.unwrap_or_default().as_millis() as u64,
                at_ms: self.now_ms(),
                playing: false,
            });
        }

        let classified = ClassifiedLoad {
            token,
            idx,
            track,
            is_radio,
            item_id,
            use_icy,
            factory_override,
            offline_path,
            mix_ahead: self.offline.mix_ahead().clone(),
            local_path,
            remote_ref,
            capture,
            active_source: self.active_source.clone(),
            offline_mode: self.offline.offline_mode(),
            stream_quality: self.settings.playback.stream_quality,
            artwork,
            transition,
            start_at: entry.or(restore_seek.filter(|position| !position.is_zero())),
            clear_pending_resume,
            cmd_tx: self.cmd_tx.clone(),
        };
        let tx = self.cmd_tx.clone();
        let task = tokio::spawn(async move {
            let result = classified.prepare().await;
            let _ = tx.send(SessionCmd::LoadPrepared(Box::new(result)));
        });
        self.load_task = Some((token, task));
        true
    }

    pub(super) fn handle_prepared_load(
        &mut self,
        result: Result<PreparedLoad, LoadFailure>,
        state_tx: &watch::Sender<PlayerState>,
    ) {
        let mut prepared = match result {
            Ok(prepared) => prepared,
            Err(failure) => {
                let broken = failure.code == api::ErrorCode::ItemUnavailable;
                if self.fail_load(failure.token, failure.code, broken, failure.message) {
                    self.publish(state_tx, false);
                }
                return;
            }
        };
        if self.intent.token() != prepared.token {
            return;
        }
        if let Some(artwork) = self
            .model
            .track_at(prepared.idx)
            .filter(|track| track.id == prepared.track.id)
            .and_then(|track| now_playing_artwork(self.sources.server.as_ref(), track))
        {
            prepared.artwork = Some(artwork);
        }
        self.load_task = None;
        self.stamp_probed_stream_info(
            prepared.token,
            prepared.idx,
            prepared.duration_secs,
            prepared.bitrate,
        );

        // macOS Now Playing needs a file path (`NSImage initWithContentsOfFile`
        // cannot load a URL), so a remote cover is fetched to a temp file in
        // the background and re-pushed; the other platforms take URLs as-is.
        #[cfg(target_os = "macos")]
        let artwork_fetch = prepared
            .artwork
            .as_deref()
            .filter(|artwork| artwork.starts_with("http://") || artwork.starts_with("https://"))
            .map(|url| {
                (
                    url.to_string(),
                    temp_cover_key(&prepared.track, url),
                    NowPlayingMeta {
                        title: prepared.track.title.clone(),
                        artist: prepared.track.artist.clone(),
                        album: prepared.track.album.clone(),
                        duration: Duration::from_secs(prepared.track.duration),
                        artwork: None,
                    },
                )
            });
        let (reply_tx, reply_rx) = oneshot::channel();
        let service_replay_gain = prepared.track.replay_gain;
        // The plan places the incoming track itself, dead air included.
        let mix = self.mixes.take_incoming(prepared.token);
        let leading_silence = match mix {
            Some(_) => LeadingSilence::Keep,
            None if self.pending_transition.is_none() => LeadingSilence::Keep,
            None => self.leading_silence_for(prepared.transition),
        };
        self.player.load(LoadArgs {
            token: prepared.token,
            factory: prepared.factory,
            meta: NowPlayingMeta {
                title: prepared.track.title,
                artist: prepared.track.artist,
                album: prepared.track.album,
                duration: Duration::from_secs(prepared.track.duration),
                artwork: prepared.artwork,
            },
            transition: prepared.transition,
            leading_silence,
            start_at: prepared.start_at,
            album_context: self.album_context_for_token(prepared.token),
            service_replay_gain,
            mix,
            reply: Some(reply_tx),
        });
        let token = prepared.token;
        #[cfg(target_os = "macos")]
        if let Some((url, key, mut meta)) = artwork_fetch {
            self.cover_fetch = Some((token, url.clone()));
            let artwork_tx = self.cmd_tx.clone();
            let reach = self
                .sources
                .server
                .as_ref()
                .and_then(server::plugins::Reach::of_installed);
            // Sent without a cover when the fetch fails too: an output waits for this answer.
            tokio::spawn(async move {
                meta.artwork = fetch_cover_to_temp(&url, &key, reach.as_ref()).await;
                let _ = artwork_tx.send(SessionCmd::ArtworkFetched {
                    token,
                    meta: Box::new(meta),
                });
            });
        }
        let tx = self.cmd_tx.clone();
        let task = tokio::spawn(async move {
            let result = reply_rx.await.ok();
            let _ = tx.send(SessionCmd::LoadFinished(LoadFinished {
                token,
                result,
                clear_pending_resume: prepared.clear_pending_resume,
            }));
        });
        self.load_task = Some((token, task));
        self.publish(state_tx, false);
    }

    pub(super) fn handle_load_finished(
        &mut self,
        finished: LoadFinished,
        state_tx: &watch::Sender<PlayerState>,
    ) {
        if self.intent.token() != finished.token {
            return;
        }
        self.load_task = None;
        match finished.result {
            Some(Ok(outcome)) => {
                if let Some(duration) = outcome.probed_duration {
                    self.stamp_decoded_duration(finished.token, duration);
                }
                self.mixes.settle(finished.token);
                self.set_intent(PlaybackIntent::Committed {
                    token: finished.token,
                });
                if finished.clear_pending_resume {
                    self.pending_resume = None;
                }
                if let Some((notify_token, notify_ms)) = self.pending_seek_notify.take()
                    && notify_token == finished.token
                {
                    #[cfg(target_os = "linux")]
                    player::systemint::notify_seeked(notify_ms as f64 / 1000.0);
                    #[cfg(not(target_os = "linux"))]
                    let _ = notify_ms;
                }
                if let Some((seek_token, seek_ms)) = self.pending_seek.take()
                    && seek_token == finished.token
                    && self.player.is_seekable()
                {
                    let pos = Duration::from_millis(seek_ms);
                    self.player.seek_for_session(pos, finished.token);
                    self.position = Some(PositionAnchor {
                        ms: seek_ms,
                        at_ms: self.now_ms(),
                        playing: self.phase == ApiPhase::Playing,
                    });
                }
                // A queued gapless track is not heard yet; it scrobbles from the switch.
                if !outcome.gapless {
                    let committed_track = self
                        .pending_transition
                        .as_ref()
                        .filter(|pending| pending.to_token == finished.token)
                        .map(|pending| pending.to_position)
                        .and_then(|position| self.model.track_at(position).cloned())
                        .or_else(|| self.model.current_track().cloned());
                    if let Some(track) = committed_track {
                        self.track_committed(track, finished.token);
                    }
                }
                let matching_transition = self
                    .pending_transition
                    .as_ref()
                    .is_some_and(|pending| pending.to_token == finished.token);
                let mut fading_from = None;
                if matching_transition {
                    if outcome.crossfaded || outcome.gapless {
                        if let Some(pending) = self.pending_transition.as_mut() {
                            // Keep the visible queue/track outgoing until the
                            // authoritative TrackSwitched event.
                            pending.stage = if outcome.crossfaded {
                                fading_from = Some(pending.from_token);
                                TransitionStage::Fading
                            } else {
                                TransitionStage::Queued
                            };
                        }
                    } else {
                        self.commit_transition(finished.token);
                    }
                } else if !outcome.gapless {
                    self.player.commit_now_playing(finished.token);
                }
                self.maybe_record_recent();
                self.publish(state_tx, false);
                // The outgoing track stays on screen through the fade, so clients get a live anchor for it to keep counting.
                if let Some(from_token) = fading_from {
                    self.publish_position_anchor(state_tx, Some(from_token), None, true);
                }
                if self.pending_transition.is_none()
                    && self.phase != ApiPhase::Idle
                    && self.position_token != Some(finished.token)
                {
                    self.publish_position_anchor(
                        state_tx,
                        Some(finished.token),
                        None,
                        self.phase == ApiPhase::Playing,
                    );
                }
                if self.arm_gapless_now() {
                    self.publish(state_tx, false);
                }
                self.prefetch_next();
            }
            Some(Err(error)) if error.kind == player::engine::FailureKind::MixMissed => {
                // Not a guard: a stale miss must not fall through to the failure arm.
                let refused = self.mix_refused(finished.token);
                if refused {
                    self.publish(state_tx, false);
                }
            }
            Some(Err(error)) => {
                tracing::error!(error = %error, "playback failed");
                let (code, broken) = (engine_failure_code(error.kind), song_is_broken(error.kind));
                if self.fail_load(finished.token, code, broken, error) {
                    self.publish(state_tx, false);
                }
            }
            None => {
                // Engine-side cancellation is owned by the command that
                // cancelled it; token guards reject any late completion.
            }
        }
    }

    /// The integration that plays this track, if one does. An attached remote
    /// device keeps ownership of tracks from its own service (and local tracks
    /// if it opts into [`ExternalPlayer::handles_local`]) until detached;
    /// otherwise only a default sink (Spotify) claims tracks the engine cannot
    /// decode.
    pub(super) fn sink_for(&self, track: &Track) -> Option<crate::external::SharedExternalPlayer> {
        if let Some(ext) = self.external.as_ref() {
            match track.id.service() {
                Some(service) if ext.player.handles_service(service) => {
                    return Some(ext.player.clone());
                }
                None if ext.player.handles_local() => {
                    return Some(ext.player.clone());
                }
                _ => {}
            }
        }
        let service = track.id.service()?;
        let sink = self.sink.as_ref()?;
        sink.handles_service(service).then(|| sink.clone())
    }

    /// Hand a track to the integration. The engine stops, and what is playing
    /// comes back on the report stream rather than from a load reply -- the
    /// integration decides when it actually starts.
    fn start_external_load(
        &mut self,
        track: Track,
        sink: crate::external::SharedExternalPlayer,
    ) -> bool {
        self.error = None;
        self.cancel_load_task();
        self.pending_transition = None;
        self.model.clear_transition_round();
        if self.external.is_none() {
            self.attach_external_now(sink.clone());
        }
        self.external_load_gen = self.external_load_gen.wrapping_add(1);
        let load_gen = self.external_load_gen;
        // The same track may play again, and its next end counts too.
        if let Some(external) = self.external.as_mut() {
            external.completed_key = None;
            external.picks_queued = false;
        }
        let artwork = server::cover::track(self.sources.server.as_ref(), &track, 800)
            .map(|cover| cover.as_ref().to_string());
        let tx = self.cmd_tx.clone();
        tokio::spawn(async move {
            if let Err(error) = sink.load(&track, artwork).await {
                tracing::warn!(%error, "external playback could not start");
                let _ = tx.send(SessionCmd::ExternalLoadFailed {
                    player: sink,
                    generation: load_gen,
                    message: error.to_string(),
                });
            }
        });
        true
    }

    pub(super) fn apply_album_covers(
        &mut self,
        source: config::Source,
        covers: std::collections::HashMap<String, String>,
        preserved_tracks: std::collections::HashSet<String>,
        state_tx: &watch::Sender<PlayerState>,
    ) {
        if source != self.sources.active {
            return;
        }
        let loaded_position = self
            .pending_transition
            .as_ref()
            .map_or(self.model.current_position(), |transition| {
                transition.to_position
            });
        let mut changed = false;
        let mut loaded_changed = false;
        for position in 0..self.model.len() {
            let Some(track) = self.model.track_at_mut(position) else {
                continue;
            };
            if preserved_tracks.contains(track.id.key().as_ref()) {
                continue;
            }
            if let Some(cover) = covers.get(&track.album_id)
                && track.cover.as_ref() != Some(cover)
            {
                track.cover = Some(cover.clone());
                changed = true;
                loaded_changed |= position == loaded_position;
            }
        }
        if loaded_changed && self.external.is_none() {
            let artwork = self
                .model
                .track_at(loaded_position)
                .and_then(|track| now_playing_artwork(self.sources.server.as_ref(), track));
            if self.player.set_artwork(self.intent.token(), artwork)
                && self.pending_transition.is_none()
            {
                self.player.commit_now_playing(self.intent.token());
            }
        }
        if changed {
            self.publish(state_tx, true);
        }
    }
}

pub(super) fn now_playing_artwork(
    server: Option<&config::MusicServer>,
    track: &Track,
) -> Option<String> {
    match server::cover::locate(server, reader::CoverRef::for_track(track), 800)? {
        server::cover::Located::File(path) => Some(path.to_string_lossy().into_owned()),
        server::cover::Located::Url(url) => Some(url),
    }
}

/// How long a remote cover may take before the output is told the track without it.
const ARTWORK_WAIT: Duration = Duration::from_secs(5);

/// The bytes of a now-playing cover, a file path or a URL, for an output that serves them itself.
pub(super) async fn artwork_bytes(
    artwork: &str,
    reach: Option<&server::plugins::Reach>,
) -> Option<player::engine::Artwork> {
    let bytes = if artwork.starts_with("http://") || artwork.starts_with("https://") {
        let fetch = async {
            crate::artwork::get(&utils::http::client(), artwork, reach)
                .await
                .ok()?
                .error_for_status()
                .ok()?
                .bytes()
                .await
                .ok()
        };
        tokio::time::timeout(ARTWORK_WAIT, fetch)
            .await
            .ok()??
            .to_vec()
    } else {
        tokio::fs::read(artwork.strip_prefix("file://").unwrap_or(artwork))
            .await
            .ok()?
    };
    // A Subsonic error answer arrives as 200, and is no picture.
    let mime = image::guess_format(&bytes).ok()?.to_mime_type();
    Some(player::engine::Artwork {
        bytes: bytes.into(),
        mime,
    })
}

/// What a temp cover file is named by: a Subsonic cover's id, whose URL is signed afresh on every play, else its URL.
#[cfg(target_os = "macos")]
pub(super) fn temp_cover_key(track: &Track, url: &str) -> String {
    match reader::CoverRef::for_track(track) {
        reader::CoverRef::SubsonicItem { item_id } => format!("subsonic|{item_id}"),
        _ => url.to_string(),
    }
}

/// The app-owned cache directory for temporary cover art files.
fn temp_cover_dir() -> PathBuf {
    crate::offline_cache::default_dir().with_file_name("covers-temp")
}

/// The temp file for the cover named by `key`: a hash of it, so any key makes a file name.
fn temp_cover_path(key: &str) -> PathBuf {
    use sha2::{Digest as _, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(key.as_bytes());
    let digest = hasher.finalize();
    let mut name = String::from("kopuz_cover_");
    for byte in &digest[..12] {
        use std::fmt::Write as _;
        let _ = write!(name, "{byte:02x}");
    }
    name.push_str(".jpg");
    temp_cover_dir().join(name)
}

/// Download a cover to an app-owned cache file atomically, so repeated plays
/// of the same album reuse the file without exposing truncated writes or
/// colliding in a shared `/tmp`.
pub(super) async fn fetch_cover_to_temp(
    url: &str,
    key: &str,
    reach: Option<&server::plugins::Reach>,
) -> Option<String> {
    let path = temp_cover_path(key);

    // A file written before downloads were checked may hold an error answer; it is fetched again.
    let reusable = tokio::fs::read(&path)
        .await
        .is_ok_and(|bytes| image::guess_format(&bytes).is_ok());
    if reusable {
        return Some(path.to_string_lossy().to_string());
    }
    let fetch = async {
        let response = crate::artwork::get(&utils::http::client(), url, reach)
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        let bytes = response.bytes().await.ok()?;

        // A Subsonic error answer arrives as 200; written here it would be reused as the cover.
        image::guess_format(&bytes).is_ok().then_some(bytes)
    };
    let bytes = tokio::time::timeout(Duration::from_secs(30), fetch)
        .await
        .ok()??;
    if let Some(parent) = path.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    let staging = path.with_extension(format!("part.{}", uuid::Uuid::new_v4().simple()));
    if tokio::fs::write(&staging, &bytes).await.is_err() {
        let _ = tokio::fs::remove_file(&staging).await;
        return None;
    }
    if tokio::fs::rename(&staging, &path).await.is_err() {
        let _ = tokio::fs::remove_file(&staging).await;
        return None;
    }
    Some(path.to_string_lossy().to_string())
}

pub(super) enum ClassifiedSource {
    Factory(SourceFactory),
    Local(PathBuf),
    Cached {
        path: PathBuf,
        source: Option<server::source::ActiveSource>,
        item_id: String,
    },
    Remote {
        stream_ref: String,
        source: Option<server::source::ActiveSource>,
    },
}

pub(super) struct ClassifiedLoad {
    token: u64,
    idx: usize,
    track: Track,
    is_radio: bool,
    item_id: String,
    use_icy: bool,
    factory_override: Option<SourceFactory>,
    offline_path: Option<PathBuf>,
    mix_ahead: crate::mix_ahead::MixAhead,
    local_path: Option<PathBuf>,
    remote_ref: Option<(String, String)>,
    /// Keeps the stream's whole file in the offline cache once it has arrived.
    capture: Option<server::stream::stream_buffer::CompleteSink>,
    active_source: Option<server::source::ActiveSource>,
    offline_mode: bool,
    stream_quality: config::StreamQuality,
    artwork: Option<String>,
    transition: Transition,
    start_at: Option<Duration>,
    clear_pending_resume: bool,
    cmd_tx: mpsc::UnboundedSender<SessionCmd>,
}

impl ClassifiedLoad {
    async fn prepare(mut self) -> Result<PreparedLoad, LoadFailure> {
        let source = if let Some(factory) = self.factory_override.take() {
            ClassifiedSource::Factory(factory)
        } else if let Some(path) = self.local_path.take() {
            ClassifiedSource::Local(path)
        } else if let Some(path) = self.offline_path.take() {
            ClassifiedSource::Cached {
                path,
                source: self.active_source.clone(),
                item_id: self.item_id.clone(),
            }
        } else {
            let (stream_ref, _) = self.remote_ref.take().ok_or_else(|| LoadFailure {
                token: self.token,
                code: api::ErrorCode::Internal,
                message: "classified load has no source".to_string(),
            })?;
            ClassifiedSource::Remote {
                stream_ref,
                source: self.active_source.clone(),
            }
        };

        let buffer_progress = (!self.is_radio).then(|| {
            let tx = self.cmd_tx.clone();
            let token = self.token;
            Arc::new(move |start, end, total| {
                let _ = tx.send(SessionCmd::BufferProgress(BufferProgressEvent {
                    token,
                    start,
                    end,
                    total,
                }));
            }) as server::stream::stream_buffer::BufferProgressCallback
        });

        let icy_tx = if self.is_radio && self.use_icy {
            let (tx, mut rx) = watch::channel(server::stream::icy::IcyMeta::default());
            let cmd_tx = self.cmd_tx.clone();
            let token = self.token;
            tokio::spawn(async move {
                while rx.changed().await.is_ok() {
                    let meta = rx.borrow_and_update().clone();
                    if meta.title.trim().is_empty() {
                        continue;
                    }
                    let (artist, title) = server::stream::icy::split_artist_title(&meta.title);
                    let _ = cmd_tx.send(SessionCmd::RadioMetadata {
                        token,
                        title,
                        artist,
                    });
                }
            });
            Some(tx)
        } else {
            None
        };

        let mut duration_secs = None;
        let mut bitrate = None;
        let opened = match &source {
            ClassifiedSource::Remote {
                stream_ref,
                source: Some(source),
            } => {
                if let ResolvedStreamRef::Pending(item_id) = ResolvedStreamRef::parse(stream_ref) {
                    source
                        .open_stream(item_id, self.stream_quality, buffer_progress.clone())
                        .await
                        .map_err(|error| LoadFailure::from_source(self.token, &error))?
                } else {
                    Opened::Unopened
                }
            }
            _ => Opened::Unopened,
        };
        // A stream the source resolved while opening is not asked for again.
        let mut resolved = None;
        let source = match opened {
            Opened::Native(stream) => ClassifiedSource::Factory(Box::new(move || {
                Ok(player::decoder::from_stream(stream))
            })),
            Opened::Resolved(info) => {
                resolved = Some(info);
                source
            }
            Opened::Unopened => source,
        };
        let mut loudness_db = None;
        let factory: SourceFactory = match source {
            ClassifiedSource::Factory(factory) => factory,
            ClassifiedSource::Local(path) => Box::new(move || player::decoder::open_file(&path)),
            ClassifiedSource::Cached {
                path,
                source,
                item_id,
            } => {
                // The fallback resolve blocks on the runtime captured here;
                // this closure executes on the runtime-less decode worker.
                let rt_handle = tokio::runtime::Handle::current();
                let quality = self.stream_quality;
                let offline_mode = self.offline_mode;
                let mix_ahead = self.mix_ahead;
                Box::new(move || match player::decoder::open_file(&path) {
                    Ok(parts) => Ok(parts),
                    Err(error) => {
                        tracing::warn!(error = %error, "cached file failed to open; falling back to stream");
                        if mix_ahead.path(&item_id).as_deref() == Some(path.as_path()) {
                            mix_ahead.invalidate(&item_id);
                        }
                        if offline_mode {
                            return Err(std::io::Error::other(
                                "cached file unreadable while offline mode is enabled",
                            ));
                        }
                        let source = source.as_ref().ok_or_else(|| {
                            std::io::Error::other("no active source for cache fallback")
                        })?;
                        let opened = rt_handle
                            .block_on(source.open_stream(
                                &item_id,
                                quality,
                                buffer_progress.clone(),
                            ))
                            .map_err(source_io_error)?;
                        let info = match opened {
                            Opened::Native(stream) => {
                                return Ok(player::decoder::from_stream(stream));
                            }
                            Opened::Resolved(info) => info,
                            Opened::Unopened => rt_handle
                                .block_on(source.resolve_stream(&item_id, quality))
                                .map_err(source_io_error)?,
                        };
                        network_factory(
                            NetworkStream {
                                url: info.url,
                                format: info.format,
                                user_agent: info.user_agent,
                                guard: info.guard,
                            },
                            false,
                            None,
                            rt_handle.clone(),
                            buffer_progress.clone(),
                            None,
                        )()
                    }
                })
            }
            ClassifiedSource::Remote { stream_ref, source } => {
                let (stream_url, format, user_agent, guard) =
                    match ResolvedStreamRef::parse(&stream_ref) {
                        ResolvedStreamRef::Pending(item_id) => {
                            let source = source.ok_or_else(|| LoadFailure {
                                token: self.token,
                                code: api::ErrorCode::Internal,
                                message: "no active source for remote track".to_string(),
                            })?;
                            let info = match resolved.take() {
                                Some(info) => info,
                                None => source
                                    .resolve_stream(item_id, self.stream_quality)
                                    .await
                                    .map_err(|error| {
                                    tracing::error!(error = %error, "stream URL resolve failed");
                                    LoadFailure::from_source(self.token, &error)
                                })?,
                            };
                            duration_secs = info.duration_secs;
                            bitrate = info.bitrate;
                            loudness_db = info.loudness_db;
                            (info.url, info.format, info.user_agent, info.guard)
                        }
                        ResolvedStreamRef::SoundCloudHls(_)
                        | ResolvedStreamRef::AppleMusicFmp4(_) => (stream_ref, None, None, None),
                        ResolvedStreamRef::Direct(_) => {
                            // A source's own station stays on its plugin's hosts.
                            let guard = source
                                .filter(|_| {
                                    self.is_radio && crate::radio::from_source(&self.item_id)
                                })
                                .and_then(|source| source.stream_guard());
                            (stream_ref, None, None, guard)
                        }
                    };

                // The factory runs on the decode worker (no runtime), so hand
                // every blocking stream/decrypt path this task's handle.
                let rt_handle = tokio::runtime::Handle::current();
                network_factory(
                    NetworkStream {
                        url: stream_url,
                        format,
                        user_agent,
                        guard,
                    },
                    self.is_radio,
                    icy_tx,
                    rt_handle,
                    buffer_progress,
                    self.capture.take(),
                )
            }
        };

        if let Some(duration) = duration_secs.filter(|duration| *duration > 0) {
            self.track.duration = duration;
        }
        if let Some(bits_per_second) = bitrate {
            self.track.bitrate = (bits_per_second / 1000) as u16;
        }
        if let Some(loudness) = loudness_db {
            self.track.replay_gain.loudness_db = Some(loudness);
        }

        Ok(PreparedLoad {
            token: self.token,
            idx: self.idx,
            track: self.track,
            factory,
            artwork: self.artwork,
            transition: self.transition,
            start_at: self.start_at,
            clear_pending_resume: self.clear_pending_resume,
            duration_secs,
            bitrate,
        })
    }
}

pub(super) struct PreparedLoad {
    token: u64,
    idx: usize,
    track: Track,
    factory: SourceFactory,
    artwork: Option<String>,
    transition: Transition,
    start_at: Option<Duration>,
    clear_pending_resume: bool,
    duration_secs: Option<u64>,
    bitrate: Option<u32>,
}

pub(super) struct LoadFailure {
    token: u64,
    code: api::ErrorCode,
    message: String,
}

impl LoadFailure {
    fn from_source(token: u64, error: &server::source::SourceError) -> Self {
        Self {
            token,
            code: crate::sources::source_error_code(error),
            message: error.to_string(),
        }
    }
}

/// A source's failure inside a stream factory, as the I/O error the engine tells an unreachable host by.
fn source_io_error(error: server::source::SourceError) -> std::io::Error {
    use server::source::{Refusal, SourceError};
    match error {
        SourceError::Connectivity | SourceError::Refused(Refusal::Network, _) => {
            std::io::Error::new(std::io::ErrorKind::NotConnected, error.to_string())
        }
        other => std::io::Error::other(other.to_string()),
    }
}

/// The error code a failure from the engine is shown under.
pub(super) fn engine_failure_code(kind: player::engine::FailureKind) -> api::ErrorCode {
    match kind {
        player::engine::FailureKind::Unreachable => api::ErrorCode::SourceUnreachable,
        player::engine::FailureKind::NotFound => api::ErrorCode::NotFound,
        player::engine::FailureKind::MixMissed
        | player::engine::FailureKind::Undecodable
        | player::engine::FailureKind::Other => api::ErrorCode::Internal,
    }
}

/// Whether the failure is the song's own, so another song may well play.
pub(super) fn song_is_broken(kind: player::engine::FailureKind) -> bool {
    use player::engine::FailureKind;
    matches!(kind, FailureKind::NotFound | FailureKind::Undecodable)
}

pub(super) struct LoadFinished {
    token: u64,
    result: Option<Result<player::engine::LoadOutcome, player::engine::Failure>>,
    clear_pending_resume: bool,
}

#[cfg(test)]
mod tests {
    use super::{artwork_bytes, fetch_cover_to_temp, temp_cover_path};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Answers every request with 200 and `body`, as Subsonic does for a bad cover id.
    async fn serve(body: &'static str) -> String {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address");
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = vec![0u8; 4096];
                let _ = stream.read(&mut request).await;
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes()).await;
            }
        });
        format!("http://{address}/cover")
    }

    #[tokio::test]
    async fn an_error_answer_is_no_cover_file() {
        let url = serve(r#"{"subsonic-response":{"status":"failed"}}"#).await;
        let key = format!("error-answer-{url}");

        assert_eq!(fetch_cover_to_temp(&url, &key, None).await, None);
    }

    #[tokio::test]
    async fn now_playing_artwork_is_read_from_a_file_or_fetched_and_must_be_a_picture() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        let path =
            std::env::temp_dir().join(format!("kopuz-artwork-bytes-{}.png", std::process::id()));
        std::fs::write(&path, &png).unwrap();
        let read = artwork_bytes(&path.to_string_lossy(), None).await;
        let _ = std::fs::remove_file(&path);
        let read = read.expect("a cover file is read");
        assert_eq!(read.mime, "image/png");
        assert_eq!(&*read.bytes, &png[..]);

        let url = serve(r#"{"subsonic-response":{"status":"failed"}}"#).await;
        assert_eq!(artwork_bytes(&url, None).await, None);
        assert_eq!(artwork_bytes("/no/such/cover.jpg", None).await, None);
    }

    #[tokio::test]
    async fn an_error_answer_written_before_the_check_is_not_reused() {
        let url = serve(r#"{"subsonic-response":{"status":"failed"}}"#).await;
        let key = format!("stale-error-{url}");
        let path = temp_cover_path(&key);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, br#"{"subsonic-response":{"status":"failed"}}"#).unwrap();

        let fetched = fetch_cover_to_temp(&url, &key, None).await;
        let _ = std::fs::remove_file(&path);
        assert_eq!(fetched, None);
    }
}
