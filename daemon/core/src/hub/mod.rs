//! Kopuzer hub client & authentication service.
//!
//! Owns the gRPC channel to the configured Kopuzer hub (`settings.hub.hub_url`),
//! persists JWT/refresh tokens and device key material in [`CredentialStore`],
//! rotates access tokens transparently on expiry or `UNAUTHENTICATED`, and drives
//! password, OAuth (loopback PKCE + explicit), and Passkey flows.

pub(crate) mod crypto;
pub(crate) mod jam;
pub(crate) mod profile;
pub(crate) mod remote;
pub(crate) mod sync;

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use api::{
    ApiError, ErrorCode, ErrorReason, HubAccountKeyStatus, HubAuthResult, HubDeviceInfo,
    HubLinkedIdentity, HubOauthCompleteRequest, HubOauthProvider, HubOauthStart,
    HubPasskeyChallenge, HubPasskeyInfo, HubStatus, HubUserProfile, Table,
};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hub_proto::tonic::metadata::MetadataValue;
use hub_proto::tonic::transport::{Channel, ClientTlsConfig, Endpoint};
use hub_proto::tonic::{Code, Request, Status};
use hub_proto::v1::auth_service_client::AuthServiceClient;
use hub_proto::v1::{
    AuthResponse, BeginOauthRequest, BeginPasskeyLoginRequest, BeginPasskeyRegistrationRequest,
    CompleteOauthRequest, DeletePasskeyRequest, DeviceInfo, FinishPasskeyLoginRequest,
    FinishPasskeyRegistrationRequest, GetProfileRequest, LinkedIdentity, ListDevicesRequest,
    ListPasskeysRequest, LoginWithPasswordRequest, LogoutRequest, OauthProvider, PasskeyInfo,
    RefreshTokenRequest, RegisterWithPasswordRequest, RevokeDeviceRequest, UserProfile,
};
use rand::RngExt;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

use crate::config_service::ConfigService;
use crate::credentials::CredentialStore;
use crate::session::SessionHandle;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const OAUTH_TIMEOUT: Duration = Duration::from_secs(180);
const REFRESH_MARGIN_SECS: i64 = 30;

pub(super) fn unix_now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub(super) fn unix_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// TLS settings for an `https://` hub.
///
/// tonic builds its rustls config from the process-wide crypto provider, and
/// this binary links rustls with both `ring` and `aws-lc-rs`, so rustls cannot
/// pick one and panics inside the request. The panic resets the API stream, so
/// the frontend only sees "h2 protocol error". Install `ring` (what tonic's
/// `tls` feature uses) unless something else already chose a provider.
fn hub_tls_config() -> ClientTlsConfig {
    static PROVIDER: std::sync::Once = std::sync::Once::new();
    PROVIDER.call_once(|| {
        if rustls::crypto::CryptoProvider::get_default().is_none() {
            let _ = rustls::crypto::ring::default_provider().install_default();
        }
    });
    ClientTlsConfig::new().with_webpki_roots()
}

pub struct HubService {
    config: Arc<ConfigService>,
    credentials: CredentialStore,
    session: SessionHandle,
    channel: Mutex<Option<(String, Channel)>>,
    stream_channel: Mutex<Option<(String, Channel)>>,
    refresh_lock: Mutex<()>,
}

impl HubService {
    pub fn new(
        config: Arc<ConfigService>,
        credentials: CredentialStore,
        session: SessionHandle,
    ) -> Arc<Self> {
        Arc::new(Self {
            config,
            credentials,
            session,
            channel: Mutex::new(None),
            stream_channel: Mutex::new(None),
            refresh_lock: Mutex::new(()),
        })
    }

    pub(crate) fn is_signed_in(&self) -> bool {
        let configured = self
            .session
            .settings_watch()
            .borrow()
            .hub
            .hub_url
            .trim()
            .trim_end_matches('/')
            .to_string();
        let hub_url = if configured.is_empty() {
            config::DEFAULT_HUB_URL
        } else {
            configured.as_str()
        };
        let snap = self.credentials.snapshot().hub;
        (!snap.access_token.is_empty() || !snap.refresh_token.is_empty()) && snap.url == hub_url
    }

    pub(crate) fn is_remote_control_enabled(&self) -> bool {
        self.is_signed_in()
            && self.account_key().is_some()
            && self
                .session
                .settings_watch()
                .borrow()
                .hub
                .remote_control_enabled()
    }

    pub(crate) fn is_sync_enabled(&self) -> bool {
        self.is_signed_in()
            && self.account_key().is_some()
            && self.session.settings_watch().borrow().hub.hub_sync_enabled
    }

    pub(crate) fn current_user_id(&self) -> Option<String> {
        let user_id = self.credentials.snapshot().hub.user_id;
        (!user_id.is_empty()).then_some(user_id)
    }

    /// The signed-in account's end-to-end key, if this device holds one. A key
    /// saved for a different account does not count.
    fn account_key(&self) -> Option<[u8; crypto::ACCOUNT_KEY_LEN]> {
        let hub = self.credentials.snapshot().hub;
        if hub.user_id.is_empty() || hub.account_key_user_id != hub.user_id {
            return None;
        }
        URL_SAFE_NO_PAD
            .decode(hub.account_key.as_bytes())
            .ok()?
            .try_into()
            .ok()
    }

    pub(crate) fn e2ee_key(&self, domain: &str) -> Result<(String, [u8; 32]), ApiError> {
        let user_id = self.credentials.snapshot().hub.user_id;
        if user_id.is_empty() {
            return Err(ApiError::new(
                ErrorCode::SourceAuthExpired,
                "not signed in to Kopuzer hub",
            ));
        }
        let account_key = self.account_key().ok_or_else(|| {
            ApiError::invalid_input("set up this device's Kopuzer encryption key first")
        })?;
        Ok((user_id, crypto::derive_domain_key(&account_key, domain)))
    }

    pub async fn account_key_status(&self) -> Result<HubAccountKeyStatus, ApiError> {
        Ok(HubAccountKeyStatus {
            present: self.account_key().is_some(),
            fingerprint: self
                .account_key()
                .map(|key| crypto::account_key_fingerprint(&key))
                .unwrap_or_default(),
        })
    }

    /// For the account's first device. Refuses to replace a key this device
    /// already holds, since that would orphan everything encrypted with it.
    pub async fn create_account_key(&self) -> Result<HubAccountKeyStatus, ApiError> {
        if self.account_key().is_some() {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "this device already has an encryption key for this account",
            ));
        }
        self.save_account_key(&crypto::generate_account_key())
            .await?;
        self.account_key_status().await
    }

    pub async fn import_account_key(&self, code: String) -> Result<HubAccountKeyStatus, ApiError> {
        let key = crypto::decode_recovery_code(&code)?;
        self.save_account_key(&key).await?;
        self.account_key_status().await
    }

    pub async fn export_account_key(&self) -> Result<String, ApiError> {
        let key = self
            .account_key()
            .ok_or_else(|| ApiError::not_found("this device has no encryption key to export"))?;
        Ok(crypto::encode_recovery_code(&key))
    }

    async fn save_account_key(&self, key: &[u8; crypto::ACCOUNT_KEY_LEN]) -> Result<(), ApiError> {
        let user_id = self.current_user_id().ok_or_else(|| {
            ApiError::new(ErrorCode::SourceAuthExpired, "not signed in to Kopuzer hub")
        })?;
        let encoded = URL_SAFE_NO_PAD.encode(key);
        self.credentials
            .update(|creds| {
                creds.hub.account_key = encoded;
                creds.hub.account_key_user_id = user_id;
            })
            .await
            .map_err(|error| ApiError::internal(format!("saving hub encryption key: {error}")))?;
        // Wakes the remote and sync loops, which idle until a key exists.
        self.session.invalidate(Table::Hub);
        Ok(())
    }

    pub(crate) async fn hub_url(&self) -> String {
        let configured = self
            .config
            .view()
            .await
            .map(|view| view.settings.hub.hub_url)
            .unwrap_or_default();
        let trimmed = configured.trim().trim_end_matches('/').to_string();
        if trimmed.is_empty() {
            config::DEFAULT_HUB_URL.to_string()
        } else {
            trimmed
        }
    }

    async fn require_self_hosted(&self) -> Result<(), ApiError> {
        if config::is_public_hub(&self.hub_url().await) {
            return Err(ApiError::unsupported(
                "This feature requires a self-hosted Kopuzer server.",
            ));
        }
        Ok(())
    }

    pub(crate) async fn channel(&self) -> Result<(String, Channel), ApiError> {
        let url = self.hub_url().await;
        let mut guard = self.channel.lock().await;
        if let Some((cached_url, channel)) = guard.as_ref()
            && cached_url == &url
        {
            return Ok((url, channel.clone()));
        }

        let mut endpoint = Endpoint::from_shared(url.clone())
            .map_err(|error| ApiError::invalid_input(format!("invalid hub URL: {error}")))?
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT);

        if url.starts_with("https://") {
            endpoint = endpoint
                .tls_config(hub_tls_config())
                .map_err(|error| ApiError::internal(format!("hub TLS setup failed: {error}")))?;
        }

        let channel = endpoint.connect().await.map_err(|error| {
            ApiError::new(
                ErrorCode::SourceUnreachable,
                format!("could not connect to Kopuzer hub at {url}: {error}"),
            )
        })?;
        *guard = Some((url.clone(), channel.clone()));
        Ok((url, channel))
    }

    /// Long-lived channel for bidirectional streams (`ConnectDevice`, `JamStream`,
    /// `WatchOps`) with HTTP/2 keepalive and no per-request total timeout.
    pub(crate) async fn stream_channel(&self) -> Result<(String, Channel), ApiError> {
        let url = self.hub_url().await;
        let mut guard = self.stream_channel.lock().await;
        if let Some((cached_url, channel)) = guard.as_ref()
            && cached_url == &url
        {
            return Ok((url, channel.clone()));
        }

        let mut endpoint = Endpoint::from_shared(url.clone())
            .map_err(|error| ApiError::invalid_input(format!("invalid hub URL: {error}")))?
            .connect_timeout(CONNECT_TIMEOUT)
            .http2_keep_alive_interval(Duration::from_secs(30))
            .keep_alive_timeout(Duration::from_secs(10))
            .keep_alive_while_idle(true);

        if url.starts_with("https://") {
            endpoint = endpoint
                .tls_config(hub_tls_config())
                .map_err(|error| ApiError::internal(format!("hub TLS setup failed: {error}")))?;
        }

        let channel = endpoint.connect().await.map_err(|error| {
            ApiError::new(
                ErrorCode::SourceUnreachable,
                format!("could not connect to Kopuzer hub at {url}: {error}"),
            )
        })?;
        *guard = Some((url.clone(), channel.clone()));
        Ok((url, channel))
    }

    async fn auth_client(&self) -> Result<(String, AuthServiceClient<Channel>), ApiError> {
        let (url, channel) = self.channel().await?;
        Ok((url, AuthServiceClient::new(channel)))
    }

    /// Ensure this installation has a stable device ID and 32-byte keypair stored in
    /// `CredentialStore`.
    pub(crate) async fn ensure_device_identity(
        &self,
    ) -> Result<(String, String, String, Vec<u8>), ApiError> {
        let snap = self.credentials.snapshot().hub;
        let (device_id, public_key_b64) = if !snap.device_id.is_empty()
            && !snap.device_public_key.is_empty()
        {
            (snap.device_id, snap.device_public_key)
        } else {
            let device_id = if snap.device_id.is_empty() {
                uuid::Uuid::new_v4().to_string()
            } else {
                snap.device_id
            };
            let (public_b64, secret_b64) =
                if snap.device_public_key.is_empty() || snap.device_secret_key.is_empty() {
                    let mut secret = [0u8; 32];
                    rand::rng().fill(&mut secret);
                    let public: [u8; 32] = Sha256::digest(secret).into();
                    (
                        URL_SAFE_NO_PAD.encode(public),
                        URL_SAFE_NO_PAD.encode(secret),
                    )
                } else {
                    (snap.device_public_key, snap.device_secret_key)
                };
            let saved_id = device_id.clone();
            let saved_pub = public_b64.clone();
            let saved_sec = secret_b64.clone();
            self.credentials
                .update(|creds| {
                    creds.hub.device_id = saved_id;
                    creds.hub.device_public_key = saved_pub;
                    creds.hub.device_secret_key = saved_sec;
                })
                .await
                .map_err(|error| ApiError::internal(format!("saving device identity: {error}")))?;
            (device_id, public_b64)
        };

        let public_key = URL_SAFE_NO_PAD
            .decode(public_key_b64.as_bytes())
            .unwrap_or_default();
        Ok((
            device_id,
            detect_device_name(),
            std::env::consts::OS.to_string(),
            public_key,
        ))
    }

    async fn persist_auth(
        &self,
        hub_url: &str,
        response: &AuthResponse,
    ) -> Result<HubAuthResult, ApiError> {
        let user = response
            .user
            .as_ref()
            .map(profile_from_hub)
            .unwrap_or_default();
        let device_id = response
            .device
            .as_ref()
            .map(|d| d.device_id.clone())
            .unwrap_or_default();
        let device = response
            .device
            .as_ref()
            .map(|d| device_from_hub(d, &device_id))
            .unwrap_or_default();

        let access = response.access_token.clone();
        let refresh = response.refresh_token.clone();
        let expires_at = response.access_expires_at_unix;
        let user_id = user.user_id.clone();
        let email = user.email.clone();
        let display_name = user.display_name.clone();
        let saved_device_id = device_id.clone();
        let saved_url = hub_url.to_string();

        self.credentials
            .update(|creds| {
                creds.hub.access_token = access;
                creds.hub.refresh_token = refresh;
                creds.hub.access_expires_at_unix = expires_at;
                creds.hub.user_id = user_id;
                creds.hub.email = email;
                creds.hub.display_name = display_name;
                if !saved_device_id.is_empty() {
                    creds.hub.device_id = saved_device_id;
                }
                creds.hub.url = saved_url;
            })
            .await
            .map_err(|error| ApiError::internal(format!("saving hub session: {error}")))?;

        self.session.invalidate(Table::Hub);
        Ok(HubAuthResult {
            user,
            device,
            linked_existing_account: response.linked_existing_account,
        })
    }

    async fn clear_session(&self) {
        if let Err(error) = self
            .credentials
            .update(|creds| creds.hub.clear_session())
            .await
        {
            tracing::warn!(%error, "failed to clear hub session credentials");
        }
        self.session.invalidate(Table::Hub);
    }

    /// Returns a valid bearer token for the active `hub_url`, proactively refreshing
    /// when close to expiry.
    pub(crate) async fn access_token(&self) -> Result<String, ApiError> {
        let url = self.hub_url().await;
        let snap = self.credentials.snapshot().hub;
        if snap.access_token.is_empty() && snap.refresh_token.is_empty() {
            return Err(ApiError::new(
                ErrorCode::SourceAuthExpired,
                "not signed in to Kopuzer hub",
            ));
        }
        if snap.url != url {
            return Err(ApiError::new(
                ErrorCode::SourceAuthExpired,
                "hub URL changed; sign in again",
            ));
        }
        let now = utils::unix_now();
        if !snap.access_token.is_empty()
            && (snap.access_expires_at_unix == 0
                || now + REFRESH_MARGIN_SECS < snap.access_expires_at_unix)
        {
            return Ok(snap.access_token);
        }
        self.refresh_access_token(&snap.access_token).await
    }

    /// Serialized refresh so concurrent requests never double-spend a single-use
    /// rotating refresh token.
    pub(crate) async fn refresh_access_token(
        &self,
        failed_access_token: &str,
    ) -> Result<String, ApiError> {
        let _guard = self.refresh_lock.lock().await;
        let snap = self.credentials.snapshot().hub;
        if !snap.access_token.is_empty()
            && snap.access_token != failed_access_token
            && (snap.access_expires_at_unix == 0
                || utils::unix_now() + REFRESH_MARGIN_SECS < snap.access_expires_at_unix)
        {
            return Ok(snap.access_token);
        }
        if snap.refresh_token.is_empty() {
            self.clear_session().await;
            return Err(ApiError::new(
                ErrorCode::SourceAuthExpired,
                "hub session expired; sign in again",
            ));
        }
        let (url, mut client) = self.auth_client().await?;
        if snap.url != url {
            return Err(ApiError::new(
                ErrorCode::SourceAuthExpired,
                "hub URL changed; sign in again",
            ));
        }
        let response = match client
            .refresh_token(RefreshTokenRequest {
                refresh_token: snap.refresh_token,
            })
            .await
        {
            Ok(resp) => resp.into_inner(),
            Err(status) => {
                if status.code() == Code::Unauthenticated {
                    self.clear_session().await;
                }
                return Err(map_hub_status(status));
            }
        };
        let next_token = response.access_token.clone();
        self.persist_auth(&url, &response).await?;
        Ok(next_token)
    }

    pub(crate) async fn authed_channel_rpc<T, F, Fut>(&self, mut call: F) -> Result<T, ApiError>
    where
        F: FnMut(Channel, String) -> Fut,
        Fut: std::future::Future<Output = Result<T, Status>>,
    {
        let token = self.access_token().await?;
        let (_, channel) = self.channel().await?;
        match call(channel, token.clone()).await {
            Ok(value) => Ok(value),
            Err(status) if status.code() == Code::Unauthenticated => {
                let refreshed = self.refresh_access_token(&token).await?;
                let (_, channel) = self.channel().await?;
                call(channel, refreshed).await.map_err(map_hub_status)
            }
            Err(status) => Err(map_hub_status(status)),
        }
    }

    async fn authed_rpc<T, F, Fut>(&self, mut call: F) -> Result<T, ApiError>
    where
        F: FnMut(AuthServiceClient<Channel>, String) -> Fut,
        Fut: std::future::Future<Output = Result<T, Status>>,
    {
        self.authed_channel_rpc(move |channel, token| call(AuthServiceClient::new(channel), token))
            .await
    }

    pub async fn status(&self) -> Result<HubStatus, ApiError> {
        let hub_url = self.hub_url().await;
        let snap = self.credentials.snapshot().hub;
        let has_session = (!snap.access_token.is_empty() || !snap.refresh_token.is_empty())
            && snap.url == hub_url;
        if !has_session {
            return Ok(HubStatus {
                signed_in: false,
                hub_url,
                device_id: snap.device_id,
                user: None,
            });
        }

        match self
            .authed_rpc(|mut client, token| async move {
                let req = authed_request(GetProfileRequest {}, &token)?;
                client.get_profile(req).await.map(|r| r.into_inner())
            })
            .await
        {
            Ok(profile) => {
                let user = profile_from_hub(&profile);
                Ok(HubStatus {
                    signed_in: true,
                    hub_url,
                    device_id: self.credentials.snapshot().hub.device_id,
                    user: Some(user),
                })
            }
            Err(error) if error.code == ErrorCode::SourceAuthExpired => Ok(HubStatus {
                signed_in: false,
                hub_url,
                device_id: self.credentials.snapshot().hub.device_id,
                user: None,
            }),
            Err(error) => {
                tracing::debug!(%error, "hub profile fetch failed; returning cached identity");
                let cached = (!snap.user_id.is_empty() || !snap.email.is_empty()).then_some(
                    HubUserProfile {
                        user_id: snap.user_id,
                        email: snap.email,
                        display_name: snap.display_name,
                        ..Default::default()
                    },
                );
                Ok(HubStatus {
                    signed_in: true,
                    hub_url,
                    device_id: snap.device_id,
                    user: cached,
                })
            }
        }
    }

    pub async fn register(
        &self,
        email: String,
        password: String,
        display_name: String,
    ) -> Result<HubAuthResult, ApiError> {
        let email = email.trim().to_string();
        if email.is_empty() || password.is_empty() {
            return Err(ApiError::invalid_input("email and password are required"));
        }
        let (_, device_name, device_platform, device_public_key) =
            self.ensure_device_identity().await?;
        let (url, mut client) = self.auth_client().await?;
        let response = client
            .register_with_password(RegisterWithPasswordRequest {
                email,
                password,
                display_name: display_name.trim().to_string(),
                device_name,
                device_platform,
                device_public_key,
            })
            .await
            .map_err(map_hub_status)?
            .into_inner();
        self.persist_auth(&url, &response).await
    }

    pub async fn login(&self, email: String, password: String) -> Result<HubAuthResult, ApiError> {
        let email = email.trim().to_string();
        if email.is_empty() || password.is_empty() {
            return Err(ApiError::invalid_input("email and password are required"));
        }
        let (device_id, device_name, device_platform, device_public_key) =
            self.ensure_device_identity().await?;
        let (url, mut client) = self.auth_client().await?;
        let response = client
            .login_with_password(LoginWithPasswordRequest {
                email,
                password,
                device_id,
                device_name,
                device_platform,
                device_public_key,
            })
            .await
            .map_err(map_hub_status)?
            .into_inner();
        self.persist_auth(&url, &response).await
    }

    pub async fn begin_oauth(
        &self,
        provider: HubOauthProvider,
        redirect_uri: String,
        code_challenge: String,
    ) -> Result<HubOauthStart, ApiError> {
        self.require_self_hosted().await?;
        let (_, mut client) = self.auth_client().await?;
        let response = client
            .begin_oauth(BeginOauthRequest {
                provider: oauth_provider_to_hub(provider) as i32,
                redirect_uri,
                code_challenge,
            })
            .await
            .map_err(map_hub_status)?
            .into_inner();
        Ok(HubOauthStart {
            authorization_url: response.authorization_url,
            state: response.state,
        })
    }

    pub async fn complete_oauth(
        &self,
        request: HubOauthCompleteRequest,
    ) -> Result<HubAuthResult, ApiError> {
        self.require_self_hosted().await?;
        let (device_id, device_name, device_platform, device_public_key) =
            self.ensure_device_identity().await?;
        let (url, mut client) = self.auth_client().await?;
        let response = client
            .complete_oauth(CompleteOauthRequest {
                provider: oauth_provider_to_hub(request.provider) as i32,
                code: request.code,
                redirect_uri: request.redirect_uri,
                state: request.state,
                code_verifier: request.code_verifier,
                id_token: request.id_token,
                access_token: request.access_token,
                display_name_hint: request.display_name_hint,
                device_id,
                device_name,
                device_platform,
                device_public_key,
            })
            .await
            .map_err(map_hub_status)?
            .into_inner();
        self.persist_auth(&url, &response).await
    }

    /// Runs the full desktop browser OAuth PKCE flow with a temporary loopback
    /// HTTP listener on `127.0.0.1:<ephemeral>`.
    pub async fn oauth_login(&self, provider: HubOauthProvider) -> Result<HubAuthResult, ApiError> {
        self.require_self_hosted().await?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.map_err(|error| {
            ApiError::internal(format!("bind OAuth loopback listener: {error}"))
        })?;
        let port = listener
            .local_addr()
            .map_err(|error| ApiError::internal(format!("loopback local addr: {error}")))?
            .port();
        let redirect_uri = format!("http://127.0.0.1:{port}/callback");

        let mut verifier_bytes = [0u8; 32];
        rand::rng().fill(&mut verifier_bytes);
        let code_verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);
        let code_challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(code_verifier.as_bytes()));

        let start = self
            .begin_oauth(provider, redirect_uri.clone(), code_challenge)
            .await?;

        if webbrowser::open(&start.authorization_url).is_err() {
            return Err(
                ApiError::internal("could not open system browser for OAuth sign-in")
                    .because(ErrorReason::BrowserNotOpened),
            );
        }

        let (code, returned_state) = accept_oauth_callback(listener).await?;
        if !start.state.is_empty() && returned_state != start.state {
            return Err(ApiError::invalid_input("OAuth state mismatch"));
        }

        self.complete_oauth(HubOauthCompleteRequest {
            provider,
            code,
            redirect_uri,
            state: returned_state,
            code_verifier,
            id_token: String::new(),
            access_token: String::new(),
            display_name_hint: String::new(),
        })
        .await
    }

    pub async fn begin_passkey_registration(
        &self,
        passkey_name: String,
    ) -> Result<HubPasskeyChallenge, ApiError> {
        self.require_self_hosted().await?;
        let resp = self
            .authed_rpc(|mut client, token| {
                let passkey_name = passkey_name.clone();
                async move {
                    let req =
                        authed_request(BeginPasskeyRegistrationRequest { passkey_name }, &token)?;
                    client
                        .begin_passkey_registration(req)
                        .await
                        .map(|r| r.into_inner())
                }
            })
            .await?;
        Ok(HubPasskeyChallenge {
            challenge_id: resp.challenge_id,
            options_json: resp.options_json,
        })
    }

    pub async fn finish_passkey_registration(
        &self,
        challenge_id: String,
        passkey_name: String,
        credential_json: String,
    ) -> Result<HubPasskeyInfo, ApiError> {
        self.require_self_hosted().await?;
        let resp = self
            .authed_rpc(|mut client, token| {
                let challenge_id = challenge_id.clone();
                let passkey_name = passkey_name.clone();
                let credential_json = credential_json.clone();
                async move {
                    let req = authed_request(
                        FinishPasskeyRegistrationRequest {
                            challenge_id,
                            passkey_name,
                            credential_json,
                        },
                        &token,
                    )?;
                    client
                        .finish_passkey_registration(req)
                        .await
                        .map(|r| r.into_inner())
                }
            })
            .await?;
        self.session.invalidate(Table::Hub);
        Ok(passkey_from_hub(&resp))
    }

    pub async fn begin_passkey_login(
        &self,
        email: Option<String>,
    ) -> Result<HubPasskeyChallenge, ApiError> {
        self.require_self_hosted().await?;
        let (_, mut client) = self.auth_client().await?;
        let resp = client
            .begin_passkey_login(BeginPasskeyLoginRequest {
                email: email.unwrap_or_default(),
            })
            .await
            .map_err(map_hub_status)?
            .into_inner();
        Ok(HubPasskeyChallenge {
            challenge_id: resp.challenge_id,
            options_json: resp.options_json,
        })
    }

    pub async fn finish_passkey_login(
        &self,
        challenge_id: String,
        credential_json: String,
    ) -> Result<HubAuthResult, ApiError> {
        self.require_self_hosted().await?;
        let (device_id, device_name, device_platform, device_public_key) =
            self.ensure_device_identity().await?;
        let (url, mut client) = self.auth_client().await?;
        let resp = client
            .finish_passkey_login(FinishPasskeyLoginRequest {
                challenge_id,
                credential_json,
                device_id,
                device_name,
                device_platform,
                device_public_key,
            })
            .await
            .map_err(map_hub_status)?
            .into_inner();
        self.persist_auth(&url, &resp).await
    }

    pub async fn list_passkeys(&self) -> Result<Vec<HubPasskeyInfo>, ApiError> {
        self.require_self_hosted().await?;
        let resp = self
            .authed_rpc(|mut client, token| async move {
                let req = authed_request(ListPasskeysRequest {}, &token)?;
                client.list_passkeys(req).await.map(|r| r.into_inner())
            })
            .await?;
        Ok(resp.passkeys.iter().map(passkey_from_hub).collect())
    }

    pub async fn delete_passkey(&self, passkey_id: String) -> Result<(), ApiError> {
        self.require_self_hosted().await?;
        self.authed_rpc(|mut client, token| {
            let passkey_id = passkey_id.clone();
            async move {
                let req = authed_request(DeletePasskeyRequest { passkey_id }, &token)?;
                client.delete_passkey(req).await.map(|_| ())
            }
        })
        .await?;
        self.session.invalidate(Table::Hub);
        Ok(())
    }

    pub async fn logout(&self) -> Result<(), ApiError> {
        let snap = self.credentials.snapshot().hub;
        if !snap.refresh_token.is_empty()
            && let Ok((url, mut client)) = self.auth_client().await
            && snap.url == url
        {
            let _ = client
                .logout(LogoutRequest {
                    refresh_token: snap.refresh_token,
                })
                .await;
        }
        self.clear_session().await;
        Ok(())
    }

    pub async fn list_devices(&self) -> Result<Vec<HubDeviceInfo>, ApiError> {
        let current_device_id = self.credentials.snapshot().hub.device_id;
        let resp = self
            .authed_rpc(|mut client, token| async move {
                let req = authed_request(ListDevicesRequest {}, &token)?;
                client.list_devices(req).await.map(|r| r.into_inner())
            })
            .await?;
        Ok(resp
            .devices
            .iter()
            .map(|d| device_from_hub(d, &current_device_id))
            .collect())
    }

    pub async fn revoke_device(&self, device_id: String) -> Result<(), ApiError> {
        let current_device_id = self.credentials.snapshot().hub.device_id;
        self.authed_rpc(|mut client, token| {
            let device_id = device_id.clone();
            async move {
                let req = authed_request(RevokeDeviceRequest { device_id }, &token)?;
                client.revoke_device(req).await.map(|_| ())
            }
        })
        .await?;
        if device_id == current_device_id {
            self.clear_session().await;
        } else {
            self.session.invalidate(Table::Hub);
        }
        Ok(())
    }
}

#[allow(clippy::result_large_err)]
pub(crate) fn authed_request<T>(body: T, token: &str) -> Result<Request<T>, Status> {
    let mut request = Request::new(body);
    let header = MetadataValue::try_from(format!("Bearer {token}"))
        .map_err(|_| Status::invalid_argument("invalid access token metadata"))?;
    request.metadata_mut().insert("authorization", header);
    Ok(request)
}

fn oauth_provider_to_hub(provider: HubOauthProvider) -> OauthProvider {
    match provider {
        HubOauthProvider::Google => OauthProvider::Google,
        HubOauthProvider::Apple => OauthProvider::Apple,
        HubOauthProvider::Facebook => OauthProvider::Facebook,
    }
}

fn oauth_provider_from_hub(value: i32) -> Option<HubOauthProvider> {
    match OauthProvider::try_from(value).ok()? {
        OauthProvider::Google => Some(HubOauthProvider::Google),
        OauthProvider::Apple => Some(HubOauthProvider::Apple),
        OauthProvider::Facebook => Some(HubOauthProvider::Facebook),
        OauthProvider::Unspecified => None,
    }
}

fn linked_identity_from_hub(value: &LinkedIdentity) -> Option<HubLinkedIdentity> {
    Some(HubLinkedIdentity {
        provider: oauth_provider_from_hub(value.provider)?,
        email: value.email.clone(),
        email_verified: value.email_verified,
        linked_at_unix: value.linked_at_unix,
    })
}

fn profile_from_hub(value: &UserProfile) -> HubUserProfile {
    HubUserProfile {
        user_id: value.user_id.clone(),
        email: value.email.clone(),
        email_verified: value.email_verified,
        display_name: value.display_name.clone(),
        avatar_url: value.avatar_url.clone(),
        has_password: value.has_password,
        linked_identities: value
            .linked_identities
            .iter()
            .filter_map(linked_identity_from_hub)
            .collect(),
        created_at_unix: value.created_at_unix,
    }
}

fn device_from_hub(value: &DeviceInfo, current_device_id: &str) -> HubDeviceInfo {
    HubDeviceInfo {
        device_id: value.device_id.clone(),
        name: value.name.clone(),
        platform: value.platform.clone(),
        created_at_unix: value.created_at_unix,
        last_seen_at_unix: value.last_seen_at_unix,
        is_current: !current_device_id.is_empty() && value.device_id == current_device_id,
    }
}

fn passkey_from_hub(value: &PasskeyInfo) -> HubPasskeyInfo {
    HubPasskeyInfo {
        id: value.id.clone(),
        name: value.name.clone(),
        created_at_unix: value.created_at_unix,
        last_used_at_unix: value.last_used_at_unix,
    }
}

pub(crate) fn map_hub_status(status: Status) -> ApiError {
    let message = if status.message().is_empty() {
        status.code().description().to_string()
    } else {
        status.message().to_string()
    };
    let code = match status.code() {
        Code::InvalidArgument => ErrorCode::InvalidInput,
        Code::NotFound => ErrorCode::NotFound,
        Code::AlreadyExists => ErrorCode::Conflict,
        Code::Unauthenticated => ErrorCode::SourceAuthExpired,
        Code::PermissionDenied | Code::ResourceExhausted => ErrorCode::SourceRefused,
        Code::Unavailable | Code::DeadlineExceeded => ErrorCode::SourceUnreachable,
        Code::Unimplemented => ErrorCode::Unsupported,
        _ => ErrorCode::Internal,
    };
    ApiError::new(code, message)
}

fn detect_device_name() -> String {
    for var in ["HOSTNAME", "COMPUTERNAME"] {
        if let Ok(value) = std::env::var(var) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    if let Ok(contents) = std::fs::read_to_string("/etc/hostname") {
        let trimmed = contents.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    format!("Kopuz ({})", std::env::consts::OS)
}

async fn accept_oauth_callback(listener: TcpListener) -> Result<(String, String), ApiError> {
    let accepted = tokio::time::timeout(OAUTH_TIMEOUT, listener.accept())
        .await
        .map_err(|_| {
            ApiError::new(ErrorCode::SourceAuthExpired, "OAuth sign-in timed out")
                .because(ErrorReason::SignInTimedOut)
        })?
        .map_err(|error| ApiError::internal(format!("accepting OAuth callback: {error}")))?;
    let (mut stream, _) = accepted;

    let mut buffer = [0u8; 8192];
    let n = stream
        .read(&mut buffer)
        .await
        .map_err(|error| ApiError::internal(format!("reading OAuth callback: {error}")))?;
    let raw = String::from_utf8_lossy(&buffer[..n]);
    let request_line = raw.lines().next().unwrap_or_default();
    let target = request_line.split_whitespace().nth(1).unwrap_or_default();

    let parsed = reqwest::Url::parse(&format!("http://127.0.0.1{target}"))
        .map_err(|_| ApiError::invalid_input("malformed OAuth callback URL"))?;

    let mut code = None;
    let mut state = String::new();
    let mut error_param = None;
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => state = v.into_owned(),
            "error" | "error_description" if error_param.is_none() => {
                error_param = Some(v.into_owned());
            }
            _ => {}
        }
    }

    let (status_line, body) = if let Some(ref err) = error_param {
        (
            "HTTP/1.1 400 Bad Request",
            format!(
                "<!doctype html><html><body style='font-family:sans-serif;text-align:center;padding:3rem'><h2>Sign-in cancelled</h2><p>{err}</p><p>You can close this tab.</p></body></html>"
            ),
        )
    } else if code.is_some() {
        (
            "HTTP/1.1 200 OK",
            "<!doctype html><html><body style='font-family:sans-serif;text-align:center;padding:3rem'><h2>Signed in to Kopuz</h2><p>You can close this tab and return to Kopuz.</p></body></html>".to_string(),
        )
    } else {
        (
            "HTTP/1.1 400 Bad Request",
            "<!doctype html><html><body style='font-family:sans-serif;text-align:center;padding:3rem'><h2>Missing authorization code</h2><p>You can close this tab.</p></body></html>".to_string(),
        )
    };

    let response = format!(
        "{status_line}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;

    if let Some(err) = error_param {
        return Err(ApiError::new(
            ErrorCode::SourceAuthExpired,
            format!("OAuth provider returned error: {err}"),
        ));
    }
    let code = code.ok_or_else(|| ApiError::invalid_input("OAuth callback missing code"))?;
    Ok((code, state))
}

#[cfg(test)]
mod tests;
