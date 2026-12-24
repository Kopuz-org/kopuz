//! The engine actor: one OS thread that owns the sink, the decode workers and
//! all session state. Commands are processed FIFO; the ~100ms tick derives
//! drain/fade completion from atomics the RT callback publishes and emits
//! token-tagged events.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use config::{ChannelMode, EqualizerSettings, ReplayGainInfo, ReplayGainSettings};

use super::mix::{DeckMix, IncomingMix, MixDrift, MixMark, MixStart};
use super::rt::{Blend, GainRamp, Retired, RtCmd, RtSession, RtState};
use super::sink::{AudioSink, DataCallbackFactory, SinkConfig};
use super::worker::{WorkerCmd, WorkerHandle, WorkerMsg};
use super::{
    Command, EngineStatus, Event, FadingStatus, Failure, FailureKind, LeadingSilence, LoadOutcome,
    LoadReply, LoadRequest, Phase, Transition,
};
use crate::player::PlayerInitError;
#[cfg(any(target_os = "android", target_os = "linux", target_os = "macos"))]
use crate::systemint;

const TICK: Duration = Duration::from_millis(100);
const SEEK_END_GUARD: Duration = Duration::from_millis(2000);
/// The longest a finished track waits for the device to play its buffer out.
const DRAIN_LATENCY_CAP: Duration = Duration::from_secs(1);

/// Whether a seek stays `SEEK_END_GUARD` clear of the track's end.
#[derive(Clone, Copy)]
enum EndGuard {
    Keep,
    Off,
}

/// Ring buffer length between the decode worker and the audio callback.
/// - Desktop: 2s — plenty of headroom for big seeks and metadata stalls.
/// - Android: 1s — smaller heap footprint matters on phones with 2-3GB RAM,
///   and a smaller buffer recovers from underruns faster.
#[cfg(target_os = "android")]
const RING_BUF_SECONDS: usize = 1;
#[cfg(not(target_os = "android"))]
const RING_BUF_SECONDS: usize = 2;

pub(crate) enum ActorMsg {
    Cmd(Command),
    Worker(WorkerMsg),
    /// The output stream died and needs a rebuild. `device_lost` says whether
    /// recovery may land on a DIFFERENT device (unplug) — only then does the
    /// user's device-change behavior (e.g. hold paused) apply; an xrun on a
    /// still-present device just resumes.
    DeviceError {
        device_lost: bool,
    },
    /// The OS default output changed; migrate unless that would kill a live
    /// (non-seekable) stream.
    DefaultDeviceChanged,
    /// The backend already moved the stream; only the route it reports is stale.
    Rerouted,
    /// A target sink stopped taking audio; ignored unless `target` still holds the output.
    TargetLost {
        target: u64,
        message: String,
    },
}

pub struct EngineHandle {
    tx: Sender<ActorMsg>,
    next_target: AtomicU64,
    status: Arc<ArcSwap<EngineStatus>>,
    meter: Arc<crate::meter::AudioMeter>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl EngineHandle {
    /// Spawn the actor thread. `make_sink` runs on that thread (the sink and
    /// its streams live there); spawn blocks until the sink exists so init
    /// errors surface synchronously.
    pub(crate) fn spawn<F>(make_sink: F) -> Result<Self, PlayerInitError>
    where
        F: FnOnce(&Sender<ActorMsg>) -> Result<Box<dyn AudioSink>, PlayerInitError>
            + Send
            + 'static,
    {
        let (tx, rx) = std::sync::mpsc::channel();
        let status = Arc::new(ArcSwap::from_pointee(EngineStatus::idle()));
        let (init_tx, init_rx) = std::sync::mpsc::channel();

        let actor_tx = tx.clone();
        let actor_status = status.clone();
        let meter = crate::meter::AudioMeter::new();
        let actor_meter = Arc::clone(&meter);
        let join = std::thread::Builder::new()
            .name("kopuz-player-engine".to_string())
            .spawn(move || {
                let sink = match make_sink(&actor_tx) {
                    Ok(sink) => {
                        let _ = init_tx.send(Ok(()));
                        sink
                    }
                    Err(e) => {
                        let _ = init_tx.send(Err(e));
                        return;
                    }
                };
                Actor::new(rx, actor_tx, sink, actor_status, actor_meter).run();
            })
            .map_err(PlayerInitError::EngineThread)?;

        match init_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                tx,
                next_target: AtomicU64::new(1),
                status,
                meter,
                join: Some(join),
            }),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(PlayerInitError::NoOutputDevice),
        }
    }

    pub fn send(&self, command: Command) {
        let _ = self.tx.send(ActorMsg::Cmd(command));
    }

    /// A fresh link for the next target sink; a loss reported through an older one is ignored.
    pub fn target_link(&self) -> super::TargetLink {
        let id = self.next_target.fetch_add(1, Ordering::Relaxed);
        super::TargetLink::new(id, self.tx.clone())
    }

    pub fn status(&self) -> Arc<EngineStatus> {
        self.status.load_full()
    }

    /// What the output plays, measured while anyone wants it; it outlives an output rebuild.
    pub fn meter(&self) -> Arc<crate::meter::AudioMeter> {
        Arc::clone(&self.meter)
    }

    /// Shut down and wait for the actor (and its workers) to exit.
    pub fn shutdown(mut self) {
        self.send(Command::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// How far ahead of playback a planned entrance must lie when the incoming
/// load is ready, so the callback cannot play past it before the swap lands.
const MIX_LEAD: Duration = Duration::from_millis(200);
/// How long a probed incoming load waits for the outgoing worker to answer
/// its plan before it starts with the transition instead.
const MIX_ANSWER_WAIT: Duration = Duration::from_secs(1);

impl Drop for EngineHandle {
    fn drop(&mut self) {
        // Fire-and-forget: the actor tears itself down; joining here would
        // block the UI thread on app exit.
        let _ = self.tx.send(ActorMsg::Cmd(Command::Shutdown));
    }
}

struct Session {
    token: u64,
    worker: WorkerHandle,
    written: Arc<AtomicU64>,
    /// Source time the mix decks read beyond the ring; see `WorkerCmd::Start`.
    drift: Arc<MixDrift>,
    played: Arc<AtomicU64>,
    eof_flag: Arc<AtomicBool>,
    starved: Arc<AtomicBool>,
    /// The callback's run of silent samples; see `RtSession::quiet`.
    quiet: Arc<AtomicU64>,
    /// `RtSession::loud_blocks` as of the last poll.
    loud_blocks: Arc<AtomicU64>,
    loud_seen: u64,
    /// `Event::Silent` went out for the current silent stretch.
    silence_reported: bool,
    /// Reported as stalled; `played` at that moment, which audio flowing again moves past.
    stalled_at: Option<u64>,
    /// Linear ReplayGain factor the audio callback reads for this session.
    gain: Arc<AtomicU32>,
    /// The track's own tagged values, kept so a settings change can recompute
    /// the factor for a session that is already playing.
    replay_gain: ReplayGainInfo,
    service_replay_gain: ReplayGainInfo,
    /// Whether this track was loaded as part of an album run; picks the album
    /// gain under `ReplayGainMode::Auto`.
    album_context: bool,
    base_micros: u64,
    duration: Duration,
    seekable: bool,
    source_sample_rate: Option<u32>,
    source_codec: String,
    source_bit_depth: Option<u32>,
    source_channels: Option<u32>,
    eof: bool,
    ended: bool,
    /// When the callback had taken the last sample, which the device plays a latency later.
    drained_at: Option<Instant>,
    /// Ring generation, bumped on every seek. The worker echoes it on `Eof`
    /// so an `Eof` in flight across a seek is ignored (it targets the ring the
    /// seek already replaced) instead of ending the freshly-seeked session.
    ring_epoch: u64,
    /// Where this session's planned outgoing mix starts, once armed.
    mix_start: Option<MixStart>,
    /// A plan cancelled before the worker started it. The worker answers with
    /// the mark: refused when it disarmed the plan, an index when the mix had
    /// already begun, which `recover_cancelled_mix` then undoes.
    cancelled_plan: Option<MixStart>,
}

/// Everything needed to start a probed source, independent of the reply.
struct StartPlan {
    token: u64,
    worker: WorkerHandle,
    duration: Duration,
    transition: Transition,
    leading_silence: LeadingSilence,
    start_at: Option<Duration>,
    album_context: bool,
    service_replay_gain: ReplayGainInfo,
    mix: Option<IncomingMix>,
}

struct Pending {
    plan: StartPlan,
    reply: Option<LoadReply>,
    /// The probe's result, kept while the load waits on a plan's answer.
    probed: Option<Probed>,
}

struct Probed {
    source_sample_rate: Option<u32>,
    source_codec: String,
    source_bit_depth: Option<u32>,
    source_channels: Option<u32>,
    seekable: bool,
    replay_gain: ReplayGainInfo,
    at: Instant,
}

/// Producer/consumer halves of a fresh session ring plus its counters.
struct RingParts {
    producer: rtrb::Producer<f32>,
    written: Arc<AtomicU64>,
    drift: Arc<MixDrift>,
    played: Arc<AtomicU64>,
    eof: Arc<AtomicBool>,
    starved: Arc<AtomicBool>,
    quiet: Arc<AtomicU64>,
    loud_blocks: Arc<AtomicU64>,
    rt_session: RtSession,
}

/// `gain` is the session's ReplayGain cell. A seek re-rings a session that is
/// already levelled, so it passes its existing cell back in.
fn make_ring(config: SinkConfig, gain: Arc<AtomicU32>) -> RingParts {
    let size = (config.sample_rate as usize * config.channels * RING_BUF_SECONDS).max(1);
    let (producer, consumer) = rtrb::RingBuffer::new(size);
    let written = Arc::new(AtomicU64::new(0));
    let played = Arc::new(AtomicU64::new(0));
    let eof = Arc::new(AtomicBool::new(false));
    let starved = Arc::new(AtomicBool::new(false));
    let quiet = Arc::new(AtomicU64::new(0));
    let loud_blocks = Arc::new(AtomicU64::new(0));
    RingParts {
        producer,
        written,
        drift: Arc::default(),
        played: played.clone(),
        eof: eof.clone(),
        starved: starved.clone(),
        quiet: quiet.clone(),
        loud_blocks: loud_blocks.clone(),
        rt_session: RtSession {
            consumer,
            played,
            applied_gain: GainRamp::new(f32::from_bits(gain.load(Ordering::Relaxed))),
            gain,
            eof,
            starved,
            quiet,
            loud_blocks,
        },
    }
}

struct Actor {
    rx: Receiver<ActorMsg>,
    self_tx: Sender<ActorMsg>,
    sink: Box<dyn AudioSink>,
    /// This machine's sink, closed and set aside while `target` holds the output.
    parked: Option<Box<dyn AudioSink>>,
    target: Option<u64>,
    status: Arc<ArcSwap<EngineStatus>>,
    /// Event subscribers. Multiple consumers may subscribe (the UI pump plus,
    /// e.g., a future MPRIS or presence hook); a sender whose receiver has been
    /// dropped is pruned on the next emit.
    events: Vec<tokio::sync::mpsc::UnboundedSender<Event>>,

    volume: Arc<AtomicU32>,
    raw_volume: f32,
    speed: Arc<AtomicU32>,
    paused: Arc<AtomicBool>,
    meter: Arc<crate::meter::AudioMeter>,
    eq_settings: EqualizerSettings,
    replay_gain_settings: ReplayGainSettings,
    channel_mode: ChannelMode,
    device_change_behavior: config::DeviceChangeBehavior,
    sample_rate_mode: config::SampleRateMode,
    fixed_sample_rate: u32,
    audio_buffer_frames: u32,
    spatialize_stereo: bool,

    rt_tx: Option<Sender<RtCmd>>,
    retire_rx: Option<Receiver<Retired>>,

    current: Option<Session>,
    pending: Option<Pending>,
    /// A target was lost while `pending` loaded, with device changes set to
    /// pause: it starts paused instead of aloud through this machine.
    hold_pending: bool,
    /// The outgoing crossfade session, kept whole (not just its worker) so a
    /// seek mid-fade can cancel the fade and resume it in place. Its consumer
    /// lives in the RT callback until the fade completes or is killed.
    fading: Option<Session>,
    /// Decoding into a ring the callback holds behind `current`; takes over on `Retired::Advanced`.
    queued: Option<Session>,
    /// Detached workers (superseded probes, stopped sessions) awaiting exit.
    /// Never joined on the command path — a worker stuck in network I/O must
    /// not stall the actor.
    graveyard: Vec<std::thread::JoinHandle<()>>,
    last_phase: Phase,
    /// The route last published, so a device change is announced once.
    output: Option<Arc<crate::output::OutputRoute>>,
    last_signal_path: Option<Arc<super::SignalPath>>,
    last_token: u64,
    last_position_emitted: Option<(u64, u64)>,
    last_output_rebuild: Option<Instant>,
    /// Ring consumers handed to the current RT (via Swap) not yet shipped back
    /// (via Retired). Zero ⇒ nothing left to reap, so the loop may park.
    rt_rings_outstanding: usize,
    /// A device error/change arrived inside the rebuild debounce window; run
    /// the rebuild on the next tick past it instead of dropping the signal.
    /// Carries the strongest `device_lost` seen while deferred.
    pending_device_rebuild: Option<bool>,
    /// Whether the coalesced rebuild was asked for, not suffered.
    pending_rebuild_deliberate: bool,
    /// Generation of the most recently started crossfade; a `FadeComplete`
    /// carrying an older one raced the start of this fade and is ignored
    /// (the ring epoch's analogue for fades).
    fade_generation: u64,
    shutting_down: bool,
}

impl Actor {
    fn new(
        rx: Receiver<ActorMsg>,
        self_tx: Sender<ActorMsg>,
        sink: Box<dyn AudioSink>,
        status: Arc<ArcSwap<EngineStatus>>,
        meter: Arc<crate::meter::AudioMeter>,
    ) -> Self {
        Self {
            meter,
            rx,
            self_tx,
            sink,
            parked: None,
            target: None,
            status,
            events: Vec::new(),
            volume: Arc::new(AtomicU32::new(super::rt::volume_bits(1.0))),
            raw_volume: 1.0,
            speed: Arc::new(AtomicU32::new(super::SPEED_NORMAL)),
            paused: Arc::new(AtomicBool::new(false)),
            eq_settings: EqualizerSettings::default(),
            replay_gain_settings: ReplayGainSettings::default(),
            channel_mode: ChannelMode::Stereo,
            device_change_behavior: config::DeviceChangeBehavior::Resume,
            sample_rate_mode: config::SampleRateMode::System,
            fixed_sample_rate: config::DEFAULT_FIXED_SAMPLE_RATE,
            audio_buffer_frames: 0,
            spatialize_stereo: false,
            rt_tx: None,
            retire_rx: None,
            current: None,
            pending: None,
            hold_pending: false,
            fading: None,
            queued: None,
            graveyard: Vec::new(),
            last_phase: Phase::Idle,
            output: None,
            last_signal_path: None,
            last_token: 0,
            last_position_emitted: None,
            last_output_rebuild: None,
            rt_rings_outstanding: 0,
            pending_device_rebuild: None,
            pending_rebuild_deliberate: false,
            fade_generation: 0,
            shutting_down: false,
        }
    }

    fn run(mut self) {
        // Open the output up front so the pipeline is warm (silence until the
        // first Load), but do not keep other apps off a device held alone.
        if !self.sink.exclusive()
            && let Err(e) = self.open_output(None)
        {
            tracing::error!(error = %e, "failed to open initial output stream");
        }
        self.publish();

        while !self.shutting_down {
            if self.is_idle() {
                // Nothing for a tick to derive — park instead of spinning.
                match self.rx.recv() {
                    Ok(msg) => self.handle(msg),
                    Err(_) => break,
                }
            } else {
                match self.rx.recv_timeout(TICK) {
                    Ok(msg) => self.handle(msg),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            self.tick();
        }

        self.teardown();
    }

    /// No session, pending load, detached worker, or outstanding RT ring — the
    /// tick has nothing to compute, so the loop can block on the next message.
    fn is_idle(&self) -> bool {
        self.current.is_none()
            && self.fading.is_none()
            && self.queued.is_none()
            && self.pending.is_none()
            && self.graveyard.is_empty()
            && self.rt_rings_outstanding == 0
            && self.pending_device_rebuild.is_none()
    }

    fn handle(&mut self, msg: ActorMsg) {
        match msg {
            ActorMsg::Cmd(cmd) => self.handle_command(cmd),
            ActorMsg::Worker(msg) => self.handle_worker(msg),
            // The parked local stream can still report errors; a target holds the output.
            ActorMsg::DeviceError { .. } if self.target.is_some() => {}
            ActorMsg::DeviceError { device_lost } => {
                self.handle_device_error(device_lost, false);
            }
            ActorMsg::Rerouted => {
                self.sink.refresh_route();
                self.publish();
            }
            ActorMsg::TargetLost { target, message } => {
                if self.target == Some(target) {
                    tracing::warn!(%message, "output target lost; playing here again");
                    // Losing the speaker is a device change: the pause preference
                    // keeps playback from carrying on aloud through this machine.
                    if self.device_change_behavior == config::DeviceChangeBehavior::Pause {
                        if self.current.is_some() {
                            if !self.paused.swap(true, Ordering::Relaxed) {
                                self.sink.pause();
                            }
                        } else if self.pending.is_some() {
                            self.hold_pending = true;
                        }
                    }
                    self.play_here();
                    self.emit(Event::TargetLost { target, message });
                }
            }
            ActorMsg::DefaultDeviceChanged if self.target.is_some() => {}
            ActorMsg::DefaultDeviceChanged => {
                // Radio can't re-seek onto a rebuilt stream; playing on the old
                // (still-working) device beats stopping.
                if self.current.as_ref().is_some_and(|c| !c.seekable) {
                    tracing::info!(
                        "default output changed during a live stream; staying on the old device"
                    );
                    return;
                }
                self.handle_device_error(true, false);
            }
        }
    }

    fn handle_command(&mut self, cmd: Command) {
        match cmd {
            Command::Load(request) => self.handle_load(request),
            Command::CancelPending => {
                self.discard_pending();
                self.drop_queued();
                self.publish();
            }
            Command::Seek { position, token } => self.handle_seek(position, token, EndGuard::Keep),
            Command::PlanOutgoing { token, at, mix } => self.handle_plan(token, at, mix),
            Command::CancelPlan { token } => self.cancel_plan(token),
            Command::Pause => {
                self.paused.store(true, Ordering::Relaxed);
                self.sink.pause();
                self.publish();
            }
            Command::Resume => {
                self.hold_pending = false;
                self.paused.store(false, Ordering::Relaxed);
                if let Err(e) = self.sink.play() {
                    tracing::warn!(error = %e, "failed to resume output stream");
                }
                self.publish();
            }
            Command::Stop { pause_device } => self.handle_stop(pause_device),
            Command::StopSession { token } => {
                if self.current.as_ref().is_some_and(|c| c.token == token) {
                    self.stop_live(false);
                }
            }
            Command::SetVolume(volume) => {
                self.raw_volume = volume.clamp(0.0, 1.0);
                let gain = volume_gain(volume);
                self.volume
                    .store(super::rt::volume_bits(gain), Ordering::Relaxed);
                if self.phase() != Phase::Playing {
                    self.send_rt(RtCmd::SettleVolume);
                }
                self.publish();
            }
            Command::SetSpeed(speed) => {
                self.handle_speed(speed);
                self.publish();
            }
            Command::SetChannelMode(mode) => {
                self.channel_mode = mode;
                self.send_rt(RtCmd::SetChannelMode(mode));
                self.publish();
            }
            Command::SetEqualizer(settings) => {
                let rate = self.sink.config().map_or(48_000, |c| c.sample_rate);
                let prepared = crate::eq::PreparedEq::from_settings(&settings, rate);
                self.eq_settings = settings;
                self.send_rt(RtCmd::SetEqualizer(prepared));
                self.publish();
            }
            Command::SetReplayGain(settings) => {
                self.replay_gain_settings = settings;
                // Sessions publish their gain through a shared cell, so both
                // sides of an in-flight crossfade re-level without a reload.
                for session in [
                    self.current.as_ref(),
                    self.fading.as_ref(),
                    self.queued.as_ref(),
                ]
                .into_iter()
                .flatten()
                {
                    session.gain.store(
                        settings
                            .linear_gain_with_fallback(
                                session.replay_gain,
                                session.service_replay_gain,
                                session.album_context,
                            )
                            .to_bits(),
                        Ordering::Relaxed,
                    );
                }
                self.publish();
            }
            Command::SetAlbumContext {
                token,
                album_context,
            } => {
                if let Some(pending) = self.pending.as_mut()
                    && pending.plan.token == token
                {
                    pending.plan.album_context = album_context;
                }
                for session in [
                    self.current.as_mut(),
                    self.fading.as_mut(),
                    self.queued.as_mut(),
                ]
                .into_iter()
                .flatten()
                .filter(|session| session.token == token)
                {
                    session.album_context = album_context;
                    session.gain.store(
                        self.replay_gain_settings
                            .linear_gain_with_fallback(
                                session.replay_gain,
                                session.service_replay_gain,
                                album_context,
                            )
                            .to_bits(),
                        Ordering::Relaxed,
                    );
                }
                self.publish();
            }
            Command::SetDeviceChangeBehavior(behavior) => {
                self.device_change_behavior = behavior;
            }
            Command::SetSampleRateMode(mode) => {
                let changed = self.sample_rate_mode != mode;
                self.sample_rate_mode = mode;
                if changed
                    && self.parked.is_none()
                    && !self.sink.exclusive()
                    && let Some(open) = self.sink.config()
                {
                    let source_rate = self
                        .current
                        .as_ref()
                        .and_then(|current| current.source_sample_rate);
                    let desired = self.desired_output_rate(source_rate);
                    if desired.is_none_or(|rate| rate != open.sample_rate) {
                        self.reopen_for_settings();
                    }
                }
            }
            Command::SetFixedSampleRate(rate) => {
                let changed = self.fixed_sample_rate != rate;
                self.fixed_sample_rate = rate;
                if changed
                    && self.sample_rate_mode == config::SampleRateMode::Fixed
                    && self.parked.is_none()
                    && !self.sink.exclusive()
                    && self.sink.config().is_some()
                {
                    self.reopen_for_settings();
                }
            }
            Command::SetAudioBufferFrames(frames) => {
                let changed = self.audio_buffer_frames != frames;
                self.audio_buffer_frames = frames;
                match &mut self.parked {
                    Some(parked) => parked.set_buffer_frames(frames),
                    None => {
                        self.sink.set_buffer_frames(frames);
                        if changed && self.sink.config().is_some() {
                            self.reopen_for_settings();
                        }
                    }
                }
            }
            Command::SetOutputDevice(device) => {
                // Picking one of this machine's outputs brings the output home from a target.
                if let Some(parked) = &mut self.parked {
                    parked.set_device(device);
                    self.play_here();
                } else {
                    self.sink.set_device(device);
                    self.reopen_for_settings();
                }
            }
            Command::SetExclusiveOutput(exclusive) => match &mut self.parked {
                Some(parked) => parked.set_exclusive(exclusive),
                None => {
                    self.sink.set_exclusive(exclusive);
                    self.reopen_for_settings();
                }
            },
            Command::SetSpatializeStereo(enabled) => {
                let changed = self.spatialize_stereo != enabled;
                self.spatialize_stereo = enabled;
                match &mut self.parked {
                    Some(parked) => parked.set_spatialize_stereo(enabled),
                    None => {
                        self.sink.set_spatialize_stereo(enabled);
                        if changed && cfg!(target_os = "macos") && self.sink.config().is_some() {
                            self.reopen_for_settings();
                        }
                    }
                }
            }
            Command::PlayOn { target, sink } => self.play_on(target, sink),
            Command::PlayHere => self.play_here(),
            Command::SetDuration(duration) => {
                if let Some(current) = &mut self.current {
                    current.duration = duration;
                }
                self.publish();
            }
            Command::Subscribe(tx) => {
                // The route was announced when the output first opened, which can precede any subscriber.
                if self.output.is_some() {
                    let _ = tx.send(Event::OutputChanged);
                }
                self.events.push(tx);
            }
            Command::Shutdown => self.shutting_down = true,
        }
    }

    /// Drop the probing load, if any. Its reply resolves as cancelled (channel
    /// closed, no error) and the detached worker exits on its own — never join
    /// a live worker here, it may be stuck in network I/O.
    fn discard_pending(&mut self) {
        // The hold was for that load; one asked for after the loss is a choice to play.
        self.hold_pending = false;
        if let Some(old) = self.pending.take() {
            drop(old.reply);
            self.graveyard.push(old.plan.worker.join);
        }
    }

    fn handle_load(&mut self, request: LoadRequest) {
        self.discard_pending();

        let LoadRequest {
            token,
            factory,
            duration,
            transition,
            leading_silence,
            start_at,
            album_context,
            service_replay_gain,
            mix,
            reply,
        } = request;

        let worker =
            match super::worker::spawn(token, factory, self.speed.clone(), self.self_tx.clone()) {
                Ok(worker) => worker,
                Err(e) => {
                    let message = Failure::from(format!("failed to spawn decode worker: {e}"));
                    if let Some(reply) = reply {
                        let _ = reply.send(Err(message.clone()));
                    }
                    self.emit(Event::Error { token, message });
                    self.publish();
                    return;
                }
            };
        self.pending = Some(Pending {
            probed: None,
            plan: StartPlan {
                token,
                worker,
                duration,
                transition,
                leading_silence,
                start_at,
                album_context,
                service_replay_gain,
                mix,
            },
            reply,
        });
        // Make the pending load visible in status right away, so the UI can see
        // a transition is in flight without waiting for the next tick.
        self.publish();
    }

    fn handle_worker(&mut self, msg: WorkerMsg) {
        match msg {
            WorkerMsg::Ready {
                token,
                source_sample_rate,
                source_codec,
                source_bit_depth,
                source_channels,
                seekable,
                replay_gain,
            } => {
                if self.pending.as_ref().is_none_or(|p| p.plan.token != token) {
                    // Stale probe from a superseded load; its command sender is
                    // gone, so the worker exits by itself.
                    return;
                }
                let Some(pending) = self.pending.as_mut() else {
                    return;
                };
                pending.probed = Some(Probed {
                    source_sample_rate,
                    source_codec,
                    source_bit_depth,
                    source_channels,
                    seekable,
                    replay_gain,
                    at: Instant::now(),
                });
                self.start_probed();
            }
            WorkerMsg::Eof { token, epoch } => {
                // A short queued track can finish decoding before it is heard.
                // The outgoing side of a planned mix ends on its own `Eof`.
                if let Some(session) = [
                    self.current.as_mut(),
                    self.queued.as_mut(),
                    self.fading.as_mut(),
                ]
                .into_iter()
                .flatten()
                .find(|session| session.token == token && session.ring_epoch == epoch)
                {
                    session.eof = true;
                    session.eof_flag.store(true, Ordering::Release);
                }
            }
            WorkerMsg::Failed { token, error } => {
                if self.pending.as_ref().is_some_and(|p| p.plan.token == token) {
                    let pending = self.pending.take().expect("checked above");
                    if let Some(reply) = pending.reply {
                        let _ = reply.send(Err(error.clone()));
                    }
                    self.graveyard.push(pending.plan.worker.join);
                    self.emit(Event::Error {
                        token,
                        message: error,
                    });
                    self.publish();
                } else if let Some(current) = self.current.take_if(|c| c.token == token) {
                    // A LIVE session's worker can fail too: a post-EOF seek
                    // whose re-probe errors sends Failed and exits. Ignoring it
                    // left the session in a silent Playing forever — retire it
                    // and report, so the controller can react.
                    self.retire_session(current);
                    // Idle goes out first, while the session still intends this token.
                    self.publish();
                    self.emit(Event::Error {
                        token,
                        message: error,
                    });
                } else if let Some(fading) = self.fading.take_if(|f| f.token == token) {
                    // The outgoing side of a crossfade failing just ends its
                    // fade-out early; the incoming session is unaffected.
                    let from_token = fading.token;
                    self.retire_session(fading);
                    self.publish();
                    if let Some(current) = self.current.as_ref() {
                        self.emit(Event::TrackSwitched {
                            token: current.token,
                            from_token,
                        });
                    }
                } else if self.queued.as_ref().is_some_and(|q| q.token == token) {
                    self.drop_queued();
                    self.emit(Event::Error {
                        token,
                        message: error,
                    });
                    self.publish();
                }
            }
        }
    }

    /// Starts the probed pending load, unless it mixes into a plan the
    /// outgoing worker has not answered yet: then it waits, on each tick, up
    /// to `MIX_ANSWER_WAIT`.
    fn start_probed(&mut self) {
        let Some(pending) = self.pending.as_ref() else {
            return;
        };
        let Some(probed) = pending.probed.as_ref() else {
            return;
        };
        if self.plan_unanswered(&pending.plan) && probed.at.elapsed() < MIX_ANSWER_WAIT {
            return;
        }
        let Some(mut pending) = self.pending.take() else {
            return;
        };
        let Some(probed) = pending.probed.take() else {
            return;
        };
        self.start_session(pending, probed);
    }

    /// The live session `plan` mixes from has a plan its worker has not
    /// armed or refused yet.
    fn plan_unanswered(&self, plan: &StartPlan) -> bool {
        let Some(mix) = plan.mix.as_ref() else {
            return false;
        };
        self.current
            .as_ref()
            .filter(|current| current.token == mix.from_token)
            .and_then(|current| current.mix_start.as_ref())
            .is_some_and(|start| start.mark() == MixMark::Pending)
    }

    /// A probed source is ready: decide crossfade vs immediate and start it.
    fn start_session(&mut self, pending: Pending, probed: Probed) {
        let Pending { plan, reply, .. } = pending;
        if let Some(mix) = plan.mix.as_ref()
            && self.mix_ready(mix).is_none()
        {
            let from_token = mix.from_token;
            self.refuse_mix_load(plan, reply, from_token);
            return;
        }
        let token = plan.token;

        match self.try_start_session(plan, probed) {
            Ok(outcome) => {
                // Publish before resolving the reply so a caller that reads
                // status right after awaiting sees the new session.
                self.publish();
                if let Some(reply) = reply {
                    let _ = reply.send(Ok(outcome));
                }
                self.emit(Event::Loaded { token });
            }
            Err(error) => {
                if let Some(reply) = reply {
                    let _ = reply.send(Err(error.clone().into()));
                }
                self.emit(Event::Error {
                    token,
                    message: error.into(),
                });
                // The pending load is gone; without this the status keeps
                // advertising it (and a transition) forever.
                self.publish();
            }
        }
        self.hold_pending = false;
    }

    /// Stop and detach a worker whose session never started.
    fn abort_start(&mut self, worker: WorkerHandle, error: String) -> String {
        self.retire_worker(worker);
        if self.current.is_some() && self.sink.config().is_none() {
            self.handle_stop(false);
        }
        error
    }

    fn try_start_session(
        &mut self,
        plan: StartPlan,
        probed: Probed,
    ) -> Result<LoadOutcome, String> {
        let Probed {
            source_sample_rate,
            source_codec,
            source_bit_depth,
            source_channels,
            seekable,
            replay_gain,
            ..
        } = probed;
        let StartPlan {
            token,
            worker,
            duration,
            transition,
            leading_silence,
            start_at,
            album_context,
            service_replay_gain,
            mix,
        } = plan;

        self.drop_queued();
        // A planned mix outranks the transition: it takes the outgoing session first.
        let mixing = self.take_mix_outgoing(mix.as_ref());
        let mixed = mixing.is_some();
        let fade = match transition {
            Transition::Crossfade(fade) if !fade.is_zero() => Some(fade),
            _ => None,
        };
        let paused = self.paused.load(Ordering::Relaxed);
        let honor_pause = paused && (fade.is_some() || transition == Transition::Gapless);
        // Crossfade needs a live, audible outgoing session and an open stream.
        // The fade runs at the LIVE config — the incoming worker resamples to it
        // — so a source-rate mismatch (YT mixes 48kHz Opus and 44.1kHz AAC
        // freely) doesn't silently downgrade the fade to a hard cut. While
        // paused we fall back to an immediate switch and stay paused instead of
        // blasting audio through the user's pause; a drained (ended) outgoing
        // session has nothing left to fade out. Take the outgoing session here
        // so the invariant ("a fade has an outgoing") is local.
        let live_config = self.sink.config();
        let outgoing = fade
            .filter(|_| !paused && self.rt_tx.is_some())
            .and_then(|fade| Some((fade, live_config?)))
            .and_then(|(fade, config)| {
                self.current
                    .take_if(|c| !c.ended)
                    .map(|session| (fade, config, session))
            });
        // Gapless queues behind a current session that still has audio left,
        // at the live config like a fade, and never under a running fade.
        let gapless_config = live_config.filter(|_| {
            transition == Transition::Gapless
                && self.rt_tx.is_some()
                && self.fading.is_none()
                && self.current.as_ref().is_some_and(|current| !current.ended)
        });
        let gapless = gapless_config.is_some();

        // Branch only on the fade decision; the ring/start/swap/install tail is
        // shared. `config`, `fade_frames`, and `crossfaded` capture the delta.
        let (config, fade, crossfaded) = if let Some((config, outgoing, start)) = mixing {
            self.stop_fading();
            self.fading = Some(outgoing);
            self.fade_generation += 1;
            let generation = self.fade_generation;
            (config, Some(Blend::Overlay { start, generation }), true)
        } else if let Some((fade, config, outgoing)) = outgoing {
            // Past the outgoing track's end the fade would only hold up the switch.
            let speed = self.speed.load(Ordering::Relaxed);
            let fade = audible_left(&outgoing, config, speed).map_or(fade, |left| fade.min(left));
            self.stop_fading();
            self.fading = Some(outgoing);
            self.fade_generation += 1;
            let fade_frames = (fade.as_secs_f64() * config.sample_rate as f64).round() as u64;
            let generation = self.fade_generation;
            (
                config,
                Some(Blend::Crossfade {
                    frames: fade_frames.max(1),
                    generation,
                }),
                true,
            )
        } else if let Some(config) = gapless_config {
            (config, None, false)
        } else {
            // Immediate switch: reopen at the source's preferred rate when it
            // differs (Source mode only; System mode keeps the device at its
            // default rate and the worker resamples). Everything fallible
            // happens BEFORE the outgoing sessions are retired, so a failed
            // start leaves the prior track playing (matching the failed-load
            // contract) instead of half-torn-down state under a stale status.
            let desired_rate = self.desired_output_rate(source_sample_rate);
            self.sink.set_source_bit_depth(source_bit_depth);
            // A closed sink can hold on to a device that has gone; only `open` picks one anew.
            let reopen = if live_config.is_some() && self.rt_tx.is_some() {
                match self.sink.probe_config(desired_rate) {
                    Ok(desired_config) => paused || live_config != Some(desired_config),
                    Err(e) => return Err(self.abort_start(worker, e)),
                }
            } else {
                true
            };
            if reopen && let Err(e) = self.open_output(desired_rate) {
                return Err(self.abort_start(worker, e));
            }
            let Some(config) = self.sink.config() else {
                return Err(self.abort_start(worker, "no output stream".to_string()));
            };

            if let Some(current) = self.current.take() {
                self.retire_session(current);
            }
            self.stop_fading();

            (config, None, false)
        };

        // The stream's own tags describe the exact bytes being decoded, so
        // they win; the server's values fill in what a transcode stripped.
        let gain = Arc::new(AtomicU32::new(
            self.replay_gain_settings
                .linear_gain_with_fallback(replay_gain, service_replay_gain, album_context)
                .to_bits(),
        ));
        let RingParts {
            producer,
            written,
            drift,
            played,
            eof,
            starved,
            quiet,
            loud_blocks,
            rt_session,
        } = make_ring(config, gain.clone());
        // Only a track that really crossfades in has dead air worth dropping;
        // a planned mix enters exactly where the plan says.
        let lead_trim = (crossfaded && !mixed && leading_silence == LeadingSilence::Trim)
            .then(|| played.clone());
        let _ = worker.cmd_tx.send(WorkerCmd::Start {
            producer,
            written: written.clone(),
            drift: drift.clone(),
            lead_trim,
            channels: config.channels,
            sample_rate: config.sample_rate,
            start_at,
            epoch: 0,
            mix: mix.filter(|_| mixed).map(|incoming| incoming.mix),
        });

        let session = Session {
            token,
            worker,
            written,
            drift,
            played,
            eof_flag: eof,
            starved,
            quiet,
            loud_blocks,
            loud_seen: 0,
            silence_reported: false,
            stalled_at: None,
            gain,
            replay_gain,
            service_replay_gain,
            album_context,
            base_micros: start_at.unwrap_or(Duration::ZERO).as_micros() as u64,
            duration,
            seekable,
            source_sample_rate,
            source_codec,
            source_bit_depth,
            source_channels,
            eof: false,
            ended: false,
            drained_at: None,
            ring_epoch: 0,
            mix_start: None,
            cancelled_plan: None,
        };
        if gapless {
            self.send_rt(RtCmd::Queue {
                session: rt_session,
                id: token,
            });
            self.queued = Some(session);
        } else {
            self.send_rt(RtCmd::Swap {
                session: rt_session,
                fade,
            });
            self.current = Some(session);
            self.last_token = token;
            if honor_pause {
                self.sink.pause();
            } else if std::mem::take(&mut self.hold_pending) {
                self.paused.store(true, Ordering::Relaxed);
                self.sink.pause();
            } else if !crossfaded {
                self.paused.store(false, Ordering::Relaxed);
                if let Err(e) = self.sink.play() {
                    tracing::warn!(error = %e, "failed to start output stream");
                }
            }
        }
        Ok(LoadOutcome {
            crossfaded,
            gapless,
            mixed,
        })
    }

    /// The live session `mix` answers, with the output config and its mix
    /// start, when its worker armed the plan, playback is still `MIX_LEAD`
    /// short of the start, and the stream can blend now.
    fn take_mix_outgoing(
        &mut self,
        mix: Option<&IncomingMix>,
    ) -> Option<(SinkConfig, Session, MixStart)> {
        let (config, start) = self.mix_ready(mix?)?;
        let outgoing = self.current.take()?;
        Some((config, outgoing, start))
    }

    /// The output config and mix start `mix` would enter on, see `take_mix_outgoing`.
    fn mix_ready(&self, mix: &IncomingMix) -> Option<(SinkConfig, MixStart)> {
        let from_token = mix.from_token;
        if self.paused.load(Ordering::Relaxed) || self.rt_tx.is_none() {
            return None;
        }
        let config = self.sink.config()?;
        let lead = mix_lead_samples(config);
        let current = self
            .current
            .as_ref()
            .filter(|current| current.token == from_token && !current.ended)?;
        let played = current.played.load(Ordering::Relaxed);
        let start = current
            .mix_start
            .clone()
            .filter(|start| match start.mark() {
                MixMark::Armed => true,
                MixMark::At(index) => index >= played.saturating_add(lead),
                MixMark::Pending | MixMark::Refused => false,
            })?;
        Some((config, start))
    }

    /// A load whose mix cannot play starts nothing: the outgoing track keeps
    /// playing past its dropped plan, and the caller picks the transition.
    fn refuse_mix_load(&mut self, plan: StartPlan, reply: Option<LoadReply>, from_token: u64) {
        self.cancel_plan(from_token);
        self.retire_worker(plan.worker);
        if let Some(reply) = reply {
            let _ = reply.send(Err(Failure {
                kind: FailureKind::MixMissed,
                message: "the planned mix cannot play".to_string(),
            }));
        }
        self.emit(Event::MixMissed { token: from_token });
        self.publish();
    }

    /// A live plan with no incoming deck installed, whose start playback is
    /// within `MIX_LEAD` of: `mix_ready` would refuse any load from here on,
    /// and left alone the worker's outgoing deck would fade the track out and
    /// end it at the mix end. Drop it while the seek back still lands before
    /// the start, so the track plays on.
    fn drop_unmixable_plan(&mut self) {
        let Some(config) = self.sink.config() else {
            return;
        };
        let Some(current) = self.current.as_ref() else {
            return;
        };
        let Some(MixMark::At(index)) = current.mix_start.as_ref().map(MixStart::mark) else {
            return;
        };
        let played = current.played.load(Ordering::Relaxed);
        if index >= played.saturating_add(mix_lead_samples(config)) {
            return;
        }

        let token = current.token;
        self.cancel_plan(token);
    }

    /// Drops the live session's plan. Its worker disarms an armed one; once
    /// the decode has passed the start, the ring already holds the outgoing
    /// deck up to the mix end, so a seek to where playback is replaces it.
    fn cancel_plan(&mut self, token: u64) {
        // The incoming deck is installed and the planned track already fades:
        // the overlay lives in the RT, so seek the track back to where it is.
        if self
            .fading
            .as_ref()
            .is_some_and(|fading| fading.token == token)
        {
            self.recover_live_mix(token);
            return;
        }
        let Some(current) = self
            .current
            .as_mut()
            .filter(|current| current.token == token)
        else {
            return;
        };
        let Some(start) = current.mix_start.take() else {
            return;
        };
        let live = matches!(start.mark(), MixMark::At(_));
        if !live {
            let _ = current.worker.cmd_tx.send(WorkerCmd::CancelMix);
            current.cancelled_plan = Some(start);
            return;
        }

        self.recover_live_mix(token);
    }

    /// Seeks the session to where playback is, replacing the ring that holds
    /// its outgoing deck.
    fn recover_live_mix(&mut self, token: u64) {
        let Some(current) = self.fading.as_ref().or(self.current.as_ref()) else {
            return;
        };
        let Some(config) = self.sink.config() else {
            return;
        };
        let position = super::position_from(
            current.base_micros,
            &current.played,
            &current.drift,
            config.channels as u32,
            config.sample_rate,
            self.speed.load(Ordering::Relaxed),
            current.duration,
        );
        self.handle_seek(position, Some(token), EndGuard::Off);
    }

    /// Hands the plan to the live session's worker, which arms or refuses it.
    /// A session that cannot seek, or that has an outgoing track fading, could
    /// not recover from a plan cancelled once it runs (see `cancel_plan`), so
    /// those refuse it up front.
    fn handle_plan(&mut self, token: u64, at: Duration, mix: DeckMix) {
        let fading = self.fading.is_some();
        let Some(current) = self.current.as_mut().filter(|current| {
            current.token == token && !current.eof && !current.ended && current.seekable && !fading
        }) else {
            self.emit(Event::MixMissed { token });
            return;
        };
        let start = MixStart::pending();
        current.mix_start = Some(start.clone());
        let _ = current
            .worker
            .cmd_tx
            .send(WorkerCmd::Mix { at, mix, start });
    }

    /// Stop a worker and detach its join handle into the graveyard. Never
    /// joined on the command path — a worker stuck in network I/O must not
    /// stall the actor.
    fn retire_worker(&mut self, worker: WorkerHandle) {
        let _ = worker.cmd_tx.send(WorkerCmd::Stop);
        self.graveyard.push(worker.join);
    }

    /// Stop and detach a session's worker into the graveyard.
    fn retire_session(&mut self, session: Session) {
        self.retire_worker(session.worker);
    }

    fn drop_queued(&mut self) {
        if let Some(queued) = self.queued.take() {
            self.send_rt(RtCmd::Unqueue(queued.token));
            self.retire_session(queued);
        }
    }

    /// Stop the outgoing crossfade session, if any.
    fn stop_fading(&mut self) {
        if let Some(fading) = self.fading.take() {
            self.retire_session(fading);
        }
    }

    fn handle_speed(&mut self, speed: f32) {
        if !speed.is_finite() {
            return;
        }
        let permille = (speed.clamp(0.5, 2.0) * 1_000.).round() as u32;
        if self.speed.load(Ordering::Relaxed) == permille {
            return;
        }
        let active = self.fading.as_ref().or(self.current.as_ref());
        if active.is_some_and(|s| !s.seekable) {
            self.speed.store(permille, Ordering::Relaxed);
            self.publish();
            return;
        }
        let status = self.status.load();
        let here = if self.fading.is_some() {
            status
                .fading_position()
                .unwrap_or_else(|| status.position())
        } else {
            status.position()
        };
        self.speed.store(permille, Ordering::Relaxed);
        if active.is_some() {
            self.handle_seek(here, None, EndGuard::Off);
        }
        self.publish();
    }

    fn handle_seek(&mut self, target: Duration, expect_token: Option<u64>, guard: EndGuard) {
        let Some(config) = self.sink.config() else {
            return;
        };

        // The seek targets the visible track: during a crossfade that's the
        // outgoing (fading) session, otherwise the current one. Decide up front,
        // before any teardown:
        //   - a token that no longer matches the visible session means a
        //     crossfade promoted a different track since the caller issued the
        //     seek — drop it rather than scrub the wrong track;
        //   - seeking out of a non-seekable outgoing source (radio) must leave
        //     the fade running, not retire the incoming session and strand the
        //     RT mid-fade.
        match self.fading.as_ref().or(self.current.as_ref()) {
            None => return,
            Some(visible) if expect_token.is_some_and(|t| t != visible.token) => {
                tracing::debug!("dropping seek for a superseded session");
                return;
            }
            Some(visible) if !visible.seekable => {
                tracing::debug!("ignoring seek on a non-seekable source");
                return;
            }
            Some(_) => {}
        }
        self.drop_queued();

        // Cancel the fade and seek the outgoing (visible) worker in place — it
        // is still alive as the fading session, so no re-resolve. The incoming
        // session is dropped, and last_token follows the promotion so
        // subsequent PhaseChanged/idle events name the session that actually
        // plays, not the retired incoming one.
        if let Some(outgoing) = self.fading.take() {
            if let Some(incoming) = self.current.take() {
                self.retire_session(incoming);
            }
            self.last_token = outgoing.token;
            self.current = Some(outgoing);
        }

        let Some(current) = &mut self.current else {
            return;
        };
        // Captured before the latch is cleared below; drives the resume rule.
        let revive_from_ended = current.ended;
        // The worker drops a planned mix with the old ring.
        let dropped_plan = current.mix_start.take().map(|_| current.token);
        current.cancelled_plan = None;

        // Keep a guard gap before the end so a seek can't land past the last
        // packet. A recovery resumes where
        // playback is, so clamping would replay what was already heard.
        let target = match guard {
            EndGuard::Off => target,
            EndGuard::Keep if current.duration > SEEK_END_GUARD => {
                target.min(current.duration - SEEK_END_GUARD)
            }
            EndGuard::Keep => Duration::ZERO,
        };

        // Fresh ring: pre-seek samples die with the old one, no drain races. Bump
        // the ring generation first so a pre-seek Eof still in flight from the
        // worker is dropped instead of ending the seeked session.
        current.ring_epoch += 1;
        let ring = make_ring(config, current.gain.clone());
        let _ = current.worker.cmd_tx.send(WorkerCmd::Seek {
            target,
            producer: ring.producer,
            written: ring.written.clone(),
            drift: ring.drift.clone(),
            // The live config rides along: a device rebuild may have changed
            // the rate/channels since this session's Start, and the decode
            // must retarget with the ring or play at the wrong pitch.
            channels: config.channels,
            sample_rate: config.sample_rate,
            epoch: current.ring_epoch,
        });
        current.written = ring.written;
        current.drift = ring.drift;
        current.played = ring.played;
        current.eof_flag = ring.eof;
        current.starved = ring.starved;
        current.quiet = ring.quiet;
        current.loud_blocks = ring.loud_blocks;
        current.loud_seen = 0;
        current.silence_reported = false;
        current.stalled_at = current.stalled_at.map(|_| 0);
        current.base_micros = target.as_micros() as u64;
        current.eof = false;
        // Seeking an ended session revives its parked worker.
        current.ended = false;
        current.drained_at = None;

        let rt_session = ring.rt_session;
        self.send_rt(RtCmd::Swap {
            session: rt_session,
            fade: None,
        });
        if let Some(token) = dropped_plan {
            self.emit(Event::MixMissed { token });
        }
        // Seeking a track out of its ended state resumes playback: `Ended` is
        // terminal and end-of-queue quiesced the device, so scrubbing back in
        // is an intent to listen. A seek on a merely-paused track (ended ==
        // false) never reaches here and stays paused.
        if revive_from_ended {
            self.paused.store(false, Ordering::Relaxed);
            if let Err(e) = self.sink.play() {
                tracing::warn!(error = %e, "failed to resume output stream on seek revive");
            }
        }
        self.publish();
    }

    fn handle_stop(&mut self, pause_device: bool) {
        self.discard_pending();
        self.stop_live(pause_device);
    }

    fn stop_live(&mut self, pause_device: bool) {
        self.drop_queued();
        if let Some(current) = self.current.take() {
            self.retire_session(current);
        }
        self.stop_fading();
        // A paused stream keeps what the device buffered and would open the next track with it.
        if self.paused.load(Ordering::Relaxed) || (pause_device && self.target.is_none()) {
            self.close_output();
        } else {
            self.send_rt(RtCmd::DropAll);
            if pause_device {
                self.sink.pause();
            }
        }
        self.paused.store(false, Ordering::Relaxed);
        self.publish();
    }

    /// The output it was on keeps playing until the target opens, so a
    /// target that refuses leaves playback where it was.
    fn play_on(&mut self, link: super::TargetLink, mut sink: Box<dyn AudioSink>) {
        let target = link.id();
        // Lost between connecting and now: a loss from here on arrives after the sink is in.
        if link.is_lost() {
            sink.close();
            self.emit(Event::TargetRefused {
                target,
                staying: self.target,
            });
            return;
        }
        let previous = std::mem::replace(&mut self.sink, sink);
        let previous_target = self.target.replace(target);
        // A deliberate move is no burst of device errors to debounce.
        self.last_output_rebuild = None;
        if self.handle_device_error(false, true) {
            // Coalesced errors from the stream just parked are not the target's.
            self.pending_device_rebuild = None;
            let mut previous = previous;
            previous.close();
            if previous_target.is_none() {
                self.parked = Some(previous);
            }
            return;
        }
        let mut refused = std::mem::replace(&mut self.sink, previous);
        refused.close();
        self.target = previous_target;
        self.publish();
        self.emit(Event::TargetRefused {
            target,
            staying: previous_target,
        });
    }

    fn play_here(&mut self) {
        let Some(local) = self.parked.take() else {
            return;
        };
        self.target = None;
        let mut gone = std::mem::replace(&mut self.sink, local);
        self.last_output_rebuild = None;
        self.handle_device_error(false, true);
        gone.close();
    }

    /// Reopen the output for a changed setting: a live stream reloads, as on a move, instead of failing.
    /// The user asked for it, so this is no device change to hold paused on.
    fn reopen_for_settings(&mut self) {
        self.handle_device_error(false, true);
    }

    /// The output stream died (device unplugged, format lost), or is `moving`
    /// to another sink. Rebuild it and resume the current session at its last
    /// position via the seek protocol. False when a target refused to open,
    /// with the session left untouched for `play_on` to hand back.
    fn handle_device_error(&mut self, device_lost: bool, moving: bool) -> bool {
        // Nothing plays, so a device to be held alone stays free until a track needs it.
        if self.current.is_none() && self.sink.exclusive() {
            self.pending_device_rebuild = None;
            self.pending_rebuild_deliberate = false;
            self.close_output();
            self.sink.refresh_route();
            self.publish();
            return true;
        }
        // The dead stream's callback can emit a burst of errors; rebuild once.
        // Coalesce rather than drop: a genuine device change arriving inside
        // the window (the same hot-plug produces both signals) must still be
        // honored, on the next tick, or playback stays on the wrong device.
        if self
            .last_output_rebuild
            .is_some_and(|at| at.elapsed() < Duration::from_millis(500))
        {
            self.pending_device_rebuild =
                Some(self.pending_device_rebuild.unwrap_or(false) | device_lost);
            self.pending_rebuild_deliberate |= moving;
            return true;
        }
        self.pending_device_rebuild = None;
        self.pending_rebuild_deliberate = false;
        self.last_output_rebuild = Some(Instant::now());

        let was_playing = self.current.is_some() && !self.paused.load(Ordering::Relaxed);
        // A move silences the old output while the target opens: nothing it
        // plays on (or a queued track it moves on to) is heard twice.
        let held = moving && !self.paused.swap(true, Ordering::Relaxed);
        let position = self.status.load().position();
        let source_rate =
            self.desired_output_rate(self.current.as_ref().and_then(|c| c.source_sample_rate));

        // A gapless or crossfaded start plays on the open stream and leaves the depth to the next open.
        self.sink
            .set_source_bit_depth(self.current.as_ref().and_then(|c| c.source_bit_depth));
        // Opened first, so a target that refuses finds the crossfade and queue as they were.
        let opened = self.open_output(source_rate);
        if held {
            self.paused.store(false, Ordering::Relaxed);
        }
        if let Err(e) = &opened
            && moving
            && self.target.is_some()
        {
            tracing::warn!(error = %e, "the target refused the output");
            return false;
        }
        let retired_fading = self.fading.take().map(|fading| {
            let from_token = fading.token;
            self.retire_session(fading);
            from_token
        });
        // The rebuilt callback starts without the queued ring; the outgoing
        // session then ends normally and the controller loads the next track.
        // Told before the publish, so the phase reported next is the current track's.
        if let Some(token) = self.queued.as_ref().map(|queued| queued.token) {
            self.drop_queued();
            self.emit(Event::Unqueued { token });
        }

        match opened {
            Ok(_) => {
                let resumable = self.current.as_ref().is_some_and(|c| c.seekable);
                if resumable {
                    tracing::info!(device_lost, "output stream rebuilt; reseeking in place");
                    self.handle_seek(position, None, EndGuard::Off);
                } else if let Some(current) = self.current.take() {
                    // Non-seekable (radio): the controller has to re-load.
                    let token = current.token;
                    self.retire_session(current);
                    if moving {
                        // Before the publish reports it idle, so the session still sees what it intended.
                        self.emit(Event::Interrupted {
                            token,
                            resume: was_playing,
                        });
                    } else {
                        self.emit(Event::Error {
                            token,
                            message: "output stream lost".to_string().into(),
                        });
                    }
                }
                // The user chooses whether a device CHANGE keeps playing on the
                // new output or holds paused there (unplugged headphones
                // shouldn't blast the speakers). A same-device stall recovery
                // is not a device change — it just keeps playing.
                if device_lost
                    && was_playing
                    && self.device_change_behavior == config::DeviceChangeBehavior::Pause
                    && self.current.is_some()
                {
                    self.paused.store(true, Ordering::Relaxed);
                }
                if self.paused.load(Ordering::Relaxed) {
                    self.sink.pause();
                }
            }
            Err(e) => {
                tracing::error!(error = %e, "failed to rebuild output stream");
                let token = self.last_token;
                self.handle_stop(false);
                // The stream that errored is gone; its callback will never run
                // again, so no Retired can ever come back. Abandon the RT
                // bookkeeping (rings died with the stream) or the outstanding
                // count wedges the loop out of parking forever.
                self.rt_tx = None;
                self.retire_rx = None;
                self.rt_rings_outstanding = 0;
                self.emit(Event::Error {
                    token,
                    message: format!("output device lost: {e}").into(),
                });
            }
        }
        self.publish();
        if let (Some(from_token), Some(current)) = (retired_fading, self.current.as_ref()) {
            self.emit(Event::TrackSwitched {
                token: current.token,
                from_token,
            });
        }
        true
    }

    fn tick(&mut self) {
        // Each step publishes if (and only if) it changed observable state, so
        // a steady Playing tick allocates nothing: position reads live off the
        // shared atomic in the last-published status.
        if let Some(device_lost) = self.pending_device_rebuild
            && self
                .last_output_rebuild
                .is_none_or(|at| at.elapsed() >= Duration::from_millis(500))
        {
            self.handle_device_error(device_lost, self.pending_rebuild_deliberate);
        }
        self.reap_rt_retired();
        self.start_probed();
        self.latch_drain_complete();
        self.report_stall();
        self.report_silence();
        self.report_refused_mix();
        self.drop_unmixable_plan();
        self.recover_cancelled_mix();
        self.emit_throttled_position();

        // Finished detached workers just get dropped (JoinHandle drop detaches);
        // live ones are re-checked next tick.
        self.graveyard.retain(|handle| !handle.is_finished());
    }

    /// Resources the RT callback shipped back: drop rings here (never on the
    /// audio thread), finish crossfades and promote a gapless session. Each
    /// Retired balances a Swap or a Queue.
    fn reap_rt_retired(&mut self) {
        let mut fade_completed = false;
        let mut advanced = None;
        let mut retired = 0usize;
        if let Some(retire_rx) = &self.retire_rx {
            while let Ok(msg) = retire_rx.try_recv() {
                retired += 1;
                // Only the CURRENT fade's completion counts: a stale one raced
                // the start of a newer fade, and completing on it would retire
                // the new outgoing session at fade start.
                if matches!(msg, Retired::FadeComplete(_, generation)
                    if generation == self.fade_generation)
                {
                    fade_completed = true;
                }
                if let Retired::Advanced(_, id) = msg {
                    advanced = Some(id);
                }
            }
        }
        self.rt_rings_outstanding = self.rt_rings_outstanding.saturating_sub(retired);

        // Emit TrackSwitched only when an outgoing session actually retired: a
        // FadeComplete can race a seek that already cancelled the fade, and
        // that must not fabricate a switch. The status goes out first, so a
        // subscriber that reads it on the event sees the new track.
        if fade_completed && let Some(outgoing) = self.fading.take() {
            let from_token = outgoing.token;
            self.retire_session(outgoing);
            self.publish();
            if let Some(token) = self.current.as_ref().map(|c| c.token) {
                self.emit(Event::TrackSwitched { token, from_token });
            }
        }

        // An id the actor no longer holds was dropped after the callback took
        // it over; the `Unqueue` already sent retires it there.
        if let Some(next) = self.queued.take_if(|queued| advanced == Some(queued.token)) {
            let token = next.token;
            let from_token = self.current.replace(next).map(|outgoing| {
                let from_token = outgoing.token;
                self.retire_session(outgoing);
                from_token
            });
            self.last_token = token;
            self.publish();
            if let Some(from_token) = from_token {
                self.emit(Event::TrackSwitched { token, from_token });
            }
        }
    }

    /// Drain-complete: the worker hit EOF and the audio callback has played
    /// everything it wrote, and the device its buffer after that: whatever the
    /// end leads to may pause or reopen it. Exactly-once by the `ended` latch.
    fn latch_drain_complete(&mut self) {
        // While an outgoing track still has audio to fade out, the switch has
        // not happened: B ending now would cut A off. It ends once the switch
        // is reported, or once A has run dry too and the fade can never finish.
        let fading_audible = self.fading.as_ref().is_some_and(|fading| !drained(fading));
        if self.queued.is_some() || fading_audible {
            return;
        }
        let paused = self.paused.load(Ordering::Relaxed);
        let latency =
            Duration::from_micros(self.sink.output_latency_micros().load(Ordering::Relaxed));
        let ended_token = match &mut self.current {
            Some(current) if !current.ended && drained(current) => {
                if paused {
                    current.drained_at = None;
                    return;
                }
                let drained_at = *current.drained_at.get_or_insert_with(Instant::now);
                if drained_at.elapsed() < latency.min(DRAIN_LATENCY_CAP) {
                    return;
                }
                current.ended = true;
                Some(current.token)
            }
            _ => None,
        };
        if let Some(token) = ended_token {
            // emit() wakes the platform run loop, so the subscriber's
            // auto-advance fires without waiting for a poll tick; by then the
            // status already says the track ended.
            self.publish();
            self.emit(Event::Ended { token });
        }
    }

    /// A stall is the callback running dry before the end of the track; it lasts until audio plays past where it stopped.
    fn report_stall(&mut self) {
        let paused = self.paused.load(Ordering::Relaxed);
        let Some(current) = self.current.as_mut() else {
            return;
        };
        let starved = current.starved.swap(false, Ordering::Relaxed);
        let played = current.played.load(Ordering::Relaxed);
        let token = current.token;
        let event = match current.stalled_at {
            Some(at) if !starved && played > at => {
                current.stalled_at = None;
                Event::Resumed { token }
            }
            None if starved && !paused && !current.eof && !current.ended => {
                current.stalled_at = Some(played);
                Event::Stalled { token }
            }
            _ => return,
        };
        self.emit(event);
    }

    /// Tells subscribers once when the visible session has gone quiet; the
    /// callback only counts, so nothing here touches the audio thread.
    fn report_silence(&mut self) {
        // The outgoing track stays the audible one until the switch; the
        // incoming one is reported once it is alone, not into a pending switch.
        if self.fading.is_some() {
            return;
        }
        let Some(config) = self.sink.config() else {
            return;
        };
        let paused = self.paused.load(Ordering::Relaxed);
        let Some(current) = self.current.as_mut() else {
            return;
        };
        let min_samples = (super::SILENCE_MIN_SPAN.as_secs_f64()
            * config.sample_rate as f64
            * config.channels as f64) as u64;
        // Audible sound since the last poll ends the silent run, even if a new one began.
        let loud_blocks = current.loud_blocks.load(Ordering::Relaxed);
        if loud_blocks != current.loud_seen {
            current.loud_seen = loud_blocks;
            current.silence_reported = false;
        }
        let quiet = current.quiet.load(Ordering::Relaxed);
        if paused || current.ended || current.silence_reported || quiet < min_samples {
            return;
        }
        current.silence_reported = true;
        let token = current.token;
        let position = self.status.load().position();
        self.emit(Event::Silent { token, position });
    }

    /// A cancelled plan whose mix the worker had already begun: the ring holds
    /// the outgoing deck up to the mix end, so seek to where playback is.
    fn recover_cancelled_mix(&mut self) {
        let Some(current) = self.current.as_mut() else {
            return;
        };
        let Some(start) = current.cancelled_plan.as_ref() else {
            return;
        };
        match start.mark() {
            MixMark::Pending | MixMark::Armed => return,
            MixMark::Refused => {
                current.cancelled_plan = None;
                return;
            }
            MixMark::At(_) => {}
        }

        current.cancelled_plan = None;
        let token = current.token;
        self.recover_live_mix(token);
    }

    /// A worker that had already decoded past its plan's `at` refused it.
    fn report_refused_mix(&mut self) {
        let mut refused = [None; 2];
        for (slot, session) in refused
            .iter_mut()
            .zip([self.current.as_mut(), self.fading.as_mut()])
        {
            let Some(session) = session else {
                continue;
            };
            if session
                .mix_start
                .take_if(|start| start.mark() == MixMark::Refused)
                .is_some()
            {
                *slot = Some(session.token);
            }
        }
        for token in refused.into_iter().flatten() {
            self.emit(Event::MixMissed { token });
        }
    }

    /// Position once per second while playing — subscribers render seconds,
    /// and every event is a wakeup on their side.
    fn emit_throttled_position(&mut self) {
        if self.phase() != Phase::Playing {
            return;
        }
        let position = self.status.load().position();
        if let Some(token) = self.current.as_ref().map(|c| c.token) {
            let mark = (token, position.as_secs());
            if self.last_position_emitted != Some(mark) {
                self.last_position_emitted = Some(mark);
                self.emit(Event::Position { token, position });
            }
        }
        // MPRIS reads position on demand from this stored value.
        #[cfg(target_os = "linux")]
        systemint::update_position(position.as_secs_f64());
    }

    fn phase(&self) -> Phase {
        match &self.current {
            None => Phase::Idle,
            Some(c) if c.ended => Phase::Ended,
            Some(_) if self.paused.load(Ordering::Relaxed) => Phase::Paused,
            Some(_) => Phase::Playing,
        }
    }

    fn publish(&mut self) {
        let phase = self.phase();
        let config = self.sink.config();
        let paused = self.paused.load(Ordering::Relaxed);
        let channels = config.map(|c| c.channels as u32).unwrap_or(0);
        let sample_rate = config.map(|c| c.sample_rate).unwrap_or(0);
        let pending_token = self.pending.as_ref().map(|p| p.plan.token);
        let fading = self.fading.as_ref().map(|f| FadingStatus {
            token: f.token,
            duration: f.duration,
            base_micros: f.base_micros,
            played_samples: f.played.clone(),
            drift_micros: f.drift.clone(),
        });
        let output_latency_micros = self.sink.output_latency_micros();
        let route = self.sink.route();
        let output_changed = route.as_ref() != self.output.as_deref();
        if output_changed {
            self.output = route.map(Arc::new);
        }
        let output = self.output.clone();
        let speed_permille = self.speed.load(Ordering::Relaxed);
        let status = match &self.current {
            Some(current) => {
                let source_rate = current.source_sample_rate.unwrap_or(sample_rate);
                let effective_src =
                    ((u64::from(source_rate) * u64::from(speed_permille)) / 1_000) as u32;
                let resampled_to =
                    (sample_rate > 0 && effective_src > 0 && effective_src != sample_rate)
                        .then_some(sample_rate);
                let linear_rg = f32::from_bits(current.gain.load(Ordering::Relaxed));
                let replay_gain_db = (linear_rg > 0.0 && (linear_rg - 1.0).abs() >= 1e-4)
                    .then(|| 20.0 * linear_rg.log10());
                let mut signal = super::SignalPath {
                    source_codec: current.source_codec.clone(),
                    source_sample_rate: source_rate,
                    source_bit_depth: current.source_bit_depth,
                    source_channels: current.source_channels.unwrap_or(channels),
                    resampled_to,
                    replay_gain_db,
                    eq_active: self.eq_settings.enabled
                        && crate::eq::PreparedEq::from_settings(&self.eq_settings, sample_rate)
                            .modifies_audio(),
                    channel_mode: self.channel_mode,
                    speed: speed_permille as f32 / 1000.0,
                    volume: self.raw_volume,
                    output_device: output
                        .as_ref()
                        .map(|route| route.name.clone())
                        .unwrap_or_default(),
                    output_mode: config.map(|c| c.mode).unwrap_or_default(),
                    output_sample_rate: sample_rate,
                    output_channels: channels,
                    output_bit_depth: config.and_then(|c| c.bit_depth),
                    output_format: config
                        .map(|c| c.sample_format.to_string())
                        .unwrap_or_default(),
                    buffer_frames: config.map(|c| c.buffer_frames).unwrap_or(0),
                    bit_perfect: false,
                };
                signal.bit_perfect = signal.compute_bit_perfect()
                    && signal.source_channels == channels
                    && self.fading.is_none();
                EngineStatus {
                    token: current.token,
                    phase,
                    paused,
                    duration: current.duration,
                    pending_token,
                    fading,
                    base_micros: current.base_micros,
                    played_samples: current.played.clone(),
                    drift_micros: current.drift.clone(),
                    channels,
                    sample_rate,
                    speed_permille,
                    output_latency_micros,
                    output,
                    signal_path: Some(Arc::new(signal)),
                }
            }
            None => EngineStatus {
                token: self.last_token,
                phase,
                paused,
                duration: Duration::ZERO,
                pending_token,
                fading,
                base_micros: 0,
                played_samples: Arc::new(AtomicU64::new(0)),
                drift_micros: Arc::default(),
                channels: 0,
                sample_rate: 0,
                speed_permille,
                output_latency_micros,
                output,
                signal_path: None,
            },
        };
        let next_signal = status.signal_path.clone();
        let signal_changed =
            next_signal.is_some() && next_signal.as_deref() != self.last_signal_path.as_deref();
        self.last_signal_path = next_signal;
        self.status.store(Arc::new(status));

        if output_changed {
            self.emit(Event::OutputChanged);
        } else if signal_changed {
            self.emit(Event::SignalPathChanged);
        }
        if phase != self.last_phase {
            self.last_phase = phase;
            self.emit(Event::PhaseChanged {
                token: self.last_token,
                phase,
            });
        }
    }

    fn emit(&mut self, event: Event) {
        if self.events.is_empty() {
            return;
        }
        let is_position = matches!(event, Event::Position { .. });
        let mut delivered = false;
        self.events.retain(|tx| match tx.send(event.clone()) {
            Ok(()) => {
                delivered = true;
                true
            }
            Err(_) => false,
        });
        if delivered && !is_position {
            // Waking tokio isn't enough on platforms where the app main loop
            // itself may be parked (tao/CFRunLoop).
            #[cfg(any(target_os = "android", target_os = "macos"))]
            systemint::wake_run_loop();
        }
    }

    fn send_rt(&mut self, cmd: RtCmd) {
        // Each Swap hands the RT a new ring consumer it will later ship back as
        // a Retired message; track the balance so the loop knows when the RT is
        // empty and it can park.
        if matches!(cmd, RtCmd::Swap { .. } | RtCmd::Queue { .. }) {
            self.rt_rings_outstanding += 1;
        }
        if let Some(rt_tx) = &self.rt_tx {
            let _ = rt_tx.send(cmd);
        }
    }

    /// The rate to ask the sink for: the source's native rate in exclusive or
    /// Source mode, `fixed_sample_rate` in Fixed mode, or `None` (device
    /// default) in System mode, where the worker resamples.
    fn desired_output_rate(&self, source_sample_rate: Option<u32>) -> Option<u32> {
        // Nothing mixes behind a held hardware device, so it plays each track at its own rate.
        if self.sink.exclusive() {
            return source_sample_rate;
        }
        match self.sample_rate_mode {
            config::SampleRateMode::Source => source_sample_rate,
            config::SampleRateMode::Fixed => Some(self.fixed_sample_rate),
            config::SampleRateMode::System => None,
        }
    }

    /// (Re)open the output stream with a fresh RT state derived from the
    /// actor-held canonical settings.
    fn open_output(&mut self, desired_sample_rate: Option<u32>) -> Result<SinkConfig, String> {
        let (rt_tx, rt_rx) = std::sync::mpsc::channel();
        let (retire_tx, retire_rx) = std::sync::mpsc::channel();
        let volume = self.volume.clone();
        let paused = self.paused.clone();
        let eq_settings = self.eq_settings.clone();
        let channel_mode = self.channel_mode;
        let meter = Arc::clone(&self.meter);

        let make_cb: DataCallbackFactory = Box::new(move |config: SinkConfig| {
            let mut state = RtState::new(
                rt_rx,
                retire_tx,
                volume,
                paused,
                config.channels,
                config.sample_rate,
                eq_settings,
                channel_mode,
                meter,
            );
            Box::new(move |data: &mut [f32]| state.process(data))
        });

        let config = self.sink.open(desired_sample_rate, make_cb)?;
        self.rt_tx = Some(rt_tx);
        self.retire_rx = Some(retire_rx);
        // The old RT state (and any rings it still held) is dropped with the old
        // stream; the fresh one starts owning nothing.
        self.rt_rings_outstanding = 0;
        Ok(config)
    }

    fn close_output(&mut self) {
        self.sink.close();
        self.rt_tx = None;
        self.retire_rx = None;
        self.rt_rings_outstanding = 0;
    }

    fn teardown(&mut self) {
        // Detach every remaining worker into the graveyard, then join the lot.
        // A pending probe's cmd channel closes when its handle drops, so it
        // needs no explicit Stop.
        if let Some(pending) = self.pending.take() {
            drop(pending.reply);
            self.graveyard.push(pending.plan.worker.join);
        }
        if let Some(current) = self.current.take() {
            self.retire_session(current);
        }
        if let Some(fading) = self.fading.take() {
            self.retire_session(fading);
        }
        if let Some(queued) = self.queued.take() {
            self.retire_session(queued);
        }
        // Closing the sink drops the stream and with it the RT state and any
        // consumers it still owns, unblocking workers stuck on full rings.
        self.close_output();
        if let Some(parked) = &mut self.parked {
            parked.close();
        }

        let joins = std::mem::take(&mut self.graveyard);
        for join in joins {
            // A worker wedged in network I/O can't be joined without hanging
            // shutdown; detach it and let process exit clean it up.
            if join.is_finished() {
                let _ = join.join();
            } else {
                std::thread::sleep(Duration::from_millis(50));
                if join.is_finished() {
                    let _ = join.join();
                }
            }
        }
        self.status.store(Arc::new(EngineStatus::idle()));
    }
}

/// Ring samples of `MIX_LEAD` at the output config.
fn mix_lead_samples(config: SinkConfig) -> u64 {
    (MIX_LEAD.as_secs_f64() * f64::from(config.sample_rate)) as u64 * config.channels as u64
}

/// The worker hit EOF and the callback has played all it wrote.
fn drained(session: &Session) -> bool {
    session.eof && session.played.load(Ordering::Relaxed) >= session.written.load(Ordering::Relaxed)
}

/// How long `session` still sounds: what its ring holds once the decode has
/// ended, before that what its duration leaves. `None` for an unknown length.
fn audible_left(session: &Session, config: SinkConfig, speed_permille: u32) -> Option<Duration> {
    if session.eof {
        let played = session.played.load(Ordering::Relaxed);
        let held = session
            .written
            .load(Ordering::Relaxed)
            .saturating_sub(played);
        let samples_per_second = (config.channels as u64 * u64::from(config.sample_rate)).max(1);
        return Some(Duration::from_secs_f64(
            held as f64 / samples_per_second as f64,
        ));
    }
    if session.duration.is_zero() {
        return None;
    }
    let position = super::position_from(
        session.base_micros,
        &session.played,
        &session.drift,
        config.channels as u32,
        config.sample_rate,
        speed_permille,
        session.duration,
    );
    let speed = f64::from(speed_permille.max(1)) / f64::from(super::SPEED_NORMAL);
    Some((session.duration - position).div_f64(speed))
}

/// Maps a slider position in `0.0..=1.0` to linear amplitude using a
/// normalized logarithmic (dB) taper across a 30 dB range so low levels
/// (5%..20%) stay audible instead of dropping to near-silence like a cubic curve.
fn volume_gain(volume: f32) -> f32 {
    let v = volume.clamp(0.0, 1.0);
    if v <= 0.0 {
        return 0.0;
    }
    if v >= 1.0 {
        return 1.0;
    }
    const RANGE_DB: f32 = 30.0;
    let base = 10.0_f32.powf(RANGE_DB / 20.0);
    (base.powf(v) - 1.0) / (base - 1.0)
}

#[cfg(test)]
mod tests {
    use super::volume_gain;

    #[test]
    fn volume_gain_is_logarithmic_and_audible_at_low_levels() {
        assert_eq!(volume_gain(0.0), 0.0);
        assert_eq!(volume_gain(-0.5), 0.0);
        assert!((volume_gain(1.0) - 1.0).abs() < 1e-6);
        assert!((volume_gain(1.5) - 1.0).abs() < 1e-6);

        // Strictly increasing across the range.
        let low = volume_gain(0.1);
        let twenty = volume_gain(0.2);
        let mid = volume_gain(0.5);
        assert!(low > 0.01, "10% should remain audible, got {low}");
        assert!(
            twenty > 0.03,
            "20% should remain clearly audible, got {twenty}"
        );
        assert!(low < twenty && twenty < mid && mid < 1.0);
        // Logarithmic: 50% sits well below linear 0.5 for smooth perceptual steps.
        assert!(mid < 0.25, "50% should attenuate perceptually, got {mid}");
    }
}
