use super::*;

impl SourceService {
    pub(super) async fn upsert_folder_source(
        &self,
        draft: SourceDraft,
    ) -> Result<SourceInfo, ApiError> {
        self.config.ensure_unlocked(&LOCAL_SOURCES).await?;
        if let Some(problem) = crate::services::check_folders(&draft).first() {
            return Err(problem.error());
        }
        let id = draft
            .id
            .clone()
            .unwrap_or_else(|| format!("local:{}", uuid::Uuid::new_v4()));
        if !id.starts_with("local:") && id != config::DEFAULT_LOCAL_ID {
            return Err(ApiError::invalid_input("that is not a folder source id"));
        }
        let saved = config::SavedLocalSource {
            id: id.clone(),
            name: draft.name.trim().to_string(),
            directories: crate::services::folder_paths(&draft.values)
                .into_iter()
                .map(PathBuf::from)
                .collect(),
        };
        self.config
            .mutate_state(&LOCAL_SOURCES, move |config| {
                match config
                    .library
                    .local_sources
                    .iter_mut()
                    .find(|source| source.id == saved.id)
                {
                    Some(existing) => *existing = saved,
                    None => config.library.local_sources.push(saved),
                }
            })
            .await?;
        self.refresh_active().await;
        self.session.invalidate(Table::Servers);
        self.source_info(&id).await
    }

    pub(super) async fn delete_folder_source(&self, id: &str) -> Result<(), ApiError> {
        self.config.ensure_unlocked(&LOCAL_SOURCES).await?;
        if id == config::DEFAULT_LOCAL_ID {
            return Err(
                ApiError::invalid_input("the default folder source cannot be deleted")
                    .because(ErrorReason::DefaultSourceUndeletable),
            );
        }
        let current = self.current().await;
        if !current
            .library
            .local_sources
            .iter()
            .any(|source| source.id == id)
        {
            return Err(ApiError::not_found("no such source"));
        }
        let was_active = self.snapshot().await.active.local_library_id() == Some(id);
        let id_owned = id.to_string();
        // The folder list goes first, so the session forgets the queue of the source it leaves rather than parking it.
        self.config
            .mutate_state(&LOCAL_SOURCES, move |config| {
                config.library.remove_local_source(&id_owned);
            })
            .await?;
        // The session drops this source's queue itself once its pending saves land, so none outlives the purge.
        let removed = id.to_string();
        self.mutate(move |sources| {
            if sources.active.local_library_id() == Some(removed.as_str()) {
                sources.clear_active();
            }
        })
        .await?;
        if !was_active {
            self.refresh_active().await;
        }
        self.db
            .purge_source(&config::Source::from_column(id))
            .await
            .map_err(db_error)?;
        if was_active {
            self.finish_source_change();
        } else {
            self.session.invalidate(Table::Servers);
        }
        Ok(())
    }

    /// Replace a folder source's folders.
    pub(super) async fn set_folder_settings(
        &self,
        id: &str,
        values: &[api::FieldValue],
    ) -> Result<SourceInfo, ApiError> {
        let Some(folders) = api::schema::value_of(values, crate::services::DIRECTORIES) else {
            return self.source_info(id).await;
        };
        let Ok(directories) = serde_json::from_str::<Vec<String>>(folders) else {
            return Err(ApiError::invalid_input(
                "source directories must be a list of paths",
            ));
        };
        if directories.iter().any(|path| path.trim().is_empty()) {
            return Err(
                ApiError::invalid_input("a source directory cannot be empty")
                    .because(ErrorReason::EmptySourceFolder),
            );
        }
        self.config.ensure_unlocked(&LOCAL_SOURCES).await?;
        let current = self.current().await;
        if !current
            .library
            .local_sources
            .iter()
            .any(|saved| saved.id == id)
        {
            return Err(ApiError::not_found("no such source"));
        }
        let target = id.to_string();
        self.config
            .mutate_state(&LOCAL_SOURCES, move |config| {
                if let Some(saved) = config
                    .library
                    .local_sources
                    .iter_mut()
                    .find(|saved| saved.id == target)
                {
                    saved.directories = directories.into_iter().map(PathBuf::from).collect();
                }
            })
            .await?;
        self.refresh_active().await;
        self.session.invalidate(Table::Servers);
        self.source_info(id).await
    }

    pub(super) async fn upsert_server(&self, draft: SourceDraft) -> Result<SourceInfo, ApiError> {
        let service = Self::drafted_service(&draft)?;
        let (_, problems) = crate::services::check(service, &draft);
        if let Some(problem) = problems.first() {
            return Err(problem.error());
        }
        let id = draft
            .id
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        Self::validate_server_id(&id)?;
        let mut saved = config::SavedServer::new(String::new(), String::new(), service);
        saved.id = id.clone();
        crate::services::apply(service, &draft, &mut saved);
        // A plugin reading folders keeps them as the source's library roots.
        let folders = (service == config::MusicService::Plugin
            && crate::services::plugin_reads_folders(&draft.service))
        .then(|| crate::services::folder_paths(&draft.values));
        let secret = api::schema::value_of(&draft.secrets, crate::services::TOKEN)
            .map(str::trim)
            .filter(|secret| !secret.is_empty())
            .map(str::to_string);
        let current = self.snapshot().await;
        let creating = current.find_saved_server(&id).is_none();
        // Complete Soloist cleanup before changing the saved service so a failed
        // cleanup remains detectable and retryable on the next save.
        if service != config::MusicService::Spotify
            && current
                .find_saved_server(&id)
                .is_some_and(|old| old.service == config::MusicService::Spotify)
        {
            self.save_soloist_key(&id, "").await?;
        }
        // Changing where the active server points invalidates whatever is
        // loaded from it, so playback stops rather than carrying on against
        // the old backend.
        let backend_changed = current.active.server_id() == Some(id.as_str())
            && current
                .server
                .as_ref()
                .is_some_and(|server| server.service != saved.service || server.url != saved.url);
        self.mutate(move |sources| {
            match sources
                .servers
                .iter_mut()
                .find(|entry| entry.id == saved.id)
            {
                // The form carries neither the imported profile nor the
                // account choice, so an edit keeps them unless the source
                // now speaks another service.
                Some(existing) => {
                    let same_service = existing.service == saved.service;
                    let profile = existing.yt_profile.take().filter(|_| same_service);
                    let account = existing.account.take().filter(|_| same_service);
                    *existing = saved.clone();
                    existing.yt_profile = profile;
                    existing.account = account;
                }
                None => sources.servers.push(saved.clone()),
            }
            if let Some(folders) = folders {
                sources.set_folders_for(&saved.id, folders);
            }
            if sources.active.server_id() == Some(saved.id.as_str())
                && let Some(server) = sources.server.as_mut()
            {
                if server.service != saved.service {
                    server.account = None;
                }
                server.name.clone_from(&saved.name);
                server.url.clone_from(&saved.url);
                server.service = saved.service;
                server.yt_browser = saved.yt_browser;
                server.yt_anonymous = saved.yt_anonymous;
                server
                    .apple_music_storefront
                    .clone_from(&saved.apple_music_storefront);
                server
                    .apple_music_language
                    .clone_from(&saved.apple_music_language);
            }
        })
        .await?;
        if service == config::MusicService::Spotify
            && let Some(key) = api::schema::value_of(&draft.secrets, crate::services::SOLOIST_KEY)
            && !key.trim().is_empty()
            && let Err(error) = self.save_soloist_key(&id, key).await
        {
            if creating {
                let rollback_id = id.clone();
                let _ = self
                    .mutate(move |sources| {
                        let selected = sources.active.server_id() == Some(rollback_id.as_str());
                        sources.remove_saved_server(&rollback_id);
                        if selected {
                            sources.clear_active();
                        }
                    })
                    .await;
            }
            return Err(error);
        }
        if backend_changed {
            self.session.reset_playback().await?;
        }
        self.session.invalidate(Table::Servers);

        if let Some(secret) = secret {
            return self
                .provision_credentials(api::CredentialProvision {
                    server_id: id,
                    secret,
                    user_id: Some("me".to_string()),
                    browser: None,
                })
                .await;
        }
        self.source_info(&id).await
    }

    /// Answer a source's own options, leaving absent keys alone; the Spotify ones are settings, so they go through the config first.
    pub async fn set_source_settings(
        &self,
        id: &str,
        values: Vec<api::FieldValue>,
    ) -> Result<SourceInfo, ApiError> {
        if matches!(
            config::Source::from_column(id),
            config::Source::LocalLibrary(_)
        ) {
            return self.set_folder_settings(id, &values).await;
        }
        let current = self.snapshot().await;
        let Some(existing) = current.find_saved_server(id) else {
            return Err(ApiError::not_found("no such server"));
        };
        let config_keys = crate::services::config_keys(existing, &values);
        let service = existing.service;
        let folders = api::schema::value_of(&values, crate::services::DIRECTORIES)
            .map(api::schema::decode_directories);
        if let Some(folders) = &folders
            && folders.iter().any(|path| path.trim().is_empty())
        {
            return Err(
                ApiError::invalid_input("a source directory cannot be empty")
                    .because(ErrorReason::EmptySourceFolder),
            );
        }
        self.config.ensure_unlocked(&config_keys).await?;
        if service == config::MusicService::Spotify
            && let Some(key) = api::schema::value_of(&values, crate::services::SOLOIST_KEY)
            && !key.trim().is_empty()
        {
            let _lock = self.soloist_keys.lock().await;
            if !self
                .snapshot()
                .await
                .find_saved_server(id)
                .is_some_and(|server| server.service == config::MusicService::Spotify)
            {
                return Err(ApiError::not_found("no such server"));
            }
            self.save_soloist_key(id, key).await?;
        }
        if !config_keys.is_empty() {
            let answers = values.clone();
            self.config
                .mutate_state(&config_keys, move |config| {
                    crate::services::apply_config_settings(service, &answers, config);
                })
                .await?;
        }
        let target = id.to_string();
        self.mutate(move |sources| {
            let Some(index) = sources
                .servers
                .iter()
                .position(|server| server.id == target)
            else {
                return;
            };
            let mut saved = sources.servers[index].clone();
            crate::services::apply_server_settings(&values, &mut saved);
            sources.servers[index] = saved.clone();
            if let Some(folders) = folders {
                sources.set_folders_for(&saved.id, folders);
            }
            if sources.active.server_id() == Some(saved.id.as_str())
                && let Some(server) = sources.server.as_mut()
            {
                server.yt_browser = saved.yt_browser;
                server
                    .apple_music_storefront
                    .clone_from(&saved.apple_music_storefront);
                server
                    .apple_music_language
                    .clone_from(&saved.apple_music_language);
            }
        })
        .await?;
        self.session.invalidate(Table::Servers);
        self.source_info(id).await
    }

    pub(super) async fn delete_server(&self, id: &str) -> Result<(), ApiError> {
        let _credentials = self.credentials.lock().await;
        let _soloist_lock = self.soloist_keys.lock().await;
        let current = self.snapshot().await;
        let service = current
            .servers
            .iter()
            .find(|server| server.id == id)
            .map(|server| server.service);
        let was_active = current.active.server_id() == Some(id);
        // Complete Soloist credential and profile cleanup before removing the
        // source row so a cleanup failure stays retryable.
        if service == Some(config::MusicService::Spotify) {
            self.save_soloist_key(id, "").await?;
        }
        let id_owned = id.to_string();
        self.mutate(move |sources| {
            let selected = sources.active.server_id() == Some(id_owned.as_str());
            sources.remove_saved_server(&id_owned);
            if selected {
                sources.clear_active();
            }
        })
        .await?;
        drop(_soloist_lock);
        if was_active {
            self.finish_source_change();
        } else {
            self.session.invalidate(Table::Servers);
        }

        #[cfg(not(target_os = "android"))]
        match service {
            Some(config::MusicService::YtMusic) => {
                let _ = server::ytmusic::isolated_profile::delete_profile(id);
            }
            Some(config::MusicService::SoundCloud) => {
                let _ = server::soundcloud::signin::delete_profile(id);
            }
            Some(config::MusicService::AppleMusic) => {
                let _ = server::applemusic::signin::delete_profile(id);
            }
            _ => {}
        }
        #[cfg(target_os = "android")]
        let _ = service;
        Ok(())
    }

    /// Store a secret a caller obtained elsewhere. Write-only: nothing that
    /// comes back out of this service contains it.
    pub async fn provision_credentials(
        &self,
        provision: CredentialProvision,
    ) -> Result<SourceInfo, ApiError> {
        self.store_credentials(provision, None).await
    }

    /// Update a source's stored secret in place during background cookie
    /// rotation or session recovery. Never treats renewed session cookies as
    /// an account switch that clears playback.
    /// `from` is the secret the refresh started from; one changed or cleared
    /// meanwhile is kept, and the refresh answered with a conflict.
    pub(super) async fn refresh_credentials(
        &self,
        server_id: &str,
        from: &str,
        secret: String,
        fallback_user_id: Option<String>,
    ) -> Result<SourceInfo, ApiError> {
        if secret.is_empty() {
            return Err(ApiError::invalid_input("the credential is empty"));
        }
        let _credentials = self.credentials.lock().await;
        let mut server = self
            .db
            .load_server(server_id)
            .await
            .map_err(db_error)?
            .ok_or_else(|| ApiError::not_found("no such server"))?;
        if server.access_token.as_deref() != Some(from) {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "the credential changed while it was being refreshed",
            ));
        }
        server.access_token = Some(secret);
        if server.user_id.is_none() {
            server.user_id = fallback_user_id;
        }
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
                    saved.account = existing.account.clone();
                    live.account = existing.account.clone();
                    *existing = saved;
                }
                None => sources.servers.push(saved),
            }
            if sources.active.server_id() == Some(server_id) {
                sources.server = Some(live);
            }
        })
        .await?;
        self.db
            .set_server_credentials(server_id, token.as_deref(), user.as_deref())
            .await
            .map_err(db_error)?;
        self.session.invalidate(Table::Servers);
        self.source_info(server_id).await
    }

    /// A browser sign-in names no profile, which forgets an earlier import's.
    pub(super) async fn store_credentials(
        &self,
        provision: CredentialProvision,
        profile: Option<String>,
    ) -> Result<SourceInfo, ApiError> {
        if provision.secret.is_empty() {
            return Err(ApiError::invalid_input("the credential is empty"));
        }
        let _credentials = self.credentials.lock().await;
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
        let _credentials = self.credentials.lock().await;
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
        let server = self
            .db
            .load_server(id)
            .await
            .map_err(db_error)?
            .ok_or_else(|| ApiError::not_found("no such server"))?;

        if server.service == config::MusicService::Plugin {
            return self.authenticate_plugin_source(server).await;
        }
        #[cfg(target_os = "android")]
        {
            let (secret, user_id) = crate::android_signin::sign_in(server.service, server.url)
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
    pub(super) async fn authenticate_plugin_source(
        &self,
        server: config::MusicServer,
    ) -> Result<SourceInfo, ApiError> {
        let server_id = server
            .id
            .ok_or_else(|| ApiError::not_found("no such server"))?;
        let device_id = self.snapshot().await.device_id.clone();
        let client = server::provider::ProviderClient::new(server.service, server.url, device_id)
            .with_plugin_service(server.plugin_service);
        #[cfg(target_os = "android")]
        let auth = crate::android_signin::run_browser(|open| async move {
            client
                .with_browser(open)
                .login("", "")
                .await
                .map_err(source_error)
        })
        .await?;
        #[cfg(not(target_os = "android"))]
        let auth = client
            .with_browser(plugin_browser())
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

    pub(crate) async fn soloist_key(&self, id: &str) -> Result<Option<String>, ApiError> {
        let mut credentials = self
            .db
            .integration_credentials()
            .await
            .map_err(|_| ApiError::internal("Could not read the Soloist key"))?;
        Ok(credentials.remove(&format!("spotify/soloist/{id}")))
    }

    pub(super) async fn save_soloist_key(&self, id: &str, key: &str) -> Result<(), ApiError> {
        let key = key.trim();
        if key.is_empty() {
            server::spotify::soloist::delete_profile(id)
                .await
                .map_err(|_| ApiError::internal("Could not remove the Soloist profile"))?;
        }
        self.db
            .set_integration_credential(&format!("spotify/soloist/{id}"), key)
            .await
            .map_err(|_| ApiError::internal("Could not save the Soloist key"))?;
        Ok(())
    }
}
