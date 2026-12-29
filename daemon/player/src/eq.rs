//! The equalizer the audio callback runs, in double precision.

use config::apo::{BiquadCoeffs, active_biquads, auto_headroom_db};
use config::{EQ_MAX_PARAMETRIC_BANDS, EqualizerSettings};

/// What the limiter keeps every sample under; quieter ones pass untouched.
const LIMITER_CEIL: f64 = 0.999;
/// Half a period at 25 Hz, so the gain rests between the peaks of a bass note
/// instead of bending each cycle.
const LIMITER_HOLD_SECONDS: f64 = 0.02;
const LIMITER_RELEASE_SECONDS: f64 = 0.15;
/// Up to 20 parametric bands + 2 Bass/Treble shelves.
pub const MAX_EQ_STAGES: usize = EQ_MAX_PARAMETRIC_BANDS + 2;
/// How long a changed curve fades in over the one before it.
const FADE_SECONDS: f64 = 0.03;

/// A curve worked out on the actor thread, so the audio callback never allocates.
#[derive(Clone, Copy, PartialEq)]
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
        let headroom = f64::from(auto_headroom_db(settings, rate));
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

    fn coeffs(&self) -> BiquadCoeffs {
        self.filters[0].coeffs
    }

    /// Take `coeffs`, going on from `same`, a stage that already ran them on
    /// `scale` times quieter input, or from silence.
    fn load(&mut self, coeffs: BiquadCoeffs, same: Option<&Stage>, scale: f64) {
        for (channel, filter) in self.filters.iter_mut().enumerate() {
            filter.coeffs = coeffs;
            match same {
                Some(same) => {
                    filter.z1 = same.filters[channel].z1 * scale;
                    filter.z2 = same.filters[channel].z2 * scale;
                }
                None => filter.reset(),
            }
        }
    }

    #[inline]
    fn process(&mut self, channel: usize, sample: f64) -> f64 {
        let index = channel.min(self.filters.len().saturating_sub(1));
        self.filters[index].process(sample)
    }
}

/// Turns all channels down together at a peak, at once, and lets go slowly.
#[derive(Clone, Copy)]
struct Limiter {
    gain: f64,
    hold_left: u32,
    hold_frames: u32,
    release: f64,
}

impl Limiter {
    fn new(sample_rate: u32) -> Self {
        let rate = f64::from(sample_rate);
        Self {
            gain: 1.0,
            hold_left: 0,
            hold_frames: (rate * LIMITER_HOLD_SECONDS) as u32,
            release: 1.0 - (-1.0 / (rate * LIMITER_RELEASE_SECONDS)).exp(),
        }
    }

    #[inline]
    fn process(&mut self, frame: &mut [f64]) {
        let peak = frame.iter().fold(0.0_f64, |peak, s| peak.max(s.abs()));
        let allowed = (LIMITER_CEIL / peak).min(1.0);
        if allowed <= self.gain {
            self.gain = allowed;
            self.hold_left = self.hold_frames;
        } else if self.hold_left > 0 {
            self.hold_left -= 1;
        } else {
            self.gain += (allowed - self.gain) * self.release;
        }
        for sample in frame {
            *sample *= self.gain;
        }
    }
}

/// One whole curve with its own filter memory.
#[derive(Clone)]
struct Bank {
    prepared: PreparedEq,
    on: bool,
    stages: Vec<Stage>,
    limiter: Limiter,
    /// The frame `process` worked out last, one sample per channel.
    out: Vec<f64>,
}

impl Bank {
    /// Take over `prepared` in place of `previous`. Filters both run keep their
    /// memory, so a narrow one does not ring up again.
    fn load(&mut self, prepared: PreparedEq, previous: &Bank) {
        self.on = prepared.modifies_audio();
        self.prepared = prepared;
        let running = match previous.on {
            true => previous.active(),
            false => &[],
        };
        let scale = prepared.output_gain / previous.prepared.output_gain;
        let mut taken = [false; MAX_EQ_STAGES];
        for (stage, &coeffs) in self.stages.iter_mut().zip(&prepared.stages) {
            let same = running
                .iter()
                .zip(&mut taken)
                .find(|(old, taken)| !**taken && old.coeffs() == coeffs)
                .map(|(old, taken)| {
                    *taken = true;
                    old
                });
            stage.load(coeffs, same, scale);
        }
        self.limiter = previous.limiter;
        self.limiter.gain = match previous.on && previous.prepared.limiter {
            true => (previous.limiter.gain / scale).min(1.0),
            false => 1.0,
        };
    }

    fn active(&self) -> &[Stage] {
        &self.stages[..self.prepared.stage_count.min(self.stages.len())]
    }

    #[inline]
    fn process(&mut self, frame: &[f32]) {
        for (channel, (out, sample)) in self.out.iter_mut().zip(frame).enumerate() {
            let input = f64::from(*sample);
            *out = if input.is_finite() { input } else { 0.0 };
            if !self.on {
                continue;
            }
            *out *= self.prepared.output_gain;
            for stage in self.stages.iter_mut().take(self.prepared.stage_count) {
                *out = stage.process(channel, *out);
            }
            if !out.is_finite() {
                *out = 0.0;
            }
        }
        if !self.on {
            return;
        }
        if self.prepared.limiter {
            self.limiter.process(&mut self.out);
        } else {
            for out in &mut self.out {
                *out = out.clamp(-1.0, 1.0);
            }
        }
    }
}

/// Two banks, so a change fades from the old curve to the new one: swapping
/// coefficients under live filter memory thumps.
pub struct Equalizer {
    sample_rate: u32,
    channels: usize,
    live: Bank,
    outgoing: Bank,
    fade_frames: u32,
    fade_left: u32,
    /// The latest change, waiting for a running fade to finish.
    queued: Option<PreparedEq>,
}

impl Equalizer {
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        let sample_rate = sample_rate.max(1);
        let channels = channels.max(1);
        let bank = Bank {
            prepared: PreparedEq {
                enabled: false,
                limiter: true,
                output_gain: 1.0,
                stage_count: 0,
                stages: [BiquadCoeffs::identity(); MAX_EQ_STAGES],
            },
            on: false,
            stages: vec![Stage::new(channels, BiquadCoeffs::identity()); MAX_EQ_STAGES],
            limiter: Limiter::new(sample_rate),
            out: vec![0.0; channels],
        };
        Self {
            sample_rate,
            channels,
            live: bank.clone(),
            outgoing: bank,
            fade_frames: ((f64::from(sample_rate) * FADE_SECONDS) as u32).max(1),
            fade_left: 0,
            queued: None,
        }
    }

    /// Start with `settings`, before any audio: nothing fades.
    pub fn set_settings(&mut self, settings: EqualizerSettings) {
        self.start(PreparedEq::from_settings(&settings, self.sample_rate));
        self.fade_left = 0;
    }

    /// Fade to `prepared` once a running fade has finished.
    pub fn apply_prepared(&mut self, prepared: PreparedEq) {
        self.queued = (prepared != self.live.prepared).then_some(prepared);
    }

    fn start(&mut self, prepared: PreparedEq) {
        std::mem::swap(&mut self.live, &mut self.outgoing);
        self.live.load(prepared, &self.outgoing);
        self.fade_left = self.fade_frames;
    }

    pub fn process_in_place(&mut self, samples: &mut [f32]) {
        for frame in samples.chunks_exact_mut(self.channels) {
            if self.fade_left == 0 {
                if let Some(next) = self.queued.take() {
                    self.start(next);
                } else if !self.live.on {
                    return;
                }
            }
            let outgoing_share = f64::from(self.fade_left) / f64::from(self.fade_frames);
            self.live.process(frame);
            if self.fade_left > 0 {
                self.outgoing.process(frame);
                for (live, outgoing) in self.live.out.iter_mut().zip(&self.outgoing.out) {
                    *live += (outgoing - *live) * outgoing_share;
                }
            }
            for (sample, out) in frame.iter_mut().zip(&self.live.out) {
                *sample = *out as f32;
            }
            self.fade_left = self.fade_left.saturating_sub(1);
        }
    }
}

fn db_to_linear(db: f64) -> f64 {
    10.0_f64.powf(db / 20.0)
}

#[cfg(test)]
mod tests {
    use super::{Equalizer, PreparedEq};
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

    /// The loudest sample in the 100 ms after `from` changes to `to` under a
    /// `hz` tone, and the loudest once `to` has settled.
    fn change(from: EqualizerSettings, to: EqualizerSettings, hz: f64) -> (f32, f32) {
        let tone = |at: usize| -> Vec<f32> {
            (at..at + 48_000)
                .map(|i| (0.25 * (std::f64::consts::TAU * hz * i as f64 / 48_000.0).sin()) as f32)
                .collect()
        };
        let peak = |samples: &[f32]| samples.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));

        let mut eq = Equalizer::new(48_000, 1);
        eq.set_settings(from);
        let (mut before, mut after) = (tone(0), tone(48_000));
        eq.process_in_place(&mut before);
        eq.apply_prepared(PreparedEq::from_settings(&to, 48_000));
        eq.process_in_place(&mut after);
        (peak(&after[..4_800]), peak(&after[40_000..]))
    }

    #[test]
    fn a_band_leaving_zero_does_not_thump() {
        let curve = |first: f32| EqualizerSettings {
            enabled: true,
            preset: EqPreset::Custom,
            bands: [first, 0.0, -12.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 12.0],
            ..Default::default()
        };
        let (peak, settled) = change(curve(0.0), curve(0.5), 100.0);
        assert!(peak < settled * 1.1, "burst of {peak} over {settled}");
    }

    #[test]
    fn a_narrow_notch_stays_shut_while_another_band_moves() {
        let curve = |gain_db: f32, notches: usize| {
            let mut bands = vec![ParametricBand {
                gain_db,
                frequency: 8_000.0,
                ..Default::default()
            }];
            bands.extend((0..notches).map(|_| ParametricBand {
                kind: EqFilterKind::Notch,
                frequency: 50.0,
                q: 24.0,
                ..Default::default()
            }));
            EqualizerSettings {
                enabled: true,
                parametric_mode: true,
                parametric_bands: bands,
                ..Default::default()
            }
        };
        for notches in [1, 2] {
            let (peak, _) = change(curve(3.0, notches), curve(0.0, notches), 50.0);
            assert!(peak < 0.005, "the hum came back at {peak} past {notches}");
        }
    }

    #[test]
    fn switching_off_ends_bit_exact() {
        let on = EqualizerSettings {
            enabled: true,
            bass_db: 6.0,
            ..Default::default()
        };
        let mut eq = Equalizer::new(48_000, 2);
        eq.set_settings(on);
        eq.apply_prepared(PreparedEq::from_settings(
            &EqualizerSettings::default(),
            48_000,
        ));
        let mut samples = vec![0.3_f32; 9_600];
        eq.process_in_place(&mut samples);
        assert!(samples[0] != 0.3, "it fades rather than steps");
        assert!(samples[2_880..].iter().all(|s| *s == 0.3));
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

    /// How loud `hz` is in the first channel of stereo `samples`, as an amplitude.
    fn amplitude(samples: &[f32], hz: f64) -> f64 {
        let frames = samples.len() / 2;
        let (re, im) = (0..frames).fold((0.0, 0.0), |(re, im), i| {
            let turn = i as f64 / frames as f64;
            let window = 1.0 - (std::f64::consts::TAU * turn).cos();
            let phase = std::f64::consts::TAU * hz * i as f64 / 48_000.0;
            let sample = window * f64::from(samples[2 * i]);
            (re + sample * phase.cos(), im + sample * phase.sin())
        });
        2.0 * re.hypot(im) / frames as f64
    }

    /// A second of `hz` at 0.7, its right channel at half that, played `boost_db` louder.
    fn boosted(hz: f64, boost_db: f32, limiter: bool) -> Vec<f32> {
        let mut eq = Equalizer::new(48_000, 2);
        eq.set_settings(EqualizerSettings {
            enabled: true,
            auto_preamp: false,
            preamp_db: boost_db,
            limiter,
            ..Default::default()
        });
        let mut samples: Vec<f32> = (0..48_000)
            .flat_map(|i| {
                let s = 0.7 * (std::f64::consts::TAU * hz * f64::from(i) / 48_000.0).sin();
                [s as f32, (s / 2.0) as f32]
            })
            .collect();
        eq.process_in_place(&mut samples);
        samples
    }

    #[test]
    fn the_limiter_stays_clean_where_clipping_distorts() {
        for hz in [40.0, 1_009.0] {
            for boost_db in [6.0, 12.0] {
                let third = |samples: &[f32]| {
                    let settled = &samples[48_000..];
                    20.0 * (amplitude(settled, 3.0 * hz) / amplitude(settled, hz)).log10()
                };
                let limited = boosted(hz, boost_db, true);
                let clipped = boosted(hz, boost_db, false);
                assert!(limited.iter().all(|s| s.abs() <= 0.999));
                assert!(amplitude(&limited[48_000..], hz) > 0.98);
                assert!(third(&clipped) > -20.0, "{hz} Hz: {}", third(&clipped));
                assert!(third(&limited) < -60.0, "{hz} Hz: {}", third(&limited));
                assert!(
                    limited
                        .chunks_exact(2)
                        .all(|frame| (frame[0] - 2.0 * frame[1]).abs() < 1e-6),
                    "the channels keep their balance"
                );
            }
        }
    }

    #[test]
    fn the_limiter_leaves_what_fits_alone_and_lets_go_after_a_peak() {
        assert_eq!(boosted(1_009.0, 3.0, true), boosted(1_009.0, 3.0, false));

        let mut eq = Equalizer::new(48_000, 2);
        eq.set_settings(EqualizerSettings {
            enabled: true,
            auto_preamp: false,
            preamp_db: 6.0,
            ..Default::default()
        });
        let mut samples = vec![0.25_f32; 2 * 96_000];
        samples[..2].fill(1.0);
        eq.process_in_place(&mut samples);
        let played: Vec<f32> = samples.iter().step_by(2).copied().collect();
        assert!((played[1] - 0.25).abs() < 0.001, "{}", played[1]);
        assert!(played.windows(2).skip(1).all(|pair| pair[1] >= pair[0]));
        assert!((played[95_999] - 0.25 * 10.0_f32.powf(0.3)).abs() < 1e-5);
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
