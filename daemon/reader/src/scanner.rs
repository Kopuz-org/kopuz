use super::metadata::{
    ScannedTrack, album_credit, album_id_is_current, folder_key, is_folder_album, make_album_id,
    read_metadata, title_key,
};
use super::models::{Album, Library, Track};
use super::utils::{disc_of, image_format, is_artist_folder_cover_file, is_artist_image_file};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const MAX_METADATA_WORKERS: usize = 4;
const MIN_FILES_PER_WORKER: usize = 100;
const PROGRESS_INTERVAL: usize = 25;

fn normalize_artist_key(value: &str) -> Option<String> {
    let normalized = value.trim().to_lowercase();
    if normalized.is_empty() {
        None
    } else {
        Some(normalized)
    }
}

fn file_stamp(path: &Path) -> Option<(i64, i64)> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = i64::try_from(
        meta.modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos(),
    )
    .unwrap_or(i64::MAX);
    let size = i64::try_from(meta.len()).unwrap_or(i64::MAX);
    Some((mtime, size))
}

#[tracing::instrument(name = "library.scan", skip(_cover_cache, library, on_progress), fields(dir = %dir.display()))]
pub async fn scan_directory(
    dir: PathBuf,
    _cover_cache: PathBuf,
    library: &mut Library,
    on_progress: Arc<dyn Fn(String) + Send + Sync>,
) -> std::io::Result<()> {
    let empty = HashMap::new();
    let _ = scan_directory_with_stamps(dir, _cover_cache, library, &empty, on_progress).await?;
    Ok(())
}

/// Result of scanning one local library root.
#[derive(Debug, Default)]
pub struct ScanReport {
    pub stamps: Vec<(String, i64, i64)>,
    pub incomplete_dirs: Vec<PathBuf>,
}

/// Scan `dir`, skipping tag reads for files whose `(mtime, size)` matches `known_stamps`
/// and whose track is already present in `library`. Returns fresh `(track_key, mtime, size)`
/// stamps for all audio files found under `dir` along with any subdirectories whose listing failed.
#[tracing::instrument(name = "library.scan", skip(_cover_cache, library, known_stamps, on_progress), fields(dir = %dir.display()))]
pub async fn scan_directory_with_stamps(
    dir: PathBuf,
    _cover_cache: PathBuf,
    library: &mut Library,
    known_stamps: &HashMap<String, (i64, i64)>,
    on_progress: Arc<dyn Fn(String) + Send + Sync>,
) -> std::io::Result<ScanReport> {
    library
        .local_artist_images
        .retain(|_, image_path| !image_path.starts_with(&dir));

    let CollectedMedia {
        audio_files: mut all_audio,
        artist_image_dirs,
        incomplete_dirs,
    } = collect_audio_files(&dir).await?;
    all_audio.sort_unstable();
    tracing::info!(
        audio_files = all_audio.len(),
        existing = library.tracks.len(),
        "scanning library directory"
    );

    let existing_tracks: Arc<HashSet<String>> = Arc::new(
        library
            .tracks
            .iter()
            .filter_map(|t| t.id.local_path().map(|p| p.to_string_lossy().into_owned()))
            .collect(),
    );
    let known_stamps = Arc::new(known_stamps.clone());

    let available_workers = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .min(MAX_METADATA_WORKERS);
    let worker_count = all_audio
        .len()
        .div_ceil(MIN_FILES_PER_WORKER)
        .clamp(1, available_workers);
    let chunk_size = all_audio.len().max(1).div_ceil(worker_count);
    let completed = Arc::new(AtomicUsize::new(0));
    let total = all_audio.len();
    let handles: Vec<_> = all_audio
        .chunks(chunk_size)
        .map(|chunk| {
            let chunk = chunk.to_vec();
            let pr = on_progress.clone();
            let completed = completed.clone();
            let existing_tracks = existing_tracks.clone();
            let known_stamps = known_stamps.clone();

            tokio::task::spawn_blocking(move || {
                let mut scanned = Vec::new();
                let mut stamps = Vec::with_capacity(chunk.len());
                for path in chunk {
                    let key = path.to_string_lossy().into_owned();
                    let stamp = file_stamp(&path);
                    let unchanged = stamp.is_some()
                        && existing_tracks.contains(&key)
                        && known_stamps.get(&key).copied() == stamp;
                    if unchanged {
                        if let Some((mtime, size)) = stamp {
                            stamps.push((key, mtime, size));
                        }
                    } else if let Some(track) = read_metadata(&path) {
                        scanned.push(track);
                        if let Some((mtime, size)) = stamp {
                            stamps.push((key, mtime, size));
                        }
                    }
                    let count = completed.fetch_add(1, Ordering::Relaxed) + 1;
                    if (count.is_multiple_of(PROGRESS_INTERVAL) || count == total)
                        && let Some(name) = path.file_name()
                    {
                        pr(name.to_string_lossy().into_owned());
                    }
                }
                (scanned, stamps)
            })
        })
        .collect();

    let mut scanned_tracks = Vec::new();
    let mut fresh_stamps = Vec::with_capacity(all_audio.len());
    for handle in handles {
        match handle.await {
            Ok((mut scanned, mut stamps)) => {
                scanned_tracks.append(&mut scanned);
                fresh_stamps.append(&mut stamps);
            }
            Err(e) => tracing::warn!("scan task failed: {e}"),
        }
    }

    let track_paths: Vec<(PathBuf, String)> = library
        .tracks
        .iter()
        .filter_map(|track| {
            track
                .id
                .local_path()
                .map(|path| (path.to_path_buf(), track.album_id.clone()))
        })
        .collect();
    let on_disk: HashSet<String> = tokio::task::spawn_blocking(move || {
        track_paths
            .into_iter()
            .filter(|(path, _)| path.exists())
            .map(|(_, album_id)| album_id)
            .collect()
    })
    .await
    .unwrap_or_default();

    merge_scanned_tracks_with_on_disk(library, scanned_tracks, &on_disk);
    settle_local_albums(library);

    assign_local_artist_images(library, &artist_image_dirs);

    tracing::info!(total_tracks = library.tracks.len(), "library scan complete");
    Ok(ScanReport {
        stamps: fresh_stamps,
        incomplete_dirs,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ArtistImageCandidate {
    dir: PathBuf,
    path: PathBuf,
    explicit: bool,
}

fn assign_local_artist_images(library: &mut Library, candidates: &[ArtistImageCandidate]) {
    let mut ordered: Vec<&ArtistImageCandidate> = candidates.iter().collect();
    ordered.sort_by(|left, right| {
        right
            .explicit
            .cmp(&left.explicit)
            .then_with(|| image_format(&left.path).cmp(&image_format(&right.path)))
            .then_with(|| left.path.cmp(&right.path))
    });
    for candidate in ordered {
        let artists: HashSet<String> = library
            .tracks
            .iter()
            .filter(|t| {
                t.id.local_path()
                    .is_some_and(|p| p.starts_with(&candidate.dir))
            })
            .filter_map(|t| {
                let mut set = HashSet::new();
                if let Some(a) = normalize_artist_key(&t.artist) {
                    set.insert(a);
                }
                for a in &t.artists {
                    if let Some(a) = normalize_artist_key(a) {
                        set.insert(a);
                    }
                }
                if set.is_empty() { None } else { Some(set) }
            })
            .flatten()
            .collect();

        let dir_artist = candidate
            .dir
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(normalize_artist_key);
        if let Some(folder_artist) = dir_artist.filter(|name| artists.contains(name)) {
            insert_local_artist_image(
                &mut library.local_artist_images,
                folder_artist,
                &candidate.path,
                candidate.explicit,
            );
            continue;
        }
        if candidate.explicit
            && artists.len() == 1
            && let Some(artist) = artists.iter().next()
        {
            insert_local_artist_image(
                &mut library.local_artist_images,
                artist.clone(),
                &candidate.path,
                true,
            );
        }
    }
}

fn insert_local_artist_image(
    images: &mut HashMap<String, PathBuf>,
    artist: String,
    path: &Path,
    explicit: bool,
) {
    match images.entry(artist) {
        std::collections::hash_map::Entry::Vacant(slot) => {
            slot.insert(path.to_path_buf());
        }
        std::collections::hash_map::Entry::Occupied(mut slot) => {
            if explicit && !is_artist_image_file(slot.get()) {
                slot.insert(path.to_path_buf());
            }
        }
    }
}

fn merge_album_state(mut new_album: Album, existing: &Album) -> Album {
    if new_album.cover_path.is_none() || existing.manual_cover {
        new_album.cover_path = existing.cover_path.clone();
    }
    if existing.manual_cover {
        new_album.manual_cover = true;
    }
    new_album
}

fn album_metadata_key(album: &Album) -> (String, String) {
    (
        album.title.trim().to_lowercase(),
        album.artist.trim().to_lowercase(),
    )
}

pub fn merge_scanned_tracks(library: &mut Library, scanned_tracks: Vec<ScannedTrack>) {
    let on_disk = albums_with_files(library);
    merge_scanned_tracks_with_on_disk(library, scanned_tracks, &on_disk);
}

fn merge_scanned_tracks_with_on_disk(
    library: &mut Library,
    scanned_tracks: Vec<ScannedTrack>,
    on_disk: &HashSet<String>,
) {
    let mut track_indexes: HashMap<_, _> = library
        .tracks
        .iter()
        .enumerate()
        .map(|(index, track)| (track.id.clone(), index))
        .collect();
    let mut album_indexes: HashMap<_, _> = library
        .albums
        .iter()
        .enumerate()
        .map(|(index, album)| (album.id.clone(), index))
        .collect();
    // Safe to carry: a chosen cover, any artist-keyed (alb2_) one, or a current album's whose files all moved away; title-only ones collided.
    let legacy_album_indexes: HashMap<_, _> = library
        .albums
        .iter()
        .enumerate()
        .filter(|(_, album)| {
            if album_id_is_current(&album.id) {
                album.manual_cover && !on_disk.contains(album.id.as_str())
            } else {
                album.manual_cover || album.id.starts_with("alb2_")
            }
        })
        .map(|(index, album)| (album_metadata_key(album), index))
        .collect();

    for scanned in scanned_tracks {
        if let Some(&index) = track_indexes.get(&scanned.track.id) {
            library.tracks[index] = scanned.track;
        } else {
            let index = library.tracks.len();
            track_indexes.insert(scanned.track.id.clone(), index);
            library.tracks.push(scanned.track);
        }

        if let Some(&index) = album_indexes.get(&scanned.album.id) {
            library.albums[index] = merge_album_state(scanned.album, &library.albums[index]);
        } else {
            let mut album = scanned.album;
            if let Some(&legacy_index) = legacy_album_indexes.get(&album_metadata_key(&album)) {
                album = merge_album_state(album, &library.albums[legacy_index]);
            }
            let index = library.albums.len();
            album_indexes.insert(album.id.clone(), index);
            library.albums.push(album);
        }
    }
}

/// Albums with at least one track still on disk.
fn albums_with_files(library: &Library) -> HashSet<String> {
    library
        .tracks
        .iter()
        .filter(|track| track.id.local_path().is_some_and(Path::exists))
        .map(|track| track.album_id.clone())
        .collect()
}

const RELEASE_MARK: char = '~';

fn split_releases_by_folder(library: &Library) -> Vec<(usize, String)> {
    let mut groups: HashMap<&str, Vec<usize>> = HashMap::new();
    for (index, track) in library.tracks.iter().enumerate() {
        if track.id.local_path().is_none() || is_folder_album(&track.album_id) {
            continue;
        }
        let base = track
            .album_id
            .split(RELEASE_MARK)
            .next()
            .unwrap_or_default();
        groups.entry(base).or_default().push(index);
    }
    let mut moves = Vec::new();
    for (base, members) in groups {
        let folders: BTreeSet<String> = members
            .iter()
            .filter_map(|&index| library.tracks[index].id.local_path().map(folder_key))
            .collect();
        let tracks: Vec<&Track> = members
            .iter()
            .map(|&index| &library.tracks[index])
            .collect();
        let split = folders.len() > 1 && positions_collide(&tracks);
        for &index in &members {
            let Some(path) = library.tracks[index].id.local_path() else {
                continue;
            };
            let id = match split {
                true => format!("{base}{RELEASE_MARK}{}", folder_key(path)),
                false => base.to_string(),
            };
            moves.push((index, id));
        }
    }
    moves
}

/// Two tracks claiming the same disc and track number cannot be one release.
fn positions_collide(tracks: &[&Track]) -> bool {
    let mut seen = HashSet::new();
    tracks
        .iter()
        .filter_map(|track| {
            track
                .track_number
                .map(|number| (track.disc_number.unwrap_or(1), number))
        })
        .any(|position| !seen.insert(position))
}

pub(crate) fn settle_local_albums(library: &mut Library) {
    join_releases_split_by_album_artist(library);
    let mut groups: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (index, track) in library.tracks.iter().enumerate() {
        let Some(path) = track.id.local_path() else {
            continue;
        };
        // No album tag at all: its id is the folder alone, and there is no title to group by.
        if !is_folder_album(&track.album_id) || track.album_id == make_album_id("", None, path) {
            continue;
        }
        groups
            .entry((folder_key(path), title_key(track.album.trim())))
            .or_default()
            .push(index);
    }

    let tagged_by_folder_title = tagged_releases(library);
    let mut moves: Vec<(usize, String)> = Vec::new();
    for (key, members) in &groups {
        let tagged = tagged_by_folder_title.get(key);
        match tagged.map(BTreeSet::len) {
            Some(1) => {
                let release = tagged
                    .and_then(|ids| ids.iter().next())
                    .cloned()
                    .unwrap_or_default();
                moves.extend(members.iter().map(|&index| (index, release.clone())));
            }
            Some(_) => {}
            None => {
                let tracks: Vec<&Track> = members
                    .iter()
                    .map(|&index| &library.tracks[index])
                    .collect();
                let split = positions_collide(&tracks);
                for &index in members {
                    let track = &library.tracks[index];
                    let Some(path) = track.id.local_path() else {
                        continue;
                    };
                    let base = make_album_id(&track.album, None, path);
                    let id = if split {
                        format!("{base}_{}", title_key(track.artist.trim()))
                    } else {
                        base
                    };
                    moves.push((index, id));
                }
            }
        }
    }

    moves.extend(split_releases_by_folder(library));
    let mut album_rows: HashMap<String, usize> = library
        .albums
        .iter()
        .enumerate()
        .map(|(index, album)| (album.id.clone(), index))
        .collect();
    for (index, id) in moves {
        let old = std::mem::replace(&mut library.tracks[index].album_id, id.clone());
        if old == id || album_rows.contains_key(&id) {
            continue;
        }
        let Some(&row) = album_rows.get(&old) else {
            continue;
        };
        // The old row's cover may be another artist's, so a new album finds its own.
        let mut album = library.albums[row].clone();
        album.id = id.clone();
        album.cover_path = None;
        album.manual_cover = false;
        album_rows.insert(id, library.albums.len());
        library.albums.push(album);
    }

    let mut members: HashMap<&str, Vec<&Track>> = HashMap::new();
    for track in &library.tracks {
        members
            .entry(track.album_id.as_str())
            .or_default()
            .push(track);
    }
    let credits: Vec<(usize, String)> = library
        .albums
        .iter()
        .enumerate()
        .filter(|(_, album)| is_folder_album(&album.id))
        .filter_map(|(index, album)| {
            let tracks = members.get(album.id.as_str())?;
            Some((index, album_credit(album, tracks.iter().copied())))
        })
        .collect();
    for (index, credit) in credits {
        library.albums[index].artist = credit;
    }
}

/// One folder holding one album title whose files disagree on the album artist ("A", "A feat. B") is one release, not one per credit, unless two files claim the same disc and track.
fn join_releases_split_by_album_artist(library: &mut Library) {
    let mut groups: HashMap<(String, String), Vec<usize>> = HashMap::new();
    for (index, track) in library.tracks.iter().enumerate() {
        let Some(path) = track.id.local_path() else {
            continue;
        };
        if is_folder_album(&track.album_id) || !album_id_is_current(&track.album_id) {
            continue;
        }
        groups
            .entry((folder_key(path), title_key(track.album.trim())))
            .or_default()
            .push(index);
    }

    let mut retired: HashMap<String, String> = HashMap::new();
    for members in groups.values() {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        for &index in members {
            *counts
                .entry(library.tracks[index].album_id.as_str())
                .or_default() += 1;
        }
        if counts.len() < 2 {
            continue;
        }
        let tracks: Vec<&Track> = members
            .iter()
            .map(|&index| &library.tracks[index])
            .collect();
        if positions_collide(&tracks) {
            continue;
        }
        let Some((&release, &count)) = counts
            .iter()
            .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
        else {
            continue;
        };
        let shared = count * 2 > members.len();
        let release = release.to_string();
        let others: Vec<String> = counts
            .keys()
            .filter(|id| **id != release)
            .map(|id| id.to_string())
            .collect();
        for &index in members {
            library.tracks[index].album_id = release.clone();
        }
        if !shared && let Some(row) = library.albums.iter_mut().find(|row| row.id == release) {
            row.artist = crate::VARIOUS_ARTISTS.to_string();
        }
        for other in others {
            retired.insert(other, release.clone());
        }
    }
    if retired.is_empty() {
        return;
    }

    let covers: Vec<(String, Album)> = library
        .albums
        .iter()
        .filter_map(|row| Some((retired.get(&row.id)?.clone(), row.clone())))
        .collect();
    for (release, old) in covers {
        if let Some(row) = library.albums.iter_mut().find(|row| row.id == release)
            && row.cover_path.is_none()
            && old.cover_path.is_some()
        {
            row.cover_path = old.cover_path;
            row.manual_cover = old.manual_cover;
        }
    }
    let in_use: HashSet<&str> = library
        .tracks
        .iter()
        .map(|track| track.album_id.as_str())
        .collect();
    let gone: HashSet<String> = retired
        .keys()
        .filter(|id| !in_use.contains(id.as_str()))
        .cloned()
        .collect();
    library.albums.retain(|row| !gone.contains(&row.id));
}

/// The tagged releases in each (album folder, title): the albums an untagged file there could belong to.
fn tagged_releases(library: &Library) -> HashMap<(String, String), BTreeSet<String>> {
    let mut releases: HashMap<(String, String), BTreeSet<String>> = HashMap::new();
    for track in &library.tracks {
        let Some(path) = track.id.local_path() else {
            continue;
        };
        if is_folder_album(&track.album_id) || !album_id_is_current(&track.album_id) {
            continue;
        }
        releases
            .entry((folder_key(path), title_key(track.album.trim())))
            .or_default()
            .insert(track.album_id.clone());
    }
    releases
}

struct CollectedMedia {
    audio_files: Vec<PathBuf>,
    artist_image_dirs: Vec<ArtistImageCandidate>,
    incomplete_dirs: Vec<PathBuf>,
}

/// Each directory is read once, by its real path where one is reachable: real
/// directories are all walked before any symlinked one, which only adds what
/// the walk has not reached, and a link back up the tree is not followed.
async fn collect_audio_files(root: &Path) -> std::io::Result<CollectedMedia> {
    let mut audio_files = Vec::new();
    let mut artist_image_dirs = Vec::new();
    let mut incomplete_dirs = Vec::new();
    let mut visited = HashSet::new();
    let root_canon = tokio::fs::canonicalize(root).await?;
    let mut root_entries = tokio::fs::read_dir(root).await?;
    visited.insert(root_canon);
    let mut dirs = Vec::new();
    let mut linked = Vec::new();
    let mut root_has_audio = false;
    let mut root_has_disc_subdir = false;
    let mut root_folder_covers = Vec::new();

    while let Some(entry) = root_entries.next_entry().await? {
        let path = entry.path();
        let is_dir = match tokio::fs::metadata(&path).await {
            Ok(meta) => meta.is_dir(),
            Err(_) => {
                incomplete_dirs.push(path);
                continue;
            }
        };
        if is_dir {
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| disc_of(name).is_some())
            {
                root_has_disc_subdir = true;
            }
            if entry.file_type().await.is_ok_and(|t| t.is_symlink()) {
                linked.push(path);
            } else {
                dirs.push(path);
            }
        } else if is_artist_image_file(&path) {
            artist_image_dirs.push(ArtistImageCandidate {
                dir: root.to_path_buf(),
                path,
                explicit: true,
            });
        } else if is_artist_folder_cover_file(&path) {
            root_folder_covers.push(path);
        } else if is_audio_file(&path) {
            root_has_audio = true;
            audio_files.push(path);
        }
    }
    if !root_has_audio && !root_has_disc_subdir {
        for path in root_folder_covers {
            artist_image_dirs.push(ArtistImageCandidate {
                dir: root.to_path_buf(),
                path,
                explicit: false,
            });
        }
    }

    while let Some(dir) = dirs.pop().or_else(|| linked.pop()) {
        let Ok(canon) = tokio::fs::canonicalize(&dir).await else {
            incomplete_dirs.push(dir);
            continue;
        };
        if visited.contains(&canon) {
            continue;
        }
        let mut entries = match tokio::fs::read_dir(&dir).await {
            Ok(e) => e,
            Err(_) => {
                incomplete_dirs.push(dir);
                continue;
            }
        };
        visited.insert(canon);
        let mut dir_has_audio = false;
        let mut dir_has_disc_subdir = false;
        let mut dir_folder_covers = Vec::new();
        let mut dir_complete = true;

        loop {
            let entry = match entries.next_entry().await {
                Ok(Some(entry)) => entry,
                Ok(None) => break,
                Err(_) => {
                    dir_complete = false;
                    break;
                }
            };
            let path = entry.path();
            let is_dir = match tokio::fs::metadata(&path).await {
                Ok(meta) => meta.is_dir(),
                Err(_) => {
                    incomplete_dirs.push(path);
                    continue;
                }
            };
            if is_dir {
                if path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| disc_of(name).is_some())
                {
                    dir_has_disc_subdir = true;
                }
                if entry.file_type().await.is_ok_and(|t| t.is_symlink()) {
                    linked.push(path);
                } else {
                    dirs.push(path);
                }
            } else if is_artist_image_file(&path) {
                artist_image_dirs.push(ArtistImageCandidate {
                    dir: dir.clone(),
                    path,
                    explicit: true,
                });
            } else if is_artist_folder_cover_file(&path) {
                dir_folder_covers.push(path);
            } else if is_audio_file(&path) {
                dir_has_audio = true;
                audio_files.push(path);
            }
        }
        if !dir_complete {
            incomplete_dirs.push(dir.clone());
        } else if !dir_has_audio && !dir_has_disc_subdir {
            for path in dir_folder_covers {
                artist_image_dirs.push(ArtistImageCandidate {
                    dir: dir.clone(),
                    path,
                    explicit: false,
                });
            }
        }
    }

    Ok(CollectedMedia {
        audio_files,
        artist_image_dirs,
        incomplete_dirs,
    })
}

pub fn is_audio_file(path: &Path) -> bool {
    let extensions = ["mp3", "flac", "m4a", "wav", "ogg", "opus", "mp4", "mka"];
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| extensions.iter().any(|e| s.eq_ignore_ascii_case(e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[tokio::test]
    async fn a_symlinked_alias_yields_the_real_path_and_a_cycle_ends() {
        let root = std::env::temp_dir().join(format!("kopuz-alias-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let album = root.join("Artist").join("Album");
        std::fs::create_dir_all(&album).unwrap();
        std::fs::write(album.join("song.flac"), b"").unwrap();
        std::fs::write(root.join("Artist").join("artist.jpg"), b"").unwrap();
        std::os::unix::fs::symlink(&album, root.join("Alias")).unwrap();
        std::os::unix::fs::symlink(&root, album.join("loop")).unwrap();

        let collected = collect_audio_files(&root).await.unwrap();
        let _ = std::fs::remove_dir_all(&root);

        assert_eq!(collected.audio_files, vec![album.join("song.flac")]);
        assert_eq!(collected.artist_image_dirs.len(), 1);
    }
    use crate::models::{Album, Track, TrackId};
    use lofty::file::{AudioFile, TaggedFileExt};
    use lofty::tag::Accessor;

    fn track(path: &str, album_id: &str, title: &str) -> Track {
        Track {
            id: TrackId::Local(path.into()),
            cover: None,
            album_id: album_id.to_string(),
            title: title.to_string(),
            artist: "Artist".to_string(),
            artists: vec!["Artist".to_string()],
            credits: Vec::new(),
            album: "Album".to_string(),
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

    fn album(id: &str) -> Album {
        Album {
            id: id.to_string(),
            title: "Album".to_string(),
            artist: "Artist".to_string(),
            genre: "Unknown".to_string(),
            year: 0,
            cover_path: None,
            manual_cover: false,
            artist_id: None,
            artist_key: None,
        }
    }

    #[test]
    fn merge_is_indexed_and_keeps_existing_album_state() {
        let manual_cover = PathBuf::from("/covers/manual.jpg");
        let mut existing_album = album("album-a");
        existing_album.title = "Old Album".to_string();
        existing_album.genre = "Old Genre".to_string();
        existing_album.cover_path = Some(manual_cover.clone());
        existing_album.manual_cover = true;
        let mut library = Library {
            tracks: vec![track("/music/old.flac", "album-a", "Old")],
            albums: vec![existing_album],
            ..Default::default()
        };

        merge_scanned_tracks(
            &mut library,
            vec![
                ScannedTrack {
                    track: track("/music/old.flac", "album-a", "Updated"),
                    album: {
                        let mut updated = album("album-a");
                        updated.title = "Updated Album".to_string();
                        updated.genre = "Updated Genre".to_string();
                        updated
                    },
                },
                ScannedTrack {
                    track: track("/music/new.flac", "album-b", "New"),
                    album: album("album-b"),
                },
            ],
        );

        assert_eq!(library.tracks.len(), 2);
        assert_eq!(library.tracks[0].title, "Updated");
        assert_eq!(library.albums.len(), 2);
        assert_eq!(library.albums[0].title, "Updated Album");
        assert_eq!(library.albums[0].genre, "Updated Genre");
        assert_eq!(library.albums[0].cover_path, Some(manual_cover));
        assert!(library.albums[0].manual_cover);
    }

    #[test]
    fn merge_carries_cover_state_from_matching_legacy_album() {
        let manual_cover = PathBuf::from("/covers/manual.jpg");
        let mut legacy_album = album("alb2_6_yaşar_divane");
        legacy_album.title = "Divane".to_string();
        legacy_album.artist = "Yaşar".to_string();
        legacy_album.cover_path = Some(manual_cover.clone());
        legacy_album.manual_cover = true;
        let mut scanned_album = album("alb3_6_yaşar_divane");
        scanned_album.title = "Divane".to_string();
        scanned_album.artist = "Yaşar".to_string();
        let mut library = Library {
            tracks: vec![track("/music/divane.flac", "alb2_6_yaşar_divane", "Divane")],
            albums: vec![legacy_album],
            ..Default::default()
        };

        merge_scanned_tracks(
            &mut library,
            vec![ScannedTrack {
                track: track("/music/divane.flac", "alb3_6_yaşar_divane", "Divane"),
                album: scanned_album,
            }],
        );

        assert_eq!(library.tracks[0].album_id, "alb3_6_yaşar_divane");
        assert_eq!(library.albums.len(), 2);
        assert_eq!(library.albums[1].cover_path, Some(manual_cover));
        assert!(library.albums[1].manual_cover);
    }

    /// A file as a scan files it: the id its own tags give, and an album row for that id.
    fn scanned(
        library: &mut Library,
        path: &str,
        title: &str,
        album_artist: Option<&str>,
        artist: &str,
        number: u32,
    ) {
        let id = make_album_id(title, album_artist, Path::new(path));
        let mut track = track(path, &id, &format!("t{number}"));
        track.album = title.to_string();
        track.artist = artist.to_string();
        track.track_number = Some(number);
        if !library.albums.iter().any(|row| row.id == id) {
            let mut row = album(&id);
            row.title = title.to_string();
            row.artist = album_artist.unwrap_or(artist).to_string();
            row.cover_path = Some(PathBuf::from(format!("/covers/{artist}.jpg")));
            library.albums.push(row);
        }
        library.tracks.push(track);
    }

    fn album_of<'a>(library: &'a Library, path: &str) -> &'a Album {
        let id = &library
            .tracks
            .iter()
            .find(|track| track.id.local_path() == Some(Path::new(path)))
            .expect("track")
            .album_id;
        library
            .albums
            .iter()
            .find(|album| &album.id == id)
            .expect("album row")
    }

    #[test]
    fn two_releases_of_one_album_in_two_folders_stay_apart() {
        let mut library = Library::default();
        for folder in ["original", "remaster"] {
            for number in 1..=2 {
                let path = format!("/music/{folder}/{number}.flac");
                scanned(
                    &mut library,
                    &path,
                    "Divane",
                    Some("Yaşar"),
                    "Yaşar",
                    number,
                );
            }
        }
        settle_local_albums(&mut library);

        let original = album_of(&library, "/music/original/1.flac").id.clone();
        let remaster = album_of(&library, "/music/remaster/1.flac").id.clone();
        assert_ne!(original, remaster);
        assert_eq!(album_of(&library, "/music/original/2.flac").id, original);
        assert_eq!(album_of(&library, "/music/remaster/2.flac").id, remaster);

        settle_local_albums(&mut library);
        assert_eq!(album_of(&library, "/music/original/1.flac").id, original);
    }

    #[test]
    fn one_release_spread_over_two_folders_stays_one_album() {
        let mut library = Library::default();
        scanned(
            &mut library,
            "/music/a/1.flac",
            "Divane",
            Some("Yaşar"),
            "Yaşar",
            1,
        );
        scanned(
            &mut library,
            "/music/b/2.flac",
            "Divane",
            Some("Yaşar"),
            "Yaşar",
            2,
        );
        settle_local_albums(&mut library);

        assert_eq!(
            album_of(&library, "/music/a/1.flac").id,
            album_of(&library, "/music/b/2.flac").id
        );
    }

    #[test]
    fn a_release_whose_twin_is_gone_joins_back_into_one_album() {
        let mut library = Library::default();
        for folder in ["original", "remaster"] {
            scanned(
                &mut library,
                &format!("/music/{folder}/1.flac"),
                "Divane",
                Some("Yaşar"),
                "Yaşar",
                1,
            );
        }
        settle_local_albums(&mut library);
        library
            .tracks
            .retain(|track| track.id.local_path() != Some(Path::new("/music/remaster/1.flac")));
        settle_local_albums(&mut library);

        assert_eq!(
            album_of(&library, "/music/original/1.flac").id,
            make_album_id("Divane", Some("Yaşar"), Path::new("/music/original/1.flac"))
        );
    }

    #[test]
    fn same_titled_albums_flat_in_one_folder_split_by_artist() {
        let mut library = Library::default();
        for (artist, file) in [("Metallica", "m"), ("2Pac", "p"), ("Guns N' Roses", "g")] {
            for number in 1..=2 {
                let path = format!("/music/{file}{number}.mp3");
                scanned(&mut library, &path, "Greatest Hits", None, artist, number);
            }
        }
        settle_local_albums(&mut library);

        let metallica = album_of(&library, "/music/m1.mp3");
        let pac = album_of(&library, "/music/p1.mp3");
        assert_ne!(metallica.id, pac.id);
        assert_eq!(album_of(&library, "/music/m2.mp3").id, metallica.id);
        assert_eq!(
            (metallica.artist.as_str(), pac.artist.as_str()),
            ("Metallica", "2Pac")
        );
        assert_eq!(
            metallica.cover_path, None,
            "a split album finds its own cover"
        );
    }

    #[test]
    fn an_untagged_compilation_stays_one_album_credited_to_various_artists() {
        let mut library = Library::default();
        scanned(&mut library, "/music/hits/1.mp3", "Hits", None, "Ana", 1);
        scanned(&mut library, "/music/hits/2.mp3", "Hits", None, "Bo", 2);
        settle_local_albums(&mut library);

        let first = album_of(&library, "/music/hits/1.mp3");
        assert_eq!(album_of(&library, "/music/hits/2.mp3").id, first.id);
        assert_eq!(first.artist, crate::VARIOUS_ARTISTS);
    }

    #[test]
    fn untagged_files_join_the_tagged_release_beside_them() {
        let mut library = Library::default();
        scanned(
            &mut library,
            "/music/load/1.flac",
            "Load",
            Some("Metallica"),
            "Metallica",
            1,
        );
        scanned(
            &mut library,
            "/music/load/2.flac",
            "Load",
            None,
            "Metallica",
            2,
        );
        settle_local_albums(&mut library);

        assert_eq!(
            album_of(&library, "/music/load/2.flac").id,
            album_of(&library, "/music/load/1.flac").id
        );
    }

    #[test]
    fn a_release_whose_files_disagree_on_the_album_artist_is_one_album() {
        let mut library = Library::default();
        scanned(
            &mut library,
            "/music/duets/1.flac",
            "Duets",
            Some("Ana"),
            "Ana",
            1,
        );
        scanned(
            &mut library,
            "/music/duets/2.flac",
            "Duets",
            Some("Ana feat. Bo"),
            "Ana feat. Bo",
            2,
        );
        scanned(
            &mut library,
            "/music/duets/3.flac",
            "Duets",
            Some("Ana"),
            "Ana",
            3,
        );
        settle_local_albums(&mut library);

        let first = album_of(&library, "/music/duets/1.flac");
        assert_eq!(album_of(&library, "/music/duets/2.flac").id, first.id);
        assert_eq!(album_of(&library, "/music/duets/3.flac").id, first.id);
        assert_eq!(first.artist, "Ana", "the credit most files share");
        assert_eq!(
            library
                .albums
                .iter()
                .filter(|row| row.title == "Duets")
                .count(),
            1,
            "the merged credit leaves no empty album behind"
        );
    }

    #[test]
    fn a_release_with_no_majority_album_artist_is_credited_to_various_artists() {
        let mut library = Library::default();
        scanned(
            &mut library,
            "/music/mix/1.flac",
            "Mix",
            Some("Ana"),
            "Ana",
            1,
        );
        scanned(
            &mut library,
            "/music/mix/2.flac",
            "Mix",
            Some("Bo"),
            "Bo",
            2,
        );
        settle_local_albums(&mut library);

        let first = album_of(&library, "/music/mix/1.flac");
        assert_eq!(album_of(&library, "/music/mix/2.flac").id, first.id);
        assert_eq!(first.artist, crate::VARIOUS_ARTISTS);
    }

    #[test]
    fn same_titled_releases_with_their_own_album_artists_stay_apart() {
        let mut library = Library::default();
        for (artist, file) in [("Metallica", "m"), ("2Pac", "p")] {
            for number in 1..=2 {
                let path = format!("/music/{file}{number}.mp3");
                scanned(
                    &mut library,
                    &path,
                    "Greatest Hits",
                    Some(artist),
                    artist,
                    number,
                );
            }
        }
        settle_local_albums(&mut library);

        assert_ne!(
            album_of(&library, "/music/m1.mp3").id,
            album_of(&library, "/music/p1.mp3").id
        );
    }

    #[test]
    fn settling_twice_changes_nothing() {
        let mut library = Library::default();
        scanned(&mut library, "/music/a1.mp3", "Greatest Hits", None, "A", 1);
        scanned(&mut library, "/music/b1.mp3", "Greatest Hits", None, "B", 1);
        settle_local_albums(&mut library);
        let once: Vec<String> = library.tracks.iter().map(|t| t.album_id.clone()).collect();
        settle_local_albums(&mut library);
        let twice: Vec<String> = library.tracks.iter().map(|t| t.album_id.clone()).collect();
        assert_eq!(once, twice);
    }

    #[test]
    fn an_artist_keyed_legacy_album_carries_its_automatic_cover() {
        let cover = PathBuf::from("/covers/alb2_6_yaşar_divane.jpg");
        let mut legacy_album = album("alb2_6_yaşar_divane");
        legacy_album.title = "Divane".to_string();
        legacy_album.artist = "Yaşar".to_string();
        legacy_album.cover_path = Some(cover.clone());
        let mut scanned_album = album("alb3_6_yaşar_divane");
        scanned_album.title = "Divane".to_string();
        scanned_album.artist = "Yaşar".to_string();
        let mut library = Library {
            albums: vec![legacy_album],
            ..Default::default()
        };

        merge_scanned_tracks(
            &mut library,
            vec![ScannedTrack {
                track: track("/music/divane.flac", "alb3_6_yaşar_divane", "Divane"),
                album: scanned_album,
            }],
        );

        assert_eq!(library.albums[1].cover_path, Some(cover));
        assert!(!library.albums[1].manual_cover);
    }

    /// A mono 16-bit PCM WAV with no tags.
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
    async fn a_rescan_retitles_an_untagged_album_stored_as_unknown_album() {
        let root = std::env::temp_dir().join(format!("kopuz-retitle-{}", std::process::id()));
        let folder = root.join("Untagged");
        std::fs::create_dir_all(&folder).expect("folder");
        let path = folder.join("01.wav");
        std::fs::write(&path, silent_wav()).expect("wav");
        let id = make_album_id("", None, &path);
        let mut stored = track(path.to_str().expect("utf-8 path"), &id, "01");
        stored.album = "Unknown Album".to_string();
        let mut row = album(&id);
        row.title = "Unknown Album".to_string();
        let mut library = Library {
            tracks: vec![stored],
            albums: vec![row],
            ..Default::default()
        };

        let scan = scan_directory(
            root.clone(),
            root.join("covers"),
            &mut library,
            Arc::new(|_| {}),
        )
        .await;
        let _ = std::fs::remove_dir_all(&root);
        scan.expect("scan");

        assert_eq!(library.tracks.len(), 1);
        assert_eq!(library.tracks[0].album, "Untagged");
        assert_eq!(library.tracks[0].album_id, id);
        // A row stored before bit depth was read gets it from the rescan.
        assert_eq!(
            (library.tracks[0].khz, library.tracks[0].bit_depth),
            (8_000, 16)
        );
        assert_eq!(
            album_of(&library, path.to_str().expect("utf-8 path")).title,
            "Untagged"
        );
    }

    fn write_test_mp3(path: &Path, title: &str, genre: &str) {
        let mut mp3 = Vec::new();
        for _ in 0..4 {
            mp3.extend_from_slice(&[0xff, 0xfb, 0x90, 0x64]);
            mp3.resize(mp3.len() + 413, 0);
        }
        std::fs::write(path, mp3).expect("write mp3 frames");

        let mut tagged_file = lofty::probe::Probe::open(path)
            .expect("probe mp3")
            .read()
            .expect("read mp3");
        let mut tag = lofty::tag::Tag::new(lofty::tag::TagType::Id3v2);
        tag.set_title(title.to_string());
        tag.set_artist("Artist".to_string());
        tag.set_album("Album".to_string());
        tag.set_genre(genre.to_string());
        tagged_file.insert_tag(tag);
        tagged_file
            .save_to_path(path, lofty::config::WriteOptions::default())
            .expect("write mp3 tags");
    }

    #[tokio::test]
    async fn rescanning_an_existing_mp3_updates_metadata_without_changing_identity() {
        let root = std::env::temp_dir().join(format!("kopuz-rescan-mp3-{}", std::process::id()));
        std::fs::create_dir_all(&root).expect("folder");
        let path = root.join("track.mp3");
        write_test_mp3(&path, "Old Title", "Old Genre");
        let mut library = Library::default();

        scan_directory(
            root.clone(),
            root.join("covers"),
            &mut library,
            Arc::new(|_| {}),
        )
        .await
        .expect("initial scan");
        let original_id = library.tracks[0].id.clone();
        assert_eq!(library.tracks[0].title, "Old Title");
        assert_eq!(
            album_of(&library, path.to_str().expect("utf-8 path")).genre,
            "Old Genre"
        );

        write_test_mp3(&path, "Updated Title", "Updated Genre");
        scan_directory(
            root.clone(),
            root.join("covers"),
            &mut library,
            Arc::new(|_| {}),
        )
        .await
        .expect("rescan");

        assert_eq!(library.tracks.len(), 1);
        assert_eq!(library.tracks[0].id, original_id);
        assert_eq!(library.tracks[0].title, "Updated Title");
        assert_eq!(library.albums.len(), 1);
        assert_eq!(
            album_of(&library, path.to_str().expect("utf-8 path")).genre,
            "Updated Genre"
        );
        std::fs::remove_dir_all(&root).expect("remove test directory");
    }

    #[test]
    fn merge_does_not_carry_ambiguous_legacy_automatic_cover() {
        let mut legacy_album = album("alb_divane");
        legacy_album.title = "Divane".to_string();
        legacy_album.artist = "Yaşar".to_string();
        legacy_album.cover_path = Some(PathBuf::from("/covers/wrong-artist.jpg"));
        let mut scanned_album = album("alb3_6_yaşar_divane");
        scanned_album.title = "Divane".to_string();
        scanned_album.artist = "Yaşar".to_string();
        let mut library = Library {
            albums: vec![legacy_album],
            ..Default::default()
        };

        merge_scanned_tracks(
            &mut library,
            vec![ScannedTrack {
                track: track("/music/divane.flac", "alb3_6_yaşar_divane", "Divane"),
                album: scanned_album,
            }],
        );

        assert_eq!(library.albums[1].cover_path, None);
        assert!(!library.albums[1].manual_cover);
    }

    #[test]
    fn named_artist_folder_image_binds_even_with_featured_guests() {
        let mut t1 = track("/music/Kenshi Yonezu/Album/01.flac", "al-1", "One");
        t1.artist = "Kenshi Yonezu".into();
        t1.artists = vec!["Kenshi Yonezu".into(), "Daoko".into()];
        let mut library = Library {
            tracks: vec![t1],
            ..Default::default()
        };

        let candidates = vec![
            ArtistImageCandidate {
                dir: PathBuf::from("/music/Kenshi Yonezu"),
                path: PathBuf::from("/music/Kenshi Yonezu/folder.jpg"),
                explicit: false,
            },
            ArtistImageCandidate {
                dir: PathBuf::from("/music/Kenshi Yonezu"),
                path: PathBuf::from("/music/Kenshi Yonezu/artist.jpg"),
                explicit: true,
            },
            ArtistImageCandidate {
                dir: PathBuf::from("/music/Other"),
                path: PathBuf::from("/music/Other/folder.jpg"),
                explicit: false,
            },
        ];

        assign_local_artist_images(&mut library, &candidates);

        assert_eq!(
            library.local_artist_images.get("kenshi yonezu"),
            Some(&PathBuf::from("/music/Kenshi Yonezu/artist.jpg"))
        );
        assert!(!library.local_artist_images.contains_key("daoko"));
    }

    #[test]
    fn explicit_artist_image_overrides_earlier_folder_cover_across_roots() {
        let mut t1 = track("/root-a/Ada/Album/01.flac", "al-1", "One");
        t1.artist = "Ada".into();
        t1.artists = vec!["Ada".into()];
        let mut t2 = track("/root-b/Ada/Album/02.flac", "al-2", "Two");
        t2.artist = "Ada".into();
        t2.artists = vec!["Ada".into()];
        let mut library = Library {
            tracks: vec![t1, t2],
            ..Default::default()
        };

        assign_local_artist_images(
            &mut library,
            &[ArtistImageCandidate {
                dir: PathBuf::from("/root-a/Ada"),
                path: PathBuf::from("/root-a/Ada/folder.jpg"),
                explicit: false,
            }],
        );
        assert_eq!(
            library.local_artist_images.get("ada"),
            Some(&PathBuf::from("/root-a/Ada/folder.jpg"))
        );

        assign_local_artist_images(
            &mut library,
            &[ArtistImageCandidate {
                dir: PathBuf::from("/root-b/Ada"),
                path: PathBuf::from("/root-b/Ada/artist.jpg"),
                explicit: true,
            }],
        );
        assert_eq!(
            library.local_artist_images.get("ada"),
            Some(&PathBuf::from("/root-b/Ada/artist.jpg"))
        );

        assign_local_artist_images(
            &mut library,
            &[ArtistImageCandidate {
                dir: PathBuf::from("/root-a/Ada"),
                path: PathBuf::from("/root-a/Ada/artist.png"),
                explicit: true,
            }],
        );
        assert_eq!(
            library.local_artist_images.get("ada"),
            Some(&PathBuf::from("/root-b/Ada/artist.jpg"))
        );
    }

    #[tokio::test]
    async fn multidisc_album_folder_cover_is_not_promoted_as_artist_portrait() {
        let root = std::env::temp_dir().join(format!("kopuz-multidisc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let disc = root.join("Ada").join("Ada").join("CD1");
        std::fs::create_dir_all(&disc).unwrap();
        std::fs::write(disc.join("01.flac"), b"").unwrap();
        std::fs::write(root.join("Ada").join("Ada").join("cover.jpg"), b"").unwrap();
        std::fs::write(root.join("Ada").join("folder.jpg"), b"").unwrap();

        let collected = collect_audio_files(&root).await.unwrap();
        let _ = std::fs::remove_dir_all(&root);

        assert_eq!(
            collected.artist_image_dirs,
            vec![ArtistImageCandidate {
                dir: root.join("Ada"),
                path: root.join("Ada").join("folder.jpg"),
                explicit: false,
            }]
        );
    }
}
