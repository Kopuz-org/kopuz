//! Kopuzer hub client & authentication service.
//!
//! Owns the gRPC channel to the configured Kopuzer hub (`settings.hub.hub_url`),
//! persists JWT/refresh tokens and device key material in [`CredentialStore`],
//! rotates access tokens transparently on expiry or `UNAUTHENTICATED`, and drives
//! password, Passkey and single sign-on (loopback PKCE) flows.

pub(crate) mod crypto;
pub(crate) mod jam;
pub(crate) mod profile;
pub(crate) mod remote;
pub(crate) mod sync;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use api::{
    ApiError, ErrorCode, ErrorReason, HubAccountKeyStatus, HubAuthResult, HubDeviceInfo,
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
    FinishPasskeyRegistrationRequest, GetAuthProvidersRequest, GetProfileRequest,
    ListDevicesRequest, ListPasskeysRequest, LoginWithPasswordRequest, LogoutRequest,
    OauthProvider, PasskeyInfo, RefreshTokenRequest, RegisterWithPasswordRequest,
    RevokeDeviceRequest, UserProfile,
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
const SSO_TIMEOUT: Duration = Duration::from_secs(180);
const REFRESH_MARGIN_SECS: i64 = 30;
const PASSKEY_ATTEMPT_TTL: Duration = Duration::from_secs(600);
const MAX_PASSKEY_ATTEMPTS: usize = 64;

/// TLS settings for an `https://` hub.
///
/// tonic builds its rustls config from the process-wide crypto provider, and
/// this binary links rustls with both `ring` and `aws-lc-rs`, so rustls cannot
/// pick one and panics inside the request. The panic resets the API stream, so
/// the frontend only sees "h2 protocol error". Install `ring` (what tonic's
/// `tls` feature uses) unless something else already chose a provider.
fn hub_tls_config() -> ClientTlsConfig {
    crate::boot::ensure_crypto_provider();
    ClientTlsConfig::new().with_webpki_roots()
}

struct AuthOrder {
    next: u64,
    last_success: u64,
}

pub struct HubService {
    config: Arc<ConfigService>,
    credentials: CredentialStore,
    session: SessionHandle,
    channel: Mutex<Option<(String, Channel)>>,
    stream_channel: Mutex<Option<(String, Channel)>>,
    refresh_lock: Mutex<()>,
    auth_order: Mutex<AuthOrder>,
    latest_sso_attempt: AtomicU64,
    passkey_attempts: Mutex<std::collections::HashMap<String, (u64, Instant)>>,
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
            auth_order: Mutex::new(AuthOrder {
                next: 0,
                last_success: 0,
            }),
            latest_sso_attempt: AtomicU64::new(0),
            passkey_attempts: Mutex::new(std::collections::HashMap::new()),
        })
    }

    async fn begin_auth_attempt(&self) -> u64 {
        let mut order = self.auth_order.lock().await;
        order.next += 1;
        order.next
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
        Self::decode_account_key(&self.credentials.snapshot().hub)
    }

    fn decode_account_key(
        hub: &crate::credentials::HubCredentials,
    ) -> Option<[u8; crypto::ACCOUNT_KEY_LEN]> {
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
        let (user_id, account_key) = self.account_key_snapshot()?;
        Ok((user_id, crypto::derive_domain_key(&account_key, domain)))
    }

    fn account_key_snapshot(&self) -> Result<(String, [u8; crypto::ACCOUNT_KEY_LEN]), ApiError> {
        let hub = self.credentials.snapshot().hub;
        if hub.user_id.is_empty() {
            return Err(ApiError::new(
                ErrorCode::SourceAuthExpired,
                "not signed in to Kopuzer hub",
            ));
        }
        let account_key = Self::decode_account_key(&hub).ok_or_else(|| {
            ApiError::invalid_input("set up this device's Kopuzer encryption key first")
        })?;
        Ok((hub.user_id, account_key))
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
        self.save_account_key(&crypto::generate_account_key(), false)
            .await
    }

    pub async fn import_account_key(
        &self,
        code: String,
        replace: bool,
    ) -> Result<HubAccountKeyStatus, ApiError> {
        let key = crypto::decode_recovery_code(&code)?;
        let verified = self.verify_replacement(&key).await?;
        self.save_account_key(&key, replace || verified).await
    }

    /// Whether `key` replaces another and opens the account's synced profile, which proves it is
    /// the account's own. One that does not open it is refused.
    async fn verify_replacement(
        &self,
        key: &[u8; crypto::ACCOUNT_KEY_LEN],
    ) -> Result<bool, ApiError> {
        if self.account_key().is_none_or(|held| held == *key)
            || !config::is_public_hub(&self.hub_url().await)
        {
            return Ok(false);
        }
        let user_id = self.current_user_id().ok_or_else(|| {
            ApiError::new(ErrorCode::SourceAuthExpired, "not signed in to Kopuzer hub")
        })?;
        profile::verify_replacement(self, &user_id, key).await?;
        if self.current_user_id().as_ref() != Some(&user_id) {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "Account changed during key import",
            ));
        }
        Ok(true)
    }

    pub async fn export_account_key(&self) -> Result<String, ApiError> {
        let key = self
            .account_key()
            .ok_or_else(|| ApiError::not_found("this device has no encryption key to export"))?;
        Ok(crypto::encode_recovery_code(&key))
    }

    /// Stores `key` for the signed-in account. The account and, without
    /// `replace`, an existing key are both checked inside the credentials
    /// write: a create racing an import cannot overwrite the imported key, and
    /// a key is never tagged with an account other than the one it was made for.
    async fn save_account_key(
        &self,
        key: &[u8; crypto::ACCOUNT_KEY_LEN],
        replace: bool,
    ) -> Result<HubAccountKeyStatus, ApiError> {
        let user_id = self.current_user_id().ok_or_else(|| {
            ApiError::new(ErrorCode::SourceAuthExpired, "not signed in to Kopuzer hub")
        })?;
        let encoded = URL_SAFE_NO_PAD.encode(key);
        let mut conflict = false;
        self.credentials
            .update(|creds| {
                if creds.hub.user_id != user_id
                    || (!replace
                        && Self::decode_account_key(&creds.hub)
                            .is_some_and(|existing| existing != *key))
                {
                    conflict = true;
                    return;
                }
                creds.hub.account_key = encoded;
                creds.hub.account_key_user_id = user_id;
            })
            .await
            .map_err(|error| ApiError::internal(format!("saving hub encryption key: {error}")))?;
        if conflict {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "the account or its encryption key changed; check the account before replacing a key",
            ));
        }
        // Wakes the remote and sync loops, which idle until a key exists.
        self.session.invalidate(Table::Hub);
        Ok(HubAccountKeyStatus {
            present: true,
            fingerprint: crypto::account_key_fingerprint(key),
        })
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

        if !config::hub_transport_allowed(&url) {
            return Err(ApiError::invalid_input(
                "Hub URL must use https:// unless it is on localhost",
            ));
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

        if !config::hub_transport_allowed(&url) {
            return Err(ApiError::invalid_input(
                "Hub URL must use https:// unless it is on localhost",
            ));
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

    /// Ensure this installation has a stable device ID and 32-byte device identifier key
    /// stored in `CredentialStore`.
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
            let public_b64 = if snap.device_public_key.is_empty() {
                let mut key = [0u8; 32];
                rand::rng().fill(&mut key);
                URL_SAFE_NO_PAD.encode(key)
            } else {
                snap.device_public_key
            };
            let saved_id = device_id.clone();
            let saved_pub = public_b64.clone();
            self.credentials
                .update(|creds| {
                    creds.hub.device_id = saved_id;
                    creds.hub.device_public_key = saved_pub;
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
        attempt: Option<u64>,
    ) -> Result<HubAuthResult, ApiError> {
        self.persist_auth_checked(hub_url, response, attempt, None)
            .await
    }

    async fn persist_auth_checked(
        &self,
        hub_url: &str,
        response: &AuthResponse,
        attempt: Option<u64>,
        refresh_cas: Option<(u64, &str, &str)>,
    ) -> Result<HubAuthResult, ApiError> {
        let mut order = self.auth_order.lock().await;
        if attempt.is_some_and(|attempt| attempt < order.last_success) {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "a newer sign-in already finished",
            ));
        }
        if let Some((expected_order, expected_user_id, expected_refresh)) = refresh_cas {
            let current = self.credentials.snapshot().hub;
            if order.last_success != expected_order
                || current.user_id != expected_user_id
                || current.refresh_token != expected_refresh
            {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "the signed-in account changed during token refresh",
                ));
            }
        }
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

        if let Some(attempt) = attempt {
            order.last_success = attempt;
        }
        self.session.invalidate(Table::Hub);
        Ok(HubAuthResult { user, device })
    }

    async fn clear_session(&self) -> Result<(), ApiError> {
        self.credentials
            .update(|creds| creds.hub.clear_session())
            .await
            .map_err(|error| {
                ApiError::internal(format!("clearing hub session credentials: {error}"))
            })?;
        self.session.invalidate(Table::Hub);
        Ok(())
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
        let order_at_start = self.auth_order.lock().await.last_success;
        let snap = self.credentials.snapshot().hub;
        if !snap.access_token.is_empty()
            && snap.access_token != failed_access_token
            && (snap.access_expires_at_unix == 0
                || utils::unix_now() + REFRESH_MARGIN_SECS < snap.access_expires_at_unix)
        {
            return Ok(snap.access_token);
        }
        if snap.refresh_token.is_empty() {
            let _ = self.clear_session().await;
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
        let expected_user_id = snap.user_id.clone();
        let expected_refresh = snap.refresh_token.clone();
        let response = match client
            .refresh_token(RefreshTokenRequest {
                refresh_token: expected_refresh.clone(),
            })
            .await
        {
            Ok(resp) => resp.into_inner(),
            Err(status) => {
                if status.code() == Code::Unauthenticated {
                    let order = self.auth_order.lock().await;
                    let current = self.credentials.snapshot().hub;
                    if order.last_success == order_at_start
                        && current.user_id == expected_user_id
                        && current.refresh_token == expected_refresh
                    {
                        let _ = self.clear_session().await;
                    }
                }
                return Err(map_hub_status(status));
            }
        };
        let next_token = response.access_token.clone();
        self.persist_auth_checked(
            &url,
            &response,
            None,
            Some((order_at_start, &expected_user_id, &expected_refresh)),
        )
        .await?;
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
        let attempt = self.begin_auth_attempt().await;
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
        self.persist_auth(&url, &response, Some(attempt)).await
    }

    pub async fn login(&self, email: String, password: String) -> Result<HubAuthResult, ApiError> {
        let email = email.trim().to_string();
        if email.is_empty() || password.is_empty() {
            return Err(ApiError::invalid_input("email and password are required"));
        }
        let attempt = self.begin_auth_attempt().await;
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
        self.persist_auth(&url, &response, Some(attempt)).await
    }

    /// Button label of the hub's single sign-on provider, `None` when it offers none.
    pub async fn sso_provider(&self) -> Result<Option<String>, ApiError> {
        if config::is_public_hub(&self.hub_url().await) {
            return Ok(None);
        }
        let (_, mut client) = self.auth_client().await?;
        match client.get_auth_providers(GetAuthProvidersRequest {}).await {
            Ok(response) => {
                Ok(Some(response.into_inner().oidc_display_name).filter(|name| !name.is_empty()))
            }
            // A hub from before single sign-on.
            Err(status) if status.code() == Code::Unimplemented => Ok(None),
            Err(status) => Err(map_hub_status(status)),
        }
    }

    /// Signs in through the hub's OpenID Connect provider with PKCE: opens the system browser and
    /// takes the redirect on a temporary listener at `127.0.0.1:<ephemeral>`.
    pub async fn sso_login(&self) -> Result<HubAuthResult, ApiError> {
        self.require_self_hosted().await?;
        let attempt = self.begin_auth_attempt().await;
        self.latest_sso_attempt.fetch_max(attempt, Ordering::SeqCst);
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|error| ApiError::internal(format!("bind SSO loopback listener: {error}")))?;
        let port = listener
            .local_addr()
            .map_err(|error| ApiError::internal(format!("loopback local addr: {error}")))?
            .port();
        let redirect_uri = format!("http://127.0.0.1:{port}/callback");

        let mut verifier_bytes = [0u8; 32];
        rand::rng().fill(&mut verifier_bytes);
        let code_verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);
        let code_challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(code_verifier.as_bytes()));

        let (started_on, mut client) = self.auth_client().await?;
        let start = client
            .begin_oauth(BeginOauthRequest {
                provider: OauthProvider::Oidc as i32,
                redirect_uri: redirect_uri.clone(),
                code_challenge,
            })
            .await
            .map_err(map_hub_status)?
            .into_inner();

        // A text browser keeps `open` busy until it quits, so the callback is served alongside it.
        let url = start.authorization_url.clone();
        let opened = tokio::task::spawn_blocking(move || webbrowser::open(&url));
        let callback = accept_sso_callback(listener, &start.state);
        tokio::pin!(callback);
        let (code, state) = tokio::select! {
            result = &mut callback => result?,
            opened = opened => {
                if !matches!(opened, Ok(Ok(()))) {
                    return Err(
                        ApiError::internal("could not open system browser for single sign-on")
                            .because(ErrorReason::BrowserNotOpened),
                    );
                }
                callback.await?
            }
        };

        let (device_id, device_name, device_platform, device_public_key) =
            self.ensure_device_identity().await?;
        let (url, mut client) = self.auth_client().await?;
        // The code and verifier belong to the hub that started the flow.
        if url != started_on {
            return Err(ApiError::invalid_input(
                "The hub server changed during sign-in",
            ));
        }
        let response = client
            .complete_oauth(CompleteOauthRequest {
                provider: OauthProvider::Oidc as i32,
                code,
                redirect_uri,
                state,
                code_verifier,
                device_id,
                device_name,
                device_platform,
                device_public_key,
            })
            .await
            .map_err(map_hub_status)?
            .into_inner();
        // A tab left over from an earlier click must not sign in over the newer one.
        if self.latest_sso_attempt.load(Ordering::SeqCst) != attempt {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "a newer single sign-on replaced this one",
            ));
        }
        self.persist_auth(&url, &response, Some(attempt)).await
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
        let attempt = self.begin_auth_attempt().await;
        let (_, mut client) = self.auth_client().await?;
        let resp = client
            .begin_passkey_login(BeginPasskeyLoginRequest {
                email: email.unwrap_or_default(),
            })
            .await
            .map_err(map_hub_status)?
            .into_inner();
        let mut attempts = self.passkey_attempts.lock().await;
        let now = Instant::now();
        attempts.retain(|_, (_, created)| {
            now.saturating_duration_since(*created) < PASSKEY_ATTEMPT_TTL
        });
        while attempts.len() >= MAX_PASSKEY_ATTEMPTS {
            let Some(oldest_key) = attempts
                .iter()
                .min_by_key(|(_, (_, created))| *created)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            attempts.remove(&oldest_key);
        }
        attempts.insert(resp.challenge_id.clone(), (attempt, now));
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
        let attempt = self
            .passkey_attempts
            .lock()
            .await
            .remove(&challenge_id)
            .map(|(attempt, _)| attempt)
            .unwrap_or(0);
        let attempt = if attempt == 0 {
            self.begin_auth_attempt().await
        } else {
            attempt
        };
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
        self.persist_auth(&url, &resp, Some(attempt)).await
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

    pub async fn logout(&self, expected_user_id: Option<String>) -> Result<(), ApiError> {
        let _refresh = self.refresh_lock.lock().await;
        let logout_attempt = self.begin_auth_attempt().await;
        let snap = self.credentials.snapshot().hub;
        if let Some(expected) = expected_user_id.as_deref().filter(|id| !id.is_empty())
            && snap.user_id != expected
        {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "the signed-in account changed before sign-out",
            ));
        }
        let mut remote_error = None;
        if !snap.refresh_token.is_empty()
            && snap.url == self.hub_url().await
            && let Ok((url, mut client)) = self.auth_client().await
            && snap.url == url
            && let Err(status) = client
                .logout(LogoutRequest {
                    refresh_token: snap.refresh_token.clone(),
                })
                .await
            && status.code() != Code::Unauthenticated
        {
            remote_error = Some(map_hub_status(status));
        }
        {
            let mut order = self.auth_order.lock().await;
            if logout_attempt < order.last_success {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "the signed-in account changed while signing out",
                ));
            }
            let cleared = self
                .credentials
                .clear_hub_session_if_user(&snap.user_id)
                .await
                .map_err(|error| ApiError::internal(format!("clearing hub session: {error}")))?;
            if !cleared {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "the signed-in account changed while signing out",
                ));
            }
            order.last_success = logout_attempt;
        }
        self.session.invalidate(Table::Hub);
        if let Some(error) = remote_error {
            return Err(error);
        }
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
            self.clear_session().await?;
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

fn profile_from_hub(value: &UserProfile) -> HubUserProfile {
    HubUserProfile {
        user_id: value.user_id.clone(),
        email: value.email.clone(),
        email_verified: value.email_verified,
        display_name: value.display_name.clone(),
        avatar_url: value.avatar_url.clone(),
        has_password: value.has_password,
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

fn escape_html(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#x27;"),
            other => escaped.push(other),
        }
    }
    escaped
}

async fn read_http_head(
    stream: &mut tokio::net::TcpStream,
    deadline: tokio::time::Instant,
) -> std::io::Result<Vec<u8>> {
    const MAX_HEADER_BYTES: usize = 16 * 1024;
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    // One deadline for the whole request, so a client cannot hold the listener a byte at a time.
    let head_deadline = (tokio::time::Instant::now() + Duration::from_secs(5)).min(deadline);
    while buf.len() < MAX_HEADER_BYTES {
        let n = tokio::time::timeout_at(head_deadline, stream.read(&mut chunk))
            .await
            .map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::TimedOut, "header read timeout")
            })??;
        if n == 0 {
            break;
        }
        let take = n.min(MAX_HEADER_BYTES - buf.len());
        buf.extend_from_slice(&chunk[..take]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    Ok(buf)
}

async fn write_http_response(
    stream: &mut tokio::net::TcpStream,
    deadline: tokio::time::Instant,
    bytes: &[u8],
) {
    let _ = tokio::time::timeout_at(deadline, async {
        let _ = stream.write_all(bytes).await;
        let _ = stream.shutdown().await;
    })
    .await;
}

async fn accept_sso_callback(
    listener: TcpListener,
    expected_state: &str,
) -> Result<(String, String), ApiError> {
    let deadline = tokio::time::Instant::now() + SSO_TIMEOUT;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(
                ApiError::new(ErrorCode::SourceAuthExpired, "SSO sign-in timed out")
                    .because(ErrorReason::SignInTimedOut),
            );
        }
        let accepted = tokio::time::timeout_at(deadline, listener.accept())
            .await
            .map_err(|_| {
                ApiError::new(ErrorCode::SourceAuthExpired, "SSO sign-in timed out")
                    .because(ErrorReason::SignInTimedOut)
            })?
            .map_err(|error| ApiError::internal(format!("accepting SSO callback: {error}")))?;
        let (mut stream, _) = accepted;

        let buf = match read_http_head(&mut stream, deadline).await {
            Ok(buf) if !buf.is_empty() => buf,
            // Browser speculative preconnects often open and close without sending a request.
            Ok(_) | Err(_) => continue,
        };
        let raw = String::from_utf8_lossy(&buf);
        let request_line = raw.lines().next().unwrap_or_default();
        let target = request_line.split_whitespace().nth(1).unwrap_or_default();

        let Ok(parsed) = reqwest::Url::parse(&format!("http://127.0.0.1{target}")) else {
            let resp = "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            write_http_response(&mut stream, deadline, resp.as_bytes()).await;
            continue;
        };
        if parsed.path() != "/callback" {
            let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            write_http_response(&mut stream, deadline, resp.as_bytes()).await;
            continue;
        }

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

        // Anything on this device can reach the port, so only the hub's own redirect ends the wait.
        if !expected_state.is_empty() && state != expected_state {
            let resp = "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            write_http_response(&mut stream, deadline, resp.as_bytes()).await;
            continue;
        }

        let (status_line, body) = if let Some(ref err) = error_param {
            let safe_err = escape_html(err);
            (
                "HTTP/1.1 400 Bad Request",
                format!(
                    "<!doctype html><html><body style='font-family:sans-serif;text-align:center;padding:3rem'><h2>Sign-in cancelled</h2><p>{safe_err}</p><p>You can close this tab.</p></body></html>"
                ),
            )
        } else if code.is_some() {
            (
                "HTTP/1.1 200 OK",
                "<!doctype html><html><body style='font-family:sans-serif;text-align:center;padding:3rem'><h2>Return to Kopuz</h2><p>Sign-in finishes there. You can close this tab.</p></body></html>".to_string(),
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
        write_http_response(&mut stream, deadline, response.as_bytes()).await;

        if let Some(err) = error_param {
            return Err(ApiError::new(
                ErrorCode::SourceAuthExpired,
                format!("SSO provider returned error: {err}"),
            ));
        }
        let code = code.ok_or_else(|| ApiError::invalid_input("SSO callback missing code"))?;
        return Ok((code, state));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_proto::tonic::Response;
    use hub_proto::v1::auth_service_server::{AuthService, AuthServiceServer};
    use hub_proto::v1::{
        BeginOauthRequest, BeginOauthResponse, CompleteOauthRequest, Empty,
        GetAuthProvidersResponse, ListDevicesResponse, ListPasskeysResponse,
        PasskeyChallengeResponse,
    };
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio::net::TcpListener;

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

        async fn get_auth_providers(
            &self,
            _: Request<GetAuthProvidersRequest>,
        ) -> Result<Response<GetAuthProvidersResponse>, Status> {
            Ok(Response::new(GetAuthProvidersResponse {
                oidc_display_name: "Home SSO".into(),
            }))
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
            Err(Status::internal("not used here"))
        }

        async fn complete_oauth(
            &self,
            _: Request<CompleteOauthRequest>,
        ) -> Result<Response<AuthResponse>, Status> {
            Err(Status::internal("not used here"))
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
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player");
        let session =
            SessionHandle::spawn_with_player(library, player, crate::PlaybackServices::default());
        let hub = HubService::new(config_service, credentials.clone(), session);
        assert_eq!(
            hub.sso_provider().await.unwrap().as_deref(),
            Some("Home SSO")
        );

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

        hub.logout(None).await.unwrap();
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
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player");
        let session =
            SessionHandle::spawn_with_player(library, player, crate::PlaybackServices::default());
        let hub = HubService::new(config_service, credentials.clone(), session);

        assert!(!hub.account_key_status().await.unwrap().present);
        assert!(hub.e2ee_key("sync").is_err());

        let (first, second) = tokio::join!(hub.create_account_key(), hub.create_account_key());
        assert_ne!(first.is_ok(), second.is_ok());
        let created = first.or(second).unwrap();
        assert!(created.present);
        assert!(hub.is_sync_enabled());
        assert!(!hub.is_remote_control_enabled());
        assert_eq!(
            hub.require_self_hosted().await.unwrap_err().code,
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
        assert!(
            hub.import_account_key("not a code".into(), false)
                .await
                .is_err()
        );
        let imported = hub.import_account_key(code.clone(), false).await.unwrap();
        assert_eq!(imported.fingerprint, created.fingerprint);
        assert_eq!(hub.e2ee_key("sync").unwrap().1, sync_key);

        // A create racing an import never replaces the imported key.
        for _ in 0..20 {
            credentials
                .update(|c| c.hub.account_key.clear())
                .await
                .unwrap();
            let _ = tokio::join!(
                hub.import_account_key(code.clone(), true),
                hub.create_account_key()
            );
            assert_eq!(hub.export_account_key().await.unwrap(), code);
        }

        // Signing out keeps the key for the next sign-in to the same account.
        credentials.update(|c| c.hub.clear_session()).await.unwrap();
        assert!(!credentials.snapshot().hub.account_key.is_empty());
    }

    #[tokio::test]
    async fn sso_callback_ignores_favicon_handles_split_writes_and_escapes_html() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(accept_sso_callback(listener, "st-1"));

        // 1. Preconnect that closes without sending bytes.
        drop(tokio::net::TcpStream::connect(addr).await.unwrap());

        // 2. Browser requests /favicon.ico first.
        let mut fav = tokio::net::TcpStream::connect(addr).await.unwrap();
        fav.write_all(b"GET /favicon.ico HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .await
            .unwrap();
        let mut fav_resp = String::new();
        fav.read_to_string(&mut fav_resp).await.unwrap();
        assert!(fav_resp.starts_with("HTTP/1.1 404"), "{fav_resp}");

        // 3. A callback with another state is turned away and the wait goes on.
        let mut stray = tokio::net::TcpStream::connect(addr).await.unwrap();
        stray
            .write_all(b"GET /callback?code=x&state=other HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .await
            .unwrap();
        let mut stray_resp = String::new();
        stray.read_to_string(&mut stray_resp).await.unwrap();
        assert!(stray_resp.starts_with("HTTP/1.1 400"), "{stray_resp}");

        // 4. A request that trickles in is dropped instead of holding up the callback.
        let mut slow = tokio::net::TcpStream::connect(addr).await.unwrap();
        let trickle = tokio::spawn(async move {
            while slow.write_all(b"x").await.is_ok() {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        });

        // 5. Split write of callback with XSS payload in `error`.
        let mut cb = tokio::net::TcpStream::connect(addr).await.unwrap();
        cb.write_all(
            b"GET /callback?error=%3Cscript%3Ealert(1)%3C/script%3E&state=st-1 HTTP/1.1\r\n",
        )
        .await
        .unwrap();
        tokio::time::sleep(Duration::from_millis(10)).await;
        cb.write_all(b"Host: 127.0.0.1\r\n\r\n").await.unwrap();
        let mut cb_resp = String::new();
        tokio::time::timeout(Duration::from_secs(20), cb.read_to_string(&mut cb_resp))
            .await
            .expect("the trickling request held up the callback")
            .unwrap();
        trickle.abort();
        assert!(
            cb_resp.contains("&lt;script&gt;alert(1)&lt;/script&gt;"),
            "{cb_resp}"
        );
        assert!(!cb_resp.contains("<script>"), "{cb_resp}");

        let err = task.await.unwrap().unwrap_err();
        assert_eq!(err.code, ErrorCode::SourceAuthExpired);
    }

    #[tokio::test]
    async fn stale_refresh_cannot_resurrect_logged_out_or_switched_account() {
        let dir = tempfile::tempdir().unwrap();
        let database = db::init(&dir.path().join("hub-race.db")).await.unwrap();
        let credentials = CredentialStore::load(&database).await.unwrap();
        credentials
            .update(|c| {
                c.hub.url = "http://127.0.0.1:9".into();
                c.hub.user_id = "user-a".into();
                c.hub.access_token = "access-a".into();
                c.hub.refresh_token = "refresh-a".into();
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
        let player =
            player::player::Player::try_with_sink(Box::new(player::engine::NullSink::new()))
                .expect("headless player");
        let session =
            SessionHandle::spawn_with_player(library, player, crate::PlaybackServices::default());
        let hub = HubService::new(config_service, credentials.clone(), session);

        let order_at_start = hub.auth_order.lock().await.last_success;
        // User A logs out (bumping auth_order and clearing credentials).
        hub.logout(Some("user-a".into())).await.unwrap();
        assert!(credentials.snapshot().hub.user_id.is_empty());

        // An in-flight refresh response for User A must be rejected by CAS.
        let stale_resp = AuthResponse {
            access_token: "access-a-2".into(),
            refresh_token: "refresh-a-2".into(),
            access_expires_at_unix: utils::unix_now() + 900,
            refresh_expires_at_unix: utils::unix_now() + 3600,
            user: Some(UserProfile {
                user_id: "user-a".into(),
                ..Default::default()
            }),
            device: None,
            linked_existing_account: false,
        };
        let err = hub
            .persist_auth_checked(
                "http://127.0.0.1:9",
                &stale_resp,
                None,
                Some((order_at_start, "user-a", "refresh-a")),
            )
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Conflict);
        assert!(
            credentials.snapshot().hub.access_token.is_empty(),
            "stale refresh must not resurrect signed-out session"
        );
    }
}
