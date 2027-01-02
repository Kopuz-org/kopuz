use std::time::Duration;

use cpal::Sample as _;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::output::OutputMode;
use crate::player::PlayerInitError;

/// Channel count, sample rate, format, buffer size and hardware mode of an opened output stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SinkConfig {
    pub channels: usize,
    pub sample_rate: u32,
    pub bit_depth: Option<u32>,
    pub sample_format: &'static str,
    pub buffer_frames: u32,
    pub mode: OutputMode,
}

impl SinkConfig {
    pub const fn basic(channels: usize, sample_rate: u32) -> Self {
        Self {
            channels,
            sample_rate,
            bit_depth: Some(32),
            sample_format: "F32",
            buffer_frames: 0,
            mode: OutputMode::Shared,
        }
    }
}

/// What the callback handed over, excluding any padding after the audio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CallbackOutput {
    pub samples: usize,
    /// The callback replaced its ring without a transition. Drop previously queued audio
    /// before enqueueing these samples.
    pub flush: bool,
    /// The queued track's token when this block reaches the outgoing PCM boundary.
    pub gapless_boundary: Option<u64>,
    /// Token of the admitted buffered track supplying this block's PCM.
    pub gapless_pcm: Option<u64>,
    /// Discard this tentative handoff's PCM while preserving the previous track's tail.
    pub cancelled_gapless: Option<u64>,
    /// The current track reached EOF and its remaining PCM and any fading tail were read.
    pub eof: bool,
}

/// An empty buffer applies pending commands without consuming audio.
pub type DataCallback = Box<dyn FnMut(&mut [f32]) -> CallbackOutput + Send + 'static>;

/// Builds the data callback once the final stream config is known — the device
/// may not honor the desired rate, and the callback's state (scratch buffers,
/// EQ) is sized from what was actually opened.
pub type DataCallbackFactory = Box<dyn FnOnce(SinkConfig) -> DataCallback + Send>;

/// What the output clock could report after a request to stop advancing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FreezeResult {
    Unsupported,
    Confirmed(Duration),
    /// The pump exited before acknowledging. This is its last measured latency.
    Stopped(Duration),
}

impl FreezeResult {
    pub(crate) fn latency(self) -> Option<Duration> {
        match self {
            Self::Unsupported => None,
            Self::Confirmed(latency) | Self::Stopped(latency) => Some(latency),
        }
    }
}

/// Minimal seam over the audio backend so the actor's state machine can run
/// headless in tests. The real implementation is [`CpalSink`].
pub trait AudioSink: Send {
    /// Config `open` would produce for this source rate, without rebuilding.
    fn probe_config(&mut self, desired_sample_rate: Option<u32>) -> Result<SinkConfig, String>;
    /// (Re)open the output stream, replacing any existing one. The previous
    /// stream and its data callback are dropped.
    fn open(
        &mut self,
        desired_sample_rate: Option<u32>,
        make_cb: DataCallbackFactory,
    ) -> Result<SinkConfig, String>;
    /// Config of the currently open stream, if any.
    fn config(&self) -> Option<SinkConfig>;
    /// Microseconds the callback's samples sit ahead of the speakers. Zero from
    /// a backend that reports no playback timestamp.
    fn output_latency_micros(&self) -> std::sync::Arc<std::sync::atomic::AtomicU64> {
        std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0))
    }
    /// Whether a queue with its own playback clock has played its last submitted
    /// audio. Other sinks use the actor's latency-based estimate.
    fn output_drained(&self) -> Option<bool> {
        None
    }
    /// A sink feeding ahead must keep a queued track out of its renderer
    /// until the actor has resolved cancellation of the gapless handoff.
    fn confirms_gapless_advance(&self) -> bool {
        false
    }
    /// A confirmed gapless boundary this sink's playback clock has reached.
    fn audible_gapless_token(&self) -> Option<u64> {
        None
    }
    /// Remaining time until the end of the outgoing track during a buffered
    /// handoff. The ordinary latency can also include the incoming track.
    fn gapless_tail_latency_micros(&self) -> Option<std::sync::Arc<std::sync::atomic::AtomicU64>> {
        None
    }
    /// For an independently advancing playback clock, synchronously stop its
    /// progress and publish its latest audible token and tail before returning
    /// the remaining buffered PCM duration. Simpler sinks let the actor stop
    /// consumption from the callback.
    fn freeze_for_move(&mut self) -> FreezeResult {
        FreezeResult::Unsupported
    }

    #[cfg(test)]
    fn drain_now(&self) -> std::time::Instant {
        std::time::Instant::now()
    }
    fn play(&mut self) -> Result<(), String>;
    fn pause(&mut self);
    fn close(&mut self);
    /// Close at the end of a track, when another may follow at once: a reserved card stays reserved.
    fn close_between_tracks(&mut self) {
        self.close();
    }
    /// Drop audio queued ahead of the speakers, so what the callback hands over next is heard at once.
    fn flush(&mut self) {}
    /// The device the next `open` lands on, as a cpal device id; `None` is the system default.
    fn set_device(&mut self, _device: Option<String>) {}
    /// The configured preferred device id, for rollback initialization.
    fn preferred_device(&self) -> Option<String> {
        None
    }
    /// Whether the next `open` should hold its device alone.
    fn set_exclusive(&mut self, _exclusive: bool) {}
    /// Whether exclusive mode was requested in configuration, for rollback initialization.
    fn exclusive_requested(&self) -> bool {
        self.exclusive()
    }
    /// Preferred output buffer size in frames (`0` = backend default).
    fn set_buffer_frames(&mut self, _frames: u32) {}
    /// Bit depth hint of the next track so exclusive hardware sinks can pick a
    /// matching lossless integer format.
    fn set_source_bit_depth(&mut self, _bits: Option<u32>) {}
    /// The next `open` holds a hardware device alone, so it must run at the source's rate.
    fn exclusive(&self) -> bool {
        false
    }
    /// The device the last open resolved to; `None` from a backend with no device.
    fn route(&self) -> Option<crate::output::OutputRoute> {
        None
    }
    /// Describe anew the device a stream the backend rerouted on its own now plays on,
    /// or while closed the one the next `open` lands on.
    fn refresh_route(&mut self) {}
}

/// Discards audio: opens successfully, never pulls samples. Lets the full
/// actor/decoder state machine run in headless integration tests and tools
/// without an output device.
#[derive(Default)]
pub struct NullSink {
    config: Option<SinkConfig>,
}

impl NullSink {
    pub fn new() -> Self {
        Self::default()
    }
}

impl AudioSink for NullSink {
    fn probe_config(&mut self, desired_sample_rate: Option<u32>) -> Result<SinkConfig, String> {
        Ok(SinkConfig::basic(2, desired_sample_rate.unwrap_or(44_100)))
    }

    fn open(
        &mut self,
        desired_sample_rate: Option<u32>,
        make_cb: DataCallbackFactory,
    ) -> Result<SinkConfig, String> {
        let config = SinkConfig::basic(2, desired_sample_rate.unwrap_or(44_100));
        drop(make_cb(config));
        self.config = Some(config);
        Ok(config)
    }

    fn config(&self) -> Option<SinkConfig> {
        self.config
    }

    fn play(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn pause(&mut self) {}

    fn close(&mut self) {
        self.config = None;
    }
}

/// Out-of-band notifications from the audio backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SinkEvent {
    /// The device is gone (unplugged, format lost) — recovery lands on
    /// whatever device is the default now.
    DeviceLost,
    /// The stream stalled on a still-present device (an xrun the backend
    /// couldn't recover in place). Rebuilding lands on the same device.
    StreamStalled,
    /// The OS default output device changed while our stream kept playing on
    /// the old one.
    DefaultDeviceChanged,
    /// The backend moved our default-following stream to the new default itself.
    Rerouted,
}

/// How often the watcher compares the OS default output device. Enumeration is
/// cheap on every backend, and a couple of seconds of migration latency is
/// imperceptible next to the device switch itself.
const DEVICE_WATCH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(2);

/// Interleaved samples the conversion scratch holds before the first callback, so it rarely grows on the audio thread.
const SCRATCH_SAMPLES: usize = 16_384;

/// What a device says it can play, read once per open so a probe never reopens a device the stream holds.
#[derive(Clone)]
struct DeviceCaps {
    default: cpal::SupportedStreamConfig,
    ranges: Vec<cpal::SupportedStreamConfigRange>,
}

impl DeviceCaps {
    fn query(device: &cpal::Device) -> Result<Self, cpal::Error> {
        let default = device.default_output_config()?;
        let ranges = match device.supported_output_configs() {
            Ok(ranges) => ranges.collect(),
            Err(e) => {
                tracing::warn!(
                    error = %e,
                    "failed to query supported output configs; using default output config"
                );
                Vec::new()
            }
        };
        Ok(Self { default, ranges })
    }
}

#[cfg(target_os = "windows")]
type WasapiNegotiated = (u32, Option<u32>, &'static str);

pub struct CpalSink {
    device: cpal::Device,
    /// The setting's device id; `None` follows the system default.
    preferred: Option<String>,
    /// Hold the preferred device's raw hardware path alone instead of sharing it.
    exclusive: bool,
    /// User-configured output buffer size in frames (`0` = automatic).
    buffer_frames: u32,
    /// Bit depth hint of the track being opened, used to prefer lossless integer PCM.
    source_bit_depth: Option<u32>,
    caps: Option<DeviceCaps>,
    stream: Option<cpal::Stream>,
    #[cfg(target_os = "windows")]
    wasapi_exclusive: Option<super::wasapi_exclusive::WasapiExclusiveStream>,
    #[cfg(target_os = "windows")]
    wasapi_negotiation_cache:
        std::collections::HashMap<(Option<u32>, Option<u32>), WasapiNegotiated>,
    #[cfg(target_os = "windows")]
    wasapi_cache_endpoint: Option<String>,
    #[cfg(target_os = "linux")]
    alsa_exclusive_fallback: bool,
    /// Keeps the sound server off the card; outlives the stream between tracks.
    #[cfg(target_os = "linux")]
    reservation: Option<super::reserve::CardReservation>,
    #[cfg(target_os = "macos")]
    coreaudio_hog: Option<super::coreaudio_exclusive::CoreAudioExclusiveHold>,
    /// Whether the stream was last started, so a second start does not reach AAudio, which refuses it.
    running: bool,
    config: Option<SinkConfig>,
    on_event: std::sync::Arc<dyn Fn(SinkEvent) + Send + Sync + 'static>,
    watcher_stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Off while the chosen device is open, so a default change leaves it alone.
    follow_default: std::sync::Arc<std::sync::atomic::AtomicBool>,
    latency_micros: std::sync::Arc<std::sync::atomic::AtomicU64>,
    route: crate::output::OutputRoute,
    /// How the open stream's device was picked, decided when it opened.
    pick: crate::output::Pick,
    /// Monotonic stream generation; `err_fn` ignores callbacks from superseded/closed streams.
    stream_gen: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl CpalSink {
    pub fn try_new(
        preferred: Option<String>,
        exclusive: bool,
        on_event: impl Fn(SinkEvent) + Send + Sync + 'static,
    ) -> Result<Self, PlayerInitError> {
        let (device, pick) = crate::output::pick_device(preferred.as_deref(), exclusive)
            .ok_or(PlayerInitError::NoOutputDevice)?;

        let on_event = std::sync::Arc::new(on_event);
        let watcher_stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let follow_default =
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(pick.follows_default()));
        spawn_default_device_watcher(
            on_event.clone(),
            watcher_stop.clone(),
            follow_default.clone(),
        );

        Ok(Self {
            route: crate::output::OutputRoute::of(&device, pick),
            pick,
            device,
            preferred,
            exclusive,
            buffer_frames: 0,
            source_bit_depth: None,
            caps: None,
            stream: None,
            #[cfg(target_os = "windows")]
            wasapi_exclusive: None,
            #[cfg(target_os = "windows")]
            wasapi_negotiation_cache: std::collections::HashMap::new(),
            #[cfg(target_os = "windows")]
            wasapi_cache_endpoint: None,
            #[cfg(target_os = "linux")]
            alsa_exclusive_fallback: false,
            #[cfg(target_os = "linux")]
            reservation: None,
            #[cfg(target_os = "macos")]
            coreaudio_hog: None,
            running: false,
            config: None,
            on_event,
            watcher_stop,
            follow_default,
            latency_micros: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            stream_gen: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
        })
    }

    fn preferred_stream_config(
        supported_config: &cpal::SupportedStreamConfig,
        requested_buffer_frames: u32,
    ) -> (cpal::StreamConfig, u32) {
        let mut stream_config = supported_config.config();
        let chosen_frames = match supported_config.buffer_size() {
            cpal::SupportedBufferSize::Range { min, max } => {
                let default_target = if stream_config.sample_rate > 96_000 {
                    8192u32
                } else if stream_config.sample_rate > 48_000 {
                    4096u32
                } else {
                    2048u32
                };
                let desired = if requested_buffer_frames > 0 {
                    requested_buffer_frames
                } else {
                    default_target
                };
                let target = desired.clamp(*min, *max);
                stream_config.buffer_size = cpal::BufferSize::Fixed(target);
                target
            }
            cpal::SupportedBufferSize::Unknown => {
                stream_config.buffer_size = cpal::BufferSize::Default;
                0
            }
        };
        (stream_config, chosen_frames)
    }

    fn caps(&mut self) -> Result<DeviceCaps, String> {
        if let Some(caps) = &self.caps {
            return Ok(caps.clone());
        }
        let caps = DeviceCaps::query(&self.device)
            .map_err(|e| PlayerInitError::OutputStream(e).to_string())?;
        self.caps = Some(caps.clone());
        Ok(caps)
    }

    fn reacquire_device(
        &mut self,
        device: cpal::Device,
        pick: crate::output::Pick,
    ) -> Result<(DeviceCaps, crate::output::Pick), String> {
        let caps = match DeviceCaps::query(&device) {
            Ok(caps) => caps,
            Err(e) if e.kind() == cpal::ErrorKind::DeviceBusy && self.stream.is_some() => {
                self.stream_gen
                    .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                self.stream = None;
                self.running = false;
                self.config = None;
                DeviceCaps::query(&device)
                    .map_err(|e| PlayerInitError::OutputStream(e).to_string())?
            }
            Err(e) => return Err(PlayerInitError::OutputStream(e).to_string()),
        };
        self.device = device;
        self.follow_default
            .store(pick.follows_default(), std::sync::atomic::Ordering::Relaxed);
        self.caps = Some(caps.clone());
        Ok((caps, pick))
    }

    /// Whether the next `open` would hold its device alone. One that had to
    /// share keeps its stream until the hardware device is there again.
    fn opens_exclusive(&self) -> bool {
        #[cfg(target_os = "linux")]
        if self.alsa_exclusive_fallback {
            return false;
        }
        self.exclusive()
            && (self.config.is_none_or(|open| open.mode.is_exclusive())
                || crate::output::pick_device(self.preferred.as_deref(), true)
                    .is_some_and(|(_, pick)| pick == crate::output::Pick::Exclusive))
    }

    /// Reserve the card an exclusive open needs, keeping one already held, and
    /// give back any other. A refusal is left to the open and its fallback.
    #[cfg(target_os = "linux")]
    fn reserve_card(&mut self) {
        let card = self
            .preferred
            .as_deref()
            .filter(|_| self.exclusive)
            .and_then(crate::output::alsa_card_number);
        if card.is_some() && self.reservation.as_ref().map(|held| held.card) == card {
            return;
        }
        self.reservation = None;
        let Some(card) = card else {
            return;
        };
        match super::reserve::CardReservation::acquire(card) {
            Ok(reservation) => self.reservation = Some(reservation),
            Err(error) => tracing::warn!(card, %error, "could not reserve the sound card"),
        }
    }

    fn open_cpal_with_device(
        &mut self,
        device: cpal::Device,
        pick: crate::output::Pick,
        desired_sample_rate: Option<u32>,
        make_cb: DataCallbackFactory,
    ) -> Result<SinkConfig, (String, DataCallbackFactory)> {
        let gen_id = self
            .stream_gen
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel)
            + 1;
        let stream_gen = self.stream_gen.clone();

        #[cfg(target_os = "macos")]
        let (mut caps, pick) = match self.reacquire_device(device, pick) {
            Ok(res) => res,
            Err(error) => return Err((error, make_cb)),
        };
        #[cfg(not(target_os = "macos"))]
        let (caps, pick) = match self.reacquire_device(device, pick) {
            Ok(res) => res,
            Err(error) => return Err((error, make_cb)),
        };

        #[cfg(target_os = "macos")]
        let mut hog = None;
        #[cfg(target_os = "macos")]
        if self.exclusive
            && crate::output::device_supports_exclusive(&self.device)
            && let Ok(id) = self.device.id()
        {
            match super::coreaudio_exclusive::CoreAudioExclusiveHold::acquire(
                id.id(),
                desired_sample_rate,
            ) {
                Ok(hold) => {
                    hog = Some(hold);
                    if let Ok(refreshed) = DeviceCaps::query(&self.device) {
                        self.caps = Some(refreshed.clone());
                        caps = refreshed;
                    }
                }
                Err(error) => {
                    tracing::warn!(
                        %error,
                        "CoreAudio hog mode unavailable; sharing the chosen output"
                    );
                }
            }
        }

        #[cfg(target_os = "macos")]
        let hogged = hog.is_some();
        #[cfg(not(target_os = "macos"))]
        let hogged = false;
        let mode = if pick == crate::output::Pick::Exclusive {
            OutputMode::AlsaHardware
        } else if hogged {
            OutputMode::CoreAudioHog
        } else {
            OutputMode::Shared
        };
        let supported = match choose_config(
            &caps,
            desired_sample_rate,
            mode.is_exclusive(),
            self.source_bit_depth,
        ) {
            Ok(supported) => supported,
            Err(error) => return Err((error, make_cb)),
        };
        let sample_format = supported.sample_format();
        let (stream_config, buffer_frames) =
            Self::preferred_stream_config(&supported, self.buffer_frames);
        let (bit_depth, format_label) = sample_format_meta(sample_format);
        let config = SinkConfig {
            channels: stream_config.channels as usize,
            sample_rate: stream_config.sample_rate,
            bit_depth,
            sample_format: format_label,
            buffer_frames,
            mode,
        };

        let callback_slot: std::sync::Arc<std::sync::Mutex<Option<DataCallback>>> =
            std::sync::Arc::new(std::sync::Mutex::new(None));
        let callback_slot_rt = callback_slot.clone();
        let mut data_cb: Option<DataCallback> = None;
        let scratch_len =
            SCRATCH_SAMPLES.max((buffer_frames as usize).saturating_mul(config.channels));
        let mut scratch = vec![0.0f32; scratch_len];
        let on_event = self.on_event.clone();
        let latency_micros = self.latency_micros.clone();
        let fatal_reported = std::sync::atomic::AtomicBool::new(false);

        self.latency_micros
            .store(0, std::sync::atomic::Ordering::Relaxed);
        let stream = match self.device.build_output_stream_raw(
            stream_config,
            sample_format,
            move |data: &mut cpal::Data, info: &cpal::OutputCallbackInfo| {
                let stamps = info.timestamp();
                if let Some(ahead) = stamps.playback.checked_duration_since(stamps.callback) {
                    let sample = ahead.as_micros() as u64;
                    let prior = latency_micros.load(std::sync::atomic::Ordering::Relaxed);
                    let next = if prior == 0 {
                        sample
                    } else {
                        (prior * 7 + sample) / 8
                    };
                    latency_micros.store(next, std::sync::atomic::Ordering::Relaxed);
                }
                if data_cb.is_none()
                    && let Ok(mut guard) = callback_slot_rt.try_lock()
                {
                    data_cb = guard.take();
                }
                if let Some(out) = data.as_slice_mut::<f32>() {
                    if let Some(cb) = data_cb.as_mut() {
                        cb(out);
                    } else {
                        out.fill(0.0);
                    }
                    return;
                }
                let len = data.len();
                if scratch.len() < len {
                    scratch.resize(len, 0.0);
                }
                let samples = &mut scratch[..len];
                if let Some(cb) = data_cb.as_mut() {
                    cb(samples);
                } else {
                    samples.fill(0.0);
                }
                write_converted(data, samples);
            },
            move |err: cpal::Error| {
                if stream_gen.load(std::sync::atomic::Ordering::Acquire) != gen_id {
                    return;
                }
                let Some(event) = stream_error_event(err.kind(), &fatal_reported) else {
                    return;
                };
                if matches!(event, SinkEvent::DeviceLost | SinkEvent::StreamStalled) {
                    tracing::error!(error = %err, "cpal stream error");
                }
                on_event(event);
            },
            None,
        ) {
            Ok(stream) => stream,
            Err(e) => return Err((PlayerInitError::OutputStream(e).to_string(), make_cb)),
        };
        if let Err(e) = stream.play() {
            self.stream_gen
                .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            drop(stream);
            return Err((PlayerInitError::OutputStream(e).to_string(), make_cb));
        }

        let cb = make_cb(config);
        if let Ok(mut guard) = callback_slot.lock() {
            *guard = Some(cb);
        }

        self.stream = Some(stream);
        #[cfg(target_os = "macos")]
        {
            self.coreaudio_hog = hog;
        }
        self.running = true;
        self.config = Some(config);
        self.route = crate::output::OutputRoute::of(&self.device, pick);
        self.pick = pick;
        Ok(config)
    }
}

/// Whether the data callback can write this format from the engine's f32.
fn convertible(format: cpal::SampleFormat) -> bool {
    use cpal::SampleFormat as F;
    matches!(
        format,
        F::I8
            | F::I16
            | F::I24
            | F::I32
            | F::I64
            | F::U8
            | F::U16
            | F::U24
            | F::U32
            | F::U64
            | F::F32
            | F::F64
    )
}

/// cpal's WASAPI backend opens streams in shared mode and validates with
/// `IsFormatSupported(AUDCLNT_SHAREMODE_SHARED)`, which rejects any rate or
/// format other than the device's mix format even though `supported_output_configs`
/// lists wider ranges. Keeping `default` lets the worker resample instead of failing.
const SHARED_MODE_ONLY: bool = cfg!(target_os = "windows");

fn sample_format_meta(format: cpal::SampleFormat) -> (Option<u32>, &'static str) {
    use cpal::SampleFormat as F;
    match format {
        F::I8 => (Some(8), "S8"),
        F::I16 => (Some(16), "S16"),
        F::I24 => (Some(24), "S24"),
        F::I32 => (Some(32), "S32"),
        F::I64 => (Some(64), "S64"),
        F::U8 => (Some(8), "U8"),
        F::U16 => (Some(16), "U16"),
        F::U24 => (Some(24), "U24"),
        F::U32 => (Some(32), "U32"),
        F::U64 => (Some(64), "U64"),
        F::F32 => (Some(32), "F32"),
        F::F64 => (Some(64), "F64"),
        _ => (None, "PCM"),
    }
}

/// The config to open: the default's channels, native integer PCM in exclusive
/// mode (matching or exceeding `source_bit_depth`) or f32 in shared mode, at
/// the rate nearest `desired_sample_rate`.
fn choose_config(
    caps: &DeviceCaps,
    desired_sample_rate: Option<u32>,
    exclusive: bool,
    source_bit_depth: Option<u32>,
) -> Result<cpal::SupportedStreamConfig, String> {
    choose_config_for(
        caps,
        desired_sample_rate,
        SHARED_MODE_ONLY,
        exclusive,
        source_bit_depth,
    )
}

fn choose_config_for(
    caps: &DeviceCaps,
    desired_sample_rate: Option<u32>,
    shared_mode_only: bool,
    exclusive: bool,
    source_bit_depth: Option<u32>,
) -> Result<cpal::SupportedStreamConfig, String> {
    let default = caps.default;
    if shared_mode_only {
        if !convertible(default.sample_format()) {
            return Err(format!(
                "output device only takes {} samples",
                default.sample_format()
            ));
        }
        return Ok(default);
    }
    let channels = default.channels();
    let format = pick_preferred_format(caps, channels, exclusive, source_bit_depth);
    if !convertible(format) {
        return Err(format!("output device only takes {format} samples"));
    }
    if desired_sample_rate.is_none() && format == default.sample_format() {
        return Ok(default);
    }
    let target = desired_sample_rate.unwrap_or(default.sample_rate());
    let format_order = preferred_format_order(exclusive, source_bit_depth, default.sample_format());

    let mut best_config = None;
    let mut best_key: Option<(u32, usize)> = None;
    for range in &caps.ranges {
        if range.channels() != channels || !convertible(range.sample_format()) {
            continue;
        }
        let rank = format_order
            .iter()
            .position(|&fmt| fmt == range.sample_format())
            .unwrap_or(format_order.len());
        let sample_rate = target.clamp(range.min_sample_rate(), range.max_sample_rate());
        let Some(config) = range.try_with_sample_rate(sample_rate) else {
            continue;
        };
        let key = (sample_rate.abs_diff(target), rank);
        if best_key.is_none_or(|best| key < best) {
            best_key = Some(key);
            best_config = Some(config);
        }
    }
    Ok(best_config.unwrap_or(default))
}

fn preferred_format_order(
    exclusive: bool,
    source_bit_depth: Option<u32>,
    default_format: cpal::SampleFormat,
) -> Vec<cpal::SampleFormat> {
    use cpal::SampleFormat as F;
    let mut order = if exclusive {
        match source_bit_depth {
            Some(bits) if bits <= 16 => vec![F::I16, F::I24, F::I32, F::F32],
            Some(bits) if bits <= 24 => vec![F::I24, F::I32, F::F32, F::I16],
            _ => vec![F::I32, F::I24, F::F32, F::I16],
        }
    } else {
        vec![F::F32]
    };
    if !order.contains(&default_format) {
        order.push(default_format);
    }
    order
}

fn pick_preferred_format(
    caps: &DeviceCaps,
    channels: u16,
    exclusive: bool,
    source_bit_depth: Option<u32>,
) -> cpal::SampleFormat {
    let default = caps.default.sample_format();
    preferred_format_order(exclusive, source_bit_depth, default)
        .into_iter()
        .find(|&format| {
            caps.ranges
                .iter()
                .any(|range| range.channels() == channels && range.sample_format() == format)
        })
        .unwrap_or(default)
}

/// `sample` held within full scale, with NaN and infinity as silence.
#[inline]
fn full_scale(sample: f32) -> f64 {
    if sample.is_finite() {
        f64::from(sample.clamp(-1.0, 1.0))
    } else {
        0.0
    }
}

/// Bit-exact symmetric `f32 -> i16` conversion matching Symphonia's `x as f32 / 32768.0`.
#[inline]
pub(crate) fn f32_to_i16_exact(sample: f32) -> i16 {
    (full_scale(sample) * 32_768.0)
        .round()
        .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16
}

/// Bit-exact symmetric `f32 -> i24` conversion matching Symphonia's `x as f32 / 8388608.0`.
#[inline]
pub(crate) fn f32_to_i24_exact(sample: f32) -> i32 {
    (full_scale(sample) * 8_388_608.0)
        .round()
        .clamp(-8_388_608.0, 8_388_607.0) as i32
}

/// Bit-exact symmetric `f32 -> i32` conversion matching Symphonia's `x as f32 / 2147483648.0`.
#[inline]
pub(crate) fn f32_to_i32_exact(sample: f32) -> i32 {
    (full_scale(sample) * 2_147_483_648.0)
        .round()
        .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

/// Write the engine's f32 samples into a device buffer of another format.
fn write_converted(data: &mut cpal::Data, samples: &[f32]) {
    fn fill_clamped<T: cpal::SizedSample + cpal::FromSample<f32>>(
        data: &mut cpal::Data,
        samples: &[f32],
    ) {
        if let Some(out) = data.as_slice_mut::<T>() {
            for (out, &sample) in out.iter_mut().zip(samples) {
                let s = if sample.is_finite() {
                    sample.clamp(-1.0, 0.999_999_94)
                } else {
                    0.0
                };
                *out = T::from_sample(s);
            }
        }
    }
    use cpal::SampleFormat as F;
    match data.sample_format() {
        F::I8 => fill_clamped::<i8>(data, samples),
        F::I16 => {
            if let Some(out) = data.as_slice_mut::<i16>() {
                for (out, &sample) in out.iter_mut().zip(samples) {
                    *out = f32_to_i16_exact(sample);
                }
            }
        }
        F::I24 => {
            if let Some(out) = data.as_slice_mut::<cpal::I24>() {
                for (out, &sample) in out.iter_mut().zip(samples) {
                    let v = f32_to_i24_exact(sample);
                    *out = cpal::I24::new(v).unwrap_or(cpal::I24::EQUILIBRIUM);
                }
            }
        }
        F::I32 => {
            if let Some(out) = data.as_slice_mut::<i32>() {
                for (out, &sample) in out.iter_mut().zip(samples) {
                    *out = f32_to_i32_exact(sample);
                }
            }
        }
        F::I64 => fill_clamped::<i64>(data, samples),
        F::U8 => fill_clamped::<u8>(data, samples),
        F::U16 => fill_clamped::<u16>(data, samples),
        F::U24 => {
            if let Some(out) = data.as_slice_mut::<cpal::U24>() {
                for (out, &sample) in out.iter_mut().zip(samples) {
                    let v = ((full_scale(sample) + 1.0) * 8_388_608.0)
                        .round()
                        .clamp(0.0, 16_777_215.0) as i32;
                    *out = cpal::U24::new(v).unwrap_or(cpal::U24::EQUILIBRIUM);
                }
            }
        }
        F::U32 => fill_clamped::<u32>(data, samples),
        F::U64 => fill_clamped::<u64>(data, samples),
        F::F32 => {
            if let Some(out) = data.as_slice_mut::<f32>() {
                for (out, &sample) in out.iter_mut().zip(samples) {
                    *out = sample;
                }
            }
        }
        F::F64 => {
            if let Some(out) = data.as_slice_mut::<f64>() {
                for (out, &sample) in out.iter_mut().zip(samples) {
                    *out = f64::from(sample);
                }
            }
        }
        _ => {}
    }
}

impl AudioSink for CpalSink {
    fn output_latency_micros(&self) -> std::sync::Arc<std::sync::atomic::AtomicU64> {
        self.latency_micros.clone()
    }

    fn route(&self) -> Option<crate::output::OutputRoute> {
        Some(self.route.clone())
    }

    fn refresh_route(&mut self) {
        #[cfg(target_os = "linux")]
        {
            self.alsa_exclusive_fallback = false;
        }
        if self.config.is_some() {
            if let Some((device, pick)) =
                crate::output::rerouted(self.pick, || cpal::default_host().default_output_device())
            {
                self.route = crate::output::OutputRoute::of(&device, pick);
            }
        } else if let Some((device, pick)) =
            crate::output::pick_device(self.preferred.as_deref(), self.exclusive)
        {
            self.route = crate::output::OutputRoute::of(&device, pick);
            self.pick = pick;
            self.device = device;
            self.caps = None;
            #[cfg(target_os = "windows")]
            {
                self.wasapi_negotiation_cache.clear();
                self.wasapi_cache_endpoint = None;
            }
            self.follow_default
                .store(pick.follows_default(), std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn probe_config(&mut self, desired_sample_rate: Option<u32>) -> Result<SinkConfig, String> {
        #[cfg(target_os = "windows")]
        let cached = {
            let endpoint = self.device.id().ok().map(|id| id.id().to_string());
            (endpoint == self.wasapi_cache_endpoint)
                .then(|| {
                    self.wasapi_negotiation_cache
                        .get(&(desired_sample_rate, self.source_bit_depth))
                        .copied()
                })
                .flatten()
        };

        #[cfg(target_os = "windows")]
        if self.exclusive
            && crate::output::device_supports_exclusive(&self.device)
            && self.wasapi_exclusive.is_some()
            && let Some(config) = self.config
        {
            let matches = match cached {
                Some((rate, depth, format)) => {
                    rate == config.sample_rate
                        && depth == config.bit_depth
                        && format == config.sample_format
                }
                None => {
                    let rate_matches =
                        desired_sample_rate.is_none_or(|rate| rate == config.sample_rate);
                    let depth_matches = self
                        .source_bit_depth
                        .is_none_or(|depth| config.bit_depth.is_some_and(|open| open >= depth));
                    rate_matches && depth_matches
                }
            };
            if matches {
                return Ok(config);
            }
        }
        let caps = self.caps()?;
        let exclusive = self.opens_exclusive();
        let supported =
            choose_config(&caps, desired_sample_rate, exclusive, self.source_bit_depth)?;
        let sample_format = supported.sample_format();
        let (stream_config, buffer_frames) =
            Self::preferred_stream_config(&supported, self.buffer_frames);
        let (bit_depth, format_label) = sample_format_meta(sample_format);
        let mode = if !exclusive {
            OutputMode::Shared
        } else if cfg!(target_os = "windows") {
            OutputMode::WasapiExclusive
        } else if cfg!(target_os = "macos") {
            OutputMode::CoreAudioHog
        } else {
            OutputMode::AlsaHardware
        };
        #[cfg(target_os = "windows")]
        let (sample_rate, bit_depth, format_label) = if exclusive {
            match cached {
                Some((rate, depth, format)) => (rate, depth, format),
                None => (
                    desired_sample_rate.unwrap_or(stream_config.sample_rate),
                    bit_depth,
                    format_label,
                ),
            }
        } else {
            (stream_config.sample_rate, bit_depth, format_label)
        };
        #[cfg(not(target_os = "windows"))]
        let sample_rate = stream_config.sample_rate;

        Ok(SinkConfig {
            channels: stream_config.channels as usize,
            sample_rate,
            bit_depth,
            sample_format: format_label,
            buffer_frames,
            mode,
        })
    }

    fn open(
        &mut self,
        desired_sample_rate: Option<u32>,
        make_cb: DataCallbackFactory,
    ) -> Result<SinkConfig, String> {
        self.stream_gen
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);

        #[cfg(target_os = "windows")]
        let mut make_cb = make_cb;

        #[cfg(target_os = "windows")]
        let mut resolved_device: Option<(cpal::Device, crate::output::Pick)> = None;

        #[cfg(target_os = "windows")]
        {
            if self.wasapi_exclusive.take().is_some() {
                self.stream = None;
                self.config = None;
                self.running = false;
            }
            if self.exclusive {
                let (device, pick) = crate::output::pick_device(self.preferred.as_deref(), false)
                    .ok_or_else(|| PlayerInitError::NoOutputDevice.to_string())?;
                if crate::output::device_supports_exclusive(&device) {
                    self.stream = None;
                    self.config = None;
                    self.running = false;
                    let endpoint = device.id().ok().map(|id| id.id().to_string());
                    self.latency_micros
                        .store(0, std::sync::atomic::Ordering::Relaxed);
                    match super::wasapi_exclusive::WasapiExclusiveStream::open(
                        endpoint.clone(),
                        desired_sample_rate,
                        self.source_bit_depth,
                        self.buffer_frames,
                        make_cb,
                        self.on_event.clone(),
                        self.latency_micros.clone(),
                    ) {
                        Ok((stream, config)) => {
                            if self.wasapi_cache_endpoint != endpoint {
                                self.wasapi_negotiation_cache.clear();
                                self.wasapi_cache_endpoint = endpoint;
                            }
                            self.wasapi_negotiation_cache.insert(
                                (desired_sample_rate, self.source_bit_depth),
                                (config.sample_rate, config.bit_depth, config.sample_format),
                            );
                            self.device = device;
                            self.caps = None;
                            self.follow_default.store(
                                pick.follows_default(),
                                std::sync::atomic::Ordering::Relaxed,
                            );
                            self.wasapi_exclusive = Some(stream);
                            self.running = true;
                            self.config = Some(config);
                            self.route = crate::output::OutputRoute::of(&self.device, pick);
                            self.pick = pick;
                            return Ok(config);
                        }
                        Err((error, Some(fallback_cb))) => {
                            tracing::warn!(
                                %error,
                                "WASAPI exclusive unavailable; sharing the chosen output"
                            );
                            make_cb = fallback_cb;
                            resolved_device = Some((device, pick));
                        }
                        Err((error, None)) => {
                            return Err(format!(
                                "WASAPI exclusive open failed ({error}); disable exclusive output to share the device"
                            ));
                        }
                    }
                } else {
                    resolved_device = Some((device, pick));
                }
            }
        }

        self.stream = None;
        #[cfg(target_os = "macos")]
        {
            self.coreaudio_hog = None;
        }
        self.running = false;
        self.config = None;
        #[cfg(target_os = "linux")]
        self.reserve_card();

        #[cfg(target_os = "windows")]
        let (device, pick) = match resolved_device {
            Some(resolved) => resolved,
            None => crate::output::pick_device(self.preferred.as_deref(), false)
                .ok_or_else(|| PlayerInitError::NoOutputDevice.to_string())?,
        };
        #[cfg(not(target_os = "windows"))]
        let (device, pick) = crate::output::pick_device(self.preferred.as_deref(), self.exclusive)
            .ok_or_else(|| PlayerInitError::NoOutputDevice.to_string())?;

        match self.open_cpal_with_device(device, pick, desired_sample_rate, make_cb) {
            Ok(config) => {
                #[cfg(target_os = "linux")]
                {
                    self.alsa_exclusive_fallback = false;
                }
                Ok(config)
            }
            #[cfg(target_os = "linux")]
            Err((error, fallback_cb)) if pick == crate::output::Pick::Exclusive => {
                tracing::warn!(
                    %error,
                    "ALSA exclusive output unavailable; sharing the chosen output"
                );
                self.caps = None;
                // Shared output must not keep the sound server off the card.
                self.reservation = None;
                let (device, pick) = crate::output::pick_device(self.preferred.as_deref(), false)
                    .ok_or_else(|| PlayerInitError::NoOutputDevice.to_string())?;
                let config = self
                    .open_cpal_with_device(device, pick, desired_sample_rate, fallback_cb)
                    .map_err(|(e, _)| e)?;
                self.alsa_exclusive_fallback = true;
                Ok(config)
            }
            Err((error, _)) => Err(error),
        }
    }

    fn config(&self) -> Option<SinkConfig> {
        self.config
    }

    fn play(&mut self) -> Result<(), String> {
        #[cfg(target_os = "windows")]
        if let Some(stream) = &self.wasapi_exclusive {
            if !self.running {
                stream.play()?;
                self.running = true;
            }
            return Ok(());
        }
        match &self.stream {
            Some(_) if self.running => Ok(()),
            Some(stream) => {
                stream.play().map_err(|e| e.to_string())?;
                self.running = true;
                Ok(())
            }
            None => Ok(()),
        }
    }

    fn pause(&mut self) {
        #[cfg(target_os = "windows")]
        if let Some(stream) = &self.wasapi_exclusive {
            stream.pause();
            self.running = false;
            return;
        }
        if let Some(stream) = &self.stream {
            let _ = stream.pause();
        }
        self.running = false;
    }

    fn close(&mut self) {
        self.close_between_tracks();
        #[cfg(target_os = "linux")]
        {
            self.reservation = None;
        }
    }

    fn close_between_tracks(&mut self) {
        self.stream_gen
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        self.stream = None;
        #[cfg(target_os = "windows")]
        {
            self.wasapi_exclusive = None;
        }
        #[cfg(target_os = "macos")]
        {
            self.coreaudio_hog = None;
        }
        self.running = false;
        self.config = None;
    }

    fn set_device(&mut self, device: Option<String>) {
        self.preferred = device;
        #[cfg(target_os = "linux")]
        {
            self.alsa_exclusive_fallback = false;
        }
        #[cfg(target_os = "windows")]
        {
            self.wasapi_negotiation_cache.clear();
            self.wasapi_cache_endpoint = None;
        }
    }

    fn preferred_device(&self) -> Option<String> {
        self.preferred.clone()
    }

    fn set_exclusive(&mut self, exclusive: bool) {
        self.exclusive = exclusive;
        #[cfg(target_os = "linux")]
        {
            self.alsa_exclusive_fallback = false;
        }
        #[cfg(target_os = "windows")]
        {
            self.wasapi_negotiation_cache.clear();
            self.wasapi_cache_endpoint = None;
        }
    }

    fn exclusive_requested(&self) -> bool {
        self.exclusive
    }

    fn set_buffer_frames(&mut self, frames: u32) {
        self.buffer_frames = frames;
        #[cfg(target_os = "windows")]
        {
            self.wasapi_negotiation_cache.clear();
            self.wasapi_cache_endpoint = None;
        }
    }

    fn set_source_bit_depth(&mut self, bits: Option<u32>) {
        self.source_bit_depth = bits;
    }

    fn exclusive(&self) -> bool {
        self.exclusive && crate::output::can_open_exclusive(self.preferred.as_deref())
    }
}

impl Drop for CpalSink {
    fn drop(&mut self) {
        self.watcher_stop
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Poll the OS default output device and report transitions. On backends where
/// the default is an alias that never renames (ALSA "default" under PipeWire,
/// which moves streams itself) this never fires; on WASAPI/CoreAudio the name
/// tracks the real device, which is exactly where Kopuz previously kept
/// playing on the old output until relaunch (issue #451).
fn spawn_default_device_watcher(
    on_event: std::sync::Arc<dyn Fn(SinkEvent) + Send + Sync + 'static>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    follow_default: std::sync::Arc<std::sync::atomic::AtomicBool>,
) {
    let _ = std::thread::Builder::new()
        .name("kopuz-device-watch".to_string())
        .spawn(move || {
            let mut last: Option<cpal::DeviceId> = None;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                let current = cpal::default_host()
                    .default_output_device()
                    .and_then(|device| device.id().ok());
                if let Some(current) = current {
                    if last.as_ref().is_some_and(|previous| *previous != current)
                        && follow_default.load(std::sync::atomic::Ordering::Relaxed)
                    {
                        tracing::info!(device = ?current, "default output device changed");
                        on_event(SinkEvent::DefaultDeviceChanged);
                    }
                    last = Some(current);
                }
                std::thread::sleep(DEVICE_WATCH_INTERVAL);
            }
        });
}

/// Map a backend stream error to a sink event, latching fatal errors so a dying
/// ALSA/WASAPI/AAudio stream firing in a tight loop only logs and notifies once.
fn stream_error_event(
    kind: cpal::ErrorKind,
    fatal_reported: &std::sync::atomic::AtomicBool,
) -> Option<SinkEvent> {
    match kind {
        cpal::ErrorKind::Xrun => {
            tracing::warn!("audio buffer underrun (recovered in place)");
            None
        }
        cpal::ErrorKind::DeviceChanged => {
            #[cfg(target_os = "windows")]
            {
                tracing::info!("WASAPI default output device changed; rebuilding stream");
                Some(SinkEvent::DefaultDeviceChanged)
            }
            #[cfg(not(target_os = "windows"))]
            {
                tracing::info!("audio stream rerouted by the backend");
                Some(SinkEvent::Rerouted)
            }
        }
        cpal::ErrorKind::DeviceNotAvailable => {
            if fatal_reported.swap(true, std::sync::atomic::Ordering::AcqRel) {
                return None;
            }
            Some(SinkEvent::DeviceLost)
        }
        _ => {
            if fatal_reported.swap(true, std::sync::atomic::Ordering::AcqRel) {
                return None;
            }
            Some(SinkEvent::StreamStalled)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(
        channels: u16,
        min: u32,
        max: u32,
        format: cpal::SampleFormat,
    ) -> cpal::SupportedStreamConfigRange {
        cpal::SupportedStreamConfigRange::new(
            channels,
            min,
            max,
            cpal::SupportedBufferSize::Unknown,
            format,
        )
    }

    fn caps(
        default_format: cpal::SampleFormat,
        ranges: Vec<cpal::SupportedStreamConfigRange>,
    ) -> DeviceCaps {
        DeviceCaps {
            default: cpal::SupportedStreamConfig::new(
                2,
                48_000,
                cpal::SupportedBufferSize::Unknown,
                default_format,
            ),
            ranges,
        }
    }

    #[test]
    fn a_float_device_keeps_its_default_unless_a_rate_is_asked() {
        let caps = caps(
            cpal::SampleFormat::F32,
            vec![range(2, 8_000, 192_000, cpal::SampleFormat::F32)],
        );
        assert_eq!(
            choose_config_for(&caps, None, false, false, None).unwrap(),
            caps.default
        );
        let at_source = choose_config_for(&caps, Some(44_100), false, false, None).unwrap();
        assert_eq!(at_source.sample_rate(), 44_100);
        assert_eq!(at_source.sample_format(), cpal::SampleFormat::F32);
    }

    #[test]
    fn a_hardware_device_without_float_opens_in_its_own_format() {
        let caps = caps(
            cpal::SampleFormat::I32,
            vec![
                range(2, 44_100, 44_100, cpal::SampleFormat::I16),
                range(2, 48_000, 48_000, cpal::SampleFormat::I16),
                range(2, 44_100, 44_100, cpal::SampleFormat::I32),
                range(2, 48_000, 48_000, cpal::SampleFormat::I32),
                range(2, 96_000, 96_000, cpal::SampleFormat::I32),
            ],
        );
        let chosen = choose_config_for(&caps, Some(96_000), false, true, Some(24)).unwrap();
        assert_eq!(chosen.sample_format(), cpal::SampleFormat::I32);
        assert_eq!(chosen.sample_rate(), 96_000);
        assert_eq!(
            choose_config_for(&caps, Some(88_200), false, true, Some(24))
                .unwrap()
                .sample_rate(),
            96_000
        );
    }

    #[test]
    fn exclusive_mode_prefers_native_integer_format_over_float() {
        let caps = caps(
            cpal::SampleFormat::F32,
            vec![
                range(2, 44_100, 192_000, cpal::SampleFormat::F32),
                range(2, 44_100, 192_000, cpal::SampleFormat::I24),
                range(2, 44_100, 192_000, cpal::SampleFormat::I32),
                range(2, 44_100, 192_000, cpal::SampleFormat::I16),
            ],
        );
        assert_eq!(
            choose_config_for(&caps, Some(44_100), false, true, Some(16))
                .unwrap()
                .sample_format(),
            cpal::SampleFormat::I16
        );
        assert_eq!(
            choose_config_for(&caps, Some(96_000), false, true, Some(24))
                .unwrap()
                .sample_format(),
            cpal::SampleFormat::I24
        );
        assert_eq!(
            choose_config_for(&caps, Some(96_000), false, false, Some(24))
                .unwrap()
                .sample_format(),
            cpal::SampleFormat::F32
        );
    }

    #[test]
    fn shared_mode_keeps_the_default_rate_and_format() {
        let float_caps = caps(
            cpal::SampleFormat::F32,
            vec![range(2, 8_000, 384_000, cpal::SampleFormat::F32)],
        );
        assert_eq!(
            choose_config_for(&float_caps, Some(96_000), true, false, None).unwrap(),
            float_caps.default
        );
        assert_eq!(
            choose_config_for(&float_caps, Some(44_100), true, false, None).unwrap(),
            float_caps.default
        );

        let pcm_caps = caps(
            cpal::SampleFormat::I16,
            vec![
                range(2, 48_000, 48_000, cpal::SampleFormat::I16),
                range(2, 48_000, 48_000, cpal::SampleFormat::F32),
            ],
        );
        assert_eq!(
            choose_config_for(&pcm_caps, None, true, false, None).unwrap(),
            pcm_caps.default
        );
    }

    #[test]
    fn a_dsd_only_device_is_refused() {
        let caps = caps(
            cpal::SampleFormat::DsdU32,
            vec![range(2, 44_100, 44_100, cpal::SampleFormat::DsdU32)],
        );
        assert!(choose_config_for(&caps, None, false, false, None).is_err());
        assert!(choose_config_for(&caps, None, true, false, None).is_err());
    }

    #[test]
    fn exclusive_mode_prioritizes_exact_sample_rate_over_narrower_format() {
        let caps = caps(
            cpal::SampleFormat::F32,
            vec![
                range(2, 44_100, 48_000, cpal::SampleFormat::I24),
                range(2, 44_100, 192_000, cpal::SampleFormat::I32),
            ],
        );
        let chosen = choose_config_for(&caps, Some(96_000), false, true, Some(24)).unwrap();
        assert_eq!(chosen.sample_rate(), 96_000);
        assert_eq!(chosen.sample_format(), cpal::SampleFormat::I32);
    }

    #[test]
    fn pcm_conversion_round_trips_every_16bit_and_24bit_sample_bit_exactly() {
        for sample in i16::MIN..=i16::MAX {
            let decoded_f32 = f32::from(sample) / 32_768.0;
            assert_eq!(f32_to_i16_exact(decoded_f32), sample);
            assert_eq!(f32_to_i32_exact(decoded_f32) >> 16, i32::from(sample));
        }
        for sample in [
            -8_388_608_i32,
            -8_388_607,
            -4_194_304,
            -123_456,
            -1,
            0,
            1,
            123_456,
            4_194_304,
            8_388_606,
            8_388_607,
        ] {
            let decoded_f32 = (sample as f32) / 8_388_608.0;
            assert_eq!(f32_to_i24_exact(decoded_f32), sample);
            assert_eq!(f32_to_i32_exact(decoded_f32) >> 8, sample);
        }
    }

    #[test]
    fn preferred_buffer_scales_with_sample_rate_and_clamps_to_device_range() {
        let cfg_48k = cpal::SupportedStreamConfig::new(
            2,
            48_000,
            cpal::SupportedBufferSize::Range {
                min: 128,
                max: 16_384,
            },
            cpal::SampleFormat::F32,
        );
        assert_eq!(
            CpalSink::preferred_stream_config(&cfg_48k, 0).0.buffer_size,
            cpal::BufferSize::Fixed(2048)
        );
        assert_eq!(
            CpalSink::preferred_stream_config(&cfg_48k, 512),
            (
                cpal::StreamConfig {
                    buffer_size: cpal::BufferSize::Fixed(512),
                    ..cfg_48k.config()
                },
                512
            )
        );

        let cfg_96k = cpal::SupportedStreamConfig::new(
            2,
            96_000,
            cpal::SupportedBufferSize::Range {
                min: 128,
                max: 16_384,
            },
            cpal::SampleFormat::F32,
        );
        assert_eq!(
            CpalSink::preferred_stream_config(&cfg_96k, 0).0.buffer_size,
            cpal::BufferSize::Fixed(4096)
        );

        let cfg_192k_tight = cpal::SupportedStreamConfig::new(
            2,
            192_000,
            cpal::SupportedBufferSize::Range {
                min: 128,
                max: 4096,
            },
            cpal::SampleFormat::F32,
        );
        assert_eq!(
            CpalSink::preferred_stream_config(&cfg_192k_tight, 0)
                .0
                .buffer_size,
            cpal::BufferSize::Fixed(4096)
        );
    }

    #[test]
    fn fatal_cpal_stream_error_is_reported_once_per_stream() {
        let reported = std::sync::atomic::AtomicBool::new(false);
        assert_eq!(
            stream_error_event(cpal::ErrorKind::Xrun, &reported),
            None,
            "recoverable xrun must not latch fatal reporting"
        );
        assert_eq!(
            stream_error_event(cpal::ErrorKind::StreamInvalidated, &reported),
            Some(SinkEvent::StreamStalled)
        );
        assert_eq!(
            stream_error_event(cpal::ErrorKind::StreamInvalidated, &reported),
            None,
            "repeated fatal errors from the same stream must be suppressed"
        );
        assert_eq!(
            stream_error_event(cpal::ErrorKind::DeviceNotAvailable, &reported),
            None,
            "subsequent fatal errors on the same stream must stay suppressed"
        );
    }
}
