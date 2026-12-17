use super::*;
use std::pin::Pin;

use hub_proto::tonic::transport::Server;
use hub_proto::tonic::{Request, Response, Status, Streaming};
use hub_proto::v1::jam_service_server::{JamService, JamServiceServer};
use hub_proto::v1::{GetRoomRequest, JamClockPong, JamServerFrame, LeaveRoomResponse};
use tokio::net::TcpListener;
use tokio::sync::Mutex as AsyncMutex;
use tokio_stream::Stream;
use tokio_stream::wrappers::TcpListenerStream;

#[test]
fn parses_jam_invite_links_and_computes_drift_actions() {
    assert_eq!(parse_jam_link("kopuz://jam/abc234"), Some("ABC234".into()));
    assert_eq!(
        parse_jam_link("https://kopuz.moe/jam/XYZ987?foo=1"),
        Some("XYZ987".into())
    );
    assert_eq!(
        parse_jam_link("https://kopuz.moe/jam#ROOM42"),
        Some("ROOM42".into())
    );
    assert_eq!(parse_jam_link("kopuz://j/1/ytmusic/p0/abc"), None);
    assert_eq!(parse_jam_link("kopuz://jam/.."), None);

    let (rtt, offset) = compute_clock_offset(1_000, 1_520, 1_530, 1_050);
    assert_eq!(rtt, 40);
    assert_eq!(offset, 500);

    let playback = JamPlaybackInfo {
        rev: 1,
        current_index: 0,
        playing: true,
        anchor_server_ms: 10_000,
        anchor_position_ms: 5_000,
        queue: vec![JamTrackInfo {
            duration_ms: 60_000,
            ..Default::default()
        }],
    };
    assert_eq!(target_position_ms(&playback, 11_000, 500), 6_500);

    assert_eq!(drift_correction_action(5_050, 5_000), DriftAction::Normal);
    assert_eq!(
        drift_correction_action(5_500, 5_000),
        DriftAction::NudgeSpeed(NUDGE_SLOWER)
    );
    assert_eq!(
        drift_correction_action(4_500, 5_000),
        DriftAction::NudgeSpeed(NUDGE_FASTER)
    );
    assert_eq!(
        drift_correction_action(9_000, 5_000),
        DriftAction::HardSeek(5_000)
    );
}

#[derive(Default)]
struct MockJamState {
    left_room: Option<String>,
    last_playback: Option<JamSetPlayback>,
    removed_entry: Option<String>,
}

#[derive(Clone, Default)]
struct MockJamServer {
    state: Arc<AsyncMutex<MockJamState>>,
}

impl MockJamServer {
    fn sample_room() -> JamRoom {
        JamRoom {
            room_id: "room-1".into(),
            invite_code: "JAM123".into(),
            name: "Test Jam".into(),
            host_user_id: "user-42".into(),
            policy: HubJamPolicy::Everyone as i32,
            playback: Some(JamPlaybackState {
                rev: 1,
                current_index: 0,
                playing: false,
                anchor_server_ms: unix_now_ms(),
                anchor_position_ms: 0,
                queue: Vec::new(),
            }),
            members: vec![JamMember {
                user_id: "user-42".into(),
                display_name: "Alice".into(),
                device_id: "device-local".into(),
                is_host: true,
                joined_at_unix_ms: unix_now_ms(),
            }],
            created_at_unix_ms: unix_now_ms(),
        }
    }
}

#[hub_proto::tonic::async_trait]
impl JamService for MockJamServer {
    type JamStreamStream = Pin<Box<dyn Stream<Item = Result<JamServerFrame, Status>> + Send>>;

    async fn create_room(
        &self,
        _request: Request<CreateRoomRequest>,
    ) -> Result<Response<JamRoom>, Status> {
        Ok(Response::new(Self::sample_room()))
    }

    async fn join_room(
        &self,
        _request: Request<JoinRoomRequest>,
    ) -> Result<Response<JamRoom>, Status> {
        Ok(Response::new(Self::sample_room()))
    }

    async fn leave_room(
        &self,
        request: Request<LeaveRoomRequest>,
    ) -> Result<Response<LeaveRoomResponse>, Status> {
        self.state.lock().await.left_room = Some(request.into_inner().room_id);
        Ok(Response::new(LeaveRoomResponse {}))
    }

    async fn get_room(
        &self,
        _request: Request<GetRoomRequest>,
    ) -> Result<Response<JamRoom>, Status> {
        Ok(Response::new(Self::sample_room()))
    }

    async fn jam_stream(
        &self,
        request: Request<Streaming<JamClientFrame>>,
    ) -> Result<Response<Self::JamStreamStream>, Status> {
        let mut inbound = request.into_inner();
        let (tx, rx) = mpsc::channel::<Result<JamServerFrame, Status>>(32);
        let state = self.state.clone();
        tokio::spawn(async move {
            while let Some(Ok(frame)) = inbound.next().await {
                match frame.payload {
                    Some(jam_client_frame::Payload::Hello(_)) => {
                        let _ = tx
                            .send(Ok(JamServerFrame {
                                payload: Some(jam_server_frame::Payload::RoomSnapshot(
                                    Self::sample_room(),
                                )),
                            }))
                            .await;
                    }
                    Some(jam_client_frame::Payload::ClockPing(ping)) => {
                        let server_time = ping.client_sent_ms + 250;
                        let _ = tx
                            .send(Ok(JamServerFrame {
                                payload: Some(jam_server_frame::Payload::ClockPong(JamClockPong {
                                    client_sent_ms: ping.client_sent_ms,
                                    server_received_ms: server_time,
                                    server_sent_ms: server_time,
                                })),
                            }))
                            .await;
                    }
                    Some(jam_client_frame::Payload::SetPlayback(cmd)) => {
                        state.lock().await.last_playback = Some(cmd);
                        let _ = tx
                            .send(Ok(JamServerFrame {
                                payload: Some(jam_server_frame::Payload::PlaybackUpdated(
                                    JamPlaybackState {
                                        rev: 2,
                                        current_index: cmd.current_index,
                                        playing: cmd.playing,
                                        anchor_server_ms: unix_now_ms(),
                                        anchor_position_ms: cmd.position_ms,
                                        queue: Vec::new(),
                                    },
                                )),
                            }))
                            .await;
                    }
                    Some(jam_client_frame::Payload::RemoveTrack(rem)) => {
                        state.lock().await.removed_entry = Some(rem.entry_id);
                    }
                    _ => {}
                }
            }
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(rx))))
    }
}

#[tokio::test]
async fn creates_room_syncs_clock_and_sends_jam_commands() {
    let server = MockJamServer::default();
    let mock_state = server.state.clone();
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let incoming = TcpListenerStream::new(listener);
    tokio::spawn(async move {
        let _ = Server::builder()
            .add_service(JamServiceServer::new(server))
            .serve_with_incoming(incoming)
            .await;
    });

    let url = format!("http://{addr}");
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("jam.db")).await.expect("db");
    let creds = crate::credentials::CredentialStore::load(&database)
        .await
        .expect("creds");
    creds
        .update(|c| {
            c.hub.access_token = "test-token".into();
            c.hub.access_expires_at_unix = utils::unix_now() + 3600;
            c.hub.user_id = "user-42".into();
            c.hub.device_id = "device-local".into();
            c.hub.device_public_key = "cHVibGlj".into();
            c.hub.device_secret_key = "c2VjcmV0".into();
            c.hub.url = url.clone();
        })
        .await
        .expect("save creds");

    let mut settings = config::Settings::default();
    settings.hub.hub_url = url.clone();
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
    let hub = HubService::new(config_service.clone(), creds, session.clone());
    let jam = HubJamService::new(hub, session, library, catalog);

    let room = jam
        .create("Test Jam".into(), JamControlPolicy::Everyone, false)
        .await
        .expect("create jam");
    assert_eq!(room.invite_code, "JAM123");
    assert!(room.is_host);

    // Wait briefly for the JamStream to connect and complete the initial clock ping.
    let mut connected = false;
    for _ in 0..40 {
        let status = jam.status();
        if status.connected
            && status
                .active
                .as_ref()
                .is_some_and(|r| r.clock_offset_ms != 0)
        {
            connected = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        connected,
        "JamStream should connect and estimate clock offset"
    );

    jam.set_playback(0, true, 12_000)
        .await
        .expect("set playback");
    jam.remove_track("entry-9".into())
        .await
        .expect("remove track");
    tokio::time::sleep(Duration::from_millis(100)).await;

    {
        let guard = mock_state.lock().await;
        let pb = guard.last_playback.as_ref().expect("playback received");
        assert!(pb.playing);
        assert_eq!(pb.position_ms, 12_000);
        assert_eq!(guard.removed_entry.as_deref(), Some("entry-9"));
    }

    jam.leave().await.expect("leave");
    assert!(jam.status().active.is_none());
    assert_eq!(mock_state.lock().await.left_room.as_deref(), Some("room-1"));

    jam.create("Second".into(), JamControlPolicy::Everyone, false)
        .await
        .unwrap();
    config_service
        .edit(vec![config::SettingsEdit::Hub(config::HubEdit::HubUrl(
            config::DEFAULT_HUB_URL.into(),
        ))])
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while jam.status().active.is_some() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("switching to public sync leaves the self-hosted room");
    assert_eq!(
        jam.join("JAM123".into()).await.unwrap_err().code,
        ErrorCode::Unsupported
    );
    assert_eq!(
        jam.create("Blocked".into(), JamControlPolicy::Everyone, false)
            .await
            .unwrap_err()
            .code,
        ErrorCode::Unsupported
    );
}
