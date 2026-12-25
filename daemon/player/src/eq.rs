use config::EqualizerSettings;

const BAND_FREQUENCIES: [f32; 10] = [
    32.0, 64.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];
const BAND_Q: [f32; 10] = [0.8, 0.9, 1.0, 1.2, 1.4, 1.4, 1.4, 1.2, 1.0, 0.8];

#[derive(Clone, Copy)]
struct Coefficients {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Coefficients {
    const fn identity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        }
    }
}

#[derive(Clone)]
struct Biquad {
    coeffs: Coefficients,
    z1: f32,
    z2: f32,
}

impl Biquad {
    fn new(coeffs: Coefficients) -> Self {
        Self {
            coeffs,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn set_coefficients(&mut self, coeffs: Coefficients) {
        self.coeffs = coeffs;
    }

    fn process(&mut self, sample: f32) -> f32 {
        let sample = if sample.is_finite() { sample } else { 0.0 };
        let output = self.coeffs.b0 * sample + self.z1;
        let z1 = self.coeffs.b1 * sample - self.coeffs.a1 * output + self.z2;
        let z2 = self.coeffs.b2 * sample - self.coeffs.a2 * output;
        if output.is_finite() && z1.is_finite() && z2.is_finite() {
            self.z1 = z1;
            self.z2 = z2;
            output
        } else {
            self.z1 = 0.0;
            self.z2 = 0.0;
            0.0
        }
    }
}

#[derive(Clone)]
struct Band {
    frequency: f32,
    q: f32,
    filters: Vec<Biquad>,
}

impl Band {
    fn new(channels: usize, frequency: f32, q: f32) -> Self {
        Self {
            frequency,
            q,
            filters: vec![Biquad::new(Coefficients::identity()); channels.max(1)],
        }
    }

    fn update_gain(&mut self, gain_db: f32, sample_rate: u32) {
        let coeffs = peaking_coefficients(sample_rate, self.frequency, self.q, gain_db);
        for filter in &mut self.filters {
            filter.set_coefficients(coeffs);
        }
    }

    fn process(&mut self, channel: usize, sample: f32) -> f32 {
        let index = if channel < self.filters.len() {
            channel
        } else {
            self.filters.len().saturating_sub(1)
        };
        self.filters[index].process(sample)
    }
}

pub struct Equalizer {
    settings: EqualizerSettings,
    sample_rate: u32,
    channels: usize,
    bands: [Band; 10],
    output_gain: f32,
}

impl Equalizer {
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        let mut equalizer = Self {
            settings: EqualizerSettings::default(),
            sample_rate: sample_rate.max(1),
            channels: channels.max(1),
            bands: std::array::from_fn(|index| {
                Band::new(channels.max(1), BAND_FREQUENCIES[index], BAND_Q[index])
            }),
            output_gain: 1.0,
        };
        equalizer.rebuild();
        equalizer
    }

    pub fn set_settings(&mut self, settings: EqualizerSettings) {
        self.settings = settings;
        self.rebuild();
    }

    pub fn process_in_place(&mut self, samples: &mut [f32]) {
        if !self.settings.enabled {
            return;
        }

        for frame in samples.chunks_exact_mut(self.channels.max(1)) {
            for (channel, sample) in frame.iter_mut().enumerate() {
                let mut value = if sample.is_finite() {
                    *sample * self.output_gain
                } else {
                    0.0
                };
                for band in &mut self.bands {
                    value = band.process(channel, value);
                }
                if !value.is_finite() {
                    value = 0.0;
                }
                *sample = value.clamp(-1.0, 1.0);
            }
        }
    }

    fn rebuild(&mut self) {
        let resolved_bands = self.settings.resolved_bands();
        let max_boost = self
            .bands
            .iter()
            .zip(&resolved_bands)
            .filter(|(band, _)| filters_at(self.sample_rate, band.frequency))
            .map(|(_, gain)| *gain)
            .fold(0.0_f32, f32::max);

        self.output_gain = db_to_linear(self.settings.preamp_db - max_boost);

        for (band, gain) in self.bands.iter_mut().zip(resolved_bands) {
            band.update_gain(gain, self.sample_rate);
        }
    }
}

/// Whether a band at `frequency` is filtered at all; one too close to Nyquist
/// passes through untouched.
fn filters_at(sample_rate: u32, frequency: f32) -> bool {
    sample_rate > 0 && frequency < sample_rate as f32 * 0.45
}

fn peaking_coefficients(sample_rate: u32, frequency: f32, q: f32, gain_db: f32) -> Coefficients {
    if gain_db.abs() < 0.01 || !filters_at(sample_rate, frequency) {
        return Coefficients::identity();
    }

    let a = 10.0_f32.powf(gain_db / 40.0);
    let omega = 2.0 * std::f32::consts::PI * frequency / sample_rate as f32;
    let alpha = omega.sin() / (2.0 * q.max(0.001));
    let cos_omega = omega.cos();

    let b0 = 1.0 + alpha * a;
    let b1 = -2.0 * cos_omega;
    let b2 = 1.0 - alpha * a;
    let mut a0 = 1.0 + alpha / a;
    if a0.abs() < 1e-6 {
        a0 = 1e-6;
    }
    let a1 = -2.0 * cos_omega;
    let a2 = 1.0 - alpha / a;

    Coefficients {
        b0: b0 / a0,
        b1: b1 / a0,
        b2: b2 / a0,
        a1: a1 / a0,
        a2: a2 / a0,
    }
}

fn db_to_linear(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

#[cfg(test)]
mod tests {
    use super::Equalizer;
    use config::{EqPreset, EqualizerSettings};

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
    fn non_finite_input_does_not_latch_biquad_state() {
        let mut equalizer = Equalizer::new(48_000, 2);
        equalizer.set_settings(EqualizerSettings {
            enabled: true,
            preset: EqPreset::BassBoost,
            ..Default::default()
        });

        let mut bad = vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.2];
        equalizer.process_in_place(&mut bad);
        assert!(bad.iter().all(|s| s.is_finite()));

        let mut next = vec![0.3, -0.3, 0.25, -0.25, 0.2, -0.2, 0.15, -0.15];
        equalizer.process_in_place(&mut next);
        assert!(next.iter().all(|s| s.is_finite()));
        assert!(
            next.iter().any(|s| s.abs() > 0.01),
            "subsequent audio must not be muted after a non-finite sample: {next:?}"
        );
    }
}
