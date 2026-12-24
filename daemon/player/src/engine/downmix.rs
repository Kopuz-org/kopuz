//! Folds a surround layout down to stereo or mono.
//!
//! The coefficients are those of ITU-R BS.775: the fronts whole, the centre and
//! the surrounds at -3 dB, the LFE left out. They are then scaled so that all
//! channels at full scale at once still fit.

use std::f32::consts::FRAC_1_SQRT_2;

use symphonia::core::audio::{ChannelLabel, Channels, Position};

/// As many as a [`Position`] mask can name.
const MAX_CHANNELS: usize = 64;

const LEFT_FRONTS: Position = Position::FRONT_LEFT
    .union(Position::FRONT_LEFT_CENTER)
    .union(Position::FRONT_LEFT_WIDE);
const RIGHT_FRONTS: Position = Position::FRONT_RIGHT
    .union(Position::FRONT_RIGHT_CENTER)
    .union(Position::FRONT_RIGHT_WIDE);
const LEFT_SURROUNDS: Position = Position::REAR_LEFT
    .union(Position::SIDE_LEFT)
    .union(Position::TOP_FRONT_LEFT)
    .union(Position::TOP_SIDE_LEFT)
    .union(Position::TOP_REAR_LEFT)
    .union(Position::BOTTOM_FRONT_LEFT);
const RIGHT_SURROUNDS: Position = Position::REAR_RIGHT
    .union(Position::SIDE_RIGHT)
    .union(Position::TOP_FRONT_RIGHT)
    .union(Position::TOP_SIDE_RIGHT)
    .union(Position::TOP_REAR_RIGHT)
    .union(Position::BOTTOM_FRONT_RIGHT);
const LFES: Position = Position::LFE1.union(Position::LFE2);

/// What each source channel adds to the left and the right.
pub(super) struct Downmix {
    gains: [[f32; 2]; MAX_CHANNELS],
    channels: usize,
}

impl Downmix {
    /// `None` when there is nothing to fold, or the layout names no speakers.
    pub(super) fn new(layout: &Channels) -> Option<Self> {
        let channels = layout.count();
        if !(3..=MAX_CHANNELS).contains(&channels) {
            return None;
        }

        let mut gains = [[0.0; 2]; MAX_CHANNELS];
        if let Channels::Custom(labels) = layout {
            for (gain, label) in gains.iter_mut().zip(labels) {
                if let ChannelLabel::Positioned(speaker) = label {
                    *gain = speaker_gains(*speaker);
                }
            }
        } else {
            for (gain, speaker) in gains.iter_mut().zip(speakers(layout)?.iter()) {
                *gain = speaker_gains(speaker);
            }
        }

        let sum = |side: usize| gains.iter().map(|gain| gain[side]).sum::<f32>();
        let loudest = sum(0).max(sum(1));
        if loudest == 0.0 {
            return None;
        }
        for gain in gains.as_flattened_mut() {
            *gain /= loudest;
        }
        Some(Self { gains, channels })
    }

    /// Replaces `out` with `samples`, interleaved in the source layout, as
    /// frames of one or two channels.
    pub(super) fn process(&self, samples: &[f32], mono: bool, out: &mut Vec<f32>) {
        out.clear();
        out.reserve(samples.len() / self.channels * if mono { 1 } else { 2 });
        for frame in samples.chunks_exact(self.channels) {
            let (mut left, mut right) = (0.0, 0.0);
            for (sample, gain) in frame.iter().zip(&self.gains) {
                left += sample * gain[0];
                right += sample * gain[1];
            }
            if mono {
                out.push((left + right) * 0.5);
            } else {
                out.extend([left, right]);
            }
        }
    }
}

/// The speakers of `layout`, in the order the decoder interleaves them.
fn speakers(layout: &Channels) -> Option<Position> {
    let channels = layout.count();
    match layout {
        // A WAV without a channel mask is labelled with the first positions in
        // turn, which for five or seven channels leaves a surround without its pair.
        Channels::Positioned(positions)
            if !matches!(channels, 5 | 7)
                || Some(*positions) != Position::from_count(channels as u32) =>
        {
            Some(*positions)
        }
        Channels::Positioned(_) | Channels::Discrete(_) => usual_speakers(channels),
        _ => None,
    }
}

/// The layout a bare channel count stands for in FLAC and WAVE order.
fn usual_speakers(channels: usize) -> Option<Position> {
    let stereo = Position::FRONT_LEFT | Position::FRONT_RIGHT;
    let rears = Position::REAR_LEFT | Position::REAR_RIGHT;
    let sides = Position::SIDE_LEFT | Position::SIDE_RIGHT;
    let centre = Position::FRONT_CENTER;
    Some(match channels {
        3 => stereo | centre,
        4 => stereo | rears,
        5 => stereo | centre | rears,
        6 => stereo | centre | Position::LFE1 | rears,
        7 => stereo | centre | Position::LFE1 | Position::REAR_CENTER | sides,
        8 => stereo | centre | Position::LFE1 | rears | sides,
        _ => return None,
    })
}

fn speaker_gains(speaker: Position) -> [f32; 2] {
    if LEFT_FRONTS.contains(speaker) {
        [1.0, 0.0]
    } else if RIGHT_FRONTS.contains(speaker) {
        [0.0, 1.0]
    } else if speaker == Position::FRONT_CENTER {
        [FRAC_1_SQRT_2; 2]
    } else if LEFT_SURROUNDS.contains(speaker) {
        [FRAC_1_SQRT_2, 0.0]
    } else if RIGHT_SURROUNDS.contains(speaker) {
        [0.0, FRAC_1_SQRT_2]
    } else if LFES.contains(speaker) {
        [0.0; 2]
    } else {
        // A lone centre surround or height: -3 dB, shared by both sides.
        [0.5; 2]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: f32 = FRAC_1_SQRT_2;

    /// What each channel alone at full scale comes out as, before scaling.
    fn unscaled(layout: &Channels) -> Vec<[f32; 2]> {
        let downmix = Downmix::new(layout).expect("a surround layout");
        let channels = layout.count();
        let mut out = Vec::new();
        let raw: Vec<[f32; 2]> = (0..channels)
            .map(|channel| {
                let mut frame = vec![0.0; channels];
                frame[channel] = 1.0;
                downmix.process(&frame, false, &mut out);
                [out[0], out[1]]
            })
            .collect();
        let front = raw[0][0];
        raw.iter().map(|[l, r]| [l / front, r / front]).collect()
    }

    fn assert_gains(layout: &Channels, expected: &[[f32; 2]]) {
        let gains = unscaled(layout);
        assert_eq!(gains.len(), expected.len(), "{layout}");
        for (gain, expected) in gains.iter().zip(expected) {
            for side in 0..2 {
                assert!(
                    (gain[side] - expected[side]).abs() < 1e-6,
                    "{layout}: {gains:?}"
                );
            }
        }
    }

    const L: [f32; 2] = [1.0, 0.0];
    const R: [f32; 2] = [0.0, 1.0];
    const C: [f32; 2] = [S, S];
    const LFE: [f32; 2] = [0.0, 0.0];
    const LS: [f32; 2] = [S, 0.0];
    const RS: [f32; 2] = [0.0, S];
    const CS: [f32; 2] = [0.5, 0.5];

    #[test]
    fn a_bare_channel_count_is_folded_as_its_usual_layout() {
        for (count, expected) in [
            (3, &[L, R, C][..]),
            (4, &[L, R, LS, RS]),
            (5, &[L, R, C, LS, RS]),
            (6, &[L, R, C, LFE, LS, RS]),
            (7, &[L, R, C, LFE, CS, LS, RS]),
            (8, &[L, R, C, LFE, LS, RS, LS, RS]),
        ] {
            assert_gains(&Channels::Discrete(count), expected);
        }
        for count in [5, 7] {
            let unmasked = Position::from_count(count).expect("positions");
            assert_eq!(
                unscaled(&Channels::Positioned(unmasked)),
                unscaled(&Channels::Discrete(count as u16))
            );
        }
    }

    #[test]
    fn a_named_layout_is_folded_by_its_speakers() {
        let front = Position::FRONT_LEFT | Position::FRONT_RIGHT | Position::FRONT_CENTER;
        assert_gains(
            &Channels::Positioned(front | Position::REAR_CENTER),
            &[L, R, C, CS],
        );
        assert_gains(
            &Channels::Positioned(front | Position::SIDE_LEFT | Position::SIDE_RIGHT),
            &[L, R, C, LS, RS],
        );
        let labels = [
            Position::FRONT_LEFT,
            Position::REAR_RIGHT,
            Position::FRONT_CENTER,
        ];
        let custom = labels.map(ChannelLabel::Positioned);
        assert_gains(&Channels::Custom(Box::new(custom)), &[L, RS, C]);
    }

    #[test]
    fn every_channel_at_full_scale_reaches_full_scale_and_no_further() {
        let mut out = Vec::new();
        for count in 3..=8 {
            let downmix = Downmix::new(&Channels::Discrete(count)).expect("a surround layout");
            for mono in [false, true] {
                downmix.process(&vec![-1.0; usize::from(count)], mono, &mut out);
                assert_eq!(out.len(), if mono { 1 } else { 2 });
                assert!(
                    out.iter().all(|sample| (sample + 1.0).abs() < 1e-6),
                    "{count} channels: {out:?}"
                );
            }
        }
    }

    #[test]
    fn mono_stereo_and_unnamed_channels_are_left_alone() {
        for layout in [
            Channels::Discrete(1),
            Channels::Discrete(2),
            Channels::Discrete(12),
            Channels::Ambisonic(1),
        ] {
            assert!(Downmix::new(&layout).is_none(), "{layout}");
        }
    }
}
