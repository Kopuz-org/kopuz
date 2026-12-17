use super::*;

impl SourceService {
    pub fn network_status(&self) -> NetworkStatus {
        self.network
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub(super) fn publish_network(&self) {
        self.session
            .emit_event(ApiEvent::NetworkStatus(self.network_status()));
    }

    /// The source to offer back is gone once someone picks a source, or once it is deleted.
    pub(super) fn forget_left_source(&self, deleted: Option<&str>) {
        {
            let mut status = self.network.lock().unwrap_or_else(PoisonError::into_inner);
            match (&status.left_source, deleted) {
                (None, _) => return,
                (Some(left), Some(deleted)) if left != deleted => return,
                _ => status.left_source = None,
            }
        }
        self.publish_network();
    }

    /// A source failed to answer: ask about the internet in the background, if the source needs it and holds what it needs to answer.
    pub(super) fn after_unreachable(&self, id: &str) {
        let Some(me) = self.me.upgrade() else {
            return;
        };
        let id = id.to_string();
        self.runtime.spawn(async move {
            if me.needs_internet(&id).await {
                me.check_network(false).await;
            }
        });
    }

    /// Someone used the app while the internet is down, which is a cue to look again now rather than at the next scheduled recheck.
    pub fn check_network_soon(&self) {
        if !self.network_status().internet_down {
            return;
        }
        let Some(me) = self.me.upgrade() else {
            return;
        };
        self.runtime.spawn(async move {
            me.check_network_spaced(network::NUDGE_SPACING).await;
        });
    }

    /// A server across the internet with a sign-in or anonymous access, so its silence says something about the connection.
    pub(super) async fn needs_internet(&self, id: &str) -> bool {
        let source = config::Source::from_column(id);
        if source.server_id().is_none() {
            return false;
        }
        let Ok(Some(server)) = self.db.load_server(id).await else {
            return false;
        };
        let needs_none =
            crate::services::sign_in(&crate::services::ServerView::from(&server), false)
                == api::SignInKind::None;
        let usable = server.access_token.is_some() || needs_none;
        usable
            && !crate::services::server_reads_folders(
                server.service,
                server.plugin_service.as_deref(),
            )
            && !network::is_local(&source, Some(&server.url))
    }

    /// One spaced, shared connectivity check and what follows from it; `fresh` skips the spacing, as a scheduled recheck does.
    pub(super) async fn check_network(&self, fresh: bool) -> Verdict {
        let spacing = match fresh {
            true => Duration::ZERO,
            false => network::CHECK_SPACING,
        };
        self.check_network_spaced(spacing).await
    }

    /// The check and what follows from it, joining one begun within `spacing`.
    pub(super) async fn check_network_spaced(&self, spacing: Duration) -> Verdict {
        let urls = self.current().await.system.connectivity_check_urls;
        if urls.is_empty() {
            self.internet_came_back();
            return Verdict::Unchecked;
        }
        let upstream = self.upstream.clone();
        let verdict = self
            .checker
            .run(spacing, || async move { upstream.internet(&urls).await })
            .await;
        match verdict {
            Verdict::Down => self.internet_went_down().await,
            Verdict::Up | Verdict::Unchecked => self.internet_came_back(),
        }
        verdict
    }

    pub(super) async fn internet_went_down(&self) {
        {
            let mut status = self.network.lock().unwrap_or_else(PoisonError::into_inner);
            if status.internet_down {
                return;
            }
            status.internet_down = true;
        }
        let sources = self.snapshot().await;
        let active = sources.active.clone();
        if network::needs_internet(&sources) {
            match self.local_fallback(&sources).await {
                Some(target) => match self.switch_to(target.as_str()).await {
                    Ok(_) => {
                        tracing::info!(
                            from = active.as_str(),
                            to = target.as_str(),
                            "the internet is down; moved to a source that works without it"
                        );
                        self.network
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .left_source = Some(active.as_str().to_string());
                    }
                    Err(error) => {
                        tracing::warn!(%error, "moving off a source that needs the internet failed")
                    }
                },
                None => self.enter_offline_mode(),
            }
        }
        self.publish_network();
        self.spawn_rechecks();
    }

    /// The best source that works without the internet and holds music; a library with nothing in it is no place to land.
    pub(super) async fn local_fallback(&self, sources: &Sources) -> Option<config::Source> {
        for candidate in network::local_candidates(&self.current().await, &sources.servers) {
            let filter = db::TrackFilter {
                source: candidate.clone(),
                ..db::TrackFilter::default()
            };
            if self.db.tracks_count(&filter).await.is_ok_and(|n| n > 0) {
                return Some(candidate);
            }
        }
        None
    }

    /// No source works without the internet, so the active one stays and offline mode keeps it to the songs with a copy here.
    pub(super) fn enter_offline_mode(&self) {
        {
            let mut status = self.network.lock().unwrap_or_else(PoisonError::into_inner);
            if status.offline_mode.is_on() {
                return;
            }
            status.offline_mode = OfflineMode::Automatic;
        }
        tracing::info!(
            "the internet is down and no source works without it; offline mode keeps to downloads and cached songs"
        );
        self.offline_mode_moved();
    }

    /// Enter offline mode at someone's asking, or leave it however it was entered; only this leaves it.
    pub fn set_offline(&self, on: bool) -> NetworkStatus {
        let next = match on {
            true => OfflineMode::Requested,
            false => OfflineMode::Off,
        };
        let moved = {
            let mut status = self.network.lock().unwrap_or_else(PoisonError::into_inner);
            std::mem::replace(&mut status.offline_mode, next).is_on() != next.is_on()
        };
        tracing::info!(on, "offline mode set");
        if moved {
            self.offline_mode_moved();
        } else {
            self.publish_network();
        }
        self.network_status()
    }

    /// Offline mode came on or went off: listings change what they hold, and every frontend hears it.
    pub(super) fn offline_mode_moved(&self) {
        let on = self.network_status().offline_mode.is_on();
        self.session.offline().set_offline_mode(on);
        for table in [Table::Tracks, Table::Albums, Table::Artists, Table::Recents] {
            self.session.invalidate(table);
        }
        self.publish_network();
    }

    pub(super) fn internet_came_back(&self) {
        {
            let mut status = self.network.lock().unwrap_or_else(PoisonError::into_inner);
            if !status.internet_down {
                return;
            }
            status.internet_down = false;
        }
        tracing::info!("the internet is back");
        self.publish_network();
    }

    /// While the internet is down, look again on a backoff until it is back.
    pub(super) fn spawn_rechecks(&self) {
        if self.rechecking.swap(true, Ordering::SeqCst) {
            return;
        }
        let Some(me) = self.me.upgrade() else {
            self.rechecking.store(false, Ordering::SeqCst);
            return;
        };
        self.runtime.spawn(async move {
            let mut attempt = 0;
            while me.network_status().internet_down {
                tokio::time::sleep(network::recheck_delay(attempt)).await;
                attempt += 1;
                if me.check_network(true).await != Verdict::Down {
                    break;
                }
            }
            me.rechecking.store(false, Ordering::SeqCst);
            if me.network_status().internet_down {
                me.spawn_rechecks();
            }
        });
    }

    /// Ask about the internet when playback fails for want of a connection, as a failed request does.
    pub fn watch_network(self: &Arc<Self>) {
        use tokio::sync::broadcast::error::RecvError;
        let service = self.clone();
        let mut events = self.session.subscribe();
        self.runtime.spawn(async move {
            let mut failing = false;
            loop {
                match events.recv().await {
                    Ok(ApiEvent::PlayerState(state)) => {
                        let unreachable = state
                            .error
                            .as_ref()
                            .is_some_and(|error| error.code == ErrorCode::SourceUnreachable);
                        if unreachable
                            && !failing
                            && let Some(id) = service.snapshot().await.active.server_id()
                        {
                            service.after_unreachable(id);
                        }
                        failing = unreachable;
                    }
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => break,
                }
            }
        });
    }
}
