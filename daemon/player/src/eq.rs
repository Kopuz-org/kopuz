//! Real-time double-precision biquad equalizer (10-band graphic or up to 20-band
//! parametric with 8 filter shapes, Bass/Treble shelves, auto-preamp, and a
//! transparent soft-knee output limiter).

use config::apo::{BiquadCoeffs, active_biquads, peak_boost_db_with_centers};
use config::{EQ_MAX_PARAMETRIC_BANDS, EqualizerSettings};

/// Soft-knee limiter threshold (-0.5 dBFS). Signals below this pass untouched.
const LIMITER_KNEE: f64 = 0.944_060_88;
const LIMITER_CEIL: f64 = 0.999;
/// Up to 20 parametric bands + 2 Bass/Treble shelves.
pub const MAX_EQ_STAGES: usize = EQ_MAX_PARAMETRIC_BANDS + 2;

/// Precomputed POD equalizer state passed from the actor thread to the real-time
/// audio callback so the audio thread never allocates, frees, or scans frequencies.
#[derive(Clone, Copy)]
pub struct PreparedEq {
    pub enabled: bool,
    pub limiter: bool,
    pub output_gain: f64,
    pub stage_count: usize,
    pub stages: [BiquadCoeffs; MAX_EQ_STAGES],
}

impl PreparedEq {
    pub fn from_settings(settings: &EqualizerSettings, sample_rate: u32) -> Self {
        let rate = sample_rate.max(1);
        let coeffs = active_biquads(settings, rate);
        let centers: Vec<f32> = if settings.parametric_mode {
            settings
                .parametric_bands
                .iter()
                .filter(|b| b.enabled)
                .map(|b| b.frequency)
                .collect()
        } else {
            config::EQ_GRAPHIC_FREQUENCIES.to_vec()
        };
        let headroom = if settings.auto_preamp {
            f64::from(peak_boost_db_with_centers(&coeffs, rate, &centers))
        } else {
            0.0
        };
        let preamp = if settings.preamp_db.is_finite() {
            f64::from(settings.preamp_db.clamp(-24.0, 24.0))
        } else {
            0.0
        };
        let output_gain = db_to_linear(preamp - headroom);
        let mut stages = [BiquadCoeffs::identity(); MAX_EQ_STAGES];
        let stage_count = coeffs.len().min(MAX_EQ_STAGES);
        stages[..stage_count].copy_from_slice(&coeffs[..stage_count]);
        Self {
            enabled: settings.enabled,
            limiter: settings.limiter,
            output_gain,
            stage_count,
            stages,
        }
    }

    /// True when the EQ actually alters audio samples (enabled and non-flat).
    pub fn modifies_audio(&self) -> bool {
        self.enabled && (self.stage_count > 0 || (self.output_gain - 1.0).abs() >= 1e-9)
    }
}

#[derive(Clone)]
struct Biquad {
    coeffs: BiquadCoeffs,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn new(coeffs: BiquadCoeffs) -> Self {
        Self {
            coeffs,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn set_coefficients(&mut self, coeffs: BiquadCoeffs) {
        self.coeffs = coeffs;
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    #[inline]
    fn process(&mut self, sample: f64) -> f64 {
        let output = self.coeffs.b0 * sample + self.z1;
        let mut z1 = self.coeffs.b1 * sample - self.coeffs.a1 * output + self.z2;
        let mut z2 = self.coeffs.b2 * sample - self.coeffs.a2 * output;
        if !output.is_finite() || !z1.is_finite() || !z2.is_finite() {
            self.reset();
            return 0.0;
        }
        // Flush denormals to zero during silent tails.
        if z1.abs() < 1e-24 {
            z1 = 0.0;
        }
        if z2.abs() < 1e-24 {
            z2 = 0.0;
        }
        self.z1 = z1;
        self.z2 = z2;
        output
    }
}

#[derive(Clone)]
struct Stage {
    filters: Vec<Biquad>,
}

impl Stage {
    fn new(channels: usize, coeffs: BiquadCoeffs) -> Self {
        Self {
            filters: vec![Biquad::new(coeffs); channels.max(1)],
        }
    }

    fn set_coefficients(&mut self, coeffs: BiquadCoeffs) {
        for filter in &mut self.filters {
            filter.set_coefficients(coeffs);
        }
    }

    fn reset(&mut self) {
        for filter in &mut self.filters {
            filter.reset();
        }
    }

    #[inline]
    fn process(&mut self, channel: usize, sample: f64) -> f64 {
        let index = channel.min(self.filters.len().saturating_sub(1));
        self.filters[index].process(sample)
    }
}

pub struct Equalizer {
    sample_rate: u32,
    channels: usize,
    enabled: bool,
    limiter: bool,
    stage_count: usize,
    stages: Vec<Stage>,
    output_gain: f64,
}

impl Equalizer {
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        let ch = channels.max(1);
        // Pre-allocate all MAX_EQ_STAGES up front so apply_prepared never allocates on the audio thread.
        let stages = (0..MAX_EQ_STAGES)
            .map(|_| Stage::new(ch, BiquadCoeffs::identity()))
            .collect();
        Self {
            sample_rate: sample_rate.max(1),
            channels: ch,
            enabled: false,
            limiter: true,
            stage_count: 0,
            stages,
            output_gain: 1.0,
        }
    }

    pub fn set_settings(&mut self, settings: EqualizerSettings) {
        let prepared = PreparedEq::from_settings(&settings, self.sample_rate);
        self.apply_prepared(prepared);
    }

    /// Real-time safe update: zero heap allocations, frees, or frequency scans.
    pub fn apply_prepared(&mut self, prepared: PreparedEq) {
        let prev_count = self.stage_count;
        self.enabled = prepared.enabled;
        self.limiter = prepared.limiter;
        self.output_gain = prepared.output_gain;
        self.stage_count = prepared.stage_count.min(self.stages.len());
        for (idx, stage) in self.stages.iter_mut().enumerate() {
            if idx < self.stage_count {
                stage.set_coefficients(prepared.stages[idx]);
                if idx >= prev_count {
                    stage.reset();
                }
            } else if idx < prev_count {
                stage.reset();
            }
        }
    }

    pub fn process_in_place(&mut self, samples: &mut [f32]) {
        // Bypass completely when disabled OR completely flat (preserving bit-perfect masters).
        if !self.enabled || (self.stage_count == 0 && (self.output_gain - 1.0).abs() < 1e-9) {
            return;
        }
        let channels = self.channels.max(1);
        let gain = self.output_gain;
        let limiter = self.limiter;
        let active = &mut self.stages[..self.stage_count];

        for frame in samples.chunks_exact_mut(channels) {
            for (channel, sample) in frame.iter_mut().enumerate() {
                let mut value = f64::from(*sample) * gain;
                for stage in active.iter_mut() {
                    value = stage.process(channel, value);
                }
                if !value.is_finite() {
                    value = 0.0;
                }
                let out = if limiter {
                    soft_limit(value)
                } else {
                    value.clamp(-1.0, 1.0)
                };
                *sample = out as f32;
            }
        }
    }
}

/// Transparent soft-knee brickwall limiter: passes samples below -0.5 dBFS
/// untouched and smoothly saturates higher peaks asymptotically below 0 dBFS.
#[inline]
fn soft_limit(sample: f64) -> f64 {
    let mag = sample.abs();
    if mag <= LIMITER_KNEE {
        return sample;
    }
    let span = LIMITER_CEIL - LIMITER_KNEE;
    let shaped = LIMITER_KNEE + span * ((mag - LIMITER_KNEE) / span).tanh();
    shaped.copysign(sample)
}

fn db_to_linear(db: f64) -> f64 {
    10.0_f64.powf(db / 20.0)
}

#[cfg(test)]
mod tests {
    use super::Equalizer;
    use config::{EqFilterKind, EqPreset, EqualizerSettings, ParametricBand};

    #[test]
    fn disabled_equalizer_leaves_samples_unchanged() {
        let mut equalizer = Equalizer::new(48_000, 2);
        equalizer.set_settings(EqualizerSettings {
            enabled: false,
            ..Default::default()
        });

        let mut samples = vec![0.25, -0.25, 0.1, -0.1];
        let original = samples.clone();
        equalizer.process_in_place(&mut samples);

        assert_eq!(samples, original);
    }

    #[test]
    fn preset_with_boost_changes_non_silent_audio() {
        let mut equalizer = Equalizer::new(48_000, 2);
        equalizer.set_settings(EqualizerSettings {
            enabled: true,
            preset: EqPreset::BassBoost,
            ..Default::default()
        });

        let mut samples = vec![0.2, 0.2, 0.15, 0.15, 0.1, 0.1];
        let original = samples.clone();
        equalizer.process_in_place(&mut samples);

        assert_ne!(samples, original);
    }

    #[test]
    fn twenty_band_parametric_and_limiter_prevent_clipping() {
        let mut bands = Vec::new();
        for i in 0..20 {
            bands.push(ParametricBand {
                enabled: true,
                kind: match i % 8 {
                    0 => EqFilterKind::Peak,
                    1 => EqFilterKind::LowShelf,
                    2 => EqFilterKind::HighShelf,
                    3 => EqFilterKind::AllPass,
                    4 => EqFilterKind::Notch,
                    _ => EqFilterKind::Peak,
                },
                frequency: 40.0 * 1.32_f32.powi(i),
                gain_db: if i == 0 { 18.0 } else { 1.0 },
                q: 1.4,
            });
        }
        let mut eq = Equalizer::new(48_000, 2);
        eq.set_settings(EqualizerSettings {
            enabled: true,
            parametric_mode: true,
            parametric_bands: bands,
            auto_preamp: false,
            limiter: true,
            preamp_db: 6.0,
            bass_db: 6.0,
            treble_db: 3.0,
            ..Default::default()
        });

        let mut samples: Vec<f32> = (0..4_096)
            .flat_map(|i| {
                let s = 0.8 * (2.0 * std::f32::consts::PI * 60.0 * i as f32 / 48_000.0).sin();
                [s, s]
            })
            .collect();
        eq.process_in_place(&mut samples);
        assert!(samples.iter().all(|s| s.is_finite() && s.abs() < 1.0));
    }

    #[test]
    fn bass_and_treble_shelves_boost_their_respective_bands() {
        let sine = |hz: f32| -> Vec<f32> {
            (0..8_192)
                .flat_map(|i| {
                    let s = 0.2 * (2.0 * std::f32::consts::PI * hz * i as f32 / 48_000.0).sin();
                    [s, s]
                })
                .collect()
        };
        let rms = |buf: &[f32]| -> f32 {
            let tail = &buf[buf.len() / 2..];
            (tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32).sqrt()
        };

        let mut eq = Equalizer::new(48_000, 2);
        eq.set_settings(EqualizerSettings {
            enabled: true,
            auto_preamp: false,
            bass_db: 8.0,
            treble_db: -6.0,
            ..Default::default()
        });
        let mut low = sine(60.0);
        let low_before = rms(&low);
        eq.process_in_place(&mut low);
        let low_after = rms(&low);

        let mut high = sine(12_000.0);
        let high_before = rms(&high);
        eq.process_in_place(&mut high);
        let high_after = rms(&high);

        assert!(low_after > low_before * 1.8, "{low_after} vs {low_before}");
        assert!(
            high_after < high_before * 0.7,
            "{high_after} vs {high_before}"
        );
    }
}
