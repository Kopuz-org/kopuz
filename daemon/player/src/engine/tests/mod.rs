use std::sync::{Arc, Mutex};

use std::time::{Duration, Instant};

use super::sink::{AudioSink, DataCallback, DataCallbackFactory, SinkConfig};

use super::*;

const TEST_CONFIG: SinkConfig = SinkConfig {
    channels: 2,
    sample_rate: 44_100,
};

struct FakeShared {
    callback: Option<DataCallback>,
    opened: Option<SinkConfig>,
    playing: bool,
    play_calls: usize,
    pause_calls: usize,
    open_calls: usize,
    fail_reopen: bool,
    /// How long open() takes, as a slow network target does.
    open_delay: Duration,
    /// The `desired_sample_rate` passed to the most recent open().
    last_open_request: Option<Option<u32>>,
    /// What the next open() lands on — a "device" whose config tests can
    /// switch to exercise rebuild-onto-a-different-rate paths.
    device_config: SinkConfig,
    /// What the last `set_device` asked for.
    device: Option<String>,
    /// The device the last open() landed on, as the real sink reports it.
    opened_on: Option<String>,
    exclusive: bool,
}

impl Default for FakeShared {
    fn default() -> Self {
        Self {
            callback: None,
            opened: None,
            playing: false,
            play_calls: 0,
            pause_calls: 0,
            open_calls: 0,
            fail_reopen: false,
            open_delay: Duration::ZERO,
            last_open_request: None,
            device_config: TEST_CONFIG,
            device: None,
            opened_on: None,
            exclusive: false,
        }
    }
}

#[derive(Clone, Default)]
struct FakeSinkHandle(Arc<Mutex<FakeShared>>);

impl FakeSinkHandle {
    /// Drive the "audio callback" like a device would: ask for `samples`
    /// interleaved f32 samples. Returns silence while paused, like cpal after
    /// `stream.pause()`.
    fn pull(&self, samples: usize) -> Vec<f32> {
        let mut buffer = vec![0.0f32; samples];
        let mut shared = self.0.lock().unwrap();
        if shared.playing
            && let Some(callback) = shared.callback.as_mut()
        {
            callback(&mut buffer);
        }
        buffer
    }

    fn pause_calls(&self) -> usize {
        self.0.lock().unwrap().pause_calls
    }

    fn play_calls(&self) -> usize {
        self.0.lock().unwrap().play_calls
    }

    fn open_calls(&self) -> usize {
        self.0.lock().unwrap().open_calls
    }

    fn last_open_request(&self) -> Option<Option<u32>> {
        self.0.lock().unwrap().last_open_request
    }

    fn is_playing(&self) -> bool {
        self.0.lock().unwrap().playing
    }

    fn set_device_config(&self, config: SinkConfig) {
        self.0.lock().unwrap().device_config = config;
    }
}

struct FakeSink(FakeSinkHandle);

impl AudioSink for FakeSink {
    fn probe_config(&mut self, desired_sample_rate: Option<u32>) -> Result<SinkConfig, String> {
        Ok(SinkConfig {
            channels: TEST_CONFIG.channels,
            sample_rate: desired_sample_rate.unwrap_or(TEST_CONFIG.sample_rate),
        })
    }

    fn open(
        &mut self,
        desired_sample_rate: Option<u32>,
        make_cb: DataCallbackFactory,
    ) -> Result<SinkConfig, String> {
        let delay = self.0.0.lock().unwrap().open_delay;
        std::thread::sleep(delay);
        if self.0.0.lock().unwrap().fail_reopen {
            self.close();
            return Err("device unavailable".into());
        }
        let config = self.0.0.lock().unwrap().device_config;
        let callback = make_cb(config);
        let mut shared = self.0.0.lock().unwrap();
        shared.callback = Some(callback);
        shared.opened = Some(config);
        shared.playing = true;
        shared.open_calls += 1;
        shared.last_open_request = Some(desired_sample_rate);
        shared.opened_on = shared.device.clone();
        Ok(config)
    }

    fn config(&self) -> Option<SinkConfig> {
        self.0.0.lock().unwrap().opened
    }

    fn play(&mut self) -> Result<(), String> {
        let mut shared = self.0.0.lock().unwrap();
        shared.playing = true;
        shared.play_calls += 1;
        Ok(())
    }

    fn pause(&mut self) {
        let mut shared = self.0.0.lock().unwrap();
        shared.playing = false;
        shared.pause_calls += 1;
    }

    fn close(&mut self) {
        let mut shared = self.0.0.lock().unwrap();
        shared.callback = None;
        shared.opened = None;
        shared.playing = false;
    }

    fn set_device(&mut self, device: Option<String>) {
        self.0.0.lock().unwrap().device = device;
    }

    fn set_exclusive(&mut self, exclusive: bool) {
        self.0.0.lock().unwrap().exclusive = exclusive;
    }

    fn exclusive(&self) -> bool {
        self.0.0.lock().unwrap().exclusive
    }

    fn refresh_route(&mut self) {
        let mut shared = self.0.0.lock().unwrap();
        shared.opened_on = shared.device.clone();
    }

    fn route(&self) -> Option<crate::output::OutputRoute> {
        let opened_on = self.0.0.lock().unwrap().opened_on.clone();
        Some(crate::output::OutputRoute {
            name: opened_on.clone().unwrap_or_else(|| "Speakers".into()),
            kind: match opened_on {
                Some(_) => crate::output::OutputKind::AirPlay,
                None => crate::output::OutputKind::BuiltIn,
            },
            system_default: opened_on.is_none(),
            id: opened_on.unwrap_or_else(|| "fake:default".into()),
        })
    }
}

fn spawn_engine() -> (FakeSinkHandle, EngineHandle) {
    let (sink, engine, _tx) = spawn_engine_with_tx();
    (sink, engine)
}

fn spawn_engine_with_tx() -> (
    FakeSinkHandle,
    EngineHandle,
    std::sync::mpsc::Sender<super::actor::ActorMsg>,
) {
    let sink_handle = FakeSinkHandle::default();
    let for_actor = sink_handle.clone();
    let tx_slot: Arc<Mutex<Option<std::sync::mpsc::Sender<super::actor::ActorMsg>>>> =
        Arc::new(Mutex::new(None));
    let slot = tx_slot.clone();
    let engine = EngineHandle::spawn(move |tx| {
        *slot.lock().unwrap() = Some(tx.clone());
        Ok(Box::new(FakeSink(for_actor)) as Box<dyn AudioSink>)
    })
    .expect("engine spawn");
    let tx = tx_slot.lock().unwrap().take().expect("actor tx captured");
    (sink_handle, engine, tx)
}

/// Minimal 16-bit PCM WAV with a deterministic non-zero pattern.
fn wav_bytes(frames: usize, sample_rate: u32, channels: u16) -> Vec<u8> {
    let data_len = frames * channels as usize * 2;
    let mut v = Vec::with_capacity(44 + data_len);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    v.extend_from_slice(b"WAVE");
    v.extend_from_slice(b"fmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&channels.to_le_bytes());
    v.extend_from_slice(&sample_rate.to_le_bytes());
    v.extend_from_slice(&(sample_rate * channels as u32 * 2).to_le_bytes());
    v.extend_from_slice(&(channels * 2).to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&(data_len as u32).to_le_bytes());
    for i in 0..frames {
        let value = (((i % 100) as i16) + 1) * 100;
        for _ in 0..channels {
            v.extend_from_slice(&value.to_le_bytes());
        }
    }
    v
}

fn wav_factory(seconds: f64) -> (SourceFactory, Duration) {
    let frames = (seconds * TEST_CONFIG.sample_rate as f64) as usize;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let factory: SourceFactory =
        Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))));
    (factory, Duration::from_secs_f64(seconds))
}

/// A WAV of constant-amplitude runs; amplitude 0 is digital silence.
fn segments_factory(segments: &[(f64, i16)]) -> (SourceFactory, Duration) {
    let rate = TEST_CONFIG.sample_rate;
    let channels = TEST_CONFIG.channels as u16;
    let mut pcm = Vec::new();
    for (seconds, amplitude) in segments {
        let frames = (seconds * rate as f64) as usize;
        for _ in 0..frames * channels as usize {
            pcm.extend_from_slice(&amplitude.to_le_bytes());
        }
    }
    let mut bytes = wav_bytes(0, rate, channels);
    bytes[4..8].copy_from_slice(&((36 + pcm.len()) as u32).to_le_bytes());
    bytes[40..44].copy_from_slice(&(pcm.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&pcm);
    let total: f64 = segments.iter().map(|(seconds, _)| seconds).sum();
    let factory: SourceFactory =
        Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))));
    (factory, Duration::from_secs_f64(total))
}

/// A real cue-less WebM/Opus stream (matches YouTube's itag-774 structure):
/// symphonia's Matroska demuxer can't `seek` once it has read past EOF, which
/// is the seek-after-a-YT-track-ends repro.
fn webm_live_factory() -> (SourceFactory, Duration) {
    let bytes = include_bytes!("../testdata/tone_live.webm").to_vec();
    let factory: SourceFactory =
        Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))));
    (factory, Duration::from_secs(2))
}

fn load(engine: &EngineHandle, token: u64, factory: SourceFactory, duration: Duration) {
    let outcome = load_with(engine, token, factory, duration, Transition::Immediate);
    assert!(!outcome.crossfaded);
}

fn load_with(
    engine: &EngineHandle,
    token: u64,
    factory: SourceFactory,
    duration: Duration,
    transition: Transition,
) -> LoadOutcome {
    load_trimmed(
        engine,
        token,
        factory,
        duration,
        transition,
        LeadingSilence::Keep,
    )
}

fn load_trimmed(
    engine: &EngineHandle,
    token: u64,
    factory: SourceFactory,
    duration: Duration,
    transition: Transition,
    leading_silence: LeadingSilence,
) -> LoadOutcome {
    let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
    engine.send(Command::Load(LoadRequest {
        token,
        factory,
        duration,
        transition,
        start_at: None,
        leading_silence,
        album_context: false,
        service_replay_gain: config::ReplayGainInfo::default(),
        mix: None,
        reply: Some(reply_tx),
    }));
    reply_rx
        .blocking_recv()
        .expect("load reply")
        .expect("load ok")
}

fn wait_until(what: &str, mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if predicate() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for: {what}");
}

fn drain_events(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Event>, into: &mut Vec<Event>) {
    while let Ok(event) = rx.try_recv() {
        into.push(event);
    }
}

/// A `Read + Seek` WAV source whose reads block while the gate is closed, so a
/// test can hold the decode worker at zero bytes written into a fresh ring.
struct GatedReader {
    inner: std::io::Cursor<Vec<u8>>,
    gate: Arc<(Mutex<bool>, std::sync::Condvar)>,
}

impl std::io::Read for GatedReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let (lock, cvar) = &*self.gate;
        let mut closed = lock.lock().unwrap();
        while *closed {
            closed = cvar.wait(closed).unwrap();
        }
        drop(closed);
        self.inner.read(buf)
    }
}

impl std::io::Seek for GatedReader {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(pos)
    }
}

fn engine_subscribe(engine: &EngineHandle) -> tokio::sync::mpsc::UnboundedReceiver<Event> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    engine.send(Command::Subscribe(tx));
    rx
}

fn try_load_with(
    engine: &EngineHandle,
    token: u64,
    factory: SourceFactory,
    duration: Duration,
    transition: Transition,
) -> Result<LoadOutcome, super::Failure> {
    let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
    engine.send(Command::Load(LoadRequest {
        token,
        factory,
        duration,
        transition,
        start_at: None,
        leading_silence: LeadingSilence::Keep,
        album_context: false,
        service_replay_gain: config::ReplayGainInfo::default(),
        mix: None,
        reply: Some(reply_tx),
    }));
    reply_rx.blocking_recv().expect("load reply")
}

/// A `Read + Seek` source that only yields bytes as a background producer
/// releases them: everything below the frontier reads instantly, everything past
/// it blocks. The frontier starts at the prebuffer and advances at a fixed rate.
struct DecryptPacedReader {
    inner: std::io::Cursor<Vec<u8>>,
    frontier: Arc<std::sync::atomic::AtomicUsize>,
}

impl std::io::Read for DecryptPacedReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let pos = self.inner.position() as usize;
        let total = self.inner.get_ref().len();
        if pos >= total || buf.is_empty() {
            return Ok(0);
        }

        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let ready = self
                .frontier
                .load(std::sync::atomic::Ordering::Relaxed)
                .min(total);
            if ready > pos {
                let n = buf.len().min(ready - pos);
                return self.inner.read(&mut buf[..n]);
            }
            if Instant::now() >= deadline {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "decrypt frontier stalled",
                ));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl std::io::Seek for DecryptPacedReader {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(pos)
    }
}

/// Bytes of audio per second at the test config — the rate the sink drains.
const TEST_AUDIO_BYTES_PER_SEC: usize = 44_100 * 2 * 2;

/// Rounds of realtime draining the starvation tests do, and how many of those
/// pulls may come back silent before the ring counts as starved.
const DRAIN_ROUNDS: usize = 30;

/// Load a source whose bytes are released at `fill_rate` bytes/sec after an
/// initial `prebuffer`, and hand back the running engine — or the load error.
fn load_paced_source(
    prebuffer: usize,
    fill_rate: usize,
) -> Result<(FakeSinkHandle, EngineHandle), String> {
    let seconds = 8.0;
    let frames = (seconds * TEST_CONFIG.sample_rate as f64) as usize;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let total = bytes.len();

    let frontier = Arc::new(std::sync::atomic::AtomicUsize::new(prebuffer.min(total)));
    let filler = frontier.clone();
    std::thread::spawn(move || {
        let step = fill_rate / 100;
        loop {
            let now = filler.load(std::sync::atomic::Ordering::Relaxed);
            if now >= total {
                return;
            }
            filler.store(
                (now + step).min(total),
                std::sync::atomic::Ordering::Relaxed,
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    });

    let factory: SourceFactory = Box::new(move || {
        Ok(crate::decoder::from_stream(DecryptPacedReader {
            inner: std::io::Cursor::new(bytes),
            frontier,
        }))
    });

    let (sink, engine) = spawn_engine();
    let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
    engine.send(Command::Load(LoadRequest {
        token: 1,
        factory,
        duration: Duration::from_secs_f64(seconds),
        transition: Transition::Immediate,
        start_at: None,
        leading_silence: LeadingSilence::Keep,
        album_context: false,
        service_replay_gain: config::ReplayGainInfo::default(),
        mix: None,
        reply: Some(reply_tx),
    }));
    reply_rx
        .blocking_recv()
        .expect("load reply")
        .map_err(|error| error.message)?;
    Ok((sink, engine))
}

/// Play such a source, draining at realtime. Returns how many of `DRAIN_ROUNDS`
/// pulls came back silent.
fn silent_pulls_against_paced_source(prebuffer: usize, fill_rate: usize) -> usize {
    let (sink, engine) = load_paced_source(prebuffer, fill_rate).expect("load ok");
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let mut silent = 0;
    for _ in 0..DRAIN_ROUNDS {
        std::thread::sleep(Duration::from_millis(50));
        if sink.pull(4410).iter().all(|s| *s == 0.0) {
            silent += 1;
        }
    }
    engine.shutdown();
    silent
}

const LOUD: i16 = 16_000;

/// Plays at roughly 2x realtime until `done`, giving the actor's ticks time to see the level.
fn pull_paced(sink: &FakeSinkHandle, mut done: impl FnMut() -> bool) {
    wait_until("paced playback", || {
        sink.pull(4096);
        std::thread::sleep(Duration::from_millis(20));
        done()
    });
}

fn silent_events(seen: &[Event]) -> Vec<Duration> {
    seen.iter()
        .filter_map(|event| match event {
            Event::Silent { token: 1, position } => Some(*position),
            _ => None,
        })
        .collect()
}

/// Plays `track` over a running one and returns where it stands after the
/// first audio has been pulled.
fn position_after_start(
    leading_silence: LeadingSilence,
    transition: Transition,
    segments: &[(f64, i16)],
) -> Duration {
    let (sink, engine) = spawn_engine();
    let (first, first_duration) = wav_factory(30.0);
    load(&engine, 1, first, first_duration);
    wait_until("audio from A", || sink.pull(4096).iter().any(|s| *s != 0.0));

    let (factory, duration) = segments_factory(segments);
    load_trimmed(&engine, 2, factory, duration, transition, leading_silence);
    wait_until("status switches to token 2", || engine.status().token == 2);
    // Lets the worker run past its leading silence, if it drops any.
    std::thread::sleep(Duration::from_millis(300));
    // B's first progress, so a ring still empty cannot pass for an intro kept.
    let mut position = Duration::ZERO;
    wait_until("B plays", || {
        sink.pull(1024);
        position = engine.status().position();
        !position.is_zero()
    });

    engine.shutdown();
    position
}

const FADE: Transition = Transition::Crossfade(Duration::from_millis(500));

fn flat_mix(length: Duration) -> DeckMix {
    let step = Duration::from_millis(100);
    DeckMix::new(mix::flat_curves(2), mix::TEST_FILTERS, step, length).expect("valid mix")
}

/// A mix start beyond the desktop ring, which a worker can fill before it
/// handles a plan sent right after the load.
const PAST_THE_RING: Duration = Duration::from_secs(3);

/// Loads `token` as the incoming deck of `from_token`'s planned mix.
fn load_mixed(
    engine: &EngineHandle,
    token: u64,
    factory: SourceFactory,
    duration: Duration,
    from_token: u64,
) -> Result<LoadOutcome, Failure> {
    let mix = flat_mix(Duration::from_millis(500));
    load_mixed_with(engine, token, factory, duration, from_token, mix)
}

/// `load_mixed` with the incoming deck's own `mix`.
fn load_mixed_with(
    engine: &EngineHandle,
    token: u64,
    factory: SourceFactory,
    duration: Duration,
    from_token: u64,
    mix: DeckMix,
) -> Result<LoadOutcome, Failure> {
    let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
    engine.send(Command::Load(LoadRequest {
        token,
        factory,
        duration,
        transition: FADE,
        start_at: None,
        leading_silence: LeadingSilence::Trim,
        album_context: false,
        service_replay_gain: config::ReplayGainInfo::default(),
        mix: Some(IncomingMix { mix, from_token }),
        reply: Some(reply_tx),
    }));
    reply_rx.blocking_recv().expect("load reply")
}

fn samples_at(seconds: f64) -> usize {
    (seconds * TEST_CONFIG.sample_rate as f64) as usize * TEST_CONFIG.channels
}

/// A WAV whose sample at frame `i` is `i + 1`; at most 32767 frames (0.74 s).
fn ramp_factory(seconds: f64) -> (SourceFactory, Duration) {
    let rate = TEST_CONFIG.sample_rate;
    let channels = TEST_CONFIG.channels as u16;
    let frames = (seconds * rate as f64) as usize;
    let mut pcm = Vec::new();
    for i in 0..frames {
        for _ in 0..channels {
            pcm.extend_from_slice(&(i as i16 + 1).to_le_bytes());
        }
    }
    let mut bytes = wav_bytes(0, rate, channels);
    bytes[4..8].copy_from_slice(&((36 + pcm.len()) as u32).to_le_bytes());
    bytes[40..44].copy_from_slice(&(pcm.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&pcm);
    let factory: SourceFactory =
        Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))));
    (factory, Duration::from_secs_f64(seconds))
}

/// A WAV whose bytes past `open_after` wait until `gate` is set, so its
/// decode worker can be held in a read.
fn held_factory(
    seconds: f64,
    open_after: usize,
    gate: Arc<std::sync::atomic::AtomicBool>,
) -> (SourceFactory, Duration) {
    let frames = (seconds * TEST_CONFIG.sample_rate as f64) as usize;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let len = bytes.len() as u64;
    let factory: SourceFactory = Box::new(move || {
        let reader = HeldReader {
            inner: std::io::Cursor::new(bytes),
            open_after,
            gate,
        };
        Ok(crate::decoder::from_stream_with_len(reader, Some(len)))
    });
    (factory, Duration::from_secs_f64(seconds))
}

/// Bytes at the end of a held source that a probe may read at once.
const TAIL_PROBE: usize = 4096;

struct HeldReader {
    inner: std::io::Cursor<Vec<u8>>,
    open_after: usize,
    gate: Arc<std::sync::atomic::AtomicBool>,
}

impl std::io::Read for HeldReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        // A seekable source is probed at its tail, which must not wait.
        let tail = self.inner.get_ref().len().saturating_sub(TAIL_PROBE);
        while (self.open_after..tail).contains(&(self.inner.position() as usize))
            && !self.gate.load(std::sync::atomic::Ordering::Relaxed)
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        let position = self.inner.position() as usize;
        let room = if self.gate.load(std::sync::atomic::Ordering::Relaxed) || position >= tail {
            buf.len()
        } else {
            buf.len().min(self.open_after.saturating_sub(position))
        };
        self.inner.read(&mut buf[..room])
    }
}

impl std::io::Seek for HeldReader {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(pos)
    }
}

/// Loads B as the incoming deck while A's worker is held in a read, so the
/// plan stays unanswered until the gate opens after `answer_after`.
fn mixed_while_unanswered(answer_after: Duration) -> Result<LoadOutcome, Failure> {
    let (_sink, engine) = spawn_engine();
    let gate = Arc::new(std::sync::atomic::AtomicBool::new(false));

    let (factory_a, duration_a) = held_factory(30.0, TEST_AUDIO_BYTES_PER_SEC, gate.clone());
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    std::thread::sleep(Duration::from_millis(100));
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: Duration::from_secs(20),
        mix: flat_mix(Duration::from_millis(500)),
    });

    let opener = gate.clone();
    std::thread::spawn(move || {
        std::thread::sleep(answer_after);
        opener.store(true, std::sync::atomic::Ordering::Relaxed);
    });
    let (factory_b, duration_b) = wav_factory(10.0);
    let outcome = load_mixed(&engine, 2, factory_b, duration_b, 1);
    gate.store(true, std::sync::atomic::Ordering::Relaxed);
    engine.shutdown();
    outcome
}

/// A load whose mix cannot play is refused rather than started some other way.
fn assert_mix_missed(outcome: &Result<LoadOutcome, Failure>) {
    assert!(
        matches!(outcome, Err(failure) if failure.kind == FailureKind::MixMissed),
        "{outcome:?}"
    );
}

/// A stream that cannot seek, like a radio station.
fn radio_factory(seconds: f64) -> (SourceFactory, Duration) {
    let frames = (seconds * TEST_CONFIG.sample_rate as f64) as usize;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let factory: SourceFactory = Box::new(move || {
        Ok(crate::decoder::from_stream_with_hint(
            std::io::Cursor::new(bytes),
            "wav",
        ))
    });
    (factory, Duration::from_secs(u64::MAX / 2))
}

fn on_target(engine: &EngineHandle, id: &str) -> bool {
    engine.status().output().is_some_and(|route| route.id == id)
}

fn send_to_target(engine: &EngineHandle, id: &str) -> (FakeSinkHandle, super::TargetLink) {
    let target = FakeSinkHandle::default();
    target.0.lock().unwrap().device = Some(id.into());
    let link = engine.target_link();
    engine.send(Command::PlayOn {
        target: link.clone(),
        sink: Box::new(FakeSink(target.clone())),
    });
    wait_until("the target holds the output", || {
        target.pull(4096);
        on_target(engine, id)
    });
    (target, link)
}

/// Hands the output to a target that takes `delay` to open, pulling the old
/// output meanwhile; also returns how many audible samples it played then.
fn send_to_slow_target(
    engine: &EngineHandle,
    local: &FakeSinkHandle,
    delay: Duration,
) -> (FakeSinkHandle, usize) {
    let target = FakeSinkHandle::default();
    {
        let mut shared = target.0.lock().unwrap();
        shared.device = Some("cast:tv".into());
        shared.open_delay = delay;
    }
    engine.send(Command::PlayOn {
        target: engine.target_link(),
        sink: Box::new(FakeSink(target.clone())),
    });
    let mut audible = 0;
    while !on_target(engine, "cast:tv") {
        audible += local
            .pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels / 20)
            .iter()
            .filter(|sample| **sample != 0.0)
            .count();
        std::thread::sleep(Duration::from_millis(10));
    }
    (target, audible)
}

mod failures;
mod mixing;
mod output;
mod playback;
