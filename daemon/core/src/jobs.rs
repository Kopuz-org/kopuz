//! The job runner: long-running library work (scan, sync, downloads) as
//! addressable jobs with progress events, single-flight per kind, and
//! cooperative cancellation.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use api::{ApiError, ApiEvent, ErrorCode, JobKind, JobRef, JobState, JobStatus};

use crate::session::SessionHandle;

const RETAINED_JOBS: usize = 50;
const PROGRESS_THROTTLE_MS: u128 = 200;

/// Who asked for a job: a person (through the API) or the daemon's own schedule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    User,
    Schedule,
}

struct JobEntry {
    status: JobStatus,
    cancelled: Arc<AtomicBool>,
}

pub struct JobRunner {
    session: SessionHandle,
    next_id: AtomicU64,
    entries: Arc<Mutex<Vec<JobEntry>>>,
}

/// Handed to a running job: progress reporting (throttled into `job.progress`
/// events) and the cooperative cancellation flag, checked between chunks.
#[derive(Clone)]
pub struct JobCtx {
    id: String,
    kind: JobKind,
    automatic: bool,
    cancelled: Arc<AtomicBool>,
    cancel_seen: Arc<AtomicBool>,
    session: SessionHandle,
    entries: Arc<Mutex<Vec<JobEntry>>>,
    last_emit: Arc<Mutex<Instant>>,
}

impl JobCtx {
    pub fn cancelled(&self) -> bool {
        let is_cancelled = self.cancelled.load(Ordering::Acquire);
        if is_cancelled {
            self.cancel_seen.store(true, Ordering::Release);
        }
        is_cancelled
    }

    pub fn kind(&self) -> JobKind {
        self.kind
    }

    pub fn progress(
        &self,
        phase: &str,
        current: Option<u64>,
        total: Option<u64>,
        message: Option<String>,
    ) {
        self.record(phase, current, total, message.clone());
        self.session
            .emit_event(ApiEvent::JobProgress(api::JobProgress {
                id: self.id.clone(),
                kind: self.kind,
                phase: phase.to_string(),
                current,
                total,
                message,
                automatic: self.automatic,
            }));
    }

    /// Progress capped at ~5 events/s, for per-file callbacks that would
    /// otherwise flood the event ring.
    pub fn progress_throttled(
        &self,
        phase: &str,
        current: Option<u64>,
        total: Option<u64>,
        message: Option<String>,
    ) {
        let due = {
            let Ok(mut last) = self.last_emit.lock() else {
                return;
            };
            if last.elapsed().as_millis() < PROGRESS_THROTTLE_MS {
                false
            } else {
                *last = Instant::now();
                true
            }
        };
        if due {
            self.progress(phase, current, total, message);
        }
    }

    fn record(
        &self,
        phase: &str,
        current: Option<u64>,
        total: Option<u64>,
        message: Option<String>,
    ) {
        if let Ok(mut entries) = self.entries.lock()
            && let Some(entry) = entries.iter_mut().find(|entry| entry.status.id == self.id)
        {
            entry.status.phase = phase.to_string();
            entry.status.current = current;
            entry.status.total = total;
            entry.status.message = message;
        }
    }
}

impl JobRunner {
    pub fn new(session: SessionHandle) -> Self {
        Self {
            session,
            next_id: AtomicU64::new(0),
            entries: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn start<F, Fut>(&self, kind: JobKind, job: F) -> Result<JobRef, ApiError>
    where
        F: FnOnce(JobCtx) -> Fut,
        Fut: std::future::Future<Output = Result<(), ApiError>> + Send + 'static,
    {
        self.start_as(kind, Trigger::User, job)
    }

    pub fn start_as<F, Fut>(
        &self,
        kind: JobKind,
        trigger: Trigger,
        job: F,
    ) -> Result<JobRef, ApiError>
    where
        F: FnOnce(JobCtx) -> Fut,
        Fut: std::future::Future<Output = Result<(), ApiError>> + Send + 'static,
    {
        let automatic = trigger == Trigger::Schedule;
        let id = format!("job-{}", self.next_id.fetch_add(1, Ordering::Relaxed) + 1);
        let cancelled = Arc::new(AtomicBool::new(false));
        {
            let Ok(mut entries) = self.entries.lock() else {
                return Err(ApiError::internal("job registry poisoned"));
            };
            if entries
                .iter()
                .any(|entry| entry.status.kind == kind && entry.status.state == JobState::Running)
            {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "a job of this kind is already running",
                ));
            }
            if entries.len() >= RETAINED_JOBS {
                let drop_at = entries
                    .iter()
                    .position(|entry| entry.status.state != JobState::Running);
                if let Some(drop_at) = drop_at {
                    entries.remove(drop_at);
                }
            }
            entries.push(JobEntry {
                status: JobStatus {
                    id: id.clone(),
                    kind,
                    state: JobState::Running,
                    phase: "starting".to_string(),
                    current: None,
                    total: None,
                    message: None,
                    error: None,
                    automatic,
                },
                cancelled: cancelled.clone(),
            });
        }

        self.session
            .emit_event(ApiEvent::JobProgress(api::JobProgress {
                id: id.clone(),
                kind,
                phase: "starting".to_string(),
                current: None,
                total: None,
                message: None,
                automatic,
            }));

        let cancel_seen = Arc::new(AtomicBool::new(false));
        let ctx = JobCtx {
            id: id.clone(),
            kind,
            automatic,
            cancelled: cancelled.clone(),
            cancel_seen: cancel_seen.clone(),
            session: self.session.clone(),
            entries: self.entries.clone(),
            last_emit: Arc::new(Mutex::new(Instant::now())),
        };
        let entries = self.entries.clone();
        let session = self.session.clone();
        let job_id = id.clone();
        let future = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(ctx))) {
            Ok(future) => future,
            Err(_) => {
                let err = ApiError::internal("job setup panicked").body();
                if let Ok(mut guard) = entries.lock()
                    && let Some(entry) = guard.iter_mut().find(|entry| entry.status.id == job_id)
                {
                    entry.status.state = JobState::Failed;
                    entry.status.error = Some(err.clone());
                }
                session.emit_event(ApiEvent::JobFinished {
                    id: job_id,
                    kind,
                    ok: false,
                    error: Some(err),
                    automatic,
                });
                return Err(ApiError::internal("job setup panicked"));
            }
        };
        tokio::spawn(async move {
            let result = tokio::spawn(future).await;
            let (state, error) = match result {
                Err(error) => (
                    JobState::Failed,
                    Some(ApiError::internal(format!("job task failed: {error}")).body()),
                ),
                Ok(Err(error)) => (JobState::Failed, Some(error.body())),
                Ok(Ok(())) if cancel_seen.load(Ordering::Acquire) => (JobState::Cancelled, None),
                Ok(Ok(())) => (JobState::Finished, None),
            };
            if let Ok(mut entries) = entries.lock()
                && let Some(entry) = entries.iter_mut().find(|entry| entry.status.id == job_id)
            {
                entry.status.state = state;
                entry.status.error = error.clone();
            }
            session.emit_event(ApiEvent::JobFinished {
                id: job_id,
                kind,
                ok: state == JobState::Finished,
                error,
                automatic,
            });
        });
        Ok(JobRef { job_id: id })
    }

    /// The job of `kind` running now, if any.
    pub fn running(&self, kind: JobKind) -> Option<JobRef> {
        let entries = self.entries.lock().ok()?;
        entries
            .iter()
            .find(|entry| entry.status.kind == kind && entry.status.state == JobState::Running)
            .map(|entry| JobRef {
                job_id: entry.status.id.clone(),
            })
    }

    pub fn list(&self) -> Vec<JobStatus> {
        self.entries
            .lock()
            .map(|entries| entries.iter().map(|entry| entry.status.clone()).collect())
            .unwrap_or_default()
    }

    pub fn cancel(&self, id: &str) -> Result<(), ApiError> {
        let Ok(entries) = self.entries.lock() else {
            return Err(ApiError::internal("job registry poisoned"));
        };
        let Some(entry) = entries.iter().find(|entry| entry.status.id == id) else {
            return Err(ApiError::not_found("no such job"));
        };
        if entry.status.state != JobState::Running {
            return Err(ApiError::invalid_input("job is not running"));
        }
        entry.cancelled.store(true, Ordering::Release);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn test_session() -> (tempfile::TempDir, SessionHandle) {
        let dir = tempfile::tempdir().unwrap();
        let database = db::init(&dir.path().join("jobs.db")).await.unwrap();
        let library = Arc::new(crate::LibraryService::new(
            database,
            config::Source::default(),
            Arc::new(radio::registry::StationRegistry::default()),
            dir.path().join("covers"),
        ));
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .unwrap();
        let session =
            SessionHandle::spawn_with_player(library, player, crate::PlaybackServices::default());
        (dir, session)
    }

    #[tokio::test]
    async fn sync_panic_in_job_setup_does_not_wedge_single_flight() {
        let (_dir, session) = test_session().await;
        let runner = JobRunner::new(session);
        let err = runner
            .start(
                JobKind::Scan,
                |_ctx| -> std::future::Ready<Result<(), ApiError>> {
                    panic!("boom in setup");
                },
            )
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Internal);
        assert!(runner.running(JobKind::Scan).is_none());

        // Subsequent job of the same kind must succeed.
        let ok = runner
            .start(JobKind::Scan, |_ctx| async { Ok(()) })
            .expect("single-flight must not be wedged");
        assert!(!ok.job_id.is_empty());
    }

    #[tokio::test]
    async fn failed_job_preserves_error_even_if_cancelled_concurrently() {
        let (_dir, session) = test_session().await;
        let runner = JobRunner::new(session);
        let started = Arc::new(tokio::sync::Notify::new());
        let proceed = Arc::new(tokio::sync::Notify::new());
        let s = started.clone();
        let p = proceed.clone();
        let job_ref = runner
            .start(JobKind::Scan, move |_ctx| async move {
                s.notify_one();
                p.notified().await;
                Err(ApiError::internal("disk full"))
            })
            .unwrap();
        started.notified().await;
        runner.cancel(&job_ref.job_id).unwrap();
        proceed.notify_one();

        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while runner.running(JobKind::Scan).is_some() {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        let status = runner
            .list()
            .into_iter()
            .find(|j| j.id == job_ref.job_id)
            .unwrap();
        assert_eq!(status.state, JobState::Failed);
        assert!(status.error.is_some());
    }
}
