use super::*;

impl Session {
    /// Two players cannot both be playing: ours stops before the integration
    /// starts, and what it plays arrives on its report stream.
    pub(super) fn attach_external_now(&mut self, player: crate::external::SharedExternalPlayer) {
        self.stop_playback();
        self.external = Some(ExternalState {
            player,
            device: None,
            track: None,
            artwork: None,
            completed_key: None,
        });
        // An integration starts at its own level, so it learns ours (and a mute) as it takes over.
        self.dispatch_external(PlayerCommand::SetVolume {
            volume: self.output_volume(),
        });
    }

    /// Hand playback back to the engine: the integration is told to stop, and
    /// the caller is about to load into the engine instead.
    pub(super) fn release_external(&mut self) {
        let Some(external) = self.external.take() else {
            return;
        };
        self.last_recent_key = None;
        let player = external.player;
        tokio::spawn(async move {
            if let Err(error) = player.stop().await {
                tracing::warn!(%error, "external playback would not stop");
            }
        });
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
        // The stop is async on the engine thread; mark it released so an immediate Play loads instead of adopting the old token.
        self.engine_released = true;
        self.phase = ApiPhase::Idle;
        self.buffered.clear();
        self.position = Some(PositionAnchor {
            ms: 0,
            at_ms: self.now_ms(),
            playing: false,
        });
        self.position_token = Some(0);
    }

    /// Fold an integration's report into the same state the engine would have
    /// produced: player state, recents, listen counts, scrobbles, OS widget.
    pub(super) fn apply_external_report(
        &mut self,
        report: crate::external::ExternalReport,
        state_tx: &watch::Sender<PlayerState>,
    ) {
        let Some(external) = self.external.as_mut() else {
            return;
        };
        if !external.player.accepts_report(report.route) {
            return;
        }
        external.device = report.device;
        // The tab reports only what its SDK knows (no album id, sometimes no art); when it is the track kopuz queued, show the library's row.
        let reported = report.track.map(|track| match self.model.current_track() {
            Some(queued) if queued.id.uid() == track.id.uid() => queued.clone(),
            _ => track,
        });
        let changed = reported.as_ref().map(|track| track.id.uid())
            != external.track.as_ref().map(|track| track.id.uid());
        let mut committed = None;
        if changed {
            external.completed_key = None;
            external.artwork = None;
            external.track = reported;
            self.last_recent_key = None;
            match self.external.as_ref().and_then(|it| it.track.clone()) {
                Some(track) => {
                    let token = self.allocate_token();
                    self.set_intent(PlaybackIntent::Committed { token });
                    self.record_recent_track(track.clone());
                    committed = Some((track, token));
                }
                None => self.set_intent(PlaybackIntent::Stopped),
            }
            self.fetch_external_artwork(report.cover_url);
        }

        let playing_track = self.external.as_ref().and_then(|it| it.track.clone());
        self.phase = match (&playing_track, report.playing) {
            (None, _) => ApiPhase::Idle,
            (Some(_), true) => ApiPhase::Playing,
            (Some(_), false) => ApiPhase::Paused,
        };
        self.position = playing_track.as_ref().map(|_| PositionAnchor {
            ms: report.position_ms,
            at_ms: self.now_ms(),
            playing: report.playing,
        });
        self.position_token = playing_track.as_ref().map(|_| self.current_token);

        if report.completed
            && let Some(track) = playing_track
            && self
                .external
                .as_ref()
                .is_some_and(|it| it.completed_key.as_deref() != Some(track.id.uid().as_str()))
        {
            if let Some(external) = self.external.as_mut() {
                external.completed_key = Some(track.id.uid());
            }
            // The queue is kopuz's, so its end-of-track is kopuz's too: the
            // next item may be another Spotify track or a local file, and
            // either way the load path decides who plays it.
            if let Err(error) = self.play_next(false, state_tx) {
                tracing::warn!(%error, "advancing after an external track failed");
            }
        }
        self.push_external_now_playing();
        self.publish(state_tx, false);
        if let Some((track, token)) = committed {
            self.track_committed(track, token);
        }
    }

    /// The OS widgets want a local file, not a URL, so the cover is fetched in
    /// the background and the metadata re-pushed when it lands.
    pub(super) fn fetch_external_artwork(&self, cover_url: Option<String>) {
        let Some(url) = cover_url.filter(|url| url.starts_with("http")) else {
            return;
        };
        let tx = self.cmd_tx.clone();
        let reach = self
            .sources
            .server
            .as_ref()
            .and_then(server::plugins::Reach::of_installed);
        tokio::spawn(async move {
            if let Some(path) = load::fetch_cover_to_temp(&url, &url, reach.as_ref()).await {
                let _ = tx.send(SessionCmd::ExternalArtworkFetched(path));
            }
        });
    }

    /// Drive the OS media widget for external playback. Engine playback pushes
    /// from `Player::push_now_playing`, which is silent while the engine is
    /// stopped, so the daemon feeds it from the report instead -- a frontend
    /// never reaches for the system integration itself.
    pub(super) fn push_external_now_playing(&self) {
        let Some(track) = self.external.as_ref().and_then(|it| it.track.as_ref()) else {
            player::systemint::update_now_playing("", "", "", 0.0, 0.0, false, 1.0, None);
            return;
        };
        let artwork = self.external.as_ref().and_then(|it| it.artwork.clone());
        player::systemint::update_now_playing(
            &track.title,
            &track.artist,
            &track.album,
            track.duration as f64,
            self.position
                .map(|anchor| anchor.ms as f64 / 1000.0)
                .unwrap_or_default(),
            self.phase == ApiPhase::Playing,
            1.0,
            artwork.as_deref(),
        );
    }

    /// Send a transport command to the integration that owns playback. The
    /// call is a network round-trip, so it runs off the actor loop; the answer
    /// comes back as the integration's next report.
    pub(super) fn dispatch_external(&self, command: PlayerCommand) {
        let Some(player) = self.external.as_ref().map(|it| it.player.clone()) else {
            return;
        };
        tokio::spawn(async move {
            let result = match command {
                PlayerCommand::Play => player.resume().await,
                PlayerCommand::Pause => player.pause().await,
                PlayerCommand::Stop => player.stop().await,
                PlayerCommand::Next => player.next().await,
                PlayerCommand::Previous => player.previous().await,
                PlayerCommand::Seek { position_ms } => player.seek(position_ms).await,
                PlayerCommand::SetVolume { volume } => player.set_volume(volume).await,
                PlayerCommand::Toggle
                | PlayerCommand::SetMuted { .. }
                | PlayerCommand::SetSpeed { .. }
                | PlayerCommand::SetMode { .. }
                | PlayerCommand::SetVersion { .. } => Ok(()),
            };
            if let Err(error) = result {
                tracing::warn!(%error, "external playback command failed");
            }
        });
    }

    /// A new level also unmutes.
    pub(super) fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        self.muted = false;
    }

    pub(super) fn output_volume(&self) -> f32 {
        match self.muted {
            true => 0.0,
            false => self.volume,
        }
    }
}
