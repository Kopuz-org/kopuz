//! A cover Discord cannot reach on its own -- a local file's embedded picture,
//! or one a Subsonic server serves only to signed
//! requests -- put on a temporary image host, since Discord shows only images
//! a public URL serves.

use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::cover_art::USER_AGENT;

/// Discord draws the large image at 300 px or less.
const MAX_EDGE: u32 = 512;
const LITTERBOX: &str = "https://litterbox.catbox.moe/resources/internals/api.php";
const POMF_LAIN_LA: &str = "https://pomf.lain.la/upload.php";
const TMPFILES: &str = "https://tmpfiles.org/api/v1/upload";
const UPLOAD_META_KIND: &str = "discord_uploaded_cover";
/// tmpfiles.org keeps uploads for an hour and Litterbox for a day, so reuse
/// stays safely shorter than the shortest-lived built-in host.
const REUSE_FOR_SECS: u64 = 45 * 60;
/// A host that failed is tried last for this long.
const FAILED_HOST_COOLDOWN: Duration = Duration::from_secs(15 * 60);

static FAILED_HOSTS: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UploadHost<'a> {
    Custom(&'a str),
    Litterbox,
    PomfLainLa,
    TmpFiles,
}

impl UploadHost<'_> {
    fn id(&self) -> &str {
        match self {
            Self::Custom(url) => url,
            Self::Litterbox => "litterbox",
            Self::PomfLainLa => "pomf.lain.la",
            Self::TmpFiles => "tmpfiles.org",
        }
    }
}

/// Split one or more custom upload URLs separated by commas or whitespace.
pub fn parse_custom_servers(raw: &str) -> Vec<&str> {
    raw.split(|c: char| c == ',' || c.is_whitespace())
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .collect()
}

fn is_safe_public_http_url(raw: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(raw.trim()) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<std::net::IpAddr>() {
        return !utils::http::local_ip(ip) && !ip.is_unspecified();
    }
    let lower = bare.to_ascii_lowercase();
    lower != "localhost"
        && !lower.ends_with(".localhost")
        && !lower.ends_with(".local")
        && !lower.ends_with(".internal")
}

/// Holds a custom upload site to public addresses, in every lookup and redirect.
struct PublicOnly;

impl utils::http::Reach for PublicOnly {
    fn allows_host(&self, host: &str) -> bool {
        is_safe_public_http_url(&format!("http://{host}/"))
    }

    fn may_be_local(&self, _host: &str) -> bool {
        false
    }
}

/// Validate a comma- or whitespace-separated list of custom upload site URLs.
pub fn validate_custom_servers(raw: &str) -> Result<(), String> {
    for entry in parse_custom_servers(raw) {
        if !is_safe_public_http_url(entry) {
            return Err(format!(
                "custom upload site must be a public http:// or https:// URL: {entry}"
            ));
        }
    }
    Ok(())
}

/// The cover's public URL, uploaded now or reused from a recent upload; `None`
/// when the file carries no picture or no host took it.
pub async fn uploaded_cover_url(path: &Path) -> Option<String> {
    uploaded_cover_url_with_server(path, None).await
}

/// Like [`uploaded_cover_url`], trying any comma- or whitespace-separated
/// `custom_servers` in order before the built-in temporary hosts.
pub async fn uploaded_cover_url_with_server(
    path: &Path,
    custom_servers: Option<&str>,
) -> Option<String> {
    let custom = clean_servers(custom_servers);
    let base_key = cache_key(path)?;
    let key = if custom.is_empty() {
        base_key
    } else {
        format!("custom|{}|{base_key}", custom.join(","))
    };
    if let Some(url) = recent_upload(&key).await {
        return Some(url);
    }
    let owned: PathBuf = path.to_path_buf();
    let jpeg = tokio::task::spawn_blocking(move || {
        shrunk_jpeg(&reader::metadata::embedded_cover_bytes(&owned)?)
    })
    .await
    .ok()??;
    upload_and_remember(&key, jpeg, &custom).await
}

/// The public URL of a cover whose bytes the caller already fetched (from a
/// media server, say), uploaded now or reused from a recent upload. `cover_key`
/// names the picture stably -- never a signed URL, whose salt changes per call.
pub async fn uploaded_cover_url_for_bytes(cover_key: &str, bytes: Vec<u8>) -> Option<String> {
    uploaded_cover_url_for_bytes_with_server(cover_key, bytes, None).await
}

/// Like [`uploaded_cover_url_for_bytes`], trying any comma- or
/// whitespace-separated `custom_servers` in order before the built-in hosts.
pub async fn uploaded_cover_url_for_bytes_with_server(
    cover_key: &str,
    bytes: Vec<u8>,
    custom_servers: Option<&str>,
) -> Option<String> {
    let custom = clean_servers(custom_servers);
    let key = if custom.is_empty() {
        format!("remote|{cover_key}")
    } else {
        format!("remote|custom|{}|{cover_key}", custom.join(","))
    };
    if let Some(url) = recent_upload(&key).await {
        return Some(url);
    }
    let jpeg = tokio::task::spawn_blocking(move || shrunk_jpeg(&bytes))
        .await
        .ok()??;
    upload_and_remember(&key, jpeg, &custom).await
}

fn clean_servers(custom_servers: Option<&str>) -> Vec<&str> {
    custom_servers
        .map(parse_custom_servers)
        .unwrap_or_default()
        .into_iter()
        .filter(|url| is_safe_public_http_url(url))
        .collect()
}

async fn upload_and_remember(key: &str, jpeg: Vec<u8>, custom_servers: &[&str]) -> Option<String> {
    let url = upload(jpeg, custom_servers).await?;
    if let Some(handle) = db::cache::get() {
        let _ = handle
            .meta_put(
                key,
                UPLOAD_META_KIND,
                &format!("{} {url}", (utils::unix_now() as u64)),
            )
            .await;
    }
    Some(url)
}

/// The file and its modification time, so a retagged cover is uploaded again.
fn cache_key(path: &Path) -> Option<String> {
    let modified = std::fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some(format!("{}|{modified}", path.display()))
}

async fn recent_upload(key: &str) -> Option<String> {
    let payload = db::cache::get()?
        .meta_get(key, UPLOAD_META_KIND)
        .await
        .ok()??;
    fresh_upload(&payload, utils::unix_now() as u64)
}

fn fresh_upload(payload: &str, now: u64) -> Option<String> {
    let (at, url) = payload.split_once(' ')?;
    let at: u64 = at.parse().ok()?;
    (now.saturating_sub(at) < REUSE_FOR_SECS).then(|| url.to_string())
}

fn shrunk_jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    let image = image::load_from_memory(bytes).ok()?;
    let image = if image.width() > MAX_EDGE || image.height() > MAX_EDGE {
        image.thumbnail(MAX_EDGE, MAX_EDGE)
    } else {
        image
    };
    let mut jpeg = Vec::new();
    image::DynamicImage::ImageRgb8(image.to_rgb8())
        .write_to(&mut Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
        .ok()?;
    Some(jpeg)
}

/// Stable filename derived from the image bytes. Litterbox rejects uploads
/// named `cover.jpg` with HTTP 412.
fn content_file_name(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("art-{hash:016x}.jpg")
}

fn failed_hosts_map() -> &'static Mutex<HashMap<String, Instant>> {
    FAILED_HOSTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn record_host_result(host_id: &str, ok: bool) {
    let mut guard = failed_hosts_map()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    let now = Instant::now();
    guard.retain(|_, failed_at| now.saturating_duration_since(*failed_at) < FAILED_HOST_COOLDOWN);
    if ok {
        guard.remove(host_id);
    } else {
        guard.insert(host_id.to_string(), now);
    }
}

fn order_hosts<'a>(
    hosts: &[UploadHost<'a>],
    failed: &HashMap<String, Instant>,
    now: Instant,
) -> Vec<UploadHost<'a>> {
    let mut custom_healthy = Vec::new();
    let mut custom_cooling = Vec::new();
    let mut builtin_healthy = Vec::new();
    let mut builtin_cooling = Vec::new();
    for &host in hosts {
        let on_cooldown = failed
            .get(host.id())
            .is_some_and(|at| now.saturating_duration_since(*at) < FAILED_HOST_COOLDOWN);
        match (matches!(host, UploadHost::Custom(_)), on_cooldown) {
            (true, false) => custom_healthy.push(host),
            (true, true) => custom_cooling.push(host),
            (false, false) => builtin_healthy.push(host),
            (false, true) => builtin_cooling.push(host),
        }
    }
    custom_healthy.extend(builtin_healthy);
    custom_healthy.extend(custom_cooling);
    custom_healthy.extend(builtin_cooling);
    custom_healthy
}

async fn upload(jpeg: Vec<u8>, custom_servers: &[&str]) -> Option<String> {
    let client = utils::http::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(20))
        .build()
        .ok()?;

    let custom_client = utils::http::guarded_builder(Some(std::sync::Arc::new(PublicOnly)))
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(20))
        .build()
        .ok()?;

    let mut hosts: Vec<UploadHost<'_>> = custom_servers
        .iter()
        .copied()
        .map(UploadHost::Custom)
        .collect();
    hosts.extend([
        UploadHost::Litterbox,
        UploadHost::PomfLainLa,
        UploadHost::TmpFiles,
    ]);

    let ordered = {
        let guard = failed_hosts_map()
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        order_hosts(&hosts, &guard, Instant::now())
    };

    let mut last_error = None;
    for host in ordered {
        let result = match host {
            UploadHost::Custom(endpoint) => custom_upload(&custom_client, endpoint, &jpeg).await,
            UploadHost::Litterbox => litterbox(&client, &jpeg).await,
            UploadHost::PomfLainLa => pomf_lain_la(&client, &jpeg).await,
            UploadHost::TmpFiles => tmpfiles(&client, &jpeg).await,
        };
        match result {
            Ok(url) => {
                record_host_result(host.id(), true);
                return Some(url);
            }
            Err(error) => {
                record_host_result(host.id(), false);
                tracing::debug!(host = host.id(), %error, "cover upload host did not take the cover");
                last_error = Some(error);
            }
        }
    }

    if let Some(error) = last_error {
        tracing::warn!(%error, "no image host took the cover for Discord");
    }
    None
}

async fn custom_upload(
    client: &reqwest::Client,
    endpoint: &str,
    jpeg: &[u8],
) -> Result<String, String> {
    let resp = post_multipart(client, endpoint, "file", jpeg).await?;
    let status = resp.status();
    let resp = if matches!(status.as_u16(), 400 | 412 | 422) {
        // Self-hosted pomf/uguu/chibisafe clones expect `files[]` instead of `file`.
        post_multipart(client, endpoint, "files[]", jpeg).await?
    } else {
        resp
    };
    let body = resp
        .error_for_status()
        .map_err(|error| error.without_url().to_string())?
        .text()
        .await
        .map_err(|error| error.to_string())?;
    let url = extract_uploaded_url(body.trim())?;
    verify_image_url(client, &url).await?;
    Ok(url)
}

async fn post_multipart(
    client: &reqwest::Client,
    endpoint: &str,
    field: &'static str,
    jpeg: &[u8],
) -> Result<reqwest::Response, String> {
    let form = reqwest::multipart::Form::new().part(field, cover_part(jpeg)?);
    client
        .post(endpoint)
        .multipart(form)
        .send()
        .await
        .map_err(|error| error.without_url().to_string())
}

fn is_image_content_type(content_type: Option<&str>) -> bool {
    content_type
        .map(str::trim)
        .and_then(|value| value.split(';').next())
        .is_some_and(|mime| mime.trim().to_ascii_lowercase().starts_with("image/"))
}

/// Confirm that a URL returned by a custom upload site actually serves an image.
async fn verify_image_url(client: &reqwest::Client, url: &str) -> Result<(), String> {
    if !is_safe_public_http_url(url) {
        return Err("uploaded link is not a public http(s) URL".into());
    }
    let verify_client = utils::http::guarded_builder(Some(std::sync::Arc::new(PublicOnly)))
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 3 {
                return attempt.error("too many redirects");
            }
            if !is_safe_public_http_url(attempt.url().as_str()) {
                return attempt.error("redirect to non-public host refused");
            }
            attempt.follow()
        }))
        .build()
        .unwrap_or_else(|_| client.clone());
    let head = verify_client
        .head(url)
        .send()
        .await
        .map_err(|error| error.without_url().to_string())?;
    // Some hosts refuse HEAD, with whatever status, yet serve the picture.
    let resp = if !head.status().is_success() {
        verify_client
            .get(url)
            .header(reqwest::header::RANGE, "bytes=0-0")
            .send()
            .await
            .map_err(|error| error.without_url().to_string())?
    } else {
        head
    };
    if !resp.status().is_success() {
        return Err(format!("uploaded link returned HTTP {}", resp.status()));
    }
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    if !is_image_content_type(content_type) {
        return Err(format!(
            "uploaded link did not serve an image ({})",
            content_type.unwrap_or("missing content-type")
        ));
    }
    Ok(())
}

fn extract_uploaded_url(answer: &str) -> Result<String, String> {
    // A site behind a TLS proxy may still name its links http://, so the https:// one is tried.
    let link = |raw: &str| {
        let url = tmpfiles_direct_url(raw.trim());
        public_url(&match url.strip_prefix("http://") {
            Some(rest) => format!("https://{rest}"),
            None => url,
        })
    };
    if let Ok(url) = link(answer) {
        return Ok(url);
    }
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(answer) {
        if let Some(url) = json.get("url").and_then(|v| v.as_str()) {
            return link(url);
        }
        if let Some(url) = json
            .get("data")
            .and_then(|data| data.get("url").or_else(|| data.get("link")))
            .and_then(|v| v.as_str())
        {
            return link(url);
        }
        if let Some(url) = json
            .get("files")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|entry| entry.get("url"))
            .and_then(|v| v.as_str())
        {
            return link(url);
        }
    }
    Err(format!(
        "not an image URL: {}",
        answer.chars().take(80).collect::<String>()
    ))
}

/// tmpfiles.org returns a landing page URL (`https://tmpfiles.org/<id>/<name>`);
/// inserting `/dl/` yields the direct image URL Discord can fetch.
fn tmpfiles_direct_url(raw: &str) -> String {
    let rest = raw
        .strip_prefix("https://tmpfiles.org/")
        .or_else(|| raw.strip_prefix("http://tmpfiles.org/"));
    match rest {
        Some(path) if !path.starts_with("dl/") => format!("https://tmpfiles.org/dl/{path}"),
        Some(path) => format!("https://tmpfiles.org/{path}"),
        None => raw.to_string(),
    }
}

fn cover_part(jpeg: &[u8]) -> Result<reqwest::multipart::Part, String> {
    reqwest::multipart::Part::bytes(jpeg.to_vec())
        .file_name(content_file_name(jpeg))
        .mime_str("image/jpeg")
        .map_err(|error| error.to_string())
}

async fn litterbox(client: &reqwest::Client, jpeg: &[u8]) -> Result<String, String> {
    let form = reqwest::multipart::Form::new()
        .text("reqtype", "fileupload")
        .text("time", "24h")
        .part("fileToUpload", cover_part(jpeg)?);
    let body = client
        .post(LITTERBOX)
        .multipart(form)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| error.without_url().to_string())?
        .text()
        .await
        .map_err(|error| error.to_string())?;
    public_url(body.trim())
}

#[derive(Deserialize)]
struct PomfResponse {
    #[serde(default)]
    files: Vec<PomfFile>,
}

#[derive(Deserialize)]
struct PomfFile {
    url: String,
}

async fn pomf_lain_la(client: &reqwest::Client, jpeg: &[u8]) -> Result<String, String> {
    let form = reqwest::multipart::Form::new().part("files[]", cover_part(jpeg)?);
    let response: PomfResponse = client
        .post(POMF_LAIN_LA)
        .multipart(form)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| error.without_url().to_string())?
        .json()
        .await
        .map_err(|error| error.to_string())?;
    let url = response
        .files
        .into_iter()
        .next()
        .map(|file| file.url)
        .ok_or("pomf.lain.la answered with no file")?;
    public_url(url.trim())
}

#[derive(Deserialize)]
struct TmpFilesResponse {
    data: Option<TmpFilesData>,
}

#[derive(Deserialize)]
struct TmpFilesData {
    url: String,
}

async fn tmpfiles(client: &reqwest::Client, jpeg: &[u8]) -> Result<String, String> {
    let form = reqwest::multipart::Form::new().part("file", cover_part(jpeg)?);
    let response: TmpFilesResponse = client
        .post(TMPFILES)
        .multipart(form)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| error.without_url().to_string())?
        .json()
        .await
        .map_err(|error| error.to_string())?;
    let url = response
        .data
        .map(|data| tmpfiles_direct_url(data.url.trim()))
        .ok_or("tmpfiles.org answered with no file")?;
    public_url(&url)
}

/// A host that fails can answer 200 with an error message as the body.
fn public_url(answer: &str) -> Result<String, String> {
    if answer.starts_with("https://") && !answer.contains(char::is_whitespace) {
        Ok(answer.to_string())
    } else {
        Err(format!(
            "not an image URL: {}",
            answer.chars().take(80).collect::<String>()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_upload_is_reused_only_while_all_hosts_still_keep_it() {
        let payload = "1000 https://litter.catbox.moe/abc.jpg";
        assert_eq!(
            fresh_upload(payload, 1000 + 60).as_deref(),
            Some("https://litter.catbox.moe/abc.jpg")
        );
        assert_eq!(fresh_upload(payload, 1000 + REUSE_FOR_SECS), None);
        assert_eq!(fresh_upload("garbage", 1000), None);
    }

    #[test]
    fn cover_filename_is_content_hashed_and_never_cover_jpg() {
        let a = content_file_name(b"first cover bytes");
        let b = content_file_name(b"second cover bytes");
        assert_ne!(a, "cover.jpg");
        assert_ne!(b, "cover.jpg");
        assert_ne!(a, b);
        assert_eq!(a, content_file_name(b"first cover bytes"));
        assert!(a.starts_with("art-"));
        assert!(a.ends_with(".jpg"));
    }

    #[test]
    fn only_a_bare_https_url_counts_as_an_upload() {
        assert!(public_url("https://litter.catbox.moe/abc.jpg").is_ok());
        assert!(public_url("Error: file too big").is_err());
        assert!(public_url("http://plain.example/a.jpg").is_err());
        for scheme in ["http", "https"] {
            let answer = format!(r#"{{"url":"{scheme}://covers.example.org/1.jpg"}}"#);
            assert_eq!(
                extract_uploaded_url(&answer).as_deref(),
                Ok("https://covers.example.org/1.jpg")
            );
        }
        assert_eq!(
            extract_uploaded_url(r#"{"files":[{"url":"https://pomf.lain.la/f/abc.jpg"}]}"#)
                .as_deref(),
            Ok("https://pomf.lain.la/f/abc.jpg")
        );
        assert_eq!(
            extract_uploaded_url(
                r#"{"status":"success","data":{"url":"http://tmpfiles.org/12345/art.jpg"}}"#
            )
            .as_deref(),
            Ok("https://tmpfiles.org/dl/12345/art.jpg")
        );
        assert_eq!(
            extract_uploaded_url(r#"{"data":{"link":"https://i.imgur.com/abc.jpg"}}"#).as_deref(),
            Ok("https://i.imgur.com/abc.jpg")
        );
    }

    #[test]
    fn tmpfiles_urls_rewrite_to_direct_downloads() {
        assert_eq!(
            tmpfiles_direct_url("https://tmpfiles.org/99/art-1.jpg"),
            "https://tmpfiles.org/dl/99/art-1.jpg"
        );
        assert_eq!(
            tmpfiles_direct_url("http://tmpfiles.org/99/art-1.jpg"),
            "https://tmpfiles.org/dl/99/art-1.jpg"
        );
        assert_eq!(
            tmpfiles_direct_url("https://tmpfiles.org/dl/99/art-1.jpg"),
            "https://tmpfiles.org/dl/99/art-1.jpg"
        );
        assert_eq!(
            tmpfiles_direct_url("https://pomf.lain.la/f/art-1.jpg"),
            "https://pomf.lain.la/f/art-1.jpg"
        );
    }

    #[test]
    fn recently_failed_hosts_are_tried_last_for_fifteen_minutes() {
        let now = Instant::now();
        let hosts = [
            UploadHost::Custom("https://custom.example/upload"),
            UploadHost::Litterbox,
            UploadHost::PomfLainLa,
            UploadHost::TmpFiles,
        ];
        let mut failed = HashMap::new();
        failed.insert("litterbox".to_string(), now);
        assert_eq!(
            order_hosts(&hosts, &failed, now),
            vec![
                UploadHost::Custom("https://custom.example/upload"),
                UploadHost::PomfLainLa,
                UploadHost::TmpFiles,
                UploadHost::Litterbox,
            ]
        );
        failed.insert("https://custom.example/upload".to_string(), now);
        assert_eq!(
            order_hosts(&hosts, &failed, now),
            vec![
                UploadHost::PomfLainLa,
                UploadHost::TmpFiles,
                UploadHost::Custom("https://custom.example/upload"),
                UploadHost::Litterbox,
            ]
        );
        let after_cooldown = now + FAILED_HOST_COOLDOWN;
        assert_eq!(order_hosts(&hosts, &failed, after_cooldown), hosts.to_vec());
    }

    #[test]
    fn custom_servers_parse_and_validate_multiple_urls() {
        assert_eq!(
            parse_custom_servers("https://a.example/up, https://b.example/up\nhttps://c.example"),
            vec![
                "https://a.example/up",
                "https://b.example/up",
                "https://c.example",
            ]
        );
        assert!(validate_custom_servers("").is_ok());
        assert!(validate_custom_servers("https://a.example/up, https://b.example/up").is_ok());
        assert!(validate_custom_servers("https://a.example/up, not-a-url").is_err());
        assert!(validate_custom_servers("ftp://files.example/up").is_err());
    }

    #[test]
    fn image_content_type_check_accepts_only_images() {
        assert!(is_image_content_type(Some("image/jpeg")));
        assert!(is_image_content_type(Some("IMAGE/PNG; charset=utf-8")));
        assert!(!is_image_content_type(Some("text/html; charset=utf-8")));
        assert!(!is_image_content_type(Some("application/json")));
        assert!(!is_image_content_type(None));
    }
}
