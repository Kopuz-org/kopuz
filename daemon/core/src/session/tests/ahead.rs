//! Songs fetched ahead of a mix for plugins that read audio.

use std::sync::Mutex;

use server::stream::stream_buffer::Captured;
use tokio::sync::Notify;

use super::*;
use crate::mix_ahead::MixAhead;
use crate::offline_cache::{Fetch, OfflineCache, PrefetchRequest};

type Pairs = Arc<Mutex<Vec<(String, String)>>>;

/// A library whose transition plugin plans nothing, and records every pair it is asked.
struct AudioLibrary {
    reads_audio: bool,
    asked: Pairs,
}

#[async_trait::async_trait]
impl QueueMaterializer for AudioLibrary {
    async fn materialize(&self, context: &QueueContext) -> Result<Vec<Track>, ApiError> {
        StubLibrary.materialize(context).await
    }

    fn plugin_reads_audio(&self) -> bool {
        self.reads_audio
    }

    async fn plugin_transition(
        &self,
        outgoing: &str,
        incoming: &str,
    ) -> Option<crate::transition::TransitionPlan> {
        self.asked
            .lock()
            .expect("asked")
            .push((outgoing.into(), incoming.into()));
        None
    }
}

/// Answers with a playable song once let through, and records what it was asked for.
struct Download {
    gate: Option<Arc<Notify>>,
    outcome: Result<(), &'static str>,
    asked: Mutex<Vec<String>>,
}

impl Download {
    fn open() -> Arc<Self> {
        Arc::new(Self {
            gate: None,
            outcome: Ok(()),
            asked: Mutex::default(),
        })
    }

    fn gated(gate: &Arc<Notify>) -> Arc<Self> {
        Arc::new(Self {
            gate: Some(gate.clone()),
            outcome: Ok(()),
            asked: Mutex::default(),
        })
    }

    fn failing() -> Arc<Self> {
        Arc::new(Self {
            gate: None,
            outcome: Err("unreachable"),
            asked: Mutex::default(),
        })
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().expect("asked").clone()
    }
}

#[async_trait::async_trait]
impl Fetch for Download {
    async fn fetch(&self, request: &PrefetchRequest) -> Result<Captured, String> {
        self.asked
            .lock()
            .expect("asked")
            .push(request.item_id.clone());
        if let Some(gate) = &self.gate {
            gate.notified().await;
        }
        self.outcome.map_err(str::to_string)?;
        Ok(Captured {
            bytes: wav_bytes(6),
            content_type: Some("audio/wav".into()),
        })
    }
}

struct Ahead {
    harness: Harness,
    asked: Pairs,
    ahead: MixAhead,
    cache: OfflineCache,
    _dir: tempfile::TempDir,
}

/// A session over a source across the internet, whose server tracks can only play from a copy.
async fn ahead_harness(
    reads_audio: bool,
    crossfade_seconds: u8,
    fetcher: Arc<Download>,
    cache_fetcher: Option<Arc<Download>>,
) -> Ahead {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = db::init(&dir.path().join("cache.db")).await.expect("db");
    let mut limits = config::Settings::default();
    limits.library.offline_cache_enabled = cache_fetcher.is_some();
    let cache = OfflineCache::load_with(
        &db,
        dir.path().join("cache"),
        &limits,
        cache_fetcher.unwrap_or_else(Download::failing),
    )
    .await
    .expect("cache");
    let ahead = MixAhead::open_with(dir.path().join("ahead"), fetcher);
    let offline = crate::OfflineIndex::default()
        .with_cache(cache.clone())
        .with_mix_ahead(ahead.clone());

    let asked = Pairs::default();
    let library = AudioLibrary {
        reads_audio,
        asked: asked.clone(),
    };
    let mut services = PlaybackServices {
        offline,
        ..Default::default()
    };
    services.settings.playback.crossfade_seconds = crossfade_seconds;
    services.settings.playback.smart_crossfade = true;
    let provider: FactoryOverride = Arc::new(|track| {
        let remote = matches!(track.id, reader::models::TrackId::Server { .. });
        (!remote).then(|| wav_factory(track.duration.min(6)))
    });
    let sink = FakeSinkHandle::default();
    let player =
        Player::try_with_sink(Box::new(FakeSink(sink.clone()))).expect("headless player starts");
    let engine_events = player.subscribe();
    let session = SessionHandle::spawn_with_factory(Arc::new(library), player, services, provider);
    let harness = Harness {
        api: LocalApi::new(session),
        sink,
        engine_events,
    };
    harness
        .api
        .session
        .set_sources(active_on(config::Source::Server("yt".into())));
    Ahead {
        harness,
        asked,
        ahead,
        cache,
        _dir: dir,
    }
}

async fn until(what: &str, done: impl Fn() -> bool) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

/// Long enough for a task that was going to run to have run.
async fn settle() {
    tokio::time::sleep(Duration::from_millis(200)).await;
}

fn pair(outgoing: &str, incoming: &str) -> (String, String) {
    (outgoing.to_string(), incoming.to_string())
}

async fn play(setup: &Ahead, keys: &[&str]) {
    setup
        .harness
        .api
        .set_queue(replace(keys))
        .await
        .expect("queue");
    wait_state(&setup.harness.api, "playing", |state| {
        state.phase == ApiPhase::Playing
    })
    .await;
}

#[tokio::test]
async fn an_audio_plugin_is_asked_only_once_the_next_song_has_landed() {
    let gate = Arc::new(Notify::new());
    let fetcher = Download::gated(&gate);
    let setup = ahead_harness(true, 1, fetcher.clone(), None).await;

    play(&setup, &["track-0", "ytm-b"]).await;
    until("the download to start", || fetcher.asked() == ["ytm-b"]).await;
    settle().await;
    assert!(setup.asked.lock().expect("asked").is_empty(), "no file yet");

    gate.notify_one();
    until("the pair to be asked", || {
        !setup.asked.lock().expect("asked").is_empty()
    })
    .await;

    assert_eq!(
        *setup.asked.lock().expect("asked"),
        [pair("track-0", "ytm-b")]
    );
    assert!(setup.ahead.path("ytm-b").is_some());
}

#[tokio::test]
async fn without_an_audio_plugin_the_pair_is_asked_at_once_and_nothing_is_fetched() {
    let fetcher = Download::open();
    let setup = ahead_harness(false, 1, fetcher.clone(), None).await;

    play(&setup, &["track-0", "ytm-b"]).await;
    until("the pair to be asked", || {
        !setup.asked.lock().expect("asked").is_empty()
    })
    .await;
    settle().await;

    assert_eq!(
        *setup.asked.lock().expect("asked"),
        [pair("track-0", "ytm-b")]
    );
    assert!(fetcher.asked().is_empty());
}

#[tokio::test]
async fn nothing_is_fetched_without_a_smart_crossfade_window() {
    let fetcher = Download::open();
    let setup = ahead_harness(true, 0, fetcher.clone(), None).await;

    play(&setup, &["track-0", "ytm-b"]).await;
    settle().await;

    assert!(fetcher.asked().is_empty());
    assert!(setup.asked.lock().expect("asked").is_empty());
}

#[tokio::test]
async fn the_offline_cache_fetching_the_song_spares_the_second_download() {
    let fetcher = Download::open();
    let cache_fetcher = Download::open();
    let setup = ahead_harness(true, 1, fetcher.clone(), Some(cache_fetcher.clone())).await;

    play(&setup, &["track-0", "ytm-b"]).await;
    until("the pair to be asked", || {
        !setup.asked.lock().expect("asked").is_empty()
    })
    .await;

    assert_eq!(
        *setup.asked.lock().expect("asked"),
        [pair("track-0", "ytm-b")]
    );
    assert_eq!(cache_fetcher.asked(), ["ytm-b"]);
    assert!(setup.cache.contains("ytm-b"));
    assert!(fetcher.asked().is_empty(), "one download");
}

#[tokio::test]
async fn the_next_song_plays_from_its_copy() {
    let setup = ahead_harness(true, 1, Download::open(), None).await;
    play(&setup, &["track-0", "ytm-b"]).await;
    until("the copy", || setup.ahead.path("ytm-b").is_some()).await;

    setup
        .harness
        .api
        .player_command(PlayerCommand::Next)
        .await
        .expect("next");

    let state = wait_state(&setup.harness.api, "the copy playing", |state| {
        state.phase == ApiPhase::Playing
            && state
                .track
                .as_ref()
                .is_some_and(|track| track.key == "ytm-b")
    })
    .await;
    assert!(state.error.is_none(), "{state:?}");
}

#[tokio::test]
async fn copies_past_the_playing_and_the_next_song_are_deleted() {
    let setup = ahead_harness(true, 1, Download::open(), None).await;
    play(&setup, &["track-0", "ytm-b", "ytm-c", "ytm-d"]).await;
    until("b", || setup.ahead.path("ytm-b").is_some()).await;

    for (next, fetched) in [("ytm-b", "ytm-c"), ("ytm-c", "ytm-d")] {
        setup
            .harness
            .api
            .player_command(PlayerCommand::Next)
            .await
            .expect("next");
        wait_state(&setup.harness.api, next, |state| {
            state.track.as_ref().is_some_and(|track| track.key == next)
        })
        .await;
        until(fetched, || setup.ahead.path(fetched).is_some()).await;
    }

    assert!(setup.ahead.path("ytm-b").is_none(), "played");
    assert!(setup.ahead.path("ytm-c").is_some());
    assert!(setup.ahead.path("ytm-d").is_some());
}

#[tokio::test]
async fn a_failed_download_leaves_the_normal_path() {
    let fetcher = Download::failing();
    let setup = ahead_harness(true, 1, fetcher.clone(), None).await;

    play(&setup, &["track-0", "ytm-b"]).await;
    until("the download to be tried", || fetcher.asked() == ["ytm-b"]).await;
    settle().await;

    assert!(setup.ahead.path("ytm-b").is_none());
    assert!(
        setup.asked.lock().expect("asked").is_empty(),
        "no plan, the crossfade plays"
    );
    assert_eq!(fetcher.asked(), ["ytm-b"], "not tried again");
}
