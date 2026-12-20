use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError};

use api::{ApiError, PluginOrigin, PrefEntry, Table};
use config::{
    BackgroundEdit, CustomThemeOp, LyricsEdit, MusicService, PlaybackEdit, SavedServer, Settings,
    SettingsEdit, UiEdit,
};
use hub_proto::v1::PutSnapshotRequest;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use super::{HubService, crypto, snapshot};
use crate::{PluginService, PrefsService, SourceService};

pub(crate) const FRONTEND: &str = "gpui";
const KIND: &str = "gpui-profile-v1";
const LAYOUT: &[&str] = &[
    "nav",
    "panel",
    "player",
    "sheet",
    "library",
    "home",
    "catalog_home",
    "interface",
    "palette",
    "notifications",
    "accent",
    "ambient",
    "motion",
    "shortcuts",
    "fullscreen_tabs_collapsed",
    "sort_order",
    "album_sort",
    "library_sort",
    "artist_album_sort",
    "artist_sort",
    "album_view_mode",
    "artist_album_view_mode",
    "artists_view_mode",
    "artist_view_order",
    "sidebar_order",
    "sidebar_playlists_collapsed",
    "home_sections",
    "catalog_home_sections",
    "listen_now_style",
    "hero_height",
    "show_quality_column",
];

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
struct Profile {
    settings: BTreeMap<String, serde_json::Value>,
    themes: BTreeMap<String, config::CustomTheme>,
    layout: BTreeMap<String, String>,
    providers: Vec<SavedServer>,
    plugins: BTreeMap<String, Vec<String>>,
}

macro_rules! portable {
    ($($section:ident $group:ident $edit:ident { $($field:ident => $variant:ident),+ $(,)? })+) => {
        fn settings(s: &Settings) -> Result<BTreeMap<String, serde_json::Value>, ApiError> {
            let mut values = BTreeMap::new();
            $($(values.insert(stringify!($field).to_owned(), serde_json::to_value(&s.$section.$field)
                .map_err(|e| ApiError::internal(e.to_string()))?);)+)+
            Ok(values)
        }

        fn edits(profile: &Profile) -> Vec<SettingsEdit> {
            let mut edits = Vec::new();
            for (name, theme) in &profile.themes {
                edits.push(SettingsEdit::Ui(UiEdit::CustomThemes(CustomThemeOp::Put {
                    name: name.clone(), theme: theme.clone(),
                })));
            }
            $($(if let Some(value) = profile.settings.get(stringify!($field))
                && let Ok(value) = serde_json::from_value(value.clone()) {
                edits.push(SettingsEdit::$group($edit::$variant(value)));
            })+)+
            edits
        }
    };
}

portable! {
    ui Ui UiEdit {
        theme => Theme, language => Language, reduce_animations => ReduceAnimations,
        fullscreen_use_player_bar => FullscreenUsePlayerBar, show_source_toggle => ShowSourceToggle,
        show_row_images => ShowRowImages, titlebar_mode => TitlebarMode,
        player_bar_position => PlayerBarPosition, ui_style => UiStyle, settings_layout => SettingsLayout,
    }
    background Background BackgroundEdit {
        cover_art_background => CoverArtBackground, cover_art_darkening => CoverArtDarkening,
        cover_art_blur => CoverArtBlur,
    }
    lyrics Lyrics LyricsEdit {
        prefer_local_lyrics => PreferLocalLyrics, romanize_lyrics => RomanizeLyrics,
        prefer_word_synced_lyrics => PreferWordSyncedLyrics, lyrics_offset_ms => LyricsOffsetMs,
        lyrics_offset_auto => LyricsOffsetAuto, lyrics_depth_blur => LyricsDepthBlur,
        lyrics_depth_blur_strength => LyricsDepthBlurStrength,
    }
    playback Playback PlaybackEdit {
        volume_scroll_step => VolumeScrollStep, crossfade_seconds => CrossfadeSeconds,
        smart_crossfade => SmartCrossfade, back_behavior => BackBehavior, channel_mode => ChannelMode,
        equalizer => Equalizer, replay_gain => ReplayGain, stream_quality => StreamQuality,
        autoplay_radio => AutoplayRadio, skip_explicit => SkipExplicit, pause_watch_history => PauseWatchHistory,
    }
}

fn provider(saved: &SavedServer) -> Option<SavedServer> {
    if matches!(saved.service, MusicService::AudioCd | MusicService::Smb)
        || SourceService::validate_server_id(&saved.id).is_err()
    {
        return None;
    }
    let mut copy = saved.clone();
    copy.yt_browser = None;
    copy.yt_profile = None;
    copy.account = None;
    if copy.service == MusicService::Spotify {
        if !copy
            .url
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        {
            return None;
        }
    } else if !copy.url.is_empty() {
        let mut url = reqwest::Url::parse(&copy.url).ok()?;
        if !matches!(url.scheme(), "http" | "https") {
            return None;
        }
        url.set_username("").ok()?;
        url.set_password(None).ok()?;
        url.set_query(None);
        url.set_fragment(None);
        copy.url = url.as_str().trim_end_matches('/').to_string();
    }
    Some(copy)
}

struct Baseline {
    user: String,
    nonce: Vec<u8>,
    local: Profile,
}

/// How long a Marketplace plugin that failed to restore waits before the next
/// try, so one this device can never install costs no fetch every sync.
const PLUGIN_RETRY: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// A plugin the shared profile lists that this device could not install yet.
/// It stays in uploads, so a failed install never removes it for every device.
struct PendingPlugin {
    grants: Vec<String>,
    retry_at: std::time::Instant,
}

pub(crate) struct ProfileSync {
    prefs: Arc<PrefsService>,
    sources: Arc<SourceService>,
    plugins: Arc<PluginService>,
    previous: Mutex<Option<Baseline>>,
    pending: std::sync::Mutex<BTreeMap<String, PendingPlugin>>,
}

impl ProfileSync {
    pub(crate) fn new(
        prefs: Arc<PrefsService>,
        sources: Arc<SourceService>,
        plugins: Arc<PluginService>,
    ) -> Self {
        Self {
            prefs,
            sources,
            plugins,
            previous: Mutex::new(None),
            pending: std::sync::Mutex::new(BTreeMap::new()),
        }
    }

    fn with_pending<T>(&self, edit: impl FnOnce(&mut BTreeMap<String, PendingPlugin>) -> T) -> T {
        edit(&mut self.pending.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Installs each listed plugin this device lacks. One that fails is kept
    /// pending and tried again by later syncs; one that installs leaves it.
    async fn install_plugins(&self, hub: &HubService, wanted: &BTreeMap<String, Vec<String>>) {
        let installed = crate::plugins::installed();
        for (id, grants) in wanted {
            if installed.iter().any(|p| p.id == *id) {
                self.with_pending(|pending| pending.remove(id));
                continue;
            }
            match self.plugins.install(id, grants).await {
                Ok(_) => {
                    self.with_pending(|pending| pending.remove(id));
                    self.sources.plugins_changed().await;
                    hub.session.invalidate(Table::Plugins);
                }
                Err(error) => {
                    tracing::warn!(plugin = %id, %error, "could not restore Marketplace plugin");
                    self.with_pending(|pending| {
                        pending.insert(
                            id.clone(),
                            PendingPlugin {
                                grants: grants.clone(),
                                retry_at: std::time::Instant::now() + PLUGIN_RETRY,
                            },
                        )
                    });
                }
            }
        }
    }

    /// Pending plugins whose wait is over.
    fn due_plugins(&self) -> BTreeMap<String, Vec<String>> {
        let now = std::time::Instant::now();
        self.with_pending(|pending| {
            pending
                .iter()
                .filter(|(_, p)| p.retry_at <= now)
                .map(|(id, p)| (id.clone(), p.grants.clone()))
                .collect()
        })
    }

    async fn capture(&self, hub: &HubService) -> Result<Profile, ApiError> {
        let cfg = hub.config.snapshot().await;
        Ok(Profile {
            settings: settings(&cfg)?,
            themes: cfg.ui.custom_themes.into_iter().collect(),
            layout: self
                .prefs
                .get(FRONTEND)
                .await?
                .into_iter()
                .filter(|row| LAYOUT.contains(&row.key.as_str()))
                .map(|row| (row.key, row.value))
                .collect(),
            providers: self
                .sources
                .snapshot()
                .await
                .servers
                .iter()
                .filter_map(provider)
                .collect(),
            plugins: {
                let mut plugins: BTreeMap<String, Vec<String>> = crate::plugins::installed()
                    .into_iter()
                    .filter(|p| p.origin == PluginOrigin::Community && !p.system && p.sandboxed)
                    .map(|p| (p.id.clone(), p.consent()))
                    .collect();
                self.with_pending(|pending| {
                    for (id, p) in pending.iter() {
                        plugins
                            .entry(id.clone())
                            .or_insert_with(|| p.grants.clone());
                    }
                });
                plugins
            },
        })
    }

    async fn restore(&self, hub: &HubService, profile: &Profile) -> Result<(), ApiError> {
        hub.config.edit(edits(profile)).await?;
        let entries = profile
            .layout
            .iter()
            .filter(|(key, _)| LAYOUT.contains(&key.as_str()))
            .map(|(key, value)| PrefEntry {
                key: key.clone(),
                value: Some(value.clone()),
            })
            .collect();
        self.prefs.set(FRONTEND, entries).await?;
        // A plugin the shared profile no longer lists was removed elsewhere; stop holding it.
        self.with_pending(|pending| pending.retain(|id, _| profile.plugins.contains_key(id)));
        self.install_plugins(hub, &profile.plugins).await;
        self.sources
            .mutate(|sources| {
                for saved in profile.providers.iter().filter_map(provider) {
                    if sources.find_saved_server(&saved.id).is_none() {
                        sources.servers.push(saved);
                    }
                }
            })
            .await?;
        hub.session.invalidate(Table::Servers);
        Ok(())
    }

    pub(super) async fn sync(&self, hub: &HubService) -> Result<(), ApiError> {
        let mut previous = self.previous.lock().await;
        for _ in 0..snapshot::CONFLICT_RETRIES {
            if self.sync_once(hub, &mut previous).await? {
                return Ok(());
            }
            tracing::debug!("profile snapshot changed on another device; merging again");
        }
        Ok(())
    }

    /// One read, merge and conditional write; `false` when another device
    /// wrote the profile in between and the caller should go around again.
    async fn sync_once(
        &self,
        hub: &HubService,
        previous: &mut Option<Baseline>,
    ) -> Result<bool, ApiError> {
        let (user, key) = hub.e2ee_key(KIND)?;
        let (device_id, _, _, _) = hub.ensure_device_identity().await?;
        let aad = format!("{KIND}:{user}");
        let snapshot = snapshot::get(hub, KIND).await?;
        let expected = snapshot::expected_from(&snapshot);
        if !hub.is_sync_enabled() || hub.current_user_id().as_ref() != Some(&user) {
            return Ok(true);
        }
        if previous.as_ref().is_some_and(|b| b.user != user) {
            self.with_pending(BTreeMap::clear);
        }
        // Retried before the unchanged-snapshot shortcut below, which would
        // otherwise skip them for as long as nobody edits the profile.
        let due = self.due_plugins();
        if !due.is_empty() {
            self.install_plugins(hub, &due).await;
        }
        let last = previous.as_ref().filter(|b| b.user == user);
        let mut local = self.capture(hub).await?;
        let nonce = snapshot.nonce;
        if snapshot.found {
            if last.is_some_and(|b| b.nonce == nonce && b.local == local) {
                return Ok(true);
            }
            let meta = snapshot
                .meta
                .ok_or_else(|| ApiError::invalid_input("missing profile metadata"))?;
            if meta.kind != KIND || meta.key_version != 1 {
                return Err(ApiError::unsupported("unrecognized Kopuz profile version"));
            }
            let remote: Profile =
                crypto::decrypt_json(&key, aad.as_bytes(), &snapshot.ciphertext, &nonce)?;
            if last.is_none_or(|b| b.nonce != nonce) && meta.device_id != device_id {
                // Edits made here since the last sync survive another device's
                // write; without any, adopt the remote profile and write nothing,
                // so two devices never take turns rewriting it.
                let edited = last.filter(|b| b.local != local);
                let merged =
                    edited.map_or_else(|| remote.clone(), |b| merge(&b.local, &local, &remote));
                let had_edits = edited.is_some();
                self.restore(hub, &merged).await?;
                local = self.capture(hub).await?;
                if !had_edits || local == remote {
                    *previous = Some(Baseline { user, nonce, local });
                    return Ok(true);
                }
            } else if remote == local {
                *previous = Some(Baseline { user, nonce, local });
                return Ok(true);
            }
        }
        let (ciphertext, nonce) = crypto::encrypt_json(&key, aad.as_bytes(), &local)?;
        if ciphertext.len() > 1024 * 1024 {
            return Err(ApiError::invalid_input("Kopuz profile exceeds 1 MiB"));
        }
        let payload = PutSnapshotRequest {
            device_id,
            kind: KIND.into(),
            through_server_seq: 0,
            ciphertext,
            nonce: nonce.clone(),
            key_version: 1,
            expected_updated_at_unix_ms: expected,
        };
        if snapshot::put(hub, payload).await?.is_none() {
            return Ok(false);
        }
        *previous = Some(Baseline { user, nonce, local });
        Ok(true)
    }
}

/// Per-key three-way merge: a key this device changed since `base` keeps its
/// local value (or stays removed), every other key takes the remote one.
fn merge_map<K: Ord + Clone, V: PartialEq + Clone>(
    base: &BTreeMap<K, V>,
    local: &BTreeMap<K, V>,
    remote: &BTreeMap<K, V>,
) -> BTreeMap<K, V> {
    let mut out = remote.clone();
    for key in base.keys().chain(local.keys()) {
        let mine = local.get(key);
        if base.get(key) == mine {
            continue;
        }
        match mine {
            Some(value) => out.insert(key.clone(), value.clone()),
            None => out.remove(key),
        };
    }
    out
}

fn merge(base: &Profile, local: &Profile, remote: &Profile) -> Profile {
    let by_id = |servers: &[SavedServer]| -> BTreeMap<String, SavedServer> {
        servers.iter().map(|s| (s.id.clone(), s.clone())).collect()
    };
    let providers = merge_map(
        &by_id(&base.providers),
        &by_id(&local.providers),
        &by_id(&remote.providers),
    );
    let mut ordered: Vec<SavedServer> = remote
        .providers
        .iter()
        .chain(&local.providers)
        .filter_map(|s| providers.get(&s.id).cloned())
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    ordered.retain(|s| seen.insert(s.id.clone()));
    Profile {
        settings: merge_map(&base.settings, &local.settings, &remote.settings),
        themes: merge_map(&base.themes, &local.themes, &remote.themes),
        layout: merge_map(&base.layout, &local.layout, &remote.layout),
        providers: ordered,
        plugins: merge_map(&base.plugins, &local.plugins, &remote.plugins),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn merge_keeps_local_edits_and_takes_remote_for_the_rest() {
        let base = Profile {
            layout: layout(&[("nav", "a"), ("panel", "a"), ("player", "a")]),
            ..Default::default()
        };
        let local = Profile {
            layout: layout(&[("nav", "local"), ("panel", "a")]),
            ..Default::default()
        };
        let remote = Profile {
            layout: layout(&[
                ("nav", "remote"),
                ("panel", "remote"),
                ("player", "a"),
                ("sheet", "new"),
            ]),
            ..Default::default()
        };
        let merged = merge(&base.clone(), &local, &remote);
        assert_eq!(
            merged.layout,
            layout(&[("nav", "local"), ("panel", "remote"), ("sheet", "new")])
        );
        // Merging with no local edits is just the remote profile.
        assert!(merge(&base, &base, &remote) == remote);
    }

    #[test]
    fn merge_unions_providers_by_id() {
        let a = SavedServer::new(
            "A".into(),
            "https://a.example".into(),
            MusicService::Jellyfin,
        );
        let b = SavedServer::new(
            "B".into(),
            "https://b.example".into(),
            MusicService::Subsonic,
        );
        let base = Profile::default();
        let local = Profile {
            providers: vec![a.clone()],
            ..Default::default()
        };
        let remote = Profile {
            providers: vec![b.clone()],
            ..Default::default()
        };
        let ids: Vec<_> = merge(&base, &local, &remote)
            .providers
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(ids, vec![b.id, a.id]);
    }

    #[test]
    fn provider_sync_leaves_credentials_and_local_sources_behind() {
        let mut source = SavedServer::new(
            "Library".into(),
            "https://user:password@music.example.org/subsonic?token=example#fragment".into(),
            MusicService::Subsonic,
        );
        source.yt_profile = Some("local".into());
        source.account = Some("account".into());
        let copy = provider(&source).unwrap();
        assert_eq!(copy.url, "https://music.example.org/subsonic");
        assert_eq!(copy.id, source.id);
        assert!(copy.yt_profile.is_none() && copy.account.is_none());
        source.url = "file:///local/path".into();
        assert!(provider(&source).is_none());
        source.url.clear();
        source.id = "local".into();
        assert!(provider(&source).is_none());
    }
}
