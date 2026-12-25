//! Offline scrobble queue (issue #335).
//!
//! A scrobble that fails with a transient error (no response or a 5xx) is
//! persisted here and resubmitted later with its original listen timestamp.
//! Both protocols support backdated submissions: Libre.fm
//! `track.scrobble` takes a `timestamp`, ListenBrainz takes `listened_at`.
//! Permanent failures (4xx, e.g. bad credentials) are never queued, retrying
//! them can't succeed.
//!
//! Persistence lives in `kopuz-db` (the `scrobble_queue` table); this module
//! is the retry orchestration on top of it. One listen owed to several services
//! is several rows sharing a timestamp, so delivering one service never blocks
//! the others.

use crate::{librefm, musicbrainz};
use db::{Db, QueuedScrobbleRow};
use std::collections::HashMap;

pub use db::ScrobbleService;

/// Whether a failed request is worth retrying later: no response at all
/// (offline, DNS, timeout), HTTP 408/429, or a server-side 5xx. Other 4xx
/// responses mean the server understood and refused (bad credentials etc.).
pub fn is_transient(error: &reqwest::Error) -> bool {
    match error.status() {
        Some(status) => {
            status.is_server_error()
                || status == reqwest::StatusCode::TOO_MANY_REQUESTS
                || status == reqwest::StatusCode::REQUEST_TIMEOUT
        }
        None => {
            error.is_timeout()
                || error.is_connect()
                || error.is_request()
                || error.is_body()
                || error.is_decode()
        }
    }
}

/// Credentials snapshot for draining; `None` skips that service.
#[derive(Debug, Clone, Default)]
pub struct Credentials {
    pub librefm_session_key: Option<String>,
    /// Raw token as stored in config; "Token " prefix added when missing.
    pub listenbrainz_token: Option<String>,
}

/// Enqueue a failed scrobble for the given service. A repeat of the same listen
/// on the same service folds into the existing row (see `scrobble_queue_push`),
/// so one track failing on two services is two rows, one per service.
pub async fn enqueue(
    db: &Db,
    service: ScrobbleService,
    artist: &str,
    title: &str,
    album: Option<&str>,
    timestamp: i64,
    listen_info: Option<serde_json::Map<String, serde_json::Value>>,
) {
    let listen_info = listen_info.and_then(|m| serde_json::to_string(&m).ok());
    let row = QueuedScrobbleRow {
        listened_at: timestamp,
        artist: artist.to_string(),
        title: title.to_string(),
        album: album.map(str::to_string),
        service,
        listen_info,
    };

    if let Err(e) = db.scrobble_queue_push(&row).await {
        tracing::warn!(error = %e, "failed to persist scrobble queue");
    } else {
        tracing::info!(
            service = service.label(),
            "queued offline scrobble: {} - {}",
            artist,
            title
        );
    }
}

/// Resubmit queued scrobbles. Per service, the first transient failure skips
/// that service for the rest of this run (still unreachable); a permanent
/// failure drops the row. Each delivered row is removed immediately, so an
/// interrupted drain re-sends at most the one in-flight item instead of
/// replaying everything already delivered — and `enqueue()` calls that arrive
/// mid-drain simply insert new rows the current pass won't touch.
pub async fn drain(db: &Db, creds: &Credentials) {
    if utils::http::offline() {
        return;
    }
    let rows = match db.scrobble_queue_all().await {
        Ok(rows) => rows,
        Err(e) => {
            tracing::warn!(error = %e, "failed to load scrobble queue");
            return;
        }
    };
    if rows.is_empty() {
        return;
    }
    tracing::info!("draining scrobble queue ({} items)", rows.len());

    let mut give_up: Vec<ScrobbleService> = Vec::new();

    for row in &rows {
        let service = row.service;
        if give_up.contains(&service) {
            continue;
        }

        let delivered = match submit_one(service, row, creds).await {
            Outcome::Sent => {
                tracing::info!(
                    service = service.label(),
                    "resubmitted queued scrobble: {} - {}",
                    row.artist,
                    row.title
                );
                true
            }
            Outcome::NoCredentials | Outcome::Transient => {
                give_up.push(service);
                false
            }
            Outcome::Permanent(e) => {
                tracing::warn!(
                    service = service.label(),
                    error = %e,
                    "dropping queued scrobble after permanent error: {} - {}",
                    row.artist,
                    row.title
                );
                true
            }
        };

        if delivered
            && let Err(e) = db
                .scrobble_queue_delete(row.listened_at, &row.artist, &row.title, service)
                .await
        {
            tracing::warn!(error = %e, "failed to checkpoint scrobble queue");
        }
    }
}

enum Outcome {
    Sent,
    Transient,
    Permanent(String),
    NoCredentials,
}

async fn submit_one(
    service: ScrobbleService,
    item: &QueuedScrobbleRow,
    creds: &Credentials,
) -> Outcome {
    let album = item.album.as_deref();
    match service {
        ScrobbleService::LibreFm => {
            let Some(session) = &creds.librefm_session_key else {
                return Outcome::NoCredentials;
            };
            let scrobble =
                librefm::make_scrobble_at(&item.artist, &item.title, album, item.listened_at);
            match librefm::submit_scrobble(
                librefm::API_KEY,
                librefm::API_SECRET,
                session,
                &scrobble,
            )
            .await
            {
                Ok(_) => Outcome::Sent,
                Err(e) if e.is_transient() => Outcome::Transient,
                Err(librefm::LibreFmError::Api {
                    code: 4 | 9 | 10 | 26,
                    ..
                }) => Outcome::NoCredentials,
                Err(librefm::LibreFmError::Http(ref e))
                    if matches!(
                        e.status(),
                        Some(reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN)
                    ) =>
                {
                    Outcome::NoCredentials
                }
                Err(e) => Outcome::Permanent(e.to_string()),
            }
        }
        ScrobbleService::ListenBrainz => {
            let Some(token) = &creds.listenbrainz_token else {
                return Outcome::NoCredentials;
            };
            let parsed: Option<serde_json::Map<String, serde_json::Value>> = item
                .listen_info
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok());
            let info: Option<HashMap<&str, serde_json::Value>> = parsed
                .as_ref()
                .map(|m| m.iter().map(|(k, v)| (k.as_str(), v.clone())).collect());
            let listen =
                musicbrainz::make_listen(&item.artist, &item.title, album, info, item.listened_at);
            match musicbrainz::submit_listens_once(token, vec![listen], "import").await {
                Ok(()) => Outcome::Sent,
                Err(e) if is_transient(&e) => Outcome::Transient,
                // Retain queued listens when a token is invalid/expired so a typo
                // or rotated credential never deletes the user's offline backlog.
                Err(e)
                    if matches!(
                        e.status(),
                        Some(reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN)
                    ) =>
                {
                    Outcome::NoCredentials
                }
                Err(e) => Outcome::Permanent(e.to_string()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh isolated on-disk DB per test (WAL sidecar files cleaned up too).
    struct TempDb {
        db: Db,
        path: std::path::PathBuf,
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            for ext in ["", "-wal", "-shm"] {
                let mut p = self.path.clone().into_os_string();
                p.push(ext);
                let _ = std::fs::remove_file(p);
            }
        }
    }

    async fn temp_db(name: &str) -> TempDb {
        let path =
            std::env::temp_dir().join(format!("kopuz-queue-test-{}-{name}.db", std::process::id()));
        for ext in ["", "-wal", "-shm"] {
            let mut p = path.clone().into_os_string();
            p.push(ext);
            let _ = std::fs::remove_file(p);
        }
        let db = db::init(&path).await.unwrap();
        TempDb { db, path }
    }

    #[tokio::test]
    async fn enqueue_merges_same_listen_across_services() {
        let t = temp_db("merge").await;

        enqueue(
            &t.db,
            ScrobbleService::LibreFm,
            "Artist",
            "Song",
            Some("Album"),
            42,
            None,
        )
        .await;
        let mut info = serde_json::Map::new();
        info.insert("duration_ms".into(), serde_json::Value::from(180000));
        enqueue(
            &t.db,
            ScrobbleService::ListenBrainz,
            "Artist",
            "Song",
            Some("Album"),
            42,
            Some(info.clone()),
        )
        .await;
        enqueue(
            &t.db,
            ScrobbleService::LibreFm,
            "Artist",
            "Song",
            Some("Album"),
            42,
            None,
        )
        .await;

        let rows = t.db.scrobble_queue_all().await.unwrap();
        assert_eq!(rows.len(), 2);
        let services: Vec<ScrobbleService> = rows.iter().map(|r| r.service).collect();
        assert!(services.contains(&ScrobbleService::LibreFm));
        assert!(services.contains(&ScrobbleService::ListenBrainz));
        let lb = rows
            .iter()
            .find(|r| r.service == ScrobbleService::ListenBrainz)
            .unwrap();
        assert_eq!(lb.listen_info.as_deref(), Some(r#"{"duration_ms":180000}"#));
    }

    #[tokio::test]
    async fn drain_without_credentials_retains_queue() {
        let t = temp_db("nocreds").await;
        enqueue(
            &t.db,
            ScrobbleService::LibreFm,
            "Artist",
            "Song",
            None,
            42,
            None,
        )
        .await;

        drain(&t.db, &Credentials::default()).await;

        assert_eq!(t.db.scrobble_queue_all().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn invalid_header_error_is_permanent_not_transient() {
        let err = utils::http::client()
            .get("https://api.listenbrainz.org/1/submit-listens")
            .header("Authorization", "Token bad\nheader")
            .send()
            .await
            .unwrap_err();
        assert!(err.status().is_none());
        assert!(
            !is_transient(&err),
            "malformed header builder error must not retry forever: {err}"
        );
    }

    #[tokio::test]
    async fn connect_refused_error_is_transient() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let err = utils::http::client()
            .get(format!("http://{addr}/"))
            .send()
            .await
            .unwrap_err();
        assert!(err.status().is_none());
        assert!(is_transient(&err), "connection error should be transient");
    }
}
