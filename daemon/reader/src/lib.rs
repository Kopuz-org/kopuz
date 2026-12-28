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

pub use cover_indexer::{
    LocalCoverIndexReport, index_local_covers, index_local_covers_in_roots, missing_cover_ids,
    missing_cover_ids_async,
};
pub use metadata::{
    ScannedTrack, TrackTags, VARIOUS_ARTISTS, album_credit, read, read_metadata, read_tags,
    write_tags,
};
pub use models::{
    Album, ArtistCredit, ArtistImageRef, Counterpart, CoverChange, CoverRef, Library,
    PlaylistEntry, PlaylistFolder, PlaylistStore, SharedSegment, Track, TrackEdits, TrackId,
};
pub use scanner::{ScanReport, scan_directory, scan_directory_with_stamps};
