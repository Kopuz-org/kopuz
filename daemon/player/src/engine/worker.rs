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
        source_codec: String,
        source_bit_depth: Option<u32>,
        source_channels: Option<u32>,
        seekable: bool,
        /// Read off the probed container, so a service that transcodes and
        /// drops the tags reports no gain rather than a stale one.
        replay_gain: config::ReplayGainInfo,
    },
    /// Natural end of the source. The worker stays parked and seekable. The
    /// epoch identifies which ring generation ended, so an `Eof` that races a
    /// seek can't end the new ring.
    Eof { token: u64, epoch: u64 },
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
    resampler: Option<crate::resampler::SincResampler>,
    /// Source seconds per decoded frame, for what the resampler holds back.
    frame_seconds: f64,
}

impl Scratch {
    fn reset_resampler(&mut self) {
        if let Some(resampler) = self.resampler.as_mut() {
            resampler.reset();
        }
    }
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
    Done,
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

/// Lend the source under an open pipeline to `convert`, then put it back where the pipeline had read to, so it can play on.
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

struct OpenedPipeline {
    format: Box<dyn FormatReader>,
    track_id: u32,
    time_base: Option<TimeBase>,
    audio_params: AudioCodecParameters,
    source_sample_rate: Option<u32>,
    decoder: Box<dyn AudioDecoder>,
    kind: crate::decoder::DecoderKind,
}

#[derive(Debug)]
struct ProbeFailure {
    message: String,
    try_ffmpeg: bool,
    /// What the source is, when it was read far enough to tell.
    codec: Option<String>,
}

fn probe_and_open(
    source: Box<dyn MediaSource>,
    hint: &Hint,
) -> Result<OpenedPipeline, ProbeFailure> {
    let mss = MediaSourceStream::new(source, Default::default());
    let format: Box<dyn FormatReader> = symphonia::default::get_probe()
        .probe(
            hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| ProbeFailure {
            try_ffmpeg: matches!(e, symphonia::core::errors::Error::Unsupported(_)),
            message: format!("symphonia probe error: {e}"),
            codec: None,
        })?;

    let Some(track) = format.first_track(TrackType::Audio) else {
        return Err(ProbeFailure {
            message: "no supported audio tracks found".to_string(),
            try_ffmpeg: true,
            codec: None,
        });
    };
    let track_id = track.id;
    let time_base = track.time_base;

    let Some(audio_params) = audio_params_for_track(track) else {
        return Err(ProbeFailure {
            message: "no audio codec parameters".to_string(),
            try_ffmpeg: true,
            codec: None,
        });
    };
    let (decoder, kind) =
        crate::decoder::audio_decoder(&audio_params, &AudioDecoderOptions::default()).map_err(
            |e| ProbeFailure {
                try_ffmpeg: matches!(e, symphonia::core::errors::Error::Unsupported(_)),
                message: format!("symphonia codec error: {e}"),
                codec: Some(source_label(&audio_params)),
            },
        )?;
    // An MP4 with HE-AAC declares the rate SBR doubles it to; symphonia plays the core at half of that.
    let source_sample_rate = decoder
        .codec_params()
        .sample_rate
        .or(audio_params.sample_rate);

    Ok(OpenedPipeline {
        format,
        track_id,
        time_base,
        audio_params,
        source_sample_rate,
        decoder,
        kind,
    })
}

/// Bytes of the 32-bit WAV ffmpeg would write for `opened` at `rate`, when its container gives a length.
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

    let mut source_codec_override: Option<String> = None;
    let mut source_bit_depth_override: Option<u32> = None;
    let mut primary_replay_gain = config::ReplayGainInfo::default();

    // A discarded load drops the command sender; stop converting then.
    let cancelled = || {
        matches!(
            cmd_rx.try_recv(),
            Ok(WorkerCmd::Stop) | Err(TryRecvError::Disconnected)
        )
    };

    let opened = match probe_and_open(probe_source, &hint) {
        Ok(mut opened) => {
            primary_replay_gain = replaygain::from_format(opened.format.as_mut());
            // Three formats Symphonia 0.6 probes cleanly but cannot decode accurately:
            // 1) 32-bit stereo FLAC with LeftSide/MidSide/RightSide decorrelation uses 33-bit
            //    side subframes that exceed Symphonia's `read_bits_leq32` bit reader.
            // 2) Backwards-compatible HE-AAC streams (base AAC-LC <= 24 kHz carrying implicit
            //    EXT_SBR_DATA in ID_FIL) where Symphonia discards the SBR high-frequency band.
            // 3) Surround Vorbis, whose channel couplings Symphonia undoes first to last instead
            //    of last to first, so channels leak into each other or vanish.
            // Symphonia plays the first as loud noise, so without ffmpeg it is refused.
            let flac32 = is_32bit_stereo_flac(&opened.audio_params);
            let upgrade = if flac32 {
                Some((crate::ffmpeg::PcmCodec::S32Le, "FLAC", Some(32)))
            } else if is_implicit_sbr_aac(&opened.audio_params, opened.source_sample_rate) {
                Some((crate::ffmpeg::PcmCodec::F32Le, "HE-AAC", None))
            } else if is_surround_vorbis(&opened.audio_params) {
                Some((crate::ffmpeg::PcmCodec::F32Le, "Vorbis", None))
            } else {
                None
            };
            if let Some((pcm_codec, label, bits)) = upgrade
                && (flac32 || crate::ffmpeg::is_available())
                && let Some(reclaim_handle) = reclaim.as_ref()
            {
                let original_rate = opened.source_sample_rate;
                // SBR doubles the rate of the core.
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
                            let effective_label = if label == "HE-AAC"
                                && upgraded.source_sample_rate <= original_rate
                            {
                                "AAC"
                            } else {
                                label
                            };
                            source_codec_override = Some(effective_label.to_string());
                            source_bit_depth_override = bits;
                            tracing::info!(
                                token,
                                codec = effective_label,
                                sample_rate = ?upgraded.source_sample_rate,
                                "upgraded stream via lossless ffmpeg decode path"
                            );
                            upgraded
                        }
                        Err(wav_err) if flac32 => return fail(flac32_failure(&wav_err.message)),
                        Err(wav_err) => {
                            tracing::warn!(
                                token,
                                error = %wav_err.message,
                                "ffmpeg {label} decode upgrade did not open; keeping the original stream"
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
                            error = %err,
                            "ffmpeg {label} decode upgrade failed; keeping the original stream"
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
                            source_codec_override =
                                Some(primary_err.codec.unwrap_or_else(|| "Audio".to_string()));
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
        time_base,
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

    // The depth of ffmpeg's temporary WAV says nothing about the source.
    let (source_codec, source_bit_depth) = match source_codec_override {
        Some(codec) => (codec, source_bit_depth_override),
        None => (codec_label(audio_params.codec), sample_depth(&audio_params)),
    };
    let source_channels = audio_params.channels.as_ref().map(|c| c.count() as u32);

    let wav_rg = replaygain::from_format(format.as_mut());
    let replay_gain = config::ReplayGainInfo {
        track_gain_db: wav_rg.track_gain_db.or(primary_replay_gain.track_gain_db),
        track_peak: wav_rg.track_peak.or(primary_replay_gain.track_peak),
        album_gain_db: wav_rg.album_gain_db.or(primary_replay_gain.album_gain_db),
        album_peak: wav_rg.album_peak.or(primary_replay_gain.album_peak),
        loudness_db: wav_rg.loudness_db.or(primary_replay_gain.loudness_db),
    };
    send(WorkerMsg::Ready {
        token,
        source_sample_rate,
        source_codec,
        source_bit_depth,
        source_channels,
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
            if let Some(target) = start_at {
                let outcome = seek_reader(format.as_mut(), decoder.as_mut(), track_id, target);
                if let SeekOutcome::NeedsReprobe(t) = outcome {
                    match reprobe_from_buffer(format, &hint, decoder.as_mut(), t) {
                        Ok((f, tid)) => {
                            format = f;
                            track_id = tid;
                        }
                        Err(e) => return fail(Failure::from(e)),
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
                clock: start_at.unwrap_or_default().as_secs_f64(),
                entry: start_at.filter(|_| mix.is_some()).map(|t| t.as_secs_f64()),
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
    macro_rules! reprobe_or_fail {
        ($target:expr) => {
            match reprobe_from_buffer(format, &hint, decoder.as_mut(), $target) {
                Ok((f, tid)) => {
                    format = f;
                    track_id = tid;
                    scratch.reset_resampler();
                    continue;
                }
                Err(e) => return fail(Failure::from(e)),
            }
        };
    }
    macro_rules! park_and_handle {
        () => {{
            let outcome = park_at_eof(
                cmd_rx,
                &mut output,
                format.as_mut(),
                decoder.as_mut(),
                track_id,
            );
            match outcome {
                ParkOutcome::Resume => {
                    scratch.reset_resampler();
                    continue;
                }
                ParkOutcome::Reprobe(t) => reprobe_or_fail!(t),
                ParkOutcome::Exit => return,
            }
        }};
    }

    let mut lead = Vec::new();
    let mut mixed = Vec::new();
    macro_rules! write_samples {
        ($samples:expr, $start:expr, $speed:expr) => {{
            let samples: &mut [f32] = $samples;
            let (packet_start, speed_permille): (f64, u32) = ($start, $speed);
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
                cmd_rx,
                &mut output,
                head,
                format.as_mut(),
                decoder.as_mut(),
                track_id,
            )
            .or_else(|| {
                write_all(
                    cmd_rx,
                    &mut output,
                    tail,
                    format.as_mut(),
                    decoder.as_mut(),
                    track_id,
                )
            });
            match change {
                None => {}
                Some(FlowChange::Seeked) => {
                    scratch.reset_resampler();
                    continue;
                }
                Some(FlowChange::Reprobe(t)) => reprobe_or_fail!(t),
                Some(FlowChange::Exit) => return,
            }
            publish_drift(&output, speed_permille);
        }};
    }
    macro_rules! end_stream {
        () => {{
            if let Some(resampler) = scratch.resampler.as_mut() {
                let speed_permille = speed.load(std::sync::atomic::Ordering::Relaxed);
                let start = output.clock - resampler.pending_frames() * scratch.frame_seconds;
                resampler.flush(&mut scratch.resampled);
                write_samples!(&mut scratch.resampled, start, speed_permille);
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
            cmd_rx,
            &mut output,
            format.as_mut(),
            decoder.as_mut(),
            track_id,
        );
        match change {
            None => {}
            Some(FlowChange::Seeked) => {
                scratch.reset_resampler();
                continue;
            }
            Some(FlowChange::Reprobe(t)) => reprobe_or_fail!(t),
            Some(FlowChange::Exit) => return,
        }

        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => end_stream!(),
            Err(symphonia::core::errors::Error::IoError(ref e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                end_stream!()
            }
            Err(symphonia::core::errors::Error::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(e) => {
                tracing::warn!(error = %e, "format error — ending track");
                end_stream!()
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
                end_stream!()
            }
        };

        let speed_permille = speed.load(std::sync::atomic::Ordering::Relaxed);
        let packet_start = packet_seconds(&packet, time_base).unwrap_or(output.clock);
        output.clock =
            packet_start + decoded.frames() as f64 / f64::from(decoded.spec().rate().max(1));

        let (samples, held) = audio_buf_to_f32_interleaved(
            &decoded,
            output.channels,
            output.sample_rate,
            speed_permille,
            &mut scratch,
        );
        write_samples!(samples, packet_start - held, speed_permille);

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
fn park_at_eof(
    cmd_rx: &Receiver<WorkerCmd>,
    output: &mut Output,
    format: &mut dyn FormatReader,
    decoder: &mut dyn AudioDecoder,
    track_id: u32,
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
                return match seek_reader(format, decoder, track_id, target) {
                    SeekOutcome::Done => ParkOutcome::Resume,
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
fn apply_command(
    cmd: WorkerCmd,
    output: &mut Output,
    format: &mut dyn FormatReader,
    decoder: &mut dyn AudioDecoder,
    track_id: u32,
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
            match seek_reader(format, decoder, track_id, target) {
                SeekOutcome::Done => {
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
fn drain_commands(
    cmd_rx: &Receiver<WorkerCmd>,
    output: &mut Output,
    format: &mut dyn FormatReader,
    decoder: &mut dyn AudioDecoder,
    track_id: u32,
) -> Option<FlowChange> {
    let mut seeked = false;
    loop {
        match cmd_rx.try_recv() {
            Ok(cmd) => {
                if let Some(change) =
                    apply_command(cmd, output, format, decoder, track_id, &mut seeked)
                {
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
fn write_all(
    cmd_rx: &Receiver<WorkerCmd>,
    output: &mut Output,
    samples: &[f32],
    format: &mut dyn FormatReader,
    decoder: &mut dyn AudioDecoder,
    track_id: u32,
) -> Option<FlowChange> {
    let mut offset = 0;
    while offset < samples.len() {
        if let Some(change) = drain_commands(cmd_rx, output, format, decoder, track_id) {
            return Some(change);
        }

        let available = output.producer.slots().min(samples.len() - offset);
        if available == 0 {
            match cmd_rx.recv_timeout(Duration::from_millis(100)) {
                Ok(cmd) => {
                    let mut seeked = false;
                    if let Some(change) =
                        apply_command(cmd, output, format, decoder, track_id, &mut seeked)
                    {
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

/// How far before a refused target a seek is tried once more.
const SEEK_BACKOFF: Duration = Duration::from_millis(250);

fn seek_reader(
    format: &mut dyn FormatReader,
    decoder: &mut dyn AudioDecoder,
    track_id: u32,
    target: Duration,
) -> SeekOutcome {
    let time = Time::try_from_secs_f64(target.as_secs_f64()).unwrap_or_default();
    let seek_to = SeekTo::Time {
        time,
        track_id: Some(track_id),
    };

    let seek_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        format.seek(SeekMode::Coarse, seek_to)
    }));
    match seek_result {
        Ok(Ok(_)) => {
            decoder.reset();
            SeekOutcome::Done
        }

        Ok(Err(e)) => {
            tracing::warn!(error = %e, "seek error; re-probing from buffered source");
            SeekOutcome::NeedsReprobe(target)
        }
        Err(_) => {
            tracing::warn!("seek panicked inside symphonia demuxer; continuing playback");
            decoder.reset();
            SeekOutcome::Done
        }
    }
}

/// Rebuild the format reader from its own (rewound) source so it can seek
/// again. symphonia's Matroska demuxer can't seek past EOF; re-probing the
/// same bytes yields a reader positioned back inside the Segment. Reuses the
/// buffered source (`StreamBuffer` keeps the downloaded bytes) — no re-download
/// or re-resolve. Returns the fresh reader and its audio track id. A `target`
/// on the very end holds no packet to land on, so a little before it will do.
fn reprobe_from_buffer(
    format: Box<dyn FormatReader>,
    hint: &Hint,
    decoder: &mut dyn AudioDecoder,
    target: Duration,
) -> Result<(Box<dyn FormatReader>, u32), String> {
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
    let track_id = format
        .first_track(TrackType::Audio)
        .map(|t| t.id)
        .ok_or_else(|| "no audio track after re-probe".to_string())?;

    for target in [target, target.saturating_sub(SEEK_BACKOFF)] {
        if let SeekOutcome::Done = seek_reader(format.as_mut(), decoder, track_id, target) {
            return Ok((format, track_id));
        }
    }
    Err("seek after re-probe failed".to_string())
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

/// Inspect an ISO/IEC 14496-3 MPEG-4 `AudioSpecificConfig` buffer for HE-AAC
/// (SBR / Parametric Stereo) signaling: AOT 5 (SBR), AOT 29 (PS), or an explicit
/// `0x2b7` SBR sync extension following an AAC-LC header.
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
    // Check explicit backward-compatible SBR syncExtensionType (11 bits = 0x2b7)
    // when extra_data extends beyond the 2-byte AAC-LC AudioSpecificConfig.
    let sfi = ((extra[0] & 0x07) << 1) | (extra[1] >> 7);
    let mut bit_pos = if sfi == 15 { 5 + 4 + 24 + 4 } else { 5 + 4 + 4 };
    // GASpecificConfig minimum is 3 bits (frameLengthFlag, dependsOnCoreCoder, extensionFlag).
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

/// 32-bit stereo FLAC frames with LeftSide/MidSide/RightSide channel coding use
/// 33-bit side subframes that overflow Symphonia 0.6's 32-bit `read_bits_leq32`.
/// Only two-channel streams can be side-coded.
fn is_32bit_stereo_flac(params: &AudioCodecParameters) -> bool {
    params.codec == symphonia::core::codecs::audio::well_known::CODEC_ID_FLAC
        && params.bits_per_sample == Some(32)
        && params.channels.as_ref().is_some_and(|c| c.count() == 2)
}

fn flac32_failure(reason: &dyn std::fmt::Display) -> Failure {
    Failure::from(format!(
        "32-bit stereo FLAC needs ffmpeg to decode: {reason}"
    ))
}

/// Backwards-compatible HE-AAC streams signal AAC-LC at half rate (<= 24 kHz)
/// and carry SBR extension payloads inside `ID_FIL` that Symphonia 0.6 ignores.
/// `decoded_rate` is the decoder's own: the container may already say the doubled one.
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

/// The depth of the source's samples. An ALAC track in an MP4 gives it only in
/// its magic cookie, and one in a CAF says 0.
fn sample_depth(params: &AudioCodecParameters) -> Option<u32> {
    use symphonia::core::codecs::audio::well_known::CODEC_ID_ALAC;
    let cookie = params
        .extra_data
        .as_deref()
        .filter(|cookie| params.codec == CODEC_ID_ALAC && matches!(cookie.len(), 24 | 48));
    params
        .bits_per_sample
        .filter(|&bits| bits > 0)
        .or_else(|| cookie.map(|cookie| u32::from(cookie[5])))
}

/// The codec's name for a source ffmpeg decodes, which the WAV it writes no longer tells.
fn source_label(params: &AudioCodecParameters) -> String {
    use symphonia::core::codecs::audio::well_known::CODEC_ID_AAC;
    let extra = params.extra_data.as_deref();
    match params.codec == CODEC_ID_AAC && extra.is_some_and(is_he_aac_extra_data) {
        true => "HE-AAC".to_string(),
        false => codec_label(params.codec),
    }
}

fn codec_label(codec: symphonia::core::codecs::audio::AudioCodecId) -> String {
    use symphonia::core::codecs::audio::well_known as wk;
    if codec == wk::CODEC_ID_FLAC {
        "FLAC".to_string()
    } else if codec == wk::CODEC_ID_ALAC {
        "ALAC".to_string()
    } else if codec == wk::CODEC_ID_OPUS {
        "Opus".to_string()
    } else if codec == wk::CODEC_ID_AAC {
        "AAC".to_string()
    } else if codec == wk::CODEC_ID_MP3 {
        "MP3".to_string()
    } else if codec == wk::CODEC_ID_VORBIS {
        "Vorbis".to_string()
    } else if matches!(
        codec,
        wk::CODEC_ID_PCM_S16LE
            | wk::CODEC_ID_PCM_S16BE
            | wk::CODEC_ID_PCM_S24LE
            | wk::CODEC_ID_PCM_S24BE
            | wk::CODEC_ID_PCM_S32LE
            | wk::CODEC_ID_PCM_S32BE
            | wk::CODEC_ID_PCM_U8
    ) {
        "PCM".to_string()
    } else if matches!(
        codec,
        wk::CODEC_ID_PCM_F32LE
            | wk::CODEC_ID_PCM_F32BE
            | wk::CODEC_ID_PCM_F64LE
            | wk::CODEC_ID_PCM_F64BE
    ) {
        "PCM float".to_string()
    } else {
        "Audio".to_string()
    }
}

/// The packet as output samples, and how far, in source seconds, they lag behind its start in the resampler.
fn audio_buf_to_f32_interleaved<'a>(
    buf: &GenericAudioBufferRef,
    target_channels: usize,
    target_sample_rate: u32,
    speed_permille: u32,
    scratch: &'a mut Scratch,
) -> (&'a mut [f32], f64) {
    let source_sample_rate =
        ((u64::from(buf.spec().rate()) * u64::from(speed_permille)) / 1_000) as u32;
    let src_chans = buf.num_planes().max(1);
    scratch.frame_seconds = 1.0 / f64::from(buf.spec().rate().max(1));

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
        let needs_new = scratch
            .resampler
            .as_ref()
            .is_none_or(|r| !r.matches(target_channels, source_sample_rate, target_sample_rate));
        if needs_new {
            scratch.resampler = Some(crate::resampler::SincResampler::new(
                target_channels,
                source_sample_rate,
                target_sample_rate,
            ));
        }
        let mut held = 0.0;
        if let Some(resampler) = scratch.resampler.as_mut() {
            held = resampler.pending_frames() * scratch.frame_seconds;
            resampler.process(src, &mut scratch.resampled);
        }
        (&mut scratch.resampled, held)
    } else {
        scratch.resampler = None;
        let samples = if channels_converted {
            &mut scratch.converted
        } else {
            &mut scratch.interleaved
        };
        (samples, 0.0)
    }
}

fn convert_channels(samples: &[f32], src_channels: usize, dst_channels: usize, out: &mut Vec<f32>) {
    let frames = samples.len() / src_channels;
    out.clear();
    out.reserve(frames * dst_channels);

    for frame in 0..frames {
        let src_offset = frame * src_channels;
        for ch in 0..dst_channels {
            if ch < src_channels {
                out.push(samples[src_offset + ch]);
            } else if src_channels == 1 {
                out.push(samples[src_offset]);
            } else {
                out.push(0.0);
            }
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
    fn audio_specific_config_detects_he_aac_and_lc() {
        use super::is_he_aac_extra_data;

        // AAC-LC (AOT=2), 44.1 kHz (idx=4), stereo (2): 00010_010 0_0010_000 = 0x12 0x10
        assert!(!is_he_aac_extra_data(&[0x12, 0x10]));
        // HE-AAC SBR (AOT=5), 24 kHz base -> 48 kHz: 00101_011 0_0010_000 = 0x2B 0x10
        assert!(is_he_aac_extra_data(&[0x2B, 0x10]));
        // HE-AACv2 PS (AOT=29): 11101_011 0_0001_000 = 0xEB 0x08
        assert!(is_he_aac_extra_data(&[0xEB, 0x08]));
        // Backwards-compatible AAC-LC + explicit 0x2b7 SBR sync extension:
        // 0x13 0x10 (AOT=2, 24kHz, stereo) + 0x56 0xE5 0x00 (0x2b7 = 010_1011_0111 shifted)
        assert!(is_he_aac_extra_data(&[0x13, 0x10, 0x56, 0xE5, 0x00]));
    }

    #[test]
    fn a_failed_conversion_leaves_the_source_where_it_was() {
        use std::io::{Cursor, Read, Seek, SeekFrom};

        let (mut wrapped, handle) =
            super::ReclaimableSource::new(Box::new(Cursor::new(vec![1u8, 2, 3, 4])));
        wrapped.seek(SeekFrom::Start(2)).unwrap();
        let failed: Result<(), _> = super::borrow_source(&handle, |source| {
            let mut all = Vec::new();
            source.seek(SeekFrom::Start(0)).unwrap();
            source.read_to_end(&mut all).unwrap();
            assert_eq!(all, [1, 2, 3, 4]);
            Err(crate::ffmpeg::FallbackError::Failed("no".to_string()))
        });
        assert!(failed.is_err());
        let mut rest = Vec::new();
        wrapped.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, [3, 4]);
    }

    #[test]
    fn flags_32bit_stereo_flac_and_implicit_sbr_aac() {
        use super::{is_32bit_stereo_flac, is_implicit_sbr_aac};
        use symphonia::core::audio::Channels;
        use symphonia::core::codecs::audio::AudioCodecParameters;
        use symphonia::core::codecs::audio::well_known::{CODEC_ID_AAC, CODEC_ID_FLAC};

        let mut flac32_stereo = AudioCodecParameters::new();
        flac32_stereo
            .for_codec(CODEC_ID_FLAC)
            .with_bits_per_sample(32)
            .with_channels(Channels::Discrete(2));
        assert!(is_32bit_stereo_flac(&flac32_stereo));

        let mut flac24_stereo = AudioCodecParameters::new();
        flac24_stereo
            .for_codec(CODEC_ID_FLAC)
            .with_bits_per_sample(24)
            .with_channels(Channels::Discrete(2));
        assert!(!is_32bit_stereo_flac(&flac24_stereo));

        let mut flac32_mono = AudioCodecParameters::new();
        flac32_mono
            .for_codec(CODEC_ID_FLAC)
            .with_bits_per_sample(32)
            .with_channels(Channels::Discrete(1));
        assert!(!is_32bit_stereo_flac(&flac32_mono));

        let mut aac_24k = AudioCodecParameters::new();
        aac_24k.for_codec(CODEC_ID_AAC).with_sample_rate(24_000);
        assert!(is_implicit_sbr_aac(&aac_24k, Some(24_000)));

        let mut aac_48k = AudioCodecParameters::new();
        aac_48k.for_codec(CODEC_ID_AAC).with_sample_rate(48_000);
        assert!(!is_implicit_sbr_aac(&aac_48k, Some(48_000)));
        // The container says 48 kHz, the AAC-LC core inside runs at 24.
        assert!(is_implicit_sbr_aac(&aac_48k, Some(24_000)));
    }

    #[test]
    fn a_source_ffmpeg_decodes_keeps_its_codec_name() {
        use super::source_label;
        use symphonia::core::codecs::audio::AudioCodecParameters;
        use symphonia::core::codecs::audio::well_known::{CODEC_ID_AAC, CODEC_ID_ALAC};

        let mut aac = AudioCodecParameters::new();
        aac.for_codec(CODEC_ID_AAC);
        assert_eq!(source_label(&aac), "AAC");
        aac.with_extra_data(vec![0x2B, 0x10].into_boxed_slice());
        assert_eq!(source_label(&aac), "HE-AAC");
        let mut alac = AudioCodecParameters::new();
        alac.for_codec(CODEC_ID_ALAC);
        assert_eq!(source_label(&alac), "ALAC");
    }

    #[test]
    fn alac_takes_its_depth_from_the_magic_cookie() {
        use super::sample_depth;
        use symphonia::core::codecs::audio::AudioCodecParameters;
        use symphonia::core::codecs::audio::well_known::CODEC_ID_ALAC;

        let mut cookie = vec![0; 24];
        cookie[5] = 24;
        let mut alac = AudioCodecParameters::new();
        alac.for_codec(CODEC_ID_ALAC);
        assert_eq!(sample_depth(&alac), None);
        alac.with_extra_data(cookie.into_boxed_slice());
        assert_eq!(sample_depth(&alac), Some(24));
        alac.with_bits_per_sample(0);
        assert_eq!(sample_depth(&alac), Some(24));
        // Wrapped in its atoms, the cookie starts further in.
        alac.with_extra_data(vec![1; 48 + 12].into_boxed_slice());
        assert_eq!(sample_depth(&alac), None);
    }

    #[test]
    fn a_float_wav_is_told_apart_from_an_integer_one() {
        const FLOAT_GUID: [u8; 16] = [
            3, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71,
        ];
        let mut float = b"RIFF\x4C\0\0\0WAVEfmt \x28\0\0\0".to_vec();
        for field in [0xFFFE_u16, 2] {
            float.extend_from_slice(&field.to_le_bytes());
        }
        for field in [48_000_u32, 48_000 * 8] {
            float.extend_from_slice(&field.to_le_bytes());
        }
        // Frame size, sample size, extension size, valid bits, then the channel mask.
        for field in [8_u16, 32, 22, 32, 3, 0] {
            float.extend_from_slice(&field.to_le_bytes());
        }
        float.extend_from_slice(&FLOAT_GUID);
        float.extend_from_slice(b"data\x10\0\0\0");
        float.extend_from_slice(&[0; 16]);

        for (wav, label, depth) in [
            (float, "PCM float", 32),
            (super::super::tests::wav_bytes(100, 48_000, 2), "PCM", 16),
        ] {
            let (source, hint) = crate::decoder::from_stream(std::io::Cursor::new(wav));
            let params = super::probe_and_open(source, &hint)
                .expect("probe wav")
                .audio_params;
            assert_eq!(super::codec_label(params.codec), label);
            assert_eq!(super::sample_depth(&params), Some(depth));
        }
    }

    #[test]
    fn a_conversion_is_sized_from_the_length_the_container_gives() {
        let (source, hint) = crate::decoder::from_stream(std::io::Cursor::new(
            super::super::tests::wav_bytes(44_100, 44_100, 2),
        ));
        let opened = super::probe_and_open(source, &hint).expect("probe wav");
        assert_eq!(
            super::converted_len(&opened, Some(88_200)),
            Some(88_200 * 8)
        );
        assert_eq!(super::converted_len(&opened, None), None);
    }

    #[test]
    fn decodes_32bit_stereo_flac_via_s32le_ffmpeg_when_present() {
        if !crate::ffmpeg::is_available() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("kopuz-flac32-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("stereo32.flac");
        let status = std::process::Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=0.2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=880:sample_rate=48000:duration=0.2",
                "-filter_complex",
                "[0:a][1:a]amerge=inputs=2[a]",
                "-map",
                "[a]",
                "-c:a",
                "flac",
                "-sample_fmt",
                "s32",
                "-bits_per_raw_sample",
                "32",
            ])
            .arg(&path)
            .status();
        if !status.is_ok_and(|s| s.success()) {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let mut source: Box<dyn symphonia::core::io::MediaSource> =
            Box::new(std::fs::File::open(&path).expect("open flac"));
        let (wav, hint) = crate::ffmpeg::transcode_to_wav_with_codec(
            &mut *source,
            crate::ffmpeg::PcmCodec::S32Le,
            None,
            &|| false,
        )
        .expect("transcode 32-bit stereo flac to s32le wav");
        let mut opened = super::probe_and_open(wav, &hint).expect("probe s32le wav");
        assert_eq!(opened.source_sample_rate, Some(48_000));
        assert_eq!(opened.audio_params.bits_per_sample, Some(32));
        let packet = opened
            .format
            .next_packet()
            .expect("read packet")
            .expect("first packet");
        let decoded = opened.decoder.decode(&packet).expect("decode s32le packet");
        assert!(decoded.frames() > 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
