//! Credentials, sign-in, browser sessions, accounts and probing a source.

use std::sync::atomic::Ordering;

use api::{
    ApiError, BrowserSession, CredentialProvision, ErrorCode, ErrorReason, SourceFolderEntry,
    SourceInfo, SourceLoginRequest, SourceState, Table,
};
use server::source::AuthOutcome;

#[cfg(not(target_os = "android"))]
use super::upkeep::ensure_ytmusic_signed_in;
use super::upkeep::try_resume_ytmusic;
use super::{SIGNIN_TIMEOUT, SourceService, db_error, source_error};
use crate::recovery::once_more;

impl SourceService {
    /// Store a secret a caller obtained elsewhere. Write-only: nothing that
    /// comes back out of this service contains it.
    pub async fn provision_credentials(
        &self,
        provision: CredentialProvision,
    ) -> Result<SourceInfo, ApiError> {
        self.store_credentials(provision, None).await
    }

    /// A browser sign-in names no profile, which forgets an earlier import's.
    async fn store_credentials(
        &self,
        provision: CredentialProvision,
        profile: Option<String>,
    ) -> Result<SourceInfo, ApiError> {
        if provision.secret.is_empty() {
            return Err(ApiError::invalid_input("the credential is empty"));
        }
        let mut server = self
            .db
            .load_server(&provision.server_id)
            .await
            .map_err(db_error)?
            .ok_or_else(|| ApiError::not_found("no such server"))?;
        let previous_user = server.user_id.clone();
        server.access_token = Some(provision.secret);
        server.user_id = provision.user_id;
        if let Some(browser) = provision.browser.as_deref() {
            server.yt_browser = Some(
                config::Browser::from_id(browser)
                    .ok_or_else(|| ApiError::invalid_input("no such browser"))?,
            );
            // Signed in through a browser, so no longer anonymous.
            server.yt_anonymous = false;
            server.yt_profile = profile;
        }
        // A different login owns none of the old one's brand accounts.
        let user_changed = previous_user != server.user_id;
        if user_changed {
            server.account = None;
        }
        let active = self
            .snapshot()
            .await
            .active
            .server_id()
            .is_some_and(|id| id == provision.server_id);
        let token = server.access_token.clone();
        let user = server.user_id.clone();
        let mut saved = config::SavedServer::from_music_server(&server);
        let mut live = server.clone();
        self.mutate(move |sources| {
            match sources
                .servers
                .iter_mut()
                .find(|entry| entry.id == saved.id)
            {
                Some(existing) => {
                    // `server` was loaded before the lock, so a switch_account in between wins.
                    if !user_changed {
                        saved.account = existing.account.clone();
                        live.account = existing.account.clone();
                    }
                    *existing = saved;
                }
                None => sources.servers.push(saved),
            }
            if active {
                sources.server = Some(live);
            }
        })
        .await?;
        self.db
            .set_server_credentials(&provision.server_id, token.as_deref(), user.as_deref())
            .await
            .map_err(db_error)?;
        if user_changed {
            self.db
                .discard_pending_favorites(&provision.server_id)
                .await
                .map_err(db_error)?;
        }
        // A different account is a different library, so what is loaded
        // from the old one stops.
        if active && user_changed {
            self.session.reset_playback().await?;
        }
        self.session.invalidate(Table::Servers);
        self.source_info(&provision.server_id).await
    }

    pub async fn login_source(&self, request: SourceLoginRequest) -> Result<SourceInfo, ApiError> {
        if request.username.trim().is_empty() || request.password.is_empty() {
            return Err(ApiError::invalid_input(
                "a username and password are required",
            ));
        }
        let device_id = self.snapshot().await.device_id.clone();
        let server = self
            .db
            .load_server(&request.server_id)
            .await
            .map_err(db_error)?
            .ok_or_else(|| ApiError::not_found("no such server"))?;
        let auth = server::provider::ProviderClient::new(server.service, server.url, device_id)
            .with_plugin_service(server.plugin_service)
            .login(request.username.trim(), &request.password)
            .await
            .map_err(source_error)?;
        self.provision_credentials(CredentialProvision {
            server_id: request.server_id,
            secret: auth.access_token,
            user_id: Some(auth.user_id),
            browser: None,
        })
        .await
    }

    pub async fn clear_credentials(&self, id: &str) -> Result<(), ApiError> {
        let mut server = self
            .db
            .load_server(id)
            .await
            .map_err(db_error)?
            .ok_or_else(|| ApiError::not_found("no such server"))?;
        let had_credentials = server.access_token.is_some() || server.user_id.is_some();
        server.access_token = None;
        server.user_id = None;
        let active = self
            .snapshot()
            .await
            .active
            .server_id()
            .is_some_and(|server_id| server_id == id);
        self.db
            .set_server_credentials(id, None, None)
            .await
            .map_err(db_error)?;
        if active {
            self.mutate(move |sources| sources.server = Some(server))
                .await?;
            if had_credentials {
                self.session.reset_playback().await?;
            }
        }
        self.session.invalidate(Table::Servers);
        Ok(())
    }

    /// Sign in through a browser, and keep the result.
    ///
    /// The secret never leaves this process: the caller learns only that the
    /// source is now authenticated.
    pub async fn authenticate_source(&self, id: &str) -> Result<SourceInfo, ApiError> {
        #[cfg(target_os = "android")]
        {
            let source = self
                .db
                .load_server(id)
                .await
                .map_err(db_error)?
                .ok_or_else(|| ApiError::not_found("no such server"))?;
            let (secret, user_id) = crate::android_signin::sign_in(source.service, source.url)
                .await
                .map_err(ApiError::internal)?;
            self.provision_credentials(CredentialProvision {
                server_id: id.to_string(),
                secret,
                user_id,
                browser: None,
            })
            .await
        }
        #[cfg(not(target_os = "android"))]
        {
            let server = self
                .db
                .load_server(id)
                .await
                .map_err(db_error)?
                .ok_or_else(|| ApiError::not_found("no such server"))?;

            if server.service == config::MusicService::Plugin {
                return self.authenticate_plugin_source(server).await;
            }
            let browser = server::cookies::resolve_browser(server.yt_browser).await;
            // Kept when an existing session resumed, so the next expiry can
            // still re-read the imported profile.
            let mut profile = None;
            let (secret, user_id) = match server.service {
                config::MusicService::YtMusic => {
                    let (secret, fresh) = ensure_ytmusic_signed_in(
                        server.access_token.clone(),
                        browser,
                        id,
                        server.yt_profile.as_deref(),
                    )
                    .await
                    .map_err(ApiError::internal)?;
                    if !fresh {
                        profile = server.yt_profile.clone();
                    }
                    let user = server::ytmusic::derive_user_id(&secret)
                        .unwrap_or_else(|| "me".to_string());
                    (secret, user)
                }
                config::MusicService::SoundCloud => {
                    let secret = server::soundcloud::signin::launch_signin_and_extract(
                        browser,
                        id,
                        SIGNIN_TIMEOUT,
                    )
                    .await
                    .map_err(ApiError::internal)?;
                    let user = server::soundcloud::derive_user_id(&secret)
                        .await
                        .unwrap_or_else(|| "me".to_string());
                    (secret, user)
                }
                config::MusicService::AppleMusic => {
                    let secret = server::applemusic::signin::launch_signin_and_extract(
                        browser,
                        id,
                        SIGNIN_TIMEOUT,
                    )
                    .await
                    .map_err(ApiError::internal)?;
                    (secret, "me".to_string())
                }

                config::MusicService::Spotify => {
                    let auth = server::spotify::auth::launch_signin_and_extract(server.url)
                        .await
                        .map_err(ApiError::internal)?;
                    (
                        server::spotify::auth::pack_token(&auth.access_token, &auth.refresh_token),
                        auth.user_id,
                    )
                }
                _ => {
                    return Err(ApiError::unsupported(
                        "this source signs in with a username and password",
                    ));
                }
            };
            self.store_credentials(
                CredentialProvision {
                    server_id: id.to_string(),
                    secret,
                    user_id: Some(user_id),
                    browser: Some(browser.id().to_string()),
                },
                profile,
            )
            .await
        }
    }

    /// A plugin's own browser sign-in: its `login` opens the service's page
    /// and answers with what to store.
    #[cfg(not(target_os = "android"))]
    async fn authenticate_plugin_source(
        &self,
        server: config::MusicServer,
    ) -> Result<SourceInfo, ApiError> {
        let server_id = server
            .id
            .ok_or_else(|| ApiError::not_found("no such server"))?;
        let device_id = self.snapshot().await.device_id.clone();
        let open = |url: &str| webbrowser::open(url).map_err(|error| error.to_string());
        let auth = server::provider::ProviderClient::new(server.service, server.url, device_id)
            .with_plugin_service(server.plugin_service)
            .with_browser(std::sync::Arc::new(open))
            .login("", "")
            .await
            .map_err(source_error)?;
        self.provision_credentials(CredentialProvision {
            server_id,
            secret: auth.access_token,
            user_id: Some(auth.user_id),
            browser: None,
        })
        .await
    }

    pub async fn browser_sessions(&self, service: &str) -> Result<Vec<BrowserSession>, ApiError> {
        if config::MusicService::from_id(service) != Some(config::MusicService::YtMusic) {
            return Ok(Vec::new());
        }
        #[cfg(target_os = "android")]
        {
            Ok(Vec::new())
        }
        #[cfg(not(target_os = "android"))]
        {
            let scratch = server::cookies::scratch_dir();
            Ok(server::ytmusic::browser_sessions::signed_in(&scratch)
                .await
                .into_iter()
                .map(|profile| BrowserSession {
                    id: profile.id(),
                    browser: profile.browser.label().to_string(),
                    profile: profile.name,
                    account: profile.email,
                })
                .collect())
        }
    }

    /// Like a browser sign-in, the secret never leaves this process.
    pub async fn import_browser_session(
        &self,
        id: &str,
        session: &str,
    ) -> Result<SourceInfo, ApiError> {
        let server = self
            .db
            .load_server(id)
            .await
            .map_err(db_error)?
            .ok_or_else(|| ApiError::not_found("no such server"))?;
        if server.service != config::MusicService::YtMusic {
            return Err(ApiError::unsupported(
                "this source cannot take a session from a browser profile",
            ));
        }
        #[cfg(target_os = "android")]
        {
            let _ = session;
            Err(ApiError::unsupported(
                "there are no browser profiles to take a session from here",
            ))
        }
        #[cfg(not(target_os = "android"))]
        {
            let scratch = server::cookies::scratch_dir();
            let (browser, cookies) = server::ytmusic::browser_sessions::import(session, &scratch)
                .await
                .map_err(|error| {
                    use server::ytmusic::browser_sessions::ImportError;
                    let reason = match error {
                        ImportError::ProfileGone => ErrorReason::BrowserProfileGone,
                        ImportError::BrowserOpen { .. } => ErrorReason::BrowserOpen,
                        ImportError::CookiesUnreadable(_) => ErrorReason::BrowserCookiesUnreadable,
                        ImportError::SignedOut { .. } => ErrorReason::BrowserProfileSignedOut,
                    };
                    ApiError::invalid_input(error.to_string()).because(reason)
                })?;
            let secret = try_resume_ytmusic(Some(cookies)).await.ok_or_else(|| {
                ApiError::invalid_input(format!(
                    "YouTube Music did not accept the session from {}. Open music.youtube.com there to refresh it, then try again.",
                    browser.label()
                ))
                .because(ErrorReason::BrowserProfileSignedOut)
            })?;
            self.store_import(id, session, browser, secret).await
        }
    }

    pub(super) async fn store_import(
        &self,
        id: &str,
        profile: &str,
        browser: config::Browser,
        secret: String,
    ) -> Result<SourceInfo, ApiError> {
        let user = server::ytmusic::derive_user_id(&secret).unwrap_or_else(|| "me".to_string());
        self.store_credentials(
            CredentialProvision {
                server_id: id.to_string(),
                secret,
                user_id: Some(user),
                browser: Some(browser.id().to_string()),
            },
            Some(profile.to_string()),
        )
        .await
    }

    pub async fn browse_source(
        &self,
        id: &str,
        path: &str,
    ) -> Result<Vec<SourceFolderEntry>, ApiError> {
        let server = self
            .db
            .load_server(id)
            .await
            .map_err(db_error)?
            .ok_or_else(|| ApiError::not_found("no such server"))?;
        let (_, built) = self.resolve(id).await?;
        if !built.capabilities().browse_folders {
            return Err(ApiError::unsupported(
                "this source's library is not a folder tree",
            ));
        }
        let user = server
            .user_id
            .as_deref()
            .ok_or_else(|| ApiError::new(ErrorCode::SourceAuthExpired, "not signed in"))?;
        let secret = server
            .access_token
            .as_deref()
            .ok_or_else(|| ApiError::new(ErrorCode::SourceAuthExpired, "not signed in"))?;
        let paths = server::nextcloud::browse_folders(&server.url, user, secret, path)
            .await
            .map_err(source_error)?;
        Ok(paths
            .into_iter()
            .map(|path| SourceFolderEntry {
                name: server::nextcloud::folder_name(&path).to_string(),
                path,
            })
            .collect())
    }

    pub async fn accounts(&self, id: &str) -> Result<Vec<api::SourceAccount>, ApiError> {
        let (_, source) = self.resolve(id).await?;
        if !source.capabilities().accounts {
            return Err(ApiError::unsupported(
                "this source has no accounts to switch between",
            ));
        }
        let accounts = source.accounts().await.map_err(source_error)?;
        Ok(accounts
            .into_iter()
            .map(|account| api::SourceAccount {
                id: account.id,
                name: account.name,
                handle: account.handle,
                active: account.active,
            })
            .collect())
    }

    /// Run the source's own connection test. Unlike a probe it records
    /// nothing and recovers nothing: it reports what is there.
    pub async fn test_connection(&self, id: &str) -> Result<Vec<api::ConnectionCheck>, ApiError> {
        use server::source::{CheckOutcome, CheckStep};
        let (_, source) = self.resolve(id).await?;
        // The stream steps run YouTube's player JS in V8 synchronously, which
        // froze the window when it ran on the caller's thread.
        let checks = self
            .runtime
            .spawn(async move { source.diagnose().await })
            .await
            .map_err(|error| ApiError::internal(format!("connection test stopped: {error}")))?;
        Ok(checks
            .into_iter()
            .map(|check| api::ConnectionCheck {
                step: match check.step {
                    CheckStep::Reach => api::CheckStep::Reach,
                    CheckStep::Session => api::CheckStep::Session,
                    CheckStep::SignedInPlayback => api::CheckStep::SignedInPlayback,
                    CheckStep::AnonymousPlayback => api::CheckStep::AnonymousPlayback,
                    CheckStep::PlaybackToken => api::CheckStep::PlaybackToken,
                },
                outcome: match check.outcome {
                    CheckOutcome::Passed => api::CheckOutcome::Passed,
                    CheckOutcome::Failed => api::CheckOutcome::Failed,
                    CheckOutcome::Skipped => api::CheckOutcome::Skipped,
                },
                detail: check.detail,
            })
            .collect())
    }

    /// True when the active source's account changed and its library needs a resync.
    pub async fn switch_account(
        &self,
        id: &str,
        account: Option<String>,
    ) -> Result<(SourceInfo, bool), ApiError> {
        let (_, source) = self.resolve(id).await?;
        if !source.capabilities().accounts {
            return Err(ApiError::unsupported(
                "this source has no accounts to switch between",
            ));
        }
        let account = account.filter(|account| !account.is_empty());
        let current = self.snapshot().await;
        let previous = current
            .find_saved_server(id)
            .ok_or_else(|| ApiError::not_found("no such server"))?
            .account
            .clone();
        if previous == account {
            return Ok((self.source_info(id).await?, false));
        }
        let active = current.active.server_id() == Some(id);
        let target = id.to_string();
        // Likes queued under the old account would otherwise be pushed to the new one.
        self.db
            .discard_pending_favorites(id)
            .await
            .map_err(db_error)?;
        self.mutate(move |sources| {
            if let Some(saved) = sources.servers.iter_mut().find(|s| s.id == target) {
                saved.account.clone_from(&account);
            }
            if sources.active.server_id() == Some(target.as_str())
                && let Some(server) = sources.server.as_mut()
            {
                server.account = account;
            }
        })
        .await?;
        if active {
            self.session.reset_playback().await?;
            self.finish_source_change();
        } else {
            self.session.invalidate(Table::Servers);
        }
        Ok((self.source_info(id).await?, active))
    }

    pub async fn validate_source(&self, id: &str) -> Result<SourceState, ApiError> {
        self.probe(id, false).await
    }

    /// Probe `id` and record the answer; `announce` shows it as checking meanwhile, for a source with no answer of its own yet.
    pub(super) async fn probe(&self, id: &str, announce: bool) -> Result<SourceState, ApiError> {
        if self.removable.lock().await.contains_key(id) {
            return Ok(SourceState::Online);
        }
        let probe = self.probes.fetch_add(1, Ordering::Relaxed) + 1;
        if announce {
            self.record_status(id, probe, SourceState::Checking);
        }
        let seen = self.recovery.epoch();
        let outcome = once_more(
            || async {
                let (_, source) = self.resolve(id).await?;
                Ok::<_, ApiError>(self.upstream.validate(source.as_ref()).await)
            },
            |outcome| matches!(outcome, Ok(AuthOutcome::Expired)),
            || self.recover(id, seen),
        )
        .await?;
        let state = match outcome {
            AuthOutcome::Valid => SourceState::Online,
            AuthOutcome::Expired => SourceState::AuthExpired,
            AuthOutcome::Unreachable => SourceState::Offline,
        };
        self.record_status(id, probe, state);
        if state == SourceState::Offline {
            self.after_unreachable(id);
        }
        Ok(state)
    }
}
