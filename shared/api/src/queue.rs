use crate::library::TrackFilter;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum QueueMode {
    #[default]
    Replace,
    Append,
    PlayNext,
}

/// What to put in the queue. Reference-shaped contexts are materialized by
/// the daemon from its own database, so "play this album" never round-trips
/// the track list through the client.
#[derive(Debug, Clone, PartialEq)]
pub enum QueueContext {
    Tracks {
        keys: Vec<String>,
    },
    Album {
        id: String,
    },
    Artist {
        artist: String,
    },
    Genre {
        name: String,
    },
    Playlist {
        id: String,
    },
    Filter {
        filter: TrackFilter,
    },
    Radio {
        station_id: String,
        stream_id: String,
    },
    /// The source's "start a mix from this track" feed. The daemon fetches it
    /// and pins the seed at the front, so the caller does not have to merge
    /// the seed into a list the source returned in its own order.
    TrackRadio {
        key: String,
    },
    PlaylistRadio {
        id: String,
    },
    /// The source's mix seeded by an album, which leaves the album's own songs out.
    AlbumRadio {
        id: String,
    },
    ArtistRadio {
        artist: String,
    },
    /// The source's mix seeded by several tracks, such as a queue.
    MixRadio {
        keys: Vec<String>,
    },
    /// Songs stepping from one track to another by how they sound.
    SonicPath {
        from: String,
        to: String,
    },
}

impl QueueContext {
    /// Whether the source chooses the songs, so its first one is nobody's pick.
    pub fn is_mix(&self) -> bool {
        matches!(
            self,
            Self::TrackRadio { .. }
                | Self::PlaylistRadio { .. }
                | Self::AlbumRadio { .. }
                | Self::ArtistRadio { .. }
                | Self::MixRadio { .. }
                | Self::SonicPath { .. }
        )
    }

    /// Whether a queue built from this one is "playing from" something: not a raw track list, a mix of tracks or a sonic path.
    pub fn names_container(&self) -> bool {
        !matches!(
            self,
            Self::Tracks { .. } | Self::MixRadio { .. } | Self::SonicPath { .. }
        )
    }
}

/// How a radio or mix found its songs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MixBasis {
    /// By analysing the audio.
    Sonic,
    /// By tags, listening data or a metadata service.
    Metadata,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SetQueueRequest {
    pub mode: QueueMode,
    pub context: QueueContext,
    pub start_index: Option<u32>,
    pub shuffle: Option<bool>,
}

/// In-place queue edits. Positions are play-order (logical) indices, the same
/// space `QueueSummary::index` and `QueueItem::index` use -- except
/// [`QueueEdit::JumpPhysical`], which says so in its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueEdit {
    Jump {
        index: u32,
    },
    /// Jump by position in the unshuffled queue, re-pinning the shuffle order
    /// around it. What a click on a track list means while shuffle is on: the
    /// clicked row plays, and the rest is reshuffled after it.
    JumpPhysical {
        index: u32,
    },
    Move {
        from: u32,
        to: u32,
    },
    Remove {
        index: u32,
    },
    /// Put tracks at a play-order position without disturbing what plays now.
    Insert {
        index: u32,
        keys: Vec<String>,
    },
    /// Drop everything after the current play position (and after a track mid-crossfade is fading into); a no-op when nothing is upcoming.
    ClearUpcoming,
    /// Keep history and the current track, replace the rest with `keys` in the order given, shuffle or not; empty `keys` clears.
    ReplaceUpcoming {
        keys: Vec<String>,
    },
    /// Randomise only what plays after the current track: under shuffle the permutation tail (unshuffled order untouched), otherwise the queue order itself.
    ShuffleUpcoming,
    /// Put back the queue the last replace threw away, with its place, position, origin and play state; `NotFound` when none is held.
    UndoReplace,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QueueItem {
    pub index: u32,
    pub track: crate::library::TrackInfo,
}

/// A window into the queue in play order. `rev` matches
/// `QueueSummary::rev`; a `queue.changed` event with a newer `rev` means the
/// window is stale.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QueueWindow {
    pub rev: u64,
    pub total: u32,
    pub offset: u32,
    pub items: Vec<QueueItem>,
}

/// The whole queue in one answer: the rows in play order, the shuffle
/// permutation behind them, and where playback sits.
///
/// Paged windows are the right shape for a list a user scrolls; they are the
/// wrong shape for a frontend that reads the queue synchronously while
/// rendering (every "is this track queued?" check, the shuffle order, the
/// drag-and-drop model). Queues are bounded by what a person queues, so the
/// whole thing fits in one message.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct QueueSnapshot {
    pub rev: u64,
    /// Play order: index 0 plays first.
    pub items: Vec<crate::library::TrackInfo>,
    /// For each play-order position, the index it has in the unshuffled
    /// queue. Empty while shuffle is off.
    pub shuffle_order: Vec<u32>,
    /// Play-order index into `items` of the current track; the same space as `QueueEdit` and `QueueWindow`.
    pub position: Option<u32>,
    pub shuffle: bool,
    /// As `QueueSummary::context`.
    pub context: Option<QueueContext>,
}
