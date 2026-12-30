#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    Playing,
    Paused,
    Ended,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LoopMode {
    #[default]
    None,
    Queue,
    Track,
}

impl LoopMode {
    /// The loop-toggle cycle, matching the current UI behavior.
    pub fn next(self) -> Self {
        match self {
            Self::None => Self::Queue,
            Self::Queue => Self::Track,
            Self::Track => Self::None,
        }
    }
}

/// What the daemon is trying to do, as distinct from [`Phase`] (engine truth).
/// Frontends render optimistic UI from the intent, exactly like the current
/// app's `is_playing` blend, but the blend is defined daemon-side.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Intent {
    #[default]
    Stopped,
    Loading {
        token: u64,
        from_token: Option<u64>,
    },
    Committed {
        token: u64,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TrackKind {
    #[default]
    Normal,
    Radio,
}

/// Position as an anchor, not a ticker: `ms` was correct at daemon-monotonic
/// time `at_ms`. Clients compute a clock offset from `PlayerState::now_ms`
/// once and interpolate locally while `playing` is true.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PositionAnchor {
    pub ms: u64,
    pub at_ms: u64,
    pub playing: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BufferedRange {
    pub start: u64,
    pub end: u64,
    pub total: Option<u64>,
}

/// The outgoing session during a crossfade, which frontends keep displaying; the position anchor follows it meanwhile.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FadingState {
    pub from_token: u64,
    pub track: crate::TrackInfo,
}

/// Playback happening outside the engine (Spotify in a browser).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExternalPlayback {
    pub kind: String,
    pub device: Option<String>,
}

/// One place an integration can play: a Connect speaker, a phone, another
/// desktop. `active` marks the one it is playing on now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExternalDevice {
    pub id: String,
    pub name: String,
    /// What the service calls it: "Smartphone", "Speaker", "Computer".
    pub kind: String,
    /// A glyph for that kind, chosen by the daemon so a client need not know
    /// one service's device vocabulary.
    pub icon: crate::schema::Icon,
    pub active: bool,
    /// Set on a target the daemon's own player sends its output to, rather than a device a service plays on.
    pub output: Option<OutputKind>,
    /// The id of the AirPlay output context this target plays through. Its
    /// speakers are chosen in the system AirPlay picker bound to that id, which
    /// the frontend shows once the target is selected.
    pub picker: Option<String>,
}

/// An audio output the daemon's own player can open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputDevice {
    /// What `Playback::output_device` stores to pick it.
    pub id: String,
    pub name: String,
    pub kind: OutputKind,
    /// The one the system default currently resolves to.
    pub is_default: bool,
    /// It can be held alone at each track's rate, which `Playback::exclusive_output` does.
    pub exclusive: bool,
}

/// How an output reaches the listener, so a client can label it without knowing the platform.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OutputKind {
    #[default]
    Unknown,
    BuiltIn,
    /// USB, PCI, FireWire, Thunderbolt, line or S/PDIF.
    Wired,
    /// HDMI or DisplayPort, usually a monitor or TV.
    Display,
    Bluetooth,
    AirPlay,
    /// Any other network audio, such as AVB or Dante.
    Network,
    Virtual,
    Aggregate,
    /// A Google Cast receiver.
    Cast,
}

/// How the daemon's audio sink accesses the output hardware.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OutputMode {
    #[default]
    Shared,
    WasapiExclusive,
    CoreAudioHog,
    AlsaHardware,
}

/// Live audio pipeline snapshot for the currently playing track.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SignalPath {
    pub source_codec: String,
    pub source_sample_rate: u32,
    pub source_bit_depth: Option<u32>,
    pub source_channels: u32,
    pub resampled_to: Option<u32>,
    pub replay_gain_db: Option<f32>,
    pub eq_active: bool,
    pub channel_mode: config::ChannelMode,
    pub speed: f32,
    pub volume: f32,
    pub output_device: String,
    pub output_mode: OutputMode,
    pub output_sample_rate: u32,
    pub output_channels: u32,
    pub output_bit_depth: Option<u32>,
    pub output_format: String,
    pub buffer_frames: u32,
    pub bit_perfect: bool,
}

impl SignalPath {
    /// Whether a lossless source reaches the output whole: no channel or low
    /// bit of it dropped, and nothing reshaping it on the way but the volume.
    /// The pipeline is f32, which holds a 32-bit float sample whole but no more
    /// than 24 bits of an integer one.
    pub fn is_lossless(&self) -> bool {
        let codec = self.source_codec.to_ascii_uppercase();
        let lossless_codec = matches!(
            codec.as_str(),
            "FLAC" | "ALAC" | "PCM" | "PCM FLOAT" | "WAV" | "AIFF" | "DSD" | "WAVPACK" | "APE"
        );
        let float_source = codec == "PCM FLOAT";
        let format_preserves = !float_source
            || self.output_format.eq_ignore_ascii_case("F32")
            || self.output_format.eq_ignore_ascii_case("F64");
        let pipeline_bits = if float_source { 32 } else { 24 };
        lossless_codec
            && format_preserves
            && self.source_channels <= self.output_channels
            && self.source_bit_depth.unwrap_or(16)
                <= self.output_bit_depth.unwrap_or(32).min(pipeline_bits)
            && self.resampled_to.is_none()
            && !self.eq_active
            && self.replay_gain_db.is_none()
            && self.channel_mode == config::ChannelMode::Stereo
            && (self.speed - 1.0).abs() < 1e-3
    }
}

/// The device the daemon's own player sends audio to now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutputRoute {
    /// An `OutputDevice::id`.
    pub id: String,
    pub name: String,
    pub kind: OutputKind,
    /// It is the system's default output, which the player follows, rather than one `Playback::output_device` names.
    pub system_default: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct QueueSummary {
    pub rev: u64,
    pub length: u32,
    /// Play-order position of the current track, as in `QueueSnapshot::position`.
    pub index: Option<u32>,
    pub shuffle: bool,
    pub loop_mode: LoopMode,
    /// The container the queue was built from ("playing from"); None for a raw track list.
    pub context: Option<crate::QueueContext>,
}

/// The player snapshot (`GetPlayerState`) and the `player_state` event payload.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlayerState {
    pub rev: u64,
    pub now_ms: u64,
    pub phase: Phase,
    pub intent: Intent,
    /// The whole row, the same one the queue holds, so nothing has to be looked up there.
    pub track: Option<crate::TrackInfo>,
    pub position: Option<PositionAnchor>,
    pub queue: QueueSummary,
    /// The level to return to: muting leaves it alone.
    pub volume: f32,
    /// Output is silenced while `volume` is kept; a `SetVolume` clears it.
    pub muted: bool,
    pub buffered: Vec<BufferedRange>,
    pub fading: Option<FadingState>,
    pub external: Option<ExternalPlayback>,
    pub error: Option<crate::error::ErrorBody>,
    /// Output pipeline latency, for lyric/visual sync offsets.
    pub output_latency_ms: Option<u64>,
    /// Where this daemon's player sends audio; absent while it has no device or plays elsewhere through `external`.
    pub output: Option<OutputRoute>,
    /// Live audio chain from decoded source through DSP to hardware output.
    pub signal_path: Option<SignalPath>,
    pub speed: f32,
    pub sleep: Option<SleepTimer>,
}

impl PlayerState {
    pub fn rate(&self) -> f32 {
        match self.speed > 0. {
            true => self.speed,
            false => 1.,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlayerCommand {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
    Seek {
        position_ms: u64,
        expected_token: Option<u64>,
    },
    /// Also unmutes.
    SetVolume {
        volume: f32,
    },
    SetMuted {
        muted: bool,
    },
    SetSpeed {
        speed: f32,
    },
    SetMode {
        shuffle: Option<bool>,
        loop_mode: Option<LoopMode>,
    },
    /// Swap the playing track for its other cut at the same place in the song.
    /// A track with no [`crate::TrackCounterpart`] of that version answers `invalid_input`.
    SetVersion {
        version: crate::TrackVersion,
    },
    /// Pause on the daemon's own clock, whether or not any frontend is open; None turns it off.
    SetSleepTimer {
        after: Option<SleepAfter>,
    },
}

/// What [`PlayerCommand::SetSleepTimer`] arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepAfter {
    Millis(u64),
    /// When the track playing as it is armed gives way to another; armed with nothing
    /// playing, the first track to start is the one.
    EndOfTrack,
}

/// The armed sleep timer, in [`PlayerState::sleep`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SleepTimer {
    /// On the daemon clock, the one [`PlayerState::now_ms`] reads.
    At {
        at_ms: u64,
        duration_ms: u64,
    },
    EndOfTrack,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoRequest {
    /// A queued track whose version is [`crate::TrackVersion::Video`].
    pub key: String,
    pub start: u64,
    /// At most this many bytes; the daemon may send fewer.
    pub length: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VideoChunk {
    pub content_type: String,
    pub start: u64,
    /// The whole stream's length, when the source says.
    pub total: Option<u64>,
    pub bytes: Vec<u8>,
}

#[cfg(test)]
mod tests {
    use super::SignalPath;

    #[test]
    fn a_path_that_drops_channels_or_bits_is_not_lossless() {
        let whole = SignalPath {
            source_codec: "FLAC".into(),
            source_bit_depth: Some(24),
            source_channels: 2,
            output_channels: 2,
            output_bit_depth: Some(32),
            speed: 1.0,
            ..Default::default()
        };
        assert!(whole.is_lossless());
        let surround = SignalPath {
            source_channels: 6,
            ..whole.clone()
        };
        assert!(!surround.is_lossless());
        let shallow = SignalPath {
            output_bit_depth: Some(16),
            ..whole.clone()
        };
        assert!(!shallow.is_lossless());
        let deep = SignalPath {
            source_bit_depth: Some(32),
            ..whole.clone()
        };
        assert!(!deep.is_lossless());
        let float_f32 = SignalPath {
            source_codec: "PCM float".into(),
            output_format: "F32".into(),
            ..deep.clone()
        };
        assert!(float_f32.is_lossless());
        let float_f64 = SignalPath {
            output_format: "F64".into(),
            ..float_f32.clone()
        };
        assert!(float_f64.is_lossless());
        let float_s32 = SignalPath {
            output_format: "S32".into(),
            ..float_f32.clone()
        };
        assert!(!float_s32.is_lossless());
        let double = SignalPath {
            source_bit_depth: Some(64),
            ..float_f32
        };
        assert!(!double.is_lossless());
        let lossy = SignalPath {
            source_codec: "HE-AAC".into(),
            ..whole
        };
        assert!(!lossy.is_lossless());
    }
}
