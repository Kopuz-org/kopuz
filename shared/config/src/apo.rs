//! Equalizer APO `.txt` profile import/export and shared biquad DSP math.
//!
//! Shared across the daemon DSP engine (`daemon/player`) and frontends
//! (`apps/kopuz`) so the live frequency-response curve matches the exact
//! biquad transfer function applied on the audio thread.

use std::f64::consts::PI;

use crate::{
    EQ_GRAPHIC_FREQUENCIES, EQ_GRAPHIC_Q, EQ_MAX_PARAMETRIC_BANDS, EqFilterKind, EqualizerSettings,
    ParametricBand,
};

pub const BASS_SHELF_HZ: f32 = 105.0;
pub const TREBLE_SHELF_HZ: f32 = 8_000.0;
pub const TONE_SHELF_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// Normalized `f64` Direct Form II Transposed biquad coefficients (`a0 = 1`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BiquadCoeffs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl BiquadCoeffs {
    pub const fn identity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        }
    }

    pub fn is_identity(self) -> bool {
        (self.b0 - 1.0).abs() < 1e-12
            && self.b1.abs() < 1e-12
            && self.b2.abs() < 1e-12
            && self.a1.abs() < 1e-12
            && self.a2.abs() < 1e-12
    }

    /// Analytic magnitude response `|H(e^{jω})|` at `freq_hz`.
    pub fn magnitude_at(self, freq_hz: f64, sample_rate: f64) -> f64 {
        let w = 2.0 * PI * freq_hz / sample_rate.max(1.0);
        let c1 = w.cos();
        let s1 = -w.sin();
        let c2 = (2.0 * w).cos();
        let s2 = -(2.0 * w).sin();
        let num_re = self.b0 + self.b1 * c1 + self.b2 * c2;
        let num_im = self.b1 * s1 + self.b2 * s2;
        let den_re = 1.0 + self.a1 * c1 + self.a2 * c2;
        let den_im = self.a1 * s1 + self.a2 * s2;
        let den_sq = (den_re * den_re + den_im * den_im).max(1e-30);
        ((num_re * num_re + num_im * num_im) / den_sq).sqrt()
    }
}

/// Convert octave bandwidth (`BW Oct`) into quality factor `Q`.
pub fn q_from_bandwidth_octaves(octaves: f32) -> f32 {
    let bw = f64::from(octaves.clamp(0.05, 8.0));
    let q = 1.0 / (2.0 * (0.5 * std::f64::consts::LN_2 * bw).sinh());
    (q as f32).clamp(0.1, 24.0)
}

/// Convert quality factor `Q` into octave bandwidth (`BW Oct`).
pub fn bandwidth_octaves_from_q(q: f32) -> f32 {
    let q = f64::from(q.clamp(0.1, 24.0));
    let bw = (2.0 / std::f64::consts::LN_2) * (1.0 / (2.0 * q)).asinh();
    bw as f32
}

/// Robert Bristow-Johnson Audio EQ Cookbook coefficients in double precision.
pub fn biquad_coefficients(
    sample_rate: u32,
    kind: EqFilterKind,
    frequency: f32,
    gain_db: f32,
    q: f32,
) -> BiquadCoeffs {
    if sample_rate == 0 || !frequency.is_finite() || !gain_db.is_finite() || !q.is_finite() {
        return BiquadCoeffs::identity();
    }
    let fs = f64::from(sample_rate);
    let f0 = f64::from(frequency);
    let gain_db = gain_db.clamp(-48.0, 48.0);
    if fs <= 0.0 || f0 <= 0.0 || f0 >= fs * 0.49 {
        return BiquadCoeffs::identity();
    }
    if matches!(
        kind,
        EqFilterKind::Peak | EqFilterKind::LowShelf | EqFilterKind::HighShelf
    ) && gain_db.abs() < 0.01
    {
        return BiquadCoeffs::identity();
    }

    let omega = 2.0 * PI * f0 / fs;
    let sin_w = omega.sin();
    let cos_w = omega.cos();
    let q = f64::from(q.clamp(0.05, 24.0));
    let alpha = sin_w / (2.0 * q);
    let a = 10.0_f64.powf(f64::from(gain_db) / 40.0);

    let (b0, b1, b2, a0, a1, a2) = match kind {
        EqFilterKind::Peak => (
            1.0 + alpha * a,
            -2.0 * cos_w,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * cos_w,
            1.0 - alpha / a,
        ),
        EqFilterKind::LowShelf => {
            let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
            (
                a * ((a + 1.0) - (a - 1.0) * cos_w + two_sqrt_a_alpha),
                2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w),
                a * ((a + 1.0) - (a - 1.0) * cos_w - two_sqrt_a_alpha),
                (a + 1.0) + (a - 1.0) * cos_w + two_sqrt_a_alpha,
                -2.0 * ((a - 1.0) + (a + 1.0) * cos_w),
                (a + 1.0) + (a - 1.0) * cos_w - two_sqrt_a_alpha,
            )
        }
        EqFilterKind::HighShelf => {
            let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
            (
                a * ((a + 1.0) + (a - 1.0) * cos_w + two_sqrt_a_alpha),
                -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w),
                a * ((a + 1.0) + (a - 1.0) * cos_w - two_sqrt_a_alpha),
                (a + 1.0) - (a - 1.0) * cos_w + two_sqrt_a_alpha,
                2.0 * ((a - 1.0) - (a + 1.0) * cos_w),
                (a + 1.0) - (a - 1.0) * cos_w - two_sqrt_a_alpha,
            )
        }
        EqFilterKind::LowPass => (
            (1.0 - cos_w) * 0.5,
            1.0 - cos_w,
            (1.0 - cos_w) * 0.5,
            1.0 + alpha,
            -2.0 * cos_w,
            1.0 - alpha,
        ),
        EqFilterKind::HighPass => (
            (1.0 + cos_w) * 0.5,
            -(1.0 + cos_w),
            (1.0 + cos_w) * 0.5,
            1.0 + alpha,
            -2.0 * cos_w,
            1.0 - alpha,
        ),
        EqFilterKind::Notch => (
            1.0,
            -2.0 * cos_w,
            1.0,
            1.0 + alpha,
            -2.0 * cos_w,
            1.0 - alpha,
        ),
        EqFilterKind::BandPass => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos_w, 1.0 - alpha),
        EqFilterKind::AllPass => (
            1.0 - alpha,
            -2.0 * cos_w,
            1.0 + alpha,
            1.0 + alpha,
            -2.0 * cos_w,
            1.0 - alpha,
        ),
    };

    let inv_a0 = if a0.abs() < 1e-12 { 1.0 } else { 1.0 / a0 };
    BiquadCoeffs {
        b0: b0 * inv_a0,
        b1: b1 * inv_a0,
        b2: b2 * inv_a0,
        a1: a1 * inv_a0,
        a2: a2 * inv_a0,
    }
}

/// Active biquad stages for `settings` (either 10 graphic bands or up to 20
/// parametric bands, plus Bass and Treble tone shelves).
pub fn active_biquads(settings: &EqualizerSettings, sample_rate: u32) -> Vec<BiquadCoeffs> {
    let mut stages = Vec::with_capacity(EQ_MAX_PARAMETRIC_BANDS + 2);
    if settings.parametric_mode {
        for band in settings
            .parametric_bands
            .iter()
            .take(EQ_MAX_PARAMETRIC_BANDS)
        {
            if !band.enabled {
                continue;
            }
            let coeffs =
                biquad_coefficients(sample_rate, band.kind, band.frequency, band.gain_db, band.q);
            if !coeffs.is_identity() {
                stages.push(coeffs);
            }
        }
    } else {
        let resolved = settings.resolved_bands();
        for ((&freq, &q), gain) in EQ_GRAPHIC_FREQUENCIES
            .iter()
            .zip(&EQ_GRAPHIC_Q)
            .zip(resolved)
        {
            let coeffs = biquad_coefficients(sample_rate, EqFilterKind::Peak, freq, gain, q);
            if !coeffs.is_identity() {
                stages.push(coeffs);
            }
        }
    }
    if settings.bass_db.abs() >= 0.01 {
        let coeffs = biquad_coefficients(
            sample_rate,
            EqFilterKind::LowShelf,
            BASS_SHELF_HZ,
            settings.bass_db,
            TONE_SHELF_Q,
        );
        if !coeffs.is_identity() {
            stages.push(coeffs);
        }
    }
    if settings.treble_db.abs() >= 0.01 {
        let coeffs = biquad_coefficients(
            sample_rate,
            EqFilterKind::HighShelf,
            TREBLE_SHELF_HZ,
            settings.treble_db,
            TONE_SHELF_Q,
        );
        if !coeffs.is_identity() {
            stages.push(coeffs);
        }
    }
    stages
}

/// Peak positive boost (in dB, >= 0) across the audible band for `stages`.
pub fn peak_boost_db(stages: &[BiquadCoeffs], sample_rate: u32) -> f32 {
    peak_boost_db_with_centers(stages, sample_rate, &[])
}

/// Like [`peak_boost_db`], also sampling explicit filter center frequencies so
/// narrow high-Q boosts between log-grid points are not underestimated.
pub fn peak_boost_db_with_centers(
    stages: &[BiquadCoeffs],
    sample_rate: u32,
    centers: &[f32],
) -> f32 {
    if stages.is_empty() || sample_rate == 0 {
        return 0.0;
    }
    let fs = f64::from(sample_rate);
    let nyquist_cap = fs * 0.49;
    let max_freq = (fs * 0.45).min(20_000.0);
    let min_freq = 20.0_f64;
    let steps = 96usize;
    let mut peak_db = 0.0_f64;
    let mut probe = |freq: f64| {
        if !freq.is_finite() || freq <= 0.0 || freq >= nyquist_cap {
            return;
        }
        let mag = stages
            .iter()
            .fold(1.0_f64, |acc, c| acc * c.magnitude_at(freq, fs));
        let db = 20.0 * mag.max(1e-12).log10();
        if db > peak_db {
            peak_db = db;
        }
    };
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        probe(min_freq * (max_freq / min_freq).powf(t));
    }
    for &freq in centers {
        probe(f64::from(freq));
    }
    peak_db as f32
}

/// Exact combined frequency response (in dB) for each frequency in `frequencies`,
/// excluding manual preamp so the graph displays the filter curve itself.
pub fn frequency_response_db(
    settings: &EqualizerSettings,
    sample_rate: u32,
    frequencies: &[f32],
) -> Vec<f32> {
    let stages = active_biquads(settings, sample_rate);
    let fs = f64::from(sample_rate.max(1));
    frequencies
        .iter()
        .map(|&freq| {
            let mag = stages
                .iter()
                .fold(1.0_f64, |acc, c| acc * c.magnitude_at(f64::from(freq), fs));
            (20.0 * mag.max(1e-6).log10()).clamp(-30.0, 30.0) as f32
        })
        .collect()
}

/// Parsed Equalizer APO `.txt` profile.
#[derive(Debug, Clone, PartialEq)]
pub struct ApoProfile {
    pub preamp_db: f32,
    pub bands: Vec<ParametricBand>,
}

/// Parse an Equalizer APO / AutoEQ / REW `.txt` configuration string.
pub fn parse_equalizer_apo(text: &str) -> Result<ApoProfile, String> {
    let mut preamp_db = 0.0_f32;
    let mut bands = Vec::new();
    let text = text.trim_start_matches('\u{FEFF}');

    for raw_line in text.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }

        if let Some(rest) = strip_prefix_ci(line, "Preamp:") {
            let tokens: Vec<&str> = rest.split_whitespace().collect();
            if let Some(val) = tokens.first().and_then(|t| t.parse::<f32>().ok())
                && val.is_finite()
            {
                preamp_db = val.clamp(-24.0, 24.0);
            }
            continue;
        }

        if let Some(rest) = strip_prefix_ci(line, "Filter") {
            let Some((_, body)) = rest.split_once(':') else {
                continue;
            };
            if let Some(band) = parse_apo_filter(body)
                && bands.len() < EQ_MAX_PARAMETRIC_BANDS
            {
                bands.push(band);
            }
        }
    }

    if bands.is_empty() && preamp_db == 0.0 {
        return Err("no Equalizer APO preamp or filter lines found".to_string());
    }
    Ok(ApoProfile { preamp_db, bands })
}

fn parse_apo_filter(body: &str) -> Option<ParametricBand> {
    let tokens: Vec<&str> = body.split_whitespace().collect();
    if tokens.len() < 3 {
        return None;
    }
    let enabled = match tokens[0].to_ascii_uppercase().as_str() {
        "ON" => true,
        "OFF" => false,
        _ => return None,
    };
    let kind = match tokens[1].to_ascii_uppercase().as_str() {
        "PK" | "PEQ" => EqFilterKind::Peak,
        "LS" | "LSC" | "LSQ" => EqFilterKind::LowShelf,
        "HS" | "HSC" | "HSQ" => EqFilterKind::HighShelf,
        "LP" | "LPQ" => EqFilterKind::LowPass,
        "HP" | "HPQ" => EqFilterKind::HighPass,
        "NO" => EqFilterKind::Notch,
        "BP" => EqFilterKind::BandPass,
        "AP" => EqFilterKind::AllPass,
        _ => return None,
    };

    let mut frequency: Option<f32> = None;
    let mut gain_db = 0.0_f32;
    let mut q = match kind {
        EqFilterKind::LowShelf
        | EqFilterKind::HighShelf
        | EqFilterKind::LowPass
        | EqFilterKind::HighPass => TONE_SHELF_Q,
        _ => 1.41,
    };

    let mut i = 2;
    while i < tokens.len() {
        let key = tokens[i].to_ascii_uppercase();
        if key == "FC" && i + 1 < tokens.len() {
            if let Ok(val) = tokens[i + 1].parse::<f32>()
                && val.is_finite()
            {
                frequency = Some(val.clamp(10.0, 24_000.0));
            }
            i += 2;
        } else if key == "GAIN" && i + 1 < tokens.len() {
            if let Ok(val) = tokens[i + 1].parse::<f32>()
                && val.is_finite()
            {
                gain_db = val.clamp(-24.0, 24.0);
            }
            i += 2;
        } else if key == "Q" && i + 1 < tokens.len() {
            if let Ok(val) = tokens[i + 1].parse::<f32>()
                && val.is_finite()
            {
                q = val.clamp(0.1, 24.0);
            }
            i += 2;
        } else if key == "BW" && i + 2 < tokens.len() && tokens[i + 1].eq_ignore_ascii_case("OCT") {
            if let Ok(oct) = tokens[i + 2].parse::<f32>()
                && oct.is_finite()
            {
                q = q_from_bandwidth_octaves(oct);
            }
            i += 3;
        } else {
            i += 1;
        }
    }

    Some(ParametricBand {
        enabled,
        kind,
        frequency: frequency?,
        gain_db,
        q,
    })
}

fn strip_prefix_ci<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let head = input.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        input.get(prefix.len()..)
    } else {
        None
    }
}

/// Export an [`EqualizerSettings`] curve as a standard Equalizer APO `.txt` file.
pub fn export_equalizer_apo(settings: &EqualizerSettings) -> String {
    let mut out = String::new();
    out.push_str("# Exported by Kopuz\n");
    out.push_str(&format!("Preamp: {:.2} dB\n", settings.preamp_db));

    let mut bands: Vec<ParametricBand> = Vec::new();
    if settings.bass_db.abs() >= 0.01 {
        bands.push(ParametricBand {
            enabled: true,
            kind: EqFilterKind::LowShelf,
            frequency: BASS_SHELF_HZ,
            gain_db: settings.bass_db,
            q: TONE_SHELF_Q,
        });
    }
    if settings.treble_db.abs() >= 0.01 {
        bands.push(ParametricBand {
            enabled: true,
            kind: EqFilterKind::HighShelf,
            frequency: TREBLE_SHELF_HZ,
            gain_db: settings.treble_db,
            q: TONE_SHELF_Q,
        });
    }
    if settings.parametric_mode {
        bands.extend(settings.parametric_bands.iter().cloned());
    } else {
        bands.extend(
            EQ_GRAPHIC_FREQUENCIES
                .iter()
                .zip(&EQ_GRAPHIC_Q)
                .zip(settings.resolved_bands())
                .map(|((&frequency, &q), gain_db)| ParametricBand {
                    enabled: true,
                    kind: EqFilterKind::Peak,
                    frequency,
                    gain_db,
                    q,
                }),
        );
    }

    for (index, band) in bands.iter().take(EQ_MAX_PARAMETRIC_BANDS + 2).enumerate() {
        let state = if band.enabled { "ON" } else { "OFF" };
        let code = match band.kind {
            EqFilterKind::Peak => "PK",
            EqFilterKind::LowShelf => "LSC",
            EqFilterKind::HighShelf => "HSC",
            EqFilterKind::LowPass => "LPQ",
            EqFilterKind::HighPass => "HPQ",
            EqFilterKind::Notch => "NO",
            EqFilterKind::BandPass => "BP",
            EqFilterKind::AllPass => "AP",
        };
        if band.kind.uses_gain() {
            out.push_str(&format!(
                "Filter {}: {} {} Fc {:.1} Hz Gain {:.2} dB Q {:.3}\n",
                index + 1,
                state,
                code,
                band.frequency,
                band.gain_db,
                band.q
            ));
        } else {
            out.push_str(&format!(
                "Filter {}: {} {} Fc {:.1} Hz Q {:.3}\n",
                index + 1,
                state,
                code,
                band.frequency,
                band.q
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_autoeq_and_rew_equalizer_apo_profiles() {
        let apo = r#"
# AutoEQ Sennheiser HD 650
Preamp: -6.4 dB
Filter 1: ON LSC Fc 105 Hz Gain 5.5 dB Q 0.700
Filter 2: ON PK Fc 200 Hz Gain -1.8 dB Q 1.410
Filter 3: OFF PK Fc 3500 Hz Gain 2.0 dB BW Oct 1.0
Filter 4: ON HSC Fc 10000 Hz Gain 1.5 dB Q 0.710
Filter 5: ON HPQ Fc 20 Hz Q 0.707
Filter 6: ON NO Fc 60 Hz Q 10.0
"#;
        let parsed = parse_equalizer_apo(apo).expect("valid APO");
        assert!((parsed.preamp_db - (-6.4)).abs() < 1e-4);
        assert_eq!(parsed.bands.len(), 6);
        assert_eq!(parsed.bands[0].kind, EqFilterKind::LowShelf);
        assert!(parsed.bands[0].enabled);
        assert_eq!(parsed.bands[1].kind, EqFilterKind::Peak);
        assert!(!parsed.bands[2].enabled);
        assert!((parsed.bands[2].q - 1.414).abs() < 0.01);
        assert_eq!(parsed.bands[3].kind, EqFilterKind::HighShelf);
        assert_eq!(parsed.bands[4].kind, EqFilterKind::HighPass);
        assert_eq!(parsed.bands[5].kind, EqFilterKind::Notch);
    }

    #[test]
    fn exports_and_reimports_equalizer_apo_round_trip() {
        let settings = EqualizerSettings {
            enabled: true,
            parametric_mode: true,
            preamp_db: -3.5,
            parametric_bands: vec![
                ParametricBand {
                    enabled: true,
                    kind: EqFilterKind::Peak,
                    frequency: 1_000.0,
                    gain_db: 4.5,
                    q: 2.0,
                },
                ParametricBand {
                    enabled: true,
                    kind: EqFilterKind::LowPass,
                    frequency: 12_000.0,
                    gain_db: 0.0,
                    q: 0.707,
                },
            ],
            ..Default::default()
        };
        let exported = export_equalizer_apo(&settings);
        let parsed = parse_equalizer_apo(&exported).expect("re-parse");
        assert!((parsed.preamp_db - (-3.5)).abs() < 0.01);
        assert_eq!(parsed.bands.len(), 2);
        assert_eq!(parsed.bands[0].kind, EqFilterKind::Peak);
        assert!((parsed.bands[0].gain_db - 4.5).abs() < 0.01);
        assert_eq!(parsed.bands[1].kind, EqFilterKind::LowPass);
    }

    #[test]
    fn biquad_response_matches_expected_filter_shapes() {
        let peak = biquad_coefficients(48_000, EqFilterKind::Peak, 1_000.0, 6.0, 1.41);
        let peak_db = 20.0 * peak.magnitude_at(1_000.0, 48_000.0).log10();
        assert!((peak_db - 6.0).abs() < 0.1, "got {peak_db}");

        let notch = biquad_coefficients(48_000, EqFilterKind::Notch, 1_000.0, 0.0, 4.0);
        let notch_at = 20.0 * notch.magnitude_at(1_000.0, 48_000.0).log10();
        let notch_away = 20.0 * notch.magnitude_at(100.0, 48_000.0).log10();
        assert!(notch_at < -40.0);
        assert!(notch_away.abs() < 0.1);

        let lp = biquad_coefficients(48_000, EqFilterKind::LowPass, 1_000.0, 0.0, 0.707);
        assert!(20.0 * lp.magnitude_at(100.0, 48_000.0).log10() > -0.1);
        assert!(20.0 * lp.magnitude_at(10_000.0, 48_000.0).log10() < -35.0);

        let hp = biquad_coefficients(48_000, EqFilterKind::HighPass, 1_000.0, 0.0, 0.707);
        assert!(20.0 * hp.magnitude_at(10_000.0, 48_000.0).log10() > -0.1);
        assert!(20.0 * hp.magnitude_at(100.0, 48_000.0).log10() < -35.0);

        let ap = biquad_coefficients(48_000, EqFilterKind::AllPass, 1_000.0, 0.0, 1.0);
        for freq in [50.0, 500.0, 1_000.0, 5_000.0, 15_000.0] {
            let db = 20.0 * ap.magnitude_at(freq, 48_000.0).log10();
            assert!(
                db.abs() < 1e-6,
                "allpass should be unity at {freq} Hz: {db}"
            );
        }
    }
}
