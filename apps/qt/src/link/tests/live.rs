use std::fs;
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

    let mut daemon = Daemon(
        Command::new(binary)
            .env_clear()
            .env("HOME", dir)
            .env("XDG_CONFIG_HOME", dir)
            .env("XDG_CACHE_HOME", dir)
            .env("XDG_DATA_HOME", dir)
            .env("KOPUZ_DB_PATH", dir.join("test.db"))
            .env("KOPUZ_CONFIG_PATH", dir.join("settings.toml"))
            .arg("--socket")
            .arg(&socket)
            .spawn()
            .unwrap(),
    );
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
    let link = Link {
        channel: channel(socket.clone()),
        address: client::Address::Socket(socket),
        managed: false,
        runtime,
        service: service(),
    };
    let call = |method: &str, body: Value| -> Value {
        let result = link
            .runtime
            .block_on(async {
                tokio::time::timeout(
                    Duration::from_secs(10),
                    link.call(method, &body.to_string()),
                )
                .await
                .unwrap()
            })
            .unwrap_or_else(|failure| panic!("{method}: {}", failure.message));
        serde_json::from_str(&result).unwrap()
    };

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

    let playlist = call("CreatePlaylist", json!({"name":"Flowers","keys":keys}));
    let catalog = call("GetPlaylists", json!({}));
    let saved = catalog["playlists"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == playlist["id"])
        .unwrap();
    assert_eq!(saved["trackKeys"], json!(keys));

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

    call("SetVolume", json!({"volume":0.25}));
    assert_eq!(call("GetPlayerState", json!({}))["volume"], 0.25);
    call(
        "SetQueue",
        json!({"mode":"QUEUE_MODE_REPLACE","context":{"tracks":{"keys":keys}}}),
    );
    call("Pause", json!({}));
    let queue = || call("GetQueue", json!({"limit":10}));
    assert_eq!(queue()["total"], 2);
    call("EditQueue", json!({"remove":{"index":1}}));
    let remaining = queue();
    assert_eq!(remaining["total"], 1);
    assert_eq!(remaining["items"][0]["track"]["key"], keys[0]);
}
