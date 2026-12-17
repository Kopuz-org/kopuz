//! Scans folder sources at startup, when one is created, when its folders change and once per sync interval.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use api::{ApiError, ApiEvent, ErrorCode, JobKind};
use tokio::sync::{broadcast, watch};
use tokio::time::Instant;

use crate::auto_sync::{interval, until};
use crate::jobs::{JobRunner, Trigger};
use crate::library::LibraryService;

type Roots = Vec<(String, Vec<PathBuf>)>;

/// Starts one scan job; `Conflict` means one is already running.
pub type StartScan = Arc<dyn Fn() -> Result<(), ApiError> + Send + Sync>;

fn roots(config: &config::Settings) -> Roots {
    config
        .library
        .local_sources
        .iter()
        .map(|source| (source.id.clone(), source.directories.clone()))
        .collect()
}

/// A root that is new or whose folders changed; a pure removal needs no scan.
fn needs_scan(previous: &Roots, next: &Roots) -> bool {
    next.iter().any(|root| !previous.contains(root))
}

/// When the next periodic rescan falls: one interval after the last scan, if there is anything to scan.
fn next_rescan(known: &Roots, every: Option<Duration>, last: Instant) -> Option<Instant> {
    if known.is_empty() {
        return None;
    }
    every.map(|every| last + every)
}

/// Scan on startup, on every folder-source change and once per sync interval, never off a config that failed to load.
pub fn spawn(
    jobs: Arc<JobRunner>,
    library: Arc<LibraryService>,
    config: watch::Receiver<config::Settings>,
    events: broadcast::Receiver<ApiEvent>,
    config_loaded: bool,
) {
    let start: StartScan = Arc::new(move || {
        library.spawn_scan(&jobs, Trigger::Schedule)?;
        Ok(())
    });
    spawn_with(start, config, events, config_loaded);
}

pub(crate) fn spawn_with(
    start: StartScan,
    mut config: watch::Receiver<config::Settings>,
    mut events: broadcast::Receiver<ApiEvent>,
    config_loaded: bool,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        if !config_loaded {
            tracing::warn!("settings did not load; folder sources are not scanned this session");
            return;
        }
        let (mut known, mut every) = {
            let held = config.borrow_and_update();
            (roots(&held), interval(&held))
        };
        // The startup scan below counts as the last one, so the first rescan is a full interval out.
        let mut last = Instant::now();
        let mut pending = !known.is_empty();
        let mut retry = pending;
        loop {
            if pending && retry {
                retry = false;
                match start() {
                    Ok(()) => pending = false,
                    Err(error) if error.code == ErrorCode::Conflict => {}
                    Err(error) => {
                        tracing::warn!(%error, "folder scan could not start");
                        pending = false;
                    }
                }
            }
            tokio::select! {
                changed = config.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let (next, next_every) = {
                        let held = config.borrow_and_update();
                        (roots(&held), interval(&held))
                    };
                    if needs_scan(&known, &next) {
                        pending = true;
                        retry = true;
                    }
                    known = next;
                    every = next_every;
                }
                event = events.recv() => match event {
                    Ok(ApiEvent::JobFinished { kind: JobKind::Scan, .. }) => {
                        retry = true;
                        last = Instant::now();
                    }
                    // The lost events may have held the finish this was waiting on, so try again.
                    Err(broadcast::error::RecvError::Lagged(_)) => retry = true,
                    Err(broadcast::error::RecvError::Closed) => return,
                    _ => {}
                },
                () = until(next_rescan(&known, every, last)) => {
                    last = Instant::now();
                    match start() {
                        Ok(()) => {}
                        // The scan in flight is the rescan; its finish moves the clock.
                        Err(error) if error.code == ErrorCode::Conflict => {}
                        Err(error) => tracing::warn!(%error, "periodic folder rescan could not start"),
                    }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests;
