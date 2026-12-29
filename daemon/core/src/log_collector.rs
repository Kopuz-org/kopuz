//! Opt-in, scrubbed diagnostic log & crash report collector.
//!
//! Disabled by default (`log_collection_enabled != Some(true)`). When opted in,
//! reads bounded tails of local log files (keeping only WARN/ERROR entries) and
//! unuploaded crash reports, strips credentials, tokens, emails, home paths,
//! and private LAN IPs, and POSTs a bounded JSON bundle over HTTPS (with plain
//! HTTP allowed only on loopback).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use crate::ConfigService;

const SCHEMA_VERSION: u32 = 1;
const INITIAL_DELAY: Duration = Duration::from_secs(15);
const UPLOAD_INTERVAL: Duration = Duration::from_secs(30 * 60);
const MAX_BACKOFF: Duration = Duration::from_secs(4 * 60 * 60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_LOG_BYTES: u64 = 48 * 1024;
const MAX_CRASH_BYTES: u64 = 48 * 1024;
const MAX_CRASHES_PER_BATCH: usize = 3;
const MAX_PAYLOAD_BYTES: usize = 256 * 1024;
const STATE_FILE: &str = ".collected.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LogBatch {
    pub schema_version: u32,
    pub session_id: String,
    pub sent_at: String,
    pub version: String,
    pub commit: String,
    pub flavor: String,
    pub os: String,
    pub arch: String,
    pub logs: Vec<LogEntry>,
    pub crashes: Vec<CrashEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LogEntry {
    pub source: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CrashEntry {
    pub name: String,
    pub content: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct CollectorState {
    uploaded_crashes: Vec<String>,
}

#[derive(Debug, Default)]
struct CollectorMemory {
    last_hashes: HashMap<String, [u8; 32]>,
    uploaded_crashes: HashSet<String>,
    loaded_dir: Option<PathBuf>,
    state_dirty: bool,
}

impl CollectorMemory {
    async fn ensure_loaded(&mut self, dir: &Path) {
        if self.loaded_dir.as_deref() == Some(dir) {
            return;
        }
        let dir_owned = dir.to_path_buf();
        let state = tokio::task::spawn_blocking(move || load_state(&dir_owned))
            .await
            .unwrap_or_default();
        self.uploaded_crashes = state.uploaded_crashes.into_iter().collect();
        self.loaded_dir = Some(dir.to_path_buf());
        self.state_dirty = false;
    }

    async fn persist_state(&mut self, dir: &Path) {
        // Mark dirty before awaiting so cancelling this future mid-save still retries persistence.
        self.state_dirty = true;
        let dir_owned = dir.to_path_buf();
        let candidates: Vec<String> = self.uploaded_crashes.iter().cloned().collect();
        let outcome = tokio::task::spawn_blocking(move || {
            // Keep completion records for every crash file still on disk so retained files never re-upload.
            let mut names: Vec<String> = candidates
                .into_iter()
                .filter(|name| dir_owned.join(name).exists())
                .collect();
            names.sort();
            let state = CollectorState {
                uploaded_crashes: names.clone(),
            };
            save_state(&dir_owned, &state).map(|()| names)
        })
        .await;
        match outcome {
            Ok(Ok(names)) => {
                self.uploaded_crashes = names.into_iter().collect();
                self.state_dirty = false;
            }
            Ok(Err(error)) => {
                self.state_dirty = true;
                tracing::warn!(%error, "could not persist uploaded crash state");
            }
            Err(error) => {
                self.state_dirty = true;
                tracing::warn!(%error, "persisting uploaded crash state failed");
            }
        }
    }
}

/// Spawn the background log collector watching live settings changes.
pub fn spawn(config_service: Arc<ConfigService>, settings: watch::Receiver<config::Settings>) {
    let session_id = uuid::Uuid::new_v4().to_string();
    tokio::spawn(run_loop(config_service, settings, session_id));
}

/// Wait until either `log_collection_active` or `resolved_log_collection_url` changes,
/// ignoring unrelated settings writes so they cannot cancel uploads or defeat backoff.
async fn wait_for_collector_setting_change(
    settings: &mut watch::Receiver<config::Settings>,
    expected_active: bool,
    expected_url: &str,
) -> Result<(), watch::error::RecvError> {
    loop {
        settings.changed().await?;
        let current = settings.borrow_and_update();
        if current.system.log_collection_active() != expected_active
            || current.system.resolved_log_collection_url() != expected_url
        {
            return Ok(());
        }
    }
}

async fn run_loop(
    config_service: Arc<ConfigService>,
    mut settings: watch::Receiver<config::Settings>,
    session_id: String,
) {
    let client = match build_client() {
        Ok(client) => client,
        Err(error) => {
            tracing::warn!(%error, "could not initialize log collector HTTP client");
            return;
        }
    };

    let mut memory = CollectorMemory::default();
    let mut consecutive_failures: u32 = 0;
    let mut settled = false;

    loop {
        let (active, url) = {
            let current = settings.borrow_and_update();
            (
                current.system.log_collection_active(),
                current.system.resolved_log_collection_url().to_string(),
            )
        };
        if !active {
            consecutive_failures = 0;
            settled = false;
            if wait_for_collector_setting_change(&mut settings, false, &url)
                .await
                .is_err()
            {
                return;
            }
            continue;
        }

        if !settled {
            tokio::select! {
                biased;
                changed = wait_for_collector_setting_change(&mut settings, true, &url) => {
                    if changed.is_err() {
                        return;
                    }
                    continue;
                }
                _ = tokio::time::sleep(INITIAL_DELAY) => settled = true,
            }
        }

        // Re-read authoritative config from ConfigService to close any pre-publication window.
        let Ok(view) = config_service.view().await else {
            continue;
        };
        let still_active = view.settings.system.log_collection_active();
        let current_url = view
            .settings
            .system
            .resolved_log_collection_url()
            .to_string();
        if !still_active {
            consecutive_failures = 0;
            settled = false;
            continue;
        }

        if let Some(dir) = utils::logs::default_log_dir() {
            // Abort an in-flight upload immediately if consent is withdrawn or the collector URL changes.
            let outcome = tokio::select! {
                biased;
                changed = wait_for_collector_setting_change(&mut settings, true, &current_url) => {
                    if changed.is_err() {
                        return;
                    }
                    continue;
                }
                res = collect_and_send(
                    &client,
                    Some(&config_service),
                    &dir,
                    &current_url,
                    &session_id,
                    &mut memory,
                ) => res,
            };
            match outcome {
                Ok(true) => {
                    consecutive_failures = 0;
                    tracing::debug!("uploaded scrubbed diagnostic logs");
                }
                Ok(false) => {
                    consecutive_failures = 0;
                }
                Err(error) => {
                    consecutive_failures = consecutive_failures.saturating_add(1);
                    tracing::debug!(%error, failures = consecutive_failures, "log collection upload skipped/failed");
                }
            }
        }

        let wait = backoff_delay(consecutive_failures);
        tokio::select! {
            biased;
            changed = wait_for_collector_setting_change(&mut settings, true, &current_url) => {
                if changed.is_err() {
                    return;
                }
            }
            _ = tokio::time::sleep(wait) => {}
        }
    }
}

fn backoff_delay(failures: u32) -> Duration {
    if failures == 0 {
        return UPLOAD_INTERVAL;
    }
    let shift = failures.saturating_sub(1).min(4);
    let secs = UPLOAD_INTERVAL
        .as_secs()
        .saturating_mul(1u64 << shift)
        .min(MAX_BACKOFF.as_secs());
    Duration::from_secs(secs)
}

fn build_client() -> Result<reqwest::Client, reqwest::Error> {
    utils::http::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .user_agent(format!("kopuz/{}", utils::build_info::VERSION))
        .build()
}

/// Resolve the POST endpoint URL from the configured base URL.
/// A bare origin (`https://logs.kopuz.moe` or `https://logs.kopuz.moe/`) targets `/v1/logs`;
/// an explicit custom path (`https://logs.example.org/ingest`) is kept as-is.
pub fn resolve_ingest_endpoint(raw_url: &str) -> Option<String> {
    let trimmed = raw_url.trim();
    if !config::log_collection_transport_allowed(trimmed) {
        return None;
    }
    let mut parsed = reqwest::Url::parse(trimmed).ok()?;
    if parsed.path().is_empty() || parsed.path() == "/" {
        parsed.set_path("/v1/logs");
    }
    Some(parsed.to_string())
}

fn is_loopback_endpoint(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    host.parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

fn url_origin(raw: &str) -> Option<(String, String, Option<u16>)> {
    let parsed = reqwest::Url::parse(raw.trim()).ok()?;
    let host = parsed
        .host_str()?
        .trim_end_matches('.')
        .to_ascii_lowercase();
    Some((
        parsed.scheme().to_ascii_lowercase(),
        host,
        parsed.port_or_known_default(),
    ))
}

/// Bind an operator's `KOPUZ_LOG_COLLECTION_TOKEN` to either an operator-pinned
/// `log_collection_url` (managed file, drop-in, or env var lock from `ConfigService`)
/// or the built-in default origin so user edits in Settings can never redirect the token.
fn token_allowed_for_endpoint(endpoint: &str, url_is_operator_pinned: bool) -> bool {
    if url_is_operator_pinned {
        return url_origin(endpoint).is_some();
    }
    url_origin(endpoint) == url_origin(config::DEFAULT_LOG_COLLECTION_URL)
}

fn load_state(dir: &Path) -> CollectorState {
    let path = dir.join(STATE_FILE);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_state(dir: &Path, state: &CollectorState) -> std::io::Result<()> {
    let path = dir.join(STATE_FILE);
    let tmp = dir.join(format!("{STATE_FILE}.tmp"));
    let text = serde_json::to_string(state).map_err(std::io::Error::other)?;
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)
}

fn hash_str(s: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(s.as_bytes());
    hasher.finalize().into()
}

/// Keep only `WARN` and `ERROR` tracing entries (plus their indented/non-timestamped
/// continuation lines), dropping `INFO`/`DEBUG`/`TRACE` chatter before anything is sent.
pub fn filter_error_and_warn_lines(input: &str) -> String {
    let mut out = String::new();
    let mut keep_continuation = false;
    for line in input.lines() {
        let trimmed = line.trim_start();
        if let Some(level) = tracing_line_level(trimmed) {
            keep_continuation = matches!(level, "ERROR" | "WARN");
            if keep_continuation {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(line);
            }
        } else if keep_continuation {
            out.push('\n');
            out.push_str(line);
        }
    }
    out
}

/// Extract the level token (`ERROR`, `WARN`, `INFO`, `DEBUG`, `TRACE`) from a standard
/// tracing log line (`YYYY-MM-DD... <LEVEL> ...`), or `None` for continuation lines.
fn tracing_line_level(trimmed: &str) -> Option<&'static str> {
    let bytes = trimmed.as_bytes();
    let starts_with_date = bytes.len() >= 10
        && bytes[0..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == b'-'
        && bytes[8..10].iter().all(u8::is_ascii_digit);
    if !starts_with_date {
        return None;
    }
    let level = trimmed.split_whitespace().nth(1)?;
    match level {
        "ERROR" => Some("ERROR"),
        "WARN" => Some("WARN"),
        "INFO" => Some("INFO"),
        "DEBUG" => Some("DEBUG"),
        "TRACE" => Some("TRACE"),
        _ => None,
    }
}

/// Trim UTF-8 text from the front to keep at most `max_bytes`, landing on a valid char boundary.
fn keep_tail_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut start = s.len() - max_bytes;
    while start < s.len() && !s.is_char_boundary(start) {
        start += 1;
    }
    let tail = &s[start..];
    if let Some(nl) = tail.find('\n') {
        tail[nl + 1..].to_string()
    } else {
        tail.to_string()
    }
}

/// Trim or defer batch entries so serialized JSON always fits within `max_bytes` and makes forward progress.
fn fit_batch_to_cap(
    batch: &mut LogBatch,
    next_hashes: &mut HashMap<String, [u8; 32]>,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let mut body = serde_json::to_vec(batch).map_err(|e| format!("serialize: {e}"))?;
    if body.len() <= max_bytes {
        return Ok(body);
    }

    // First defer extra crashes so the newest crash(es) can still upload intact.
    while body.len() > max_bytes && batch.crashes.len() > 1 {
        batch.crashes.pop();
        body = serde_json::to_vec(batch).map_err(|e| format!("serialize: {e}"))?;
    }

    // Next trim log tails proportionally, dropping a log entry if it can no longer fit.
    while body.len() > max_bytes && !batch.logs.is_empty() {
        let excess = body.len() - max_bytes;
        if let Some(longest) = batch.logs.iter_mut().max_by_key(|l| l.content.len()) {
            let cut = (excess / 2).max(1024);
            let target = longest.content.len().saturating_sub(cut);
            if target < 256 {
                let removed = longest.source.clone();
                batch.logs.retain(|l| l.source != removed);
                next_hashes.remove(&removed);
            } else {
                longest.content = keep_tail_utf8(&longest.content, target);
            }
        }
        body = serde_json::to_vec(batch).map_err(|e| format!("serialize: {e}"))?;
    }

    // Finally, if a single heavily-escaped crash still exceeds the cap, trim its tail to fit.
    while body.len() > max_bytes && !batch.crashes.is_empty() {
        let excess = body.len() - max_bytes;
        let crash = &mut batch.crashes[0];
        let cut = (excess / 2).max(1024);
        let target = crash.content.len().saturating_sub(cut);
        if target == 0 {
            batch.crashes.clear();
            break;
        }
        crash.content = keep_tail_utf8(&crash.content, target);
        body = serde_json::to_vec(batch).map_err(|e| format!("serialize: {e}"))?;
    }

    Ok(body)
}

/// Gather scrubbed, deduplicated warning/error log tails and unuploaded crash reports from `dir`.
pub fn build_batch(
    dir: &Path,
    session_id: &str,
    last_hashes: &HashMap<String, [u8; 32]>,
    uploaded_crashes: &HashSet<String>,
) -> Option<(LogBatch, HashMap<String, [u8; 32]>)> {
    let mut logs = Vec::new();
    let mut next_hashes = HashMap::new();

    for (source, filename) in [
        ("daemon", utils::logs::DAEMON_LATEST),
        ("app", utils::logs::APP_LATEST),
    ] {
        let path = dir.join(filename);
        let Some(raw) = utils::logs::read_tail_max(&path, MAX_LOG_BYTES) else {
            continue;
        };
        let filtered = filter_error_and_warn_lines(&raw);
        if filtered.trim().is_empty() {
            continue;
        }
        let scrubbed = utils::logs::scrub_log_text(&filtered);
        let digest = hash_str(&scrubbed);
        if last_hashes.get(source) == Some(&digest) {
            continue;
        }
        next_hashes.insert(source.to_string(), digest);
        logs.push(LogEntry {
            source: source.to_string(),
            content: scrubbed,
        });
    }

    let mut crashes = Vec::new();
    let mut crash_paths: Vec<PathBuf> = utils::logs::list_crashes(dir)
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| !uploaded_crashes.contains(name))
        })
        .collect();
    // Iterate newest-first and apply the batch cap only after accepting readable non-empty reports.
    crash_paths.reverse();
    for path in crash_paths {
        if crashes.len() >= MAX_CRASHES_PER_BATCH {
            break;
        }
        let Some(name) = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToOwned::to_owned)
        else {
            continue;
        };
        let Some(raw) = utils::logs::read_head_and_tail_max(&path, MAX_CRASH_BYTES) else {
            continue;
        };
        if raw.trim().is_empty() {
            continue;
        }
        crashes.push(CrashEntry {
            name,
            content: utils::logs::scrub_log_text(&raw),
        });
    }

    if logs.is_empty() && crashes.is_empty() {
        return None;
    }

    let batch = LogBatch {
        schema_version: SCHEMA_VERSION,
        session_id: session_id.to_string(),
        sent_at: utils::logs::timestamp(),
        version: utils::build_info::VERSION.to_string(),
        commit: utils::build_info::COMMIT.to_string(),
        flavor: config::flavor::Flavor::current().name().to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        logs,
        crashes,
    };
    Some((batch, next_hashes))
}

async fn collect_and_send(
    client: &reqwest::Client,
    config_service: Option<&ConfigService>,
    dir: &Path,
    base_url: &str,
    session_id: &str,
    memory: &mut CollectorMemory,
) -> Result<bool, String> {
    let endpoint = resolve_ingest_endpoint(base_url)
        .ok_or_else(|| "log collection URL failed transport security check".to_string())?;

    // Check offline mode explicitly so public IP literals cannot bypass the DNS OfflineGate.
    if utils::http::offline() && !is_loopback_endpoint(&endpoint) {
        return Ok(false);
    }

    memory.ensure_loaded(dir).await;
    if memory.state_dirty {
        memory.persist_state(dir).await;
    }

    let dir_owned = dir.to_path_buf();
    let session_owned = session_id.to_string();
    let last_hashes = memory.last_hashes.clone();
    let uploaded_crashes = memory.uploaded_crashes.clone();
    let Some((mut batch, mut next_hashes)) = tokio::task::spawn_blocking(move || {
        build_batch(&dir_owned, &session_owned, &last_hashes, &uploaded_crashes)
    })
    .await
    .map_err(|e| format!("build batch: {e}"))?
    else {
        return Ok(false);
    };

    let body = fit_batch_to_cap(&mut batch, &mut next_hashes, MAX_PAYLOAD_BYTES)?;
    if batch.logs.is_empty() && batch.crashes.is_empty() {
        return Ok(false);
    }

    // Re-check authoritative ConfigService right before sending to close any pre-publication window
    // and determine whether the collector URL is operator-pinned (managed file, drop-in, or env var).
    let url_pinned = if let Some(service) = config_service {
        let Ok(view) = service.view().await else {
            return Ok(false);
        };
        if !view.settings.system.log_collection_active()
            || view.settings.system.resolved_log_collection_url() != base_url
        {
            return Ok(false);
        }
        view.locks
            .iter()
            .any(|lock| lock.key == config::SettingKey::System(config::SystemKey::LogCollectionUrl))
    } else {
        false
    };

    if utils::http::offline() && !is_loopback_endpoint(&endpoint) {
        return Ok(false);
    }

    let mut req = client
        .post(&endpoint)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header("X-Kopuz-Schema", SCHEMA_VERSION.to_string())
        .header("X-Kopuz-Version", utils::build_info::VERSION)
        .body(body);

    if let Ok(token) = std::env::var("KOPUZ_LOG_COLLECTION_TOKEN") {
        let token = token.trim();
        if !token.is_empty() && token_allowed_for_endpoint(&endpoint, url_pinned) {
            req = req.bearer_auth(token);
        }
    }

    let response = req.send().await.map_err(|e| format!("send: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("collector returned HTTP {}", response.status()));
    }

    for (source, hash) in next_hashes {
        memory.last_hashes.insert(source, hash);
    }
    if !batch.crashes.is_empty() {
        for crash in &batch.crashes {
            memory.uploaded_crashes.insert(crash.name.clone());
        }
        memory.persist_state(dir).await;
    }

    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn resolve_ingest_endpoint_enforces_https_and_appends_v1_logs() {
        assert_eq!(
            resolve_ingest_endpoint("https://logs.kopuz.moe"),
            Some("https://logs.kopuz.moe/v1/logs".into())
        );
        assert_eq!(
            resolve_ingest_endpoint("https://logs.kopuz.moe/"),
            Some("https://logs.kopuz.moe/v1/logs".into())
        );
        assert_eq!(
            resolve_ingest_endpoint("https://logs.kopuz.moe/custom/ingest"),
            Some("https://logs.kopuz.moe/custom/ingest".into())
        );
        assert_eq!(
            resolve_ingest_endpoint("http://127.0.0.1:8080"),
            Some("http://127.0.0.1:8080/v1/logs".into())
        );
        assert_eq!(resolve_ingest_endpoint("http://logs.kopuz.moe"), None);
        assert_eq!(
            resolve_ingest_endpoint("https://user:pass@logs.kopuz.moe"),
            None
        );
    }

    #[test]
    fn token_is_bound_to_default_or_operator_pinned_url() {
        assert!(token_allowed_for_endpoint(
            "https://logs.kopuz.moe/v1/logs",
            false
        ));
        assert!(!token_allowed_for_endpoint(
            "https://attacker.example/v1/logs",
            false
        ));
        assert!(token_allowed_for_endpoint(
            "https://custom.example/ingest",
            true
        ));
    }

    #[test]
    fn filter_keeps_only_warn_error_and_continuations() {
        let raw = "\
2026-12-22T08:00:00Z  INFO kopuzd: daemon started
2026-12-22T08:00:01Z DEBUG player: buffer filled
2026-12-22T08:00:02Z  WARN server::ytmusic: rate limited
  retrying in 5s
2026-12-22T08:00:03Z  INFO library: scan complete
2026-12-22T08:00:04Z ERROR player::decode: stream failed
  caused by: unexpected eof";
        let kept = filter_error_and_warn_lines(raw);
        assert!(!kept.contains("daemon started"));
        assert!(!kept.contains("buffer filled"));
        assert!(!kept.contains("scan complete"));
        assert!(kept.contains("WARN server::ytmusic: rate limited\n  retrying in 5s"));
        assert!(kept.contains("ERROR player::decode: stream failed\n  caused by: unexpected eof"));
    }

    #[test]
    fn info_only_logs_produce_no_batch() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(utils::logs::DAEMON_LATEST),
            "2026-12-22T08:00:00Z  INFO kopuzd: all good\n",
        )
        .unwrap();
        assert!(build_batch(dir.path(), "s1", &HashMap::new(), &HashSet::new()).is_none());
    }

    #[test]
    fn crash_cap_skips_empty_reports_and_selects_older_valid_ones() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("crash-2026-12-22_01-00-00.txt"),
            "real crash\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("crash-2026-12-22_02-00-00.txt"), "").unwrap();
        std::fs::write(dir.path().join("crash-2026-12-22_03-00-00.txt"), "   \n").unwrap();
        std::fs::write(dir.path().join("crash-2026-12-22_04-00-00.txt"), "").unwrap();

        let (batch, _) =
            build_batch(dir.path(), "s1", &HashMap::new(), &HashSet::new()).expect("batch");
        assert_eq!(batch.crashes.len(), 1);
        assert_eq!(batch.crashes[0].name, "crash-2026-12-22_01-00-00.txt");
    }

    #[test]
    fn oversized_escaped_batch_is_trimmed_within_cap() {
        let big = "\"".repeat(48 * 1024);
        let mut batch = LogBatch {
            schema_version: 1,
            session_id: "s1".into(),
            sent_at: "now".into(),
            version: "1.3.0".into(),
            commit: "abc".into(),
            flavor: "kopuz".into(),
            os: "linux".into(),
            arch: "x86_64".into(),
            logs: vec![
                LogEntry {
                    source: "daemon".into(),
                    content: big.clone(),
                },
                LogEntry {
                    source: "app".into(),
                    content: big.clone(),
                },
            ],
            crashes: vec![
                CrashEntry {
                    name: "crash-1.txt".into(),
                    content: big.clone(),
                },
                CrashEntry {
                    name: "crash-2.txt".into(),
                    content: big.clone(),
                },
                CrashEntry {
                    name: "crash-3.txt".into(),
                    content: big,
                },
            ],
        };
        let mut hashes = HashMap::from([("daemon".into(), [1u8; 32]), ("app".into(), [2u8; 32])]);
        let body = fit_batch_to_cap(&mut batch, &mut hashes, MAX_PAYLOAD_BYTES).unwrap();
        assert!(body.len() <= MAX_PAYLOAD_BYTES);
        assert!(!batch.crashes.is_empty());
    }

    #[tokio::test]
    async fn retained_crash_records_are_not_evicted_while_files_remain_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let mut memory = CollectorMemory::default();
        memory.ensure_loaded(dir.path()).await;
        for i in 0..70 {
            let name = format!("crash-2026-12-22_00-00-{i:02}.txt");
            std::fs::write(dir.path().join(&name), "panic\n").unwrap();
            memory.uploaded_crashes.insert(name);
        }
        memory.persist_state(dir.path()).await;
        let reloaded = load_state(dir.path());
        assert_eq!(reloaded.uploaded_crashes.len(), 70);
    }

    #[tokio::test]
    async fn offline_mode_blocks_public_ip_literal_endpoint() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(utils::logs::DAEMON_LATEST),
            "2026-12-22T10:00:00Z ERROR boom\n",
        )
        .unwrap();
        let client = build_client().unwrap();
        let mut memory = CollectorMemory::default();
        utils::http::set_offline(true);
        let sent = collect_and_send(
            &client,
            None,
            dir.path(),
            "https://1.1.1.1",
            "s1",
            &mut memory,
        )
        .await
        .unwrap();
        utils::http::set_offline(false);
        assert!(!sent, "offline mode must block public IP literal uploads");
    }

    #[tokio::test]
    async fn collector_scrubs_uploads_and_deduplicates_logs_and_crashes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(utils::logs::DAEMON_LATEST),
            "2026-12-22T10:00:00Z  INFO noise that should be dropped\n\
             2026-12-22T10:00:01Z ERROR token=secret123 user alice@example.com on 192.168.1.9\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("crash-2026-12-22_10-00-00.txt"),
            "panic at /home/alice/kopuz Authorization: Bearer xyz789\n",
        )
        .unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = sock.read(&mut chunk).await.unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if let Some(split) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&buf[..split]);
                    let content_len = headers
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            k.eq_ignore_ascii_case("content-length")
                                .then(|| v.trim().parse::<usize>().ok())?
                        })
                        .unwrap_or(0);
                    if buf.len() >= split + 4 + content_len {
                        let body = buf[split + 4..split + 4 + content_len].to_vec();
                        sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                            .await
                            .unwrap();
                        return (headers.into_owned(), body);
                    }
                }
            }
            panic!("incomplete HTTP request");
        });

        let client = build_client().unwrap();
        let mut memory = CollectorMemory::default();
        let url = format!("http://{addr}");

        let sent = collect_and_send(&client, None, dir.path(), &url, "session-1", &mut memory)
            .await
            .unwrap();
        assert!(sent, "first upload should send batch");

        let (headers, body) = server.await.unwrap();
        assert!(headers.starts_with("POST /v1/logs HTTP/1.1"));
        let batch: LogBatch = serde_json::from_slice(&body).unwrap();
        assert_eq!(batch.schema_version, 1);
        assert_eq!(batch.session_id, "session-1");
        assert_eq!(batch.logs.len(), 1);
        assert_eq!(batch.logs[0].source, "daemon");
        assert!(
            !batch.logs[0]
                .content
                .contains("noise that should be dropped")
        );
        assert!(!batch.logs[0].content.contains("secret123"));
        assert!(!batch.logs[0].content.contains("alice@example.com"));
        assert!(!batch.logs[0].content.contains("192.168.1.9"));
        assert_eq!(batch.crashes.len(), 1);
        assert!(!batch.crashes[0].content.contains("xyz789"));
        assert!(!batch.crashes[0].content.contains("alice"));

        // Second call with unchanged files sends nothing (deduplicated).
        let sent_again =
            collect_and_send(&client, None, dir.path(), &url, "session-1", &mut memory)
                .await
                .unwrap();
        assert!(!sent_again, "unchanged logs and uploaded crash should skip");
    }
}
