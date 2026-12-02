//! The daemon's own syncs and folder scans.

use super::*;

const SYNC_INTERVAL: config::SettingKey =
    config::SettingKey::Library(config::LibraryKey::SyncIntervalMinutes);

async fn activate_jellyfin(pair: &Pair, minutes: u32) {
    pair.config_service
        .mutate_state(&[SYNC_INTERVAL], move |config| {
            config.library.sync_interval_minutes = minutes;
        })
        .await
        .expect("config saved");
    pair.sources
        .mutate(|sources| {
            sources.server = Some(config::MusicServer {
                name: "unreachable".into(),
                url: "http://127.0.0.1:9".into(),
                access_token: Some("token".into()),
                user_id: Some("user".into()),
                id: Some("srv-1".into()),
                ..Default::default()
            });
            sources.active = config::Source::Server("srv-1".into());
        })
        .await
        .expect("sources saved");
}

fn spawn_auto_sync(pair: &Pair) {
    daemon::auto_sync::spawn(
        pair.database.clone(),
        pair.jobs.clone(),
        pair.library.clone(),
        pair.playlists.clone(),
        pair.favorites.clone(),
        pair.session.settings_watch(),
        pair.session.sources_watch(),
    );
}

#[tokio::test]
async fn the_daemons_own_syncs_are_automatic_on_every_transport() {
    let pair = spawn_pair().await;
    activate_jellyfin(&pair, 60).await;
    spawn_auto_sync(&pair);

    for kind in [
        api::JobKind::LibrarySync,
        api::JobKind::PlaylistSync,
        api::JobKind::FavoritesSync,
    ] {
        assert!(wait_job(&pair.local, kind).await.automatic, "{kind:?}");
        assert!(
            wait_job(&pair.wire, kind).await.automatic,
            "{kind:?} on the wire"
        );
    }
}

#[tokio::test]
async fn a_zero_sync_interval_still_syncs_a_source_never_synced() {
    let pair = spawn_pair().await;
    activate_jellyfin(&pair, 0).await;
    spawn_auto_sync(&pair);

    for kind in [
        api::JobKind::LibrarySync,
        api::JobKind::PlaylistSync,
        api::JobKind::FavoritesSync,
    ] {
        assert!(wait_job(&pair.wire, kind).await.automatic, "{kind:?}");
    }
}

#[tokio::test]
async fn a_zero_sync_interval_starts_no_syncs_of_a_synced_source() {
    let pair = spawn_pair().await;
    let source = config::Source::Server("srv-1".into());
    // Synced long ago, so only the interval keeps the syncs from being due.
    for kind in [
        api::JobKind::LibrarySync,
        api::JobKind::PlaylistSync,
        api::JobKind::FavoritesSync,
    ] {
        let key = daemon::auto_sync::stamp_key(kind).expect("a sync kind");
        pair.database
            .meta_put(key, source.as_str(), "0")
            .await
            .expect("stamped");
    }
    activate_jellyfin(&pair, 0).await;
    spawn_auto_sync(&pair);

    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(pair.local.jobs().await.expect("jobs").is_empty());

    // Raising it from 0 is a change the running schedule must notice.
    let report = pair
        .local
        .edit_config(vec![config::SettingsEdit::Library(
            config::LibraryEdit::SyncIntervalMinutes(60),
        )])
        .await
        .expect("interval set");
    assert_eq!(report.outcomes, vec![api::EditOutcome::Applied]);
    assert!(
        wait_job(&pair.wire, api::JobKind::LibrarySync)
            .await
            .automatic,
        "the schedule re-armed"
    );
}

#[tokio::test]
async fn the_daemons_own_folder_scan_is_automatic_and_a_users_is_not() {
    let pair = spawn_pair().await;
    let music = tempfile::tempdir().expect("tempdir");
    pair.config_service
        .mutate_state(
            &[config::SettingKey::Library(
                config::LibraryKey::LocalSources,
            )],
            |config| {
                config.library.local_sources =
                    vec![config::SavedLocalSource::default_library(vec![
                        music.path().to_path_buf(),
                    ])];
            },
        )
        .await
        .expect("config saved");
    daemon::folder_scan::spawn(
        pair.jobs.clone(),
        pair.library.clone(),
        pair.session.settings_watch(),
        pair.session.subscribe(),
        true,
    );
    let scheduled = wait_job(&pair.local, api::JobKind::Scan).await;
    assert!(scheduled.automatic);
    all_jobs_settled(&pair.local).await;

    let user = pair
        .wire
        .start_job(api::JobKind::Scan)
        .await
        .expect("a user's scan starts");
    let jobs = pair.wire.jobs().await.expect("wire jobs");
    let started = jobs
        .iter()
        .find(|job| job.id == user.job_id)
        .expect("the user's scan is listed");
    assert!(!started.automatic);
}
