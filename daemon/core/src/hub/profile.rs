use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError};

use api::{ApiError, PluginOrigin, PrefEntry, Table};
use config::{
    BackgroundEdit, CustomThemeOp, LyricsEdit, MusicService, PlaybackEdit, SavedServer, Settings,
    SettingsEdit, UiEdit,
};
use hub_proto::v1::sync_service_client::SyncServiceClient;
use hub_proto::v1::{GetSnapshotRequest, PutSnapshotRequest, SnapshotResponse};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use super::{HubService, authed_request, crypto};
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
        romanize_scripts => RomanizeScripts, prefer_word_synced_lyrics => PreferWordSyncedLyrics,
        lyrics_providers => LyricsProviders, lyrics_offset_ms => LyricsOffsetMs,
        lyrics_offset_auto => LyricsOffsetAuto, lyrics_depth_blur => LyricsDepthBlur,
        lyrics_depth_blur_strength => LyricsDepthBlurStrength,
    }
    playback Playback PlaybackEdit {
        volume_scroll_step => VolumeScrollStep, crossfade_seconds => CrossfadeSeconds,
        smart_crossfade => SmartCrossfade, back_behavior => BackBehavior, channel_mode => ChannelMode,
        equalizer => Equalizer, replay_gain => ReplayGain, stream_quality => StreamQuality,
        autoplay_radio => AutoplayRadio, skip_explicit => SkipExplicit, block_ai_music => BlockAiMusic, pause_watch_history => PauseWatchHistory,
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

async fn fetch_snapshot(hub: &HubService) -> Result<SnapshotResponse, ApiError> {
    hub.authed_channel_rpc(|channel, token| async move {
        let req = authed_request(GetSnapshotRequest { kind: KIND.into() }, &token)?;
        SyncServiceClient::new(channel)
            .get_snapshot(req)
            .await
            .map(|r| r.into_inner())
    })
    .await
}

fn open_profile(
    key: &[u8; 32],
    aad: &[u8],
    ciphertext: &[u8],
    nonce: &[u8],
) -> Result<Profile, ApiError> {
    let bytes = crypto::decrypt_bytes(key, aad, ciphertext, nonce).map_err(|_| {
        ApiError::new(api::ErrorCode::Conflict, "This device cannot unlock the synced profile. Import the recovery code from a device that syncs successfully.")
    })?;
    serde_json::from_slice(&bytes)
        .map_err(|error| ApiError::invalid_input(format!("decoding hub profile: {error}")))
}

pub(super) async fn verify_replacement(
    hub: &HubService,
    user: &str,
    candidate: &[u8; 32],
) -> Result<(), ApiError> {
    let snapshot = fetch_snapshot(hub).await?;
    if !snapshot.found {
        return Err(ApiError::invalid_input(
            "No synced profile is available to verify the replacement key.",
        ));
    }
    let key = crypto::derive_domain_key(candidate, KIND);
    open_profile(
        &key,
        format!("{KIND}:{user}").as_bytes(),
        &snapshot.ciphertext,
        &snapshot.nonce,
    )?;
    Ok(())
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
        let (user, key) = hub.e2ee_key(KIND)?;
        let (device_id, _, _, _) = hub.ensure_device_identity().await?;
        let aad = format!("{KIND}:{user}");
        let snapshot = fetch_snapshot(hub).await?;
        if !hub.is_sync_enabled() || hub.current_user_id().as_ref() != Some(&user) {
            return Ok(());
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
            let meta = snapshot
                .meta
                .ok_or_else(|| ApiError::invalid_input("missing profile metadata"))?;
            if meta.kind != KIND || meta.key_version != 1 {
                return Err(ApiError::unsupported("unrecognized Kopuz profile version"));
            }
            let remote: Profile = open_profile(&key, aad.as_bytes(), &snapshot.ciphertext, &nonce)?;
            if last.is_some_and(|b| b.nonce == nonce && b.local == local) {
                return Ok(());
            }
            if last.is_none_or(|b| b.nonce != nonce) && meta.device_id != device_id {
                self.restore(hub, &remote).await?;
                local = self.capture(hub).await?;
                *previous = Some(Baseline { user, nonce, local });
                return Ok(());
            }
            if remote == local {
                *previous = Some(Baseline { user, nonce, local });
                return Ok(());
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
        };
        hub.authed_channel_rpc(|channel, token| {
            let payload = payload.clone();
            async move {
                let req = authed_request(payload, &token)?;
                SyncServiceClient::new(channel).put_snapshot(req).await
            }
        })
        .await?;
        *previous = Some(Baseline { user, nonce, local });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
