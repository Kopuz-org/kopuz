//! The engine's output, streamed to a Cast receiver.

use std::collections::VecDeque;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use player::engine::{
    AudioSink, CallbackOutput, DataCallback, DataCallbackFactory, FreezeResult, NowPlaying,
    SinkConfig, TargetLink,
};
use player::{OutputKind, OutputRoute};
use tokio::sync::{broadcast, mpsc};

use crate::auth::Trust;
use crate::discovery::Device;
use crate::message::Metadata;
use crate::session::{Report, Request, Requests, Restart, Session, Timing};
use crate::stream::{self, CHANNELS, Packet, Paths, RATE, Readers, Stream};

/// 20 ms of audio per chunk.
const CHUNK_FRAMES: usize = RATE as usize / 50;
const SAMPLES_PER_FRAME: usize = CHANNELS as usize;
const BYTES_PER_FRAME: usize = SAMPLES_PER_FRAME * 2;
/// How far behind the receiver plays until it reports its position: its buffer for a progressive stream.
const LATENCY_GUESS: Duration = Duration::from_secs(3);
/// Engine audio a primer leaves in the engine's ring. Its decoder naps up to 100 ms while the
/// ring is full, so a primer that empties the ring leaves the real-time pulls short.
const REFILL: Duration = Duration::from_millis(500);
/// What the stream keeps of the audio it sent, to hand a reloaded stream what the receiver
/// had not played yet.
const SENT_KEPT: Duration = Duration::from_secs(10);
/// How long a pull cut short at a gapless boundary waits for the engine to admit the next
/// track before the rest of the chunk goes out as silence.
const ADMIT_WAIT: Duration = Duration::from_millis(10);
/// How long a freeze waits for the feeder to stop.
const FREEZE_WAIT: Duration = Duration::from_secs(1);

/// The address, with its interface for a link-local one, this machine has on the route to
/// `to`. Connecting a UDP socket sends nothing.
fn local_address(to: SocketAddr) -> std::io::Result<SocketAddr> {
    let unspecified: IpAddr = match to {
        SocketAddr::V4(_) => [0, 0, 0, 0].into(),
        SocketAddr::V6(_) => [0u16; 8].into(),
    };
    let socket = UdpSocket::bind(SocketAddr::new(unspecified, 0))?;
    socket.connect(to)?;
    let mut local = socket.local_addr()?;
    local.set_port(0);
    Ok(local)
}

fn frames(duration: Duration) -> usize {
    (duration.as_secs_f64() * f64::from(RATE)) as usize
}

fn duration_of(frames: u64) -> Duration {
    Duration::from_secs_f64(frames as f64 / f64::from(RATE))
}

/// The most engine audio a flushed stream starts with ahead of real time, from an engine
/// whose ring holds `ring`.
fn prime_max(ring: Duration) -> Duration {
    ring.saturating_sub(REFILL)
}

/// How a stream that starts over begins, ahead of real time.
enum Prime {
    /// Up to this many frames of engine audio.
    Engine(usize),
    /// Up to this many frames of what was sent last, which the receiver had not played.
    Replay(usize),
}

/// A [`Prime`] waiting for the receiver to open the new stream.
enum Primed {
    Engine(usize),
    Replay(Vec<u8>),
}

struct Restarting {
    generation: u64,
    prime: Prime,
    /// The newest reload request this restart answers.
    covers: u64,
}

struct Feed {
    callback: Mutex<Option<DataCallback>>,
    /// The player paused: the receiver holds, so the stream sends nothing at all.
    paused: AtomicBool,
    /// Armed once `Session::start()` finishes TLS, auth and receiver app launch.
    started: AtomicBool,
    stop: AtomicBool,
    restart: Mutex<Option<Restarting>>,
    /// Engine audio went into the stream since it last started, so a flush has something to drop.
    dirty: AtomicBool,
    requests: Requests,
    /// Numbers reload requests.
    seq: AtomicU64,
    /// No engine audio is taken until a restart answers this request: it would go into a
    /// stream the receiver is about to drop.
    suspend_until: AtomicU64,
    latency_micros: Arc<AtomicU64>,
    /// A freeze waiting for the feeder, which answers with the audio still unheard.
    freeze: Mutex<Option<std::sync::mpsc::Sender<Duration>>>,
    audible_gapless: Mutex<Option<u64>>,
    gapless_tail_micros: Arc<AtomicU64>,
    link: TargetLink,
}

impl Feed {
    fn reload(&self, flush: bool, metadata: Option<Metadata>, suspend: bool) {
        let seq = self.seq.fetch_add(1, Ordering::SeqCst) + 1;
        if suspend {
            self.suspend_until.fetch_max(seq, Ordering::SeqCst);
        }
        let _ = self.requests.send(Request::Reload {
            flush,
            metadata,
            seq,
        });
    }

    fn set_audible(&self, token: Option<u64>) {
        if let Ok(mut audible) = self.audible_gapless.lock() {
            *audible = token;
        }
    }
}

/// The thread pacing the stream; stopped when dropped.
struct Feeder {
    feed: Arc<Feed>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Feeder {
    fn drop(&mut self) {
        self.feed.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Plays on one receiver from [`CastSink::connect`] until it is dropped. Between an engine
/// close and the next open the stream carries silence: a live stream that stalls makes the
/// receiver give up on it. A pause pauses the receiver, which stops reading.
pub struct CastSink {
    feed: Arc<Feed>,
    feeder: Feeder,
    config: Option<SinkConfig>,
    latency_micros: Arc<AtomicU64>,
    route: OutputRoute,
    paths: Arc<Paths>,
    /// The track the receiver was last told of.
    shown: Option<NowPlaying>,
    // Dropped in this order: the receiver is told to stop before the stream goes.
    session: Session,
    _stream: Stream,
}

impl CastSink {
    pub async fn connect(
        device: &Device,
        link: TargetLink,
        route_id: String,
    ) -> Result<Self, String> {
        let shown = link.now_playing().map(|info| (*info).clone());
        Self::connect_with(
            device,
            link,
            route_id,
            shown,
            &Trust::cast(),
            Timing::default(),
        )
        .await
    }

    pub(crate) async fn connect_with(
        device: &Device,
        link: TargetLink,
        route_id: String,
        shown: Option<NowPlaying>,
        trust: &Trust,
        timing: Timing,
    ) -> Result<Self, String> {
        let local = local_address(device.address).map_err(|error| error.to_string())?;
        let stream = Stream::open(local, device.address.ip())
            .await
            .map_err(|error| error.to_string())?;
        let latency_micros = Arc::new(AtomicU64::new(LATENCY_GUESS.as_micros() as u64));
        let (requests, requested) = mpsc::unbounded_channel();
        let feed = Arc::new(Feed {
            callback: Mutex::new(None),
            paused: AtomicBool::new(false),
            started: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            restart: Mutex::new(None),
            dirty: AtomicBool::new(false),
            requests: requests.clone(),
            seq: AtomicU64::new(0),
            suspend_until: AtomicU64::new(0),
            latency_micros: latency_micros.clone(),
            freeze: Mutex::new(None),
            audible_gapless: Mutex::new(None),
            gapless_tail_micros: Arc::new(AtomicU64::new(u64::MAX)),
            link: link.clone(),
        });
        // Running before the load, so the receiver's first fetch has something to read.
        let feeder = {
            let (fed, chunks, readers) = (feed.clone(), stream.sender(), stream.readers());
            let reader = timing.reader;
            let join = std::thread::Builder::new()
                .name("kopuz-cast-feed".to_string())
                .spawn(move || run_feed(&fed, &chunks, &readers, reader))
                .map_err(|error| error.to_string())?;
            Feeder {
                feed: feed.clone(),
                join: Some(join),
            }
        };
        let paths = stream.paths();
        let metadata = shown.as_ref().map(|info| metadata(&paths, info));
        let restart: Restart = {
            let (paths, feed) = (paths.clone(), feed.clone());
            let (latency, streamed) = (latency_micros.clone(), stream.streamed());
            Box::new(move |flush, covers| {
                let (generation, url) = paths.next_stream();
                streamed.store(0, Ordering::Relaxed);
                let unplayed = Duration::from_micros(latency.load(Ordering::Relaxed));
                let prime = match flush {
                    true => Prime::Engine(frames(unplayed.min(prime_max(player::engine::RING)))),
                    false => Prime::Replay(frames(unplayed)),
                };
                if let Ok(mut restart) = feed.restart.lock() {
                    // A flush the feeder has not taken up yet still drops what came before it.
                    let prime = match (restart.take().map(|restart| restart.prime), prime) {
                        (Some(Prime::Engine(budget)), Prime::Replay(_)) => Prime::Engine(budget),
                        (_, prime) => prime,
                    };
                    *restart = Some(Restarting {
                        generation,
                        prime,
                        covers,
                    });
                }
                url
            })
        };
        let session = Session::start(
            (requests, requested),
            device.address,
            paths.stream_url(),
            stream::CONTENT_TYPE,
            metadata,
            Report {
                streamed: stream.streamed(),
                latency_micros: latency_micros.clone(),
                link,
            },
            restart,
            trust,
            timing,
        )
        .await?;
        feed.started.store(true, Ordering::Release);
        Ok(Self {
            feed,
            feeder,
            config: None,
            latency_micros,
            route: OutputRoute {
                id: route_id,
                name: device.name.clone(),
                kind: OutputKind::Cast,
                system_default: false,
            },
            paths,
            shown,
            session,
            _stream: stream,
        })
    }
}

fn metadata(paths: &Paths, info: &NowPlaying) -> Metadata {
    Metadata {
        title: info.title.clone(),
        artist: info.artist.clone(),
        album: info.album.clone(),
        image: info
            .artwork
            .as_ref()
            .and_then(|artwork| paths.artwork_url(artwork)),
    }
}

/// The 16-bit PCM last sent, up to [`SENT_KEPT`] of it, from stream frame `start` on.
#[derive(Default)]
struct Sent {
    start: u64,
    pcm: VecDeque<u8>,
}

impl Sent {
    fn end(&self) -> u64 {
        self.start + (self.pcm.len() / BYTES_PER_FRAME) as u64
    }

    fn push(&mut self, at: u64, pcm: &[u8]) {
        if at != self.end() {
            self.start = at;
            self.pcm.clear();
        }
        self.pcm.extend(pcm);
        let kept = frames(SENT_KEPT) * BYTES_PER_FRAME;
        if self.pcm.len() > kept {
            let dropped = self.pcm.len() - kept;
            self.pcm.drain(..dropped);
            self.start += (dropped / BYTES_PER_FRAME) as u64;
        }
    }

    /// Frames `from` to `to`, as far as they are kept.
    fn range(&self, from: u64, to: u64) -> Vec<u8> {
        let byte = |frame: u64| (frame.clamp(self.start, self.end()) - self.start) as usize;
        let (from, to) = (byte(from) * BYTES_PER_FRAME, byte(to) * BYTES_PER_FRAME);
        self.pcm.range(from..to.max(from)).copied().collect()
    }

    fn truncate(&mut self, to: u64) {
        let keep = to.clamp(self.start, self.end()) - self.start;
        self.pcm.truncate(keep as usize * BYTES_PER_FRAME);
    }
}

/// Where a buffered gapless handoff sits in the stream.
struct Boundary {
    token: u64,
    /// The frame after the outgoing track's last.
    outgoing_end: u64,
    /// The incoming track's first frame, once it was taken.
    incoming_start: Option<u64>,
}

/// The feeder's state. Frames are counted along the stream as the receiver hears it: a
/// replay into a reloaded stream sends frames already counted again, and does not move it on.
struct Pump<'a> {
    feed: &'a Feed,
    chunks: &'a broadcast::Sender<Packet>,
    generation: u64,
    /// The newest reload request a restart answered.
    answered: u64,
    /// The frame after the last one taken from the engine.
    cursor: u64,
    /// The frame after the last one the current stream carries.
    stream_end: u64,
    sent: Sent,
    /// Taken from the engine and not sent yet, ending at `cursor`.
    batch: Vec<u8>,
    batch_engine: bool,
    primed: Option<Primed>,
    /// A cancelled gapless successor already went out from this frame on; the reload replays
    /// only what comes before it.
    cut: Option<u64>,
    gapless: Option<Boundary>,
    announced: Option<u64>,
}

impl<'a> Pump<'a> {
    fn new(feed: &'a Feed, chunks: &'a broadcast::Sender<Packet>) -> Self {
        Self {
            feed,
            chunks,
            generation: 0,
            answered: 0,
            cursor: 0,
            stream_end: 0,
            sent: Sent::default(),
            batch: Vec::new(),
            batch_engine: false,
            primed: None,
            cut: None,
            gapless: None,
            announced: None,
        }
    }

    fn suspended(&self) -> bool {
        self.feed.suspend_until.load(Ordering::SeqCst) > self.answered
    }

    fn batch_frames(&self) -> u64 {
        (self.batch.len() / BYTES_PER_FRAME) as u64
    }

    fn latency_frames(&self) -> u64 {
        frames(Duration::from_micros(
            self.feed.latency_micros.load(Ordering::Relaxed),
        )) as u64
    }

    /// The frame the receiver plays now.
    fn heard(&self) -> u64 {
        self.stream_end.saturating_sub(self.latency_frames())
    }

    /// What was taken from the engine and is not heard yet.
    fn unheard(&self) -> Duration {
        duration_of(self.stream_end - self.heard() + self.batch_frames())
    }

    fn apply(&mut self, restart: Restarting) {
        self.generation = restart.generation;
        self.answered = self.answered.max(restart.covers);
        self.feed.dirty.store(false, Ordering::Relaxed);
        self.primed = Some(match (self.primed.take(), restart.prime) {
            (_, Prime::Engine(budget)) => {
                self.forget();
                Primed::Engine(budget)
            }
            (Some(Primed::Engine(budget)), Prime::Replay(_)) => Primed::Engine(budget),
            // The receiver never opened the stream the replay was for, so it has all of it to hear still.
            (Some(Primed::Replay(pcm)), Prime::Replay(_)) => Primed::Replay(pcm),
            (None, Prime::Replay(unplayed)) => {
                let end = self.cut.take().unwrap_or(self.stream_end);
                let from = self.stream_end.saturating_sub(unplayed as u64).min(end);
                Primed::Replay(self.sent.range(from, end))
            }
        });
    }

    /// Drops what was sent before a flush, and any gapless handoff in it.
    fn forget(&mut self) {
        self.sent = Sent::default();
        self.cut = None;
        self.gapless = None;
        self.announced = None;
        self.feed.set_audible(None);
        self.feed
            .gapless_tail_micros
            .store(u64::MAX, Ordering::Relaxed);
    }

    /// One callback's audio and what it says about it.
    fn take(&mut self, out: CallbackOutput, samples: &[f32]) {
        if out.flush {
            self.cursor -= self.batch_frames();
            self.batch.clear();
            self.batch_engine = false;
            self.forget();
            if self.feed.dirty.swap(false, Ordering::Relaxed) {
                self.feed.reload(true, None, true);
            }
        }
        if let Some(token) = out.cancelled_gapless {
            self.cancel(token);
        }
        let len = (out.samples.div_ceil(SAMPLES_PER_FRAME) * SAMPLES_PER_FRAME).min(samples.len());
        if len > 0 {
            if let Some(token) = out.gapless_pcm
                && let Some(boundary) = self.gapless.as_mut()
                && boundary.token == token
            {
                boundary.incoming_start.get_or_insert(self.cursor);
            }
            self.batch
                .extend_from_slice(&stream::pcm16(&samples[..len]));
            self.batch_engine = true;
            self.cursor += (len / SAMPLES_PER_FRAME) as u64;
        }
        if let Some(token) = out.gapless_boundary
            && self
                .gapless
                .as_ref()
                .is_none_or(|boundary| boundary.token != token)
        {
            self.gapless = Some(Boundary {
                token,
                outgoing_end: self.cursor,
                incoming_start: None,
            });
        }
    }

    /// The engine took back a successor it had not let become audible. What went out of it is
    /// dropped by loading again with the unheard rest of the outgoing track.
    fn cancel(&mut self, token: u64) {
        if let Some(boundary) = self.gapless.take_if(|boundary| boundary.token == token)
            && let Some(start) = boundary.incoming_start
        {
            let batch_start = self.cursor - self.batch_frames();
            if start >= batch_start {
                self.batch
                    .truncate((start - batch_start) as usize * BYTES_PER_FRAME);
            } else {
                self.batch.clear();
                self.sent.truncate(start);
                self.cut = Some(start);
                self.feed.reload(false, None, true);
            }
            self.cursor = start;
        }
        if self.announced == Some(token) {
            self.announced = None;
            self.feed.set_audible(None);
        }
        self.feed
            .gapless_tail_micros
            .store(u64::MAX, Ordering::Relaxed);
    }

    /// Tells the engine how much of the outgoing track is left, and when the receiver reaches
    /// the incoming one.
    fn publish(&mut self) {
        let Some(boundary) = &self.gapless else {
            return;
        };
        if self.announced == Some(boundary.token) {
            return;
        }
        let heard = self.heard();
        let playing = self.primed.is_none() && !self.suspended();
        if playing && boundary.incoming_start.is_some_and(|start| heard >= start) {
            self.announced = Some(boundary.token);
            self.feed.set_audible(self.announced);
            self.feed
                .gapless_tail_micros
                .store(u64::MAX, Ordering::Release);
            self.feed.link.gapless_boundary_reached();
        } else {
            let tail = duration_of(boundary.outgoing_end.saturating_sub(heard));
            self.feed
                .gapless_tail_micros
                .store(tail.as_micros() as u64, Ordering::Release);
        }
    }

    fn send(&mut self, replay: Vec<u8>) {
        let batch = std::mem::take(&mut self.batch);
        let at = self.cursor - (batch.len() / BYTES_PER_FRAME) as u64;
        if !batch.is_empty() {
            self.sent.push(at, &batch);
        }
        if std::mem::take(&mut self.batch_engine) || !replay.is_empty() {
            self.feed.dirty.store(true, Ordering::Relaxed);
        }
        self.stream_end = self.cursor;
        let mut pcm = replay;
        pcm.extend_from_slice(&batch);
        if !pcm.is_empty() {
            // No receiver listening yet is not an error: the chunk is simply not heard.
            let _ = self.chunks.send(Packet {
                generation: self.generation,
                pcm: pcm.into(),
            });
        }
    }

    /// The start of a stream the receiver just opened, as fast as the engine has it.
    fn prime(&mut self, samples: &mut [f32]) {
        let Some(primed) = self.primed.take() else {
            return;
        };
        let feed = self.feed;
        let (replay, budget) = match primed {
            Primed::Engine(budget) => (Vec::new(), budget),
            Primed::Replay(pcm) => {
                // A flush that came while the receiver opened the stream drops what it would hear again.
                let out = match feed.callback.lock() {
                    Ok(mut callback) => callback.as_mut().map(|callback| callback(&mut [])),
                    Err(_) => None,
                };
                let flushed = out.is_some_and(|out| out.flush);
                if let Some(out) = out {
                    self.take(out, &[]);
                }
                match flushed {
                    true => (
                        Vec::new(),
                        (pcm.len() / BYTES_PER_FRAME).min(frames(prime_max(player::engine::RING))),
                    ),
                    false => (pcm, 0),
                }
            }
        };
        if let Ok(mut callback) = feed.callback.lock()
            && let Some(callback) = callback.as_mut()
        {
            // It stops at the first pull the engine could not fill.
            while self.batch.len() < budget * BYTES_PER_FRAME && !self.suspended() {
                let out = callback(samples);
                let full = out.samples >= samples.len();
                self.take(out, samples);
                if !full {
                    break;
                }
            }
        }
        if self.suspended() {
            return;
        }
        let ahead = (replay.len() / BYTES_PER_FRAME) as u64 + self.batch_frames();
        // What the new stream holds before the receiver plays any of it.
        feed.latency_micros
            .store(duration_of(ahead).as_micros() as u64, Ordering::Relaxed);
        self.send(replay);
    }

    /// One chunk at real time: the engine's audio, silence where it has none.
    fn pull(&mut self, samples: &mut [f32]) {
        let feed = self.feed;
        let mut handed = 0;
        if let Ok(mut callback) = feed.callback.lock()
            && let Some(callback) = callback.as_mut()
        {
            let since = Instant::now();
            loop {
                let out = callback(&mut samples[handed..]);
                let boundary = out.gapless_boundary.is_some();
                let taken = (out.samples.div_ceil(SAMPLES_PER_FRAME) * SAMPLES_PER_FRAME)
                    .min(samples.len() - handed);
                self.take(out, &samples[handed..]);
                handed += taken;
                // At a gapless boundary the engine waits for the actor to admit the next
                // track; waiting a moment keeps silence out from between the two.
                if handed == samples.len()
                    || !boundary
                    || self.suspended()
                    || since.elapsed() >= ADMIT_WAIT
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        // The reload asked for starts with what was taken.
        if self.suspended() {
            return;
        }
        let silence = samples.len() - handed;
        self.batch.resize(self.batch.len() + silence * 2, 0);
        self.cursor += (silence / SAMPLES_PER_FRAME) as u64;
        self.send(Vec::new());
    }
}

/// Paces the stream at real time: the engine's audio while it plays and the receiver reads
/// it, silence while the engine is closed, nothing while paused. Music nobody fetches is
/// never taken from the engine. A stream that starts over begins with a primed stretch.
fn run_feed(
    feed: &Feed,
    chunks: &broadcast::Sender<Packet>,
    readers: &Readers,
    reader_timeout: Duration,
) {
    let mut pump = Pump::new(feed, chunks);
    let mut samples = vec![0.0f32; CHUNK_FRAMES * SAMPLES_PER_FRAME];
    let period = Duration::from_secs_f64(CHUNK_FRAMES as f64 / f64::from(RATE));
    let mut due = Instant::now();
    let mut unread_since: Option<Instant> = None;
    while !feed.stop.load(Ordering::Relaxed) {
        if let Some(restart) = feed
            .restart
            .lock()
            .ok()
            .and_then(|mut restart| restart.take())
        {
            pump.apply(restart);
        }
        pump.publish();
        // Answered before `paused` is read: a freeze pauses first, so nothing is pulled after.
        if let Some(frozen) = feed.freeze.lock().ok().and_then(|mut freeze| freeze.take()) {
            let _ = frozen.send(pump.unheard());
        }
        let paused = feed.paused.load(Ordering::SeqCst);
        let read = readers.any(pump.generation);
        // A paused receiver reads nothing, and may close the stream to open it again on resume.
        if feed.started.load(Ordering::Acquire) {
            match (read || paused, unread_since) {
                (true, _) => unread_since = None,
                (false, None) => unread_since = Some(Instant::now()),
                (false, Some(since)) if since.elapsed() >= reader_timeout => {
                    feed.link.lost("the receiver stopped fetching the stream");
                    return;
                }
                (false, Some(_)) => {}
            }
        } else if read {
            unread_since = None;
        }
        if paused || !read || pump.suspended() {
            std::thread::sleep(period);
            due = Instant::now();
            continue;
        }
        if pump.primed.is_some() {
            pump.prime(&mut samples);
            due = Instant::now();
            continue;
        }
        pump.pull(&mut samples);
        due += period;
        let now = Instant::now();
        match due.checked_duration_since(now) {
            Some(wait) => std::thread::sleep(wait),
            // Fell behind (a suspended machine, a stalled thread): carry on from now instead of bursting.
            None if now - due > period * 10 => due = now,
            None => {}
        }
    }
}

impl AudioSink for CastSink {
    fn probe_config(&mut self, _desired_sample_rate: Option<u32>) -> Result<SinkConfig, String> {
        Ok(SinkConfig {
            channels: usize::from(CHANNELS),
            sample_rate: RATE,
        })
    }

    fn open(
        &mut self,
        desired_sample_rate: Option<u32>,
        make_cb: DataCallbackFactory,
    ) -> Result<SinkConfig, String> {
        let config = self.probe_config(desired_sample_rate)?;
        let callback = make_cb(config);
        *self
            .feed
            .callback
            .lock()
            .map_err(|_| "the cast feed stopped".to_string())? = Some(callback);
        self.config = Some(config);
        self.play()?;
        Ok(config)
    }

    fn config(&self) -> Option<SinkConfig> {
        self.config
    }

    fn output_latency_micros(&self) -> Arc<AtomicU64> {
        self.latency_micros.clone()
    }

    fn confirms_gapless_advance(&self) -> bool {
        true
    }

    fn audible_gapless_token(&self) -> Option<u64> {
        self.feed
            .audible_gapless
            .lock()
            .ok()
            .and_then(|audible| *audible)
    }

    fn gapless_tail_latency_micros(&self) -> Option<Arc<AtomicU64>> {
        Some(self.feed.gapless_tail_micros.clone())
    }

    /// Pauses the receiver and the feeder, and answers with what the receiver had not played.
    fn freeze_for_move(&mut self) -> FreezeResult {
        self.feed.paused.store(true, Ordering::SeqCst);
        self.session.request(Request::Hold(true));
        let last = Duration::from_micros(self.latency_micros.load(Ordering::Relaxed));
        if self
            .feeder
            .join
            .as_ref()
            .is_none_or(|join| join.is_finished())
        {
            return FreezeResult::Stopped(last);
        }
        let (frozen, wait) = std::sync::mpsc::channel();
        if let Ok(mut freeze) = self.feed.freeze.lock() {
            *freeze = Some(frozen);
        }
        match wait.recv_timeout(FREEZE_WAIT) {
            Ok(unheard) => FreezeResult::Confirmed(unheard),
            Err(_) => FreezeResult::Stopped(last),
        }
    }

    fn play(&mut self) -> Result<(), String> {
        self.feed.paused.store(false, Ordering::SeqCst);
        self.session.request(Request::Hold(false));
        Ok(())
    }

    fn pause(&mut self) {
        self.feed.paused.store(true, Ordering::SeqCst);
        self.session.request(Request::Hold(true));
    }

    fn close(&mut self) {
        if let Ok(mut callback) = self.feed.callback.lock() {
            *callback = None;
        }
        self.config = None;
    }

    /// The receiver plays seconds behind; only loading the stream again drops what it holds.
    /// The engine's audio waits for the new stream from now on.
    fn flush(&mut self) {
        if self.feed.dirty.swap(false, Ordering::Relaxed) {
            self.feed.reload(true, None, true);
        }
    }

    /// The Default Media Receiver shows what a load named, so a new track loads the stream again.
    fn now_playing(&mut self, info: &NowPlaying) {
        if self.shown.as_ref() == Some(info) {
            return;
        }
        self.shown = Some(info.clone());
        self.feed
            .reload(false, Some(metadata(&self.paths, info)), false);
    }

    fn route(&self) -> Option<OutputRoute> {
        Some(self.route.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_primer_leaves_the_engine_room_to_refill() {
        assert_eq!(
            prime_max(Duration::from_secs(1)),
            Duration::from_millis(500)
        );
        assert_eq!(
            prime_max(Duration::from_secs(2)),
            Duration::from_millis(1500)
        );
        assert!(prime_max(player::engine::RING) + REFILL <= player::engine::RING);
    }

    #[test]
    fn the_sent_audio_is_found_by_stream_frame() {
        let mut sent = Sent::default();
        sent.push(10, &[1; 8]);
        sent.push(12, &[2; 8]);
        assert_eq!(sent.range(11, 13), [[1; 4], [2; 4]].concat());
        assert_eq!(sent.range(0, 100).len(), 16);
        sent.truncate(12);
        assert_eq!(sent.end(), 12);
        sent.push(20, &[3; 4]);
        assert_eq!((sent.start, sent.end()), (20, 21), "a gap starts it over");
    }

    #[test]
    fn reader_timeout_does_not_fire_before_session_starts() {
        let (requests, _requested) = mpsc::unbounded_channel();
        let link = TargetLink::detached();
        let feed = Arc::new(Feed {
            callback: Mutex::new(None),
            paused: AtomicBool::new(false),
            started: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            restart: Mutex::new(None),
            dirty: AtomicBool::new(false),
            requests,
            seq: AtomicU64::new(0),
            suspend_until: AtomicU64::new(0),
            latency_micros: Arc::new(AtomicU64::new(0)),
            freeze: Mutex::new(None),
            audible_gapless: Mutex::new(None),
            gapless_tail_micros: Arc::new(AtomicU64::new(u64::MAX)),
            link: link.clone(),
        });
        let (chunks, _) = broadcast::channel(16);
        let readers = Arc::new(Readers::default());

        let (fed, ch, rd) = (feed.clone(), chunks, readers);
        let handle = std::thread::spawn(move || {
            run_feed(&fed, &ch, &rd, Duration::from_millis(60));
        });

        // Wait longer than reader_timeout while `started` is still false: link must stay alive.
        std::thread::sleep(Duration::from_millis(140));
        assert!(
            !link.is_lost(),
            "reader_timeout must not fire before Session::start() completes"
        );

        // Once started, an unread stream must report lost after reader_timeout.
        feed.started.store(true, Ordering::Release);
        let deadline = Instant::now() + Duration::from_secs(2);
        while !link.is_lost() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            link.is_lost(),
            "link must report lost once started without readers"
        );
        feed.stop.store(true, Ordering::Relaxed);
        let _ = handle.join();
    }
}
