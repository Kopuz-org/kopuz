use super::*;
use std::pin::Pin;
use std::sync::Arc;

use hub_proto::tonic::transport::Server;
use hub_proto::tonic::{Request, Response, Status, Streaming};
use hub_proto::v1::remote_control_service_server::{
    RemoteControlService, RemoteControlServiceServer,
};
use hub_proto::v1::{
    ListOnlineDevicesResponse, RelayedCommand, SendCommandResponse, ServerTunnelFrame,
};
use tokio::net::TcpListener;
use tokio::sync::Mutex as AsyncMutex;
use tokio_stream::Stream;
use tokio_stream::wrappers::TcpListenerStream;

#[derive(Default)]
struct MockRemoteState {
    online: Vec<OnlineDevice>,
    relayed_tx: Option<mpsc::Sender<Result<ServerTunnelFrame, Status>>>,
    acks: Vec<CommandAck>,
    sent_commands: Vec<SendCommandRequest>,
}

#[derive(Clone, Default)]
struct MockRemoteService {
    state: Arc<AsyncMutex<MockRemoteState>>,
}

#[hub_proto::tonic::async_trait]
impl RemoteControlService for MockRemoteService {
    type ConnectDeviceStream =
        Pin<Box<dyn Stream<Item = Result<ServerTunnelFrame, Status>> + Send>>;

    async fn connect_device(
        &self,
        request: Request<Streaming<DeviceTunnelFrame>>,
    ) -> Result<Response<Self::ConnectDeviceStream>, Status> {
        let auth = request
            .metadata()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        if auth != "Bearer test-token" {
            return Err(Status::unauthenticated("bad token"));
        }
        let mut inbound = request.into_inner();
        let (tx, rx) = mpsc::channel::<Result<ServerTunnelFrame, Status>>(16);
        let state = self.state.clone();
        {
            let mut guard = state.lock().await;
            guard.relayed_tx = Some(tx.clone());
        }
        tokio::spawn(async move {
            let mut device_id = String::new();
            while let Some(Ok(frame)) = inbound.next().await {
                let mut guard = state.lock().await;
                match frame.payload {
                    Some(device_tunnel_frame::Payload::Hello(hello)) => {
                        device_id = hello.device_id.clone();
                        guard.online.retain(|d| d.device_id != device_id);
                        guard.online.push(OnlineDevice {
                            device_id: hello.device_id,
                            name: hello.name,
                            platform: hello.platform,
                            public_key: hello.public_key,
                            state_ciphertext: Vec::new(),
                            state_nonce: Vec::new(),
                            last_heartbeat_unix_ms: unix_now_ms(),
                        });
                    }
                    Some(device_tunnel_frame::Payload::StateUpdate(update)) => {
                        if let Some(dev) =
                            guard.online.iter_mut().find(|d| d.device_id == device_id)
                        {
                            dev.state_ciphertext = update.state_ciphertext;
                            dev.state_nonce = update.state_nonce;
                            dev.last_heartbeat_unix_ms = unix_now_ms();
                        }
                    }
                    Some(device_tunnel_frame::Payload::CommandAck(ack)) => {
                        guard.acks.push(ack);
                    }
                    Some(device_tunnel_frame::Payload::PingUnixMs(_)) => {
                        let _ = tx
                            .send(Ok(ServerTunnelFrame {
                                payload: Some(server_tunnel_frame::Payload::PongUnixMs(
                                    unix_now_ms(),
                                )),
                            }))
                            .await;
                    }
                    None => {}
                }
            }
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(rx))))
    }

    async fn list_online_devices(
        &self,
        request: Request<ListOnlineDevicesRequest>,
    ) -> Result<Response<ListOnlineDevicesResponse>, Status> {
        let auth = request
            .metadata()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        if auth != "Bearer test-token" {
            return Err(Status::unauthenticated("bad token"));
        }
        let guard = self.state.lock().await;
        Ok(Response::new(ListOnlineDevicesResponse {
            devices: guard.online.clone(),
        }))
    }

    async fn send_command(
        &self,
        request: Request<SendCommandRequest>,
    ) -> Result<Response<SendCommandResponse>, Status> {
        let auth = request
            .metadata()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        if auth != "Bearer test-token" {
            return Err(Status::unauthenticated("bad token"));
        }
        let req = request.into_inner();
        let mut guard = self.state.lock().await;
        guard.sent_commands.push(req.clone());
        let delivered = if let Some(tx) = guard.relayed_tx.as_ref() {
            tx.send(Ok(ServerTunnelFrame {
                payload: Some(server_tunnel_frame::Payload::Command(RelayedCommand {
                    command_id: "cmd-1".into(),
                    from_device_id: req.from_device_id,
                    ciphertext: req.ciphertext,
                    nonce: req.nonce,
                    sent_at_unix_ms: unix_now_ms(),
                })),
            }))
            .await
            .is_ok()
        } else {
            false
        };
        Ok(Response::new(SendCommandResponse {
            command_id: "cmd-1".into(),
            delivered,
        }))
    }
}

async fn spawn_mock_remote() -> (String, Arc<AsyncMutex<MockRemoteState>>) {
    let service = MockRemoteService::default();
    let state = service.state.clone();
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let incoming = TcpListenerStream::new(listener);
    tokio::spawn(async move {
        let _ = Server::builder()
            .add_service(RemoteControlServiceServer::new(service))
            .serve_with_incoming(incoming)
            .await;
    });
    (format!("http://{addr}"), state)
}

#[tokio::test]
async fn lists_peer_devices_selects_peer_and_relays_encrypted_commands() {
    let (url, mock_state) = spawn_mock_remote().await;
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("test.db")).await.expect("db");
    let creds = crate::credentials::CredentialStore::load(&database)
        .await
        .expect("creds");
    creds
        .update(|c| {
            c.hub.access_token = "test-token".into();
            c.hub.access_expires_at_unix = utils::unix_now() + 3600;
            c.hub.user_id = "user-42".into();
            c.hub.account_key = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE".into();
            c.hub.account_key_user_id = "user-42".into();
            c.hub.device_id = "device-local".into();
            c.hub.device_public_key = "cHVibGlj".into();
            c.hub.device_secret_key = "c2VjcmV0".into();
            c.hub.url = url.clone();
        })
        .await
        .expect("save creds");

    let mut settings = config::Settings::default();
    settings.hub.hub_url = url.clone();
    settings.hub.hub_remote_control_enabled = true;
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
    let services = crate::PlaybackServices {
        settings,
        ..Default::default()
    };
    let session = SessionHandle::spawn_with_player(library, player, services);
    let hub = HubService::new(config_service, creds, session.clone());
    let sink = HubRemoteSink::new(hub.clone(), session.clone());

    // Seed two online devices in the mock hub: self + a peer with encrypted state.
    let (_, state_key) = hub.e2ee_key(STATE_DOMAIN).expect("state key");
    let peer_snap = HubPlaybackSnapshot {
        playing: true,
        position_ms: 12_000,
        duration_ms: 180_000,
        volume: 0.7,
        muted: false,
        updated_at_unix_ms: unix_now_ms(),
        track: Some(HubTrackSummary {
            key: "song-1".into(),
            service: Some("jellyfin".into()),
            title: "Midnight City".into(),
            artist: "M83".into(),
            album: "Hurry Up, We're Dreaming".into(),
            duration_ms: 180_000,
            cover_url: Some("https://example.com/cover.jpg".into()),
        }),
    };
    let (ct, nonce) =
        crypto::encrypt_json(&state_key, &state_aad("user-42", "device-peer"), &peer_snap)
            .expect("encrypt peer snap");
    let (peer_tx, mut peer_rx) = mpsc::channel::<Result<ServerTunnelFrame, Status>>(8);
    {
        let mut guard = mock_state.lock().await;
        guard.relayed_tx = Some(peer_tx);
        guard.online = vec![
            OnlineDevice {
                device_id: "device-local".into(),
                name: "This Machine".into(),
                platform: "linux".into(),
                public_key: vec![1, 2, 3],
                state_ciphertext: Vec::new(),
                state_nonce: Vec::new(),
                last_heartbeat_unix_ms: unix_now_ms(),
            },
            OnlineDevice {
                device_id: "device-peer".into(),
                name: "Living Room PC".into(),
                platform: "windows".into(),
                public_key: vec![4, 5, 6],
                state_ciphertext: ct,
                state_nonce: nonce,
                last_heartbeat_unix_ms: unix_now_ms(),
            },
        ];
    }

    // `devices()` filters out self and exposes the peer with the `hub:` prefix.
    let devices = sink.devices().await.expect("list devices");
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].id, "hub:device-peer");
    assert_eq!(devices[0].name, "Living Room PC");
    assert_eq!(devices[0].kind, "Kopuz (Windows)");
    assert!(!devices[0].active);

    // Selecting the peer attaches the sink and reports its decrypted track state.
    sink.select_device(Some("hub:device-peer".into()))
        .await
        .expect("select peer");
    assert!(sink.is_selected());

    // Sending a seek command encrypts and relays it to the peer's tunnel.
    sink.seek(45_000).await.expect("send seek");
    let frame = tokio::time::timeout(Duration::from_secs(2), peer_rx.recv())
        .await
        .expect("timeout")
        .expect("frame")
        .expect("ok frame");
    let Some(server_tunnel_frame::Payload::Command(relayed)) = frame.payload else {
        panic!("expected relayed command frame");
    };
    let (_, cmd_key) = hub.e2ee_key(CMD_DOMAIN).expect("cmd key");
    let decoded: HubRemoteCommand = crypto::decrypt_json(
        &cmd_key,
        &cmd_aad("user-42", "device-peer"),
        &relayed.ciphertext,
        &relayed.nonce,
    )
    .expect("decrypt command");
    assert_eq!(
        decoded,
        HubRemoteCommand::Seek {
            position_ms: 45_000
        }
    );

    // A device picked while the Stop is in flight keeps the selection.
    let held = mock_state.lock().await;
    let mut letting_go = Box::pin(sink.select_device(None));
    assert!(
        tokio::time::timeout(Duration::ZERO, &mut letting_go)
            .await
            .is_err(),
        "the Stop waits on the hub"
    );
    sink.with_state(|state| {
        state.picks = state.picks.wrapping_add(1);
        state.selected = Some("device-other".into());
        state.generation = state.generation.wrapping_add(1);
    });
    drop(held);
    letting_go.await.expect("deselect");
    assert!(sink.is_selected(), "the newer pick survives the old Stop");

    sink.select_device(None).await.expect("deselect");
    assert!(!sink.is_selected());

    // A deselect that starts while a pick is still looking its peer up wins.
    let held = mock_state.lock().await;
    let mut picking = Box::pin(sink.select_device(Some("hub:device-peer".into())));
    assert!(
        tokio::time::timeout(Duration::ZERO, &mut picking)
            .await
            .is_err(),
        "the lookup waits on the hub"
    );
    sink.select_device(None).await.expect("deselect");
    drop(held);
    picking.await.expect("the overtaken pick gives way");
    assert!(!sink.is_selected());

    // So does one overtaken by a playback target chosen through the API, while it is
    // still looking its peer up and nothing is selected yet.
    use api::PlayerApi as _;
    let api = crate::session::LocalApi::new(session.clone())
        .with_hub_remote(sink.clone())
        .with_targets(crate::targets::Targets::new(vec![Arc::new(Speaker)]));
    let held = mock_state.lock().await;
    let before = sink.with_state(|state| state.picks);
    let mut picking =
        Box::pin(api.select_external_device("local".into(), Some("hub:device-peer".into())));
    while sink.with_state(|state| state.picks) == before {
        assert!(
            tokio::time::timeout(Duration::from_millis(10), &mut picking)
                .await
                .is_err(),
            "the lookup waits on the hub"
        );
    }
    api.select_external_device("local".into(), Some("test:speaker".into()))
        .await
        .expect("play on the target");
    drop(held);
    picking.await.expect("the overtaken pick gives way");
    assert!(
        !sink.is_selected(),
        "the hub pick does not attach over the target"
    );
}

struct Speaker;

#[async_trait::async_trait]
impl crate::targets::TargetBackend for Speaker {
    fn prefix(&self) -> &'static str {
        "test:"
    }

    fn label(&self) -> &'static str {
        "Test"
    }

    fn targets(&self) -> Vec<crate::targets::Target> {
        Vec::new()
    }

    async fn connect(
        &self,
        _id: &str,
        _link: player::engine::TargetLink,
    ) -> Result<Box<dyn player::engine::AudioSink>, ApiError> {
        Ok(Box::new(player::engine::NullSink::new()))
    }
}

#[tokio::test]
async fn mismatched_account_key_is_refused_and_idle_peer_receives_handoff() {
    let (url, mock_state) = spawn_mock_remote().await;
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("test.db")).await.expect("db");
    let creds = crate::credentials::CredentialStore::load(&database)
        .await
        .expect("creds");
    creds
        .update(|c| {
            c.hub.access_token = "test-token".into();
            c.hub.access_expires_at_unix = utils::unix_now() + 3600;
            c.hub.user_id = "user-42".into();
            c.hub.account_key = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE".into();
            c.hub.account_key_user_id = "user-42".into();
            c.hub.device_id = "device-local".into();
            c.hub.device_public_key = "cHVibGlj".into();
            c.hub.device_secret_key = "c2VjcmV0".into();
            c.hub.url = url.clone();
        })
        .await
        .expect("save creds");

    let mut settings = config::Settings::default();
    settings.hub.hub_url = url.clone();
    settings.hub.hub_remote_control_enabled = true;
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
    let local_track = Track {
        id: TrackId::Server {
            service: MusicService::YtMusic,
            item_id: "vid-123".into(),
        },
        cover: Some("https://example.com/thumb.jpg".into()),
        album_id: String::new(),
        title: "Hacking to the Gate".into(),
        artist: "Kanako Ito".into(),
        album: "Steins;Gate".into(),
        duration: 257,
        khz: 48,
        bitrate: 128,
        bit_depth: 0,
        bpm: None,
        track_number: None,
        disc_number: None,
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        artists: vec!["Kanako Ito".into()],
        credits: Vec::new(),
        replay_gain: config::ReplayGainInfo::default(),
        explicit: false,
        plays: None,
        counterpart: None,
    };
    library.register_transient(std::slice::from_ref(&local_track));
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
    let hub = HubService::new(config_service, creds, session.clone());
    let sink = HubRemoteSink::new(hub.clone(), session.clone());

    // Peer encrypted with a different account key must be refused instead of blanking playback.
    let other_key = crypto::derive_domain_key(&[9u8; 32], STATE_DOMAIN);
    let (bad_ct, bad_nonce) = crypto::encrypt_json(
        &other_key,
        &state_aad("user-42", "device-bad"),
        &HubPlaybackSnapshot {
            playing: true,
            position_ms: 5_000,
            duration_ms: 180_000,
            volume: 0.8,
            muted: false,
            updated_at_unix_ms: unix_now_ms(),
            track: None,
        },
    )
    .expect("encrypt with other key");
    let (peer_tx, mut peer_rx) = mpsc::channel::<Result<ServerTunnelFrame, Status>>(8);
    {
        let mut guard = mock_state.lock().await;
        guard.relayed_tx = Some(peer_tx);
        guard.online = vec![
            OnlineDevice {
                device_id: "device-bad".into(),
                name: "Other Key Mac".into(),
                platform: "macos".into(),
                public_key: vec![1],
                state_ciphertext: bad_ct,
                state_nonce: bad_nonce,
                last_heartbeat_unix_ms: unix_now_ms(),
            },
            OnlineDevice {
                device_id: "device-idle".into(),
                name: "Idle Mac".into(),
                platform: "macos".into(),
                public_key: vec![2],
                state_ciphertext: Vec::new(),
                state_nonce: Vec::new(),
                last_heartbeat_unix_ms: unix_now_ms(),
            },
        ];
    }

    let err = sink
        .select_device(Some("hub:device-bad".into()))
        .await
        .expect_err("wrong key must error");
    assert_eq!(err.code, ErrorCode::SourceRefused);
    assert!(!sink.is_selected());

    // Load a local track, then select the idle peer: device name is reported and track hands off.
    session
        .restore_queue(db::QueueSnapshot {
            version: 1,
            queue: vec![local_track.clone()],
            current_queue_index: 0,
            ..Default::default()
        })
        .await
        .expect("seed queue");
    // Snapshot cover URL should be preserved from the library/transient track.
    let snap = snapshot_from_player_state(&session.state(), &session.sources(), &library, 0).await;
    assert_eq!(
        snap.track.as_ref().and_then(|t| t.cover_url.as_deref()),
        Some("https://example.com/thumb.jpg")
    );

    sink.select_device(Some("hub:device-idle".into()))
        .await
        .expect("select idle peer");
    let (_, cmd_key) = hub.e2ee_key(CMD_DOMAIN).expect("cmd key");
    let mut saw_load = false;
    for _ in 0..3 {
        let frame = tokio::time::timeout(Duration::from_secs(2), peer_rx.recv())
            .await
            .expect("timeout")
            .expect("frame")
            .expect("ok frame");
        if let Some(server_tunnel_frame::Payload::Command(relayed)) = frame.payload {
            let decoded: HubRemoteCommand = crypto::decrypt_json(
                &cmd_key,
                &cmd_aad("user-42", "device-idle"),
                &relayed.ciphertext,
                &relayed.nonce,
            )
            .expect("decrypt cmd");
            if let HubRemoteCommand::LoadTrack { key, title, .. } = decoded {
                assert_eq!(key, "vid-123");
                assert_eq!(title, "Hacking to the Gate");
                saw_load = true;
                break;
            }
        }
    }
    assert!(saw_load, "expected LoadTrack handoff to idle peer");

    sink.select_device(None).await.expect("deselect");
}

#[test]
fn extrapolated_position_advances_past_sixty_seconds_up_to_duration() {
    let snap = HubPlaybackSnapshot {
        playing: true,
        position_ms: 10_000,
        duration_ms: 240_000,
        volume: 1.0,
        muted: false,
        updated_at_unix_ms: unix_now_ms() - 120_000,
        track: None,
    };
    let pos = extrapolated_position_ms(&snap);
    assert!((129_000..=135_000).contains(&pos), "got {pos}");

    let past_end = HubPlaybackSnapshot {
        updated_at_unix_ms: unix_now_ms() - 500_000,
        ..snap
    };
    assert_eq!(extrapolated_position_ms(&past_end), 240_000);
}
