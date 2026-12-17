//! Syncs a remote source's library, playlists and favorites the first time it is active, then whenever the configured interval has passed.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use api::JobKind;
use server::sources::Sources;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::favorites::FavoritesService;
use crate::jobs::{JobRunner, Trigger};
use crate::library::LibraryService;
use crate::playlists::PlaylistService;

const KINDS: [JobKind; 3] = [
    JobKind::LibrarySync,
    JobKind::PlaylistSync,
    JobKind::FavoritesSync,
];

/// How soon a sync held back by offline mode looks again.
const OFFLINE_RECHECK: Duration = Duration::from_secs(60);

pub fn stamp_key(kind: JobKind) -> Option<&'static str> {
    match kind {
        JobKind::LibrarySync => Some("synced:library"),
        JobKind::PlaylistSync => Some("synced:playlists"),
        JobKind::FavoritesSync => Some("synced:favorites"),
        _ => None,
    }
}

/// Called by the sync jobs on success, so a sync the user started counts too.
pub async fn mark_synced(db: &db::Db, kind: JobKind, source: &config::Source) {
    let Some(key) = stamp_key(kind) else { return };
    if let Err(error) = db
        .meta_put(
            key,
            source.as_str(),
            &(utils::unix_now() as u64).to_string(),
        )
        .await
    {
        tracing::warn!(%error, ?kind, "could not record the sync time");
    }
}

pub(crate) async fn last_synced(
    db: &db::Db,
    kind: JobKind,
    source: &config::Source,
) -> Option<u64> {
    match db.meta_get(stamp_key(kind)?, source.as_str()).await {
        Ok(value) => value.and_then(|raw| raw.parse().ok()),
        Err(error) => {
            tracing::warn!(%error, ?kind, "could not read the last sync time");
            None
        }
    }
}

/// Whether `key`/`name` was stamped within `window_secs` ago.
pub(crate) async fn pulled_within(
    db: &db::Db,
    key: &str,
    name: &str,
    window_secs: u64,
) -> Result<bool, db::DbError> {
    let last: u64 = db
        .meta_get(key, name)
        .await?
        .and_then(|raw| raw.parse().ok())
        .unwrap_or(0);
    let now = utils::unix_now() as u64;
    Ok(last <= now && now - last < window_secs)
}

/// How often the schedule runs; `None` when the setting is 0 (never).
pub(crate) fn interval(config: &config::Settings) -> Option<Duration> {
    match config.library.sync_interval_minutes {
        0 => None,
        minutes => Some(Duration::from_secs(u64::from(minutes) * 60)),
    }
}

/// Time left before a sync of `kind` is due again; zero when it is due now.
async fn until_due(
    db: &db::Db,
    kind: JobKind,
    source: &config::Source,
    interval: Duration,
) -> Duration {
    match last_synced(db, kind, source).await {
        Some(at) => interval.saturating_sub(Duration::from_secs(
            (utils::unix_now() as u64).saturating_sub(at),
        )),
        None => Duration::ZERO,
    }
}

/// What a check found: the kinds due now, and how long until the earliest next one.
#[derive(Debug, PartialEq, Eq)]
struct Plan {
    due: Vec<JobKind>,
    next: Option<Duration>,
}

/// A due kind is about to run, so its next one is a full interval away; a kind never synced is due even with no interval.
async fn plan(db: &db::Db, source: &config::Source, interval: Option<Duration>) -> Plan {
    let mut due = Vec::new();
    let mut next: Option<Duration> = None;
    for kind in KINDS {
        let Some(interval) = interval else {
            if last_synced(db, kind, source).await.is_none() {
                due.push(kind);
            }
            continue;
        };
        let left = until_due(db, kind, source, interval).await;
        let wait = if left.is_zero() {
            due.push(kind);
            interval
        } else {
            left
        };
        next = Some(next.map_or(wait, |soonest| soonest.min(wait)));
    }
    Plan { due, next }
}

struct Syncs {
    db: db::Db,
    jobs: Arc<JobRunner>,
    library: Arc<LibraryService>,
    playlists: Arc<PlaylistService>,
    favorites: Arc<FavoritesService>,
}

impl Syncs {
    /// Start what is due; the answer is how long to wait before looking again.
    async fn check(&self, config: &config::Settings, sources: &Sources) -> Option<Duration> {
        // A local library has nothing to pull; it has the file scan.
        let active = server::source::active(self.db.clone(), sources);
        if !active.capabilities().sync {
            return None;
        }
        if self.library.offline_reads() {
            return Some(OFFLINE_RECHECK);
        }
        let source = &sources.active;
        let plan = plan(&self.db, source, interval(config)).await;
        let mut blocked = false;
        for kind in plan.due {
            let started = match kind {
                JobKind::LibrarySync => self
                    .library
                    .spawn_remote_sync(&self.jobs, Trigger::Schedule),
                JobKind::PlaylistSync => self.playlists.spawn_sync(&self.jobs, Trigger::Schedule),
                JobKind::FavoritesSync => self.favorites.spawn_sync(&self.jobs, Trigger::Schedule),
                _ => continue,
            };
            match started {
                Ok(_) => tracing::info!(?kind, source = source.as_str(), "auto-sync started"),
                // Usually a sync of this kind is already running.
                Err(error) => {
                    tracing::debug!(%error, ?kind, "auto-sync not started");
                    blocked = true;
                }
            }
        }
        // A kind that could not start is still due, so look again soon instead of an interval from now.
        if blocked {
            return Some(
                plan.next
                    .map_or(RETRY_BLOCKED, |next| next.min(RETRY_BLOCKED)),
            );
        }
        plan.next
    }
}

const RETRY_BLOCKED: Duration = Duration::from_secs(60);

/// What re-arms the schedule: the source, the interval, whether the source can sync at all, and
/// whether it holds a credential, since a plugin source resolves before it is signed in.
fn arm_key(config: &config::Settings, sources: &Sources) -> (config::Source, u32, bool, bool) {
    (
        sources.active.clone(),
        config.library.sync_interval_minutes,
        server::server_ops::ServerConn::resolve(sources).is_some(),
        sources
            .server
            .as_ref()
            .is_some_and(|server| server.access_token.is_some()),
    )
}

/// Sleeps to `deadline`, or forever when there is none.
pub(crate) async fn until(deadline: Option<Instant>) {
    match deadline {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

/// Run `check` now, when its own answer says it is time, and whenever the source, interval or sign-in changes.
async fn drive<F, Fut>(
    mut config: watch::Receiver<config::Settings>,
    mut sources: watch::Receiver<Arc<Sources>>,
    mut check: F,
) where
    F: FnMut(config::Settings, Arc<Sources>) -> Fut,
    Fut: Future<Output = Option<Duration>>,
{
    let first = config.borrow_and_update().clone();
    let first_sources = sources.borrow_and_update().clone();
    let mut armed = arm_key(&first, &first_sources);
    let mut deadline = check(first, first_sources)
        .await
        .map(|wait| Instant::now() + wait);
    loop {
        tokio::select! {
            changed = config.changed() => {
                if changed.is_err() {
                    return;
                }
            }
            changed = sources.changed() => {
                if changed.is_err() {
                    return;
                }
            }
            () = until(deadline) => {
                let current = config.borrow().clone();
                let current_sources = sources.borrow().clone();
                deadline = check(current, current_sources).await.map(|wait| Instant::now() + wait);
                continue;
            }
        }
        let next = config.borrow_and_update().clone();
        let next_sources = sources.borrow_and_update().clone();
        let key = arm_key(&next, &next_sources);
        if key != armed {
            armed = key;
            deadline = check(next, next_sources)
                .await
                .map(|wait| Instant::now() + wait);
        }
    }
}

/// Sync at startup if due, then again each time the interval passes or the source or interval changes.
pub fn spawn(
    db: db::Db,
    jobs: Arc<JobRunner>,
    library: Arc<LibraryService>,
    playlists: Arc<PlaylistService>,
    favorites: Arc<FavoritesService>,
    config: watch::Receiver<config::Settings>,
    sources: watch::Receiver<Arc<Sources>>,
) {
    let syncs = Arc::new(Syncs {
        db,
        jobs,
        library,
        playlists,
        favorites,
    });
    tokio::spawn(drive(config, sources, move |config, sources| {
        let syncs = syncs.clone();
        async move { syncs.check(&config, &sources).await }
    }));
}
#[cfg(test)]
mod tests;
