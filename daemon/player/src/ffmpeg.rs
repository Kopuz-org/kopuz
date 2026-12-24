//! Optional FFmpeg decode fallback for formats Symphonia cannot probe or decode.
//!
//! When Symphonia fails on a seekable source, this module shells out to `ffmpeg`
//! (from `KOPUZ_FFMPEG` or `PATH`) to transcode the stream to a temporary PCM
//! WAV file that Symphonia's built-in WAV demuxer can read and seek cleanly.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use symphonia::core::formats::probe::Hint;
use symphonia::core::io::MediaSource;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub(crate) enum FallbackError {
    NotAvailable,
    /// The load was discarded while converting.
    Cancelled,
    Failed(String),
}

impl std::fmt::Display for FallbackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAvailable => f.write_str("ffmpeg not available"),
            Self::Cancelled => f.write_str("ffmpeg conversion cancelled"),
            Self::Failed(msg) => f.write_str(msg),
        }
    }
}

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Seekable WAV media source backed by a temporary file deleted on drop.
/// `file` is declared before `_guard` so the handle closes before removal on Windows.
struct TempWavSource {
    file: File,
    len: Option<u64>,
    _guard: TempFileGuard,
}

impl Read for TempWavSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.file.read(buf)
    }
}

impl Seek for TempWavSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.file.seek(pos)
    }
}

impl MediaSource for TempWavSource {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        self.len
    }
}

fn ffmpeg_program() -> OsString {
    match std::env::var_os("KOPUZ_FFMPEG") {
        Some(path) if !path.is_empty() => path,
        _ => OsString::from("ffmpeg"),
    }
}

pub(crate) fn is_available() -> bool {
    resolve_ffmpeg().is_some()
}

/// PCM encoding used by the temporary WAV written by FFmpeg fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PcmCodec {
    /// 32-bit IEEE float PCM: preserves full dynamic headroom for lossy codecs (HE-AAC, AC-3, etc.).
    F32Le,
    /// 32-bit signed integer PCM: preserves every bit of lossless 32-bit integer sources (e.g. 32-bit FLAC).
    S32Le,
}

impl PcmCodec {
    const fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::F32Le => "pcm_f32le",
            Self::S32Le => "pcm_s32le",
        }
    }

    /// Cap on the decoded WAV, so a small compressed file cannot exhaust temp storage.
    const fn max_wav_bytes(self) -> u64 {
        match self {
            Self::F32Le => 1024 * 1024 * 1024,
            // A 32-bit FLAC plays no other way, so it gets all a RIFF header can count.
            Self::S32Le => u32::MAX as u64,
        }
    }
}

fn resolve_ffmpeg() -> Option<PathBuf> {
    let program = PathBuf::from(ffmpeg_program());
    let has_separator = program
        .to_string_lossy()
        .contains(std::path::MAIN_SEPARATOR);
    if has_separator || program.is_absolute() {
        return program.is_file().then_some(program);
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(&program))
        .find(|candidate| candidate.is_file())
        .or_else(|| {
            let name = format!(
                "{}{}",
                program.to_string_lossy(),
                std::env::consts::EXE_SUFFIX
            );
            std::env::split_paths(&path)
                .map(|dir| dir.join(&name))
                .find(|candidate| candidate.is_file())
        })
}

const MAX_TRANSCODE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_TRANSCODE_TIME: Duration = Duration::from_secs(10 * 60);

/// Bytes of FFmpeg's stderr kept for the failure message; the rest is drained and dropped.
const STDERR_LIMIT: usize = 16 * 1024;
const POLL: Duration = Duration::from_millis(50);

/// Create an empty temp file only this user can read: decoded audio from a
/// private source must not land world-readable in a shared temp dir.
fn reserve_temp(ext: &str) -> io::Result<(File, TempFileGuard)> {
    let dir = std::env::temp_dir();
    let pid = std::process::id();
    for _ in 0..32 {
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("kopuz-ffmpeg-{pid}-{seq}.{ext}"));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        match options.open(&path) {
            Ok(file) => return Ok((file, TempFileGuard(path))),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate temporary path",
    ))
}

fn reserve_temp_wav() -> io::Result<TempFileGuard> {
    reserve_temp("wav").map(|(_, guard)| guard)
}

fn spool(
    source: &mut dyn MediaSource,
    dest: &mut File,
    cancelled: &dyn Fn() -> bool,
) -> Result<u64, FallbackError> {
    let mut buf = vec![0u8; 64 * 1024];
    let mut written = 0u64;
    loop {
        if cancelled() {
            return Err(FallbackError::Cancelled);
        }
        let n = match source.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => {
                return Err(FallbackError::Failed(format!(
                    "failed reading input for ffmpeg: {err}"
                )));
            }
        };
        written += n as u64;
        if written > MAX_TRANSCODE_BYTES {
            return Err(FallbackError::Failed(format!(
                "file is larger than the {MAX_TRANSCODE_BYTES}-byte ffmpeg fallback limit"
            )));
        }
        dest.write_all(&buf[..n])
            .map_err(|e| FallbackError::Failed(format!("failed spooling input for ffmpeg: {e}")))?;
    }
    dest.flush()
        .map_err(|e| FallbackError::Failed(format!("failed spooling input for ffmpeg: {e}")))?;
    Ok(written)
}

/// Read all of `stderr` so FFmpeg never blocks on a full pipe, keeping the head.
fn drain_stderr(mut stderr: impl Read) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match stderr.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let room = STDERR_LIMIT.saturating_sub(kept.len());
                kept.extend_from_slice(&buf[..n.min(room)]);
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    kept
}

/// Transcode a seekable media source to a temporary 32-bit float PCM WAV file.
///
/// The input is spooled to a private temp file rather than piped, because some
/// containers (an MP4 with `moov` after `mdat`) need FFmpeg to seek. `cancelled`
/// is polled throughout; when it turns true FFmpeg is killed and both temp
/// files are removed.
pub(crate) fn transcode_to_wav(
    mut source: Box<dyn MediaSource>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(Box<dyn MediaSource>, Hint), FallbackError> {
    transcode_to_wav_with_codec(&mut *source, PcmCodec::F32Le, None, cancelled)
}

/// `expected_len` is the size the WAV should come to, so one over the cap is refused before converting it.
pub(crate) fn transcode_to_wav_with_codec(
    source: &mut dyn MediaSource,
    pcm_codec: PcmCodec,
    expected_len: Option<u64>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(Box<dyn MediaSource>, Hint), FallbackError> {
    let max_wav_bytes = pcm_codec.max_wav_bytes();
    let over_cap = || {
        FallbackError::Failed(format!(
            "decoded wav exceeds the {max_wav_bytes}-byte ffmpeg fallback limit"
        ))
    };
    if expected_len.is_some_and(|len| len > max_wav_bytes) {
        return Err(over_cap());
    }
    if !source.is_seekable() {
        return Err(FallbackError::Failed(
            "source is not seekable for ffmpeg fallback".to_string(),
        ));
    }
    if cancelled() {
        return Err(FallbackError::Cancelled);
    }
    let program = resolve_ffmpeg().ok_or(FallbackError::NotAvailable)?;
    if let Some(len) = source.byte_len()
        && len > MAX_TRANSCODE_BYTES
    {
        return Err(FallbackError::Failed(format!(
            "file is larger than the {MAX_TRANSCODE_BYTES}-byte ffmpeg fallback limit"
        )));
    }
    source
        .seek(SeekFrom::Start(0))
        .map_err(|e| FallbackError::Failed(format!("rewind before ffmpeg failed: {e}")))?;

    let (mut input_file, input) = reserve_temp("in")
        .map_err(|e| FallbackError::Failed(format!("failed to create temp input: {e}")))?;
    spool(source, &mut input_file, cancelled)?;
    drop(input_file);

    let guard = reserve_temp_wav()
        .map_err(|e| FallbackError::Failed(format!("failed to create temp wav: {e}")))?;

    let mut cmd = Command::new(program);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"])
        .arg(&input.0)
        .args([
            "-map",
            "0:a:0",
            "-vn",
            "-f",
            "wav",
            "-acodec",
            pcm_codec.ffmpeg_name(),
        ])
        .arg(&guard.0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn().map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            FallbackError::NotAvailable
        } else {
            FallbackError::Failed(format!("failed to spawn ffmpeg: {err}"))
        }
    })?;

    let stderr = child
        .stderr
        .take()
        .map(|pipe| std::thread::spawn(move || drain_stderr(pipe)));
    let join_stderr = |handle: Option<std::thread::JoinHandle<Vec<u8>>>| {
        handle.and_then(|h| h.join().ok()).unwrap_or_default()
    };

    let started = std::time::Instant::now();
    let status = loop {
        if cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            join_stderr(stderr);
            return Err(FallbackError::Cancelled);
        }
        if started.elapsed() > MAX_TRANSCODE_TIME {
            let _ = child.kill();
            let _ = child.wait();
            join_stderr(stderr);
            return Err(FallbackError::Failed(format!(
                "ffmpeg conversion timed out after {} seconds",
                MAX_TRANSCODE_TIME.as_secs()
            )));
        }
        if std::fs::metadata(&guard.0).is_ok_and(|meta| meta.len() > max_wav_bytes) {
            let _ = child.kill();
            let _ = child.wait();
            join_stderr(stderr);
            return Err(over_cap());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(POLL),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                join_stderr(stderr);
                return Err(FallbackError::Failed(format!("ffmpeg wait failed: {e}")));
            }
        }
    };
    let stderr = join_stderr(stderr);
    if std::fs::metadata(&guard.0).is_ok_and(|meta| meta.len() > max_wav_bytes) {
        return Err(over_cap());
    }
    drop(input);

    if !status.success() {
        let stderr = String::from_utf8_lossy(&stderr).trim().to_string();
        let detail = if stderr.is_empty() {
            format!("ffmpeg exited with {status}")
        } else {
            format!("ffmpeg failed: {stderr}")
        };
        return Err(FallbackError::Failed(detail));
    }

    let file = File::open(&guard.0)
        .map_err(|e| FallbackError::Failed(format!("failed to open transcoded wav: {e}")))?;
    let len = file.metadata().ok().map(|m| m.len());
    if len == Some(0) {
        return Err(FallbackError::Failed(
            "ffmpeg produced an empty wav file".to_string(),
        ));
    }

    let mut hint = Hint::new();
    hint.with_extension("wav");

    let wav: Box<dyn MediaSource> = Box::new(TempWavSource {
        file,
        len,
        _guard: guard,
    });
    Ok((wav, hint))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decoder;

    #[test]
    fn temp_wav_source_removes_file_on_drop() {
        let guard = reserve_temp_wav().expect("reserve temp wav");
        let path = guard.0.clone();
        assert!(path.exists());

        let file = File::open(&path).expect("open temp wav");
        let source = TempWavSource {
            file,
            len: Some(0),
            _guard: guard,
        };
        assert!(source.is_seekable());
        drop(source);

        assert!(!path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn temp_files_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let guard = reserve_temp_wav().expect("reserve temp wav");
        let mode = std::fs::metadata(&guard.0)
            .expect("stat")
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o077,
            0,
            "temp file mode {mode:o} is readable by others"
        );
    }

    /// `moov` after `mdat` needs a seekable input; a pipe yields a header-only WAV.
    #[test]
    fn transcodes_mp4_with_trailing_moov() {
        let dir = std::env::temp_dir().join(format!("kopuz-ffmpeg-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let input = dir.join("tone.m4a");
        let made = Command::new(ffmpeg_program())
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
            ])
            .arg("sine=frequency=440:duration=2")
            .args(["-c:a", "ac3", "-f", "mp4"])
            .arg(&input)
            .status();
        // Skipped where ffmpeg, or its AC-3 encoder, is missing.
        if !made.is_ok_and(|status| status.success()) {
            return;
        }

        let source: Box<dyn MediaSource> = Box::new(File::open(&input).expect("open sample"));
        let (wav, _) = transcode_to_wav(source, &|| false).expect("transcode");
        let _ = std::fs::remove_dir_all(&dir);
        // 2 s of 48 kHz stereo f32 is ~768 KB; a header-only result is under 100 bytes.
        assert!(
            wav.byte_len().unwrap_or(0) > 100_000,
            "wav too short: {:?}",
            wav.byte_len()
        );
    }

    #[test]
    fn cancelled_conversion_stops_before_ffmpeg() {
        let source: Box<dyn MediaSource> = Box::new(io::Cursor::new(vec![0u8; 1 << 20]));
        let err = transcode_to_wav(source, &|| true)
            .err()
            .expect("cancelled conversion should fail");
        assert!(matches!(err, FallbackError::Cancelled));
    }

    #[test]
    fn a_wav_expected_over_the_cap_is_refused_before_reading_the_source() {
        let mut source = io::Cursor::new(vec![0u8; 16]);
        source.set_position(8);
        let err = transcode_to_wav_with_codec(
            &mut source,
            PcmCodec::F32Le,
            Some(PcmCodec::F32Le.max_wav_bytes() + 1),
            &|| false,
        )
        .err()
        .expect("too long");
        assert!(matches!(err, FallbackError::Failed(_)));
        assert_eq!(source.position(), 8);
    }

    #[test]
    fn non_seekable_source_is_rejected() {
        let (source, _) = decoder::from_stream_with_hint(io::Cursor::new(vec![0u8; 16]), "bin");
        let err = transcode_to_wav(source, &|| false)
            .err()
            .expect("non-seekable source should fail");
        assert!(matches!(err, FallbackError::Failed(_)));
    }
}
