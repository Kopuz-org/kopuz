use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;

use config::{ChannelMode, EqualizerSettings};

use super::{
    AudioMeter, Blend, GainRamp, Retired, RtCmd, RtSession, RtState, apply_gain, equal_power,
    soft_limit,
};
use crate::engine::mix::MixStart;

fn unity_state() -> (mpsc::Sender<RtCmd>, mpsc::Receiver<Retired>, RtState) {
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (retire_tx, retire_rx) = mpsc::channel();
    let state = RtState::new(
        cmd_rx,
        retire_tx,
        Arc::new(AtomicU32::new(1.0_f32.to_bits())),
        Arc::new(AtomicBool::new(false)),
        2,
        80,
        EqualizerSettings::default(),
        ChannelMode::Stereo,
        AudioMeter::new(),
    );
    (cmd_tx, retire_rx, state)
}

/// A finished ring holding `len` copies of `value`.
fn filled(value: f32, len: usize) -> RtSession {
    let (mut producer, consumer) = rtrb::RingBuffer::new(len);
    for _ in 0..len {
        producer.push(value).unwrap();
    }
    RtSession {
        consumer,
        played: Arc::new(AtomicU64::new(0)),
        gain: Arc::new(AtomicU32::new(1.0_f32.to_bits())),
        applied_gain: GainRamp::new(1.0),
        eof: Arc::new(AtomicBool::new(true)),
        starved: Arc::new(AtomicBool::new(false)),
        quiet: Arc::new(AtomicU64::new(0)),
        loud_blocks: Arc::new(AtomicU64::new(0)),
    }
}

fn overlay(cmd_tx: &mpsc::Sender<RtCmd>, outgoing: RtSession, incoming: RtSession) -> MixStart {
    let start = MixStart::pending();
    cmd_tx
        .send(RtCmd::Swap {
            session: outgoing,
            fade: None,
        })
        .unwrap();
    cmd_tx
        .send(RtCmd::Swap {
            session: incoming,
            fade: Some(Blend::Overlay {
                start: start.clone(),
                generation: 7,
            }),
        })
        .unwrap();
    start
}

#[test]
fn ducking_keeps_draining_and_restores_the_latest_volume() {
    let (tx, _retired, mut state) = unity_state();
    tx.send(RtCmd::Swap {
        session: filled(1.0, 48),
        fade: None,
    })
    .unwrap();
    let mut samples = [0.0; 16];
    state.process_with_focus(&mut samples, true);
    assert!(samples[0] > samples[15] && samples[0] < 1.0);
    assert!((samples[15] - 0.2).abs() < 1e-6);
    state.volume.store(0.5_f32.to_bits(), Ordering::Relaxed);
    state.process_with_focus(&mut samples, true);
    assert!((samples[15] - 0.1).abs() < 1e-6);
    state.process_with_focus(&mut samples, false);
    assert!((samples[15] - 0.5).abs() < 1e-6);
}

#[test]
fn an_overlay_starts_the_incoming_deck_mid_block_on_the_mix_start() {
    let (cmd_tx, retire_rx, mut state) = unity_state();
    let start = overlay(&cmd_tx, filled(1.0, 8), filled(0.5, 8));
    start.set(4);

    let mut samples = [0.0; 16];
    state.process(&mut samples);

    let both = soft_limit(1.5);
    assert_eq!(
        samples,
        [
            1.0, 1.0, 1.0, 1.0, both, both, both, both, 0.5, 0.5, 0.5, 0.5, 0.0, 0.0, 0.0, 0.0,
        ]
    );
    assert!(matches!(
        retire_rx.try_recv(),
        Ok(Retired::FadeComplete(_, 7))
    ));
}

#[test]
fn an_overlay_limits_the_sum_of_both_decks() {
    let (cmd_tx, _retire_rx, mut state) = unity_state();
    let start = overlay(&cmd_tx, filled(1.0, 8), filled(0.5, 8));
    start.set(0);

    let mut samples = [0.0; 8];
    state.process(&mut samples);

    assert_eq!(samples, [soft_limit(1.5); 8]);
    assert!(samples.iter().all(|sample| *sample <= 1.0), "{samples:?}");
}

#[test]
fn an_overlay_leaves_the_tail_of_one_deck_unlimited() {
    let (cmd_tx, _retire_rx, mut state) = unity_state();
    // A ends one frame into the callback; B carries on loud.
    let start = overlay(&cmd_tx, filled(0.5, 2), filled(0.99, 8));
    start.set(0);

    let mut samples = [0.0; 8];
    state.process(&mut samples);

    let mut expected = [0.99; 8];
    expected[..2].fill(soft_limit(0.5 + 0.99));
    assert_eq!(samples, expected);
}

#[test]
fn an_overlay_holds_the_incoming_deck_while_the_start_is_pending() {
    let (cmd_tx, _retire_rx, mut state) = unity_state();
    let outgoing = filled(1.0, 16);
    outgoing.eof.store(false, Ordering::Relaxed);
    let incoming = filled(0.5, 8);
    let incoming_played = incoming.played.clone();
    overlay(&cmd_tx, outgoing, incoming);

    let mut samples = [0.0; 8];
    state.process(&mut samples);

    assert_eq!(samples, [1.0; 8]);
    assert_eq!(incoming_played.load(Ordering::Relaxed), 0);
}

#[test]
fn a_dry_incoming_deck_holds_the_outgoing_one_at_the_mix_start() {
    let (cmd_tx, _retire_rx, mut state) = unity_state();
    let outgoing = filled(1.0, 16);
    outgoing.eof.store(false, Ordering::Relaxed);
    let outgoing_played = outgoing.played.clone();
    let (mut producer, consumer) = rtrb::RingBuffer::new(16);
    let mut incoming = filled(0.5, 0);
    incoming.consumer = consumer;
    incoming.eof.store(false, Ordering::Relaxed);
    let start = overlay(&cmd_tx, outgoing, incoming);
    start.set(4);

    let mut samples = [0.0; 8];
    state.process(&mut samples);
    assert_eq!(samples, [1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
    assert_eq!(outgoing_played.load(Ordering::Relaxed), 4);

    for _ in 0..4 {
        producer.push(0.5).unwrap();
    }
    state.process(&mut samples);
    assert_eq!(
        samples[..4],
        [soft_limit(1.5); 4],
        "the decks meet on the mix start"
    );
}

#[test]
fn an_outgoing_deck_that_ends_early_lets_the_incoming_one_in() {
    let (cmd_tx, retire_rx, mut state) = unity_state();
    overlay(&cmd_tx, filled(1.0, 4), filled(0.5, 4));

    let mut samples = [0.0; 10];
    state.process(&mut samples);

    assert_eq!(samples, [1.0, 1.0, 1.0, 1.0, 0.5, 0.5, 0.5, 0.5, 0.0, 0.0]);
    assert!(matches!(
        retire_rx.try_recv(),
        Ok(Retired::FadeComplete(_, 7))
    ));
}

#[test]
fn gapless_switch_preserves_each_tracks_gain_ramp() {
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (retire_tx, retire_rx) = mpsc::channel();
    let mut state = RtState::new(
        cmd_rx,
        retire_tx,
        Arc::new(AtomicU32::new(1.0_f32.to_bits())),
        Arc::new(AtomicBool::new(false)),
        2,
        80,
        EqualizerSettings::default(),
        ChannelMode::Stereo,
        AudioMeter::new(),
    );
    let session = |initial: f32, target: f32| {
        let (mut producer, consumer) = rtrb::RingBuffer::new(8);
        for _ in 0..8 {
            producer.push(1.0).unwrap();
        }
        RtSession {
            consumer,
            played: Arc::new(AtomicU64::new(0)),
            gain: Arc::new(AtomicU32::new(target.to_bits())),
            applied_gain: GainRamp::new(initial),
            eof: Arc::new(AtomicBool::new(true)),
            starved: Arc::new(AtomicBool::new(false)),
            quiet: Arc::new(AtomicU64::new(0)),
            loud_blocks: Arc::new(AtomicU64::new(0)),
        }
    };
    let outgoing = session(1.0, 0.5);
    let incoming = session(0.25, 0.75);
    let outgoing_played = outgoing.played.clone();
    let incoming_played = incoming.played.clone();
    cmd_tx
        .send(RtCmd::Swap {
            session: outgoing,
            fade: None,
        })
        .unwrap();
    cmd_tx
        .send(RtCmd::Queue {
            session: incoming,
            id: 2,
        })
        .unwrap();

    let mut samples = [0.0; 16];
    state.process(&mut samples);

    assert_eq!(
        samples,
        [
            0.875, 0.875, 0.75, 0.75, 0.625, 0.625, 0.5, 0.5, 0.375, 0.375, 0.5, 0.5, 0.625, 0.625,
            0.75, 0.75,
        ]
    );
    assert_eq!(outgoing_played.load(Ordering::Relaxed), 8);
    assert_eq!(incoming_played.load(Ordering::Relaxed), 8);
    assert!(matches!(retire_rx.try_recv(), Ok(Retired::Advanced(_, 2))));
}

#[test]
fn a_ring_that_runs_dry_before_its_end_is_starved() {
    for (eof, starved) in [(false, true), (true, false)] {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (retire_tx, _retire_rx) = mpsc::channel();
        let mut state = RtState::new(
            cmd_rx,
            retire_tx,
            Arc::new(AtomicU32::new(1.0_f32.to_bits())),
            Arc::new(AtomicBool::new(false)),
            2,
            80,
            EqualizerSettings::default(),
            ChannelMode::Stereo,
            AudioMeter::new(),
        );
        let (mut producer, consumer) = rtrb::RingBuffer::new(8);
        for _ in 0..4 {
            producer.push(1.0).unwrap();
        }
        let flag = Arc::new(AtomicBool::new(false));
        cmd_tx
            .send(RtCmd::Swap {
                session: RtSession {
                    consumer,
                    played: Arc::new(AtomicU64::new(0)),
                    gain: Arc::new(AtomicU32::new(1.0_f32.to_bits())),
                    applied_gain: GainRamp::new(1.0),
                    eof: Arc::new(AtomicBool::new(eof)),
                    starved: flag.clone(),
                    quiet: Arc::new(AtomicU64::new(0)),
                    loud_blocks: Arc::new(AtomicU64::new(0)),
                },
                fade: None,
            })
            .unwrap();

        state.process(&mut [0.0; 4]);
        assert!(!flag.load(Ordering::Relaxed), "a full block is no underrun");
        state.process(&mut [0.0; 4]);
        assert_eq!(flag.load(Ordering::Relaxed), starved, "eof {eof}");
    }
}

#[test]
fn a_gain_change_ramps_instead_of_stepping() {
    let mut ramp = GainRamp::new(1.0);
    let mut samples = [1.0_f32; 8];
    ramp.apply(&mut samples, 0.5, 2, 4.0);
    assert_eq!(samples, [0.875, 0.875, 0.75, 0.75, 0.625, 0.625, 0.5, 0.5]);

    let mut settled = [1.0_f32; 4];
    ramp.apply(&mut settled, 0.5, 2, 4.0);
    assert_eq!(settled, [0.5; 4]);
}

#[test]
fn unity_gain_leaves_samples_untouched() {
    let mut ramp = GainRamp::new(1.0);
    let mut samples = [0.25_f32, -0.75, 0.999, -1.0];
    let original = samples;
    ramp.apply(&mut samples, 1.0, 2, 4.0);
    assert_eq!(samples, original);
}

#[test]
fn a_boost_never_pushes_past_full_scale() {
    let mut samples = [0.5, -0.5, 0.95, -0.95, 1.0];
    apply_gain(&mut samples, 4.0);
    assert!(samples.iter().all(|s| s.abs() <= 1.0));
    assert!(samples[0] > 0.9 && samples[1] < -0.9);
}

#[test]
fn the_limiter_leaves_quiet_samples_alone() {
    assert_eq!(soft_limit(0.3), 0.3);
    assert_eq!(soft_limit(-0.9), -0.9);
}

#[test]
fn an_equal_power_fade_keeps_the_power_through_the_middle() {
    for progress in [0.0, 0.25, 0.5, 0.75, 1.0] {
        let (incoming, outgoing) = equal_power(progress);
        assert!((incoming * incoming + outgoing * outgoing - 1.0).abs() < 1e-6);
    }
    assert_eq!(equal_power(0.0), (0.0, 1.0));
    let (incoming, outgoing) = equal_power(1.0);
    assert!((incoming - 1.0).abs() < 1e-6 && outgoing.abs() < 1e-6);
}

#[test]
fn a_crossfade_of_two_loud_tracks_stays_within_full_scale() {
    const FRAMES: usize = 100;
    let loud = || {
        let (mut producer, consumer) = rtrb::RingBuffer::new(FRAMES * 2);
        for _ in 0..FRAMES * 2 {
            producer.push(0.95).unwrap();
        }
        RtSession {
            consumer,
            played: Arc::new(AtomicU64::new(0)),
            gain: Arc::new(AtomicU32::new(1.0_f32.to_bits())),
            applied_gain: GainRamp::new(1.0),
            eof: Arc::new(AtomicBool::new(true)),
            starved: Arc::new(AtomicBool::new(false)),
            quiet: Arc::new(AtomicU64::new(0)),
            loud_blocks: Arc::new(AtomicU64::new(0)),
        }
    };
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (retire_tx, _retire_rx) = mpsc::channel();
    let mut state = RtState::new(
        cmd_rx,
        retire_tx,
        Arc::new(AtomicU32::new(1.0_f32.to_bits())),
        Arc::new(AtomicBool::new(false)),
        2,
        44_100,
        EqualizerSettings::default(),
        ChannelMode::Stereo,
        AudioMeter::new(),
    );
    cmd_tx
        .send(RtCmd::Swap {
            session: loud(),
            fade: None,
        })
        .unwrap();
    cmd_tx
        .send(RtCmd::Swap {
            session: loud(),
            fade: Some(Blend::Crossfade {
                frames: FRAMES as u64,
                generation: 1,
            }),
        })
        .unwrap();

    let mut out = [0.0; FRAMES * 2];
    state.process(&mut out);

    let peak = out.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
    assert!(peak <= 1.0, "peak {peak}");
}
