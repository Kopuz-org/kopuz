//! Stateful polyphase Kaiser-windowed sinc FIR resampler.
//!
//! Used only when the source sample rate (scaled by playback speed) differs
//! from the output stream's sample rate. When rates match at unity speed the
//! decode worker bypasses this module completely for bit-exact pass-through.

use std::f64::consts::PI;

/// Taps on each side of the filter when upsampling. Downsampling widens it by
/// the ratio, or its transition band would reach far past the output's Nyquist.
const BASE_HALF_TAPS: usize = 48;
const PHASES: usize = 256;
const KAISER_BETA: f64 = 8.5;
/// Half the width of that window's transition band, in input Nyquists times taps.
const HALF_TRANSITION: f64 = 2.65;

/// Stateful multi-channel Kaiser-windowed sinc resampler that preserves exact
/// fractional phase and sample history across decoded packet boundaries.
pub(crate) struct SincResampler {
    channels: usize,
    src_rate: u32,
    dst_rate: u32,
    step: f64,
    half_taps: usize,
    /// Precomputed `[PHASES + 1][half_taps * 2]` filter bank (last entry equals phase 0
    /// shifted by one sample so linear interpolation between phases works cleanly).
    table: Vec<f32>,
    /// Interleaved input history + lookahead buffer.
    buf: Vec<f32>,
    /// Current read position in frames inside `buf`.
    pos: f64,
    /// The history still holds zeros instead of an extension of the first samples.
    unprimed: bool,
}

impl SincResampler {
    pub(crate) fn new(channels: usize, src_rate: u32, dst_rate: u32) -> Self {
        let channels = channels.max(1);
        let src_rate = src_rate.max(1);
        let dst_rate = dst_rate.max(1);
        let step = f64::from(src_rate) / f64::from(dst_rate);
        let ratio = step.max(1.0);
        let half_taps = (BASE_HALF_TAPS as f64 * ratio).ceil() as usize;
        let cutoff = (1.0 - HALF_TRANSITION / BASE_HALF_TAPS as f64) / ratio;
        let table = build_table(cutoff, half_taps);
        let mut resampler = Self {
            channels,
            src_rate,
            dst_rate,
            step,
            half_taps,
            table,
            buf: Vec::new(),
            pos: 0.0,
            unprimed: true,
        };
        resampler.reset();
        resampler
    }

    pub(crate) fn matches(&self, channels: usize, src_rate: u32, dst_rate: u32) -> bool {
        self.channels == channels.max(1)
            && self.src_rate == src_rate.max(1)
            && self.dst_rate == dst_rate.max(1)
    }

    /// Clear filter history after a seek or stream reset.
    pub(crate) fn reset(&mut self) {
        let lead = self.half_taps - 1;
        self.buf.clear();
        self.buf.resize(lead * self.channels, 0.0);
        self.pos = lead as f64;
        self.unprimed = true;
    }

    /// Input frames taken in but not yet played.
    pub(crate) fn pending_frames(&self) -> f64 {
        (self.buf.len() / self.channels) as f64 - self.pos
    }

    /// Play what the filter still holds at the end of a stream. The signal is
    /// mirrored past its last sample: a zero there would click when the next
    /// track of an album carries it on.
    pub(crate) fn flush(&mut self, out: &mut Vec<f32>) {
        let channels = self.channels;
        let frames = self.buf.len() / channels;
        // A stream this short left the history empty: hold its last sample instead.
        let start = match self.unprimed {
            true => self.half_taps - 1,
            false => 0,
        };
        let mut tail = Vec::with_capacity(self.half_taps * channels);
        for k in 1..=self.half_taps {
            for ch in 0..channels {
                let last = self.buf[(frames - 1) * channels + ch];
                let mirrored = frames
                    .checked_sub(1 + k)
                    .filter(|frame| *frame >= start)
                    .map_or(last, |frame| self.buf[frame * channels + ch]);
                tail.push(2.0 * last - mirrored);
            }
        }
        self.process(&tail, out);
    }

    /// Mirror the first samples into the history, as `flush` does past the last.
    fn prime(&mut self) {
        let channels = self.channels;
        let lead = self.half_taps - 1;
        for k in 1..=lead {
            for ch in 0..channels {
                let first = self.buf[lead * channels + ch];
                let mirrored = self.buf[(lead + k) * channels + ch];
                self.buf[(lead - k) * channels + ch] = 2.0 * first - mirrored;
            }
        }
        self.unprimed = false;
    }

    /// Resample interleaved `input` frames into `out` (clearing `out` first).
    pub(crate) fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        out.clear();
        if input.is_empty() {
            return;
        }
        let channels = self.channels;
        let half = self.half_taps;
        let (taps, lead) = (half * 2, half - 1);
        self.buf.extend_from_slice(input);
        let total_frames = self.buf.len() / channels;
        if total_frames <= lead + half {
            return;
        }
        if self.unprimed {
            self.prime();
        }

        let estimated_frames =
            ((total_frames as f64 - half as f64 - self.pos) / self.step).max(0.0) as usize + 2;
        out.reserve(estimated_frames * channels);

        while (self.pos.floor() as usize) + half < total_frames {
            let idx = self.pos.floor() as usize;
            let frac = self.pos - idx as f64;
            let phase_pos = frac * PHASES as f64;
            let phase = (phase_pos.floor() as usize).min(PHASES - 1);
            let alpha = (phase_pos - phase as f64) as f32;
            let inv_alpha = 1.0 - alpha;

            let row0 = &self.table[phase * taps..(phase + 1) * taps];
            let row1 = &self.table[(phase + 1) * taps..(phase + 2) * taps];
            let base_frame = idx - lead;

            for ch in 0..channels {
                let mut acc = 0.0_f32;
                let mut sample_idx = base_frame * channels + ch;
                for (c0, c1) in row0.iter().zip(row1) {
                    let coeff = c0 * inv_alpha + c1 * alpha;
                    acc += self.buf[sample_idx] * coeff;
                    sample_idx += channels;
                }
                out.push(acc);
            }

            self.pos += self.step;
        }

        let drop_frames = (self.pos.floor() as usize).saturating_sub(lead);
        if drop_frames > 0 {
            let drain_frames = drop_frames.min(total_frames);
            self.buf.drain(..drain_frames * channels);
            self.pos -= drain_frames as f64;
        }
    }
}

fn build_table(cutoff: f64, half_taps: usize) -> Vec<f32> {
    let inv_i0 = 1.0 / bessel_i0(KAISER_BETA);
    let half_span = half_taps as f64;
    let (taps, lead) = (half_taps * 2, half_taps - 1);
    let mut table = vec![0.0_f32; (PHASES + 1) * taps];
    let mut raw = vec![0.0_f64; taps];

    for phase in 0..=PHASES {
        let frac = phase as f64 / PHASES as f64;
        let mut sum = 0.0_f64;
        for (k, slot) in raw.iter_mut().enumerate() {
            let x = (k as f64 - lead as f64) - frac;
            let norm = x / half_span;
            if norm.abs() >= 1.0 {
                *slot = 0.0;
                continue;
            }
            let window = bessel_i0(KAISER_BETA * (1.0 - norm * norm).sqrt()) * inv_i0;
            let value = sinc(cutoff * x) * cutoff * window;
            *slot = value;
            sum += value;
        }
        let scale = if sum.abs() > 1e-12 { 1.0 / sum } else { 1.0 };
        let row = &mut table[phase * taps..(phase + 1) * taps];
        for (dst, src) in row.iter_mut().zip(&raw) {
            *dst = (src * scale) as f32;
        }
    }
    table
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.0
    } else {
        let px = PI * x;
        px.sin() / px
    }
}

/// Zeroth-order modified Bessel function of the first kind `I_0(x)`.
fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0_f64;
    let mut term = 1.0_f64;
    let half_x = x * 0.5;
    let half_x_sq = half_x * half_x;
    for k in 1..=32 {
        term *= half_x_sq / f64::from(k * k);
        sum += term;
        if term < sum * 1e-15 {
            break;
        }
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_stereo(rate: u32, hz: f64, frames: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let s = (2.0 * PI * hz * i as f64 / f64::from(rate)).sin() as f32;
            out.push(s);
            out.push(-s);
        }
        out
    }

    #[test]
    fn dc_signal_preserves_unity_gain_across_packets() {
        let mut resampler = SincResampler::new(2, 44_100, 48_000);
        let mut all = Vec::new();
        let mut chunk_out = Vec::new();
        for _ in 0..8 {
            let chunk = vec![0.75_f32; 512 * 2];
            resampler.process(&chunk, &mut chunk_out);
            all.extend_from_slice(&chunk_out);
        }
        // Skip the initial filter warm-up frames.
        for &sample in &all[64 * 2..] {
            assert!((sample - 0.75).abs() < 1e-4, "expected 0.75, got {sample}");
        }
    }

    #[test]
    fn upsampling_preserves_sine_continuity_across_packet_boundaries() {
        let src_rate = 44_100;
        let dst_rate = 48_000;
        let hz = 1_000.0;
        let input = sine_stereo(src_rate, hz, 4_096);

        // Process in small packets to exercise cross-packet history stitching.
        let mut resampler = SincResampler::new(2, src_rate, dst_rate);
        let mut streamed = Vec::new();
        let mut tmp = Vec::new();
        for packet in input.chunks(256 * 2) {
            resampler.process(packet, &mut tmp);
            streamed.extend_from_slice(&tmp);
        }

        // Process as one single block — streamed output must match bit-for-bit.
        let mut single = SincResampler::new(2, src_rate, dst_rate);
        let mut monolithic = Vec::new();
        single.process(&input, &mut monolithic);
        assert_eq!(streamed.len(), monolithic.len());
        for (a, b) in streamed.iter().zip(&monolithic) {
            assert!((a - b).abs() < 1e-6, "boundary mismatch: {a} vs {b}");
        }

        // Steady-state amplitude of the 1 kHz tone stays near 1.0 with stereo inversion intact.
        let steady = &streamed[200 * 2..streamed.len() - 200 * 2];
        let peak = steady.iter().map(|s| s.abs()).fold(0.0_f32, f32::max);
        assert!((peak - 1.0).abs() < 0.01, "expected peak ~1.0, got {peak}");
        for frame in steady.chunks_exact(2) {
            assert!((frame[0] + frame[1]).abs() < 1e-5);
        }
    }

    #[test]
    fn downsampling_attenuates_above_nyquist_aliases() {
        for (src, dst, hz) in [
            (96_000, 44_100, 30_000.0),
            (96_000, 48_000, 28_000.0),
            (192_000, 48_000, 28_000.0),
            (192_000, 44_100, 28_000.0),
            (384_000, 48_000, 28_000.0),
        ] {
            let input = sine_stereo(src, hz, 32_768);
            let mut out = Vec::new();
            SincResampler::new(2, src, dst).process(&input, &mut out);
            let steady = &out[128 * 2..out.len() - 128 * 2];
            let peak = steady.iter().map(|s| s.abs()).fold(0.0_f32, f32::max);
            assert!(
                peak < 1e-4,
                "{src} -> {dst}: expected 80 dB alias rejection, got peak {peak}"
            );
        }
    }

    #[test]
    fn downsampling_keeps_the_treble() {
        for (src, dst) in [(192_000, 48_000), (384_000, 48_000), (48_000, 44_100)] {
            let input = sine_stereo(src, 18_000.0, 32_768);
            let mut out = Vec::new();
            SincResampler::new(2, src, dst).process(&input, &mut out);
            let steady = &out[128 * 2..out.len() - 128 * 2];
            let power = steady.iter().map(|s| f64::from(s * s)).sum::<f64>();
            let rms = (power / steady.len() as f64).sqrt();
            assert!((rms - 0.5_f64.sqrt()).abs() < 0.01, "{src} -> {dst}: {rms}");
        }
    }

    #[test]
    fn a_tone_split_over_two_tracks_joins_without_a_click() {
        for (src, dst) in [(44_100, 48_000), (96_000, 48_000), (48_000, 44_100)] {
            let tone = sine_stereo(src, 60.0, src as usize);
            let (first, second) = tone.split_at((src as usize / 2 + 50) * 2);
            let mut out = Vec::new();
            for part in [first, second] {
                let mut resampler = SincResampler::new(2, src, dst);
                for flushed in [false, true] {
                    let mut chunk = Vec::new();
                    match flushed {
                        false => resampler.process(part, &mut chunk),
                        true => resampler.flush(&mut chunk),
                    }
                    out.extend_from_slice(&chunk);
                }
            }
            assert!(out.len().div_ceil(2).abs_diff(dst as usize) <= 1);
            let bend = out
                .chunks_exact(2)
                .map(|frame| frame[0])
                .collect::<Vec<_>>()
                .windows(3)
                .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
                .fold(0.0_f32, f32::max);
            assert!(bend < 0.01, "{src} -> {dst}: click of {bend}");
        }
    }

    #[test]
    fn a_stream_shorter_than_the_filter_still_plays() {
        let mut resampler = SincResampler::new(2, 44_100, 48_000);
        let mut out = Vec::new();
        resampler.process(&[0.5; 20], &mut out);
        assert!(out.is_empty());
        resampler.flush(&mut out);
        assert_eq!(out.len(), 11 * 2);
        assert!(out.iter().all(|s| (s - 0.5).abs() < 1e-3), "{out:?}");
    }
}
