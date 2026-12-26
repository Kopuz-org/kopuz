//! Minimal HLS assembler for SoundCloud Go+ AAC streams.
//!
//! SoundCloud's high-quality (256 kbps AAC) transcoding is delivered as an HLS
//! media playlist of fragmented-MP4 segments rather than one progressive file.
//! Symphonia has no HLS demuxer, but a CMAF/fMP4 HLS stream is just an optional
//! init segment (`#EXT-X-MAP`) followed by media fragments — concatenating them
//! in order yields a single valid fMP4 byte stream the `isomp4` reader decodes.
//!
//! This downloads the playlist and fetches its segments with bounded
//! concurrency, per-segment retry with backoff, and cancellation support,
//! returning the assembled bytes in segment order.

use std::io::{Error, ErrorKind, Read as _, Result};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

/// Upper bound on the assembled stream size. A single track's AAC stream is a
/// few tens of MiB; this 1 GiB cap guards against a malformed/malicious
/// playlist driving unbounded in-memory growth.
const MAX_TOTAL_BYTES: usize = 1024 * 1024 * 1024;
const MAX_CONCURRENT_SEGMENTS: usize = 6;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const RETRY_BACKOFFS: [Duration; 2] = [Duration::from_millis(200), Duration::from_millis(600)];
const CANCEL_POLL_STEP: Duration = Duration::from_millis(25);

/// A client that fails to build is no reason to fetch unguarded.
fn client(guard: Option<utils::http::Guard>) -> Result<reqwest::blocking::Client> {
    utils::http::guarded_blocking_builder(guard)
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|e| Error::other(format!("HLS client: {e}")))
}

/// Fetch an HLS media-playlist URL and concatenate its init + media segments
/// into one contiguous (fMP4) byte buffer.
/// Every request, segments included, is held to `guard`.
pub fn assemble(
    playlist_url: &str,
    user_agent: Option<&str>,
    guard: Option<utils::http::Guard>,
) -> Result<Vec<u8>> {
    let cancel = AtomicBool::new(false);
    assemble_cancellable(playlist_url, user_agent, guard, &cancel)
}

/// Same as [`assemble`], aborting promptly if `cancel` becomes `true`.
pub fn assemble_cancellable(
    playlist_url: &str,
    user_agent: Option<&str>,
    guard: Option<utils::http::Guard>,
    cancel: &AtomicBool,
) -> Result<Vec<u8>> {
    if cancel.load(Ordering::Acquire) {
        return Err(Error::new(ErrorKind::Interrupted, "HLS download cancelled"));
    }

    let http = client(guard.clone())?;

    let mut playlist_req = http.get(playlist_url);
    if let Some(ua) = user_agent {
        playlist_req = playlist_req.header("User-Agent", ua);
    }
    let playlist = playlist_req
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.text())
        .map_err(|e| {
            if cancel.load(Ordering::Acquire) {
                Error::new(ErrorKind::Interrupted, "HLS download cancelled")
            } else {
                Error::other(format!("HLS playlist fetch: {}", e.without_url()))
            }
        })?;

    if cancel.load(Ordering::Acquire) {
        return Err(Error::new(ErrorKind::Interrupted, "HLS download cancelled"));
    }

    let segments = parse_segment_urls(&playlist, playlist_url);
    if segments.is_empty() {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "HLS playlist had no segments",
        ));
    }

    if let Some(guard) = &guard {
        for url in &segments {
            let allowed = reqwest::Url::parse(url)
                .is_ok_and(|parsed| utils::http::within(guard.as_ref(), &parsed));
            if !allowed {
                return Err(Error::new(
                    ErrorKind::PermissionDenied,
                    "an HLS segment is on a host its plugin may not reach",
                ));
            }
        }
    }

    let count = segments.len();
    let workers = count.min(MAX_CONCURRENT_SEGMENTS);
    let next_idx = AtomicUsize::new(0);
    let total_bytes = AtomicUsize::new(0);
    let abort = AtomicBool::new(false);
    let slots: Mutex<Vec<Option<Vec<u8>>>> = Mutex::new(vec![None; count]);
    let first_error: Mutex<Option<Error>> = Mutex::new(None);

    let record_error = |err: Error| {
        let mut slot = first_error
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if slot.is_none() {
            *slot = Some(err);
        }
        drop(slot);
        abort.store(true, Ordering::Release);
    };

    let run_worker = || loop {
        if abort.load(Ordering::Acquire) || cancel.load(Ordering::Acquire) {
            return;
        }
        let idx = next_idx.fetch_add(1, Ordering::Relaxed);
        if idx >= count {
            return;
        }
        match fetch_segment_with_retry(
            &http,
            &segments[idx],
            user_agent,
            &total_bytes,
            &abort,
            cancel,
        ) {
            Ok(bytes) => {
                let mut guard = slots
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                guard[idx] = Some(bytes);
            }
            Err(err) => {
                record_error(err);
                return;
            }
        }
    };

    std::thread::scope(|scope| {
        let mut spawned = 0usize;
        for _ in 0..workers {
            match std::thread::Builder::new()
                .name("kopuz-hls-seg".into())
                .spawn_scoped(scope, run_worker)
            {
                Ok(_) => spawned += 1,
                Err(error) => {
                    tracing::warn!(%error, spawned, "could not spawn additional HLS segment worker");
                    break;
                }
            }
        }
        if spawned == 0 {
            run_worker();
        }
    });

    if let Some(err) = first_error
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
    {
        return Err(err);
    }
    if cancel.load(Ordering::Acquire) {
        return Err(Error::new(ErrorKind::Interrupted, "HLS download cancelled"));
    }

    let parts = slots
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let capacity = total_bytes.load(Ordering::Acquire).min(MAX_TOTAL_BYTES);
    let mut out = Vec::with_capacity(capacity);
    for part in parts {
        let Some(bytes) = part else {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "HLS segment missing after download",
            ));
        };
        if out.len().saturating_add(bytes.len()) > MAX_TOTAL_BYTES {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "HLS stream exceeds maximum allowed size",
            ));
        }
        out.extend_from_slice(&bytes);
    }
    Ok(out)
}

/// Tracks bytes reserved against the shared `MAX_TOTAL_BYTES` budget for a
/// single segment read attempt, releasing them automatically if the read fails
/// or retries before `commit()`.
struct BudgetGuard<'a> {
    total: &'a AtomicUsize,
    reserved: usize,
}

impl<'a> BudgetGuard<'a> {
    fn new(total: &'a AtomicUsize) -> Self {
        Self { total, reserved: 0 }
    }

    fn try_reserve(&mut self, bytes: usize) -> Result<()> {
        let mut current = self.total.load(Ordering::Acquire);
        loop {
            let next = current.saturating_add(bytes);
            if next > MAX_TOTAL_BYTES {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    "HLS stream exceeds maximum allowed size",
                ));
            }
            match self.total.compare_exchange_weak(
                current,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    self.reserved = self.reserved.saturating_add(bytes);
                    return Ok(());
                }
                Err(actual) => current = actual,
            }
        }
    }

    fn commit(mut self) {
        self.reserved = 0;
    }
}

impl Drop for BudgetGuard<'_> {
    fn drop(&mut self) {
        if self.reserved > 0 {
            self.total.fetch_sub(self.reserved, Ordering::AcqRel);
        }
    }
}

fn read_response_bounded(
    mut response: reqwest::blocking::Response,
    total_bytes: &AtomicUsize,
    abort: &AtomicBool,
    cancel: &AtomicBool,
) -> Result<Vec<u8>> {
    let mut budget = BudgetGuard::new(total_bytes);
    let mut out = Vec::new();
    let mut chunk = [0u8; 32 * 1024];
    let deadline = std::time::Instant::now() + REQUEST_TIMEOUT;
    loop {
        if abort.load(Ordering::Acquire) || cancel.load(Ordering::Acquire) {
            return Err(Error::new(ErrorKind::Interrupted, "HLS download cancelled"));
        }
        if std::time::Instant::now() >= deadline {
            return Err(Error::new(
                ErrorKind::TimedOut,
                "HLS segment body timed out",
            ));
        }
        let n = response.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        budget.try_reserve(n)?;
        out.extend_from_slice(&chunk[..n]);
    }
    budget.commit();
    Ok(out)
}

fn fetch_segment_with_retry(
    http: &reqwest::blocking::Client,
    url: &str,
    user_agent: Option<&str>,
    total_bytes: &AtomicUsize,
    abort: &AtomicBool,
    cancel: &AtomicBool,
) -> Result<Vec<u8>> {
    let mut attempt = 0usize;
    loop {
        if abort.load(Ordering::Acquire) || cancel.load(Ordering::Acquire) {
            return Err(Error::new(ErrorKind::Interrupted, "HLS download cancelled"));
        }
        let mut req = http.get(url);
        if let Some(ua) = user_agent {
            req = req.header("User-Agent", ua);
        }
        match req.send().and_then(|r| r.error_for_status()) {
            Ok(resp) => match read_response_bounded(resp, total_bytes, abort, cancel) {
                Ok(bytes) => return Ok(bytes),
                Err(err)
                    if matches!(err.kind(), ErrorKind::InvalidData | ErrorKind::Interrupted) =>
                {
                    return Err(err);
                }
                Err(err) => {
                    if attempt < RETRY_BACKOFFS.len() {
                        let delay = RETRY_BACKOFFS[attempt];
                        attempt += 1;
                        tracing::debug!(
                            attempt,
                            ?delay,
                            error = %err,
                            "retrying HLS segment after body read error"
                        );
                        if !sleep_cancellable(delay, abort, cancel) {
                            return Err(Error::new(
                                ErrorKind::Interrupted,
                                "HLS download cancelled",
                            ));
                        }
                        continue;
                    }
                    return Err(Error::other(format!("HLS segment body read: {err}")));
                }
            },
            Err(err) => {
                if cancel.load(Ordering::Acquire) {
                    return Err(Error::new(ErrorKind::Interrupted, "HLS download cancelled"));
                }
                let retryable = is_retryable(&err);
                if retryable && attempt < RETRY_BACKOFFS.len() {
                    let delay = RETRY_BACKOFFS[attempt];
                    attempt += 1;
                    tracing::debug!(
                        attempt,
                        ?delay,
                        error = %err.without_url(),
                        "retrying HLS segment"
                    );
                    if !sleep_cancellable(delay, abort, cancel) {
                        return Err(Error::new(ErrorKind::Interrupted, "HLS download cancelled"));
                    }
                    continue;
                }
                return Err(Error::other(format!(
                    "HLS segment fetch: {}",
                    err.without_url()
                )));
            }
        }
    }
}

fn is_retryable(err: &reqwest::Error) -> bool {
    match err.status() {
        Some(status) => {
            status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error()
        }
        None => err.is_timeout() || err.is_connect() || err.is_request() || err.is_body(),
    }
}

fn sleep_cancellable(delay: Duration, abort: &AtomicBool, cancel: &AtomicBool) -> bool {
    let mut remaining = delay;
    while !remaining.is_zero() {
        if abort.load(Ordering::Acquire) || cancel.load(Ordering::Acquire) {
            return false;
        }
        let step = remaining.min(CANCEL_POLL_STEP);
        std::thread::sleep(step);
        remaining = remaining.saturating_sub(step);
    }
    !(abort.load(Ordering::Acquire) || cancel.load(Ordering::Acquire))
}

/// Extract the ordered list of absolute segment URLs from a media playlist: the
/// optional `#EXT-X-MAP` init segment first, then each media segment line.
fn parse_segment_urls(playlist: &str, playlist_url: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for raw in playlist.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
            if let Some(uri) = extract_attr_uri(rest) {
                urls.push(resolve_url(playlist_url, &uri));
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        urls.push(resolve_url(playlist_url, line));
    }
    urls
}

/// Pull `URI="…"` out of an `#EXT-X-MAP` attribute list.
fn extract_attr_uri(attrs: &str) -> Option<String> {
    let start = attrs.find("URI=\"")? + 5;
    let rest = &attrs[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// Resolve a possibly-relative segment reference against the playlist URL.
fn resolve_url(base: &str, reference: &str) -> String {
    reqwest::Url::parse(base)
        .ok()
        .and_then(|url| url.join(reference).ok())
        .map(String::from)
        .unwrap_or_else(|| reference.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::Arc;

    #[test]
    fn parses_map_and_segments_in_order() {
        let playlist = "#EXTM3U\n\
            #EXT-X-MAP:URI=\"https://cdn.sndcdn.com/init.mp4\"\n\
            #EXTINF:6.0,\n\
            https://cdn.sndcdn.com/seg0.mp4\n\
            #EXTINF:6.0,\n\
            https://cdn.sndcdn.com/seg1.mp4\n\
            #EXT-X-ENDLIST\n";
        let urls = parse_segment_urls(playlist, "https://api.soundcloud.com/media/x/playlist.m3u8");
        assert_eq!(
            urls,
            vec![
                "https://cdn.sndcdn.com/init.mp4",
                "https://cdn.sndcdn.com/seg0.mp4",
                "https://cdn.sndcdn.com/seg1.mp4",
            ]
        );
    }

    #[test]
    fn resolves_relative_and_absolute_paths() {
        let base = "https://cf.sndcdn.com/media/abc/def/playlist.m3u8?token=xyz";
        assert_eq!(
            resolve_url(base, "seg1.mp4"),
            "https://cf.sndcdn.com/media/abc/def/seg1.mp4"
        );
        assert_eq!(
            resolve_url(base, "/other/seg2.mp4"),
            "https://cf.sndcdn.com/other/seg2.mp4"
        );
        assert_eq!(
            resolve_url(base, "https://x.com/s.mp4"),
            "https://x.com/s.mp4"
        );

        assert_eq!(
            resolve_url("https://host.com", "seg.mp4"),
            "https://host.com/seg.mp4"
        );
        assert_eq!(
            resolve_url("https://host.com?token=z", "seg.mp4"),
            "https://host.com/seg.mp4"
        );
    }

    fn read_path(stream: &std::net::TcpStream) -> String {
        let mut reader = BufReader::new(stream);
        let mut first = String::new();
        let _ = reader.read_line(&mut first);
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" || line == "\n" {
                break;
            }
        }
        first.split_whitespace().nth(1).unwrap_or("/").to_string()
    }

    #[test]
    fn concurrent_segments_preserve_order_and_retry_transient_failures() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let seg1_attempts = Arc::new(AtomicUsize::new(0));
        let seg1_attempts_srv = seg1_attempts.clone();

        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let seg1_attempts = seg1_attempts_srv.clone();
                std::thread::spawn(move || {
                    let mut stream = stream;
                    let path = read_path(&stream);
                    let (status, body): (&str, Vec<u8>) = match path.as_str() {
                        "/playlist.m3u8" => (
                            "200 OK",
                            b"#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\nseg0.mp4\nseg1.mp4\nseg2.mp4\n"
                                .to_vec(),
                        ),
                        "/init.mp4" => {
                            std::thread::sleep(Duration::from_millis(40));
                            ("200 OK", b"[INIT]".to_vec())
                        }
                        "/seg0.mp4" => ("200 OK", b"[SEG0]".to_vec()),
                        "/seg1.mp4" => {
                            if seg1_attempts.fetch_add(1, Ordering::SeqCst) == 0 {
                                ("503 Service Unavailable", b"retry".to_vec())
                            } else {
                                ("200 OK", b"[SEG1]".to_vec())
                            }
                        }
                        "/seg2.mp4" => ("200 OK", b"[SEG2]".to_vec()),
                        _ => ("404 Not Found", Vec::new()),
                    };
                    let head = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&body);
                });
            }
        });

        let bytes = assemble(&format!("http://{addr}/playlist.m3u8"), None, None)
            .expect("HLS assemble succeeds with retry");
        assert_eq!(bytes, b"[INIT][SEG0][SEG1][SEG2]");
        assert_eq!(seg1_attempts.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn cancellation_aborts_hls_assembly() {
        let cancel = AtomicBool::new(true);
        let err = assemble_cancellable("http://127.0.0.1:1/playlist.m3u8", None, None, &cancel)
            .expect_err("cancelled");
        assert_eq!(err.kind(), ErrorKind::Interrupted);
    }
}
