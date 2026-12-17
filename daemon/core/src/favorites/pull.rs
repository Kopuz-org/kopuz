//! Importing the favorites a server already holds.
//!
//! Distinct from the reconcile in the parent module, which only pushes local
//! likes and unlikes: this walks what the remote has and materializes it, so
//! a fresh sign-in shows the user's library rather than an empty page.
//!
//! Which shape the walk takes is the source's capability, not its identity.
//! `Instant` sources answer with the whole set at once; `Paginated` ones (YT
//! Music) hand back a cursor at a time, repeat tracks across page boundaries,
//! and need an epoch sweep to notice what was unliked while we were away.

use std::collections::HashSet;

use api::{ApiError, ErrorCode, JobKind, Table};
use reader::models::Track;
use server::source::{ActiveSource, FavoritesSync};

use crate::jobs::JobCtx;

impl super::FavoritesService {
    /// Whether a pull would tell us anything we do not already know. Skipping
    /// is per-shape: a paginated import runs once, an instant one re-runs
    /// after fifteen minutes.
    async fn pull_is_stale(&self, source: &ActiveSource, server_id: &str) -> bool {
        match source.capabilities().favorites_sync {
            FavoritesSync::Paginated => {
                let stamped = crate::auto_sync::last_synced(
                    &self.db,
                    JobKind::FavoritesSync,
                    source.source(),
                )
                .await
                .is_some();

                let held = match self.db.favorites(server_id).await {
                    Ok(rows) => rows.len(),
                    Err(error) => {
                        tracing::warn!(%error, "could not read stored favorites");
                        0
                    }
                };
                let dirty = match self.db.dirty_favorites(server_id).await {
                    Ok(rows) => rows.len(),
                    Err(error) => {
                        tracing::warn!(%error, "could not read dirty favorites");
                        0
                    }
                };
                !(stamped || held > dirty)
            }
            FavoritesSync::Instant => {
                match crate::auto_sync::pulled_within(&self.db, "fav_pull", server_id, 15 * 60)
                    .await
                {
                    Ok(recent) => !recent,
                    Err(error) => {
                        tracing::warn!(%error, "could not read the favorites pull time");
                        true
                    }
                }
            }
        }
    }

    /// Import the remote favorites and answer whether it did; `force` skips the staleness gate, and without a `ctx` nothing reports progress or cancels it.
    pub(super) async fn pull(&self, ctx: Option<&JobCtx>, force: bool) -> Result<bool, ApiError> {
        let sources = self.session.sources();
        let source: ActiveSource =
            std::sync::Arc::from(server::source::active(self.db.clone(), &sources));
        if !source.capabilities().sync {
            return Ok(false);
        }
        let server_id = source.source().as_str().to_string();
        if !force && !self.pull_is_stale(&source, &server_id).await {
            return Ok(false);
        }

        match source.capabilities().favorites_sync {
            FavoritesSync::Instant => {
                if let Some(ctx) = ctx {
                    ctx.progress("importing favorites", None, None, None);
                }
                let ids = self
                    .fetch_from(
                        &source,
                        |source| async move { source.fetch_favorites().await },
                    )
                    .await?;

                source
                    .replace_favorites_clean(&ids)
                    .await
                    .map_err(super::source_error)?;
                source
                    .set_meta(
                        "fav_pull",
                        &server_id,
                        &(utils::unix_now() as u64).to_string(),
                    )
                    .await
                    .map_err(super::source_error)?;
                self.bump(Table::Favorites);
            }
            FavoritesSync::Paginated => self.pull_paginated(ctx, &source).await?,
        }
        Ok(true)
    }

    async fn fetch_from<T, F, A>(&self, captured: &ActiveSource, fetch: F) -> Result<T, ApiError>
    where
        F: Fn(ActiveSource) -> A,
        A: Future<Output = Result<T, server::source::SourceError>>,
    {
        let mut retry = false;
        crate::sources::recovering_through(&self.recovery, || {
            let current = if std::mem::replace(&mut retry, true) {
                self.same_source(captured)
            } else {
                Ok(captured.clone())
            };
            let fetch = &fetch;
            async move { fetch(current?).await.map_err(super::source_error) }
        })
        .await
    }

    fn same_source(&self, captured: &ActiveSource) -> Result<ActiveSource, ApiError> {
        let fresh = self.active_source();
        if fresh.source() == captured.source() {
            Ok(fresh)
        } else {
            Err(ApiError::new(
                ErrorCode::Conflict,
                "the active source changed during the favorites pull",
            ))
        }
    }

    async fn pull_paginated(
        &self,
        ctx: Option<&JobCtx>,
        source: &ActiveSource,
    ) -> Result<(), ApiError> {
        let epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as i64)
            .unwrap_or_default();
        let mut seen: HashSet<String> = HashSet::new();
        let mut ids: Vec<String> = Vec::new();
        let mut keep_albums: Vec<String> = Vec::new();
        let mut cursor: Option<String> = None;
        let mut cursors = HashSet::new();

        loop {
            if ctx.is_some_and(|ctx| ctx.cancelled()) {
                return Ok(());
            }
            let page = self
                .fetch_from(source, |source| {
                    let cursor = cursor.clone();
                    async move { source.fetch_favorites_page(cursor).await }
                })
                .await?;
            let next = page.next.clone();

            let fresh: Vec<Track> = page
                .tracks
                .into_iter()
                .filter(|track| {
                    let key = track.id.key().to_string();
                    !key.is_empty() && seen.insert(key)
                })
                .collect();
            let page_refs: Vec<String> = fresh
                .iter()
                .map(|track| track.id.key().to_string())
                .filter(|key| !key.is_empty())
                .collect();
            let start_rank = ids.len() as i64;
            ids.extend(page_refs.iter().cloned());
            keep_albums.extend(fresh.iter().map(|track| track.album_id.clone()));

            for chunk in fresh.chunks(100) {
                source
                    .upsert_tracks(chunk)
                    .await
                    .map_err(super::source_error)?;
            }
            source
                .upsert_favorites_page(&page_refs, start_rank, epoch)
                .await
                .map_err(super::source_error)?;
            // Inside another job (a playlist sync) the count would read as that job's.
            if let Some(ctx) = ctx {
                let done = (ctx.kind() == JobKind::FavoritesSync).then_some(ids.len() as u64);
                ctx.progress("importing favorites", done, None, None);
            }
            self.bump(Table::Tracks);
            self.bump(Table::Favorites);

            match next {
                Some(next) => {
                    if !cursors.insert(next.clone()) {
                        return Err(ApiError::internal("favorites pagination repeated a cursor"));
                    }
                    cursor = Some(next);
                }
                None => break,
            }
        }

        if ctx.is_some_and(|ctx| ctx.cancelled()) {
            return Ok(());
        }
        keep_albums.sort();
        keep_albums.dedup();
        source
            .prune(&ids, &keep_albums)
            .await
            .map_err(super::source_error)?;
        source
            .sweep_favorites(epoch)
            .await
            .map_err(super::source_error)?;
        self.bump(Table::Favorites);
        self.bump(Table::Tracks);
        self.bump(Table::Albums);
        Ok(())
    }
}
