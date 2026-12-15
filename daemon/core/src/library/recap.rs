//! The listening recap and unified listening log, with cross-source artwork
//! resolution and best-effort cloud-account history ingestion.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use api::{ApiError, ArtworkRef, ListenLogEntry};
use config::{MusicService, Source};

use super::{LibraryService, db_error};

const REMOTE_LISTEN_TTL: Duration = Duration::from_secs(300);
const REMOTE_LISTEN_TIMEOUT: Duration = Duration::from_secs(120);
const REMOTE_LISTEN_INLINE_WAIT: Duration = Duration::from_secs(3);
const MAX_SEEN_KEYS: usize = 500;

fn service_slug(service: MusicService) -> &'static str {
    match service {
        MusicService::Jellyfin => "jellyfin",
        MusicService::Subsonic => "subsonic",
        MusicService::Custom => "custom",
        MusicService::YtMusic => "ytmusic",
        MusicService::Spotify => "spotify",
        MusicService::AppleMusic => "apple_music",
        MusicService::SoundCloud => "soundcloud",
        MusicService::Clippsly => "clippsly",
        MusicService::Nextcloud => "nextcloud",
        MusicService::Smb => "smb",
        MusicService::AudioCd => "audio_cd",
        MusicService::Plugin => "plugin",
    }
}

fn default_service_label(service: MusicService) -> &'static str {
    match service {
        MusicService::Jellyfin => "Jellyfin",
        MusicService::Subsonic => "Subsonic",
        MusicService::Custom => "Subsonic",
        MusicService::YtMusic => "YouTube Music",
        MusicService::Spotify => "Spotify",
        MusicService::AppleMusic => "Apple Music",
        MusicService::SoundCloud => "SoundCloud",
        MusicService::Clippsly => "Clippsly",
        MusicService::Nextcloud => "Nextcloud",
        MusicService::Smb => "SMB",
        MusicService::AudioCd => "Audio CD",
        MusicService::Plugin => "Plugin",
    }
}

fn fallback_source_label(source: &str, stored_label: &str) -> (String, String) {
    if !stored_label.trim().is_empty() {
        let slug = stored_label.trim().to_ascii_lowercase().replace(' ', "_");
        return (stored_label.trim().to_string(), slug);
    }
    match source {
        "local" => ("Local".to_string(), "local".to_string()),
        "spotify" => ("Spotify".to_string(), "spotify".to_string()),
        "ytmusic" => ("YouTube Music".to_string(), "ytmusic".to_string()),
        "apple_music" => ("Apple Music".to_string(), "apple_music".to_string()),
        other => (other.to_string(), "other".to_string()),
    }
}

impl LibraryService {
    fn resolve_scope(
        &self,
        all_sources: bool,
        source_filter: Option<String>,
    ) -> (Source, Option<Source>) {
        let active_source = self.query_source();
        let scope = match source_filter
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(explicit) => Some(Source::from_column(explicit)),
            None if all_sources => None,
            None => Some(active_source.clone()),
        };
        (active_source, scope)
    }

    /// Pull recent account listening history from cloud providers (throttled per
    /// source) with durable watermarks for undated endpoints.
    pub(super) async fn refresh_remote_listens(&self, scope: Option<&Source>) {
        let Some(sources) = self.sources_rx.get().map(|rx| rx.borrow().clone()) else {
            return;
        };
        let mut targets: Vec<Source> = Vec::new();
        match scope {
            None => {
                for saved in &sources.servers {
                    targets.push(Source::Server(saved.id.clone()));
                }
            }
            Some(src) if matches!(src, Source::Server(_)) => {
                targets.push(src.clone());
            }
            Some(_) => {}
        }
        if targets.is_empty() {
            return;
        }

        let now_inst = Instant::now();
        let due: Vec<Source> = {
            let Ok(mut sweeps) = self.remote_listen_sweeps.lock() else {
                return;
            };
            let mut due = Vec::new();
            for src in targets {
                let key = src.as_str().to_string();
                let stale = sweeps
                    .get(&key)
                    .is_none_or(|last| now_inst.duration_since(*last) >= REMOTE_LISTEN_TTL);
                if stale {
                    sweeps.insert(key, now_inst);
                    due.push(src);
                }
            }
            due
        };
        if due.is_empty() {
            return;
        }

        let session = self.session.get().cloned();
        let mut handles = Vec::with_capacity(due.len());
        for src in due {
            let db = self.db.clone();
            let sources = sources.clone();
            let session = session.clone();
            handles.push(tokio::spawn(async move {
                let mut scoped_sources = server::sources::Sources::clone(&sources);
                let mut hydrated_server = None;
                if let Source::Server(server_id) = &src {
                    match db.load_server(server_id).await {
                        Ok(Some(hydrated)) => {
                            hydrated_server = Some(hydrated.clone());
                            scoped_sources.set_active_server(hydrated);
                        }
                        _ => return,
                    }
                }
                let media = server::source::resolve(db.clone(), &scoped_sources, &src);
                let remote =
                    match tokio::time::timeout(REMOTE_LISTEN_TIMEOUT, media.remote_listens()).await
                    {
                        Ok(Ok(items)) => items,
                        Ok(Err(server::source::SourceError::Auth))
                            if hydrated_server.as_ref().is_some_and(|s| {
                                s.service == MusicService::Spotify && s.access_token.is_some()
                            }) =>
                        {
                            // Spotify access tokens expire every hour; refresh inactive
                            // Spotify servers too so unified recap polling stays alive.
                            let Some(mut server) = hydrated_server else {
                                return;
                            };
                            let Some(packed) = server.access_token.clone() else {
                                return;
                            };
                            match server::spotify::auth::refresh_packed(&packed, server.url.clone())
                                .await
                            {
                                Ok(refreshed) if refreshed != packed => {
                                    if let Source::Server(server_id) = &src {
                                        let _ = db
                                            .set_server_credentials(
                                                server_id,
                                                Some(&refreshed),
                                                server.user_id.as_deref(),
                                            )
                                            .await;
                                    }
                                    server.access_token = Some(refreshed);
                                    scoped_sources.set_active_server(server);
                                    let media = server::source::resolve(
                                        db.clone(),
                                        &scoped_sources,
                                        &src,
                                    );
                                    match tokio::time::timeout(
                                        REMOTE_LISTEN_TIMEOUT,
                                        media.remote_listens(),
                                    )
                                    .await
                                    {
                                        Ok(Ok(items)) => items,
                                        Ok(Err(err)) => {
                                            tracing::debug!(source = src.as_str(), %err, "remote_listens retry after Spotify refresh failed");
                                            return;
                                        }
                                        Err(_) => {
                                            tracing::debug!(source = src.as_str(), "remote_listens retry timed out");
                                            return;
                                        }
                                    }
                                }
                                Ok(_) => return,
                                Err(err) => {
                                    tracing::debug!(source = src.as_str(), %err, "Spotify token refresh for remote_listens failed");
                                    return;
                                }
                            }
                        }
                        Ok(Err(err)) => {
                            tracing::debug!(source = src.as_str(), %err, "remote_listens failed");
                            return;
                        }
                        Err(_) => {
                            tracing::debug!(source = src.as_str(), "remote_listens timed out");
                            return;
                        }
                    };
                if remote.is_empty() {
                    return;
                }

                let now_unix = utils::unix_now();
                let mut seen_list: Vec<String> = db
                    .meta_get(src.as_str(), server::source::REMOTE_LISTEN_SEEN_KIND)
                    .await
                    .ok()
                    .flatten()
                    .and_then(|raw| serde_json::from_str(&raw).ok())
                    .unwrap_or_default();
                let mut seen_set: HashSet<String> = seen_list.iter().cloned().collect();
                let mut newly_seen: Vec<String> = Vec::new();
                let mut rows: Vec<db::ListenRow> = Vec::with_capacity(remote.len());

                for item in remote {
                    if let Some(played_at) = item.played_at {
                        let utc_offset = item
                            .utc_offset
                            .unwrap_or_else(|| utils::time::local_utc_offset_secs_at(played_at));
                        rows.push(db::ListenRow {
                            id: 0,
                            source: src.as_str().to_string(),
                            track_key: item.track_key,
                            played_at,
                            utc_offset,
                            duration_ms: item.duration_ms,
                            title: item.title,
                            artist: item.artist,
                            artist_key: item.artist_key,
                            album: item.album,
                            album_artist: item.album_artist,
                            album_id: item.album_id,
                            origin: "remote".to_string(),
                            source_label: String::new(),
                            undated: false,
                        });
                    } else {
                        let fp = if item.seen_key.is_empty() {
                            item.track_key.clone()
                        } else {
                            item.seen_key
                        };
                        if !seen_set.insert(fp.clone()) {
                            continue;
                        }
                        newly_seen.push(fp);
                        rows.push(db::ListenRow {
                            id: 0,
                            source: src.as_str().to_string(),
                            track_key: item.track_key,
                            played_at: now_unix,
                            utc_offset: utils::time::local_utc_offset_secs_at(now_unix),
                            duration_ms: item.duration_ms,
                            title: item.title,
                            artist: item.artist,
                            artist_key: item.artist_key,
                            album: item.album,
                            album_artist: item.album_artist,
                            album_id: item.album_id,
                            origin: "remote".to_string(),
                            source_label: String::new(),
                            undated: true,
                        });
                    }
                }

                if !rows.is_empty() {
                    match db.import_listens(&rows).await {
                        Ok(inserted) => {
                            // Persist undated watermarks only after the DB insert succeeds so a
                            // transient write error never drops listens permanently.
                            if !newly_seen.is_empty() {
                                newly_seen.append(&mut seen_list);
                                newly_seen.truncate(MAX_SEEN_KEYS);
                                if let Ok(json) = serde_json::to_string(&newly_seen) {
                                    let _ = db
                                        .meta_put(
                                            src.as_str(),
                                            server::source::REMOTE_LISTEN_SEEN_KIND,
                                            &json,
                                        )
                                        .await;
                                }
                            }
                            if inserted > 0
                                && let Some(session) = &session
                            {
                                session.invalidate(api::Table::Recents);
                            }
                        }
                        Err(err) => {
                            tracing::debug!(source = src.as_str(), %err, "import_listens failed");
                        }
                    }
                }
            }));
        }
        let join_all = async move {
            for handle in handles {
                let _ = handle.await;
            }
        };
        let _ = tokio::time::timeout(REMOTE_LISTEN_INLINE_WAIT, join_all).await;
    }

    async fn source_metadata(&self) -> HashMap<String, (String, String)> {
        let mut map = HashMap::new();
        map.insert(
            Source::default().as_str().to_string(),
            ("Local".to_string(), "local".to_string()),
        );
        if let Some(session) = self.session.get() {
            let local_sources = session
                .settings_watch()
                .borrow()
                .library
                .local_sources
                .clone();
            for local in &local_sources {
                let label = if !local.name.trim().is_empty() {
                    local.name.clone()
                } else {
                    "Local".to_string()
                };
                map.insert(local.id.clone(), (label, "local".to_string()));
            }
        }
        if let Some(sources) = self.sources_rx.get().map(|rx| rx.borrow().clone()) {
            for saved in &sources.servers {
                let key = Source::Server(saved.id.clone()).as_str().to_string();
                let label = if !saved.name.trim().is_empty() {
                    saved.name.clone()
                } else {
                    default_service_label(saved.service).to_string()
                };
                map.insert(key, (label, service_slug(saved.service).to_string()));
            }
        }
        map
    }

    async fn resolve_tracks_artwork(
        &self,
        active_source: &Source,
        pairs: impl IntoIterator<Item = (&str, &str)>,
    ) -> Result<HashMap<(String, String), ArtworkRef>, ApiError> {
        let mut by_source: HashMap<String, Vec<String>> = HashMap::new();
        for (src, key) in pairs {
            if !key.is_empty() {
                by_source
                    .entry(src.to_string())
                    .or_default()
                    .push(key.to_string());
            }
        }
        let mut out = HashMap::new();
        for (src_str, mut keys) in by_source {
            keys.sort();
            keys.dedup();
            let src = Source::from_column(&src_str);
            let tracks = self
                .db
                .tracks_by_keys(&src, &keys)
                .await
                .map_err(db_error)?;
            for track in &tracks {
                if let Some(artwork) = crate::artwork::source_track_ref(&src, active_source, track)
                {
                    out.insert((src_str.clone(), track.id.key().into_owned()), artwork);
                }
            }
        }
        Ok(out)
    }

    pub async fn listening_log(
        &self,
        all_sources: bool,
        source_filter: Option<String>,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<ListenLogEntry>, ApiError> {
        let (active_source, scope) = self.resolve_scope(all_sources, source_filter);
        if offset == 0 {
            self.refresh_remote_listens(scope.as_ref()).await;
        }
        let rows = self
            .db
            .recent_listens(scope.as_ref(), limit.clamp(1, 200), offset)
            .await
            .map_err(db_error)?;
        let meta = self.source_metadata().await;

        let track_art = self
            .resolve_tracks_artwork(
                &active_source,
                rows.iter()
                    .map(|r| (r.source.as_str(), r.track_key.as_str())),
            )
            .await?;

        Ok(rows
            .into_iter()
            .map(|row| {
                let (source_name, _) = meta
                    .get(&row.source)
                    .cloned()
                    .unwrap_or_else(|| fallback_source_label(&row.source, &row.source_label));
                let artwork = track_art
                    .get(&(row.source.clone(), row.track_key.clone()))
                    .cloned();
                ListenLogEntry {
                    id: row.id,
                    source: row.source,
                    source_name,
                    track_key: row.track_key,
                    title: row.title,
                    artist: row.artist,
                    album: row.album,
                    album_id: row.album_id,
                    duration_ms: row.duration_ms,
                    played_at: row.played_at,
                    utc_offset: row.utc_offset,
                    undated: row.undated,
                    origin: row.origin,
                    artwork,
                }
            })
            .collect())
    }
}
