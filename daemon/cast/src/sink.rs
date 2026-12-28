//! The engine's output, streamed to a Cast receiver.

use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use player::engine::{AudioSink, DataCallback, DataCallbackFactory, SinkConfig, TargetLink};
use player::{OutputKind, OutputRoute};
use tokio::sync::broadcast;

use crate::auth::Trust;
use crate::discovery::Device;
use crate::session::{Report, Session, Timing};
use crate::stream::{self, CHANNELS, Chunk, RATE, Readers, Stream};

/// 20 ms of audio per chunk.
const CHUNK_FRAMES: usize = RATE as usize / 50;
/// How far behind the receiver plays until it reports its position: its buffer for a progressive stream.
const LATENCY_GUESS: Duration = Duration::from_secs(3);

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

struct Feed {
    callback: Mutex<Option<DataCallback>>,
    playing: AtomicBool,
    /// Armed once `Session::start()` finishes TLS, auth and receiver app launch.
    started: AtomicBool,
    stop: AtomicBool,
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
/// close and the next open, and while paused, the stream carries silence: a live stream
/// that stalls makes the receiver give up on it.
pub struct CastSink {
    feed: Arc<Feed>,
    _feeder: Feeder,
    config: Option<SinkConfig>,
    latency_micros: Arc<AtomicU64>,
    route: OutputRoute,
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
        Self::connect_with(device, link, route_id, &Trust::cast(), Timing::default()).await
    }

    pub(crate) async fn connect_with(
        device: &Device,
        link: TargetLink,
        route_id: String,
        trust: &Trust,
        timing: Timing,
    ) -> Result<Self, String> {
        let local = local_address(device.address).map_err(|error| error.to_string())?;
        let stream = Stream::open(local, device.address.ip())
            .await
            .map_err(|error| error.to_string())?;
        let latency_micros = Arc::new(AtomicU64::new(LATENCY_GUESS.as_micros() as u64));
        let feed = Arc::new(Feed {
            callback: Mutex::new(None),
            playing: AtomicBool::new(false),
            started: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        });
        // Running before the load, so the receiver's first fetch has something to read.
        let feeder = {
            let (fed, chunks, readers) = (feed.clone(), stream.sender(), stream.readers());
            let (link, reader) = (link.clone(), timing.reader);
            let join = std::thread::Builder::new()
                .name("kopuz-cast-feed".to_string())
                .spawn(move || run_feed(&fed, &chunks, &readers, &link, reader))
                .map_err(|error| error.to_string())?;
            Feeder {
                feed: feed.clone(),
                join: Some(join),
            }
        };
        let session = Session::start(
            device.address,
            stream.url.clone(),
            stream::CONTENT_TYPE,
            Report {
                streamed: stream.streamed(),
                latency_micros: latency_micros.clone(),
                link,
            },
            trust,
            timing,
        )
        .await?;
        feed.started.store(true, Ordering::Release);
        Ok(Self {
            feed,
            _feeder: feeder,
            config: None,
            latency_micros,
            route: OutputRoute {
                id: route_id,
                name: device.name.clone(),
                kind: OutputKind::Cast,
                system_default: false,
            },
            session,
            _stream: stream,
        })
    }
}

/// Paces the stream at real time: the engine's audio while it plays and the receiver
/// reads it, silence otherwise. Music nobody fetches is never taken from the engine.
fn run_feed(
    feed: &Feed,
    chunks: &broadcast::Sender<Chunk>,
    readers: &Readers,
    link: &TargetLink,
    reader_timeout: Duration,
) {
    let mut samples = vec![0.0f32; CHUNK_FRAMES * usize::from(CHANNELS)];
    let period = Duration::from_secs_f64(CHUNK_FRAMES as f64 / f64::from(RATE));
    let mut due = Instant::now();
    let mut unread_since: Option<Instant> = None;
    while !feed.stop.load(Ordering::Relaxed) {
        let read = readers.any();
        if feed.started.load(Ordering::Acquire) {
            match (read, unread_since) {
                (true, _) => unread_since = None,
                (false, None) => unread_since = Some(Instant::now()),
                (false, Some(since)) if since.elapsed() >= reader_timeout => {
                    link.lost("the receiver stopped fetching the stream");
                    return;
                }
                (false, Some(_)) => {}
            }
        } else if read {
            unread_since = None;
        }
        let playing = read && feed.playing.load(Ordering::Relaxed);
        match feed.callback.lock() {
            Ok(mut callback) if playing && callback.is_some() => {
                if let Some(callback) = callback.as_mut() {
                    callback(&mut samples);
                }
            }
            _ => samples.fill(0.0),
        }
        // No receiver listening yet is not an error: the chunk is simply not heard.
        let _ = chunks.send(stream::pcm16(&samples));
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
            bit_depth: Some(16),
            sample_format: "S16",
            ..SinkConfig::basic(usize::from(CHANNELS), RATE)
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
        self.feed.playing.store(true, Ordering::Relaxed);
        self.config = Some(config);
        Ok(config)
    }

    fn config(&self) -> Option<SinkConfig> {
        self.config
    }

    fn output_latency_micros(&self) -> Arc<AtomicU64> {
        self.latency_micros.clone()
    }

    fn play(&mut self) -> Result<(), String> {
        self.feed.playing.store(true, Ordering::Relaxed);
        self.session.resume();
        Ok(())
    }

    fn pause(&mut self) {
        self.feed.playing.store(false, Ordering::Relaxed);
    }

    fn close(&mut self) {
        self.feed.playing.store(false, Ordering::Relaxed);
        if let Ok(mut callback) = self.feed.callback.lock() {
            *callback = None;
        }
        self.config = None;
    }

    fn route(&self) -> Option<OutputRoute> {
        Some(self.route.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reader_timeout_does_not_fire_before_session_starts() {
        let feed = Arc::new(Feed {
            callback: Mutex::new(None),
            playing: AtomicBool::new(false),
            started: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        });
        let (chunks, _) = broadcast::channel(16);
        let readers = Arc::new(Readers::default());
        let link = TargetLink::detached();

        let (fed, ch, rd, lnk) = (feed.clone(), chunks, readers, link.clone());
        let handle = std::thread::spawn(move || {
            run_feed(&fed, &ch, &rd, &lnk, Duration::from_millis(60));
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
