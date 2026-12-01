//! Jobs: failures, who started them, and joining a running one.

use super::*;

async fn panicking_job() -> Result<(), ApiError> {
    panic!("intentional test panic")
}

#[tokio::test]
async fn panicked_jobs_finish_as_failed_and_emit_an_event() {
    let pair = spawn_pair().await;
    let mut events = pair.session.subscribe();
    let job = pair
        .jobs
        .start(api::JobKind::Download, |_| panicking_job())
        .expect("job starts");

    let status = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Some(status) = pair
                .jobs
                .list()
                .into_iter()
                .find(|status| status.id == job.job_id)
                && status.state != api::JobState::Running
            {
                break status;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("job completion");
    assert_eq!(status.state, api::JobState::Failed);
    assert!(status.error.is_some());

    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Ok(ApiEvent::JobFinished { id, ok, error, .. }) = events.recv().await
                && id == job.job_id
            {
                assert!(!ok);
                assert!(error.is_some());
                break;
            }
        }
    })
    .await
    .expect("job-finished event");
}

#[tokio::test]
async fn a_job_says_whether_the_daemons_schedule_started_it_on_every_transport() {
    use futures_util::StreamExt;
    let pair = spawn_pair().await;
    let mut wire_events = pair.wire.events();

    let user = pair
        .wire
        .start_job(api::JobKind::Scan)
        .await
        .expect("a user's scan starts");
    let scheduled = pair
        .jobs
        .start_as(
            api::JobKind::Download,
            daemon::jobs::Trigger::Schedule,
            |_| async { Ok(()) },
        )
        .expect("a scheduled job starts");
    all_jobs_settled(&pair.local).await;

    let local = pair.local.jobs().await.expect("local jobs");
    assert_eq!(local, pair.wire.jobs().await.expect("wire jobs"));
    assert_eq!(local, pair.tcp.jobs().await.expect("tcp jobs"));
    let flag = |id: &str| {
        local
            .iter()
            .find(|job| job.id == id)
            .map(|job| job.automatic)
    };
    assert_eq!(flag(&user.job_id), Some(false));
    assert_eq!(flag(&scheduled.job_id), Some(true));

    // The stream joins at the live position, so keep starting jobs until its events flow.
    let (mut manual_seen, mut scheduled_seen) = (false, false);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while !(manual_seen && scheduled_seen) {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for JobFinished events"
        );
        let _ = pair.wire.start_job(api::JobKind::Scan).await;
        let _ = pair.jobs.start_as(
            api::JobKind::Download,
            daemon::jobs::Trigger::Schedule,
            |_| async { Ok(()) },
        );
        while let Ok(Some(event)) =
            tokio::time::timeout(Duration::from_millis(300), wire_events.next()).await
        {
            match event {
                ApiEvent::JobFinished {
                    kind: api::JobKind::Scan,
                    automatic,
                    ..
                } => {
                    assert!(!automatic, "a scan the user asked for");
                    manual_seen = true;
                }
                ApiEvent::JobFinished {
                    kind: api::JobKind::Download,
                    automatic,
                    ..
                } => {
                    assert!(automatic, "a job the schedule started");
                    scheduled_seen = true;
                }
                ApiEvent::JobProgress(progress) => {
                    assert_eq!(progress.automatic, progress.kind == api::JobKind::Download);
                }
                _ => {}
            }
        }
    }
}

#[tokio::test]
async fn starting_a_running_kind_joins_the_job_on_every_transport() {
    let pair = spawn_pair().await;
    let (finish, finished) = tokio::sync::oneshot::channel::<()>();
    let running = pair
        .jobs
        .start_as(
            api::JobKind::Scan,
            daemon::jobs::Trigger::Schedule,
            |_| async move {
                let _ = finished.await;
                Ok(())
            },
        )
        .expect("the first scan starts");

    let local = pair.local.start_job(api::JobKind::Scan).await;
    let wire = pair.wire.start_job(api::JobKind::Scan).await;
    let tcp = pair.tcp.start_job(api::JobKind::Scan).await;
    assert_eq!(local.expect("joined locally"), running);
    assert_eq!(wire.expect("joined on the wire"), running);
    assert_eq!(tcp.expect("joined over tcp"), running);
    let scans = pair
        .local
        .jobs()
        .await
        .expect("jobs")
        .into_iter()
        .filter(|job| job.kind == api::JobKind::Scan)
        .count();
    assert_eq!(scans, 1, "no second scan");

    let _ = finish.send(());
    all_jobs_settled(&pair.local).await;
}
