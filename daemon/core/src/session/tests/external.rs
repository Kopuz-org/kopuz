//! Playback handed to an integration and taken back.

use super::*;

#[tokio::test]
async fn transport_commands_reach_the_integration_that_owns_playback() {
    let harness = harness(|_| {});
    let stub = Arc::new(StubExternal::default());
    harness.api.session.attach_external(stub.clone());
    harness.api.session.report_external(crate::ExternalReport {
        track: Some(external_track("remote")),
        position_ms: 1000,
        playing: true,
        ..Default::default()
    });

    let state = wait_state(&harness.api, "external track shown", |state| {
        state.track.as_ref().is_some_and(|t| t.title == "remote")
    })
    .await;
    assert_eq!(
        state.external.as_ref().map(|e| e.kind.as_str()),
        Some("stub"),
        "clients are told playback is external"
    );
    assert_eq!(state.phase, ApiPhase::Playing);

    for command in [
        PlayerCommand::Next,
        PlayerCommand::Previous,
        PlayerCommand::Seek { position_ms: 4200 },
        PlayerCommand::Toggle,
    ] {
        harness
            .api
            .player_command(command)
            .await
            .expect("command accepted");
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        transport_calls(&stub),
        vec!["seek:4200", "pause"],
        "next and previous drive the queue, not the integration"
    );
}

/// An integration has no mute of its own: muting sends volume zero, unmuting the level back.
#[tokio::test]
async fn muting_an_integration_zeroes_its_volume_and_unmuting_restores_it() {
    let harness = harness(|_| {});
    let stub = Arc::new(StubExternal::default());
    harness.api.session.attach_external(stub.clone());
    harness.api.session.report_external(crate::ExternalReport {
        track: Some(external_track("remote")),
        position_ms: 1000,
        playing: true,
        ..Default::default()
    });
    wait_state(&harness.api, "external track shown", |state| {
        state.external.is_some()
    })
    .await;

    for command in [
        PlayerCommand::SetVolume { volume: 0.4 },
        PlayerCommand::SetMuted { muted: true },
        PlayerCommand::SetMuted { muted: false },
    ] {
        harness
            .api
            .player_command(command)
            .await
            .expect("command accepted");
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let calls = stub.calls();
    // The first call is the level the integration was handed as it took over.
    assert_eq!(
        calls[calls.len() - 3..],
        ["volume:0.4", "volume:0", "volume:0.4"]
    );
    let state = harness.api.player_state().await.expect("state");
    assert!(!state.muted);
    assert_eq!(state.volume, 0.4);
}

/// Switching source replaces what is playing, an integration's device included, so commands stop reaching it.
#[tokio::test]
async fn switching_source_releases_the_integration_that_owned_playback() {
    let harness = harness(|_| {});
    let stub = Arc::new(StubExternal::default());
    harness.api.session.attach_external(stub.clone());
    harness.api.session.report_external(crate::ExternalReport {
        track: Some(external_track("remote")),
        position_ms: 1000,
        playing: true,
        ..Default::default()
    });
    wait_state(&harness.api, "external track shown", |state| {
        state.external.is_some()
    })
    .await;

    let mut elsewhere = config::Settings::default();
    elsewhere
        .library
        .local_sources
        .push(config::SavedLocalSource {
            id: "local:b".into(),
            name: "B".into(),
            directories: Vec::new(),
        });
    harness.api.session.set_settings(
        elsewhere,
        vec![config::SettingKey::Library(
            config::LibraryKey::LocalSources,
        )],
        0,
    );
    harness
        .api
        .session
        .set_sources(active_on(config::Source::LocalLibrary("local:b".into())));
    let state = wait_state(&harness.api, "playback handed back", |state| {
        state.external.is_none()
    })
    .await;
    assert_ne!(state.phase, ApiPhase::Playing);
    harness
        .api
        .player_command(PlayerCommand::Toggle)
        .await
        .expect("toggle accepted");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        transport_calls(&stub),
        vec!["stop"],
        "the device is stopped once and hears nothing after"
    );
}

#[tokio::test]
async fn detaching_an_integration_returns_the_session_to_the_engine() {
    let harness = harness(|_| {});
    let stub = Arc::new(StubExternal::default());
    harness.api.session.attach_external(stub.clone());
    harness.api.session.report_external(crate::ExternalReport {
        track: Some(external_track("remote")),
        playing: true,
        ..Default::default()
    });
    wait_state(&harness.api, "external active", |state| {
        state.external.is_some()
    })
    .await;

    harness.api.session.detach_external();
    let state = wait_state(&harness.api, "external cleared", |state| {
        state.external.is_none()
    })
    .await;
    assert_eq!(state.phase, ApiPhase::Idle);
    assert!(state.track.is_none());

    harness
        .api
        .set_queue(replace(&["a"]))
        .await
        .expect("queue replaced");
    let state = wait_state(&harness.api, "engine plays again", |state| {
        state.track.as_ref().is_some_and(|t| t.title == "a")
    })
    .await;
    assert!(state.external.is_none());
    assert!(
        stub.calls().iter().all(|call| call != "next"),
        "the detached integration hears nothing further"
    );
}

/// The whole point of a sink: a track the engine cannot decode is handed to
/// the integration, and the next one that it can comes back to the engine.
/// Both directions go through the load path, so a jump switches sides too.
#[tokio::test]
async fn playback_moves_between_the_engine_and_an_integration() {
    let harness = harness(|_| {});
    let stub = Arc::new(StubExternal::default());
    harness.api.session.set_external_sink(stub.clone());

    harness
        .api
        .set_queue(replace(&["spotify:remote", "local.wav"]))
        .await
        .expect("queue replaced");

    let state = wait_state(&harness.api, "the integration took the track", |state| {
        state.external.is_some()
    })
    .await;
    assert_eq!(
        state.external.as_ref().map(|it| it.kind.as_str()),
        Some("stub")
    );
    assert!(
        stub.calls()
            .iter()
            .any(|call| call == "load:spotify:remote"),
        "the integration was asked to play the track, got {:?}",
        stub.calls()
    );

    harness.api.session.report_external(crate::ExternalReport {
        track: Some(external_track("spotify:remote")),
        playing: true,
        completed: true,
        ..Default::default()
    });
    wait_state(&harness.api, "the engine took it back", |state| {
        state.external.is_none() && state.track.as_ref().is_some_and(|t| t.title == "local.wav")
    })
    .await;
    assert!(
        stub.calls().iter().any(|call| call == "stop"),
        "the integration was told to give up playback, got {:?}",
        stub.calls()
    );
}

/// The Spotify tab's report carries no album id and sometimes no art, so the
/// track kopuz queued keeps its library row while the tab is playing it.
#[tokio::test]
async fn an_integration_playing_the_queued_track_shows_the_library_row() {
    let harness = harness(|_| {});
    let stub = Arc::new(StubExternal::default());
    harness.api.session.set_external_sink(stub.clone());
    harness
        .api
        .set_queue(replace(&["spotify:remote"]))
        .await
        .expect("queue replaced");
    wait_state(&harness.api, "the integration took the track", |state| {
        state.external.is_some()
    })
    .await;

    harness.api.session.report_external(crate::ExternalReport {
        track: Some(external_track("remote")),
        position_ms: 1000,
        playing: true,
        ..Default::default()
    });
    let state = wait_state(&harness.api, "the report applied", |state| {
        state.phase == ApiPhase::Playing && state.position.is_some_and(|p| p.ms == 1000)
    })
    .await;
    assert_eq!(
        state.track.map(|track| track.title),
        Some("spotify:remote".to_string()),
        "the queued row, not the tab's bare copy"
    );
}
