//! Real-time audio callback state.
//!
//! The callback *owns* everything it mutates — consumers, fade state, the
//! equalizer's filter memory, channel mode, scratch buffers. Control messages
//! arrive over a lock-free mpsc drained with `try_recv` at block start; retired
//! ring halves are shipped back to the actor so no deallocation happens on the
//! audio thread. The only shared state is atomics: volume, paused, and the
//! per-ring played-sample counter the actor derives position and drain
//! completion from, plus each session's ReplayGain factor.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};

use config::{ChannelMode, EqualizerSettings};

use super::actor::ActorMsg;
use super::mix::MixStart;
use super::sink::CallbackOutput;
use crate::eq::Equalizer;
use crate::meter::{AudioMeter, MeterTap};

/// One playback session as the callback sees it: a ring to drain and the
/// counter that reports how much of it has actually reached the device.
pub(crate) struct RtSession {
    pub consumer: rtrb::Consumer<f32>,
    pub played: Arc<AtomicU64>,
    /// Linear ReplayGain factor for this session's track, as f32 bits. Shared
    /// with the actor, which rewrites it when the settings change, so a live
    /// preamp tweak is heard on the current track without a reload. Per session
    /// because a crossfade has two tracks in flight, each with its own gain.
    pub gain: Arc<AtomicU32>,
    /// An empty ring with this set is the end of the track, not an underrun.
    pub eof: Arc<AtomicBool>,
    /// Raised when a block wanted more than the ring held before the end; the actor clears it.
    pub starved: Arc<AtomicBool>,
    /// Samples read in a row under `SILENCE_PEAK`, before gain. The actor polls it.
    pub quiet: Arc<AtomicU64>,
    /// Blocks heard above `SILENCE_PEAK`. The actor tells a new silent run by
    /// this moving, since `quiet` may be back above zero by its next poll.
    pub loud_blocks: Arc<AtomicU64>,
    pub applied_gain: GainRamp,
}

impl RtSession {
    fn drained(&self) -> bool {
        // Read EOF first so a write before EOF cannot be mistaken for an empty ring.
        self.eof.load(Ordering::Acquire) && self.consumer.is_empty()
    }
}

/// A step change of gain mid-stream is an audible click.
const GAIN_RAMP_SECONDS: f32 = 0.05;

/// The gain the callback applies, walked towards the session's gain cell.
pub(crate) struct GainRamp {
    current: f32,
    target: f32,
    step: f32,
}

impl GainRamp {
    pub(crate) fn new(gain: f32) -> Self {
        let gain = if gain.is_finite() { gain } else { 1.0 };
        Self {
            current: gain,
            target: gain,
            step: 0.0,
        }
    }

    fn apply(&mut self, samples: &mut [f32], target: f32, channels: usize, ramp_frames: f32) {
        let target = if target.is_finite() { target } else { 1.0 };
        if target != self.target {
            self.target = target;
            self.step = (target - self.current).abs() / ramp_frames.max(1.0);
        }
        if self.current == self.target {
            apply_gain(samples, self.current);
            return;
        }
        for frame in samples.chunks_mut(channels.max(1)) {
            self.current = if self.current < self.target {
                (self.current + self.step).min(self.target)
            } else {
                (self.current - self.step).max(self.target)
            };
            apply_gain(frame, self.current);
        }
    }
}

/// How a swapped-in session takes over from the active one. The generation
/// is echoed on `FadeComplete` so the actor can drop a completion that raced
/// the start of a newer one.
pub(crate) enum Blend {
    /// Cross-mix with equal-power gains over `frames`.
    Crossfade { frames: u64, generation: u64 },
    /// Hold the new session unread until the outgoing one's `played` reaches
    /// `start`, then sum both at unity until the outgoing one drains. Their
    /// workers already applied the mix's faders, filters and speed.
    Overlay { start: MixStart, generation: u64 },
}

pub(crate) enum RtCmd {
    /// Install a new active session. `fade: Some(blend)` demotes the current
    /// active session to "fading" and blends it out; `None` replaces the
    /// active session outright and also drops any fading session (a seek
    /// kills an in-flight crossfade).
    Swap {
        session: RtSession,
        fade: Option<Blend>,
    },
    /// Takes over when the active one plays its last sample.
    Queue {
        session: RtSession,
        id: u64,
        confirm_advance: bool,
    },
    ConfirmAdvance(u64),
    /// The buffered track has become audible. Its outgoing ring can retire.
    FinalizeAdvance(u64),
    /// Cancel a queued track or a buffered handoff that has not become audible.
    Unqueue(u64),
    #[cfg(test)]
    DropAll,
    SetEqualizer(EqualizerSettings),
    SetChannelMode(ChannelMode),
}

pub(crate) enum Retired {
    /// The consumer is never read again — it rides the message so its ring
    /// buffer deallocates on the actor thread instead of the audio thread.
    Ring(#[allow(dead_code)] rtrb::Consumer<f32>),
    /// The crossfade of this generation ran to completion; the actor reacts by
    /// tearing down the fading worker and emitting `TrackSwitched`.
    FadeComplete(#[allow(dead_code)] rtrb::Consumer<f32>, u64),
    Advanced(#[allow(dead_code)] rtrb::Consumer<f32>, u64),
    /// The outgoing ring drained. No sample of the queued session will be
    /// read until the actor admits the handoff.
    AdvanceReady(u64),
}

#[derive(PartialEq, Eq)]
enum Advance {
    Immediate,
    NeedsConfirmation,
    WaitingForActor,
}

struct Queued {
    session: RtSession,
    id: u64,
    advance: Advance,
}

struct Promoted {
    id: u64,
    /// The drained ring remains the active track if the renderer never
    /// reaches the successor. Retire it only once the successor is audible.
    outgoing: Option<RtSession>,
}

struct Fade {
    total_frames: u64,
    progress_frames: u64,
    generation: u64,
}

struct Overlay {
    start: MixStart,
    generation: u64,
}

/// Frames of scratch capacity; blocks larger than this are processed in chunks
/// so the fade path stays allocation-free regardless of device block size.
const SCRATCH_FRAMES: usize = 4096;

pub(crate) struct RtState {
    cmd_rx: Receiver<RtCmd>,
    retire_tx: Sender<Retired>,
    wake_advance: Option<Sender<ActorMsg>>,
    active: Option<RtSession>,
    fading: Option<RtSession>,
    fade: Option<Fade>,
    overlay: Option<Overlay>,
    next: Option<Queued>,
    /// Kept so a late `Unqueue` can still find a promoted session.
    promoted: Option<Promoted>,
    eq: Equalizer,
    channel_mode: ChannelMode,
    volume: Arc<AtomicU32>,
    volume_gain: GainRamp,
    duck_gain: GainRamp,
    paused: Arc<AtomicBool>,
    scratch_active: Vec<f32>,
    scratch_fading: Vec<f32>,
    channels: usize,
    gain_ramp_frames: f32,
    sample_rate: u32,
    /// Silent frames still owed before the first one of music.
    warmup_frames: usize,
    meter: MeterTap,
}

pub(crate) fn volume_bits(volume: f32) -> u32 {
    volume.to_bits()
}

impl RtState {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        cmd_rx: Receiver<RtCmd>,
        retire_tx: Sender<Retired>,
        volume: Arc<AtomicU32>,
        paused: Arc<AtomicBool>,
        channels: usize,
        sample_rate: u32,
        eq_settings: EqualizerSettings,
        channel_mode: ChannelMode,
        meter: Arc<AudioMeter>,
    ) -> Self {
        let channels = channels.max(1);
        let mut eq = Equalizer::new(sample_rate, channels);
        eq.set_settings(eq_settings);
        let initial_volume = f32::from_bits(volume.load(Ordering::Relaxed));
        Self {
            cmd_rx,
            retire_tx,
            wake_advance: None,
            active: None,
            fading: None,
            fade: None,
            overlay: None,
            next: None,
            promoted: None,
            eq,
            channel_mode,
            volume,
            volume_gain: GainRamp::new(if initial_volume.is_finite() {
                initial_volume
            } else {
                1.0
            }),
            duck_gain: GainRamp::new(1.0),
            paused,
            scratch_active: vec![0.0; SCRATCH_FRAMES * channels],
            scratch_fading: vec![0.0; SCRATCH_FRAMES * channels],
            channels,
            gain_ramp_frames: sample_rate as f32 * GAIN_RAMP_SECONDS,
            sample_rate,
            warmup_frames: 0,
            meter: MeterTap::new(meter, channels, sample_rate),
        }
    }

    pub(crate) fn set_advance_wake(&mut self, tx: Option<Sender<ActorMsg>>) {
        self.wake_advance = tx;
    }

    /// Run the device on silence this long first: a DAC mutes while it locks to
    /// a new clock, and would swallow the start of the music.
    pub(crate) fn set_warmup(&mut self, ms: u32) {
        self.warmup_frames = (u64::from(self.sample_rate) * u64::from(ms) / 1000) as usize;
    }

    pub(crate) fn process(&mut self, data: &mut [f32]) -> CallbackOutput {
        #[cfg(target_os = "android")]
        let ducked = super::DUCKING.load(Ordering::Relaxed);
        #[cfg(not(target_os = "android"))]
        let ducked = false;
        self.process_with_focus(data, ducked)
    }

    fn process_with_focus(&mut self, data: &mut [f32], ducked: bool) -> CallbackOutput {
        let commands = self.drain_commands();

        if data.is_empty() || self.paused.load(Ordering::Relaxed) {
            data.fill(0.0);
            return CallbackOutput {
                eof: self.eof(),
                ..commands
            };
        }

        let channels = self.channels;
        if self.warmup_frames > 0 {
            self.warmup_frames = self.warmup_frames.saturating_sub(data.len() / channels);
            data.fill(0.0);
            return CallbackOutput {
                eof: self.eof(),
                ..commands
            };
        }

        let ramp_frames = self.gain_ramp_frames;
        let read = if self.fade.is_some() && self.fading.is_some() {
            self.process_fade(data)
        } else if self.overlay.is_some() && self.fading.is_some() {
            self.process_overlay(data)
        } else {
            let mut read = self
                .active
                .as_mut()
                .map(|session| read_session(session, data, channels, ramp_frames))
                .unwrap_or(0);
            if read < data.len()
                && self.advance_to_next()
                && let Some(session) = self.active.as_mut()
            {
                read += read_session(session, &mut data[read..], channels, ramp_frames);
            }
            read
        };

        if read < data.len()
            && let Some(active) = &self.active
            && !active.eof.load(Ordering::Acquire)
        {
            active.starved.store(true, Ordering::Relaxed);
        }

        if read > 0 {
            self.eq.process_in_place(&mut data[..read]);
            apply_channel_mode_in_place(&mut data[..read], self.channels, self.channel_mode);
            // Before the volume, so turning it down does not quiet what follows the music.
            self.meter.measure(&data[..read]);

            self.duck_gain.apply(
                &mut data[..read],
                if ducked { 0.2 } else { 1.0 },
                channels,
                ramp_frames,
            );
            let volume = f32::from_bits(self.volume.load(Ordering::Relaxed));
            self.volume_gain
                .apply(&mut data[..read], volume, channels, ramp_frames);
        }
        data[read..].fill(0.0);
        let next = self.next.as_ref();
        CallbackOutput {
            samples: read,
            gapless_boundary: next
                .filter(|next| next.advance == Advance::WaitingForActor)
                .map(|next| next.id),
            gapless_pcm: self
                .promoted
                .as_ref()
                .filter(|promoted| promoted.outgoing.is_some() && read > 0)
                .map(|promoted| promoted.id),
            eof: self.eof(),
            ..commands
        }
    }

    fn eof(&self) -> bool {
        self.active.as_ref().is_some_and(RtSession::drained)
            && self.fading.as_ref().is_none_or(RtSession::drained)
    }

    fn advance_to_next(&mut self) -> bool {
        if !self.active.as_ref().is_some_and(RtSession::drained) {
            return false;
        }
        let Some(next) = self.next.as_mut() else {
            return false;
        };
        match next.advance {
            Advance::Immediate => {
                self.promote_next();
                true
            }
            Advance::NeedsConfirmation => {
                next.advance = Advance::WaitingForActor;
                let _ = self.retire_tx.send(Retired::AdvanceReady(next.id));
                if let Some(tx) = &self.wake_advance {
                    let _ = tx.send(ActorMsg::GaplessProgress);
                }
                false
            }
            Advance::WaitingForActor => false,
        }
    }

    fn promote_next(&mut self) {
        if let Some(next) = self.next.take() {
            let mut outgoing = self.active.replace(next.session);
            if next.advance != Advance::WaitingForActor
                && let Some(previous) = outgoing.take()
            {
                let _ = self
                    .retire_tx
                    .send(Retired::Advanced(previous.consumer, next.id));
            }
            self.promoted = Some(Promoted {
                id: next.id,
                outgoing,
            });
        }
    }

    fn drop_promoted(&mut self) {
        if let Some(outgoing) = self.promoted.take().and_then(|promoted| promoted.outgoing) {
            let _ = self.retire_tx.send(Retired::Ring(outgoing.consumer));
        }
    }

    fn drop_next(&mut self) {
        if let Some(next) = self.next.take() {
            let _ = self.retire_tx.send(Retired::Ring(next.session.consumer));
        }
    }

    fn drain_commands(&mut self) -> CallbackOutput {
        let mut output = CallbackOutput::default();
        while let Ok(cmd) = self.cmd_rx.try_recv() {
            match cmd {
                RtCmd::Swap { session, fade } => {
                    output.flush |= fade.is_none();
                    self.drop_next();
                    self.drop_promoted();
                    if let Some(old_fading) = self.fading.take() {
                        let _ = self.retire_tx.send(Retired::Ring(old_fading.consumer));
                    }
                    self.fade = None;
                    self.overlay = None;
                    match (fade, self.active.take()) {
                        (Some(Blend::Crossfade { frames, generation }), Some(outgoing)) => {
                            self.fading = Some(outgoing);
                            self.fade = Some(Fade {
                                total_frames: frames.max(1),
                                progress_frames: 0,
                                generation,
                            });
                        }
                        (Some(Blend::Overlay { start, generation }), Some(outgoing)) => {
                            self.fading = Some(outgoing);
                            self.overlay = Some(Overlay { start, generation });
                        }
                        (_, old_active) => {
                            if let Some(old_active) = old_active {
                                let _ = self.retire_tx.send(Retired::Ring(old_active.consumer));
                            }
                        }
                    }
                    self.active = Some(session);
                }
                RtCmd::Queue {
                    session,
                    id,
                    confirm_advance,
                } => {
                    self.drop_next();
                    self.next = Some(Queued {
                        session,
                        id,
                        advance: if confirm_advance {
                            Advance::NeedsConfirmation
                        } else {
                            Advance::Immediate
                        },
                    });
                }
                RtCmd::ConfirmAdvance(id) => {
                    if self.next.as_ref().is_some_and(|next| {
                        next.id == id && next.advance == Advance::WaitingForActor
                    }) {
                        self.promote_next();
                    }
                }
                RtCmd::FinalizeAdvance(id) => {
                    if self
                        .promoted
                        .as_ref()
                        .is_some_and(|promoted| promoted.id == id)
                    {
                        self.drop_promoted();
                    }
                }
                RtCmd::Unqueue(id) => {
                    if let Some(next) = self.next.as_ref().filter(|next| next.id == id) {
                        if next.advance == Advance::WaitingForActor {
                            output.cancelled_gapless.get_or_insert(id);
                        }
                        self.drop_next();
                    } else if let Some(promoted) =
                        self.promoted.take_if(|promoted| promoted.id == id)
                    {
                        if promoted.outgoing.is_some() {
                            output.cancelled_gapless.get_or_insert(id);
                        }
                        if let Some(active) = std::mem::replace(&mut self.active, promoted.outgoing)
                        {
                            let _ = self.retire_tx.send(Retired::Ring(active.consumer));
                        }
                    }
                }
                #[cfg(test)]
                RtCmd::DropAll => {
                    output.flush = true;
                    self.drop_next();
                    self.drop_promoted();
                    if let Some(fading) = self.fading.take() {
                        let _ = self.retire_tx.send(Retired::Ring(fading.consumer));
                    }
                    if let Some(active) = self.active.take() {
                        let _ = self.retire_tx.send(Retired::Ring(active.consumer));
                    }
                    self.fade = None;
                    self.overlay = None;
                }
                RtCmd::SetEqualizer(settings) => self.eq.set_settings(settings),
                RtCmd::SetChannelMode(mode) => self.channel_mode = mode,
            }
        }
        output
    }

    /// Cross-mix active and fading into `data`, chunked by scratch capacity.
    /// Returns the number of samples written from the start of `data`.
    fn process_fade(&mut self, data: &mut [f32]) -> usize {
        let channels = self.channels;
        let ramp_frames = self.gain_ramp_frames;
        let chunk_capacity = SCRATCH_FRAMES * channels;
        let mut written = 0;
        let mut fade_completed: Option<u64> = None;

        while written < data.len() {
            let chunk_len = (data.len() - written).min(chunk_capacity);
            let chunk = &mut data[written..written + chunk_len];

            let active_scratch = &mut self.scratch_active[..chunk_len];
            let fading_scratch = &mut self.scratch_fading[..chunk_len];
            active_scratch.fill(0.0);
            fading_scratch.fill(0.0);

            let active_read = self
                .active
                .as_mut()
                .map(|s| {
                    let read = read_into(&mut s.consumer, active_scratch);
                    track_quiet(s, &active_scratch[..read]);
                    s.played.fetch_add(read as u64, Ordering::Release);
                    apply_session_gain(s, &mut active_scratch[..read], channels, ramp_frames);
                    read
                })
                .unwrap_or(0);
            let fading_read = self
                .fading
                .as_mut()
                .map(|s| {
                    let read = read_into(&mut s.consumer, fading_scratch);
                    s.played.fetch_add(read as u64, Ordering::Release);
                    apply_session_gain(s, &mut fading_scratch[..read], channels, ramp_frames);
                    read
                })
                .unwrap_or(0);

            let read = active_read.max(fading_read);
            if read == 0 {
                break;
            }

            let Some(fade) = self.fade.as_mut() else {
                chunk[..read].copy_from_slice(&active_scratch[..read]);
                written += read;
                break;
            };

            let frames = read / channels;

            let total = fade.total_frames.max(1) as f32;
            let step = 1.0 / total;
            let mut progress = fade.progress_frames.min(fade.total_frames) as f32 / total;
            for frame_idx in 0..frames {
                let (gain, fade_out_gain) = equal_power(progress);
                for ch in 0..channels {
                    let index = frame_idx * channels + ch;
                    // Equal power lifts in-phase peaks by up to 3 dB; limit the sum.
                    chunk[index] = soft_limit(
                        active_scratch[index] * gain + fading_scratch[index] * fade_out_gain,
                    );
                }
                progress += step;
            }

            chunk[(frames * channels)..read]
                .copy_from_slice(&active_scratch[(frames * channels)..read]);

            fade.progress_frames = fade.progress_frames.saturating_add(frames as u64);
            if fade.progress_frames >= fade.total_frames {
                fade_completed = Some(fade.generation);
            }

            written += read;
            if read < chunk_len {
                break;
            }
        }

        if fade_completed.is_none()
            && let Some(fade) = self.fade.as_ref()
            && self.fading.as_ref().is_none_or(RtSession::drained)
            && self.active.as_ref().is_none_or(RtSession::drained)
        {
            fade_completed = Some(fade.generation);
        }

        if let Some(generation) = fade_completed {
            self.fade = None;
            if let Some(fading) = self.fading.take() {
                let _ = self
                    .retire_tx
                    .send(Retired::FadeComplete(fading.consumer, generation));
            }
        }

        written
    }
}

impl RtState {
    /// A planned mix: the outgoing session alone up to the mix start, then
    /// both summed from that very sample, even mid-block. An outgoing session
    /// that drains before the start lets the incoming one in on the next
    /// sample instead of leaving a gap.
    fn process_overlay(&mut self, data: &mut [f32]) -> usize {
        let channels = self.channels;
        let ramp_frames = self.gain_ramp_frames;
        let (Some(overlay), Some(outgoing)) = (self.overlay.as_ref(), self.fading.as_mut()) else {
            return 0;
        };

        let played = outgoing.played.load(Ordering::Relaxed);
        // The ring before the mark: the worker publishes the start before it
        // pushes the first mixed sample, so what this snapshot holds lies
        // before a start still unpublished.
        let available = outgoing.consumer.slots();
        let held = overlay.start.target().saturating_sub(played);
        let held = held.min(data.len() as u64) as usize;
        let read = held.min(available);
        let written = read_plain(outgoing, &mut data[..read], channels, ramp_frames);
        if written < held && !drained(outgoing) {
            return written;
        }

        let written = written + self.sum_overlay(&mut data[written..]);
        self.retire_overlay();
        written
    }

    /// Outgoing plus incoming into `data`, chunked by scratch capacity.
    fn sum_overlay(&mut self, data: &mut [f32]) -> usize {
        let channels = self.channels;
        let ramp_frames = self.gain_ramp_frames;
        let chunk_capacity = SCRATCH_FRAMES * channels;
        let mut written = 0;

        while written < data.len() {
            // A ring still filling holds both decks back, so they stay aligned.
            let chunk_len = (data.len() - written)
                .min(chunk_capacity)
                .min(filling(self.fading.as_ref()))
                .min(filling(self.active.as_ref()));
            if chunk_len == 0 {
                break;
            }
            let outgoing = &mut self.scratch_fading[..chunk_len];
            let incoming = &mut self.scratch_active[..chunk_len];
            outgoing.fill(0.0);
            incoming.fill(0.0);

            let outgoing_read = self
                .fading
                .as_mut()
                .map_or(0, |s| read_plain(s, outgoing, channels, ramp_frames));
            let incoming_read = self
                .active
                .as_mut()
                .map_or(0, |s| read_session(s, incoming, channels, ramp_frames));
            let read = outgoing_read.max(incoming_read);
            if read == 0 {
                break;
            }

            let chunk = &mut data[written..written + read];
            // Only where both decks sound: a lone deck passes as it is, so the
            // same sample is not limited at the end of a callback and not at
            // the start of the next.
            let both = outgoing_read.min(incoming_read);
            for (index, ((out, a), b)) in chunk
                .iter_mut()
                .zip(outgoing.iter())
                .zip(incoming.iter())
                .enumerate()
            {
                let sum = a + b;
                // In-phase decks sum past full scale; limit it like a crossfade does.
                *out = if index < both { soft_limit(sum) } else { sum };
            }
            written += read;
            if read < chunk_len {
                break;
            }
        }
        written
    }

    /// The outgoing session played its last sample: the mix is over.
    fn retire_overlay(&mut self) {
        if !self.fading.as_ref().is_some_and(drained) {
            return;
        }
        let (Some(overlay), Some(fading)) = (self.overlay.take(), self.fading.take()) else {
            return;
        };
        let _ = self
            .retire_tx
            .send(Retired::FadeComplete(fading.consumer, overlay.generation));
    }
}

/// Samples a ring holds while its worker still writes; unbounded once it has
/// finished, when the deck ends instead of waiting.
fn filling(session: Option<&RtSession>) -> usize {
    match session {
        Some(session) if !session.eof.load(Ordering::Acquire) => session.consumer.slots(),
        _ => usize::MAX,
    }
}

/// The worker's end flag is read before the ring, so samples written before
/// it are never mistaken for the end.
fn drained(session: &RtSession) -> bool {
    session.eof.load(Ordering::Acquire) && session.consumer.is_empty()
}

/// Reads a session that does not drive silence detection: the outgoing side
/// of a blend.
fn read_plain(
    session: &mut RtSession,
    out: &mut [f32],
    channels: usize,
    ramp_frames: f32,
) -> usize {
    let read = read_into(&mut session.consumer, out);
    session.played.fetch_add(read as u64, Ordering::Release);
    apply_session_gain(session, &mut out[..read], channels, ramp_frames);
    read
}

/// Extends or resets the session's run of silent samples. A block counts as
/// silent when its peak stays under the threshold; no allocation, no locking.
fn track_quiet(session: &RtSession, samples: &[f32]) {
    if samples.is_empty() {
        return;
    }
    let peak = samples
        .iter()
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    if peak >= super::SILENCE_PEAK {
        session.quiet.store(0, Ordering::Relaxed);
        session.loud_blocks.fetch_add(1, Ordering::Relaxed);
        return;
    }
    session
        .quiet
        .fetch_add(samples.len() as u64, Ordering::Relaxed);
}

fn read_session(
    session: &mut RtSession,
    out: &mut [f32],
    channels: usize,
    ramp_frames: f32,
) -> usize {
    let read = read_into(&mut session.consumer, out);
    track_quiet(session, &out[..read]);
    session.played.fetch_add(read as u64, Ordering::Release);
    apply_session_gain(session, &mut out[..read], channels, ramp_frames);
    read
}

fn apply_session_gain(
    session: &mut RtSession,
    samples: &mut [f32],
    channels: usize,
    ramp_frames: f32,
) {
    let target = f32::from_bits(session.gain.load(Ordering::Relaxed));
    session
        .applied_gain
        .apply(samples, target, channels, ramp_frames);
}

fn apply_gain(samples: &mut [f32], gain: f32) {
    if !gain.is_finite() || (gain - 1.0).abs() < f32::EPSILON {
        return;
    }
    if gain <= 1.0 {
        for sample in samples.iter_mut() {
            *sample *= gain;
        }
        return;
    }
    for sample in samples.iter_mut() {
        *sample = soft_limit(*sample * gain);
    }
}

const LIMIT_KNEE: f32 = 0.9;

/// Leaves the signal alone below the knee and bends everything above it
/// smoothly towards, never past, full scale.
fn soft_limit(sample: f32) -> f32 {
    let magnitude = sample.abs();
    if magnitude <= LIMIT_KNEE {
        return sample;
    }
    let headroom = 1.0 - LIMIT_KNEE;
    let limited = LIMIT_KNEE + headroom * ((magnitude - LIMIT_KNEE) / headroom).tanh();
    limited.copysign(sample)
}

fn read_into(consumer: &mut rtrb::Consumer<f32>, out: &mut [f32]) -> usize {
    let available = consumer.slots().min(out.len());
    if available == 0 {
        return 0;
    }
    let Ok(chunk) = consumer.read_chunk(available) else {
        return 0;
    };
    let (first, second) = chunk.as_slices();
    out[..first.len()].copy_from_slice(first);
    out[first.len()..first.len() + second.len()].copy_from_slice(second);
    chunk.commit_all();
    available
}

fn apply_channel_mode_to_frame(frame: &mut [f32], mode: ChannelMode) {
    if frame.len() < 2 {
        return;
    }

    let left = frame[0];
    let right = frame[1];

    match mode {
        ChannelMode::Stereo => {}
        ChannelMode::Mono => {
            let mixed = (left + right) * 0.5;
            frame[0] = mixed;
            frame[1] = mixed;
            for sample in &mut frame[2..] {
                *sample = 0.0;
            }
        }
        ChannelMode::LeftOnly => {
            frame[0] = left;
            frame[1] = 0.0;
            for sample in &mut frame[2..] {
                *sample = 0.0;
            }
        }
        ChannelMode::RightOnly => {
            frame[0] = 0.0;
            frame[1] = right;
            for sample in &mut frame[2..] {
                *sample = 0.0;
            }
        }
        ChannelMode::SwapLeftRight => {
            frame[0] = right;
            frame[1] = left;
            for sample in &mut frame[2..] {
                *sample = 0.0;
            }
        }
    }
}

fn apply_channel_mode_in_place(samples: &mut [f32], channels: usize, mode: ChannelMode) {
    if matches!(mode, ChannelMode::Stereo) || channels < 2 {
        return;
    }

    for frame in samples.chunks_exact_mut(channels.max(1)) {
        apply_channel_mode_to_frame(frame, mode);
    }
}

/// Incoming and outgoing gain at `progress` (0..=1) through a crossfade. Their powers sum
/// to one, so two unrelated songs keep their loudness through the middle; a linear fade
/// dips by 3 dB there (0.5 + 0.5 amplitude is half the power).
fn equal_power(progress: f32) -> (f32, f32) {
    let angle = progress.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
    (angle.sin(), angle.cos())
}

#[cfg(test)]
mod tests {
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
    fn warmup_plays_silence_without_using_up_the_music() {
        let (cmd_tx, _retire_rx, mut state) = unity_state();
        state.set_warmup(500); // 40 stereo frames at 80 Hz
        let session = filled(0.5, 40);
        let played = session.played.clone();
        cmd_tx
            .send(RtCmd::Swap {
                session,
                fade: None,
            })
            .unwrap();

        let mut block = [1.0_f32; 40];
        for _ in 0..2 {
            state.process(&mut block);
            assert!(block.iter().all(|sample| *sample == 0.0));
        }
        assert_eq!(played.load(Ordering::Relaxed), 0);
        state.process(&mut block);
        assert!(block.iter().all(|sample| *sample != 0.0));
    }

    #[test]
    fn a_replacement_signals_the_flush_with_its_own_samples() {
        let (tx, _retired, mut state) = unity_state();
        tx.send(RtCmd::Swap {
            session: filled(0.25, 16),
            fade: None,
        })
        .unwrap();
        let mut samples = [0.0; 4];
        state.process(&mut samples);
        assert_eq!(samples, [0.25; 4]);

        tx.send(RtCmd::Swap {
            session: filled(0.5, 6),
            fade: None,
        })
        .unwrap();
        let replacement = state.process(&mut samples);
        assert!(replacement.flush);
        assert_eq!(replacement.samples, 4);
        assert_eq!(samples, [0.5; 4]);

        let tail = state.process(&mut samples);
        assert!(!tail.flush);
        assert_eq!(tail.samples, 2);
        assert_eq!(samples, [0.5, 0.5, 0.0, 0.0]);
    }

    #[test]
    fn an_empty_callback_applies_the_swap_without_consuming_the_replacement() {
        let (tx, _retired, mut state) = unity_state();
        let replacement = filled(0.5, 4);
        let played = Arc::clone(&replacement.played);
        tx.send(RtCmd::Swap {
            session: replacement,
            fade: None,
        })
        .unwrap();
        let swap = state.process(&mut []);
        assert!(swap.flush);
        assert_eq!(swap.samples, 0);
        assert_eq!(played.load(Ordering::Relaxed), 0);

        let mut samples = [0.0; 4];
        assert!(!state.process(&mut samples).flush);
        assert_eq!(samples, [0.5; 4]);
    }

    #[test]
    fn dropping_the_rings_flushes_audio_the_renderer_already_holds() {
        let (tx, _retired, mut state) = unity_state();
        tx.send(RtCmd::Swap {
            session: filled(0.5, 16),
            fade: None,
        })
        .unwrap();
        let mut samples = [0.0; 4];
        state.process(&mut samples);
        assert_eq!(samples, [0.5; 4]);

        tx.send(RtCmd::DropAll).unwrap();
        let dropped = state.process(&mut []);
        assert!(dropped.flush);
        assert_eq!(dropped.samples, 0);
        assert_eq!(state.process(&mut samples).samples, 0);
        assert_eq!(samples, [0.0; 4]);
    }

    #[test]
    fn buffered_gapless_waits_for_the_actor_before_consuming_the_next_ring() {
        for confirm in [false, true] {
            let (tx, retired, mut state) = unity_state();
            let (wake, wakes) = mpsc::channel();
            state.set_advance_wake(Some(wake));
            let next = filled(0.5, 6);
            let played = Arc::clone(&next.played);
            tx.send(RtCmd::Swap {
                session: filled(0.25, 4),
                fade: None,
            })
            .unwrap();
            tx.send(RtCmd::Queue {
                session: next,
                id: 2,
                confirm_advance: true,
            })
            .unwrap();

            let mut samples = [0.0; 6];
            let tail = state.process(&mut samples);
            assert_eq!(tail.gapless_boundary, Some(2));
            assert_eq!(tail.samples, 4);
            assert_eq!(samples, [0.25, 0.25, 0.25, 0.25, 0.0, 0.0]);
            assert_eq!(played.load(Ordering::Relaxed), 0);
            assert!(matches!(retired.try_recv(), Ok(Retired::AdvanceReady(2))));
            assert!(matches!(
                wakes.try_recv(),
                Ok(super::ActorMsg::GaplessProgress)
            ));

            let waiting = state.process(&mut samples);
            assert_eq!(waiting.gapless_boundary, Some(2));
            assert_eq!(waiting.samples, 0);
            assert_eq!(played.load(Ordering::Relaxed), 0);
            assert!(retired.try_recv().is_err(), "readiness is reported once");
            assert!(wakes.try_recv().is_err(), "the actor is woken once");

            if confirm {
                tx.send(RtCmd::ConfirmAdvance(2)).unwrap();
                let next = state.process(&mut samples);
                assert!(!next.flush);
                assert_eq!(next.gapless_boundary, None);
                assert_eq!(next.samples, 6);
                assert_eq!(samples, [0.5; 6]);
                assert_eq!(played.load(Ordering::Relaxed), 6);
                assert!(
                    retired.try_recv().is_err(),
                    "A remains available until B is audible"
                );
                tx.send(RtCmd::FinalizeAdvance(2)).unwrap();
                state.process(&mut []);
                assert!(matches!(retired.try_recv(), Ok(Retired::Ring(_))));
            } else {
                tx.send(RtCmd::Unqueue(2)).unwrap();
                let cancelled = state.process(&mut samples);
                assert!(!cancelled.flush, "leave the submitted tail playing");
                assert_eq!(cancelled.cancelled_gapless, Some(2));
                assert_eq!(cancelled.gapless_boundary, None);
                assert_eq!(cancelled.samples, 0);
                assert_eq!(played.load(Ordering::Relaxed), 0);
                assert!(matches!(retired.try_recv(), Ok(Retired::Ring(_))));
            }
        }
    }

    #[test]
    fn cancelling_an_admitted_successor_preserves_the_outgoing_boundary_for_the_replacement() {
        for supplied_pcm in [false, true] {
            let (tx, retired, mut state) = unity_state();
            let mut successor = filled(0.5, 2);
            if !supplied_pcm {
                let (_, consumer) = rtrb::RingBuffer::new(4);
                successor.consumer = consumer;
                successor.eof.store(false, Ordering::Relaxed);
            }
            tx.send(RtCmd::Swap {
                session: filled(0.25, 2),
                fade: None,
            })
            .unwrap();
            tx.send(RtCmd::Queue {
                session: successor,
                id: 2,
                confirm_advance: true,
            })
            .unwrap();
            let mut samples = [0.0; 4];
            let tail = state.process(&mut samples);
            assert_eq!(tail.samples, 2);
            assert_eq!(tail.gapless_boundary, Some(2));
            assert!(matches!(retired.try_recv(), Ok(Retired::AdvanceReady(2))));

            tx.send(RtCmd::ConfirmAdvance(2)).unwrap();
            let admitted = state.process(&mut samples);
            assert_eq!(admitted.gapless_pcm, supplied_pcm.then_some(2));

            tx.send(RtCmd::Unqueue(2)).unwrap();
            tx.send(RtCmd::Queue {
                session: filled(0.1, 2),
                id: 4,
                confirm_advance: true,
            })
            .unwrap();
            tx.send(RtCmd::Unqueue(4)).unwrap();
            tx.send(RtCmd::Queue {
                session: filled(0.75, 2),
                id: 3,
                confirm_advance: true,
            })
            .unwrap();
            let replaced = state.process(&mut samples);
            assert!(!replaced.flush);
            assert_eq!(replaced.cancelled_gapless, Some(2));
            assert_eq!(replaced.gapless_boundary, Some(3));
            assert_eq!(replaced.samples, 0);
            assert!(matches!(retired.try_recv(), Ok(Retired::Ring(_))));
            assert!(matches!(retired.try_recv(), Ok(Retired::Ring(_))));
            assert!(matches!(retired.try_recv(), Ok(Retired::AdvanceReady(3))));

            tx.send(RtCmd::ConfirmAdvance(3)).unwrap();
            let incoming = state.process(&mut samples);
            assert_eq!(incoming.gapless_pcm, Some(3));
            assert_eq!(samples, [0.75, 0.75, 0.0, 0.0]);
            tx.send(RtCmd::FinalizeAdvance(3)).unwrap();
            state.process(&mut []);
            assert!(matches!(retired.try_recv(), Ok(Retired::Ring(_))));
            assert!(retired.try_recv().is_err());
        }
    }

    #[test]
    fn a_short_gapless_tail_is_reported_before_eof_in_a_buffered_sink() {
        let (tx, retired, mut state) = unity_state();
        let outgoing = filled(0.25, 4);
        let eof = outgoing.eof.clone();
        eof.store(false, Ordering::Relaxed);
        tx.send(RtCmd::Swap {
            session: outgoing,
            fade: None,
        })
        .unwrap();
        tx.send(RtCmd::Queue {
            session: filled(0.5, 6),
            id: 2,
            confirm_advance: true,
        })
        .unwrap();

        let mut samples = [0.0; 6];
        let tail = state.process(&mut samples);
        assert_eq!(tail.samples, 4);
        assert_eq!(tail.gapless_boundary, None);
        assert!(retired.try_recv().is_err(), "EOF still pending");

        eof.store(true, Ordering::Release);
        let boundary = state.process(&mut samples);
        assert_eq!(boundary.samples, 0);
        assert_eq!(boundary.gapless_boundary, Some(2));
    }

    #[test]
    fn a_buffered_successor_tags_only_callbacks_with_its_pcm() {
        let (tx, _retired, mut state) = unity_state();
        let mut incoming = filled(0.0, 4);
        let (mut decoder, consumer) = rtrb::RingBuffer::new(4);
        incoming.consumer = consumer;
        incoming.eof.store(false, Ordering::Relaxed);
        tx.send(RtCmd::Swap {
            session: filled(0.25, 2),
            fade: None,
        })
        .unwrap();
        tx.send(RtCmd::Queue {
            session: incoming,
            id: 2,
            confirm_advance: true,
        })
        .unwrap();

        let mut samples = [0.0; 4];
        let tail = state.process(&mut samples);
        assert!(tail.eof);
        assert_eq!(tail.gapless_boundary, Some(2));
        assert_eq!(tail.gapless_pcm, None);

        tx.send(RtCmd::ConfirmAdvance(2)).unwrap();
        let pending = state.process(&mut samples);
        assert_eq!(pending.samples, 0);
        assert_eq!(pending.gapless_pcm, None);
        assert!(!pending.eof);

        for _ in 0..2 {
            decoder.push(0.5).unwrap();
            decoder.push(0.5).unwrap();
            let ready = state.process(&mut samples);
            assert_eq!(ready.samples, 2);
            assert_eq!(ready.gapless_pcm, Some(2));
            assert_eq!(samples, [0.5, 0.5, 0.0, 0.0]);
        }
    }

    #[test]
    fn a_short_track_can_report_eof_in_a_callback_after_its_pcm() {
        let (tx, _retired, mut state) = unity_state();
        let short = filled(0.5, 2);
        let eof = short.eof.clone();
        eof.store(false, Ordering::Relaxed);
        tx.send(RtCmd::Swap {
            session: short,
            fade: None,
        })
        .unwrap();

        let mut samples = [0.0; 4];
        let underrun = state.process(&mut samples);
        assert_eq!(underrun.samples, 2);
        assert!(!underrun.eof);

        eof.store(true, Ordering::Release);
        let drained = state.process(&mut []);
        assert_eq!(drained.samples, 0);
        assert!(drained.eof);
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
                confirm_advance: false,
            })
            .unwrap();

        let mut samples = [0.0; 16];
        state.process(&mut samples);

        assert_eq!(
            samples,
            [
                0.875, 0.875, 0.75, 0.75, 0.625, 0.625, 0.5, 0.5, 0.375, 0.375, 0.5, 0.5, 0.625,
                0.625, 0.75, 0.75,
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
}
