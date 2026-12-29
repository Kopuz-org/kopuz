use std::cmp::min;
use std::collections::VecDeque;
use std::io::{Error as IoError, ErrorKind, Read, Result as IoResult, Seek, SeekFrom};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;
use tracing::Instrument;

const MIN_PREBUFFER_BYTES: usize = 256 * 1024;
const RADIO_PREBUFFER_BYTES: usize = 16 * 1024;

const MIN_BUFFER_AHEAD: usize = 128 * 1024;

const MAX_BUFFER_SIZE: usize = 1024 * 1024 * 1024;
/// Upper bound on unread bytes buffered for a live radio stream so a paused or
/// slow reader never grows memory without limit.
const RADIO_MAX_BUFFER_BYTES: usize = 4 * 1024 * 1024;
const PROGRESS_REPORT_STEP: usize = 64 * 1024;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// Reports one downloaded byte range as `[start, end)` plus the total length
/// when the server exposes it.
pub type BufferProgressCallback = Arc<dyn Fn(u64, u64, Option<u64>) + Send + Sync>;

/// A track's whole file, as its stream downloaded it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Captured {
    pub bytes: Vec<u8>,
    pub content_type: Option<String>,
}

/// Takes a stream's whole file once every byte has arrived; a stream dropped or cut short first drops it uncalled.
pub type CompleteSink = Box<dyn FnOnce(Captured) + Send>;

enum BufferStorage {
    Track(Vec<u8>),
    Radio {
        ring: VecDeque<u8>,
        base_offset: u64,
        max_bytes: usize,
    },
}

impl BufferStorage {
    fn base_offset(&self) -> u64 {
        match self {
            Self::Track(_) => 0,
            Self::Radio { base_offset, .. } => *base_offset,
        }
    }

    fn end_offset(&self) -> u64 {
        match self {
            Self::Track(buf) => buf.len() as u64,
            Self::Radio {
                ring, base_offset, ..
            } => base_offset.saturating_add(ring.len() as u64),
        }
    }

    fn ahead_threshold(&self, configured: usize) -> usize {
        match self {
            Self::Track(_) => configured,
            Self::Radio { max_bytes, .. } => configured.min(*max_bytes),
        }
    }

    /// Append bytes from the network. Track storage fails if the 1 GiB cap
    /// would be exceeded; radio storage stays bounded by evicting the oldest
    /// bytes when unread data outruns `max_bytes`.
    fn push(&mut self, data: &[u8]) -> Result<(), ()> {
        match self {
            Self::Track(buf) => {
                if buf.len().saturating_add(data.len()) > MAX_BUFFER_SIZE {
                    return Err(());
                }
                buf.extend_from_slice(data);
                Ok(())
            }
            Self::Radio {
                ring,
                base_offset,
                max_bytes,
            } => {
                let cap = (*max_bytes).max(1);
                if data.len() >= cap {
                    let dropped = ring.len() + (data.len() - cap);
                    ring.clear();
                    ring.extend(&data[data.len() - cap..]);
                    *base_offset = base_offset.saturating_add(dropped as u64);
                } else {
                    let overflow = ring.len().saturating_add(data.len()).saturating_sub(cap);
                    if overflow > 0 {
                        ring.drain(..overflow);
                        *base_offset = base_offset.saturating_add(overflow as u64);
                    }
                    ring.extend(data);
                }
                Ok(())
            }
        }
    }

    fn read_at(&mut self, pos: &mut u64, buf: &mut [u8]) -> usize {
        match self {
            Self::Track(data) => {
                let len = data.len() as u64;
                if *pos >= len {
                    return 0;
                }
                let available = (len - *pos) as usize;
                let to_read = min(buf.len(), available);
                let start = *pos as usize;
                buf[..to_read].copy_from_slice(&data[start..start + to_read]);
                *pos += to_read as u64;
                to_read
            }
            Self::Radio {
                ring, base_offset, ..
            } => {
                if *pos < *base_offset {
                    *pos = *base_offset;
                }
                let offset = (*pos - *base_offset) as usize;
                if offset >= ring.len() {
                    return 0;
                }
                let available = ring.len() - offset;
                let to_read = min(buf.len(), available);

                let (first, second) = ring.as_slices();
                if offset < first.len() {
                    let from_first = min(to_read, first.len() - offset);
                    buf[..from_first].copy_from_slice(&first[offset..offset + from_first]);
                    let rem = to_read - from_first;
                    if rem > 0 {
                        buf[from_first..to_read].copy_from_slice(&second[..rem]);
                    }
                } else {
                    let second_offset = offset - first.len();
                    buf[..to_read].copy_from_slice(&second[second_offset..second_offset + to_read]);
                }

                *pos += to_read as u64;
                let consumed = (*pos - *base_offset) as usize;
                ring.drain(..consumed);
                *base_offset += consumed as u64;
                to_read
            }
        }
    }

    fn clone_track_bytes(&self) -> Option<Vec<u8>> {
        match self {
            Self::Track(buf) => Some(buf.clone()),
            Self::Radio { .. } => None,
        }
    }
}

/// Shared state between the async downloader and sync readers.
///
/// Fields:
/// - `storage`: accumulated audio bytes (full `Vec` for tracks, bounded ring for radio)
/// - `done`: HTTP stream finished (success or error)
/// - `error`: reason for failure, if any
/// - `total_size`: Content-Length header value (may be unknown for radio/streams)
/// - `response_ready`: response headers arrived, even when no Content-Length exists
/// - `prebuffer_ready`: enough data buffered to start playback safely
struct SharedState {
    storage: BufferStorage,
    done: bool,
    error: Option<(ErrorKind, String)>,
    total_size: Option<u64>,
    response_ready: bool,
    prebuffer_ready: bool,
}

pub struct StreamBuffer {
    state: Arc<(Mutex<SharedState>, Condvar)>,
    pos: u64,
    ahead_threshold: usize,
    download_task: Option<tokio::task::AbortHandle>,
}

impl Drop for StreamBuffer {
    fn drop(&mut self) {
        if let Some(handle) = self.download_task.take() {
            handle.abort();
        }
    }
}

fn configured(
    builder: reqwest::ClientBuilder,
    user_agent: Option<String>,
) -> reqwest::Result<reqwest::Client> {
    let ua = user_agent.unwrap_or_else(|| concat!("Kopuz/", env!("CARGO_PKG_VERSION")).to_string());
    builder
        .tcp_nodelay(true)
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .user_agent(ua)
        .build()
}

fn guarded_redirect_policy(guard: utils::http::Guard) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= 10 {
            return attempt.error("too many redirects");
        }
        if !utils::http::within(guard.as_ref(), attempt.url()) {
            return attempt.error("redirected to a host its plugin may not reach");
        }
        let carries_legacy = crate::subsonic::url_has_legacy_password(attempt.url().as_str())
            || attempt
                .previous()
                .iter()
                .any(|prev| crate::subsonic::url_has_legacy_password(prev.as_str()));
        if carries_legacy && !attempt.url().scheme().eq_ignore_ascii_case("https") {
            return attempt.error("refusing non-https redirect for legacy Subsonic auth");
        }
        attempt.follow()
    })
}

/// The client a progressive stream of a track is fetched with.
pub fn stream_client(user_agent: Option<String>) -> reqwest::Client {
    configured(
        utils::http::builder().redirect(crate::subsonic::legacy_safe_redirect_policy()),
        user_agent,
    )
    .unwrap_or_else(|_| utils::http::client())
}

/// [`stream_client`], held to a plugin's hosts where it names the stream. A
/// guarded client that fails to build is no reason to fetch unguarded.
pub fn guarded_stream_client(
    user_agent: Option<String>,
    guard: Option<utils::http::Guard>,
) -> std::io::Result<reqwest::Client> {
    match guard {
        None => Ok(stream_client(user_agent)),
        Some(guard) => configured(
            utils::http::guarded_builder(Some(guard.clone()))
                .redirect(guarded_redirect_policy(guard)),
            user_agent,
        )
        .map_err(std::io::Error::other),
    }
}

/// The client a radio stream is fetched with: native TLS on desktop, since some broadcaster CDNs reset rustls's handshake.
pub fn radio_client(user_agent: Option<String>) -> reqwest::Client {
    #[cfg(not(target_os = "android"))]
    match configured(utils::http::native_tls_builder(), user_agent.clone()) {
        Ok(client) => return client,
        Err(error) => tracing::warn!(%error, "native TLS unavailable; streaming radio over rustls"),
    }
    stream_client(user_agent)
}

/// [`radio_client`], held to a plugin's hosts where it lists the station, as
/// [`guarded_stream_client`] holds a track. A guarded client takes rustls.
pub fn guarded_radio_client(
    user_agent: Option<String>,
    guard: Option<utils::http::Guard>,
) -> std::io::Result<reqwest::Client> {
    match guard {
        None => Ok(radio_client(user_agent)),
        Some(_) => guarded_stream_client(user_agent, guard),
    }
}

impl StreamBuffer {
    /// `runtime` is the handle the background download runs on. It's passed in
    /// (not `Handle::current()`) because construction happens on the engine's
    /// decode worker — a plain thread with no runtime in scope. The sync reader
    /// side uses `std::sync::Mutex` + `Condvar` and needs no runtime.
    ///
    /// `icy_tx`: when set, ICY metadata is requested, stripped from the
    /// audio, and published on the channel.
    pub fn new(
        url: String,
        is_radio: bool,
        client: reqwest::Client,
        icy_tx: Option<tokio::sync::watch::Sender<super::icy::IcyMeta>>,
        runtime: tokio::runtime::Handle,
    ) -> Self {
        Self::with_progress(url, is_radio, client, icy_tx, runtime, None)
    }

    pub fn with_progress(
        url: String,
        is_radio: bool,
        client: reqwest::Client,
        icy_tx: Option<tokio::sync::watch::Sender<super::icy::IcyMeta>>,
        runtime: tokio::runtime::Handle,
        progress: Option<BufferProgressCallback>,
    ) -> Self {
        Self::open(url, is_radio, client, None, icy_tx, runtime, progress, None)
    }

    /// A radio stream; a playlist it opens may only lead where `guard` allows.
    pub fn radio(
        url: String,
        client: reqwest::Client,
        guard: Option<utils::http::Guard>,
        icy_tx: Option<tokio::sync::watch::Sender<super::icy::IcyMeta>>,
        runtime: tokio::runtime::Handle,
    ) -> Self {
        Self::open(url, true, client, guard, icy_tx, runtime, None, None)
    }

    /// A track's progressive stream that hands its whole file to `complete`
    /// once the body has arrived in full. A playlist it opens may only lead
    /// where `guard` allows.
    pub fn capturing(
        url: String,
        client: reqwest::Client,
        guard: Option<utils::http::Guard>,
        runtime: tokio::runtime::Handle,
        progress: Option<BufferProgressCallback>,
        complete: Option<CompleteSink>,
    ) -> Self {
        Self::open(url, false, client, guard, None, runtime, progress, complete)
    }

    #[allow(clippy::too_many_arguments)]
    fn open(
        url: String,
        is_radio: bool,
        client: reqwest::Client,
        guard: Option<utils::http::Guard>,
        icy_tx: Option<tokio::sync::watch::Sender<super::icy::IcyMeta>>,
        runtime: tokio::runtime::Handle,
        progress: Option<BufferProgressCallback>,
        complete: Option<CompleteSink>,
    ) -> Self {
        let (prebuffer_size, ahead_threshold, storage) = if is_radio {
            (
                RADIO_PREBUFFER_BYTES,
                RADIO_PREBUFFER_BYTES,
                BufferStorage::Radio {
                    ring: VecDeque::with_capacity(RADIO_PREBUFFER_BYTES * 4),
                    base_offset: 0,
                    max_bytes: RADIO_MAX_BUFFER_BYTES,
                },
            )
        } else {
            (
                MIN_PREBUFFER_BYTES,
                MIN_BUFFER_AHEAD,
                BufferStorage::Track(Vec::with_capacity(MIN_PREBUFFER_BYTES * 4)),
            )
        };

        let state = Arc::new((
            Mutex::new(SharedState {
                storage,
                done: false,
                error: None,
                total_size: None,
                response_ready: false,
                prebuffer_ready: false,
            }),
            Condvar::new(),
        ));

        let state_clone = state.clone();

        let join_handle = runtime.spawn(
            async move {
                // Radio directories often hand out a playlist (.pls/.m3u)
                // instead of the stream; follow it to its first entry.
                let mut url = url;
                let mut hops = 0u8;
                let result = loop {
                    if hops > 3 {
                        break Err((ErrorKind::Other, "too many playlist redirects".to_string()));
                    }
                    hops += 1;
                    let mut request = client.get(&url);
                    if icy_tx.is_some() {
                        request = request.header("Icy-MetaData", "1");
                    }
                    match request.send().await {
                        Ok(response) if response.status().is_success() => {
                            let content_type = response
                                .headers()
                                .get("content-type")
                                .and_then(|v| v.to_str().ok());
                            // Subsonic answers 200 with JSON or XML when it refuses, and a login page
                            // is HTML; decoded, either would pass for a broken song.
                            if let Some(document) =
                                content_type.filter(|kind| !is_radio && is_document(kind))
                            {
                                break Err((
                                    ErrorKind::Other,
                                    format!("the server answered with {document} instead of audio"),
                                ));
                            }
                            if !utils::playlist::is_playlist(content_type, response.url().path()) {
                                break Ok(response);
                            }
                            match response.text().await.ok().as_deref().and_then(|text| {
                                utils::playlist::first_stream_url(text)
                                    .filter(|next| !utils::playlist::is_playlist(None, next))
                            }) {
                                Some(next)
                                    if guard.as_ref().is_some_and(|guard| {
                                        !reqwest::Url::parse(&next).is_ok_and(|next| {
                                            utils::http::within(guard.as_ref(), &next)
                                        })
                                    }) =>
                                {
                                    break Err((
                                        ErrorKind::PermissionDenied,
                                        "the playlist leads to a host its plugin may not reach"
                                            .to_string(),
                                    ));
                                }
                                Some(next) => {
                                    tracing::debug!(
                                        from = %utils::redact::redact_url(&url),
                                        to = %utils::redact::redact_url(&next),
                                        "resolved playlist to stream URL",
                                    );
                                    url = next;
                                }
                                None => {
                                    break Err((
                                        ErrorKind::Other,
                                        "playlist has no playable stream URL".to_string(),
                                    ));
                                }
                            }
                        }
                        Ok(response) => {
                            break Err((
                                status_kind(response.status()),
                                format!("HTTP {}", response.status()),
                            ));
                        }
                        // `without_url`: the URL a request failed on can carry
                        // credentials, and this string reaches the player UI.
                        Err(e) => {
                            let e = e.without_url();
                            // reqwest's own text stops at "error sending request"; the cause is in its sources.
                            let mut chain = e.to_string();
                            let mut source = std::error::Error::source(&e);
                            while let Some(cause) = source {
                                chain = format!("{chain}: {cause}");
                                source = cause.source();
                            }
                            break Err((request_kind(&e), chain));
                        }
                    }
                };

                match result {
                    Ok(mut response) => {
                        tracing::trace!(
                            status = %response.status(),
                            content_length = ?response.content_length(),
                            content_type = ?response
                                .headers()
                                .get("content-type")
                                .and_then(|v| v.to_str().ok()),
                            "stream buffer HTTP response",
                        );
                        let total_size = response.content_length();
                        let content_type = response
                            .headers()
                            .get(reqwest::header::CONTENT_TYPE)
                            .and_then(|value| value.to_str().ok())
                            .map(str::to_string);
                        {
                            let (lock, condvar) = &*state_clone;
                            let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
                            state.total_size = total_size;
                            state.response_ready = true;
                            condvar.notify_all();
                        }

                        let mut icy = icy_tx.and_then(|tx| {
                            let metaint = response
                                .headers()
                                .get("icy-metaint")
                                .and_then(|v| v.to_str().ok())
                                .and_then(|v| v.trim().parse::<usize>().ok())
                                .filter(|m| *m > 0)?;
                            tracing::debug!(metaint, "ICY metadata enabled for radio stream");
                            Some((super::icy::IcyDeinterleaver::new(metaint), tx))
                        });

                        let mut total_received = 0u64;
                        let mut last_progress_report = 0u64;
                        let mut audio_scratch = Vec::new();
                        let mut whole = false;

                        loop {
                            let chunk = match response.chunk().await {
                                Ok(Some(chunk)) => chunk,
                                Ok(None) => {
                                    whole = true;
                                    break;
                                }
                                Err(error) => {
                                    let (lock, condvar) = &*state_clone;
                                    let mut state =
                                        lock.lock().unwrap_or_else(PoisonError::into_inner);
                                    state.error = Some((
                                        request_kind(&error),
                                        error.without_url().to_string(),
                                    ));
                                    condvar.notify_all();
                                    break;
                                }
                            };
                            if Arc::strong_count(&state_clone) == 1 {
                                break;
                            }

                            let data: &[u8] = match icy.as_mut() {
                                Some((parser, tx)) => {
                                    audio_scratch.clear();
                                    audio_scratch.reserve(chunk.len());
                                    if let Some(meta) = parser.push(&chunk, &mut audio_scratch) {
                                        tx.send_replace(meta);
                                    }
                                    &audio_scratch
                                }
                                None => &chunk,
                            };
                            let chunk_len = data.len() as u64;

                            {
                                let (lock, condvar) = &*state_clone;
                                let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
                                if state.storage.push(data).is_err() {
                                    state.error = Some((
                                        ErrorKind::Other,
                                        "Buffer limit exceeded (1GB)".to_string(),
                                    ));
                                    state.done = true;
                                    state.prebuffer_ready = true;
                                    condvar.notify_all();
                                    break;
                                }
                                total_received = total_received.saturating_add(chunk_len);

                                if !state.prebuffer_ready {
                                    let is_small_file = state
                                        .total_size
                                        .is_some_and(|s| s <= prebuffer_size as u64);

                                    if total_received >= prebuffer_size as u64 || is_small_file {
                                        state.prebuffer_ready = true;
                                    }
                                }

                                condvar.notify_all();
                            }

                            if total_received.saturating_sub(last_progress_report)
                                >= PROGRESS_REPORT_STEP as u64
                            {
                                if let Some(progress) = &progress {
                                    progress(0, total_received, total_size);
                                }
                                last_progress_report = total_received;
                            }
                        }

                        let captured = {
                            let (lock, condvar) = &*state_clone;
                            let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
                            state.done = true;
                            state.prebuffer_ready = true;
                            condvar.notify_all();
                            let whole = whole
                                && total_received > 0
                                && total_size.is_none_or(|size| size == total_received);
                            complete.filter(|_| whole).and_then(|complete| {
                                state
                                    .storage
                                    .clone_track_bytes()
                                    .map(|bytes| (complete, bytes))
                            })
                        };
                        if let Some((complete, bytes)) = captured {
                            tokio::task::spawn_blocking(move || {
                                complete(Captured {
                                    bytes,
                                    content_type,
                                })
                            });
                        }
                        if total_received > 0
                            && let Some(progress) = &progress
                        {
                            progress(0, total_received, total_size.or(Some(total_received)));
                        }
                    }
                    Err(e) => {
                        let (lock, condvar) = &*state_clone;
                        let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
                        state.error = Some(e);
                        state.done = true;
                        state.prebuffer_ready = true;
                        condvar.notify_all();
                    }
                }
            }
            .instrument(tracing::info_span!("player.stream_buffer")),
        );

        Self {
            state,
            pos: 0,
            ahead_threshold,
            download_task: Some(join_handle.abort_handle()),
        }
    }

    fn wait_for_prebuffer(&self) {
        let (lock, condvar) = &*self.state;
        let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
        while !state.prebuffer_ready && !state.done {
            state = condvar.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Wait until the HTTP response headers tell us whether a total size is
    /// available. A chunked response has no Content-Length, so it must not wait
    /// for the body to finish downloading.
    pub fn wait_for_response_headers(&self) {
        let (lock, condvar) = &*self.state;
        let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
        while !state.response_ready && !state.done {
            state = condvar.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Why the request got no response, once [`Self::wait_for_response_headers`] returned; a source that failed here has nothing to probe.
    pub fn response_error(&self) -> Option<IoError> {
        let (lock, _) = &*self.state;
        let state = lock.lock().unwrap_or_else(PoisonError::into_inner);
        if state.response_ready {
            return None;
        }
        let (kind, message) = state.error.as_ref()?;
        Some(IoError::new(*kind, message.clone()))
    }

    pub fn known_total_size(&self) -> Option<u64> {
        let (lock, _) = &*self.state;
        let state = lock.lock().unwrap_or_else(PoisonError::into_inner);
        state.total_size
    }
}

/// A request that got no answer, told apart so playback can say the host is unreachable.
fn request_kind(error: &reqwest::Error) -> ErrorKind {
    if error.is_connect() {
        ErrorKind::NotConnected
    } else if error.is_timeout() {
        ErrorKind::TimedOut
    } else {
        ErrorKind::Other
    }
}

fn is_document(content_type: &str) -> bool {
    let mime = content_type.split(';').next().unwrap_or_default().trim();
    [
        "application/json",
        "application/xml",
        "text/xml",
        "text/html",
    ]
    .iter()
    .any(|document| mime.eq_ignore_ascii_case(document))
}

fn status_kind(status: reqwest::StatusCode) -> ErrorKind {
    match status {
        reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::GONE => ErrorKind::NotFound,
        _ => ErrorKind::Other,
    }
}

impl Read for StreamBuffer {
    fn read(&mut self, buf: &mut [u8]) -> IoResult<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.pos == 0 {
            self.wait_for_prebuffer();
        }

        let (lock, condvar) = &*self.state;
        let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
        let min_ahead = state.storage.ahead_threshold(self.ahead_threshold);
        loop {
            let effective_pos = self.pos.max(state.storage.base_offset());
            let buffered_ahead = state.storage.end_offset().saturating_sub(effective_pos) as usize;
            if buffered_ahead >= min_ahead || state.done || state.error.is_some() {
                break;
            }
            state = condvar.wait(state).unwrap_or_else(PoisonError::into_inner);
        }

        loop {
            let to_read = state.storage.read_at(&mut self.pos, buf);
            if to_read > 0 {
                return Ok(to_read);
            }

            // What arrived before a failed download still plays.
            if let Some((kind, err)) = &state.error {
                return Err(IoError::new(*kind, err.clone()));
            }
            if state.done {
                return Ok(0);
            }

            state = condvar.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Seek for StreamBuffer {
    fn seek(&mut self, pos: SeekFrom) -> IoResult<u64> {
        let (lock, _) = &*self.state;
        let state = lock.lock().unwrap_or_else(PoisonError::into_inner);

        let len = state.storage.end_offset();
        let total = state.total_size.unwrap_or(len);

        let new_pos = match pos {
            SeekFrom::Start(p) => p,
            SeekFrom::Current(p) => self.pos.checked_add_signed(p).ok_or_else(|| {
                IoError::new(
                    ErrorKind::InvalidInput,
                    "Seek to negative or overflowed position",
                )
            })?,
            SeekFrom::End(p) => total.checked_add_signed(p).ok_or_else(|| {
                IoError::new(
                    ErrorKind::InvalidInput,
                    "Seek to negative or overflowed position",
                )
            })?,
        };

        self.pos = new_pos;
        Ok(self.pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn missing_length_is_known_once_response_headers_arrive() {
        let state = Arc::new((
            Mutex::new(SharedState {
                storage: BufferStorage::Track(Vec::new()),
                done: false,
                error: None,
                total_size: None,
                response_ready: false,
                prebuffer_ready: false,
            }),
            Condvar::new(),
        ));
        let stream = StreamBuffer {
            state: state.clone(),
            pos: 0,
            ahead_threshold: MIN_BUFFER_AHEAD,
            download_task: None,
        };
        let (result_tx, result_rx) = mpsc::channel();
        let waiter = std::thread::spawn(move || {
            stream.wait_for_response_headers();
            result_tx
                .send(stream.known_total_size())
                .expect("send header result");
        });

        {
            let (lock, condvar) = &*state;
            let mut state = lock.lock().unwrap();
            state.response_ready = true;
            condvar.notify_all();
        }

        let result = result_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("header wait completes without the body finishing");
        waiter.join().expect("join header waiter");

        assert_eq!(result, None);
    }

    #[test]
    fn track_seek_to_start_works_without_content_length_while_streaming() {
        let initial_len = MIN_PREBUFFER_BYTES + 16 * 1024;
        let tail_len = 32 * 1024;
        let initial: Vec<u8> = (0..initial_len).map(|i| (i % 251) as u8).collect();
        let tail: Vec<u8> = (initial_len..initial_len + tail_len)
            .map(|i| (i % 251) as u8)
            .collect();

        let state = Arc::new((
            Mutex::new(SharedState {
                storage: BufferStorage::Track(initial.clone()),
                done: false,
                error: None,
                total_size: None,
                response_ready: true,
                prebuffer_ready: true,
            }),
            Condvar::new(),
        ));
        let mut stream = StreamBuffer {
            state: state.clone(),
            pos: 0,
            ahead_threshold: MIN_BUFFER_AHEAD,
            download_task: None,
        };

        // Read partway into the stream while Content-Length is unknown and download is still open.
        let mut first = vec![0u8; 64 * 1024];
        stream.read_exact(&mut first).expect("initial read");
        assert_eq!(first, initial[..64 * 1024]);

        // Rewind to byte 0 even though Content-Length is None and `done` is false.
        assert_eq!(stream.seek(SeekFrom::Start(0)).expect("seek to start"), 0);
        let mut replay = vec![0u8; 64 * 1024];
        stream.read_exact(&mut replay).expect("re-read from start");
        assert_eq!(replay, initial[..64 * 1024]);

        // Finish streaming the tail and verify the full buffer reads cleanly to EOF.
        {
            let (lock, condvar) = &*state;
            let mut s = lock.lock().unwrap();
            s.storage.push(&tail).expect("push tail");
            s.done = true;
            condvar.notify_all();
        }
        let mut rest = Vec::new();
        stream.read_to_end(&mut rest).expect("read remaining");
        let mut expected = initial[64 * 1024..].to_vec();
        expected.extend_from_slice(&tail);
        assert_eq!(rest, expected);
    }

    #[test]
    fn track_seek_to_start_works_without_content_length_after_eof() {
        let payload: Vec<u8> = (0..10_000).map(|i| (i % 239) as u8).collect();
        let state = Arc::new((
            Mutex::new(SharedState {
                storage: BufferStorage::Track(payload.clone()),
                done: true,
                error: None,
                total_size: None,
                response_ready: true,
                prebuffer_ready: true,
            }),
            Condvar::new(),
        ));
        let mut stream = StreamBuffer {
            state,
            pos: 0,
            ahead_threshold: MIN_BUFFER_AHEAD,
            download_task: None,
        };

        let mut first = Vec::new();
        stream.read_to_end(&mut first).expect("first full read");
        assert_eq!(first, payload);

        assert_eq!(stream.seek(SeekFrom::Start(0)).expect("seek to 0"), 0);
        let mut second = Vec::new();
        stream.read_to_end(&mut second).expect("second full read");
        assert_eq!(second, payload);
    }

    #[test]
    fn radio_ring_evicts_consumed_bytes_and_caps_unread_memory() {
        let mut storage = BufferStorage::Radio {
            ring: VecDeque::new(),
            base_offset: 0,
            max_bytes: 32,
        };
        let mut pos = 0u64;

        // Pushing 20 bytes and reading 12 evicts the 12 consumed bytes immediately.
        storage.push(&[1u8; 20]).expect("push");
        let mut buf = [0u8; 12];
        assert_eq!(storage.read_at(&mut pos, &mut buf), 12);
        assert_eq!(pos, 12);
        assert_eq!(storage.base_offset(), 12);
        assert_eq!(storage.end_offset(), 20);
        if let BufferStorage::Radio { ring, .. } = &storage {
            assert_eq!(ring.len(), 8);
        }

        // Pushing more than max_bytes keeps only the most recent `max_bytes`
        // and snaps a lagging reader forward to the live window.
        let payload: Vec<u8> = (0u8..50).collect();
        storage.push(&payload).expect("push overflow");
        if let BufferStorage::Radio {
            ring, base_offset, ..
        } = &storage
        {
            assert_eq!(ring.len(), 32);
            assert_eq!(*base_offset, 20 + 50 - 32);
        }
        let mut out = [0u8; 32];
        let n = storage.read_at(&mut pos, &mut out);
        assert_eq!(n, 32);
        assert_eq!(&out[..], &payload[18..50]);
        assert_eq!(pos, 70);
        if let BufferStorage::Radio { ring, .. } = &storage {
            assert!(ring.is_empty());
        }
    }

    #[test]
    fn radio_read_honors_prebuffer_threshold_and_wakes_via_condvar() {
        let state = Arc::new((
            Mutex::new(SharedState {
                storage: BufferStorage::Radio {
                    ring: VecDeque::new(),
                    base_offset: 0,
                    max_bytes: RADIO_MAX_BUFFER_BYTES,
                },
                done: false,
                error: None,
                total_size: None,
                response_ready: true,
                prebuffer_ready: false,
            }),
            Condvar::new(),
        ));
        let mut stream = StreamBuffer {
            state: state.clone(),
            pos: 0,
            ahead_threshold: RADIO_PREBUFFER_BYTES,
            download_task: None,
        };
        let (done_tx, done_rx) = mpsc::channel();
        let reader = std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).expect("radio read");
            done_tx.send((n, buf[0])).expect("send read result");
        });

        // Push 16 KiB (well below MIN_BUFFER_AHEAD = 128 KiB) without closing the stream.
        std::thread::sleep(Duration::from_millis(20));
        {
            let (lock, condvar) = &*state;
            let mut s = lock.lock().unwrap();
            s.storage.push(&vec![0xAB; RADIO_PREBUFFER_BYTES]).unwrap();
            s.prebuffer_ready = true;
            condvar.notify_all();
        }

        let (n, byte) = done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("radio read must return once 16 KiB arrives, not wait for 128 KiB");
        reader.join().expect("join reader");
        assert_eq!(n, 4096);
        assert_eq!(byte, 0xAB);

        // Consumed bytes were evicted from the radio ring.
        let (lock, _) = &*state;
        let s = lock.lock().unwrap();
        assert_eq!(s.storage.base_offset(), 4096);
        assert_eq!(s.storage.end_offset(), RADIO_PREBUFFER_BYTES as u64);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn dropping_stalled_stream_buffer_aborts_download_task() {
        use std::io::Read as _;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let (connected_tx, connected_rx) = mpsc::channel();
        let (closed_tx, closed_rx) = mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("accept");
            let mut req = [0u8; 1024];
            let _ = socket.read(&mut req);
            let _ = connected_tx.send(());
            // Stall forever without answering headers; dropping the client must close the socket.
            let _ = socket.set_read_timeout(Some(Duration::from_secs(3)));
            let mut drain = [0u8; 16];
            let res = socket.read(&mut drain);
            let _ = closed_tx.send(res.is_ok_and(|n| n == 0));
        });

        let stream = StreamBuffer::radio(
            format!("http://127.0.0.1:{port}/live"),
            radio_client(None),
            None,
            None,
            tokio::runtime::Handle::current(),
        );
        connected_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("client connected");
        let state = stream.state.clone();
        drop(stream);

        let peer_saw_eof = closed_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("stalled socket closes promptly on drop");
        server.join().expect("server");
        assert!(peer_saw_eof, "aborting download task must close the socket");
        // Once the aborted task finishes unwinding, only our local Arc remains.
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(Arc::strong_count(&state), 1);
    }

    /// Reaches 127.0.0.1 and nothing else.
    struct LoopbackOnly;

    impl utils::http::Reach for LoopbackOnly {
        fn allows_host(&self, host: &str) -> bool {
            host == "127.0.0.1"
        }

        fn may_be_local(&self, host: &str) -> bool {
            host == "127.0.0.1"
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_guarded_playlist_may_not_lead_off_its_hosts() {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let served = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("accept");
            let mut request = [0u8; 1024];
            let _ = socket.read(&mut request);
            let body = "http://elsewhere.example/stream.mp3\n";
            let _ = write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: audio/x-mpegurl\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        });
        let guard: utils::http::Guard = Arc::new(LoopbackOnly);
        let client = guarded_stream_client(None, Some(Arc::clone(&guard))).expect("client");
        let stream = StreamBuffer::capturing(
            format!("http://127.0.0.1:{port}/list.m3u"),
            client,
            Some(guard),
            tokio::runtime::Handle::current(),
            None,
            None,
        );
        let error = tokio::task::spawn_blocking(move || {
            stream.wait_for_response_headers();
            stream.response_error()
        })
        .await
        .expect("join");
        served.join().expect("server");
        assert_eq!(
            error.map(|error| error.kind()),
            Some(ErrorKind::PermissionDenied)
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_document_in_place_of_audio_is_an_error() {
        use std::io::{Read as _, Write as _};
        for (content_type, refused) in [
            ("application/json; charset=utf-8", true),
            ("text/xml", true),
            ("audio/flac", false),
            ("application/octet-stream", false),
        ] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
            let port = listener.local_addr().expect("addr").port();
            let served = std::thread::spawn(move || {
                let (mut socket, _) = listener.accept().expect("accept");
                let _ = socket.read(&mut [0u8; 1024]);
                let _ = write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
                );
            });
            let stream = StreamBuffer::capturing(
                format!("http://127.0.0.1:{port}/stream"),
                guarded_stream_client(None, None).expect("client"),
                None,
                tokio::runtime::Handle::current(),
                None,
                None,
            );
            let error = tokio::task::spawn_blocking(move || {
                stream.wait_for_response_headers();
                stream.response_error()
            })
            .await
            .expect("join");
            served.join().expect("server");
            assert_eq!(error.is_some(), refused, "{content_type}");
        }
    }

    /// The extension types of the first ClientHello `client` sends to a local listener that never answers.
    async fn hello_extensions(client: reqwest::Client) -> Vec<u16> {
        use std::io::Read as _;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let request = tokio::spawn(async move {
            let _ = client
                .get(format!("https://127.0.0.1:{port}/"))
                .send()
                .await;
        });
        let record = tokio::task::spawn_blocking(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut header = [0u8; 5];
            stream.read_exact(&mut header).expect("record header");
            let mut body = vec![0u8; u16::from_be_bytes([header[3], header[4]]) as usize];
            stream.read_exact(&mut body).expect("record body");
            body
        })
        .await
        .expect("listener");
        request.abort();
        let u16_at = |at: usize| u16::from_be_bytes([record[at], record[at + 1]]) as usize;
        // Past the handshake header, client version and random, then the session id, suites and compression.
        let mut at = 4 + 2 + 32;
        at += 1 + record[at] as usize;
        at += 2 + u16_at(at);
        at += 1 + record[at] as usize;
        let end = at + 2 + u16_at(at);
        at += 2;
        let mut extensions = Vec::new();
        while at + 4 <= end {
            extensions.push(u16_at(at) as u16);
            at += 4 + u16_at(at + 2);
        }
        extensions
    }

    /// OpenSSL offers encrypt-then-MAC and rustls, having no CBC suites, never does, so the handshake names the backend.
    #[cfg(not(target_os = "android"))]
    #[tokio::test]
    async fn radio_streams_handshake_over_native_tls_and_tracks_over_rustls() {
        const ENCRYPT_THEN_MAC: u16 = 0x0016;
        let radio = hello_extensions(radio_client(None)).await;
        let track = hello_extensions(stream_client(None)).await;
        assert!(
            radio.contains(&ENCRYPT_THEN_MAC),
            "radio offered {radio:x?}"
        );
        assert!(
            !track.contains(&ENCRYPT_THEN_MAC),
            "track offered {track:x?}"
        );
    }

    async fn spawn_redirect_server(location: String) -> u16 {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let port = listener.local_addr().expect("addr").port();
        tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf).await;
                let response = format!(
                    "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(response.as_bytes()).await;
            }
        });
        port
    }

    async fn spawn_ok_server() -> u16 {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let port = listener.local_addr().expect("addr").port();
        tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf).await;
                let response =
                    "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
                let _ = stream.write_all(response.as_bytes()).await;
            }
        });
        port
    }

    struct AllowOnly {
        host: &'static str,
        local: bool,
    }

    impl utils::http::Reach for AllowOnly {
        fn allows_host(&self, host: &str) -> bool {
            host.eq_ignore_ascii_case(self.host)
        }
        fn may_be_local(&self, host: &str) -> bool {
            self.local && host.eq_ignore_ascii_case(self.host)
        }
    }

    #[tokio::test]
    async fn guarded_stream_refuses_undeclared_host_and_literal_loopback_redirects() {
        let port_undeclared =
            spawn_redirect_server("https://undeclared.example/audio.mp3".into()).await;
        let guard: utils::http::Guard = Arc::new(AllowOnly {
            host: "127.0.0.1",
            local: true,
        });
        let client = guarded_stream_client(None, Some(guard)).expect("guarded client");
        let err = client
            .get(format!("http://127.0.0.1:{port_undeclared}/start"))
            .send()
            .await
            .expect_err("undeclared host redirect must be refused");
        assert!(
            err.to_string().contains("plugin may not reach") || err.is_redirect(),
            "unexpected error: {err}"
        );

        let target_port = spawn_ok_server().await;
        let port_loopback =
            spawn_redirect_server(format!("http://127.0.0.1:{target_port}/secret")).await;
        struct BlockLoopbackTarget;
        impl utils::http::Reach for BlockLoopbackTarget {
            fn allows_host(&self, host: &str) -> bool {
                host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1"
            }
            fn may_be_local(&self, host: &str) -> bool {
                host.eq_ignore_ascii_case("localhost")
            }
        }
        let client = guarded_stream_client(None, Some(Arc::new(BlockLoopbackTarget)))
            .expect("guarded client");
        let err = client
            .get(format!("http://localhost:{port_loopback}/start"))
            .send()
            .await
            .expect_err("literal loopback redirect must be refused");
        assert!(
            err.to_string().contains("plugin may not reach") || err.is_redirect(),
            "unexpected error: {err}"
        );
    }

    #[tokio::test]
    async fn stream_client_blocks_subsonic_legacy_http_redirects_but_allows_unrelated_p_param() {
        let ok_port = spawn_ok_server().await;
        let subsonic_port = spawn_redirect_server(format!(
            "http://127.0.0.1:{ok_port}/rest/stream?u=a&p=enc:12&v=1.16.1&c=kopuz"
        ))
        .await;
        let client = stream_client(None);
        let err = client
            .get(format!(
                "http://127.0.0.1:{subsonic_port}/rest/stream?u=a&p=enc:12&v=1.16.1&c=kopuz"
            ))
            .send()
            .await
            .expect_err("Subsonic legacy password redirect to HTTP must be refused");
        assert!(
            err.to_string().contains("legacy Subsonic auth") || err.is_redirect(),
            "unexpected error: {err}"
        );

        let ok_port2 = spawn_ok_server().await;
        let other_port =
            spawn_redirect_server(format!("http://127.0.0.1:{ok_port2}/stream.mp3?p=1")).await;
        let resp = client
            .get(format!("http://127.0.0.1:{other_port}/media?p=1"))
            .send()
            .await
            .expect("non-Subsonic URL with unrelated p query param must follow redirect");
        assert_eq!(resp.status(), reqwest::StatusCode::OK);
    }
}
