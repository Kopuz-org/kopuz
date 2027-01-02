use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::sink::{AudioSink, DataCallback, DataCallbackFactory, SinkConfig};
use super::*;

const TEST_CONFIG: SinkConfig = SinkConfig::basic(2, 44_100);

struct FakeShared {
    callback: Option<DataCallback>,
    opened: Option<SinkConfig>,
    playing: bool,
    play_calls: usize,
    pause_calls: usize,
    open_calls: usize,
    fail_reopen: bool,
    /// Optional device name that fails `open()` to test rollback paths.
    fail_device: Option<String>,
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
    /// Whether an exclusive open's card is still reserved.
    card_held: bool,
    flush_calls: usize,
    /// What the sink reports holding ahead of the speakers.
    latency_micros: Arc<std::sync::atomic::AtomicU64>,
    output_drained: Option<bool>,
    drain_queries: usize,
    drain_now: Option<Instant>,
    confirm_gapless_advance: bool,
    audible_gapless_token: Option<u64>,
    audible_gapless_on_freeze: Option<u64>,
    gapless_tail_latency: Arc<std::sync::atomic::AtomicU64>,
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
            fail_device: None,
            open_delay: Duration::ZERO,
            last_open_request: None,
            device_config: TEST_CONFIG,
            device: None,
            opened_on: None,
            exclusive: false,
            card_held: false,
            flush_calls: 0,
            latency_micros: Arc::default(),
            output_drained: None,
            drain_queries: 0,
            drain_now: None,
            confirm_gapless_advance: false,
            audible_gapless_token: None,
            audible_gapless_on_freeze: None,
            gapless_tail_latency: Arc::default(),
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
        Ok(SinkConfig::basic(
            TEST_CONFIG.channels,
            desired_sample_rate.unwrap_or(TEST_CONFIG.sample_rate),
        ))
    }

    fn open(
        &mut self,
        desired_sample_rate: Option<u32>,
        make_cb: DataCallbackFactory,
    ) -> Result<SinkConfig, String> {
        let delay = self.0.0.lock().unwrap().open_delay;
        std::thread::sleep(delay);
        let should_fail = {
            let shared = self.0.0.lock().unwrap();
            shared.fail_reopen
                || (shared.fail_device.is_some() && shared.device == shared.fail_device)
        };
        if should_fail {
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
        shared.card_held = shared.exclusive;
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
        self.close_between_tracks();
        self.0.0.lock().unwrap().card_held = false;
    }

    fn close_between_tracks(&mut self) {
        let mut shared = self.0.0.lock().unwrap();
        shared.callback = None;
        shared.opened = None;
        shared.playing = false;
    }

    fn flush(&mut self) {
        self.0.0.lock().unwrap().flush_calls += 1;
    }

    fn output_latency_micros(&self) -> Arc<std::sync::atomic::AtomicU64> {
        self.0.0.lock().unwrap().latency_micros.clone()
    }

    fn output_drained(&self) -> Option<bool> {
        let mut shared = self.0.0.lock().unwrap();
        shared.drain_queries += 1;
        shared.output_drained
    }

    fn confirms_gapless_advance(&self) -> bool {
        self.0.0.lock().unwrap().confirm_gapless_advance
    }

    fn audible_gapless_token(&self) -> Option<u64> {
        self.0.0.lock().unwrap().audible_gapless_token
    }

    fn gapless_tail_latency_micros(&self) -> Option<Arc<std::sync::atomic::AtomicU64>> {
        Some(self.0.0.lock().unwrap().gapless_tail_latency.clone())
    }

    fn drain_now(&self) -> Instant {
        self.0
            .0
            .lock()
            .unwrap()
            .drain_now
            .unwrap_or_else(Instant::now)
    }

    fn freeze_for_move(&mut self) -> FreezeResult {
        let mut shared = self.0.0.lock().unwrap();
        if !shared.confirm_gapless_advance {
            return FreezeResult::Unsupported;
        }
        shared.playing = false;
        if let Some(token) = shared.audible_gapless_on_freeze.take() {
            shared.audible_gapless_token = Some(token);
        }
        FreezeResult::Confirmed(Duration::from_micros(
            shared.latency_micros.load(Ordering::Relaxed),
        ))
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
pub(super) fn wav_bytes(frames: usize, sample_rate: u32, channels: u16) -> Vec<u8> {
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
    let bytes = include_bytes!("testdata/tone_live.webm").to_vec();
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

fn wait_until(what: &str, predicate: impl FnMut() -> bool) {
    wait_until_within(Duration::from_secs(5), what, predicate);
}

fn wait_until_within(limit: Duration, what: &str, mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + limit;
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

#[test]
fn load_plays_and_position_advances() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(5.0);
    load(&engine, 1, factory, duration);

    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    wait_until("non-silent audio", || {
        sink.pull(4410).iter().any(|s| *s != 0.0)
    });
    let before = engine.status().position();
    wait_until("position advances ~1s with pulled audio", || {
        sink.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels / 4);
        engine.status().position() >= before + Duration::from_millis(900)
    });

    engine.shutdown();
}

#[test]
fn double_speed_covers_two_seconds_of_track_per_second_played() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(8.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("non-silent audio", || {
        sink.pull(4410).iter().any(|s| *s != 0.0)
    });

    wait_until("a second and a half played", || {
        sink.pull(4410);
        engine.status().position() > Duration::from_millis(1_500)
    });
    let before = engine.status().position();
    engine.send(Command::SetSpeed(2.0));
    wait_until("the speed lands", || {
        engine.status().speed_permille == 2_000
    });
    let changed = engine.status().position();
    assert!(
        changed.abs_diff(before) < Duration::from_millis(250),
        "changing speed moved the position from {before:?} to {changed:?}"
    );

    let second = TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels;
    let start = engine.status().position();
    let mut played = 0;
    wait_until("a second played at the new speed", || {
        played += sink.pull(4410).iter().filter(|s| **s != 0.0).count();
        played >= second
    });
    let advanced = (engine.status().position() - start).as_secs_f64();
    let expected = 2. * played as f64 / second as f64;
    assert!(
        (advanced - expected).abs() < 0.2,
        "{expected:.2}s of track played at 2x moved the position by {advanced:.2}s"
    );

    engine.send(Command::SetSpeed(9.0));
    wait_until("speed is clamped", || {
        engine.status().speed_permille == 2_000
    });
    engine.send(Command::SetSpeed(0.1));
    wait_until("speed is clamped low", || {
        engine.status().speed_permille == 500
    });

    engine.shutdown();
}

#[test]
fn changing_speed_restarts_from_the_buffered_sinks_audible_position() {
    let (sink, engine) = spawn_engine();
    sink.0.lock().unwrap().confirm_gapless_advance = true;
    engine.send(Command::SetSpeed(1.5));
    let (factory, duration) = wav_factory(8.0);
    load(&engine, 1, factory, duration);
    wait_until("some audio reaches the sink", || {
        sink.pull(4410);
        engine.status().position() >= Duration::from_secs(2)
    });
    let submitted = engine.status().position();
    sink.0
        .lock()
        .unwrap()
        .latency_micros
        .store(500_000, Ordering::Relaxed);

    engine.send(Command::SetSpeed(0.75));
    wait_until("the internal seek resumes playback", || {
        engine.status().speed_permille == 750 && sink.is_playing()
    });
    assert_eq!(
        engine.status().position(),
        submitted - Duration::from_millis(750),
        "the buffered half-second was rendered at the old 1.5x speed",
    );

    engine.send(Command::Seek {
        position: Duration::from_secs(4),
        token: Some(1),
    });
    wait_until("the explicit seek lands", || {
        engine.status().position() == Duration::from_secs(4)
    });
    engine.shutdown();
}

#[test]
fn replay_gain_settings_scale_the_playing_track() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(5.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let peak = |sink: &FakeSinkHandle| {
        sink.pull(4410)
            .into_iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
    };

    let mut ungained = 0.0_f32;
    wait_until("non-silent audio", || {
        ungained = peak(&sink);
        ungained > 0.0
    });

    engine.send(Command::SetReplayGain(config::ReplayGainSettings {
        mode: config::ReplayGainMode::Track,
        prevent_clipping: false,
        preamp_db: 0.0,
        fallback_gain_db: -6.0,
        normalize_loudness: true,
    }));

    // The change ramps in, so wait for a block past the ramp.
    let mut gained = ungained;
    wait_until("gain applied to the live session", || {
        gained = peak(&sink);
        gained > 0.0 && gained < ungained * 0.6
    });
    assert!(
        (gained - ungained * 0.5).abs() < ungained * 0.15,
        "expected roughly half amplitude, got {gained} from {ungained}"
    );

    engine.shutdown();
}

#[test]
fn service_replay_gain_levels_a_stream_without_tags() {
    let (sink, engine) = spawn_engine();
    engine.send(Command::SetReplayGain(config::ReplayGainSettings {
        mode: config::ReplayGainMode::Track,
        prevent_clipping: false,
        preamp_db: 0.0,
        fallback_gain_db: 0.0,
        normalize_loudness: true,
    }));

    let (factory, duration) = wav_factory(5.0);
    let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
    engine.send(Command::Load(LoadRequest {
        token: 1,
        factory,
        duration,
        transition: Transition::Immediate,
        start_at: None,
        leading_silence: LeadingSilence::Keep,
        album_context: false,
        service_replay_gain: config::ReplayGainInfo {
            track_gain_db: Some(-6.0),
            ..Default::default()
        },
        mix: None,
        reply: Some(reply_tx),
    }));
    reply_rx
        .blocking_recv()
        .expect("load reply")
        .expect("load ok");
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let mut peak = 0.0_f32;
    wait_until("non-silent audio", || {
        peak = sink
            .pull(4410)
            .into_iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        peak > 0.0
    });

    let expected = (10_000.0 / 32_768.0) * 0.5;
    assert!(
        (peak - expected).abs() < expected * 0.1,
        "expected ~{expected}, got {peak}"
    );

    engine.shutdown();
}

#[test]
fn service_loudness_attenuates_and_its_absence_is_unity() {
    let peak_with = |loudness_db: Option<f32>| {
        let (sink, engine) = spawn_engine();
        let (factory, duration) = wav_factory(5.0);
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        engine.send(Command::Load(LoadRequest {
            token: 1,
            factory,
            duration,
            transition: Transition::Immediate,
            start_at: None,
            leading_silence: LeadingSilence::Keep,
            album_context: false,
            service_replay_gain: config::ReplayGainInfo {
                loudness_db,
                ..Default::default()
            },
            mix: None,
            reply: Some(reply_tx),
        }));
        reply_rx
            .blocking_recv()
            .expect("load reply")
            .expect("load ok");
        let mut peak = 0.0_f32;
        wait_until("non-silent audio", || {
            peak = sink
                .pull(4410)
                .into_iter()
                .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
            peak > 0.0
        });
        engine.shutdown();
        peak
    };

    let full = 10_000.0 / 32_768.0;
    let untouched = peak_with(None);
    assert!(
        (untouched - full).abs() < 1e-4,
        "expected {full}, got {untouched}"
    );

    let attenuated = peak_with(Some(6.0));
    let expected = full * 10.0_f32.powf(-6.0 / 20.0);
    assert!(
        (attenuated - expected).abs() < expected * 0.05,
        "expected ~{expected}, got {attenuated}"
    );

    let quiet = peak_with(Some(-6.0));
    assert!((quiet - full).abs() < 1e-4, "expected {full}, got {quiet}");
}

#[test]
fn opus_header_gain_is_independent_of_replay_gain_and_survives_seek() {
    let mut reference = 0.0_f32;
    for (header_db, replay_gain_on) in [(0_i16, false), (-6, false), (6, false), (-6, true)] {
        let (sink, engine) = spawn_engine();
        if replay_gain_on {
            engine.send(Command::SetReplayGain(config::ReplayGainSettings {
                mode: config::ReplayGainMode::Track,
                fallback_gain_db: -6.0,
                ..Default::default()
            }));
        }
        let mut bytes = include_bytes!("testdata/tone_live.webm").to_vec();
        let header = bytes
            .windows(8)
            .position(|bytes| bytes == b"OpusHead")
            .unwrap();
        bytes[header + 16..header + 18].copy_from_slice(&(header_db * 256).to_le_bytes());
        let factory: SourceFactory =
            Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))));
        load(&engine, 1, factory, Duration::from_secs(2));
        // Skip the opening onset block (frame 0 has +0.3 dB encoder transient)
        // so both initial and post-seek readings measure the steady-state tone.
        wait_until("Opus audio onset", || {
            sink.pull(4096).into_iter().any(|s| s.abs() > 0.0)
        });
        let mut peak = 0.0_f32;
        wait_until("Opus audio", || {
            peak = sink
                .pull(4096)
                .into_iter()
                .fold(0.0_f32, |p, s| p.max(s.abs()));
            peak > 0.0
        });
        if header_db == 0 {
            reference = peak;
        }
        let total_db = f32::from(header_db) - if replay_gain_on { 6.0 } else { 0.0 };
        let expected = reference * 10.0_f32.powf(total_db / 20.0);
        assert!(
            (peak - expected).abs() < expected * 0.03,
            "{header_db} dB: {peak} vs {expected}"
        );

        wait_until("Opus EOF", || {
            sink.pull(4096);
            engine.status().phase == Phase::Ended
        });
        engine.send(Command::Seek {
            position: Duration::from_millis(500),
            token: Some(1),
        });
        wait_until("Opus audio after seek", || {
            peak = sink
                .pull(4096)
                .into_iter()
                .fold(0.0_f32, |p, s| p.max(s.abs()));
            peak > 0.0
        });
        assert!(
            (peak - expected).abs() < expected * 0.03,
            "seek: {peak} vs {expected}"
        );
        engine.shutdown();
    }
}

/// Fixture: a 0.125-peak tone with -6 dB header gain and -6/-12 dB track/album gains.
/// Regenerate with:
/// ```sh
/// ffmpeg -f lavfi -i sine=frequency=440:duration=0.25 -c:a libopus \
///   -metadata R128_TRACK_GAIN=-2816 -metadata R128_ALBUM_GAIN=-4352 \
///   -bsf:a opus_metadata=gain=-1536 tone_replaygain.opus
/// ```
#[test]
fn opus_replay_gain_tags_reach_the_audio_output() {
    for (mode, total_db) in [
        (config::ReplayGainMode::Off, -6.0_f32),
        (config::ReplayGainMode::Track, -12.0),
        (config::ReplayGainMode::Album, -18.0),
    ] {
        let (sink, engine) = spawn_engine();
        engine.send(Command::SetReplayGain(config::ReplayGainSettings {
            mode,
            fallback_gain_db: 10.0,
            ..Default::default()
        }));
        let bytes = include_bytes!("testdata/tone_replaygain.opus").to_vec();
        let factory: SourceFactory =
            Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))));
        load(&engine, 1, factory, Duration::from_millis(250));
        let mut peak = 0.0_f32;
        wait_until("tagged Opus audio", || {
            peak = sink
                .pull(4096)
                .into_iter()
                .fold(0.0_f32, |p, s| p.max(s.abs()));
            peak > 0.0
        });
        let expected = 0.125 * 10.0_f32.powf(total_db / 20.0);
        assert!(
            (peak - expected).abs() < expected * 0.05,
            "{mode:?}: {peak} vs {expected}"
        );
        engine.shutdown();
    }
}

#[test]
fn album_context_updates_both_sessions_during_a_crossfade() {
    let (sink, engine) = spawn_engine();
    engine.send(Command::SetReplayGain(config::ReplayGainSettings {
        mode: config::ReplayGainMode::Auto,
        ..Default::default()
    }));
    for token in [1, 2] {
        let mut bytes = wav_bytes(5 * 44_100, 44_100, 2);
        for sample in bytes[44..].as_chunks_mut::<2>().0 {
            sample.copy_from_slice(&10_000_i16.to_le_bytes());
        }
        let (reply, received) = tokio::sync::oneshot::channel();
        engine.send(Command::Load(LoadRequest {
            token,
            factory: Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes)))),
            duration: Duration::from_secs(5),
            transition: if token == 1 {
                Transition::Immediate
            } else {
                Transition::Crossfade(Duration::from_secs(2))
            },
            start_at: None,
            leading_silence: LeadingSilence::Keep,
            album_context: true,
            service_replay_gain: config::ReplayGainInfo {
                track_gain_db: Some(-6.0),
                album_gain_db: Some(-12.0),
                ..Default::default()
            },
            mix: None,
            reply: Some(reply),
        }));
        received.blocking_recv().unwrap().unwrap();
    }
    assert!(engine.status().fading.is_some());
    let expected = (10_000.0 / 32_768.0) * 10.0_f32.powf(-6.0 / 20.0);
    for token in [1, 2] {
        engine.send(Command::SetAlbumContext {
            token,
            album_context: false,
        });
    }
    wait_until("both fading sessions use track gain", || {
        let samples = sink.pull(1024);
        samples
            .iter()
            .all(|sample| (*sample - expected).abs() < expected * 0.01)
    });
    engine.shutdown();
}

#[test]
fn resampled_source_plays_full_duration() {
    let (sink, engine) = spawn_engine();

    let frames = 11_025;
    let bytes = wav_bytes(frames, 22_050, TEST_CONFIG.channels as u16);
    let factory: SourceFactory =
        Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))));
    load(&engine, 1, factory, Duration::from_millis(500));
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    wait_until("phase Ended", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });
    assert!(
        engine.status().position() >= Duration::from_millis(450),
        "resampled 22.05kHz source must play its full duration, got {:?}",
        engine.status().position()
    );

    engine.shutdown();
}

#[test]
fn subscribe_composes_multiple_consumers() {
    let (_sink, engine) = spawn_engine();
    let mut a = engine_subscribe(&engine);
    let mut b = engine_subscribe(&engine);

    let (factory, duration) = wav_factory(0.25);
    load(&engine, 1, factory, duration);

    let mut seen_a = Vec::new();
    let mut seen_b = Vec::new();
    wait_until("both subscribers see Loaded token 1", || {
        drain_events(&mut a, &mut seen_a);
        drain_events(&mut b, &mut seen_b);
        seen_a
            .iter()
            .any(|e| matches!(e, Event::Loaded { token: 1 }))
            && seen_b
                .iter()
                .any(|e| matches!(e, Event::Loaded { token: 1 }))
    });

    drop(b);
    let (factory2, duration2) = wav_factory(0.25);
    load(&engine, 2, factory2, duration2);
    let mut seen_a2 = Vec::new();
    wait_until("surviving subscriber sees Loaded token 2", || {
        drain_events(&mut a, &mut seen_a2);
        seen_a2
            .iter()
            .any(|e| matches!(e, Event::Loaded { token: 2 }))
    });

    engine.shutdown();
}

#[test]
fn eof_emits_ended_once_and_seek_revives() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory, duration) = wav_factory(0.25);
    load(&engine, 7, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    wait_until("phase Ended", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });

    for _ in 0..10 {
        sink.pull(4096);
        std::thread::sleep(Duration::from_millis(20));
    }
    drain_events(&mut events, &mut seen);
    let ended_count = seen
        .iter()
        .filter(|e| matches!(e, Event::Ended { token: 7 }))
        .count();
    assert_eq!(ended_count, 1, "Ended must fire exactly once: {seen:?}");

    engine.send(Command::Seek {
        position: Duration::from_millis(50),
        token: None,
    });
    wait_until("phase Playing after seek-revive", || {
        engine.status().phase == Phase::Playing
    });
    wait_until("audio after revive", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    wait_until("second Ended", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });
    drain_events(&mut events, &mut seen);
    let ended_count = seen
        .iter()
        .filter(|e| matches!(e, Event::Ended { token: 7 }))
        .count();
    assert_eq!(
        ended_count, 2,
        "revived session may end once more: {seen:?}"
    );

    engine.shutdown();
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

#[test]
fn stale_eof_after_seek_does_not_end_session() {
    let gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
    let frames = 5 * TEST_CONFIG.sample_rate as usize;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let reader_gate = gate.clone();
    let factory: SourceFactory = Box::new(move || {
        Ok(crate::decoder::from_stream(GatedReader {
            inner: std::io::Cursor::new(bytes),
            gate: reader_gate,
        }))
    });

    let (sink, engine, actor_tx) = spawn_engine_with_tx();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    load(&engine, 1, factory, Duration::from_secs(5));
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("non-silent audio", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    *gate.0.lock().unwrap() = true;
    engine.send(Command::Seek {
        position: Duration::from_secs(1),
        token: None,
    });
    let _ = actor_tx.send(super::actor::ActorMsg::Worker(
        super::worker::WorkerMsg::Eof { token: 1, epoch: 0 },
    ));

    std::thread::sleep(Duration::from_millis(300));
    drain_events(&mut events, &mut seen);
    assert!(
        !seen.iter().any(|e| matches!(e, Event::Ended { .. })),
        "a stale-epoch Eof must not end the seeked session: {seen:?}"
    );
    assert_eq!(
        engine.status().phase,
        Phase::Playing,
        "session must still be playing after a dropped stale Eof"
    );

    {
        *gate.0.lock().unwrap() = false;
        gate.1.notify_all();
    }
    wait_until("phase Ended at natural EOF", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });
    drain_events(&mut events, &mut seen);
    assert_eq!(
        seen.iter()
            .filter(|e| matches!(e, Event::Ended { token: 1 }))
            .count(),
        1,
        "exactly one Ended for the natural end: {seen:?}"
    );

    engine.shutdown();
}

#[test]
fn seek_after_eof_reprobes_webm_and_resumes() {
    let (sink, engine) = spawn_engine();

    let (factory, duration) = webm_live_factory();
    load(&engine, 11, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    wait_until("phase Ended", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });

    engine.send(Command::Seek {
        position: Duration::from_millis(500),
        token: None,
    });
    wait_until("audio after webm seek-revive", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn seek_after_end_of_queue_pause_resumes_playback() {
    let (sink, engine) = spawn_engine();

    let (factory, duration) = wav_factory(0.25);
    load(&engine, 9, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    wait_until("phase Ended", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });

    let pauses_before = sink.pause_calls();
    engine.send(Command::Pause);
    wait_until("device paused at end of queue", || {
        sink.pause_calls() > pauses_before
    });
    let plays_before = sink.play_calls();

    engine.send(Command::Seek {
        position: Duration::from_millis(50),
        token: None,
    });
    wait_until("phase Playing after seek-revive", || {
        engine.status().phase == Phase::Playing
    });
    assert!(
        sink.play_calls() > plays_before,
        "seek out of a paused-ended track must resume the device"
    );
    wait_until("audio after revive", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn failed_reopen_retires_a_paused_track_and_allows_a_later_load() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(2.0);
    load(&engine, 1, factory, duration);
    engine.send(Command::Pause);
    wait_until("paused", || engine.status().phase == Phase::Paused);
    sink.0.lock().unwrap().fail_reopen = true;
    let (factory, duration) = wav_factory(2.0);
    assert!(try_load_with(&engine, 2, factory, duration, Transition::Immediate).is_err());
    assert_eq!(engine.status().phase, Phase::Idle);
    assert!(!engine.status().paused);
    sink.0.lock().unwrap().fail_reopen = false;
    let (factory, duration) = wav_factory(2.0);
    load(&engine, 3, factory, duration);
    wait_until("audio recovered", || {
        sink.pull(512).iter().any(|s| *s != 0.0)
    });
    engine.shutdown();
}

#[test]
fn replacing_a_paused_track_discards_buffered_device_audio() {
    for remote in [false, true] {
        let (sink, engine) = spawn_engine();
        let (factory, duration) = segments_factory(&[(2.0, 8000)]);
        load(&engine, 1, factory, duration);
        wait_until("first track audible", || {
            sink.pull(512).iter().any(|s| *s > 0.0)
        });
        engine.send(Command::Pause);
        wait_until("paused", || engine.status().phase == Phase::Paused);
        let opens = sink.open_calls();
        if remote {
            engine.send(Command::Stop {
                pause_device: false,
            });
        }
        let (factory, duration) = segments_factory(&[(2.0, -8000)]);
        load(&engine, 2, factory, duration);
        assert!(
            sink.open_calls() > opens,
            "paused device buffers must be discarded"
        );
        wait_until("second track audible", || {
            let samples = sink.pull(512);
            assert!(samples.iter().all(|s| *s <= 0.0));
            samples.iter().any(|s| *s < 0.0)
        });
        engine.shutdown();
    }
}

#[test]
fn pause_freezes_drain_and_blocks_ended() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(0.25);
    load(&engine, 3, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    engine.send(Command::Pause);
    wait_until("phase Paused", || engine.status().phase == Phase::Paused);
    assert!(sink.pause_calls() >= 1, "device must be paused");

    let position = engine.status().position();
    for _ in 0..10 {
        assert!(sink.pull(4096).iter().all(|s| *s == 0.0));
    }
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(engine.status().position(), position);
    assert_ne!(engine.status().phase, Phase::Ended);

    engine.send(Command::Resume);
    wait_until("phase Playing after resume", || {
        engine.status().phase == Phase::Playing
    });
    wait_until("phase Ended after resume", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });

    engine.shutdown();
}

#[test]
fn crossfade_mixes_and_emits_track_switched() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio from A", || sink.pull(4096).iter().any(|s| *s != 0.0));

    let (factory_b, duration_b) = wav_factory(30.0);
    load_with(
        &engine,
        2,
        factory_b,
        duration_b,
        Transition::Crossfade(Duration::from_millis(500)),
    );
    wait_until("status switches to token 2", || engine.status().token == 2);

    wait_until("TrackSwitched", || {
        sink.pull(8192);
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|e| matches!(e, Event::TrackSwitched { token: 2, .. }))
    });

    assert_eq!(engine.status().phase, Phase::Playing);
    engine.shutdown();
}

#[test]
fn crossfade_across_sample_rates_still_fades() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio from A", || sink.pull(4096).iter().any(|s| *s != 0.0));

    let frames = 30 * 22_050;
    let bytes = wav_bytes(frames, 22_050, TEST_CONFIG.channels as u16);
    let factory_b: SourceFactory =
        Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))));

    let opens_before = sink.open_calls();
    let outcome = load_with(
        &engine,
        2,
        factory_b,
        Duration::from_secs(30),
        Transition::Crossfade(Duration::from_millis(500)),
    );
    assert!(
        outcome.crossfaded,
        "a source-rate mismatch must not downgrade the fade to a hard cut"
    );
    assert_eq!(
        sink.open_calls(),
        opens_before,
        "the fade runs at the live config; no stream reopen"
    );

    wait_until("TrackSwitched to the resampled track", || {
        sink.pull(8192);
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|e| matches!(e, Event::TrackSwitched { token: 2, .. }))
    });
    assert_eq!(engine.status().phase, Phase::Playing);
    wait_until("audio from the resampled track", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn system_mode_keeps_device_rate_across_track_rates() {
    let (sink, engine) = spawn_engine();

    let (factory_a, duration_a) = wav_factory(5.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let opens_before = sink.open_calls();
    let frames = 5 * 22_050;
    let bytes = wav_bytes(frames, 22_050, TEST_CONFIG.channels as u16);
    let factory_b: SourceFactory =
        Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))));
    load(&engine, 2, factory_b, Duration::from_secs(5));
    wait_until("status switches to token 2", || engine.status().token == 2);

    assert_eq!(
        sink.open_calls(),
        opens_before,
        "System mode must not reopen the stream for a source-rate change"
    );
    wait_until("audio from the resampled track", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });
    engine.shutdown();
}

#[test]
fn source_mode_reopens_at_track_rate() {
    let (sink, engine) = spawn_engine();
    engine.send(Command::SetSampleRateMode(config::SampleRateMode::Source));

    let (factory_a, duration_a) = wav_factory(5.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let opens_before = sink.open_calls();
    let frames = 5 * 22_050;
    let bytes = wav_bytes(frames, 22_050, TEST_CONFIG.channels as u16);
    let factory_b: SourceFactory =
        Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))));
    load(&engine, 2, factory_b, Duration::from_secs(5));
    wait_until("status switches to token 2", || engine.status().token == 2);

    assert!(
        sink.open_calls() > opens_before,
        "Source mode reopens the stream at the track's rate"
    );
    assert_eq!(sink.last_open_request(), Some(Some(22_050)));
    engine.shutdown();
}

#[test]
fn exclusive_output_plays_each_track_at_its_own_rate() {
    let (sink, engine) = spawn_engine();
    let (factory_a, duration_a) = wav_factory(5.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    assert_eq!(sink.last_open_request(), Some(None), "System mode shares");

    let opens_before = sink.open_calls();
    engine.send(Command::SetExclusiveOutput(true));
    wait_until("stream reopened held alone", || {
        sink.open_calls() > opens_before
    });
    assert_eq!(
        sink.last_open_request(),
        Some(Some(TEST_CONFIG.sample_rate))
    );

    let opens_before = sink.open_calls();
    let bytes = wav_bytes(5 * 22_050, 22_050, TEST_CONFIG.channels as u16);
    let factory_b: SourceFactory =
        Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))));
    load(&engine, 2, factory_b, Duration::from_secs(5));
    wait_until("status switches to token 2", || engine.status().token == 2);
    assert!(
        sink.open_calls() > opens_before,
        "a new rate reopens the device"
    );
    assert_eq!(sink.last_open_request(), Some(Some(22_050)));
    engine.shutdown();
}

#[test]
fn status_reports_pending_and_fading() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio from A", || sink.pull(4096).iter().any(|s| *s != 0.0));

    let (gate_tx, gate_rx) = std::sync::mpsc::channel::<()>();
    let frames = TEST_CONFIG.sample_rate as usize;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let slow: SourceFactory = Box::new(move || {
        let _ = gate_rx.recv();
        Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes)))
    });
    engine.send(Command::Load(LoadRequest {
        token: 2,
        factory: slow,
        duration: Duration::from_secs(1),
        transition: Transition::Immediate,
        start_at: None,
        leading_silence: LeadingSilence::Keep,
        album_context: false,
        service_replay_gain: config::ReplayGainInfo::default(),
        mix: None,
        reply: None,
    }));
    wait_until("pending token 2 visible", || {
        let s = engine.status();
        s.pending_token == Some(2) && (s.pending_token.is_some() || s.fading.is_some())
    });
    assert_eq!(engine.status().token, 1, "current session still token 1");

    let _ = gate_tx.send(());
    wait_until("pending cleared, token 2 current", || {
        let s = engine.status();
        s.pending_token.is_none() && s.token == 2 && s.phase == Phase::Playing
    });
    assert!(engine.status().pending_token.is_none() && engine.status().fading.is_none());
    wait_until("audio from token 2", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    let (factory_c, duration_c) = wav_factory(30.0);
    load_with(
        &engine,
        3,
        factory_c,
        duration_c,
        Transition::Crossfade(Duration::from_secs(2)),
    );
    wait_until("status switches to incoming token 3", || {
        engine.status().token == 3
    });
    wait_until("fading reports outgoing token 2", || {
        engine.status().fading.as_ref().map(|f| f.token) == Some(2)
    });
    assert!(engine.status().fading.is_some());

    let fpos_before = engine.status().fading_position().unwrap_or_default();
    wait_until("fading position advances", || {
        sink.pull(8192);
        engine.status().fading_position().unwrap_or_default() > fpos_before
    });

    wait_until("TrackSwitched to 3 from 2", || {
        sink.pull(8192);
        drain_events(&mut events, &mut seen);
        seen.iter().any(|e| {
            matches!(
                e,
                Event::TrackSwitched {
                    token: 3,
                    from_token: 2
                }
            )
        })
    });
    wait_until("fading cleared after switch", || {
        engine.status().fading.is_none()
    });
    assert!(engine.status().pending_token.is_none() && engine.status().fading.is_none());

    engine.shutdown();
}

#[test]
fn stop_for_transition_goes_idle_without_pausing_device() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(5.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let pauses_before = sink.pause_calls();
    engine.send(Command::Stop {
        pause_device: false,
    });
    wait_until("phase Idle", || engine.status().phase == Phase::Idle);
    assert_eq!(engine.status().position(), Duration::ZERO);
    assert_eq!(sink.pause_calls(), pauses_before, "device keeps running");

    engine.shutdown();
}

#[test]
fn idle_engine_stops_republishing_and_wakes_on_load() {
    let (sink, engine) = spawn_engine();

    let (factory, duration) = wav_factory(10.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio", || sink.pull(4096).iter().any(|s| *s != 0.0));

    let s1 = engine.status();
    let p1 = s1.position();
    for _ in 0..6 {
        sink.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels / 20);
        std::thread::sleep(Duration::from_millis(60));
    }
    let s2 = engine.status();
    assert!(
        Arc::ptr_eq(&s1, &s2),
        "steady playback must not republish the status every tick"
    );
    assert!(
        s2.position() > p1,
        "position still advances off the live atomic without a republish"
    );

    engine.send(Command::Stop {
        pause_device: false,
    });
    wait_until("phase Idle", || {
        sink.pull(4096);
        engine.status().phase == Phase::Idle
    });
    let (factory2, duration2) = wav_factory(5.0);
    load(&engine, 2, factory2, duration2);
    wait_until("phase Playing after idle wake", || {
        engine.status().phase == Phase::Playing
    });

    engine.shutdown();
}

fn engine_subscribe(engine: &EngineHandle) -> tokio::sync::mpsc::UnboundedReceiver<Event> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    engine.send(Command::Subscribe(tx));
    rx
}

#[test]
fn superseding_load_drops_stale_session() {
    let (sink, engine) = spawn_engine();

    let (gate_tx, gate_rx) = std::sync::mpsc::channel::<()>();
    let frames = TEST_CONFIG.sample_rate as usize;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let slow_factory: SourceFactory = Box::new(move || {
        let _ = gate_rx.recv();
        Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes)))
    });
    let (reply_tx, mut reply_rx) = tokio::sync::oneshot::channel();
    engine.send(Command::Load(LoadRequest {
        token: 1,
        factory: slow_factory,
        duration: Duration::from_secs(1),
        transition: Transition::Immediate,
        start_at: None,
        leading_silence: LeadingSilence::Keep,
        album_context: false,
        service_replay_gain: config::ReplayGainInfo::default(),
        mix: None,
        reply: Some(reply_tx),
    }));

    let (factory, duration) = wav_factory(5.0);
    load(&engine, 2, factory, duration);

    wait_until("superseded reply dropped", || {
        matches!(
            reply_rx.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Closed)
        )
    });

    let _ = gate_tx.send(());
    wait_until("playing token 2", || {
        let status = engine.status();
        status.token == 2 && status.phase == Phase::Playing
    });
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(engine.status().token, 2);
    wait_until("audio from token 2", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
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

#[test]
fn factory_error_reports_and_keeps_prior_audio() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);

    let (factory, duration) = wav_factory(10.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let broken: SourceFactory = Box::new(|| Err(std::io::Error::other("boom")));
    let result = try_load_with(
        &engine,
        2,
        broken,
        Duration::from_secs(1),
        Transition::Immediate,
    );
    assert!(result.is_err(), "broken factory must fail the load");

    let mut seen = Vec::new();
    wait_until("Error event carrying failed token 2", || {
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|e| matches!(e, Event::Error { token: 2, .. }))
    });

    assert_eq!(engine.status().token, 1);
    assert_eq!(engine.status().phase, Phase::Playing);
    wait_until("audio from token 1", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });
    engine.shutdown();
}

#[test]
fn a_source_that_cannot_open_fails_by_what_kept_it_shut() {
    let (_sink, engine) = spawn_engine();
    for (kind, expected) in [
        (std::io::ErrorKind::NotFound, super::FailureKind::NotFound),
        (
            std::io::ErrorKind::NotConnected,
            super::FailureKind::Unreachable,
        ),
        (std::io::ErrorKind::InvalidData, super::FailureKind::Other),
    ] {
        let broken: SourceFactory = Box::new(move || Err(std::io::Error::new(kind, "shut")));
        let result = try_load_with(
            &engine,
            2,
            broken,
            Duration::from_secs(1),
            Transition::Immediate,
        );
        assert_eq!(
            result.map_err(|error| error.kind),
            Err(expected),
            "{kind:?}"
        );
    }
    engine.shutdown();
}

#[test]
fn panicking_worker_fails_the_load_instead_of_hanging() {
    let (sink, engine) = spawn_engine();

    let (factory, duration) = wav_factory(10.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let panicking: SourceFactory = Box::new(|| panic!("malformed stream"));
    let result = try_load_with(
        &engine,
        2,
        panicking,
        Duration::from_secs(1),
        Transition::Immediate,
    );
    assert!(
        result.is_err_and(|e| e.message.contains("panicked")),
        "a worker panic must resolve the load as an error"
    );

    assert_eq!(engine.status().token, 1);
    assert_eq!(engine.status().phase, Phase::Playing);
    wait_until("audio from token 1", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn seek_moves_position_immediately_on_fresh_counters() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(10.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio flowing", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    let target = Duration::from_secs(3);
    engine.send(Command::Seek {
        position: target,
        token: None,
    });
    wait_until("position jumps to the seek target", || {
        engine.status().position() == target
    });

    wait_until("audio after seek", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });
    assert!(engine.status().position() > target);

    engine.shutdown();
}

#[test]
fn crossfade_while_paused_falls_back_and_stays_paused() {
    let (sink, engine) = spawn_engine();
    let (factory_a, duration_a) = wav_factory(10.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    engine.send(Command::Pause);
    wait_until("phase Paused", || engine.status().phase == Phase::Paused);

    let (factory_b, duration_b) = wav_factory(10.0);
    let outcome = load_with(
        &engine,
        2,
        factory_b,
        duration_b,
        Transition::Crossfade(Duration::from_secs(1)),
    );
    assert!(!outcome.crossfaded, "paused crossfade must fall back");
    assert_eq!(engine.status().phase, Phase::Paused, "pause is honored");
    assert!(!sink.is_playing(), "device stays paused");
    for _ in 0..5 {
        assert!(sink.pull(4096).iter().all(|s| *s == 0.0));
    }

    engine.send(Command::Resume);
    wait_until("phase Playing after resume", || {
        engine.status().phase == Phase::Playing
    });
    wait_until("audio from the new track", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn crossfade_on_idle_engine_falls_back_to_immediate() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(5.0);
    let outcome = load_with(
        &engine,
        1,
        factory,
        duration,
        Transition::Crossfade(Duration::from_secs(2)),
    );
    assert!(!outcome.crossfaded, "nothing to fade from");
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio flowing", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });
    engine.shutdown();
}

#[test]
fn seek_during_crossfade_resumes_the_outgoing_track() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio from A", || sink.pull(4096).iter().any(|s| *s != 0.0));

    let (factory_b, duration_b) = wav_factory(30.0);
    let outcome = load_with(
        &engine,
        2,
        factory_b,
        duration_b,
        Transition::Crossfade(Duration::from_secs(5)),
    );
    assert!(outcome.crossfaded);
    wait_until("status on incoming token 2", || engine.status().token == 2);

    engine.send(Command::Seek {
        position: Duration::from_secs(10),
        token: None,
    });
    wait_until("outgoing token 1 restored at the seek target", || {
        let status = engine.status();
        status.token == 1 && status.position() >= Duration::from_secs(10)
    });
    let mut seen = Vec::new();
    for _ in 0..80 {
        sink.pull(8192);
        std::thread::sleep(Duration::from_millis(5));
    }
    drain_events(&mut events, &mut seen);
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, Event::TrackSwitched { .. })),
        "fade cancelled, no TrackSwitched expected: {seen:?}"
    );
    assert_eq!(engine.status().token, 1);
    assert_eq!(engine.status().phase, Phase::Playing);
    wait_until("audio after seek", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.send(Command::Pause);
    wait_until("PhaseChanged names the revived session", || {
        drain_events(&mut events, &mut seen);
        seen.iter().any(|e| {
            matches!(
                e,
                Event::PhaseChanged {
                    token: 1,
                    phase: Phase::Paused
                }
            )
        })
    });
    assert!(
        !seen.iter().any(|e| matches!(
            e,
            Event::PhaseChanged {
                token: 2,
                phase: Phase::Paused
            }
        )),
        "no phase event for the retired incoming token: {seen:?}"
    );

    engine.shutdown();
}

#[test]
fn seek_during_crossfade_from_radio_is_ignored() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);

    let frames = 30 * TEST_CONFIG.sample_rate as usize;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let radio: SourceFactory = Box::new(move || {
        Ok(crate::decoder::from_stream_with_hint(
            std::io::Cursor::new(bytes),
            "wav",
        ))
    });
    load(&engine, 1, radio, Duration::from_secs(u64::MAX / 2));
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio from radio", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    let (factory_b, duration_b) = wav_factory(30.0);
    let outcome = load_with(
        &engine,
        2,
        factory_b,
        duration_b,
        Transition::Crossfade(Duration::from_secs(5)),
    );
    assert!(outcome.crossfaded);
    wait_until("status on incoming token 2", || engine.status().token == 2);

    engine.send(Command::Seek {
        position: Duration::from_secs(10),
        token: None,
    });

    let mut seen = Vec::new();
    wait_until("fade completes to token 2", || {
        sink.pull(8192);
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|e| matches!(e, Event::TrackSwitched { token: 2, .. }))
    });
    assert_eq!(
        engine.status().token,
        2,
        "the incoming session must survive the ignored seek"
    );
    assert_eq!(engine.status().phase, Phase::Playing);
    wait_until("audio still flowing after the ignored seek", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn radio_source_ignores_seek_and_ends_at_eof() {
    let (sink, engine) = spawn_engine();

    let frames = (0.25 * TEST_CONFIG.sample_rate as f64) as usize;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let factory: SourceFactory = Box::new(move || {
        Ok(crate::decoder::from_stream_with_hint(
            std::io::Cursor::new(bytes),
            "wav",
        ))
    });

    load(&engine, 1, factory, Duration::from_secs(u64::MAX / 2));
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio flowing", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    let before = engine.status().position();
    engine.send(Command::Seek {
        position: Duration::from_secs(60),
        token: None,
    });
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        engine.status().position() < before + Duration::from_secs(30),
        "seek on a non-seekable source must be ignored"
    );

    wait_until("stream end drains to Ended", || {
        sink.pull(8192);
        engine.status().phase == Phase::Ended
    });

    engine.shutdown();
}

#[test]
fn device_error_rebuilds_stream_and_resumes_position() {
    let (sink, engine, actor_tx) = spawn_engine_with_tx();
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    wait_until("played two seconds", || {
        sink.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels);
        engine.status().position() >= Duration::from_secs(2)
    });
    let position_before = engine.status().position();
    let opens_before = sink.open_calls();

    let _ = actor_tx.send(super::actor::ActorMsg::DeviceError { device_lost: true });

    wait_until("stream rebuilt", || sink.open_calls() > opens_before);
    wait_until("still playing after rebuild", || {
        engine.status().phase == Phase::Playing
    });

    let resumed = engine.status().position();
    assert!(
        resumed >= position_before.saturating_sub(Duration::from_millis(500)),
        "position must survive the rebuild: {position_before:?} -> {resumed:?}"
    );
    wait_until("audio after rebuild", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn device_rebuild_to_new_rate_retargets_the_decode() {
    let (sink, engine, actor_tx) = spawn_engine_with_tx();
    let (factory, duration) = wav_factory(1.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("played a quarter second", || {
        sink.pull(2048);
        engine.status().position() >= Duration::from_millis(250)
    });
    let position_before = engine.status().position();
    let opens_before = sink.open_calls();

    sink.set_device_config(SinkConfig::basic(
        TEST_CONFIG.channels,
        TEST_CONFIG.sample_rate / 2,
    ));
    let _ = actor_tx.send(super::actor::ActorMsg::DeviceError { device_lost: true });
    wait_until("stream rebuilt", || sink.open_calls() > opens_before);

    let mut real_samples = 0usize;
    wait_until("track drains to Ended", || {
        real_samples += sink.pull(2048).iter().filter(|s| **s != 0.0).count();
        engine.status().phase == Phase::Ended
    });
    let remaining = duration.saturating_sub(position_before).as_secs_f64();
    let expected = remaining * (TEST_CONFIG.sample_rate / 2) as f64 * TEST_CONFIG.channels as f64;
    assert!(
        (real_samples as f64) < expected * 1.4,
        "decode must resample to the rebuilt device's rate: \
         got {real_samples} samples for ~{remaining:.2}s (expected ≈{expected:.0})"
    );

    engine.shutdown();
}

#[test]
fn live_worker_failure_retires_the_session_and_reports() {
    let (sink, engine, actor_tx) = spawn_engine_with_tx();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio", || sink.pull(4096).iter().any(|s| *s != 0.0));

    let _ = actor_tx.send(super::actor::ActorMsg::Worker(
        super::worker::WorkerMsg::Failed {
            token: 1,
            error: "re-probe failed".to_string().into(),
        },
    ));

    wait_until("session retired to Idle", || {
        engine.status().phase == Phase::Idle
    });
    drain_events(&mut events, &mut seen);
    assert!(
        seen.iter()
            .any(|e| matches!(e, Event::Error { token: 1, .. })),
        "a live-session failure must surface an Error event: {seen:?}"
    );

    engine.shutdown();
}

#[test]
fn full_stop_pauses_the_device() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(5.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    engine.send(Command::Stop { pause_device: true });
    wait_until("phase Idle", || engine.status().phase == Phase::Idle);
    assert!(!sink.is_playing(), "full stop pauses the device");

    engine.shutdown();
}

#[test]
fn default_device_change_migrates_seekable_session() {
    let (sink, engine, actor_tx) = spawn_engine_with_tx();
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("played one second", || {
        sink.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels);
        engine.status().position() >= Duration::from_secs(1)
    });
    let position_before = engine.status().position();
    let opens_before = sink.open_calls();

    let _ = actor_tx.send(super::actor::ActorMsg::DefaultDeviceChanged);

    wait_until("stream rebuilt on the new default", || {
        sink.open_calls() > opens_before
    });
    wait_until("still playing after migration", || {
        engine.status().phase == Phase::Playing
    });
    assert!(
        engine.status().position() >= position_before.saturating_sub(Duration::from_millis(500)),
        "position survives the migration"
    );
    wait_until("audio after migration", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn default_device_change_interrupts_non_seekable_stream_for_reload() {
    let (sink, engine, actor_tx) = spawn_engine_with_tx();
    let mut events = engine_subscribe(&engine);

    let frames = TEST_CONFIG.sample_rate as usize * 10;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let factory: SourceFactory = Box::new(move || {
        Ok(crate::decoder::from_stream_with_hint(
            std::io::Cursor::new(bytes),
            "wav",
        ))
    });
    load(&engine, 1, factory, Duration::from_secs(u64::MAX / 2));
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio flowing", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });
    let opens_before = sink.open_calls();

    let _ = actor_tx.send(super::actor::ActorMsg::DefaultDeviceChanged);

    wait_until("reopened on new default device", || {
        sink.open_calls() > opens_before
    });
    let mut seen = Vec::new();
    wait_until("non-seekable stream emits Interrupted", || {
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::Interrupted {
            token: 1,
            resume: true,
        })
    });
    assert!(
        !seen.iter().any(|e| matches!(e, Event::Error { .. })),
        "default device change on non-seekable stream must emit Interrupted, not Error: {seen:?}"
    );

    engine.shutdown();
}

#[test]
fn manual_output_device_switch_on_non_seekable_emits_interrupted() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);

    let frames = TEST_CONFIG.sample_rate as usize * 10;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let factory: SourceFactory = Box::new(move || {
        Ok(crate::decoder::from_stream_with_hint(
            std::io::Cursor::new(bytes),
            "wav",
        ))
    });
    load(&engine, 1, factory, Duration::from_secs(u64::MAX / 2));
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio flowing", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });
    let opens_before = sink.open_calls();

    engine.send(Command::SetOutputDevice(Some("pipewire:headset".into())));
    wait_until("stream reopened on new device", || {
        sink.open_calls() > opens_before
    });
    assert_eq!(
        sink.0.lock().unwrap().opened_on.as_deref(),
        Some("pipewire:headset")
    );

    let mut seen = Vec::new();
    wait_until("non-seekable stream emits Interrupted", || {
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::Interrupted {
            token: 1,
            resume: true,
        })
    });
    assert!(
        !seen.iter().any(|e| matches!(e, Event::Error { .. })),
        "switching output on non-seekable stream must not kill playback with Error: {seen:?}"
    );

    engine.shutdown();
}

#[test]
fn manual_output_device_switch_rolls_back_when_target_fails() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(20.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio flowing", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });
    let opens_before = sink.open_calls();

    // Fail opening only the broken target device; rolling back to None succeeds.
    sink.0.lock().unwrap().fail_device = Some("alsa:broken".into());
    engine.send(Command::SetOutputDevice(Some("alsa:broken".into())));

    wait_until("rolled back to previous working device", || {
        sink.open_calls() > opens_before
    });
    assert_eq!(sink.0.lock().unwrap().opened_on, None);
    assert_eq!(engine.status().phase, Phase::Playing);
    wait_until("audio resumes after rollback", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn choosing_an_output_device_moves_playback_without_pausing() {
    let (sink, engine) = spawn_engine();
    engine.send(Command::SetDeviceChangeBehavior(
        config::DeviceChangeBehavior::Pause,
    ));
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("played one second", || {
        sink.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels);
        engine.status().position() >= Duration::from_secs(1)
    });
    let position_before = engine.status().position();
    let opens_before = sink.open_calls();

    engine.send(Command::SetOutputDevice(Some(
        "alsa:hw:CARD=0,DEV=0".into(),
    )));

    wait_until("stream reopened on the chosen device", || {
        sink.open_calls() > opens_before
    });
    assert_eq!(
        sink.0.lock().unwrap().device.as_deref(),
        Some("alsa:hw:CARD=0,DEV=0")
    );
    wait_until("still playing on the chosen device", || {
        engine.status().phase == Phase::Playing
    });
    assert!(
        engine.status().position() >= position_before.saturating_sub(Duration::from_millis(500)),
        "position survives the move"
    );
    wait_until("audio on the chosen device", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn a_new_output_device_is_announced_with_its_route() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    assert_eq!(
        engine.status().output().map(|route| route.kind),
        Some(crate::output::OutputKind::BuiltIn)
    );
    let mut seen = Vec::new();
    drain_events(&mut events, &mut seen);
    seen.clear();

    engine.send(Command::SetOutputDevice(Some("coreaudio:airplay".into())));

    wait_until("the move is announced", || {
        sink.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|event| matches!(event, Event::OutputChanged))
    });
    let route = engine.status().output().cloned().expect("a route");
    assert_eq!(route.id, "coreaudio:airplay");
    assert_eq!(route.kind, crate::output::OutputKind::AirPlay);
    assert!(!route.system_default);

    let announced = seen
        .iter()
        .filter(|event| matches!(event, Event::OutputChanged))
        .count();
    engine.send(Command::Pause);
    wait_until("phase Paused", || engine.status().phase == Phase::Paused);
    for _ in 0..10 {
        sink.pull(4096);
        std::thread::sleep(Duration::from_millis(10));
    }
    drain_events(&mut events, &mut seen);
    assert_eq!(
        seen.iter()
            .filter(|event| matches!(event, Event::OutputChanged))
            .count(),
        announced,
        "an unchanged route is not announced again"
    );

    engine.shutdown();
}

#[test]
fn device_change_pause_behavior_holds_after_migration() {
    let (sink, engine, actor_tx) = spawn_engine_with_tx();
    engine.send(Command::SetDeviceChangeBehavior(
        config::DeviceChangeBehavior::Pause,
    ));

    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("played one second", || {
        sink.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels);
        engine.status().position() >= Duration::from_secs(1)
    });
    let position_before = engine.status().position();
    let opens_before = sink.open_calls();

    let _ = actor_tx.send(super::actor::ActorMsg::DeviceError { device_lost: true });

    wait_until("stream rebuilt", || sink.open_calls() > opens_before);
    wait_until("held paused on the new device", || {
        engine.status().phase == Phase::Paused
    });
    assert!(!sink.is_playing(), "device stays paused");
    assert!(
        engine.status().position() >= position_before.saturating_sub(Duration::from_millis(500)),
        "position preserved while paused"
    );

    engine.send(Command::Resume);
    wait_until("phase Playing after resume", || {
        engine.status().phase == Phase::Playing
    });
    wait_until("audio after resume", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn stream_stall_rebuild_keeps_playing_under_pause_behavior() {
    let (sink, engine, actor_tx) = spawn_engine_with_tx();
    engine.send(Command::SetDeviceChangeBehavior(
        config::DeviceChangeBehavior::Pause,
    ));

    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("played one second", || {
        sink.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels);
        engine.status().position() >= Duration::from_secs(1)
    });
    let position_before = engine.status().position();
    let opens_before = sink.open_calls();

    let _ = actor_tx.send(super::actor::ActorMsg::DeviceError { device_lost: false });

    wait_until("stream rebuilt", || sink.open_calls() > opens_before);
    wait_until("still playing after the stall rebuild", || {
        engine.status().phase == Phase::Playing
    });
    assert!(
        sink.is_playing(),
        "same-device recovery keeps the device live"
    );
    assert!(
        engine.status().position() >= position_before.saturating_sub(Duration::from_millis(500)),
        "position survives the rebuild"
    );
    wait_until("audio after the rebuild", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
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

/// The ring is 2s on desktop and *empty* when `sink.play()` is called, so a
/// source that can't beat realtime on its own has to arrive with a cushion
/// already built. Every streaming source in the tree does this — it's what
/// `StreamBuffer::MIN_PREBUFFER_BYTES` and Apple Music's `PREBUFFER_BYTES` are
/// for. Here the cushion covers the whole drain, so playback is continuous even
/// though the producer never catches up.
#[test]
fn a_prebuffered_slow_source_does_not_starve_the_ring() {
    let silent = silent_pulls_against_paced_source(
        3 * TEST_AUDIO_BYTES_PER_SEC,
        TEST_AUDIO_BYTES_PER_SEC * 8 / 10,
    );
    assert!(
        silent <= DRAIN_ROUNDS / 10,
        "ring starved on {silent}/{DRAIN_ROUNDS} pulls — the prebuffer no longer covers the ring"
    );
}

/// The other half of the pair, and the reason the cushion has to be built
/// before the source is handed over rather than while it plays: with nothing
/// buffered, the same producer can't even get through the probe. Symphonia
/// treats a source with a known length as seekable and reads near the end of it
/// while probing, so the very first read waits on bytes the producer won't
/// release for another ten seconds and the load fails outright.
///
/// Without this case the test above passes for any producer fast enough to keep
/// up unaided, and stops saying anything about the prebuffer at all.
#[test]
fn an_unbuffered_slow_source_cannot_even_probe() {
    let err = match load_paced_source(0, TEST_AUDIO_BYTES_PER_SEC * 8 / 10) {
        Ok(_) => panic!("a source with nothing buffered must not load"),
        Err(e) => e,
    };
    assert!(
        err.contains("stalled"),
        "expected the probe to stall on unavailable bytes, got: {err}"
    );
}

#[test]
fn gapless_load_starts_on_the_sample_after_the_last_one() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(0.5);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let (factory_b, duration_b) = wav_factory(1.0);
    let outcome = load_with(&engine, 2, factory_b, duration_b, Transition::Gapless);
    assert!(outcome.gapless && !outcome.crossfaded);
    // Queued behind A: nothing switches until A has been heard to the end.
    assert_eq!(engine.status().token, 1);
    // Let both decoders fill their rings, so an empty block can only be a gap.
    std::thread::sleep(Duration::from_millis(200));

    let a_samples = (0.5 * TEST_CONFIG.sample_rate as f64) as usize * TEST_CONFIG.channels;
    let mut samples = Vec::new();
    while samples.len() < a_samples * 2 {
        samples.extend(sink.pull(1000));
    }
    wait_until("TrackSwitched", || {
        drain_events(&mut events, &mut seen);
        seen.iter().any(|e| {
            matches!(
                e,
                Event::TrackSwitched {
                    token: 2,
                    from_token: 1
                }
            )
        })
    });
    assert!(!seen.iter().any(|e| matches!(e, Event::Ended { .. })));
    assert_eq!(engine.status().token, 2);
    assert!(
        samples.iter().all(|sample| *sample != 0.0),
        "silence at sample {:?}",
        samples.iter().position(|sample| *sample == 0.0)
    );
    engine.shutdown();
}

#[test]
fn a_buffered_gapless_handoff_feeds_ahead_but_switches_once_at_the_audible_boundary() {
    let (sink, engine) = spawn_engine();
    sink.0.lock().unwrap().confirm_gapless_advance = true;
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = segments_factory(&[(0.1, 10_000)]);
    load(&engine, 1, factory_a, duration_a);
    let (factory_b, duration_b) = segments_factory(&[(0.1, -10_000)]);
    assert!(load_with(&engine, 2, factory_b, duration_b, Transition::Gapless).gapless);

    wait_until("B reaches the renderer queue", || {
        sink.pull(4096).iter().any(|sample| *sample < -0.1)
    });
    drain_events(&mut events, &mut seen);
    assert_eq!(engine.status().token, 1);
    assert!(
        !seen
            .iter()
            .any(|event| matches!(event, Event::TrackSwitched { .. }))
    );

    sink.0.lock().unwrap().audible_gapless_token = Some(2);
    wait_until("B takes over and ends", || {
        sink.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::Ended { token: 2 })
    });
    let switches = seen
        .iter()
        .filter(|event| {
            matches!(
                event,
                Event::TrackSwitched {
                    token: 2,
                    from_token: 1
                }
            )
        })
        .count();
    assert_eq!(switches, 1);
    assert!(!seen.contains(&Event::Ended { token: 1 }));
    engine.shutdown();
}

#[test]
fn moving_before_a_buffered_gapless_boundary_restarts_the_audible_track_at_its_tail() {
    let (sink, engine) = spawn_engine();
    {
        let mut shared = sink.0.lock().unwrap();
        shared.confirm_gapless_advance = true;
        // The total includes B. Only A's remaining 80 ms belongs in A's seek.
        shared.latency_micros.store(240_000, Ordering::Relaxed);
        shared.gapless_tail_latency.store(80_000, Ordering::Relaxed);
    }
    let mut events = engine_subscribe(&engine);
    let (factory_a, duration_a) = segments_factory(&[(0.5, 10_000)]);
    load(&engine, 1, factory_a, duration_a);
    let (factory_b, duration_b) = segments_factory(&[(0.5, -10_000)]);
    assert!(load_with(&engine, 2, factory_b, duration_b, Transition::Gapless).gapless);

    wait_until("audio from B already queued but still unheard", || {
        sink.pull(4096).iter().any(|sample| *sample < -0.1)
    });
    let (target, _) = send_to_target(&engine, "cast:other");
    let status = engine.status();
    assert_eq!(status.token, 1);
    assert_eq!(status.base_micros, 420_000);
    let mut seen = Vec::new();
    drain_events(&mut events, &mut seen);
    assert!(seen.contains(&Event::Unqueued { token: 2 }));
    assert!(
        !seen
            .iter()
            .any(|event| matches!(event, Event::TrackSwitched { .. }))
    );
    wait_until("the remaining tail of A plays on the new sink", || {
        target.pull(4096).iter().any(|sample| *sample > 0.1)
    });
    engine.shutdown();
}

#[test]
fn moving_from_a_buffered_sink_preserves_the_unheard_tail_without_a_successor() {
    let (sink, engine) = spawn_engine();
    {
        let mut shared = sink.0.lock().unwrap();
        shared.confirm_gapless_advance = true;
        shared.output_drained = Some(false);
        shared.latency_micros.store(80_000, Ordering::Relaxed);
    }
    let (factory, duration) = segments_factory(&[(0.5, 10_000)]);
    load(&engine, 1, factory, duration);
    wait_until("the callback submits the whole track", || {
        sink.pull(4096);
        engine.status().position() == Duration::from_millis(500)
    });

    let (target, _) = send_to_target(&engine, "cast:other");
    let status = engine.status();
    assert_eq!(status.token, 1);
    assert_eq!(status.base_micros, 420_000);
    wait_until("the unheard tail plays on the new sink", || {
        target.pull(4096).iter().any(|sample| *sample > 0.1)
    });
    engine.shutdown();
}

#[test]
fn a_boundary_reached_during_the_freeze_moves_the_incoming_track() {
    for move_home in [false, true] {
        let (local, engine) = spawn_engine();
        let (sink, _) = send_to_target(&engine, "airplay:old");
        {
            let mut shared = sink.0.lock().unwrap();
            shared.confirm_gapless_advance = true;
            shared.latency_micros.store(240_000, Ordering::Relaxed);
            shared.audible_gapless_on_freeze = Some(2);
        }
        let mut events = engine_subscribe(&engine);
        let (factory_a, duration_a) = segments_factory(&[(0.5, 10_000)]);
        load(&engine, 1, factory_a, duration_a);
        let (factory_b, duration_b) = segments_factory(&[(0.5, -10_000)]);
        assert!(load_with(&engine, 2, factory_b, duration_b, Transition::Gapless).gapless);

        wait_until("the old sink submits B", || {
            sink.pull(4096).iter().any(|sample| *sample < -0.1)
        });
        assert_eq!(engine.status().token, 1);

        let next = if move_home {
            engine.send(Command::PlayHere);
            wait_until("the local sink holds the output", || {
                on_target(&engine, "fake:default")
            });
            local
        } else {
            send_to_target(&engine, "cast:other").0
        };

        assert_eq!(engine.status().token, 2);
        assert_eq!(engine.status().base_micros, 0);
        let mut seen = Vec::new();
        drain_events(&mut events, &mut seen);
        assert!(seen.contains(&Event::TrackSwitched {
            token: 2,
            from_token: 1,
        }));
        assert!(!seen.contains(&Event::Unqueued { token: 2 }));
        wait_until("B plays on the new sink", || {
            next.pull(4096).iter().any(|sample| *sample < -0.1)
        });
        engine.shutdown();
    }
}

#[test]
fn an_empty_buffered_successor_does_not_replace_the_outgoing_track() {
    let (sink, engine) = spawn_engine();
    sink.0.lock().unwrap().confirm_gapless_advance = true;
    sink.0.lock().unwrap().output_drained = Some(false);
    let mut events = engine_subscribe(&engine);
    let (factory_a, duration_a) = wav_factory(0.1);
    load(&engine, 1, factory_a, duration_a);
    let (factory_b, _) = wav_factory(0.0);
    assert!(load_with(&engine, 2, factory_b, Duration::ZERO, Transition::Gapless).gapless);

    let mut seen = Vec::new();
    wait_until("the empty successor fails", || {
        sink.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|event| matches!(event, Event::Error { token: 2, .. }))
    });
    assert_eq!(engine.status().token, 1);
    assert!(!seen.contains(&Event::Ended { token: 1 }));

    sink.0.lock().unwrap().output_drained = Some(true);
    wait_until("the outgoing tail finishes", || {
        sink.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::Ended { token: 1 })
    });
    assert!(
        !seen
            .iter()
            .any(|event| matches!(event, Event::TrackSwitched { .. }))
    );
    engine.shutdown();
}

#[test]
fn a_cancelled_gapless_load_lets_the_current_track_end() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(0.5);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    let (factory_b, duration_b) = wav_factory(1.0);
    assert!(load_with(&engine, 2, factory_b, duration_b, Transition::Gapless).gapless);
    engine.send(Command::CancelPending);

    wait_until("A ends", || {
        sink.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.iter().any(|e| matches!(e, Event::Ended { token: 1 }))
    });
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, Event::TrackSwitched { .. }))
    );
    assert_eq!(engine.status().token, 1);
    assert!(sink.pull(4096).iter().all(|sample| *sample == 0.0));
    engine.shutdown();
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

#[test]
fn a_session_gone_quiet_emits_silent_once() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory, duration) = segments_factory(&[(0.5, LOUD), (4.0, 0)]);
    load(&engine, 1, factory, duration);

    pull_paced(&sink, || {
        drain_events(&mut events, &mut seen);
        engine.status().phase == Phase::Ended
    });
    for _ in 0..10 {
        sink.pull(4096);
        std::thread::sleep(Duration::from_millis(20));
    }
    drain_events(&mut events, &mut seen);

    let silent = silent_events(&seen);
    assert_eq!(silent.len(), 1, "once per silent stretch: {seen:?}");
    assert!(
        silent[0] >= Duration::from_secs(2),
        "after the span, not at its start: {:?}",
        silent[0]
    );
    engine.shutdown();
}

#[test]
fn music_after_a_pause_rearms_the_silent_event() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory, duration) = segments_factory(&[(0.3, LOUD), (2.5, 0), (0.3, LOUD), (2.5, 0)]);
    load(&engine, 1, factory, duration);

    pull_paced(&sink, || {
        drain_events(&mut events, &mut seen);
        engine.status().phase == Phase::Ended
    });
    drain_events(&mut events, &mut seen);

    let silent = silent_events(&seen);
    assert_eq!(silent.len(), 2, "one per stretch: {seen:?}");
    assert!(silent[0] < Duration::from_secs(3), "{silent:?}");
    assert!(silent[1] > Duration::from_secs(4), "{silent:?}");
    engine.shutdown();
}

#[test]
fn a_blip_between_ticks_rearms_the_silent_event() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory, duration) = segments_factory(&[(0.3, LOUD), (1.9, 0), (0.02, LOUD), (6.0, 0)]);
    load(&engine, 1, factory, duration);

    let samples =
        |seconds: f64| (seconds * TEST_CONFIG.sample_rate as f64) as usize * TEST_CONFIG.channels;
    let mut pulled = 0;
    pull_paced(&sink, || {
        pulled += 4096;
        drain_events(&mut events, &mut seen);
        !silent_events(&seen).is_empty()
    });

    // The blip and the silence after it reach the device in one block, so no
    // tick can see the counter at zero.
    std::thread::sleep(Duration::from_millis(200));
    sink.pull(samples(2.5) - pulled);

    wait_until("second Silent", || {
        sink.pull(4096);
        drain_events(&mut events, &mut seen);
        silent_events(&seen).len() == 2
    });
    engine.shutdown();
}

#[test]
fn silence_waits_until_the_quiet_track_is_the_visible_one() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("audio from A", || sink.pull(4096).iter().any(|s| *s != 0.0));

    // B is quiet for longer than the silence span while A still fades out.
    let (factory_b, duration_b) = segments_factory(&[(8.0, 0)]);
    load_with(
        &engine,
        2,
        factory_b,
        duration_b,
        Transition::Crossfade(Duration::from_secs(3)),
    );

    let silent_b = |seen: &[Event]| {
        seen.iter()
            .position(|e| matches!(e, Event::Silent { token: 2, .. }))
    };
    pull_paced(&sink, || {
        drain_events(&mut events, &mut seen);
        silent_b(&seen).is_some()
    });

    let switched = seen
        .iter()
        .position(|e| matches!(e, Event::TrackSwitched { token: 2, .. }));
    assert!(
        switched.is_some_and(|at| at < silent_b(&seen).unwrap()),
        "B is reported quiet only once A is gone: {seen:?}"
    );
    engine.shutdown();
}

#[test]
fn quiet_but_audible_music_is_not_silent() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    // About -40 dBFS, above the threshold.
    let (factory, duration) = segments_factory(&[(3.0, 330)]);
    load(&engine, 1, factory, duration);

    pull_paced(&sink, || {
        drain_events(&mut events, &mut seen);
        engine.status().phase == Phase::Ended
    });

    assert!(silent_events(&seen).is_empty(), "{seen:?}");
    engine.shutdown();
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

#[test]
fn leading_silence_is_trimmed_for_a_smart_crossfade() {
    let position = position_after_start(LeadingSilence::Trim, FADE, &[(2.0, 0), (3.0, LOUD)]);

    assert!(
        position >= Duration::from_millis(2000) && position < Duration::from_millis(2300),
        "position follows the track timeline past the dropped silence: {position:?}"
    );
}

#[test]
fn leading_silence_is_kept_without_the_flag() {
    let position = position_after_start(LeadingSilence::Keep, FADE, &[(2.0, 0), (3.0, LOUD)]);

    assert!(position < Duration::from_millis(500), "{position:?}");
}

#[test]
fn leading_silence_is_kept_when_the_load_does_not_crossfade() {
    let position = position_after_start(
        LeadingSilence::Trim,
        Transition::Immediate,
        &[(2.0, 0), (3.0, LOUD)],
    );

    assert!(position < Duration::from_millis(500), "{position:?}");
}

#[test]
fn leading_silence_trim_stops_at_the_cap() {
    let position = position_after_start(LeadingSilence::Trim, FADE, &[(8.0, 0), (3.0, LOUD)]);

    assert!(
        position >= LEADING_SILENCE_CAP
            && position < LEADING_SILENCE_CAP + Duration::from_millis(300),
        "{position:?}"
    );
}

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

#[test]
fn a_planned_mix_brings_the_incoming_track_in_on_the_target_frame() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    // A is silent until the mix starts at 3.0 s and loud from there on, so
    // B's entrance and A's cut at 3.5 s both show as level changes.
    let (factory_a, duration_a) = segments_factory(&[(0.5, LOUD), (2.5, 0), (7.0, LOUD)]);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: Duration::from_secs(3),
        mix: flat_mix(Duration::from_millis(500)),
    });

    let (factory_b, duration_b) = segments_factory(&[(5.0, LOUD / 2)]);
    let outcome = load_mixed(&engine, 2, factory_b, duration_b, 1).expect("mixed load");
    assert!(outcome.mixed && outcome.crossfaded && !outcome.gapless);
    std::thread::sleep(Duration::from_millis(200));

    // Paced well under the worker's refill, so a gap could only be the mix's.
    let mut samples = Vec::new();
    while samples.len() < samples_at(4.0) {
        samples.extend(sink.pull(4096));
        std::thread::sleep(Duration::from_millis(10));
    }
    wait_until("TrackSwitched", || {
        drain_events(&mut events, &mut seen);
        seen.iter().any(|e| {
            matches!(
                e,
                Event::TrackSwitched {
                    token: 2,
                    from_token: 1
                }
            )
        })
    });
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, Event::Stalled { .. } | Event::MixMissed { .. })),
        "{seen:?}"
    );

    let target = samples_at(3.0);
    let end = samples_at(3.5);
    let a_level = samples[0];
    let both = a_level * 1.5;
    let near = |s: f32, level: f32| (s - level).abs() < 1e-3 * a_level;
    assert_eq!(samples[target - 1], 0.0, "nothing before the mix start");
    let overlap = &samples[target..end];
    assert!(
        overlap.iter().all(|s| near(*s, both)),
        "A and B from the mix start to its last frame: {:?}",
        overlap.iter().position(|s| !near(*s, both))
    );
    let tail = &samples[end..samples_at(4.0)];
    assert!(
        tail.iter().all(|s| near(*s, a_level / 2.0)),
        "only B once the mix is over: {:?}",
        tail.iter().position(|s| !near(*s, a_level / 2.0))
    );
    assert_eq!(engine.status().token, 2);
    engine.shutdown();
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

#[test]
fn a_mixed_deck_enters_on_the_frame_of_its_start_at() {
    let (sink, engine) = spawn_engine();

    let (factory_a, duration_a) = segments_factory(&[(10.0, 0)]);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: Duration::from_secs(3),
        mix: flat_mix(Duration::from_millis(500)),
    });

    // Not on a packet boundary of the source.
    let entry_frame = 4_567;
    let entry = Duration::from_secs_f64(entry_frame as f64 / TEST_CONFIG.sample_rate as f64);
    let (factory_b, duration_b) = ramp_factory(0.7);
    let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
    engine.send(Command::Load(LoadRequest {
        token: 2,
        factory: factory_b,
        duration: duration_b,
        transition: FADE,
        start_at: Some(entry),
        leading_silence: LeadingSilence::Trim,
        album_context: false,
        service_replay_gain: config::ReplayGainInfo::default(),
        mix: Some(IncomingMix {
            mix: flat_mix(Duration::from_millis(500)),
            from_token: 1,
        }),
        reply: Some(reply_tx),
    }));
    reply_rx
        .blocking_recv()
        .expect("load reply")
        .expect("mixed load");

    let mut samples = Vec::new();
    while samples.len() < samples_at(3.1) {
        samples.extend(sink.pull(4096));
        std::thread::sleep(Duration::from_millis(10));
    }

    // A is silent, so the first sound is B's first frame.
    let first = samples
        .iter()
        .position(|s| s.abs() > 0.0)
        .expect("B is heard");
    assert_eq!(first / TEST_CONFIG.channels, 3 * 44_100);
    let frame = (samples[first] * 32768.0).round() as i64 - 1;
    assert!(
        (frame - entry_frame as i64).abs() <= 1,
        "B starts at frame {frame}, not {entry_frame}"
    );
    engine.shutdown();
}

#[test]
fn a_plan_the_decoder_has_passed_is_refused() {
    let (_sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(10.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    // Lets the worker fill its ring, seconds past `at`.
    std::thread::sleep(Duration::from_millis(200));
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: Duration::from_millis(500),
        mix: flat_mix(Duration::from_millis(500)),
    });
    engine.send(Command::PlanOutgoing {
        token: 9,
        at: Duration::from_secs(5),
        mix: flat_mix(Duration::from_millis(500)),
    });

    wait_until("MixMissed for both", || {
        drain_events(&mut events, &mut seen);
        [1, 9]
            .iter()
            .all(|token| seen.contains(&Event::MixMissed { token: *token }))
    });

    // Without an armed plan the incoming load is refused.
    let (factory_b, duration_b) = wav_factory(10.0);
    let refused = load_mixed(&engine, 2, factory_b, duration_b, 1);
    assert_mix_missed(&refused);
    engine.shutdown();
}

#[test]
fn a_seek_drops_a_planned_mix() {
    let (_sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: Duration::from_secs(20),
        mix: flat_mix(Duration::from_secs(1)),
    });
    engine.send(Command::Seek {
        position: Duration::from_secs(5),
        token: None,
    });

    wait_until("MixMissed", || {
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::MixMissed { token: 1 })
    });
    engine.shutdown();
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

#[test]
fn a_ready_load_waits_for_the_worker_to_answer_the_plan() {
    let outcome = mixed_while_unanswered(Duration::from_millis(300));
    assert!(outcome.is_ok_and(|outcome| outcome.mixed));
}

#[test]
fn a_plan_left_unanswered_refuses_the_load() {
    assert_mix_missed(&mixed_while_unanswered(Duration::from_secs(5)));
}

/// A load whose mix cannot play is refused rather than started some other way.
fn assert_mix_missed(outcome: &Result<LoadOutcome, Failure>) {
    assert!(
        matches!(outcome, Err(failure) if failure.kind == FailureKind::MixMissed),
        "{outcome:?}"
    );
}

#[test]
fn a_mix_start_playback_has_passed_refuses_the_load() {
    let (sink, engine) = spawn_engine();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: Duration::from_secs(3),
        mix: flat_mix(Duration::from_millis(500)),
    });

    // Play A past the start, still inside its mix.
    let mut pulled = 0;
    while pulled < samples_at(3.2) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }

    let (factory_b, duration_b) = wav_factory(10.0);
    assert_mix_missed(&load_mixed(&engine, 2, factory_b, duration_b, 1));
    assert_eq!(engine.status().token, 1, "A plays on");
    engine.shutdown();
}

#[test]
fn a_refused_mix_does_not_end_the_track_at_the_mix_end() {
    let (sink, engine) = spawn_engine();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: Duration::from_secs(3),
        mix: flat_mix(Duration::from_millis(500)),
    });

    // The decoder runs a ring ahead, so A's deck is live when B is refused.
    let mut pulled = 0;
    while pulled < samples_at(3.2) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }
    let (factory_b, duration_b) = wav_factory(10.0);
    assert_mix_missed(&load_mixed(&engine, 2, factory_b, duration_b, 1));

    // Without the plan, A plays on well past the mix end at 3.5 s.
    let mut tail = Vec::new();
    while tail.len() < samples_at(1.5) {
        tail.extend(sink.pull(4096));
        std::thread::sleep(Duration::from_millis(10));
    }
    let status = engine.status();
    assert_eq!((status.token, status.phase), (1, Phase::Playing));
    let late = &tail[samples_at(1.0)..];
    assert!(late.iter().any(|s| *s != 0.0), "A is still audible");
    engine.shutdown();
}

#[test]
fn a_cancelled_plan_lets_the_track_play_past_its_mix() {
    let (sink, engine) = spawn_engine();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    // Past the ring the worker may fill before it reads the plan.
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_millis(500)),
    });
    engine.send(Command::CancelPlan { token: 1 });

    // Armed, A would end at 3.5 s.
    let mut pulled = 0;
    while pulled < samples_at(4.5) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }
    let status = engine.status();
    assert_eq!((status.token, status.phase), (1, Phase::Playing));

    let (factory_b, duration_b) = wav_factory(10.0);
    assert_mix_missed(&load_mixed(&engine, 2, factory_b, duration_b, 1));
    engine.shutdown();
}

#[test]
fn a_plan_cancelled_after_the_incoming_deck_is_installed_does_not_mix() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_millis(500)),
    });
    let (factory_b, duration_b) = wav_factory(10.0);
    let outcome = load_mixed(&engine, 2, factory_b, duration_b, 1).expect("mixed load");
    assert!(outcome.mixed);

    // The session drops the plan before it has processed the load's reply.
    engine.send(Command::CancelPlan { token: 1 });

    // Mixing, A would end at 3.5 s and B would take over.
    let mut pulled = 0;
    while pulled < samples_at(4.5) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }
    drain_events(&mut events, &mut seen);
    let status = engine.status();
    assert_eq!(
        (status.token, status.phase, status.fading.is_some()),
        (1, Phase::Playing, false),
        "A plays on alone: {seen:?}"
    );
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, Event::TrackSwitched { .. })),
        "{seen:?}"
    );
    engine.shutdown();
}

#[test]
fn cancelling_a_buffered_live_mix_restores_the_audible_outgoing_deck() {
    let (sink, engine) = spawn_engine();
    sink.0.lock().unwrap().confirm_gapless_advance = true;

    let (factory_a, duration_a) = wav_factory(10.0);
    load(&engine, 1, factory_a, duration_a);
    let mix_length = Duration::from_secs(2);
    let mut curves = mix::flat_curves(2);
    curves.speed = vec![2.0, 2.0];
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: DeckMix::new(curves, mix::TEST_FILTERS, mix_length, mix_length).expect("valid mix"),
    });
    let (factory_b, duration_b) = wav_factory(10.0);
    let outcome = load_mixed_with(&engine, 2, factory_b, duration_b, 1, flat_mix(mix_length))
        .expect("mixed load");
    assert!(outcome.mixed);

    wait_until("the sink queues part of the mix", || {
        sink.pull(4096);
        engine.status().fading.as_ref().is_some_and(|fading| {
            fading.played_samples.load(Ordering::Acquire) >= samples_at(3.5) as u64
        })
    });
    let status = engine.status();
    let played = status
        .fading
        .as_ref()
        .expect("outgoing deck")
        .played_samples
        .load(Ordering::Acquire);
    assert_eq!(status.token, 2);
    let render_cursor = Duration::from_micros(
        played * 1_000_000 / (u64::from(TEST_CONFIG.sample_rate) * TEST_CONFIG.channels as u64),
    );
    assert!(
        status.fading_position().expect("outgoing source position")
            >= render_cursor + Duration::from_millis(250)
    );

    // The renderer has consumed PCM only up to before the mix starts. Its
    // heard position on A has none of the speed drift already visible above.
    sink.0
        .lock()
        .unwrap()
        .latency_micros
        .store(750_000, Ordering::Relaxed);
    engine.send(Command::CancelPlan { token: 1 });
    wait_until("A resumes without the incoming deck", || {
        let status = engine.status();
        status.token == 1 && status.fading.is_none() && sink.is_playing()
    });
    assert_eq!(
        engine.status().position(),
        render_cursor - Duration::from_millis(750),
    );
    engine.shutdown();
}

#[test]
fn a_plan_whose_incoming_deck_never_arrives_does_not_cut_the_track() {
    let (sink, engine) = spawn_engine();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_millis(500)),
    });

    // B is still resolving; mixing alone, A would end at 3.5 s.
    let mut samples = Vec::new();
    while samples.len() < samples_at(5.0) {
        samples.extend(sink.pull(4096));
        std::thread::sleep(Duration::from_millis(10));
    }
    let status = engine.status();
    assert_eq!((status.token, status.phase), (1, Phase::Playing));
    let late = &samples[samples_at(4.0)..];
    assert!(late.iter().any(|s| *s != 0.0), "A is still audible");
    engine.shutdown();
}

#[test]
fn a_planned_mix_can_follow_a_planned_mix() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(10.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    // Past the ring the worker may fill before it reads the plan.
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_millis(500)),
    });
    let (factory_b, duration_b) = wav_factory(30.0);
    assert!(load_mixed(&engine, 2, factory_b, duration_b, 1).is_ok_and(|outcome| outcome.mixed));

    pull_paced(&sink, || {
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|e| matches!(e, Event::TrackSwitched { token: 2, .. }))
    });

    // B is past its own mix; its outgoing plan starts well ahead of the decoder.
    engine.send(Command::PlanOutgoing {
        token: 2,
        at: Duration::from_secs(20),
        mix: flat_mix(Duration::from_millis(500)),
    });
    std::thread::sleep(Duration::from_millis(200));
    let (factory_c, duration_c) = wav_factory(10.0);
    let outcome = load_mixed(&engine, 3, factory_c, duration_c, 2).expect("mixed load");

    drain_events(&mut events, &mut seen);
    assert!(!seen.contains(&Event::MixMissed { token: 2 }), "{seen:?}");
    assert!(outcome.mixed, "{outcome:?}");
    engine.shutdown();
}

#[test]
fn position_follows_the_source_an_incoming_deck_read_faster() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(10.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_secs(1)),
    });

    // B ramps from double speed to normal over the 1 s mix: it reads 1.5 s.
    let mut curves = mix::flat_curves(2);
    curves.speed = vec![2.0, 1.0];
    let step = Duration::from_secs(1);
    let ramp = DeckMix::new(curves, mix::TEST_FILTERS, step, step).expect("valid mix");
    let (factory_b, duration_b) = wav_factory(30.0);
    let outcome = load_mixed_with(&engine, 2, factory_b, duration_b, 1, ramp);
    assert!(outcome.is_ok_and(|outcome| outcome.mixed));

    // 2 s past the mix end, B's source is at 3.5 s, not 3 s.
    let mut pulled = 0;
    while pulled < samples_at(PAST_THE_RING.as_secs_f64() + 3.0) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }
    drain_events(&mut events, &mut seen);
    assert!(
        seen.iter()
            .any(|e| matches!(e, Event::TrackSwitched { token: 2, .. })),
        "{seen:?}"
    );
    let played = pulled as f64 / samples_at(1.0) as f64;
    let source = played - PAST_THE_RING.as_secs_f64() + 0.5;
    let position = engine.status().position().as_secs_f64();
    assert!((position - source).abs() < 0.01, "{position} vs {source}");
    engine.shutdown();
}

#[test]
fn a_crossfade_both_decks_outrun_still_ends_the_incoming_track() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    // Both run dry long before the 2 s fade is up.
    let (factory_a, duration_a) = wav_factory(0.3);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    let (factory_b, duration_b) = wav_factory(0.2);
    load_with(
        &engine,
        2,
        factory_b,
        duration_b,
        Transition::Crossfade(Duration::from_secs(2)),
    );

    wait_until("B ends", || {
        sink.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::Ended { token: 2 })
    });
    engine.shutdown();
}

#[test]
fn position_waits_for_the_mix_the_worker_rendered_ahead() {
    let (sink, engine) = spawn_engine();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    // A runs at double speed through its 1 s mix, reading 2 s of the track.
    let mut curves = mix::flat_curves(2);
    curves.speed = vec![2.0, 2.0];
    let step = Duration::from_secs(1);
    let fast = DeckMix::new(curves, mix::TEST_FILTERS, step, step).expect("valid mix");
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: fast,
    });

    // The ring now holds the mix, 1.5 s ahead of what has played.
    let mut pulled = 0;
    while pulled < samples_at(1.5) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(300));

    let played = pulled as f64 / samples_at(1.0) as f64;
    // An underrun under load can leave it behind; the mix must not put it ahead.
    let position = engine.status().position().as_secs_f64();
    assert!(position <= played + 0.01, "{position} vs {played}");
    engine.shutdown();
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

#[test]
fn a_plan_for_a_source_that_cannot_seek_is_refused() {
    let (_sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory, duration) = radio_factory(10.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_millis(500)),
    });

    // A refused load could not take the plan back, and A would end at the mix.
    wait_until("MixMissed", || {
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::MixMissed { token: 1 })
    });
    engine.shutdown();
}

#[test]
fn a_plan_for_a_track_still_fading_in_is_refused() {
    let (_sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(10.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    let (factory_b, duration_b) = wav_factory(10.0);
    assert!(load_with(&engine, 2, factory_b, duration_b, FADE).crossfaded);

    // A seek could not take the plan back while A fades out.
    engine.send(Command::PlanOutgoing {
        token: 2,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_millis(500)),
    });
    wait_until("MixMissed", || {
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::MixMissed { token: 2 })
    });
    engine.shutdown();
}

#[test]
fn a_plan_cancelled_as_the_worker_starts_it_lets_the_track_play_on() {
    let (sink, engine) = spawn_engine();
    let gate = Arc::new(std::sync::atomic::AtomicBool::new(false));

    // The worker stalls in a read just before the mix start at 2.91 s.
    let stall = TEST_AUDIO_BYTES_PER_SEC * 29 / 10;
    let (factory_a, duration_a) = held_factory(30.0, stall, gate.clone());
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    std::thread::sleep(Duration::from_millis(100));
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: Duration::from_millis(2_910),
        mix: flat_mix(Duration::from_millis(500)),
    });
    std::thread::sleep(Duration::from_millis(100));

    let mut pulled = 0;
    while pulled < samples_at(1.0) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(200));

    // The plan reads as armed, so the cancel only queues for the worker,
    // which starts the mix as soon as its read returns.
    engine.send(Command::CancelPlan { token: 1 });
    std::thread::sleep(Duration::from_millis(100));
    gate.store(true, std::sync::atomic::Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(300));

    // Started, A would end at 3.41 s.
    while pulled < samples_at(4.5) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(300));
    let tail = sink.pull(4096);
    let status = engine.status();
    assert_eq!((status.token, status.phase), (1, Phase::Playing));
    assert!(tail.iter().any(|s| *s != 0.0), "A is still audible");
    engine.shutdown();
}

#[test]
fn an_incoming_deck_shorter_than_the_mix_ends_after_the_switch() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(10.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_secs(1)),
    });
    // B runs dry 0.3 s into the 1 s mix.
    let (factory_b, duration_b) = wav_factory(0.3);
    let mix = flat_mix(Duration::from_secs(1));
    let outcome = load_mixed_with(&engine, 2, factory_b, duration_b, 1, mix);
    assert!(outcome.is_ok_and(|outcome| outcome.mixed));

    pull_paced(&sink, || {
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|e| matches!(e, Event::TrackSwitched { token: 2, .. }))
    });
    wait_until("B ends", || {
        sink.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::Ended { token: 2 })
    });

    let switched = seen
        .iter()
        .position(|e| matches!(e, Event::TrackSwitched { token: 2, .. }));
    let ended = seen.iter().position(|e| *e == Event::Ended { token: 2 });
    assert!(switched < ended, "A fades out before B ends: {seen:?}");
    engine.shutdown();
}

#[test]
fn a_plan_cancelled_late_in_a_short_track_keeps_the_position() {
    let (sink, engine) = spawn_engine();

    let (factory_a, duration_a) = wav_factory(6.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    engine.send(Command::PlanOutgoing {
        token: 1,
        at: PAST_THE_RING,
        mix: flat_mix(Duration::from_millis(2_500)),
    });

    // Inside the mix and inside the seek guard before the end (6 s - 2 s).
    let mut pulled = 0;
    while pulled < samples_at(5.2) {
        pulled += sink.pull(4096).len();
        std::thread::sleep(Duration::from_millis(10));
    }
    engine.send(Command::CancelPlan { token: 1 });
    std::thread::sleep(Duration::from_millis(300));

    // Recovery resumes where playback was, not at the guard's 4 s.
    let position = engine.status().position();
    assert!(position >= Duration::from_millis(5_100), "{position:?}");
    engine.shutdown();
}

#[test]
fn a_backend_reroute_refreshes_the_route_without_reopening() {
    let (sink, engine, tx) = spawn_engine_with_tx();
    let mut events = engine_subscribe(&engine);
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    let opens = sink.open_calls();
    let mut seen = Vec::new();
    drain_events(&mut events, &mut seen);
    seen.clear();

    sink.0.lock().unwrap().device = Some("coreaudio:homepod".into());
    let _ = tx.send(super::actor::ActorMsg::Rerouted);

    wait_until("the reroute is announced", || {
        sink.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|event| matches!(event, Event::OutputChanged))
    });
    let route = engine.status().output().cloned().expect("a route");
    assert_eq!(route.id, "coreaudio:homepod");
    assert_eq!(sink.open_calls(), opens, "the stream is not rebuilt");
    engine.shutdown();
}

fn on_target(engine: &EngineHandle, id: &str) -> bool {
    engine.status().output().is_some_and(|route| route.id == id)
}

#[test]
fn a_target_holds_the_output_until_its_link_reports_it_lost() {
    let (local, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let target = FakeSinkHandle::default();
    target.0.lock().unwrap().device = Some("cast:tv".into());
    let link = engine.target_link();
    engine.send(Command::PlayOn {
        target: link.clone(),
        sink: Box::new(FakeSink(target.clone())),
    });
    wait_until("the target holds the output", || {
        target.pull(4096);
        on_target(&engine, "cast:tv")
    });
    wait_until("the local stream is closed while the target plays", || {
        target.pull(4096);
        local.0.lock().unwrap().opened.is_none()
    });

    engine.target_link().lost("an older target");
    for _ in 0..10 {
        target.pull(4096);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(on_target(&engine, "cast:tv"), "a stale link is ignored");

    link.lost("the TV went away");
    let mut seen = Vec::new();
    wait_until("the output comes home", || {
        local.pull(4096);
        drain_events(&mut events, &mut seen);
        on_target(&engine, "fake:default")
    });
    wait_until("the loss is announced", || {
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::TargetLost {
            target: link.id(),
            message: "the TV went away".into(),
        })
    });
    assert!(target.0.lock().unwrap().opened.is_none());
    assert_eq!(engine.status().phase, Phase::Playing);
    engine.shutdown();
}

#[test]
fn picking_a_local_output_brings_the_output_home_from_a_target() {
    let (local, engine) = spawn_engine();
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let target = FakeSinkHandle::default();
    target.0.lock().unwrap().device = Some("cast:tv".into());
    let link = engine.target_link();
    engine.send(Command::PlayOn {
        target: link.clone(),
        sink: Box::new(FakeSink(target.clone())),
    });
    wait_until("the target holds the output", || {
        target.pull(4096);
        on_target(&engine, "cast:tv")
    });

    engine.send(Command::SetOutputDevice(Some(
        "coreaudio:headphones".into(),
    )));
    wait_until("home on the picked output", || {
        local.pull(4096);
        on_target(&engine, "coreaudio:headphones")
    });
    engine.send(Command::PlayHere);
    for _ in 0..5 {
        local.pull(4096);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        on_target(&engine, "coreaudio:headphones"),
        "PlayHere at home changes nothing"
    );
    engine.shutdown();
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

#[test]
fn moving_a_live_stream_asks_for_a_reload_instead_of_failing() {
    let (_local, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let frames = TEST_CONFIG.sample_rate as usize * 10;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let factory: SourceFactory = Box::new(move || {
        Ok(crate::decoder::from_stream_with_hint(
            std::io::Cursor::new(bytes),
            "wav",
        ))
    });
    load(&engine, 1, factory, Duration::from_secs(u64::MAX / 2));
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    send_to_target(&engine, "cast:tv");
    let mut seen = Vec::new();
    wait_until("the reload is asked for", || {
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::Interrupted {
            token: 1,
            resume: true,
        })
    });
    assert!(
        !seen
            .iter()
            .any(|event| matches!(event, Event::Error { .. })),
        "a deliberate move is no playback error: {seen:?}"
    );
    engine.shutdown();
}

#[test]
fn an_output_setting_reloads_a_live_stream_instead_of_failing() {
    reloads_a_live_stream(vec![
        Command::SetAudioBufferFrames(256),
        Command::SetAudioBufferFrames(512),
    ]);
    reloads_a_live_stream(vec![Command::SetSampleRateMode(
        config::SampleRateMode::Fixed,
    )]);
}

fn reloads_a_live_stream(settings: Vec<Command>) {
    let (_local, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let frames = TEST_CONFIG.sample_rate as usize * 10;
    let bytes = wav_bytes(frames, TEST_CONFIG.sample_rate, TEST_CONFIG.channels as u16);
    let factory: SourceFactory = Box::new(move || {
        Ok(crate::decoder::from_stream_with_hint(
            std::io::Cursor::new(bytes),
            "wav",
        ))
    });
    load(&engine, 1, factory, Duration::from_secs(u64::MAX / 2));
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    for setting in settings {
        engine.send(setting);
    }
    let mut seen = Vec::new();
    wait_until("the reload is asked for", || {
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::Interrupted {
            token: 1,
            resume: true,
        })
    });
    assert!(
        !seen
            .iter()
            .any(|event| matches!(event, Event::Error { .. })),
        "a changed setting is no playback error: {seen:?}"
    );
    engine.shutdown();
}

#[test]
fn losing_a_target_holds_paused_when_device_changes_pause() {
    let (local, engine) = spawn_engine();
    engine.send(Command::SetDeviceChangeBehavior(
        config::DeviceChangeBehavior::Pause,
    ));
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let (_target, link) = send_to_target(&engine, "cast:tv");
    link.lost("the TV went away");
    wait_until("home and paused", || {
        local.pull(4096);
        on_target(&engine, "fake:default") && engine.status().phase == Phase::Paused
    });
    engine.shutdown();
}

#[test]
fn a_target_that_refuses_leaves_playback_where_it_was() {
    let (local, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let target = FakeSinkHandle::default();
    {
        let mut shared = target.0.lock().unwrap();
        shared.device = Some("cast:tv".into());
        shared.fail_reopen = true;
    }
    let link = engine.target_link();
    engine.send(Command::PlayOn {
        target: link.clone(),
        sink: Box::new(FakeSink(target)),
    });
    let mut seen = Vec::new();
    wait_until("the refusal is announced", || {
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::TargetRefused {
            target: link.id(),
            staying: None,
        })
    });
    assert!(
        !seen
            .iter()
            .any(|event| matches!(event, Event::Error { .. })),
        "the session survives the refusal: {seen:?}"
    );
    assert!(on_target(&engine, "fake:default"));
    assert_eq!(engine.status().phase, Phase::Playing);
    wait_until("audio still flows here", || {
        local.pull(4096).iter().any(|s| *s != 0.0)
    });
    engine.shutdown();
}

#[test]
fn a_target_lost_before_the_hand_over_is_not_taken() {
    let (local, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let target = FakeSinkHandle::default();
    target.0.lock().unwrap().device = Some("cast:tv".into());
    let link = engine.target_link();
    link.lost("the TV refused the stream");
    engine.send(Command::PlayOn {
        target: link.clone(),
        sink: Box::new(FakeSink(target)),
    });
    let mut seen = Vec::new();
    wait_until("the hand-over is refused", || {
        local.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::TargetRefused {
            target: link.id(),
            staying: None,
        })
    });
    assert!(on_target(&engine, "fake:default"));
    assert_eq!(engine.status().phase, Phase::Playing);
    engine.shutdown();
}

#[test]
fn errors_from_the_parked_local_stream_leave_the_target_alone() {
    let (_local, engine, tx) = spawn_engine_with_tx();
    engine.send(Command::SetDeviceChangeBehavior(
        config::DeviceChangeBehavior::Pause,
    ));
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    let (target, _link) = send_to_target(&engine, "cast:tv");
    tx.send(super::actor::ActorMsg::DeviceError { device_lost: true })
        .expect("actor alive");
    for _ in 0..30 {
        target.pull(4096);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(on_target(&engine, "cast:tv"));
    assert_eq!(engine.status().phase, Phase::Playing);
    engine.shutdown();
}

#[test]
fn moving_near_the_end_resumes_where_playback_was() {
    let (local, engine) = spawn_engine();
    let (factory, duration) = wav_factory(3.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("inside the last two seconds", || {
        local.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels / 20);
        engine.status().position() >= Duration::from_millis(1_500)
    });
    engine.send(Command::Pause);
    wait_until("paused", || engine.status().phase == Phase::Paused);
    let before = engine.status().position();

    send_to_target(&engine, "cast:tv");
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        engine.status().position() + Duration::from_millis(50) >= before,
        "{:?} replays from before {before:?}",
        engine.status().position()
    );
    engine.shutdown();
}

#[test]
fn a_target_that_refuses_keeps_the_queued_track() {
    let (local, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();
    let (factory_a, duration_a) = wav_factory(0.5);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    let (factory_b, duration_b) = wav_factory(1.0);
    assert!(load_with(&engine, 2, factory_b, duration_b, Transition::Gapless).gapless);

    let target = FakeSinkHandle::default();
    {
        let mut shared = target.0.lock().unwrap();
        shared.device = Some("cast:tv".into());
        shared.fail_reopen = true;
    }
    let link = engine.target_link();
    engine.send(Command::PlayOn {
        target: link.clone(),
        sink: Box::new(FakeSink(target)),
    });
    wait_until("the refusal is announced", || {
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|event| matches!(event, Event::TargetRefused { .. }))
    });

    wait_until("the queued track follows", || {
        local.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.iter().any(|event| {
            matches!(
                event,
                Event::TrackSwitched {
                    token: 2,
                    from_token: 1
                }
            )
        })
    });
    assert!(!seen.iter().any(|e| matches!(e, Event::Ended { token: 1 })));
    engine.shutdown();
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

#[test]
fn a_slow_target_resumes_where_the_old_output_stopped() {
    let (local, engine) = spawn_engine();
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("a second in", || {
        local.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels / 20);
        engine.status().position() >= Duration::from_secs(1)
    });

    let (_target, audible) = send_to_slow_target(&engine, &local, Duration::from_millis(500));
    let heard = Duration::from_secs_f64(
        audible as f64 / (TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels) as f64,
    );
    assert!(
        heard < Duration::from_millis(150),
        "the old output played {heard:?} the target then plays again"
    );
    assert_eq!(engine.status().phase, Phase::Playing);
    engine.shutdown();
}

#[test]
fn a_seek_drops_what_the_sink_queued_ahead() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    let flushed = sink.0.lock().unwrap().flush_calls;

    engine.send(Command::Seek {
        position: Duration::from_secs(10),
        token: Some(1),
    });
    wait_until("the queued audio is dropped", || {
        sink.pull(4096);
        sink.0.lock().unwrap().flush_calls > flushed
    });
    engine.shutdown();
}

#[test]
fn a_slow_target_does_not_let_the_old_output_move_on_to_the_queued_track() {
    let (local, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();
    let (factory_a, duration_a) = wav_factory(1.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    let (factory_b, duration_b) = wav_factory(1.0);
    assert!(load_with(&engine, 2, factory_b, duration_b, Transition::Gapless).gapless);
    wait_until("most of A played", || {
        local.pull(TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels / 20);
        engine.status().position() >= Duration::from_millis(700)
    });

    let (target, audible) = send_to_slow_target(&engine, &local, Duration::from_millis(800));
    let heard = Duration::from_secs_f64(
        audible as f64 / (TEST_CONFIG.sample_rate as usize * TEST_CONFIG.channels) as f64,
    );
    assert!(
        heard < Duration::from_millis(150),
        "the old output played on into B for {heard:?} while the target opened"
    );
    drain_events(&mut events, &mut seen);
    assert_eq!(engine.status().token, 1, "A resumes on the target");
    // The move unqueues B; A plays out on the target and the session loads B after it.
    wait_until("A ends on the target", || {
        target.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.iter().any(|e| matches!(e, Event::Ended { token: 1 }))
    });
    assert!(
        !seen
            .iter()
            .any(|e| matches!(e, Event::TrackSwitched { .. })),
        "the old output moved on to B while the target opened: {seen:?}"
    );
    engine.shutdown();
}

#[test]
fn a_target_lost_while_a_track_loads_holds_it_paused_when_device_changes_pause() {
    let (local, engine) = spawn_engine();
    engine.send(Command::SetDeviceChangeBehavior(
        config::DeviceChangeBehavior::Pause,
    ));
    let (_target, link) = send_to_target(&engine, "cast:tv");

    let (gate_tx, gate_rx) = std::sync::mpsc::channel::<()>();
    let bytes = wav_bytes(
        TEST_CONFIG.sample_rate as usize * 5,
        TEST_CONFIG.sample_rate,
        TEST_CONFIG.channels as u16,
    );
    let gated: SourceFactory = Box::new(move || {
        let _ = gate_rx.recv();
        Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes)))
    });
    engine.send(Command::Load(LoadRequest {
        token: 1,
        factory: gated,
        duration: Duration::from_secs(5),
        transition: Transition::Immediate,
        start_at: None,
        leading_silence: LeadingSilence::Keep,
        album_context: false,
        service_replay_gain: config::ReplayGainInfo::default(),
        mix: None,
        reply: None,
    }));
    link.lost("the TV went away");
    wait_until("home", || on_target(&engine, "fake:default"));

    let _ = gate_tx.send(());
    wait_until("the track loaded", || engine.status().token == 1);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(engine.status().phase, Phase::Paused);
    assert!(local.pull(4096).iter().all(|sample| *sample == 0.0));
    engine.shutdown();
}

#[test]
fn a_slow_move_during_a_crossfade_lands_on_the_incoming_track() {
    let (local, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();
    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio from A", || {
        local.pull(4096).iter().any(|s| *s != 0.0)
    });
    let (factory_b, _) = wav_factory(20.0);
    load_with(
        &engine,
        2,
        factory_b,
        Duration::from_secs(20),
        Transition::Crossfade(Duration::from_secs(5)),
    );
    wait_until("the fade runs", || engine.status().token == 2);
    local.pull(4096);

    let (target, _) = send_to_slow_target(&engine, &local, Duration::from_millis(500));
    wait_until("the switch is told once", || {
        target.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.iter()
            .any(|e| matches!(e, Event::TrackSwitched { token: 2, .. }))
    });
    let status = engine.status();
    assert_eq!(status.token, 2);
    assert_eq!(status.duration, Duration::from_secs(20));
    assert!(
        status.position() < Duration::from_secs(2),
        "{:?}",
        status.position()
    );

    engine.send(Command::Seek {
        position: Duration::from_secs(10),
        token: Some(2),
    });
    wait_until("the seek lands on B", || {
        target.pull(4096);
        engine.status().position() >= Duration::from_secs(10)
    });
    drain_events(&mut events, &mut seen);
    let switches = seen
        .iter()
        .filter(|e| matches!(e, Event::TrackSwitched { token: 2, .. }))
        .count();
    assert_eq!(switches, 1, "{seen:?}");
    engine.shutdown();
}

fn wait_for_tail(sink: &FakeSinkHandle, engine: &EngineHandle) {
    wait_until("the actor observes the queued tail", || {
        sink.pull(4096);
        sink.0.lock().unwrap().drain_queries > 0
    });
    engine.drain_barrier();
}

#[test]
fn a_track_ends_once_the_sink_has_played_what_it_queued() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let at = Instant::now();
    {
        let mut shared = sink.0.lock().unwrap();
        shared.drain_now = Some(at);
        shared.latency_micros.store(500_000, Ordering::Relaxed);
    }
    let (factory, duration) = wav_factory(0.1);
    load(&engine, 1, factory, duration);
    wait_for_tail(&sink, &engine);
    let mut seen = Vec::new();
    sink.0.lock().unwrap().drain_now = Some(at + Duration::from_millis(499));
    engine.drain_barrier();
    drain_events(&mut events, &mut seen);
    assert!(!seen.contains(&Event::Ended { token: 1 }));

    sink.0.lock().unwrap().drain_now = Some(at + Duration::from_millis(500));
    engine.drain_barrier();
    drain_events(&mut events, &mut seen);
    assert!(seen.contains(&Event::Ended { token: 1 }));
    engine.shutdown();
}

#[test]
fn the_sinks_playback_clock_can_hold_an_end_after_the_last_callback() {
    let (sink, engine) = spawn_engine();
    sink.0.lock().unwrap().output_drained = Some(false);
    let mut events = engine_subscribe(&engine);
    let (factory, duration) = wav_factory(0.1);
    load(&engine, 1, factory, duration);
    wait_for_tail(&sink, &engine);
    let mut seen = Vec::new();
    drain_events(&mut events, &mut seen);
    assert!(!seen.contains(&Event::Ended { token: 1 }));

    sink.0.lock().unwrap().output_drained = Some(true);
    engine.drain_barrier();
    drain_events(&mut events, &mut seen);
    assert!(seen.contains(&Event::Ended { token: 1 }));
    engine.shutdown();
}

#[test]
fn a_paused_tail_waits_for_the_resume_to_end() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let at = Instant::now();
    {
        let mut shared = sink.0.lock().unwrap();
        shared.drain_now = Some(at);
        shared.latency_micros.store(10_000_000, Ordering::Relaxed);
    }
    let (factory, duration) = wav_factory(0.1);
    load(&engine, 1, factory, duration);
    wait_for_tail(&sink, &engine);
    engine.send(Command::Pause);
    wait_until("paused", || engine.status().phase == Phase::Paused);
    let resumed_at = at + Duration::from_secs(20);
    {
        let mut shared = sink.0.lock().unwrap();
        shared.drain_now = Some(resumed_at);
        shared.latency_micros.store(400_000, Ordering::Relaxed);
    }
    engine.drain_barrier();
    let mut seen = Vec::new();
    drain_events(&mut events, &mut seen);
    assert!(!seen.contains(&Event::Ended { token: 1 }));

    engine.send(Command::Resume);
    engine.drain_barrier();
    sink.0.lock().unwrap().drain_now = Some(resumed_at + Duration::from_millis(399));
    engine.drain_barrier();
    drain_events(&mut events, &mut seen);
    assert!(!seen.contains(&Event::Ended { token: 1 }));

    sink.0.lock().unwrap().drain_now = Some(resumed_at + Duration::from_millis(400));
    engine.drain_barrier();
    drain_events(&mut events, &mut seen);
    assert!(seen.contains(&Event::Ended { token: 1 }));
    engine.shutdown();
}

#[test]
fn a_target_paused_from_its_own_controls_pauses_the_player() {
    let (_local, engine) = spawn_engine();
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    let (target, link) = send_to_target(&engine, "cast:tv");

    link.held(true);
    wait_until("paused", || {
        target.pull(4096);
        engine.status().phase == Phase::Paused
    });
    engine.target_link().held(false);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        engine.status().phase,
        Phase::Paused,
        "a link that holds no output is ignored"
    );
    link.held(false);
    wait_until("playing again", || {
        target.pull(4096);
        engine.status().phase == Phase::Playing
    });
    engine.shutdown();
}

#[test]
fn crossfade_completes_when_both_tracks_drain_before_fade_duration() {
    let (sink, engine) = spawn_engine();
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    // Two very short tracks with a much longer crossfade window (5s).
    let (f1, d1) = wav_factory(0.3);
    load(&engine, 1, f1, d1);
    wait_until("track 1 playing", || {
        engine.status().phase == Phase::Playing
    });

    let (f2, d2) = wav_factory(0.2);
    load_with(
        &engine,
        2,
        f2,
        d2,
        Transition::Crossfade(Duration::from_secs(5)),
    );
    wait_until("fading active", || engine.status().fading.is_some());

    wait_until("fade retires and track 2 switches then ends", || {
        sink.pull(4096);
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::TrackSwitched {
            token: 2,
            from_token: 1,
        }) && seen.contains(&Event::Ended { token: 2 })
    });
    assert!(
        engine.status().fading.is_none(),
        "fading must clear once both tracks drain"
    );
    engine.shutdown();
}

#[test]
fn set_volume_nan_is_ignored_and_audio_stays_finite() {
    let (sink, engine) = spawn_engine();
    let (factory, duration) = wav_factory(5.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("non-silent audio", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.send(Command::SetVolume(f32::NAN));
    engine.send(Command::SetVolume(f32::INFINITY));
    std::thread::sleep(Duration::from_millis(50));

    let samples = sink.pull(4096);
    assert!(
        samples.iter().all(|s| s.is_finite()),
        "NaN/Inf volume must not poison output samples"
    );
    assert!(
        samples.iter().any(|s| s.abs() > 0.01),
        "valid volume should stay active after ignoring NaN"
    );
    engine.shutdown();
}

#[test]
fn changing_speed_does_not_revive_ended_track_or_abort_crossfade() {
    let (sink, engine) = spawn_engine();
    let (f1, d1) = wav_factory(0.2);
    load(&engine, 1, f1, d1);
    wait_until("track 1 ended", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });

    engine.send(Command::SetSpeed(1.5));
    wait_until("speed updated while ended", || {
        engine.status().speed_permille == 1_500
    });
    assert_eq!(
        engine.status().phase,
        Phase::Ended,
        "changing speed on an ended track must not revive playback"
    );

    // Now test speed change mid-crossfade.
    let (f2, d2) = wav_factory(10.0);
    load(&engine, 2, f2, d2);
    wait_until("track 2 playing", || {
        engine.status().phase == Phase::Playing
    });
    let (f3, d3) = wav_factory(10.0);
    load_with(
        &engine,
        3,
        f3,
        d3,
        Transition::Crossfade(Duration::from_secs(3)),
    );
    wait_until("fading active", || engine.status().fading.is_some());

    engine.send(Command::SetSpeed(1.25));
    wait_until("speed updated mid-fade", || {
        engine.status().speed_permille == 1_250
    });
    assert!(
        engine.status().fading.is_some(),
        "changing speed mid-crossfade must not silently abort the fade"
    );
    engine.shutdown();
}

#[test]
fn seek_on_unknown_zero_duration_track_is_not_clamped_to_zero() {
    let (sink, engine) = spawn_engine();
    let (factory, _) = wav_factory(10.0);
    load(&engine, 1, factory, Duration::ZERO);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio", || sink.pull(4096).iter().any(|s| *s != 0.0));

    engine.send(Command::Seek {
        position: Duration::from_secs(4),
        token: Some(1),
    });
    wait_until("seek lands at 4s on unknown-duration track", || {
        engine.status().position() >= Duration::from_secs(3)
    });
    engine.shutdown();
}

#[test]
fn output_stream_opens_lazily_on_first_load() {
    let (sink, engine) = spawn_engine();
    engine.send(Command::SetVolume(0.5));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(sink.open_calls(), 0);
    assert!(sink.0.lock().unwrap().opened.is_none());

    let (factory, duration) = wav_factory(1.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    assert_eq!(sink.open_calls(), 1);
    assert!(sink.0.lock().unwrap().opened.is_some());

    engine.shutdown();
}

#[test]
fn source_mode_defers_mismatched_rate_gapless_until_eof_then_reopens() {
    let (sink, engine) = spawn_engine();
    engine.send(Command::SetSampleRateMode(config::SampleRateMode::Source));
    let (event_tx, mut event_rx) = tokio::sync::mpsc::unbounded_channel();
    engine.send(Command::Subscribe(event_tx));

    let (factory_a, duration_a) = wav_factory(0.25);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    assert_eq!(engine.status().token, 1);

    let opens_before = sink.open_calls();
    let frames_b = 48_000 / 2;
    let bytes_b = wav_bytes(frames_b, 48_000, TEST_CONFIG.channels as u16);
    let factory_b: SourceFactory =
        Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes_b))));
    let outcome = load_with(
        &engine,
        2,
        factory_b,
        Duration::from_millis(500),
        Transition::Gapless,
    );
    assert!(outcome.gapless);
    assert_eq!(sink.open_calls(), opens_before);
    assert_eq!(engine.status().token, 1);
    assert_eq!(engine.status().phase, Phase::Playing);

    let mut total_a_samples = 0usize;
    let mut switched = false;
    wait_until("track A drains and switches to 48kHz track B", || {
        if engine.status().token == 1 {
            let chunk = sink.pull(4096);
            total_a_samples += chunk.iter().filter(|s| **s != 0.0).count();
        }
        while let Ok(ev) = event_rx.try_recv() {
            if ev
                == (Event::TrackSwitched {
                    token: 2,
                    from_token: 1,
                })
            {
                switched = true;
            }
        }
        switched && engine.status().token == 2
    });
    assert!(total_a_samples >= (44_100 / 4) * TEST_CONFIG.channels - 256);
    assert_eq!(sink.open_calls(), opens_before + 1);
    assert_eq!(sink.last_open_request(), Some(Some(48_000)));
    assert_eq!(engine.status().phase, Phase::Playing);
    wait_until("track B audio flows", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn source_mode_deferred_gapless_cleared_by_cancel_seek_stop_and_load() {
    let make_48k = || -> SourceFactory {
        let bytes = wav_bytes(48_000 / 2, 48_000, TEST_CONFIG.channels as u16);
        Box::new(move || Ok(crate::decoder::from_stream(std::io::Cursor::new(bytes))))
    };

    let (sink, engine) = spawn_engine();
    engine.send(Command::SetSampleRateMode(config::SampleRateMode::Source));
    let (factory_a, duration_a) = wav_factory(0.2);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    let outcome = load_with(
        &engine,
        2,
        make_48k(),
        Duration::from_millis(500),
        Transition::Gapless,
    );
    assert!(outcome.gapless);
    engine.send(Command::CancelPending);
    wait_until("track A ends without switching to cancelled B", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });
    assert_eq!(engine.status().token, 1);

    let (factory_a2, duration_a2) = wav_factory(0.5);
    load(&engine, 3, factory_a2, duration_a2);
    wait_until("token 3 playing", || {
        engine.status().token == 3 && engine.status().phase == Phase::Playing
    });
    let outcome = load_with(
        &engine,
        4,
        make_48k(),
        Duration::from_millis(500),
        Transition::Gapless,
    );
    assert!(outcome.gapless);
    engine.send(Command::Seek {
        position: Duration::from_millis(100),
        token: Some(3),
    });
    wait_until("token 3 ends after seek cleared deferred B", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });
    assert_eq!(engine.status().token, 3);

    let (factory_a3, duration_a3) = wav_factory(0.5);
    load(&engine, 5, factory_a3, duration_a3);
    wait_until("token 5 playing", || {
        engine.status().token == 5 && engine.status().phase == Phase::Playing
    });
    let outcome = load_with(
        &engine,
        6,
        make_48k(),
        Duration::from_millis(500),
        Transition::Gapless,
    );
    assert!(outcome.gapless);
    let (factory_c, duration_c) = wav_factory(0.2);
    load(&engine, 7, factory_c, duration_c);
    wait_until(
        "token 7 ends after immediate load cleared deferred B",
        || {
            sink.pull(4096);
            engine.status().token == 7 && engine.status().phase == Phase::Ended
        },
    );
    assert_eq!(engine.status().token, 7);

    let (factory_a4, duration_a4) = wav_factory(0.5);
    load(&engine, 8, factory_a4, duration_a4);
    wait_until("token 8 playing", || {
        engine.status().token == 8 && engine.status().phase == Phase::Playing
    });
    let outcome = load_with(
        &engine,
        9,
        make_48k(),
        Duration::from_millis(500),
        Transition::Gapless,
    );
    assert!(outcome.gapless);
    engine.send(Command::Stop {
        pause_device: false,
    });
    wait_until("idle after stop", || engine.status().phase == Phase::Idle);
    assert_eq!(engine.status().token, 8);

    engine.shutdown();
}

#[test]
fn source_mode_closes_stream_on_pause_and_reopens_on_resume() {
    let (sink, engine) = spawn_engine();
    engine.send(Command::SetSampleRateMode(config::SampleRateMode::Source));

    let (factory, duration) = wav_factory(5.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio played", || {
        sink.pull(4410);
        engine.status().position() > Duration::from_millis(200)
    });
    let paused_at = engine.status().position();

    engine.send(Command::Pause);
    wait_until("phase Paused", || engine.status().phase == Phase::Paused);
    assert!(sink.0.lock().unwrap().opened.is_none());
    assert!(engine.status().position() >= paused_at);

    let opens_before = sink.open_calls();
    engine.send(Command::Resume);
    wait_until("phase Playing after resume", || {
        engine.status().phase == Phase::Playing
    });
    assert!(sink.open_calls() > opens_before);
    assert!(sink.0.lock().unwrap().opened.is_some());
    wait_until("audio after resume", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn source_mode_resume_reopen_failure_emits_paused_and_allows_retry() {
    let (sink, engine) = spawn_engine();
    engine.send(Command::SetSampleRateMode(config::SampleRateMode::Source));
    let (event_tx, mut event_rx) = tokio::sync::mpsc::unbounded_channel();
    engine.send(Command::Subscribe(event_tx));

    let (factory, duration) = wav_factory(5.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);

    engine.send(Command::Pause);
    wait_until("phase Paused with closed stream", || {
        engine.status().phase == Phase::Paused && sink.0.lock().unwrap().opened.is_none()
    });
    assert!(engine.status().signal_path().is_none());
    while event_rx.try_recv().is_ok() {}

    sink.0.lock().unwrap().fail_reopen = true;
    engine.send(Command::Resume);

    let mut paused_reemitted = false;
    wait_until("corrective PhaseChanged(Paused) emitted", || {
        while let Ok(ev) = event_rx.try_recv() {
            if ev
                == (Event::PhaseChanged {
                    token: 1,
                    phase: Phase::Paused,
                })
            {
                paused_reemitted = true;
            }
        }
        paused_reemitted
    });
    assert_eq!(engine.status().phase, Phase::Paused);
    assert_eq!(engine.status().token, 1);

    sink.0.lock().unwrap().fail_reopen = false;
    engine.send(Command::Resume);
    wait_until("resume succeeds after device recovers", || {
        engine.status().phase == Phase::Playing
    });
    assert!(engine.status().signal_path().is_some());
    wait_until("audio flows after retry", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });

    engine.shutdown();
}

#[test]
fn paused_seek_with_closed_output_clears_drift_and_rejects_stale_seeked() {
    let (sink, engine, actor_tx) = spawn_engine_with_tx();
    engine.send(Command::SetSampleRateMode(config::SampleRateMode::Source));
    let (event_tx, mut event_rx) = tokio::sync::mpsc::unbounded_channel();
    engine.send(Command::Subscribe(event_tx));

    let (factory, duration) = wav_factory(10.0);
    load(&engine, 1, factory, duration);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    wait_until("audio played", || {
        sink.pull(4410);
        engine.status().position() > Duration::from_millis(100)
    });

    engine.status().drift_micros.publish(0, 2_000_000);
    assert!(engine.status().position() >= Duration::from_secs(2));

    engine.send(Command::Pause);
    wait_until("phase Paused with closed output", || {
        engine.status().phase == Phase::Paused && sink.0.lock().unwrap().opened.is_none()
    });
    while event_rx.try_recv().is_ok() {}

    engine.send(Command::Seek {
        position: Duration::from_secs(3),
        token: Some(1),
    });
    wait_until("seek lands at exact 3s without stale drift", || {
        engine.status().position() == Duration::from_secs(3)
    });

    actor_tx
        .send(super::actor::ActorMsg::Worker(
            super::worker::WorkerMsg::Seeked {
                token: 1,
                epoch: 0,
                position: Duration::from_secs(1),
            },
        ))
        .expect("send stale seeked");
    engine.drain_barrier();
    assert_eq!(engine.status().position(), Duration::from_secs(3));

    let mut saw_stale_seeked = false;
    while let Ok(ev) = event_rx.try_recv() {
        if ev
            == (Event::Seeked {
                token: 1,
                position: Duration::from_secs(1),
            })
        {
            saw_stale_seeked = true;
        }
    }
    assert!(!saw_stale_seeked);

    engine.send(Command::Resume);
    wait_until("resumes playing", || {
        engine.status().phase == Phase::Playing
    });
    let resumed_pos = engine.status().position();
    assert!(
        resumed_pos >= Duration::from_millis(2900) && resumed_pos <= Duration::from_millis(3200),
        "expected resume near 3s, got {resumed_pos:?}"
    );

    engine.shutdown();
}

fn is_closed(sink: &FakeSinkHandle) -> bool {
    sink.0.lock().unwrap().opened.is_none()
}

#[test]
fn pausing_an_exclusive_output_with_a_track_queued_closes_the_device() {
    let (sink, engine) = spawn_engine();
    engine.send(Command::SetExclusiveOutput(true));
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(5.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    let (factory_b, duration_b) = wav_factory(5.0);
    assert!(load_with(&engine, 2, factory_b, duration_b, Transition::Gapless).gapless);

    engine.send(Command::Pause);
    wait_until("device closed", || is_closed(&sink));
    wait_until("queued track let go", || {
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::Unqueued { token: 2 })
    });
    assert_eq!(engine.status().phase, Phase::Paused);
    assert_eq!(engine.status().token, 1);

    engine.send(Command::Resume);
    wait_until("audio after resume", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });
    assert_eq!(engine.status().token, 1);
    engine.shutdown();
}

#[test]
fn pausing_an_exclusive_output_mid_crossfade_closes_the_device() {
    let (sink, engine) = spawn_engine();
    engine.send(Command::SetExclusiveOutput(true));
    let mut events = engine_subscribe(&engine);
    let mut seen = Vec::new();

    let (factory_a, duration_a) = wav_factory(30.0);
    load(&engine, 1, factory_a, duration_a);
    wait_until("phase Playing", || engine.status().phase == Phase::Playing);
    let (factory_b, duration_b) = wav_factory(30.0);
    let fade = Transition::Crossfade(Duration::from_secs(10));
    assert!(load_with(&engine, 2, factory_b, duration_b, fade).crossfaded);

    engine.send(Command::Pause);
    wait_until("device closed", || is_closed(&sink));
    wait_until("switched to the incoming track", || {
        drain_events(&mut events, &mut seen);
        seen.contains(&Event::TrackSwitched {
            token: 2,
            from_token: 1,
        })
    });
    assert_eq!(engine.status().phase, Phase::Paused);

    engine.send(Command::Resume);
    wait_until("audio after resume", || {
        sink.pull(4096).iter().any(|s| *s != 0.0)
    });
    assert_eq!(engine.status().token, 2);
    engine.shutdown();
}

fn holds_card(sink: &FakeSinkHandle) -> bool {
    sink.0.lock().unwrap().card_held
}

/// An exclusive engine whose only track has just run out.
fn exclusive_engine_after_a_track() -> (FakeSinkHandle, EngineHandle) {
    let (sink, engine) = spawn_engine();
    engine.send(Command::SetExclusiveOutput(true));
    let (factory, duration) = wav_factory(0.3);
    load(&engine, 1, factory, duration);
    wait_until("track ended", || {
        sink.pull(4096);
        engine.status().phase == Phase::Ended
    });
    assert!(is_closed(&sink));
    (sink, engine)
}

#[test]
fn a_card_is_kept_for_a_next_track_that_loads_late() {
    let (sink, engine) = exclusive_engine_after_a_track();
    std::thread::sleep(Duration::from_secs(4));
    assert!(holds_card(&sink), "kept while the next track may load");

    let (factory, duration) = wav_factory(30.0);
    load(&engine, 2, factory, duration);
    std::thread::sleep(Duration::from_secs(2));
    assert!(holds_card(&sink), "the earlier hold running out is ignored");
    assert!(!is_closed(&sink));
    engine.shutdown();
}

#[test]
fn a_card_is_given_back_when_no_track_follows() {
    let (sink, engine) = exclusive_engine_after_a_track();
    std::thread::sleep(Duration::from_secs(4));
    assert!(holds_card(&sink));
    wait_until("card given back", || !holds_card(&sink));
    engine.shutdown();
}

#[test]
fn skipping_keeps_the_card_for_the_next_track() {
    let (sink, engine) = spawn_engine();
    engine.send(Command::SetExclusiveOutput(true));
    let (factory, duration) = wav_factory(30.0);
    load(&engine, 1, factory, duration);

    engine.send(Command::Stop {
        pause_device: false,
    });
    engine.drain_barrier();
    assert!(is_closed(&sink));
    assert!(holds_card(&sink));
    wait_until_within(Duration::from_secs(7), "card given back", || {
        !holds_card(&sink)
    });
    engine.shutdown();
}

#[test]
fn pause_and_stop_give_a_kept_card_back_at_once() {
    for command in [Command::Pause, Command::Stop { pause_device: true }] {
        let (sink, engine) = exclusive_engine_after_a_track();
        assert!(holds_card(&sink));
        engine.send(command);
        engine.drain_barrier();
        assert!(!holds_card(&sink));
        engine.shutdown();
    }
}
