//! Previews and config changes reaching the session.

use super::*;

/// An equalizer preview reaches the engine without becoming the session's settings.
#[tokio::test]
async fn an_equalizer_preview_leaves_the_settings_alone() {
    let harness = harness(|_| {});
    let before = harness.api.session.settings_watch().borrow().clone();
    let mut preview = before.playback.equalizer.clone();
    preview.enabled = !preview.enabled;
    harness.api.session.preview_equalizer(preview);
    harness.api.session.persist_now().await;
    assert_eq!(*harness.api.session.settings_watch().borrow(), before);
}

#[tokio::test]
async fn a_replay_gain_preview_leaves_the_settings_alone() {
    let harness = harness(|_| {});
    let before = harness.api.session.settings_watch().borrow().clone();
    let mut preview = before.playback.replay_gain;
    preview.preamp_db += 3.0;
    harness.api.session.preview_replay_gain(preview);
    harness.api.session.persist_now().await;
    assert_eq!(*harness.api.session.settings_watch().borrow(), before);
}

/// Concurrent writers each save then hand the session a config; the session must end on the one saved last, and every save moves the revision.
#[tokio::test]
async fn config_changes_reach_the_session_in_the_order_they_were_saved() {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("order.db")).await.expect("db");
    let service = Arc::new(crate::ConfigService::new(
        database,
        dir.path().join("settings.toml"),
        config::Settings::default(),
    ));
    let player = Player::try_with_sink(Box::new(FakeSink(FakeSinkHandle::default())))
        .expect("headless player starts");
    let session = SessionHandle::spawn_with_factory(
        Arc::new(StubLibrary),
        player,
        PlaybackServices::default(),
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    service.attach_session(session.clone());
    let first = service.view().await.expect("view").revision;

    let writers: Vec<_> = (1..=20u8)
        .map(|crossfade| {
            let service = service.clone();
            tokio::spawn(async move {
                service
                    .mutate_state(
                        &[config::SettingKey::Playback(
                            config::PlaybackKey::CrossfadeSeconds,
                        )],
                        move |config| {
                            config.playback.crossfade_seconds = crossfade;
                        },
                    )
                    .await
            })
        })
        .collect();
    for writer in writers {
        writer.await.expect("writer").expect("saved");
    }
    session.persist_now().await;

    let saved = service.snapshot().await.playback.crossfade_seconds;
    assert_eq!(
        session.settings_watch().borrow().playback.crossfade_seconds,
        saved,
        "the session holds what was saved last"
    );
    assert_eq!(service.view().await.expect("view").revision, first + 20);
}
