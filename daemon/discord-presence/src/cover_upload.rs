//! A cover Discord cannot reach on its own -- a local file's embedded picture,
//! or one a Subsonic server serves only to signed
//! requests -- put on a temporary image host, since Discord shows only images
//! a public URL serves.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use crate::cover_art::USER_AGENT;

/// Discord draws the large image at 300 px or less.
const MAX_EDGE: u32 = 512;
const LITTERBOX: &str = "https://litterbox.catbox.moe/resources/internals/api.php";
const UGUU: &str = "https://uguu.se/upload";
const UPLOAD_META_KIND: &str = "discord_uploaded_cover";
/// Litterbox keeps an upload for a day and Uguu for three hours, so one is
/// reused for less than the shorter of the two.
const REUSE_FOR_SECS: u64 = 2 * 60 * 60;

/// The cover's public URL, uploaded now or reused from a recent upload; `None`
/// when the file carries no picture or no host took it.
pub async fn uploaded_cover_url(path: &Path) -> Option<String> {
    uploaded_cover_url_with_server(path, None).await
}

/// Like [`uploaded_cover_url`], uploading to `custom_server` when provided instead
/// of public temporary hosts.
pub async fn uploaded_cover_url_with_server(
    path: &Path,
    custom_server: Option<&str>,
) -> Option<String> {
    let custom = clean_server(custom_server);
    let base_key = cache_key(path)?;
    let key = match custom {
        Some(server) => format!("custom|{server}|{base_key}"),
        None => base_key,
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
    upload_and_remember(&key, jpeg, custom).await
}

/// The public URL of a cover whose bytes the caller already fetched (from a
/// media server, say), uploaded now or reused from a recent upload. `cover_key`
/// names the picture stably -- never a signed URL, whose salt changes per call.
pub async fn uploaded_cover_url_for_bytes(cover_key: &str, bytes: Vec<u8>) -> Option<String> {
    uploaded_cover_url_for_bytes_with_server(cover_key, bytes, None).await
}

/// Like [`uploaded_cover_url_for_bytes`], uploading to `custom_server` when provided.
pub async fn uploaded_cover_url_for_bytes_with_server(
    cover_key: &str,
    bytes: Vec<u8>,
    custom_server: Option<&str>,
) -> Option<String> {
    let custom = clean_server(custom_server);
    let key = match custom {
        Some(server) => format!("remote|custom|{server}|{cover_key}"),
        None => format!("remote|{cover_key}"),
    };
    if let Some(url) = recent_upload(&key).await {
        return Some(url);
    }
    let jpeg = tokio::task::spawn_blocking(move || shrunk_jpeg(&bytes))
        .await
        .ok()??;
    upload_and_remember(&key, jpeg, custom).await
}

fn clean_server(custom_server: Option<&str>) -> Option<&str> {
    custom_server
        .map(str::trim)
        .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
}

async fn upload_and_remember(
    key: &str,
    jpeg: Vec<u8>,
    custom_server: Option<&str>,
) -> Option<String> {
    let url = upload(jpeg, custom_server).await?;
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

async fn upload(jpeg: Vec<u8>, custom_server: Option<&str>) -> Option<String> {
    let client = utils::http::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(20))
        .build()
        .ok()?;
    if let Some(server) = custom_server {
        return match custom_upload(&client, server, jpeg).await {
            Ok(url) => Some(url),
            Err(error) => {
                tracing::warn!(%error, "self-hosted cover server did not take the cover");
                None
            }
        };
    }
    match litterbox(&client, jpeg.clone()).await {
        Ok(url) => return Some(url),
        Err(error) => tracing::debug!(%error, "Litterbox did not take the cover"),
    }
    match uguu(&client, jpeg).await {
        Ok(url) => Some(url),
        Err(error) => {
            tracing::warn!(%error, "no image host took the cover for Discord");
            None
        }
    }
}

async fn custom_upload(
    client: &reqwest::Client,
    endpoint: &str,
    jpeg: Vec<u8>,
) -> Result<String, String> {
    let form = reqwest::multipart::Form::new().part("file", cover_part(jpeg)?);
    let body = client
        .post(endpoint)
        .multipart(form)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| error.without_url().to_string())?
        .text()
        .await
        .map_err(|error| error.to_string())?;
    extract_uploaded_url(body.trim())
}

fn extract_uploaded_url(answer: &str) -> Result<String, String> {
    if let Ok(url) = public_url(answer) {
        return Ok(url);
    }
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(answer) {
        if let Some(url) = json.get("url").and_then(|v| v.as_str()) {
            return public_url(url.trim());
        }
        if let Some(url) = json
            .get("files")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|entry| entry.get("url"))
            .and_then(|v| v.as_str())
        {
            return public_url(url.trim());
        }
    }
    Err(format!(
        "not an image URL: {}",
        answer.chars().take(80).collect::<String>()
    ))
}

fn cover_part(jpeg: Vec<u8>) -> Result<reqwest::multipart::Part, String> {
    reqwest::multipart::Part::bytes(jpeg)
        .file_name("cover.jpg")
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
struct UguuResponse {
    #[serde(default)]
    files: Vec<UguuFile>,
}

#[derive(Deserialize)]
struct UguuFile {
    url: String,
}

async fn uguu(client: &reqwest::Client, jpeg: Vec<u8>) -> Result<String, String> {
    let form = reqwest::multipart::Form::new().part("files[]", cover_part(jpeg)?);
    let response: UguuResponse = client
        .post(UGUU)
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
        .ok_or("Uguu answered with no file")?;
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
        assert_eq!(
            extract_uploaded_url(r#"{"url":"https://covers.example.org/1.jpg"}"#).as_deref(),
            Ok("https://covers.example.org/1.jpg")
        );
        assert_eq!(
            extract_uploaded_url(r#"{"files":[{"url":"https://covers.example.org/2.jpg"}]}"#)
                .as_deref(),
            Ok("https://covers.example.org/2.jpg")
        );
    }
}
