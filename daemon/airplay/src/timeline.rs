//! The engine audio this sender has taken and the receiver has not played yet, counted in
//! frames of the sender's RTP clock. A frame sent at `f` is heard once the clock reaches
//! `f + LATENCY`; everything a pause, a cancelled gapless handoff or a move has to put back
//! or account for is here.

use std::collections::VecDeque;

use crate::rtp::{CHANNELS, FRAMES};

/// How far ahead of the receiver's clock audio is sent, in frames: what it buffers against
/// late or lost packets, and so how long after the engine hands audio over it is heard.
pub(crate) const LATENCY: u32 = 66_150;

/// The newest frame the receiver has started playing when the clock is at `now`.
pub(crate) fn heard(now: u64) -> u64 {
    now.saturating_sub(u64::from(LATENCY))
}

/// One packet's audio as the engine handed it over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Packet {
    pub samples: Vec<i16>,
    /// Frames of engine audio from its start; the rest is silence.
    pub audio: usize,
    /// A gapless successor's token, and the frame in this packet its audio starts at.
    pub successor: Option<(u64, usize)>,
}

impl Packet {
    fn carries(&self, token: u64) -> bool {
        self.successor.is_some_and(|(held, _)| held == token)
    }

    /// Frames of audio from before `token`'s.
    fn before(&self, token: u64) -> usize {
        match self.successor {
            Some((held, at)) if held == token => at.min(self.audio),
            _ => self.audio,
        }
    }

    /// What is left once `token`'s audio is cut off; `None` when that is no audio at all.
    fn without(mut self, token: u64) -> Option<Self> {
        if let Some((held, at)) = self.successor
            && held == token
        {
            self.samples[at * CHANNELS..].fill(0);
            self.audio = self.audio.min(at);
            self.successor = None;
        }
        (self.audio > 0).then_some(self)
    }
}

/// Engine audio for the next packet, gathered over more than one callback when a gapless
/// successor is awaited, so no silence is sent between two tracks.
pub(crate) struct Partial {
    pub buffer: Vec<f32>,
    /// Interleaved samples filled.
    pub filled: usize,
    pub successor: Option<(u64, usize)>,
    /// Ticks spent waiting for the rest.
    pub waited: u32,
}

impl Default for Partial {
    fn default() -> Self {
        Self {
            buffer: vec![0.0; FRAMES * CHANNELS],
            filled: 0,
            successor: None,
            waited: 0,
        }
    }
}

impl Partial {
    pub(crate) fn room(&self) -> usize {
        self.buffer.len() - self.filled
    }

    /// Appends what one callback handed over; `successor` is its `gapless_pcm`.
    pub(crate) fn append(&mut self, samples: &[f32], successor: Option<u64>) {
        let len = samples.len().min(self.room());
        let aligned = len - (len % CHANNELS);
        let samples = &samples[..aligned];
        if let Some(token) = successor
            && !samples.is_empty()
            && self.successor.is_none()
        {
            self.successor = Some((token, self.filled / CHANNELS));
        }
        self.buffer[self.filled..self.filled + samples.len()].copy_from_slice(samples);
        self.filled += samples.len();
    }

    pub(crate) fn is_full(&self) -> bool {
        self.room() == 0
    }

    fn frames(&self) -> usize {
        self.filled / CHANNELS
    }

    fn before(&self, token: u64) -> usize {
        match self.successor {
            Some((held, at)) if held == token => at,
            _ => self.frames(),
        }
    }

    fn without(&mut self, token: u64) {
        if let Some((held, at)) = self.successor
            && held == token
        {
            self.filled = at * CHANNELS;
            self.successor = None;
        }
    }

    fn clear(&mut self) {
        self.filled = 0;
        self.successor = None;
        self.waited = 0;
    }

    /// The packet, padded with silence, leaving this empty.
    pub(crate) fn take(&mut self) -> Packet {
        let samples = self.buffer[..self.filled]
            .iter()
            .map(|sample| (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)
            .chain(std::iter::repeat(0))
            .take(self.buffer.len())
            .collect();
        let packet = Packet {
            samples,
            audio: self.frames(),
            successor: self.successor,
        };
        self.clear();
        packet
    }
}

struct Sent {
    frame: u64,
    packet: Packet,
}

/// A gapless successor the engine moved on to and the frame its audio starts at, once sent.
struct Handoff {
    token: u64,
    incoming: Option<u64>,
}

#[derive(Default)]
pub(crate) struct Timeline {
    /// Sent and not yet started at the receiver, oldest first.
    sent: VecDeque<Sent>,
    /// What a pause or a cancelled handoff took back from the receiver, to send first, in order.
    held: VecDeque<Packet>,
    pub partial: Partial,
    /// Where the last engine audio sent ends.
    audio_end: u64,
    handoff: Option<Handoff>,
    audible: Option<u64>,
}

impl Timeline {
    fn unheard(&self, now: u64) -> impl Iterator<Item = &Packet> {
        let heard = heard(now);
        self.sent
            .iter()
            .filter(move |sent| sent.frame >= heard)
            .map(|sent| &sent.packet)
            .chain(&self.held)
    }

    pub(crate) fn prune(&mut self, now: u64) {
        let heard = heard(now);
        while self.sent.front().is_some_and(|sent| sent.frame < heard) {
            self.sent.pop_front();
        }
    }

    pub(crate) fn send(&mut self, frame: u64, packet: Packet) {
        if let Some((token, at)) = packet.successor
            && let Some(handoff) = &mut self.handoff
            && handoff.token == token
        {
            handoff.incoming.get_or_insert(frame + at as u64);
        }
        if packet.audio > 0 {
            self.audio_end = frame + packet.audio as u64;
        }
        self.sent.push_back(Sent { frame, packet });
    }

    pub(crate) fn holds(&self) -> bool {
        !self.held.is_empty()
    }

    pub(crate) fn take_held(&mut self) -> Option<Packet> {
        self.held.pop_front()
    }

    /// The receiver drops what it has not started; that goes back in front of what it
    /// already held, in order, and is sent again on resume.
    pub(crate) fn pause(&mut self, now: u64) {
        self.prune(now);
        let mut held: VecDeque<Packet> = self
            .sent
            .drain(..)
            .map(|sent| sent.packet)
            .filter(|packet| packet.audio > 0)
            .collect();
        held.append(&mut self.held);
        self.held = held;
        if let Some(handoff) = &mut self.handoff
            && handoff.incoming.is_some_and(|at| at >= heard(now))
        {
            handoff.incoming = None;
        }
    }

    /// Forgets everything: a seek, or a stream closed or replaced.
    pub(crate) fn flush(&mut self) {
        self.sent.clear();
        self.held.clear();
        self.partial.clear();
        self.audio_end = 0;
        self.handoff = None;
        self.audible = None;
    }

    /// The engine reached the end of the outgoing track, with `token` next.
    pub(crate) fn boundary(&mut self, token: u64) {
        if self
            .handoff
            .as_ref()
            .is_none_or(|handoff| handoff.token != token)
        {
            self.handoff = Some(Handoff {
                token,
                incoming: None,
            });
        }
    }

    /// The engine took `token`'s handoff back. Its audio goes; what the receiver had not
    /// played of the outgoing track is held to be sent again. True when the receiver has to
    /// be flushed for that.
    pub(crate) fn cancel(&mut self, token: u64, now: u64) -> bool {
        if self
            .handoff
            .as_ref()
            .is_some_and(|handoff| handoff.token == token)
        {
            self.handoff = None;
        }
        if self.audible == Some(token) {
            self.audible = None;
        }
        self.partial.without(token);
        self.prune(now);
        if !self.unheard(now).any(|packet| packet.carries(token)) {
            return false;
        }
        let sent = self.sent.drain(..).map(|sent| sent.packet);
        let held = std::mem::take(&mut self.held);
        self.held = sent
            .chain(held)
            .filter_map(|packet| packet.without(token))
            .collect();
        self.audio_end = 0;
        true
    }

    /// The successor whose first frame the receiver just started playing, once.
    pub(crate) fn newly_audible(&mut self, now: u64) -> Option<u64> {
        let handoff = self.handoff.as_ref()?;
        let token = handoff.token;
        if handoff.incoming.is_none_or(|at| heard(now) < at) {
            return None;
        }
        self.handoff = None;
        self.audible = Some(token);
        Some(token)
    }

    pub(crate) fn audible(&self) -> Option<u64> {
        self.audible
    }

    /// Frames of the outgoing track the listener has yet to hear while a handoff is pending.
    pub(crate) fn tail(&self, now: u64) -> Option<u64> {
        let token = self.handoff.as_ref()?.token;
        let frames: usize = self.unheard(now).map(|packet| packet.before(token)).sum();
        Some((frames + self.partial.before(token)) as u64)
    }

    /// Frames of engine audio taken and not heard yet.
    pub(crate) fn unheard_frames(&self, now: u64) -> u64 {
        let frames: usize = self.unheard(now).map(|packet| packet.audio).sum();
        (frames + self.partial.frames()) as u64
    }

    /// Whether the listener has heard the last engine audio taken.
    pub(crate) fn drained(&self, now: u64) -> bool {
        self.partial.filled == 0
            && self.held.iter().all(|packet| packet.audio == 0)
            && heard(now) >= self.audio_end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LATE: u64 = LATENCY as u64;

    /// A packet of engine audio whose every sample is `number`.
    fn numbered(number: i16, successor: Option<u64>) -> Packet {
        Packet {
            samples: vec![number; FRAMES * CHANNELS],
            audio: FRAMES,
            successor: successor.map(|token| (token, 0)),
        }
    }

    fn at(packet: u64) -> u64 {
        packet * FRAMES as u64
    }

    #[test]
    fn a_second_pause_during_replay_keeps_the_order() {
        let mut timeline = Timeline::default();
        for number in 0..10 {
            timeline.send(at(number as u64), numbered(number, None));
        }
        // Packets 0 and 1 are being heard; 2 to 9 come back.
        timeline.pause(LATE + at(2));
        let replayed: Vec<Packet> = (0..3).filter_map(|_| timeline.take_held()).collect();
        assert_eq!(replayed, [2, 3, 4].map(|number| numbered(number, None)));
        let resumed = 100;
        for (offset, packet) in replayed.into_iter().enumerate() {
            timeline.send(at(resumed + offset as u64), packet);
        }
        // Paused again before any replayed packet is heard.
        timeline.pause(LATE + at(resumed));

        let held: Vec<i16> = std::iter::from_fn(|| timeline.take_held())
            .map(|packet| packet.samples[0])
            .collect();
        assert_eq!(held, [2, 3, 4, 5, 6, 7, 8, 9]);
    }

    #[test]
    fn eof_audio_held_over_a_pause_is_not_drained_until_heard_again() {
        let mut timeline = Timeline::default();
        timeline.send(0, numbered(1, None));
        let mut last = numbered(2, None);
        last.audio = 100;
        timeline.send(at(1), last);
        assert!(!timeline.drained(LATE));
        timeline.pause(LATE);
        assert!(!timeline.drained(LATE + at(500)), "paused with audio held");

        let resumed = 1_000;
        for offset in 0..2 {
            let packet = timeline.take_held().expect("held audio");
            timeline.send(at(resumed + offset), packet);
        }
        assert!(!timeline.drained(LATE + at(resumed + 1)));
        assert!(timeline.drained(LATE + at(resumed + 1) + 100));
    }

    #[test]
    fn a_successor_is_audible_once_its_first_frame_is_heard() {
        let mut timeline = Timeline::default();
        timeline.send(0, numbered(1, None));
        timeline.boundary(7);
        assert_eq!(timeline.tail(0), Some(FRAMES as u64));
        let mut straddling = numbered(2, Some(7));
        straddling.successor = Some((7, 100));
        timeline.send(at(1), straddling);
        assert_eq!(timeline.tail(0), Some(FRAMES as u64 + 100));

        assert_eq!(timeline.newly_audible(LATE + at(1) + 99), None);
        assert_eq!(timeline.newly_audible(LATE + at(1) + 100), Some(7));
        assert_eq!(timeline.newly_audible(LATE + at(1) + 101), None, "once");
        assert_eq!(timeline.audible(), Some(7));
        assert_eq!(timeline.tail(LATE + at(2)), None);
    }

    #[test]
    fn a_successor_held_over_a_pause_is_audible_only_after_the_resume_plays_it() {
        let mut timeline = Timeline::default();
        timeline.send(0, numbered(1, None));
        timeline.boundary(7);
        timeline.send(at(1), numbered(2, Some(7)));
        timeline.pause(LATE);
        assert_eq!(timeline.newly_audible(LATE + at(50)), None);
        assert_eq!(timeline.tail(LATE + at(50)), Some(FRAMES as u64));

        let resumed = 100;
        for offset in 0..2 {
            let packet = timeline.take_held().expect("held");
            timeline.send(at(resumed + offset), packet);
        }
        assert_eq!(timeline.newly_audible(LATE + at(resumed)), None);
        assert_eq!(timeline.newly_audible(LATE + at(resumed + 1)), Some(7));
    }

    #[test]
    fn pruning_during_playback_bounds_sent_history_and_keeps_handoff() {
        let mut timeline = Timeline::default();
        timeline.boundary(9);
        for number in 0..400u64 {
            let successor = (number == 200).then_some(9);
            timeline.send(at(number), numbered(number as i16, successor));
            timeline.prune(at(number));
        }
        assert!(
            timeline.sent.len() <= (LATE / FRAMES as u64) as usize + 2,
            "sent queue grew unbounded: {}",
            timeline.sent.len()
        );
        // Packet 200 was already pruned before its audio reached the listener if
        // LATE < at(200), yet the recorded handoff timestamp still fires cleanly.
        assert_eq!(timeline.newly_audible(LATE + at(200)), Some(9));
    }

    #[test]
    fn cancelling_a_handoff_keeps_the_unheard_tail_and_drops_the_successor() {
        let mut timeline = Timeline::default();
        for number in 0..4 {
            timeline.send(at(number as u64), numbered(number, None));
        }
        timeline.boundary(7);
        let mut straddling = numbered(4, None);
        straddling.successor = Some((7, 200));
        timeline.send(at(4), straddling);
        for number in 5..8 {
            timeline.send(at(number as u64), numbered(number, Some(7)));
        }
        timeline.partial.append(&[0.5; 8], Some(7));

        assert!(
            timeline.cancel(7, LATE + at(2)),
            "the receiver holds the successor"
        );
        assert_eq!(timeline.tail(LATE + at(2)), None);
        assert_eq!(timeline.partial.filled, 0);
        let held: Vec<Packet> = std::iter::from_fn(|| timeline.take_held()).collect();
        assert_eq!(
            held.iter()
                .map(|packet| packet.samples[0])
                .collect::<Vec<_>>(),
            [2, 3, 4]
        );
        let cut = &held[2];
        assert_eq!(cut.audio, 200);
        assert_eq!(cut.successor, None);
        assert!(
            cut.samples[200 * CHANNELS..]
                .iter()
                .all(|sample| *sample == 0)
        );
        assert!(
            cut.samples[..200 * CHANNELS]
                .iter()
                .all(|sample| *sample == 4)
        );
    }

    #[test]
    fn cancelling_before_the_successor_is_sent_needs_no_flush() {
        let mut timeline = Timeline::default();
        timeline.send(0, numbered(1, None));
        timeline.boundary(7);
        assert!(!timeline.cancel(7, 0));
        assert_eq!(timeline.tail(0), None);
        assert_eq!(timeline.unheard_frames(0), FRAMES as u64);
    }

    #[test]
    fn unheard_audio_counts_what_was_sent_held_and_gathered() {
        let mut timeline = Timeline::default();
        for number in 0..4 {
            timeline.send(at(number as u64), numbered(number, None));
        }
        timeline.partial.append(&[0.5; 20], None);
        assert_eq!(timeline.unheard_frames(LATE + at(1)), at(3) + 10);
        timeline.pause(LATE + at(1));
        assert_eq!(timeline.unheard_frames(LATE + at(90)), at(3) + 10);
        timeline.flush();
        assert_eq!(timeline.unheard_frames(LATE + at(90)), 0);
        assert!(timeline.drained(LATE + at(90)));
    }

    #[test]
    fn partial_append_aligns_odd_sample_counts_to_whole_stereo_frames() {
        let mut partial = Partial::default();
        partial.append(&[0.25, -0.25, 0.5, -0.5, 0.99], None);
        assert_eq!(partial.filled, 4);
        assert_eq!(partial.frames(), 2);
        partial.append(&[0.75, -0.75], Some(42));
        assert_eq!(partial.filled, 6);
        assert_eq!(partial.successor, Some((42, 2)));
        let packet = partial.take();
        assert_eq!(packet.audio, 3);
        assert_eq!(
            packet.samples[4..6],
            [
                (0.75 * f32::from(i16::MAX)) as i16,
                (-0.75 * f32::from(i16::MAX)) as i16
            ]
        );
    }
}
