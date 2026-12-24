//! Media file reader for Kopuz: parses audio metadata (tags, cover art),
//! manages favorites, and provides library scanning utilities.

pub mod cover_fetcher;
pub mod cover_indexer;
pub mod metadata;
pub mod models;
mod native_tag;
pub mod probe;
pub mod scanner;
pub mod utils;

pub use cover_indexer::{LocalCoverIndexReport, index_local_covers, missing_cover_ids};
pub use metadata::{
    ScannedTrack, TrackTags, VARIOUS_ARTISTS, read, read_metadata, read_tags, title_key, write_tags,
};
pub use models::{
    Album, ArtistCredit, ArtistImageRef, Counterpart, CoverChange, CoverRef, FavoritesStore,
    Library, PlaylistEntry, PlaylistFolder, PlaylistStore, SharedSegment, Track, TrackEdits,
    TrackId,
};
pub use scanner::{file_edited_track, scan_directory};
