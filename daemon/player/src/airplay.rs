//! AirPlay for the daemon's own output on macOS, without moving the Mac's.
//!
//! The output goes into an `AVSampleBufferAudioRenderer` bound to an audio
//! `AVOutputContext` of this process. The system AirPlay picker, which a
//! frontend shows bound to that context's id, routes only that context to the
//! speakers the user picks: system sound and every other app stay on the Mac.
//!
//! `AVOutputContext`, `-[AVSampleBufferAudioRenderer setOutputContext:]` and
//! the picker's `setOutputContextID:` are private API, resolved at runtime and
//! checked before each use, so a macOS without them offers no AirPlay target
//! instead of crashing. An unentitled process can neither list AirPlay
//! speakers nor select one itself (discovery returns nothing and
//! `setOutputDevices:` fails), which is why the choice is made in the system
//! picker and Kopuz only reads back what was chosen.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Barrier, Mutex, PoisonError};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, ProtocolObject, Sel};
use objc2::{msg_send, sel};
use objc2_av_foundation::{
    AVQueuedSampleBufferRendering, AVQueuedSampleBufferRenderingStatus,
    AVSampleBufferAudioRenderer, AVSampleBufferAudioRendererFlushTimeKey,
    AVSampleBufferAudioRendererWasFlushedAutomaticallyNotification,
    AVSampleBufferRenderSynchronizer, NSValueAVFoundationExtensions,
};
use objc2_core_audio_types::{
    AudioStreamBasicDescription, kAudioFormatFlagIsFloat, kAudioFormatFlagIsPacked,
    kAudioFormatLinearPCM,
};
use objc2_core_foundation::CFRetained;
use objc2_core_media::{
    CMAudioFormatDescriptionCreate, CMAudioSampleBufferCreateReadyWithPacketDescriptions,
    CMBlockBuffer, CMFormatDescription, CMSampleBuffer, CMTime, kCMBlockBufferAssureMemoryNowFlag,
};
use objc2_foundation::{NSArray, NSNotification, NSNotificationCenter, NSString, NSValue};

use crate::engine::{
    AudioSink, DataCallback, DataCallbackFactory, FreezeResult, SinkConfig, TargetLink,
};
use crate::output::{OutputKind, OutputRoute};

/// Every AirPlay target id starts with it, followed by the context's own id.
pub const PREFIX: &str = "airplay:";

const CHANNELS: usize = 2;
/// Frames handed to the renderer at a time.
const CHUNK: usize = 1024;
/// Audio enqueued before the clock starts, so the first buffers do not underrun.
const PREROLL: Duration = Duration::from_millis(250);
/// How far ahead of what is heard the renderer is fed; a seek is heard after at most this.
const LEAD: Duration = Duration::from_millis(1500);
const SPEAKER_POLL: Duration = Duration::from_secs(1);

/// An Objective-C object moved to the pump or accessed under the context lock.
struct Shared<T>(T);
// SAFETY: see the type's comment; the AVFoundation objects inside are never called from two threads at once.
unsafe impl<T> Send for Shared<T> {}

fn responds(object: &AnyObject, selector: Sel) -> bool {
    // SAFETY: `respondsToSelector:` is NSObject's and takes any selector.
    unsafe { msg_send![object, respondsToSelector: selector] }
}

fn class_responds(class: &AnyClass, selector: Sel) -> bool {
    // SAFETY: as above, sent to the class object, so it asks about class methods.
    unsafe { msg_send![class, respondsToSelector: selector] }
}

/// This process's audio output context, the one the AirPlay picker routes.
pub struct AirPlayContext {
    context: Mutex<Shared<Retained<AnyObject>>>,
    id: String,
}

impl AirPlayContext {
    /// The context, or `None` where this macOS lacks the private API it rests on.
    pub fn open() -> Option<Arc<Self>> {
        objc2::rc::autoreleasepool(|_| {
            let class = AnyClass::get(c"AVOutputContext")?;
            let context: Option<Retained<AnyObject>> =
                if class_responds(class, sel!(defaultSharedOutputContext)) {
                    // SAFETY: checked above; returns an autoreleased AVOutputContext or nil.
                    unsafe { msg_send![class, defaultSharedOutputContext] }
                } else if class_responds(class, sel!(iTunesAudioContext)) {
                    // SAFETY: as above.
                    unsafe { msg_send![class, iTunesAudioContext] }
                } else {
                    None
                };
            let context = context?;
            if !responds(&context, sel!(contextID)) || !responds(&context, sel!(outputDevices)) {
                return None;
            }
            // SAFETY: checked above; `contextID` is an NSString.
            let id: Option<Retained<NSString>> = unsafe { msg_send![&*context, contextID] };
            let id = id?.to_string();
            let renderer_binds = AnyClass::get(c"AVSampleBufferAudioRenderer")
                .is_some_and(|class| class.instance_method(sel!(setOutputContext:)).is_some());
            if !renderer_binds {
                return None;
            }
            Some(Arc::new(Self {
                context: Mutex::new(Shared(context)),
                id,
            }))
        })
    }

    /// The id a frontend binds the system picker to.
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn target_id(&self) -> String {
        format!("{PREFIX}{}", self.id)
    }

    /// The names of the devices the context plays on.
    fn speakers(&self) -> Vec<Speaker> {
        objc2::rc::autoreleasepool(|_| {
            let context = self.context.lock().unwrap_or_else(PoisonError::into_inner);
            // SAFETY: `open` checked the selector; it returns an NSArray of AVOutputDevice.
            let devices: Option<Retained<NSArray<AnyObject>>> =
                unsafe { msg_send![&*context.0, outputDevices] };
            let Some(devices) = devices else {
                return Vec::new();
            };
            devices
                .iter()
                .map(|device| {
                    let name: Option<Retained<NSString>> = if responds(&device, sel!(deviceName)) {
                        // SAFETY: checked; an NSString or nil.
                        unsafe { msg_send![&*device, deviceName] }
                    } else if responds(&device, sel!(name)) {
                        // SAFETY: as above.
                        unsafe { msg_send![&*device, name] }
                    } else {
                        None
                    };
                    let name = name.map_or_else(String::new, |name| name.to_string());
                    let uid = if responds(&device, sel!(deviceID)) {
                        // SAFETY: checked above. Downcast the private selector's result at runtime.
                        let id: Option<Retained<AnyObject>> =
                            unsafe { msg_send![&*device, deviceID] };
                        id.and_then(|id| id.downcast::<NSString>().ok())
                            .map(|id| id.to_string())
                            .filter(|id| !id.is_empty())
                    } else {
                        None
                    };
                    Speaker { name, uid }
                })
                .collect()
        })
    }

    /// The route the output takes through this context now.
    pub fn route(&self) -> OutputRoute {
        self.resolve_route().output
    }

    fn resolve_route(&self) -> ContextRoute {
        context_route(
            self.target_id(),
            &self.speakers(),
            crate::output::default_route(),
        )
    }
}

struct Speaker {
    name: String,
    uid: Option<String>,
}

#[derive(PartialEq, Eq)]
struct ContextRoute {
    output: OutputRoute,
    device_ids: Vec<String>,
    /// The context is playing to its own selected speakers rather than the system default.
    selected_speakers: bool,
}

impl ContextRoute {
    fn lost_selection(&self, next: &Self) -> bool {
        self.selected_speakers && !next.selected_speakers
    }
}

fn context_route(id: String, speakers: &[Speaker], local: Option<OutputRoute>) -> ContextRoute {
    let at_home = speakers.is_empty()
        || (speakers.len() == 1
            && speakers[0].uid.as_deref().is_some_and(|speaker_uid| {
                local
                    .as_ref()
                    .is_some_and(|local| local.id.strip_prefix("coreaudio:") == Some(speaker_uid))
            }));
    let (name, kind, device_ids) = if at_home {
        local.map_or_else(
            || ("AirPlay".to_owned(), OutputKind::BuiltIn, Vec::new()),
            |local| (local.name, local.kind, vec![local.id]),
        )
    } else {
        let name = speakers
            .iter()
            .map(|speaker| speaker.name.as_str())
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
            .join(" + ");
        let mut ids = speakers
            .iter()
            .filter_map(|speaker| speaker.uid.clone())
            .collect::<Vec<_>>();
        ids.sort_unstable();
        (
            if name.is_empty() {
                "AirPlay".to_owned()
            } else {
                name
            },
            OutputKind::AirPlay,
            ids,
        )
    };
    ContextRoute {
        output: OutputRoute {
            id,
            name,
            kind,
            system_default: false,
        },
        device_ids,
        selected_speakers: !at_home,
    }
}

/// The engine's output, played through the AirPlay context.
pub struct AirPlaySink {
    context: Arc<AirPlayContext>,
    link: TargetLink,
    config: Option<SinkConfig>,
    pump: Option<Pump>,
    playing: Arc<AtomicBool>,
    drained: Arc<AtomicBool>,
    latency_micros: Arc<AtomicU64>,
    audible_gapless: Arc<Mutex<Option<u64>>>,
    gapless_tail_latency_micros: Arc<AtomicU64>,
    route: Arc<Mutex<ContextRoute>>,
}

struct Pump {
    stop: Arc<AtomicBool>,
    freeze: Sender<Sender<()>>,
    join: std::thread::JoinHandle<()>,
}

impl AirPlaySink {
    pub fn new(context: Arc<AirPlayContext>, link: TargetLink) -> Self {
        let route = context.resolve_route();
        Self {
            context,
            link,
            config: None,
            pump: None,
            playing: Arc::new(AtomicBool::new(false)),
            drained: Arc::new(AtomicBool::new(true)),
            latency_micros: Arc::new(AtomicU64::new(0)),
            audible_gapless: Arc::new(Mutex::new(None)),
            gapless_tail_latency_micros: Arc::new(AtomicU64::new(u64::MAX)),
            route: Arc::new(Mutex::new(route)),
        }
    }

    fn stop_pump(&mut self) {
        if let Some(pump) = self.pump.take() {
            pump.stop.store(true, Ordering::Relaxed);
            let _ = pump.join.join();
        }
    }
}

impl Drop for AirPlaySink {
    fn drop(&mut self) {
        self.stop_pump();
    }
}

impl AudioSink for AirPlaySink {
    fn probe_config(&mut self, desired_sample_rate: Option<u32>) -> Result<SinkConfig, String> {
        let sample_rate = desired_sample_rate.unwrap_or(48_000);
        // CoreMedia's time scale is a positive i32.
        if sample_rate == 0 || i32::try_from(sample_rate).is_err() {
            return Err(format!("invalid AirPlay sample rate {sample_rate}"));
        }
        Ok(SinkConfig {
            channels: CHANNELS,
            sample_rate,
        })
    }

    fn open(
        &mut self,
        desired_sample_rate: Option<u32>,
        make_cb: DataCallbackFactory,
    ) -> Result<SinkConfig, String> {
        let config = self.probe_config(desired_sample_rate)?;
        let format = Shared(format_description(config.sample_rate)?);
        let start = Arc::new(Barrier::new(2));
        let wait_for_start = start.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let pump_stop = stop.clone();
        let callback = make_cb(config);
        let (freeze, freeze_requests) = mpsc::channel();
        let playing = self.playing.clone();
        let drained = self.drained.clone();
        let latency_micros = self.latency_micros.clone();
        let audible_gapless = self.audible_gapless.clone();
        let gapless_tail_latency_micros = self.gapless_tail_latency_micros.clone();
        let context = self.context.clone();
        let route = self.route.clone();
        let link = self.link.clone();
        let join = std::thread::Builder::new()
            .name("kopuz-airplay".to_string())
            .spawn(move || {
                // Keep the new renderer off the shared output context until the old pump is gone.
                wait_for_start.wait();
                autoreleasepool(|_| {
                    // SAFETY: plain allocations of public AVFoundation classes.
                    let renderer = unsafe { AVSampleBufferAudioRenderer::new() };
                    let synchronizer = unsafe { AVSampleBufferRenderSynchronizer::new() };
                    {
                        let context = context
                            .context
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner);
                        // SAFETY: `AirPlayContext::open` checked the private setter.
                        let _: () = unsafe { msg_send![&*renderer, setOutputContext: &*context.0] };
                    }
                    // SAFETY: the renderer conforms to AVQueuedSampleBufferRendering.
                    unsafe { synchronizer.addRenderer(ProtocolObject::from_ref(&*renderer)) };
                    PumpState {
                        renderer: Shared(renderer),
                        synchronizer: Shared(synchronizer),
                        format,
                        callback,
                        rate: config.sample_rate,
                        stop: pump_stop,
                        freeze_requests,
                        playing,
                        drained,
                        latency_micros,
                        audible_gapless,
                        gapless_tail_latency_micros,
                        context,
                        route,
                        link,
                    }
                    .run();
                });
            })
            .map_err(|error| error.to_string())?;

        self.stop_pump();
        self.playing.store(true, Ordering::Release);
        self.drained.store(true, Ordering::Relaxed);
        self.latency_micros.store(0, Ordering::Relaxed);
        *self
            .audible_gapless
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        self.gapless_tail_latency_micros
            .store(u64::MAX, Ordering::Relaxed);
        self.pump = Some(Pump { stop, freeze, join });
        self.config = Some(config);
        start.wait();
        Ok(config)
    }

    fn config(&self) -> Option<SinkConfig> {
        self.config
    }

    fn output_latency_micros(&self) -> Arc<AtomicU64> {
        self.latency_micros.clone()
    }

    fn play(&mut self) -> Result<(), String> {
        self.playing.store(true, Ordering::Release);
        Ok(())
    }

    fn pause(&mut self) {
        self.playing.store(false, Ordering::Release);
    }

    fn freeze_for_move(&mut self) -> FreezeResult {
        self.playing.store(false, Ordering::Release);
        let confirmed = self.pump.as_ref().is_some_and(|pump| {
            let (frozen, wait) = mpsc::channel();
            pump.freeze.send(frozen).is_ok() && wait.recv().is_ok()
        });
        let latency = Duration::from_micros(self.latency_micros.load(Ordering::Acquire));
        if confirmed {
            FreezeResult::Confirmed(latency)
        } else {
            FreezeResult::Stopped(latency)
        }
    }

    fn output_drained(&self) -> Option<bool> {
        Some(self.drained.load(Ordering::Acquire))
    }

    fn confirms_gapless_advance(&self) -> bool {
        true
    }

    fn audible_gapless_token(&self) -> Option<u64> {
        *self
            .audible_gapless
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn gapless_tail_latency_micros(&self) -> Option<Arc<AtomicU64>> {
        Some(self.gapless_tail_latency_micros.clone())
    }

    fn close(&mut self) {
        self.stop_pump();
        self.config = None;
    }

    fn route(&self) -> Option<OutputRoute> {
        self.route.lock().ok().map(|route| route.output.clone())
    }
}

fn format_description(sample_rate: u32) -> Result<CFRetained<CMFormatDescription>, String> {
    let bytes = (CHANNELS * std::mem::size_of::<f32>()) as u32;
    let asbd = AudioStreamBasicDescription {
        mSampleRate: f64::from(sample_rate),
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
        mBytesPerPacket: bytes,
        mFramesPerPacket: 1,
        mBytesPerFrame: bytes,
        mChannelsPerFrame: CHANNELS as u32,
        mBitsPerChannel: 32,
        mReserved: 0,
    };
    let mut out: *const CMFormatDescription = std::ptr::null();
    // SAFETY: `asbd` and `out` outlive the call; no layout, cookie or extensions.
    let status = unsafe {
        CMAudioFormatDescriptionCreate(
            None,
            std::ptr::NonNull::from(&asbd),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            None,
            std::ptr::NonNull::from(&mut out),
        )
    };
    let out = std::ptr::NonNull::new(out.cast_mut())
        .filter(|_| status == 0)
        .ok_or_else(|| format!("audio format description failed ({status})"))?;
    // SAFETY: a Create function hands over one retain.
    Ok(unsafe { CFRetained::from_raw(out) })
}

struct PumpState {
    renderer: Shared<Retained<AVSampleBufferAudioRenderer>>,
    synchronizer: Shared<Retained<AVSampleBufferRenderSynchronizer>>,
    format: Shared<CFRetained<CMFormatDescription>>,
    callback: DataCallback,
    rate: u32,
    stop: Arc<AtomicBool>,
    freeze_requests: Receiver<Sender<()>>,
    playing: Arc<AtomicBool>,
    drained: Arc<AtomicBool>,
    latency_micros: Arc<AtomicU64>,
    audible_gapless: Arc<Mutex<Option<u64>>>,
    gapless_tail_latency_micros: Arc<AtomicU64>,
    context: Arc<AirPlayContext>,
    route: Arc<Mutex<ContextRoute>>,
    link: TargetLink,
}

struct SubmittedPcm {
    start: i64,
    samples: Vec<f32>,
    gapless_token: Option<u64>,
}

impl SubmittedPcm {
    fn end(&self) -> i64 {
        self.start + (self.samples.len() / CHANNELS) as i64
    }

    fn samples_from(&self, frame: i64) -> (i64, &[f32]) {
        let start = self.start.max(frame);
        let offset = (start - self.start) as usize * CHANNELS;
        (start, &self.samples[offset..])
    }
}

struct GaplessBoundary {
    token: u64,
    outgoing_end: i64,
    incoming_start: Option<i64>,
}

#[derive(Default)]
struct Timeline {
    enqueued: i64,
    audio_end: i64,
    evicted_through: i64,
    gapless: Option<GaplessBoundary>,
    // Retain a short window behind the clock as well as everything ahead of it.
    // AVFoundation can deliver a flush notification after the timebase has moved on.
    pcm: VecDeque<SubmittedPcm>,
}

impl Timeline {
    fn discard_played_history(&mut self, before: i64) {
        while self.pcm.front().is_some_and(|block| block.end() <= before) {
            if let Some(block) = self.pcm.pop_front() {
                self.evicted_through = block.end();
            }
        }
    }

    fn recover(&mut self, frame: i64) -> bool {
        if frame < self.evicted_through {
            return false;
        }
        self.enqueued = frame;
        if let Some(gapless) = &mut self.gapless {
            gapless.incoming_start = None;
        }
        true
    }

    fn discard_successor(
        &mut self,
        token: u64,
        audible_frame: impl FnOnce() -> i64,
    ) -> Option<i64> {
        if self
            .gapless
            .as_ref()
            .is_some_and(|gapless| gapless.token == token)
        {
            self.gapless = None;
        }
        let first = self
            .pcm
            .iter()
            .position(|pcm| pcm.gapless_token == Some(token))?;
        let boundary = self.pcm[first].start;
        self.pcm.truncate(first);
        self.audio_end = self.pcm.back().map_or(boundary, SubmittedPcm::end);
        let restart = audible_frame()
            .min(self.audio_end)
            .max(self.evicted_through);
        self.enqueued = restart;
        Some(restart)
    }

    fn mark_outgoing_end(&mut self, token: u64) {
        if self
            .gapless
            .as_ref()
            .is_none_or(|pending| pending.token != token)
        {
            self.gapless = Some(GaplessBoundary {
                token,
                outgoing_end: self.audio_end,
                incoming_start: None,
            });
        }
    }

    fn mark_enqueued(&mut self, start: i64, end: i64, token: Option<u64>) {
        self.enqueued = end;
        if let Some(gapless) = &mut self.gapless
            && token == Some(gapless.token)
        {
            gapless.incoming_start.get_or_insert(start);
        }
    }

    fn audible_token(&self, heard: f64) -> Option<u64> {
        let gapless = self.gapless.as_ref()?;
        (heard >= gapless.incoming_start? as f64).then_some(gapless.token)
    }

    fn unplayed_micros(&self, heard: f64, through: i64, rate: f64) -> u64 {
        let frames: f64 = self
            .pcm
            .iter()
            .map(|block| {
                let from = (block.start as f64).max(heard);
                (block.end().min(through) as f64 - from).max(0.0)
            })
            .sum();
        (frames / rate * 1_000_000.0) as u64
    }
}

struct FlushNotice {
    generation: i64,
    frame: Option<i64>,
}

impl FlushNotice {
    fn restart(self, generation: i64, audio_end: i64, last_heard: i64) -> Option<i64> {
        if self.generation != generation {
            return None;
        }
        let frame = self.frame.unwrap_or(last_heard.min(audio_end));
        (generation <= frame && frame <= audio_end).then_some(frame)
    }
}

enum PumpStep {
    Fed,
    Wait,
    Stop,
}

impl PumpState {
    fn run(mut self) {
        let renderer = &*self.renderer.0;
        let synchronizer = &*self.synchronizer.0;
        let mut samples = vec![0.0f32; CHUNK * CHANNELS];
        let mut timeline = Timeline::default();
        let mut announced = None;
        let mut start_at = 0;
        let mut started = false;
        let mut running = false;
        let mut polled: Option<Instant> = None;
        let mut last_heard: f64 = 0.0;
        let rate = f64::from(self.rate);
        let preroll = (PREROLL.as_secs_f64() * rate) as i64;
        let lead = LEAD.as_secs_f64() * rate;

        let center = NSNotificationCenter::defaultCenter();
        let auto_flushed = Arc::new(Mutex::new(None::<FlushNotice>));
        let generation = Arc::new(AtomicI64::new(0));
        let observer_generation = generation.clone();
        let flush_request = auto_flushed.clone();
        let on_flush = RcBlock::new(move |notification: std::ptr::NonNull<NSNotification>| {
            let generation = observer_generation.load(Ordering::Acquire);
            // SAFETY: Foundation delivers a live notification to the registered observer.
            let notification = unsafe { notification.as_ref() };
            // SAFETY: the published key's value is an NSValue wrapping a CMTime.
            let frame = unsafe {
                notification
                    .userInfo()
                    .and_then(|info| info.objectForKey(AVSampleBufferAudioRendererFlushTimeKey))
                    .and_then(|value| value.downcast::<NSValue>().ok())
                    .map(|value| value.CMTimeValue().seconds() * rate)
                    .filter(|frame| frame.is_finite() && *frame >= 0.0)
                    .map(|frame| frame.round() as i64)
            };
            let mut pending = flush_request.lock().unwrap_or_else(PoisonError::into_inner);
            match pending.as_mut() {
                Some(old) if old.generation > generation => {}
                Some(old) if old.generation == generation => {
                    old.frame = old.frame.into_iter().chain(frame).min();
                }
                _ => *pending = Some(FlushNotice { generation, frame }),
            }
        });
        // SAFETY: the observer is scoped to this renderer. Its block shares only a mutex.
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(AVSampleBufferAudioRendererWasFlushedAutomaticallyNotification),
                Some(renderer),
                None,
                &on_flush,
            )
        };

        while !self.stop.load(Ordering::Relaxed) {
            let step = autoreleasepool(|_| {
                let frozen = self.freeze_requests.try_recv().ok();
                let wanted = frozen.is_none() && self.playing.load(Ordering::Acquire);
                if started && running && !wanted {
                    // SAFETY: the pump owns all calls to this synchronizer.
                    unsafe { synchronizer.setRate(0.0) };
                    running = false;
                }
                let mut heard = if started {
                    // SAFETY: the pump owns all calls to this synchronizer.
                    (unsafe { synchronizer.currentTime().seconds() } * rate).max(start_at as f64)
                } else {
                    start_at as f64
                };

                let flush = auto_flushed
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .take()
                    .and_then(|notice| {
                        notice.restart(
                            generation.load(Ordering::Relaxed),
                            timeline.audio_end,
                            last_heard.floor() as i64,
                        )
                    });
                if let Some(restart) = flush {
                    // Flush again on the pump so an enqueue racing the notification is removed.
                    if !timeline.recover(restart) {
                        self.link
                            .lost("the AirPlay renderer discarded audio outside its replay buffer");
                        return PumpStep::Stop;
                    }
                    // SAFETY: the pump owns the renderer and synchronizer.
                    unsafe {
                        synchronizer.setRate_time(0.0, CMTime::new(restart, self.rate as i32));
                        renderer.flush();
                    }
                    start_at = restart;
                    heard = restart as f64;
                    started = false;
                    running = false;
                }

                last_heard = heard;
                timeline.discard_played_history((heard - lead).floor() as i64);
                self.latency_micros.store(
                    timeline.unplayed_micros(heard, i64::MAX, rate),
                    Ordering::Release,
                );
                if let Some(gapless) = &timeline.gapless
                    && announced != Some(gapless.token)
                {
                    self.gapless_tail_latency_micros.store(
                        timeline.unplayed_micros(heard, gapless.outgoing_end, rate),
                        Ordering::Release,
                    );
                    if started
                        && let Some(token) = timeline.audible_token(heard)
                        && announced != Some(token)
                    {
                        announced = Some(token);
                        self.gapless_tail_latency_micros
                            .store(u64::MAX, Ordering::Release);
                        *self
                            .audible_gapless
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner) = announced;
                        self.link.gapless_boundary_reached();
                    }
                }
                if let Some(frozen) = frozen {
                    // The actor reads the token and the audible position from this final clock sample.
                    let _ = frozen.send(());
                }
                self.drained
                    .store(heard >= timeline.audio_end as f64, Ordering::Release);

                if polled.is_none_or(|at| at.elapsed() >= SPEAKER_POLL) {
                    polled = Some(Instant::now());
                    let route = self.context.resolve_route();
                    let (moved, gone) = self.route.lock().map_or((false, false), |mut held| {
                        let moved = *held != route;
                        let gone = held.lost_selection(&route);
                        *held = route;
                        (moved, gone)
                    });
                    if gone {
                        self.link.lost("the AirPlay speaker went away");
                        return PumpStep::Stop;
                    }
                    if moved {
                        self.link.rerouted();
                    }
                }
                // SAFETY: the pump owns all calls to this renderer.
                let ready = unsafe {
                    if renderer.status() == AVQueuedSampleBufferRenderingStatus::Failed {
                        self.link.lost("the AirPlay renderer failed");
                        return PumpStep::Stop;
                    }
                    renderer.isReadyForMoreMediaData()
                };
                let feed = wanted && ready && (timeline.enqueued as f64 - heard) < lead;
                let recovering = timeline.enqueued < timeline.audio_end;
                let block = if feed && !recovering {
                    // The actor must not observe decoded EOF with a stale drained flag.
                    self.drained.store(false, Ordering::Relaxed);
                    (self.callback)(&mut samples)
                } else {
                    // Service seeks and stops even while paused or replaying existing PCM.
                    (self.callback)(&mut [])
                };
                if block.flush {
                    // Use disjoint timestamp ranges so even a late notification from the
                    // old ring cannot match PCM from the new seek or load.
                    let next = timeline.audio_end.max(heard.ceil() as i64) + 1;
                    // SAFETY: the pump owns the renderer and synchronizer.
                    unsafe {
                        synchronizer.setRate_time(0.0, CMTime::new(next, self.rate as i32));
                        renderer.flush();
                    }
                    generation.store(next, Ordering::Release);
                    *auto_flushed.lock().unwrap_or_else(PoisonError::into_inner) = None;
                    timeline = Timeline {
                        enqueued: next,
                        audio_end: next,
                        evicted_through: next,
                        ..Timeline::default()
                    };
                    announced = None;
                    *self
                        .audible_gapless
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner) = None;
                    self.gapless_tail_latency_micros
                        .store(u64::MAX, Ordering::Relaxed);
                    self.latency_micros.store(0, Ordering::Relaxed);
                    start_at = next;
                    heard = next as f64;
                    last_heard = heard;
                    started = false;
                    running = false;
                }

                let mut replay_cancelled_tail = false;
                if !block.flush
                    && let Some(token) = block.cancelled_gapless
                {
                    if let Some(restart) = timeline.discard_successor(token, || {
                        if !started {
                            return start_at;
                        }
                        // SAFETY: the pump owns the synchronizer. Stop the clock
                        // before measuring the part of A that still needs to play.
                        unsafe {
                            synchronizer.setRate(0.0);
                            (synchronizer.currentTime().seconds() * rate).floor() as i64
                        }
                    }) {
                        // A full renderer flush can be required to remove B. Re-submit
                        // only the unheard part of A from the retained PCM.
                        // SAFETY: the pump owns the renderer and synchronizer.
                        unsafe {
                            synchronizer.setRate_time(0.0, CMTime::new(restart, self.rate as i32));
                            renderer.flush();
                        }
                        start_at = restart;
                        heard = restart as f64;
                        last_heard = heard;
                        started = false;
                        running = false;
                        replay_cancelled_tail = true;
                    }
                    if announced == Some(token) {
                        announced = None;
                        *self
                            .audible_gapless
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner) = None;
                    }
                    self.gapless_tail_latency_micros
                        .store(u64::MAX, Ordering::Release);
                }

                let mut fed = false;
                if feed && recovering && !block.flush && !replay_cancelled_tail {
                    let Some(previous) = timeline
                        .pcm
                        .iter()
                        .find(|pcm| pcm.end() > timeline.enqueued)
                    else {
                        self.link
                            .lost("the AirPlay renderer could not restore discarded audio");
                        return PumpStep::Stop;
                    };
                    let (start, pcm) = previous.samples_from(timeline.enqueued);
                    if let Err(error) = enqueue(renderer, &self.format.0, start, pcm, self.rate) {
                        self.link.lost(error);
                        return PumpStep::Stop;
                    }
                    timeline.mark_enqueued(start, previous.end(), previous.gapless_token);
                    fed = true;
                } else if block.samples >= CHANNELS {
                    let frames = block.samples / CHANNELS;
                    let pcm = &samples[..frames * CHANNELS];
                    // Once running, resume at the playhead if the decoder has fallen behind.
                    let start = if replay_cancelled_tail {
                        timeline.audio_end
                    } else if started {
                        timeline.enqueued.max(heard.ceil() as i64)
                    } else {
                        timeline.enqueued
                    };
                    let submitted = SubmittedPcm {
                        start,
                        samples: pcm.to_vec(),
                        gapless_token: block.gapless_pcm,
                    };
                    if !replay_cancelled_tail {
                        if let Err(error) = enqueue(renderer, &self.format.0, start, pcm, self.rate)
                        {
                            self.link.lost(error);
                            return PumpStep::Stop;
                        }
                        timeline.mark_enqueued(start, submitted.end(), submitted.gapless_token);
                        fed = true;
                    }
                    timeline.audio_end = submitted.end();
                    timeline.pcm.push_back(submitted);
                }
                if let Some(token) = block.gapless_boundary {
                    timeline.mark_outgoing_end(token);
                    self.gapless_tail_latency_micros.store(
                        timeline.unplayed_micros(heard, timeline.audio_end, rate),
                        Ordering::Release,
                    );
                }
                let submitted = timeline.enqueued - start_at;
                let short_clip = block.eof
                    || block.gapless_boundary.is_some()
                    || (recovering && timeline.enqueued == timeline.audio_end);
                if wanted && started && !running {
                    // Apply any ring replacement before resuming the old clock.
                    // SAFETY: the pump owns the synchronizer.
                    unsafe { synchronizer.setRate(1.0) };
                    running = true;
                } else if wanted
                    && !started
                    && submitted > 0
                    && (submitted >= preroll || short_clip)
                {
                    // SAFETY: the pump owns the synchronizer.
                    unsafe {
                        synchronizer.setRate_time(1.0, CMTime::new(start_at, self.rate as i32))
                    };
                    started = true;
                    running = true;
                }
                if fed { PumpStep::Fed } else { PumpStep::Wait }
            });
            match step {
                PumpStep::Fed => {}
                PumpStep::Wait => std::thread::sleep(Duration::from_millis(5)),
                PumpStep::Stop => break,
            }
        }

        // SAFETY: the pump is the last user of the renderer and synchronizer.
        unsafe {
            center.removeObserver(observer.as_ref());
            synchronizer.setRate(0.0);
            renderer.flush();
        }
    }
}

fn enqueue(
    renderer: &AVSampleBufferAudioRenderer,
    format: &CMFormatDescription,
    start: i64,
    samples: &[f32],
    rate: u32,
) -> Result<(), String> {
    let buffer = sample_buffer(samples, format, start, rate)?;
    // SAFETY: the pump owns the renderer and the buffer matches its format.
    unsafe { renderer.enqueueSampleBuffer(&buffer) };
    Ok(())
}

fn sample_buffer(
    samples: &[f32],
    format: &CMFormatDescription,
    at_frame: i64,
    rate: u32,
) -> Result<CFRetained<CMSampleBuffer>, String> {
    let bytes = std::mem::size_of_val(samples);
    let mut block: *mut CMBlockBuffer = std::ptr::null_mut();
    // SAFETY: CoreMedia allocates `bytes` itself; `block` outlives the call.
    let status = unsafe {
        CMBlockBuffer::create_with_memory_block(
            None,
            std::ptr::null_mut(),
            bytes,
            None,
            std::ptr::null(),
            0,
            bytes,
            kCMBlockBufferAssureMemoryNowFlag,
            std::ptr::NonNull::from(&mut block),
        )
    };
    let block = std::ptr::NonNull::new(block)
        .filter(|_| status == 0)
        .ok_or_else(|| format!("audio block buffer failed ({status})"))?;
    // SAFETY: a Create function hands over one retain.
    let block = unsafe { CFRetained::from_raw(block) };
    // SAFETY: the block holds exactly `bytes`, and `samples` is that long.
    let status = unsafe {
        CMBlockBuffer::replace_data_bytes(std::ptr::NonNull::from(samples).cast(), &block, 0, bytes)
    };
    if status != 0 {
        return Err(format!("audio block copy failed ({status})"));
    }
    let mut out: *mut CMSampleBuffer = std::ptr::null_mut();
    // SAFETY: LPCM needs no packet descriptions; `out` outlives the call.
    let status = unsafe {
        CMAudioSampleBufferCreateReadyWithPacketDescriptions(
            None,
            &block,
            format,
            (samples.len() / CHANNELS) as isize,
            CMTime::new(at_frame, rate as i32),
            std::ptr::null(),
            std::ptr::NonNull::from(&mut out),
        )
    };
    let out = std::ptr::NonNull::new(out)
        .filter(|_| status == 0)
        .ok_or_else(|| format!("audio sample buffer failed ({status})"))?;
    // SAFETY: as above.
    Ok(unsafe { CFRetained::from_raw(out) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::runtime::NSObject;

    fn resolve(speakers: &[Speaker], name: &str, kind: OutputKind) -> ContextRoute {
        context_route(
            "airplay:context".into(),
            speakers,
            Some(OutputRoute {
                id: format!("coreaudio:{name}"),
                name: name.into(),
                kind,
                system_default: true,
            }),
        )
    }

    fn speaker(name: &str, uid: &str) -> Speaker {
        Speaker {
            name: name.into(),
            uid: Some(uid.into()),
        }
    }

    #[test]
    fn a_late_flush_cannot_reset_pcm_after_a_seek() {
        let old = super::FlushNotice {
            generation: 0,
            frame: Some(1_000),
        };
        assert_eq!(old.restart(2_000, 3_000, 2_500), None);
        let late = super::FlushNotice {
            generation: 2_000,
            frame: Some(1_000),
        };
        assert_eq!(late.restart(2_000, 3_000, 2_500), None);
        let fresh = super::FlushNotice {
            generation: 2_000,
            frame: Some(2_500),
        };
        assert_eq!(fresh.restart(2_000, 3_000, 2_600), Some(2_500));
    }

    #[test]
    fn cancelling_a_successor_preserves_the_unheard_outgoing_pcm() {
        let outgoing = SubmittedPcm {
            start: 0,
            samples: vec![0.1; 100 * CHANNELS],
            gapless_token: None,
        };
        let mut clock = Timeline {
            enqueued: outgoing.end(),
            audio_end: outgoing.end(),
            pcm: [outgoing].into(),
            ..Timeline::default()
        };
        clock.mark_outgoing_end(2);
        assert_eq!(clock.discard_successor(2, || 50), None);
        assert_eq!(clock.enqueued, 100);

        clock.mark_outgoing_end(3);
        clock.pcm.push_back(SubmittedPcm {
            start: 100,
            samples: vec![0.2; 100 * CHANNELS],
            gapless_token: Some(3),
        });
        clock.mark_enqueued(100, 200, Some(3));
        clock.audio_end = 200;
        assert_eq!(clock.discard_successor(3, || 50), Some(50));
        assert_eq!(clock.audio_end, 100);
        assert_eq!(clock.pcm.len(), 1);
        assert_eq!(clock.pcm[0].samples_from(50).1, [0.1; 50 * CHANNELS]);
    }

    #[test]
    fn auto_flush_keeps_the_unheard_eof_pcm_until_it_can_be_replayed() {
        let mut clock = Timeline {
            enqueued: 96_000,
            audio_end: 96_000,
            pcm: [SubmittedPcm {
                start: 48_000,
                samples: vec![0.1; 48_000 * CHANNELS],
                gapless_token: None,
            }]
            .into(),
            ..Timeline::default()
        };
        assert!(clock.recover(72_000));
        assert_eq!(clock.enqueued, 72_000);
        assert_eq!(clock.audio_end, 96_000);
        assert_eq!(clock.unplayed_micros(72_000.0, i64::MAX, 48_000.0), 500_000);
        let (start, remaining) = clock.pcm[0].samples_from(clock.enqueued);
        assert_eq!(start, 72_000);
        assert_eq!(remaining.len(), 24_000 * CHANNELS);
        clock.mark_enqueued(start, 96_000, None);
        clock.discard_played_history(96_000);
        assert!(
            !clock.recover(72_000),
            "discarded history requires an interruption"
        );
    }

    #[test]
    fn a_gapless_token_waits_for_the_first_audible_pcm_even_after_a_flush() {
        let mut clock = Timeline {
            enqueued: 48_000,
            audio_end: 48_000,
            ..Timeline::default()
        };
        clock.mark_outgoing_end(2);
        assert_eq!(clock.audible_token(58_000.0), None);
        clock.mark_enqueued(60_000, 61_024, Some(2));
        clock.audio_end = 61_024;
        clock.mark_outgoing_end(2);
        assert_eq!(clock.gapless.as_ref().unwrap().outgoing_end, 48_000);
        assert_eq!(clock.audible_token(59_999.0), None);
        assert_eq!(clock.audible_token(60_000.0), Some(2));

        assert!(clock.recover(56_000));
        assert_eq!(clock.audible_token(60_001.0), None);
        clock.mark_enqueued(60_000, 61_024, Some(2));
        assert_eq!(clock.audible_token(60_000.0), Some(2));
    }

    #[test]
    fn similarly_named_outputs_are_compared_by_id() {
        let local = resolve(
            &[speaker("Other label", "Living Room")],
            "Living Room",
            OutputKind::Wired,
        );
        let selected = resolve(
            &[speaker("Living Room", "speaker:living-room")],
            "Living Room",
            OutputKind::Wired,
        );
        assert!(selected.selected_speakers);
        assert!(!local.selected_speakers);
    }

    #[test]
    fn the_route_follows_the_local_default_until_a_speaker_is_chosen() {
        let built_in = resolve(&[], "Mac Speakers", OutputKind::BuiltIn);
        let headphones = resolve(&[], "Headphones", OutputKind::Wired);
        assert_eq!(built_in.output.name, "Mac Speakers");
        assert_eq!(headphones.output.name, "Headphones");
        assert_ne!(built_in.output, headphones.output);
        let away = resolve(
            &[speaker("Kitchen", "speaker:kitchen")],
            "Headphones",
            OutputKind::Wired,
        );
        assert_eq!(away.output.name, "Kitchen");
        assert_eq!(away.output.kind, OutputKind::AirPlay);
    }

    #[test]
    fn losing_a_selected_speaker_counts_even_if_the_default_is_airplay() {
        let at_home = resolve(&[], "Bedroom", OutputKind::AirPlay);
        let away = resolve(
            &[speaker("Kitchen", "speaker:kitchen")],
            "Bedroom",
            OutputKind::AirPlay,
        );
        assert_eq!(at_home.output.kind, away.output.kind);
        assert!(away.lost_selection(&at_home));
        assert!(!at_home.lost_selection(&at_home));
        assert!(!at_home.lost_selection(&away));
        assert!(!away.lost_selection(&away));
    }

    #[test]
    fn a_failed_reopen_keeps_the_existing_pump_and_config() {
        let context = Arc::new(AirPlayContext {
            // An invalid format must fail before touching the routing context.
            context: Mutex::new(Shared(NSObject::new().into_super())),
            id: "untouched".into(),
        });
        let (events, _receiver) = std::sync::mpsc::channel();
        let config = SinkConfig {
            sample_rate: 48_000,
            channels: CHANNELS,
        };
        let stop = Arc::new(AtomicBool::new(false));
        let pump_stop = stop.clone();
        let join = std::thread::spawn(move || {
            while !pump_stop.load(Ordering::Relaxed) {
                std::thread::park_timeout(Duration::from_millis(5));
            }
        });
        let mut sink = AirPlaySink {
            context,
            link: TargetLink::new(1, events),
            config: Some(config),
            pump: Some(Pump {
                stop: stop.clone(),
                freeze: std::sync::mpsc::channel().0,
                join,
            }),
            playing: Arc::new(AtomicBool::new(true)),
            drained: Arc::new(AtomicBool::new(false)),
            latency_micros: Arc::new(AtomicU64::new(10)),
            audible_gapless: Arc::default(),
            gapless_tail_latency_micros: Arc::new(AtomicU64::new(u64::MAX)),
            route: Arc::new(Mutex::new(resolve(
                &[],
                "Mac Speakers",
                OutputKind::BuiltIn,
            ))),
        };

        assert!(
            sink.open(Some(0), Box::new(|_| panic!("invalid format")))
                .is_err()
        );
        assert!(!stop.load(Ordering::Relaxed));
        assert_eq!(sink.config(), Some(config));
        assert_eq!(sink.output_latency_micros().load(Ordering::Relaxed), 10);
    }
}
