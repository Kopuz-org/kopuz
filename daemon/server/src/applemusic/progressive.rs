//! Random-access decryption of an Apple Music track, over bytes that are still
//! arriving.
//!
//! A track is thousands of small samples (~800 bytes each) and the CDM costs
//! ~0.2ms apiece, so decrypting everything up front is around a second of dead
//! air before the first note. But samples are independent — each carries its own
//! IV — and CENC is size-preserving, so a sample can be decrypted on its own, in
//! place, in any order.

use std::io::{Error as IoError, ErrorKind, Read, Result as IoResult, Seek, SeekFrom};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::stream::stream_buffer::BufferProgressCallback;

use super::cenc::{self, Fmp4Layout};
use super::widevine::{Cdm, CdmSession};

/// How often the background filler reports progress, in bytes. The seek bar
/// only needs coarse ranges, and every report crosses a channel.
const PROGRESS_STEP: usize = 64 * 1024;

/// How far ahead of the playhead the filler works before going idle.
const LOOKAHEAD_BYTES: usize = 4 * 1024 * 1024;

/// Samples decrypted between yields during that burst. At ~0.2ms each this hands
/// the lock back every few milliseconds — far inside the 2s ring — so playback
/// still gets served while the filler is busy.
const FILL_BATCH: usize = 32;

const PREBUFFER_BYTES: usize = 256 * 1024;

/// The tail of the file never blocks a read.
const PROBE_TAIL_BYTES: usize = 8 * 1024;

/// Poll interval while waiting on bytes, matching `StreamBuffer`'s sync side.
const WAIT_POLL: Duration = Duration::from_millis(5);

/// How long a read waits for the download to reach it before giving up. A stalled
/// connection should surface as a playback error, not a wedged decoder thread.
const WAIT_TIMEOUT: Duration = Duration::from_secs(30);

/// The file plus everything needed to fill in the rest of it.
///
/// One lock covers the buffer, the sample index, the per-sample flags and the CDM
/// together. That is deliberate: it makes "decrypt this sample unless someone
/// already did" atomic. Decrypting twice would run ciphertext through the cipher a
/// second time and corrupt it, so exactly-once matters more than the fraction of a
/// millisecond the lock is held. Readers and the background thread contend for
/// single samples, never for the whole track.
struct State {
    /// The whole file: ciphertext with decrypted samples written over in place,
    /// sized up front and zero-padded past `downloaded`.
    buf: Vec<u8>,
    /// Bytes received. Everything at or past this is padding, not data.
    downloaded: usize,
    /// The HTTP body finished arriving (successfully or not).
    complete: bool,
    /// Sample index over the downloaded prefix; grows as fragments land.
    layout: Fmp4Layout,
    /// The `downloaded` value `layout` was built from, so a re-walk can be
    /// skipped when nothing new has arrived.
    indexed_at: usize,
    /// Sample-entry boxes relabelled `enca` -> `mp4a`, remembered so the relabel
    /// can be undone around each re-walk. See [`State::reindex`].
    enca_positions: Vec<usize>,
    /// Whether the relabel is currently applied to `buf`.
    patched: bool,
    /// Per sample, in `layout.samples` order.
    decrypted: Vec<bool>,
    key_id: Vec<u8>,
    /// `None` before the licence is loaded, and again once the track is fully
    /// decrypted or for a cache hit.
    cdm: Option<Cdm>,
    /// The CDM session holding this track's content keys. Dropped together with
    /// `cdm` — releasing it any earlier would take the keys with it, mid-track.
    session: Option<CdmSession>,
    error: Option<String>,
    /// The background fill has stopped, whether it finished the track, hit an
    /// error, or gave up. Only [`ProgressiveTrack::wait_until_decrypted`] reads
    /// it, and it needs every one of those endings — a downloader waiting on
    /// "finished" alone would wait for ever on the other two.
    fill_done: bool,
}

impl State {
    /// The highest offset that can be served right now.
    ///
    /// Everything up to the end of the last indexed sample is either cleartext
    /// framing or a sample we hold an IV for. Past that the bytes may have
    /// arrived, but we don't yet know how to decrypt them, so they can't be read.
    fn frontier(&self) -> usize {
        self.layout
            .samples
            .last()
            .map(|s| s.end())
            .unwrap_or(self.layout.init_end)
    }

    /// Re-walk the downloaded prefix, extending the sample index.
    ///
    /// Parsing is deterministic and fragments are independent, so a longer prefix
    /// yields the same samples plus more — which is what lets `decrypted` simply
    /// grow alongside it.
    fn reindex(&mut self) {
        if self.indexed_at == self.downloaded {
            return;
        }
        self.indexed_at = self.downloaded;

        let restore = std::mem::take(&mut self.enca_positions);
        cenc::relabel(&mut self.buf, &restore, b"enca");
        let indexed = cenc::index_fmp4(&self.buf[..self.downloaded]);
        self.enca_positions = restore;

        if let Ok(fresh) = indexed {
            if fresh.samples.len() >= self.layout.samples.len() {
                if self.enca_positions.is_empty() {
                    self.enca_positions = fresh.enca_positions.clone();
                }
                self.decrypted.resize(fresh.samples.len(), false);
                self.layout = fresh;
            } else {
                tracing::warn!("am.decrypt: re-index shrank the sample list, ignoring it");
            }
        }

        if !self.enca_positions.is_empty() {
            cenc::relabel(&mut self.buf, &self.enca_positions, b"mp4a");
            self.patched = true;
        }
    }
}

/// Feeds a [`ProgressiveTrack`] as the download arrives.
pub struct ChunkSink {
    state: Arc<Mutex<State>>,
}

impl ChunkSink {
    /// Append one chunk of the response body.
    ///
    /// A memcpy under a short lock and nothing else. Re-walking the fragment index
    /// is deliberately left to whoever needs it — the decode thread — because this
    /// runs on a tokio worker, and parsing megabytes there stalls every other
    /// future on that worker, the licence request among them.
    pub fn push(&self, chunk: &[u8]) {
        let Ok(mut s) = self.state.lock() else { return };
        let at = s.downloaded;
        let end = (at + chunk.len()).min(s.buf.len());
        if end > at {
            s.buf[at..end].copy_from_slice(&chunk[..end - at]);
            s.downloaded = end;
        }
    }

    /// The body finished. A final re-walk picks up the last fragment.
    pub fn finish(&self) {
        let Ok(mut s) = self.state.lock() else { return };
        s.reindex();
        s.complete = true;
        if s.downloaded < s.buf.len() {
            let missing = s.buf.len() - s.downloaded;
            tracing::warn!("am.stream: download ended {missing} bytes short");
        }
    }

    pub fn fail(&self, message: String) {
        let Ok(mut s) = self.state.lock() else { return };
        if s.error.is_none() {
            s.error = Some(message);
        }
        s.complete = true;
    }
}

pub struct ProgressiveTrack {
    state: Arc<Mutex<State>>,
    /// Where the decoder has read to, so the filler knows how far ahead it is.
    read_pos: Arc<AtomicUsize>,
    total: u64,
    pos: u64,
}

impl ProgressiveTrack {
    /// A track whose bytes are still downloading.
    ///
    /// Returns the reader plus the sink the download feeds. Nothing can be
    /// decrypted until [`begin_decrypt`](Self::begin_decrypt) supplies the CDM,
    /// so the licence exchange can run while the body is arriving.
    pub fn streaming(total: u64) -> (Self, ChunkSink) {
        let state = Arc::new(Mutex::new(State {
            buf: vec![0u8; total as usize],
            downloaded: 0,
            complete: false,
            layout: Fmp4Layout::default(),
            indexed_at: 0,
            enca_positions: Vec::new(),
            patched: false,
            decrypted: Vec::new(),
            key_id: Vec::new(),
            cdm: None,
            session: None,
            error: None,
            fill_done: false,
        }));
        let track = Self {
            state: state.clone(),
            read_pos: Arc::new(AtomicUsize::new(0)),
            total,
            pos: 0,
        };
        (track, ChunkSink { state })
    }

    /// An already-decrypted track (a cache hit): every read is a memcpy.
    pub fn ready(bytes: Vec<u8>) -> Self {
        let total = bytes.len() as u64;
        let downloaded = bytes.len();
        Self {
            state: Arc::new(Mutex::new(State {
                buf: bytes,
                downloaded,
                complete: true,
                layout: Fmp4Layout::default(),
                indexed_at: downloaded,
                enca_positions: Vec::new(),
                patched: true,
                decrypted: Vec::new(),
                key_id: Vec::new(),
                cdm: None,
                session: None,
                error: None,

                fill_done: true,
            })),
            read_pos: Arc::new(AtomicUsize::new(0)),
            total,
            pos: 0,
        }
    }

    pub fn total_size(&self) -> u64 {
        self.total
    }

    /// Ask for the whole track as fast as it decrypts, rather than at the pace
    /// a listener needs it.
    ///
    /// The background fill deliberately stays a bounded distance ahead of the
    /// playhead. That is right for playback and wrong for a download: with no
    /// reader advancing the playhead it would decrypt one lookahead window and
    /// then park indefinitely. Parking the playhead at the end instead lets it
    /// run straight through.
    pub fn request_all(&self) {
        self.read_pos.store(self.total as usize, Ordering::Relaxed);
    }

    /// Block until the whole track is decrypted, then hand back the bytes.
    ///
    /// Pair with [`request_all`](Self::request_all) — on its own this waits for
    /// a playhead that a download never moves. Blocking, so it belongs on a
    /// blocking thread rather than an async task.
    pub fn wait_until_decrypted(&self) -> Result<Vec<u8>, String> {
        loop {
            {
                let s = self
                    .state
                    .lock()
                    .map_err(|_| "decrypt state poisoned".to_string())?;
                if let Some(e) = &s.error {
                    return Err(e.clone());
                }
                if s.fill_done {
                    if let Some(reason) =
                        shortfall(s.downloaded, s.buf.len(), s.complete, &s.decrypted)
                    {
                        return Err(reason);
                    }
                    return Ok(s.buf.clone());
                }
            }
            std::thread::sleep(WAIT_POLL);
        }
    }

    /// Install the content keys and start decrypting.
    ///
    /// Waits for the init segment and the prebuffer to arrive, decrypts that much
    /// so playback doesn't start against an empty ring, then leaves a background
    /// thread to keep ahead of the playhead. `on_complete` gets the finished bytes
    /// once every sample is decrypted, for the disk cache.
    pub fn begin_decrypt(
        &self,
        cdm: Cdm,
        session: CdmSession,
        key_id: Vec<u8>,
        progress: Option<BufferProgressCallback>,
        on_complete: impl FnOnce(Vec<u8>) + Send + 'static,
    ) -> Result<(), String> {
        {
            let mut s = self
                .state
                .lock()
                .map_err(|_| "decrypt state poisoned".to_string())?;
            s.cdm = Some(cdm);
            s.session = Some(session);
            s.key_id = key_id;
        }

        let started = Instant::now();
        let prebuffer_end = {
            let init_end = self.wait_for_init()?;
            (init_end + PREBUFFER_BYTES).min(self.total as usize)
        };
        self.wait_for(prebuffer_end)
            .map_err(|e| format!("prebuffer: {e}"))?;
        self.ensure_range(0, prebuffer_end)
            .map_err(|e| format!("prebuffer: {e}"))?;
        tracing::info!(
            "am.decrypt: prebuffered {} KiB in {:.2}s",
            PREBUFFER_BYTES / 1024,
            started.elapsed().as_secs_f64()
        );

        if let Some(p) = &progress {
            p(0, prebuffer_end as u64, Some(self.total));
        }

        let state = self.state.clone();
        let read_pos = self.read_pos.clone();
        let total = self.total;
        std::thread::Builder::new()
            .name("am-decrypt".into())
            .spawn(move || fill(state, read_pos, total, prebuffer_end, progress, on_complete))
            .map_err(|e| format!("spawn decrypt worker: {e}"))?;
        Ok(())
    }

    /// Wait for the init segment, whose length sets where the prebuffer ends.
    fn wait_for_init(&self) -> Result<usize, String> {
        let deadline = Instant::now() + WAIT_TIMEOUT;
        loop {
            {
                let mut s = self
                    .state
                    .lock()
                    .map_err(|_| "decrypt state poisoned".to_string())?;
                if let Some(e) = &s.error {
                    return Err(e.clone());
                }
                s.reindex();
                if s.layout.init_end > 0 {
                    return Ok(s.layout.init_end);
                }
                if s.complete {
                    return Err("no moov in the downloaded track".to_string());
                }
            }
            if Instant::now() >= deadline {
                return Err("timed out waiting for the init segment".to_string());
            }
            std::thread::sleep(WAIT_POLL);
        }
    }

    /// Block until `want` bytes are indexed, the download ends, or it stalls.
    fn wait_for(&self, want: usize) -> IoResult<()> {
        let deadline = Instant::now() + WAIT_TIMEOUT;
        loop {
            {
                let mut s = self
                    .state
                    .lock()
                    .map_err(|_| IoError::other("decrypt state poisoned"))?;
                if let Some(e) = &s.error {
                    return Err(IoError::other(e.clone()));
                }
                if s.frontier() >= want {
                    return Ok(());
                }
                s.reindex();
                if s.frontier() >= want {
                    return Ok(());
                }

                if s.complete {
                    return Ok(());
                }
            }
            if Instant::now() >= deadline {
                return Err(IoError::new(
                    ErrorKind::TimedOut,
                    "the download stalled before reaching the bytes being read",
                ));
            }
            std::thread::sleep(WAIT_POLL);
        }
    }

    /// Decrypt whatever `[start, end)` overlaps that isn't cleartext yet.
    ///
    /// Bytes outside any sample — the init segment, `moof` headers, box headers —
    /// are already cleartext and cost nothing.
    fn ensure_range(&self, start: usize, end: usize) -> IoResult<()> {
        let mut s = self
            .state
            .lock()
            .map_err(|_| IoError::other("decrypt state poisoned"))?;
        if let Some(e) = &s.error {
            return Err(IoError::other(e.clone()));
        }

        if s.cdm.is_none() {
            return Ok(());
        }

        let State {
            buf,
            layout,
            decrypted,
            key_id,
            cdm,
            error,
            ..
        } = &mut *s;
        let samples = &layout.samples;
        if samples.is_empty() {
            return Ok(());
        }

        let first = samples.partition_point(|s| s.end() <= start);
        if first >= samples.len() || samples[first].start >= end {
            return Ok(());
        }
        let cdm = cdm.as_ref().expect("checked above");

        let mut i = first;
        while i < samples.len() && samples[i].start < end {
            if !decrypted[i] {
                if let Err(e) = cenc::decrypt_sample(buf, &samples[i], cdm, key_id) {
                    *error = Some(e.clone());
                    return Err(IoError::other(e));
                }
                decrypted[i] = true;
            }
            i += 1;
        }
        Ok(())
    }
}

/// Why a finished fill hasn't produced a whole plaintext track, or `None` when
/// it has.
///
/// The byte count alone isn't proof. [`fill`] also stops when it has waited out
/// [`WAIT_TIMEOUT`] for fragments that never came, and that exit records no
/// error — so a body that arrived in full but was never marked finished would
/// otherwise look like success while its trailing samples are still ciphertext.
/// A caller writing that to the cache would keep the corruption for good.
fn shortfall(
    downloaded: usize,
    total: usize,
    complete: bool,
    decrypted: &[bool],
) -> Option<String> {
    if downloaded != total {
        return Some(format!(
            "decrypt stopped early: {downloaded} of {total} bytes"
        ));
    }
    if !complete {
        return Some("the download never finished".to_string());
    }
    let undone = decrypted.iter().filter(|done| !**done).count();
    if undone > 0 {
        return Some(format!(
            "{undone} of {} samples are still encrypted",
            decrypted.len()
        ));
    }
    None
}

/// Marks the fill finished however it ends.
///
/// [`fill`] returns early on a poisoned lock, a decrypt error, and a fragment
/// timeout. A downloader blocked in
/// [`wait_until_decrypted`](ProgressiveTrack::wait_until_decrypted) has to be
/// released on those paths too, and a guard covers them without every `return`
/// having to remember.
struct FillGuard(Arc<Mutex<State>>);

impl Drop for FillGuard {
    fn drop(&mut self) {
        if let Ok(mut s) = self.0.lock() {
            s.fill_done = true;
        }
    }
}

/// Decrypt every sample in order, waiting for fragments that haven't arrived.
fn fill(
    state: Arc<Mutex<State>>,
    read_pos: Arc<AtomicUsize>,
    total: u64,
    prebuffer_end: usize,
    progress: Option<BufferProgressCallback>,
    on_complete: impl FnOnce(Vec<u8>),
) {
    let _done = FillGuard(state.clone());
    let mut reported = prebuffer_end;
    let mut index = 0usize;
    let mut stalled_since: Option<Instant> = None;

    loop {
        let next = {
            let Ok(mut s) = state.lock() else { return };
            if s.error.is_some() {
                return;
            }
            if index >= s.layout.samples.len() {
                s.reindex();
            }
            match s.layout.samples.get(index) {
                Some(sample) => Some((sample.start, sample.end())),
                None if s.complete => None,
                None => {
                    drop(s);
                    match stalled_since {
                        Some(since) if since.elapsed() > WAIT_TIMEOUT => {
                            tracing::warn!("am.decrypt: gave up waiting for more fragments");
                            return;
                        }
                        Some(_) => {}
                        None => stalled_since = Some(Instant::now()),
                    }
                    std::thread::sleep(WAIT_POLL);
                    continue;
                }
            }
        };
        let Some((sample_start, sample_end)) = next else {
            break;
        };
        stalled_since = None;

        while sample_start > read_pos.load(Ordering::Relaxed) + LOOKAHEAD_BYTES {
            std::thread::sleep(Duration::from_millis(100));
        }
        if index.is_multiple_of(FILL_BATCH) {
            std::thread::sleep(Duration::from_millis(1));
        }
        if let Err(e) = ensure_decrypted(&state, index) {
            tracing::warn!("am.decrypt: background fill stopped: {e}");
            return;
        }
        if let Some(p) = &progress
            && sample_end >= reported + PROGRESS_STEP
        {
            p(reported as u64, sample_end as u64, Some(total));
            reported = sample_end;
        }
        index += 1;
    }

    if let Some(p) = &progress
        && reported < total as usize
    {
        p(reported as u64, total, Some(total));
    }

    let finished = {
        let Ok(mut s) = state.lock() else { return };

        s.cdm = None;
        s.session = None;
        let whole = s.downloaded == s.buf.len();
        (s.error.is_none() && whole).then(|| s.buf.clone())
    };
    tracing::info!("am.decrypt: {index} samples decrypted");
    if let Some(bytes) = finished {
        on_complete(bytes);
    }
}

/// Decrypt sample `index` unless it already is. Idempotent and exactly-once.
fn ensure_decrypted(state: &Mutex<State>, index: usize) -> Result<(), String> {
    let mut s = state
        .lock()
        .map_err(|_| "decrypt state poisoned".to_string())?;

    if let Some(e) = &s.error {
        return Err(e.clone());
    }
    if s.decrypted.get(index).copied().unwrap_or(true) {
        return Ok(());
    }

    if s.cdm.is_none() {
        return Ok(());
    }

    let State {
        buf,
        layout,
        key_id,
        cdm,
        ..
    } = &mut *s;
    let Some(sample) = layout.samples.get(index) else {
        return Ok(());
    };
    let cdm = cdm.as_ref().expect("checked above");
    match cenc::decrypt_sample(buf, sample, cdm, key_id) {
        Ok(()) => {
            s.decrypted[index] = true;
            Ok(())
        }
        Err(e) => {
            s.error = Some(e.clone());
            Err(e)
        }
    }
}

impl Read for ProgressiveTrack {
    fn read(&mut self, out: &mut [u8]) -> IoResult<usize> {
        if out.is_empty() || self.pos >= self.total {
            return Ok(0);
        }
        let start = self.pos as usize;
        let end = (start + out.len()).min(self.total as usize);

        let tail_begins = (self.total as usize).saturating_sub(PROBE_TAIL_BYTES);
        if start < tail_begins {
            self.wait_for(end.min(tail_begins))?;
        }
        self.ensure_range(start, end)?;

        let s = self
            .state
            .lock()
            .map_err(|_| IoError::other("decrypt state poisoned"))?;
        let n = end - start;
        out[..n].copy_from_slice(&s.buf[start..end]);
        drop(s);
        self.pos += n as u64;
        self.read_pos.store(self.pos as usize, Ordering::Relaxed);
        Ok(n)
    }
}

impl Seek for ProgressiveTrack {
    /// Free: nothing is decrypted or waited on until something is read.
    fn seek(&mut self, from: SeekFrom) -> IoResult<u64> {
        let target = match from {
            SeekFrom::Start(n) => n as i64,
            SeekFrom::Current(d) => self.pos as i64 + d,
            SeekFrom::End(d) => self.total as i64 + d,
        };
        if target < 0 {
            return Err(IoError::new(
                ErrorKind::InvalidInput,
                "seek before start of track",
            ));
        }
        self.pos = (target as u64).min(self.total);
        Ok(self.pos)
    }
}

#[cfg(test)]
mod tests;
