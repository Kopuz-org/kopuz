use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use futures_util::StreamExt as _;
use prost_reflect::Value;
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, broadcast};

use crate::link::{Failure, Link};
use crate::palette;

static COMPATIBLE: AtomicBool = AtomicBool::new(true);

const MAX_CONCURRENT_CONNECTIONS: usize = 64;
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);
const HANDLER_TIMEOUT: Duration = Duration::from_secs(60);
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
const VIDEO_STEP: u64 = 1024 * 1024;
const UPLOAD_CHUNK_BYTES: usize = 256 * 1024;

pub(crate) fn set_compatible(ok: bool) {
    COMPATIBLE.store(ok, Ordering::Release);
}

pub async fn start(link: &'static Link) -> std::io::Result<String> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let token = token()?;
    let base = format!("http://127.0.0.1:{port}/{token}");
    let prefix = format!("/{token}/");
    let permits = Arc::new(Semaphore::new(MAX_CONCURRENT_CONNECTIONS));
    tokio::spawn(async move {
        loop {
            let Ok(permit) = permits.clone().acquire_owned().await else {
                return;
            };
            match listener.accept().await {
                Ok((stream, _)) => {
                    let _ = stream.set_nodelay(true);
                    let prefix = prefix.clone();
                    tokio::spawn(async move {
                        let _permit = permit;
                        if let Err(error) = serve(link, stream, &prefix).await {
                            tracing::debug!(%error, "a local request failed");
                        }
                    });
                }
                Err(error) => {
                    drop(permit);
                    tracing::warn!(%error, "the local endpoint could not accept");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    });
    Ok(base)
}

fn token() -> std::io::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| std::io::Error::other(error.to_string()))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    range: Option<String>,
    body: Vec<u8>,
    close: bool,
}

#[derive(Debug)]
enum ReadError {
    BadRequest(&'static str),
    Forbidden(&'static str),
    PayloadTooLarge(&'static str),
    Io(std::io::Error),
}

struct Response {
    status: u16,
    kind: &'static str,
    body: Bytes,
    content_length: Option<u64>,
    cache: bool,
    headers: String,
}

impl Response {
    fn json(status: u16, body: String) -> Self {
        Self {
            status,
            kind: "application/json; charset=utf-8",
            body: Bytes::from(body),
            content_length: None,
            cache: false,
            headers: String::new(),
        }
    }

    fn missing() -> Self {
        Self::json(404, "{}".to_owned())
    }

    fn method_not_allowed(allow: &str) -> Self {
        Self {
            status: 405,
            kind: "application/json; charset=utf-8",
            body: Bytes::from_static(b"{}"),
            content_length: None,
            cache: false,
            headers: format!("Allow: {allow}\r\n"),
        }
    }
}

async fn write_with_timeout(
    stream: &mut TcpStream,
    response: Response,
    head_only: bool,
    close: bool,
) -> std::io::Result<()> {
    tokio::time::timeout(WRITE_TIMEOUT, write(stream, response, head_only, close))
        .await
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "response write timeout"))?
}

async fn serve(link: &'static Link, stream: TcpStream, prefix: &str) -> std::io::Result<()> {
    let mut stream = BufReader::new(stream);
    loop {
        let read_result = match tokio::time::timeout(READ_TIMEOUT, read(&mut stream)).await {
            Ok(result) => result,
            Err(_) => return Ok(()),
        };
        let request = match read_result {
            Ok(Some(request)) => request,
            Ok(None) => return Ok(()),
            Err(ReadError::BadRequest(msg)) => {
                let _ = write_with_timeout(
                    stream.get_mut(),
                    Response::json(400, Failure::invalid(msg).json()),
                    false,
                    true,
                )
                .await;
                return Ok(());
            }
            Err(ReadError::Forbidden(msg)) => {
                let _ = write_with_timeout(
                    stream.get_mut(),
                    Response::json(403, Failure::invalid(msg).json()),
                    false,
                    true,
                )
                .await;
                return Ok(());
            }
            Err(ReadError::PayloadTooLarge(msg)) => {
                let _ = write_with_timeout(
                    stream.get_mut(),
                    Response::json(413, Failure::invalid(msg).json()),
                    false,
                    true,
                )
                .await;
                return Ok(());
            }
            Err(ReadError::Io(error)) => return Err(error),
        };
        if let Some("video") = request.path.strip_prefix(prefix)
            && request.method == "GET"
            && COMPATIBLE.load(Ordering::Acquire)
        {
            stream_video(&request, stream.get_mut(), |start, length| {
                let key = request.query.get("key").cloned();
                async move {
                    let key = key.ok_or_else(|| Failure::invalid(i18n::t("qt_video")))?;
                    fetch_video_chunk(link, key, start, Some(length)).await
                }
            })
            .await?;
            if request.close {
                return Ok(());
            }
            continue;
        }
        let response = match request.path.strip_prefix(prefix) {
            Some(route) => {
                let limit = if route == "upload" {
                    UPLOAD_TIMEOUT
                } else {
                    HANDLER_TIMEOUT
                };
                match tokio::time::timeout(limit, handle(link, &request, route)).await {
                    Ok(response) => response,
                    Err(_) => Response::json(
                        504,
                        Failure {
                            code: tonic::Code::DeadlineExceeded as i32,
                            message: "request timed out".to_owned(),
                        }
                        .json(),
                    ),
                }
            }
            None => Response::missing(),
        };
        write_with_timeout(
            stream.get_mut(),
            response,
            request.method == "HEAD",
            request.close,
        )
        .await?;
        if request.close {
            return Ok(());
        }
    }
}

async fn handle(link: &'static Link, request: &Request, route: &str) -> Response {
    if !COMPATIBLE.load(Ordering::Acquire) {
        return Response::json(
            503,
            Failure {
                code: tonic::Code::Unavailable as i32,
                message: i18n::t("daemon_unreachable"),
            }
            .json(),
        );
    }
    if let Some(name) = route.strip_prefix("call/") {
        if request.method != "POST" {
            return Response::method_not_allowed("POST");
        }
        let body = String::from_utf8_lossy(&request.body);
        return match link.call(name, &body).await {
            Ok(json) => Response::json(200, json),
            Err(failure) => Response::json(500, failure.json()),
        };
    }
    if route == "inspect-upload" {
        if request.method != "POST" {
            return Response::method_not_allowed("POST");
        }
        return match inspect_upload(&request.body).await {
            Ok(json) => Response::json(200, json),
            Err(failure) => Response::json(500, failure.json()),
        };
    }
    if route == "upload" {
        if request.method != "POST" {
            return Response::method_not_allowed("POST");
        }
        return match upload(link, &request.body).await {
            Ok(()) => Response::json(200, "{}".to_owned()),
            Err(failure) => Response::json(500, failure.json()),
        };
    }
    if !matches!(request.method.as_str(), "GET" | "HEAD") {
        return match route {
            "art" | "palette" | "video" => Response::method_not_allowed("GET, HEAD"),
            _ => Response::missing(),
        };
    }
    let artwork = request.query.get("q").map(String::as_str).unwrap_or("{}");
    let version = request.query.get("v").map(String::as_str).unwrap_or("0");
    let cache_key = format!("{version}:{artwork}");
    match route {
        "art" => match cover(link, artwork, &cache_key).await {
            Ok(bytes) if !bytes.is_empty() => Response {
                status: 200,
                kind: sniff(&bytes),
                body: bytes,
                content_length: None,
                cache: true,
                headers: String::new(),
            },
            _ => Response::missing(),
        },
        "palette" => {
            static PALETTES: Mutex<VecDeque<(String, String)>> = Mutex::new(VecDeque::new());
            if let Ok(cache) = PALETTES.lock()
                && let Some((_, json)) = cache.iter().find(|(key, _)| key == &cache_key)
            {
                return Response::json(200, json.clone());
            }
            match cover(link, artwork, &cache_key).await {
                Ok(bytes) if !bytes.is_empty() => {
                    match tokio::task::spawn_blocking(move || palette::from_image(&bytes)).await {
                        Ok(Some(json)) => {
                            if let Ok(mut cache) = PALETTES.lock() {
                                cache.retain(|(key, _)| key != &cache_key);
                                cache.push_back((cache_key, json.clone()));
                                if cache.len() > 64 {
                                    cache.pop_front();
                                }
                            }
                            Response::json(200, json)
                        }
                        _ => Response::missing(),
                    }
                }
                _ => Response::missing(),
            }
        }
        "video" if request.method == "HEAD" => match video_head(link, request).await {
            Ok(response) => response,
            Err(failure) => Response::json(500, failure.json()),
        },
        _ => Response::missing(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ByteRange {
    From { start: u64, end: Option<u64> },
    Suffix(u64),
}

fn parse_range(raw: &str) -> Result<ByteRange, ()> {
    let (unit, spec) = raw.trim().split_once('=').ok_or(())?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return Err(());
    }
    let spec = spec.trim();
    if spec.is_empty() || spec.contains(',') {
        return Err(());
    }
    let (start_str, end_str) = spec.split_once('-').ok_or(())?;
    if start_str.is_empty() {
        let suffix = end_str.parse::<u64>().map_err(|_| ())?;
        if suffix == 0 {
            return Err(());
        }
        return Ok(ByteRange::Suffix(suffix));
    }
    let start = start_str.parse::<u64>().map_err(|_| ())?;
    if end_str.is_empty() {
        return Ok(ByteRange::From { start, end: None });
    }
    let end = end_str.parse::<u64>().map_err(|_| ())?;
    if end < start {
        return Err(());
    }
    Ok(ByteRange::From {
        start,
        end: Some(end),
    })
}

fn range_last(start: u64, len: usize) -> u64 {
    start.saturating_add(len.saturating_sub(1) as u64)
}

fn video_content_type(raw: &str) -> &'static str {
    match raw {
        "video/webm" => "video/webm",
        "video/mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
}

async fn fetch_video_chunk(
    link: &'static Link,
    key: String,
    start: u64,
    length: Option<u64>,
) -> Result<proto::VideoChunk, Failure> {
    let response = link
        .kopuz_client()
        .get_video(tonic::Request::new(proto::VideoRequest {
            key,
            start,
            length,
        }))
        .await
        .map_err(Failure::from)?;
    Ok(response.into_inner())
}

async fn refuse(
    stream: &mut TcpStream,
    request: &Request,
    status: u16,
    failure: &Failure,
) -> std::io::Result<()> {
    let response = Response::json(status, failure.json());
    write_with_timeout(stream, response, false, request.close).await
}

/// AVFoundation drops a video whose range replies are shorter than it asked
/// for, so the whole range goes out, fetched one step at a time.
async fn stream_video<R: Future<Output = Result<proto::VideoChunk, Failure>>>(
    request: &Request,
    stream: &mut TcpStream,
    fetch: impl Fn(u64, u64) -> R,
) -> std::io::Result<()> {
    let fetch = |start, length| {
        let chunk = fetch(start, length);
        async move {
            tokio::time::timeout(HANDLER_TIMEOUT, chunk)
                .await
                .unwrap_or_else(|_| {
                    Err(Failure {
                        code: tonic::Code::DeadlineExceeded as i32,
                        message: "request timed out".to_owned(),
                    })
                })
        }
    };
    let status = |failure: &Failure| {
        if failure.code == tonic::Code::DeadlineExceeded as i32 {
            504
        } else {
            500
        }
    };
    let (start, end) = match request.range.as_deref().map(parse_range) {
        None => (0, None),
        Some(Ok(ByteRange::From { start, end })) => (start, end),
        Some(Ok(ByteRange::Suffix(suffix))) => match fetch(0, 1).await {
            Ok(probe) => match probe.total.filter(|&total| total > 0) {
                Some(total) => (total.saturating_sub(suffix), Some(total - 1)),
                None => {
                    let response = range_not_satisfiable(probe.total);
                    return write_with_timeout(stream, response, false, request.close).await;
                }
            },
            Err(failure) => return refuse(stream, request, status(&failure), &failure).await,
        },
        Some(Err(())) => {
            return write_with_timeout(stream, range_not_satisfiable(None), false, request.close)
                .await;
        }
    };
    let step = |offset: u64, last: Option<u64>| {
        last.map_or(VIDEO_STEP, |last| {
            last.saturating_sub(offset)
                .saturating_add(1)
                .min(VIDEO_STEP)
        })
    };
    let first = match fetch(start, step(start, end)).await {
        Ok(chunk) => chunk,
        Err(failure) => return refuse(stream, request, status(&failure), &failure).await,
    };
    if first.data.is_empty() {
        return write_with_timeout(
            stream,
            range_not_satisfiable(first.total),
            false,
            request.close,
        )
        .await;
    }
    let last = match (end, first.total) {
        (end, Some(total)) => end.unwrap_or(u64::MAX).min(total.saturating_sub(1)),
        (_, None) => range_last(start, first.data.len()),
    };
    let (status, range) = if request.range.is_some() {
        let total = first
            .total
            .map_or("*".to_owned(), |total| total.to_string());
        (
            "206 Partial Content",
            format!("Content-Range: bytes {start}-{last}/{total}\r\n"),
        )
    } else {
        ("200 OK", String::new())
    };
    let kind = video_content_type(&first.content_type);
    let length = last.saturating_sub(start).saturating_add(1);
    let connection = if request.close { "close" } else { "keep-alive" };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\nCache-Control: no-store\r\nAccept-Ranges: bytes\r\n{range}Connection: {connection}\r\n\r\n"
    );
    write_all_with_timeout(stream, head.as_bytes()).await?;
    let mut data = first.data;
    let mut offset = start;
    loop {
        write_all_with_timeout(stream, &data).await?;
        offset = offset.saturating_add(data.len() as u64);
        if offset > last {
            break;
        }
        data = fetch(offset, step(offset, Some(last)))
            .await
            .map_err(|failure| std::io::Error::other(failure.message))?
            .data;
        if data.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "truncated video stream",
            ));
        }
    }
    stream.flush().await
}

async fn write_all_with_timeout(stream: &mut TcpStream, data: &[u8]) -> std::io::Result<()> {
    tokio::time::timeout(WRITE_TIMEOUT, stream.write_all(data))
        .await
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "response write timeout"))?
}

fn range_not_satisfiable(total: Option<u64>) -> Response {
    let total = total.map_or("*".to_owned(), |total| total.to_string());
    Response {
        status: 416,
        kind: "text/plain",
        body: Bytes::new(),
        content_length: None,
        cache: false,
        headers: format!("Content-Range: bytes */{total}\r\n"),
    }
}

async fn video_head(link: &'static Link, request: &Request) -> Result<Response, Failure> {
    let key = request
        .query
        .get("key")
        .cloned()
        .ok_or_else(|| Failure::invalid(i18n::t("qt_video")))?;
    let probe = fetch_video_chunk(link, key, 0, Some(1)).await?;
    let size = probe.total.unwrap_or(probe.data.len() as u64);
    let mut response = Response {
        status: 200,
        kind: video_content_type(&probe.content_type),
        body: Bytes::new(),
        content_length: Some(size),
        cache: false,
        headers: "Accept-Ranges: bytes\r\n".to_owned(),
    };
    let Some(range) = request.range.as_deref() else {
        return Ok(response);
    };
    let (start, end) = match parse_range(range) {
        Ok(ByteRange::From { start, end }) => (start, end.unwrap_or(u64::MAX)),
        Ok(ByteRange::Suffix(suffix)) => (size.saturating_sub(suffix), u64::MAX),
        Err(()) => return Ok(range_not_satisfiable(probe.total)),
    };
    if start >= size {
        return Ok(range_not_satisfiable(probe.total));
    }
    let last = end.min(size - 1);
    response.status = 206;
    response.content_length = Some(last - start + 1);
    response.headers += &format!("Content-Range: bytes {start}-{last}/{size}\r\n");
    Ok(response)
}

struct CoverCache {
    entries: VecDeque<(String, Bytes)>,
    total_bytes: usize,
}

impl CoverCache {
    const MAX_ENTRIES: usize = 32;
    const MAX_BYTES: usize = 24 * 1024 * 1024;

    const fn new() -> Self {
        Self {
            entries: VecDeque::new(),
            total_bytes: 0,
        }
    }

    fn get(&self, key: &str) -> Option<Bytes> {
        self.entries
            .iter()
            .find(|(existing, _)| existing == key)
            .map(|(_, bytes)| bytes.clone())
    }

    fn insert(&mut self, key: String, bytes: Bytes) {
        if bytes.len() > Self::MAX_BYTES {
            return;
        }
        if let Some(pos) = self
            .entries
            .iter()
            .position(|(existing, _)| existing == &key)
            && let Some((_, old)) = self.entries.remove(pos)
        {
            self.total_bytes = self.total_bytes.saturating_sub(old.len());
        }
        self.total_bytes += bytes.len();
        self.entries.push_back((key, bytes));
        while self.entries.len() > Self::MAX_ENTRIES || self.total_bytes > Self::MAX_BYTES {
            if let Some((_, evicted)) = self.entries.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(evicted.len());
            } else {
                break;
            }
        }
    }
}

type CoverFlightResult = Result<Bytes, Arc<str>>;
type CoverFlightMap = Mutex<HashMap<String, broadcast::Sender<CoverFlightResult>>>;

struct FlightGuard<'a> {
    flights: &'a CoverFlightMap,
    key: String,
    tx: Option<broadcast::Sender<CoverFlightResult>>,
}

impl<'a> FlightGuard<'a> {
    fn new(
        flights: &'a CoverFlightMap,
        key: String,
        tx: broadcast::Sender<CoverFlightResult>,
    ) -> Self {
        Self {
            flights,
            key,
            tx: Some(tx),
        }
    }

    fn finish(mut self, result: &Result<Bytes, Failure>) {
        if let Ok(mut map) = self.flights.lock() {
            map.remove(&self.key);
        }
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(match result {
                Ok(bytes) => Ok(bytes.clone()),
                Err(failure) => Err(Arc::<str>::from(failure.message.as_str())),
            });
        }
    }
}

impl Drop for FlightGuard<'_> {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            if let Ok(mut map) = self.flights.lock() {
                map.remove(&self.key);
            }
            let _ = tx.send(Err(Arc::<str>::from("cover fetch canceled")));
        }
    }
}

async fn cover(link: &'static Link, request: &str, cache_key: &str) -> Result<Bytes, Failure> {
    static RECENT: Mutex<CoverCache> = Mutex::new(CoverCache::new());
    static IN_FLIGHT: std::sync::OnceLock<CoverFlightMap> = std::sync::OnceLock::new();
    if let Ok(recent) = RECENT.lock()
        && let Some(bytes) = recent.get(cache_key)
    {
        return Ok(bytes);
    }
    let flights = IN_FLIGHT.get_or_init(|| Mutex::new(HashMap::new()));
    let (guard, mut follower_rx) = {
        let mut map = flights
            .lock()
            .map_err(|_| Failure::invalid("cover flight lock poisoned"))?;
        if let Some(existing) = map.get(cache_key) {
            (None, Some(existing.subscribe()))
        } else {
            let (tx, _) = broadcast::channel(1);
            map.insert(cache_key.to_owned(), tx.clone());
            (
                Some(FlightGuard::new(flights, cache_key.to_owned(), tx)),
                None,
            )
        }
    };
    if let Some(rx) = follower_rx.as_mut() {
        return match rx.recv().await {
            Ok(Ok(bytes)) => Ok(bytes),
            Ok(Err(message)) => Err(Failure::invalid(message.as_ref())),
            Err(_) => Err(Failure::invalid("cover fetch canceled")),
        };
    }
    let result = async {
        let mut chunks = link.stream("GetArtwork", request).await?;
        let mut bytes = Vec::new();
        while let Some(chunk) = chunks.next().await {
            let chunk = chunk?;
            if let Some(value) = chunk.get_field_by_name("data")
                && let Value::Bytes(data) = value.as_ref()
            {
                if bytes.len().saturating_add(data.len()) > CoverCache::MAX_BYTES {
                    return Err(Failure::invalid("cover exceeds size limit"));
                }
                bytes.extend_from_slice(data);
            }
        }
        let bytes = Bytes::from(bytes);
        if !bytes.is_empty()
            && let Ok(mut recent) = RECENT.lock()
        {
            recent.insert(cache_key.to_owned(), bytes.clone());
        }
        Ok::<Bytes, Failure>(bytes)
    }
    .await;
    if let Some(guard) = guard {
        guard.finish(&result);
    }
    result
}

fn sniff(bytes: &[u8]) -> &'static str {
    match bytes {
        [0xFF, 0xD8, ..] => "image/jpeg",
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => "image/webp",
        [b'G', b'I', b'F', ..] => "image/gif",
        _ => "application/octet-stream",
    }
}

fn is_loopback_host(raw: &str) -> bool {
    let host = raw.trim();
    if let Some(rest) = host.strip_prefix('[') {
        let Some((addr, after)) = rest.split_once(']') else {
            return false;
        };
        if addr != "::1" {
            return false;
        }
        return match after {
            "" => true,
            port => port.strip_prefix(':').is_some_and(|digits| {
                !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
            }),
        };
    }
    let (name, port) = match host.split_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (host, None),
    };
    if let Some(port) = port
        && (port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost")
}

fn is_loopback_origin(raw: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw.trim()) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
}

async fn read(stream: &mut BufReader<TcpStream>) -> Result<Option<Request>, ReadError> {
    const MAX_HEAD: usize = 64 * 1024;
    let mut head = Vec::with_capacity(1024);
    while !head.ends_with(b"\r\n\r\n") {
        let remaining = MAX_HEAD.saturating_sub(head.len());
        if remaining == 0 {
            return Err(ReadError::PayloadTooLarge("request head too large"));
        }
        let n = (&mut *stream)
            .take((remaining + 1) as u64)
            .read_until(b'\n', &mut head)
            .await
            .map_err(ReadError::Io)?;
        if n == 0 {
            if head.is_empty() {
                return Ok(None);
            }
            return Err(ReadError::BadRequest("truncated request head"));
        }
        if head.len() > MAX_HEAD {
            return Err(ReadError::PayloadTooLarge("request head too large"));
        }
    }
    let head = String::from_utf8_lossy(&head);
    let mut lines = head.split("\r\n");
    let first_line = lines.next().unwrap_or_default();
    let mut first = first_line.split(' ');
    let method = first.next().unwrap_or_default().to_owned();
    let target = first.next().unwrap_or_default();
    let version = first.next().unwrap_or_default();
    if method.is_empty()
        || target.is_empty()
        || !matches!(version, "HTTP/1.1" | "HTTP/1.0")
        || first.next().is_some()
    {
        return Err(ReadError::BadRequest("malformed request line"));
    }
    let mut headers: Vec<(&str, &str)> = Vec::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(ReadError::BadRequest("malformed header"));
        };
        headers.push((name.trim(), value.trim()));
    }
    let mut host_seen = false;
    let mut content_length: Option<usize> = None;
    let mut range: Option<String> = None;
    let mut conn_close = false;
    let mut conn_keep_alive = false;
    for &(name, value) in &headers {
        if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err(ReadError::BadRequest("transfer-encoding not supported"));
        }
        if name.eq_ignore_ascii_case("host") {
            if host_seen || !is_loopback_host(value) {
                return Err(ReadError::Forbidden("invalid host header"));
            }
            host_seen = true;
        } else if name.eq_ignore_ascii_case("origin") && !is_loopback_origin(value) {
            return Err(ReadError::Forbidden("invalid origin header"));
        } else if name.eq_ignore_ascii_case("content-length") {
            if content_length.is_some() {
                return Err(ReadError::BadRequest("duplicate content-length"));
            }
            if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return Err(ReadError::BadRequest("invalid content-length"));
            }
            let parsed = value
                .parse::<usize>()
                .map_err(|_| ReadError::BadRequest("invalid content-length"))?;
            content_length = Some(parsed);
        } else if name.eq_ignore_ascii_case("range") && range.is_none() {
            range = Some(value.to_owned());
        } else if name.eq_ignore_ascii_case("connection") {
            for token in value.split(',').map(str::trim) {
                if token.eq_ignore_ascii_case("close") {
                    conn_close = true;
                } else if token.eq_ignore_ascii_case("keep-alive") {
                    conn_keep_alive = true;
                }
            }
        }
    }
    let length = content_length.unwrap_or(0);
    if length > MAX_BODY_BYTES {
        return Err(ReadError::PayloadTooLarge("request body too large"));
    }
    let mut body = Vec::with_capacity(length.min(64 * 1024));
    if length > 0 {
        (&mut *stream)
            .take(length as u64)
            .read_to_end(&mut body)
            .await
            .map_err(ReadError::Io)?;
        if body.len() != length {
            return Err(ReadError::Io(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "incomplete request body",
            )));
        }
    }
    let close = conn_close || (version == "HTTP/1.0" && !conn_keep_alive);
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let query = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(key, value)| (decode_query(key), decode_query(value)))
        .collect();
    Ok(Some(Request {
        method,
        path: decode_path(path),
        query,
        range,
        body,
        close,
    }))
}

async fn write(
    stream: &mut TcpStream,
    response: Response,
    head_only: bool,
    close: bool,
) -> std::io::Result<()> {
    let reason = match response.status {
        200 => "OK",
        206 => "Partial Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        416 => "Range Not Satisfiable",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Error",
    };
    let cache = if response.cache {
        "Cache-Control: max-age=86400\r\n"
    } else {
        "Cache-Control: no-store\r\n"
    };
    let connection = if close { "close" } else { "keep-alive" };
    let content_length = response
        .content_length
        .unwrap_or(response.body.len() as u64);
    let head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {content_length}\r\n{cache}{}Connection: {connection}\r\n\r\n",
        response.status, response.kind, response.headers
    );
    if head_only {
        stream.write_all(head.as_bytes()).await?;
    } else if response.body.len() <= 64 * 1024 {
        let mut combined = Vec::with_capacity(head.len() + response.body.len());
        combined.extend_from_slice(head.as_bytes());
        combined.extend_from_slice(&response.body);
        stream.write_all(&combined).await?;
    } else {
        stream.write_all(head.as_bytes()).await?;
        stream.write_all(&response.body).await?;
    }
    stream.flush().await
}

fn decode_path(text: &str) -> String {
    percent_decode(text, false)
}

fn decode_query(text: &str) -> String {
    percent_decode(text, true)
}

fn percent_decode(text: &str, plus_as_space: bool) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' if plus_as_space => out.push(b' '),
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(value) => {
                        out.push(value);
                        index += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            byte => out.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct UploadRequest {
    source_id: String,
    files: Vec<String>,
    album: Option<String>,
    new_album: Option<NewAlbum>,
}

#[derive(serde::Deserialize)]
struct NewAlbum {
    title: String,
    artist: Option<String>,
}

async fn inspect_upload(body: &[u8]) -> Result<String, Failure> {
    let paths: Vec<String> = serde_json::from_slice(body)
        .map_err(|error| Failure::invalid(format!("{}: {error}", i18n::t("qt_selection"))))?;
    let mut files = Vec::new();
    for path in paths {
        let metadata = tokio::fs::metadata(&path).await;
        let (size, error) = match metadata {
            Ok(info) if info.is_file() => (info.len(), None),
            Ok(_) => continue,
            Err(error) => (0, Some(error.to_string())),
        };
        files.push(serde_json::json!({ "path":path, "bytes":size, "error":error }));
    }
    Ok(serde_json::json!({ "files":files, "limit":api::MAX_MUSIC_UPLOAD_BYTES }).to_string())
}

async fn open_regular_nonblock(path: &str) -> std::io::Result<tokio::fs::File> {
    let mut options = tokio::fs::OpenOptions::new();
    options.read(true);
    #[cfg(all(
        target_os = "linux",
        any(
            target_arch = "x86_64",
            target_arch = "aarch64",
            target_arch = "x86",
            target_arch = "arm",
            target_arch = "riscv64"
        )
    ))]
    {
        options.custom_flags(0o4000);
    }
    #[cfg(target_os = "macos")]
    {
        options.custom_flags(0x0004);
    }
    options.open(path).await
}

async fn read_upload(path: &str, room: usize, album: bool) -> Result<Vec<u8>, Failure> {
    let too_large = || {
        Failure::invalid(i18n::t(if album {
            "upload_album_too_large"
        } else {
            "music_upload_too_large"
        }))
    };
    let failed = |error: std::io::Error| Failure::invalid(format!("{path}: {error}"));
    let meta = tokio::fs::metadata(path).await.map_err(failed)?;
    if !meta.is_file() {
        return Err(Failure::invalid(format!("{path}: not a regular file")));
    }
    if meta.len() > room as u64 {
        return Err(too_large());
    }
    let file = open_regular_nonblock(path).await.map_err(failed)?;
    let info = file.metadata().await.map_err(failed)?;
    if !info.is_file() {
        return Err(Failure::invalid(format!("{path}: not a regular file")));
    }
    if info.len() > room as u64 {
        return Err(too_large());
    }
    let mut content = Vec::with_capacity((info.len() as usize).min(1024 * 1024));
    file.take(room as u64 + 1)
        .read_to_end(&mut content)
        .await
        .map_err(failed)?;
    if content.len() > room {
        return Err(too_large());
    }
    Ok(content)
}

fn upload_chunks(content: Vec<u8>) -> impl Iterator<Item = Vec<u8>> {
    let mut bytes = content.into_iter();
    std::iter::from_fn(move || {
        let chunk: Vec<u8> = bytes.by_ref().take(UPLOAD_CHUNK_BYTES).collect();
        (!chunk.is_empty()).then_some(chunk)
    })
}

struct AlbumChunks {
    files: std::vec::IntoIter<api::UploadFile>,
    content: std::vec::IntoIter<u8>,
}

impl Iterator for AlbumChunks {
    type Item = proto::AlbumUploadChunk;

    fn next(&mut self) -> Option<Self::Item> {
        let content: Vec<u8> = self.content.by_ref().take(UPLOAD_CHUNK_BYTES).collect();
        if !content.is_empty() {
            return Some(proto::AlbumUploadChunk {
                content,
                ..Default::default()
            });
        }
        let file = self.files.next()?;
        let total_bytes = file.content.len() as u64;
        self.content = file.content.into_iter();
        Some(proto::AlbumUploadChunk {
            filename: file.filename,
            total_bytes,
            ..Default::default()
        })
    }
}

async fn upload_single_track(
    link: &'static Link,
    source_id: String,
    filename: String,
    content: Vec<u8>,
    album: Option<String>,
) -> Result<(), Failure> {
    if content.is_empty() || content.len() > api::MAX_MUSIC_UPLOAD_BYTES {
        return Err(Failure::invalid(i18n::t("music_upload_too_large")));
    }
    let header = proto::TrackUploadChunk {
        source_id,
        filename,
        total_bytes: content.len() as u64,
        content: Vec::new(),
        album: album.filter(|value| !value.is_empty()),
    };
    let chunks = upload_chunks(content).map(|content| proto::TrackUploadChunk {
        content,
        ..Default::default()
    });
    let stream = futures_util::stream::iter(std::iter::once(header).chain(chunks));
    link.kopuz_client()
        .upload_track(tonic::Request::new(stream))
        .await
        .map_err(Failure::from)?;
    Ok(())
}

async fn upload(link: &'static Link, body: &[u8]) -> Result<(), Failure> {
    let request: UploadRequest = serde_json::from_slice(body)
        .map_err(|error| Failure::invalid(format!("{}: {error}", i18n::t("qt_upload"))))?;
    match request.new_album {
        Some(album) => {
            let mut files = Vec::with_capacity(request.files.len());
            let mut room = api::MAX_MUSIC_UPLOAD_BYTES;
            for path in &request.files {
                let content = read_upload(path, room, true).await?;
                if content.is_empty() {
                    return Err(Failure::invalid(format!("{path}: file is empty")));
                }
                room -= content.len();
                let filename = std::path::Path::new(path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.clone());
                files.push(api::UploadFile { filename, content });
            }
            let total: usize = files.iter().map(|file| file.content.len()).sum();
            if total == 0 || total > api::MAX_MUSIC_UPLOAD_BYTES {
                return Err(Failure::invalid(i18n::t("upload_album_too_large")));
            }
            let header = proto::AlbumUploadChunk {
                source_id: request.source_id,
                title: album.title,
                artist: album.artist.filter(|artist| !artist.is_empty()),
                total_bytes: total as u64,
                ..Default::default()
            };
            let chunks = AlbumChunks {
                files: files.into_iter(),
                content: Vec::new().into_iter(),
            };
            let stream = futures_util::stream::iter(std::iter::once(header).chain(chunks));
            link.kopuz_client()
                .upload_album(tonic::Request::new(stream))
                .await
                .map_err(Failure::from)?;
            Ok(())
        }
        None => {
            for path in &request.files {
                let content = read_upload(path, api::MAX_MUSIC_UPLOAD_BYTES, false).await?;
                let filename = std::path::Path::new(path)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.clone());
                upload_single_track(
                    link,
                    request.source_id.clone(),
                    filename,
                    content,
                    request.album.clone(),
                )
                .await?;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ByteRange, CoverFlightMap, FlightGuard, VIDEO_STEP, inspect_upload, is_loopback_host,
        is_loopback_origin, parse_range, range_last, read, read_upload, stream_video,
    };
    use std::collections::HashMap;
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, BufReader};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::sync::broadcast;

    async fn read_raw(raw: &'static [u8]) -> Result<Option<super::Request>, super::ReadError> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let writer = tokio::spawn(async move {
            let mut client = TcpStream::connect(addr).await.unwrap();
            let _ = client.write_all(raw).await;
            let _ = client.shutdown().await;
        });
        let (server, _) = listener.accept().await.unwrap();
        let mut reader = BufReader::new(server);
        let result = read(&mut reader).await;
        let _ = writer.await;
        result
    }

    #[tokio::test]
    async fn rejects_oversized_unterminated_header_line() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let writer = tokio::spawn(async move {
            let mut client = TcpStream::connect(addr).await.unwrap();
            let _ = client.write_all(&vec![b'A'; 70 * 1024]).await;
        });
        let (server, _) = listener.accept().await.unwrap();
        let mut reader = BufReader::new(server);
        assert!(read(&mut reader).await.is_err());
        writer.abort();
    }

    #[tokio::test]
    async fn rejects_malformed_framing_and_honors_connection_close() {
        assert!(
            read_raw(b"POST /t/call/Ping HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\n{}")
                .await
                .is_err()
        );
        assert!(
            read_raw(b"POST /t/call/Ping HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nContent-Length: abc\r\n\r\n")
                .await
                .is_err()
        );
        assert!(
            read_raw(b"POST /t/call/Ping HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n")
                .await
                .is_err()
        );
        assert!(
            read_raw(
                b"POST /t/upload HTTP/1.1\r\nHost: evil.example\r\nContent-Length: 2\r\n\r\n{}"
            )
            .await
            .is_err()
        );
        assert!(
            read_raw(b"POST /t/upload HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nOrigin: https://evil.example\r\nContent-Length: 2\r\n\r\n{}")
                .await
                .is_err()
        );
        let req =
            read_raw(b"GET /t/art HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nConnection: close\r\n\r\n")
                .await
                .unwrap()
                .unwrap();
        assert!(req.close);
        assert_eq!(req.method, "GET");
    }

    async fn request_video(range: Option<&str>) -> (String, Vec<u8>) {
        let file: Vec<u8> = (0..VIDEO_STEP * 5 / 2).map(|at| (at % 251) as u8).collect();
        let request = super::Request {
            method: "GET".to_owned(),
            path: String::new(),
            query: HashMap::new(),
            range: range.map(str::to_owned),
            body: Vec::new(),
            close: true,
        };
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (mut server, _) = listener.accept().await.unwrap();
        let serve = async {
            stream_video(&request, &mut server, |start, length| {
                let total = file.len() as u64;
                let end = (start + length).min(total);
                std::future::ready(Ok(proto::VideoChunk {
                    content_type: "video/mp4".to_owned(),
                    start,
                    total: Some(total),
                    data: file[start.min(end) as usize..end as usize].to_vec(),
                }))
            })
            .await
            .unwrap();
            server.shutdown().await.unwrap();
        };
        let mut raw = Vec::new();
        let (_, read) = tokio::join!(serve, client.read_to_end(&mut raw));
        read.unwrap();
        let split = raw.windows(4).position(|at| at == b"\r\n\r\n").unwrap() + 4;
        (
            String::from_utf8(raw[..split].to_vec()).unwrap(),
            raw[split..].to_vec(),
        )
    }

    #[tokio::test]
    async fn video_ranges_arrive_whole() {
        let total = VIDEO_STEP * 5 / 2;
        for (range, start, last) in [
            (Some(format!("bytes=0-{}", total - 1)), 0, total - 1),
            (Some("bytes=0-1".to_owned()), 0, 1),
            (Some("bytes=700-".to_owned()), 700, total - 1),
            (Some("bytes=-900".to_owned()), total - 900, total - 1),
            (Some(format!("bytes=5-{}", total * 2)), 5, total - 1),
            (None, 0, total - 1),
        ] {
            let (head, body) = request_video(range.as_deref()).await;
            let length = last - start + 1;
            assert_eq!(body.len() as u64, length, "{range:?}");
            assert!(head.contains(&format!("Content-Length: {length}\r\n")));
            assert!(
                body.iter()
                    .zip(start..)
                    .all(|(byte, at)| *byte == (at % 251) as u8)
            );
            assert_eq!(
                head.contains(&format!("Content-Range: bytes {start}-{last}/{total}\r\n")),
                range.is_some()
            );
        }
        let (head, _) = request_video(Some(&format!("bytes={total}-"))).await;
        assert!(head.starts_with("HTTP/1.1 416"));
    }

    #[test]
    fn parses_ranges_and_saturates_near_u64_max() {
        assert_eq!(
            parse_range("bytes=0-1023"),
            Ok(ByteRange::From {
                start: 0,
                end: Some(1023)
            })
        );
        assert_eq!(
            parse_range("bytes=500-"),
            Ok(ByteRange::From {
                start: 500,
                end: None
            })
        );
        assert_eq!(parse_range("bytes=-512"), Ok(ByteRange::Suffix(512)));
        assert!(parse_range("bytes=10-5").is_err());
        assert!(parse_range("bytes=-0").is_err());
        assert!(parse_range("items=0-10").is_err());
        assert_eq!(range_last(u64::MAX, 10), u64::MAX);
        assert_eq!(range_last(0, 10), 9);
    }

    #[test]
    fn validates_loopback_hosts_and_origins() {
        assert!(is_loopback_host("127.0.0.1"));
        assert!(is_loopback_host("127.0.0.1:12345"));
        assert!(is_loopback_host("localhost:8080"));
        assert!(is_loopback_host("[::1]:8080"));
        assert!(!is_loopback_host("example.com"));
        assert!(!is_loopback_host("127.0.0.1.evil.com"));
        assert!(is_loopback_origin("http://127.0.0.1:9999"));
        assert!(is_loopback_origin("http://localhost:9999"));
        assert!(!is_loopback_origin("https://evil.example"));
    }

    #[tokio::test]
    async fn flight_guard_cleans_up_in_flight_on_drop() {
        let flights: CoverFlightMap = Mutex::new(HashMap::new());
        let (tx, mut rx) = broadcast::channel(1);
        flights.lock().unwrap().insert("k".to_owned(), tx.clone());
        {
            let _guard = FlightGuard::new(&flights, "k".to_owned(), tx);
        }
        assert!(!flights.lock().unwrap().contains_key("k"));
        let msg = rx.recv().await.unwrap();
        assert!(msg.is_err());
    }

    #[tokio::test]
    async fn upload_selection_checks_size_before_reading() -> Result<(), String> {
        let path = "Cargo.toml";
        let expected = tokio::fs::read(path).await.unwrap();
        let reply = inspect_upload(br#"["Cargo.toml", "src", "missing-audio-file"]"#)
            .await
            .map_err(|error| error.message)?;
        let data: serde_json::Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(data["files"][0]["bytes"], expected.len());
        assert!(data["files"][1]["error"].is_string());
        assert_eq!(data["limit"], api::MAX_MUSIC_UPLOAD_BYTES);
        assert!(read_upload(path, expected.len() - 1, false).await.is_err());
        assert!(read_upload(path, expected.len() - 1, true).await.is_err());
        assert_eq!(
            read_upload(path, expected.len(), false)
                .await
                .map_err(|error| error.message)?,
            expected
        );
        assert!(read_upload("src", 1024, false).await.is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn read_upload_rejects_fifo_without_hanging() {
        let temp = tempfile::tempdir().unwrap();
        let fifo = temp.path().join("pipe.audio");
        let status = std::process::Command::new("mkfifo").arg(&fifo).status();
        if !status.is_ok_and(|s| s.success()) {
            return;
        }
        let path = fifo.to_string_lossy().into_owned();
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            read_upload(&path, 1024, false),
        )
        .await
        .expect("read_upload must not hang on FIFO");
        assert!(result.is_err());
    }
}
