//! A cover Discord cannot reach on its own -- a local file's embedded picture,
//! folder art, or one a private media server serves only to signed requests --
//! put on a temporary image host, since Discord shows only images a public URL
//! serves.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::cover_art::USER_AGENT;

/// Discord draws the large image at 300 px or less.
const MAX_EDGE: u32 = 512;
const LITTERBOX: &str = "https://litterbox.catbox.moe/resources/internals/api.php";
const POMF_LAIN: &str = "https://pomf.lain.la/upload.php";
const TMPFILES: &str = "https://tmpfiles.org/api/v1/upload";
/// Discord refuses the whole card over a longer image link.
const MAX_LINK_CHARS: usize = 300;
const UPLOAD_META_KIND: &str = "discord_uploaded_cover";
const REUSE_FOR_SECS: u64 = 45 * 60;
const HOST_COOLDOWN: Duration = Duration::from_secs(15 * 60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(20);
const VERIFY_TIMEOUT: Duration = Duration::from_secs(10);

static HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
static CUSTOM_HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
static FAILED_HOSTS: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Mutex::default);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UploadHost<'a> {
    Custom(&'a str),
    Litterbox,
    PomfLain,
    Tmpfiles,
}

impl UploadHost<'_> {
    fn id(&self) -> &str {
        match self {
            Self::Custom(url) => url,
            Self::Litterbox => "Litterbox",
            Self::PomfLain => "pomf.lain.la",
            Self::Tmpfiles => "tmpfiles.org",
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

fn http_client() -> Option<&'static reqwest::Client> {
    if let Some(client) = HTTP_CLIENT.get() {
        return Some(client);
    }
    let client = utils::http::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(UPLOAD_TIMEOUT)
        .build()
        .ok()?;
    Some(HTTP_CLIENT.get_or_init(|| client))
}

fn custom_http_client() -> Option<&'static reqwest::Client> {
    if let Some(client) = CUSTOM_HTTP_CLIENT.get() {
        return Some(client);
    }
    let client = utils::http::guarded_builder(Some(std::sync::Arc::new(PublicOnly)))
        .user_agent(USER_AGENT)
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(UPLOAD_TIMEOUT)
        .build()
        .ok()?;
    Some(CUSTOM_HTTP_CLIENT.get_or_init(|| client))
}

fn content_hash(jpeg: &[u8]) -> String {
    let digest = Sha256::digest(jpeg);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

fn content_cache_key(jpeg: &[u8], custom_servers: &[&str]) -> String {
    let hash = content_hash(jpeg);
    if custom_servers.is_empty() {
        format!("sha256|{hash}")
    } else {
        format!("custom|{}|sha256|{hash}", custom_servers.join(","))
    }
}

fn cover_file_name(jpeg: &[u8]) -> String {
    let hash = content_hash(jpeg);
    format!("{}.jpg", &hash[..12])
}

fn clean_servers(custom_servers: Option<&str>) -> Vec<&str> {
    custom_servers
        .map(parse_custom_servers)
        .unwrap_or_default()
        .into_iter()
        .filter(|url| is_safe_public_http_url(url))
        .collect()
}

/// The cover's public URL for a local audio file's embedded picture, uploaded
/// now or reused from a recent upload of identical cover bytes; `None` when the
/// file carries no picture or no host took it. Any comma- or whitespace-separated
/// `custom_servers` are tried in order before the built-in temporary hosts.
pub async fn uploaded_cover_url(path: &Path, custom_servers: Option<&str>) -> Option<String> {
    let custom = clean_servers(custom_servers);
    let owned: PathBuf = path.to_path_buf();
    let jpeg = tokio::task::spawn_blocking(move || {
        shrunk_jpeg(&reader::metadata::embedded_cover_bytes(&owned)?)
    })
    .await
    .ok()??;
    upload_or_reuse_jpeg(jpeg, &custom).await
}

/// The cover's public URL for a local image file (e.g. album folder art or a
/// cached Nextcloud cover), uploaded now or reused from a recent upload of
/// identical cover bytes.
pub async fn uploaded_cover_url_from_image_file(
    path: &Path,
    custom_servers: Option<&str>,
) -> Option<String> {
    let custom = clean_servers(custom_servers);
    let bytes = tokio::fs::read(path).await.ok()?;
    let jpeg = tokio::task::spawn_blocking(move || shrunk_jpeg(&bytes))
        .await
        .ok()??;
    upload_or_reuse_jpeg(jpeg, &custom).await
}

/// The public URL of a cover whose bytes the caller already fetched (from a
/// media server, say), uploaded now or reused from a recent upload of identical
/// cover bytes.
pub async fn uploaded_cover_url_for_bytes(
    _cover_key: &str,
    bytes: Vec<u8>,
    custom_servers: Option<&str>,
) -> Option<String> {
    let custom = clean_servers(custom_servers);
    let jpeg = tokio::task::spawn_blocking(move || shrunk_jpeg(&bytes))
        .await
        .ok()??;
    upload_or_reuse_jpeg(jpeg, &custom).await
}

async fn upload_or_reuse_jpeg(jpeg: Vec<u8>, custom_servers: &[&str]) -> Option<String> {
    let key = content_cache_key(&jpeg, custom_servers);
    if let Some(url) = recent_upload(&key).await {
        return Some(url);
    }
    upload_and_remember(&key, jpeg, custom_servers).await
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

fn record_host_result(host_id: &str, ok: bool) {
    let mut guard = FAILED_HOSTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = Instant::now();
    guard.retain(|_, failed_at| now.saturating_duration_since(*failed_at) < HOST_COOLDOWN);
    if ok {
        guard.remove(host_id);
    } else {
        guard.insert(host_id.to_string(), now);
    }
}

/// `hosts` in their own order, with those that failed lately last.
fn order_hosts<'a>(
    hosts: &[UploadHost<'a>],
    failed: &HashMap<String, Instant>,
    now: Instant,
) -> Vec<UploadHost<'a>> {
    let mut ordered = hosts.to_vec();
    ordered.sort_by_key(|host| {
        failed
            .get(host.id())
            .is_some_and(|at| now.saturating_duration_since(*at) < HOST_COOLDOWN)
    });
    ordered
}

async fn upload(jpeg: Vec<u8>, custom_servers: &[&str]) -> Option<String> {
    let client = http_client()?;
    let custom_client = if custom_servers.is_empty() {
        None
    } else {
        Some(custom_http_client()?)
    };

    let mut hosts: Vec<UploadHost<'_>> = custom_servers
        .iter()
        .copied()
        .map(UploadHost::Custom)
        .collect();
    hosts.extend([
        UploadHost::Litterbox,
        UploadHost::PomfLain,
        UploadHost::Tmpfiles,
    ]);

    let ordered = {
        let guard = FAILED_HOSTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        order_hosts(&hosts, &guard, Instant::now())
    };

    let mut last_error = None;
    for host in ordered {
        let result = match host {
            UploadHost::Custom(endpoint) => {
                let Some(custom_client) = custom_client else {
                    continue;
                };
                custom_upload(custom_client, endpoint, &jpeg).await
            }
            UploadHost::Litterbox => litterbox(client, jpeg.clone()).await,
            UploadHost::PomfLain => pomf_lain(client, jpeg.clone()).await,
            UploadHost::Tmpfiles => tmpfiles(client, jpeg.clone()).await,
        };
        match result {
            Ok(url) => {
                record_host_result(host.id(), true);
                return Some(url);
            }
            Err(error) => {
                tracing::debug!(host = host.id(), %error, "image host did not take the cover");
                record_host_result(host.id(), false);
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
    let resp = if matches!(resp.status().as_u16(), 400 | 412 | 422) {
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
    let form = reqwest::multipart::Form::new().part(field, cover_part(jpeg.to_vec())?);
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
    let head = client
        .head(url)
        .timeout(VERIFY_TIMEOUT)
        .send()
        .await
        .map_err(|error| error.without_url().to_string())?;
    let resp = if !head.status().is_success() {
        client
            .get(url)
            .timeout(VERIFY_TIMEOUT)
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
    let json = serde_json::from_str::<serde_json::Value>(answer).ok();
    let named = json.as_ref().and_then(|json| {
        ["/url", "/data/url", "/data/link", "/files/0/url"]
            .iter()
            .find_map(|at| json.pointer(at)?.as_str())
    });
    let raw = named.unwrap_or(answer).trim();
    let url = tmpfiles_direct_url(raw).unwrap_or_else(|_| raw.to_string());
    public_url(&match url.strip_prefix("http://") {
        Some(rest) => format!("https://{rest}"),
        None => url,
    })
}

fn cover_part(jpeg: Vec<u8>) -> Result<reqwest::multipart::Part, String> {
    let file_name = cover_file_name(&jpeg);
    reqwest::multipart::Part::bytes(jpeg)
        .file_name(file_name)
        .mime_str("image/jpeg")
        .map_err(|error| error.to_string())
}

async fn litterbox(client: &reqwest::Client, jpeg: Vec<u8>) -> Result<String, String> {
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

fn extract_pomf_url(response: PomfResponse) -> Result<String, String> {
    let url = response
        .files
        .into_iter()
        .next()
        .map(|file| file.url)
        .ok_or("pomf.lain.la answered with no file")?;
    public_url(url.trim())
}

async fn pomf_lain(client: &reqwest::Client, jpeg: Vec<u8>) -> Result<String, String> {
    let form = reqwest::multipart::Form::new().part("files[]", cover_part(jpeg)?);
    let response: PomfResponse = client
        .post(POMF_LAIN)
        .multipart(form)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| error.without_url().to_string())?
        .json()
        .await
        .map_err(|error| error.to_string())?;
    extract_pomf_url(response)
}

#[derive(Deserialize)]
struct TmpfilesResponse {
    #[serde(default)]
    data: Option<TmpfilesData>,
}

#[derive(Deserialize)]
struct TmpfilesData {
    url: String,
}

fn tmpfiles_direct_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let rest = trimmed
        .strip_prefix("https://tmpfiles.org/")
        .or_else(|| trimmed.strip_prefix("http://tmpfiles.org/"))
        .ok_or_else(|| format!("unexpected tmpfiles.org URL: {trimmed}"))?;
    let path = rest.trim_start_matches('/');
    if path.is_empty() || path == "dl" || path == "dl/" {
        return Err(format!("unexpected tmpfiles.org URL: {trimmed}"));
    }
    let direct = if path.starts_with("dl/") {
        format!("https://tmpfiles.org/{path}")
    } else {
        format!("https://tmpfiles.org/dl/{path}")
    };
    public_url(&direct)
}

fn extract_tmpfiles_url(response: TmpfilesResponse) -> Result<String, String> {
    let url = response
        .data
        .map(|data| data.url)
        .ok_or("tmpfiles.org answered with no file")?;
    tmpfiles_direct_url(&url)
}

async fn tmpfiles(client: &reqwest::Client, jpeg: Vec<u8>) -> Result<String, String> {
    let form = reqwest::multipart::Form::new().part("file", cover_part(jpeg)?);
    let response: TmpfilesResponse = client
        .post(TMPFILES)
        .multipart(form)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| error.without_url().to_string())?
        .json()
        .await
        .map_err(|error| error.to_string())?;
    extract_tmpfiles_url(response)
}

/// A host that fails can answer 200 with an error message as the body.
fn public_url(answer: &str) -> Result<String, String> {
    if answer.starts_with("https://")
        && !answer.contains(char::is_whitespace)
        && answer.chars().count() <= MAX_LINK_CHARS
    {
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
    fn only_a_bare_https_url_counts_as_an_upload() {
        assert!(public_url("https://litter.catbox.moe/abc.jpg").is_ok());
        assert!(public_url("Error: file too big").is_err());
        assert!(public_url("http://plain.example/a.jpg").is_err());
        let of_length = |chars: usize| format!("{:a<chars$}", "https://covers.example.org/");
        assert!(public_url(&of_length(MAX_LINK_CHARS)).is_ok());
        assert!(public_url(&of_length(MAX_LINK_CHARS + 1)).is_err());
        for scheme in ["http", "https"] {
            let answer = format!(r#"{{"url":"{scheme}://covers.example.org/1.jpg"}}"#);
            assert_eq!(
                extract_uploaded_url(&answer).as_deref(),
                Ok("https://covers.example.org/1.jpg")
            );
        }
        assert_eq!(
            extract_uploaded_url(r#"{"files":[{"url":"https://covers.example.org/f/abc.jpg"}]}"#)
                .as_deref(),
            Ok("https://covers.example.org/f/abc.jpg")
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
    fn content_cache_key_hashes_bytes_deterministically() {
        let a = content_cache_key(b"same-cover-jpeg", &[]);
        let b = content_cache_key(b"same-cover-jpeg", &[]);
        let c = content_cache_key(b"different-cover-jpeg", &[]);
        let d = content_cache_key(b"same-cover-jpeg", &["https://up.example/upload"]);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_ne!(a, d);
        assert!(a.starts_with("sha256|"));
    }

    #[test]
    fn cover_file_name_is_derived_from_content_and_not_cover_jpg() {
        let name_a = cover_file_name(b"cover-a");
        let name_b = cover_file_name(b"cover-b");
        assert_eq!(name_a, cover_file_name(b"cover-a"));
        assert_ne!(name_a, name_b);
        assert_ne!(name_a, "cover.jpg");
        assert!(name_a.ends_with(".jpg"));
        assert_eq!(name_a.len(), 12 + ".jpg".len());
    }

    #[test]
    fn pomf_and_tmpfiles_responses_extract_direct_https_urls() {
        let pomf_ok = PomfResponse {
            files: vec![PomfFile {
                url: "https://pomf2.lain.la/f/abc123.jpg".to_string(),
            }],
        };
        assert_eq!(
            extract_pomf_url(pomf_ok).as_deref(),
            Ok("https://pomf2.lain.la/f/abc123.jpg")
        );
        assert!(extract_pomf_url(PomfResponse { files: Vec::new() }).is_err());

        assert_eq!(
            tmpfiles_direct_url("http://tmpfiles.org/12345/abcd12345678.jpg").as_deref(),
            Ok("https://tmpfiles.org/dl/12345/abcd12345678.jpg")
        );
        assert_eq!(
            tmpfiles_direct_url("https://tmpfiles.org/12345/abcd12345678.jpg").as_deref(),
            Ok("https://tmpfiles.org/dl/12345/abcd12345678.jpg")
        );
        assert_eq!(
            tmpfiles_direct_url("https://tmpfiles.org/dl/12345/abcd12345678.jpg").as_deref(),
            Ok("https://tmpfiles.org/dl/12345/abcd12345678.jpg")
        );
        assert!(tmpfiles_direct_url("https://tmpfiles.org/").is_err());
        assert!(tmpfiles_direct_url("https://other.example/123/a.jpg").is_err());
        assert!(extract_tmpfiles_url(TmpfilesResponse { data: None }).is_err());
    }

    #[test]
    fn failed_hosts_move_to_the_end_until_cooldown_expires_or_succeeds() {
        let t0 = Instant::now();
        let hosts = [
            UploadHost::Custom("https://custom.example/upload"),
            UploadHost::Litterbox,
            UploadHost::PomfLain,
            UploadHost::Tmpfiles,
        ];
        let mut failed = HashMap::new();
        failed.insert(UploadHost::Litterbox.id().to_string(), t0);
        assert_eq!(
            order_hosts(&hosts, &failed, t0 + Duration::from_secs(60)),
            vec![
                UploadHost::Custom("https://custom.example/upload"),
                UploadHost::PomfLain,
                UploadHost::Tmpfiles,
                UploadHost::Litterbox,
            ]
        );
        failed.insert("https://custom.example/upload".to_string(), t0);
        assert_eq!(
            order_hosts(&hosts, &failed, t0 + Duration::from_secs(60)),
            vec![
                UploadHost::PomfLain,
                UploadHost::Tmpfiles,
                UploadHost::Custom("https://custom.example/upload"),
                UploadHost::Litterbox,
            ]
        );
        assert_eq!(
            order_hosts(&hosts, &failed, t0 + HOST_COOLDOWN),
            hosts.to_vec()
        );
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
        assert!(validate_custom_servers("http://127.0.0.1/up").is_err());
        assert!(validate_custom_servers("http://localhost/up").is_err());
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
