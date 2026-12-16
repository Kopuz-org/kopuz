use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use notify::{EventKind, RecursiveMode, Watcher};
use tokio::sync::mpsc;
use utils::live_theme;

const DEBOUNCE: Duration = Duration::from_millis(100);
const FALLBACK: Duration = Duration::from_secs(5);

#[derive(PartialEq)]
struct Snapshot {
    path: PathBuf,
    text: Result<String, std::io::ErrorKind>,
}

impl Snapshot {
    async fn read(path: PathBuf) -> Self {
        let text = tokio::fs::read_to_string(&path).await.map_err(|e| e.kind());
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

fn targets(paths: &[PathBuf]) -> HashSet<PathBuf> {
    let mut files = HashSet::new();
    for path in paths {
        let file = std::path::absolute(path).unwrap_or_else(|_| path.clone());
        // A generator can temporarily leave a dangling link during replacement.
        if let Ok(target) = file.read_link()
            && let Some(parent) = file.parent()
        {
            files.insert(parent.join(target));
        }
        if let Ok(target) = file.canonicalize() {
            files.insert(target);
        }
        files.insert(file);
    }
    files
}

fn directories(files: &HashSet<PathBuf>) -> HashSet<PathBuf> {
    files
        .iter()
        .filter_map(|file| {
            // Watch the nearest existing ancestor until the generator recreates the directory.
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
    let (targets_tx, watched) = tokio::sync::watch::channel(targets(&paths));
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
            let files = targets(&paths);
            let dirs = directories(&files);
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
        let current = Snapshot::read(live_theme::resolve_path(&configured)).await;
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

        let dir = PathBuf::from(format!("target/link-palette-{}", std::process::id()));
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
            tokio::time::timeout(Duration::from_secs(3), async {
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
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn watches_replacements_and_ignores_duplicate_failures() {
        let dir = std::env::current_dir()
            .unwrap()
            .join("target")
            .join(format!("palette-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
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
            tokio::time::timeout(Duration::from_secs(4), events.recv())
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
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
