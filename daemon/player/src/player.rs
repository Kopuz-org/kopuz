//! Public playback handle.
//!
//! `Player` is a thin façade over the engine actor (`crate::engine`): methods
//! send serialized commands; reads come from the actor's lock-free
//! `EngineStatus` snapshot. No audio state lives on the caller's thread.

use std::sync::Arc;
use std::time::Duration;

use config::{ChannelMode, EqualizerSettings, ReplayGainInfo, ReplayGainSettings};

use crate::engine::{
    ActorMsg, AudioSink, Command, CpalSink, DeckMix, EngineHandle, EngineStatus, Event,
    IncomingMix, LeadingSilence, LoadReply, LoadRequest, Phase, SinkEvent, SourceFactory,
    Transition,
};
#[cfg(any(
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_os = "android"
))]
use crate::systemint;

pub struct NowPlayingMeta {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Duration,
    pub artwork: Option<String>,
}

#[derive(Debug)]
pub enum PlayerInitError {
    NoOutputDevice,
    OutputStream(cpal::Error),
    EngineThread(std::io::Error),
}

impl std::fmt::Display for PlayerInitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoOutputDevice => f.write_str("no output device available"),
            Self::OutputStream(e) => write!(f, "output stream error: {e}"),
            Self::EngineThread(e) => write!(f, "failed to spawn player engine thread: {e}"),
        }
    }
}

impl std::error::Error for PlayerInitError {}

/// Everything the engine needs to start playing a new source.
pub struct LoadArgs {
    /// Caller-chosen monotonic token; every engine event and the reply are
    /// correlated to it (the controller uses its play generation).
    pub token: u64,
    pub factory: SourceFactory,
    pub meta: NowPlayingMeta,
    pub transition: Transition,
    pub leading_silence: LeadingSilence,
    pub start_at: Option<Duration>,
    /// The queue is walking an album; see [`LoadRequest::album_context`].
    pub album_context: bool,
    /// See [`LoadRequest::service_replay_gain`].
    pub service_replay_gain: ReplayGainInfo,
    /// See [`LoadRequest::mix`].
    pub mix: Option<IncomingMix>,
    /// Resolves once the source is playing or failed; dropped on cancellation.
    pub reply: Option<LoadReply>,
}

pub struct Player {
    engine: EngineHandle,
    now_playing: Option<NowPlayingMeta>,
    metadata_token: Option<u64>,
    incoming: Option<(u64, NowPlayingMeta)>,
    /// The rate last asked for, as f32 bits: the engine applies it asynchronously, so the
    /// status snapshot can still hold the old one when the OS display is told.
    speed: std::sync::atomic::AtomicU32,
}

impl Player {
    fn from_engine(engine: EngineHandle) -> Self {
        Self {
            engine,
            now_playing: None,
            metadata_token: None,
            incoming: None,
            speed: std::sync::atomic::AtomicU32::new(1.0_f32.to_bits()),
        }
    }

    pub fn try_new() -> Result<Self, PlayerInitError> {
        Self::try_new_on(None, false)
    }

    /// Open on the cpal device `output_device` names, or the system default when it is `None` or gone; `exclusive` holds its hardware path alone.
    pub fn try_new_on(
        output_device: Option<String>,
        exclusive: bool,
    ) -> Result<Self, PlayerInitError> {
        // Android initialises the JNI media session + classloader cache here; the desktop
        // platforms set up their system integration from the app entry point instead.
        #[cfg(target_os = "android")]
        systemint::init();

        let engine = EngineHandle::spawn(move |tx| {
            let tx = tx.clone();
            CpalSink::try_new(output_device, exclusive, move |event| {
                let msg = match event {
                    SinkEvent::DeviceLost => ActorMsg::DeviceError { device_lost: true },
                    SinkEvent::StreamStalled => ActorMsg::DeviceError { device_lost: false },
                    SinkEvent::DefaultDeviceChanged => ActorMsg::DefaultDeviceChanged,
                    SinkEvent::Rerouted => ActorMsg::Rerouted,
                };
                let _ = tx.send(msg);
            })
            .map(|sink| Box::new(sink) as Box<dyn AudioSink>)
        })?;

        Ok(Self::from_engine(engine))
    }

    /// Start a player around an injected sink. Daemon and engine tests use
    /// this to run the real actor/decoder state machine without requiring an
    /// output device.
    pub fn try_with_sink(sink: Box<dyn AudioSink>) -> Result<Self, PlayerInitError> {
        EngineHandle::spawn(move |_| Ok(sink)).map(Self::from_engine)
    }

    pub fn new() -> Self {
        Self::try_new().expect("failed to initialize audio player")
    }

    /// What the output plays; see [`crate::meter`].
    pub fn audio_meter(&self) -> std::sync::Arc<crate::meter::AudioMeter> {
        self.engine.meter()
    }

    /// Lock-free PCM tap for audio visualizers; see [`crate::spectrum`].
    pub fn audio_spectrum(&self) -> std::sync::Arc<crate::spectrum::AudioSpectrum> {
        self.engine.spectrum()
    }

    /// Subscribe to the engine's event stream. Multiple subscribers are
    /// supported — each receives every event; a subscriber whose receiver is
    /// dropped is pruned on the next emit.
    pub fn subscribe(&self) -> tokio::sync::mpsc::UnboundedReceiver<Event> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        self.engine.send(Command::Subscribe(tx));
        rx
    }

    /// Start loading a new source. Fire-and-forget: the source is built and
    /// probed on an engine worker thread; completion arrives through
    /// `args.reply` and the event stream. The OS now-playing display switches
    /// immediately, consistent with the UI hydrating before the load resolves.
    #[tracing::instrument(name = "player.load", skip_all, fields(title = %args.meta.title))]
    pub fn load(&mut self, args: LoadArgs) {
        let LoadArgs {
            token,
            factory,
            meta,
            transition,
            leading_silence,
            start_at,
            album_context,
            service_replay_gain,
            mix,
            reply,
        } = args;
        self.engine.send(Command::Load(LoadRequest {
            token,
            factory,
            duration: meta.duration,
            transition,
            leading_silence,
            start_at,
            album_context,
            service_replay_gain,
            mix,
            reply,
        }));
        // Push the OS now-playing display now only for an immediate switch (the
        // UI hydrates to the new track at the same time). A crossfade or gapless
        // switch keeps showing the outgoing track until the engine switches, so
        // its metadata is pushed then, via `commit_now_playing`.
        if matches!(transition, Transition::Immediate) {
            self.now_playing = Some(meta);
            self.metadata_token = Some(token);
            self.incoming = None;
            self.push_now_playing(start_at.unwrap_or(Duration::ZERO), true);
        } else {
            self.incoming = Some((token, meta));
        }
    }

    pub fn commit_now_playing(&mut self, token: u64) {
        if let Some((_, meta)) = self.incoming.take_if(|(incoming, _)| *incoming == token) {
            self.now_playing = Some(meta);
            self.metadata_token = Some(token);
        }
        self.update_now_playing_system();
    }

    /// Plan session `token`'s outgoing deck; see [`Command::PlanOutgoing`].
    pub fn plan_outgoing(&self, token: u64, at: Duration, mix: DeckMix) {
        self.engine.send(Command::PlanOutgoing { token, at, mix });
    }

    /// Drop session `token`'s plan before its mix begins.
    pub fn cancel_plan(&self, token: u64) {
        self.engine.send(Command::CancelPlan { token });
    }

    /// Drop a load that is still resolving without touching live playback.
    pub fn cancel_pending_load(&self) {
        self.engine.send(Command::CancelPending);
    }

    pub fn pause(&self) {
        self.engine.send(Command::Pause);
        self.push_now_playing(self.get_position(), false);
    }

    pub fn play_resume(&self) {
        self.engine.send(Command::Resume);
        self.push_now_playing(self.get_position(), true);
    }

    fn clamp_seek(&self, time: Duration) -> Duration {
        const END_GUARD: Duration = Duration::from_millis(2000);
        match &self.now_playing {
            Some(meta) if meta.duration > END_GUARD => time.min(meta.duration - END_GUARD),
            Some(meta) if !meta.duration.is_zero() => time.min(meta.duration),
            _ => time,
        }
    }

    pub fn seek(&self, time: Duration) {
        let time = self.clamp_seek(time);
        self.engine.send(Command::Seek {
            position: time,
            token: None,
        });
        self.push_now_playing(time, !self.is_paused());
    }

    pub fn is_paused(&self) -> bool {
        self.status().paused
    }

    pub fn can_resume(&self) -> bool {
        matches!(self.status().phase, Phase::Playing | Phase::Paused)
    }

    pub fn is_seekable(&self) -> bool {
        self.status().seekable
    }

    pub fn stop(&mut self) {
        self.engine.send(Command::Stop { pause_device: true });
        self.engine.send(Command::ClearNowPlaying);
        self.now_playing = None;
        self.metadata_token = None;
        self.incoming = None;
        // Tear down the Android foreground service + media notification so the OS can
        // reclaim the process; otherwise the dismissed-notification state lingers.
        #[cfg(target_os = "android")]
        systemint::stop_session();
    }

    pub fn stop_for_transition(&self) {
        self.engine.send(Command::Stop {
            pause_device: false,
        });
    }

    pub fn set_volume(&self, volume: f32) {
        self.engine.send(Command::SetVolume(volume));
    }

    pub fn set_speed(&self, speed: f32) {
        if !speed.is_finite() {
            return;
        }
        let speed = speed.clamp(0.5, 2.0);
        self.engine.send(Command::SetSpeed(speed));
        self.speed
            .store(speed.to_bits(), std::sync::atomic::Ordering::Relaxed);
        self.update_now_playing_system();
    }

    pub fn set_channel_mode(&self, mode: ChannelMode) {
        self.engine.send(Command::SetChannelMode(mode));
    }

    pub fn set_equalizer(&self, settings: EqualizerSettings) {
        self.engine.send(Command::SetEqualizer(settings));
    }

    /// Takes effect on the playing track too, not just the next one.
    pub fn set_replay_gain(&self, settings: ReplayGainSettings) {
        self.engine.send(Command::SetReplayGain(settings));
    }

    /// Refresh the queue context without reloading a playing or probing track.
    pub fn set_album_context(&self, token: u64, album_context: bool) {
        self.engine.send(Command::SetAlbumContext {
            token,
            album_context,
        });
    }

    /// Whether playback keeps going or holds paused after migrating to a new
    /// output device.
    pub fn set_device_change_behavior(&self, behavior: config::DeviceChangeBehavior) {
        self.engine.send(Command::SetDeviceChangeBehavior(behavior));
    }

    /// Whether the output stream follows the device's default sample rate
    /// (resampling every source) or reopens at each track's native rate.
    pub fn set_sample_rate_mode(&self, mode: config::SampleRateMode) {
        self.engine.send(Command::SetSampleRateMode(mode));
    }

    /// Move output to another device now, or back to the system default with `None`.
    pub fn set_output_device(&self, device: Option<String>) {
        self.engine.send(Command::SetOutputDevice(device));
    }

    /// The link a target sink is built with, before it is handed over by [`Self::play_on`].
    pub fn target_link(&self) -> crate::engine::TargetLink {
        self.engine.target_link()
    }

    /// Send the output to a target away from this machine; it reports its loss through `link`.
    pub fn play_on(
        &self,
        link: &crate::engine::TargetLink,
        sink: Box<dyn crate::engine::AudioSink>,
    ) {
        self.engine.send(Command::PlayOn {
            target: link.clone(),
            sink,
        });
    }

    pub fn play_here(&self) {
        self.engine.send(Command::PlayHere);
    }

    /// The track the OS display shows: the audible one, switched at a crossfade or gapless boundary.
    pub fn now_playing(&self) -> Option<&NowPlayingMeta> {
        self.now_playing.as_ref()
    }

    /// Whether a target sink holds the output, the only kind that shows now-playing artwork itself.
    pub fn on_target(&self) -> bool {
        self.status().on_target()
    }

    /// Tell the output what is audible; see [`crate::engine::AudioSink::now_playing`].
    pub fn set_now_playing(&self, info: crate::engine::NowPlaying) {
        self.engine.send(Command::NowPlaying(info));
    }

    /// Hold the chosen ALSA device's hardware path alone at each track's rate, or share it again.
    pub fn set_exclusive_output(&self, exclusive: bool) {
        self.engine.send(Command::SetExclusiveOutput(exclusive));
    }

    pub fn update_metadata(&mut self, token: u64, mut meta: NowPlayingMeta) {
        if let Some((_, incoming)) = self
            .incoming
            .as_mut()
            .filter(|(incoming, _)| *incoming == token)
        {
            if meta.duration.is_zero() && !incoming.duration.is_zero() {
                meta.duration = incoming.duration;
            }
            *incoming = meta;
            return;
        }
        if self.metadata_token != Some(token) {
            return;
        }
        // Artwork can arrive after the engine switches, so keep its duration untouched.
        if meta.duration.is_zero()
            && let Some(existing) = &self.now_playing
            && !existing.duration.is_zero()
        {
            meta.duration = existing.duration;
        }
        self.now_playing = Some(meta);
        self.update_now_playing_system();
    }

    /// Fill in a decoded duration when the track's listing had none.
    pub fn set_duration(&mut self, token: u64, duration: Duration) {
        if duration.is_zero() {
            return;
        }
        if let Some((_, incoming)) = self
            .incoming
            .as_mut()
            .filter(|(incoming, _)| *incoming == token)
        {
            if incoming.duration.is_zero() {
                incoming.duration = duration;
            }
            return;
        }
        if self.metadata_token != Some(token) {
            return;
        }
        if let Some(meta) = &mut self.now_playing
            && meta.duration.is_zero()
        {
            meta.duration = duration;
            self.update_now_playing_system();
        }
    }

    /// Update stored artwork; `commit_now_playing` publishes it when the track is visible.
    pub fn set_artwork(&mut self, token: u64, artwork: Option<String>) -> bool {
        if let Some((_, meta)) = self
            .incoming
            .as_mut()
            .filter(|(incoming, _)| *incoming == token)
        {
            meta.artwork = artwork;
            return true;
        }
        if self.metadata_token != Some(token) {
            return false;
        }
        if let Some(meta) = &mut self.now_playing {
            meta.artwork = artwork;
            return true;
        }
        false
    }

    pub fn get_position(&self) -> Duration {
        self.status().position()
    }

    /// How far the position clock runs ahead of the speakers.
    pub fn output_latency(&self) -> Duration {
        self.status().output_latency()
    }

    /// The device audio goes to now; [`crate::engine::Event::OutputChanged`] marks a move.
    pub fn output_route(&self) -> Option<crate::output::OutputRoute> {
        self.status().output().cloned()
    }

    /// The outgoing (fading) session's live position during a crossfade, if one
    /// is in progress. Lets the UI show the track it is still displaying.
    pub fn fading_position(&self) -> Option<Duration> {
        self.status().fading_position()
    }

    /// The engine's current session token (the last session's if idle).
    pub fn session_token(&self) -> u64 {
        self.status().token
    }

    /// Seek a specific session; the engine ignores it if a completed crossfade
    /// has since promoted a different one.
    pub fn seek_for_session(&self, time: Duration, token: u64) {
        let matches = self.metadata_token == Some(token);
        let time = if matches { self.clamp_seek(time) } else { time };
        self.engine.send(Command::Seek {
            position: time,
            token: Some(token),
        });
        if matches {
            self.push_now_playing(time, !self.is_paused());
        }
    }

    fn status(&self) -> Arc<EngineStatus> {
        self.engine.status()
    }

    fn update_now_playing_system(&self) {
        self.push_now_playing(self.get_position(), !self.is_paused());
    }

    /// Position/playing are passed explicitly: right after a command the status
    /// snapshot may not reflect it yet, and the OS display should show intent.
    fn push_now_playing(&self, position: Duration, playing: bool) {
        #[cfg(any(
            target_os = "macos",
            target_os = "linux",
            target_os = "windows",
            target_os = "android"
        ))]
        if let Some(meta) = &self.now_playing {
            let speed = f32::from_bits(self.speed.load(std::sync::atomic::Ordering::Relaxed));
            systemint::update_now_playing(
                &meta.title,
                &meta.artist,
                &meta.album,
                meta.duration.as_secs_f64(),
                position.as_secs_f64(),
                playing,
                speed,
                meta.artwork.as_deref(),
            );
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "linux",
            target_os = "windows",
            target_os = "android"
        )))]
        let _ = (position, playing);
    }
}

impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn delayed_artwork_only_updates_the_metadata_owned_by_its_load() {
        let mut player = Player::try_with_sink(Box::new(crate::engine::NullSink::new())).unwrap();
        let load = |token| LoadArgs {
            token,
            factory: Box::new(|| Err(std::io::Error::other("no audio needed"))),
            meta: NowPlayingMeta {
                title: format!("Track {token}"),
                artist: String::new(),
                album: String::new(),
                duration: Duration::from_secs(60),
                artwork: None,
            },
            transition: Transition::Crossfade(Duration::from_secs(2)),
            leading_silence: LeadingSilence::Keep,
            start_at: None,
            album_context: false,
            service_replay_gain: ReplayGainInfo::default(),
            mix: None,
            reply: None,
        };
        let mut first = load(1);
        first.transition = Transition::Immediate;
        player.load(first);
        assert!(!player.set_artwork(2, Some("/cache/incoming.jpg".into())));
        assert!(player.now_playing.as_ref().unwrap().artwork.is_none());
        player.load(load(2));
        assert!(player.set_artwork(2, Some("/cache/incoming.jpg".into())));
        assert!(player.set_artwork(1, Some("/cache/outgoing.jpg".into())));
        for (token, artwork) in [(1, "/cache/outgoing.jpg"), (2, "/cache/incoming.jpg")] {
            let mut fetched = load(token).meta;
            fetched.artwork = Some(artwork.into());
            player.update_metadata(token, fetched);
        }
        let outgoing = player.now_playing.as_ref().unwrap();
        assert_eq!(outgoing.title, "Track 1");
        assert_eq!(outgoing.artwork.as_deref(), Some("/cache/outgoing.jpg"));
        player.commit_now_playing(2);
        assert!(!player.set_artwork(1, Some("/cache/stale.jpg".into())));
        player.update_metadata(1, load(1).meta);
        let current = player.now_playing.as_ref().unwrap();
        assert_eq!(current.title, "Track 2");
        assert_eq!(current.artwork.as_deref(), Some("/cache/incoming.jpg"));
        player.stop();
        assert!(!player.set_artwork(2, Some("/cache/incoming.jpg".into())));
    }
}
