//! Equalizer APO `.txt` import and export, and the biquad math the daemon plays and a frontend draws.

use std::f64::consts::PI;

use crate::{EQ_MAX_PARAMETRIC_BANDS, EqFilterKind, EqualizerSettings, ParametricBand};

const BASS_SHELF_HZ: f32 = 105.0;
const TREBLE_SHELF_HZ: f32 = 8_000.0;
const TONE_SHELF_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;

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
fn q_from_bandwidth_octaves(octaves: f32) -> f32 {
    let bw = f64::from(octaves.clamp(0.05, 8.0));
    let q = 1.0 / (2.0 * (0.5 * std::f64::consts::LN_2 * bw).sinh());
    (q as f32).clamp(0.1, 24.0)
}

/// Robert Bristow-Johnson Audio EQ Cookbook coefficients in double precision.
fn biquad_coefficients(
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
    if f0 <= 0.0 || f0 >= fs * 0.49 {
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

    BiquadCoeffs {
        b0: b0 / a0,
        b1: b1 / a0,
        b2: b2 / a0,
        a1: a1 / a0,
        a2: a2 / a0,
    }
}

/// The bass and treble shelves layered on the curve.
fn tone_shelves(settings: &EqualizerSettings) -> [ParametricBand; 2] {
    [
        (EqFilterKind::LowShelf, BASS_SHELF_HZ, settings.bass_db),
        (EqFilterKind::HighShelf, TREBLE_SHELF_HZ, settings.treble_db),
    ]
    .map(|(kind, frequency, gain_db)| ParametricBand {
        enabled: true,
        kind,
        frequency,
        gain_db,
        q: TONE_SHELF_Q,
    })
}

/// Active biquad stages for `settings`: the curve's bands, then the tone shelves.
pub fn active_biquads(settings: &EqualizerSettings, sample_rate: u32) -> Vec<BiquadCoeffs> {
    settings
        .curve_bands()
        .into_iter()
        .take(EQ_MAX_PARAMETRIC_BANDS)
        .chain(tone_shelves(settings))
        .filter(|band| band.enabled)
        .map(|band| {
            biquad_coefficients(sample_rate, band.kind, band.frequency, band.gain_db, band.q)
        })
        .filter(|coeffs| !coeffs.is_identity())
        .collect()
}

/// Peak positive boost (in dB, >= 0) from 20 Hz up for `stages`, also sampled at
/// `centers` so a narrow boost between two grid points is not missed.
fn peak_boost_db(stages: &[BiquadCoeffs], sample_rate: u32, centers: &[f32]) -> f32 {
    if stages.is_empty() || sample_rate == 0 {
        return 0.0;
    }
    let fs = f64::from(sample_rate);
    let nyquist_cap = fs * 0.49;
    // Up to the last frequency a filter can sit at: a boost past 20 kHz clips just the same.
    let max_freq = nyquist_cap * 0.999;
    let min_freq = 20.0_f64;
    let steps = 480usize;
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

/// The gain `auto_preamp` takes off `settings` to keep its peaks from clipping, 0 when it is off.
pub fn auto_headroom_db(settings: &EqualizerSettings, sample_rate: u32) -> f32 {
    match settings.auto_preamp {
        true => curve_peak_db(settings, sample_rate),
        false => 0.0,
    }
}

/// Peak positive boost of the whole curve, preamp aside.
pub fn curve_peak_db(settings: &EqualizerSettings, sample_rate: u32) -> f32 {
    let stages = active_biquads(settings, sample_rate);
    peak_boost_db(&stages, sample_rate, &band_centers(settings))
}

/// Where the bands in use sit, which a sampled curve must include to show a narrow one.
pub fn band_centers(settings: &EqualizerSettings) -> Vec<f32> {
    settings
        .curve_bands()
        .into_iter()
        .filter(|band| band.enabled)
        .map(|band| band.frequency)
        .collect()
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
    /// The tone shelves an export leads with, told apart only when they would push a band past the limit.
    pub bass_db: f32,
    pub treble_db: f32,
    pub bands: Vec<ParametricBand>,
    /// Lines that shape the sound but were left out: unknown filters, sections for one channel or a further device, bands past the limit.
    pub skipped: usize,
}

/// Commands that change the sound in ways these settings cannot hold.
const APO_UNSUPPORTED: [&str; 6] = [
    "Include:",
    "GraphicEQ:",
    "Convolution:",
    "Copy:",
    "Delay:",
    "LoudnessCorrection:",
];

/// Parse an Equalizer APO / AutoEQ / REW `.txt` configuration string, `None` when it has no preamp or filter to use.
pub fn parse_equalizer_apo(text: &str) -> Option<ApoProfile> {
    let mut preamp_db = 0.0_f32;
    let mut bands = Vec::new();
    let mut skipped = 0;
    let mut found = false;
    let mut all_channels = true;
    let mut device = None;
    let mut device_plays = true;

    for raw_line in text.trim_start_matches('\u{FEFF}').lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if let Some(rest) = strip_prefix_ci(line, "Device:") {
            // Each device has a curve of its own, so only the first one named is taken.
            let name = rest.trim();
            device_plays = name.eq_ignore_ascii_case("all") || *device.get_or_insert(name) == name;
        } else if let Some(rest) = strip_prefix_ci(line, "Channel:") {
            if device_plays {
                all_channels = rest.trim().eq_ignore_ascii_case("all");
            }
        } else if let Some(rest) = strip_prefix_ci(line, "Preamp:") {
            match rest.split_whitespace().next().and_then(apo_number) {
                // Equalizer APO adds up every preamp line.
                Some(value) if device_plays && all_channels => {
                    preamp_db += value;
                    found = true;
                }
                _ => skipped += 1,
            }
        } else if let Some((_, body)) =
            strip_prefix_ci(line, "Filter").and_then(|rest| rest.split_once(':'))
        {
            if body
                .split_whitespace()
                .nth(1)
                .is_none_or(|kind| kind.eq_ignore_ascii_case("None"))
            {
                continue;
            }
            match parse_apo_filter(body) {
                Some(band) if device_plays && all_channels => {
                    bands.push(band);
                    found = true;
                }
                _ => skipped += 1,
            }
        } else if APO_UNSUPPORTED
            .iter()
            .any(|command| strip_prefix_ci(line, command).is_some())
        {
            skipped += 1;
        }
    }

    if !found {
        return None;
    }
    let [bass_db, treble_db] = [
        (EqFilterKind::LowShelf, BASS_SHELF_HZ),
        (EqFilterKind::HighShelf, TREBLE_SHELF_HZ),
    ]
    .map(|(kind, frequency)| {
        let leads = bands.first().is_some_and(|band: &ParametricBand| {
            band.enabled
                && band.kind == kind
                && band.frequency == frequency
                && (band.q - TONE_SHELF_Q).abs() < 1e-3
                && band.gain_db.abs() <= 12.0
        });
        match leads && bands.len() > EQ_MAX_PARAMETRIC_BANDS {
            true => bands.remove(0).gain_db,
            false => 0.0,
        }
    });
    // A filter that is off must not push out one that is on.
    if bands.len() > EQ_MAX_PARAMETRIC_BANDS {
        bands.retain(|band| band.enabled);
        skipped += bands.len().saturating_sub(EQ_MAX_PARAMETRIC_BANDS);
        bands.truncate(EQ_MAX_PARAMETRIC_BANDS);
    }
    Some(ApoProfile {
        preamp_db: preamp_db.clamp(-24.0, 24.0),
        bass_db,
        treble_db,
        bands,
        skipped,
    })
}

/// A number as APO, REW or Peace writes it: `-6.4`, `-6,4`, `1,000.5`, or with its unit glued on (`-6.4dB`).
pub fn apo_number(token: &str) -> Option<f32> {
    let digits = ["db", "hz"]
        .iter()
        .find_map(|unit| {
            let (number, tail) = token.split_at_checked(token.len().checked_sub(2)?)?;
            tail.eq_ignore_ascii_case(unit).then_some(number)
        })
        .unwrap_or(token);
    let plain = match digits.contains('.') {
        true => digits.replace(',', ""),
        false => digits.replace(',', "."),
    };
    plain.parse::<f32>().ok().filter(|value| value.is_finite())
}

/// A frequency, where `12,500` groups thousands unless that lies past any audible one, as in `63,500`.
pub fn apo_frequency(token: &str) -> Option<f32> {
    let grouped = token
        .split_once(',')
        .filter(|(_, rest)| rest.bytes().take_while(u8::is_ascii_digit).count() == 3)
        .and_then(|_| apo_number(&token.replace(',', "")))
        .filter(|hz| *hz <= 24_000.0);
    grouped.or_else(|| apo_number(token))
}

fn parse_apo_filter(body: &str) -> Option<ParametricBand> {
    let tokens: Vec<&str> = body.split_whitespace().collect();
    let enabled = match tokens.first()?.to_ascii_uppercase().as_str() {
        "ON" => true,
        "OFF" => false,
        _ => return None,
    };
    let code = tokens.get(1)?.to_ascii_uppercase();
    let kind = match code.as_str() {
        "PK" | "PEQ" | "MODAL" => EqFilterKind::Peak,
        "LS" | "LSC" | "LSQ" => EqFilterKind::LowShelf,
        "HS" | "HSC" | "HSQ" => EqFilterKind::HighShelf,
        "LP" | "LPQ" => EqFilterKind::LowPass,
        "HP" | "HPQ" => EqFilterKind::HighPass,
        "NO" => EqFilterKind::Notch,
        "BP" => EqFilterKind::BandPass,
        "AP" => EqFilterKind::AllPass,
        _ => return None,
    };
    // Any parameter that is present must read as a number, so a bad one drops the filter instead of changing it.
    let value = |key: &str, read: fn(&str) -> Option<f32>| {
        let at = tokens
            .iter()
            .rposition(|token| token.eq_ignore_ascii_case(key))?;
        Some(tokens.get(at + 1).copied().and_then(read))
    };
    let frequency = value("Fc", apo_frequency)??;
    let gain_db = match value("Gain", apo_number) {
        Some(value) => value?.clamp(-24.0, 24.0),
        None => 0.0,
    };
    let bandwidth = tokens
        .windows(3)
        .find(|w| w[0].eq_ignore_ascii_case("BW") && w[1].eq_ignore_ascii_case("Oct"))
        .map(|w| apo_number(w[2]));
    // `LSC 10.8 dB` and `LS 6dB` give the shelf's slope in dB per octave between the type and Fc.
    let slope = matches!(kind, EqFilterKind::LowShelf | EqFilterKind::HighShelf)
        .then(|| tokens.get(2).copied().and_then(apo_number))
        .flatten();
    let given_q = value("Q", apo_number);
    let q = match (given_q, bandwidth, slope) {
        (Some(q), _, _) => q?,
        (None, Some(octaves), _) => q_from_bandwidth_octaves(octaves?),
        (None, None, Some(slope)) => shelf_q_from_slope(slope, gain_db),
        _ => match kind {
            // Equalizer APO defaults to 30, past the highest Q a band can hold.
            EqFilterKind::Notch => 24.0,
            EqFilterKind::Peak | EqFilterKind::AllPass => 1.41,
            _ => TONE_SHELF_Q,
        },
    }
    .clamp(0.1, 24.0);
    // The Fc of a plain LS or HS with a slope or Q is the corner; LSC and HSC give the centre.
    let from_corner = match (code.as_str(), given_q.is_some() || slope.is_some()) {
        ("LS", true) => shelf_center_factor(q, gain_db),
        ("HS", true) => shelf_center_factor(q, gain_db).recip(),
        _ => 1.0,
    };
    Some(ParametricBand {
        enabled,
        kind,
        frequency: (frequency * from_corner).clamp(10.0, 24_000.0),
        gain_db,
        q,
    })
}

/// The RBJ cookbook's shelf slope as a Q, where 12 dB per octave is the steepest slope without a bump.
fn shelf_q_from_slope(db_per_octave: f32, gain_db: f32) -> f32 {
    let a = 10.0_f32.powf(gain_db / 40.0);
    let s = (db_per_octave / 12.0).clamp(0.05, 1.0);
    ((a + 1.0 / a) * (1.0 / s - 1.0) + 2.0).sqrt().recip()
}

/// How far a shelf's centre lies from its corner, as Equalizer APO works it out from the slope behind `q`.
fn shelf_center_factor(q: f32, gain_db: f32) -> f32 {
    let a = 10.0_f32.powf(gain_db / 40.0);
    let inverse_s = (1.0 / (q * q) - 2.0) / (a + 1.0 / a) + 1.0;
    10.0_f32.powf(gain_db.abs() / 80.0 * inverse_s)
}

fn strip_prefix_ci<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let head = input.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        input.get(prefix.len()..)
    } else {
        None
    }
}

/// Rate the headroom of an exported file is computed at; a file has none of its own.
const EXPORT_RATE: u32 = 48_000;

/// Export an [`EqualizerSettings`] curve as a standard Equalizer APO `.txt` file.
/// The preamp includes the automatic headroom, which the file cannot ask for.
pub fn export_equalizer_apo(settings: &EqualizerSettings) -> String {
    let mut out = String::new();
    let preamp_db = settings.preamp_db - auto_headroom_db(settings, EXPORT_RATE);
    out.push_str("# Exported by Kopuz\n");
    out.push_str(&format!("Preamp: {preamp_db:.2} dB\n"));

    let bands: Vec<ParametricBand> = tone_shelves(settings)
        .into_iter()
        .filter(|shelf| shelf.gain_db.abs() >= 0.01)
        .chain(settings.curve_bands())
        .collect();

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

    fn parse(text: &str) -> ApoProfile {
        parse_equalizer_apo(text).expect("valid APO")
    }

    #[test]
    fn reads_the_numbers_other_locales_and_tools_write() {
        let parsed = parse(
            "Preamp: -3,5dB\n\
             Filter 1: ON PK Fc 63,5 Hz Gain -5,5 dB Q 4,20\n\
             Filter 2: ON PK Fc 1,000.5 Hz Gain 2.0dB Q 1.41\n\
             Filter 3: ON PK Fc 12,500 Hz Gain 1 dB Q 1\n\
             Filter 4: ON Modal Fc 63,500 Hz Gain -1 dB Q 1\n",
        );
        assert_eq!(parsed.preamp_db, -3.5);
        assert_eq!(parsed.skipped, 0);
        let first = &parsed.bands[0];
        assert_eq!((first.frequency, first.gain_db, first.q), (63.5, -5.5, 4.2));
        assert_eq!(
            (parsed.bands[1].frequency, parsed.bands[1].gain_db),
            (1_000.5, 2.0)
        );
        assert_eq!(parsed.bands[2].frequency, 12_500.0);
        assert_eq!(parsed.bands[3].frequency, 63.5);
        assert_eq!(parsed.bands[3].kind, EqFilterKind::Peak);
    }

    #[test]
    fn preamp_lines_add_up() {
        assert_eq!(parse("Preamp: -3 dB\nPreamp: -2 dB\n").preamp_db, -5.0);
    }

    #[test]
    fn counts_what_it_leaves_out() {
        let parsed = parse(
            "Preamp: -2 dB\n\
             Filter 1: ON PK Fc 100 Hz Gain x dB Q 1\n\
             Filter 2: ON None\n\
             Include: other.txt\n\
             Channel: L\n\
             Filter 3: ON PK Fc 200 Hz Gain 1 dB Q 1\n\
             Channel: all\n\
             Filter 4: ON PK Fc 300 Hz Gain 1 dB Q 1\n",
        );
        assert_eq!(parsed.bands.len(), 1);
        assert_eq!(parsed.bands[0].frequency, 300.0);
        assert_eq!(parsed.skipped, 3);
    }

    #[test]
    fn only_the_first_device_is_imported() {
        let parsed = parse(
            "Preamp: -1 dB\n\
             Device: Headphones\n\
             Preamp: -6 dB\n\
             Filter 1: ON PK Fc 100 Hz Gain 1 dB Q 1\n\
             Device: Speakers\n\
             Channel: L\n\
             Preamp: -4 dB\n\
             Filter 2: ON PK Fc 200 Hz Gain 1 dB Q 1\n\
             Device: all\n\
             Filter 3: ON PK Fc 300 Hz Gain 1 dB Q 1\n",
        );
        let kept: Vec<f32> = parsed.bands.iter().map(|band| band.frequency).collect();
        assert_eq!(kept, [100.0, 300.0]);
        assert_eq!((parsed.preamp_db, parsed.skipped), (-7.0, 2));
    }

    #[test]
    fn filters_that_are_off_make_room_for_those_that_are_on() {
        let line =
            |state: &str, hz: usize| format!("Filter: {state} PK Fc {hz} Hz Gain 1 dB Q 1\n");
        let text: String = (0..14)
            .map(|n| line("OFF", 100 + n))
            .chain((0..17).map(|n| line("ON", 1_000 + n)))
            .collect();
        let parsed = parse(&text);
        assert_eq!(parsed.bands.len(), 17);
        assert!(parsed.bands.iter().all(|band| band.enabled));
        assert_eq!(parsed.skipped, 0);

        let text: String = (0..22).map(|n| line("ON", 1_000 + n)).collect();
        let parsed = parse(&text);
        assert_eq!((parsed.bands.len(), parsed.skipped), (20, 2));
    }

    #[test]
    fn a_filter_without_a_q_is_as_wide_as_equalizer_apo_plays_it() {
        let parsed = parse("Filter 1: ON NO Fc 50 Hz\nFilter 2: ON BP Fc 1000 Hz\n");
        assert_eq!(parsed.bands[0].q, 24.0);
        assert_eq!(parsed.bands[1].q, TONE_SHELF_Q);
    }

    #[test]
    fn a_shelf_slope_sets_its_q() {
        let parsed = parse(
            "Filter 1: ON LSC 12 dB Fc 100 Hz Gain 6 dB\n\
             Filter 2: ON LS 6dB Fc 100 Hz Gain 6 dB\n",
        );
        assert!((parsed.bands[0].q - TONE_SHELF_Q).abs() < 1e-3);
        assert!(parsed.bands[1].q < 0.6, "{}", parsed.bands[1].q);
    }

    #[test]
    fn a_plain_shelf_with_a_slope_or_q_is_given_by_its_corner() {
        let parsed = parse(
            "Filter 1: ON LS 6dB Fc 100 Hz Gain 6 dB\n\
             Filter 2: ON HS 6dB Fc 1000 Hz Gain -6 dB\n\
             Filter 3: ON LS Fc 100 Hz Gain 12 dB Q 0.7071\n\
             Filter 4: ON LSC 6dB Fc 100 Hz Gain 6 dB\n\
             Filter 5: ON LS Fc 100 Hz Gain 6 dB\n",
        );
        let centers: Vec<f32> = parsed
            .bands
            .iter()
            .map(|band| band.frequency.round())
            .collect();
        assert_eq!(centers, [141.0, 708.0, 141.0, 100.0, 100.0]);
    }

    #[test]
    fn exports_and_reimports_equalizer_apo_round_trip() {
        let settings = EqualizerSettings {
            enabled: true,
            parametric_mode: true,
            auto_preamp: false,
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
    fn a_full_curve_with_tone_shelves_comes_back_whole() {
        let band = |n: usize| ParametricBand {
            enabled: n != 3,
            frequency: 100.0 * (n + 1) as f32,
            gain_db: -1.0,
            ..Default::default()
        };
        for (bass_db, treble_db) in [(2.0, 0.0), (0.0, -3.0), (2.0, -3.0), (0.0, 0.0)] {
            let settings = EqualizerSettings {
                parametric_mode: true,
                parametric_bands: (0..EQ_MAX_PARAMETRIC_BANDS).map(band).collect(),
                bass_db,
                treble_db,
                ..Default::default()
            };
            let parsed = parse(&export_equalizer_apo(&settings));
            assert_eq!(parsed.bands, settings.parametric_bands);
            assert_eq!((parsed.bass_db, parsed.treble_db), (bass_db, treble_db));
            assert_eq!(parsed.skipped, 0);
        }
    }

    #[test]
    fn shelves_that_fit_stay_in_the_curve() {
        let parsed = parse("Filter 1: ON LSC Fc 105.0 Hz Gain 2.00 dB Q 0.707\n");
        assert_eq!((parsed.bands.len(), parsed.bass_db), (1, 0.0));
    }

    #[test]
    fn the_peak_of_a_steep_or_high_shelf_is_found() {
        for (kind, frequency, q, peak) in [
            (EqFilterKind::HighShelf, 19_000.0, 0.7, 12.0),
            (EqFilterKind::LowShelf, 100.0, 8.0, 27.6),
        ] {
            let stage = biquad_coefficients(48_000, kind, frequency, 12.0, q);
            let found = peak_boost_db(&[stage], 48_000, &[]);
            assert!((found - peak).abs() < 0.2, "{kind:?}: {found} of {peak}");
        }
    }

    #[test]
    fn an_exported_file_carries_the_automatic_headroom() {
        let settings = EqualizerSettings {
            enabled: true,
            bass_db: 6.0,
            ..Default::default()
        };
        let exported = parse(&export_equalizer_apo(&settings));
        assert!(
            (exported.preamp_db + 6.0).abs() < 0.1,
            "{}",
            exported.preamp_db
        );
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
