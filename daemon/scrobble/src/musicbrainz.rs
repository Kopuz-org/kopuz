use serde::Serialize;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

const MAX_ATTEMPTS: u32 = 6;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_BACKOFF: Duration = Duration::from_secs(60);

const PLAYING_NOW_TIMEOUT: Duration = Duration::from_secs(10);

static HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

fn client() -> &'static reqwest::Client {
    HTTP_CLIENT.get_or_init(|| {
        utils::http::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .unwrap_or_else(|_| utils::http::client())
    })
}

#[derive(Serialize)]
pub struct TrackMetadata<'a> {
    artist_name: &'a str,
    track_name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    release_name: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    additional_info: Option<HashMap<&'a str, serde_json::Value>>,
}

#[derive(Serialize)]
pub struct Listen<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    listened_at: Option<i64>,
    track_metadata: TrackMetadata<'a>,
}

#[derive(Serialize)]
pub struct SubmitListens<'a> {
    listen_type: &'a str,
    payload: Vec<Listen<'a>>,
}

pub fn auth_header(token: &str) -> String {
    let token = token.trim();
    if token.contains(' ') {
        token.to_string()
    } else {
        format!("Token {token}")
    }
}

pub async fn submit_listens(
    token: &str,
    listens: Vec<Listen<'_>>,
    listen_type: &str,
) -> Result<(), reqwest::Error> {
    let max_attempts = if listen_type == "playing_now" {
        1
    } else {
        MAX_ATTEMPTS
    };
    submit_listens_with_attempts(token, listens, listen_type, max_attempts).await
}

/// Submit listens with a single attempt (no retry sleep), used when draining
/// the offline queue where transient failures abort the pass immediately.
pub async fn submit_listens_once(
    token: &str,
    listens: Vec<Listen<'_>>,
    listen_type: &str,
) -> Result<(), reqwest::Error> {
    submit_listens_with_attempts(token, listens, listen_type, 1).await
}

async fn submit_listens_with_attempts(
    token: &str,
    listens: Vec<Listen<'_>>,
    listen_type: &str,
    max_attempts: u32,
) -> Result<(), reqwest::Error> {
    let is_playing_now = listen_type == "playing_now";
    let timeout = if is_playing_now {
        PLAYING_NOW_TIMEOUT
    } else {
        REQUEST_TIMEOUT
    };
    let url = "https://api.listenbrainz.org/1/submit-listens";
    let auth = auth_header(token);
    let count = listens.len();
    let body = SubmitListens {
        listen_type,
        payload: listens,
    };

    let mut attempt: u32 = 0;
    loop {
        attempt += 1;

        // When offline mode is enabled, bypass the shared client's idle pool so
        // `OfflineGate` rejects before any socket connects rather than reusing
        // a recently opened keep-alive connection.
        let offline_client;
        let client = if utils::http::offline() {
            offline_client = utils::http::builder()
                .connect_timeout(CONNECT_TIMEOUT)
                .pool_max_idle_per_host(0)
                .build()
                .unwrap_or_else(|_| utils::http::client());
            &offline_client
        } else {
            client()
        };

        let result = client
            .post(url)
            .timeout(timeout)
            .header(
                "User-Agent",
                concat!(
                    "kopuz/",
                    env!("CARGO_PKG_VERSION"),
                    " (",
                    env!("CARGO_PKG_REPOSITORY"),
                    ")"
                ),
            )
            .header("Authorization", auth.as_str())
            .json(&body)
            .send()
            .await;

        let resp = match result {
            Ok(resp) => resp,
            Err(error) => {
                let kind = error_kind(&error);
                if attempt >= max_attempts || !is_retryable_error(&error) || utils::http::offline()
                {
                    if is_playing_now {
                        tracing::debug!(
                            "ListenBrainz {listen_type} ({count}) skipped, next heartbeat will resend: {kind}: {error}"
                        );
                    } else {
                        tracing::warn!(
                            "ListenBrainz {listen_type} ({count}) failed after {attempt} attempt(s): {kind}: {error}"
                        );
                    }
                    return Err(error);
                }
                let delay = backoff_delay(attempt, None);
                tracing::warn!(
                    "ListenBrainz {listen_type} ({count}) {kind} on attempt {attempt}/{max_attempts}, retrying in {delay:?}: {error}"
                );
                tokio::time::sleep(delay).await;
                continue;
            }
        };

        let status = resp.status();

        if status.is_success() {
            let body = read_body(resp).await;
            if listen_type == "playing_now" {
                tracing::debug!(
                    "ListenBrainz {listen_type} ({count}) accepted: HTTP {} {body}",
                    status.as_u16()
                );
            } else {
                tracing::info!(
                    "ListenBrainz {listen_type} ({count}) accepted: HTTP {} {body}",
                    status.as_u16()
                );
            }
            return Ok(());
        }

        let retryable =
            status == reqwest::StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
        let retry_after = parse_retry_after(&resp);

        if !retryable || attempt >= max_attempts {
            let error = resp.error_for_status_ref().unwrap_err();
            let body = read_body(resp).await;
            tracing::warn!(
                "ListenBrainz {listen_type} ({count}) rejected after {attempt} attempt(s): HTTP {} {body}",
                status.as_u16()
            );
            return Err(error);
        }

        let delay = backoff_delay(attempt, retry_after);
        let body = read_body(resp).await;
        tracing::warn!(
            "ListenBrainz {listen_type} ({count}) HTTP {} on attempt {attempt}/{max_attempts}, retrying in {delay:?} {body}",
            status.as_u16()
        );
        tokio::time::sleep(delay).await;
    }
}

fn error_kind(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "timeout"
    } else if error.is_connect() {
        "connection error"
    } else if error.is_request() {
        "request error"
    } else {
        "transport error"
    }
}

async fn read_body(resp: reqwest::Response) -> String {
    let is_html = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("text/html"));
    let text = resp.text().await.unwrap_or_default();
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if is_html {
        return "body=<HTML response omitted>".to_string();
    }
    let single_line = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    let snippet: String = single_line.chars().take(300).collect();
    format!("body={snippet}")
}

fn is_retryable_error(error: &reqwest::Error) -> bool {
    error.is_timeout() || error.is_connect() || error.is_request()
}

fn parse_retry_after(resp: &reqwest::Response) -> Option<Duration> {
    let secs = resp
        .headers()
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()?;
    Some(Duration::from_secs(secs))
}

fn backoff_delay(attempt: u32, retry_after: Option<Duration>) -> Duration {
    let base = Duration::from_secs(1u64 << (attempt - 1).min(6));
    retry_after.unwrap_or(base).min(MAX_BACKOFF)
}

pub fn make_listen<'a>(
    artist: &'a str,
    track: &'a str,
    release: Option<&'a str>,
    additional_info: Option<HashMap<&'a str, serde_json::Value>>,
    listened_at: i64,
) -> Listen<'a> {
    Listen {
        listened_at: Some(listened_at),
        track_metadata: TrackMetadata {
            artist_name: artist,
            track_name: track,
            release_name: release.filter(|s| !s.is_empty()),
            additional_info,
        },
    }
}

pub fn make_playing_now<'a>(
    artist: &'a str,
    track: &'a str,
    release: Option<&'a str>,
    additional_info: Option<HashMap<&'a str, serde_json::Value>>,
) -> Listen<'a> {
    Listen {
        listened_at: None,
        track_metadata: TrackMetadata {
            artist_name: artist,
            track_name: track,
            release_name: release.filter(|s| !s.is_empty()),
            additional_info,
        },
    }
}
