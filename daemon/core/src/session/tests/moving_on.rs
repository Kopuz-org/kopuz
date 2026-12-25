//! The queue moving on: past songs that cannot be played, off a song on repeat, and around deleted ones.

use super::*;

/// Songs load by key: "missing" songs are gone from the disk, "garbage" ones are no audio, "unreachable" ones sit on a host that does not answer.
fn provider(attempts: Arc<Mutex<Vec<String>>>) -> FactoryOverride {
    Arc::new(move |track| {
        let key = track.id.key().into_owned();
        attempts.lock().expect("attempts").push(key.clone());
        let shut = |kind| Box::new(move || Err(std::io::Error::new(kind, "shut"))) as SourceFactory;
        Some(if key.contains("missing") {
            shut(std::io::ErrorKind::NotFound)
        } else if key.contains("unreachable") {
            shut(std::io::ErrorKind::NotConnected)
        } else if key.contains("garbage") {
            Box::new(|| Ok(player::decoder::from_stream(Cursor::new(vec![7_u8; 4096]))))
        } else {
            wav_factory(track.duration.min(6))
        })
    })
}

struct Broken {
    harness: Harness,
    attempts: Arc<Mutex<Vec<String>>>,
    recorder: Arc<MemoryRecorder>,
    events: broadcast::Receiver<ApiEvent>,
}

fn broken() -> Broken {
    broken_with(|_| {})
}

fn broken_with(configure: impl FnOnce(&mut config::Settings)) -> Broken {
    let attempts = Arc::new(Mutex::new(Vec::new()));
    let recorder = Arc::new(MemoryRecorder {
        recents: Mutex::new(Vec::new()),
        listens: Mutex::new(Vec::new()),
    });
    let harness = harness_with_services(
        configure,
        provider(attempts.clone()),
        Some(recorder.clone()),
    );
    let events = harness.api.session.subscribe();
    Broken {
        harness,
        attempts,
        recorder,
        events,
    }
}

impl Broken {
    async fn play(&self, keys: &[&str]) {
        self.harness
            .api
            .set_queue(replace(keys))
            .await
            .expect("set queue");
    }

    async fn command(&self, command: PlayerCommand) {
        self.harness
            .api
            .player_command(command)
            .await
            .expect("command");
    }

    async fn mode(&self, shuffle: Option<bool>, loop_mode: LoopMode) {
        self.command(PlayerCommand::SetMode {
            shuffle,
            loop_mode: Some(loop_mode),
        })
        .await;
    }

    async fn plays(&self, index: u32) -> PlayerState {
        playing(&self.harness, index).await
    }

    async fn fails(&self) -> PlayerState {
        let failed = wait_state(&self.harness.api, "a shown error", |state| {
            state.error.is_some()
        })
        .await;
        assert_eq!(failed.intent, Intent::Stopped);
        // A load still on its way would move the state on.
        tokio::time::sleep(Duration::from_millis(100)).await;
        let settled = self.harness.api.player_state().await.expect("state");
        assert_eq!(settled.rev, failed.rev, "{settled:?}");
        failed
    }

    fn skips(&mut self) -> Vec<String> {
        let mut skips = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            if let ApiEvent::Notice {
                level,
                code,
                message,
            } = event
            {
                assert_eq!(
                    (level, code.as_str()),
                    (api::NoticeLevel::Warning, "track_skipped")
                );
                skips.push(message.expect("a sentence"));
            }
        }
        skips
    }

    fn errors(&mut self) -> usize {
        let mut errors = 0;
        while let Ok(event) = self.events.try_recv() {
            errors +=
                usize::from(matches!(event, ApiEvent::PlayerState(state) if state.error.is_some()));
        }
        errors
    }
}

async fn playing(harness: &Harness, index: u32) -> PlayerState {
    wait_state(&harness.api, "that song to play", |state| {
        state.queue.index == Some(index)
            && state.phase == ApiPhase::Playing
            && matches!(state.intent, Intent::Committed { .. })
    })
    .await
}

#[tokio::test]
async fn a_new_queue_starts_at_its_first_song_that_can_be_played() {
    let mut broken = broken();
    broken
        .play(&[
            "/music/untitled-missing-0.flac",
            "garbage-1",
            "track-2",
            "track-3",
        ])
        .await;

    let state = broken.plays(2).await;

    assert_eq!(state.error, None);
    assert_eq!(
        broken.skips(),
        [
            "Skipped “untitled-missing-0.flac” because it can't be played",
            "Skipped “garbage-1” because it can't be played",
        ]
    );
    assert_eq!(*broken.recorder.recents.lock().expect("lock"), ["track-2"]);
}

#[tokio::test]
async fn an_unmounted_music_folder_stops_the_queue_where_it_is() {
    let disk = tempfile::tempdir().expect("disk");
    let folder = disk.path().to_path_buf();
    let mut broken = broken_with(|settings| {
        settings.library.local_sources =
            vec![config::SavedLocalSource::default_library(vec![folder])];
    });
    let song = |name: &str| disk.path().join(name).to_string_lossy().into_owned();
    let (first, second) = (song("missing-0.flac"), song("missing-1.flac"));

    broken.play(&[&first, &second, "track-2"]).await;
    assert_eq!(broken.fails().await.queue.index, Some(0));
    assert!(broken.skips().is_empty());

    std::fs::write(disk.path().join("other.flac"), b"").expect("mounted again");
    broken.play(&[&first, &second, "track-2"]).await;
    broken.plays(2).await;
    assert_eq!(broken.skips().len(), 2);
}

#[tokio::test]
async fn next_skips_a_missing_song_and_previous_returns_past_it() {
    let broken = broken();
    broken.play(&["long-0", "missing-1", "long-2"]).await;
    broken.plays(0).await;

    broken.command(PlayerCommand::Next).await;
    broken.plays(2).await;

    broken.command(PlayerCommand::Previous).await;
    broken.plays(0).await;
    assert_eq!(
        *broken.attempts.lock().expect("lock"),
        ["long-0", "missing-1", "long-2", "long-0"]
    );
}

#[tokio::test]
async fn a_missing_song_reached_at_the_end_of_another_is_skipped_without_showing_an_error() {
    let mut broken = broken();
    broken.play(&["short-0", "missing-1", "track-2"]).await;
    broken.plays(0).await;

    drive_until(&broken.harness, "the song after the missing one", |state| {
        state.queue.index == Some(2) && matches!(state.intent, Intent::Committed { .. })
    })
    .await;

    assert_eq!(broken.errors(), 0);
    assert_eq!(
        *broken.recorder.recents.lock().expect("lock"),
        ["short-0", "track-2"]
    );
}

#[tokio::test]
async fn a_song_someone_chose_in_the_queue_or_went_back_to_stops_on_its_error() {
    let mut broken = broken();
    broken.play(&["missing-0", "track-1", "track-2"]).await;
    broken.plays(1).await;
    assert_eq!(broken.skips().len(), 1);

    broken.command(PlayerCommand::Previous).await;
    let failed = broken.fails().await;
    assert_eq!(failed.queue.index, Some(0));
    assert_eq!(
        failed.error.map(|error| error.code),
        Some(ErrorCode::NotFound)
    );

    broken
        .harness
        .api
        .queue_edit(QueueEdit::Jump { index: 0 })
        .await
        .expect("jump");
    assert_eq!(broken.fails().await.queue.index, Some(0));
    broken.command(PlayerCommand::Play).await;
    assert_eq!(broken.fails().await.queue.index, Some(0));
    assert!(broken.skips().is_empty());

    broken.command(PlayerCommand::Next).await;
    assert_eq!(broken.plays(1).await.error, None);
}

#[tokio::test]
async fn a_queue_of_only_broken_songs_ends_whatever_repeats() {
    let keys = [
        "missing-0",
        "missing-1",
        "garbage-2",
        "missing-3",
        "missing-4",
    ];
    for (shuffle, loop_mode) in [
        (false, LoopMode::None),
        (false, LoopMode::Queue),
        (false, LoopMode::Track),
        (true, LoopMode::Queue),
        (true, LoopMode::Track),
    ] {
        let mut broken = broken();
        broken.mode(Some(shuffle), loop_mode).await;
        broken.play(&keys).await;
        broken.fails().await;

        let mut attempts = broken.attempts.lock().expect("lock").clone();
        attempts.sort();
        let mut each = keys.map(String::from).to_vec();
        each.sort();
        assert_eq!(attempts, each, "{shuffle} {loop_mode:?}");
        assert_eq!(broken.skips().len(), SKIP_NOTICES);
        assert!(broken.recorder.recents.lock().expect("lock").is_empty());
    }
}

/// The songs of a round already found broken come up again in the next one, ahead of the song that plays.
#[tokio::test]
async fn a_looping_shuffle_finds_the_one_song_that_plays() {
    for _ in 0..8 {
        let broken = broken();
        broken.mode(Some(true), LoopMode::Queue).await;
        broken
            .play(&[
                "track-0",
                "missing-1",
                "missing-2",
                "missing-3",
                "missing-4",
            ])
            .await;
        let first = broken.plays(0).await;
        broken.command(PlayerCommand::Next).await;
        let error = wait_state(
            &broken.harness.api,
            "the song again, or an error",
            |state| {
                state.error.is_some()
                    || (state.intent != first.intent
                        && matches!(state.intent, Intent::Committed { .. }))
            },
        )
        .await
        .error;
        assert_eq!(error, None);
    }
}

#[tokio::test]
async fn an_unreachable_source_stops_the_queue() {
    let mut broken = broken();
    broken.play(&["track-0", "unreachable-1", "track-2"]).await;
    broken.plays(0).await;
    broken.command(PlayerCommand::Next).await;

    let failed = broken.fails().await;

    assert_eq!(failed.queue.index, Some(1));
    assert_eq!(
        failed.error.map(|error| error.code),
        Some(ErrorCode::SourceUnreachable)
    );
    assert!(broken.skips().is_empty());
}

#[tokio::test]
async fn an_output_that_will_not_open_stops_the_queue() {
    let mut broken = broken();
    broken.play(&["long-0", "long-1", "long-2"]).await;
    broken.plays(0).await;
    broken.harness.sink.0.lock().expect("sink lock").refuses = true;
    broken.command(PlayerCommand::Next).await;

    let failed = broken.fails().await;

    assert_eq!(failed.queue.index, Some(1));
    assert_eq!(*broken.attempts.lock().expect("lock"), ["long-0", "long-1"]);
    assert!(broken.skips().is_empty());
}

/// What a source answers about one item skips it; what it answers about the account does not.
#[tokio::test]
async fn an_unavailable_item_is_skipped_and_a_refused_session_stops() {
    let dir = tempfile::tempdir().expect("tempdir");
    let services = PlaybackServices {
        active_source: Some(Arc::new(RadioSource {
            db: db::init(&dir.path().join("source.db")).await.expect("db"),
            source: config::Source::Server("yt".into()),
            stream: Some(ahead::TestStream::Native),
        })),
        ..Default::default()
    };
    let harness = spawn_harness(services, Arc::new(|_| None));
    harness
        .api
        .session
        .set_sources(Arc::new(server::sources::Sources {
            active: config::Source::Server("yt".into()),
            server: Some(config::MusicServer {
                service: config::MusicService::YtMusic,
                ..Default::default()
            }),
            ..Default::default()
        }));

    harness
        .api
        .set_queue(replace(&[
            "ytm-unavailable",
            "ytm-a",
            "ytm-signed-out",
            "ytm-b",
        ]))
        .await
        .expect("set queue");
    playing(&harness, 1).await;
    harness
        .api
        .player_command(PlayerCommand::Next)
        .await
        .expect("next");
    let failed = wait_state(&harness.api, "the refusal", |state| state.error.is_some()).await;

    assert_eq!(failed.queue.index, Some(2));
    assert_eq!(
        failed.error.map(|error| error.code),
        Some(ErrorCode::SourceAuthExpired)
    );
}

#[tokio::test]
async fn next_leaves_a_song_on_repeat_and_previous_returns_to_it() {
    let broken = broken();
    broken.play(&["long-0", "long-1", "long-2"]).await;
    broken.plays(0).await;
    broken.mode(None, LoopMode::Track).await;

    broken.command(PlayerCommand::Next).await;
    let state = broken.plays(1).await;
    assert_eq!(state.queue.loop_mode, LoopMode::Track);
    broken.command(PlayerCommand::Next).await;
    broken.plays(2).await;
    broken.command(PlayerCommand::Next).await;
    broken.plays(0).await;

    for index in [2, 1, 0] {
        broken.command(PlayerCommand::Previous).await;
        broken.plays(index).await;
    }
}

/// Each repeat of the song is no step of its own for Previous to walk back through.
#[tokio::test]
async fn previous_after_a_song_repeated_goes_to_the_one_before_it() {
    let broken = broken();
    broken.play(&["track-0", "short-1"]).await;
    broken.plays(0).await;
    broken.command(PlayerCommand::Next).await;
    let once = broken.plays(1).await;
    broken.mode(None, LoopMode::Track).await;
    let Intent::Committed { token } = once.intent else {
        panic!("{once:?}");
    };
    drive_until(&broken.harness, "the song repeated", |state| {
        matches!(state.intent, Intent::Committed { token: now } if now > token + 3)
            && state.queue.index == Some(1)
    })
    .await;

    broken.command(PlayerCommand::Previous).await;
    broken.plays(0).await;
}

#[tokio::test]
async fn deleted_songs_leave_the_queue_and_the_one_playing_finishes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("music");
    std::fs::create_dir(&root).expect("library");
    let keys: Vec<String> = ["a", "b", "short-c", "d", "e"]
        .map(|name| root.join(name).to_string_lossy().into_owned())
        .to_vec();
    for key in &keys {
        std::fs::write(key, b"audio").expect("a song");
    }
    let database = db::init(&dir.path().join("library.db")).await.expect("db");
    let library: Vec<Track> = keys.iter().map(test_track).collect();
    database
        .upsert_tracks(&config::Source::default(), &library)
        .await
        .expect("tracks");
    let harness = harness_with_provider(
        |settings| {
            settings.library.local_sources =
                vec![config::SavedLocalSource::default_library(vec![root])];
        },
        Arc::new(|track| Some(wav_factory(track.duration.min(6)))),
    );
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    // The playing song is queued a second time, at the end.
    let queue = [refs[0], refs[1], refs[2], refs[3], refs[4], refs[2]];
    harness
        .api
        .set_queue(replace(&queue))
        .await
        .expect("set queue");
    playing(&harness, 0).await;
    for index in 1..3 {
        harness
            .api
            .player_command(PlayerCommand::Next)
            .await
            .expect("next");
        playing(&harness, index).await;
    }

    let mutations =
        crate::MutationService::new(database, harness.api.session.clone(), dir.path().into());
    let deleted = [keys[1].clone(), keys[2].clone(), keys[3].clone()];
    mutations
        .delete_tracks(&deleted, true)
        .await
        .expect("delete");

    let (titles, position) = titles_and_position(&harness.api).await;
    assert_eq!(titles, [refs[0], refs[2], refs[4]]);
    assert_eq!(position, Some(1), "still on the song that plays");
    let state = drive_until(&harness, "the song after the deleted ones", |state| {
        state.queue.index == Some(2) && matches!(state.intent, Intent::Committed { .. })
    })
    .await;
    assert_eq!(state.track.map(|track| track.title), Some(keys[4].clone()));

    harness
        .api
        .session
        .drop_deleted(&config::Source::default(), &deleted);
    harness
        .api
        .player_command(PlayerCommand::Previous)
        .await
        .expect("previous");
    let state = playing(&harness, 0).await;
    assert_eq!(state.track.map(|track| track.title), Some(keys[0].clone()));
}
