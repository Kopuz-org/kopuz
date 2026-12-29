use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::player::PlayerInitError;

/// Channel count and sample rate of an opened output stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SinkConfig {
    pub channels: usize,
    pub sample_rate: u32,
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
pub type DataCallbackFactory = Box<dyn FnOnce(SinkConfig) -> DataCallback>;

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
    /// Whether macOS shared output should use AVAudioEngine for Spatialize Stereo.
    fn set_spatialize_stereo(&mut self, _enabled: bool) {}
    /// Whether exclusive mode was requested in configuration, for rollback initialization.
    fn exclusive_requested(&self) -> bool {
        self.exclusive()
    }
    /// The next `open` holds a hardware device alone, so it must run at the source's rate.
    fn exclusive(&self) -> bool {
        false
    }
    /// The device the last open resolved to; `None` from a backend with no device.
    fn route(&self) -> Option<crate::output::OutputRoute> {
        None
    }
    /// Describe anew the device a stream the backend rerouted on its own now plays on.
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
        Ok(SinkConfig {
            channels: 2,
            sample_rate: desired_sample_rate.unwrap_or(44_100),
        })
    }

    fn open(
        &mut self,
        desired_sample_rate: Option<u32>,
        make_cb: DataCallbackFactory,
    ) -> Result<SinkConfig, String> {
        let config = SinkConfig {
            channels: 2,
            sample_rate: desired_sample_rate.unwrap_or(44_100),
        };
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

pub struct CpalSink {
    device: cpal::Device,
    /// The setting's device id; `None` follows the system default.
    preferred: Option<String>,
    /// Hold the preferred device's raw hardware path alone instead of sharing it.
    exclusive: bool,
    spatialize_stereo: bool,
    caps: Option<DeviceCaps>,
    stream: Option<cpal::Stream>,
    #[cfg(target_os = "macos")]
    macos_spatial: Option<super::macos_spatial::MacOsSpatialStream>,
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
            spatialize_stereo: false,
            caps: None,
            stream: None,
            #[cfg(target_os = "macos")]
            macos_spatial: None,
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
    ) -> cpal::StreamConfig {
        let mut stream_config = supported_config.config();
        stream_config.buffer_size = match supported_config.buffer_size() {
            cpal::SupportedBufferSize::Range { min, max } => {
                // Target ~40–45 ms of hardware buffer so music playback rides
                // through CPU spikes without XRuns (512 frames @ 48 kHz was ~10.7 ms).
                let target = if stream_config.sample_rate > 96_000 {
                    8192u32
                } else if stream_config.sample_rate > 48_000 {
                    4096u32
                } else {
                    2048u32
                };
                cpal::BufferSize::Fixed(target.clamp(*min, *max))
            }
            cpal::SupportedBufferSize::Unknown => cpal::BufferSize::Default,
        };
        stream_config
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

    /// Re-resolve the device and read its caps afresh, letting go of our own stream first if it holds the device.
    fn reacquire(&mut self) -> Result<(DeviceCaps, crate::output::Pick), String> {
        let (device, pick) = crate::output::pick_device(self.preferred.as_deref(), self.exclusive)
            .ok_or_else(|| PlayerInitError::NoOutputDevice.to_string())?;
        let caps = match DeviceCaps::query(&device) {
            Ok(caps) => caps,
            // A raw hw: device admits one opener, and that may be the stream being replaced.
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

/// The config to open: the default's channels, f32 when the device takes it
/// (else its own format, converted), at the rate nearest `desired_sample_rate`.
fn choose_config(
    caps: &DeviceCaps,
    desired_sample_rate: Option<u32>,
) -> Result<cpal::SupportedStreamConfig, String> {
    choose_config_for(caps, desired_sample_rate, SHARED_MODE_ONLY)
}

fn choose_config_for(
    caps: &DeviceCaps,
    desired_sample_rate: Option<u32>,
    shared_mode_only: bool,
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
    let format = if caps.ranges.iter().any(|range| {
        range.channels() == channels && range.sample_format() == cpal::SampleFormat::F32
    }) {
        cpal::SampleFormat::F32
    } else {
        default.sample_format()
    };
    if !convertible(format) {
        return Err(format!("output device only takes {format} samples"));
    }
    if desired_sample_rate.is_none() && format == default.sample_format() {
        return Ok(default);
    }
    let target = desired_sample_rate.unwrap_or(default.sample_rate());

    let mut best_config = None;
    let mut best_distance = u32::MAX;
    for range in &caps.ranges {
        if range.channels() != channels || range.sample_format() != format {
            continue;
        }
        let sample_rate = target.clamp(range.min_sample_rate(), range.max_sample_rate());
        let Some(config) = range.try_with_sample_rate(sample_rate) else {
            continue;
        };
        let distance = sample_rate.abs_diff(target);
        if distance < best_distance {
            best_distance = distance;
            best_config = Some(config);
        }
    }
    Ok(best_config.unwrap_or(default))
}

/// Write the engine's f32 samples into a device buffer of another format.
fn write_converted(data: &mut cpal::Data, samples: &[f32]) {
    fn fill<T: cpal::SizedSample + cpal::FromSample<f32>>(data: &mut cpal::Data, samples: &[f32]) {
        if let Some(out) = data.as_slice_mut::<T>() {
            for (out, sample) in out.iter_mut().zip(samples) {
                *out = T::from_sample(*sample);
            }
        }
    }
    use cpal::SampleFormat as F;
    match data.sample_format() {
        F::I8 => fill::<i8>(data, samples),
        F::I16 => fill::<i16>(data, samples),
        F::I24 => fill::<cpal::I24>(data, samples),
        F::I32 => fill::<i32>(data, samples),
        F::I64 => fill::<i64>(data, samples),
        F::U8 => fill::<u8>(data, samples),
        F::U16 => fill::<u16>(data, samples),
        F::U24 => fill::<cpal::U24>(data, samples),
        F::U32 => fill::<u32>(data, samples),
        F::U64 => fill::<u64>(data, samples),
        F::F32 => fill::<f32>(data, samples),
        F::F64 => fill::<f64>(data, samples),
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
        // The preferred device is not consulted again: the live stream went where the default did.
        if let Some((device, pick)) =
            crate::output::rerouted(self.pick, || cpal::default_host().default_output_device())
        {
            self.route = crate::output::OutputRoute::of(&device, pick);
        }
    }

    fn probe_config(&mut self, desired_sample_rate: Option<u32>) -> Result<SinkConfig, String> {
        #[cfg(target_os = "macos")]
        if super::macos_spatial::should_use_spatial_engine(
            self.spatialize_stereo,
            self.exclusive(),
            self.preferred.as_deref(),
        ) {
            if let Some(config) = self.config.filter(|_| self.macos_spatial.is_some()) {
                return Ok(config);
            }
            return Ok(SinkConfig {
                channels: 2,
                sample_rate: desired_sample_rate.unwrap_or(48_000),
            });
        }
        let caps = self.caps()?;
        let supported = choose_config(&caps, desired_sample_rate)?;
        let stream_config = Self::preferred_stream_config(&supported);
        Ok(SinkConfig {
            channels: stream_config.channels as usize,
            sample_rate: stream_config.sample_rate,
        })
    }

    fn open(
        &mut self,
        desired_sample_rate: Option<u32>,
        make_cb: DataCallbackFactory,
    ) -> Result<SinkConfig, String> {
        let gen_id = self
            .stream_gen
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel)
            + 1;
        let stream_gen = self.stream_gen.clone();
        self.stream = None;
        #[cfg(target_os = "macos")]
        {
            self.macos_spatial = None;
        }
        self.running = false;
        self.config = None;

        #[cfg(target_os = "macos")]
        if super::macos_spatial::should_use_spatial_engine(
            self.spatialize_stereo,
            self.exclusive(),
            self.preferred.as_deref(),
        ) {
            let (_caps, pick) = self.reacquire()?;
            let on_event = self.on_event.clone();
            let stream_gen = self.stream_gen.clone();
            let filtered_event = std::sync::Arc::new(move |event: SinkEvent| {
                if stream_gen.load(std::sync::atomic::Ordering::Acquire) == gen_id {
                    on_event(event);
                }
            });
            self.latency_micros
                .store(0, std::sync::atomic::Ordering::Relaxed);
            match super::macos_spatial::MacOsSpatialStream::open(
                desired_sample_rate,
                make_cb,
                filtered_event,
                self.latency_micros.clone(),
            ) {
                Ok((spatial, config)) => {
                    self.macos_spatial = Some(spatial);
                    self.running = true;
                    self.config = Some(config);
                    self.route = crate::output::OutputRoute::of(&self.device, pick);
                    self.pick = pick;
                    return Ok(config);
                }
                Err(error) => {
                    return Err(format!(
                        "macOS Spatialize Stereo (AVAudioEngine) open failed ({error}); disable Spatialize Stereo to use CoreAudio directly"
                    ));
                }
            }
        }

        let (caps, pick) = self.reacquire()?;
        let supported = choose_config(&caps, desired_sample_rate)?;
        let sample_format = supported.sample_format();
        let stream_config = Self::preferred_stream_config(&supported);
        let config = SinkConfig {
            channels: stream_config.channels as usize,
            sample_rate: stream_config.sample_rate,
        };

        let mut data_cb = make_cb(config);
        let mut scratch = vec![0.0f32; SCRATCH_SAMPLES];
        let on_event = self.on_event.clone();
        let latency_micros = self.latency_micros.clone();
        let fatal_reported = std::sync::atomic::AtomicBool::new(false);

        self.latency_micros
            .store(0, std::sync::atomic::Ordering::Relaxed);
        let stream = self
            .device
            .build_output_stream_raw(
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
                    if let Some(out) = data.as_slice_mut::<f32>() {
                        data_cb(out);
                        return;
                    }
                    let len = data.len();
                    if scratch.len() < len {
                        scratch.resize(len, 0.0);
                    }
                    let samples = &mut scratch[..len];
                    data_cb(samples);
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
            )
            .map_err(|e| PlayerInitError::OutputStream(e).to_string())?;
        stream
            .play()
            .map_err(|e| PlayerInitError::OutputStream(e).to_string())?;

        self.stream = Some(stream);
        self.running = true;
        self.config = Some(config);
        self.route = crate::output::OutputRoute::of(&self.device, pick);
        self.pick = pick;
        Ok(config)
    }

    fn config(&self) -> Option<SinkConfig> {
        self.config
    }

    fn play(&mut self) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        if let Some(stream) = &self.macos_spatial {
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
        #[cfg(target_os = "macos")]
        if let Some(stream) = &self.macos_spatial {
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
        self.stream_gen
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        self.stream = None;
        #[cfg(target_os = "macos")]
        {
            self.macos_spatial = None;
        }
        self.running = false;
        self.config = None;
    }

    fn set_device(&mut self, device: Option<String>) {
        self.preferred = device;
    }

    fn preferred_device(&self) -> Option<String> {
        self.preferred.clone()
    }

    fn set_exclusive(&mut self, exclusive: bool) {
        self.exclusive = exclusive;
    }

    fn set_spatialize_stereo(&mut self, enabled: bool) {
        self.spatialize_stereo = enabled;
    }

    fn exclusive_requested(&self) -> bool {
        self.exclusive
    }

    fn exclusive(&self) -> bool {
        self.exclusive
            && self
                .preferred
                .as_deref()
                .and_then(crate::output::exclusive_target)
                .is_some()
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
        assert_eq!(choose_config_for(&caps, None, false).unwrap(), caps.default);
        let at_source = choose_config_for(&caps, Some(44_100), false).unwrap();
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
        let chosen = choose_config_for(&caps, Some(96_000), false).unwrap();
        assert_eq!(chosen.sample_format(), cpal::SampleFormat::I32);
        assert_eq!(chosen.sample_rate(), 96_000);
        assert_eq!(
            choose_config_for(&caps, Some(88_200), false)
                .unwrap()
                .sample_rate(),
            96_000
        );
    }

    #[test]
    fn shared_mode_keeps_the_default_rate_and_format() {
        let float_caps = caps(
            cpal::SampleFormat::F32,
            vec![range(2, 8_000, 384_000, cpal::SampleFormat::F32)],
        );
        assert_eq!(
            choose_config_for(&float_caps, Some(96_000), true).unwrap(),
            float_caps.default
        );
        assert_eq!(
            choose_config_for(&float_caps, Some(44_100), true).unwrap(),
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
            choose_config_for(&pcm_caps, None, true).unwrap(),
            pcm_caps.default
        );
    }

    #[test]
    fn a_dsd_only_device_is_refused() {
        let caps = caps(
            cpal::SampleFormat::DsdU32,
            vec![range(2, 44_100, 44_100, cpal::SampleFormat::DsdU32)],
        );
        assert!(choose_config_for(&caps, None, false).is_err());
        assert!(choose_config_for(&caps, None, true).is_err());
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
            CpalSink::preferred_stream_config(&cfg_48k).buffer_size,
            cpal::BufferSize::Fixed(2048)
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
            CpalSink::preferred_stream_config(&cfg_96k).buffer_size,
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
            CpalSink::preferred_stream_config(&cfg_192k_tight).buffer_size,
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
