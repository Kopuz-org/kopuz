use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use notify::{EventKind, RecursiveMode, Watcher};
use tokio::io::AsyncReadExt as _;
use tokio::sync::mpsc;
use utils::live_theme;

const DEBOUNCE: Duration = Duration::from_millis(100);
const FALLBACK: Duration = Duration::from_secs(5);
const MAX_PALETTE_BYTES: usize = 2 * 1024 * 1024;

#[derive(PartialEq)]
struct Snapshot {
    path: PathBuf,
    text: Result<String, std::io::ErrorKind>,
}

async fn read_bounded(path: &Path, max_bytes: usize) -> std::io::Result<String> {
    let meta = tokio::fs::metadata(path).await?;
    if !meta.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    if meta.len() > max_bytes as u64 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "file exceeds size limit",
        ));
    }
    let file = tokio::fs::File::open(path).await?;
    let info = file.metadata().await?;
    if !info.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    if info.len() > max_bytes as u64 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "file exceeds size limit",
        ));
    }
    let mut bytes = Vec::with_capacity((info.len() as usize).min(64 * 1024));
    file.take(max_bytes as u64 + 1)
        .read_to_end(&mut bytes)
        .await?;
    if bytes.len() > max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "file exceeds size limit",
        ));
    }
    String::from_utf8(bytes)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

impl Snapshot {
    async fn read(path: PathBuf) -> Self {
        let text = read_bounded(&path, MAX_PALETTE_BYTES)
            .await
            .map_err(|e| e.kind());
        Self { path, text }
    }

    fn colors(&self, dark: bool) -> Result<String, &'static str> {
        let raw = self.text.as_ref().map_err(|_| "unreadable")?;
        let palette = live_theme::decode(raw, dark).map_err(|_| "malformed")?;
        if palette.vars.is_empty() && palette.roles.is_empty() {
            return Err("unrecognized");
        }
        serde_json::to_string(&palette).map_err(|_| "malformed")
    }
}

fn normalize(path: PathBuf) -> PathBuf {
    let mut parts: Vec<Component<'_>> = Vec::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match parts.last() {
                Some(Component::Normal(_)) => {
                    parts.pop();
                }
                Some(Component::RootDir | Component::Prefix(_)) => {}
                _ => parts.push(component),
            },
            other => parts.push(other),
        }
    }
    parts.into_iter().collect()
}

// FSEvents reports resolved paths, also for a file that does not exist yet.
fn resolve(file: &Path) -> Option<PathBuf> {
    file.ancestors().find_map(|dir| {
        let rest = file.strip_prefix(dir).ok()?;
        Some(dir.canonicalize().ok()?.join(rest))
    })
}

fn targets(paths: &[PathBuf]) -> HashSet<PathBuf> {
    let mut files = HashSet::new();
    for path in paths {
        let file = normalize(std::path::absolute(path).unwrap_or_else(|_| path.clone()));
        if let Ok(target) = file.read_link()
            && let Some(parent) = file.parent()
        {
            let target = normalize(parent.join(target));
            files.extend(resolve(&target));
            files.insert(target);
        }
        files.extend(resolve(&file));
        files.insert(file);
    }
    files
}

fn directories(files: &HashSet<PathBuf>) -> HashSet<PathBuf> {
    files
        .iter()
        .filter_map(|file| {
            file.parent()?
                .ancestors()
                .find(|dir| dir.is_dir())
                .map(Path::to_owned)
        })
        .collect()
}

pub async fn follow(configured: String, dark: bool, emit: impl Fn(String, String, &'static str)) {
    let paths = if configured.is_empty() {
        let (matugen, wal) = live_theme::default_paths();
        std::iter::once(matugen).chain(wal).collect::<Vec<_>>()
    } else {
        vec![PathBuf::from(&configured)]
    };
    let (wake, mut changes) = mpsc::channel(1);
    let initial_files = tokio::task::spawn_blocking({
        let paths = paths.clone();
        move || targets(&paths)
    })
    .await
    .unwrap_or_default();
    let (targets_tx, watched) = tokio::sync::watch::channel(initial_files);
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if let Ok(event) = event
            && !matches!(event.kind, EventKind::Access(_))
            && event
                .paths
                .iter()
                .any(|file| watched.borrow().iter().any(|path| path.starts_with(file)))
        {
            let _ = wake.try_send(());
        }
    })
    .inspect_err(|error| tracing::warn!(%error, "cannot watch live palette, using polling"))
    .ok();
    let mut active = HashSet::<PathBuf>::new();
    let mut last = None;
    let mut failure = None;
    loop {
        if let Some(watcher) = &mut watcher {
            let (files, dirs) = tokio::task::spawn_blocking({
                let paths = paths.clone();
                move || {
                    let files = targets(&paths);
                    let dirs = directories(&files);
                    (files, dirs)
                }
            })
            .await
            .unwrap_or_default();
            targets_tx.send_replace(files);
            for dir in active.difference(&dirs) {
                let _ = watcher.unwatch(dir);
            }
            active.retain(|dir| dirs.contains(dir));
            for dir in dirs {
                if !active.contains(&dir)
                    && watcher.watch(&dir, RecursiveMode::NonRecursive).is_ok()
                {
                    active.insert(dir);
                }
            }
        }
        let resolved = tokio::task::spawn_blocking({
            let configured = configured.clone();
            move || live_theme::resolve_path(&configured)
        })
        .await
        .unwrap_or_else(|_| PathBuf::from(&configured));
        let current = Snapshot::read(resolved).await;
        if last.as_ref() != Some(&current) {
            let path = current.path.display().to_string();
            match current.colors(dark) {
                Ok(colors) => {
                    failure = None;
                    emit(path, colors, "");
                }
                Err(reason) => {
                    let problem = (path, reason);
                    if failure.as_ref() != Some(&problem) {
                        tracing::warn!(path = %problem.0, %reason, "cannot use live palette");
                        emit(problem.0.clone(), String::new(), reason);
                        failure = Some(problem);
                    }
                }
            }
            last = Some(current);
        }
        tokio::select! {
            Some(()) = changes.recv() => {
                while let Ok(Some(())) = tokio::time::timeout(DEBOUNCE, changes.recv()).await {}
                // A delete and recreate within one debounce interval invalidates an
                // inotify watch even if the directory name did not change.
                #[cfg(target_os = "linux")]
                if let Some(watcher) = &mut watcher {
                    for dir in active.drain() {
                        let _ = watcher.unwatch(&dir);
                    }
                }
            }
            () = tokio::time::sleep(FALLBACK) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[cfg(unix)]
    #[tokio::test]
    async fn watches_relative_links_and_recreated_targets() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let cache = dir.join("wal");
        let link = dir.join("theme.json");
        let target = cache.join("colors.json");
        std::fs::create_dir_all(&cache).unwrap();
        fs::write(&target, r##"{"accent":"#ffaaaa"}"##).unwrap();
        symlink("wal/colors.json", &link).unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(follow(
            link.display().to_string(),
            true,
            move |_, colors, _| {
                tx.send(colors).unwrap();
            },
        ));
        let receive = async |rx: &mut mpsc::UnboundedReceiver<String>, value: &str| {
            tokio::time::timeout(Duration::from_secs(7), async {
                while !rx.recv().await.unwrap().contains(value) {}
            })
            .await
            .unwrap();
        };
        receive(&mut rx, "#ffaaaa").await;
        fs::write(cache.join("new"), r##"{"accent":"#ffaabb"}"##).unwrap();
        fs::rename(cache.join("new"), &target).unwrap();
        receive(&mut rx, "#ffaabb").await;
        fs::remove_file(&target).unwrap();
        fs::remove_dir(&cache).unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        fs::create_dir(&cache).unwrap();
        fs::write(&target, r##"{"accent":"#ffbbcc"}"##).unwrap();
        receive(&mut rx, "#ffbbcc").await;
        fs::write(&target, r##"{"accent":"#ffccdd"}"##).unwrap();
        receive(&mut rx, "#ffccdd").await;
        let plain = dir.join("plain.json");
        fs::write(&plain, r##"{"accent":"#ffddee"}"##).unwrap();
        symlink("plain.json", dir.join("replacement")).unwrap();
        fs::rename(dir.join("replacement"), &link).unwrap();
        receive(&mut rx, "#ffddee").await;
        task.abort();
        let _ = task.await;
    }

    #[tokio::test]
    async fn watches_replacements_and_ignores_duplicate_failures() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let file = dir.join("colors.json");
        fs::write(&file, r##"{"accent":"#ffaaaa"}"##).unwrap();
        let (out, mut events) = mpsc::unbounded_channel();
        let task = tokio::spawn(follow(
            file.display().to_string(),
            true,
            move |_, colors, error| {
                out.send((colors, error)).unwrap();
            },
        ));
        let receive = async |events: &mut mpsc::UnboundedReceiver<(String, &'static str)>| {
            tokio::time::timeout(Duration::from_secs(7), events.recv())
                .await
                .unwrap()
                .unwrap()
        };
        assert!(receive(&mut events).await.0.contains("#ffaaaa"));
        fs::write(&file, "{").unwrap();
        assert_eq!(receive(&mut events).await.1, "malformed");
        fs::write(&file, r#"{"primary":"#).unwrap();
        tokio::time::sleep(Duration::from_millis(450)).await;
        let temp = dir.join("new.json");
        fs::write(&temp, r##"{"primary":"#ab12cd"}"##).unwrap();
        fs::rename(&temp, &file).unwrap();
        assert!(receive(&mut events).await.0.contains("#ab12cd"));
        fs::write(&file, "{}").unwrap();
        assert_eq!(receive(&mut events).await.1, "unrecognized");
        task.abort();
        let _ = task.await;
    }

    #[cfg(unix)]
    #[test]
    fn normalizes_dangling_relative_symlink_with_parent_segments() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().unwrap();
        let sub = temp.path().join("a").join("b");
        fs::create_dir_all(&sub).unwrap();
        let link = sub.join("theme.json");
        symlink("../wal/colors.json", &link).unwrap();
        let expected = temp.path().join("a").join("wal").join("colors.json");
        let watched = targets(&[link]);
        assert!(watched.contains(&expected));
    }

    #[cfg(unix)]
    #[test]
    fn resolves_symlinked_parents_of_missing_files() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        fs::create_dir(root.join("real")).unwrap();
        symlink("real", root.join("alias")).unwrap();
        symlink("wal/colors.json", root.join("real/theme.json")).unwrap();
        let watched = targets(&[root.join("alias/theme.json")]);
        assert!(watched.contains(&root.join("alias/wal/colors.json")));
        assert!(watched.contains(&root.join("real/wal/colors.json")));
    }

    #[tokio::test]
    async fn rejects_oversized_palette_files() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("huge.json");
        fs::write(&file, vec![b' '; MAX_PALETTE_BYTES + 1]).unwrap();
        let snap = Snapshot::read(file).await;
        assert_eq!(snap.colors(true), Err("unreadable"));
    }
}
