//! The LAN HTTP server the receiver fetches the output from: an endless WAV stream of 16-bit
//! PCM, under a path that changes each time the receiver loads it, and the cover it shows.

use std::collections::VecDeque;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use player::engine::Artwork;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, watch};

pub(crate) const CONTENT_TYPE: &str = "audio/wav";
pub(crate) const RATE: u32 = 48_000;
pub(crate) const CHANNELS: u16 = 2;
const BYTES_PER_FRAME: u64 = CHANNELS as u64 * 2;

/// Chunks a receiver may fall behind by before it skips ahead.
const BACKLOG: usize = 256;
/// One receiver plays the stream; a few more covers its probes and a reconnect while the old one closes.
const MAX_CONNECTIONS: usize = 4;
const HEAD_DEADLINE: Duration = Duration::from_secs(5);
const WRITE_DEADLINE: Duration = Duration::from_secs(30);

pub(crate) type Chunk = Arc<[u8]>;

/// PCM for the stream loaded as `generation`. A connection to an older load closes on the
/// first packet of a newer one: the receiver has moved on to it.
#[derive(Clone, Debug)]
pub(crate) struct Packet {
    pub generation: u64,
    pub pcm: Chunk,
}

/// The connections reading the stream body. A receiver opens a new one when it
/// rebuffers, and the old can linger, so the newest still open counts what is
/// streamed: the one the receiver plays, or the old one again when a probe closes.
#[derive(Default)]
pub(crate) struct Readers {
    next: AtomicU64,
    /// Ids and the generation each reads, oldest first.
    open: Mutex<Vec<(u64, u64)>>,
}

impl Readers {
    /// Whether the receiver reads the stream loaded as `generation`.
    pub(crate) fn any(&self, generation: u64) -> bool {
        self.open
            .lock()
            .is_ok_and(|open| open.iter().any(|(_, reads)| *reads == generation))
    }

    fn join(&self, generation: u64) -> Reader<'_> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut open) = self.open.lock() {
            open.push((id, generation));
        }
        Reader { readers: self, id }
    }
}

struct Reader<'a> {
    readers: &'a Readers,
    id: u64,
}

impl Reader<'_> {
    fn newest(&self) -> bool {
        self.readers
            .open
            .lock()
            .is_ok_and(|open| open.last().is_some_and(|(id, _)| *id == self.id))
    }
}

impl Drop for Reader<'_> {
    fn drop(&mut self) {
        if let Ok(mut open) = self.readers.open.lock() {
            open.retain(|(id, _)| *id != self.id);
        }
    }
}

struct Served {
    stream: String,
    /// The cover's path and image.
    artwork: Option<(String, Artwork)>,
}

/// What the server answers, under paths nobody can guess.
pub(crate) struct Paths {
    /// `http://host:port`, which every URL starts with.
    base: String,
    /// Bumped with each new stream path, so a reader knows when its load is over.
    generation: AtomicU64,
    /// Wakes open connections from older generations as soon as a new load starts.
    generation_tx: watch::Sender<u64>,
    served: Mutex<Served>,
}

impl Paths {
    fn new(base: String) -> Self {
        let (generation_tx, _) = watch::channel(0);
        Self {
            base,
            generation: AtomicU64::new(0),
            generation_tx,
            served: Mutex::new(Served {
                stream: stream_path(),
                artwork: None,
            }),
        }
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    fn subscribe_generation(&self) -> watch::Receiver<u64> {
        self.generation_tx.subscribe()
    }

    pub(crate) fn stream_url(&self) -> String {
        let path = self
            .served
            .lock()
            .map(|served| served.stream.clone())
            .unwrap_or_default();
        format!("{}{path}", self.base)
    }

    /// A stream path for a new load, and its generation. The receiver keys a load to its URL,
    /// so a status about the previous one can never pass for the answer to this one.
    pub(crate) fn next_stream(&self) -> (u64, String) {
        let path = stream_path();
        let generation = match self.served.lock() {
            Ok(mut served) => {
                served.stream = path.clone();
                let next = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
                self.generation_tx.send_replace(next);
                next
            }
            Err(_) => self.generation(),
        };
        (generation, format!("{}{path}", self.base))
    }

    /// Serve `artwork` from now on, in place of any cover before it, and give its URL.
    pub(crate) fn artwork_url(&self, artwork: &Artwork) -> Option<String> {
        let mut served = self.served.lock().ok()?;
        let path = match &served.artwork {
            Some((path, current)) if current == artwork => path.clone(),
            _ => {
                let path = format!("/kopuz-{}.img", uuid::Uuid::new_v4().simple());
                served.artwork = Some((path.clone(), artwork.clone()));
                path
            }
        };
        Some(format!("{}{path}", self.base))
    }

    fn route(&self, target: &str) -> Route {
        let Ok(served) = self.served.lock() else {
            return Route::NotFound;
        };
        match &served.artwork {
            _ if target == served.stream => Route::Stream(self.generation()),
            Some((path, artwork)) if target == path => Route::Image(artwork.clone()),
            _ => Route::NotFound,
        }
    }
}

fn stream_path() -> String {
    format!("/kopuz-{}.wav", uuid::Uuid::new_v4().simple())
}

enum Route {
    Stream(u64),
    Image(Artwork),
    NotFound,
}

/// A canonical WAV header whose sizes say "as long as it takes", the usual mark of a live stream.
pub(crate) fn wav_header() -> [u8; 44] {
    let mut header = [0u8; 44];
    let block_align = CHANNELS * 2;
    let fields: [&[u8]; 13] = [
        b"RIFF",
        &u32::MAX.to_le_bytes(),
        b"WAVE",
        b"fmt ",
        &16u32.to_le_bytes(),
        &1u16.to_le_bytes(),
        &CHANNELS.to_le_bytes(),
        &RATE.to_le_bytes(),
        &(RATE * u32::from(block_align)).to_le_bytes(),
        &block_align.to_le_bytes(),
        &16u16.to_le_bytes(),
        b"data",
        &u32::MAX.to_le_bytes(),
    ];
    let mut at = 0;
    for field in fields {
        header[at..at + field.len()].copy_from_slice(field);
        at += field.len();
    }
    header
}

/// Interleaved float samples as little-endian 16-bit PCM.
pub(crate) fn pcm16(samples: &[f32]) -> Chunk {
    samples
        .iter()
        .flat_map(|sample| ((sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16).to_le_bytes())
        .collect::<Vec<u8>>()
        .into()
}

pub(crate) struct Stream {
    paths: Arc<Paths>,
    chunks: broadcast::Sender<Packet>,
    streamed: Arc<AtomicU64>,
    readers: Arc<Readers>,
    server: tokio::task::JoinHandle<()>,
}

impl Stream {
    /// Serve `receiver` alone on `local`, the address it reaches this machine at.
    pub(crate) async fn open(local: SocketAddr, receiver: IpAddr) -> std::io::Result<Self> {
        let listener = TcpListener::bind(local).await?;
        // The receiver has a zone of its own for a link-local address, so the URL names none.
        let address = SocketAddr::new(listener.local_addr()?.ip(), listener.local_addr()?.port());
        let paths = Arc::new(Paths::new(format!("http://{address}")));
        let (chunks, _) = broadcast::channel(BACKLOG);
        let streamed = Arc::new(AtomicU64::new(0));
        let readers = Arc::new(Readers::default());
        let server = tokio::spawn(serve(
            listener,
            receiver,
            chunks.clone(),
            Counts {
                streamed: streamed.clone(),
                readers: readers.clone(),
                paths: paths.clone(),
            },
        ));
        Ok(Self {
            paths,
            chunks,
            streamed,
            readers,
            server,
        })
    }

    pub(crate) fn paths(&self) -> Arc<Paths> {
        self.paths.clone()
    }

    pub(crate) fn sender(&self) -> broadcast::Sender<Packet> {
        self.chunks.clone()
    }

    /// Frames sent to the receiver since it last opened the stream, zero while a new load is pending.
    pub(crate) fn streamed(&self) -> Arc<AtomicU64> {
        self.streamed.clone()
    }

    pub(crate) fn readers(&self) -> Arc<Readers> {
        self.readers.clone()
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.server.abort();
    }
}

pub(crate) fn streamed_secs(frames: &AtomicU64) -> f64 {
    frames.load(Ordering::Relaxed) as f64 / f64::from(RATE)
}

#[derive(Clone)]
struct Counts {
    streamed: Arc<AtomicU64>,
    readers: Arc<Readers>,
    paths: Arc<Paths>,
}

async fn serve(
    listener: TcpListener,
    receiver: IpAddr,
    chunks: broadcast::Sender<Packet>,
    counts: Counts,
) {
    // Dropped with this task when the stream closes, which aborts every connection still open.
    let mut connections = tokio::task::JoinSet::new();
    // Keep unvalidated/HEAD connections separate from active audio GET readers
    // so header probes or stalled handshakes never evict an active audio reader.
    let mut pending: VecDeque<(tokio::task::AbortHandle, Arc<AtomicBool>)> = VecDeque::new();
    let active_readers: Arc<Mutex<VecDeque<tokio::task::AbortHandle>>> = Arc::default();
    loop {
        let (connection, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                tracing::debug!(%error, "cast stream accept failed");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        if peer.ip() != receiver {
            tracing::debug!(%peer, "cast stream refused a host other than the receiver");
            continue;
        }
        while connections.try_join_next().is_some() {}
        pending.retain(|(handle, promoted)| {
            !handle.is_finished() && !promoted.load(Ordering::Acquire)
        });
        while pending.len() >= MAX_CONNECTIONS {
            if let Some((oldest, promoted)) = pending.pop_front()
                && !promoted.load(Ordering::Acquire)
            {
                oldest.abort();
            }
        }
        let (chunks, counts) = (chunks.subscribe(), counts.clone());
        let readers_pool = Arc::clone(&active_readers);
        let promoted = Arc::new(AtomicBool::new(false));
        let promoted_task = Arc::clone(&promoted);
        let (handle_tx, handle_rx) = tokio::sync::oneshot::channel();
        let handle = connections.spawn(async move {
            let my_handle = handle_rx.await.ok();
            if let Err(error) = answer(
                connection,
                chunks,
                &counts,
                &readers_pool,
                &promoted_task,
                my_handle,
            )
            .await
            {
                tracing::debug!(%peer, %error, "cast stream connection ended");
            }
        });
        let _ = handle_tx.send(handle.clone());
        pending.push_back((handle, promoted));
    }
}

async fn write_bounded(connection: &mut TcpStream, bytes: &[u8]) -> std::io::Result<()> {
    tokio::time::timeout(WRITE_DEADLINE, connection.write_all(bytes))
        .await
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::TimedOut))?
}

/// The method and path of an HTTP request head, once it has arrived whole.
fn request_line(head: &[u8]) -> Option<(&str, &str)> {
    let head = std::str::from_utf8(head).ok()?;
    let mut parts = head.lines().next()?.split_whitespace();
    Some((parts.next()?, parts.next()?))
}

async fn answer(
    mut connection: TcpStream,
    mut chunks: broadcast::Receiver<Packet>,
    counts: &Counts,
    active_readers: &Mutex<VecDeque<tokio::task::AbortHandle>>,
    promoted: &AtomicBool,
    my_handle: Option<tokio::task::AbortHandle>,
) -> std::io::Result<()> {
    let mut head = Vec::new();
    let mut buffer = [0u8; 1024];
    let deadline = tokio::time::Instant::now() + HEAD_DEADLINE;
    while !head.windows(4).any(|end| end == b"\r\n\r\n") {
        let read = tokio::time::timeout_at(deadline, connection.read(&mut buffer))
            .await
            .map_err(|_| std::io::ErrorKind::TimedOut)??;
        if read == 0 || head.len() > 16 * 1024 {
            return Ok(());
        }
        head.extend_from_slice(&buffer[..read]);
    }
    let (method, target) = request_line(&head).unwrap_or_default();
    let route = match method {
        "GET" | "HEAD" => counts.paths.route(target),
        _ => Route::NotFound,
    };
    let generation = match route {
        Route::Stream(generation) => generation,
        Route::Image(artwork) => {
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
                artwork.mime,
                artwork.bytes.len()
            );
            write_bounded(&mut connection, head.as_bytes()).await?;
            if method == "GET" {
                write_bounded(&mut connection, &artwork.bytes).await?;
            }
            return tokio::time::timeout(WRITE_DEADLINE, connection.flush())
                .await
                .map_err(|_| std::io::Error::from(std::io::ErrorKind::TimedOut))?;
        }
        Route::NotFound => {
            write_bounded(
                &mut connection,
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await?;
            return Ok(());
        }
    };
    // No length and no ranges: the receiver reads until the connection closes.
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {CONTENT_TYPE}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n"
    );
    write_bounded(&mut connection, response.as_bytes()).await?;
    if method == "HEAD" {
        return Ok(());
    }
    let mut gen_rx = counts.paths.subscribe_generation();
    if *gen_rx.borrow_and_update() > generation {
        return Ok(());
    }
    // Only a validated audio GET enters the active-reader pool and can displace
    // the oldest reader at capacity.
    promoted.store(true, Ordering::Release);
    if let Some(handle) = my_handle
        && let Ok(mut pool) = active_readers.lock()
    {
        pool.retain(|h| !h.is_finished());
        while pool.len() >= MAX_CONNECTIONS {
            if let Some(oldest) = pool.pop_front() {
                oldest.abort();
            }
        }
        pool.push_back(handle);
    }
    let reader = counts.readers.join(generation);
    counts.streamed.store(0, Ordering::Relaxed);
    write_bounded(&mut connection, &wav_header()).await?;
    let mut sent = 0;
    loop {
        let packet = tokio::select! {
            biased;
            changed = gen_rx.changed() => {
                if changed.is_err() || *gen_rx.borrow_and_update() > generation {
                    return Ok(());
                }
                continue;
            }
            received = chunks.recv() => match received {
                Ok(packet) if packet.generation < generation => continue,
                Ok(packet) if packet.generation > generation => return Ok(()),
                Ok(packet) => packet,
                Err(broadcast::error::RecvError::Lagged(skipped)) => {
                    tracing::debug!(skipped, "cast receiver fell behind the stream");
                    continue;
                }
                Err(broadcast::error::RecvError::Closed) => return Ok(()),
            }
        };
        write_bounded(&mut connection, &packet.pcm).await?;
        sent += packet.pcm.len() as u64 / BYTES_PER_FRAME;
        // A load that is over no longer counts, even while its backlog drains.
        if reader.newest() && counts.paths.generation() == generation {
            counts.streamed.store(sent, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(pcm: Chunk) -> Packet {
        Packet { generation: 0, pcm }
    }

    #[test]
    fn the_header_describes_endless_stereo_16_bit_pcm() {
        let header = wav_header();
        assert_eq!(&header[0..4], b"RIFF");
        assert_eq!(&header[8..16], b"WAVEfmt ");
        assert_eq!(u16::from_le_bytes([header[20], header[21]]), 1);
        assert_eq!(u16::from_le_bytes([header[22], header[23]]), 2);
        assert_eq!(
            u32::from_le_bytes([header[24], header[25], header[26], header[27]]),
            48_000
        );
        assert_eq!(
            u32::from_le_bytes([header[28], header[29], header[30], header[31]]),
            192_000
        );
        assert_eq!(&header[36..40], b"data");
        assert_eq!(&header[40..44], &[0xff; 4]);
    }

    #[test]
    fn samples_become_clamped_little_endian_shorts() {
        assert_eq!(
            &*pcm16(&[0.0, 1.0, -1.0, 2.0]),
            &[0, 0, 0xff, 0x7f, 0x01, 0x80, 0xff, 0x7f]
        );
    }

    #[test]
    fn only_the_request_line_is_read() {
        assert_eq!(
            request_line(b"GET /kopuz-1.wav HTTP/1.1\r\nHost: x\r\n\r\n"),
            Some(("GET", "/kopuz-1.wav"))
        );
        assert_eq!(request_line(b"\r\n\r\n"), None);
    }

    async fn get(url: &str, path: &str) -> TcpStream {
        let address = url.trim_start_matches("http://").split('/').next().unwrap();
        let mut connection = TcpStream::connect(address).await.unwrap();
        connection
            .write_all(
                format!("GET {path} HTTP/1.1\r\nHost: {address}\r\nRange: bytes=0-\r\n\r\n")
                    .as_bytes(),
            )
            .await
            .unwrap();
        connection
    }

    #[tokio::test]
    async fn the_receiver_gets_the_header_then_what_is_played_from_then_on() {
        let loopback = IpAddr::from([127, 0, 0, 1]);
        let stream = Stream::open(SocketAddr::new(loopback, 0), loopback)
            .await
            .unwrap();
        let url = stream.paths().stream_url();
        let path = format!("/{}", url.rsplit('/').next().unwrap());
        let mut connection = get(&url, &path).await;

        let mut response = Vec::new();
        let mut buffer = [0u8; 4096];
        while !response.windows(4).any(|end| end == b"RIFF") {
            let read = connection.read(&mut buffer).await.unwrap();
            assert_ne!(read, 0);
            response.extend_from_slice(&buffer[..read]);
        }
        let text = String::from_utf8_lossy(&response).into_owned();
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(text.contains("Content-Type: audio/wav\r\n"));
        assert!(!text.contains("Content-Length"));

        stream.sender().send(packet(pcm16(&[0.5, -0.5]))).unwrap();
        while response.len() < text.find("RIFF").unwrap() + 44 + 4 {
            let read = connection.read(&mut buffer).await.unwrap();
            assert_ne!(read, 0);
            response.extend_from_slice(&buffer[..read]);
        }
        assert_eq!(&response[response.len() - 4..], &*pcm16(&[0.5, -0.5]));
        assert_eq!(stream.streamed().load(Ordering::Relaxed), 1);
    }

    async fn read_header(connection: &mut TcpStream) {
        let mut response = Vec::new();
        let mut buffer = [0u8; 1];
        while !response.ends_with(b"data\xff\xff\xff\xff") {
            let read = connection.read(&mut buffer).await.unwrap();
            assert_ne!(read, 0);
            response.extend_from_slice(&buffer[..read]);
        }
    }

    async fn counts(stream: &Stream, frames: u64) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while stream.streamed().load(Ordering::Relaxed) != frames {
            assert!(
                tokio::time::Instant::now() < deadline,
                "counted {} frames, not {frames}",
                stream.streamed().load(Ordering::Relaxed)
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    #[tokio::test]
    async fn the_newest_open_connection_counts_what_is_streamed() {
        let loopback = IpAddr::from([127, 0, 0, 1]);
        let stream = Stream::open(SocketAddr::new(loopback, 0), loopback)
            .await
            .unwrap();
        let url = stream.paths().stream_url();
        let path = format!("/{}", url.rsplit('/').next().unwrap());
        assert!(!stream.readers().any(0));
        let mut frame = [0u8; 4];
        let mut old = get(&url, &path).await;
        read_header(&mut old).await;
        stream.sender().send(packet(pcm16(&[0.5, -0.5]))).unwrap();
        old.read_exact(&mut frame).await.unwrap();
        counts(&stream, 1).await;

        let mut new = get(&url, &path).await;
        read_header(&mut new).await;
        assert!(stream.readers().any(0));
        for streamed in 1..=2 {
            stream.sender().send(packet(pcm16(&[0.5, -0.5]))).unwrap();
            old.read_exact(&mut frame).await.unwrap();
            new.read_exact(&mut frame).await.unwrap();
            counts(&stream, streamed).await;
        }

        // The newer one closes; the first, a frame ahead of it, counts again.
        drop(new);
        let mut heard = 3;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while stream.streamed().load(Ordering::Relaxed) != heard {
            assert!(
                tokio::time::Instant::now() < deadline,
                "the first connection never counted again"
            );
            stream.sender().send(packet(pcm16(&[0.5, -0.5]))).unwrap();
            old.read_exact(&mut frame).await.unwrap();
            heard += 1;
            tokio::time::sleep(Duration::from_millis(10)).await;
        }

        drop(old);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while stream.readers().any(0) {
            assert!(
                tokio::time::Instant::now() < deadline,
                "the readers never left"
            );
            let _ = stream.sender().send(packet(pcm16(&[0.0; 512])));
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    #[tokio::test]
    async fn a_host_other_than_the_receiver_is_turned_away() {
        let stream = Stream::open(
            SocketAddr::new(IpAddr::from([127, 0, 0, 1]), 0),
            IpAddr::from([10, 9, 8, 7]),
        )
        .await
        .unwrap();
        let url = stream.paths().stream_url();
        let path = format!("/{}", url.rsplit('/').next().unwrap());
        let mut connection = get(&url, &path).await;
        let mut response = Vec::new();
        let read = connection.read_to_end(&mut response).await;
        assert!(read.is_err() || response.is_empty());
    }

    #[tokio::test]
    async fn any_other_path_is_not_found() {
        let loopback = IpAddr::from([127, 0, 0, 1]);
        let stream = Stream::open(SocketAddr::new(loopback, 0), loopback)
            .await
            .unwrap();
        let url = stream.paths().stream_url();
        let mut connection = get(&url, "/guess.wav").await;
        let mut response = String::new();
        connection.read_to_string(&mut response).await.unwrap();
        assert!(response.starts_with("HTTP/1.1 404"));
    }

    fn path_of(url: &str) -> String {
        format!("/{}", url.rsplit('/').next().unwrap())
    }

    #[tokio::test]
    async fn a_new_load_closes_the_old_stream_and_only_its_path_is_served() {
        let loopback = IpAddr::from([127, 0, 0, 1]);
        let stream = Stream::open(SocketAddr::new(loopback, 0), loopback)
            .await
            .unwrap();
        let first = stream.paths().stream_url();
        let mut old = get(&first, &path_of(&first)).await;
        read_header(&mut old).await;
        assert!(stream.readers().any(0));

        let (generation, second) = stream.paths().next_stream();
        assert_eq!(generation, 1);
        assert_ne!(first, second);
        let mut stale = String::new();
        get(&first, &path_of(&first))
            .await
            .read_to_string(&mut stale)
            .await
            .unwrap();
        assert!(stale.starts_with("HTTP/1.1 404"), "{stale}");

        let mut new = get(&second, &path_of(&second)).await;
        read_header(&mut new).await;
        stream
            .sender()
            .send(Packet {
                generation,
                pcm: pcm16(&[0.5, -0.5]),
            })
            .unwrap();
        let mut frame = [0u8; 4];
        new.read_exact(&mut frame).await.unwrap();
        assert_eq!(&frame, &*pcm16(&[0.5, -0.5]));
        let mut rest = Vec::new();
        old.read_to_end(&mut rest).await.unwrap();
        assert!(rest.is_empty(), "the old load hears nothing of the new one");
        counts(&stream, 1).await;
        assert!(stream.readers().any(1) && !stream.readers().any(0));
    }

    #[tokio::test]
    async fn the_cover_is_served_whole_under_its_own_path() {
        let loopback = IpAddr::from([127, 0, 0, 1]);
        let stream = Stream::open(SocketAddr::new(loopback, 0), loopback)
            .await
            .unwrap();
        let cover = Artwork {
            bytes: Arc::from(&b"\x89PNG cover"[..]),
            mime: "image/png",
        };
        let url = stream.paths().artwork_url(&cover).unwrap();
        assert_eq!(stream.paths().artwork_url(&cover), Some(url.clone()));
        let mut response = Vec::new();
        get(&url, &path_of(&url))
            .await
            .read_to_end(&mut response)
            .await
            .unwrap();
        let text = String::from_utf8_lossy(&response).into_owned();
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"), "{text}");
        assert!(text.contains("Content-Type: image/png\r\n"));
        assert!(text.contains("Content-Length: 10\r\n"));
        assert!(response.ends_with(b"\x89PNG cover"));

        let other = Artwork {
            bytes: Arc::from(&b"\xff\xd8 other"[..]),
            mime: "image/jpeg",
        };
        assert_ne!(stream.paths().artwork_url(&other), Some(url.clone()));
        let mut gone = String::new();
        get(&url, &path_of(&url))
            .await
            .read_to_string(&mut gone)
            .await
            .unwrap();
        assert!(gone.starts_with("HTTP/1.1 404"));
    }

    #[tokio::test]
    async fn advancing_generation_retires_old_connections_at_capacity() {
        let loopback = IpAddr::from([127, 0, 0, 1]);
        let stream = Stream::open(SocketAddr::new(loopback, 0), loopback)
            .await
            .unwrap();
        let first = stream.paths().stream_url();
        let mut olds = Vec::new();
        for _ in 0..MAX_CONNECTIONS {
            let mut conn = get(&first, &path_of(&first)).await;
            read_header(&mut conn).await;
            olds.push(conn);
        }
        assert!(stream.readers().any(0));

        // Bump generation without sending any new PCM packets; old bodies must close
        // immediately so the replacement GET is not rejected by MAX_CONNECTIONS.
        let (generation, second) = stream.paths().next_stream();
        assert_eq!(generation, 1);
        for mut old in olds {
            let mut rest = Vec::new();
            old.read_to_end(&mut rest).await.unwrap();
            assert!(rest.is_empty());
        }
        let mut replacement = get(&second, &path_of(&second)).await;
        read_header(&mut replacement).await;
        assert!(stream.readers().any(1) && !stream.readers().any(0));
    }

    #[tokio::test]
    async fn a_new_connection_evicts_the_oldest_when_max_connections_is_reached() {
        let loopback = IpAddr::from([127, 0, 0, 1]);
        let stream = Stream::open(SocketAddr::new(loopback, 0), loopback)
            .await
            .unwrap();
        let url = stream.paths().stream_url();
        let path = path_of(&url);

        let mut stalled = Vec::new();
        for _ in 0..MAX_CONNECTIONS {
            let mut conn = get(&url, &path).await;
            read_header(&mut conn).await;
            stalled.push(conn);
        }

        // A 5th connection (receiver reconnecting) must succeed instead of being dropped.
        let mut fresh = get(&url, &path).await;
        read_header(&mut fresh).await;
        stream.sender().send(packet(pcm16(&[0.25, -0.25]))).unwrap();
        let mut frame = [0u8; 4];
        fresh.read_exact(&mut frame).await.unwrap();
        assert_eq!(&frame, &*pcm16(&[0.25, -0.25]));
        drop(stalled);
    }

    #[tokio::test]
    async fn head_and_pending_connections_do_not_evict_active_audio_reader() {
        let loopback = IpAddr::from([127, 0, 0, 1]);
        let stream = Stream::open(SocketAddr::new(loopback, 0), loopback)
            .await
            .unwrap();
        let url = stream.paths().stream_url();
        let path = path_of(&url);

        // Start one active GET audio reader.
        let mut active = get(&url, &path).await;
        read_header(&mut active).await;

        // Open more than MAX_CONNECTIONS unvalidated/pending TCP connections
        // plus a HEAD request. None of them may evict the active audio reader.
        let addr: SocketAddr = url
            .strip_prefix("http://")
            .unwrap()
            .split('/')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let mut idle_conns = Vec::new();
        for _ in 0..=MAX_CONNECTIONS {
            idle_conns.push(TcpStream::connect(addr).await.unwrap());
        }
        let mut head = TcpStream::connect(addr).await.unwrap();
        head.write_all(format!("HEAD {path} HTTP/1.1\r\nHost: localhost\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut head_resp = String::new();
        head.read_to_string(&mut head_resp).await.unwrap();
        assert!(head_resp.starts_with("HTTP/1.1 200 OK"));

        // The active audio reader must still receive audio chunks.
        stream.sender().send(packet(pcm16(&[0.5, -0.5]))).unwrap();
        let mut frame = [0u8; 4];
        active.read_exact(&mut frame).await.unwrap();
        assert_eq!(&frame, &*pcm16(&[0.5, -0.5]));
        drop(idle_conns);
    }
}
