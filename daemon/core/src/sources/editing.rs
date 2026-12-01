//! Adding, editing and removing sources, local folders and servers alike.

use std::path::PathBuf;

use api::{ApiError, ErrorReason, SourceDraft, SourceInfo, Table};

use super::{LOCAL_SOURCES, SourceService, db_error};

impl SourceService {
    async fn upsert_folder_source(&self, draft: SourceDraft) -> Result<SourceInfo, ApiError> {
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

    async fn delete_folder_source(&self, id: &str) -> Result<(), ApiError> {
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
    async fn set_folder_settings(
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

    /// Which service a draft names, refused as invalid input if it is not one
    /// this daemon has.
    fn drafted_service(draft: &SourceDraft) -> Result<config::MusicService, ApiError> {
        crate::services::resolve(&draft.service)
            .ok_or_else(|| ApiError::invalid_input("no such service"))
    }

    pub async fn services(&self) -> Vec<api::ServiceInfo> {
        crate::services::all()
    }

    pub async fn check_source_draft(
        &self,
        draft: SourceDraft,
    ) -> Result<api::DraftCheck, ApiError> {
        if draft.service == crate::services::FOLDERS {
            return Ok(api::DraftCheck {
                sign_in: api::SignInKind::None,
                problems: crate::services::problems(&crate::services::check_folders(&draft)),
            });
        }
        let service = Self::drafted_service(&draft)?;
        let (sign_in, problems) = crate::services::check(service, &draft);
        Ok(api::DraftCheck {
            sign_in,
            problems: crate::services::problems(&problems),
        })
    }

    pub async fn probe_source_draft(
        &self,
        draft: SourceDraft,
    ) -> Result<api::DraftProbe, ApiError> {
        use crate::services::{PROBE_FILE_CAP, PROBE_WALK_BUDGET, ProbeTarget};
        match crate::services::probe_target(&draft)? {
            ProbeTarget::Folders(paths) => {
                let walk = move || {
                    paths
                        .iter()
                        .map(|path| {
                            let deadline = std::time::Instant::now() + PROBE_WALK_BUDGET;
                            crate::services::probe_folder(path, PROBE_FILE_CAP, deadline)
                        })
                        .collect()
                };
                let probes = self.runtime.spawn_blocking(walk).await.map_err(|error| {
                    ApiError::internal(format!("a folder probe stopped: {error}"))
                })?;
                Ok(api::DraftProbe::Folders(probes))
            }
            ProbeTarget::Server(url) => {
                let client = crate::services::probe_client()?;
                Ok(api::DraftProbe::Server(
                    crate::services::probe_server(&client, &url).await,
                ))
            }
            ProbeTarget::Nothing => Ok(api::DraftProbe::NotProbeable),
        }
    }

    pub async fn upsert_source(&self, draft: SourceDraft) -> Result<SourceInfo, ApiError> {
        if draft.service == "cdda" {
            return Err(ApiError::invalid_input(
                "Audio CDs are detected automatically when inserted",
            ));
        }
        if draft.service == crate::services::FOLDERS {
            return self.upsert_folder_source(draft).await;
        }
        self.upsert_server(draft).await
    }

    pub async fn delete_source(&self, id: &str) -> Result<(), ApiError> {
        match config::Source::from_column(id) {
            config::Source::LocalLibrary(_) => self.delete_folder_source(id).await,
            config::Source::Server(_) => self.delete_server(id).await,
        }?;
        self.forget_left_source(Some(id));
        self.session.offline().cache().forget_source(id).await;
        Ok(())
    }

    async fn upsert_server(&self, draft: SourceDraft) -> Result<SourceInfo, ApiError> {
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

    async fn delete_server(&self, id: &str) -> Result<(), ApiError> {
        let current = self.snapshot().await;
        let service = current
            .servers
            .iter()
            .find(|server| server.id == id)
            .map(|server| server.service);
        let was_active = current.active.server_id() == Some(id);
        let id_owned = id.to_string();
        self.mutate(move |sources| {
            let selected = sources.active.server_id() == Some(id_owned.as_str());
            sources.remove_saved_server(&id_owned);
            if selected {
                sources.clear_active();
            }
        })
        .await?;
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
}
