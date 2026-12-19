//! End-to-end checks against a running Kopuzer hub, two in-process devices
//! on one throwaway account. Skipped unless asked for:
//!
//! `KOPUZ_TEST_HUB_URL=http://localhost:50051 cargo test -p kopuz-daemon --lib live_hub -- --ignored --test-threads=1`

use std::sync::Arc;
use std::time::Duration;

use api::{JamControlPolicy, Phase};
use hub_proto::v1::sync_service_client::SyncServiceClient;
use hub_proto::v1::{EncryptedOp, PullOpsRequest, PutSnapshotRequest};

use super::*;
use crate::hub::jam::HubJamService;

struct Device {
    _dir: tempfile::TempDir,
    db: db::Db,
    sync: Arc<HubSyncService>,
    jam: Arc<HubJamService>,
}

async fn device(url: &str) -> Device {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("live.db")).await.expect("db");
    let creds = crate::credentials::CredentialStore::load(&database)
        .await
        .expect("creds");
    creds
        .update(|c| {
            c.hub.device_public_key = "cHVibGlj".into();
            c.hub.device_secret_key = "c2VjcmV0".into();
            c.hub.url = url.into();
        })
        .await
        .expect("save creds");
    let mut settings = config::Settings::default();
    settings.hub.hub_url = url.into();
    settings.hub.hub_sync_enabled = true;
    std::fs::write(
        dir.path().join("settings.toml"),
        format!("hub_url = {url:?}\nhub_sync_enabled = true\n"),
    )
    .unwrap();
    let config_service = Arc::new(crate::ConfigService::new(
        database.clone(),
        dir.path().join("settings.toml"),
        settings.clone(),
    ));
    let library = Arc::new(crate::LibraryService::new(
        database.clone(),
        config::Source::default(),
        Arc::new(radio::registry::StationRegistry::default()),
        dir.path().join("covers"),
    ));
    let player = player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
        .expect("headless player");
    let session = SessionHandle::spawn_with_player(
        library.clone(),
        player,
        crate::PlaybackServices {
            settings,
            ..Default::default()
        },
    );
    let catalog = crate::CatalogService::new(database.clone(), session.clone(), library.clone());
    config_service.attach_session(session.clone());
    let hub = HubService::new(config_service, creds, session.clone());
    let jam = HubJamService::new(hub.clone(), session.clone(), library, catalog);
    let sync = HubSyncService::new(hub, database.clone(), session);
    seed_library(&database).await;
    Device {
        _dir: dir,
        db: database,
        sync,
        jam,
    }
}

fn track(key: &str) -> reader::Track {
    reader::Track {
        id: reader::TrackId::Local(std::path::PathBuf::from(key)),
        cover: None,
        album_id: String::new(),
        title: format!("Song {}", key.trim_start_matches("/m/")),
        artist: "Artist".into(),
        album: "Album".into(),
        duration: 200,
        khz: 0,
        bitrate: 0,
        bit_depth: 0,
        bpm: None,
        track_number: None,
        disc_number: None,
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        credits: Vec::new(),
        artists: Vec::new(),
        replay_gain: config::ReplayGainInfo::default(),
        explicit: false,
        plays: None,
        counterpart: None,
    }
}

const KEYS: [&str; 3] = ["/m/x", "/m/y", "/m/z"];

async fn seed_library(database: &db::Db) {
    let tracks: Vec<reader::Track> = KEYS.iter().map(|k| track(k)).collect();
    database
        .upsert_tracks(&config::Source::default(), &tracks)
        .await
        .expect("seed tracks");
}

fn entries(keys: &[&str]) -> Vec<reader::PlaylistEntry> {
    keys.iter().map(|k| reader::PlaylistEntry::of(*k)).collect()
}

/// Two devices signed in to one fresh account that share its key.
async fn pair(url: &str) -> (Device, Device) {
    let a = device(url).await;
    let b = device(url).await;
    let email = format!(
        "kopuz-live-{}@example.invalid",
        uuid::Uuid::new_v4().simple()
    );
    let password = "correct horse battery staple".to_owned();
    a.sync
        .hub
        .register(email.clone(), password.clone(), "Live test".into())
        .await
        .expect("register");
    a.sync.hub.create_account_key().await.expect("account key");
    let code = a.sync.hub.export_account_key().await.expect("export key");
    b.sync.hub.login(email, password).await.expect("login");
    b.sync
        .hub
        .import_account_key(code)
        .await
        .expect("import key");
    (a, b)
}

async fn local_store(device: &Device) -> reader::PlaylistStore {
    device
        .db
        .load_playlists(&config::Source::default())
        .await
        .unwrap()
}

fn hub_url() -> Option<String> {
    std::env::var("KOPUZ_TEST_HUB_URL").ok()
}

#[tokio::test]
#[ignore = "needs a running Kopuzer hub"]
async fn live_hub_conditional_snapshot_writes() {
    let Some(url) = hub_url() else { return };
    let (a, _b) = pair(&url).await;
    let (device_id, _, _, _) = a.sync.hub.ensure_device_identity().await.unwrap();
    let put = |expected: Option<u64>| PutSnapshotRequest {
        device_id: device_id.clone(),
        kind: "kopuz-live-test-v1".into(),
        through_server_seq: 0,
        ciphertext: vec![1, 2, 3],
        nonce: vec![0; 12],
        key_version: 1,
        expected_updated_at_unix_ms: expected,
    };
    let snapshot = crate::hub::snapshot::put;
    assert!(
        snapshot(&a.sync.hub, put(Some(1))).await.unwrap().is_none(),
        "a guarded write against a missing snapshot is refused"
    );
    let first = snapshot(&a.sync.hub, put(None)).await.unwrap().unwrap();
    let stamp = u64::try_from(first.updated_at_unix_ms).unwrap();
    assert!(
        snapshot(&a.sync.hub, put(Some(stamp)))
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        snapshot(&a.sync.hub, put(Some(stamp)))
            .await
            .unwrap()
            .is_none(),
        "a write against a stale stamp is refused"
    );
}

#[tokio::test]
#[ignore = "needs a running Kopuzer hub"]
async fn live_hub_playlists_and_folders_converge() {
    let Some(url) = hub_url() else { return };
    let (a, b) = pair(&url).await;
    let source = config::Source::default();
    let playlist = uuid::Uuid::new_v4().to_string();
    let folder = uuid::Uuid::new_v4().to_string();

    a.db.upsert_playlist_meta(&source, &playlist, "Evening", None, None)
        .await
        .unwrap();
    a.db.set_playlist_tracks(&source, &playlist, &entries(&["/m/x", "/m/y"]))
        .await
        .unwrap();
    a.db.create_folder(&folder, "Moods").await.unwrap();
    a.db.set_playlist_folder(&playlist, Some(&folder))
        .await
        .unwrap();
    a.sync.sync_now().await.expect("a syncs");
    b.sync.sync_now().await.expect("b syncs");

    let store = local_store(&b).await;
    assert_eq!(store.playlists.len(), 1, "b got the playlist");
    assert_eq!(store.playlists[0].name, "Evening");
    assert_eq!(store.playlists[0].tracks, ["/m/x", "/m/y"]);
    assert_eq!(store.folders.len(), 1, "b got the folder");
    assert_eq!(store.folders[0].name, "Moods");
    assert_eq!(
        store.folders[0].playlist_ids,
        std::slice::from_ref(&playlist)
    );
    assert_eq!(
        b.sync.status().await.unwrap().pending_ops,
        0,
        "b echoes nothing back"
    );

    // Offline edits on both sides: a renames, b appends and reorders.
    a.db.upsert_playlist_meta(&source, &playlist, "Late evening", None, None)
        .await
        .unwrap();
    b.db.set_playlist_tracks(&source, &playlist, &entries(&["/m/y", "/m/x", "/m/z"]))
        .await
        .unwrap();
    a.sync.sync_now().await.unwrap();
    b.sync.sync_now().await.unwrap();
    a.sync.sync_now().await.unwrap();
    for device in [&a, &b] {
        let store = local_store(device).await;
        assert_eq!(store.playlists[0].name, "Late evening");
        assert_eq!(store.playlists[0].tracks, ["/m/y", "/m/x", "/m/z"]);
    }

    // Folder rename on b, playlist moved out on a; both survive.
    b.db.create_folder(&folder, "Feelings").await.unwrap();
    a.db.set_playlist_folder(&playlist, None).await.unwrap();
    b.sync.sync_now().await.unwrap();
    a.sync.sync_now().await.unwrap();
    b.sync.sync_now().await.unwrap();
    for device in [&a, &b] {
        let store = local_store(device).await;
        assert_eq!(store.folders[0].name, "Feelings");
        assert!(store.folders[0].playlist_ids.is_empty());
    }

    // A delete on b removes it on a, and nothing re-creates it.
    b.db.delete_playlist(&source, &playlist).await.unwrap();
    b.db.delete_folder(&folder).await.unwrap();
    b.sync.sync_now().await.unwrap();
    a.sync.sync_now().await.unwrap();
    b.sync.sync_now().await.unwrap();
    for device in [&a, &b] {
        let store = local_store(device).await;
        assert!(store.playlists.is_empty());
        assert!(store.folders.is_empty());
        assert_eq!(device.sync.status().await.unwrap().pending_ops, 0);
    }
}

#[tokio::test]
#[ignore = "needs a running Kopuzer hub"]
async fn live_hub_playlist_ops_are_contract_ciphertext() {
    let Some(url) = hub_url() else { return };
    let (a, _b) = pair(&url).await;
    let source = config::Source::default();
    let playlist = uuid::Uuid::new_v4().to_string();
    a.db.upsert_playlist_meta(&source, &playlist, "Live", None, None)
        .await
        .unwrap();
    a.db.set_playlist_tracks(&source, &playlist, &entries(&["/m/x"]))
        .await
        .unwrap();
    a.sync.sync_now().await.unwrap();

    let (_, key) = a.sync.hub.e2ee_key(SYNC_DOMAIN).unwrap();
    let ops: Vec<EncryptedOp> = a
        .sync
        .hub
        .authed_channel_rpc(|channel, token| async move {
            let req = authed_request(
                PullOpsRequest {
                    since_server_seq: 0,
                    limit: 100,
                    namespace: "playlists".into(),
                },
                &token,
            )?;
            SyncServiceClient::new(channel)
                .pull_ops(req)
                .await
                .map(|r| r.into_inner().ops)
        })
        .await
        .unwrap();
    assert!(!ops.is_empty());
    for op in &ops {
        let plaintext = crate::hub::crypto::decrypt_bytes(
            &key,
            b"kopuzer-sync-v1:playlists",
            &op.ciphertext,
            &op.nonce,
        )
        .expect("decrypts under the contract AAD");
        let json: serde_json::Value = serde_json::from_slice(&plaintext).unwrap();
        assert_eq!(json["v"], 1);
        assert_eq!(json["hlc_ms"], op.hlc_ms);
        assert_eq!(json["device_id"], op.device_id.as_str());
        assert!(op.ciphertext.len() <= 65_536);
    }
}

#[tokio::test]
#[ignore = "needs a running Kopuzer hub"]
async fn live_hub_queue_handoff_resumes_paused() {
    let Some(url) = hub_url() else { return };
    let (a, b) = pair(&url).await;
    let tracks: Vec<reader::Track> = KEYS.iter().map(|k| track(k)).collect();
    a.sync
        .session
        .restore_queue(db::QueueSnapshot {
            version: 1,
            queue: tracks,
            current_queue_index: 1,
            progress_secs: 42,
            ..Default::default()
        })
        .await
        .expect("a has a queue");
    a.sync.publish_queue().await;

    let (a_id, _, _, _) = a.sync.hub.ensure_device_identity().await.unwrap();
    let handoffs = b.sync.queue_handoffs().await.expect("list handoffs");
    let from_a = handoffs
        .iter()
        .find(|h| h.device_id == a_id)
        .expect("b sees a's queue");
    assert_eq!(from_a.track_count, 3);
    assert_eq!(from_a.current_title, "Song y");
    assert_eq!(from_a.position_ms, 42_000);
    assert!(!from_a.playing);
    assert!(
        a.sync.queue_handoffs().await.unwrap().is_empty(),
        "a device never offers its own queue"
    );

    b.sync
        .resume_handoff(&a_id, false)
        .await
        .expect("b continues a's queue");
    let state = b.sync.session.state();
    assert_eq!(state.queue.length, 3);
    assert_eq!(state.queue.index, Some(1));
    assert_ne!(state.phase, Phase::Playing, "restored paused");
    assert_eq!(state.track.map(|t| t.key).as_deref(), Some("/m/y"));
    assert_eq!(state.position.map(|p| p.ms), Some(42_000));
}

#[tokio::test]
#[ignore = "needs a running Kopuzer hub"]
async fn live_hub_public_jam_rooms() {
    let Some(url) = hub_url() else { return };
    let (a, b) = pair(&url).await;
    let room = a
        .jam
        .create("Live jam".into(), JamControlPolicy::Everyone, false, true)
        .await
        .expect("create a public room");
    assert!(room.is_public);
    let mut listed = Vec::new();
    for _ in 0..50 {
        listed = b.jam.public_rooms().await.expect("list public rooms");
        if listed.iter().any(|r| r.room_id == room.room_id) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let found = listed
        .iter()
        .find(|r| r.room_id == room.room_id)
        .expect("b finds a's public room");
    assert_eq!(found.invite_code, room.invite_code);
    assert!(found.member_count >= 1);
    a.jam.leave().await.unwrap();

    let private = a
        .jam
        .create(
            "Private jam".into(),
            JamControlPolicy::Everyone,
            false,
            false,
        )
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(
        !b.jam
            .public_rooms()
            .await
            .unwrap()
            .iter()
            .any(|r| r.room_id == private.room_id),
        "a private room is not listed"
    );
    a.jam.leave().await.unwrap();
}

/// The daemon's own loop: a local edit goes out on its invalidation event,
/// the other device applies it from its live `WatchOps` stream, and a queue
/// change is published after the throttle without anyone calling sync.
#[tokio::test]
#[ignore = "needs a running Kopuzer hub"]
async fn live_hub_background_loop_carries_edits_and_queue() {
    let Some(url) = hub_url() else { return };
    let (a, b) = pair(&url).await;
    let _a_loop = a.sync.spawn();
    let _b_loop = b.sync.spawn();
    // Let both loops run their first sync and open their streams. Behind a
    // proxy that holds stream headers until the first message, `connected`
    // stays false until then, so it is no signal to wait on.
    tokio::time::sleep(Duration::from_secs(3)).await;

    let source = config::Source::default();
    let playlist = uuid::Uuid::new_v4().to_string();
    a.db.upsert_playlist_meta(&source, &playlist, "Live loop", None, None)
        .await
        .unwrap();
    a.db.set_playlist_tracks(&source, &playlist, &entries(&["/m/z"]))
        .await
        .unwrap();
    a.sync.session.invalidate(Table::Playlists);
    tokio::time::timeout(Duration::from_secs(10), async {
        while local_store(&b).await.playlists.is_empty() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("b receives the playlist live");
    assert_eq!(local_store(&b).await.playlists[0].tracks, ["/m/z"]);

    a.sync
        .session
        .restore_queue(db::QueueSnapshot {
            version: 1,
            queue: KEYS.iter().map(|k| track(k)).collect(),
            current_queue_index: 2,
            progress_secs: 7,
            ..Default::default()
        })
        .await
        .unwrap();
    let (a_id, _, _, _) = a.sync.hub.ensure_device_identity().await.unwrap();
    let handoff = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            if let Some(h) = b
                .sync
                .queue_handoffs()
                .await
                .unwrap()
                .into_iter()
                .find(|h| h.device_id == a_id)
            {
                return h;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    })
    .await
    .expect("a publishes its queue on its own");
    assert_eq!(handoff.current_title, "Song z");
    assert_eq!(handoff.position_ms, 7_000);
}
