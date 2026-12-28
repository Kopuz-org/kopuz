//! On-disk log file management: per-session rotation, retention, crash
//! reports, and the user-facing "export logs" bundle.
//!
//! Lives in `utils` (not `kopuz`) so the settings UI can trigger an export
//! without depending on the binary crate. The tracing *subscriber* still
//! lives in `kopuz::logging`; this module only owns the files it writes to.
//!
//! Layout under `<cache>/logs/`:
//!   - `latest.log`        — the current session (the appender writes here).
//!   - `kopuz-<ts>.log`    — previous sessions, archived on startup so a
//!     restart never erases a crashing run. `<ts>` is UTC
//!     `YYYY-MM-DD_HH-MM-SS`, which sorts alphabetically ==
//!     chronologically.
//!   - `crash-<ts>.txt`    — written only on a panic (message + backtrace +
//!     recent log tail + version/commit/OS).

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

static LOG_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

const LATEST: &str = "latest.log";
const SESSION_PREFIX: &str = "kopuz-";
/// The daemon writes its own pair of names in the same directory: it is a
/// separate process with a separate lifetime, so interleaving both into one
/// file would make either side's history unreadable.
pub const DAEMON_LATEST: &str = "daemon-latest.log";
pub const DAEMON_SESSION_PREFIX: &str = "kopuzd-";
/// The GPUI app's pair, apart from Kopuz Legacy's `latest.log` in the same directory.
pub const APP_LATEST: &str = "app-latest.log";
pub const APP_SESSION_PREFIX: &str = "app-";
const SESSION_SUFFIX: &str = ".log";
const CRASH_PREFIX: &str = "crash-";
/// How many archived session logs to keep before pruning the oldest.
const KEEP_SESSIONS: usize = 10;
/// Bytes of `latest.log` to include as context in a crash report / export.
const TAIL_BYTES: u64 = 64 * 1024;

/// Record the active log directory so [`export_logs`] (called from the UI)
/// and [`write_crash_report`] (called from the panic hook) can find it.
pub fn set_log_dir(dir: PathBuf) {
    if let Ok(mut g) = LOG_DIR.lock() {
        *g = Some(dir);
    }
}

/// The active log directory, if logging has been initialized.
pub fn log_dir() -> Option<PathBuf> {
    LOG_DIR.lock().ok().and_then(|g| g.clone())
}

/// The active log directory, or the default `<cache>/<flavor>/logs` path when unset.
pub fn default_log_dir() -> Option<PathBuf> {
    if let Some(dir) = log_dir() {
        return Some(dir);
    }
    Some(
        directories::BaseDirs::new()?
            .cache_dir()
            .join(config::flavor::Flavor::current().name())
            .join("logs"),
    )
}

/// UTC `YYYY-MM-DD_HH-MM-SS` — filename-safe (no colons) and sorts
/// lexicographically in chronological order.
pub fn timestamp() -> String {
    format_time(SystemTime::now())
}

fn format_time(t: SystemTime) -> String {
    use time::OffsetDateTime;
    use time::macros::format_description;
    let fmt = format_description!("[year]-[month]-[day]_[hour]-[minute]-[second]");
    OffsetDateTime::from(t)
        .format(&fmt)
        .unwrap_or_else(|_| "unknown".to_string())
}

/// Archive the previous session's `latest.log` to a timestamped file, then
/// prune old archives. Call this BEFORE the appender opens a fresh
/// `latest.log`, so the crashing session survives a restart instead of
/// being overwritten.
pub fn rotate_session_log(dir: &Path) {
    rotate_session_log_named(dir, LATEST, SESSION_PREFIX)
}

/// As [`rotate_session_log`], for a caller that owns a different pair of
/// names -- the daemon's, so the two processes never share a file.
pub fn rotate_session_log_named(dir: &Path, latest: &str, prefix: &str) {
    let latest = dir.join(latest);
    if latest.exists() {
        let ts = std::fs::metadata(&latest)
            .and_then(|m| m.modified())
            .map(format_time)
            .unwrap_or_else(|_| timestamp());
        let archive = dir.join(format!("{prefix}{ts}{SESSION_SUFFIX}"));
        let _ = std::fs::rename(&latest, &archive);
    }
    prune_old_sessions(dir, prefix, KEEP_SESSIONS);
}

fn prune_old_sessions(dir: &Path, prefix: &str, keep: usize) {
    let mut sessions: Vec<PathBuf> = match std::fs::read_dir(dir) {
        Ok(rd) => rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(prefix) && n.ends_with(SESSION_SUFFIX))
            })
            .collect(),
        Err(_) => return,
    };
    if sessions.len() <= keep {
        return;
    }
    sessions.sort();
    for old in &sessions[..sessions.len() - keep] {
        let _ = std::fs::remove_file(old);
    }
}

/// Read up to the last `TAIL_BYTES` of a file as a UTF-8 (lossy) string,
/// trimming a partial first line. Used so crash reports/exports carry recent
/// context without copying a potentially large debug log in full.
fn read_tail(path: &Path) -> Option<String> {
    read_tail_max(path, TAIL_BYTES)
}

/// Read up to the last `max_bytes` of a file as a UTF-8 (lossy) string,
/// trimming a partial first line when truncated from the front.
pub fn read_tail_max(path: &Path, max_bytes: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let start = len.saturating_sub(max_bytes);
    f.seek(SeekFrom::Start(start)).ok()?;

    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    let mut buf = String::from_utf8_lossy(&bytes).into_owned();
    if start > 0
        && let Some(nl) = buf.find('\n')
    {
        buf.drain(..=nl);
    }
    Some(buf)
}

/// Read up to `max_bytes` from a file while preserving its beginning (crash header,
/// panic message, location, and top of backtrace) plus the newest trailing bytes when
/// the file exceeds `max_bytes`.
pub fn read_head_and_tail_max(path: &Path, max_bytes: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len <= max_bytes {
        let mut bytes = Vec::with_capacity(len as usize);
        f.read_to_end(&mut bytes).ok()?;
        return Some(String::from_utf8_lossy(&bytes).into_owned());
    }
    const SEP: &str = "\n... [truncated] ...\n";
    if max_bytes == 0 {
        return Some(String::new());
    }
    if max_bytes <= SEP.len() as u64 {
        let limit = max_bytes as usize;
        let mut raw = vec![0u8; limit];
        let n = f.read(&mut raw).ok()?;
        raw.truncate(n);
        let mut text = String::from_utf8_lossy(&raw).into_owned();
        if text.len() > limit {
            let mut end = limit;
            while end > 0 && !text.is_char_boundary(end) {
                end -= 1;
            }
            text.truncate(end);
        }
        return Some(text);
    }
    let budget = max_bytes - SEP.len() as u64;
    let head_bytes = budget / 2;
    let tail_bytes = budget - head_bytes;

    let mut head_raw = vec![0u8; head_bytes as usize];
    let n_head = f.read(&mut head_raw).ok()?;
    head_raw.truncate(n_head);
    let mut head = String::from_utf8_lossy(&head_raw).into_owned();
    if let Some(nl) = head.rfind('\n') {
        head.truncate(nl);
    }

    let tail_start = len.saturating_sub(tail_bytes);
    f.seek(SeekFrom::Start(tail_start)).ok()?;
    let mut tail_raw = Vec::with_capacity(tail_bytes as usize);
    f.read_to_end(&mut tail_raw).ok()?;
    let mut tail = String::from_utf8_lossy(&tail_raw).into_owned();
    if let Some(nl) = tail.find('\n') {
        tail.drain(..=nl);
    }

    Some(format!("{head}{SEP}{tail}"))
}

/// All crash report files in `dir`, sorted oldest to newest.
pub fn list_crashes(dir: &Path) -> Vec<PathBuf> {
    let mut crashes: Vec<PathBuf> = match std::fs::read_dir(dir) {
        Ok(rd) => rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(CRASH_PREFIX) && n.ends_with(".txt"))
            })
            .collect(),
        Err(_) => return Vec::new(),
    };
    crashes.sort();
    crashes
}

/// Write a crash report from the panic hook. Returns the path written.
pub fn write_crash_report(
    dir: &Path,
    message: &str,
    location: &str,
    backtrace: &str,
) -> Option<PathBuf> {
    write_crash_report_named(dir, LATEST, message, location, backtrace)
}

/// As [`write_crash_report`], quoting the tail of `latest` rather than Kopuz Legacy's log.
pub fn write_crash_report_named(
    dir: &Path,
    latest: &str,
    message: &str,
    location: &str,
    backtrace: &str,
) -> Option<PathBuf> {
    let ts = timestamp();
    let path = dir.join(format!("{CRASH_PREFIX}{ts}.txt"));
    let tmp = dir.join(format!(".{CRASH_PREFIX}{ts}-{}.tmp", std::process::id()));
    {
        let mut f = std::fs::File::create(&tmp).ok()?;
        let _ = writeln!(f, "kopuz crash report — {ts} UTC");
        let _ = writeln!(f, "version: {}", crate::build_info::VERSION);
        let _ = writeln!(f, "commit: {}", crate::build_info::COMMIT);
        let _ = writeln!(
            f,
            "os: {} / {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        let _ = writeln!(f, "\npanic: {message}");
        let _ = writeln!(f, "location: {location}");
        let _ = writeln!(f, "\n--- backtrace ---\n{backtrace}");
        if let Some(tail) = read_tail(&dir.join(latest)) {
            let _ = writeln!(f, "\n--- recent log ({latest} tail) ---\n{tail}");
        }
        let _ = f.flush();
    }
    if std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return None;
    }
    Some(path)
}

fn newest_crash(dir: &Path) -> Option<PathBuf> {
    let mut crashes: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(CRASH_PREFIX))
        })
        .collect();
    crashes.sort();
    crashes.pop()
}

/// Reveal the logs directory in the OS file manager so the user can grab
/// `latest.log`, the archived sessions, and any crash reports directly.
/// Fire-and-forget — we don't wait on the spawned file manager.
pub fn open_log_dir() -> io::Result<()> {
    let dir =
        log_dir().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "log dir not set"))?;
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(target_os = "windows")]
    let program = "explorer";
    #[cfg(all(unix, not(target_os = "macos")))]
    let program = "xdg-open";
    std::process::Command::new(program).arg(&dir).spawn()?;
    Ok(())
}

/// Bundle the current session log and the most recent crash report (plus a
/// version/commit/OS header) into a single file at `dest`, for the user to attach to
/// a bug report. Triggered by the settings "Export logs" button.
pub fn export_logs(dest: &Path) -> io::Result<()> {
    export_logs_named(dest, &[LATEST])
}

/// As [`export_logs`], with each of `logs` in turn; one that is missing says so in its place.
pub fn export_logs_named(dest: &Path, logs: &[&str]) -> io::Result<()> {
    let dir =
        log_dir().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "log dir not set"))?;
    write_export(&dir, dest, logs)
}

fn write_export(dir: &Path, dest: &Path, logs: &[&str]) -> io::Result<()> {
    let crash = newest_crash(dir).map(|p| {
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("crash report")
            .to_string();
        (name, std::fs::read_to_string(&p))
    });

    let mut out = std::fs::File::create(dest)?;
    writeln!(out, "=== kopuz log export — {} UTC ===", timestamp())?;
    writeln!(out, "version: {}", crate::build_info::VERSION)?;
    writeln!(out, "commit: {}", crate::build_info::COMMIT)?;
    writeln!(
        out,
        "os: {} / {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    )?;

    for log in logs {
        writeln!(out, "\n=== {log} ===")?;
        match std::fs::read_to_string(dir.join(log)) {
            Ok(s) => out.write_all(s.as_bytes())?,
            Err(e) => writeln!(out, "(unavailable: {e})")?,
        }
    }

    if let Some((name, body)) = crash {
        writeln!(out, "\n=== {name} ===")?;
        if let Ok(s) = body {
            out.write_all(s.as_bytes())?;
        }
    }
    Ok(())
}

/// Redact credentials, tokens, cookies, emails, home directories, and private LAN IPs
/// before optional log collection sends diagnostic text off-device.
pub fn scrub_log_text(input: &str) -> String {
    let home = directories::BaseDirs::new().map(|d| d.home_dir().to_string_lossy().into_owned());
    scrub_log_text_with_home(input, home.as_deref())
}

fn scrub_log_text_with_home(input: &str, home_dir: Option<&str>) -> String {
    let mut out = strip_ansi_escapes(input);
    if let Some(home) = home_dir
        && !home.is_empty()
        && home != "/"
    {
        out = out.replace(home, "<HOME>");
        if home.contains('\\') {
            out = out.replace(&home.replace('\\', "/"), "<HOME>");
        }
    }
    out = scrub_user_paths(&out);
    out = scrub_url_userinfo(&out);
    out = scrub_header_and_bearer_tokens(&out);
    out = scrub_jwts(&out);
    out = scrub_sensitive_kv(&out);
    out = scrub_emails(&out);
    out = scrub_private_ips(&out);
    out = scrub_private_ipv6(&out);
    out
}

fn strip_ansi_escapes(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if ('@'..='~').contains(&next) {
                    break;
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

fn is_path_sep(b: u8) -> bool {
    b == b'/' || b == b'\\'
}

fn is_user_segment_delimiter(ch: char) -> bool {
    ch.is_control()
        || ch.is_whitespace()
        || matches!(
            ch,
            '/' | '\\'
                | '"'
                | '\''
                | '`'
                | '<'
                | '>'
                | '('
                | ')'
                | '['
                | ']'
                | '{'
                | '}'
                | ','
                | ';'
                | ':'
                | '='
        )
}

/// Scan the username path segment immediately following `/home/`, `/Users/`, or `X:\Users\`.
/// Accepts non-ASCII characters (e.g. `C:\Users\李雷\index.json`) and space-separated usernames
/// (e.g. `C:\Users\John Smith\index.json` or `/Users/Jane Doe/Music`) when terminated by a
/// path separator without trailing whitespace.
fn scan_user_segment_end(input: &str, start: usize) -> usize {
    let tail = &input[start..];
    let mut end = start;
    for (idx, ch) in tail.char_indices() {
        if is_user_segment_delimiter(ch) {
            break;
        }
        end = start + idx + ch.len_utf8();
    }
    if end == start {
        return start;
    }

    // Check if the username includes 1..=2 space-separated words directly followed by `/` or `\`.
    if input[end..].starts_with(' ') {
        let mut cursor = end;
        let mut spaces = 0usize;
        while cursor < input.len() && spaces < 2 {
            let Some(rest) = input[cursor..].strip_prefix(' ') else {
                break;
            };
            let mut word_len = 0usize;
            let mut next_ch = None;
            for (idx, ch) in rest.char_indices() {
                if is_user_segment_delimiter(ch) {
                    next_ch = Some(ch);
                    break;
                }
                word_len = idx + ch.len_utf8();
            }
            if word_len == 0 {
                break;
            }
            cursor += 1 + word_len;
            spaces += 1;
            if matches!(next_ch, Some('/' | '\\')) {
                return cursor;
            }
            if next_ch != Some(' ') {
                break;
            }
        }
    }
    end
}

fn scrub_user_paths(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &input[i..];
        let matched_prefix = if rest.starts_with("/home/") {
            Some("/home/")
        } else if rest.starts_with("/Users/") {
            Some("/Users/")
        } else if bytes.len() - i >= 9
            && bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && is_path_sep(bytes[i + 2])
            && bytes[i + 3..i + 8].eq_ignore_ascii_case(b"users")
            && is_path_sep(bytes[i + 8])
        {
            Some(&rest[..9])
        } else {
            None
        };
        if let Some(prefix) = matched_prefix {
            let start = i + prefix.len();
            let end = scan_user_segment_end(input, start);
            if end > start && &input[start..end] != "<USER>" {
                out.push_str(prefix);
                out.push_str("<USER>");
                i = end;
                continue;
            }
        }
        let ch = rest.chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn scrub_url_userinfo(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut pos = 0;
    while let Some(rel) = input[pos..].find("://") {
        let scheme_end = pos + rel + 3;
        out.push_str(&input[pos..scheme_end]);
        let rest = &input[scheme_end..];
        let authority_end = rest
            .find(|c: char| {
                matches!(c, '/' | '?' | '#' | '"' | '\'' | '<' | '>') || c.is_whitespace()
            })
            .unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if let Some(at) = authority.rfind('@') {
            out.push_str("[REDACTED]@");
            out.push_str(&authority[at + 1..]);
        } else {
            out.push_str(authority);
        }
        pos = scheme_end + authority_end;
    }
    out.push_str(&input[pos..]);
    out
}

fn scrub_header_and_bearer_tokens(input: &str) -> String {
    const LINE_HEADERS: &[&str] = &[
        "authorization:",
        "cookie:",
        "set-cookie:",
        "x-api-key:",
        "x-emby-token:",
        "x-mediabrowser-token:",
        "x-kopuz-token:",
    ];
    const INLINE_SCHEMES: &[&str] = &["bearer ", "sapisidhash ", "basic "];

    let mut result = String::with_capacity(input.len());
    for (idx, line) in input.split('\n').enumerate() {
        if idx > 0 {
            result.push('\n');
        }
        let lower = line.to_ascii_lowercase();
        if let Some((start, hdr)) = LINE_HEADERS
            .iter()
            .filter_map(|hdr| lower.find(hdr).map(|pos| (pos, *hdr)))
            .min_by_key(|(pos, _)| *pos)
        {
            let cut = start + hdr.len();
            result.push_str(&line[..cut]);
            result.push_str(" [REDACTED]");
            continue;
        }
        let mut cur = line.to_string();
        for scheme in INLINE_SCHEMES {
            let mut search_from = 0;
            while search_from < cur.len() {
                let low = cur[search_from..].to_ascii_lowercase();
                let Some(rel) = low.find(scheme) else {
                    break;
                };
                let pos = search_from + rel;
                let val_start = pos + scheme.len();
                if pos > 0 && cur.as_bytes()[pos - 1].is_ascii_alphanumeric() {
                    search_from = val_start;
                    continue;
                }
                let mut val_end = val_start;
                let bytes = cur.as_bytes();
                while val_end < bytes.len()
                    && !bytes[val_end].is_ascii_whitespace()
                    && !matches!(bytes[val_end], b'"' | b'\'' | b',' | b';' | b')' | b'}')
                {
                    val_end += 1;
                }
                if val_end == val_start {
                    search_from = val_start;
                    continue;
                }
                if &cur[val_start..val_end] == "[REDACTED]" {
                    search_from = val_end;
                    continue;
                }
                cur.replace_range(val_start..val_end, "[REDACTED]");
                search_from = val_start + "[REDACTED]".len();
            }
        }
        result.push_str(&cur);
    }
    result
}

fn is_b64url(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}

fn scrub_jwts(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if input[i..].starts_with("eyJ")
            && (i == 0 || !is_b64url(bytes[i - 1]))
            && let Some(end) = jwt_end(bytes, i)
        {
            out.push_str("[REDACTED_JWT]");
            i = end;
            continue;
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn jwt_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut pos = start;
    let mut parts = 0usize;
    let mut seg_len = 0usize;
    while pos < bytes.len() {
        let b = bytes[pos];
        if is_b64url(b) {
            seg_len += 1;
            pos += 1;
        } else if b == b'.' && seg_len >= 8 && parts < 2 {
            parts += 1;
            seg_len = 0;
            pos += 1;
        } else {
            break;
        }
    }
    (parts == 2 && seg_len >= 8).then_some(pos)
}

fn is_sensitive_key(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "password"
            | "passwd"
            | "secret"
            | "token"
            | "api_key"
            | "apikey"
            | "access_token"
            | "accesstoken"
            | "refresh_token"
            | "refreshtoken"
            | "auth_token"
            | "authtoken"
            | "id_token"
            | "idtoken"
            | "auth"
            | "authorization"
            | "cookie"
            | "session"
            | "session_id"
            | "sessionid"
            | "recovery_key"
            | "recoverykey"
            | "passphrase"
            | "private_key"
            | "privatekey"
            | "sapisid"
            | "client_secret"
            | "clientsecret"
            | "email"
            | "x-plex-token"
    )
}

/// Subsonic signs a URL with single letters, which mean nothing outside a query string.
pub(crate) fn is_sensitive_query_key(key: &str) -> bool {
    let key = percent_encoding::percent_decode_str(key).decode_utf8_lossy();
    matches!(key.as_ref(), "p" | "t" | "s" | "u") || is_sensitive_key(&key)
}

fn scrub_sensitive_kv(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        // Query-string sensitive keys, including percent-encoded keys and Subsonic's p/t/s/u params.
        if (bytes[i] == b'?' || bytes[i] == b'&') && i + 2 < bytes.len() {
            let key_start = i + 1;
            let mut key_end = key_start;
            while key_end < bytes.len()
                && (bytes[key_end].is_ascii_alphanumeric()
                    || matches!(bytes[key_end], b'_' | b'-' | b'%'))
            {
                key_end += 1;
            }
            if key_end > key_start
                && key_end < bytes.len()
                && bytes[key_end] == b'='
                && is_sensitive_query_key(&input[key_start..key_end])
            {
                let val_start = key_end + 1;
                let mut val_end = val_start;
                while val_end < bytes.len()
                    && !bytes[val_end].is_ascii_whitespace()
                    && !matches!(bytes[val_end], b'&' | b'"' | b'\'' | b'#' | b'<' | b'>')
                {
                    val_end += 1;
                }
                out.push_str(&input[i..=key_end]);
                out.push_str("[REDACTED]");
                i = val_end;
                continue;
            }
        }

        // JSON `"key": "value"` or plain `key=value` / `key="value"`.
        if bytes[i] == b'"' {
            if let Some(close_rel) = input[i + 1..].find('"') {
                let key = &input[i + 1..i + 1 + close_rel];
                let after_key = i + 1 + close_rel + 1;
                if is_sensitive_key(key) && after_key < bytes.len() {
                    let mut p = after_key;
                    while p < bytes.len() && bytes[p].is_ascii_whitespace() {
                        p += 1;
                    }
                    if p < bytes.len() && bytes[p] == b':' {
                        p += 1;
                        while p < bytes.len() && bytes[p].is_ascii_whitespace() {
                            p += 1;
                        }
                        if p < bytes.len() && bytes[p] == b'"' {
                            let val_start = p + 1;
                            let mut val_end = val_start;
                            while val_end < bytes.len() {
                                if bytes[val_end] == b'\\' && val_end + 1 < bytes.len() {
                                    val_end += 2;
                                    continue;
                                }
                                if bytes[val_end] == b'"' {
                                    break;
                                }
                                val_end += 1;
                            }
                            if val_end < bytes.len() && bytes[val_end] == b'"' {
                                out.push_str(&input[i..=p]);
                                out.push_str("[REDACTED]\"");
                                i = val_end + 1;
                                continue;
                            }
                        }
                    }
                }
            }
        } else if (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
            && bytes[i].is_ascii_alphabetic()
        {
            let mut key_end = i;
            while key_end < bytes.len()
                && (bytes[key_end].is_ascii_alphanumeric() || bytes[key_end] == b'_')
            {
                key_end += 1;
            }
            if key_end < bytes.len()
                && bytes[key_end] == b'='
                && is_sensitive_key(&input[i..key_end])
            {
                let val_start = key_end + 1;
                if val_start < bytes.len()
                    && (bytes[val_start] == b'"' || bytes[val_start] == b'\'')
                {
                    let quote = bytes[val_start];
                    let mut val_end = val_start + 1;
                    while val_end < bytes.len() && bytes[val_end] != quote {
                        if bytes[val_end] == b'\\' && val_end + 1 < bytes.len() {
                            val_end += 2;
                            continue;
                        }
                        val_end += 1;
                    }
                    if val_end < bytes.len() {
                        out.push_str(&input[i..=val_start]);
                        out.push_str("[REDACTED]");
                        out.push(quote as char);
                        i = val_end + 1;
                        continue;
                    }
                } else {
                    let mut val_end = val_start;
                    while val_end < bytes.len()
                        && !bytes[val_end].is_ascii_whitespace()
                        && !matches!(bytes[val_end], b',' | b';' | b'&' | b')' | b']' | b'}')
                    {
                        val_end += 1;
                    }
                    out.push_str(&input[i..=key_end]);
                    out.push_str("[REDACTED]");
                    i = val_end;
                    continue;
                }
            }
        }

        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_email_local(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'%' | b'+' | b'-')
}

fn is_email_domain(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'.' || b == b'-'
}

fn scrub_emails(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'@' {
            let mut local_start = out.len();
            let out_bytes = out.as_bytes();
            while local_start > 0 && is_email_local(out_bytes[local_start - 1]) {
                local_start -= 1;
            }
            let mut dom_end = i + 1;
            while dom_end < bytes.len() && is_email_domain(bytes[dom_end]) {
                dom_end += 1;
            }
            while dom_end > i + 1 && bytes[dom_end - 1] == b'.' {
                dom_end -= 1;
            }
            let domain = &input[i + 1..dom_end];
            let local_ok = local_start < out.len() && !out[..local_start].ends_with("[REDACTED]");
            let domain_ok = domain.contains('.')
                && domain.rsplit('.').next().is_some_and(|tld| {
                    tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic())
                });
            if local_ok && domain_ok {
                out.truncate(local_start);
                out.push_str("[REDACTED_EMAIL]");
                i = dom_end;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn scrub_private_ips(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit()
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'.'))
            && let Some((end, octets)) = parse_ipv4_at(bytes, i)
            && is_private_lan_ip(octets)
        {
            out.push_str("[REDACTED_LAN_IP]");
            i = end;
            continue;
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn parse_ipv4_at(bytes: &[u8], start: usize) -> Option<(usize, [u8; 4])> {
    let mut pos = start;
    let mut octets = [0u8; 4];
    for (idx, slot) in octets.iter_mut().enumerate() {
        if idx > 0 {
            if pos >= bytes.len() || bytes[pos] != b'.' {
                return None;
            }
            pos += 1;
        }
        let seg_start = pos;
        let mut val: u16 = 0;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() && pos - seg_start < 3 {
            val = val * 10 + u16::from(bytes[pos] - b'0');
            pos += 1;
        }
        if pos == seg_start || val > 255 {
            return None;
        }
        *slot = val as u8;
    }
    if pos < bytes.len() && (bytes[pos].is_ascii_alphanumeric() || bytes[pos] == b'.') {
        return None;
    }
    Some((pos, octets))
}

fn is_private_lan_ip([a, b, _, _]: [u8; 4]) -> bool {
    a == 10 || (a == 192 && b == 168) || (a == 172 && (16..=31).contains(&b))
}

fn is_ipv6_char(b: u8) -> bool {
    b.is_ascii_hexdigit() || b == b':' || b == b'.'
}

fn is_private_lan_ipv6(addr: std::net::Ipv6Addr) -> bool {
    if addr.is_loopback() {
        return false;
    }
    let first = addr.segments()[0];
    let unique_local = first & 0xfe00 == 0xfc00;
    let link_local = first & 0xffc0 == 0xfe80;
    let mapped_private = addr.to_ipv4_mapped().is_some_and(|v4| {
        let [a, b, _, _] = v4.octets();
        is_private_lan_ip([a, b, 0, 0])
    });
    unique_local || link_local || mapped_private
}

fn scrub_private_ipv6(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'['
            && let Some(close_rel) = input[i + 1..].find(']')
        {
            let inner = &input[i + 1..i + 1 + close_rel];
            let host = inner.split('%').next().unwrap_or(inner);
            if host.contains(':')
                && let Ok(addr) = host.parse::<std::net::Ipv6Addr>()
                && is_private_lan_ipv6(addr)
            {
                out.push_str("[REDACTED_LAN_IP]");
                i += close_rel + 2;
                continue;
            }
        }
        if is_ipv6_char(bytes[i])
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b':'))
        {
            let mut end = i;
            let mut colons = 0usize;
            while end < bytes.len() && is_ipv6_char(bytes[end]) {
                if bytes[end] == b':' {
                    colons += 1;
                }
                end += 1;
            }
            if colons >= 2 {
                let candidate = &input[i..end];
                let mut consumed_end = end;
                // Parse the full candidate first so addresses ending in `::` (e.g. `fd00::`) match intact.
                let mut matched = candidate
                    .parse::<std::net::Ipv6Addr>()
                    .ok()
                    .filter(|a| is_private_lan_ipv6(*a));
                if matched.is_none() {
                    let trimmed = candidate.trim_end_matches(':');
                    consumed_end = i + trimmed.len();
                    matched = trimmed
                        .parse::<std::net::Ipv6Addr>()
                        .ok()
                        .filter(|a| is_private_lan_ipv6(*a));
                    if matched.is_none()
                        && let Some(last_colon) = trimmed.rfind(':')
                    {
                        let maybe_port = &trimmed[last_colon + 1..];
                        if !maybe_port.is_empty() && maybe_port.bytes().all(|b| b.is_ascii_digit())
                        {
                            let without_port = &trimmed[..last_colon];
                            consumed_end = i + without_port.len();
                            matched = without_port
                                .parse::<std::net::Ipv6Addr>()
                                .ok()
                                .filter(|a| is_private_lan_ipv6(*a));
                        }
                    }
                }
                if matched.is_some() {
                    out.push_str("[REDACTED_LAN_IP]");
                    i = consumed_end;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("kopuz-logtest-{}-{name}", std::process::id()))
    }

    #[test]
    fn export_bundles_each_named_log_and_says_which_are_missing() {
        let dir = tmp("export");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(APP_LATEST), "app line\n").unwrap();
        let dest = dir.join("bundle.txt");
        write_export(&dir, &dest, &[APP_LATEST, DAEMON_LATEST]).unwrap();
        let bundle = std::fs::read_to_string(&dest).unwrap();
        assert!(bundle.contains(&format!("=== {APP_LATEST} ===\napp line")));
        assert!(bundle.contains(&format!("=== {DAEMON_LATEST} ===\n(unavailable:")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_tail_small_file_returns_all() {
        let p = tmp("small");
        std::fs::write(&p, b"line1\nline2\nline3\n").unwrap();
        assert_eq!(read_tail(&p).unwrap(), "line1\nline2\nline3\n");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn read_tail_caps_at_64k_and_trims_partial_first_line() {
        let p = tmp("large");

        let mut content = "x".repeat(70_000);
        content.push('\n');
        content.push_str("TAIL LINE");
        std::fs::write(&p, content.as_bytes()).unwrap();
        let out = read_tail(&p).unwrap();
        assert!(
            out.len() <= TAIL_BYTES as usize,
            "tail {} exceeds cap",
            out.len()
        );
        assert_eq!(out, "TAIL LINE", "partial first line should be trimmed");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn read_tail_lossy_when_offset_splits_utf8() {
        let p = tmp("utf8");

        std::fs::write(&p, "€".repeat(25_000).as_bytes()).unwrap();
        assert!(
            read_tail(&p).is_some(),
            "mid-UTF-8 window boundary should not drop the tail"
        );
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn scrub_redacts_secrets_paths_emails_jwts_and_lan_ips() {
        let raw = "\
2026-12-22 INFO loading /home/alice/Music/track.flac and C:\\Users\\Bob\\Downloads\\a.mp3
2026-12-22 WARN url https://alice:hunter2@media.example.org/rest/stream?u=alice&p=enc:deadbeef&t=abc&s=salt123&id=42
2026-12-22 WARN url http://nas:32400/library/parts/7/1/a.flac?X-Plex-Token=plex456&x=1
2026-12-22 WARN Authorization: Bearer super-secret-token-123
2026-12-22 WARN Cookie: SAPISID=xyz; SID=abc
2026-12-22 WARN token=my_secret_value {\"password\":\"p@ss\",\"refresh_token\":\"rt_999\"}
2026-12-22 WARN jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.signaturepart123
2026-12-22 WARN account alice.smith@example.com on 192.168.1.42:8096 and 10.0.0.5 (loopback 127.0.0.1 stays)";

        let scrubbed = scrub_log_text_with_home(raw, Some("/home/alice"));
        assert!(!scrubbed.contains("alice"), "username leaked: {scrubbed}");
        assert!(
            !scrubbed.contains("Bob"),
            "windows username leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("hunter2"),
            "url password leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("deadbeef"),
            "subsonic p param leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("salt123"),
            "subsonic s param leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("plex456"),
            "plex token leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("super-secret-token-123"),
            "bearer leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("SAPISID=xyz"),
            "cookie leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("my_secret_value"),
            "kv token leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("p@ss"),
            "json password leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("rt_999"),
            "json refresh_token leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("signaturepart123"),
            "jwt leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("example.com"),
            "email leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("192.168.1.42"),
            "lan ip leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("10.0.0.5"),
            "10.x lan ip leaked: {scrubbed}"
        );
        assert!(
            scrubbed.contains("id=42"),
            "non-sensitive query param should remain"
        );
        assert!(scrubbed.contains("127.0.0.1"), "loopback ip should remain");
        assert!(scrubbed.contains("<HOME>/Music/track.flac"));
        assert!(scrubbed.contains("[REDACTED_JWT]"));
        assert!(scrubbed.contains("[REDACTED_EMAIL]"));
        assert!(scrubbed.contains("[REDACTED_LAN_IP]"));
    }

    #[test]
    fn scrub_handles_unicode_windows_paths_bearer_loops_ipv6_and_query_punctuation() {
        let raw = "\
2026-12-22 WARN failed C:\\音乐\\index.json
2026-12-22 WARN no Bearer JWT found and Bearer tok1 then Bearer tok2
2026-12-22 WARN https://alice:pa]ss@media.example.org/index.json?authToken=opaque-secret&password=first]second&ok=1
2026-12-22 WARN http://[fd12::1]:8080/index.json fe80::1 fc00::dead:beef ::ffff:192.168.1.5 and ::1 stays";

        let scrubbed = scrub_log_text_with_home(raw, None);
        assert!(scrubbed.contains("C:\\音乐\\index.json"));
        assert!(!scrubbed.contains("pa]ss"), "userinfo leaked: {scrubbed}");
        assert!(
            !scrubbed.contains("opaque-secret"),
            "authToken leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("first]second"),
            "query value leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("second"),
            "tail of query value leaked: {scrubbed}"
        );
        assert!(
            scrubbed.contains("&ok=1"),
            "non-sensitive query param should remain"
        );
        assert!(
            !scrubbed.contains("tok1"),
            "first bearer leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("tok2"),
            "second bearer leaked: {scrubbed}"
        );
        assert!(!scrubbed.contains("fd12::1"), "ULA IPv6 leaked: {scrubbed}");
        assert!(
            !scrubbed.contains("fe80::1"),
            "link-local IPv6 leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("fc00::dead:beef"),
            "fc00 IPv6 leaked: {scrubbed}"
        );
        assert!(
            scrubbed.contains("::1"),
            "IPv6 loopback should remain: {scrubbed}"
        );
    }

    #[test]
    fn scrub_handles_percent_encoded_query_keys_and_trailing_double_colon_ipv6() {
        let raw = "\
2026-12-22 WARN https://registry.example/index.json?%74oken=opaque-secret&%70=subpass&ok=1
2026-12-22 WARN failed connecting to fd00:: and fe80::";

        let scrubbed = scrub_log_text_with_home(raw, None);
        assert!(
            !scrubbed.contains("opaque-secret"),
            "percent-encoded token leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("subpass"),
            "percent-encoded p leaked: {scrubbed}"
        );
        assert!(
            scrubbed.contains("&ok=1"),
            "non-sensitive param should stay: {scrubbed}"
        );
        assert!(!scrubbed.contains("fd00::"), "fd00:: leaked: {scrubbed}");
        assert!(!scrubbed.contains("fe80::"), "fe80:: leaked: {scrubbed}");
    }

    #[test]
    fn read_head_and_tail_preserves_crash_header_and_newest_tail() {
        let p = tmp("head-tail");
        let mut content =
            String::from("kopuz crash report\npanic: boom\nlocation: src/main.rs:42\n");
        content.push_str(&"middle line\n".repeat(4000));
        content.push_str("FINAL TAIL LINE\n");
        std::fs::write(&p, content.as_bytes()).unwrap();

        let out = read_head_and_tail_max(&p, 1024).unwrap();
        assert!(out.len() <= 1024);
        assert!(out.contains("panic: boom"));
        assert!(out.contains("location: src/main.rs:42"));
        assert!(out.contains("FINAL TAIL LINE"));

        let zero = read_head_and_tail_max(&p, 0).unwrap();
        assert!(zero.is_empty());

        let tiny = read_head_and_tail_max(&p, 8).unwrap();
        assert!(tiny.len() <= 8, "tiny exceeded cap: {tiny:?}");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn scrub_redacts_non_ascii_and_spaced_home_usernames() {
        let raw = "\
2026-12-22 WARN C:\\Users\\李雷\\index.json
2026-12-22 WARN C:\\Users\\John Smith\\index.json
2026-12-22 WARN /Users/Jane Doe/Music/a.flac
2026-12-22 WARN /home/müller/.config/kopuz
2026-12-22 WARN failed reading /home/alice while opening /tmp/x";

        let scrubbed = scrub_log_text_with_home(raw, None);
        assert!(scrubbed.contains("C:\\Users\\<USER>\\index.json"));
        assert!(
            !scrubbed.contains("李雷"),
            "non-ASCII user leaked: {scrubbed}"
        );
        assert!(
            !scrubbed.contains("John Smith") && !scrubbed.contains("Smith"),
            "spaced Windows user leaked: {scrubbed}"
        );
        assert!(
            scrubbed.contains("/Users/<USER>/Music/a.flac"),
            "spaced macOS user not redacted: {scrubbed}"
        );
        assert!(
            scrubbed.contains("/home/<USER>/.config/kopuz"),
            "non-ASCII Linux user not redacted: {scrubbed}"
        );
        assert!(
            scrubbed.contains("failed reading /home/<USER> while opening /tmp/x"),
            "prose after home path should stay intact: {scrubbed}"
        );
    }
}
