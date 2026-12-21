//! Stateful polyphase Kaiser-windowed sinc FIR resampler.
//!
//! Used only when the source sample rate (scaled by playback speed) differs
//! from the output stream's sample rate. When rates match at unity speed the
//! decode worker bypasses this module completely for bit-exact pass-through.

use std::f64::consts::PI;

const HALF_TAPS: usize = 16;
const TAPS: usize = HALF_TAPS * 2;
const LEAD: usize = HALF_TAPS - 1;
const PHASES: usize = 256;
const KAISER_BETA: f64 = 8.5;

/// Stateful multi-channel Kaiser-windowed sinc resampler that preserves exact
/// fractional phase and sample history across decoded packet boundaries.
pub(crate) struct SincResampler {
    channels: usize,
    src_rate: u32,
    dst_rate: u32,
    step: f64,
    /// Precomputed `[PHASES + 1][TAPS]` filter bank (last entry equals phase 0
    /// shifted by one sample so linear interpolation between phases works cleanly).
    table: Vec<f32>,
    /// Interleaved input history + lookahead buffer.
    buf: Vec<f32>,
    /// Current read position in frames inside `buf`.
    pos: f64,
}

impl SincResampler {
    pub(crate) fn new(channels: usize, src_rate: u32, dst_rate: u32) -> Self {
        let channels = channels.max(1);
        let src_rate = src_rate.max(1);
        let dst_rate = dst_rate.max(1);
        let step = f64::from(src_rate) / f64::from(dst_rate);
        let cutoff = if dst_rate < src_rate {
            0.94 * (f64::from(dst_rate) / f64::from(src_rate))
        } else {
            0.96
        };
        let table = build_table(cutoff);
        let mut resampler = Self {
            channels,
            src_rate,
            dst_rate,
            step,
            table,
            buf: Vec::new(),
            pos: LEAD as f64,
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
        self.buf.clear();
        self.buf.resize(LEAD * self.channels, 0.0);
        self.pos = LEAD as f64;
    }

    /// Resample interleaved `input` frames into `out` (clearing `out` first).
    pub(crate) fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        out.clear();
        if input.is_empty() {
            return;
        }
        let channels = self.channels;
        self.buf.extend_from_slice(input);
        let total_frames = self.buf.len() / channels;
        if total_frames <= LEAD + HALF_TAPS {
            return;
        }

        let estimated_frames =
            ((total_frames as f64 - HALF_TAPS as f64 - self.pos) / self.step).max(0.0) as usize + 2;
        out.reserve(estimated_frames * channels);

        while (self.pos.floor() as usize) + HALF_TAPS < total_frames {
            let idx = self.pos.floor() as usize;
            let frac = self.pos - idx as f64;
            let phase_pos = frac * PHASES as f64;
            let phase = (phase_pos.floor() as usize).min(PHASES - 1);
            let alpha = (phase_pos - phase as f64) as f32;
            let inv_alpha = 1.0 - alpha;

            let row0 = &self.table[phase * TAPS..(phase + 1) * TAPS];
            let row1 = &self.table[(phase + 1) * TAPS..(phase + 2) * TAPS];
            let base_frame = idx - LEAD;

            for ch in 0..channels {
                let mut acc = 0.0_f32;
                let mut sample_idx = base_frame * channels + ch;
                for k in 0..TAPS {
                    let coeff = row0[k] * inv_alpha + row1[k] * alpha;
                    acc += self.buf[sample_idx] * coeff;
                    sample_idx += channels;
                }
                out.push(acc);
            }

            self.pos += self.step;
        }

        let drop_frames = (self.pos.floor() as usize).saturating_sub(LEAD);
        if drop_frames > 0 {
            let drain_frames = drop_frames.min(total_frames);
            self.buf.drain(..drain_frames * channels);
            self.pos -= drain_frames as f64;
        }
    }
}

fn build_table(cutoff: f64) -> Vec<f32> {
    let inv_i0 = 1.0 / bessel_i0(KAISER_BETA);
    let half_span = HALF_TAPS as f64;
    let mut table = vec![0.0_f32; (PHASES + 1) * TAPS];

    for phase in 0..=PHASES {
        let frac = phase as f64 / PHASES as f64;
        let mut raw = [0.0_f64; TAPS];
        let mut sum = 0.0_f64;
        for (k, slot) in raw.iter_mut().enumerate() {
            let x = (k as f64 - LEAD as f64) - frac;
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
        let row = &mut table[phase * TAPS..(phase + 1) * TAPS];
        for (dst, src) in row.iter_mut().zip(raw) {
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
        // 30 kHz tone at 96 kHz downsampled to 44.1 kHz (Nyquist 22.05 kHz) must be strongly rejected.
        let input = sine_stereo(96_000, 30_000.0, 8_192);
        let mut resampler = SincResampler::new(2, 96_000, 44_100);
        let mut out = Vec::new();
        resampler.process(&input, &mut out);
        let steady = &out[128 * 2..out.len() - 128 * 2];
        let peak = steady.iter().map(|s| s.abs()).fold(0.0_f32, f32::max);
        assert!(
            peak < 1e-3,
            "expected >60 dB alias rejection, got peak {peak}"
        );
    }
}
