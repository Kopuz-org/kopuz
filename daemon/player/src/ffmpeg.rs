//! Optional FFmpeg decode fallback for formats Symphonia cannot probe or decode.
//!
//! When Symphonia fails on a seekable source, this module shells out to `ffmpeg`
//! (from `KOPUZ_FFMPEG` or `PATH`) to transcode the stream to a temporary PCM
//! WAV file that Symphonia's built-in WAV demuxer can read and seek cleanly.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use symphonia::core::formats::probe::Hint;
use symphonia::core::io::MediaSource;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub(crate) enum FallbackError {
    NotAvailable,
    Failed(String),
}

impl std::fmt::Display for FallbackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAvailable => f.write_str("ffmpeg not available"),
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

fn reserve_temp_wav() -> io::Result<TempFileGuard> {
    let dir = std::env::temp_dir();
    let pid = std::process::id();
    for _ in 0..32 {
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("kopuz-ffmpeg-{pid}-{seq}.wav"));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(TempFileGuard(path)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not allocate temporary wav path",
    ))
}

/// Transcode a seekable media source to a temporary 32-bit float PCM WAV file.
pub(crate) fn transcode_to_wav(
    mut source: Box<dyn MediaSource>,
) -> Result<(Box<dyn MediaSource>, Hint), FallbackError> {
    if !source.is_seekable() {
        return Err(FallbackError::Failed(
            "source is not seekable for ffmpeg fallback".to_string(),
        ));
    }
    source
        .seek(SeekFrom::Start(0))
        .map_err(|e| FallbackError::Failed(format!("rewind before ffmpeg failed: {e}")))?;

    let guard = reserve_temp_wav()
        .map_err(|e| FallbackError::Failed(format!("failed to create temp wav: {e}")))?;

    let mut cmd = Command::new(ffmpeg_program());
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-y",
        "-i",
        "pipe:0",
        "-vn",
        "-f",
        "wav",
        "-acodec",
        "pcm_f32le",
    ])
    .arg(&guard.0)
    .stdin(Stdio::piped())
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

    if let Some(mut stdin) = child.stdin.take() {
        let copy_res = io::copy(&mut *source, &mut stdin);
        drop(stdin);
        if let Err(err) = copy_res
            && err.kind() != io::ErrorKind::BrokenPipe
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(FallbackError::Failed(format!(
                "failed streaming input to ffmpeg: {err}"
            )));
        }
    }

    let output = child
        .wait_with_output()
        .map_err(|e| FallbackError::Failed(format!("ffmpeg wait failed: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let detail = if stderr.is_empty() {
            format!("ffmpeg exited with {}", output.status)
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

    #[test]
    fn non_seekable_source_is_rejected() {
        let (source, _) = decoder::from_stream_with_hint(io::Cursor::new(vec![0u8; 16]), "bin");
        let err = transcode_to_wav(source)
            .err()
            .expect("non-seekable source should fail");
        assert!(matches!(err, FallbackError::Failed(_)));
    }
}
