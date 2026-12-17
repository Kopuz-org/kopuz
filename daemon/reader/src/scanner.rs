use super::metadata::{
    ScannedTrack, album_credit, album_id_is_current, folder_key, is_folder_album, make_album_id,
    read_metadata, title_key,
};
use super::models::{Album, Library, Track};
use super::utils::is_artist_image_file;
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

#[tracing::instrument(name = "library.scan", skip(_cover_cache, library, on_progress), fields(dir = %dir.display()))]
pub async fn scan_directory(
    dir: PathBuf,
    _cover_cache: PathBuf,
    library: &mut Library,
    on_progress: Arc<dyn Fn(String) + Send + Sync>,
) -> std::io::Result<()> {
    library
        .local_artist_images
        .retain(|_, image_path| !image_path.starts_with(&dir));

    let (mut all_audio, artist_image_dirs) = collect_audio_files(&dir).await;
    all_audio.sort_unstable();
    tracing::info!(
        audio_files = all_audio.len(),
        existing = library.tracks.len(),
        "scanning library directory"
    );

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

            tokio::task::spawn_blocking(move || {
                let mut scanned = Vec::with_capacity(chunk.len());
                for path in chunk {
                    let result = read_metadata(&path);
                    let count = completed.fetch_add(1, Ordering::Relaxed) + 1;
                    if (count.is_multiple_of(PROGRESS_INTERVAL) || count == total)
                        && let Some(name) = path.file_name()
                    {
                        pr(name.to_string_lossy().into_owned());
                    }
                    scanned.extend(result);
                }
                scanned
            })
        })
        .collect();

    let mut scanned_tracks = Vec::with_capacity(all_audio.len());
    for handle in handles {
        match handle.await {
            Ok(mut scanned) => scanned_tracks.append(&mut scanned),
            Err(e) => tracing::warn!("scan task failed: {e}"),
        }
    }

    merge_scanned_tracks(library, scanned_tracks);
    settle_local_albums(library);

    for (img_dir, img_path) in artist_image_dirs {
        let artists: HashSet<String> = library
            .tracks
            .iter()
            .filter(|t| t.id.local_path().is_some_and(|p| p.starts_with(&img_dir)))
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

        if artists.len() == 1
            && let Some(artist) = artists.iter().next()
        {
            library
                .local_artist_images
                .entry(artist.clone())
                .or_insert(img_path);
        }
    }

    tracing::info!(total_tracks = library.tracks.len(), "library scan complete");
    Ok(())
}

fn album_metadata_key(album: &Album) -> (String, String) {
    (
        album.title.trim().to_lowercase(),
        album.artist.trim().to_lowercase(),
    )
}

pub fn merge_scanned_tracks(library: &mut Library, scanned_tracks: Vec<ScannedTrack>) {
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
    let on_disk = albums_with_files(library);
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
            library.albums[index] = scanned.album.merge_state(&library.albums[index]);
        } else {
            let mut album = scanned.album;
            if let Some(&legacy_index) = legacy_album_indexes.get(&album_metadata_key(&album)) {
                album = album.merge_state(&library.albums[legacy_index]);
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

/// Each directory is read once, by its real path where one is reachable: real
/// directories are all walked before any symlinked one, which only adds what
/// the walk has not reached, and a link back up the tree is not followed.
async fn collect_audio_files(root: &Path) -> (Vec<PathBuf>, Vec<(PathBuf, PathBuf)>) {
    let mut audio_files = Vec::new();
    let mut artist_image_dirs = Vec::new();
    let mut visited = HashSet::new();
    let mut dirs = vec![root.to_path_buf()];
    let mut linked = Vec::new();

    while let Some(dir) = dirs.pop().or_else(|| linked.pop()) {
        let Ok(canon) = tokio::fs::canonicalize(&dir).await else {
            continue;
        };
        if !visited.insert(canon) {
            continue;
        }
        let mut entries = match tokio::fs::read_dir(&dir).await {
            Ok(e) => e,
            Err(_) => continue,
        };

        while let Ok(Some(entry)) = entries.next_entry().await {
            let path = entry.path();
            let is_dir = tokio::fs::metadata(&path).await.is_ok_and(|t| t.is_dir());
            if is_dir {
                if entry.file_type().await.is_ok_and(|t| t.is_symlink()) {
                    linked.push(path);
                } else {
                    dirs.push(path);
                }
            } else if is_artist_image_file(&path) {
                artist_image_dirs.push((dir.clone(), path));
            } else if is_audio_file(&path) {
                audio_files.push(path);
            }
        }
    }

    (audio_files, artist_image_dirs)
}

pub fn is_audio_file(path: &Path) -> bool {
    let extensions = ["mp3", "flac", "m4a", "wav", "ogg", "opus", "mp4", "mka"];
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| extensions.iter().any(|e| s.eq_ignore_ascii_case(e)))
}

#[cfg(test)]
mod tests;
