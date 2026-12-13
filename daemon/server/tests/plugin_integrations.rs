//! Integration plugins, run end to end: an example component, loaded by the
//! plugin host from the answers to its fields, reaching a fake server on a
//! local port through the address the person typed.

use std::sync::{Arc, Mutex};

use plugin_host::manifest::Manifest;
use plugin_host::{Code, Integration, Origin, Plugin, Setpoint, wit};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Answers every request with `status` and keeps what it was sent.
struct Hook {
    url: String,
    received: Arc<Mutex<Vec<String>>>,
}

impl Hook {
    async fn start(status: u16) -> Self {
        Self::answering(status, "").await
    }

    /// Answers every request with `status` and `body`.
    async fn answering(status: u16, body: &'static str) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address");
        let received = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&received);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let request = read_request(&mut stream).await;
                kept.lock().unwrap().push(request);
                let reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes()).await;
            }
        });
        Self {
            url: format!("http://{address}/hook"),
            received,
        }
    }

    fn received(&self) -> Vec<String> {
        self.received.lock().unwrap().clone()
    }
}

/// The head and the body its `content-length` names.
async fn read_request(stream: &mut tokio::net::TcpStream) -> String {
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        let read = stream.read(&mut buffer).await.unwrap_or(0);
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..read]);
        let text = String::from_utf8_lossy(&bytes);
        if let Some(end) = text.find("\r\n\r\n") {
            let length = text[..end]
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())?
                })
                .unwrap_or(0);
            if bytes.len() >= end + 4 + length {
                break;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn webhook() -> Arc<Plugin> {
    let bundled = bundled_plugins::examples()
        .iter()
        .find(|example| example.manifest.contains("id = \"webhook\""))
        .expect("the webhook example is built with the examples feature");
    let manifest = Manifest::parse(bundled.manifest).expect("its manifest");
    let wasm = bundled.wasm.expect("it is a component");
    Arc::new(Plugin::new(
        manifest,
        Code::Wasm(std::borrow::Cow::Borrowed(wasm)),
        Origin::Installed,
    ))
}

fn answers(url: &str, token: &str) -> Vec<(String, String)> {
    vec![
        ("url".to_string(), url.to_string()),
        ("token".to_string(), token.to_string()),
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn an_integration_opens_with_its_answers_and_reaches_the_address_typed() {
    let hook = Hook::start(200).await;
    let integration = Integration::new(webhook(), answers(&hook.url, "hunter2"));

    let checked = integration.validate().await.expect("the plugin ran");
    assert!(checked.is_ok(), "{checked:?}");

    let received = hook.received();
    assert_eq!(received.len(), 1, "{received:?}");
    let request = &received[0];
    assert!(request.starts_with("POST /hook "), "{request}");
    assert!(
        request
            .to_ascii_lowercase()
            .contains("authorization: bearer hunter2"),
        "{request}"
    );
    assert!(request.ends_with(r#"{"event":"hello"}"#), "{request}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_address_that_refuses_fails_the_check() {
    let hook = Hook::start(500).await;
    let integration = Integration::new(webhook(), answers(&hook.url, ""));

    let checked = integration.validate().await.expect("the plugin ran");
    assert!(
        matches!(&checked, Err(wit::SourceError::Backend(message)) if message.contains("500")),
        "{checked:?}"
    );
    assert!(
        !hook.received()[0]
            .to_ascii_lowercase()
            .contains("authorization:"),
        "an empty token sends none"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_integration_stays_closed() {
    let hook = Hook::start(200).await;
    let integration = Integration::new(webhook(), answers(&hook.url, ""));
    for _ in 0..3 {
        assert!(integration.validate().await.expect("ran").is_ok());
    }
    integration.close().await;
    assert!(integration.is_closed());
    assert!(
        integration.validate().await.is_err(),
        "a call after closing opens nothing"
    );
    assert_eq!(hook.received().len(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_dropped_midway_leaves_no_half_run_instance_behind() {
    // The first request is never answered; every later one is.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let url = format!("http://{}/hook", listener.local_addr().expect("address"));
    let arrived = Arc::new(tokio::sync::Notify::new());
    let told = Arc::clone(&arrived);
    tokio::spawn(async move {
        let mut first = true;
        let mut held = Vec::new();
        while let Ok((mut stream, _)) = listener.accept().await {
            read_request(&mut stream).await;
            if std::mem::take(&mut first) {
                held.push(stream);
                told.notify_one();
                continue;
            }
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
        }
    });
    let integration = Integration::new(webhook(), answers(&url, ""));
    // Given up on only once the plugin is inside its call, waiting on the address.
    tokio::select! {
        _ = integration.validate() => panic!("the first check should hang"),
        () = arrived.notified() => {}
    }
    let again = integration.validate().await.expect("the plugin ran");
    assert!(again.is_ok(), "a fresh instance answers: {again:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_listening_integration_is_told_what_plays() {
    let hook = Hook::start(200).await;
    let integration = Integration::new(webhook(), answers(&hook.url, ""));
    let started = wit::PlaybackEvent::Started(wit::Started {
        track: wit::NowPlaying {
            key: "subsonic:tr-1".into(),
            title: "Blue in Green".into(),
            artist: "Miles Davis".into(),
            album: "Kind of Blue".into(),
            duration_ms: Some(337_000),
            musicbrainz_recording_id: None,
            musicbrainz_release_id: None,
        },
        position_ms: 0,
    });
    integration.on_playback(&started).await.expect("told");
    integration
        .on_playback(&wit::PlaybackEvent::Paused(12_000))
        .await
        .expect("told");
    integration
        .on_playback(&wit::PlaybackEvent::Stopped)
        .await
        .expect("told");

    let bodies: Vec<serde_json::Value> = hook
        .received()
        .iter()
        .map(|request| {
            let body = request.split("\r\n\r\n").nth(1).unwrap_or_default();
            serde_json::from_str(body).expect("a JSON body")
        })
        .collect();
    assert_eq!(bodies.len(), 3, "{bodies:?}");
    assert_eq!(bodies[0]["event"], "started");
    assert_eq!(bodies[0]["track"]["key"], "subsonic:tr-1");
    assert_eq!(bodies[0]["track"]["title"], "Blue in Green");
    assert_eq!(
        bodies[1],
        serde_json::json!({ "event": "paused", "position_ms": 12000 })
    );
    assert_eq!(bodies[2], serde_json::json!({ "event": "stopped" }));
}

fn frame(level: f32, beat: bool) -> wit::AudioFrame {
    wit::AudioFrame {
        level,
        peak: level,
        low: level,
        mid: level,
        high: level,
        onset: if beat { level } else { 0.0 },
        beat,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_integration_hears_the_beats_it_asked_for() {
    let hook = Hook::start(200).await;
    let mut settings = answers(&hook.url, "");
    let quiet = Integration::new(webhook(), settings.clone());
    quiet
        .on_audio(&[frame(0.4, true), frame(0.1, false)])
        .await
        .expect("told");
    assert!(hook.received().is_empty(), "beats are off unless asked for");

    settings.push(("beats".to_string(), "true".to_string()));
    let beating = Integration::new(webhook(), settings);
    beating
        .on_audio(&[frame(0.1, false), frame(0.5, true), frame(0.2, false)])
        .await
        .expect("told");
    let received = hook.received();
    assert_eq!(received.len(), 1, "only the beat is posted: {received:?}");
    let body = received[0].split("\r\n\r\n").nth(1).unwrap_or_default();
    let beat: serde_json::Value = serde_json::from_str(body).expect("JSON");
    assert_eq!(beat["event"], "beat");
    assert_eq!(beat["level"], 0.5);
}

/// What reached "kopuz" through the bridge, in order.
#[derive(Default)]
struct FakeKopuz {
    seen: Mutex<Vec<String>>,
}

impl plugin_host::Bridge for FakeKopuz {
    fn control(&self, command: wit::playback::Command) -> plugin_host::Answer<()> {
        self.seen.lock().unwrap().push(format!("{command:?}"));
        Box::pin(async { Ok(()) })
    }

    fn queue(&self, keys: Vec<String>, mode: wit::playback::QueueMode) -> plugin_host::Answer<()> {
        self.seen
            .lock()
            .unwrap()
            .push(format!("queue {mode:?} {keys:?}"));
        Box::pin(async { Ok(()) })
    }

    fn search(&self, query: String, limit: u32) -> plugin_host::Answer<Vec<wit::library::Track>> {
        self.seen
            .lock()
            .unwrap()
            .push(format!("search {query} {limit}"));
        let found = ["blue-1", "blue-2"].map(library_track).to_vec();
        Box::pin(async move { Ok(found) })
    }

    fn tracks(&self, keys: Vec<String>) -> plugin_host::Answer<Vec<wit::library::Track>> {
        let found = keys
            .iter()
            .map(|key| wit::library::Track {
                artist: "Miles Davis".into(),
                ..library_track(key)
            })
            .collect();
        Box::pin(async move { Ok(found) })
    }

    fn album_tracks(&self, album: String) -> plugin_host::Answer<Vec<wit::library::Track>> {
        let own = vec![wit::library::Track {
            artist: "Miles Davis".into(),
            ..library_track(&format!("{album}-1"))
        }];
        Box::pin(async move { Ok(own) })
    }

    fn artist_tracks(&self, artist: String) -> plugin_host::Answer<Vec<wit::library::Track>> {
        let found = vec![wit::library::Track {
            artist: "Miles Davis".into(),
            ..library_track(&format!("{artist}-1"))
        }];
        Box::pin(async move { Ok(found) })
    }

    fn tracks_page(&self, _: u32, _: u32) -> plugin_host::Answer<wit::library::TrackPage> {
        Box::pin(async {
            Ok(wit::library::TrackPage {
                total: 0,
                tracks: Vec::new(),
            })
        })
    }

    fn playlists(&self) -> plugin_host::Answer<Vec<wit::library::Playlist>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn favorites(&self) -> plugin_host::Answer<Vec<String>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn tempos(&self, keys: Vec<String>) -> plugin_host::Answer<Vec<Option<f32>>> {
        Box::pin(async move { Ok(vec![None; keys.len()]) })
    }

    fn excerpt(
        &self,
        _: String,
        _: wit::audio::End,
        _: f32,
    ) -> plugin_host::Answer<wit::audio::Clip> {
        Box::pin(async { Err("no audio here".to_string()) })
    }

    fn store_get(&self, _: String, _: String) -> plugin_host::Answer<Option<Vec<u8>>> {
        Box::pin(async { Ok(None) })
    }

    fn store_put(&self, _: String, _: String, _: Vec<u8>) -> plugin_host::Answer<()> {
        Box::pin(async { Ok(()) })
    }

    fn store_remove(&self, _: String, _: String) -> plugin_host::Answer<()> {
        Box::pin(async { Ok(()) })
    }

    fn store_trim(&self, _: String, _: u32) -> plugin_host::Answer<()> {
        Box::pin(async { Ok(()) })
    }
}

fn library_track(key: &str) -> wit::library::Track {
    wit::library::Track {
        key: key.to_string(),
        title: key.to_string(),
        artist: String::new(),
        album: String::new(),
        album_id: String::new(),
        duration_ms: None,
        track_number: None,
        disc_number: None,
        musicbrainz_recording_id: None,
        musicbrainz_release_id: None,
    }
}

/// The remote example, without the manifest lines in `dropped`.
fn remote(dropped: &[&str]) -> Arc<Plugin> {
    let bundled = bundled_plugins::examples()
        .iter()
        .find(|example| example.manifest.contains("id = \"remote\""))
        .expect("the remote example is built with the examples feature");
    let text = dropped
        .iter()
        .fold(bundled.manifest.to_string(), |text, line| {
            text.replace(line, "")
        });
    let manifest = Manifest::parse(&text).expect("its manifest");
    Arc::new(Plugin::new(
        manifest,
        Code::Wasm(std::borrow::Cow::Borrowed(
            bundled.wasm.expect("a component"),
        )),
        Origin::Installed,
    ))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_allowed_to_steer_playback_does_on_its_tick() {
    let orders = Hook::answering(
        200,
        "next\nvolume 50\nplay key one\nqueue key two\nvolume nan\n",
    )
    .await;
    let kopuz = Arc::new(FakeKopuz::default());
    let integration = Integration::new(remote(&[]), vec![("url".into(), orders.url.clone())])
        .with_bridge(kopuz.clone());
    integration.on_tick().await.expect("ticked");
    assert_eq!(
        *kopuz.seen.lock().unwrap(),
        [
            "Command::Next".to_string(),
            "Command::Volume(0.5)".to_string(),
            r#"queue QueueMode::Replace ["key one"]"#.to_string(),
            r#"queue QueueMode::Append ["key two"]"#.to_string(),
        ],
        "a volume that is not a number never reaches kopuz"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_that_did_not_ask_is_refused_playback() {
    let orders = Hook::answering(200, "next\n").await;
    let kopuz = Arc::new(FakeKopuz::default());
    let integration = Integration::new(
        remote(&["playback = \"control\"\n"]),
        vec![("url".into(), orders.url.clone())],
    )
    .with_bridge(kopuz.clone());
    integration.on_tick().await.expect("ticked");
    assert_eq!(orders.received().len(), 1, "it asked its address");
    assert!(
        kopuz.seen.lock().unwrap().is_empty(),
        "nothing reached kopuz"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_allowed_to_read_the_library_finds_and_plays() {
    let orders = Hook::answering(200, "find blue\n").await;
    let kopuz = Arc::new(FakeKopuz::default());
    let integration = Integration::new(remote(&[]), vec![("url".into(), orders.url.clone())])
        .with_bridge(kopuz.clone());
    integration.on_tick().await.expect("ticked");
    assert_eq!(
        *kopuz.seen.lock().unwrap(),
        [
            "search blue 50".to_string(),
            r#"queue QueueMode::Replace ["blue-1", "blue-2"]"#.to_string(),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_that_did_not_ask_is_refused_the_library() {
    let orders = Hook::answering(200, "find blue\n").await;
    let kopuz = Arc::new(FakeKopuz::default());
    let integration = Integration::new(
        remote(&["library = \"read\"\n"]),
        vec![("url".into(), orders.url.clone())],
    )
    .with_bridge(kopuz.clone());
    integration.on_tick().await.expect("ticked");
    assert!(
        kopuz.seen.lock().unwrap().is_empty(),
        "nothing was searched, so nothing was queued"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_action_runs_with_what_the_person_typed_or_picked() {
    let orders = Hook::answering(200, "").await;
    let kopuz = Arc::new(FakeKopuz::default());
    let integration = Integration::new(remote(&[]), vec![("url".into(), orders.url.clone())])
        .with_bridge(kopuz.clone());

    let found = integration
        .run_action("find", &wit::ActionTarget::None, Some("blue"))
        .await
        .expect("ran");
    assert_eq!(
        found,
        Ok(Some("Playing what the library has for blue".into()))
    );

    let more = integration
        .run_action(
            "more-by-artist",
            &wit::ActionTarget::Tracks(vec!["kind-of-blue-1".into()]),
            None,
        )
        .await
        .expect("ran");
    assert_eq!(more, Ok(Some("Playing more by Miles Davis".into())));
    assert_eq!(
        *kopuz.seen.lock().unwrap(),
        [
            "search blue 50".to_string(),
            r#"queue QueueMode::Replace ["blue-1", "blue-2"]"#.to_string(),
            "search Miles Davis 50".to_string(),
            r#"queue QueueMode::Replace ["blue-1", "blue-2"]"#.to_string(),
        ]
    );

    let blank = integration
        .run_action("find", &wit::ActionTarget::None, Some("  "))
        .await
        .expect("ran");
    assert_eq!(blank, Err("type something to search for".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_panel_draws_blocks_for_an_album_an_artist_or_the_track_playing() {
    let orders = Hook::answering(200, "").await;
    let kopuz = Arc::new(FakeKopuz::default());
    let integration = Integration::new(remote(&[]), vec![("url".into(), orders.url.clone())])
        .with_bridge(kopuz.clone());
    let expected = vec![
        wit::Block::Text("What else the library has by Miles Davis".into()),
        wit::Block::Tracks(vec!["blue-1".into(), "blue-2".into()]),
        wit::Block::Action(wit::PanelAction {
            label: "Play everything by them".into(),
            action: "more-by-artist".into(),
        }),
    ];
    let album = integration
        .render_panel(
            "more-by-artist",
            &wit::PanelTarget::Album("kind-of-blue".into()),
        )
        .await
        .expect("ran");
    assert_eq!(album, Ok(expected.clone()));
    let artist = integration
        .render_panel(
            "more-by-artist",
            &wit::PanelTarget::Artist("an-artist-key".into()),
        )
        .await
        .expect("ran");
    assert_eq!(
        artist,
        Ok(expected),
        "an artist key is read through the library"
    );
    let playing = integration
        .render_panel("more-by-artist", &wit::PanelTarget::Track("blue-1".into()))
        .await
        .expect("ran");
    assert_eq!(
        playing,
        Ok(vec![
            wit::Block::Text("What else the library has by Miles Davis".into()),
            wit::Block::Tracks(vec!["blue-2".into()]),
            wit::Block::Action(wit::PanelAction {
                label: "Play everything by them".into(),
                action: "more-by-artist".into(),
            }),
        ]),
        "the track playing is left out of its own tab"
    );
    let missing = integration
        .render_panel("lyrics", &wit::PanelTarget::Artist("Miles Davis".into()))
        .await
        .expect("ran");
    assert!(missing.is_err());
}

fn lyrics_server() -> Arc<Plugin> {
    let bundled = bundled_plugins::examples()
        .iter()
        .find(|example| example.manifest.contains("id = \"lyrics-server\""))
        .expect("the lyrics server example is built with the examples feature");
    let manifest = Manifest::parse(bundled.manifest).expect("its manifest");
    assert!(
        manifest
            .integration
            .as_ref()
            .is_some_and(|integration| integration.provides(plugin_host::manifest::Provide::Lyrics))
    );
    Arc::new(Plugin::new(
        manifest,
        Code::Wasm(std::borrow::Cow::Borrowed(
            bundled.wasm.expect("a component"),
        )),
        Origin::Installed,
    ))
}

fn asked() -> wit::Song {
    wit::Song {
        key: "blue-1".into(),
        title: "So What".into(),
        artist: "Miles Davis".into(),
        album: "Kind of Blue".into(),
        duration_ms: Some(562_000),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lyrics_plugin_answers_with_lrc_plain_words_or_nothing() {
    let synced = Hook::answering(200, "[00:01.00]So what\n[00:03.00]Next line\n").await;
    let integration = Integration::new(lyrics_server(), vec![("url".into(), synced.url.clone())]);
    let found = integration.lyrics(&asked()).await.expect("ran");
    assert!(
        matches!(&found, Ok(Some(wit::FoundLyrics::Lrc(text))) if text.starts_with("[00:01.00]")),
        "{found:?}"
    );
    let request = synced.received().join("\n");
    assert!(request.contains("artist=Miles+Davis"), "{request}");
    assert!(request.contains("title=So+What"), "{request}");
    assert!(request.contains("duration=562"), "{request}");

    let plain = Hook::answering(200, "So what\nNext line").await;
    let integration = Integration::new(lyrics_server(), vec![("url".into(), plain.url.clone())]);
    assert_eq!(
        integration.lyrics(&asked()).await.expect("ran"),
        Ok(Some(wit::FoundLyrics::Plain("So what\nNext line".into())))
    );

    let missing = Hook::start(404).await;
    let integration = Integration::new(lyrics_server(), vec![("url".into(), missing.url.clone())]);
    assert_eq!(integration.lyrics(&asked()).await.expect("ran"), Ok(None));

    let broken = Hook::start(500).await;
    let integration = Integration::new(lyrics_server(), vec![("url".into(), broken.url.clone())]);
    assert!(integration.lyrics(&asked()).await.expect("ran").is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_radio_plugin_picks_from_the_library_and_leaves_out_the_queue() {
    let orders = Hook::answering(200, "").await;
    let kopuz = Arc::new(FakeKopuz::default());
    let integration = Integration::new(remote(&[]), vec![("url".into(), orders.url.clone())])
        .with_bridge(kopuz.clone());
    let seed = wit::Song {
        key: "blue-1".into(),
        title: "So What".into(),
        artist: "Miles Davis".into(),
        album: "Kind of Blue".into(),
        duration_ms: None,
    };
    assert_eq!(
        integration.radio(&seed, &[]).await.expect("ran"),
        Ok(vec!["blue-2".to_string()]),
        "the seed itself is left out"
    );
    assert_eq!(
        integration
            .radio(&seed, &["blue-2".to_string()])
            .await
            .expect("ran"),
        Ok(Vec::new()),
        "nothing new: an empty answer lets kopuz's own radio go on"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transition_plugin_plans_between_albums_and_leaves_one_album_alone() {
    let orders = Hook::answering(200, "").await;
    let integration = Integration::new(remote(&[]), vec![("url".into(), orders.url.clone())]);
    let song = |key: &str, album: &str| wit::Song {
        key: key.into(),
        title: key.into(),
        artist: "Miles Davis".into(),
        album: album.into(),
        duration_ms: Some(200_000),
    };
    let plan = integration
        .transition(&song("a", "Kind of Blue"), &song("b", "Sketches of Spain"))
        .await
        .expect("ran")
        .expect("answered")
        .plan
        .expect("a plan between albums");
    assert_eq!(
        plugin_host::transition::check(&plan),
        Ok(()),
        "the host takes it whole"
    );
    assert_eq!(plan.start, 192.0, "it ends with the outgoing track");
    assert_eq!(plan.outgoing.volume.first(), Some(&1.0));
    assert_eq!(plan.incoming.volume.first(), Some(&0.0));
    assert!(plan.incoming.bass_db[0] < 0.0, "the incoming bass waits");
    assert_eq!(plan.incoming.bass_db.last(), Some(&0.0));

    let same = integration
        .transition(&song("a", "Kind of Blue"), &song("c", "Kind of Blue"))
        .await
        .expect("ran");
    assert_eq!(
        same.map(|answer| answer.plan),
        Ok(None),
        "an album's tracks run into each other as they are"
    );
}

fn controls(sections: &[wit::Section]) -> &[wit::Control] {
    assert_eq!(sections.len(), 1, "{sections:?}");
    &sections[0].controls
}

fn control<'a>(sections: &'a [wit::Section], key: &str) -> &'a wit::Control {
    controls(sections)
        .iter()
        .find(|control| control.key == key)
        .unwrap_or_else(|| panic!("no control {key}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_panel_shows_the_last_post_and_takes_what_the_person_does() {
    let hook = Hook::start(200).await;
    let integration = Integration::new(webhook(), answers(&hook.url, ""));

    let shown = integration.panel().await.expect("ran");
    assert_eq!(control(&shown, "last").text, "none yet");
    assert!(matches!(
        control(&shown, "last").kind,
        wit::ControlKind::Status
    ));
    assert!(matches!(
        control(&shown, "paused").kind,
        wit::ControlKind::Toggle
    ));

    // A button reaches the plugin, which posts and then reports it.
    let acted = integration.act("", "test", 0.0, "").await.expect("ran");
    assert!(acted.is_ok(), "{acted:?}");
    assert_eq!(hook.received().len(), 1);
    assert_eq!(
        control(&integration.panel().await.expect("ran"), "last").text,
        "ok"
    );

    // A toggle changes what the plugin does.
    integration
        .act("", "paused", 1.0, "")
        .await
        .expect("ran")
        .expect("accepted");
    assert_eq!(
        control(&integration.panel().await.expect("ran"), "paused").value,
        1.0
    );
    integration
        .on_playback(&wit::PlaybackEvent::Stopped)
        .await
        .expect("told");
    assert_eq!(hook.received().len(), 1, "held back while paused");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_post_shows_in_the_panel_and_an_act_error_comes_back() {
    let hook = Hook::start(500).await;
    let integration = Integration::new(webhook(), answers(&hook.url, ""));

    let acted = integration.act("", "test", 0.0, "").await.expect("ran");
    assert!(
        matches!(&acted, Err(wit::SourceError::Backend(message)) if message.contains("500")),
        "{acted:?}"
    );
    assert_eq!(
        control(&integration.panel().await.expect("ran"), "last").text,
        "failed"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn remembered_controls_are_put_back_each_time_the_instance_opens() {
    let hook = Hook::start(200).await;
    let setpoints = || {
        vec![
            Setpoint {
                section: String::new(),
                control: "paused".into(),
                value: 1.0,
                text: String::new(),
            },
            // A control the plugin does not know is accepted and ignored.
            Setpoint {
                section: "gone".into(),
                control: "volume".into(),
                value: 0.3,
                text: String::new(),
            },
        ]
    };
    let first = Integration::new(webhook(), answers(&hook.url, ""));
    first.restore(setpoints());
    assert_eq!(
        control(&first.panel().await.expect("ran"), "paused").value,
        1.0
    );

    first
        .act("", "paused", 0.0, "")
        .await
        .expect("ran")
        .expect("accepted");
    assert_eq!(
        control(&first.panel().await.expect("ran"), "paused").value,
        0.0
    );
    first.close().await;

    // A closed copy stays closed; the host opens a fresh one with what it stored.
    let second = Integration::new(webhook(), answers(&hook.url, ""));
    second.restore(setpoints());
    assert_eq!(
        control(&second.panel().await.expect("ran"), "paused").value,
        1.0,
        "the stored value wins over a fresh instance"
    );
}
