//! Per-session decode worker.
//!
//! One thread per loaded source. It builds the media source (the factory may
//! block on network), probes it, then decodes packets into the ring buffer.
//! All coordination is over channels — no shared flags. At natural EOF the
//! worker parks on its command channel with the format reader alive, so a
//! later `Seek` resumes in place instead of stranding the session (the
//! seek-after-end hang this refactor removes).

use std::io::{Read, Seek as _, SeekFrom};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use symphonia::core::audio::GenericAudioBufferRef;
use symphonia::core::codecs::audio::well_known::{
    CODEC_ID_FLAC, CODEC_ID_MP1, CODEC_ID_MP2, CODEC_ID_MP3,
};
use symphonia::core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, Track, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::packet::Packet;
use symphonia::core::units::{Time, TimeBase, Timestamp};

use super::deck::{Deck, Side};
use super::downmix::Downmix;
use super::mix::{DeckMix, MixDrift, MixStart};
use super::resample::{SincResampler, convert_channels};
use super::{ActorMsg, Failure, SourceFactory};
use crate::replaygain;

pub(crate) enum WorkerCmd {
    /// Begin decoding into the given ring. Sent once, after `Ready`.
    Start {
        producer: rtrb::Producer<f32>,
        written: Arc<AtomicU64>,
        /// Source time the mix decks read beyond the ring, in microseconds.
        drift: Arc<MixDrift>,
        channels: usize,
        sample_rate: u32,
        start_at: Option<Duration>,
        /// Drop silence at the head of the track. Carries the ring's `played`
        /// counter, which skipped samples are added to so position stays on the
        /// track's timeline.
        lead_trim: Option<Arc<AtomicU64>>,
        /// Ring generation this decode feeds; echoed back on `Eof`.
        epoch: u64,
        /// The incoming deck of a planned mix, played from the first sample.
        mix: Option<DeckMix>,
    },
    /// Play `mix` as the outgoing deck from source time `at` on, then end the
    /// stream. Refused (through `start`) once decoding has passed `at`.
    Mix {
        at: Duration,
        mix: DeckMix,
        start: MixStart,
    },
    /// Drop the armed outgoing deck; a mix already playing carries on.
    CancelMix,
    /// Re-seek and switch to a fresh ring (the old one was swapped out of the
    /// audio callback; pre-seek samples die with it). Carries the output config
    /// because a device rebuild can revive a session onto a stream with a
    /// different rate/channel count — the decode must retarget with the ring.
    Seek {
        target: Duration,
        producer: rtrb::Producer<f32>,
        written: Arc<AtomicU64>,
        drift: Arc<MixDrift>,
        channels: usize,
        sample_rate: u32,
        /// New ring generation; a stale `Eof` tagged with the old epoch is
        /// dropped by the actor rather than ending the freshly-seeked session.
        epoch: u64,
    },
    Stop,
}

pub(crate) enum WorkerMsg {
    /// Probe finished; the actor picks an output config and replies `Start`.
    Ready {
        token: u64,
        source_sample_rate: Option<u32>,
        seekable: bool,
        /// Read off the probed container, so a service that transcodes and
        /// drops the tags reports no gain rather than a stale one.
        replay_gain: config::ReplayGainInfo,
    },
    /// Natural end of the source. The worker stays parked and seekable. The
    /// epoch identifies which ring generation ended, so an `Eof` that races a
    /// seek can't end the new ring.
    Eof { token: u64, epoch: u64 },
    /// A coarse seek landed at `position`, which may differ from the requested
    /// target by a keyframe or granule boundary.
    Seeked {
        token: u64,
        epoch: u64,
        position: Duration,
    },
    /// Source construction / probe / codec setup failed before playback.
    Failed { token: u64, error: Failure },
}

pub(crate) struct WorkerHandle {
    pub cmd_tx: Sender<WorkerCmd>,
    pub join: std::thread::JoinHandle<()>,
}

pub(crate) fn spawn(
    token: u64,
    factory: SourceFactory,
    speed: Arc<std::sync::atomic::AtomicU32>,
    msg_tx: Sender<ActorMsg>,
) -> std::io::Result<WorkerHandle> {
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
    let join = std::thread::Builder::new()
        .name(format!("kopuz-decode-{token}"))
        .spawn(move || {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run(token, factory, &speed, &msg_tx, &cmd_rx)
            }));
            if outcome.is_err() {
                tracing::error!(token, "decode worker panicked");
                let _ = msg_tx.send(ActorMsg::Worker(WorkerMsg::Failed {
                    token,
                    error: "decode worker panicked".to_string().into(),
                }));
            }
        })?;
    Ok(WorkerHandle { cmd_tx, join })
}

/// Per-ring decode state, replaced whole on every `Start`/`Seek`: the ring
/// halves, the output config the ring was sized for (decode converts to it),
/// and the generation the actor filters stale `Eof`s by.
struct Output {
    producer: rtrb::Producer<f32>,
    written: Arc<AtomicU64>,
    channels: usize,
    sample_rate: u32,
    epoch: u64,
    /// Head-of-track silence still to drop; `None` once audio starts, the cap
    /// is spent, or a seek replaced the ring.
    lead: Option<LeadTrim>,
    /// Source time, in seconds, of the next frame to decode.
    clock: f64,
    /// Source time of the first frame to play. The seek lands on or before
    /// it, so decode drops the frames in between. Set for a mix's incoming
    /// deck, whose beats must line up with the outgoing one.
    entry: Option<f64>,
    /// A planned mix this ring plays; a seek drops it with the ring.
    mix: Option<MixPhase>,
    /// Input frames the mix decks read beyond what they wrote, published to
    /// `drift` so position follows the track, not the ring.
    drift_frames: f64,
    drift: Arc<MixDrift>,
}

enum MixPhase {
    /// The outgoing deck waits for its source time `at`, in seconds. Until
    /// then `lead_in`, the incoming deck of the mix before, plays on.
    Armed {
        at: f64,
        start: MixStart,
        deck: Deck,
        lead_in: Option<Deck>,
    },
    Live(Deck),
}

impl MixPhase {
    fn done(&self) -> bool {
        matches!(self, Self::Live(deck) if deck.done())
    }
}

struct LeadTrim {
    played: Arc<AtomicU64>,
    /// Interleaved samples that may still be dropped.
    budget: usize,
}

/// Reused per-packet conversion buffers so steady-state decode allocates
/// nothing. Owned by `run`; each is cleared and refilled per packet.
#[derive(Default)]
struct Scratch {
    interleaved: Vec<f32>,
    converted: Vec<f32>,
    resampled: Vec<f32>,
}

enum FlowChange {
    /// A seek arrived: pre-seek output must be discarded.
    Seeked,
    /// A seek failed post-EOF; rebuild the reader from the buffered source
    /// then seek to this target (see `reprobe_from_buffer`).
    Reprobe(Duration),
    /// Stop requested or the actor went away.
    Exit,
}

enum SeekOutcome {
    Done(Option<Duration>),
    /// `format.seek` failed because the reader is past EOF (Matroska can't seek
    /// there); the caller must re-probe the buffered source and retry.
    NeedsReprobe(Duration),
}

type SharedMediaSource = Arc<Mutex<Option<Box<dyn MediaSource>>>>;

struct ReclaimableSource {
    inner: SharedMediaSource,
    seekable: bool,
    byte_len: Option<u64>,
}

impl ReclaimableSource {
    fn new(source: Box<dyn MediaSource>) -> (Self, SharedMediaSource) {
        let seekable = source.is_seekable();
        let byte_len = source.byte_len();
        let inner = Arc::new(Mutex::new(Some(source)));
        let handle = Arc::clone(&inner);
        (
            Self {
                inner,
                seekable,
                byte_len,
            },
            handle,
        )
    }
}

impl Read for ReclaimableSource {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| std::io::Error::other("media source lock poisoned"))?;
        match guard.as_mut() {
            Some(src) => src.read(buf),
            None => Err(std::io::Error::other("media source reclaimed")),
        }
    }
}

impl std::io::Seek for ReclaimableSource {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| std::io::Error::other("media source lock poisoned"))?;
        match guard.as_mut() {
            Some(src) => src.seek(pos),
            None => Err(std::io::Error::other("media source reclaimed")),
        }
    }
}

impl MediaSource for ReclaimableSource {
    fn is_seekable(&self) -> bool {
        self.seekable
    }

    fn byte_len(&self) -> Option<u64> {
        self.byte_len
    }
}

struct OpenedPipeline {
    format: Box<dyn FormatReader>,
    track_id: u32,
    time_base: Option<TimeBase>,
    track_duration: Option<u64>,
    audio_params: AudioCodecParameters,
    source_sample_rate: Option<u32>,
    decoder: Box<dyn AudioDecoder>,
    kind: crate::decoder::DecoderKind,
}

#[derive(Debug)]
struct ProbeFailure {
    message: String,
    try_ffmpeg: bool,
    replay_gain: config::ReplayGainInfo,
}

fn probe_and_open(
    source: Box<dyn MediaSource>,
    hint: &Hint,
) -> Result<OpenedPipeline, ProbeFailure> {
    let mss = MediaSourceStream::new(source, Default::default());
    let mut format: Box<dyn FormatReader> = symphonia::default::get_probe()
        .probe(
            hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| ProbeFailure {
            try_ffmpeg: matches!(e, symphonia::core::errors::Error::Unsupported(_)),
            message: format!("symphonia probe error: {e}"),
            replay_gain: config::ReplayGainInfo::default(),
        })?;

    let replay_gain = replaygain::from_format(format.as_mut());

    let Some(track) = format.first_track(TrackType::Audio) else {
        return Err(ProbeFailure {
            message: "no supported audio tracks found".to_string(),
            try_ffmpeg: true,
            replay_gain,
        });
    };
    let track_id = track.id;
    let time_base = track.time_base;
    let track_duration = track.num_frames;

    let Some(audio_params) = audio_params_for_track(track) else {
        return Err(ProbeFailure {
            message: "no audio codec parameters".to_string(),
            try_ffmpeg: true,
            replay_gain,
        });
    };
    let source_sample_rate = audio_params.sample_rate;

    let (decoder, kind) =
        crate::decoder::audio_decoder(&audio_params, &AudioDecoderOptions::default()).map_err(
            |e| ProbeFailure {
                try_ffmpeg: matches!(e, symphonia::core::errors::Error::Unsupported(_)),
                message: format!("symphonia codec error: {e}"),
                replay_gain,
            },
        )?;

    Ok(OpenedPipeline {
        format,
        track_id,
        time_base,
        track_duration,
        audio_params,
        source_sample_rate,
        decoder,
        kind,
    })
}

fn borrow_source<T>(
    handle: &SharedMediaSource,
    convert: impl FnOnce(&mut dyn MediaSource) -> Result<T, crate::ffmpeg::FallbackError>,
) -> Result<T, crate::ffmpeg::FallbackError> {
    use crate::ffmpeg::FallbackError::Failed;
    let mut guard = handle
        .lock()
        .map_err(|_| Failed("media source lock poisoned".to_string()))?;
    let source = guard
        .as_mut()
        .ok_or_else(|| Failed("media source reclaimed".to_string()))?;
    let read_to = source
        .stream_position()
        .map_err(|error| Failed(format!("source position unknown: {error}")))?;
    let converted = convert(&mut **source);
    if let Err(error) = source.seek(SeekFrom::Start(read_to)) {
        tracing::warn!(%error, "could not rewind the source after converting it");
    }
    converted
}

fn converted_len(opened: &OpenedPipeline, rate: Option<u32>) -> Option<u64> {
    let track = opened.format.first_track(TrackType::Audio)?;
    let length = Timestamp::try_from(track.duration?.get()).ok()?;
    let seconds = track.time_base?.calc_time(length)?.as_secs_f64();
    let frame_len = opened.audio_params.channels.as_ref()?.count() * size_of::<f32>();
    Some((seconds * f64::from(rate?)) as u64 * frame_len as u64)
}

fn run(
    token: u64,
    factory: SourceFactory,
    speed: &std::sync::atomic::AtomicU32,
    msg_tx: &Sender<ActorMsg>,
    cmd_rx: &Receiver<WorkerCmd>,
) {
    let send = |msg: WorkerMsg| {
        let _ = msg_tx.send(ActorMsg::Worker(msg));
    };
    let fail = |error: Failure| {
        tracing::error!(token, error = %error, "decode worker failed");
        send(WorkerMsg::Failed { token, error });
    };

    let (source, mut hint) = match factory() {
        Ok(parts) => parts,
        Err(e) => return fail(Failure::opening(&e)),
    };
    let seekable = source.is_seekable();

    let (probe_source, reclaim) = if seekable {
        let (wrapped, handle) = ReclaimableSource::new(source);
        (Box::new(wrapped) as Box<dyn MediaSource>, Some(handle))
    } else {
        (source, None)
    };

    let cancelled = || {
        matches!(
            cmd_rx.try_recv(),
            Ok(WorkerCmd::Stop) | Err(TryRecvError::Disconnected)
        )
    };
    let mut fallback_replay_gain = config::ReplayGainInfo::default();
    let opened = match probe_and_open(probe_source, &hint) {
        Ok(mut opened) => {
            let flac32 = is_32bit_stereo_flac(&opened.audio_params);
            let upgrade = if flac32 {
                Some((crate::ffmpeg::PcmCodec::S32Le, "FLAC"))
            } else if is_implicit_sbr_aac(&opened.audio_params, opened.source_sample_rate) {
                Some((crate::ffmpeg::PcmCodec::F32Le, "HE-AAC"))
            } else if is_surround_vorbis(&opened.audio_params) {
                Some((crate::ffmpeg::PcmCodec::F32Le, "Vorbis"))
            } else {
                None
            };
            if let Some((pcm_codec, label)) = upgrade
                && (flac32 || crate::ffmpeg::is_available())
                && let Some(reclaim_handle) = reclaim.as_ref()
            {
                fallback_replay_gain = replaygain::from_format(opened.format.as_mut());
                let original_rate = opened.source_sample_rate;
                let wav_rate =
                    original_rate.map(|rate| if label == "HE-AAC" { rate * 2 } else { rate });
                let expected_len = converted_len(&opened, wav_rate);
                let converted = borrow_source(reclaim_handle, |source| {
                    crate::ffmpeg::transcode_to_wav_with_codec(
                        source,
                        pcm_codec,
                        expected_len,
                        &cancelled,
                    )
                });
                match converted {
                    Ok((wav_source, wav_hint)) => match probe_and_open(wav_source, &wav_hint) {
                        Ok(upgraded) => {
                            hint = wav_hint;
                            tracing::info!(
                                token,
                                codec = label,
                                sample_rate = ?upgraded.source_sample_rate,
                                "upgraded stream via lossless ffmpeg decode path"
                            );
                            upgraded
                        }
                        Err(wav_err) if flac32 => return fail(flac32_failure(&wav_err.message)),
                        Err(wav_err) => {
                            tracing::warn!(
                                token,
                                codec = label,
                                error = %wav_err.message,
                                "ffmpeg upgrade probe failed; using native decoder"
                            );
                            opened
                        }
                    },
                    Err(crate::ffmpeg::FallbackError::Cancelled) => {
                        tracing::debug!(token, "ffmpeg decode upgrade cancelled");
                        return;
                    }
                    Err(err) if flac32 => return fail(flac32_failure(&err)),
                    Err(err) => {
                        tracing::warn!(
                            token,
                            codec = label,
                            error = %err,
                            "ffmpeg decode upgrade failed; using native decoder"
                        );
                        opened
                    }
                }
            } else if flac32 {
                return fail(flac32_failure(&"the stream cannot be read twice"));
            } else {
                opened
            }
        }
        Err(primary_err) => {
            if !primary_err.try_ffmpeg {
                return fail(Failure::from(primary_err.message));
            }
            fallback_replay_gain = primary_err.replay_gain;
            let reclaimed = reclaim.and_then(|handle| handle.lock().ok()?.take());
            let Some(original_source) = reclaimed else {
                return fail(Failure::from(primary_err.message));
            };
            match crate::ffmpeg::transcode_to_wav(original_source, &cancelled) {
                Ok((wav_source, wav_hint)) => {
                    hint = wav_hint;
                    match probe_and_open(wav_source, &hint) {
                        Ok(opened) => {
                            tracing::info!(token, "decoded unsupported format via ffmpeg fallback");
                            opened
                        }
                        Err(wav_err) => {
                            return fail(Failure::from(format!(
                                "{} (ffmpeg fallback probe failed: {})",
                                primary_err.message, wav_err.message
                            )));
                        }
                    }
                }
                Err(crate::ffmpeg::FallbackError::Cancelled) => {
                    tracing::debug!(token, "ffmpeg decode fallback cancelled");
                    return;
                }
                Err(crate::ffmpeg::FallbackError::NotAvailable) => {
                    tracing::debug!(token, "ffmpeg not found for decode fallback");
                    return fail(Failure::from(primary_err.message));
                }
                Err(crate::ffmpeg::FallbackError::Failed(ffmpeg_err)) => {
                    tracing::warn!(token, error = %ffmpeg_err, "ffmpeg decode fallback failed");
                    return fail(Failure::from(primary_err.message));
                }
            }
        }
    };

    let OpenedPipeline {
        mut format,
        mut track_id,
        mut time_base,
        track_duration,
        audio_params,
        source_sample_rate,
        mut decoder,
        kind,
    } = opened;
    let output_gain = match kind {
        crate::decoder::DecoderKind::Symphonia => 1.0,
        crate::decoder::DecoderKind::Libopus => {
            opus_output_gain(audio_params.extra_data.as_deref())
        }
    };
    let seek_policy = SeekPolicy::from_parts(time_base, track_duration, &audio_params, kind);

    let probed_rg = replaygain::from_format(format.as_mut());
    let replay_gain = if has_replay_gain(&probed_rg) {
        probed_rg
    } else {
        fallback_replay_gain
    };

    send(WorkerMsg::Ready {
        token,
        source_sample_rate,
        seekable,
        replay_gain,
    });

    let mut output = match cmd_rx.recv() {
        Ok(WorkerCmd::Start {
            producer,
            written,
            drift,
            channels,
            sample_rate,
            start_at,
            lead_trim,
            epoch,
            mix,
        }) => {
            let mut actual_start = start_at.unwrap_or_default();
            let mut entry = start_at.filter(|_| mix.is_some()).map(|t| t.as_secs_f64());
            if let Some(target) = start_at
                && seekable
            {
                let outcome = seek_reader(
                    format.as_mut(),
                    decoder.as_mut(),
                    track_id,
                    time_base,
                    target,
                    seek_policy,
                    None,
                );
                let (effective_target, landed) = match outcome {
                    SeekOutcome::Done(actual) => (target, actual),
                    SeekOutcome::NeedsReprobe(t) => {
                        match reprobe_from_buffer(format, &hint, decoder.as_mut(), t, seek_policy) {
                            Ok(reprobed) => {
                                format = reprobed.format;
                                track_id = reprobed.track_id;
                                time_base = reprobed.time_base;
                                (reprobed.target, reprobed.actual)
                            }
                            Err(e) => return fail(Failure::from(e)),
                        }
                    }
                };
                if let Some(actual) = landed {
                    actual_start = actual;
                    if mix.is_none() {
                        if actual < effective_target
                            && effective_target.saturating_sub(actual) <= ACCURATE_SEEK_TRIM
                        {
                            entry = Some(effective_target.as_secs_f64());
                        } else if actual != target {
                            send(WorkerMsg::Seeked {
                                token,
                                epoch,
                                position: actual,
                            });
                        }
                    }
                }
            }
            let cap = super::LEADING_SILENCE_CAP.as_secs_f64() * sample_rate as f64;
            Output {
                producer,
                written,
                channels,
                sample_rate,
                epoch,
                lead: lead_trim.map(|played| LeadTrim {
                    played,
                    budget: cap as usize * channels,
                }),
                clock: actual_start.as_secs_f64(),
                entry,
                mix: mix.map(|mix| {
                    MixPhase::Live(Deck::new(mix, Side::Incoming, sample_rate, channels))
                }),
                drift_frames: 0.0,
                drift,
            }
        }
        _ => return,
    };

    let mut scratch = Scratch::default();
    let mut resampler = SincResampler::default();
    let mut lead = Vec::new();
    let mut mixed = Vec::new();

    macro_rules! reprobe_or_fail {
        ($target:expr) => {
            match reprobe_from_buffer(format, &hint, decoder.as_mut(), $target, seek_policy) {
                Ok(reprobed) => {
                    format = reprobed.format;
                    track_id = reprobed.track_id;
                    time_base = reprobed.time_base;
                    resampler.reset();
                    apply_seek_landing(
                        token,
                        output.epoch,
                        reprobed.target,
                        reprobed.actual,
                        &mut output,
                        msg_tx,
                    );
                    continue;
                }
                Err(e) => return fail(Failure::from(e)),
            }
        };
    }
    macro_rules! park_and_handle {
        () => {{
            let outcome = park_at_eof(
                token,
                msg_tx,
                cmd_rx,
                &mut output,
                &mut resampler,
                format.as_mut(),
                decoder.as_mut(),
                track_id,
                time_base,
                seek_policy,
            );
            match outcome {
                ParkOutcome::Resume => continue,
                ParkOutcome::Reprobe(t) => reprobe_or_fail!(t),
                ParkOutcome::Exit => return,
            }
        }};
    }

    macro_rules! flush_resampler_and_eof {
        () => {{
            resampler.flush(&mut scratch.resampled);
            if !scratch.resampled.is_empty() {
                if output_gain != 1.0 {
                    for sample in scratch.resampled.iter_mut() {
                        *sample *= output_gain;
                    }
                }
                let speed_permille = speed.load(std::sync::atomic::Ordering::Relaxed);
                let frames_out = scratch.resampled.len() / output.channels.max(1);
                let tail_src_secs = (frames_out as f64 / f64::from(output.sample_rate.max(1)))
                    * (f64::from(speed_permille) / 1_000.0);
                let flush_start = (output.clock - tail_src_secs).max(0.0);
                let decoded_len = scratch.resampled.len();
                let samples = trim_lead(&mut output, &scratch.resampled);
                let samples = trim_to_entry(&mut output, samples, flush_start, speed_permille);
                let at = MixAt {
                    packet_start: flush_start,
                    skipped: decoded_len - samples.len(),
                    speed_permille,
                };
                let (head, tail) = mix_packet(&mut output, samples, at, &mut lead, &mut mixed);
                let change = write_all(
                    token,
                    msg_tx,
                    cmd_rx,
                    &mut output,
                    &mut resampler,
                    head,
                    format.as_mut(),
                    decoder.as_mut(),
                    track_id,
                    time_base,
                    seek_policy,
                )
                .or_else(|| {
                    write_all(
                        token,
                        msg_tx,
                        cmd_rx,
                        &mut output,
                        &mut resampler,
                        tail,
                        format.as_mut(),
                        decoder.as_mut(),
                        track_id,
                        time_base,
                        seek_policy,
                    )
                });
                match change {
                    None => {}
                    Some(FlowChange::Seeked) => continue,
                    Some(FlowChange::Reprobe(t)) => reprobe_or_fail!(t),
                    Some(FlowChange::Exit) => return,
                }
                publish_drift(&output, speed_permille);
            }
            send(WorkerMsg::Eof {
                token,
                epoch: output.epoch,
            });
            park_and_handle!()
        }};
    }

    loop {
        let change = drain_commands(
            token,
            msg_tx,
            cmd_rx,
            &mut output,
            &mut resampler,
            format.as_mut(),
            decoder.as_mut(),
            track_id,
            time_base,
            seek_policy,
        );
        match change {
            None => {}
            Some(FlowChange::Seeked) => continue,
            Some(FlowChange::Reprobe(t)) => reprobe_or_fail!(t),
            Some(FlowChange::Exit) => return,
        }

        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => flush_resampler_and_eof!(),
            Err(symphonia::core::errors::Error::IoError(ref e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                flush_resampler_and_eof!()
            }
            Err(symphonia::core::errors::Error::ResetRequired) => {
                decoder.reset();
                resampler.reset();
                continue;
            }
            Err(e) => {
                tracing::warn!(error = %e, "format error — ending track");
                flush_resampler_and_eof!()
            }
        };

        if packet.track_id != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(symphonia::core::errors::Error::DecodeError(e)) => {
                tracing::debug!(error = %e, "recoverable decode error — skipping packet");
                continue;
            }
            Err(e) => {
                tracing::error!(error = %e, "fatal decode error");
                flush_resampler_and_eof!()
            }
        };

        let speed_permille = speed.load(std::sync::atomic::Ordering::Relaxed);
        let packet_start = packet_seconds(&packet, time_base).unwrap_or(output.clock);
        output.clock =
            packet_start + decoded.frames() as f64 / f64::from(decoded.spec().rate().max(1));

        let samples = audio_buf_to_f32_interleaved(
            &decoded,
            output.channels,
            output.sample_rate,
            speed_permille,
            &mut scratch,
            &mut resampler,
        );
        if output_gain != 1.0 {
            for sample in samples.iter_mut() {
                *sample *= output_gain;
            }
        }

        let decoded_len = samples.len();
        let samples = trim_lead(&mut output, samples);
        let samples = trim_to_entry(&mut output, samples, packet_start, speed_permille);
        let at = MixAt {
            packet_start,
            skipped: decoded_len - samples.len(),
            speed_permille,
        };
        let (head, tail) = mix_packet(&mut output, samples, at, &mut lead, &mut mixed);

        let change = write_all(
            token,
            msg_tx,
            cmd_rx,
            &mut output,
            &mut resampler,
            head,
            format.as_mut(),
            decoder.as_mut(),
            track_id,
            time_base,
            seek_policy,
        )
        .or_else(|| {
            write_all(
                token,
                msg_tx,
                cmd_rx,
                &mut output,
                &mut resampler,
                tail,
                format.as_mut(),
                decoder.as_mut(),
                track_id,
                time_base,
                seek_policy,
            )
        });
        match change {
            None => {}
            Some(FlowChange::Seeked) => continue,
            Some(FlowChange::Reprobe(t)) => reprobe_or_fail!(t),
            Some(FlowChange::Exit) => return,
        }
        publish_drift(&output, speed_permille);

        // The outgoing deck played its whole mix: the track ends here.
        if output.mix.as_ref().is_some_and(MixPhase::done) {
            send(WorkerMsg::Eof {
                token,
                epoch: output.epoch,
            });
            park_and_handle!()
        }
    }
}

/// Source time of a packet's first frame, when the track has a time base.
fn packet_seconds(packet: &Packet, time_base: Option<TimeBase>) -> Option<f64> {
    let time_base = time_base?;
    let ticks = packet.pts.get() as f64;
    Some(ticks * f64::from(time_base.numer.get()) / f64::from(time_base.denom.get()))
}

/// Where a decoded packet sits on the source timeline.
struct MixAt {
    /// Source time of the packet's first frame, in seconds.
    packet_start: f64,
    /// Interleaved samples `trim_lead` dropped from its head.
    skipped: usize,
    speed_permille: u32,
}

/// Splits a packet into the part written before the outgoing deck's mix and
/// the part that deck rendered into `mixed`. When the deck's `at` falls inside
/// the packet, the split is the first frame at or past it, and its ring index
/// is published so the callback can bring the incoming deck in there. Before
/// the split, a lead-in deck renders into `lead`.
fn mix_packet<'a>(
    output: &mut Output,
    samples: &'a [f32],
    at: MixAt,
    lead: &'a mut Vec<f32>,
    mixed: &'a mut Vec<f32>,
) -> (&'a [f32], &'a [f32]) {
    let mix_at = match output.mix.as_mut() {
        None => return (samples, &[]),
        Some(MixPhase::Live(deck)) => {
            output.drift_frames += play_deck(deck, samples, mixed);
            return (&[], mixed);
        }
        Some(MixPhase::Armed { at, .. }) => *at,
    };

    let channels = output.channels.max(1);
    let rate = f64::from(output.sample_rate) * f64::from(super::SPEED_NORMAL)
        / f64::from(at.speed_permille.max(1));
    let frames = frames_until(mix_at - at.packet_start, rate);
    let split = (frames * channels)
        .saturating_sub(at.skipped)
        .min(samples.len());
    let (head, rest) = samples.split_at(split);

    let head: &[f32] = match output.mix.as_mut() {
        Some(MixPhase::Armed {
            lead_in: Some(deck),
            ..
        }) => {
            output.drift_frames += play_deck(deck, head, lead);
            lead
        }
        _ => head,
    };
    if rest.is_empty() {
        return (head, &[]);
    }

    // The lead-in's carry, under two frames, ends with it.
    let Some(MixPhase::Armed {
        start, mut deck, ..
    }) = output.mix.take()
    else {
        return (head, &[]);
    };
    start.set(output.written.load(Ordering::Relaxed) + head.len() as u64);
    output.drift_frames += play_deck(&mut deck, rest, mixed);
    output.mix = Some(MixPhase::Live(deck));
    (head, mixed)
}

/// Plays `input` through `deck`; returns the input frames it read beyond
/// the frames it wrote.
fn play_deck(deck: &mut Deck, input: &[f32], out: &mut Vec<f32>) -> f64 {
    let before = deck.drift();
    deck.process(input, out);
    deck.drift() - before
}

/// Publishes the decks' drift as source time, from the ring index the packet
/// just written ends at. A ring frame holds `speed_permille / SPEED_NORMAL`
/// frames of the track.
fn publish_drift(output: &Output, speed_permille: u32) {
    let rate = f64::from(output.sample_rate.max(1));
    let speed = f64::from(speed_permille) / f64::from(super::SPEED_NORMAL);
    let micros = output.drift_frames * speed / rate * 1e6;
    let index = output.written.load(Ordering::Relaxed);
    output.drift.publish(index, micros.round() as i64);
}

/// Float error in a frame offset; a split this close past a whole frame
/// stays on it.
const FRAME_NOISE: f64 = 1e-6;

/// Output frames from a packet's start to the first frame at or past
/// `seconds` into it.
fn frames_until(seconds: f64, rate: f64) -> usize {
    (seconds * rate - FRAME_NOISE).ceil().max(0.0) as usize
}

/// Drops an armed outgoing deck, back to its lead-in if one played.
fn disarm_mix(output: &mut Output) {
    let Some(MixPhase::Armed { start, lead_in, .. }) = output
        .mix
        .take_if(|phase| matches!(phase, MixPhase::Armed { .. }))
    else {
        return;
    };
    start.refuse();
    output.mix = lead_in.map(MixPhase::Live);
}

/// Arms the outgoing deck, or refuses when the decode has passed `at` or a
/// mix still runs. An incoming deck past its mix plays on until `at`; a plan
/// armed before is replaced.
fn arm_mix(output: &mut Output, at: Duration, mix: DeckMix, start: MixStart) {
    let at = at.as_secs_f64();
    // The clock sums float packet lengths; noise must not refuse a plan on the first undecoded frame.
    let frames_decoded_past = (output.clock - at) * f64::from(output.sample_rate);
    if frames_decoded_past > FRAME_NOISE {
        // The actor tracks only this plan; an earlier armed one must not start unseen.
        disarm_mix(output);
        start.refuse();
        return;
    }
    let lead_in = match output.mix.take() {
        None => None,
        Some(MixPhase::Armed { lead_in, .. }) => lead_in,
        Some(MixPhase::Live(deck)) if deck.holding() => Some(deck),
        Some(running) => {
            output.mix = Some(running);
            start.refuse();
            return;
        }
    };
    let deck = Deck::new(mix, Side::Outgoing, output.sample_rate, output.channels);
    start.arm();
    output.mix = Some(MixPhase::Armed {
        at,
        start,
        deck,
        lead_in,
    });
}

enum ParkOutcome {
    Resume,
    /// A seek failed post-EOF; the main loop must re-probe then resume.
    Reprobe(Duration),
    Exit,
}

/// Block on the command channel with the reader alive so a later seek can
/// resume this session in place.
#[allow(clippy::too_many_arguments)]
fn park_at_eof(
    token: u64,
    msg_tx: &Sender<ActorMsg>,
    cmd_rx: &Receiver<WorkerCmd>,
    output: &mut Output,
    resampler: &mut SincResampler,
    format: &mut dyn FormatReader,
    decoder: &mut dyn AudioDecoder,
    track_id: u32,
    time_base: Option<TimeBase>,
    seek_policy: SeekPolicy,
) -> ParkOutcome {
    loop {
        match cmd_rx.recv() {
            Ok(WorkerCmd::Seek {
                target,
                producer,
                written,
                drift,
                channels,
                sample_rate,
                epoch,
            }) => {
                let prev_clock = output.clock;
                resampler.reset();
                *output = Output {
                    producer,
                    written,
                    channels,
                    sample_rate,
                    epoch,
                    lead: None,
                    clock: target.as_secs_f64(),
                    entry: None,
                    mix: None,
                    drift_frames: 0.0,
                    drift,
                };
                return match seek_reader(
                    format,
                    decoder,
                    track_id,
                    time_base,
                    target,
                    seek_policy,
                    Some(prev_clock),
                ) {
                    SeekOutcome::Done(actual) => {
                        apply_seek_landing(token, epoch, target, actual, output, msg_tx);
                        ParkOutcome::Resume
                    }
                    SeekOutcome::NeedsReprobe(t) => ParkOutcome::Reprobe(t),
                };
            }
            Ok(WorkerCmd::Stop) | Err(_) => return ParkOutcome::Exit,
            // The track has ended; nothing is left to mix from.
            Ok(WorkerCmd::Mix { start, .. }) => start.refuse(),
            Ok(WorkerCmd::CancelMix) => {}
            Ok(WorkerCmd::Start { .. }) => {
                tracing::warn!("unexpected Start for an already-started decode worker");
            }
        }
    }
}

/// Apply one command to the decode state. `seeked` is set (not returned) so a
/// caller draining several commands can coalesce seeks into one `Seeked`.
#[allow(clippy::too_many_arguments)]
fn apply_command(
    token: u64,
    msg_tx: &Sender<ActorMsg>,
    cmd: WorkerCmd,
    output: &mut Output,
    resampler: &mut SincResampler,
    format: &mut dyn FormatReader,
    decoder: &mut dyn AudioDecoder,
    track_id: u32,
    time_base: Option<TimeBase>,
    seek_policy: SeekPolicy,
    seeked: &mut bool,
) -> Option<FlowChange> {
    match cmd {
        WorkerCmd::Seek {
            target,
            producer,
            written,
            drift,
            channels,
            sample_rate,
            epoch,
        } => {
            let prev_clock = output.clock;
            resampler.reset();
            *output = Output {
                producer,
                written,
                channels,
                sample_rate,
                epoch,
                lead: None,
                clock: target.as_secs_f64(),
                entry: None,
                mix: None,
                drift_frames: 0.0,
                drift,
            };
            match seek_reader(
                format,
                decoder,
                track_id,
                time_base,
                target,
                seek_policy,
                Some(prev_clock),
            ) {
                SeekOutcome::Done(actual) => {
                    apply_seek_landing(token, epoch, target, actual, output, msg_tx);
                    *seeked = true;
                    None
                }
                SeekOutcome::NeedsReprobe(t) => Some(FlowChange::Reprobe(t)),
            }
        }
        WorkerCmd::Stop => Some(FlowChange::Exit),
        WorkerCmd::Mix { at, mix, start } => {
            arm_mix(output, at, mix, start);
            None
        }
        WorkerCmd::CancelMix => {
            disarm_mix(output);
            None
        }
        WorkerCmd::Start { .. } => {
            tracing::warn!("unexpected Start for an already-started decode worker");
            None
        }
    }
}

/// Apply any pending commands without blocking.
#[allow(clippy::too_many_arguments)]
fn drain_commands(
    token: u64,
    msg_tx: &Sender<ActorMsg>,
    cmd_rx: &Receiver<WorkerCmd>,
    output: &mut Output,
    resampler: &mut SincResampler,
    format: &mut dyn FormatReader,
    decoder: &mut dyn AudioDecoder,
    track_id: u32,
    time_base: Option<TimeBase>,
    seek_policy: SeekPolicy,
) -> Option<FlowChange> {
    let mut seeked = false;
    loop {
        match cmd_rx.try_recv() {
            Ok(cmd) => {
                if let Some(change) = apply_command(
                    token,
                    msg_tx,
                    cmd,
                    output,
                    resampler,
                    format,
                    decoder,
                    track_id,
                    time_base,
                    seek_policy,
                    &mut seeked,
                ) {
                    return Some(change);
                }
            }
            Err(TryRecvError::Empty) => {
                return if seeked {
                    Some(FlowChange::Seeked)
                } else {
                    None
                };
            }
            Err(TryRecvError::Disconnected) => return Some(FlowChange::Exit),
        }
    }
}

/// Frames at the head of `samples` whose every sample is under the silence
/// threshold, at most `max_frames`.
fn silent_prefix(samples: &[f32], channels: usize, max_frames: usize) -> usize {
    samples
        .chunks_exact(channels.max(1))
        .take(max_frames)
        .take_while(|frame| {
            frame
                .iter()
                .all(|sample| sample.abs() < super::SILENCE_PEAK)
        })
        .count()
}

/// Drops the silent head of a track that starts through a smart crossfade.
/// Skipped samples count as written and played, like a seek forward, so the
/// position reflects the track's timeline and the drain check stays balanced.
fn trim_lead<'a>(output: &mut Output, samples: &'a [f32]) -> &'a [f32] {
    let Some(lead) = output.lead.as_mut() else {
        return samples;
    };

    let channels = output.channels.max(1);
    let skip = silent_prefix(samples, channels, lead.budget / channels) * channels;
    lead.budget -= skip;
    output.written.fetch_add(skip as u64, Ordering::Relaxed);
    lead.played.fetch_add(skip as u64, Ordering::Relaxed);

    // Audio began or the cap ran out: nothing more to drop.
    if skip < samples.len() || lead.budget == 0 {
        output.lead = None;
    }
    &samples[skip..]
}

/// Drops the frames before the entry from a packet starting at `packet_start`,
/// splitting the packet that straddles it like `mix_packet`.
fn trim_to_entry<'a>(
    output: &mut Output,
    samples: &'a [f32],
    packet_start: f64,
    speed_permille: u32,
) -> &'a [f32] {
    let Some(entry) = output.entry else {
        return samples;
    };

    let channels = output.channels.max(1);
    let rate = f64::from(output.sample_rate) * f64::from(super::SPEED_NORMAL)
        / f64::from(speed_permille.max(1));
    let skip = (frames_until(entry - packet_start, rate) * channels).min(samples.len());

    // The entry frame is in this packet or already passed.
    if skip < samples.len() {
        output.entry = None;
    }
    &samples[skip..]
}

/// Write the full sample block, backing off while the ring is full and
/// staying responsive to Seek/Stop.
#[allow(clippy::too_many_arguments)]
fn write_all(
    token: u64,
    msg_tx: &Sender<ActorMsg>,
    cmd_rx: &Receiver<WorkerCmd>,
    output: &mut Output,
    resampler: &mut SincResampler,
    samples: &[f32],
    format: &mut dyn FormatReader,
    decoder: &mut dyn AudioDecoder,
    track_id: u32,
    time_base: Option<TimeBase>,
    seek_policy: SeekPolicy,
) -> Option<FlowChange> {
    let mut offset = 0;
    while offset < samples.len() {
        if let Some(change) = drain_commands(
            token,
            msg_tx,
            cmd_rx,
            output,
            resampler,
            format,
            decoder,
            track_id,
            time_base,
            seek_policy,
        ) {
            return Some(change);
        }

        let available = output.producer.slots().min(samples.len() - offset);
        if available == 0 {
            match cmd_rx.recv_timeout(Duration::from_millis(100)) {
                Ok(cmd) => {
                    let mut seeked = false;
                    if let Some(change) = apply_command(
                        token,
                        msg_tx,
                        cmd,
                        output,
                        resampler,
                        format,
                        decoder,
                        track_id,
                        time_base,
                        seek_policy,
                        &mut seeked,
                    ) {
                        return Some(change);
                    }
                    if seeked {
                        return Some(FlowChange::Seeked);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Some(FlowChange::Exit),
            }
            continue;
        }
        let Ok(chunk) = output.producer.write_chunk_uninit(available) else {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        };
        let written = chunk.fill_from_iter(samples[offset..offset + available].iter().copied());
        offset += written;
        output.written.fetch_add(written as u64, Ordering::Relaxed);
    }
    None
}

/// Maximum distance a coarse seek may land before `target` that we trim
/// sample-accurately in the decoder instead of rebasing the playhead.
const ACCURATE_SEEK_TRIM: Duration = Duration::from_secs(15);

/// RFC 7845 §4.6 pre-roll decoded before the seek target on Opus streams.
const OPUS_SEEK_PREROLL: Duration = Duration::from_millis(160);

/// Seek threshold near the beginning of FLAC/MPEG tracks where rewinding and
/// re-probing from byte 0 avoids Symphonia 0.6 demuxer bugs (`FlacReader`
/// skipping `soft_reset` and `MpaReader::preseek_coarse` seeking into ID3v2).
const EARLY_REPROBE_THRESHOLD: Duration = Duration::from_secs(2);

/// Window at the start of MPEG tracks where `SeekMode::Accurate` prevents
/// `MpaReader::preseek_coarse` from stepping before `first_packet_pos`.
const MPEG_ACCURATE_SEEK_WINDOW: Duration = Duration::from_secs(5);

/// Fallback sanity ceiling for demuxer-reported seek timestamps when container
/// duration metadata is unavailable (rejects wrapped u64 underflow).
const FALLBACK_MAX_SEEK_TS: Duration = Duration::from_secs(86_400 * 30);

#[derive(Clone, Copy)]
struct SeekPolicy {
    preroll: Duration,
    is_flac: bool,
    is_mpeg: bool,
    max_sane_ts: Duration,
}

impl SeekPolicy {
    fn from_parts(
        time_base: Option<TimeBase>,
        track_duration: Option<u64>,
        audio_params: &AudioCodecParameters,
        kind: crate::decoder::DecoderKind,
    ) -> Self {
        // RFC 7845 §4.6: Opus needs pre-roll decoded after a reset so its
        // predictor/MDCT state converges before audible playback resumes.
        let preroll = match kind {
            crate::decoder::DecoderKind::Libopus => OPUS_SEEK_PREROLL,
            crate::decoder::DecoderKind::Symphonia => Duration::ZERO,
        };
        let is_flac = audio_params.codec == CODEC_ID_FLAC;
        let is_mpeg = matches!(
            audio_params.codec,
            CODEC_ID_MP1 | CODEC_ID_MP2 | CODEC_ID_MP3
        );
        let max_sane_ts = track_duration
            .and_then(|d| time_base?.calc_time(d.try_into().ok()?))
            .and_then(|t| {
                let nanos = t.as_nanos();
                (nanos > 0).then(|| {
                    Duration::new(
                        (nanos / 1_000_000_000).min(u64::MAX as i128) as u64,
                        (nanos % 1_000_000_000) as u32,
                    )
                })
            })
            .map(|d| d.saturating_add(Duration::from_secs(600)))
            .unwrap_or(FALLBACK_MAX_SEEK_TS);
        Self {
            preroll,
            is_flac,
            is_mpeg,
            max_sane_ts,
        }
    }

    fn starts_from_zero(&self, target: Duration) -> bool {
        target.saturating_sub(self.preroll).is_zero()
            || ((self.is_flac || self.is_mpeg) && target < EARLY_REPROBE_THRESHOLD)
    }
}

fn has_replay_gain(rg: &config::ReplayGainInfo) -> bool {
    rg.track_gain_db.is_some()
        || rg.album_gain_db.is_some()
        || rg.loudness_db.is_some()
        || rg.track_peak.is_some()
        || rg.album_peak.is_some()
}

fn time_to_duration(t: Time, target: Duration, max_sane_ts: Duration) -> Option<Duration> {
    let nanos = t.as_nanos();
    if nanos <= 0 {
        return Some(Duration::ZERO);
    }
    let secs = u64::try_from(nanos / 1_000_000_000).ok()?;
    let subsec_nanos = (nanos % 1_000_000_000) as u32;
    let dur = Duration::new(secs, subsec_nanos);
    let ceiling = max_sane_ts.max(target.saturating_add(Duration::from_secs(600)));
    (dur <= ceiling).then_some(dur)
}

fn apply_seek_landing(
    token: u64,
    epoch: u64,
    target: Duration,
    actual: Option<Duration>,
    output: &mut Output,
    msg_tx: &Sender<ActorMsg>,
) {
    let Some(actual) = actual else {
        return;
    };
    output.clock = actual.as_secs_f64();
    if actual < target && target.saturating_sub(actual) <= ACCURATE_SEEK_TRIM {
        output.entry = Some(target.as_secs_f64());
    } else if actual != target {
        let _ = msg_tx.send(ActorMsg::Worker(WorkerMsg::Seeked {
            token,
            epoch,
            position: actual,
        }));
    }
}

fn seek_reader(
    format: &mut dyn FormatReader,
    decoder: &mut dyn AudioDecoder,
    track_id: u32,
    time_base: Option<TimeBase>,
    target: Duration,
    policy: SeekPolicy,
    current_clock: Option<f64>,
) -> SeekOutcome {
    if policy.starts_from_zero(target) {
        return if current_clock.is_none() {
            decoder.reset();
            SeekOutcome::Done(Some(Duration::ZERO))
        } else {
            SeekOutcome::NeedsReprobe(target)
        };
    }

    // Symphonia 0.6's FlacReader skips `soft_reset()` when a seek lands on a
    // frame boundary, leaving the pre-seek `last_seq` intact so backward seeks
    // reject frames and jump forward. Re-probing gives a clean parser state.
    if policy.is_flac && current_clock.is_some_and(|clock| target.as_secs_f64() < clock) {
        return SeekOutcome::NeedsReprobe(target);
    }

    let seek_target = target.saturating_sub(policy.preroll);
    let time = Time::try_from_secs_f64(seek_target.as_secs_f64()).unwrap_or_default();
    let seek_to = SeekTo::Time {
        time,
        track_id: Some(track_id),
    };
    let mode = if policy.is_mpeg && seek_target < MPEG_ACCURATE_SEEK_WINDOW {
        SeekMode::Accurate
    } else {
        SeekMode::Coarse
    };

    let seek_result =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| format.seek(mode, seek_to)));
    match seek_result {
        Ok(Ok(seeked_to)) => {
            decoder.reset();
            let actual = time_base
                .and_then(|tb| tb.calc_time(seeked_to.actual_ts))
                .and_then(|t| time_to_duration(t, target, policy.max_sane_ts));
            if policy.is_flac && current_clock.is_some() && actual == Some(Duration::ZERO) {
                return SeekOutcome::NeedsReprobe(target);
            }
            SeekOutcome::Done(actual)
        }

        Ok(Err(e)) => {
            tracing::warn!(error = %e, "seek error; re-probing from buffered source");
            SeekOutcome::NeedsReprobe(target)
        }
        Err(_) => {
            tracing::warn!(
                "seek panicked inside symphonia demuxer; re-probing from buffered source"
            );
            decoder.reset();
            SeekOutcome::NeedsReprobe(target)
        }
    }
}

/// Rebuild the format reader from its own (rewound) source so it can seek
/// again. symphonia's Matroska demuxer can't seek past EOF, and FlacReader /
/// MpaReader have seek bugs near byte 0; re-probing the same bytes yields a
/// fresh reader positioned at the start. Reuses the buffered source
/// (`StreamBuffer` keeps the downloaded bytes) — no re-download or re-resolve.
struct Reprobed {
    format: Box<dyn FormatReader>,
    track_id: u32,
    time_base: Option<TimeBase>,
    target: Duration,
    actual: Option<Duration>,
}

fn reprobe_from_buffer(
    format: Box<dyn FormatReader>,
    hint: &Hint,
    decoder: &mut dyn AudioDecoder,
    target: Duration,
    policy: SeekPolicy,
) -> Result<Reprobed, String> {
    let mut mss = format.into_inner();
    mss.seek(SeekFrom::Start(0))
        .map_err(|e| format!("rewind for re-probe failed: {e}"))?;
    let mut format = symphonia::default::get_probe()
        .probe(
            hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| format!("re-probe failed: {e}"))?;
    let (track_id, time_base) = format
        .first_track(TrackType::Audio)
        .map(|t| (t.id, t.time_base))
        .ok_or_else(|| "no audio track after re-probe".to_string())?;

    if policy.starts_from_zero(target) {
        decoder.reset();
        return Ok(Reprobed {
            format,
            track_id,
            time_base,
            target,
            actual: Some(Duration::ZERO),
        });
    }

    for candidate in [target, target.saturating_sub(SEEK_BACKOFF)] {
        if let SeekOutcome::Done(actual) = seek_reader(
            format.as_mut(),
            decoder,
            track_id,
            time_base,
            candidate,
            policy,
            None,
        ) {
            return Ok(Reprobed {
                format,
                track_id,
                time_base,
                target: candidate,
                actual,
            });
        }
    }
    Err("seek after re-probe failed".to_string())
}

const SEEK_BACKOFF: Duration = Duration::from_millis(250);

pub(crate) fn is_he_aac_extra_data(extra: &[u8]) -> bool {
    if extra.len() < 2 {
        return false;
    }
    let aot = extra[0] >> 3;
    if matches!(aot, 5 | 29) {
        return true;
    }
    if aot != 2 {
        return false;
    }
    let sfi = ((extra[0] & 0x07) << 1) | (extra[1] >> 7);
    let mut bit_pos = if sfi == 15 { 5 + 4 + 24 + 4 } else { 5 + 4 + 4 };
    bit_pos += 3;
    let total_bits = extra.len() * 8;
    while bit_pos + 11 <= total_bits {
        let mut sync = 0u16;
        for b in 0..11 {
            let idx = (bit_pos + b) / 8;
            let shift = 7 - ((bit_pos + b) % 8);
            sync = (sync << 1) | u16::from((extra[idx] >> shift) & 1);
        }
        if sync == 0x2b7 {
            return true;
        }
        bit_pos += 1;
    }
    false
}

fn is_32bit_stereo_flac(params: &AudioCodecParameters) -> bool {
    params.codec == CODEC_ID_FLAC
        && params.bits_per_sample == Some(32)
        && params.channels.as_ref().is_some_and(|c| c.count() == 2)
}

fn flac32_failure(reason: &dyn std::fmt::Display) -> Failure {
    Failure::from(format!(
        "32-bit stereo FLAC needs ffmpeg to decode: {reason}"
    ))
}

fn is_implicit_sbr_aac(params: &AudioCodecParameters, decoded_rate: Option<u32>) -> bool {
    if params.codec != symphonia::core::codecs::audio::well_known::CODEC_ID_AAC {
        return false;
    }
    params
        .extra_data
        .as_deref()
        .is_some_and(is_he_aac_extra_data)
        || decoded_rate.is_some_and(|rate| rate <= 24_000)
}

fn is_surround_vorbis(params: &AudioCodecParameters) -> bool {
    params.codec == symphonia::core::codecs::audio::well_known::CODEC_ID_VORBIS
        && params.channels.as_ref().is_some_and(|c| c.count() > 2)
}

pub(crate) fn parse_opushead_channels(extra: &[u8]) -> Option<u8> {
    if extra.len() >= 10 && &extra[..8] == b"OpusHead" {
        Some(extra[9])
    } else {
        None
    }
}

/// Decode the OpusHead gain that the libopus adapter leaves unapplied, independently of ReplayGain.
fn opus_output_gain(extra: Option<&[u8]>) -> f32 {
    let Some(header) = extra.filter(|extra| extra.len() >= 19 && extra.starts_with(b"OpusHead"))
    else {
        return 1.0;
    };
    let q78 = i16::from_le_bytes([header[16], header[17]]);
    10.0_f32.powf(f32::from(q78) / (256.0 * 20.0))
}

pub(crate) fn audio_params_for_track(track: &Track) -> Option<AudioCodecParameters> {
    let mut audio_params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .cloned()?;

    if audio_params.channels.is_none() {
        let ch = audio_params
            .extra_data
            .as_deref()
            .and_then(parse_opushead_channels)
            .unwrap_or(2);
        audio_params.channels = Some(symphonia::core::audio::Channels::Discrete(ch as u16));
        if audio_params.sample_rate.is_none() {
            audio_params.sample_rate = Some(48_000);
        }
    }

    Some(audio_params)
}

fn audio_buf_to_f32_interleaved<'a>(
    buf: &GenericAudioBufferRef,
    target_channels: usize,
    target_sample_rate: u32,
    speed_permille: u32,
    scratch: &'a mut Scratch,
    resampler: &mut SincResampler,
) -> &'a mut [f32] {
    let source_sample_rate =
        ((u64::from(buf.spec().rate()) * u64::from(speed_permille)) / 1_000) as u32;
    let src_chans = buf.num_planes().max(1);

    scratch.interleaved.clear();
    buf.copy_to_vec_interleaved(&mut scratch.interleaved);

    let channels_converted = src_chans != target_channels;
    if channels_converted {
        let downmix = (target_channels <= 2)
            .then(|| Downmix::new(buf.spec().channels()))
            .flatten();
        match downmix {
            Some(downmix) => downmix.process(
                &scratch.interleaved,
                target_channels == 1,
                &mut scratch.converted,
            ),
            None => convert_channels(
                &scratch.interleaved,
                src_chans,
                target_channels,
                &mut scratch.converted,
            ),
        }
    }

    if source_sample_rate != 0 && source_sample_rate != target_sample_rate {
        let src = if channels_converted {
            &scratch.converted
        } else {
            &scratch.interleaved
        };
        resampler.process(
            src,
            target_channels,
            source_sample_rate,
            target_sample_rate,
            &mut scratch.resampled,
        );
        &mut scratch.resampled
    } else {
        if resampler.is_active() {
            resampler.reset();
        }
        if channels_converted {
            &mut scratch.converted
        } else {
            &mut scratch.interleaved
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicU64;
    use std::time::Duration;

    use super::super::mix::{DeckMix, MixMark, MixStart, TEST_FILTERS, flat_curves};
    use super::{Output, arm_mix, frames_until};

    fn output_at(clock: f64) -> Output {
        let (producer, _consumer) = rtrb::RingBuffer::new(16);
        Output {
            producer,
            written: Arc::new(AtomicU64::new(0)),
            channels: 2,
            sample_rate: 44_100,
            epoch: 0,
            lead: None,
            clock,
            entry: None,
            mix: None,
            drift_frames: 0.0,
            drift: Arc::default(),
        }
    }

    fn a_mix() -> DeckMix {
        let step = Duration::from_millis(100);
        DeckMix::new(flat_curves(2), TEST_FILTERS, step, step).expect("valid mix")
    }

    fn arm_at(clock: f64, at: Duration) -> MixMark {
        let start = MixStart::pending();
        arm_mix(&mut output_at(clock), at, a_mix(), start.clone());
        start.mark()
    }

    #[test]
    fn a_plan_at_the_first_undecoded_frame_is_armed() {
        // 0.1 s plus 8820 frames at 44.1 kHz sums to 0.30000000000000004.
        let clock = 0.1 + 8_820.0 / 44_100.0;
        assert!(clock > 0.3);
        assert_eq!(arm_at(clock, Duration::from_millis(300)), MixMark::Armed);
        // A frame already decoded stays refused.
        assert_eq!(arm_at(clock, Duration::from_millis(299)), MixMark::Refused);
    }

    #[test]
    fn a_mix_splits_on_the_first_frame_at_or_past_its_start() {
        // 0.48 frames in: frame 0 is still before the start.
        assert_eq!(frames_until(10e-6, 48_000.0), 1);
        assert_eq!(frames_until(0.0, 48_000.0), 0);
        // Float noise around a whole frame must not push it one later.
        assert_eq!(frames_until(3.0 - 2.9, 44_100.0), 4_410);
        assert_eq!(frames_until(-0.5, 44_100.0), 0);
    }

    #[test]
    fn a_refused_replacement_drops_the_plan_it_replaces() {
        let mut output = output_at(0.0);
        let first = MixStart::pending();
        arm_mix(&mut output, Duration::from_secs(5), a_mix(), first.clone());
        assert_eq!(first.mark(), MixMark::Armed);

        output.clock = 6.0;
        let second = MixStart::pending();
        arm_mix(&mut output, Duration::from_secs(1), a_mix(), second.clone());

        assert_eq!(second.mark(), MixMark::Refused);
        assert!(output.mix.is_none(), "the actor tracks no plan any more");
    }

    #[test]
    fn time_to_duration_clamps_negative_and_rejects_overflow() {
        use super::{FALLBACK_MAX_SEEK_TS, time_to_duration};
        use symphonia::core::units::Time;

        // Negative Time (e.g. MP3 LAME delay / Vorbis pre-roll) must clamp to 0,
        // not turn into +25ms via Time::parts() magnitude nanos.
        let neg = Time::try_from_nanos_i128(-25_056_689).expect("negative time");
        assert_eq!(
            time_to_duration(neg, Duration::ZERO, FALLBACK_MAX_SEEK_TS),
            Some(Duration::ZERO)
        );

        let zero = Time::default();
        assert_eq!(
            time_to_duration(zero, Duration::ZERO, FALLBACK_MAX_SEEK_TS),
            Some(Duration::ZERO)
        );

        let normal = Time::try_from_secs_f64(12.5).expect("normal time");
        assert_eq!(
            time_to_duration(normal, Duration::from_secs(12), Duration::from_secs(300)),
            Some(Duration::from_millis(12_500))
        );

        // Wrapped u64 underflow (~42.8 trillion seconds) must be rejected.
        let overflow = Time::try_from_secs_f64(4.28e13).expect("overflow time");
        assert_eq!(
            time_to_duration(overflow, Duration::ZERO, Duration::from_secs(300)),
            None
        );
    }

    /// Build a valid mono 44.1 kHz 16-bit FLAC stream with constant subframes and a
    /// dense SeekTable (every 10 blocks) that reproduces Symphonia 0.6's
    /// `FlacReader::seek` `soft_reset` bug on backward seeks to 0:00 / 0:01.
    fn synthetic_flac_bytes(num_blocks: usize) -> Vec<u8> {
        fn crc8(data: &[u8]) -> u8 {
            let mut crc = 0u8;
            for &b in data {
                crc ^= b;
                for _ in 0..8 {
                    crc = if (crc & 0x80) != 0 {
                        (crc << 1) ^ 0x07
                    } else {
                        crc << 1
                    };
                }
            }
            crc
        }

        fn crc16(data: &[u8]) -> u16 {
            let mut crc = 0u16;
            for &b in data {
                crc ^= u16::from(b) << 8;
                for _ in 0..8 {
                    crc = if (crc & 0x8000) != 0 {
                        (crc << 1) ^ 0x8005
                    } else {
                        crc << 1
                    };
                }
            }
            crc
        }

        fn utf8_varint(val: u64, out: &mut Vec<u8>) {
            if val < 0x80 {
                out.push(val as u8);
            } else if val < 0x800 {
                out.push(0xC0 | ((val >> 6) as u8));
                out.push(0x80 | ((val & 0x3F) as u8));
            } else if val < 0x10000 {
                out.push(0xE0 | ((val >> 12) as u8));
                out.push(0x80 | (((val >> 6) & 0x3F) as u8));
                out.push(0x80 | ((val & 0x3F) as u8));
            } else {
                out.push(0xF0 | ((val >> 18) as u8));
                out.push(0x80 | (((val >> 12) & 0x3F) as u8));
                out.push(0x80 | (((val >> 6) & 0x3F) as u8));
                out.push(0x80 | ((val & 0x3F) as u8));
            }
        }

        let block_size: u16 = 4096;
        let sample_rate: u32 = 44_100;
        let total_samples = (num_blocks as u64) * u64::from(block_size);

        // Pre-build frames so we know exact relative byte offsets for SEEKTABLE.
        let mut frames_buf = Vec::new();
        let mut frame_offsets = Vec::with_capacity(num_blocks);
        for block_idx in 0..num_blocks {
            frame_offsets.push(frames_buf.len() as u64);
            let frame_start = frames_buf.len();
            // Fixed-blocksize sync code 0xFFF8
            frames_buf.push(0xFF);
            frames_buf.push(0xF8);
            // Block size 0b1100 = 4096, sample rate 0b1001 = 44.1 kHz
            frames_buf.push(0xC9);
            // Channels 0b0000 = 1ch (mono), sample size 0b100 = 16-bit, reserved 0
            frames_buf.push(0x08);
            // Frame number (fixed block size)
            utf8_varint(block_idx as u64, &mut frames_buf);
            let hdr_crc = crc8(&frames_buf[frame_start..]);
            frames_buf.push(hdr_crc);
            // Subframe: 0 (pad) | 000000 (CONSTANT) | 0 (no wasted bits) = 0x00,
            // followed by 16-bit signed constant sample value (unique per block).
            frames_buf.push(0x00);
            let val = ((block_idx as i16).wrapping_mul(17)).to_be_bytes();
            frames_buf.extend_from_slice(&val);
            let frame_crc = crc16(&frames_buf[frame_start..]);
            frames_buf.extend_from_slice(&frame_crc.to_be_bytes());
        }

        // Dense seekpoints every 10 blocks (~0.93s), triggering narrow byte ranges.
        let seekpoints: Vec<(u64, u64, u16)> = (0..num_blocks)
            .step_by(10)
            .map(|i| {
                (
                    (i as u64) * u64::from(block_size),
                    frame_offsets[i],
                    block_size,
                )
            })
            .collect();
        let seektable_len = (seekpoints.len() * 18) as u32;

        let mut out = Vec::new();
        out.extend_from_slice(b"fLaC");

        // STREAMINFO (type 0, not last, length 34)
        out.push(0x00);
        out.extend_from_slice(&34u32.to_be_bytes()[1..]);
        out.extend_from_slice(&block_size.to_be_bytes()); // min block size
        out.extend_from_slice(&block_size.to_be_bytes()); // max block size
        out.extend_from_slice(&[0, 0, 0]); // min frame size (unknown)
        out.extend_from_slice(&[0, 0, 0]); // max frame size (unknown)
        // 20-bit sample_rate | 3-bit (channels-1 = 0) | 5-bit (bps-1 = 15) | 36-bit total_samples
        let packed: u64 =
            (u64::from(sample_rate) << 44) | (15u64 << 36) | (total_samples & ((1u64 << 36) - 1));
        out.extend_from_slice(&packed.to_be_bytes());
        out.extend_from_slice(&[0u8; 16]); // MD5 (0 = unset)

        // SEEKTABLE (type 3, last block = 0x83)
        out.push(0x83);
        out.extend_from_slice(&seektable_len.to_be_bytes()[1..]);
        for (sample, offset, samples) in seekpoints {
            out.extend_from_slice(&sample.to_be_bytes());
            out.extend_from_slice(&offset.to_be_bytes());
            out.extend_from_slice(&samples.to_be_bytes());
        }

        out.extend_from_slice(&frames_buf);
        out
    }

    #[test]
    fn flac_seek_to_zero_and_early_never_teleports_back() {
        use super::{SeekOutcome, SeekPolicy, probe_and_open, reprobe_from_buffer, seek_reader};
        use symphonia::core::formats::probe::Hint;

        let bytes = synthetic_flac_bytes(100); // ~9.3s at 44.1 kHz
        let (source, _) = crate::decoder::from_stream(std::io::Cursor::new(bytes));
        let mut hint = Hint::new();
        hint.with_extension("flac");
        let opened = probe_and_open(source, &hint).expect("probe synthetic FLAC");
        let policy = SeekPolicy::from_parts(
            opened.time_base,
            opened.track_duration,
            &opened.audio_params,
            opened.kind,
        );
        assert!(policy.is_flac);

        let mut format = opened.format;
        let mut decoder = opened.decoder;
        let mut track_id = opened.track_id;
        let mut time_base = opened.time_base;

        // Advance well past 4s (~50 blocks = 204,800 samples ≈ 4.64s) so FlacReader's
        // internal `last_header` holds a high `last_seq`.
        let mut last_ts = 0i64;
        for _ in 0..50 {
            let pkt = format.next_packet().expect("next packet").expect("packet");
            last_ts = pkt.pts.get();
        }
        let clock_before_seek = last_ts as f64 / 44_100.0;
        assert!(clock_before_seek > 4.0);

        // Seek back to 0:00 -> must request reprobe and land at packet ts 0,
        // and the *subsequent* packets must stay at 4096, 8192 (never teleport to ~204,800!).
        for target in [Duration::ZERO, Duration::from_secs(1)] {
            let outcome = seek_reader(
                format.as_mut(),
                decoder.as_mut(),
                track_id,
                time_base,
                target,
                policy,
                Some(clock_before_seek),
            );
            let reprobe_target = match outcome {
                SeekOutcome::NeedsReprobe(t) => t,
                SeekOutcome::Done(actual) => {
                    panic!(
                        "expected NeedsReprobe for FLAC seek to {target:?}, got Done({actual:?})"
                    )
                }
            };
            let reprobed =
                reprobe_from_buffer(format, &hint, decoder.as_mut(), reprobe_target, policy)
                    .expect("reprobe FLAC");
            format = reprobed.format;
            track_id = reprobed.track_id;
            time_base = reprobed.time_base;
            assert_eq!(reprobed.actual, Some(Duration::ZERO));

            let p0 = format.next_packet().expect("p0").expect("p0 some");
            let p1 = format.next_packet().expect("p1").expect("p1 some");
            let p2 = format.next_packet().expect("p2").expect("p2 some");
            assert_eq!(p0.pts.get(), 0, "first packet after seek to {target:?}");
            assert_eq!(
                p1.pts.get(),
                4096,
                "second packet must not teleport past pre-seek last_seq"
            );
            assert_eq!(p2.pts.get(), 8192);
        }
    }

    /// Build a valid MPEG-1 Layer III (44.1 kHz, 128 kbps, stereo) stream prefixed
    /// with an ID3v2.3 tag containing a valid-looking MPEG sync header right before
    /// `first_packet_pos`, reproducing Symphonia 0.6's `MpaReader::preseek_coarse`
    /// underflow bug.
    fn synthetic_mp3_with_id3v2_bytes(num_frames: usize) -> Vec<u8> {
        // 128 kbps, 44.1 kHz, MPEG-1 Layer III, stereo, no padding:
        // frame_size = 144 * 128000 / 44100 = 417 bytes.
        let mut frame = vec![0u8; 417];
        frame[0] = 0xFF;
        frame[1] = 0xFB; // MPEG-1, Layer III, no CRC
        frame[2] = 0x90; // 128 kbps (0x9), 44.1 kHz (0x0), no padding
        frame[3] = 0x00; // Stereo

        // ID3v2.3 tag of 4096 bytes with an embedded MPEG sync frame inside the tag
        // payload (within 2881 bytes of `first_packet_pos`).
        let mut tag_body = vec![0u8; 4096];
        // Place two valid-looking MPEG frames inside the end of the ID3v2 tag so
        // `read_mpeg_frame_strict` would match them if coarse seek steps backwards.
        let trap_offset = tag_body.len() - 417 * 2;
        tag_body[trap_offset..trap_offset + 417].copy_from_slice(&frame);
        tag_body[trap_offset + 417..trap_offset + 417 * 2].copy_from_slice(&frame);

        let mut out = Vec::with_capacity(10 + tag_body.len() + num_frames * frame.len());
        out.extend_from_slice(b"ID3");
        out.extend_from_slice(&[3, 0, 0]); // ID3v2.3, flags 0
        // Syncsafe 28-bit size for 4096 = 0x00002000
        let size = tag_body.len() as u32;
        out.push(((size >> 21) & 0x7F) as u8);
        out.push(((size >> 14) & 0x7F) as u8);
        out.push(((size >> 7) & 0x7F) as u8);
        out.push((size & 0x7F) as u8);
        out.extend_from_slice(&tag_body);

        for _ in 0..num_frames {
            out.extend_from_slice(&frame);
        }
        out
    }

    #[test]
    fn mp3_with_id3v2_seek_to_zero_and_early_never_panics_or_underflows() {
        use super::{SeekOutcome, SeekPolicy, probe_and_open, reprobe_from_buffer, seek_reader};
        use symphonia::core::formats::probe::Hint;

        let bytes = synthetic_mp3_with_id3v2_bytes(160); // ~4.18s at 44.1 kHz
        let (source, _) = crate::decoder::from_stream(std::io::Cursor::new(bytes));
        let mut hint = Hint::new();
        hint.with_extension("mp3");
        let opened = probe_and_open(source, &hint).expect("probe synthetic MP3");
        let policy = SeekPolicy::from_parts(
            opened.time_base,
            opened.track_duration,
            &opened.audio_params,
            opened.kind,
        );
        assert!(policy.is_mpeg);

        let mut format = opened.format;
        let mut decoder = opened.decoder;
        let mut track_id = opened.track_id;
        let mut time_base = opened.time_base;

        // Read ~2.5s of frames first.
        for _ in 0..95 {
            let _ = format.next_packet().expect("next packet").expect("packet");
        }

        // Seeking to 0:00 and 0:01 must reprobe cleanly without panicking or
        // producing an overflowed timestamp; seeking to 0:02.5 uses Accurate mode.
        for target in [
            Duration::ZERO,
            Duration::from_secs(1),
            Duration::from_millis(2500),
        ] {
            let outcome = seek_reader(
                format.as_mut(),
                decoder.as_mut(),
                track_id,
                time_base,
                target,
                policy,
                Some(2.5),
            );
            let actual = match outcome {
                SeekOutcome::Done(actual) => actual,
                SeekOutcome::NeedsReprobe(t) => {
                    let reprobed = reprobe_from_buffer(format, &hint, decoder.as_mut(), t, policy)
                        .expect("reprobe MP3");
                    format = reprobed.format;
                    track_id = reprobed.track_id;
                    time_base = reprobed.time_base;
                    reprobed.actual
                }
            };
            let actual = actual.expect("valid actual seek position");
            assert!(
                actual <= target + Duration::from_millis(100),
                "MP3 seek to {target:?} landed at absurd position {actual:?}"
            );
            let pkt = format
                .next_packet()
                .expect("packet after seek")
                .expect("some");
            assert!(pkt.pts.get() >= 0);
        }
    }

    #[test]
    fn detects_he_aac_and_32bit_stereo_flac_and_surround_vorbis() {
        use super::{
            is_32bit_stereo_flac, is_he_aac_extra_data, is_implicit_sbr_aac, is_surround_vorbis,
        };
        use symphonia::core::audio::Channels;
        use symphonia::core::codecs::audio::AudioCodecParameters;
        use symphonia::core::codecs::audio::well_known::{
            CODEC_ID_AAC, CODEC_ID_FLAC, CODEC_ID_VORBIS,
        };

        assert!(is_he_aac_extra_data(&[0x2B, 0x10]));
        assert!(is_he_aac_extra_data(&[0xE9, 0x00]));
        assert!(!is_he_aac_extra_data(&[0x12, 0x10]));
        assert!(is_he_aac_extra_data(&[0x13, 0x90, 0x56, 0xE5, 0xA5, 0x48]));

        let mut flac32 = AudioCodecParameters::new();
        flac32
            .for_codec(CODEC_ID_FLAC)
            .with_bits_per_sample(32)
            .with_channels(Channels::Discrete(2));
        assert!(is_32bit_stereo_flac(&flac32));

        let mut flac24 = AudioCodecParameters::new();
        flac24
            .for_codec(CODEC_ID_FLAC)
            .with_bits_per_sample(24)
            .with_channels(Channels::Discrete(2));
        assert!(!is_32bit_stereo_flac(&flac24));

        let mut aac_24k = AudioCodecParameters::new();
        aac_24k.for_codec(CODEC_ID_AAC).with_sample_rate(24_000);
        assert!(is_implicit_sbr_aac(&aac_24k, Some(24_000)));

        let mut aac_48k = AudioCodecParameters::new();
        aac_48k.for_codec(CODEC_ID_AAC).with_sample_rate(48_000);
        assert!(!is_implicit_sbr_aac(&aac_48k, Some(48_000)));
        assert!(is_implicit_sbr_aac(&aac_48k, Some(24_000)));

        let mut vorbis_51 = AudioCodecParameters::new();
        vorbis_51
            .for_codec(CODEC_ID_VORBIS)
            .with_channels(Channels::Discrete(6));
        assert!(is_surround_vorbis(&vorbis_51));
    }
}
