//! Single-owner playback engine.
//!
//! A dedicated actor thread owns the output stream, the decode workers and all
//! session state. Callers talk to it exclusively through serialized [`Command`]s
//! tagged with a caller-supplied `token`; the engine answers with token-tagged
//! [`Event`]s and a lock-free [`EngineStatus`] snapshot. The real-time audio
//! callback owns its own state and never takes a lock (see `rt.rs`).

mod actor;
mod coreaudio_exclusive;
mod deck;
mod filter;
mod mix;
mod resample;
mod rt;
mod sink;
#[cfg(test)]
mod tests;
mod wasapi_exclusive;
mod worker;

pub(crate) use actor::ActorMsg;
pub use actor::EngineHandle;
pub(crate) use mix::MixDrift;
pub use mix::{DeckMix, IncomingMix, MixCurves, MixError, MixFilters};
pub use sink::{
    AudioSink, CallbackOutput, CpalSink, DataCallback, DataCallbackFactory, FreezeResult, NullSink,
    SinkConfig, SinkEvent,
};

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use config::{ChannelMode, EqualizerSettings, ReplayGainInfo, ReplayGainSettings};
use symphonia::core::formats::probe::Hint;

#[cfg(target_os = "android")]
pub(crate) static DUCKING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Builds the media source on the decode worker thread, so slow constructions
/// (HTTP buffering, HLS assembly) never block the actor or an async executor.
pub type SourceFactory = Box<
    dyn FnOnce() -> std::io::Result<(Box<dyn symphonia::core::io::MediaSource>, Hint)>
        + Send
        + 'static,
>;

/// What a failed load or stream comes down to for whoever shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// The media's host did not answer.
    Unreachable,
    /// The media is not where its track says.
    NotFound,
    /// The load carried an `IncomingMix` the outgoing session could not
    /// play; nothing started.
    MixMissed,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: FailureKind,
    pub message: String,
}

impl Failure {
    /// A source that could not be opened, kept apart by what the I/O error says about it.
    pub fn opening(error: &std::io::Error) -> Self {
        use std::io::ErrorKind;
        let kind = match error.kind() {
            ErrorKind::NotFound => FailureKind::NotFound,
            ErrorKind::ConnectionRefused
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::NotConnected
            | ErrorKind::TimedOut
            | ErrorKind::HostUnreachable
            | ErrorKind::NetworkUnreachable => FailureKind::Unreachable,
            _ => FailureKind::Other,
        };
        Self {
            kind,
            message: format!("failed to open source: {error}"),
        }
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self {
            kind: FailureKind::Other,
            message,
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transition {
    Immediate,
    Crossfade(Duration),
    /// Start on the sample after the current session's last one.
    Gapless,
}

/// Whether a track that starts through a crossfade drops the dead air at its
/// head, so the fade-in carries music. Ignored when the load does not crossfade.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LeadingSilence {
    #[default]
    Keep,
    Trim,
}

/// Peak level (-50 dBFS) under which audio counts as silence.
pub(crate) const SILENCE_PEAK: f32 = 0.003_162_278;
/// How long a session must stay under `SILENCE_PEAK` to emit `Event::Silent`.
pub(crate) const SILENCE_MIN_SPAN: Duration = Duration::from_millis(1500);
/// The most leading silence `LeadingSilence::Trim` drops.
pub(crate) const LEADING_SILENCE_CAP: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Idle,
    Playing,
    Paused,
    Ended,
}

/// What actually happened when a load started playing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadOutcome {
    /// False when a requested crossfade fell back to an immediate switch
    /// (config mismatch, idle/drained outgoing session, or paused).
    pub crossfaded: bool,
    /// Audible on `TrackSwitched`. False when it fell back to an immediate switch
    /// because nothing was left to play first.
    pub gapless: bool,
    /// The load's `IncomingMix` plays against the outgoing session's planned
    /// mix. `crossfaded` is set too: the outgoing session fades out the same way.
    pub mixed: bool,
}

/// Resolved once the source is playing (`Ok`) or failed to load (`Err`).
/// Dropped without a send when the load is cancelled (superseded, stopped,
/// shutdown) — cancellation is not an error.
pub type LoadReply = tokio::sync::oneshot::Sender<Result<LoadOutcome, Failure>>;

pub struct LoadRequest {
    pub token: u64,
    pub factory: SourceFactory,
    pub duration: Duration,
    pub transition: Transition,
    pub leading_silence: LeadingSilence,
    pub start_at: Option<Duration>,
    /// The queue is walking an album, so `ReplayGainMode::Auto` levels this
    /// track by its album gain instead of its own.
    pub album_context: bool,
    /// ReplayGain the media server reported for this track. The stream's own
    /// tags win where it has them; this is what a transcoded stream, whose
    /// tags the server dropped, falls back to.
    pub service_replay_gain: ReplayGainInfo,
    /// The incoming deck of a planned mix. Played only when `from_token` is
    /// the current session with a `PlanOutgoing` still armed; otherwise the
    /// load fails with `FailureKind::MixMissed` and the plan is dropped.
    pub mix: Option<IncomingMix>,
    pub reply: Option<LoadReply>,
}

pub enum Command {
    Load(LoadRequest),
    /// Drop a probing load and a queued gapless session; the live one is untouched.
    CancelPending,
    /// Seek the visible session. `token`, when set, is the session the caller
    /// believes is visible; the engine drops the seek if a crossfade has since
    /// promoted a different session, so a scrub can't land on the wrong track.
    Seek {
        position: Duration,
        token: Option<u64>,
    },
    /// Play `mix` as session `token`'s outgoing deck from its source time `at`;
    /// the session ends when the mix does. A load carrying an `IncomingMix`
    /// from this token enters on the same output frame. `Event::MixMissed`
    /// reports a plan that will not play.
    PlanOutgoing {
        token: u64,
        at: Duration,
        mix: DeckMix,
    },
    /// Drops session `token`'s plan while its mix has not started, so the
    /// track plays to its end.
    CancelPlan {
        token: u64,
    },
    Pause,
    Resume,
    Stop {
        pause_device: bool,
    },
    SetVolume(f32),
    SetSpeed(f32),
    SetChannelMode(ChannelMode),
    SetEqualizer(EqualizerSettings),
    SetReplayGain(ReplayGainSettings),
    SetAlbumContext {
        token: u64,
        album_context: bool,
    },
    SetDeviceChangeBehavior(config::DeviceChangeBehavior),
    SetSampleRateMode(config::SampleRateMode),
    /// Fixed output sample rate in Hz used when `SampleRateMode::Fixed` is active.
    SetFixedSampleRate(u32),
    /// Preferred output buffer size in frames (`0` = automatic).
    SetAudioBufferFrames(u32),
    /// Milliseconds of silence a cold or re-clocked device gets before the music.
    SetDeviceWarmupMs(u32),
    /// Move output to this cpal device id (`None`: the system default), rebuilding a live stream there.
    SetOutputDevice(Option<String>),
    /// Hold the chosen device's hardware path alone at each track's rate, rebuilding a live stream.
    SetExclusiveOutput(bool),
    /// Play into `sink`, a target away from this machine, until `PlayHere` or the target reports itself lost.
    PlayOn {
        target: TargetLink,
        sink: Box<dyn AudioSink>,
    },
    /// Bring the output back to this machine's device.
    PlayHere,
    Subscribe(tokio::sync::mpsc::UnboundedSender<Event>),
    Shutdown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Loaded {
        token: u64,
    },
    PhaseChanged {
        token: u64,
        phase: Phase,
    },
    Position {
        token: u64,
        position: Duration,
    },
    Ended {
        token: u64,
    },
    /// The visible session has played nothing above `SILENCE_PEAK` for
    /// `SILENCE_MIN_SPAN`. Once per silent stretch; audio above the threshold
    /// re-arms it.
    Silent {
        token: u64,
        position: Duration,
    },
    /// The device asked for audio the decoder had not delivered yet (a stream rebuffering, a seek loading), so the position stands still.
    Stalled {
        token: u64,
    },
    /// Audio flows again after a `Stalled`.
    Resumed {
        token: u64,
    },
    /// The `PlanOutgoing` for session `token` will not play: it was not the
    /// live session, its decoder had passed `at`, or a seek dropped the plan.
    MixMissed {
        token: u64,
    },
    /// A crossfade finished, or a gapless session took over at the last sample
    /// of the one before it, and the outgoing session was torn down. `token` is
    /// the now-sole (incoming) session; `from_token` the retired outgoing one.
    /// This is the authoritative signal to commit a deferred transition UI.
    TrackSwitched {
        token: u64,
        from_token: u64,
    },
    Error {
        token: u64,
        message: Failure,
    },
    /// An accepted seek landed on the visible session at `position`.
    Seeked {
        token: u64,
        position: Duration,
    },
    /// The sink moved to another device, or the one it holds was described anew.
    OutputChanged,
    /// The live audio signal path changed (DSP, rate, buffer, volume, or mode).
    SignalPathChanged,
    /// Moving the output cut off a live stream that cannot seek back in, so the
    /// controller loads it again, playing if `resume`.
    Interrupted {
        token: u64,
        resume: bool,
    },
    /// Rebuilding the output let go of the gapless track queued as `token`.
    /// The current track plays on and the controller queues the next one again.
    Unqueued {
        token: u64,
    },
    /// The target the output was sent to stopped taking audio, so the output came back here.
    TargetLost {
        target: u64,
        message: String,
    },
    /// `target` would not open, so the output stayed on `staying`, or here.
    TargetRefused {
        target: u64,
        staying: Option<u64>,
    },
}

/// How a target sink reports that it can no longer play, so the engine takes the output back.
#[derive(Clone)]
pub struct TargetLink {
    id: u64,
    tx: std::sync::mpsc::Sender<ActorMsg>,
    /// A loss can come before the engine takes the sink, when the engine would ignore it.
    lost: Arc<AtomicBool>,
}

impl TargetLink {
    pub(crate) fn new(id: u64, tx: std::sync::mpsc::Sender<ActorMsg>) -> Self {
        Self {
            id,
            tx,
            lost: Arc::default(),
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    /// A link to no engine, for a target sink's own tests; what it reports goes nowhere but [`Self::is_lost`].
    pub fn detached() -> Self {
        let (tx, _) = std::sync::mpsc::channel();
        Self::new(u64::MAX, tx)
    }

    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    /// The target was paused (`true`) or resumed from its own controls; the player follows.
    pub fn held(&self, held: bool) {
        let _ = self.tx.send(ActorMsg::TargetHeld {
            target: self.id,
            held,
        });
    }

    pub fn lost(&self, message: impl Into<String>) {
        self.lost.store(true, Ordering::Relaxed);
        let _ = self.tx.send(ActorMsg::TargetLost {
            target: self.id,
            message: message.into(),
        });
    }

    /// The target now plays on other speakers; the engine publishes its route again.
    pub fn rerouted(&self) {
        let _ = self.tx.send(ActorMsg::Rerouted);
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn gapless_boundary_reached(&self) {
        let _ = self.tx.send(ActorMsg::GaplessProgress);
    }
}

/// The outgoing session during a crossfade. Exposed so the UI can render the
/// track it is still showing (the outgoing one) truthfully while the incoming
/// session's own position drives `EngineStatus::position`.
pub struct FadingStatus {
    pub token: u64,
    pub duration: Duration,
    pub(crate) base_micros: u64,
    pub(crate) base_samples: u64,
    pub(crate) played_samples: Arc<AtomicU64>,
    pub(crate) drift_micros: Arc<MixDrift>,
}

/// Live snapshot of every stage in the active audio pipeline.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SignalPath {
    pub source_codec: String,
    pub source_sample_rate: u32,
    pub source_bit_depth: Option<u32>,
    pub source_channels: u32,
    pub resampled_to: Option<u32>,
    pub replay_gain_db: Option<f32>,
    pub eq_active: bool,
    pub channel_mode: ChannelMode,
    pub speed: f32,
    pub volume: f32,
    pub output_device: String,
    pub output_mode: crate::output::OutputMode,
    pub output_sample_rate: u32,
    pub output_channels: u32,
    pub output_bit_depth: Option<u32>,
    pub output_format: String,
    pub buffer_frames: u32,
    pub bit_perfect: bool,
}

impl SignalPath {
    /// True only when a lossless integer source reaches hardware in exclusive
    /// mode at its exact native sample rate with no resampling, EQ, channel
    /// fold, speed change, ReplayGain scaling, or software volume attenuation.
    /// The pipeline is f32, which holds no more than 24 bits of an integer sample.
    pub fn compute_bit_perfect(&self) -> bool {
        self.output_mode.is_exclusive()
            && self.source_sample_rate > 0
            && self.output_sample_rate == self.source_sample_rate
            && self.source_channels > 0
            && self.source_channels == self.output_channels
            && self.resampled_to.is_none()
            && !self.eq_active
            && self.channel_mode == ChannelMode::Stereo
            && (self.speed - 1.0).abs() < f32::EPSILON
            && (self.volume - 1.0).abs() < f32::EPSILON
            && self.replay_gain_db.is_none_or(|db| db.abs() < f32::EPSILON)
            && matches!(self.source_codec.as_str(), "FLAC" | "ALAC" | "PCM")
            && self
                .source_bit_depth
                .is_some_and(|bits| bits <= 24 && self.output_bit_depth.unwrap_or(32) >= bits)
    }
}

/// Snapshot published by the actor; only a mix's drift takes a short lock. Position is exact on demand:
/// `base` is set at load/seek time and `played` is advanced by the audio
/// callback, so readers don't see tick-rate quantization.
pub struct EngineStatus {
    pub token: u64,
    pub phase: Phase,
    pub paused: bool,
    pub seekable: bool,
    pub duration: Duration,
    /// A load is resolving (probe/network); its token. The current session
    /// keeps playing until it lands.
    pub pending_token: Option<u64>,
    /// A crossfade is mixing out the previous session. Cleared on
    /// `TrackSwitched` (fade completion) or when a seek cancels the fade.
    pub fading: Option<FadingStatus>,
    pub(crate) base_micros: u64,
    pub(crate) base_samples: u64,
    pub(crate) played_samples: Arc<AtomicU64>,
    /// Source time a planned mix's speed curve moved the track past `played`.
    pub(crate) drift_micros: Arc<MixDrift>,
    pub(crate) channels: u32,
    pub(crate) sample_rate: u32,
    pub(crate) speed_permille: u32,
    pub(crate) output_latency_micros: Arc<AtomicU64>,
    pub(crate) output: Option<Arc<crate::output::OutputRoute>>,
    pub(crate) signal_path: Option<Arc<SignalPath>>,
}

pub(crate) const SPEED_NORMAL: u32 = 1_000;

/// Position from a base offset plus the samples the RT callback has played
/// and the mix decks' drift, clamped to the track duration. Shared by the
/// current and fading sessions.
fn position_from(
    base_micros: u64,
    base_samples: u64,
    played: u64,
    drift: &MixDrift,
    channels: u32,
    sample_rate: u32,
    speed_permille: u32,
    duration: Duration,
) -> Duration {
    let delta = played.saturating_sub(base_samples);
    let micros = if channels > 0 && sample_rate > 0 {
        base_micros
            + (delta * 1_000 * u64::from(speed_permille.max(1)))
                / (channels as u64 * sample_rate as u64)
    } else {
        base_micros
    };
    // Keep checkpoints behind the submitted cursor for sinks that buffer PCM ahead.
    let history = u64::from(channels) * u64::from(sample_rate) * 3;
    let micros = micros.saturating_add_signed(drift.at(played, history));
    let raw = Duration::from_micros(micros);
    if duration > Duration::ZERO && raw > duration {
        duration
    } else {
        raw
    }
}

impl EngineStatus {
    pub(crate) fn idle() -> Self {
        Self {
            token: 0,
            phase: Phase::Idle,
            paused: false,
            seekable: true,
            duration: Duration::ZERO,
            pending_token: None,
            fading: None,
            base_micros: 0,
            base_samples: 0,
            played_samples: Arc::new(AtomicU64::new(0)),
            drift_micros: Arc::default(),
            channels: 0,
            sample_rate: 0,
            speed_permille: SPEED_NORMAL,
            output_latency_micros: Arc::new(AtomicU64::new(0)),
            output: None,
            signal_path: None,
        }
    }

    /// Where the sink plays now; `None` until it first resolves a device.
    pub fn output(&self) -> Option<&crate::output::OutputRoute> {
        self.output.as_deref()
    }

    /// Live signal path for the loaded track; `None` while idle.
    pub fn signal_path(&self) -> Option<&SignalPath> {
        self.signal_path.as_deref()
    }

    /// Output buffer plus device latency, zero when the backend won't say.
    pub fn output_latency(&self) -> Duration {
        Duration::from_micros(self.output_latency_micros.load(Ordering::Relaxed))
    }

    pub fn position(&self) -> Duration {
        if self.phase == Phase::Idle {
            return Duration::ZERO;
        }
        position_from(
            self.base_micros,
            self.base_samples,
            self.played_samples.load(Ordering::Relaxed),
            &self.drift_micros,
            self.channels,
            self.sample_rate,
            self.speed_permille,
            self.duration,
        )
    }

    /// The outgoing session's live position during a crossfade. Uses the
    /// current stream config — a crossfade requires an identical one by
    /// construction (the fade only starts when the configs match).
    pub fn fading_position(&self) -> Option<Duration> {
        let fading = self.fading.as_ref()?;
        Some(position_from(
            fading.base_micros,
            fading.base_samples,
            fading.played_samples.load(Ordering::Relaxed),
            &fading.drift_micros,
            self.channels,
            self.sample_rate,
            self.speed_permille,
            fading.duration,
        ))
    }
}

#[cfg(test)]
mod signal_path_tests {
    use super::*;
    use crate::output::OutputMode;

    #[test]
    fn compute_bit_perfect_requires_exclusive_untouched_path() {
        let pure = SignalPath {
            source_codec: "FLAC".into(),
            source_sample_rate: 96_000,
            source_bit_depth: Some(24),
            source_channels: 2,
            resampled_to: None,
            replay_gain_db: None,
            eq_active: false,
            channel_mode: ChannelMode::Stereo,
            speed: 1.0,
            volume: 1.0,
            output_device: "USB DAC".into(),
            output_mode: OutputMode::AlsaHardware,
            output_sample_rate: 96_000,
            output_channels: 2,
            output_bit_depth: Some(24),
            output_format: "S24".into(),
            buffer_frames: 512,
            bit_perfect: false,
        };
        assert!(pure.compute_bit_perfect());

        for mode in [
            OutputMode::WasapiExclusive,
            OutputMode::CoreAudioHog,
            OutputMode::AlsaHardware,
        ] {
            let mut p = pure.clone();
            p.output_mode = mode;
            assert!(p.compute_bit_perfect());
        }

        let mut shared = pure.clone();
        shared.output_mode = OutputMode::Shared;
        assert!(!shared.compute_bit_perfect());

        let mut resampled = pure.clone();
        resampled.output_sample_rate = 48_000;
        resampled.resampled_to = Some(48_000);
        assert!(!resampled.compute_bit_perfect());

        let mut quiet = pure.clone();
        quiet.volume = 0.85;
        assert!(!quiet.compute_bit_perfect());

        let mut near_unity_vol = pure.clone();
        near_unity_vol.volume = 0.99995;
        assert!(!near_unity_vol.compute_bit_perfect());

        let mut eq = pure.clone();
        eq.eq_active = true;
        assert!(!eq.compute_bit_perfect());

        let mut rg = pure.clone();
        rg.replay_gain_db = Some(-3.2);
        assert!(!rg.compute_bit_perfect());

        let mut near_unity_rg = pure.clone();
        near_unity_rg.replay_gain_db = Some(-0.005);
        assert!(!near_unity_rg.compute_bit_perfect());

        let mut downmixed = pure.clone();
        downmixed.source_channels = 6;
        downmixed.output_channels = 2;
        assert!(!downmixed.compute_bit_perfect());

        let mut truncated = pure.clone();
        truncated.output_bit_depth = Some(16);
        assert!(!truncated.compute_bit_perfect());

        let mut too_deep = pure.clone();
        too_deep.source_bit_depth = Some(32);
        too_deep.output_bit_depth = Some(32);
        assert!(!too_deep.compute_bit_perfect());

        let mut unknown = pure.clone();
        unknown.source_bit_depth = None;
        assert!(!unknown.compute_bit_perfect());

        for lossy in ["MP3", "AAC", "HE-AAC", "Opus", "Vorbis"] {
            let mut path = pure.clone();
            path.source_codec = lossy.into();
            assert!(!path.compute_bit_perfect(), "{lossy}");
        }
    }
}
