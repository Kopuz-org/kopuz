use super::*;
use hub_proto::tonic::Response;
use hub_proto::v1::auth_service_server::{AuthService, AuthServiceServer};
use hub_proto::v1::{
    BeginOauthResponse, Empty, ListDevicesResponse, ListPasskeysResponse, PasskeyChallengeResponse,
    RegisterDeviceRequest,
};
use std::sync::atomic::{AtomicBool, Ordering};

struct MockHub {
    force_expired_once: AtomicBool,
}

impl MockHub {
    fn sample_auth(&self, access: &str, refresh: &str, expires: i64) -> AuthResponse {
        AuthResponse {
            access_token: access.into(),
            access_expires_at_unix: expires,
            refresh_token: refresh.into(),
            refresh_expires_at_unix: expires + 86_400,
            user: Some(UserProfile {
                user_id: "user-1".into(),
                email: "alice@example.com".into(),
                email_verified: true,
                display_name: "Alice".into(),
                avatar_url: String::new(),
                has_password: true,
                linked_identities: vec![],
                created_at_unix: 100,
            }),
            device: Some(DeviceInfo {
                device_id: "dev-1".into(),
                name: "workstation".into(),
                platform: "linux".into(),
                public_key: vec![1, 2, 3],
                created_at_unix: 100,
                last_seen_at_unix: 120,
            }),
            linked_existing_account: false,
        }
    }
}

#[async_trait::async_trait]
impl AuthService for MockHub {
    async fn register_with_password(
        &self,
        _: Request<RegisterWithPasswordRequest>,
    ) -> Result<Response<AuthResponse>, Status> {
        Ok(Response::new(self.sample_auth(
            "access-1",
            "refresh-1",
            utils::unix_now() + 900,
        )))
    }

    async fn login_with_password(
        &self,
        _: Request<LoginWithPasswordRequest>,
    ) -> Result<Response<AuthResponse>, Status> {
        Ok(Response::new(self.sample_auth(
            "access-1",
            "refresh-1",
            utils::unix_now() + 900,
        )))
    }

    async fn begin_oauth(
        &self,
        _: Request<BeginOauthRequest>,
    ) -> Result<Response<BeginOauthResponse>, Status> {
        Ok(Response::new(BeginOauthResponse {
            authorization_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            state: "st-1".into(),
        }))
    }

    async fn complete_oauth(
        &self,
        _: Request<CompleteOauthRequest>,
    ) -> Result<Response<AuthResponse>, Status> {
        let mut auth = self.sample_auth("access-oauth", "refresh-oauth", utils::unix_now() + 900);
        auth.linked_existing_account = true;
        Ok(Response::new(auth))
    }

    async fn begin_passkey_registration(
        &self,
        _: Request<BeginPasskeyRegistrationRequest>,
    ) -> Result<Response<PasskeyChallengeResponse>, Status> {
        Ok(Response::new(PasskeyChallengeResponse {
            challenge_id: "ch-1".into(),
            options_json: "{}".into(),
        }))
    }

    async fn finish_passkey_registration(
        &self,
        req: Request<FinishPasskeyRegistrationRequest>,
    ) -> Result<Response<PasskeyInfo>, Status> {
        Ok(Response::new(PasskeyInfo {
            id: "pk-1".into(),
            name: req.into_inner().passkey_name,
            created_at_unix: 100,
            last_used_at_unix: 100,
        }))
    }

    async fn begin_passkey_login(
        &self,
        _: Request<BeginPasskeyLoginRequest>,
    ) -> Result<Response<PasskeyChallengeResponse>, Status> {
        Ok(Response::new(PasskeyChallengeResponse {
            challenge_id: "ch-login".into(),
            options_json: "{}".into(),
        }))
    }

    async fn finish_passkey_login(
        &self,
        _: Request<FinishPasskeyLoginRequest>,
    ) -> Result<Response<AuthResponse>, Status> {
        Ok(Response::new(self.sample_auth(
            "access-pk",
            "refresh-pk",
            utils::unix_now() + 900,
        )))
    }

    async fn list_passkeys(
        &self,
        _: Request<ListPasskeysRequest>,
    ) -> Result<Response<ListPasskeysResponse>, Status> {
        Ok(Response::new(ListPasskeysResponse {
            passkeys: vec![PasskeyInfo {
                id: "pk-1".into(),
                name: "YubiKey".into(),
                created_at_unix: 100,
                last_used_at_unix: 110,
            }],
        }))
    }

    async fn delete_passkey(
        &self,
        _: Request<DeletePasskeyRequest>,
    ) -> Result<Response<Empty>, Status> {
        Ok(Response::new(Empty {}))
    }

    async fn refresh_token(
        &self,
        req: Request<RefreshTokenRequest>,
    ) -> Result<Response<AuthResponse>, Status> {
        if req.into_inner().refresh_token != "refresh-1" {
            return Err(Status::unauthenticated("bad refresh token"));
        }
        Ok(Response::new(self.sample_auth(
            "access-2",
            "refresh-2",
            utils::unix_now() + 900,
        )))
    }

    async fn logout(&self, _: Request<LogoutRequest>) -> Result<Response<Empty>, Status> {
        Ok(Response::new(Empty {}))
    }

    async fn get_profile(
        &self,
        req: Request<GetProfileRequest>,
    ) -> Result<Response<UserProfile>, Status> {
        let auth = req
            .metadata()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        if self.force_expired_once.swap(false, Ordering::SeqCst) && auth == "Bearer access-1" {
            return Err(Status::unauthenticated("expired"));
        }
        if auth != "Bearer access-1" && auth != "Bearer access-2" {
            return Err(Status::unauthenticated("invalid token"));
        }
        Ok(Response::new(
            self.sample_auth("access-2", "refresh-2", utils::unix_now() + 900)
                .user
                .unwrap(),
        ))
    }

    async fn register_device(
        &self,
        _: Request<RegisterDeviceRequest>,
    ) -> Result<Response<DeviceInfo>, Status> {
        Ok(Response::new(
            self.sample_auth("a", "r", utils::unix_now() + 900)
                .device
                .unwrap(),
        ))
    }

    async fn list_devices(
        &self,
        _: Request<ListDevicesRequest>,
    ) -> Result<Response<ListDevicesResponse>, Status> {
        Ok(Response::new(ListDevicesResponse {
            devices: vec![
                DeviceInfo {
                    device_id: "dev-1".into(),
                    name: "workstation".into(),
                    platform: "linux".into(),
                    public_key: vec![],
                    created_at_unix: 100,
                    last_seen_at_unix: 120,
                },
                DeviceInfo {
                    device_id: "dev-2".into(),
                    name: "phone".into(),
                    platform: "android".into(),
                    public_key: vec![],
                    created_at_unix: 105,
                    last_seen_at_unix: 130,
                },
            ],
        }))
    }

    async fn revoke_device(
        &self,
        _: Request<RevokeDeviceRequest>,
    ) -> Result<Response<Empty>, Status> {
        Ok(Response::new(Empty {}))
    }
}

#[tokio::test]
async fn https_hub_connect_errors_instead_of_panicking() {
    // Port 1 refuses; before the provider was pinned, building the TLS
    // config panicked here because rustls had two providers to choose from.
    let result = Endpoint::from_static("https://127.0.0.1:1")
        .connect_timeout(Duration::from_secs(2))
        .tls_config(hub_tls_config())
        .unwrap()
        .connect()
        .await;
    assert!(result.is_err());
}

#[tokio::test]
async fn register_auto_refresh_devices_passkeys_and_logout() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let incoming = tokio_stream::wrappers::TcpListenerStream::new(listener);
    let server_task = tokio::spawn(async move {
        hub_proto::tonic::transport::Server::builder()
            .add_service(AuthServiceServer::new(MockHub {
                force_expired_once: AtomicBool::new(true),
            }))
            .serve_with_incoming(incoming)
            .await
            .unwrap();
    });

    let dir = tempfile::tempdir().unwrap();
    let database = db::init(&dir.path().join("hub.db")).await.unwrap();
    let credentials = CredentialStore::load(&database).await.unwrap();
    let mut settings = config::Settings::default();
    settings.hub.hub_url = format!("http://{addr}");
    let config_service = Arc::new(ConfigService::new(
        database.clone(),
        dir.path().join("settings.toml"),
        settings,
    ));
    let library = Arc::new(crate::LibraryService::new(
        database.clone(),
        config::Source::default(),
        Arc::new(radio::registry::StationRegistry::default()),
        dir.path().join("covers"),
    ));
    let player = player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
        .expect("headless player");
    let session =
        SessionHandle::spawn_with_player(library, player, crate::PlaybackServices::default());
    let hub = HubService::new(config_service, credentials.clone(), session);

    assert!(!hub.status().await.unwrap().signed_in);

    let registered = hub
        .register(
            "alice@example.com".into(),
            "password123".into(),
            "Alice".into(),
        )
        .await
        .unwrap();
    assert_eq!(registered.user.email, "alice@example.com");
    assert_eq!(registered.device.device_id, "dev-1");

    // First status call hits forced UNAUTHENTICATED on access-1 and transparently refreshes to access-2.
    let status = hub.status().await.unwrap();
    assert!(status.signed_in);
    assert_eq!(status.user.unwrap().display_name, "Alice");
    assert_eq!(credentials.snapshot().hub.access_token, "access-2");
    assert_eq!(credentials.snapshot().hub.refresh_token, "refresh-2");

    let devices = hub.list_devices().await.unwrap();
    assert_eq!(devices.len(), 2);
    assert!(devices[0].is_current);
    assert!(!devices[1].is_current);

    let passkeys = hub.list_passkeys().await.unwrap();
    assert_eq!(passkeys.len(), 1);
    assert_eq!(passkeys[0].name, "YubiKey");

    hub.logout().await.unwrap();
    assert!(!hub.status().await.unwrap().signed_in);
    assert!(credentials.snapshot().hub.access_token.is_empty());

    server_task.abort();
}

#[tokio::test]
async fn account_key_gates_encryption_and_moves_by_recovery_code() {
    let dir = tempfile::tempdir().unwrap();
    let database = db::init(&dir.path().join("hub.db")).await.unwrap();
    let credentials = CredentialStore::load(&database).await.unwrap();
    credentials
        .update(|c| {
            c.hub.url = config::DEFAULT_HUB_URL.into();
            c.hub.access_token = "access".into();
            c.hub.access_expires_at_unix = utils::unix_now() + 3600;
            c.hub.user_id = "user-1".into();
        })
        .await
        .unwrap();
    let config_service = Arc::new(ConfigService::new(
        database.clone(),
        dir.path().join("settings.toml"),
        config::Settings::default(),
    ));
    let library = Arc::new(crate::LibraryService::new(
        database.clone(),
        config::Source::default(),
        Arc::new(radio::registry::StationRegistry::default()),
        dir.path().join("covers"),
    ));
    let player = player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
        .expect("headless player");
    let session =
        SessionHandle::spawn_with_player(library, player, crate::PlaybackServices::default());
    let hub = HubService::new(config_service, credentials.clone(), session);

    assert!(!hub.account_key_status().await.unwrap().present);
    assert!(hub.e2ee_key("sync").is_err());

    let created = hub.create_account_key().await.unwrap();
    assert!(created.present);
    assert!(hub.is_sync_enabled());
    assert!(!hub.is_remote_control_enabled());
    assert_eq!(
        hub.require_self_hosted().await.unwrap_err().code,
        ErrorCode::Unsupported
    );
    assert_eq!(
        hub.begin_oauth(HubOauthProvider::Google, String::new(), String::new())
            .await
            .unwrap_err()
            .code,
        ErrorCode::Unsupported
    );
    assert_eq!(
        hub.begin_passkey_login(None).await.unwrap_err().code,
        ErrorCode::Unsupported
    );
    assert!(hub.create_account_key().await.is_err());
    let (_, sync_key) = hub.e2ee_key("sync").unwrap();
    let code = hub.export_account_key().await.unwrap();

    // Another account on this device must not reuse the key.
    credentials
        .update(|c| c.hub.user_id = "user-2".into())
        .await
        .unwrap();
    assert!(!hub.account_key_status().await.unwrap().present);
    assert!(hub.e2ee_key("sync").is_err());

    // The first account's code brings the same key over.
    credentials
        .update(|c| c.hub.user_id = "user-1".into())
        .await
        .unwrap();
    credentials
        .update(|c| c.hub.account_key.clear())
        .await
        .unwrap();
    assert!(hub.import_account_key("not a code".into()).await.is_err());
    let imported = hub.import_account_key(code).await.unwrap();
    assert_eq!(imported.fingerprint, created.fingerprint);
    assert_eq!(hub.e2ee_key("sync").unwrap().1, sync_key);

    // Signing out keeps the key for the next sign-in to the same account.
    credentials.update(|c| c.hub.clear_session()).await.unwrap();
    assert!(!credentials.snapshot().hub.account_key.is_empty());
}
