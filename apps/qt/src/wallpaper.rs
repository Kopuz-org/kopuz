use std::path::PathBuf;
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

pub async fn follow(configured: String, dark: bool, emit: impl Fn(String, String, &'static str)) {
    let paths = if configured.is_empty() {
        let (matugen, wal) = live_theme::default_paths();
        std::iter::once(matugen).chain(wal).collect::<Vec<_>>()
    } else {
        vec![PathBuf::from(&configured)]
    };
    let watched = paths.clone();
    let (wake, mut changes) = mpsc::channel(1);
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if let Ok(event) = event
            && !matches!(event.kind, EventKind::Access(_))
            && event
                .paths
                .iter()
                .any(|file| watched.iter().any(|path| file.ends_with(path)))
        {
            let _ = wake.try_send(());
        }
    })
    .ok();
    // Watch directories, since editors and generators replace files by rename.
    let mut pending = paths.iter().filter_map(|p| p.parent()).collect::<Vec<_>>();
    let mut last = None;
    let mut failure = None;
    loop {
        // A generator may create its directory long after the player starts.
        if let Some(watcher) = &mut watcher {
            pending.retain(|dir| watcher.watch(dir, RecursiveMode::NonRecursive).is_err());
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
            }
            () = tokio::time::sleep(FALLBACK) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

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
