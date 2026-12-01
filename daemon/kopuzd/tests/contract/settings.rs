//! The config view, its edits, frontend prefs and playback settings.

use super::*;

/// Every edit variant crosses the wire, so the same batch earns the same outcomes and leaves the same view on either transport.
#[tokio::test]
async fn config_view_and_edits_agree_across_transports() {
    let pair = spawn_pair().await;

    let local_view = pair.local.config().await.expect("local view");
    let wire_view = pair.wire.config().await.expect("wire view");
    // The whole config surface has to survive the proto round trip for
    // these to be equal, so this is the guard on every field mapping.
    assert_eq!(local_view, wire_view);

    let edits = config::edit_samples();
    let wire = pair
        .wire
        .edit_config(edits.clone())
        .await
        .expect("wire edit");
    let local = pair
        .local
        .edit_config(edits.clone())
        .await
        .expect("local edit");
    assert_eq!(wire.outcomes.len(), edits.len());
    assert_eq!(local.outcomes, wire.outcomes);
    for (edit, outcome) in edits.iter().zip(&wire.outcomes) {
        let owned = config::SettingKey::of(edit).daemon_owned();
        assert_eq!(
            matches!(outcome, api::EditOutcome::Invalid { .. }),
            owned,
            "{edit:?}: {outcome:?}"
        );
    }
    assert_eq!(
        local.view, wire.view,
        "a no-op repeat leaves the view as is"
    );
    assert_eq!(pair.wire.config().await.expect("wire view"), local.view);
    assert_eq!(pair.tcp.config().await.expect("tcp view"), local.view);
}

#[tokio::test]
async fn edit_config_touches_only_named_keys_across_transports() {
    let pair = spawn_pair().await;
    let mut events = pair.session.subscribe();
    let stale = pair.wire.config().await.expect("wire view");

    let other = pair
        .local
        .edit_config(vec![config::SettingsEdit::Playback(
            config::PlaybackEdit::CrossfadeSeconds(7),
        )])
        .await
        .expect("local edit");
    assert_eq!(other.view.settings.playback.crossfade_seconds, 7);
    assert!(other.view.revision > stale.revision);

    // The wire client never saw the crossfade change; its edits must not undo it.
    let written = pair
        .wire
        .edit_config(vec![
            config::SettingsEdit::Ui(config::UiEdit::Theme("nord".into())),
            config::SettingsEdit::Library(config::LibraryEdit::OfflineQuality(
                config::OfflineQuality::Kbps160,
            )),
        ])
        .await
        .expect("wire edit")
        .view;
    assert_eq!(written.settings.ui.theme, "nord");
    assert_eq!(written.settings.playback.crossfade_seconds, 7);
    assert_eq!(
        written.settings.library.offline_quality,
        config::OfflineQuality::Kbps160
    );
    assert_eq!(
        written.revision,
        other.view.revision + 1,
        "one batch, one save"
    );
    assert_eq!(pair.local.config().await.expect("local view"), written);
    assert_eq!(pair.tcp.config().await.expect("tcp view"), written);

    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Ok(ApiEvent::ConfigChanged { revision }) = events.recv().await
                && revision == written.revision
            {
                break;
            }
        }
    })
    .await
    .expect("config-changed event carries the view revision");

    let refused = vec![
        config::SettingsEdit::Playback(config::PlaybackEdit::CrossfadeSeconds(13)),
        config::SettingsEdit::Lyrics(config::LyricsEdit::LyricsDepthBlurStrength(5)),
        config::SettingsEdit::Spotify(config::SpotifyEdit::SpotifyBrowser(Some("x".into()))),
        config::SettingsEdit::Downloads(config::DownloadsEdit::DownloaderOutputDir("/x".into())),
    ];
    let local = pair
        .local
        .edit_config(refused.clone())
        .await
        .expect("local answers");
    let wire = pair.wire.edit_config(refused).await.expect("wire answers");
    assert_eq!(local.outcomes, wire.outcomes);
    assert!(
        local
            .outcomes
            .iter()
            .all(|outcome| matches!(outcome, api::EditOutcome::Invalid { .. })),
        "{:?}",
        local.outcomes
    );
    assert_eq!(local.view, written, "refused edits change nothing");
    assert_eq!(wire.view, written);
}

fn pref(key: &str, value: Option<&str>) -> api::PrefEntry {
    api::PrefEntry {
        key: key.into(),
        value: value.map(Into::into),
    }
}

fn stored(key: &str, value: &str) -> api::FrontendPref {
    api::FrontendPref {
        key: key.into(),
        value: value.into(),
    }
}

async fn next_prefs_event(
    events: &mut tokio::sync::broadcast::Receiver<ApiEvent>,
) -> (String, Vec<String>) {
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Ok(ApiEvent::FrontendPrefsChanged { frontend, keys }) = events.recv().await {
                break (frontend, keys);
            }
        }
    })
    .await
    .expect("prefs-changed event")
}

#[tokio::test]
async fn frontend_prefs_are_namespaced_and_agree_across_transports() {
    let pair = spawn_pair().await;
    let mut events = pair.session.subscribe();
    assert!(
        pair.wire
            .frontend_prefs("gpui".into())
            .await
            .unwrap()
            .is_empty()
    );

    pair.wire
        .set_frontend_prefs(
            "gpui".into(),
            vec![
                pref("skin", Some("dark")),
                pref("layout", Some("{\"cols\": [1, 2]}")),
                pref("blank", Some("")),
            ],
        )
        .await
        .expect("wire write");
    assert_eq!(
        next_prefs_event(&mut events).await,
        (
            "gpui".to_string(),
            vec![
                "skin".to_string(),
                "layout".to_string(),
                "blank".to_string()
            ]
        )
    );

    pair.local
        .set_frontend_prefs("dioxus".into(), vec![pref("skin", Some("light"))])
        .await
        .expect("local write");
    assert_eq!(
        next_prefs_event(&mut events).await,
        ("dioxus".to_string(), vec!["skin".to_string()])
    );

    let expected = vec![
        stored("blank", ""),
        stored("layout", "{\"cols\": [1, 2]}"),
        stored("skin", "dark"),
    ];
    assert_eq!(
        pair.local.frontend_prefs("gpui".into()).await.unwrap(),
        expected
    );
    assert_eq!(
        pair.wire.frontend_prefs("gpui".into()).await.unwrap(),
        expected
    );
    assert_eq!(
        pair.tcp.frontend_prefs("gpui".into()).await.unwrap(),
        expected
    );
    assert_eq!(
        pair.wire.frontend_prefs("dioxus".into()).await.unwrap(),
        vec![stored("skin", "light")]
    );

    // A delete and a rewrite of an unchanged value: only the delete changed anything.
    pair.wire
        .set_frontend_prefs(
            "gpui".into(),
            vec![
                pref("blank", None),
                pref("skin", Some("dark")),
                pref("never", None),
            ],
        )
        .await
        .expect("delete over the wire");
    assert_eq!(
        next_prefs_event(&mut events).await,
        ("gpui".to_string(), vec!["blank".to_string()])
    );
    assert_eq!(
        pair.local.frontend_prefs("gpui".into()).await.unwrap(),
        vec![
            stored("layout", "{\"cols\": [1, 2]}"),
            stored("skin", "dark")
        ]
    );

    // A write that changes nothing emits nothing.
    pair.local
        .set_frontend_prefs("gpui".into(), vec![pref("skin", Some("dark"))])
        .await
        .expect("no-op write");
    pair.local
        .set_frontend_prefs("gpui".into(), vec![pref("skin", Some("darker"))])
        .await
        .expect("real write");
    assert_eq!(
        next_prefs_event(&mut events).await,
        ("gpui".to_string(), vec!["skin".to_string()]),
        "the no-op write was silent"
    );
}

#[tokio::test]
async fn frontend_prefs_refuse_bad_input_identically_and_store_nothing() {
    let pair = spawn_pair().await;
    let mut events = pair.session.subscribe();
    let too_long = "k".repeat(api::MAX_PREF_KEY_BYTES + 1);
    let huge = "v".repeat(api::MAX_PREF_VALUE_BYTES + 1);
    let cases: Vec<(String, Vec<api::PrefEntry>)> = vec![
        (String::new(), vec![pref("k", Some("v"))]),
        ("f".repeat(api::MAX_PREF_FRONTEND_BYTES + 1), vec![]),
        ("gpui".into(), vec![pref("", Some("v"))]),
        ("gpui".into(), vec![pref(&too_long, Some("v"))]),
        ("gpui".into(), vec![pref("big", Some(&huge))]),
        ("gpui".into(), vec![pref("k", Some("1")), pref("k", None)]),
        // One bad entry refuses the good one before it.
        (
            "gpui".into(),
            vec![pref("good", Some("v")), pref("", Some("v"))],
        ),
    ];
    for (frontend, entries) in cases {
        let local = pair
            .local
            .set_frontend_prefs(frontend.clone(), entries.clone())
            .await
            .expect_err("local refuses");
        let wire = pair
            .wire
            .set_frontend_prefs(frontend, entries)
            .await
            .expect_err("wire refuses");
        assert_eq!(local.code, ErrorCode::InvalidInput);
        assert_eq!(wire.code, local.code);
    }
    for api in [&pair.local as &dyn KopuzApi, &pair.wire] {
        assert_eq!(
            api.frontend_prefs(String::new()).await.unwrap_err().code,
            ErrorCode::InvalidInput
        );
        assert!(api.frontend_prefs("gpui".into()).await.unwrap().is_empty());
    }

    // Nothing was announced for any refused write.
    pair.local
        .set_frontend_prefs("gpui".into(), vec![pref("after", Some("v"))])
        .await
        .expect("a valid write");
    assert_eq!(
        next_prefs_event(&mut events).await,
        ("gpui".to_string(), vec!["after".to_string()])
    );
}

#[tokio::test]
async fn playback_settings_and_their_capabilities_agree_across_transports() {
    let pair = spawn_pair().await;

    let before = pair.wire.config().await.expect("wire view").settings;
    assert_eq!(before.playback.stream_quality, config::StreamQuality::High);
    assert!(
        !before.playback.autoplay_radio
            && !before.playback.skip_explicit
            && !before.playback.pause_watch_history
    );
    let report = pair
        .wire
        .edit_config(vec![
            config::SettingsEdit::Playback(config::PlaybackEdit::StreamQuality(
                config::StreamQuality::Low,
            )),
            config::SettingsEdit::Playback(config::PlaybackEdit::AutoplayRadio(true)),
            config::SettingsEdit::Playback(config::PlaybackEdit::SkipExplicit(true)),
            config::SettingsEdit::Playback(config::PlaybackEdit::PauseWatchHistory(true)),
        ])
        .await
        .expect("edit over the wire");
    assert!(
        report
            .outcomes
            .iter()
            .all(|outcome| *outcome == api::EditOutcome::Applied)
    );
    let written = report.view;
    assert_eq!(
        written.settings.playback.stream_quality,
        config::StreamQuality::Low
    );
    assert!(written.settings.playback.autoplay_radio && written.settings.playback.skip_explicit);
    assert!(written.settings.playback.pause_watch_history);
    let local = pair.local.config().await.expect("local view after set");
    assert_eq!(local.settings, written.settings);

    let active = |rows: Vec<api::SourceInfo>| {
        rows.into_iter()
            .find(|source| source.active)
            .expect("an active source")
            .capabilities
    };
    let local = active(pair.local.sources().await.expect("local sources"));
    let wire = active(pair.wire.sources().await.expect("wire sources"));
    assert_eq!(local, wire);
    assert!(!wire.stream_quality && !wire.explicit_flags && !wire.watch_history);
    assert!(
        !wire.track_radio,
        "a folder library has no radio to autoplay"
    );
}
