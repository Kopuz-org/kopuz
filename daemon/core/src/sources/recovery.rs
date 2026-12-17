use super::*;

impl SourceService {
    pub async fn recovering<T, A>(&self, attempt: impl FnMut() -> A) -> Result<T, ApiError>
    where
        A: Future<Output = Result<T, ApiError>>,
    {
        self.recovering_with(attempt, None).await
    }

    /// [`Self::recovering`] for a request that names its source: recovery repairs
    /// the active source, so a request against another one is answered as it is.
    pub async fn recovering_for<T, A>(
        &self,
        id: &str,
        attempt: impl FnMut() -> A,
    ) -> Result<T, ApiError>
    where
        A: Future<Output = Result<T, ApiError>>,
    {
        self.recovering_with(attempt, Some(id)).await
    }

    /// The first attempt runs pinned to the sources it is served from, and only
    /// that source is repaired. The replay runs pinned to the repaired sources,
    /// and only when they still name the same source and account; otherwise
    /// the first answer stands.
    pub(super) async fn recovering_with<T, A>(
        &self,
        mut attempt: impl FnMut() -> A,
        named: Option<&str>,
    ) -> Result<T, ApiError>
    where
        A: Future<Output = Result<T, ApiError>>,
    {
        let seen = self.recovery.epoch();
        let served = match crate::recovery::pinned() {
            Some(pinned) => pinned,
            None => self.snapshot().await,
        };
        let first = crate::recovery::pinned_to(served.clone(), &mut attempt).await;
        let result = if auth_expired(&first)
            && let Some(repaired) = self.repair(&served, named, seen).await
        {
            crate::recovery::pinned_to(repaired, &mut attempt).await
        } else {
            first
        };
        if self.network_status().internet_down {
            self.check_network_soon();
        } else if matches!(&result, Err(error) if error.code == ErrorCode::SourceUnreachable)
            && let Some(id) = self.snapshot().await.active.server_id()
        {
            self.after_unreachable(id);
        }
        result
    }

    /// Repair the source that answered expired, and hand back the sources a
    /// replay may run on: the live ones, when they still name that source and
    /// account. A request that names its source is repaired only when that
    /// source served it.
    pub(super) async fn repair(
        &self,
        served: &Sources,
        named: Option<&str>,
        seen: u64,
    ) -> Option<Arc<Sources>> {
        let id = served.active.server_id()?;
        if named.is_some_and(|named| named != served.active.as_str())
            || self.snapshot().await.active != served.active
        {
            return None;
        }
        if !self.recover_source(id, seen).await {
            return None;
        }
        let now = self.snapshot().await;
        replays_on(served, &now).then_some(now)
    }

    pub(super) async fn recover_source(&self, id: &str, seen: u64) -> bool {
        // Once recovery gives up, the re-probe retries it, so each request against
        // a dead session does not read a browser profile.
        if self.status(id) == Some(SourceState::AuthExpired) {
            return false;
        }
        self.recover(id, seen).await
    }

    /// At most one attempt at a time across the daemon.
    pub(super) async fn recover(&self, id: &str, seen: u64) -> bool {
        self.recovery
            .run(seen, async {
                let recovered = self.recover_session(id).await;
                if !recovered {
                    let probe = self.probes.fetch_add(1, Ordering::Relaxed) + 1;
                    self.record_status(id, probe, SourceState::AuthExpired);
                }
                recovered
            })
            .await
    }

    pub(super) async fn recover_session(&self, id: &str) -> bool {
        let server = match self.db.load_server(id).await {
            Ok(Some(server))
                if server.service == config::MusicService::YtMusic
                    && server.access_token.is_some() =>
            {
                server
            }
            Ok(_) => return false,
            Err(error) => {
                tracing::warn!(%error, source = %id, "loading a source to recover its session failed");
                return false;
            }
        };
        let Some(cookies) = self.upstream.recover_ytmusic(&server, id).await else {
            tracing::warn!(source = %id, "the YouTube Music session expired and could not be recovered");
            return false;
        };
        // A browser profile signed in to another account would hand over that
        // account, and the retried write would land on it.
        let account = ytmusic_account(&server);
        if !server::ytmusic::same_account(&account, &cookies) {
            tracing::warn!(source = %id, "the recovered YouTube Music session belongs to another account; not taking it");
            return false;
        }
        let user = server.user_id.clone().or_else(|| account.first().cloned());
        let Some(from) = server.access_token.as_deref() else {
            return false;
        };
        // The stored session still stands, so the retry is all there is to do.
        // Storing it again would invalidate the servers table, and a read that
        // table re-runs would then recover on every answer.
        if from == cookies && user == server.user_id {
            return true;
        }
        match self.refresh_credentials(id, from, cookies, user).await {
            Ok(_) => {
                tracing::info!(source = %id, "recovered the YouTube Music session");
                true
            }
            // Whatever replaced the session meanwhile is the source's now, so
            // it is not marked expired; whether a replay may use it is for
            // `replays_on` to say.
            Err(error) if error.code == ErrorCode::Conflict => true,
            Err(error) => {
                tracing::warn!(%error, source = %id, "storing the recovered YouTube Music session failed");
                false
            }
        }
    }

    /// Probe the active source whenever it or its server entry changes, and retry one that is not online.
    pub fn watch_active(self: &Arc<Self>, mut sources: tokio::sync::watch::Receiver<Arc<Sources>>) {
        let service = self.clone();
        tokio::spawn(async move {
            let key = |sources: &Sources| (sources.active.clone(), sources.server.clone());
            let mut probed: Option<(config::Source, Option<config::MusicServer>)> = None;
            let mut retry = tokio::time::interval(RETRY_PROBE);
            retry.tick().await;
            let mut retry_due = false;
            loop {
                let next = key(&sources.borrow_and_update());
                let id = next.0.as_str().to_string();
                let moved = probed.as_ref() != Some(&next);
                let unsettled = retry_due && service.status(&id) != Some(SourceState::Online);
                // Left unprobed, so the first retry after offline mode ends probes it.
                let held = service.session.offline().offline_mode()
                    && !network::is_local(
                        &next.0,
                        next.1.as_ref().map(|server| server.url.as_str()),
                    );
                if (moved || unsettled) && !held {
                    let fresh = probed.as_ref().is_none_or(|(source, _)| *source != next.0);
                    probed = Some(next);

                    let service = service.clone();
                    tokio::spawn(async move {
                        if let Err(error) = service.probe(&id, fresh).await {
                            tracing::debug!(%error, source = %id, "probing the active source failed");
                        }
                    });
                }
                retry_due = tokio::select! {
                    changed = sources.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        false
                    }
                    _ = retry.tick() => true,
                };
            }
        });
    }

    /// Keep a source signed in without anyone asking. YouTube rotates its
    /// cookies and Spotify's tokens expire, and a frontend that had to do
    /// this was a frontend that had to hold the credential.
    pub fn spawn_credential_upkeep(self: &Arc<Self>) {
        let service = self.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(300));
            let mut since_spotify = 0u32;
            let mut since_client_version = 0u32;
            loop {
                ticker.tick().await;
                if service.session.offline().offline_mode() {
                    continue;
                }
                if since_client_version == 0 {
                    service.refresh_ytmusic_client_version().await;
                }
                since_client_version = (since_client_version + 1) % 12;
                service.rotate_ytmusic().await;
                since_spotify += 1;
                if since_spotify >= 6 {
                    since_spotify = 0;
                    service.refresh_spotify().await;
                }
            }
        });
    }

    pub(super) async fn refresh_ytmusic_client_version(&self) {
        if self.snapshot().await.active_service() != Some(config::MusicService::YtMusic) {
            return;
        }
        if let Err(error) = server::ytmusic::clients::refresh_live_version().await {
            tracing::warn!(%error, "reading the live YouTube Music client version failed; keeping the last one");
        }
    }

    pub(super) async fn rotate_ytmusic(&self) {
        let Some((cookies, id)) = ytmusic_rotation(&*self.snapshot().await) else {
            return;
        };
        match server::ytmusic::verify_session_keepalive::tick(&cookies).await {
            Ok(Some(rotated)) => {
                let user = server::ytmusic::derive_user_id(&rotated);
                if let Err(error) = self.refresh_credentials(&id, &cookies, rotated, user).await {
                    tracing::warn!(%error, "storing rotated YouTube Music cookies failed");
                }
            }
            Ok(None) => {}
            Err(error) => tracing::debug!(%error, "YouTube Music keepalive failed"),
        }
    }

    pub(super) async fn refresh_spotify(&self) {
        let sources = self.snapshot().await;
        let Some(server) = sources
            .server
            .as_ref()
            .filter(|server| server.service == config::MusicService::Spotify)
        else {
            return;
        };
        let (Some(packed), Some(id)) = (
            server.access_token.clone(),
            sources.active.server_id().map(str::to_string),
        ) else {
            return;
        };
        match server::spotify::auth::refresh_packed(&packed, server.url.clone()).await {
            Ok(refreshed) if refreshed != packed => {
                if let Err(error) = self
                    .refresh_credentials(&id, &packed, refreshed, None)
                    .await
                {
                    tracing::warn!(%error, "storing the refreshed Spotify token failed");
                }
            }
            Ok(_) => {}
            Err(error) => tracing::debug!(%error, "Spotify token refresh failed"),
        }
    }
}
