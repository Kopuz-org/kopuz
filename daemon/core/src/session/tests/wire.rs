//! How the playing track goes out on the wire.

use super::*;

#[test]
fn radio_sentinel_becomes_wire_kind() {
    let track = test_track(&"radio:station:main".to_string());
    let now = track_info(&track, &crate::offline::OfflineIndex::default());
    assert_eq!(now.kind, TrackKind::Radio);
    assert_eq!(now.duration_ms, None);
    assert!(!now.seekable);
}

#[test]
fn an_unknown_duration_goes_out_as_none() {
    let track = Track {
        duration: 0,
        ..test_track(&"a-0".to_string())
    };
    let now = track_info(&track, &crate::offline::OfflineIndex::default());
    assert_eq!(now.duration_ms, None);
    assert_eq!(now.duration_secs(), None);
}

/// A server track's key and uid are different strings, and a consumer that
/// matches the wrong one silently works on local tracks (where they are
/// equal) while missing every server track.
#[test]
fn the_playing_row_carries_both_the_library_ref_and_the_source_qualified_id() {
    let server = Track {
        id: reader::models::TrackId::Server {
            service: config::MusicService::YtMusic,
            item_id: "abc123".to_string(),
        },
        ..test_track(&"abc123".to_string())
    };
    let now = track_info(&server, &crate::offline::OfflineIndex::default());
    assert_eq!(now.key, "abc123", "key is the bare library ref");
    assert_eq!(now.uid, "ytmusic:abc123", "uid is source-qualified");
    assert_ne!(now.key, now.uid, "the two must not be conflated");

    let local = test_track(&"/music/a.flac".to_string());
    let now = track_info(&local, &crate::offline::OfflineIndex::default());
    assert_eq!(now.key, now.uid);
}
