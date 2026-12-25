//! Decoded audio for plugins: the head or tail of a file as mono, at about 11 kHz.
//!
//! ```text
//!  file ─▶ decode ─▶ mean of channels ─▶ block mean (low-pass + decimate) ─▶ head / tail window
//! ```

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use plugin_host::wit::audio::{Clip, End};
use symphonia::core::audio::GenericAudioBufferRef;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as DecodeFailure;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, Timestamp};

/// Samples per second an excerpt comes close to.
const TARGET_RATE: f64 = 11_025.0;

/// The excerpt of the file at `path`, blocking: run it off the async runtime.
/// Decoding stops with an error once `cancel` is set, as when nobody waits for it.
pub fn excerpt(path: &Path, end: End, seconds: f32, cancel: &AtomicBool) -> Result<Clip, String> {
    let undecodable = || "the file cannot be decoded".to_string();
    let (source, hint) = player::decoder::open_file(path).map_err(|_| undecodable())?;
    let stream = MediaSourceStream::new(source, Default::default());
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|_| undecodable())?;
    let track = format
        .first_track(TrackType::Audio)
        .ok_or_else(undecodable)?;
    let track_id = track.id;
    let time_base = track.time_base;
    let num_frames = track.num_frames;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .ok_or_else(undecodable)?;
    let known_duration = time_base
        .zip(num_frames)
        .and_then(|(tb, frames)| tb.calc_time(Timestamp::from(frames as i64)))
        .map(|t| t.as_secs_f64())
        .or_else(|| {
            num_frames
                .zip(params.sample_rate)
                .filter(|(_, rate)| *rate > 0)
                .map(|(frames, rate)| frames as f64 / f64::from(rate))
        });
    // Beat analysis ignores the level, so libopus's unapplied output gain does not matter here.
    let (mut decoder, _) = player::decoder::audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|_| undecodable())?;

    // For tail excerpts of long tracks with known duration, seek close to the tail
    // instead of decoding the entire file from 0:00.
    let mut seeked_offset_secs: Option<f64> = None;
    if matches!(end, End::Tail)
        && let Some(total_secs) = known_duration
        && total_secs > f64::from(seconds) + 2.0
    {
        let seek_secs = (total_secs - f64::from(seconds) - 1.0).max(0.0);
        if let Some(time) = Time::try_from_secs_f64(seek_secs) {
            let seek_to = SeekTo::Time {
                time,
                track_id: Some(track_id),
            };
            let seek_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                format.seek(SeekMode::Coarse, seek_to)
            }));
            if let Ok(Ok(seeked)) = seek_res {
                decoder.reset();
                seeked_offset_secs = time_base
                    .and_then(|tb| tb.calc_time(seeked.actual_ts))
                    .map(|t| t.as_secs_f64())
                    .or(Some(seek_secs));
            }
        }
    }

    let mut window: Option<Window> = None;
    let mut interleaved: Vec<f32> = Vec::new();
    while let Ok(Some(packet)) = format.next_packet() {
        if cancel.load(Ordering::Relaxed) {
            return Err("the excerpt was cancelled".to_string());
        }
        if packet.track_id != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(DecodeFailure::DecodeError(_)) => continue,
            Err(_) => break,
        };
        let window = window.get_or_insert_with(|| Window::new(decoded.spec().rate(), end, seconds));
        mix_down(&decoded, &mut interleaved, |sample| window.push(sample));
        // Stop decoding immediately once the head window is full and duration is known.
        if matches!(end, End::Head) && known_duration.is_some() && window.is_head_full() {
            break;
        }
    }
    window
        .and_then(|w| w.finish(known_duration, seeked_offset_secs))
        .ok_or_else(|| "the file holds no audio".to_string())
}

/// Each frame's channels averaged into one sample.
fn mix_down(buf: &GenericAudioBufferRef, scratch: &mut Vec<f32>, mut sink: impl FnMut(f32)) {
    let channels = buf.num_planes().max(1);
    scratch.clear();
    buf.copy_to_vec_interleaved(scratch);
    for frame in scratch.chunks_exact(channels) {
        sink(frame.iter().sum::<f32>() / channels as f32);
    }
}

/// The samples wanted of one end, kept as the file streams in.
struct Window {
    end: End,
    /// Input samples averaged into one output sample: a box low-pass before
    /// dropping samples, so what is above the new Nyquist does not fold down.
    factor: usize,
    input_rate: u32,
    rate: u32,
    frames: u64,
    sum: f32,
    in_block: usize,
    /// Output samples wanted at most.
    keep: usize,
    /// Output samples produced so far.
    produced: u64,
    kept: VecDeque<f32>,
}

impl Window {
    fn new(input_rate: u32, end: End, seconds: f32) -> Self {
        let factor = ((f64::from(input_rate) / TARGET_RATE).round() as usize).max(1);
        let rate = (input_rate as usize / factor) as u32;
        Self {
            end,
            factor,
            input_rate,
            rate,
            frames: 0,
            sum: 0.0,
            in_block: 0,
            keep: (f64::from(seconds) * f64::from(rate)) as usize,
            produced: 0,
            kept: VecDeque::new(),
        }
    }

    fn push(&mut self, sample: f32) {
        self.frames += 1;
        self.sum += sample;
        self.in_block += 1;
        if self.in_block < self.factor {
            return;
        }

        let mean = (self.sum / self.factor as f32).clamp(-1.0, 1.0);
        self.sum = 0.0;
        self.in_block = 0;
        self.produced += 1;
        match self.end {
            // The head is complete once full; the rest only counts.
            End::Head if self.kept.len() >= self.keep => {}
            End::Head => self.kept.push_back(mean),
            End::Tail => {
                if self.kept.len() >= self.keep {
                    self.kept.pop_front();
                }
                self.kept.push_back(mean);
            }
        }
    }

    fn is_head_full(&self) -> bool {
        self.kept.len() >= self.keep
    }

    fn finish(self, known_duration: Option<f64>, seeked_offset_secs: Option<f64>) -> Option<Clip> {
        if self.kept.is_empty() {
            return None;
        }

        let decoded_secs = self.frames as f64 / f64::from(self.input_rate);
        let kept_secs = self.kept.len() as f64 * self.factor as f64 / f64::from(self.input_rate);
        let duration = match (known_duration, seeked_offset_secs) {
            (Some(known), Some(seeked)) => known.max(seeked + decoded_secs),
            (Some(known), None) => known.max(decoded_secs),
            (None, Some(seeked)) => seeked + decoded_secs,
            (None, None) => decoded_secs,
        };
        let offset = match self.end {
            End::Head => 0.0,
            End::Tail => match seeked_offset_secs {
                Some(_) => (duration - kept_secs).max(0.0),
                None => {
                    let first = self.produced.saturating_sub(self.kept.len() as u64);
                    first as f64 * self.factor as f64 / f64::from(self.input_rate)
                }
            },
        };
        Some(Clip {
            rate: self.rate,
            offset,
            duration,
            samples: self.kept.into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INPUT_RATE: u32 = 44_100;

    static NOT_CANCELLED: AtomicBool = AtomicBool::new(false);

    /// A mono 16-bit WAV of `seconds`: a ramp that rises 0 to 1 over the file, so a sample says where it came from.
    fn ramp_wav(dir: &Path, seconds: u32) -> std::path::PathBuf {
        let frames = INPUT_RATE * seconds;
        let mut bytes = Vec::new();
        bytes.extend(b"RIFF");
        bytes.extend((36 + frames * 2).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(INPUT_RATE.to_le_bytes());
        bytes.extend((INPUT_RATE * 2).to_le_bytes());
        bytes.extend(2u16.to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend((frames * 2).to_le_bytes());
        for frame in 0..frames {
            let level = frame as f32 / frames as f32;
            bytes.extend(((level * f32::from(i16::MAX)) as i16).to_le_bytes());
        }
        let path = dir.join("ramp.wav");
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn a_head_starts_at_zero_and_is_decimated() {
        let dir = tempfile::tempdir().unwrap();
        let path = ramp_wav(dir.path(), 10);
        let clip = excerpt(&path, End::Head, 2.0, &NOT_CANCELLED).unwrap();
        assert_eq!(clip.rate, 11_025);
        assert_eq!(clip.samples.len(), 2 * 11_025);
        assert_eq!(clip.offset, 0.0);
        assert!((clip.duration - 10.0).abs() < 0.01, "{}", clip.duration);
        assert!(clip.samples[0] < 0.01);
        assert!(clip.samples.last().unwrap() < &0.25);
    }

    #[test]
    fn a_tail_sits_where_the_track_ends() {
        let dir = tempfile::tempdir().unwrap();
        let path = ramp_wav(dir.path(), 10);
        let clip = excerpt(&path, End::Tail, 2.0, &NOT_CANCELLED).unwrap();
        assert_eq!(clip.samples.len(), 2 * 11_025);
        assert!((clip.offset - 8.0).abs() < 0.01, "{}", clip.offset);
        assert!(clip.samples[0] > 0.75);
        assert!(clip.samples.last().unwrap() > &0.95);
    }

    #[test]
    fn a_short_track_comes_back_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = ramp_wav(dir.path(), 1);
        let clip = excerpt(&path, End::Tail, 30.0, &NOT_CANCELLED).unwrap();
        assert_eq!(clip.offset, 0.0);
        assert_eq!(clip.samples.len(), 11_025);
    }

    #[test]
    fn an_opus_file_has_an_excerpt() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tone.opus");
        let bytes = include_bytes!("../../player/src/engine/testdata/tone_replaygain.opus");
        std::fs::write(&path, bytes).unwrap();
        let clip = excerpt(&path, End::Head, 1.0, &NOT_CANCELLED).unwrap();
        assert!(!clip.samples.is_empty());
    }

    #[test]
    fn a_file_that_is_no_audio_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("not-audio.wav");
        std::fs::write(&path, b"words, not sound").unwrap();
        assert!(excerpt(&path, End::Head, 5.0, &NOT_CANCELLED).is_err());
    }

    #[test]
    fn a_cancelled_decode_stops_early() {
        let dir = tempfile::tempdir().unwrap();
        let path = ramp_wav(dir.path(), 10);
        let cancelled = AtomicBool::new(true);
        assert!(excerpt(&path, End::Tail, 2.0, &cancelled).is_err());
    }
}
