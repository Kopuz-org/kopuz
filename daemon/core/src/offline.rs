//! What plays without the internet: an in-memory mirror of the `offline_tracks` downloads, the offline playback cache beside it, and whether offline mode is on.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use api::ApiError;
use server::playback_ref::PlaybackItemRef;
use tokio::sync::{Mutex, Notify};

use crate::mix_ahead::MixAhead;
use crate::offline_cache::OfflineCache;

/// A downloaded copy under a placeholder extension is not audio a decoder can open.
const PLACEHOLDER_EXTENSIONS: [&str; 2] = ["audio", "bin"];

type OfflineKey = (String, String);

#[derive(Clone, Default)]
pub struct OfflineIndex {
    /// Keyed by `(source, item_id)` so identical remote item IDs on different servers never collide.
    paths: Arc<RwLock<HashMap<OfflineKey, String>>>,
    /// Active source id kept in sync by `SourceService` for unscoped callers (`wire`, `session`).
    active_source: Arc<RwLock<Option<String>>>,
    /// Held across a row write and the map update that follows it, so two writers cannot leave them disagreeing.
    writer: Arc<Mutex<()>>,
    /// Where a copy found missing is unregistered; an index built without one only forgets it in memory.
    db: Option<db::Db>,
    pruned: Arc<Notify>,
    /// A separate store: its songs are evicted and counted against its cap, downloads never.
    cache: OfflineCache,
    /// Songs fetched whole ahead of a mix for a plugin to read, kept until they have played.
    mix_ahead: MixAhead,
    /// Listings and playback keep to what plays without the internet; the source service sets it.
    offline_mode: Arc<AtomicBool>,
}

impl OfflineIndex {
    /// The registered copies, less any whose file is gone, which are unregistered here.
    pub async fn load(db: &db::Db) -> Result<Self, db::DbError> {
        let rows = db.offline_tracks_scoped().await?;
        let checked = tokio::task::spawn_blocking(move || {
            let mut paths = HashMap::with_capacity(rows.len());
            let mut missing = Vec::new();
            for (source, id, path) in rows {
                if Path::new(&path).is_file() {
                    paths.insert((source, id), path);
                } else {
                    missing.push((source, id));
                }
            }
            (paths, missing)
        })
        .await
        .unwrap_or_default();
        let (paths, missing) = checked;
        for (source, id) in &missing {
            if source.is_empty() {
                db.set_offline_track(id, None).await?;
            } else {
                db.set_offline_track_for(&config::Source::from_column(source), id, None)
                    .await?;
            }
        }
        if !missing.is_empty() {
            tracing::info!(
                count = missing.len(),
                "unregistered downloads whose files are gone"
            );
        }
        Ok(Self {
            paths: Arc::new(RwLock::new(paths)),
            db: Some(db.clone()),
            ..Self::default()
        })
    }

    pub fn with_cache(mut self, cache: OfflineCache) -> Self {
        if let Some(active) = self.active_source() {
            cache.set_active_source(&active);
        }
        self.cache = cache;
        self
    }

    pub fn cache(&self) -> &OfflineCache {
        &self.cache
    }

    pub fn with_mix_ahead(mut self, mix_ahead: MixAhead) -> Self {
        self.mix_ahead = mix_ahead;
        self
    }

    pub fn mix_ahead(&self) -> &MixAhead {
        &self.mix_ahead
    }

    /// Update the active source scope for both downloads and the offline cache.
    pub(crate) fn set_active_source(&self, source: &str) {
        *self
            .active_source
            .write()
            .unwrap_or_else(|poison| poison.into_inner()) = Some(source.to_string());
        self.cache.set_active_source(source);
    }

    fn active_source(&self) -> Option<String> {
        self.active_source
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    fn lookup_entry(
        paths: &HashMap<OfflineKey, String>,
        source: Option<&str>,
        item_id: &str,
    ) -> Option<(OfflineKey, String)> {
        if let Some(src) = source {
            let scoped = (src.to_string(), item_id.to_string());
            if let Some(path) = paths.get(&scoped) {
                return Some((scoped, path.clone()));
            }
            if !src.is_empty() {
                let legacy = (String::new(), item_id.to_string());
                if let Some(path) = paths.get(&legacy) {
                    return Some((legacy, path.clone()));
                }
            }
            return None;
        }
        let legacy = (String::new(), item_id.to_string());
        if let Some(path) = paths.get(&legacy) {
            return Some((legacy, path.clone()));
        }
        paths
            .iter()
            .find(|((_, id), _)| id == item_id)
            .map(|(k, v)| (k.clone(), v.clone()))
    }

    /// The file holding the audio of server song `item_id` here: its download, its cached copy or its copy fetched ahead of a mix. Reading never marks a cached copy played, unlike playback.
    pub fn audio_copy(&self, item_id: &str) -> Option<std::path::PathBuf> {
        let downloaded = self
            .present(item_id)
            .map(std::path::PathBuf::from)
            .filter(|path| {
                !path
                    .extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| PLACEHOLDER_EXTENSIONS.contains(&extension))
            });
        downloaded
            .or_else(|| self.cache.path(item_id))
            .or_else(|| self.mix_ahead.path(item_id))
    }

    pub fn offline_mode(&self) -> bool {
        self.offline_mode.load(Ordering::SeqCst)
    }

    pub(crate) fn set_offline_mode(&self, on: bool) {
        self.offline_mode.store(on, Ordering::SeqCst);
        utils::http::set_offline(on);
    }

    /// Whether `item_id` has a downloaded or a cached copy in the active source.
    pub fn has_copy(&self, item_id: &str) -> bool {
        let active = self.active_source();
        Self::lookup_entry(&self.read(), active.as_deref(), item_id).is_some()
            || self.cache.contains(item_id)
    }

    /// Whether `track` plays without the internet: a file, or a server track with a copy here, or any server track when `source_needs_internet` is false; a radio stream never does.
    pub fn plays_offline(&self, track: &reader::Track, source_needs_internet: bool) -> bool {
        let uid = track.id.uid();
        match PlaybackItemRef::parse(&uid) {
            PlaybackItemRef::Local(_) => true,
            PlaybackItemRef::Radio { .. } => false,
            PlaybackItemRef::Server { item_id, .. } => {
                !source_needs_internet || self.has_copy(item_id)
            }
        }
    }

    /// The registered copy of `item_id` in the active source, whether or not the file is still there.
    pub fn path(&self, item_id: &str) -> Option<String> {
        let active = self.active_source();
        Self::lookup_entry(&self.read(), active.as_deref(), item_id).map(|(_, path)| path)
    }

    /// The registered copy of `item_id` in `source`, whether or not the file is still there.
    pub fn path_for(&self, source: &str, item_id: &str) -> Option<String> {
        Self::lookup_entry(&self.read(), Some(source), item_id).map(|(_, path)| path)
    }

    /// The `(stored_source, path)` registration selected for `item_id` in `source`
    /// (`stored_source` is either `source` or `""` for a legacy unscoped fallback).
    pub fn entry_for(&self, source: &str, item_id: &str) -> Option<(String, String)> {
        Self::lookup_entry(&self.read(), Some(source), item_id).map(|((src, _), path)| (src, path))
    }

    /// The copy of `item_id` in the active source if its file is still there; one that is gone is unregistered, so the listings that filter on downloads agree.
    pub fn present(&self, item_id: &str) -> Option<String> {
        let active = self.active_source();
        let ((source, id), path) = Self::lookup_entry(&self.read(), active.as_deref(), item_id)?;
        if Path::new(&path).is_file() {
            return Some(path);
        }
        self.forget_missing(&source, &id, &path);
        None
    }

    /// The copy of `item_id` in `source` if its file is still there.
    pub fn present_for(&self, source: &str, item_id: &str) -> Option<String> {
        let ((found_source, id), path) = Self::lookup_entry(&self.read(), Some(source), item_id)?;
        if Path::new(&path).is_file() {
            return Some(path);
        }
        self.forget_missing(&found_source, &id, &path);
        None
    }

    pub fn ids(&self) -> Vec<String> {
        let active = self.active_source();
        self.ids_matching(active.as_deref())
    }

    pub fn ids_for(&self, source: &str) -> Vec<String> {
        self.ids_matching(Some(source))
    }

    fn ids_matching(&self, source: Option<&str>) -> Vec<String> {
        let paths = self.read();
        let mut ids: Vec<String> = match source {
            Some(src) => paths
                .keys()
                .filter(|(s, _)| s == src || s.is_empty())
                .map(|(_, id)| id.clone())
                .collect(),
            None => paths.keys().map(|(_, id)| id.clone()).collect(),
        };
        ids.sort();
        ids.dedup();
        ids
    }

    /// Signalled after a missing copy was unregistered, for whoever re-announces the listings.
    pub fn pruned(&self) -> Arc<Notify> {
        self.pruned.clone()
    }

    /// Register (`Some`) or forget (`None`) a legacy unscoped copy; the map follows only once the row is written.
    pub async fn set(
        &self,
        db: &db::Db,
        item_id: &str,
        path: Option<String>,
    ) -> Result<(), ApiError> {
        let _writing = self.writer.lock().await;
        db.set_offline_track(item_id, path.as_deref())
            .await
            .map_err(|error| {
                ApiError::internal(format!("offline track registration failed: {error}"))
            })?;
        let mut paths = self.write();
        let key = (String::new(), item_id.to_string());
        match path {
            Some(path) => paths.insert(key, path),
            None => paths.remove(&key),
        };
        Ok(())
    }

    /// Register (`Some`) or forget (`None`) a copy scoped to `source`; the map follows only once the row is written.
    pub async fn set_for(
        &self,
        db: &db::Db,
        source: &config::Source,
        item_id: &str,
        path: Option<String>,
    ) -> Result<(), ApiError> {
        self.set_for_if(db, source, item_id, path, || true).await
    }

    /// Like [`Self::set_for`], but checks `still_valid` under the writer lock before persisting
    /// `Some(path)` so a concurrent `forget_source` cannot be raced by a late download registration.
    pub async fn set_for_if(
        &self,
        db: &db::Db,
        source: &config::Source,
        item_id: &str,
        path: Option<String>,
        still_valid: impl FnOnce() -> bool,
    ) -> Result<(), ApiError> {
        let _writing = self.writer.lock().await;
        match path {
            Some(path) => {
                if !still_valid() {
                    return Err(ApiError::new(
                        api::ErrorCode::Conflict,
                        "source was removed before download finished",
                    ));
                }
                db.set_offline_track_for(source, item_id, Some(&path))
                    .await
                    .map_err(|error| {
                        ApiError::internal(format!("offline track registration failed: {error}"))
                    })?;
                let mut paths = self.write();
                paths.insert((source.as_str().to_string(), item_id.to_string()), path);
            }
            None => {
                let has_legacy = self
                    .read()
                    .contains_key(&(String::new(), item_id.to_string()));
                db.delete_offline_track_entries(source, item_id, has_legacy)
                    .await
                    .map_err(|error| {
                        ApiError::internal(format!("offline track removal failed: {error}"))
                    })?;
                let mut paths = self.write();
                paths.remove(&(source.as_str().to_string(), item_id.to_string()));
                if has_legacy {
                    paths.remove(&(String::new(), item_id.to_string()));
                }
            }
        }
        Ok(())
    }

    /// Remove the exact `(stored_source, item_id)` registration selected by [`Self::entry_for`]
    /// from DB first, then memory, leaving any other source or fallback row untouched.
    pub async fn remove_entry(
        &self,
        db: &db::Db,
        stored_source: &str,
        item_id: &str,
    ) -> Result<(), ApiError> {
        let _writing = self.writer.lock().await;
        if stored_source.is_empty() {
            db.set_offline_track(item_id, None).await
        } else {
            db.set_offline_track_for(&config::Source::from_column(stored_source), item_id, None)
                .await
        }
        .map_err(|error| ApiError::internal(format!("offline track removal failed: {error}")))?;
        let mut paths = self.write();
        paths.remove(&(stored_source.to_string(), item_id.to_string()));
        Ok(())
    }

    /// Remove every downloaded copy belonging to `source_id` from DB and memory, returning their file paths for cleanup.
    pub async fn forget_source(&self, db: &db::Db, source_id: &str) -> Vec<String> {
        let _writing = self.writer.lock().await;
        if let Err(error) = db
            .purge_offline_tracks(&config::Source::from_column(source_id))
            .await
        {
            tracing::warn!(%error, source = source_id, "purging offline tracks for deleted source failed");
        }
        let mut paths = self.write();
        let doomed: Vec<OfflineKey> = paths
            .keys()
            .filter(|(src, _)| src == source_id)
            .cloned()
            .collect();
        doomed
            .into_iter()
            .filter_map(|key| paths.remove(&key))
            .collect()
    }

    fn forget_missing(&self, source: &str, item_id: &str, path: &str) {
        let key = (source.to_string(), item_id.to_string());
        {
            let mut paths = self.write();
            if paths.get(&key).map(String::as_str) != Some(path) {
                return;
            }
            paths.remove(&key);
        }
        tracing::info!(
            source = source,
            item = item_id,
            "unregistered a download whose file is gone"
        );
        let (Some(db), Ok(runtime)) = (self.db.clone(), tokio::runtime::Handle::try_current())
        else {
            self.pruned.notify_one();
            return;
        };
        let index = self.clone();
        runtime.spawn(async move {
            let _writing = index.writer.lock().await;
            // A copy registered again meanwhile is the newer truth.
            if index.read().contains_key(&key) {
                return;
            }
            let result = if key.0.is_empty() {
                db.set_offline_track(&key.1, None).await
            } else {
                db.set_offline_track_for(&config::Source::from_column(&key.0), &key.1, None)
                    .await
            };
            if let Err(error) = result {
                tracing::warn!(%error, item = %key.1, "unregistering a missing download failed");
            }
            index.pruned.notify_one();
        });
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, HashMap<OfflineKey, String>> {
        self.paths
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, HashMap<OfflineKey, String>> {
        self.paths
            .write()
            .unwrap_or_else(|poison| poison.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_download_whose_file_is_gone_is_unregistered_at_load_and_on_sight() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("offline.db")).await.expect("db");
        let kept = dir.path().join("kept.m4a");
        let doomed = dir.path().join("doomed.m4a");
        std::fs::write(&kept, b"audio").expect("write");
        std::fs::write(&doomed, b"audio").expect("write");
        for (id, path) in [
            ("kept", &kept),
            ("doomed", &doomed),
            ("gone", &dir.path().join("gone.m4a")),
        ] {
            database
                .set_offline_track(id, Some(&path.to_string_lossy()))
                .await
                .expect("register");
        }

        let index = OfflineIndex::load(&database).await.expect("load");
        assert_eq!(index.path("gone"), None, "pruned at load");
        assert!(
            !database
                .offline_tracks()
                .await
                .expect("rows")
                .contains_key("gone")
        );

        let pruned = index.pruned();
        std::fs::remove_file(&doomed).expect("delete");
        assert!(index.present("kept").is_some());
        assert_eq!(index.present("doomed"), None);
        assert_eq!(index.path("doomed"), None);
        pruned.notified().await;
        let rows = database.offline_tracks().await.expect("rows");
        assert!(!rows.contains_key("doomed"), "{rows:?}");
        assert!(rows.contains_key("kept"));
    }

    #[tokio::test]
    async fn downloads_with_the_same_item_id_on_two_sources_stay_isolated() {
        let dir = tempfile::tempdir().expect("tempdir");
        let database = db::init(&dir.path().join("offline.db")).await.expect("db");
        let a_file = dir.path().join("a.flac");
        let b_file = dir.path().join("b.flac");
        std::fs::write(&a_file, b"from-a").expect("write a");
        std::fs::write(&b_file, b"from-b").expect("write b");

        let index = OfflineIndex::load(&database).await.expect("load");
        let src_a = config::Source::Server("srv-a".into());
        let src_b = config::Source::Server("srv-b".into());
        index
            .set_for(
                &database,
                &src_a,
                "42",
                Some(a_file.to_string_lossy().into_owned()),
            )
            .await
            .expect("set a");

        index.set_active_source("srv-b");
        assert_eq!(
            index.present("42"),
            None,
            "srv-b must not see srv-a download"
        );
        assert!(!index.has_copy("42"));

        index
            .set_for(
                &database,
                &src_b,
                "42",
                Some(b_file.to_string_lossy().into_owned()),
            )
            .await
            .expect("set b");
        assert_eq!(
            index.present("42").as_deref(),
            Some(b_file.to_string_lossy().as_ref())
        );

        index.set_active_source("srv-a");
        assert_eq!(
            index.present("42").as_deref(),
            Some(a_file.to_string_lossy().as_ref())
        );
    }
}
