//! Channel conversion (surround downmix) and stateful polyphase windowed-sinc resampling.

const HALF_TAPS: usize = 8;
const TAPS: usize = HALF_TAPS * 2;
const PHASES: usize = 256;
const COMPACT_FRAMES: usize = 4096;

/// Convert interleaved PCM between channel layouts, downmixing surround
/// layouts (3.0, 4.0, 5.0, 5.1, 7.1, and >2ch) into stereo without dropping
/// center or surround channels.
pub(super) fn convert_channels(
    samples: &[f32],
    src_channels: usize,
    dst_channels: usize,
    out: &mut Vec<f32>,
) {
    out.clear();
    if src_channels == 0 || dst_channels == 0 {
        return;
    }
    let frames = samples.len() / src_channels;
    out.reserve(frames * dst_channels);

    const C_MIX: f32 = std::f32::consts::FRAC_1_SQRT_2;

    if dst_channels == 1 && src_channels > 1 {
        let inv = 1.0 / src_channels as f32;
        for frame in samples.chunks_exact(src_channels) {
            out.push(frame.iter().copied().sum::<f32>() * inv);
        }
        return;
    }

    if dst_channels == 2 && src_channels > 2 {
        match src_channels {
            3 => {
                // FL, FR, FC
                let norm = 1.0 / (1.0 + C_MIX);
                for f in samples.chunks_exact(3) {
                    out.push((f[0] + f[2] * C_MIX) * norm);
                    out.push((f[1] + f[2] * C_MIX) * norm);
                }
            }
            4 => {
                // FL, FR, RL, RR
                let norm = 1.0 / (1.0 + C_MIX);
                for f in samples.chunks_exact(4) {
                    out.push((f[0] + f[2] * C_MIX) * norm);
                    out.push((f[1] + f[3] * C_MIX) * norm);
                }
            }
            5 => {
                // FL, FR, FC, RL, RR
                let norm = 1.0 / (1.0 + 2.0 * C_MIX);
                for f in samples.chunks_exact(5) {
                    out.push((f[0] + f[2] * C_MIX + f[3] * C_MIX) * norm);
                    out.push((f[1] + f[2] * C_MIX + f[4] * C_MIX) * norm);
                }
            }
            6 => {
                // ITU-R BS.775 5.1: FL, FR, FC, LFE, SL, SR
                let norm = 1.0 / (1.0 + 2.0 * C_MIX);
                for f in samples.chunks_exact(6) {
                    out.push((f[0] + f[2] * C_MIX + f[4] * C_MIX) * norm);
                    out.push((f[1] + f[2] * C_MIX + f[5] * C_MIX) * norm);
                }
            }
            8 => {
                // SMPTE 7.1: FL, FR, FC, LFE, BL, BR, SL, SR
                let norm = 1.0 / (1.0 + 3.0 * C_MIX);
                for f in samples.chunks_exact(8) {
                    out.push((f[0] + f[2] * C_MIX + f[4] * C_MIX + f[6] * C_MIX) * norm);
                    out.push((f[1] + f[2] * C_MIX + f[5] * C_MIX + f[7] * C_MIX) * norm);
                }
            }
            _ => {
                let extra_pairs = (src_channels.saturating_sub(3)).div_ceil(2);
                let norm = 1.0 / (1.0 + (1 + extra_pairs) as f32 * C_MIX);
                for f in samples.chunks_exact(src_channels) {
                    let mut left = f[0] + f[2] * C_MIX;
                    let mut right = f[1] + f[2] * C_MIX;
                    for (idx, &sample) in f[3..].iter().enumerate() {
                        if idx % 2 == 0 {
                            left += sample * C_MIX;
                        } else {
                            right += sample * C_MIX;
                        }
                    }
                    out.push(left * norm);
                    out.push(right * norm);
                }
            }
        }
        return;
    }

    for frame in 0..frames {
        let src_offset = frame * src_channels;
        for ch in 0..dst_channels {
            if ch < src_channels {
                out.push(samples[src_offset + ch]);
            } else if src_channels == 1 {
                out.push(samples[src_offset]);
            } else {
                out.push(0.0);
            }
        }
    }
}

/// Stateful polyphase windowed-sinc resampler with continuous fractional phase
/// across packets and low-pass anti-aliasing on downsampling.
#[derive(Default)]
pub(super) struct SincResampler {
    channels: usize,
    src_rate: u32,
    dst_rate: u32,
    seg_in_start: f64,
    seg_out_frames: u64,
    consumed_frames: u64,
    head_frames: usize,
    history: Vec<f32>,
    table: Vec<[f32; TAPS]>,
    table_cutoff: f64,
    active: bool,
}

impl SincResampler {
    pub(super) fn is_active(&self) -> bool {
        self.active
    }

    pub(super) fn reset(&mut self) {
        self.history.clear();
        self.head_frames = 0;
        self.seg_in_start = 0.0;
        self.seg_out_frames = 0;
        self.consumed_frames = 0;
        self.active = false;
    }

    fn abs_phase(&self) -> f64 {
        if self.dst_rate == 0 {
            self.seg_in_start
        } else {
            self.seg_in_start
                + (self.seg_out_frames as f64 * self.src_rate as f64) / self.dst_rate as f64
        }
    }

    fn rebuild_table(&mut self, cutoff: f64) {
        self.table.clear();
        self.table.reserve(PHASES + 1);
        let half = HALF_TAPS as f64;
        let width = TAPS as f64;

        for p in 0..=PHASES {
            let frac = p as f64 / PHASES as f64;
            let mut taps = [0.0_f64; TAPS];
            let mut sum = 0.0_f64;
            for (k, slot) in taps.iter_mut().enumerate() {
                let t = (k as f64 - (HALF_TAPS - 1) as f64) - frac;
                let u = ((t + half) / width).clamp(0.0, 1.0);
                // 3-term Blackman window: narrower transition than 4-term BH at
                // 16 taps while keeping >58 dB stopband rejection.
                let a = 2.0 * std::f64::consts::PI * u;
                let window = 0.42 - 0.5 * a.cos() + 0.08 * (2.0 * a).cos();
                let x = 2.0 * cutoff * t;
                let sinc = if x.abs() < 1e-12 {
                    1.0
                } else {
                    let px = std::f64::consts::PI * x;
                    px.sin() / px
                };
                let v = sinc * window;
                *slot = v;
                sum += v;
            }
            let inv = if sum.abs() > 1e-12 { 1.0 / sum } else { 1.0 };
            let mut out_taps = [0.0_f32; TAPS];
            for (dst, src) in out_taps.iter_mut().zip(taps) {
                *dst = (src * inv) as f32;
            }
            self.table.push(out_taps);
        }
        self.table_cutoff = cutoff;
    }

    pub(super) fn process(
        &mut self,
        samples: &[f32],
        channels: usize,
        src_rate: u32,
        dst_rate: u32,
        out: &mut Vec<f32>,
    ) {
        out.clear();
        if channels == 0 || src_rate == 0 || dst_rate == 0 {
            out.extend_from_slice(samples);
            return;
        }
        let ratio = dst_rate as f64 / src_rate as f64;
        if !ratio.is_finite() || ratio <= 0.0 {
            out.extend_from_slice(samples);
            return;
        }

        if self.channels != channels || !self.active {
            self.channels = channels;
            self.history.clear();
            self.head_frames = 0;
            self.history.resize((HALF_TAPS - 1) * channels, 0.0);
            self.seg_in_start = (HALF_TAPS - 1) as f64;
            self.seg_out_frames = 0;
            self.consumed_frames = 0;
            self.src_rate = src_rate;
            self.dst_rate = dst_rate;
            self.active = true;
        } else if self.src_rate != src_rate || self.dst_rate != dst_rate {
            self.seg_in_start = self.abs_phase();
            self.seg_out_frames = 0;
            self.src_rate = src_rate;
            self.dst_rate = dst_rate;
        }

        let cutoff = (0.45 * ratio.min(1.0)).max(0.01);
        if self.table.is_empty() || (self.table_cutoff - cutoff).abs() > 1e-6 {
            self.rebuild_table(cutoff);
        }

        let frames = samples.len() / channels;
        self.history
            .extend_from_slice(&samples[..frames * channels]);
        self.drain_available(out);
    }

    pub(super) fn flush(&mut self, out: &mut Vec<f32>) {
        out.clear();
        if !self.active || self.channels == 0 || self.src_rate == 0 || self.dst_rate == 0 {
            self.reset();
            return;
        }
        self.history
            .resize(self.history.len() + HALF_TAPS * self.channels, 0.0);
        self.drain_available(out);
        self.reset();
    }

    fn drain_available(&mut self, out: &mut Vec<f32>) {
        let chs = self.channels;
        let total_frames = self.history.len() / chs;
        let avail = total_frames.saturating_sub(self.head_frames);
        if avail <= HALF_TAPS {
            return;
        }
        let limit = (avail - HALF_TAPS) as f64;
        let step = self.src_rate as f64 / self.dst_rate as f64;
        let cur_phase = self.abs_phase() - self.consumed_frames as f64;
        let est = ((limit - cur_phase).max(0.0) / step).ceil() as usize;
        out.reserve(est * chs);

        loop {
            let phase = self.abs_phase() - self.consumed_frames as f64;
            if phase + 1e-9 >= limit {
                break;
            }
            let center = phase.floor() as usize;
            let frac = phase - center as f64;
            let pos = frac * PHASES as f64;
            let p0 = (pos.floor() as usize).min(PHASES - 1);
            let alpha = (pos - p0 as f64) as f32;
            let t0 = &self.table[p0];
            let t1 = &self.table[p0 + 1];
            let mut taps = [0.0_f32; TAPS];
            for k in 0..TAPS {
                taps[k] = t0[k] + (t1[k] - t0[k]) * alpha;
            }
            let base_frame = self.head_frames + center - (HALF_TAPS - 1);

            match chs {
                2 => {
                    let slice = &self.history[base_frame * 2..(base_frame + TAPS) * 2];
                    let (mut acc_l, mut acc_r) = (0.0_f32, 0.0_f32);
                    for (k, &tap) in taps.iter().enumerate() {
                        acc_l += slice[k * 2] * tap;
                        acc_r += slice[k * 2 + 1] * tap;
                    }
                    out.push(acc_l);
                    out.push(acc_r);
                }
                1 => {
                    let slice = &self.history[base_frame..base_frame + TAPS];
                    let mut acc = 0.0_f32;
                    for (k, &tap) in taps.iter().enumerate() {
                        acc += slice[k] * tap;
                    }
                    out.push(acc);
                }
                _ => {
                    for ch in 0..chs {
                        let mut acc = 0.0_f32;
                        for (k, &tap) in taps.iter().enumerate() {
                            acc += self.history[(base_frame + k) * chs + ch] * tap;
                        }
                        out.push(acc);
                    }
                }
            }
            self.seg_out_frames += 1;
        }

        let phase_after = self.abs_phase() - self.consumed_frames as f64;
        let drop_frames = (phase_after.floor() as usize)
            .saturating_sub(HALF_TAPS - 1)
            .min(avail);
        if drop_frames > 0 {
            self.head_frames += drop_frames;
            self.consumed_frames += drop_frames as u64;
            if self.head_frames >= COMPACT_FRAMES {
                self.history.drain(..self.head_frames * chs);
                self.head_frames = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{SincResampler, convert_channels};

    #[test]
    fn resampler_is_chunk_invariant_and_drift_free() {
        let src_rate = 44_100u32;
        let dst_rate = 48_000u32;
        let frames = src_rate as usize;
        let mut input = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let t = i as f64 / src_rate as f64;
            input.push((2.0 * std::f64::consts::PI * 440.0 * t).sin() as f32);
            input.push((2.0 * std::f64::consts::PI * 880.0 * t).sin() as f32);
        }

        let mut whole_r = SincResampler::default();
        let mut whole_out = Vec::new();
        let mut buf = Vec::new();
        whole_r.process(&input, 2, src_rate, dst_rate, &mut buf);
        whole_out.extend_from_slice(&buf);
        whole_r.flush(&mut buf);
        whole_out.extend_from_slice(&buf);

        let mut chunk_r = SincResampler::default();
        let mut chunk_out = Vec::new();
        for chunk in input.chunks(1024 * 2) {
            chunk_r.process(chunk, 2, src_rate, dst_rate, &mut buf);
            chunk_out.extend_from_slice(&buf);
        }
        chunk_r.flush(&mut buf);
        chunk_out.extend_from_slice(&buf);

        assert_eq!(whole_out.len() / 2, dst_rate as usize);
        assert_eq!(whole_out.len(), chunk_out.len());
        let max_diff = whole_out
            .iter()
            .zip(&chunk_out)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(max_diff < 1e-6, "max diff {max_diff}");
    }

    #[test]
    fn resampler_attenuates_aliasing_above_target_nyquist() {
        let src_rate = 96_000u32;
        let dst_rate = 48_000u32;
        let input: Vec<f32> = (0..4096)
            .map(|i| {
                (2.0 * std::f64::consts::PI * 36_000.0 * i as f64 / src_rate as f64).sin() as f32
            })
            .collect();

        let mut r = SincResampler::default();
        let mut out = Vec::new();
        r.process(&input, 1, src_rate, dst_rate, &mut out);
        let steady = &out[64..out.len() - 64];
        let peak = steady.iter().map(|s| s.abs()).fold(0.0_f32, f32::max);
        assert!(peak < 0.01, "expected 36 kHz rejection (peak={peak})");
    }

    #[test]
    fn resampler_handles_extreme_downsample_across_packets() {
        let mut r = SincResampler::default();
        let pkt = vec![0.25_f32; 4096 * 2];
        let mut out = Vec::new();
        let mut total_frames = 0usize;
        for _ in 0..3 {
            r.process(&pkt, 2, 384_000, 8_000, &mut out);
            assert!(out.iter().all(|s| s.is_finite()));
            total_frames += out.len() / 2;
        }
        r.flush(&mut out);
        assert!(out.iter().all(|s| s.is_finite()));
        total_frames += out.len() / 2;
        assert_eq!(total_frames, 256);
    }

    #[test]
    fn surround_51_downmix_preserves_center_and_surrounds() {
        let mut out = Vec::new();
        convert_channels(&[0.0, 0.0, 1.0, 0.0, 0.0, 0.0], 6, 2, &mut out);
        assert_eq!(out.len(), 2);
        assert!(out[0] > 0.25 && (out[0] - out[1]).abs() < 1e-6, "{out:?}");

        convert_channels(&[0.0, 0.0, 0.0, 0.0, 1.0, 0.0], 6, 2, &mut out);
        assert!(out[0] > 0.25 && out[1].abs() < 1e-6, "{out:?}");

        convert_channels(&[0.0, 0.0, 0.0, 0.0, 0.0, 1.0], 6, 2, &mut out);
        assert!(out[1] > 0.25 && out[0].abs() < 1e-6, "{out:?}");
    }
}
