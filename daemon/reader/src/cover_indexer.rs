use crate::metadata::{album_folder, extract_embedded_cover};
use crate::models::Library;
use crate::utils::{find_folder_cover, save_cover};
use lofty::file::TaggedFileExt;
use lofty::probe::Probe;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const PROGRESS_INTERVAL: usize = 25;

#[derive(Debug, Default)]
pub struct LocalCoverIndexReport {
    pub attempted: usize,
    pub found: usize,
    pub missing: usize,
}

/// Album IDs eligible for automatic local or remote cover resolution.
pub fn missing_cover_ids(library: &Library) -> HashSet<String> {
    library
        .albums
        .iter()
        .filter(|album| {
            !album.manual_cover && album.cover_path.as_ref().is_none_or(|path| !path.exists())
        })
        .map(|album| album.id.clone())
        .collect()
}

/// Async version of [`missing_cover_ids`] that offloads filesystem `stat` calls off the Tokio runtime.
pub async fn missing_cover_ids_async(library: &Library) -> HashSet<String> {
    let entries: Vec<(String, Option<PathBuf>, bool)> = library
        .albums
        .iter()
        .map(|album| {
            (
                album.id.clone(),
                album.cover_path.clone(),
                album.manual_cover,
            )
        })
        .collect();
    tokio::task::spawn_blocking(move || {
        entries
            .into_iter()
            .filter(|(_, cover_path, manual_cover)| {
                !*manual_cover && cover_path.as_ref().is_none_or(|path| !path.exists())
            })
            .map(|(id, _, _)| id)
            .collect()
    })
    .await
    .unwrap_or_default()
}

/// Populate missing local album covers after the foreground metadata scan.
///
/// Tracks of each album are tried in order for embedded art (stopping on the
/// first track that has one), then same-stem and folder covers (including the
/// parent album folder for multi-disc layouts like `Album/Disc 1/`).
pub async fn index_local_covers(
    library: &mut Library,
    cover_cache: PathBuf,
    on_progress: Arc<dyn Fn(String) + Send + Sync>,
) -> LocalCoverIndexReport {
    let missing_ids = missing_cover_ids_async(library).await;
    let mut album_tracks: HashMap<&str, Vec<PathBuf>> = HashMap::new();
    for track in &library.tracks {
        if let Some(path) = track.id.local_path() {
            album_tracks
                .entry(track.album_id.as_str())
                .or_default()
                .push(path.to_path_buf());
        }
    }
    let candidates: Vec<_> = library
        .albums
        .iter()
        .enumerate()
        .filter(|(_, album)| missing_ids.contains(&album.id))
        .filter_map(|(index, album)| {
            album_tracks
                .get(album.id.as_str())
                .filter(|paths| !paths.is_empty())
                .map(|paths| (index, album.id.clone(), album.title.clone(), paths.clone()))
        })
        .collect();

    if candidates.is_empty() {
        return LocalCoverIndexReport::default();
    }

    let attempted = candidates.len();
    let results = tokio::task::spawn_blocking(move || {
        candidates
            .into_iter()
            .enumerate()
            .map(|(position, (index, album_id, title, paths))| {
                if (position + 1).is_multiple_of(PROGRESS_INTERVAL) || position + 1 == attempted {
                    on_progress(format!("Indexing cover: {title}"));
                }
                let cover = resolve_local_cover(&paths, &album_id, &cover_cache);
                (index, cover)
            })
            .collect::<Vec<_>>()
    })
    .await;

    let Ok(results) = results else {
        tracing::warn!("local cover indexing task failed");
        return LocalCoverIndexReport {
            attempted,
            found: 0,
            missing: attempted,
        };
    };

    let mut report = LocalCoverIndexReport {
        attempted,
        ..Default::default()
    };
    for (index, cover) in results {
        if let Some(cover) = cover {
            library.albums[index].cover_path = Some(cover);
            report.found += 1;
        } else {
            report.missing += 1;
        }
    }
    report
}

fn resolve_local_cover(
    track_paths: &[PathBuf],
    album_id: &str,
    cover_cache: &Path,
) -> Option<PathBuf> {
    for track_path in track_paths {
        if let Ok(tagged) = Probe::open(track_path).and_then(Probe::read) {
            let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
            if let Some(picture) = extract_embedded_cover(&tagged, tag) {
                let extension = picture.mime_type().and_then(|mime_type| mime_type.ext());
                return save_cover(album_id, picture.data(), extension, cover_cache).ok();
            }
        }
    }

    for track_path in track_paths {
        for extension in ["jpg", "jpeg", "png", "webp"] {
            let candidate = track_path.with_extension(extension);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let mut checked_dirs = HashSet::new();
    for track_path in track_paths {
        if let Some(parent) = track_path.parent()
            && checked_dirs.insert(parent.to_path_buf())
            && let Some(cover) = find_folder_cover(parent)
        {
            return Some(cover);
        }
    }
    for track_path in track_paths {
        let folder = album_folder(track_path);
        if !folder.as_os_str().is_empty()
            && checked_dirs.insert(folder.to_path_buf())
            && let Some(cover) = find_folder_cover(folder)
        {
            return Some(cover);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Album, Track, TrackId};
    use std::fs::File;

    fn unique_test_dir(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("kopuz_{name}_{nanos}"))
    }

    fn album(id: &str, cover_path: Option<PathBuf>, manual_cover: bool) -> Album {
        Album {
            id: id.to_string(),
            title: id.to_string(),
            artist: "Artist".to_string(),
            genre: "Unknown".to_string(),
            year: 0,
            cover_path,
            manual_cover,
            artist_id: None,
            artist_key: None,
        }
    }

    fn track(path: PathBuf, album_id: &str) -> Track {
        Track {
            id: TrackId::Local(path),
            cover: None,
            album_id: album_id.to_string(),
            title: "Track".to_string(),
            artist: "Artist".to_string(),
            artists: vec!["Artist".to_string()],
            credits: Vec::new(),
            album: album_id.to_string(),
            duration: 1,
            khz: 44_100,
            bitrate: 1_000,
            bit_depth: 0,
            bpm: None,
            track_number: None,
            disc_number: None,
            musicbrainz_release_id: None,
            musicbrainz_recording_id: None,
            musicbrainz_track_id: None,
            playlist_item_id: None,
            replay_gain: config::ReplayGainInfo::default(),
            explicit: false,
            plays: None,
            counterpart: None,
        }
    }

    #[tokio::test]
    async fn indexes_same_stem_cover_without_overwriting_manual_cover() {
        let dir = unique_test_dir("cover_index");
        let cache = dir.join("cache");
        std::fs::create_dir_all(&dir).unwrap();
        let track_path = dir.join("track.flac");
        let same_stem = dir.join("track.jpg");
        let manual = dir.join("manual.jpg");
        let missing = dir.join("missing.jpg");
        File::create(&track_path).unwrap();
        File::create(&same_stem).unwrap();
        File::create(&manual).unwrap();

        let mut library = Library {
            tracks: vec![
                track(track_path.clone(), "indexed"),
                track(track_path.clone(), "stale"),
                track(track_path, "manual"),
            ],
            albums: vec![
                album("indexed", None, false),
                album("stale", Some(missing), false),
                album("manual", Some(manual.clone()), true),
            ],
            ..Default::default()
        };

        let report = index_local_covers(&mut library, cache, Arc::new(|_| {})).await;

        assert_eq!(report.attempted, 2);
        assert_eq!(report.found, 2);
        assert_eq!(library.albums[0].cover_path, Some(same_stem));
        assert_eq!(library.albums[1].cover_path, library.albums[0].cover_path);
        assert_eq!(library.albums[2].cover_path, Some(manual));
        assert!(library.albums[2].manual_cover);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn indexes_parent_folder_cover_for_multidisc_albums() {
        let dir = unique_test_dir("multidisc_cover");
        let album_dir = dir.join("Great Album");
        let disc_dir = album_dir.join("Disc 1");
        let cache = dir.join("cache");
        std::fs::create_dir_all(&disc_dir).unwrap();
        let track_path = disc_dir.join("01.flac");
        let cover = album_dir.join("cover.jpg");
        File::create(&track_path).unwrap();
        File::create(&cover).unwrap();

        let mut library = Library {
            tracks: vec![track(track_path, "multidisc")],
            albums: vec![album("multidisc", None, false)],
            ..Default::default()
        };

        let report = index_local_covers(&mut library, cache, Arc::new(|_| {})).await;
        assert_eq!(report.found, 1);
        assert_eq!(library.albums[0].cover_path, Some(cover));

        let _ = std::fs::remove_dir_all(dir);
    }
}
