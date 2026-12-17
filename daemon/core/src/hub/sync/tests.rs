use super::*;
use std::pin::Pin;

use hub_proto::tonic::transport::Server;
use hub_proto::tonic::{Request, Response, Status};
use hub_proto::v1::sync_service_server::{SyncService, SyncServiceServer};
use hub_proto::v1::{
    GetSnapshotRequest, PullOpsResponse, PushOpsResponse, PutSnapshotRequest, SnapshotMeta,
    SnapshotResponse,
};
use tokio::net::TcpListener;
use tokio_stream::Stream;
use tokio_stream::wrappers::TcpListenerStream;

#[derive(Default)]
struct MockSyncStore {
    snapshot: SnapshotResponse,
    ops: Vec<EncryptedOp>,
}

#[derive(Clone, Default)]
struct MockSyncServer {
    store: Arc<AsyncMutex<MockSyncStore>>,
    watch_started: Arc<tokio::sync::Notify>,
}

#[hub_proto::tonic::async_trait]
impl SyncService for MockSyncServer {
    type WatchOpsStream = Pin<Box<dyn Stream<Item = Result<EncryptedOp, Status>> + Send>>;

    async fn push_ops(
        &self,
        request: Request<PushOpsRequest>,
    ) -> Result<Response<PushOpsResponse>, Status> {
        let req = request.into_inner();
        let mut guard = self.store.lock().await;
        let mut accepted = 0u32;
        let mut dedup = 0u32;
        for op in req.ops {
            if guard
                .ops
                .iter()
                .any(|e| e.device_id == req.device_id && e.client_seq == op.client_seq)
            {
                dedup += 1;
                continue;
            }
            let seq = (guard.ops.len() as u64) + 1;
            guard.ops.push(EncryptedOp {
                server_seq: seq,
                device_id: req.device_id.clone(),
                client_seq: op.client_seq,
                hlc_ms: op.hlc_ms,
                namespace: op.namespace,
                ciphertext: op.ciphertext,
                nonce: op.nonce,
                key_version: op.key_version,
                received_at_unix_ms: unix_now_ms(),
            });
            accepted += 1;
        }
        let highest = guard.ops.last().map(|o| o.server_seq).unwrap_or(0);
        Ok(Response::new(PushOpsResponse {
            highest_server_seq: highest,
            accepted_count: accepted,
            deduplicated_count: dedup,
        }))
    }

    async fn pull_ops(
        &self,
        request: Request<PullOpsRequest>,
    ) -> Result<Response<PullOpsResponse>, Status> {
        let req = request.into_inner();
        let guard = self.store.lock().await;
        let ops: Vec<EncryptedOp> = guard
            .ops
            .iter()
            .filter(|o| o.server_seq > req.since_server_seq)
            .cloned()
            .collect();
        let latest = guard.ops.last().map(|o| o.server_seq).unwrap_or(0);
        Ok(Response::new(PullOpsResponse {
            ops,
            latest_server_seq: latest,
            has_more: false,
        }))
    }

    async fn watch_ops(
        &self,
        _request: Request<WatchOpsRequest>,
    ) -> Result<Response<Self::WatchOpsStream>, Status> {
        self.watch_started.notify_one();
        std::future::pending().await
    }

    async fn put_snapshot(
        &self,
        request: Request<PutSnapshotRequest>,
    ) -> Result<Response<SnapshotMeta>, Status> {
        let req = request.into_inner();
        let meta = SnapshotMeta {
            kind: req.kind,
            device_id: req.device_id,
            key_version: req.key_version,
            ..Default::default()
        };
        self.store.lock().await.snapshot = SnapshotResponse {
            found: true,
            meta: Some(meta.clone()),
            ciphertext: req.ciphertext,
            nonce: req.nonce,
        };
        Ok(Response::new(meta))
    }

    async fn get_snapshot(
        &self,
        _request: Request<GetSnapshotRequest>,
    ) -> Result<Response<SnapshotResponse>, Status> {
        Ok(Response::new(self.store.lock().await.snapshot.clone()))
    }
}

async fn build_device(
    url: &str,
    device_id: &str,
) -> (tempfile::TempDir, db::Db, Arc<HubSyncService>) {
    let dir = tempfile::tempdir().expect("tempdir");
    let database = db::init(&dir.path().join("sync.db")).await.expect("db");
    let creds = crate::credentials::CredentialStore::load(&database)
        .await
        .expect("creds");
    creds
        .update(|c| {
            c.hub.access_token = "test-token".into();
            c.hub.access_expires_at_unix = utils::unix_now() + 3600;
            c.hub.user_id = "user-99".into();
            c.hub.account_key = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE".into();
            c.hub.account_key_user_id = "user-99".into();
            c.hub.device_id = device_id.into();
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
        format!("hub_url = {url:?}\n"),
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
        library,
        player,
        crate::PlaybackServices {
            settings,
            ..Default::default()
        },
    );
    config_service.attach_session(session.clone());
    let hub = HubService::new(config_service, creds, session.clone());
    let sync = HubSyncService::new(hub, database.clone(), session);
    (dir, database, sync)
}

async fn attach_test_profile(sync: &HubSyncService, seed: bool) -> Arc<crate::SourceService> {
    let sources = crate::SourceService::new(
        sync.db.clone(),
        sync.session.clone(),
        sync.hub.config.clone(),
        sync.session.sources(),
    );
    let prefs = crate::PrefsService::new(sync.db.clone(), sync.session.clone());
    if seed {
        sync.hub
            .config
            .edit(vec![
                config::SettingsEdit::Ui(config::UiEdit::Theme("ocean".into())),
                config::SettingsEdit::Ui(config::UiEdit::CustomThemes(
                    config::CustomThemeOp::Put {
                        name: "ocean".into(),
                        theme: config::CustomTheme {
                            name: "Ocean".into(),
                            ..Default::default()
                        },
                    },
                )),
                config::SettingsEdit::Ui(config::UiEdit::CustomFontPath("/local/font".into())),
                config::SettingsEdit::Hub(config::HubEdit::HubPublicRemoteControlEnabled(true)),
            ])
            .await
            .unwrap();
        sources
            .mutate(|s| {
                let mut yt = config::SavedServer::new(
                    "Music".into(),
                    String::new(),
                    config::MusicService::YtMusic,
                );
                yt.yt_profile = Some("local-profile".into());
                yt.account = Some("private-account".into());
                s.servers.push(yt);
                s.servers.push(config::SavedServer::new(
                    "Spotify".into(),
                    "client123".into(),
                    config::MusicService::Spotify,
                ));
            })
            .await
            .unwrap();
        prefs
            .set(
                "gpui",
                vec![
                    api::PrefEntry {
                        key: "accent".into(),
                        value: Some("\"blue\"".into()),
                    },
                    api::PrefEntry {
                        key: "window".into(),
                        value: Some("{}".into()),
                    },
                ],
            )
            .await
            .unwrap();
    }
    sync.attach_profile(crate::hub::profile::ProfileSync::new(
        prefs,
        sources.clone(),
        Arc::new(crate::PluginService::default()),
    ));
    sources
}

async fn check_profile(sync: &HubSyncService, sources: &crate::SourceService) {
    let restored = sync.hub.config.snapshot().await;
    assert_eq!(restored.ui.theme, "ocean");
    assert_eq!(restored.ui.custom_themes["ocean"].name, "Ocean");
    assert!(restored.ui.custom_font_path.is_empty());
    assert!(!restored.hub.hub_public_remote_control_enabled);
    let providers = sources.snapshot().await;
    assert_eq!(providers.servers.len(), 2);
    assert_eq!(providers.servers[0].service, config::MusicService::YtMusic);
    assert!(providers.servers[0].yt_profile.is_none() && providers.servers[0].account.is_none());
    assert_eq!(providers.servers[1].url, "client123");
    assert_eq!(
        sync.db.frontend_prefs("gpui").await.unwrap(),
        vec![("accent".into(), "\"blue\"".into())]
    );
    assert!(sync.db.frontend_prefs("legacy").await.unwrap().is_empty());
}

#[tokio::test]
async fn another_gpui_device_restores_only_portable_settings() {
    let server = MockSyncServer::default();
    let url = serve_sync(server.clone()).await;
    let (_dir_a, _a, first) = build_device(&url, "device-a").await;
    let (_dir_b, _b, second) = build_device(&url, "device-b").await;
    attach_test_profile(&first, true).await;
    let sources = attach_test_profile(&second, false).await;
    first.profile.get().unwrap().sync(&first.hub).await.unwrap();
    let encrypted = server.store.lock().await.snapshot.clone();
    assert!(encrypted.found);
    assert!(
        !encrypted
            .ciphertext
            .windows(5)
            .any(|chunk| chunk == b"ocean")
    );
    let target = second.profile.get().unwrap();
    target.sync(&second.hub).await.unwrap();
    target.sync(&second.hub).await.unwrap();
    check_profile(&second, &sources).await;
    assert_eq!(server.store.lock().await.snapshot.nonce, encrypted.nonce);
}

async fn serve_sync(server: MockSyncServer) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let incoming = TcpListenerStream::new(listener);
    tokio::spawn(async move {
        let _ = Server::builder()
            .add_service(SyncServiceServer::new(server))
            .serve_with_incoming(incoming)
            .await;
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn pending_watch_does_not_block_local_favorites() {
    let server = MockSyncServer::default();
    let url = serve_sync(server.clone()).await;
    let (_dir, db, sync) = build_device(&url, "device-a").await;
    let worker = sync.spawn();
    tokio::time::timeout(Duration::from_secs(5), async {
        server.watch_started.notified().await;
        db.set_favorite(Source::default().as_str(), "first-song", true)
            .await
            .unwrap();
        sync.session.invalidate(Table::Favorites);
        while server.store.lock().await.ops.is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("a favorite must sync before the first watch response");
    worker.abort();
    assert_eq!(server.store.lock().await.ops[0].namespace, NS_FAVORITES);
}

#[tokio::test]
async fn e2ee_sync_pushes_ciphertext_and_converges_on_peer_device() {
    let server = MockSyncServer::default();
    let store = server.store.clone();
    let url = serve_sync(server).await;

    let (_dir_a, db_a, sync_a) = build_device(&url, "device-a").await;
    let (_dir_b, db_b, sync_b) = build_device(&url, "device-b").await;

    // Establish initial empty baseline on Device A, then add a favorite.
    sync_a.capture_local_changes().await.expect("baseline a");
    let local = Source::default();
    db_a.set_favorite(local.as_str(), "secret-track-key", true)
        .await
        .expect("fav on a");

    let status_a = sync_a.sync_now().await.expect("sync a");
    assert_eq!(status_a.pending_ops, 0);
    assert_eq!(status_a.last_server_seq, 1);

    // Verify the server received ciphertext that never leaks the plaintext track key.
    {
        let guard = store.lock().await;
        assert_eq!(guard.ops.len(), 1);
        assert!(
            !guard.ops[0]
                .ciphertext
                .windows("secret-track-key".len())
                .any(|w| w == b"secret-track-key"),
            "ciphertext must not contain plaintext track key"
        );
    }

    // Device B pulls, decrypts, and applies the favorite locally.
    let status_b = sync_b.sync_now().await.expect("sync b");
    assert_eq!(status_b.last_server_seq, 1);
    assert!(
        db_b.is_favorite(local.as_str(), "secret-track-key")
            .await
            .expect("check fav on b")
    );
}
