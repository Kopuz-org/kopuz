use crate::metadata::{album_folder, extract_embedded_cover, fnv, is_untitled_album};
use crate::models::Library;
use crate::utils::{detect_image_extension, find_folder_cover, save_cover};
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
    index_local_covers_in_roots(library, cover_cache, None, on_progress).await
}

pub async fn index_local_covers_in_roots(
    library: &mut Library,
    cover_cache: PathBuf,
    scanned_roots: Option<Vec<PathBuf>>,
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

    let track_candidates: Vec<(usize, PathBuf, Option<String>)> = library
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, track)| is_untitled_album(&track.album_id))
        .filter_map(|(index, track)| {
            track
                .id
                .local_path()
                .map(|path| (index, path.to_path_buf(), track.cover.clone()))
        })
        .collect();

    if candidates.is_empty() && track_candidates.is_empty() {
        return LocalCoverIndexReport::default();
    }

    let attempted = candidates.len();
    let results = tokio::task::spawn_blocking(move || {
        let album_results = candidates
            .into_iter()
            .enumerate()
            .map(|(position, (index, album_id, title, paths))| {
                if (position + 1).is_multiple_of(PROGRESS_INTERVAL) || position + 1 == attempted {
                    on_progress(format!("Indexing cover: {title}"));
                }
                let cover = resolve_local_cover(&paths, &album_id, &cover_cache);
                (index, cover)
            })
            .collect::<Vec<_>>();
        let track_results = track_candidates
            .into_iter()
            .filter_map(|(index, path, existing)| {
                if existing.as_deref().is_some_and(|p| Path::new(p).is_file()) {
                    return None;
                }
                let can_clear = existing.is_some()
                    && path.is_file()
                    && scanned_roots
                        .as_ref()
                        .is_none_or(|roots| roots.iter().any(|root| path.starts_with(root)));
                match resolve_track_cover(&path, &cover_cache) {
                    Ok(Some(found)) => Some((index, Some(found))),
                    Ok(None) if can_clear => Some((index, None)),
                    Ok(None) | Err(_) => None,
                }
            })
            .collect::<Vec<_>>();
        (album_results, track_results)
    })
    .await;

    let Ok((album_results, track_results)) = results else {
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
    for (index, cover) in album_results {
        if let Some(cover) = cover {
            library.albums[index].cover_path = Some(cover);
            report.found += 1;
        } else {
            report.missing += 1;
        }
    }
    for (index, cover) in track_results {
        library.tracks[index].cover = cover.map(|path| path.to_string_lossy().into_owned());
    }
    report
}

pub(crate) fn resolve_track_cover(
    track_path: &Path,
    cover_cache: &Path,
) -> Result<Option<PathBuf>, String> {
    let mut probe_io_err = None;
    match Probe::open(track_path) {
        Ok(probe) => match probe.read() {
            Ok(tagged) => {
                let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
                if let Some(picture) = extract_embedded_cover(&tagged, tag) {
                    let data = picture.data();
                    let extension = picture.mime_type().and_then(|mime_type| mime_type.ext());
                    let stem = format!("trk_{}", fnv(data));
                    let ext = extension
                        .map(|ext| ext.trim_start_matches('.'))
                        .filter(|ext| {
                            !ext.is_empty()
                                && ext.len() <= 8
                                && ext.bytes().all(|b| b.is_ascii_alphanumeric())
                        })
                        .unwrap_or_else(|| detect_image_extension(data));
                    let existing = cover_cache.join(format!("{stem}.{ext}"));
                    if existing.is_file() {
                        return Ok(Some(existing));
                    }
                    return save_cover(&stem, data, extension, cover_cache)
                        .map(Some)
                        .map_err(|error| error.to_string());
                }
            }
            Err(error) => {
                probe_io_err = Some(error.to_string());
            }
        },
        Err(error) => {
            probe_io_err = Some(error.to_string());
        }
    }

    for extension in ["jpg", "jpeg", "png", "webp"] {
        let candidate = track_path.with_extension(extension);
        if candidate.is_file() {
            return Ok(Some(candidate));
        }
    }

    if let Some(error) = probe_io_err {
        return Err(error);
    }

    Ok(None)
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

    fn silent_wav() -> Vec<u8> {
        let samples = [0u8; 1600];
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + samples.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8_000u32.to_le_bytes());
        wav.extend_from_slice(&16_000u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(samples.len() as u32).to_le_bytes());
        wav.extend_from_slice(&samples);
        wav
    }

    #[tokio::test]
    async fn untagged_tracks_in_same_folder_get_distinct_embedded_covers() {
        use lofty::config::WriteOptions;
        use lofty::picture::{MimeType, Picture, PictureType};
        use lofty::tag::{Tag, TagExt, TagType};

        let dir = unique_test_dir("untagged_per_track_covers");
        let folder = dir.join("Loose");
        let cache = dir.join("cache");
        std::fs::create_dir_all(&folder).unwrap();

        let track_a = folder.join("a.wav");
        let track_b = folder.join("b.wav");
        let track_c = folder.join("c.wav");
        std::fs::write(&track_a, silent_wav()).unwrap();
        std::fs::write(&track_b, silent_wav()).unwrap();
        std::fs::write(&track_c, silent_wav()).unwrap();

        let png_a = b"\x89PNG\r\n\x1a\nAAAA".to_vec();
        let png_b = b"\x89PNG\r\n\x1a\nBBBB".to_vec();

        let mut tag_a = Tag::new(TagType::Id3v2);
        tag_a.push_picture(
            Picture::unchecked(png_a.clone())
                .pic_type(PictureType::CoverFront)
                .mime_type(MimeType::Png)
                .build(),
        );
        tag_a
            .save_to_path(&track_a, WriteOptions::default())
            .unwrap();

        let mut tag_b = Tag::new(TagType::Id3v2);
        tag_b.push_picture(
            Picture::unchecked(png_b.clone())
                .pic_type(PictureType::CoverFront)
                .mime_type(MimeType::Png)
                .build(),
        );
        tag_b
            .save_to_path(&track_b, WriteOptions::default())
            .unwrap();

        let album_id = crate::metadata::make_album_id("", None, &track_a);
        assert!(is_untitled_album(&album_id));

        let mut library = Library {
            tracks: vec![
                track(track_a, &album_id),
                track(track_b, &album_id),
                track(track_c, &album_id),
            ],
            albums: vec![album(&album_id, None, false)],
            ..Default::default()
        };

        let report = index_local_covers(&mut library, cache.clone(), Arc::new(|_| {})).await;
        assert_eq!(report.found, 1);
        assert!(library.albums[0].cover_path.is_some());

        let cover_a = library.tracks[0].cover.as_deref().expect("track A cover");
        let cover_b = library.tracks[1].cover.as_deref().expect("track B cover");
        assert_ne!(cover_a, cover_b);
        assert!(Path::new(cover_a).starts_with(&cache));
        assert!(Path::new(cover_b).starts_with(&cache));
        assert!(
            Path::new(cover_a)
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("trk_"))
        );
        assert!(
            Path::new(cover_b)
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("trk_"))
        );
        assert_eq!(std::fs::read(cover_a).unwrap(), png_a);
        assert_eq!(std::fs::read(cover_b).unwrap(), png_b);
        assert!(library.tracks[2].cover.is_none());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn untagged_track_preserves_valid_override_and_clears_deleted_same_stem_cover() {
        let dir = unique_test_dir("untagged_override_and_clear");
        let folder = dir.join("Loose");
        let cache = dir.join("cache");
        std::fs::create_dir_all(&folder).unwrap();

        let track_override = folder.join("override.wav");
        let track_deleted = folder.join("deleted.wav");
        let track_reread = folder.join("reread.wav");
        std::fs::write(&track_override, silent_wav()).unwrap();
        std::fs::write(&track_deleted, silent_wav()).unwrap();
        std::fs::write(&track_reread, silent_wav()).unwrap();

        let manual_override = dir.join("manual_override.png");
        let override_same_stem = folder.join("override.jpg");
        let deleted_same_stem = folder.join("deleted.jpg");
        let reread_same_stem = folder.join("reread.jpg");
        let folder_cover = folder.join("cover.jpg");
        File::create(&manual_override).unwrap();
        File::create(&override_same_stem).unwrap();
        File::create(&deleted_same_stem).unwrap();
        File::create(&reread_same_stem).unwrap();
        File::create(&folder_cover).unwrap();

        let album_id = crate::metadata::make_album_id("", None, &track_override);
        assert!(is_untitled_album(&album_id));

        let mut t_override = track(track_override, &album_id);
        t_override.cover = Some(manual_override.to_string_lossy().into_owned());
        let mut t_deleted = track(track_deleted, &album_id);
        t_deleted.cover = Some(deleted_same_stem.to_string_lossy().into_owned());
        let t_reread = track(track_reread, &album_id);

        std::fs::remove_file(&deleted_same_stem).unwrap();

        let mut library = Library {
            tracks: vec![t_override, t_deleted, t_reread],
            albums: vec![album(&album_id, Some(folder_cover.clone()), false)],
            ..Default::default()
        };

        let _ = index_local_covers(&mut library, cache, Arc::new(|_| {})).await;

        assert_eq!(
            library.tracks[0].cover.as_deref(),
            Some(manual_override.to_string_lossy().as_ref())
        );
        assert_eq!(library.tracks[1].cover, None);
        assert_eq!(
            library.tracks[2].cover.as_deref(),
            Some(reread_same_stem.to_string_lossy().as_ref())
        );
        assert_eq!(library.albums[0].cover_path, Some(folder_cover));

        let _ = std::fs::remove_dir_all(dir);
    }
}
