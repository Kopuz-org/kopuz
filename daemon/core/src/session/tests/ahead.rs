//! Songs fetched ahead of a mix for plugins that read audio.

use std::sync::Mutex;

use server::stream::stream_buffer::Captured;
use tokio::sync::Notify;

use super::*;
use crate::mix_ahead::MixAhead;
use crate::offline_cache::{Fetch, OfflineCache, PrefetchRequest};

type Pairs = Arc<Mutex<Vec<(String, String)>>>;

/// How the fake source streams the playing song.
#[derive(Clone)]
pub(super) enum TestStream {
    /// A direct URL, which the engine downloads in one piece.
    Http(String),
    /// The source's own stream, which keeps no copy (as a range-backed one).
    Native,
}

const SONG_SECONDS: u64 = 6;

/// Shorter than the song says, so the stream stays under the buffer's limit.
const HELD_SECONDS: u64 = 3;

/// Serves a wav on every request. With `hold`, the last bytes wait for a permit.
async fn serve(hold: Option<Arc<tokio::sync::Semaphore>>) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const HELD_BACK: usize = 1024;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let url = format!("http://{}/song", listener.local_addr().expect("addr"));
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let hold = hold.clone();
            tokio::spawn(async move {
                let seconds = match hold {
                    Some(_) => HELD_SECONDS,
                    None => SONG_SECONDS,
                };
                let body = wav_bytes(seconds);
                let mut request = [0u8; 4096];
                let _ = socket.read(&mut request).await;
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let split = match hold {
                    Some(_) => body.len() - HELD_BACK,
                    None => body.len(),
                };
                let _ = socket.write_all(&body[..split]).await;
                let _ = socket.flush().await;
                if let Some(hold) = hold {
                    hold.acquire().await.expect("open").forget();
                }
                let _ = socket.write_all(&body[split..]).await;
            });
        }
    });
    url
}

/// A library whose transition plugin plans nothing, and records every pair
/// it is asked; its first answer asks to be asked again after `again`.
struct AudioLibrary {
    reads_audio: bool,
    asked: Pairs,
    again: Again,
    hold: Hold,
}

type Again = Arc<Mutex<Option<Duration>>>;

/// Held by the plugin's first call until notified.
type Hold = Arc<Mutex<Option<Arc<Notify>>>>;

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
    ) -> crate::transition::TransitionAnswer {
        self.asked
            .lock()
            .expect("asked")
            .push((outgoing.into(), incoming.into()));
        let hold = self.hold.lock().expect("hold").take();
        if let Some(hold) = hold {
            hold.notified().await;
        }
        crate::transition::TransitionAnswer {
            plan: None,
            again: self.again.lock().expect("again").take(),
        }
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
    again: Again,
    hold: Hold,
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
    ahead_harness_with(reads_audio, crossfade_seconds, fetcher, cache_fetcher, None).await
}

/// As [`ahead_harness`], with a source that can stream a song when `stream` says how.
async fn ahead_harness_with(
    reads_audio: bool,
    crossfade_seconds: u8,
    fetcher: Arc<Download>,
    cache_fetcher: Option<Arc<Download>>,
    stream: Option<TestStream>,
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
    let again = Again::default();
    let hold = Hold::default();
    let library = AudioLibrary {
        reads_audio,
        asked: asked.clone(),
        again: again.clone(),
        hold: hold.clone(),
    };
    let mut services = PlaybackServices {
        offline,
        ..Default::default()
    };
    if stream.is_some() {
        services.active_source = Some(Arc::new(RadioSource {
            db: db.clone(),
            source: config::Source::Server("yt".into()),
            stream,
        }));
    }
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
        .set_sources(Arc::new(server::sources::Sources {
            active: config::Source::Server("yt".into()),
            server: Some(config::MusicServer {
                url: "https://music.example.com".into(),
                service: config::MusicService::YtMusic,
                ..Default::default()
            }),
            ..Default::default()
        }));
    Ahead {
        harness,
        asked,
        again,
        hold,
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
async fn an_audio_plugin_is_asked_at_once_and_again_once_the_next_song_has_landed() {
    // At once for what needs no audio (a server's plan), again with the file.
    let gate = Arc::new(Notify::new());
    let fetcher = Download::gated(&gate);
    let setup = ahead_harness(true, 1, fetcher.clone(), None).await;

    play(&setup, &["track-0", "ytm-b"]).await;
    until("the download to start", || fetcher.asked() == ["ytm-b"]).await;
    settle().await;
    assert_eq!(
        *setup.asked.lock().expect("asked"),
        [pair("track-0", "ytm-b")],
        "asked before the file"
    );

    gate.notify_one();
    until("the pair to be asked again", || {
        setup.asked.lock().expect("asked").len() == 2
    })
    .await;
    settle().await;

    assert_eq!(
        *setup.asked.lock().expect("asked"),
        [pair("track-0", "ytm-b"), pair("track-0", "ytm-b")]
    );
    assert!(setup.ahead.path("ytm-b").is_some());
}

#[tokio::test]
async fn a_plugin_that_asks_to_be_asked_again_is() {
    let fetcher = Download::open();
    let setup = ahead_harness(false, 1, fetcher, None).await;
    *setup.again.lock().expect("again") = Some(Duration::from_millis(50));

    play(&setup, &["track-0", "ytm-b"]).await;
    until("the pair to be asked again", || {
        setup.asked.lock().expect("asked").len() == 2
    })
    .await;
    settle().await;

    // The second answer did not ask again, so that was the last.
    assert_eq!(
        *setup.asked.lock().expect("asked"),
        [pair("track-0", "ytm-b"), pair("track-0", "ytm-b")]
    );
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
    until("the pair to be asked with its file", || {
        setup.asked.lock().expect("asked").len() == 2
    })
    .await;

    assert_eq!(
        *setup.asked.lock().expect("asked"),
        [pair("track-0", "ytm-b"), pair("track-0", "ytm-b")]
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
    assert_eq!(
        *setup.asked.lock().expect("asked"),
        [pair("track-0", "ytm-b")],
        "asked once, before the file; none comes, so not again"
    );
    assert_eq!(fetcher.asked(), ["ytm-b"], "not tried again");
}

/// Plays a quarter of the six second song and lets the session see it.
async fn past_a_quarter(setup: &Ahead) {
    const SECOND: usize = 44_100 * 2;
    for _ in 0..3 {
        setup.harness.sink.pull(SECOND);
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

#[tokio::test]
async fn the_first_streamed_song_becomes_a_copy_and_is_not_downloaded_again() {
    let fetcher = Download::open();
    let url = serve(None).await;
    let setup =
        ahead_harness_with(true, 1, fetcher.clone(), None, Some(TestStream::Http(url))).await;

    play(&setup, &["ytm-a", "ytm-b"]).await;
    until("the pair to be asked", || {
        !setup.asked.lock().expect("asked").is_empty()
    })
    .await;
    past_a_quarter(&setup).await;

    // Once at once, once with both files.
    assert_eq!(
        *setup.asked.lock().expect("asked"),
        [pair("ytm-a", "ytm-b"), pair("ytm-a", "ytm-b")]
    );
    assert!(setup.ahead.path("ytm-a").is_some());
    assert_eq!(fetcher.asked(), ["ytm-b"], "A came from its stream");
}

#[tokio::test]
async fn the_offline_cache_keeping_the_streamed_song_asks_the_pair() {
    let fetcher = Download::failing();
    let hold = Arc::new(tokio::sync::Semaphore::new(0));
    let url = serve(Some(hold.clone())).await;
    let setup = ahead_harness_with(
        true,
        1,
        fetcher.clone(),
        Some(Download::open()),
        Some(TestStream::Http(url)),
    )
    .await;
    let kept = Captured {
        bytes: wav_bytes(6),
        content_type: Some("audio/wav".into()),
    };
    setup.cache.store("ytm-b", "yt", kept).await.expect("b");

    setup
        .harness
        .api
        .set_queue(replace(&["ytm-a", "ytm-b"]))
        .await
        .expect("queue");
    settle().await;
    assert!(
        setup.asked.lock().expect("asked").is_empty(),
        "A is not whole"
    );

    // Every request the engine makes for the song.
    hold.add_permits(8);
    until("A to be kept", || setup.cache.contains("ytm-a")).await;
    until("the pair to be asked", || {
        !setup.asked.lock().expect("asked").is_empty()
    })
    .await;
    settle().await;

    // Once with both files; first once at once when A lands after its load.
    let asked = setup.asked.lock().expect("asked").clone();
    assert!(
        matches!(asked.len(), 1 | 2) && asked.iter().all(|it| *it == pair("ytm-a", "ytm-b")),
        "{asked:?}"
    );
    assert!(fetcher.asked().is_empty(), "the cache kept it");
}

#[tokio::test]
async fn without_an_audio_plugin_the_streamed_song_is_not_kept() {
    let fetcher = Download::open();
    let url = serve(None).await;
    let setup =
        ahead_harness_with(false, 1, fetcher.clone(), None, Some(TestStream::Http(url))).await;

    play(&setup, &["ytm-a", "ytm-b"]).await;
    past_a_quarter(&setup).await;

    assert!(setup.ahead.path("ytm-a").is_none());
    assert!(fetcher.asked().is_empty());
}

#[tokio::test]
async fn a_stream_without_a_copy_is_fetched_only_after_the_next_song_has_its_file() {
    let gate = Arc::new(Notify::new());
    let fetcher = Download::gated(&gate);
    let setup = ahead_harness_with(true, 1, fetcher.clone(), None, Some(TestStream::Native)).await;

    play(&setup, &["ytm-a", "ytm-b"]).await;
    past_a_quarter(&setup).await;
    assert_eq!(fetcher.asked(), ["ytm-b"], "the next song has priority");

    gate.notify_one();
    until("b's copy", || setup.ahead.path("ytm-b").is_some()).await;
    gate.notify_one();
    until("the pair to be asked", || {
        !setup.asked.lock().expect("asked").is_empty()
    })
    .await;

    assert_eq!(fetcher.asked(), ["ytm-b", "ytm-a"]);
    assert_eq!(
        *setup.asked.lock().expect("asked"),
        [pair("ytm-a", "ytm-b")]
    );
}

#[tokio::test]
async fn an_ask_again_during_a_call_is_asked_once_it_answers() {
    let hold = Arc::new(Notify::new());
    let setup = ahead_harness(false, 1, Download::open(), None).await;
    *setup.hold.lock().expect("hold") = Some(hold.clone());

    play(&setup, &["track-0", "ytm-b"]).await;
    until("the first ask", || {
        setup.asked.lock().expect("asked").len() == 1
    })
    .await;
    let _ = setup
        .harness
        .api
        .session
        .cmd_tx
        .send(SessionCmd::MixAskAgain {
            pair: pair("track-0", "ytm-b"),
        });
    settle().await;
    hold.notify_one();

    until("the pair to be asked again", || {
        setup.asked.lock().expect("asked").len() == 2
    })
    .await;
}

#[tokio::test]
async fn a_plugin_change_asks_the_pair_again() {
    let setup = ahead_harness(false, 1, Download::open(), None).await;

    play(&setup, &["track-0", "ytm-b"]).await;
    until("the first ask", || {
        setup.asked.lock().expect("asked").len() == 1
    })
    .await;
    settle().await;
    setup.harness.api.session.invalidate(api::Table::Plugins);

    until("the pair to be asked again", || {
        setup.asked.lock().expect("asked").len() == 2
    })
    .await;
}
