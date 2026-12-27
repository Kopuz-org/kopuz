//! A cover Discord cannot reach on its own -- a local file's embedded picture,
//! folder art, or one a private media server serves only to signed requests --
//! put on a temporary image host, since Discord shows only images a public URL
//! serves.

use std::fmt::Write as _;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::cover_art::USER_AGENT;

const MAX_EDGE: u32 = 512;
const LITTERBOX: &str = "https://litterbox.catbox.moe/resources/internals/api.php";
const POMF_LAIN: &str = "https://pomf.lain.la/upload.php";
const TMPFILES: &str = "https://tmpfiles.org/api/v1/upload";
const UPLOAD_META_KIND: &str = "discord_uploaded_cover";
const REUSE_FOR_SECS: u64 = 45 * 60;
const HOST_COOLDOWN: Duration = Duration::from_secs(15 * 60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(20);

static HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
static HOST_COOLDOWNS: OnceLock<Mutex<HostCooldowns>> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UploadHost {
    Litterbox,
    PomfLain,
    Tmpfiles,
}

impl UploadHost {
    const ALL: [Self; 3] = [Self::Litterbox, Self::PomfLain, Self::Tmpfiles];

    fn index(self) -> usize {
        match self {
            Self::Litterbox => 0,
            Self::PomfLain => 1,
            Self::Tmpfiles => 2,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Litterbox => "Litterbox",
            Self::PomfLain => "pomf.lain.la",
            Self::Tmpfiles => "tmpfiles.org",
        }
    }
}

#[derive(Default)]
struct HostCooldowns {
    failed_at: [Option<Instant>; 3],
}

impl HostCooldowns {
    fn order(&self, now: Instant) -> [UploadHost; 3] {
        let mut hosts = UploadHost::ALL;
        hosts.sort_by_key(|host| self.in_cooldown(*host, now));
        hosts
    }

    fn in_cooldown(&self, host: UploadHost, now: Instant) -> bool {
        self.failed_at[host.index()]
            .is_some_and(|at| now.saturating_duration_since(at) < HOST_COOLDOWN)
    }

    fn mark_failed(&mut self, host: UploadHost, now: Instant) {
        self.failed_at[host.index()] = Some(now);
    }

    fn mark_succeeded(&mut self, host: UploadHost) {
        self.failed_at[host.index()] = None;
    }
}

fn host_cooldowns() -> &'static Mutex<HostCooldowns> {
    HOST_COOLDOWNS.get_or_init(Default::default)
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

fn content_hash(jpeg: &[u8]) -> String {
    let digest = Sha256::digest(jpeg);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

fn content_cache_key(jpeg: &[u8]) -> String {
    format!("sha256|{}", content_hash(jpeg))
}

fn cover_file_name(jpeg: &[u8]) -> String {
    let hash = content_hash(jpeg);
    format!("{}.jpg", &hash[..12])
}

/// The cover's public URL for a local audio file's embedded picture, uploaded
/// now or reused from a recent upload of identical cover bytes; `None` when the
/// file carries no picture or no host took it.
pub async fn uploaded_cover_url(path: &Path) -> Option<String> {
    let owned: PathBuf = path.to_path_buf();
    let jpeg = tokio::task::spawn_blocking(move || {
        shrunk_jpeg(&reader::metadata::embedded_cover_bytes(&owned)?)
    })
    .await
    .ok()??;
    upload_or_reuse_jpeg(jpeg).await
}

/// The cover's public URL for a local image file (e.g. album folder art or a
/// cached Nextcloud cover), uploaded now or reused from a recent upload of
/// identical cover bytes.
pub async fn uploaded_cover_url_from_image_file(path: &Path) -> Option<String> {
    let bytes = tokio::fs::read(path).await.ok()?;
    let jpeg = tokio::task::spawn_blocking(move || shrunk_jpeg(&bytes))
        .await
        .ok()??;
    upload_or_reuse_jpeg(jpeg).await
}

/// The public URL of a cover whose bytes the caller already fetched (from a
/// media server, say), uploaded now or reused from a recent upload of identical
/// cover bytes.
pub async fn uploaded_cover_url_for_bytes(_cover_key: &str, bytes: Vec<u8>) -> Option<String> {
    let jpeg = tokio::task::spawn_blocking(move || shrunk_jpeg(&bytes))
        .await
        .ok()??;
    upload_or_reuse_jpeg(jpeg).await
}

async fn upload_or_reuse_jpeg(jpeg: Vec<u8>) -> Option<String> {
    let key = content_cache_key(&jpeg);
    if let Some(url) = recent_upload(&key).await {
        return Some(url);
    }
    upload_and_remember(&key, jpeg).await
}

async fn upload_and_remember(key: &str, jpeg: Vec<u8>) -> Option<String> {
    let url = upload(jpeg).await?;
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

async fn upload(jpeg: Vec<u8>) -> Option<String> {
    let client = http_client()?;
    let hosts = {
        let guard = host_cooldowns()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.order(Instant::now())
    };
    let mut last_error = None;
    for host in hosts {
        let result = match host {
            UploadHost::Litterbox => litterbox(client, jpeg.clone()).await,
            UploadHost::PomfLain => pomf_lain(client, jpeg.clone()).await,
            UploadHost::Tmpfiles => tmpfiles(client, jpeg.clone()).await,
        };
        match result {
            Ok(url) => {
                let mut guard = host_cooldowns()
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                guard.mark_succeeded(host);
                return Some(url);
            }
            Err(error) => {
                tracing::debug!(host = host.name(), %error, "image host did not take the cover");
                let mut guard = host_cooldowns()
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                guard.mark_failed(host, Instant::now());
                last_error = Some(error);
            }
        }
    }
    if let Some(error) = last_error {
        tracing::warn!(%error, "no image host took the cover for Discord");
    }
    None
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
    fn an_upload_is_reused_only_while_both_hosts_still_keep_it() {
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
    }

    #[test]
    fn content_cache_key_hashes_bytes_deterministically() {
        let a = content_cache_key(b"same-cover-jpeg");
        let b = content_cache_key(b"same-cover-jpeg");
        let c = content_cache_key(b"different-cover-jpeg");
        assert_eq!(a, b);
        assert_ne!(a, c);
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
        let mut cooldowns = HostCooldowns::default();
        let t0 = Instant::now();
        assert_eq!(
            cooldowns.order(t0),
            [
                UploadHost::Litterbox,
                UploadHost::PomfLain,
                UploadHost::Tmpfiles
            ]
        );

        cooldowns.mark_failed(UploadHost::Litterbox, t0);
        assert_eq!(
            cooldowns.order(t0 + Duration::from_secs(60)),
            [
                UploadHost::PomfLain,
                UploadHost::Tmpfiles,
                UploadHost::Litterbox
            ]
        );

        cooldowns.mark_failed(UploadHost::PomfLain, t0 + Duration::from_secs(60));
        assert_eq!(
            cooldowns.order(t0 + Duration::from_secs(120)),
            [
                UploadHost::Tmpfiles,
                UploadHost::Litterbox,
                UploadHost::PomfLain
            ]
        );

        assert_eq!(
            cooldowns.order(t0 + HOST_COOLDOWN),
            [
                UploadHost::Litterbox,
                UploadHost::Tmpfiles,
                UploadHost::PomfLain
            ]
        );

        cooldowns.mark_succeeded(UploadHost::PomfLain);
        assert_eq!(
            cooldowns.order(t0 + HOST_COOLDOWN),
            [
                UploadHost::Litterbox,
                UploadHost::PomfLain,
                UploadHost::Tmpfiles
            ]
        );
    }
}
