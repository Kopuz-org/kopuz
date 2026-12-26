//! The engine's output, streamed to an AirPlay 2 receiver.

use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use player::engine::{
    AudioSink, CallbackOutput, DataCallback, DataCallbackFactory, FreezeResult, NowPlaying,
    SinkConfig, TargetLink,
};
use player::{OutputKind, OutputRoute};

use crate::crypto::{self, Key};
use crate::discovery::Device;
use crate::pairing::Credentials;
use crate::rtp::{self, Backlog, CHANNELS, Clock, FRAMES, RATE};
use crate::session::{Ports, Session, Stream, Timing};
use crate::timeline::{LATENCY, Packet, Timeline};

/// Sent packets kept for resending, about eight seconds.
const BACKLOG: usize = 1024;
/// Upper bound on packets resent in answer to a single retransmit request.
const MAX_RETRANSMIT: u16 = 128;
/// A socket wait, so the threads notice they should stop.
const POLL: Duration = Duration::from_millis(200);
/// Ticks a packet waits for a gapless successor's first audio before it goes out padded.
const GAPLESS_WAIT: u32 = 6;
/// Packets the pump may fall behind its clock and still catch up on; past that, what was
/// due goes unsent.
const BEHIND: u64 = 25;
/// How long sends to the receiver may fail in a row before the stream counts as lost.
const SEND_FAILURE: Duration = Duration::from_secs(2);
/// How long a move waits for the pump to stop taking audio.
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

fn micros(frames: u64) -> u64 {
    frames * 1_000_000 / u64::from(RATE)
}

struct Slot {
    callback: Option<DataCallback>,
    /// Bumped whenever the callback is replaced or closed: what the pump took from the old
    /// one is no longer the engine's to play.
    epoch: u64,
}

struct Feed {
    slot: Mutex<Slot>,
    playing: AtomicBool,
    flush: AtomicBool,
    stop: AtomicBool,
}

/// What the pump last measured on the receiver's clock, for the engine.
struct Clocked {
    audible: Mutex<Option<u64>>,
    tail_micros: Arc<AtomicU64>,
    unheard_micros: AtomicU64,
    drained: AtomicBool,
}

impl Clocked {
    fn new() -> Self {
        Self {
            audible: Mutex::new(None),
            tail_micros: Arc::new(AtomicU64::new(u64::MAX)),
            unheard_micros: AtomicU64::new(0),
            drained: AtomicBool::new(true),
        }
    }

    fn reset(&self) {
        *self.audible.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.tail_micros.store(u64::MAX, Ordering::Release);
        self.unheard_micros.store(0, Ordering::Release);
        self.drained.store(true, Ordering::Release);
    }
}

/// Answered by the pump with the engine audio not heard yet, once it has stopped taking more.
type Freeze = mpsc::Sender<Duration>;

/// The threads behind a stream; stopped when dropped.
struct Threads {
    feed: Arc<Feed>,
    joins: Vec<std::thread::JoinHandle<()>>,
}

impl Drop for Threads {
    fn drop(&mut self) {
        self.feed.stop.store(true, Ordering::Relaxed);
        for join in self.joins.drain(..) {
            let _ = join.join();
        }
    }
}

/// Plays on one receiver from [`AirPlaySink::connect`] until it is dropped. A pause flushes
/// what the receiver holds and keeps it here, so the resume starts where the listener stopped.
pub struct AirPlaySink {
    feed: Arc<Feed>,
    clocked: Arc<Clocked>,
    freeze: mpsc::Sender<Freeze>,
    // Dropped in this order: the stream stops before the receiver is told to tear it down.
    _threads: Threads,
    session: Arc<Session>,
    config: Option<SinkConfig>,
    latency_micros: Arc<AtomicU64>,
    /// The next packet's sequence number and RTP time, which track details are pinned to.
    next: Arc<AtomicU64>,
    route: OutputRoute,
}

impl AirPlaySink {
    /// Pairs with `device` (with `credentials` when it needs a PIN, transiently otherwise)
    /// and opens a stream on it. A receiver that needs a PIN refuses without credentials.
    pub async fn connect(
        device: &Device,
        credentials: Option<&Credentials>,
        link: TargetLink,
        route_id: String,
    ) -> Result<Self, String> {
        Self::connect_with(device, credentials, link, route_id, Timing::default()).await
    }

    pub(crate) async fn connect_with(
        device: &Device,
        credentials: Option<&Credentials>,
        link: TargetLink,
        route_id: String,
        timing: Timing,
    ) -> Result<Self, String> {
        let local = local_address(device.address).map_err(|error| error.to_string())?;
        let bind = || -> Result<UdpSocket, String> {
            let socket = UdpSocket::bind(local).map_err(|error| error.to_string())?;
            socket
                .set_read_timeout(Some(POLL))
                .map_err(|error| error.to_string())?;
            Ok(socket)
        };
        let (timing_socket, control) = (bind()?, bind()?);
        let port = |socket: &UdpSocket| socket.local_addr().map(|address| address.port());
        let ports = Ports {
            timing: port(&timing_socket).map_err(|error| error.to_string())?,
            control: port(&control).map_err(|error| error.to_string())?,
        };
        let feed = Arc::new(Feed {
            slot: Mutex::new(Slot {
                callback: None,
                epoch: 0,
            }),
            playing: AtomicBool::new(false),
            flush: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        });
        let clocked = Arc::new(Clocked::new());
        let (freeze, freezes) = mpsc::channel();
        let clock = Clock::new();
        let backlog = Arc::new(Mutex::new(Backlog::new(BACKLOG)));
        let sync = control.try_clone().map_err(|error| error.to_string())?;
        let mut threads = Threads {
            feed: feed.clone(),
            joins: Vec::new(),
        };
        let spawn = |name: &str, run: Box<dyn FnOnce() + Send>| {
            std::thread::Builder::new()
                .name(name.to_string())
                .spawn(run)
                .map_err(|error| error.to_string())
        };
        // Answering timing requests from the start: the receiver measures the clock before it
        // answers the stream's SETUP.
        let receiver = device.address.ip();
        threads.joins.push(spawn("kopuz-airplay-timing", {
            let feed = feed.clone();
            Box::new(move || answer_timing(&feed, &timing_socket, clock, receiver))
        })?);
        threads.joins.push(spawn("kopuz-airplay-control", {
            let (feed, backlog) = (feed.clone(), backlog.clone());
            Box::new(move || resend_lost(&feed, &control, &backlog, receiver))
        })?);
        let playing_at_connect = link.now_playing();
        let pump_link = link.clone();
        let (session, stream) = match Session::start(device, credentials, ports, link, timing).await
        {
            Ok(started) => started,
            Err(error) => {
                threads.feed.stop.store(true, Ordering::Relaxed);
                let _ = tokio::task::spawn_blocking(move || drop(threads)).await;
                return Err(error);
            }
        };
        let session = Arc::new(session);
        let [a, b, c, d, e, f, g, h, i, j] = crypto::random::<10>()?;
        let origin = u32::from_be_bytes([a, b, c, d]);
        let ssrc = u32::from_be_bytes([e, f, g, h]);
        let sequence = u16::from_be_bytes([i, j]);
        let next = Arc::new(AtomicU64::new(
            (u64::from(sequence) << 32) | u64::from(origin),
        ));
        let data = bind()?;
        data.connect(stream.data)
            .map_err(|error| error.to_string())?;
        threads.joins.push(spawn("kopuz-airplay-pump", {
            let pump = Pump {
                feed: feed.clone(),
                clocked: clocked.clone(),
                freezes,
                session: session.clone(),
                link: pump_link,
                key: Key::new(&stream.key)?,
                data,
                sync,
                stream,
                clock,
                backlog,
                next: next.clone(),
                origin,
                ssrc,
                sequence,
            };
            Box::new(move || pump.run())
        })?);
        let mut sink = Self {
            feed,
            clocked,
            freeze,
            _threads: threads,
            session,
            config: None,
            latency_micros: Arc::new(AtomicU64::new(micros(u64::from(LATENCY)))),
            next,
            route: OutputRoute {
                id: route_id,
                name: device.name.clone(),
                kind: OutputKind::AirPlay,
                system_default: false,
            },
        };
        if let Some(info) = playing_at_connect {
            sink.now_playing(&info);
        }
        Ok(sink)
    }

    /// The receiver's own volume, from 0 (muted) to 1.
    pub fn set_volume(&self, level: f32) {
        if !level.is_finite() {
            return;
        }
        self.session.set_volume(level.clamp(0.0, 1.0));
    }

    #[cfg(test)]
    pub(crate) fn next_rtp_info(&self) -> (u16, u32) {
        let next = self.next.load(Ordering::Relaxed);
        ((next >> 32) as u16, next as u32)
    }

    fn replace_callback(&self, callback: Option<DataCallback>) {
        let mut slot = self
            .feed
            .slot
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        slot.callback = callback;
        slot.epoch += 1;
        self.clocked.reset();
    }
}

fn answer_timing(feed: &Feed, socket: &UdpSocket, clock: Clock, receiver: IpAddr) {
    let mut request = [0u8; 64];
    while !feed.stop.load(Ordering::Relaxed) {
        let Ok((read, from)) = socket.recv_from(&mut request) else {
            continue;
        };
        if from.ip() != receiver {
            continue;
        }
        match rtp::timing_reply(&request[..read], clock.now()) {
            Some(reply) => {
                let _ = socket.send_to(&reply, from);
                tracing::trace!(%from, "AirPlay timing request answered");
            }
            None => tracing::debug!(%from, read, "AirPlay timing port got something else"),
        }
    }
}

fn resend_lost(feed: &Feed, socket: &UdpSocket, backlog: &Mutex<Backlog>, receiver: IpAddr) {
    let mut request = [0u8; 64];
    while !feed.stop.load(Ordering::Relaxed) {
        let Ok((read, from)) = socket.recv_from(&mut request) else {
            continue;
        };
        if from.ip() != receiver {
            continue;
        }
        let Some((first, count)) = rtp::retransmit_request(&request[..read]) else {
            continue;
        };
        let bounded = count.min(MAX_RETRANSMIT);
        let packets: Vec<Vec<u8>> = {
            let backlog = backlog.lock().unwrap_or_else(PoisonError::into_inner);
            (0..bounded)
                .filter_map(|i| backlog.get(first.wrapping_add(i)).map(rtp::resend))
                .collect()
        };
        let resent = packets.len();
        for packet in packets {
            let _ = socket.send_to(&packet, from);
        }
        tracing::debug!(
            first,
            count,
            resent,
            "AirPlay receiver asked for lost packets"
        );
    }
}

/// Sends to the receiver that keep failing. A packet that does not go out once is asked for
/// again by the receiver; one that cannot go out for long means the receiver is out of reach.
#[derive(Default)]
struct Failures {
    since: Option<Instant>,
    reported: bool,
}

impl Failures {
    /// Why the stream is lost, once, after sends have failed for [`SEND_FAILURE`] with none
    /// getting through.
    fn record(&mut self, sent: std::io::Result<()>, now: Instant) -> Option<String> {
        let error = match sent {
            Ok(()) => {
                self.since = None;
                return None;
            }
            Err(error) => error,
        };
        let since = *self.since.get_or_insert(now);
        if self.reported || now.duration_since(since) < SEND_FAILURE {
            return None;
        }
        self.reported = true;
        Some(format!("audio no longer reaches the receiver: {error}"))
    }
}

/// Paces packets at real time on an RTP clock that keeps running through pauses.
struct Pump {
    feed: Arc<Feed>,
    clocked: Arc<Clocked>,
    freezes: mpsc::Receiver<Freeze>,
    session: Arc<Session>,
    link: TargetLink,
    key: Key,
    data: UdpSocket,
    sync: UdpSocket,
    stream: Stream,
    clock: Clock,
    backlog: Arc<Mutex<Backlog>>,
    next: Arc<AtomicU64>,
    origin: u32,
    ssrc: u32,
    sequence: u16,
}

enum Gathered {
    Packet(Packet),
    /// Part of a packet, waiting on a gapless successor.
    Waiting,
    /// A cancelled handoff put audio back in front of what was gathered.
    Behind,
    Closed,
}

/// Where in the stream a flush takes effect: the next packet's sequence number and RTP time.
#[derive(Clone, Copy)]
struct At {
    now: u64,
    sequence: u16,
    timestamp: u32,
}

impl Pump {
    fn run(self) {
        let origin = self.origin;
        let ssrc = self.ssrc;
        let mut sequence = self.sequence;
        let stamp = |packet: u64| origin.wrapping_add((packet * FRAMES as u64) as u32);
        let mut nonce: u64 = 0;
        let start = Instant::now();
        let period = Duration::from_secs_f64(FRAMES as f64 / f64::from(RATE));
        let packets_per_second = u64::from(RATE) / FRAMES as u64;
        let mut tick: u64 = 0;
        let mut position: u64 = 0;
        let mut first = true;
        let mut was_playing = false;
        let mut epoch = 0;
        let mut timeline = Timeline::default();
        let mut block = vec![0.0f32; FRAMES * CHANNELS];
        let mut failures = Failures::default();

        while !self.feed.stop.load(Ordering::Relaxed) {
            let due = start + period.mul_f64(tick as f64);
            let now = Instant::now();
            match due.checked_duration_since(now) {
                Some(wait) => std::thread::sleep(wait),
                None if now - due > period * BEHIND as u32 => {
                    tick = (now - start).as_secs_f64().div_euclid(period.as_secs_f64()) as u64;
                    continue;
                }
                None => {}
            }
            let frame = tick * FRAMES as u64;
            if tick.is_multiple_of(packets_per_second) {
                let packet = rtp::sync_packet(first, stamp(tick), LATENCY, self.clock.at(due));
                let _ = self.sync.send_to(&packet, self.stream.control);
            }
            if position + BEHIND < tick {
                position = tick;
            }
            let frozen = self.freezes.try_recv().ok();
            {
                let Ok(mut slot) = self.feed.slot.lock() else {
                    tracing::warn!("AirPlay audio feed lock poisoned");
                    self.link
                        .lost("AirPlay audio stream lost due to a poisoned lock".to_string());
                    return;
                };
                if slot.epoch != epoch {
                    epoch = slot.epoch;
                    timeline.flush();
                }
                let at = |position: u64, sequence: u16| At {
                    now: frame,
                    sequence,
                    timestamp: stamp(position),
                };
                let mut flushed = false;
                if self.feed.flush.swap(false, Ordering::AcqRel) {
                    timeline.flush();
                    self.session.flush(sequence, stamp(position));
                    flushed = true;
                }
                let playing = frozen.is_none() && self.feed.playing.load(Ordering::Acquire);
                if !playing {
                    if was_playing {
                        timeline.pause(frame);
                        if !flushed {
                            self.session.flush(sequence, stamp(position));
                        }
                        was_playing = false;
                    }
                    self.service(&mut slot, &mut timeline, at(position, sequence));
                    position = tick + 1;
                }
                while playing && position <= tick {
                    let held = if timeline.holds() {
                        self.service(&mut slot, &mut timeline, at(position, sequence));
                        timeline.take_held()
                    } else {
                        None
                    };
                    let packet = match held {
                        Some(packet) => packet,
                        None => match self.gather(
                            &mut slot,
                            &mut timeline,
                            &mut block,
                            at(position, sequence),
                        ) {
                            Gathered::Packet(packet) => packet,
                            Gathered::Behind => continue,
                            Gathered::Waiting => break,
                            Gathered::Closed => {
                                position = tick + 1;
                                break;
                            }
                        },
                    };
                    let rtp = rtp::audio_packet(
                        &self.key,
                        nonce,
                        first,
                        sequence,
                        stamp(position),
                        ssrc,
                        &rtp::alac(&packet.samples),
                    );
                    let sent = self.data.send(&rtp).map(drop);
                    if let Some(reason) = failures.record(sent, Instant::now()) {
                        tracing::warn!(%reason, "AirPlay stream lost");
                        self.link.lost(reason);
                    }
                    self.backlog
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .keep(sequence, rtp);
                    timeline.send(position * FRAMES as u64, packet);
                    was_playing = true;
                    first = false;
                    nonce += 1;
                    sequence = sequence.wrapping_add(1);
                    position += 1;
                }
            }
            self.next.store(
                u64::from(sequence) << 32 | u64::from(stamp(position)),
                Ordering::Relaxed,
            );
            self.publish(&mut timeline, frame, frozen);
            tick += 1;
        }
    }

    /// Lets the engine apply its commands without taking audio.
    fn service(&self, slot: &mut Slot, timeline: &mut Timeline, at: At) {
        if let Some(callback) = slot.callback.as_mut() {
            let output = callback(&mut []);
            self.apply(&output, timeline, at);
        }
    }

    fn gather(
        &self,
        slot: &mut Slot,
        timeline: &mut Timeline,
        block: &mut [f32],
        at: At,
    ) -> Gathered {
        let Some(callback) = slot.callback.as_mut() else {
            return Gathered::Closed;
        };
        // The engine may see this audio taken before the pump has counted it as unheard.
        self.clocked.drained.store(false, Ordering::Release);
        let room = timeline.partial.room();
        let output = callback(&mut block[..room]);
        let taken = output.samples.min(room);
        self.apply(&output, timeline, at);
        timeline.partial.append(&block[..taken], output.gapless_pcm);
        if timeline.holds() {
            return Gathered::Behind;
        }
        let partial = &mut timeline.partial;
        if !partial.is_full() && output.gapless_boundary.is_some() && partial.waited < GAPLESS_WAIT
        {
            partial.waited += 1;
            return Gathered::Waiting;
        }
        Gathered::Packet(partial.take())
    }

    fn apply(&self, output: &CallbackOutput, timeline: &mut Timeline, at: At) {
        if output.flush {
            timeline.flush();
            self.session.flush(at.sequence, at.timestamp);
        } else if let Some(token) = output.cancelled_gapless
            && timeline.cancel(token, at.now)
        {
            self.session.flush(at.sequence, at.timestamp);
        }
        if let Some(token) = output.gapless_boundary {
            timeline.boundary(token);
        }
    }

    fn publish(&self, timeline: &mut Timeline, frame: u64, frozen: Option<Freeze>) {
        timeline.prune(frame);
        let reached = timeline.newly_audible(frame);
        *self
            .clocked
            .audible
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = timeline.audible();
        self.clocked.tail_micros.store(
            timeline.tail(frame).map_or(u64::MAX, micros),
            Ordering::Release,
        );
        let unheard = micros(timeline.unheard_frames(frame));
        self.clocked
            .unheard_micros
            .store(unheard, Ordering::Release);
        self.clocked
            .drained
            .store(timeline.drained(frame), Ordering::Release);
        if reached.is_some() {
            self.link.gapless_boundary_reached();
        }
        if let Some(frozen) = frozen {
            let _ = frozen.send(Duration::from_micros(unheard));
        }
    }
}

impl AudioSink for AirPlaySink {
    fn probe_config(&mut self, _desired_sample_rate: Option<u32>) -> Result<SinkConfig, String> {
        Ok(SinkConfig {
            channels: CHANNELS,
            sample_rate: RATE,
        })
    }

    fn open(
        &mut self,
        desired_sample_rate: Option<u32>,
        make_cb: DataCallbackFactory,
    ) -> Result<SinkConfig, String> {
        let config = self.probe_config(desired_sample_rate)?;
        self.replace_callback(Some(make_cb(config)));
        self.feed.playing.store(true, Ordering::Release);
        self.config = Some(config);
        Ok(config)
    }

    fn config(&self) -> Option<SinkConfig> {
        self.config
    }

    fn output_latency_micros(&self) -> Arc<AtomicU64> {
        self.latency_micros.clone()
    }

    fn output_drained(&self) -> Option<bool> {
        Some(self.clocked.drained.load(Ordering::Acquire))
    }

    fn confirms_gapless_advance(&self) -> bool {
        true
    }

    fn audible_gapless_token(&self) -> Option<u64> {
        *self
            .clocked
            .audible
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn gapless_tail_latency_micros(&self) -> Option<Arc<AtomicU64>> {
        Some(self.clocked.tail_micros.clone())
    }

    fn freeze_for_move(&mut self) -> FreezeResult {
        self.feed.playing.store(false, Ordering::Release);
        let (reply, answer) = mpsc::channel();
        let frozen = self
            .freeze
            .send(reply)
            .ok()
            .and_then(|()| answer.recv_timeout(FREEZE_WAIT).ok());
        match frozen {
            Some(unheard) => FreezeResult::Confirmed(unheard),
            None => FreezeResult::Stopped(Duration::from_micros(
                self.clocked.unheard_micros.load(Ordering::Acquire),
            )),
        }
    }

    fn play(&mut self) -> Result<(), String> {
        self.feed.playing.store(true, Ordering::Release);
        Ok(())
    }

    fn pause(&mut self) {
        self.feed.playing.store(false, Ordering::Release);
    }

    fn flush(&mut self) {
        self.feed.flush.store(true, Ordering::Release);
    }

    fn close(&mut self) {
        self.feed.playing.store(false, Ordering::Release);
        self.feed.flush.store(true, Ordering::Release);
        self.replace_callback(None);
        self.config = None;
    }

    fn now_playing(&mut self, info: &NowPlaying) {
        let next = self.next.load(Ordering::Relaxed);
        self.session
            .now_playing(info, (next >> 32) as u16, next as u32);
    }

    fn route(&self) -> Option<OutputRoute> {
        Some(self.route.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_that_keep_failing_lose_the_stream_once() {
        let refused = || Err(std::io::Error::from(std::io::ErrorKind::ConnectionRefused));
        let start = Instant::now();
        let mut failures = Failures::default();
        assert_eq!(failures.record(refused(), start), None);
        assert_eq!(
            failures.record(Ok(()), start + SEND_FAILURE),
            None,
            "one got through"
        );
        assert_eq!(failures.record(refused(), start + SEND_FAILURE), None);
        let later = start + SEND_FAILURE * 2;
        let reason = failures.record(refused(), later).expect("lost");
        assert!(reason.contains("no longer reaches"), "{reason}");
        assert_eq!(failures.record(refused(), later + SEND_FAILURE), None);
    }

    #[test]
    fn the_local_address_keeps_a_link_local_interface() {
        let Ok(probe) = UdpSocket::bind("[fe80::1%1]:0") else {
            // No link-local address on interface 1 here (macOS has one on lo0).
            return;
        };
        drop(probe);
        let to: SocketAddr = "[fe80::1%1]:7000".parse().expect("address");
        let local = local_address(to).expect("a route");
        let SocketAddr::V6(local) = local else {
            panic!("{local}");
        };
        assert_eq!(local.scope_id(), 1);
        assert_eq!(local.port(), 0);
        assert!(UdpSocket::bind(local).is_ok());
    }
}
