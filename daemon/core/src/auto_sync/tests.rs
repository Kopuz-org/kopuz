use super::{Plan, Sources, drive, interval, mark_synced, plan, stamp_key, until_due};
use api::JobKind;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::watch;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn server() -> config::Source {
    config::Source::Server("srv-1".into())
}

async fn store() -> (db::Db, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = db::init(&dir.path().join("auto-sync.db"))
        .await
        .expect("db init");
    (db, dir)
}

async fn stock(db: &db::Db) {
    let track = reader::Track {
        id: reader::TrackId::Server {
            service: config::MusicService::YtMusic,
            item_id: "v1".into(),
        },
        cover: None,
        album_id: String::new(),
        title: "t".into(),
        artist: "a".into(),
        album: String::new(),
        duration: 60,
        khz: 44,
        bitrate: 320,
        bit_depth: 0,
        bpm: None,
        track_number: None,
        disc_number: None,
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        artists: vec!["a".into()],
        replay_gain: config::ReplayGainInfo::default(),
        counterpart: None,
        credits: Vec::new(),
        explicit: false,
        plays: None,
    };
    db.upsert_tracks(&server(), &[track]).await.expect("upsert");
}

async fn stamp_ago(db: &db::Db, kind: JobKind, ago: Duration) {
    let at = utils::unix_now() as u64 - ago.as_secs();
    db.meta_put(stamp_key(kind).unwrap(), server().as_str(), &at.to_string())
        .await
        .unwrap();
}

#[test]
fn the_default_interval_is_the_old_day() {
    assert_eq!(interval(&config::Settings::default()), Some(DAY));
}

#[test]
fn zero_minutes_is_no_interval() {
    let config = config::Settings {
        library: config::Library {
            sync_interval_minutes: 0,
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(interval(&config), None);
}

#[tokio::test]
async fn a_source_never_synced_is_due() {
    let (db, _dir) = store().await;
    stock(&db).await;
    let found = plan(&db, &server(), Some(DAY)).await;
    assert_eq!(
        found,
        Plan {
            due: vec![
                JobKind::LibrarySync,
                JobKind::PlaylistSync,
                JobKind::FavoritesSync
            ],
            next: Some(DAY),
        }
    );
}

#[tokio::test]
async fn a_fresh_sync_of_a_stocked_store_is_not_due() {
    let (db, _dir) = store().await;
    stock(&db).await;
    mark_synced(&db, JobKind::LibrarySync, &server()).await;
    let found = plan(&db, &server(), Some(DAY)).await;
    assert!(!found.due.contains(&JobKind::LibrarySync));
    assert!(found.due.contains(&JobKind::PlaylistSync));
    let left = until_due(&db, JobKind::LibrarySync, &server(), DAY).await;
    assert!(left > DAY - Duration::from_secs(60) && left <= DAY);
}

#[tokio::test]
async fn a_sync_older_than_the_interval_is_due() {
    let (db, _dir) = store().await;
    stock(&db).await;
    stamp_ago(&db, JobKind::LibrarySync, 2 * DAY).await;
    assert!(
        plan(&db, &server(), Some(DAY))
            .await
            .due
            .contains(&JobKind::LibrarySync)
    );
    assert!(
        !plan(&db, &server(), Some(3 * DAY))
            .await
            .due
            .contains(&JobKind::LibrarySync)
    );
}

/// The next wake is the soonest unsynced kind's expiry, not a fixed poll.
#[tokio::test]
async fn the_next_wake_is_when_the_soonest_sync_expires() {
    let (db, _dir) = store().await;
    let hour = Duration::from_secs(60 * 60);
    for (kind, ago) in [
        (JobKind::LibrarySync, hour),
        (JobKind::PlaylistSync, 5 * hour),
        (JobKind::FavoritesSync, 2 * hour),
    ] {
        stamp_ago(&db, kind, ago).await;
    }
    let found = plan(&db, &server(), Some(DAY)).await;
    assert!(found.due.is_empty());
    let next = found.next.expect("something is pending");
    assert!(next <= 19 * hour && next > 19 * hour - Duration::from_secs(60));
}

/// A shorter interval makes the same stamp due, which is how a changed setting takes effect.
#[tokio::test]
async fn a_shorter_interval_makes_a_fresh_stamp_due() {
    let (db, _dir) = store().await;
    stamp_ago(&db, JobKind::LibrarySync, Duration::from_secs(2 * 60 * 60)).await;
    let day = plan(&db, &server(), Some(DAY)).await;
    assert!(!day.due.contains(&JobKind::LibrarySync));
    let hour = plan(&db, &server(), Some(Duration::from_secs(60 * 60))).await;
    assert!(hour.due.contains(&JobKind::LibrarySync));
}

#[tokio::test]
async fn a_zero_interval_still_syncs_a_source_never_synced_once() {
    let (db, _dir) = store().await;
    mark_synced(&db, JobKind::LibrarySync, &server()).await;
    let found = plan(&db, &server(), None).await;
    assert_eq!(
        found,
        Plan {
            due: vec![JobKind::PlaylistSync, JobKind::FavoritesSync],
            next: None,
        }
    );
}

#[tokio::test]
async fn a_zero_interval_starts_nothing_and_schedules_nothing() {
    let (db, _dir) = store().await;
    stock(&db).await;
    for kind in super::KINDS {
        mark_synced(&db, kind, &server()).await;
    }
    let found = plan(&db, &server(), None).await;
    assert_eq!(
        found,
        Plan {
            due: Vec::new(),
            next: None
        }
    );
}

/// A stamp belongs to one source; another stays due until it syncs itself.
#[tokio::test]
async fn a_stamp_does_not_carry_to_another_source() {
    let (db, _dir) = store().await;
    stock(&db).await;
    mark_synced(&db, JobKind::LibrarySync, &server()).await;
    let other = config::Source::Server("srv-2".into());
    assert!(
        plan(&db, &other, Some(DAY))
            .await
            .due
            .contains(&JobKind::LibrarySync)
    );
}

fn config_every(minutes: u32) -> config::Settings {
    config::Settings {
        library: config::Library {
            sync_interval_minutes: minutes,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn minutes(count: u64) -> Duration {
    Duration::from_secs(count * 60)
}

/// Each check is counted and answered with the configured interval, as the real one does when nothing is stamped.
fn counting(
    seen: Arc<AtomicUsize>,
) -> impl FnMut(config::Settings, Arc<Sources>) -> std::future::Ready<Option<Duration>> {
    move |config: config::Settings, _: Arc<Sources>| {
        seen.fetch_add(1, Ordering::SeqCst);
        std::future::ready(interval(&config))
    }
}

fn no_sources() -> (watch::Sender<Arc<Sources>>, watch::Receiver<Arc<Sources>>) {
    watch::channel(Arc::new(Sources::default()))
}

async fn settle() {
    tokio::time::sleep(Duration::from_millis(1)).await;
}

async fn pass(span: Duration) {
    tokio::time::advance(span).await;
    settle().await;
}

#[tokio::test(start_paused = true)]
async fn the_interval_elapsing_runs_the_check_again_and_again() {
    let (_tx, rx) = watch::channel(config_every(60));
    let count = Arc::new(AtomicUsize::new(0));
    let check = counting(count.clone());
    let (_sources, srx) = no_sources();
    tokio::spawn(drive(rx, srx, check));
    settle().await;
    assert_eq!(count.load(Ordering::SeqCst), 1, "startup check");

    pass(minutes(59)).await;
    assert_eq!(count.load(Ordering::SeqCst), 1, "not yet");
    pass(minutes(2)).await;
    assert_eq!(count.load(Ordering::SeqCst), 2, "an hour on");
    pass(minutes(60)).await;
    assert_eq!(count.load(Ordering::SeqCst), 3, "re-armed after firing");
}

#[tokio::test(start_paused = true)]
async fn changing_the_interval_re_arms_the_timer() {
    let (tx, rx) = watch::channel(config_every(60));
    let count = Arc::new(AtomicUsize::new(0));
    let check = counting(count.clone());
    let (_sources, srx) = no_sources();
    tokio::spawn(drive(rx, srx, check));
    settle().await;
    pass(minutes(10)).await;

    tx.send_modify(|config| config.library.sync_interval_minutes = 5);
    settle().await;
    assert_eq!(count.load(Ordering::SeqCst), 2, "rechecked on the change");

    pass(minutes(4)).await;
    assert_eq!(
        count.load(Ordering::SeqCst),
        2,
        "not before the new interval"
    );
    pass(minutes(2)).await;
    assert_eq!(
        count.load(Ordering::SeqCst),
        3,
        "the new interval, not the old hour"
    );
}

#[tokio::test(start_paused = true)]
async fn a_zero_interval_never_checks_again_until_it_is_raised() {
    let (tx, rx) = watch::channel(config_every(60));
    let count = Arc::new(AtomicUsize::new(0));
    let check = counting(count.clone());
    let (_sources, srx) = no_sources();
    tokio::spawn(drive(rx, srx, check));
    settle().await;

    tx.send_modify(|config| config.library.sync_interval_minutes = 0);
    settle().await;
    assert_eq!(count.load(Ordering::SeqCst), 2, "the change is seen once");
    pass(Duration::from_secs(7 * 24 * 60 * 60)).await;
    assert_eq!(count.load(Ordering::SeqCst), 2, "a week of silence");

    tx.send_modify(|config| config.library.sync_interval_minutes = 30);
    settle().await;
    assert_eq!(count.load(Ordering::SeqCst), 3, "turned back on");
    pass(minutes(31)).await;
    assert_eq!(count.load(Ordering::SeqCst), 4);
}

#[tokio::test(start_paused = true)]
async fn starting_at_zero_checks_once_and_then_idles() {
    let (_tx, rx) = watch::channel(config_every(0));
    let count = Arc::new(AtomicUsize::new(0));
    let check = counting(count.clone());
    let (_sources, srx) = no_sources();
    tokio::spawn(drive(rx, srx, check));
    settle().await;
    pass(Duration::from_secs(7 * 24 * 60 * 60)).await;
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

/// Settings move often; a timer reset by every config write would never fire.
#[tokio::test(start_paused = true)]
async fn an_unrelated_config_write_neither_rechecks_nor_delays_the_timer() {
    let (tx, rx) = watch::channel(config_every(60));
    let count = Arc::new(AtomicUsize::new(0));
    let check = counting(count.clone());
    let (_sources, srx) = no_sources();
    tokio::spawn(drive(rx, srx, check));
    settle().await;
    pass(minutes(30)).await;

    tx.send_modify(|config| config.playback.crossfade_seconds = 3);
    settle().await;
    assert_eq!(count.load(Ordering::SeqCst), 1);
    pass(minutes(31)).await;
    assert_eq!(
        count.load(Ordering::SeqCst),
        2,
        "still on the original schedule"
    );
}

/// A signed-out server checks as unsyncable; signing back in is what has to wake the schedule.
#[tokio::test(start_paused = true)]
async fn signing_in_rechecks_at_once() {
    let signed_out = Sources {
        active: server(),
        server: Some(config::MusicServer::new_with_service(
            "yt".into(),
            String::new(),
            config::MusicService::YtMusic,
        )),
        ..Default::default()
    };
    let (_tx, rx) = watch::channel(config_every(60));
    let (sources, srx) = watch::channel(Arc::new(signed_out));
    let count = Arc::new(AtomicUsize::new(0));
    let check = counting(count.clone());
    tokio::spawn(drive(rx, srx, check));
    settle().await;

    sources.send_modify(|sources| {
        if let Some(server) = Arc::make_mut(sources).server.as_mut() {
            server.access_token = Some("cookie".into());
        }
    });
    settle().await;
    assert_eq!(count.load(Ordering::SeqCst), 2);
}

/// A plugin source resolves with no token, so the token itself has to wake the schedule.
#[tokio::test(start_paused = true)]
async fn signing_a_plugin_source_in_rechecks_at_once() {
    let signed_out = Sources {
        active: server(),
        server: Some(config::MusicServer::new_with_service(
            "premium".into(),
            String::new(),
            config::MusicService::Plugin,
        )),
        ..Default::default()
    };
    let (_tx, rx) = watch::channel(config_every(60));
    let (sources, srx) = watch::channel(Arc::new(signed_out));
    let count = Arc::new(AtomicUsize::new(0));
    let check = counting(count.clone());
    tokio::spawn(drive(rx, srx, check));
    settle().await;

    sources.send_modify(|sources| {
        if let Some(server) = Arc::make_mut(sources).server.as_mut() {
            server.access_token = Some("token".into());
        }
    });
    settle().await;
    assert_eq!(count.load(Ordering::SeqCst), 2);
}

#[tokio::test(start_paused = true)]
async fn a_source_change_rechecks_at_once() {
    let (_tx, rx) = watch::channel(config_every(60));
    let count = Arc::new(AtomicUsize::new(0));
    let check = counting(count.clone());
    let (sources, srx) = no_sources();
    tokio::spawn(drive(rx, srx, check));
    settle().await;

    sources.send_modify(|sources| Arc::make_mut(sources).active = server());
    settle().await;
    assert_eq!(count.load(Ordering::SeqCst), 2);
}
