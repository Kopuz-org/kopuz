//! Files, folders and M3U playlists handed to the queue from outside the app: dropped on it, or opened with it.

use std::path::{Path, PathBuf};

use api::{FileList, TrackInfo};
use components::format::{t, t_with};
use gpui_kit::{App, ExternalPaths, SharedString, Task};
use link::Link;
use store::{Notices, QueueModel};

/// What was dropped, in the order it was dropped.
#[derive(Debug, Default, PartialEq, Eq)]
struct Dropped {
    lists: Vec<FileList>,
    /// Playlists that cannot be read.
    unusable: usize,
}

impl Dropped {
    /// Read folders and playlists off the disk, keeping everything where it was in the drop.
    fn read(paths: &[PathBuf]) -> Self {
        let mut dropped = Self::default();
        for path in paths {
            if path.is_dir() {
                let mut files = Vec::new();
                audio_under(path, &mut files);
                dropped.add_files(files);
            } else if has_extension(path, PLAYLISTS) {
                match std::fs::read(path) {
                    Ok(text) => dropped.lists.push(FileList::Playlist {
                        m3u: String::from_utf8_lossy(&text).into_owned(),
                        base_dir: path.parent().map(|dir| dir.to_string_lossy().into_owned()),
                    }),
                    Err(error) => {
                        tracing::warn!(%error, "could not read a dropped playlist");
                        dropped.unusable += 1;
                    }
                }
            } else {
                // Whether it is audio is for the daemon to say; it reads formats no folder scan picks up.
                dropped.add_files(vec![path.to_string_lossy().into_owned()]);
            }
        }
        dropped
    }

    fn add_files(&mut self, files: Vec<String>) {
        match self.lists.last_mut() {
            _ if files.is_empty() => {}
            Some(FileList::Paths(paths)) => paths.extend(files),
            _ => self.lists.push(FileList::Paths(files)),
        }
    }
}

const PLAYLISTS: &[&str] = &["m3u", "m3u8"];
// The daemon's scanner takes the same ones.
const AUDIO: &[&str] = &["flac", "mp3", "m4a", "wav", "ogg", "opus", "mp4", "mka"];

fn has_extension(path: &Path, known: &[&str]) -> bool {
    let extension = path.extension().and_then(|extension| extension.to_str());
    extension.is_some_and(|held| known.iter().any(|known| held.eq_ignore_ascii_case(known)))
}

/// Every audio file under `dir`, by name, folder by folder.
fn audio_under(dir: &Path, files: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        // `file_type` does not follow links, so a link back up the tree is not walked forever.
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => audio_under(&path, files),
            Ok(_) if has_extension(&path, AUDIO) => {
                files.push(path.to_string_lossy().into_owned());
            }
            _ => {}
        }
    }
}

/// The tracks at `paths` in order, and how many things there cannot be played.
fn look_up(paths: Vec<PathBuf>, cx: &App) -> Task<(Vec<TrackInfo>, usize)> {
    let link = Link::global(cx).clone();
    cx.spawn(async move |cx| {
        let dropped = cx
            .background_executor()
            .spawn(async move { Dropped::read(&paths) })
            .await;
        let (mut tracks, mut skipped) = (Vec::new(), dropped.unusable);
        for list in dropped.lists {
            let named = match &list {
                FileList::Paths(paths) => paths.len(),
                FileList::Playlist { .. } => 1,
            };
            match link
                .call(move |api| async move { api.find_files(list).await })
                .await
            {
                Ok(found) => {
                    tracks.extend(found.tracks);
                    skipped += found.missing.len();
                }
                Err(error) => {
                    tracing::warn!(%error, "could not look up files");
                    skipped += named;
                }
            }
        }
        (tracks, skipped)
    })
}

/// Play everything at `paths` in place of the queue, and say what could not be.
pub fn play_paths(paths: Vec<PathBuf>, cx: &mut App) {
    let found = look_up(paths, cx);
    cx.spawn(async move |cx| {
        let (tracks, skipped) = found.await;
        cx.update(|cx| {
            if tracks.is_empty() {
                return Notices::error(t("opened_nothing_found"), cx);
            }
            if skipped > 0 {
                Notices::info(left_out(skipped), cx);
            }
            let keys = tracks.into_iter().map(|track| track.key).collect();
            store::actions::play_tracks(keys, Some(0), cx);
        });
    })
    .detach();
}

/// Queue everything dropped at the insertion point `at`, and say how much of it went in.
pub fn queue_files(dropped: &ExternalPaths, at: u32, cx: &mut App) {
    let found = look_up(dropped.paths().to_vec(), cx);
    let place = QueueModel::global(cx).read(cx).place(at);
    cx.spawn(async move |cx| {
        let (tracks, mut skipped) = found.await;
        let found = tracks.len();
        let mut queued = 0;
        if found > 0 {
            let landed = cx.update(|cx| {
                QueueModel::global(cx)
                    .update(cx, |queue, cx| queue.insert_at_place(&place, tracks, cx))
            });
            // The queue has already said why when nothing lands.
            let Ok(landed) = landed.await else { return };
            queued = landed as usize;
            skipped += found.saturating_sub(queued);
        }
        cx.update(|cx| report(queued, skipped, cx));
    })
    .detach();
}

fn left_out(skipped: usize) -> SharedString {
    t_with("dropped_files_skipped", &[("count", skipped.into())])
}

fn report(queued: usize, skipped: usize, cx: &mut App) {
    if queued == 0 {
        let reason = match skipped {
            0 => t("dropped_nothing_found"),
            _ => left_out(skipped),
        };
        Notices::error(reason, cx);
        return;
    }
    let message = t_with("dropped_tracks_queued", &[("count", queued.into())]);
    match skipped {
        0 => Notices::info(message, cx),
        _ => Notices::info(format!("{message} · {}", left_out(skipped)), cx),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn a_mixed_drop_keeps_its_order_and_leaves_named_files_to_the_daemon() {
        let root = std::env::temp_dir().join(format!("kopuz-queue-drop-{}", std::process::id()));
        let album = root.join("album");
        std::fs::create_dir_all(album.join("disc 2")).unwrap();
        for file in ["b.FLAC", "a.mp3", "cover.jpg", "d.aiff", "disc 2/c.ogg"] {
            std::fs::write(album.join(file), "").unwrap();
        }
        let list = root.join("mix.M3U8");
        std::fs::write(&list, "album/a.mp3\n").unwrap();
        std::fs::create_dir_all(root.join("empty")).unwrap();

        let dropped = Dropped::read(&[
            root.join("one.opus"),
            album.clone(),
            root.join("two.aiff"),
            list,
            root.join("gone.m3u"),
            root.join("empty"),
            root.join("three.aac"),
        ]);
        std::fs::remove_dir_all(&root).unwrap();

        assert_eq!(
            dropped,
            Dropped {
                lists: vec![
                    FileList::Paths(vec![
                        text(&root.join("one.opus")),
                        text(&album.join("a.mp3")),
                        text(&album.join("b.FLAC")),
                        text(&album.join("disc 2").join("c.ogg")),
                        text(&root.join("two.aiff")),
                    ]),
                    FileList::Playlist {
                        m3u: "album/a.mp3\n".into(),
                        base_dir: Some(text(&root)),
                    },
                    FileList::Paths(vec![text(&root.join("three.aac"))]),
                ],
                unusable: 1,
            }
        );
    }
}
