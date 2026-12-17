//! ConfigService: authority over the running `Settings`, loaded from and saved to the settings files; it applies typed edits one by one, refuses the daemon-owned and layer-locked keys, saves each change at once rather than debounced, and takes in what changes on disk.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

use api::{ApiError, ConfigView, EditOutcome, EditReport, SettingLock};
use config::store::FileLayers;
use config::{SettingKey, SettingsEdit};
use tokio::sync::{RwLock, RwLockWriteGuard};

use crate::session::SessionHandle;

/// How often the settings files are checked for a change made outside the daemon.
const POLL_INTERVAL: Duration = Duration::from_secs(2);

pub struct ConfigService {
    db: db::Db,
    settings_path: PathBuf,
    current: RwLock<Held>,
    session: OnceLock<SessionHandle>,
}

/// The running settings, the layers they were read from with what those pin, and the revision of their last change.
struct Held {
    settings: config::Settings,
    layers: FileLayers,
    locks: Vec<SettingLock>,
    revision: u64,
}

/// The settings every layer at `settings_path` adds up to.
pub fn load_settings(settings_path: &Path) -> Result<config::Settings, ApiError> {
    settings_of(&FileLayers::read(settings_path))
}

fn settings_of(layers: &FileLayers) -> Result<config::Settings, ApiError> {
    layers
        .settings()
        .map_err(|error| ApiError::internal(format!("settings load failed: {error}")))
}

impl ConfigService {
    pub fn new(db: db::Db, settings_path: PathBuf, current: config::Settings) -> Self {
        // Seeded from the clock so a restarted daemon never hands out a revision a client already passed.
        let revision = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as u64)
            .unwrap_or_default();
        let layers = FileLayers::read(&settings_path);
        Self {
            db,
            settings_path,
            current: RwLock::new(Held {
                settings: current,
                locks: layers.locks(),
                layers,
                revision,
            }),
            session: OnceLock::new(),
        }
    }

    /// Re-read the layers and, only when the settings or what is pinned differ from what is held, publish them as a new revision; answers whether anything changed.
    #[tracing::instrument(name = "config.reload", skip_all)]
    pub async fn reload(&self) -> Result<bool, ApiError> {
        let mut held = self.current.write().await;
        self.take_in_disk(&mut held)
    }

    /// Bring what is held up to the files as they are now; every write decides on this rather than the last poll, so a pin that landed since is honoured.
    fn take_in_disk(&self, held: &mut RwLockWriteGuard<'_, Held>) -> Result<bool, ApiError> {
        let layers = held.layers.reread();
        let settings = settings_of(&layers)?;
        let locks = layers.locks();
        held.layers = layers;
        if settings == held.settings && locks == held.locks {
            return Ok(false);
        }
        let changed = held.settings.changed_keys(&settings);
        tracing::info!(
            keys = %changed.iter().map(SettingKey::name).collect::<Vec<_>>().join(", "),
            "settings changed on disk"
        );
        held.settings = settings;
        held.locks = locks;
        self.publish(held, changed);
        Ok(true)
    }

    /// Reload whenever a settings file appears, goes or is rewritten, until the session ends.
    pub fn spawn_file_watch(
        self: &Arc<Self>,
        mut settings: tokio::sync::watch::Receiver<config::Settings>,
    ) {
        let service = self.clone();
        tokio::spawn(async move {
            let mut seen = file_stamps(&service.settings_path);
            let mut ticks = tokio::time::interval(POLL_INTERVAL);
            ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    _ = ticks.tick() => {}
                    changed = settings.changed() => {
                        if changed.is_err() {
                            return;
                        }
                        continue;
                    }
                }
                let stamps = file_stamps(&service.settings_path);
                if stamps == seen {
                    continue;
                }
                seen = stamps;
                if let Err(error) = service.reload().await {
                    tracing::warn!(%error, "re-reading the settings files failed");
                }
            }
        });
    }

    /// Hand every later change to `session`, which then always holds what was saved last.
    pub fn attach_session(&self, session: SessionHandle) {
        let _ = self.session.set(session);
    }

    /// Mark a saved change and pass it on while the write guard is still held, so the session sees changes in the order they were saved.
    fn publish(&self, held: &mut RwLockWriteGuard<'_, Held>, changed: Vec<SettingKey>) {
        held.revision += 1;
        let Some(session) = self.session.get() else {
            return;
        };
        session.set_settings(held.settings.clone(), changed, held.revision);
    }

    /// Write `keys` of `settings` into the settings file and take the layers in again, so what is held matches the disk.
    #[tracing::instrument(name = "config.save", skip_all)]
    async fn save(
        &self,
        held: &mut RwLockWriteGuard<'_, Held>,
        settings: &config::Settings,
        keys: &[SettingKey],
    ) -> Result<(), ApiError> {
        let failed = |error: String| ApiError::internal(format!("config save failed: {error}"));
        self.db
            .ensure_app_state()
            .await
            .map_err(|error| failed(error.to_string()))?;
        held.layers
            .save(settings, keys)
            .map_err(|error| failed(format!("{}: {error}", self.settings_path.display())))?;
        held.layers = held.layers.reread();
        held.locks = held.layers.locks();
        Ok(())
    }

    /// Refuse a write that a settings layer has pinned, naming each key the caller is about to change and what pins it.
    pub async fn ensure_unlocked(&self, keys: &[SettingKey]) -> Result<(), ApiError> {
        let mut held = self.current.write().await;
        self.take_in_disk(&mut held)?;
        let refused: Vec<String> = keys
            .iter()
            .filter_map(|key| {
                let lock = held.locks.iter().find(|lock| lock.key == *key)?;
                Some(format!("{} (by {})", key.name(), lock.by))
            })
            .collect();
        if refused.is_empty() {
            Ok(())
        } else {
            Err(ApiError::invalid_input(format!(
                "these settings are pinned: {}",
                refused.join(", ")
            ))
            .because(api::ErrorReason::SettingLocked))
        }
    }

    /// Change settings from inside the daemon, daemon-owned keys included, persist them, pass them to the session under `keys`, and hand back the result.
    pub async fn mutate_state(
        &self,
        keys: &[SettingKey],
        mutate: impl FnOnce(&mut config::Settings) + Send,
    ) -> Result<config::Settings, ApiError> {
        let mut held = self.current.write().await;
        self.take_in_disk(&mut held)?;
        let mut next = held.settings.clone();
        mutate(&mut next);
        if next == held.settings {
            return Ok(next);
        }
        let changed = held.settings.changed_keys(&next);
        self.save(&mut held, &next, &changed).await?;
        held.settings = next;
        self.publish(&mut held, keys.to_vec());
        Ok(held.settings.clone())
    }

    pub async fn snapshot(&self) -> config::Settings {
        self.current.read().await.settings.clone()
    }

    pub async fn view(&self) -> Result<ConfigView, ApiError> {
        Ok(view_of(&*self.current.read().await))
    }

    /// Answer each edit in order: a daemon-owned key names the API that sets it, a pinned one is locked, and the rest apply unless their value breaks a rule; what applied is saved and published once.
    pub async fn edit(&self, edits: Vec<SettingsEdit>) -> Result<EditReport, ApiError> {
        let mut held = self.current.write().await;
        self.take_in_disk(&mut held)?;
        let locked: Vec<SettingKey> = held.locks.iter().map(|lock| lock.key).collect();
        let mut next = held.settings.clone();
        let mut changed: Vec<SettingKey> = Vec::new();
        let outcomes = edits
            .into_iter()
            .map(|edit| {
                let key = SettingKey::of(&edit);
                if let Some(api) = key.owner() {
                    return EditOutcome::Invalid {
                        reason: format!("{} is the daemon's; set it through {api}", key.name()),
                    };
                }
                if locked.contains(&key) {
                    return EditOutcome::Locked;
                }
                let before = next.clone();
                match next.try_apply(edit) {
                    Err(reason) => EditOutcome::Invalid { reason },
                    Ok(()) => {
                        if next != before && !changed.contains(&key) {
                            changed.push(key);
                        }
                        EditOutcome::Applied
                    }
                }
            })
            .collect();
        if next != held.settings {
            self.save(&mut held, &next, &changed).await?;
            held.settings = next;
            self.publish(&mut held, changed);
        }
        Ok(EditReport {
            outcomes,
            view: view_of(&held),
        })
    }
}

fn view_of(held: &Held) -> ConfigView {
    ConfigView {
        settings: held.settings.clone(),
        locks: held.locks.clone(),
        revision: held.revision,
    }
}

/// What the poller compares per layer file: the link's and the target's modification time, size, resolved path and writability, so an hjem switch between two store files (whose times are all the epoch) still shows.
type FileStamp = (
    PathBuf,
    Option<SystemTime>,
    Option<SystemTime>,
    Option<u64>,
    Option<PathBuf>,
    bool,
);

fn file_stamps(settings_path: &Path) -> Vec<FileStamp> {
    let mut paths = vec![
        settings_path.to_path_buf(),
        config::store::local_path_for(settings_path),
    ];
    if let Ok(entries) = std::fs::read_dir(config::store::dropin_dir_for(settings_path)) {
        let mut dropins: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
            .collect();
        dropins.sort();
        paths.extend(dropins);
    }
    paths
        .into_iter()
        .map(|path| {
            let link = std::fs::symlink_metadata(&path).ok();
            let target = std::fs::metadata(&path).ok();
            (
                path.clone(),
                link.and_then(|meta| meta.modified().ok()),
                target.as_ref().and_then(|meta| meta.modified().ok()),
                target.as_ref().map(std::fs::Metadata::len),
                std::fs::canonicalize(&path).ok(),
                target.is_some_and(|meta| meta.permissions().readonly()),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests;
