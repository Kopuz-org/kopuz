use super::*;
#[cfg(unix)]
use config::{BackgroundEdit, LibraryEdit, SpotifyEdit};
use config::{PlaybackEdit, PlaybackKey, UiEdit, UiKey};

async fn service(dir: &tempfile::TempDir) -> ConfigService {
    let database = db::init(&dir.path().join("cfg.db")).await.expect("db");
    ConfigService::new(
        database,
        dir.path().join("settings.toml"),
        config::Settings::default(),
    )
}

#[cfg(unix)]
fn pin(path: &std::path::Path, toml: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, toml).expect("write settings");
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o444)).expect("chmod");
}

fn crossfade(seconds: u8) -> SettingsEdit {
    SettingsEdit::Playback(PlaybackEdit::CrossfadeSeconds(seconds))
}

fn theme(name: &str) -> SettingsEdit {
    SettingsEdit::Ui(UiEdit::Theme(name.into()))
}

#[tokio::test]
async fn the_view_is_every_setting_and_carries_no_credential() {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("cfg.db")).await.expect("db");
    database
        .set_integration_credential("librefm_session_key", "secret")
        .await
        .expect("seed credential");
    let mut held = config::Settings::default();
    held.spotify.spotify_browser = Some("brave".into());
    held.downloads.downloader_output_dir = "/downloads".into();
    let service = ConfigService::new(database, dir.path().join("settings.toml"), held.clone());

    let view = service.view().await.expect("view");
    assert_eq!(view.settings, held, "nothing is stripped from the view");
    assert!(view.locks.is_empty());
    let rendered = serde_json::to_string(&view.settings).expect("json");
    assert!(!rendered.contains("secret"), "{rendered}");
}

#[cfg(unix)]
#[tokio::test]
async fn each_edit_in_a_batch_gets_its_own_outcome() {
    let dir = tempfile::tempdir().expect("tempdir");
    let settings = dir.path().join("settings.toml");
    pin(&settings, "theme = \"pinned\"\n");
    let database = db::init(&dir.path().join("cfg.db")).await.expect("db");
    let loaded = load_settings(&settings).expect("load");
    let service = ConfigService::new(database.clone(), settings.clone(), loaded);

    let report = service
        .edit(vec![
            crossfade(6),
            theme("other"),
            SettingsEdit::Background(BackgroundEdit::CoverArtDarkening(99)),
            SettingsEdit::Spotify(SpotifyEdit::SpotifyPreferActiveDevice(false)),
            SettingsEdit::Library(LibraryEdit::LocalSources(Vec::new())),
            SettingsEdit::Ui(UiEdit::ReduceAnimations(true)),
        ])
        .await
        .expect("edit");

    assert_eq!(report.outcomes.len(), 6);
    assert_eq!(report.outcomes[0], EditOutcome::Applied);
    assert_eq!(report.outcomes[1], EditOutcome::Locked);
    assert!(
        matches!(&report.outcomes[2], EditOutcome::Invalid { reason } if reason.contains("cover_art_darkening")),
        "{:?}",
        report.outcomes[2]
    );
    for owned in &report.outcomes[3..5] {
        assert!(
            matches!(owned, EditOutcome::Invalid { reason } if reason.contains("set it through")),
            "{owned:?}"
        );
    }
    assert_eq!(report.outcomes[5], EditOutcome::Applied);
    assert_eq!(
        report.view.locks,
        vec![SettingLock {
            key: SettingKey::Ui(UiKey::Theme),
            by: api::LockSource::Managed(settings.clone()),
        }]
    );

    let held = &report.view.settings;
    assert_eq!(held.playback.crossfade_seconds, 6);
    assert!(held.ui.reduce_animations);
    assert_eq!(held.ui.theme, "pinned");
    assert_eq!(
        held.background.cover_art_darkening,
        config::Background::default().cover_art_darkening
    );
    assert!(held.spotify.spotify_prefer_active_device);
    let reloaded = load_settings(&settings).expect("reload");
    assert_eq!(reloaded.playback.crossfade_seconds, 6);
}

#[tokio::test]
async fn an_edit_that_changes_nothing_neither_saves_nor_publishes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let service = service(&dir).await;
    let before = service.view().await.expect("view");

    let same = before.settings.playback.crossfade_seconds;
    let report = service
        .edit(vec![crossfade(same), crossfade(40)])
        .await
        .expect("no-op edit");
    assert_eq!(report.outcomes[0], EditOutcome::Applied);
    assert!(matches!(report.outcomes[1], EditOutcome::Invalid { .. }));
    assert_eq!(report.view.revision, before.revision);
    assert!(!dir.path().join("settings.toml").exists(), "nothing saved");

    let report = service.edit(vec![crossfade(4)]).await.expect("edit");
    assert_eq!(report.view.revision, before.revision + 1);
}

/// An edit names only its own key, so a client holding an old view cannot roll back what another writer changed.
#[tokio::test]
async fn a_stale_client_cannot_revert_a_key_it_did_not_send() {
    let dir = tempfile::tempdir().expect("tempdir");
    let service = service(&dir).await;
    let stale = service.view().await.expect("view");

    service
        .edit(vec![crossfade(9)])
        .await
        .expect("another writer");
    service
        .mutate_state(
            &[SettingKey::Playback(PlaybackKey::ReplayGain)],
            |settings| settings.playback.replay_gain.preamp_db = 3.0,
        )
        .await
        .expect("the daemon's own write");

    let report = service.edit(vec![theme("nord")]).await.expect("stale edit");
    assert_eq!(report.view.settings.ui.theme, "nord");
    assert_eq!(report.view.settings.playback.crossfade_seconds, 9);
    assert_eq!(report.view.settings.playback.replay_gain.preamp_db, 3.0);
    assert!(report.view.revision > stale.revision + 1);
}

#[tokio::test]
async fn collection_ops_from_two_writers_both_land() {
    let dir = tempfile::tempdir().expect("tempdir");
    let service = service(&dir).await;
    let put = |name: &str| {
        SettingsEdit::Ui(UiEdit::CustomThemes(config::CustomThemeOp::Put {
            name: name.into(),
            theme: config::CustomTheme {
                name: name.into(),
                vars: Default::default(),
            },
        }))
    };
    service.edit(vec![put("a")]).await.expect("first writer");
    let report = service.edit(vec![put("b")]).await.expect("second writer");
    let mut names: Vec<_> = report
        .view
        .settings
        .ui
        .custom_themes
        .keys()
        .cloned()
        .collect();
    names.sort();
    assert_eq!(names, vec!["a".to_string(), "b".to_string()]);

    let report = service
        .edit(vec![SettingsEdit::Ui(UiEdit::CustomThemes(
            config::CustomThemeOp::Delete { name: "a".into() },
        ))])
        .await
        .expect("delete one");
    assert_eq!(
        report
            .view
            .settings
            .ui
            .custom_themes
            .keys()
            .collect::<Vec<_>>(),
        vec!["b"]
    );
}

/// An edit saves the state row too, and must not reset the playback state the session persists beside it.
#[tokio::test]
async fn an_edit_leaves_the_playback_state_alone() {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("vol.db")).await.expect("db");
    let service = ConfigService::new(
        database.clone(),
        dir.path().join("settings.toml"),
        config::Settings::default(),
    );
    database
        .set_playback_state(0.2, true)
        .await
        .expect("playback state");
    service.edit(vec![theme("nord")]).await.expect("edit");
    assert_eq!(database.playback_state().await.expect("load"), (0.2, true));
}

#[cfg(unix)]
#[tokio::test]
async fn a_pinned_key_is_refused_to_the_daemon_too() {
    let dir = tempfile::tempdir().expect("tempdir");
    let settings = dir.path().join("settings.toml");
    pin(&settings, "local_sources = []\n");
    let database = db::init(&dir.path().join("cfg.db")).await.expect("db");
    let service = ConfigService::new(database, settings, config::Settings::default());

    let local = SettingKey::Library(config::LibraryKey::LocalSources);
    let err = service.ensure_unlocked(&[local]).await.expect_err("pinned");
    assert_eq!(err.code, api::ErrorCode::InvalidInput);
    assert!(err.message.contains("local_sources"), "{}", err.message);
    service
        .ensure_unlocked(&[SettingKey::Playback(PlaybackKey::CrossfadeSeconds)])
        .await
        .expect("a neighbour is free");
}

#[tokio::test]
async fn a_refusal_names_the_drop_in_that_pins_the_key() {
    let dir = tempfile::tempdir().expect("tempdir");
    let dropins = dir.path().join("settings.d");
    std::fs::create_dir_all(&dropins).expect("drop-in dir");
    let dropin = dropins.join("10-folders.toml");
    std::fs::write(&dropin, "local_sources = []\n").expect("drop-in");
    let database = db::init(&dir.path().join("cfg.db")).await.expect("db");
    let service = ConfigService::new(
        database,
        dir.path().join("settings.toml"),
        config::Settings::default(),
    );

    let local = SettingKey::Library(config::LibraryKey::LocalSources);
    let err = service.ensure_unlocked(&[local]).await.expect_err("pinned");
    let named = format!("local_sources (by the drop-in {})", dropin.display());
    assert!(err.message.contains(&named), "{}", err.message);
    assert!(!err.message.contains("managed"), "{}", err.message);
}

/// An install loaded the way boot loads it, with the sources service storing its device id in the state row first.
async fn loaded(dir: &tempfile::TempDir) -> (ConfigService, PathBuf) {
    let path = dir.path().join("settings.toml");
    let database = db::init(&dir.path().join("cfg.db")).await.expect("db");
    crate::sources::load(&database).await.expect("sources");
    let settings = load_settings(&path).expect("load");
    (ConfigService::new(database, path.clone(), settings), path)
}

#[tokio::test]
async fn a_fresh_install_keeps_its_default_folder_through_a_save_and_a_restart() {
    let dir = tempfile::tempdir().expect("tempdir");
    let defaults = config::Settings::default().library.local_sources;
    assert!(
        defaults.iter().all(|source| !source.directories.is_empty()),
        "{defaults:?}"
    );
    let (service, path) = loaded(&dir).await;
    assert_eq!(service.snapshot().await.library.local_sources, defaults);
    assert_eq!(
        load_settings(&path).expect("restart").library.local_sources,
        defaults,
        "a restart before any save"
    );

    service.edit(vec![theme("nord")]).await.expect("edit");
    assert_eq!(
        std::fs::read_to_string(&path).expect("read"),
        "theme = \"nord\"\n",
        "the first save is as sparse as any other"
    );
    assert!(!service.reload().await.expect("reload"));
    let restarted = load_settings(&path).expect("restart");
    assert_eq!(restarted.library.local_sources, defaults);
    assert_eq!(restarted.ui.theme, "nord");
}

/// The poller sees the daemon's own writes too, so taking them in again must neither publish nor move the revision.
#[tokio::test]
async fn reloading_the_daemons_own_save_changes_nothing() {
    for booted in [false, true] {
        let dir = tempfile::tempdir().expect("tempdir");
        let service = match booted {
            true => loaded(&dir).await.0,
            false => service(&dir).await,
        };
        let saved = service
            .edit(vec![theme("nord"), crossfade(4)])
            .await
            .expect("edit")
            .view;
        assert!(!service.reload().await.expect("reload"), "{booted}");
        assert_eq!(service.view().await.expect("view"), saved);
    }
}

#[tokio::test]
async fn a_save_writes_only_the_keys_that_applied() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (service, path) = loaded(&dir).await;
    std::fs::write(&path, "# mine\nlanguage = \"tr\"\nhero_height = 640\n").expect("write");
    assert!(service.reload().await.expect("reload"));

    service.edit(vec![theme("nord")]).await.expect("edit");

    assert_eq!(
        std::fs::read_to_string(&path).expect("read"),
        "# mine\nlanguage = \"tr\"\nhero_height = 640\ntheme = \"nord\"\n"
    );
}

#[tokio::test]
async fn a_hand_edit_and_a_new_drop_in_reach_the_view_on_reload() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (service, path) = loaded(&dir).await;
    let before = service.view().await.expect("view");
    std::fs::write(&path, "crossfade_seconds = 7\n").expect("write");
    let dropins = config::store::dropin_dir_for(&path);
    std::fs::create_dir_all(&dropins).expect("mkdir");
    let dropin = dropins.join("10-theme.toml");
    std::fs::write(&dropin, "theme = \"dracula\"\n").expect("write");

    assert!(service.reload().await.expect("reload"));
    let view = service.view().await.expect("view");
    assert_eq!(view.settings.playback.crossfade_seconds, 7);
    assert_eq!(view.settings.ui.theme, "dracula");
    assert_eq!(
        view.locks,
        vec![SettingLock {
            key: SettingKey::Ui(UiKey::Theme),
            by: api::LockSource::DropIn(dropin),
        }]
    );
    assert!(view.revision > before.revision);
    let report = service.edit(vec![theme("nord")]).await.expect("edit");
    assert_eq!(report.outcomes, vec![EditOutcome::Locked]);

    std::fs::remove_dir_all(&dropins).expect("unpin");
    assert!(service.reload().await.expect("reload"));
    let view = service.view().await.expect("view");
    assert!(view.locks.is_empty());
    assert_eq!(view.settings.ui.theme, config::Settings::default().ui.theme);
    assert!(
        !service.reload().await.expect("reload"),
        "nothing moved since"
    );
}

/// A pin that lands between two polls must still refuse the next edit, not be found by the poll after the write.
#[tokio::test]
async fn a_drop_in_written_since_the_last_poll_locks_the_next_edit() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (service, path) = loaded(&dir).await;
    std::fs::write(&path, "crossfade_seconds = 3\n").expect("write");
    assert!(service.reload().await.expect("reload"));
    let dropins = config::store::dropin_dir_for(&path);
    std::fs::create_dir_all(&dropins).expect("mkdir");
    std::fs::write(dropins.join("40-race.toml"), "crossfade_seconds = 1\n").expect("pin");

    let report = service.edit(vec![crossfade(9)]).await.expect("edit");

    assert_eq!(report.outcomes, vec![EditOutcome::Locked]);
    assert_eq!(report.view.settings.playback.crossfade_seconds, 1);
    assert_eq!(
        std::fs::read_to_string(&path).expect("read"),
        "crossfade_seconds = 3\n"
    );
    let crossfade_key = SettingKey::Playback(PlaybackKey::CrossfadeSeconds);
    service
        .ensure_unlocked(&[crossfade_key])
        .await
        .expect_err("pinned");
}

#[tokio::test]
async fn a_torn_settings_file_keeps_what_was_held() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (service, path) = loaded(&dir).await;
    std::fs::write(&path, "theme = \"nord\"\n").expect("write");
    assert!(service.reload().await.expect("reload"));

    std::fs::write(&path, "theme = \"dra").expect("torn write");
    assert!(!service.reload().await.expect("reload"));
    assert_eq!(service.snapshot().await.ui.theme, "nord");
}
