//! Lock-free mono PCM tap and off-thread FFT spectrum analyzer for visualizers.
//!
//! While nobody watches the spectrum (`listeners == 0`), the audio callback
//! executes a single relaxed atomic load and returns immediately. When at least
//! one watcher holds a [`SpectrumGuard`], interleaved frames are downmixed to
//! mono into a fixed atomic ring buffer; each watcher runs its own Hann-windowed
//! radix-2 FFT and temporal smoothing off the audio thread.

use std::f32::consts::PI;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering, fence};

/// Samples analyzed per FFT window (power of two).
pub const FFT_SIZE: usize = 1024;

/// Ring capacity (power of two). The slack beyond `FFT_SIZE` must exceed one
/// callback, which overwrites the oldest samples before it publishes `write_pos`.
const RING_SIZE: usize = 16_384;
const RING_MASK: usize = RING_SIZE - 1;

/// Minimum and maximum band counts accepted from callers.
pub const MIN_BANDS: usize = 8;
pub const MAX_BANDS: usize = 64;
pub const DEFAULT_BANDS: usize = 32;

/// Number of points emitted in the time-domain oscilloscope waveform.
pub const WAVEFORM_POINTS: usize = 32;

/// Large callbacks arrive further apart than frames are drawn, so hold the
/// bars this many ticks before treating the gap as a pause.
const HOLD_TICKS: u32 = 6;

/// Analyzed frame ready to stream to a visualizer client.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpectrumSnapshot {
    pub bands: Vec<f32>,
    pub waveform: Vec<f32>,
    pub active: bool,
}

/// Shared lock-free PCM ring between the real-time audio callback and watchers.
#[derive(Debug)]
pub struct AudioSpectrum {
    listeners: AtomicUsize,
    /// Non-blocking single-writer guard so overlapping callbacks across sink rebuilds
    /// never interleave writes into the same ring slots.
    writing: AtomicBool,
    /// End index reserved BEFORE writing into `ring`; `snapshot()` checks this after
    /// copying so a preempted reader detects overwritten slots and retries cleanly.
    write_head: AtomicU64,
    write_pos: AtomicU64,
    sample_rate: AtomicU32,
    ring: Box<[AtomicU32; RING_SIZE]>,
}

impl Default for AudioSpectrum {
    fn default() -> Self {
        let ring = std::iter::repeat_with(|| AtomicU32::new(0))
            .take(RING_SIZE)
            .collect::<Vec<_>>()
            .into_boxed_slice()
            .try_into()
            .expect("ring length matches RING_SIZE");
        Self {
            listeners: AtomicUsize::new(0),
            writing: AtomicBool::new(false),
            write_head: AtomicU64::new(0),
            write_pos: AtomicU64::new(0),
            sample_rate: AtomicU32::new(48_000),
            ring,
        }
    }
}

impl AudioSpectrum {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Start capturing PCM until the returned guard is dropped.
    pub fn watch(self: &Arc<Self>) -> SpectrumGuard {
        self.listeners.fetch_add(1, Ordering::Relaxed);
        SpectrumGuard {
            spectrum: Arc::clone(self),
        }
    }

    pub fn wanted(&self) -> bool {
        self.listeners.load(Ordering::Relaxed) > 0
    }

    pub fn write_pos(&self) -> u64 {
        self.write_pos.load(Ordering::Acquire)
    }

    /// Copy the latest `FFT_SIZE` mono samples written after `since` into `out`,
    /// padding the front with silence, and return `(write_pos, sample_rate)`.
    pub fn snapshot(&self, out: &mut [f32; FFT_SIZE], since: u64) -> (u64, u32) {
        const MAX_ATTEMPTS: usize = 4;
        let mut pos = 0;
        let mut rate = 48_000;
        for _ in 0..MAX_ATTEMPTS {
            pos = self.write_pos.load(Ordering::Acquire);
            rate = self.sample_rate.load(Ordering::Relaxed);
            let available = pos.saturating_sub(since).min(FFT_SIZE as u64) as usize;
            if available == 0 {
                out.fill(0.0);
                return (pos, rate);
            }
            let pad = FFT_SIZE - available;
            out[..pad].fill(0.0);
            let first = pos.wrapping_sub(available as u64);
            for (i, slot) in out[pad..].iter_mut().enumerate() {
                let idx = (first.wrapping_add(i as u64) as usize) & RING_MASK;
                *slot = f32::from_bits(self.ring[idx].load(Ordering::Relaxed));
            }
            fence(Ordering::Acquire);
            let head = self.write_head.load(Ordering::Acquire);
            if head.wrapping_sub(first) <= RING_SIZE as u64
                && self.sample_rate.load(Ordering::Relaxed) == rate
            {
                return (pos, rate);
            }
        }
        out.fill(0.0);
        (pos, rate)
    }
}

/// RAII subscription that keeps PCM capture enabled while held.
pub struct SpectrumGuard {
    spectrum: Arc<AudioSpectrum>,
}

impl SpectrumGuard {
    pub fn spectrum(&self) -> &AudioSpectrum {
        &self.spectrum
    }
}

impl Drop for SpectrumGuard {
    fn drop(&mut self) {
        self.spectrum.listeners.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Audio-thread writer half: pushes mono samples only when a watcher exists.
pub(crate) struct SpectrumTap {
    spectrum: Arc<AudioSpectrum>,
    channels: usize,
    sample_rate: u32,
}

impl SpectrumTap {
    pub(crate) fn new(spectrum: Arc<AudioSpectrum>, channels: usize, sample_rate: u32) -> Self {
        let sample_rate = sample_rate.max(8_000);
        spectrum.sample_rate.store(sample_rate, Ordering::Relaxed);
        Self {
            spectrum,
            channels: channels.max(1),
            sample_rate,
        }
    }

    pub(crate) fn push(&mut self, samples: &[f32]) {
        if !self.spectrum.wanted() || samples.is_empty() {
            return;
        }
        let channels = self.channels;
        let frame_count = (samples.len() / channels) as u64;
        if frame_count == 0 {
            return;
        }
        if self
            .spectrum
            .writing
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            return;
        }
        struct WriteRelease<'a>(&'a AtomicBool);
        impl Drop for WriteRelease<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let _guard = WriteRelease(&self.spectrum.writing);

        let start = self.spectrum.write_pos.load(Ordering::Relaxed);
        let end = start.wrapping_add(frame_count);
        self.spectrum.write_head.store(end, Ordering::Relaxed);
        fence(Ordering::Release);

        if self.spectrum.sample_rate.load(Ordering::Relaxed) != self.sample_rate {
            self.spectrum
                .sample_rate
                .store(self.sample_rate, Ordering::Relaxed);
        }
        let inv_channels = 1.0 / channels as f32;
        let mut pos = start;
        for frame in samples.chunks_exact(channels) {
            let mono = frame.iter().sum::<f32>() * inv_channels;
            // One NaN would stay in the smoothed bands for good.
            let mono = if mono.is_finite() { mono } else { 0.0 };
            let idx = (pos as usize) & RING_MASK;
            self.spectrum.ring[idx].store(mono.to_bits(), Ordering::Relaxed);
            pos = pos.wrapping_add(1);
        }
        self.spectrum.write_pos.store(end, Ordering::Release);
    }
}

/// Stateful off-thread FFT + smoothing analyzer for one watcher stream.
pub struct SpectrumAnalyzer {
    band_count: usize,
    window: [f32; FFT_SIZE],
    pcm: [f32; FFT_SIZE],
    re: [f32; FFT_SIZE],
    im: [f32; FFT_SIZE],
    smoothed: Vec<f32>,
    waveform: Vec<f32>,
    level: f32,
    /// Where this watcher joined; earlier samples belong to audio it never saw.
    since: u64,
    last_pos: u64,
    stale_ticks: u32,
}

impl SpectrumAnalyzer {
    pub fn new(band_count: usize, spectrum: &AudioSpectrum) -> Self {
        let since = spectrum.write_pos();
        let band_count = band_count.clamp(MIN_BANDS, MAX_BANDS);
        let mut window = [0.0_f32; FFT_SIZE];
        for (i, w) in window.iter_mut().enumerate() {
            *w = 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_SIZE - 1) as f32).cos());
        }
        Self {
            band_count,
            window,
            pcm: [0.0; FFT_SIZE],
            re: [0.0; FFT_SIZE],
            im: [0.0; FFT_SIZE],
            smoothed: vec![0.0; band_count],
            waveform: vec![0.0; WAVEFORM_POINTS],
            level: 0.0,
            since,
            last_pos: since,
            stale_ticks: 0,
        }
    }

    /// Analyze the latest audio ring snapshot, or smoothly decay toward silence if paused.
    pub fn step(&mut self, spectrum: &AudioSpectrum) -> SpectrumSnapshot {
        let (pos, sample_rate) = spectrum.snapshot(&mut self.pcm, self.since);
        if pos == self.last_pos {
            self.stale_ticks = self.stale_ticks.saturating_add(1);
            if self.stale_ticks > HOLD_TICKS {
                self.decay();
            }
            return self.frame();
        }
        self.last_pos = pos;
        self.stale_ticks = 0;

        let mut sq = 0.0_f32;
        for &s in &self.pcm {
            sq += s * s;
        }
        let raw_level = (sq / FFT_SIZE as f32).sqrt().min(1.0);
        self.level = smooth(self.level, raw_level, 0.55, 0.22);
        if self.level < 0.002 {
            self.level = 0.0;
        }

        let wave_start = FFT_SIZE / 2;
        let stride = (FFT_SIZE - wave_start) / WAVEFORM_POINTS;
        for (i, dst) in self.waveform.iter_mut().enumerate() {
            let chunk = &self.pcm[wave_start + i * stride..wave_start + (i + 1) * stride];
            // Pick the strongest signed excursion in each slice so transients stay visible.
            let mut peak = 0.0_f32;
            for &s in chunk {
                if s.abs() > peak.abs() {
                    peak = s;
                }
            }
            let target = peak.clamp(-1.0, 1.0);
            *dst += (target - *dst) * 0.65;
            if dst.abs() < 0.003 {
                *dst = 0.0;
            }
        }

        for i in 0..FFT_SIZE {
            self.re[i] = self.pcm[i] * self.window[i];
            self.im[i] = 0.0;
        }
        fft_in_place(&mut self.re, &mut self.im);

        // Bin magnitudes logarithmically across human hearing range (35 Hz .. ~16 kHz).
        let nyquist = (sample_rate as f32 * 0.5).max(4_000.0);
        let f_min = 35.0_f32;
        let f_max = (nyquist * 0.92).min(16_500.0).max(f_min * 4.0);
        let bin_hz = sample_rate as f32 / FFT_SIZE as f32;
        let max_bin = FFT_SIZE / 2 - 1;
        // Hann window coherent gain is 0.5; divide by FFT_SIZE * 0.25 for 0..1 sine amplitude.
        let norm = 4.0 / FFT_SIZE as f32;

        let ratio = (f_max / f_min).powf(1.0 / self.band_count as f32);
        let mut prev_bin = 1usize;

        for band in 0..self.band_count {
            let lo_hz = f_min * ratio.powi(band as i32);
            let hi_hz = lo_hz * ratio;
            let mut lo_bin = ((lo_hz / bin_hz).floor() as usize).clamp(1, max_bin);
            let mut hi_bin = ((hi_hz / bin_hz).ceil() as usize).clamp(lo_bin, max_bin);
            if lo_bin < prev_bin {
                lo_bin = prev_bin;
                hi_bin = hi_bin.max(lo_bin);
            }
            prev_bin = (hi_bin + 1).min(max_bin);

            let mut peak_mag = 0.0_f32;
            let mut energy = 0.0_f32;
            let count = (hi_bin - lo_bin + 1) as f32;
            for k in lo_bin..=hi_bin {
                let mag = (self.re[k] * self.re[k] + self.im[k] * self.im[k]).sqrt() * norm;
                if mag > peak_mag {
                    peak_mag = mag;
                }
                energy += mag * mag;
            }
            let rms_mag = (energy / count).sqrt();
            // Blend peak and RMS so narrow tones and broadband music both read cleanly.
            let mag = peak_mag * 0.65 + rms_mag * 0.35;

            // 2.4 dB/oct around 200 Hz, flat below 50 Hz, so highs match perceived loudness.
            // Taken from the bins in use: the lowest bands are pushed up to a free one.
            let center_hz = bin_hz * ((lo_bin * hi_bin) as f32).sqrt();
            let tilt_db = ((center_hz / 200.0).max(0.25).log2()) * 2.4;
            let db = 20.0 * (mag + 1e-6).log10() + tilt_db;
            // Map [-56 dB .. -4 dB] -> [0 .. 1] with slight punch curve.
            let mapped = ((db + 56.0) / 52.0).clamp(0.0, 1.0).powf(1.15);

            self.smoothed[band] = smooth(self.smoothed[band], mapped, 0.72, 0.24);
            if self.smoothed[band] < 0.003 {
                self.smoothed[band] = 0.0;
            }
        }

        self.frame()
    }

    fn frame(&self) -> SpectrumSnapshot {
        SpectrumSnapshot {
            bands: self.smoothed.clone(),
            waveform: self.waveform.clone(),
            active: self.level > 0.002
                || self.smoothed.iter().any(|&v| v > 0.004)
                || self.waveform.iter().any(|&v| v != 0.0),
        }
    }

    fn decay(&mut self) {
        for v in &mut self.smoothed {
            *v *= 0.76;
            if *v < 0.003 {
                *v = 0.0;
            }
        }
        for v in &mut self.waveform {
            *v *= 0.72;
            if v.abs() < 0.003 {
                *v = 0.0;
            }
        }
        self.level *= 0.76;
        if self.level < 0.002 {
            self.level = 0.0;
        }
    }
}

fn smooth(current: f32, target: f32, attack: f32, release: f32) -> f32 {
    let alpha = if target >= current { attack } else { release };
    current + (target - current) * alpha
}

/// Iterative in-place Cooley-Tukey radix-2 FFT. `re.len() == im.len() == FFT_SIZE`.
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
        for start in (0..n).step_by(len) {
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
                w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
            }
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn sine(hz: f32, amplitude: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                let sample = amplitude * (2.0 * PI * hz * i as f32 / RATE as f32).sin();
                [sample, sample]
            })
            .collect()
    }

    #[test]
    fn nothing_is_captured_without_listeners() {
        let spectrum = AudioSpectrum::new();
        let mut tap = SpectrumTap::new(Arc::clone(&spectrum), 2, RATE);
        tap.push(&sine(440.0, 0.8, 2048));
        assert!(!spectrum.wanted());
        assert_eq!(spectrum.write_pos(), 0);
    }

    #[test]
    fn guard_drop_disables_capture() {
        let spectrum = AudioSpectrum::new();
        let guard = spectrum.watch();
        assert!(spectrum.wanted());
        drop(guard);
        assert!(!spectrum.wanted());
    }

    #[test]
    fn low_and_high_tones_peak_in_expected_bands() {
        let spectrum = AudioSpectrum::new();
        let _guard = spectrum.watch();
        let mut tap = SpectrumTap::new(Arc::clone(&spectrum), 2, RATE);
        let mut analyzer = SpectrumAnalyzer::new(32, &spectrum);

        tap.push(&sine(100.0, 0.7, 2048));
        let low_snap = analyzer.step(&spectrum);
        assert!(low_snap.active);
        let low_peak = low_snap
            .bands
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(idx, _)| idx)
            .unwrap();
        assert!(low_peak < 8, "expected low band peak, got {low_peak}");

        let mut high_analyzer = SpectrumAnalyzer::new(32, &spectrum);
        tap.push(&sine(6_000.0, 0.7, 2048));
        let high_snap = high_analyzer.step(&spectrum);
        let high_peak = high_snap
            .bands
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(idx, _)| idx)
            .unwrap();
        assert!(high_peak > 20, "expected high band peak, got {high_peak}");
    }

    #[test]
    fn pauses_decay_smoothly_to_silence() {
        let spectrum = AudioSpectrum::new();
        let _guard = spectrum.watch();
        let mut tap = SpectrumTap::new(Arc::clone(&spectrum), 2, RATE);
        let mut analyzer = SpectrumAnalyzer::new(16, &spectrum);

        tap.push(&sine(440.0, 0.8, 2048));
        let playing = analyzer.step(&spectrum);
        assert!(playing.active);
        for _ in 0..HOLD_TICKS {
            assert_eq!(analyzer.step(&spectrum), playing);
        }

        let mut last = playing;
        for _ in 0..40 {
            last = analyzer.step(&spectrum);
        }
        assert!(!last.active);
        assert!(last.bands.iter().all(|&v| v == 0.0));
        assert!(last.waveform.iter().all(|&v| v == 0.0));
    }

    #[test]
    fn a_new_watcher_does_not_see_audio_from_before_it_joined() {
        let spectrum = AudioSpectrum::new();
        let _guard = spectrum.watch();
        let mut tap = SpectrumTap::new(Arc::clone(&spectrum), 2, RATE);
        tap.push(&sine(440.0, 0.8, 2048));
        let mut late = SpectrumAnalyzer::new(16, &spectrum);
        assert!(!late.step(&spectrum).active);
        tap.push(&sine(440.0, 0.8, 2048));
        assert!(late.step(&spectrum).active);
    }

    #[test]
    fn a_nan_sample_does_not_poison_the_bands() {
        let spectrum = AudioSpectrum::new();
        let _guard = spectrum.watch();
        let mut tap = SpectrumTap::new(Arc::clone(&spectrum), 1, RATE);
        let mut analyzer = SpectrumAnalyzer::new(16, &spectrum);
        tap.push(&[f32::NAN; 64]);
        let snap = analyzer.step(&spectrum);
        assert!(snap.bands.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn streaming_digital_silence_settles_active_without_subnormals() {
        let spectrum = AudioSpectrum::new();
        let _guard = spectrum.watch();
        let mut tap = SpectrumTap::new(Arc::clone(&spectrum), 2, RATE);
        let mut analyzer = SpectrumAnalyzer::new(16, &spectrum);

        tap.push(&sine(440.0, 0.8, 2048));
        assert!(analyzer.step(&spectrum).active);

        let silence = vec![0.0_f32; 2048 * 2];
        let mut last = SpectrumSnapshot::default();
        for _ in 0..32 {
            tap.push(&silence);
            last = analyzer.step(&spectrum);
        }
        assert!(
            !last.active,
            "streaming silence should settle active to false"
        );
        assert!(last.bands.iter().all(|&v| v == 0.0));
        assert!(last.waveform.iter().all(|&v| v == 0.0));
    }

    #[test]
    fn snapshot_detects_writer_overrun_and_returns_silence() {
        let spectrum = AudioSpectrum::new();
        let _guard = spectrum.watch();
        let mut tap = SpectrumTap::new(Arc::clone(&spectrum), 1, 384_000);
        tap.push(&[0.5_f32; FFT_SIZE]);

        spectrum.write_head.store(
            spectrum.write_pos() + RING_SIZE as u64 + 64,
            Ordering::Release,
        );
        let mut out = [1.0_f32; FFT_SIZE];
        let (_, rate) = spectrum.snapshot(&mut out, 0);
        assert_eq!(rate, 384_000);
        assert!(
            out.iter().all(|&s| s == 0.0),
            "overrun must not return a torn frame"
        );
    }

    #[test]
    fn concurrent_writers_do_not_corrupt_write_pos() {
        let spectrum = AudioSpectrum::new();
        let _guard = spectrum.watch();
        let mut tap_a = SpectrumTap::new(Arc::clone(&spectrum), 2, RATE);
        let mut tap_b = SpectrumTap::new(Arc::clone(&spectrum), 2, RATE);
        let samples = sine(440.0, 0.5, 512);

        std::thread::scope(|scope| {
            let s1 = &samples;
            let s2 = &samples;
            scope.spawn(move || {
                for _ in 0..200 {
                    tap_a.push(s1);
                }
            });
            scope.spawn(move || {
                for _ in 0..200 {
                    tap_b.push(s2);
                }
            });
        });

        let pos = spectrum.write_pos();
        assert!(
            pos >= 512 && pos.is_multiple_of(512),
            "unexpected write_pos {pos}"
        );
        assert_eq!(spectrum.write_head.load(Ordering::Acquire), pos);
    }
}
