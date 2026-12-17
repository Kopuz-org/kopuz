use super::*;

impl SourceService {
    pub async fn snapshot(&self) -> Arc<Sources> {
        self.current.lock().await.running()
    }

    /// Change the sources, persist what moved, and pass them on while still locked, so the session sees changes in the order they were saved.
    pub async fn mutate(
        &self,
        mutate: impl FnOnce(&mut Sources) + Send,
    ) -> Result<Arc<Sources>, ApiError> {
        self.change_sources(mutate, false).await
    }

    pub(super) async fn change_sources(
        &self,
        mutate: impl FnOnce(&mut Sources) + Send,
        select_saved: bool,
    ) -> Result<Arc<Sources>, ApiError> {
        let mut held = self.current.lock().await;
        let mut next = Sources::clone(&held.saved);
        mutate(&mut next);
        if next == *held.saved && !(select_saved && held.temporary.is_some()) {
            return Ok(held.running());
        }
        persist(&self.db, &held.saved, &next)
            .await
            .map_err(db_error)?;
        held.saved = Arc::new(next);
        if select_saved {
            held.temporary = None;
        }
        let next = held.running();
        self.session
            .set_active_source(Some(self.build_active(&next)));
        let adopted = self.session.adopt_sources(next.clone());
        drop(held);
        // A caller told of the change reads it back at once, so the library reads have to have moved first.
        let _ = adopted.await;
        Ok(next)
    }

    pub(super) fn build_active(&self, sources: &Sources) -> server::source::ActiveSource {
        Arc::from(server::source::active(self.db.clone(), sources))
    }

    /// Rebuild the active media source after the folder sources changed beside it.
    pub(super) async fn refresh_active(&self) {
        let held = self.current.lock().await;
        self.session
            .set_active_source(Some(self.build_active(&held.running())));
    }

    /// A plugin was installed or removed: rebuild the active source, which
    /// may be one it serves.
    pub async fn plugins_changed(&self) {
        self.refresh_active().await;
    }

    /// The last probe answer for `id`, if it has been probed.
    pub fn status(&self, id: &str) -> Option<SourceState> {
        let status = self.status.lock().ok()?;
        status.get(id).map(|(_, state)| *state)
    }

    /// Store a probe's answer unless a later probe of the same source already wrote; announce it when it moved.
    pub(super) fn record_status(&self, id: &str, probe: u64, state: SourceState) {
        let Ok(mut status) = self.status.lock() else {
            return;
        };
        let previous = status.get(id).copied();
        if previous.is_some_and(|(at, _)| at > probe) {
            return;
        }
        status.insert(id.to_string(), (probe, state));
        drop(status);
        if previous.map(|(_, was)| was) != Some(state) {
            self.session.publish_source_status(id, state);
        }
    }

    pub(super) async fn current(&self) -> config::Settings {
        self.config.snapshot().await
    }

    /// A source id reserved for local libraries must not be claimed by a
    /// server, or the two namespaces collide.
    pub(crate) fn validate_server_id(id: &str) -> Result<(), ApiError> {
        if id.is_empty()
            || id == "local"
            || id.starts_with("local:")
            || id.starts_with("removable:")
        {
            return Err(ApiError::invalid_input(
                "that id is reserved for local sources",
            ));
        }
        Ok(())
    }

    /// The sources as they would be with `id` active and the source built from them, to describe one without switching to it.
    pub(super) async fn resolve(
        &self,
        id: &str,
    ) -> Result<(Sources, server::source::ActiveSource), ApiError> {
        let mut sources = Sources::clone(&*self.snapshot().await);
        match config::Source::from_column(id) {
            config::Source::LocalLibrary(local_id) => {
                if !self
                    .current()
                    .await
                    .library
                    .local_sources
                    .iter()
                    .any(|saved| saved.id == local_id)
                {
                    return Err(ApiError::not_found("no such local source"));
                }
                sources.set_active_local(config::Source::LocalLibrary(local_id));
            }
            config::Source::Server(server_id) => {
                let temporary = self.removable.lock().await.get(&server_id).cloned();
                let server = match temporary {
                    Some(server) => server,
                    None => self
                        .db
                        .load_server(&server_id)
                        .await
                        .map_err(db_error)?
                        .ok_or_else(|| ApiError::not_found("no such server"))?,
                };
                sources.set_active_server(server);
            }
        }
        let active = self.build_active(&sources);
        Ok((sources, active))
    }

    pub async fn sources(&self) -> Result<Vec<SourceInfo>, ApiError> {
        let config = self.current().await;
        let servers = self.snapshot().await;
        let mut ids: Vec<String> = config
            .library
            .local_sources
            .iter()
            .map(|source| source.id.clone())
            .chain(servers.servers.iter().map(|server| server.id.clone()))
            .collect();
        let mut temporary: Vec<_> = self.removable.lock().await.keys().cloned().collect();
        temporary.sort();
        ids.extend(temporary);
        let mut sources = Vec::with_capacity(ids.len());
        for id in ids {
            match self.source_info(&id).await {
                Ok(info) => sources.push(info),
                Err(_) if id.starts_with("removable:") => {}
                Err(error) => return Err(error),
            }
        }
        Ok(sources)
    }

    /// Whether a browser sign-in can run here at all. A sandboxed daemon with
    /// no host access cannot spawn one, and a client should say so before
    /// offering a source whose only sign-in is a browser one.
    pub async fn can_open_browser(&self) -> bool {
        #[cfg(target_os = "android")]
        {
            true
        }
        #[cfg(not(target_os = "android"))]
        {
            server::cookies::has_host_spawn().await
        }
    }

    /// Everything a client holds is about to be wrong, so say so once rather
    /// than leaving it to notice per table.
    pub(super) fn finish_source_change(&self) {
        self.session.clear_error();
        for table in [
            Table::Servers,
            Table::Tracks,
            Table::Albums,
            Table::Playlists,
            Table::Folders,
            Table::Favorites,
            Table::Recents,
        ] {
            self.session.invalidate(table);
        }
    }

    /// A switch someone asked for; while the internet is down, only to a source that works without it.
    pub async fn switch_source(&self, id: &str) -> Result<SourceInfo, ApiError> {
        if self.network_status().internet_down {
            let (target, _) = self.resolve(id).await?;
            if network::needs_internet(&target)
                && self.check_network_spaced(network::NUDGE_SPACING).await == Verdict::Down
            {
                return Err(ApiError::new(
                    ErrorCode::SourceUnreachable,
                    "the internet is down, and only sources on this machine or its network work without it",
                )
                .because(ErrorReason::NetworkDown));
            }
        }
        let info = self.switch_to(id).await?;
        self.forget_left_source(None);
        Ok(info)
    }

    pub(super) async fn switch_to(&self, id: &str) -> Result<SourceInfo, ApiError> {
        {
            // Serialize acceptance with removal so an ejected disc cannot become active.
            let removable = self.removable.lock().await;
            if let Some(server) = removable.get(id) {
                self.set_temporary_source(server.clone()).await;
                drop(removable);
                self.finish_source_change();
                return self.source_info(id).await;
            }
        }
        let previous = self.snapshot().await.active.clone();
        let (target, _) = self.resolve(id).await?;
        let source = target.active.clone();
        let changed = previous != source;
        let server = target.server.clone();
        self.change_sources(
            move |sources| match source {
                config::Source::LocalLibrary(_) => sources.set_active_local(source),
                config::Source::Server(_) => {
                    if let Some(server) = server {
                        sources.set_active_server(server);
                    }
                }
            },
            true,
        )
        .await?;
        if changed {
            self.finish_source_change();
        }
        self.source_info(id).await
    }

    /// Which service a draft names, refused as invalid input if it is not one
    /// this daemon has.
    pub(super) fn drafted_service(draft: &SourceDraft) -> Result<config::MusicService, ApiError> {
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
}
