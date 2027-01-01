use futures_util::StreamExt;
use std::fs;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::process::{Child, Command};
use std::time::Duration;

use serde_json::{Value, json};

use super::*;

struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn silence() -> Vec<u8> {
    // Five seconds of mono PCM. No audio from a test should reach the speakers.
    let bytes = 5 * 8000 * 2u32;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(8000u32.to_le_bytes());
    wav.extend(16000u32.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend(bytes.to_le_bytes());
    wav.resize(44 + bytes as usize, 0);
    wav
}

fn request(base: &url::Url, route: &str, body: Value, status: u16) -> Value {
    let mut stream = TcpStream::connect(("127.0.0.1", base.port().unwrap())).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let body = body.to_string();
    write!(stream, "POST {}/{route} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", base.path(), body.len()).unwrap();
    stream.shutdown(Shutdown::Write).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let (headers, data) = response.split_once("\r\n\r\n").unwrap();
    assert!(
        headers.starts_with(&format!("HTTP/1.1 {status} ")),
        "{route}: {response}"
    );
    serde_json::from_str(data).unwrap()
}

fn get_request(base: &url::Url, route: &str, status: u16) -> Value {
    let mut stream = TcpStream::connect(("127.0.0.1", base.port().unwrap())).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(
        stream,
        "GET {}/{route} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        base.path()
    )
    .unwrap();
    stream.shutdown(Shutdown::Write).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let (headers, data) = response.split_once("\r\n\r\n").unwrap();
    assert!(
        headers.starts_with(&format!("HTTP/1.1 {status} ")),
        "{route}: {response}"
    );
    serde_json::from_str(data).unwrap()
}

fn eventually(mut read: impl FnMut() -> Value, ready: impl Fn(&Value) -> bool) {
    for _ in 0..100 {
        let reply = read();
        if ready(&reply) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("Unexpected state: {}", read());
}

#[test]
#[ignore = "set KOPUZ_TEST_DAEMON to the kopuzd binary and run with --ignored"]
fn bridge_round_trip() {
    let binary = std::env::var_os("KOPUZ_TEST_DAEMON").unwrap();
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let socket = dir.join("s");
    let music = dir.join("fixtures");
    fs::create_dir(&music).unwrap();
    fs::write(music.join("Orchid.wav"), silence()).unwrap();
    fs::write(music.join("Tulip.wav"), silence()).unwrap();

    let mut cmd = Command::new(binary);
    cmd.env_clear()
        .env("HOME", dir)
        .env("XDG_CONFIG_HOME", dir)
        .env("XDG_CACHE_HOME", dir)
        .env("XDG_DATA_HOME", dir)
        .env("KOPUZ_DB_PATH", dir.join("test.db"))
        .env("KOPUZ_CONFIG_PATH", dir.join("settings.toml"))
        .arg("--socket")
        .arg(&socket);
    // Keep audio server discovery intact on PipeWire/PulseAudio desktops while isolating state.
    for key in [
        "XDG_RUNTIME_DIR",
        "PIPEWIRE_RUNTIME_DIR",
        "PULSE_SERVER",
        "ALSA_PLUGIN_DIR",
    ] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    let mut daemon = Daemon(cmd.spawn().unwrap());
    for _ in 0..200 {
        if socket.exists() {
            break;
        }
        assert!(daemon.0.try_wait().unwrap().is_none());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(socket.exists());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _guard = runtime.enter();
    let lazy_channel = channel(socket.clone());
    drop(_guard);
    static BRIDGE: OnceLock<Link> = OnceLock::new();
    let link = BRIDGE.get_or_init(|| Link {
        channel: lazy_channel,
        address: client::Address::Socket(socket),
        managed: false,
        runtime,
        service: service(),
    });
    let base =
        url::Url::parse(&link.runtime.block_on(crate::server::start(link)).unwrap()).unwrap();
    let call = |method: &str, body: Value| request(&base, &format!("call/{method}"), body, 200);
    let error = request(&base, "call/GetTracks", json!({"page":{"lmit":2}}), 500);
    assert_eq!(error["code"], 3);
    assert!(error["message"].as_str().unwrap().contains("lmit"));
    let error = request(
        &base,
        "call/SelectSource",
        json!({"id":"missing-source"}),
        500,
    );
    assert!(error["code"].as_i64().unwrap() > 0);
    assert!(!error["message"].as_str().unwrap().is_empty());
    let inspect = request(
        &base,
        "inspect-upload",
        json!([music.join("Orchid.wav")]),
        200,
    );
    assert_eq!(inspect["files"][0]["bytes"], silence().len());
    assert_eq!(request(&base, "upload", json!({}), 500)["code"], 3);
    assert_eq!(get_request(&base, "video", 500)["code"], 3);
    assert_eq!(get_request(&base, "art", 404), json!({}));

    let sources = call("GetSources", json!({}));
    let active = sources["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["active"] == true)
        .unwrap();
    call(
        "SetSourceSettings",
        json!({"id":active["id"], "values":[{"key":"directories","value":json!([music]).to_string()}]}),
    );
    let second = call(
        "UpsertSource",
        json!({"service":"folders","name":"Garden","values":[{"key":"directories","value":json!([music]).to_string()}]}),
    );
    assert_ne!(second["id"], active["id"]);
    call("SelectSource", json!({"id":second["id"]}));
    assert!(
        call("GetSources", json!({}))["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["id"] == second["id"] && s["active"] == true)
    );
    call("StartJob", json!({"kind":"JOB_KIND_SCAN"}));
    let mut page = Value::Null;
    for _ in 0..100 {
        page = call("GetTracks", json!({"page":{"limit":2}}));
        if page["total"] == 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(page["total"], 2);
    let keys: Vec<_> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["key"].clone())
        .collect();
    let hits = call("Search", json!({"query":"Orchid"}));
    assert_eq!(hits["tracks"].as_array().unwrap().len(), 1);
    assert!(keys.contains(&hits["tracks"][0]["key"]));

    call("SetFavorite", json!({"key":keys[0],"favorite":true}));
    let favorites = || call("GetFavorites", json!({}))["refs"].clone();
    assert_eq!(favorites().as_array().unwrap().len(), 1);
    call("SetFavorite", json!({"key":keys[0],"favorite":false}));
    assert_eq!(favorites(), json!([]));

    let playlist = call("CreatePlaylist", json!({"name":"Flowers","keys":[keys[0]]}));
    let id = &playlist["id"];
    call("AddPlaylistTracks", json!({"id":id,"keys":[keys[1]]}));
    let saved = || {
        call("GetPlaylists", json!({}))["playlists"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == *id)
            .cloned()
    };
    assert_eq!(saved().unwrap()["trackKeys"], json!(keys));
    call("ReorderPlaylist", json!({"id":id,"from":0,"to":1}));
    assert_eq!(saved().unwrap()["trackKeys"], json!([keys[1], keys[0]]));
    call("RemovePlaylistTrack", json!({"id":id,"index":0}));
    call("RenamePlaylist", json!({"id":id,"name":"Garden"}));
    let edited = saved().unwrap();
    assert_eq!(edited["name"], "Garden");
    assert_eq!(edited["trackKeys"], json!([keys[0]]));
    call("DeletePlaylist", json!({"id":id}));
    assert!(saved().is_none());

    let enabled = call("GetConfig", json!({}))["config"]["reduceAnimations"] != true;
    let edit = call(
        "EditConfig",
        json!({"edits":[{"reduceAnimations":enabled}]}),
    );
    assert!(edit["outcomes"][0]["applied"].is_object(), "{edit}");
    assert_eq!(
        call("GetConfig", json!({}))["config"]["reduceAnimations"],
        enabled
    );

    let mut events = link
        .runtime
        .block_on(link.stream("Subscribe", "{}"))
        .unwrap_or_else(|e| panic!("{}", e.message));
    call("SetVolume", json!({"volume":0.25}));
    assert_eq!(call("GetPlayerState", json!({}))["volume"], 0.25);
    call(
        "SetQueue",
        json!({"mode":"QUEUE_MODE_REPLACE","startIndex":0,"shuffle":false,"context":{"tracks":{"keys":keys}}}),
    );
    let state = || call("GetPlayerState", json!({}));
    eventually(state, |s| {
        s["row"]["key"] == keys[0] && s["phase"] == "PHASE_PLAYING"
    });
    call("Pause", json!({}));
    eventually(state, |s| s["phase"] == "PHASE_PAUSED");
    let paused = state()["rev"].as_u64().unwrap();
    call("Play", json!({}));
    link.runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(10), async {
            while let Some(event) = events.next().await {
                let envelope: Value = serde_json::from_str(
                    &to_json(&event.unwrap()).unwrap_or_else(|e| panic!("{}", e.message)),
                )
                .unwrap();
                let player = &envelope["event"]["playerState"];
                if player["rev"].as_u64().is_some_and(|rev| rev > paused)
                    && player["phase"] == "PHASE_PLAYING"
                    && player["row"]["key"] == keys[0]
                {
                    return;
                }
            }
            panic!("Subscription closed before playback");
        })
        .await
        .unwrap()
    });
    call("Seek", json!({"positionMs":1500}));
    eventually(state, |s| s["position"]["ms"].as_u64().unwrap_or(0) >= 1400);
    call("Next", json!({}));
    eventually(state, |s| {
        s["row"]["key"] == keys[1] && s["phase"] == "PHASE_PLAYING"
    });
    call("Pause", json!({}));
    eventually(state, |s| s["phase"] == "PHASE_PAUSED");
    let queue = || call("GetQueue", json!({"limit":10}));
    assert_eq!(queue()["total"], 2);
    call("EditQueue", json!({"insert":{"index":2,"keys":[keys[0]]}}));
    assert_eq!(queue()["total"], 3);
    call("EditQueue", json!({"move":{"from":1,"to":0}}));
    assert_eq!(queue()["items"][0]["track"]["key"], keys[1]);
    call("EditQueue", json!({"remove":{"index":2}}));
    let refused = request(&base, "call/EditQueue", json!({"remove":{"index":0}}), 500);
    assert_eq!(refused["code"], 3);
    assert!(!refused["message"].as_str().unwrap().is_empty());
    call("EditQueue", json!({"remove":{"index":1}}));
    let remaining = queue();
    assert_eq!(remaining["total"], 1);
    assert_eq!(remaining["items"][0]["track"]["key"], keys[1]);
}
