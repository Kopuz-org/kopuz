use crate::cover_indexer::missing_cover_ids_async;
use crate::models::Library;
use crate::utils::save_cover;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tracing;

/// Definite cover lookup misses are remembered for a week so rescans do not
/// re-query MusicBrainz and sleep 1.1s for every unmatched album.
const NEGATIVE_CACHE_TTL_SECS: u64 = 7 * 24 * 60 * 60;
const NEGATIVE_CACHE_FILE: &str = ".cover-misses.json";

#[derive(Debug, Default)]
pub struct FetchReport {
    pub found: usize,
    pub missing: usize,
    pub errors: usize,
}

enum LookupOutcome {
    Found(Vec<u8>),
    NotFound,
    TransientError,
}

pub struct CoverFetcher {
    client: reqwest::Client,
    cache_dir: PathBuf,
    on_progress: Arc<dyn Fn(String) + Send + Sync>,
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn load_negative_cache(cache_dir: &Path, now: u64) -> HashMap<String, u64> {
    let path = cache_dir.join(NEGATIVE_CACHE_FILE);
    let Ok(raw) = std::fs::read(&path) else {
        return HashMap::new();
    };
    let mut map: HashMap<String, u64> = serde_json::from_slice(&raw).unwrap_or_default();
    map.retain(|_, &mut stamped| now.saturating_sub(stamped) < NEGATIVE_CACHE_TTL_SECS);
    map
}

fn save_negative_cache(cache_dir: &Path, misses: &HashMap<String, u64>) {
    if std::fs::create_dir_all(cache_dir).is_err() {
        return;
    }
    let Ok(bytes) = serde_json::to_vec(misses) else {
        return;
    };
    let path = cache_dir.join(NEGATIVE_CACHE_FILE);
    let staging = cache_dir.join(format!("{NEGATIVE_CACHE_FILE}.part-{}", std::process::id()));
    if std::fs::write(&staging, &bytes).is_ok() && std::fs::rename(&staging, &path).is_err() {
        let _ = std::fs::remove_file(&staging);
    }
}

impl CoverFetcher {
    pub fn new(cache_dir: PathBuf, on_progress: Arc<dyn Fn(String) + Send + Sync>) -> Self {
        let client = ::utils::http::builder()
            .user_agent(concat!(
                "Kopuz/",
                env!("CARGO_PKG_VERSION"),
                " (music-player)"
            ))
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_default();
        Self {
            client,
            cache_dir,
            on_progress,
        }
    }

    pub async fn fetch_missing_covers(&self, library: &mut Library) -> FetchReport {
        let mut report = FetchReport::default();
        let missing_ids = missing_cover_ids_async(library).await;
        let now = unix_now();
        let cache_dir = self.cache_dir.clone();
        let mut misses = tokio::task::spawn_blocking(move || load_negative_cache(&cache_dir, now))
            .await
            .unwrap_or_default();

        let missing: Vec<usize> = library
            .albums
            .iter()
            .enumerate()
            .filter(|(_, album)| {
                missing_ids.contains(&album.id)
                    && !misses.contains_key(&album.id)
                    && album.title != "Unknown Album"
                    && !crate::metadata::is_untitled_album(&album.id)
            })
            .map(|(i, _)| i)
            .collect();

        if missing.is_empty() {
            tracing::info!("Cover fetcher: no missing covers to fetch");
            return report;
        }

        tracing::info!("Cover fetcher: fetching {} missing covers", missing.len());
        let mut misses_dirty = false;

        for &idx in &missing {
            let artist = library.albums[idx].artist.clone();
            let title = library.albums[idx].title.clone();
            let album_id = library.albums[idx].id.clone();
            tracing::info!("Cover fetcher: fetching {} — {}", artist, title);
            (self.on_progress)(format!("Fetching cover: {} — {}", artist, title));

            let release_id = library
                .tracks
                .iter()
                .filter(|t| t.album_id == album_id)
                .find_map(|t| t.musicbrainz_release_id.as_deref());

            match self.fetch_cover(release_id, &title, &artist).await {
                LookupOutcome::Found(img_data) => {
                    let save_id = album_id.clone();
                    let save_dir = self.cache_dir.clone();
                    let saved = tokio::task::spawn_blocking(move || {
                        save_cover(&save_id, &img_data, None, &save_dir)
                    })
                    .await;
                    match saved {
                        Ok(Ok(saved_path)) => {
                            library.albums[idx].cover_path = Some(saved_path);
                            report.found += 1;
                            tracing::info!(
                                "Cover fetcher: successfully found and saved cover for {} — {}",
                                artist,
                                title,
                            );
                        }
                        Ok(Err(e)) => {
                            report.errors += 1;
                            tracing::warn!(
                                "Cover fetcher: failed to save cover for {} — {}: {}",
                                artist,
                                title,
                                e,
                            );
                        }
                        Err(e) => {
                            report.errors += 1;
                            tracing::warn!(
                                "Cover fetcher: save task failed for {} — {}: {}",
                                artist,
                                title,
                                e,
                            );
                        }
                    }
                }
                LookupOutcome::NotFound => {
                    report.missing += 1;
                    misses.insert(album_id, unix_now());
                    misses_dirty = true;
                    tracing::info!("Cover fetcher: no cover found for {} — {}", artist, title);
                }
                LookupOutcome::TransientError => {
                    report.errors += 1;
                    tracing::debug!(
                        "Cover fetcher: transient error for {} — {}; will retry later",
                        artist,
                        title
                    );
                }
            }
        }

        if misses_dirty {
            let cache_dir = self.cache_dir.clone();
            let _ =
                tokio::task::spawn_blocking(move || save_negative_cache(&cache_dir, &misses)).await;
        }

        tracing::info!(
            "Cover fetcher: done — {} found, {} missing, {} errors",
            report.found,
            report.missing,
            report.errors,
        );
        report
    }

    async fn fetch_cover(
        &self,
        release_id: Option<&str>,
        album: &str,
        artist: &str,
    ) -> LookupOutcome {
        self.try_musicbrainz(release_id, album, artist).await
    }

    async fn try_musicbrainz(
        &self,
        release_id: Option<&str>,
        album: &str,
        artist: &str,
    ) -> LookupOutcome {
        let mbid = match release_id {
            Some(id) => {
                tracing::info!(
                    "Cover fetcher: using provided MusicBrainz Release ID: {}",
                    id
                );
                id.to_string()
            }
            None => {
                tracing::info!(
                    "Cover fetcher: no release ID, searching MusicBrainz for album \"{}\" by artist \"{}\"",
                    album,
                    artist
                );
                match self.search_musicbrainz_release(album, artist).await {
                    Ok(Some(found)) => {
                        tracing::info!(
                            "Cover fetcher: MusicBrainz search returned Release ID: {}",
                            found
                        );
                        found
                    }
                    Ok(None) => return LookupOutcome::NotFound,
                    Err(()) => return LookupOutcome::TransientError,
                }
            }
        };

        // CoverArtArchive is a separate service (Internet Archive) and is not bound by MusicBrainz's 1 req/s limit.
        let Ok(resp) = self
            .client
            .get(format!("https://coverartarchive.org/release/{mbid}"))
            .send()
            .await
        else {
            return LookupOutcome::TransientError;
        };

        if resp.status() == reqwest::StatusCode::NOT_FOUND
            || resp.status() == reqwest::StatusCode::BAD_REQUEST
        {
            return LookupOutcome::NotFound;
        }
        if !resp.status().is_success() {
            return LookupOutcome::TransientError;
        }

        #[derive(Deserialize)]
        struct CoverArchiveResponse {
            images: Vec<CoverArchiveImage>,
        }
        #[derive(Deserialize)]
        struct CoverArchiveImage {
            image: String,
            #[serde(default)]
            front: bool,
            #[serde(default)]
            types: Vec<String>,
        }

        let Ok(body) = resp.json::<CoverArchiveResponse>().await else {
            return LookupOutcome::TransientError;
        };
        let Some(url) = body
            .images
            .iter()
            .find(|i| i.front || i.types.iter().any(|t| t == "Front"))
            .or_else(|| body.images.first())
        else {
            return LookupOutcome::NotFound;
        };

        match self.client.get(&url.image).send().await {
            Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                Ok(b) => LookupOutcome::Found(b.to_vec()),
                Err(_) => LookupOutcome::TransientError,
            },
            Ok(resp) if resp.status() == reqwest::StatusCode::NOT_FOUND => LookupOutcome::NotFound,
            _ => LookupOutcome::TransientError,
        }
    }

    async fn search_musicbrainz_release(
        &self,
        album: &str,
        artist: &str,
    ) -> Result<Option<String>, ()> {
        let (esc_album, esc_artist) = (
            album.replace('\\', "\\\\").replace('"', "\\\""),
            artist.replace('\\', "\\\\").replace('"', "\\\""),
        );
        let query = if artist.is_empty() || artist == "Unknown Artist" {
            format!("release:\"{}\"", esc_album)
        } else {
            format!("release:\"{}\" AND artist:\"{}\"", esc_album, esc_artist)
        };

        self.sleep_rate_limit().await;
        let resp = self
            .client
            .get("https://musicbrainz.org/ws/2/release/")
            .query(&[("query", query.as_str()), ("fmt", "json")])
            .send()
            .await
            .map_err(|_| ())?;
        if !resp.status().is_success() {
            return Err(());
        }

        #[derive(Deserialize)]
        struct SearchResponse {
            releases: Vec<Release>,
        }
        #[derive(Deserialize)]
        struct Release {
            id: String,
            score: u32,
        }

        let body: SearchResponse = resp.json().await.map_err(|_| ())?;
        Ok(body
            .releases
            .into_iter()
            .find(|r| r.score >= 80)
            .map(|r| r.id))
    }

    async fn sleep_rate_limit(&self) {
        tokio::time::sleep(Duration::from_millis(1100)).await;
    }
}
