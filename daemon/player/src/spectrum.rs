//! Opt-in lock-free audio spectrum and waveform tap for visualizers and EQ meters.
//!
//! While nobody holds a [`SpectrumWatchGuard`], the real-time audio callback
//! skips capture with a single relaxed atomic check — zero CPU or memory
//! overhead during normal and bit-perfect playback.

use std::f32::consts::PI;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

const RING_LEN: usize = 8192;
const RING_MASK: usize = RING_LEN - 1;
const FFT_SIZE: usize = 1024;
const WAVEFORM_POINTS: usize = 64;
const DB_FLOOR: f32 = -58.0;

/// Computed spectrum and waveform frame ready for visualizers and meters.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpectrumFrame {
    pub bands: Vec<f32>,
    pub waveform: Vec<f32>,
    pub level: f32,
    pub bass: f32,
    pub peak: f32,
    pub active: bool,
}

/// Shared lock-free PCM ring between the real-time audio callback and spectrum readers.
pub struct AudioSpectrum {
    watchers: AtomicUsize,
    write_pos: AtomicU64,
    sample_rate: AtomicU32,
    /// True per-channel peak magnitude accumulated since the last reader poll,
    /// so single-channel or inter-tick clips are never hidden by mono averaging.
    peak_bits: AtomicU32,
    ring: Box<[AtomicU32; RING_LEN]>,
}

impl AudioSpectrum {
    pub fn new() -> Arc<Self> {
        let ring: Vec<AtomicU32> = (0..RING_LEN).map(|_| AtomicU32::new(0)).collect();
        let ring: Box<[AtomicU32; RING_LEN]> = ring
            .into_boxed_slice()
            .try_into()
            .expect("exact ring length");
        Arc::new(Self {
            watchers: AtomicUsize::new(0),
            write_pos: AtomicU64::new(0),
            sample_rate: AtomicU32::new(48_000),
            peak_bits: AtomicU32::new(0),
            ring,
        })
    }

    /// Activate PCM capture until the returned guard is dropped.
    pub fn watch(self: &Arc<Self>) -> SpectrumWatchGuard {
        self.watchers.fetch_add(1, Ordering::AcqRel);
        SpectrumWatchGuard {
            spectrum: Arc::clone(self),
        }
    }

    pub fn is_watched(&self) -> bool {
        self.watchers.load(Ordering::Relaxed) > 0
    }

    pub(crate) fn push_interleaved(&self, samples: &[f32], channels: usize, sample_rate: u32) {
        if !self.is_watched() || samples.is_empty() {
            return;
        }
        let channels = channels.max(1);
        self.sample_rate
            .store(sample_rate.max(8_000), Ordering::Relaxed);
        let mut pos = self.write_pos.load(Ordering::Relaxed);
        let inv_ch = 1.0 / channels as f32;
        let mut block_peak = 0.0_f32;
        for frame in samples.chunks_exact(channels) {
            let mut sum = 0.0_f32;
            for &s in frame {
                sum += s;
                let a = s.abs();
                if a > block_peak {
                    block_peak = a;
                }
            }
            let mono = sum * inv_ch;
            self.ring[(pos as usize) & RING_MASK].store(mono.to_bits(), Ordering::Relaxed);
            pos = pos.wrapping_add(1);
        }
        let _ = self
            .peak_bits
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |cur| {
                let prev = f32::from_bits(cur);
                if block_peak > prev {
                    Some(block_peak.to_bits())
                } else {
                    None
                }
            });
        self.write_pos.store(pos, Ordering::Release);
    }

    fn take_peak(&self) -> f32 {
        f32::from_bits(self.peak_bits.swap(0, Ordering::AcqRel))
    }

    fn read_latest(&self, out: &mut [f32; FFT_SIZE]) -> (u64, u32) {
        for _ in 0..2 {
            let pos_before = self.write_pos.load(Ordering::Acquire);
            let sr = self.sample_rate.load(Ordering::Relaxed).max(8_000);
            let start = pos_before.wrapping_sub(FFT_SIZE as u64);
            for (i, slot) in out.iter_mut().enumerate() {
                let idx = (start.wrapping_add(i as u64) as usize) & RING_MASK;
                *slot = f32::from_bits(self.ring[idx].load(Ordering::Relaxed));
            }
            let pos_after = self.write_pos.load(Ordering::Acquire);
            if pos_after.wrapping_sub(pos_before) < (RING_LEN - FFT_SIZE) as u64 {
                return (pos_before, sr);
            }
        }
        let pos = self.write_pos.load(Ordering::Acquire);
        let sr = self.sample_rate.load(Ordering::Relaxed).max(8_000);
        (pos, sr)
    }
}

/// Keeps spectrum PCM capture active while held; decrements watcher count on drop.
pub struct SpectrumWatchGuard {
    spectrum: Arc<AudioSpectrum>,
}

impl Drop for SpectrumWatchGuard {
    fn drop(&mut self) {
        self.spectrum.watchers.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Per-subscriber FFT analyzer with smooth temporal attack/release.
pub struct SpectrumAnalyzer {
    band_count: usize,
    last_write_pos: u64,
    smoothed_bands: Vec<f32>,
    smoothed_level: f32,
    smoothed_bass: f32,
    smoothed_peak: f32,
    hann: [f32; FFT_SIZE],
    raw: [f32; FFT_SIZE],
    re: [f32; FFT_SIZE],
    im: [f32; FFT_SIZE],
}

impl SpectrumAnalyzer {
    pub fn new(bands: u32) -> Self {
        let band_count = bands.clamp(8, 64) as usize;
        let hann = std::array::from_fn(|i| {
            0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_SIZE - 1) as f32).cos())
        });
        Self {
            band_count,
            last_write_pos: 0,
            smoothed_bands: vec![0.0; band_count],
            smoothed_level: 0.0,
            smoothed_bass: 0.0,
            smoothed_peak: 0.0,
            hann,
            raw: [0.0; FFT_SIZE],
            re: [0.0; FFT_SIZE],
            im: [0.0; FFT_SIZE],
        }
    }

    pub fn sample(&mut self, spectrum: &AudioSpectrum) -> SpectrumFrame {
        let (pos, sr) = spectrum.read_latest(&mut self.raw);
        if pos == self.last_write_pos {
            // Audio paused or stopped: decay smoothly to zero.
            let mut max_val = 0.0_f32;
            for band in &mut self.smoothed_bands {
                *band *= 0.80;
                if *band < 0.002 {
                    *band = 0.0;
                }
                max_val = max_val.max(*band);
            }
            self.smoothed_level *= 0.80;
            self.smoothed_bass *= 0.80;
            self.smoothed_peak *= 0.80;
            let active = max_val > 0.004 || self.smoothed_level > 0.004;
            return SpectrumFrame {
                bands: self.smoothed_bands.clone(),
                waveform: vec![0.0; WAVEFORM_POINTS],
                level: if active { self.smoothed_level } else { 0.0 },
                bass: if active { self.smoothed_bass } else { 0.0 },
                peak: if active { self.smoothed_peak } else { 0.0 },
                active,
            };
        }
        self.last_write_pos = pos;

        let mut sum_sq = 0.0_f32;
        let mut peak = spectrum.take_peak();
        for (i, &s) in self.raw.iter().enumerate() {
            let a = s.abs();
            if a > peak {
                peak = a;
            }
            sum_sq += s * s;
            self.re[i] = s * self.hann[i];
            self.im[i] = 0.0;
        }
        let rms = (sum_sq / FFT_SIZE as f32).sqrt().min(1.0);

        let mut waveform = Vec::with_capacity(WAVEFORM_POINTS);
        let step = FFT_SIZE / WAVEFORM_POINTS;
        for chunk in self.raw.chunks_exact(step).take(WAVEFORM_POINTS) {
            let avg = chunk.iter().sum::<f32>() / step as f32;
            waveform.push(avg.clamp(-1.0, 1.0));
        }

        fft_in_place(&mut self.re, &mut self.im);

        let half = FFT_SIZE / 2;
        let bin_hz = sr as f32 / FFT_SIZE as f32;
        let min_hz = 20.0_f32;
        let max_hz = (sr as f32 * 0.45).min(20_000.0).max(min_hz * 2.0);
        let norm_scale = 2.0 / (FFT_SIZE as f32 * 0.5); // compensate for Hann window gain

        let mut bass_acc = 0.0_f32;
        let mut bass_count = 0u32;
        for (b, slot) in self.smoothed_bands.iter_mut().enumerate() {
            let f0 = min_hz * (max_hz / min_hz).powf(b as f32 / self.band_count as f32);
            let f1 = min_hz * (max_hz / min_hz).powf((b + 1) as f32 / self.band_count as f32);
            let k0 = ((f0 / bin_hz).floor() as usize).clamp(1, half - 1);
            let k1 = ((f1 / bin_hz).ceil() as usize).clamp(k0 + 1, half);

            let mut mag_peak = 0.0_f32;
            for k in k0..k1 {
                let mag = (self.re[k] * self.re[k] + self.im[k] * self.im[k]).sqrt() * norm_scale;
                if mag > mag_peak {
                    mag_peak = mag;
                }
            }
            let db = 20.0 * mag_peak.max(1e-6).log10();
            let norm = ((db - DB_FLOOR) / (-DB_FLOOR)).clamp(0.0, 1.0);
            if norm > *slot {
                *slot = *slot * 0.35 + norm * 0.65;
            } else {
                *slot = *slot * 0.78 + norm * 0.22;
            }
            if f0 < 180.0 {
                bass_acc += *slot;
                bass_count += 1;
            }
        }

        let bass = if bass_count > 0 {
            (bass_acc / bass_count as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.smoothed_level = smooth(self.smoothed_level, rms);
        self.smoothed_bass = smooth(self.smoothed_bass, bass);
        // Report instantaneous unsmoothed per-channel peak so transient clips are never masked.
        self.smoothed_peak = peak.clamp(0.0, 1.5);
        let active = self.smoothed_level > 0.002
            || self.smoothed_peak > 0.004
            || self.smoothed_bands.iter().any(|&v| v > 0.004);

        SpectrumFrame {
            bands: self.smoothed_bands.clone(),
            waveform,
            level: self.smoothed_level,
            bass: self.smoothed_bass,
            peak: self.smoothed_peak,
            active,
        }
    }
}

fn smooth(prev: f32, next: f32) -> f32 {
    if next > prev {
        prev * 0.3 + next * 0.7
    } else {
        prev * 0.78 + next * 0.22
    }
}

/// Iterative in-place radix-2 Cooley-Tukey FFT (`N` must be a power of 2).
fn fft_in_place(re: &mut [f32; FFT_SIZE], im: &mut [f32; FFT_SIZE]) {
    let n = FFT_SIZE;
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        let angle = -2.0 * PI / len as f32;
        let wlen_re = angle.cos();
        let wlen_im = angle.sin();
        let mut start = 0usize;
        while start < n {
            let mut w_re = 1.0_f32;
            let mut w_im = 0.0_f32;
            for k in 0..half {
                let u_re = re[start + k];
                let u_im = im[start + k];
                let v_re = re[start + k + half] * w_re - im[start + k + half] * w_im;
                let v_im = re[start + k + half] * w_im + im[start + k + half] * w_re;
                re[start + k] = u_re + v_re;
                im[start + k] = u_im + v_im;
                re[start + k + half] = u_re - v_re;
                im[start + k + half] = u_im - v_im;
                let next_re = w_re * wlen_re - w_im * wlen_im;
                let next_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
                w_im = next_im;
            }
            start += len;
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stereo_sine(hz: f32, sr: u32, frames: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                let s = 0.8 * (2.0 * PI * hz * i as f32 / sr as f32).sin();
                [s, s]
            })
            .collect()
    }

    #[test]
    fn no_samples_captured_when_unwatched() {
        let spectrum = AudioSpectrum::new();
        spectrum.push_interleaved(&stereo_sine(440.0, 48_000, 1024), 2, 48_000);
        assert_eq!(spectrum.write_pos.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn bass_and_treble_tones_light_up_their_frequency_bands() {
        let spectrum = AudioSpectrum::new();
        let _guard = spectrum.watch();
        let mut analyzer = SpectrumAnalyzer::new(32);

        spectrum.push_interleaved(&stereo_sine(80.0, 48_000, 1024), 2, 48_000);
        let low = analyzer.sample(&spectrum);
        assert!(low.active);
        assert!(low.bass > 0.35, "expected strong bass, got {}", low.bass);
        assert!(low.peak > 0.5);
        assert!(low.bands[..8].iter().copied().fold(0.0_f32, f32::max) > low.bands[28]);

        let mut analyzer_hi = SpectrumAnalyzer::new(32);
        spectrum.push_interleaved(&stereo_sine(10_000.0, 48_000, 1024), 2, 48_000);
        let hi = analyzer_hi.sample(&spectrum);
        assert!(hi.active);
        assert!(
            hi.bands[24..].iter().copied().fold(0.0_f32, f32::max) > hi.bands[2],
            "expected high bands lit: {:?}",
            hi.bands
        );
    }
}
