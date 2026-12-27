use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use super::auth;

const LICENSE_SERVER_URL: &str =
    "https://play.itunes.apple.com/WebObjects/MZPlay.woa/wa/acquireWebPlaybackLicense";

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// The only catalog flavour our Widevine CDM can open: `cbcp` flavours use
/// Apple's own `skd://` key delivery, which it can't speak.
const CTR_FLAVOR: &str = "28:ctrp256";

#[derive(Debug)]
pub struct WebPlaybackInfo {
    pub file_url: String,
    pub kid_base64: String,
    pub uri_prefix: String,
    /// Total duration summed from the M3U8 `#EXTINF` tags, when present.
    pub duration: Option<std::time::Duration>,
}

/// What `webPlayback` handed back for a track.
#[derive(Debug)]
pub enum WebPlayback {
    /// Widevine-encrypted fMP4 — needs a licence before a byte can be read.
    Encrypted(WebPlaybackInfo),
    /// A plain file. An uploaded iCloud Music Library track is the user's own
    /// audio, so Apple has no content key for it and there is nothing to unwrap.
    Plain { file_url: String },
}

/// True for the ids iCloud Music Library hands out (`i.`/`l.`/`a.`/`p.` and an
/// alphanumeric tail), as opposed to a numeric catalog Adam ID. Same test
/// MusicKit applies before choosing how to dispatch playback.
fn is_library_id(id: &str) -> bool {
    let mut chars = id.chars();
    if !matches!(chars.next(), Some('a' | 'i' | 'l' | 'p')) || chars.next() != Some('.') {
        return false;
    }
    let tail = &id[2..];
    !tail.is_empty() && tail.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// The `webPlayback` request body.
///
/// A library item is dispatched by its library id; only catalog items have
/// something *salable* to look up, which is why posting a library id as
/// `salableAdamId` came back 200 with an empty `songList` and no error. Apple's
/// client also sends `subscriptionAdamId` here, but that is the catalog id — and
/// if we had one, `resolve_catalog_id` would already have swapped it in and we
/// would be on the salable path instead.
fn web_playback_body(id: &str) -> serde_json::Value {
    if is_library_id(id) {
        serde_json::json!({ "universalLibraryId": id })
    } else {
        serde_json::json!({ "salableAdamId": id })
    }
}

/// The asset to play out of a `songList` entry.
#[derive(Debug)]
enum Asset {
    /// A catalog encode, named by flavour: an M3U8 whose KEY carries the KID.
    Flavored(String),
    /// An uploaded track: a single asset with no flavour at all, pointing
    /// straight at the file the user uploaded.
    Uploaded(String),
}

/// Pick the asset to play, following the three shapes MusicKit distinguishes.
fn select_asset(song: &serde_json::Value) -> Result<Asset, String> {
    if song["hls-playlist-url"]
        .as_str()
        .is_some_and(|url| !url.is_empty())
    {
        return Err("track is served as an HLS playlist, which kopuz can't play yet".to_string());
    }

    let assets = song["assets"].as_array().ok_or("no assets")?;

    if let [only] = assets.as_slice()
        && only["flavor"].as_str().is_none()
        && let Some(url) = only["URL"].as_str().filter(|u| !u.is_empty())
    {
        return Ok(Asset::Uploaded(url.to_string()));
    }

    assets
        .iter()
        .find(|a| a["flavor"].as_str() == Some(CTR_FLAVOR))
        .and_then(|a| a["URL"].as_str())
        .map(|url| Asset::Flavored(url.to_string()))
        .ok_or_else(|| format!("no {CTR_FLAVOR} asset found"))
}

/// Maximum total size retained in `cache_dir/applemusic` before LRU eviction.
const MAX_CACHE_BYTES: u64 = 512 * 1024 * 1024;

/// Maximum M3U8 playlist size we will buffer in memory when probing an asset.
const MAX_M3U8_BYTES: usize = 2 * 1024 * 1024;

/// Calls the Apple Music web playback API and extracts the audio stream info.
pub async fn get_web_playback(
    adam_id: &str,
    bearer_token: &str,
    media_user_token: &str,
) -> Result<WebPlayback, String> {
    let client = utils::http::client();
    let body = web_playback_body(adam_id);

    let mut current_bearer = bearer_token.to_string();
    let mut refreshed_bearer = false;
    let resp = loop {
        let resp = client
            .post("https://play.music.apple.com/WebObjects/MZPlay.woa/wa/webPlayback")
            .header("Content-Type", "application/json")
            .header("Origin", "https://music.apple.com")
            .header("User-Agent", USER_AGENT)
            .header("Referer", "https://music.apple.com/")
            .header("Authorization", format!("Bearer {current_bearer}"))
            .header("x-apple-music-user-token", media_user_token)
            .header("Cookie", format!("media-user-token={media_user_token}"))
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("webPlayback request: {}", e.without_url()))?;

        if resp.status().as_u16() == 401 && !refreshed_bearer {
            refreshed_bearer = true;
            auth::invalidate_bearer_token(&current_bearer);
            if let Ok(fresh) = auth::get_bearer_token().await
                && fresh != current_bearer
            {
                tracing::info!("am.webplayback: refreshed developer JWT after 401; retrying");
                current_bearer = fresh;
                continue;
            }
        }
        break resp;
    };

    let status = resp.status();
    tracing::info!("am.webplayback: HTTP {status}");
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("webPlayback HTTP {status}: {text}"));
    }

    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("parse webPlayback: {}", e.without_url()))?;

    let song_list = json["songList"]
        .as_array()
        .ok_or_else(|| web_playback_error(&json, "no songList in response"))?;

    if song_list.is_empty() {
        return Err(web_playback_error(&json, "empty songList"));
    }

    let song = &song_list[0];

    if let Some(assets) = song["assets"].as_array() {
        for asset in assets {
            tracing::debug!(
                "am.webplayback: asset flavor={} url={}",
                asset["flavor"].as_str().unwrap_or("none"),
                asset["URL"].as_str().unwrap_or("?"),
            );
        }
    }

    match select_asset(song)? {
        Asset::Flavored(url) => {
            tracing::debug!("am.webplayback: {CTR_FLAVOR} asset found, extracting KID");
            let info = read_encrypted_playlist(&client, &url, None)
                .await?
                .ok_or("catalog asset carried no Widevine KEY")?;
            Ok(WebPlayback::Encrypted(info))
        }

        Asset::Uploaded(url) => {
            match probe_uploaded_playlist(&client, &url, media_user_token).await? {
                Some(info) => {
                    tracing::info!("am.webplayback: uploaded asset is encrypted");
                    Ok(WebPlayback::Encrypted(info))
                }
                None => {
                    tracing::info!("am.webplayback: uploaded asset is a plain file");
                    Ok(WebPlayback::Plain { file_url: url })
                }
            }
        }
    }
}

fn web_playback_error(json: &serde_json::Value, fallback: &str) -> String {
    let non_empty = |val: &serde_json::Value| {
        val.as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let failure_type = match &json["failureType"] {
        serde_json::Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    };
    let message = non_empty(&json["customerMessage"])
        .or_else(|| non_empty(&json["dialog"]["explanation"]))
        .or_else(|| non_empty(&json["dialog"]["message"]));

    match (message, failure_type) {
        (Some(msg), Some(code)) => format!("{msg} (failureType {code})"),
        (Some(msg), None) => msg,
        (None, Some(code)) => format!("Apple Music playback refused (failureType {code})"),
        (None, None) => fallback.to_string(),
    }
}

fn url_looks_like_m3u8(url: &str) -> bool {
    let path = url.split('?').next().unwrap_or(url);
    path.rsplit('/')
        .next()
        .is_some_and(|seg| seg.to_ascii_lowercase().ends_with(".m3u8"))
}

fn is_binary_audio_content_type(content_type: &str) -> bool {
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if matches!(
        mime.as_str(),
        "audio/mpegurl"
            | "audio/x-mpegurl"
            | "application/vnd.apple.mpegurl"
            | "application/x-mpegurl"
    ) {
        return false;
    }
    mime.starts_with("audio/") || mime.starts_with("video/") || mime == "application/octet-stream"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum M3u8Prefix {
    Match,
    NoMatch,
    NeedMore,
}

const M3U8_SIG: &[u8] = b"#EXTM3U";
const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];
const MAX_PREFIX_PROBE_BYTES: usize = 64;

fn classify_m3u8_prefix(bytes: &[u8]) -> M3u8Prefix {
    let after_bom = if bytes.starts_with(UTF8_BOM) {
        &bytes[UTF8_BOM.len()..]
    } else if bytes.len() < UTF8_BOM.len() && UTF8_BOM.starts_with(bytes) {
        return M3u8Prefix::NeedMore;
    } else {
        bytes
    };

    let trimmed = after_bom
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map(|i| &after_bom[i..])
        .unwrap_or(&[]);

    if trimmed.starts_with(M3U8_SIG) {
        M3u8Prefix::Match
    } else if M3U8_SIG.starts_with(trimmed) {
        M3u8Prefix::NeedMore
    } else {
        M3u8Prefix::NoMatch
    }
}

fn looks_like_m3u8_prefix(bytes: &[u8]) -> bool {
    classify_m3u8_prefix(bytes) == M3u8Prefix::Match
}

/// Probe an uploaded asset without downloading the entire binary audio file
/// just to discover it isn't an M3U8 playlist.
async fn probe_uploaded_playlist(
    client: &reqwest::Client,
    asset_url: &str,
    media_user_token: &str,
) -> Result<Option<WebPlaybackInfo>, String> {
    if url_looks_like_m3u8(asset_url) {
        return read_encrypted_playlist(client, asset_url, Some(media_user_token)).await;
    }

    let mut resp = client
        .get(asset_url)
        .header("User-Agent", USER_AGENT)
        .header("Range", "bytes=0-63")
        .header("x-apple-music-user-token", media_user_token)
        .header("Cookie", format!("media-user-token={media_user_token}"))
        .send()
        .await
        .map_err(|e| format!("probe uploaded asset: {}", e.without_url()))?;

    let status = resp.status();
    if !status.is_success() {
        return Err(format!("probe uploaded asset HTTP {status}"));
    }

    if let Some(ct) = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        && is_binary_audio_content_type(ct)
    {
        return Ok(None);
    }

    if status == reqwest::StatusCode::PARTIAL_CONTENT {
        let prefix = resp
            .bytes()
            .await
            .map_err(|e| format!("read uploaded asset prefix: {}", e.without_url()))?;
        if !looks_like_m3u8_prefix(&prefix) {
            return Ok(None);
        }
        return read_encrypted_playlist(client, asset_url, Some(media_user_token)).await;
    }

    // Server ignored Range and returned 200 OK: accumulate a bounded prefix
    // across chunks so split `#EXTM3U` signatures or split UTF-8 BOMs are
    // still recognized without buffering full binary audio files.
    let mut buf = Vec::with_capacity(MAX_PREFIX_PROBE_BYTES);
    let matched = loop {
        let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("read uploaded asset header: {}", e.without_url()))?
        else {
            break looks_like_m3u8_prefix(&buf);
        };
        if buf.len().saturating_add(chunk.len()) > MAX_M3U8_BYTES {
            return Err("uploaded M3U8 playlist exceeds size limit".to_string());
        }
        buf.extend_from_slice(&chunk);
        match classify_m3u8_prefix(&buf) {
            M3u8Prefix::Match => break true,
            M3u8Prefix::NoMatch => break false,
            M3u8Prefix::NeedMore if buf.len() >= MAX_PREFIX_PROBE_BYTES => break false,
            M3u8Prefix::NeedMore => continue,
        }
    };
    if !matched {
        return Ok(None);
    }
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("read uploaded M3U8: {}", e.without_url()))?
    {
        if buf.len().saturating_add(chunk.len()) > MAX_M3U8_BYTES {
            return Err("uploaded M3U8 playlist exceeds size limit".to_string());
        }
        buf.extend_from_slice(&chunk);
    }
    parse_encrypted_playlist(asset_url, &buf)
}

/// Read the M3U8 at `asset_url` and pull out the Widevine KID plus the fMP4 its
/// segments map to.
///
/// `Ok(None)` means it simply isn't an encrypted media playlist — an unreadable
/// playlist, or one with no KEY. Only a transport or HTTP error fails.
async fn read_encrypted_playlist(
    client: &reqwest::Client,
    asset_url: &str,
    media_user_token: Option<&str>,
) -> Result<Option<WebPlaybackInfo>, String> {
    let mut req = client.get(asset_url).header("User-Agent", USER_AGENT);
    if let Some(token) = media_user_token {
        req = req
            .header("x-apple-music-user-token", token)
            .header("Cookie", format!("media-user-token={token}"));
    }
    let m3u8_resp = req
        .send()
        .await
        .map_err(|e| format!("fetch M3U8: {}", e.without_url()))?;

    let status = m3u8_resp.status();
    if !status.is_success() {
        return Err(format!("fetch M3U8 HTTP {status}"));
    }

    let m3u8_body = m3u8_resp
        .bytes()
        .await
        .map_err(|e| format!("read M3U8: {}", e.without_url()))?;

    parse_encrypted_playlist(asset_url, &m3u8_body)
}

fn parse_encrypted_playlist(
    asset_url: &str,
    m3u8_body: &[u8],
) -> Result<Option<WebPlaybackInfo>, String> {
    let body = m3u8_body
        .strip_prefix(UTF8_BOM)
        .unwrap_or(m3u8_body)
        .trim_ascii_start();
    let Ok((_, media_playlist)) = m3u8_rs::parse_media_playlist(body) else {
        tracing::debug!("am.webplayback: asset is not a media playlist");
        return Ok(None);
    };

    let key_uri = media_playlist
        .segments
        .first()
        .and_then(|s| s.key.as_ref())
        .and_then(|k| k.uri.as_deref());
    let Some((uri_prefix, kid_base64)) = key_uri.and_then(|uri| uri.split_once(',')) else {
        tracing::debug!("am.webplayback: media playlist carries no KEY");
        return Ok(None);
    };

    tracing::debug!("am.webplayback: uri_prefix = {uri_prefix}, kid = {kid_base64}");

    let base_url = asset_url
        .rsplit_once('/')
        .map(|(base, _)| base)
        .unwrap_or(asset_url);

    let map_uri = media_playlist
        .segments
        .first()
        .and_then(|s| s.map.as_ref())
        .map(|m| m.uri.as_str().trim())
        .filter(|u| !u.is_empty())
        .ok_or("media playlist carries no EXT-X-MAP URI")?;

    let file_url = if map_uri.starts_with("http://") || map_uri.starts_with("https://") {
        map_uri.to_string()
    } else {
        format!("{base_url}/{map_uri}")
    };

    let total_secs: f64 = media_playlist
        .segments
        .iter()
        .map(|s| f64::from(s.duration))
        .filter(|d| d.is_finite() && *d > 0.0)
        .sum();
    let duration = (total_secs > 0.0)
        .then(|| std::time::Duration::try_from_secs_f64(total_secs).ok())
        .flatten();

    Ok(Some(WebPlaybackInfo {
        file_url,
        kid_base64: kid_base64.to_string(),
        uri_prefix: uri_prefix.to_string(),
        duration,
    }))
}

/// Exchange the CDM's challenge for a license and load it back into the CDM.
///
/// Nothing is returned: the content key stays sealed inside the CDM, which is
/// the point of driving the real one rather than a hand-rolled protocol.
/// Send a licence challenge to Apple and return the licence it answers with.
///
/// The same request whichever Widevine produced the challenge: Apple's licence
/// server sees only the opaque blob.
async fn fetch_license(
    license_request: &[u8],
    adam_id: &str,
    key: &CachedKeyInfo,
    bearer_token: &str,
    media_user_token: &str,
) -> Result<Vec<u8>, String> {
    let envelope = serde_json::json!({
        "challenge": STANDARD.encode(license_request),
        "key-system": "com.widevine.alpha",
        "uri": format!("{},{}", key.uri_prefix, key.kid_base64),
        "adamId": adam_id,
        "isLibrary": is_library_id(adam_id),
        "user-initiated": true,
    });

    tracing::debug!(
        "am.license: sending envelope (challenge_b64_len={}, uri={})",
        envelope["challenge"].as_str().unwrap_or("").len(),
        envelope["uri"].as_str().unwrap_or("")
    );
    tracing::debug!(
        "am.license: full envelope: {}",
        serde_json::to_string(&envelope).unwrap_or_default()
    );

    let client = utils::http::client();
    let mut current_bearer = bearer_token.to_string();
    let mut refreshed_bearer = false;
    let resp = loop {
        let resp = client
            .post(LICENSE_SERVER_URL)
            .header("Content-Type", "application/json")
            .header("Origin", "https://music.apple.com")
            .header("User-Agent", USER_AGENT)
            .header("Referer", "https://music.apple.com/")
            .header("Authorization", format!("Bearer {current_bearer}"))
            .header("x-apple-music-user-token", media_user_token)
            .header("Cookie", format!("media-user-token={media_user_token}"))
            .json(&envelope)
            .send()
            .await
            .map_err(|e| format!("license request: {}", e.without_url()))?;

        if resp.status().as_u16() == 401 && !refreshed_bearer {
            refreshed_bearer = true;
            auth::invalidate_bearer_token(&current_bearer);
            if let Ok(fresh) = auth::get_bearer_token().await
                && fresh != current_bearer
            {
                tracing::info!("am.license: refreshed developer JWT after 401; retrying");
                current_bearer = fresh;
                continue;
            }
        }
        break resp;
    };

    let status = resp.status();
    tracing::info!("am.license: HTTP {status}");
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        tracing::warn!("am.license: error body: {text}");
        return Err(format!("license HTTP {status}: {text}"));
    }

    let resp_body = resp
        .text()
        .await
        .map_err(|e| format!("read license body: {}", e.without_url()))?;
    tracing::debug!(
        "am.license: raw response len={} body: {}",
        resp_body.len(),
        super::head(&resp_body, 500)
    );

    let license_json: serde_json::Value = serde_json::from_str(&resp_body).map_err(|e| {
        tracing::warn!("am.license: parse license failed: {e}");
        format!("parse license: {e}")
    })?;

    if let Some(obj) = license_json.as_object() {
        tracing::debug!(
            "am.license: response keys: {:?}",
            obj.keys().collect::<Vec<_>>()
        );
    }

    if let Some(err_code) = license_json["errorCode"].as_i64()
        && err_code != 0
    {
        tracing::warn!(
            "am.license: rejected with errorCode {err_code} for adamId={adam_id} \
             (isLibrary={}), body: {resp_body}",
            is_library_id(adam_id)
        );
        return Err(format!("license error code: {err_code}"));
    }

    let license_b64 = license_json["license"]
        .as_str()
        .ok_or("no license in response")?;

    tracing::debug!("am.license: license b64 len={}", license_b64.len());

    let license_data = STANDARD
        .decode(license_b64)
        .map_err(|e| format!("decode license: {e}"))?;

    tracing::debug!("am.license: license binary len={}", license_data.len());
    Ok(license_data)
}

/// What playback reads for an Apple Music track.
///
/// The fMP4 itself where the CDM hands back decrypted samples, or PCM on
/// Android, where only `MediaCodec` ever sees the cleartext.
pub enum AppleMusicTrack {
    Fmp4(super::progressive::ProgressiveTrack),
    Pcm(super::pcm::PcmTrack),
}

impl AppleMusicTrack {
    pub fn total_size(&self) -> u64 {
        match self {
            Self::Fmp4(track) => track.total_size(),
            Self::Pcm(track) => track.total_size(),
        }
    }

    /// The file extension that tells the decoder what it is reading.
    pub fn extension(&self) -> &'static str {
        match self {
            Self::Fmp4(_) => "m4a",
            Self::Pcm(_) => "wav",
        }
    }
}

impl std::io::Read for AppleMusicTrack {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Fmp4(track) => track.read(out),
            Self::Pcm(track) => track.read(out),
        }
    }
}

impl std::io::Seek for AppleMusicTrack {
    fn seek(&mut self, from: std::io::SeekFrom) -> std::io::Result<u64> {
        match self {
            Self::Fmp4(track) => track.seek(from),
            Self::Pcm(track) => track.seek(from),
        }
    }
}

/// What a licence request names, and who is asking.
struct Licensing<'a> {
    adam_id: &'a str,
    key: &'a CachedKeyInfo,
    key_id: Vec<u8>,
    bearer_token: &'a str,
    media_user_token: &'a str,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    duration: Option<std::time::Duration>,
}

/// Resolve a track to a readable stream.
///
/// Returns as soon as the licence is loaded and the first audio is ready; the
/// rest decrypts behind the returned track, so playback starts on the first
/// fragment instead of waiting out the whole download. On Android, if the init
/// segment omits a usable duration, startup waits for the download to finish so
/// it can count samples and size the WAV header.
pub async fn resolve_and_decrypt(
    adam_id: &str,
    media_user_token: &str,
    storefront: &str,
    language: &str,
    progress: Option<crate::stream::stream_buffer::BufferProgressCallback>,
    complete: Option<crate::stream::stream_buffer::CompleteSink>,
) -> Result<AppleMusicTrack, String> {
    resolve_and_decrypt_inner(
        adam_id,
        media_user_token,
        storefront,
        language,
        progress,
        complete,
        false,
    )
    .await
}

async fn resolve_and_decrypt_inner(
    adam_id: &str,
    media_user_token: &str,
    storefront: &str,
    language: &str,
    progress: Option<crate::stream::stream_buffer::BufferProgressCallback>,
    complete: Option<crate::stream::stream_buffer::CompleteSink>,
    for_download: bool,
) -> Result<AppleMusicTrack, String> {
    const ANDROID_DOWNLOAD_UNSUPPORTED: &str = "this device can't save Apple Music tracks: its DRM decrypts only into the \
         audio decoder, never to a file";
    let hand_over = |bytes: &[u8], complete: Option<crate::stream::stream_buffer::CompleteSink>| {
        if let Some(complete) = complete {
            complete(crate::stream::stream_buffer::Captured {
                bytes: bytes.to_vec(),
                content_type: Some("audio/mp4".into()),
            });
        }
    };
    let bearer_token = auth::get_bearer_token().await?;

    let api = crate::applemusic::AppleMusicApi::new(
        Some(media_user_token.to_string()),
        storefront,
        language,
    );
    let adam_id = api.resolve_catalog_id(adam_id).await?;
    let cache_path = decrypted_cache_path(&adam_id);
    match cache_policy() {
        CachePolicy::Decrypted => {
            if let Ok(cached) = tokio::fs::read(&cache_path).await
                && !cached.is_empty()
            {
                touch_cache_entry_async(&cache_path).await;
                tracing::info!(
                    "am.stream: reusing decrypted {} ({} bytes)",
                    cache_path.display(),
                    cached.len()
                );
                if let Some(p) = &progress {
                    let total = cached.len() as u64;
                    p(0, total, Some(total));
                }
                hand_over(&cached, complete);
                return Ok(AppleMusicTrack::Fmp4(
                    super::progressive::ProgressiveTrack::ready(cached),
                ));
            }
        }
        CachePolicy::Ciphertext => match read_cache_kind_async(&cache_path).await {
            Some(CacheKind::Plain) => {
                if let Ok(cached) = tokio::fs::read(&cache_path).await
                    && !cached.is_empty()
                {
                    touch_cache_entry_async(&cache_path).await;
                    tracing::info!(
                        "am.stream: reusing cached plain upload {} ({} bytes)",
                        cache_path.display(),
                        cached.len()
                    );
                    if let Some(p) = &progress {
                        let total = cached.len() as u64;
                        p(0, total, Some(total));
                    }
                    hand_over(&cached, complete);
                    return Ok(AppleMusicTrack::Fmp4(
                        super::progressive::ProgressiveTrack::ready(cached),
                    ));
                }
            }
            Some(CacheKind::Encrypted(key)) => {
                if let Ok(cached) = tokio::fs::read(&cache_path).await
                    && !cached.is_empty()
                {
                    if for_download && cfg!(target_os = "android") {
                        return Err(ANDROID_DOWNLOAD_UNSUPPORTED.to_string());
                    }
                    touch_cache_entry_async(&cache_path).await;
                    tracing::info!(
                        "am.stream: reusing encrypted {} ({} bytes), licensing it again",
                        cache_path.display(),
                        cached.len()
                    );
                    let key_id = STANDARD
                        .decode(&key.kid_base64)
                        .map_err(|e| format!("decode cached KID: {e}"))?;
                    let (track, sink) =
                        super::progressive::ProgressiveTrack::streaming(cached.len() as u64);
                    sink.push(&cached);
                    sink.finish();
                    let licensing = Licensing {
                        adam_id: &adam_id,
                        key: &key,
                        key_id,
                        bearer_token: &bearer_token,
                        media_user_token,
                        duration: None,
                    };
                    return start_playback(track, licensing, progress, move |decrypted| {
                        hand_over(&decrypted, complete);
                    })
                    .await;
                }
            }
            None => {}
        },
    }

    tracing::info!("am.stream: resolving web playback for adam_id={adam_id}");

    let playback = match get_web_playback(&adam_id, &bearer_token, media_user_token).await? {
        WebPlayback::Encrypted(info) => {
            if for_download && cfg!(target_os = "android") {
                return Err(ANDROID_DOWNLOAD_UNSUPPORTED.to_string());
            }
            info
        }

        WebPlayback::Plain { file_url } => {
            tracing::info!("am.stream: downloading unencrypted library asset from {file_url}");
            let bytes = download_asset(&file_url, media_user_token).await?;
            tracing::info!("am.stream: downloaded {} bytes, no DRM", bytes.len());
            if let Some(p) = &progress {
                let total = bytes.len() as u64;
                p(0, total, Some(total));
            }
            let path_for_cache = cache_path.clone();
            let bytes_for_cache = bytes.clone();
            let mark_plain = cache_policy() == CachePolicy::Ciphertext;
            let _ = tokio::task::spawn_blocking(move || {
                if store_decrypted_blocking(&path_for_cache, &bytes_for_cache)
                    && mark_plain
                    && let Err(e) = write_plain_sidecar(&path_for_cache)
                {
                    tracing::debug!("am.stream: could not write plain cache sidecar ({e})");
                }
            })
            .await;
            hand_over(&bytes, complete);
            return Ok(AppleMusicTrack::Fmp4(
                super::progressive::ProgressiveTrack::ready(bytes),
            ));
        }
    };

    let bearer_token = auth::get_bearer_token().await?;

    let key = CachedKeyInfo {
        uri_prefix: playback.uri_prefix.clone(),
        kid_base64: playback.kid_base64.clone(),
    };
    let key_id = STANDARD
        .decode(&playback.kid_base64)
        .map_err(|e| format!("decode KID: {e}"))?;

    let track = match open_asset_stream(&playback.file_url, media_user_token).await? {
        AssetStream::Sized { response, total } => {
            let (track, sink) = super::progressive::ProgressiveTrack::streaming(total);
            let tee = match cache_policy() {
                CachePolicy::Ciphertext => Some(cache_path.clone()),
                CachePolicy::Decrypted => None,
            };
            tokio::spawn(pump(response, sink, total, tee));
            track
        }

        AssetStream::Unsized { response } => {
            let bytes = read_whole_body(response).await?;
            let total = bytes.len() as u64;
            tracing::info!("am.stream: downloaded {total} bytes (no Content-Length)");
            let (track, sink) = super::progressive::ProgressiveTrack::streaming(total);
            sink.push(&bytes);
            sink.finish();
            track
        }
    };

    let plaintext_cache = (cache_policy() == CachePolicy::Decrypted).then_some(cache_path.clone());
    let licensing = Licensing {
        adam_id: &adam_id,
        key: &key,
        key_id,
        bearer_token: &bearer_token,
        media_user_token,
        duration: playback.duration,
    };
    let track = start_playback(track, licensing, progress, move |decrypted| {
        if let Some(path) = plaintext_cache {
            store_decrypted_blocking(&path, &decrypted);
        }
        hand_over(&decrypted, complete);
    })
    .await?;

    if cache_policy() == CachePolicy::Ciphertext {
        let sidecar_audio = cache_path.clone();
        let _ = tokio::task::spawn_blocking(move || {
            if let Err(e) = write_sidecar(&sidecar_audio, &key) {
                tracing::debug!("am.stream: could not write the cache sidecar ({e})");
            }
        })
        .await;
    }
    Ok(track)
}

/// License `track` with the browser CDM and start decrypting it in place.
///
/// `on_complete` gets the whole decrypted file once the last sample is done.
#[cfg(not(target_os = "android"))]
async fn start_playback(
    track: super::progressive::ProgressiveTrack,
    licensing: Licensing<'_>,
    progress: Option<crate::stream::stream_buffer::BufferProgressCallback>,
    on_complete: impl FnOnce(Vec<u8>) + Send + 'static,
) -> Result<AppleMusicTrack, String> {
    let init_data = super::widevine::build_pssh(&licensing.key_id);
    tracing::debug!(
        "am.stream: pssh box built ({} bytes) for kid={}",
        init_data.len(),
        licensing.key.kid_base64
    );

    let phase = std::time::Instant::now();
    let cdm = super::widevine::Cdm::open_system().await?;
    tracing::info!(
        "am.timing: cdm ready in {:.2}s",
        phase.elapsed().as_secs_f64()
    );
    let phase = std::time::Instant::now();

    let license = cdm.begin_license().await;
    let (license_request, cdm_session) = cdm.challenge(&license, &init_data)?;
    tracing::info!(
        "am.timing: challenge in {:.2}s (includes waiting for the licence lock)",
        phase.elapsed().as_secs_f64()
    );
    let phase = std::time::Instant::now();

    let license_data = fetch_license(
        &license_request,
        licensing.adam_id,
        licensing.key,
        licensing.bearer_token,
        licensing.media_user_token,
    )
    .await?;
    cdm.update(&license, &cdm_session, &license_data)
        .map_err(|e| {
            tracing::warn!("am.license: loading the license failed: {e}");
            e
        })?;
    tracing::info!(
        "am.timing: licence exchanged in {:.2}s",
        phase.elapsed().as_secs_f64()
    );
    drop(license);

    tokio::task::spawn_blocking(move || {
        track.begin_decrypt(cdm, cdm_session, licensing.key_id, progress, on_complete)?;
        Ok(AppleMusicTrack::Fmp4(track))
    })
    .await
    .map_err(|e| format!("decrypt task failed: {e}"))?
}

/// License `track` with `MediaDrm` and start decoding it to PCM.
///
/// `on_complete` is never called: the decrypted AAC never leaves `MediaCodec`,
/// so there is no file to hand over.
#[cfg(target_os = "android")]
async fn start_playback(
    track: super::progressive::ProgressiveTrack,
    licensing: Licensing<'_>,
    progress: Option<crate::stream::stream_buffer::BufferProgressCallback>,
    _on_complete: impl FnOnce(Vec<u8>) + Send + 'static,
) -> Result<AppleMusicTrack, String> {
    use super::widevine::android::{ChallengeOutcome, DrmSession, MediaCodecAac};

    let joined = |e: tokio::task::JoinError| format!("MediaDrm task: {e}");
    let init_data = super::widevine::build_pssh(&licensing.key_id);

    let phase = std::time::Instant::now();
    const PROVISIONING_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
    let (drm, challenge) = {
        let mut last_err = None;
        let mut ready = None;
        for force_l3 in [true, false] {
            let attempt = async {
                let mut provisioned = false;
                loop {
                    let pssh = init_data.clone();
                    let outcome = tokio::task::spawn_blocking(move || {
                        DrmSession::open_and_challenge_with_level(&pssh, force_l3)
                    })
                    .await
                    .map_err(joined)??;
                    match outcome {
                        ChallengeOutcome::Ready { drm, challenge } => {
                            return Ok((drm, challenge));
                        }
                        ChallengeOutcome::NeedsProvisioning(req) => {
                            if provisioned {
                                return Err(
                                    "MediaDrm still requires provisioning after provisioning succeeded"
                                        .to_string(),
                                );
                            }
                            tracing::info!(
                                force_l3,
                                "am.mediadrm: provisioning Widevine device certificate"
                            );
                            let signed = String::from_utf8(req.request.clone()).map_err(|_| {
                                "MediaDrm provisioning request was not valid UTF-8".to_string()
                            })?;
                            let sep = if req.server_url.contains('?') {
                                '&'
                            } else {
                                '?'
                            };
                            let url = format!("{}{sep}signedRequest={signed}", req.server_url);
                            let body = tokio::time::timeout(PROVISIONING_TIMEOUT, async {
                                let resp = utils::http::client()
                                    .post(&url)
                                    .header("Content-Type", "application/json")
                                    .send()
                                    .await
                                    .map_err(|e| {
                                        format!("MediaDrm provisioning HTTP: {}", e.without_url())
                                    })?;
                                if !resp.status().is_success() {
                                    return Err(format!(
                                        "MediaDrm provisioning server returned HTTP {}",
                                        resp.status()
                                    ));
                                }
                                resp.bytes()
                                    .await
                                    .map_err(|e| format!("MediaDrm provisioning body: {e}"))
                            })
                            .await
                            .map_err(|_| {
                                format!(
                                    "MediaDrm provisioning timed out after {}s",
                                    PROVISIONING_TIMEOUT.as_secs()
                                )
                            })??;
                            tokio::task::spawn_blocking(move || req.complete(&body))
                                .await
                                .map_err(joined)??;
                            provisioned = true;
                        }
                    }
                }
            }
            .await;
            match attempt {
                Ok(pair) => {
                    ready = Some(pair);
                    break;
                }
                Err(err) if force_l3 => {
                    tracing::warn!(
                        error = %err,
                        "am.mediadrm: L3 session/provisioning failed, retrying with device default security level"
                    );
                    last_err = Some(err);
                }
                Err(err) => return Err(err),
            }
        }
        match ready {
            Some(pair) => pair,
            None => return Err(last_err.unwrap_or_else(|| "MediaDrm challenge failed".into())),
        }
    };
    tracing::info!(
        "am.timing: MediaDrm challenge in {:.2}s",
        phase.elapsed().as_secs_f64()
    );

    let license_data = fetch_license(
        &challenge,
        licensing.adam_id,
        licensing.key,
        licensing.bearer_token,
        licensing.media_user_token,
    )
    .await?;
    let key_id = licensing.key_id;
    let known_duration = licensing.duration;
    let pcm = tokio::task::spawn_blocking(move || {
        drm.provide_key_response(&license_data).map_err(|e| {
            tracing::warn!("am.license: MediaDrm rejected the licence: {e}");
            e
        })?;
        tracing::info!(
            "am.timing: licence loaded in {:.2}s",
            phase.elapsed().as_secs_f64()
        );

        let init = track.init_segment()?;
        let config =
            super::cenc::audio_config(&init).ok_or("the init segment has no AAC configuration")?;
        let duration = match super::cenc::track_duration(&init).or(known_duration) {
            Some(duration) => duration,
            None => {
                // Without a usable duration in the init segment or playlist, wait
                // for the download to finish so we can count samples and size the WAV.
                let samples = track.sample_count()? as u64;
                std::time::Duration::from_secs_f64(
                    (samples * super::pcm::AAC_FRAME_SAMPLES) as f64
                        / f64::from(config.sample_rate.max(1)),
                )
            }
        };
        let decoder = MediaCodecAac::new(drm, &key_id, &config)?;
        super::pcm::PcmTrack::start(track, decoder, config.sample_rate, duration, progress)
    })
    .await
    .map_err(joined)??;
    Ok(AppleMusicTrack::Pcm(pcm))
}

/// The whole track, decrypted, for storing offline.
///
/// Same pipeline as playback: there is no separate download endpoint, and the
/// asset is encrypted either way, so a plain HTTP GET would only ever yield
/// ciphertext. The difference is pacing: playback decrypts just ahead of the
/// listener, this asks for all of it at once.
///
/// The result is a self-contained MP4 (`enca` relabelled back to `mp4a`), so it
/// needs no further processing to be playable by anything else. A track already
/// in the decrypted cache costs nothing but the read.
pub async fn download_decrypted(
    adam_id: &str,
    media_user_token: &str,
    storefront: &str,
    language: &str,
    progress: Option<crate::stream::stream_buffer::BufferProgressCallback>,
) -> Result<Vec<u8>, String> {
    let track = resolve_and_decrypt_inner(
        adam_id,
        media_user_token,
        storefront,
        language,
        progress,
        None,
        true,
    )
    .await
    .map_err(|e| format!("resolve for download: {e}"))?;

    let AppleMusicTrack::Fmp4(track) = track else {
        return Err(
            "this device can't save Apple Music tracks: its DRM decrypts only into the \
             audio decoder, never to a file"
                .to_string(),
        );
    };
    tokio::task::spawn_blocking(move || {
        track.request_all();
        track.wait_until_decrypted()
    })
    .await
    .map_err(|e| format!("download task: {e}"))?
}

/// A response body being handed to the track, and how long it is.
enum AssetStream {
    Sized {
        response: reqwest::Response,
        total: u64,
    },
    Unsized {
        response: reqwest::Response,
    },
}

/// Start the asset request and read its headers.
///
/// Carries the user token: library assets are the user's own files and are served
/// only to them.
async fn open_asset_stream(url: &str, media_user_token: &str) -> Result<AssetStream, String> {
    tracing::info!("am.stream: downloading encrypted fMP4 from {url}");
    let resp = utils::http::client()
        .get(url)
        .header("User-Agent", USER_AGENT)
        .header("x-apple-music-user-token", media_user_token)
        .header("Cookie", format!("media-user-token={media_user_token}"))
        .send()
        .await
        .map_err(|e| format!("download asset: {}", e.without_url()))?;

    let status = resp.status();
    if !status.is_success() {
        return Err(format!("download asset HTTP {status}"));
    }
    match resp.content_length() {
        Some(total) if total > 0 => Ok(AssetStream::Sized {
            response: resp,
            total,
        }),
        _ => Ok(AssetStream::Unsized { response: resp }),
    }
}

/// Feed the body into the track as it arrives, optionally teeing it to disk.
///
/// The tee has to happen here rather than at the end: decryption writes over the
/// same buffer in place, so by the time a track finishes there is no ciphertext
/// left to save.
async fn pump(
    mut response: reqwest::Response,
    sink: super::progressive::ChunkSink,
    total: u64,
    tee: Option<std::path::PathBuf>,
) {
    let started = std::time::Instant::now();
    let mut got = 0u64;

    let staging = tee.as_ref().map(|p| p.with_extension("part"));
    let mut file = match &staging {
        Some(path) => {
            if let Some(dir) = path.parent()
                && let Err(e) = tokio::fs::create_dir_all(dir).await
            {
                tracing::debug!("am.stream: ciphertext cache dir {}: {e}", dir.display());
            }
            match tokio::fs::File::create(path).await {
                Ok(f) => Some(f),
                Err(e) => {
                    tracing::debug!("am.stream: no ciphertext cache ({e})");
                    None
                }
            }
        }
        None => None,
    };

    loop {
        if sink.is_cancelled() {
            drop(file);
            if let Some(path) = &staging {
                let _ = tokio::fs::remove_file(path).await;
            }
            return;
        }
        match response.chunk().await {
            Ok(Some(chunk)) => {
                got += chunk.len() as u64;
                sink.push(&chunk);
                if let Some(f) = &mut file {
                    use tokio::io::AsyncWriteExt;
                    if let Err(e) = f.write_all(&chunk).await {
                        tracing::debug!("am.stream: ciphertext cache write failed ({e})");
                        file = None;
                    }
                }
            }
            Ok(None) => break,
            Err(e) => {
                sink.fail(format!("download asset: {e}"));
                if let Some(path) = &staging {
                    let _ = tokio::fs::remove_file(path).await;
                }
                return;
            }
        }
    }

    if got < total {
        sink.fail(format!("asset truncated: {got}/{total} bytes"));
        if let Some(path) = &staging {
            let _ = tokio::fs::remove_file(path).await;
        }
        return;
    }

    sink.finish();
    tracing::info!(
        "am.stream: downloaded {got}/{total} bytes in {:.2}s",
        started.elapsed().as_secs_f64()
    );

    if let (Some(mut f), Some(staging), Some(final_path)) = (file, staging, tee) {
        use tokio::io::AsyncWriteExt;
        let _ = f.flush().await;
        drop(f);
        if let Err(e) = tokio::fs::rename(&staging, &final_path).await {
            tracing::debug!("am.stream: ciphertext cache publish failed ({e})");
            let _ = tokio::fs::remove_file(&staging).await;
        } else if let Some(dir) = final_path.parent().map(std::path::Path::to_path_buf) {
            let protect = final_path;
            let _ = tokio::task::spawn_blocking(move || {
                enforce_cache_limit(&dir, MAX_CACHE_BYTES, Some(&protect));
            })
            .await;
        }
    }
}

async fn read_whole_body(response: reqwest::Response) -> Result<Vec<u8>, String> {
    response
        .bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|e| format!("read asset bytes: {}", e.without_url()))
}

/// Download a track asset. Carries the user token: library assets are the
/// user's own files and are served only to them.
async fn download_asset(url: &str, media_user_token: &str) -> Result<Vec<u8>, String> {
    let client = utils::http::client();
    let resp = client
        .get(url)
        .header("User-Agent", USER_AGENT)
        .header("x-apple-music-user-token", media_user_token)
        .header("Cookie", format!("media-user-token={media_user_token}"))
        .send()
        .await
        .map_err(|e| format!("download asset: {}", e.without_url()))?;

    let status = resp.status();
    if !status.is_success() {
        return Err(format!("download asset HTTP {status}"));
    }

    resp.bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|e| format!("read asset bytes: {}", e.without_url()))
}

/// What the on-disk cache holds for a DRM-protected track.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CachePolicy {
    /// Plaintext, so a replay needs neither the network nor a licence — and
    /// plays with no connection at all.
    Decrypted,
    /// Ciphertext plus a sidecar. A replay still needs a licence, but plaintext
    /// never reaches the disk. The only shape available on Android, where
    /// Widevine decrypts inside `MediaCodec` and we never hold the cleartext.
    Ciphertext,
}

/// Ciphertext at rest on Android, plaintext elsewhere.
///
/// Deliberately a value rather than `cfg` blocks around the logic: both paths
/// compile everywhere, so the Android one can be exercised by tests on a desktop
/// where the Android target can't even be built.
pub const fn cache_policy() -> CachePolicy {
    if cfg!(target_os = "android") {
        CachePolicy::Ciphertext
    } else {
        CachePolicy::Decrypted
    }
}

/// What a licence request needs, kept beside a ciphertext cache entry.
///
/// Without it a replay would have to re-resolve web playback and re-fetch the
/// M3U8 purely to learn the key id and key URI — about 0.8s — which would leave
/// a cache hit barely faster than a cold start. With it, a hit costs the licence
/// round trip and the prebuffer, and nothing else.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CachedKeyInfo {
    pub uri_prefix: String,
    pub kid_base64: String,
}

/// What a cached file under [`CachePolicy::Ciphertext`] holds.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CacheKind {
    Encrypted(CachedKeyInfo),
    Plain,
}

/// The sidecar sits beside the audio, sharing its stem.
fn sidecar_path(audio: &std::path::Path) -> std::path::PathBuf {
    audio.with_extension("json")
}

fn write_sidecar(audio: &std::path::Path, info: &CachedKeyInfo) -> std::io::Result<()> {
    let path = sidecar_path(audio);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec(info).map_err(std::io::Error::other)?;
    std::fs::write(path, json)
}

fn write_plain_sidecar(audio: &std::path::Path) -> std::io::Result<()> {
    let path = sidecar_path(audio);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, br#"{"plain":true}"#)
}

fn parse_cache_kind(raw: &[u8]) -> Option<CacheKind> {
    let val: serde_json::Value = serde_json::from_slice(raw).ok()?;
    if val.get("plain").and_then(|v| v.as_bool()) == Some(true) {
        return Some(CacheKind::Plain);
    }
    let info: CachedKeyInfo = serde_json::from_value(val).ok()?;
    (!info.kid_base64.is_empty() && !info.uri_prefix.is_empty())
        .then_some(CacheKind::Encrypted(info))
}

async fn read_cache_kind_async(audio: &std::path::Path) -> Option<CacheKind> {
    let raw = tokio::fs::read(sidecar_path(audio)).await.ok()?;
    parse_cache_kind(&raw)
}

/// Read the sidecar for `audio`, if there is a usable encrypted one.
#[cfg(test)]
fn read_sidecar(audio: &std::path::Path) -> Option<CachedKeyInfo> {
    let raw = std::fs::read(sidecar_path(audio)).ok()?;
    match parse_cache_kind(&raw)? {
        CacheKind::Encrypted(info) => Some(info),
        CacheKind::Plain => None,
    }
}

fn touch_cache_entry(path: &std::path::Path) {
    if let Ok(file) = std::fs::OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(std::time::SystemTime::now());
    }
}

async fn touch_cache_entry_async(path: &std::path::Path) {
    let path = path.to_path_buf();
    let _ = tokio::task::spawn_blocking(move || touch_cache_entry(&path)).await;
}

/// Evict the least-recently-used `.m4a` entries (plus their `.json` sidecars)
/// from `dir` until total cached bytes are within `max_bytes`.
fn enforce_cache_limit(dir: &std::path::Path, max_bytes: u64, protect: Option<&std::path::Path>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut tracks: Vec<(std::path::PathBuf, u64, std::time::SystemTime)> = Vec::new();
    let mut total_bytes = 0u64;

    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("m4a") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let sidecar_size = std::fs::metadata(sidecar_path(&path))
            .map(|m| m.len())
            .unwrap_or(0);
        let size = meta.len().saturating_add(sidecar_size);
        let modified = meta.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        total_bytes = total_bytes.saturating_add(size);
        tracks.push((path, size, modified));
    }

    if total_bytes <= max_bytes {
        return;
    }

    tracks.sort_by_key(|(_, _, modified)| *modified);
    for (path, size, _) in tracks {
        if total_bytes <= max_bytes {
            break;
        }
        if protect.is_some_and(|p| p == path.as_path()) {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            let _ = std::fs::remove_file(sidecar_path(&path));
            total_bytes = total_bytes.saturating_sub(size);
            tracing::debug!(path = %path.display(), size, "am.stream: evicted LRU cache entry");
        }
    }
}

/// Where a track's decrypted audio is cached, keyed by catalog id so a replay
/// reuses it.
///
/// The user cache dir, not the temp dir: a decrypted track is several MB and
/// `/tmp` is tmpfs (RAM) on most Linux systems, so caching whole tracks there
/// spends memory to save disk. Small artefacts like cover thumbnails are fine in
/// temp; these are not.
fn decrypted_cache_path(adam_id: &str) -> std::path::PathBuf {
    let safe: String = adam_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    config::flavor::project_dirs()
        .map(|dirs| dirs.cache_dir().join("applemusic"))
        .unwrap_or_else(|| std::env::temp_dir().join("kopuz-applemusic"))
        .join(format!("{safe}.m4a"))
}

/// Publish `bytes` at `path` via a temp file + rename, so a crash mid-write
/// can't leave a truncated file that later reads back as a valid cache hit.
///
/// Blocking: it runs on the decrypt thread or a `spawn_blocking` task.
fn store_decrypted_blocking(path: &std::path::Path, bytes: &[u8]) -> bool {
    let Some(dir) = path.parent() else {
        return false;
    };
    if let Err(e) = std::fs::create_dir_all(dir) {
        tracing::debug!("am.stream: cache dir {}: {e}", dir.display());
        return false;
    }
    let staging = path.with_extension("part");
    if let Err(e) = std::fs::write(&staging, bytes) {
        tracing::debug!("am.stream: cache write {}: {e}", staging.display());
        return false;
    }
    if let Err(e) = std::fs::rename(&staging, path) {
        tracing::debug!("am.stream: cache publish {}: {e}", path.display());
        let _ = std::fs::remove_file(&staging);
        false
    } else {
        tracing::info!(
            "am.stream: cached {} bytes → {}",
            bytes.len(),
            path.display()
        );
        enforce_cache_limit(dir, MAX_CACHE_BYTES, Some(path));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("kopuz-cache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    /// Plaintext at rest everywhere except Android, where we can never produce it.
    #[test]
    fn the_cache_policy_follows_the_platform() {
        if cfg!(target_os = "android") {
            assert_eq!(cache_policy(), CachePolicy::Ciphertext);
        } else {
            assert_eq!(cache_policy(), CachePolicy::Decrypted);
        }
    }

    #[test]
    fn the_sidecar_round_trips() {
        let dir = temp_dir("sidecar");
        let audio = dir.join("1234.m4a");
        let info = CachedKeyInfo {
            uri_prefix: "skd://itunes.apple.com/P000000000/s1/e1".to_string(),
            kid_base64: "q83vAAAAAAAAAAAAAAAAAA==".to_string(),
        };
        write_sidecar(&audio, &info).expect("write");
        assert_eq!(sidecar_path(&audio), dir.join("1234.json"));
        assert_eq!(read_sidecar(&audio).as_ref(), Some(&info));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Ciphertext without usable key info can't be licensed, so it must not count
    /// as a cache hit — otherwise a replay sends a licence request that decrypts
    /// nothing.
    #[test]
    fn a_missing_or_empty_sidecar_is_not_a_hit() {
        let dir = temp_dir("sidecar-bad");
        let audio = dir.join("1234.m4a");
        assert_eq!(read_sidecar(&audio), None, "no sidecar at all");

        std::fs::write(sidecar_path(&audio), b"not json").unwrap();
        assert_eq!(read_sidecar(&audio), None, "corrupt sidecar");

        write_sidecar(
            &audio,
            &CachedKeyInfo {
                uri_prefix: String::new(),
                kid_base64: "q83vAA==".to_string(),
            },
        )
        .unwrap();
        assert_eq!(read_sidecar(&audio), None, "half-written sidecar");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The tee writes `.part` and only publishes a complete body, so an
    /// interrupted download can't be replayed as if it were whole.
    #[tokio::test]
    async fn a_short_download_leaves_no_cache_entry() {
        let dir = temp_dir("short");
        let audio = dir.join("1234.m4a");
        let (_track, sink) = super::super::progressive::ProgressiveTrack::streaming(1024);

        let staging = audio.with_extension("part");
        std::fs::write(&staging, b"partial").unwrap();
        sink.fail("connection reset".to_string());
        let _ = std::fs::remove_file(&staging);

        assert!(!audio.exists(), "a short download must not publish");
        assert!(!staging.exists(), "staging must be cleaned up");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn library_ids_are_told_apart_from_catalog_ids() {
        assert!(is_library_id("i.ZOMr5KaurEbG7lz"));
        assert!(is_library_id("l.abc123"));
        assert!(is_library_id("p.playlist-1"));
        assert!(is_library_id("a.Album2"));

        assert!(!is_library_id("1811922756"), "catalog Adam IDs are numeric");
        assert!(!is_library_id("i."), "a prefix alone is not an id");
        assert!(!is_library_id("x.abc"), "only a/i/l/p prefix the library");
        assert!(!is_library_id(""));
        assert!(!is_library_id("i.has_underscore"));
    }

    /// Posting a library id as `salableAdamId` is what produced a 200 with no
    /// `songList` — the store has nothing to sell for a track you uploaded.
    #[test]
    fn a_library_track_is_dispatched_by_its_library_id() {
        assert_eq!(
            web_playback_body("i.ZOMr5KaurEbG7lz"),
            serde_json::json!({ "universalLibraryId": "i.ZOMr5KaurEbG7lz" })
        );
        assert_eq!(
            web_playback_body("1811922756"),
            serde_json::json!({ "salableAdamId": "1811922756" })
        );
    }

    /// An uploaded track comes back as a single asset with no `flavor` field at
    /// all, so the flavour search that serves catalog tracks skips right past it.
    #[test]
    fn a_lone_flavourless_asset_is_an_upload() {
        let song = serde_json::json!({
            "assets": [{ "URL": "https://example.com/uploaded.m4a" }]
        });
        match select_asset(&song) {
            Ok(Asset::Uploaded(url)) => assert_eq!(url, "https://example.com/uploaded.m4a"),
            Ok(Asset::Flavored(_)) => panic!("an upload has no flavour to match"),
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn a_catalog_song_picks_the_ctr_flavour() {
        let song = serde_json::json!({
            "assets": [
                { "flavor": "32:cbcp64", "URL": "https://example.com/cbcp.m3u8" },
                { "flavor": CTR_FLAVOR, "URL": "https://example.com/ctr.m3u8" },
            ]
        });
        match select_asset(&song) {
            Ok(Asset::Flavored(url)) => assert_eq!(url, "https://example.com/ctr.m3u8"),
            Ok(Asset::Uploaded(_)) => panic!("a multi-asset encode is not an upload"),
            Err(e) => panic!("{e}"),
        }
    }

    /// A single *flavoured* asset is still an encode, not an upload — the
    /// upload test is the absence of a flavour, not the count alone.
    #[test]
    fn a_lone_flavoured_asset_is_not_an_upload() {
        let song = serde_json::json!({
            "assets": [{ "flavor": CTR_FLAVOR, "URL": "https://example.com/ctr.m3u8" }]
        });
        assert!(matches!(select_asset(&song), Ok(Asset::Flavored(_))));
    }

    #[test]
    fn an_hls_playlist_is_reported_rather_than_mis_parsed() {
        let song = serde_json::json!({
            "hls-playlist-url": "https://example.com/playlist.m3u8",
            "assets": [],
        });
        let err = select_asset(&song).expect_err("HLS playlists are unsupported");
        assert!(err.contains("HLS playlist"), "{err}");
    }

    #[test]
    fn a_song_with_no_playable_asset_is_an_error() {
        let song = serde_json::json!({
            "assets": [{ "flavor": "32:cbcp64", "URL": "https://example.com/cbcp.m3u8" }]
        });
        assert!(select_asset(&song).is_err());
    }

    #[test]
    fn playlist_parser_rejects_empty_map_uri_and_detects_m3u8_prefixes() {
        let no_map = b"#EXTM3U\n\
#EXT-X-VERSION:4\n\
#EXT-X-TARGETDURATION:10\n\
#EXT-X-KEY:METHOD=SAMPLE-AES-CTR,URI=\"data:text/plain;base64,AAAA\"\n\
#EXTINF:10.0,\n\
seg.m4s\n\
#EXT-X-ENDLIST\n";
        let err = parse_encrypted_playlist("https://cdn.example/dir/index.m3u8", no_map)
            .expect_err("missing EXT-X-MAP must error");
        assert!(err.contains("EXT-X-MAP"), "{err}");

        let valid = b"#EXTM3U\n\
#EXT-X-VERSION:4\n\
#EXT-X-TARGETDURATION:10\n\
#EXT-X-KEY:METHOD=SAMPLE-AES-CTR,URI=\"data:text/plain;base64,AAAA\"\n\
#EXT-X-MAP:URI=\"track.mp4\"\n\
#EXTINF:10.0,\n\
seg.m4s\n\
#EXT-X-ENDLIST\n";
        let info = parse_encrypted_playlist("https://cdn.example/dir/index.m3u8", valid)
            .expect("valid M3U8")
            .expect("encrypted");
        assert_eq!(info.file_url, "https://cdn.example/dir/track.mp4");
        assert_eq!(info.kid_base64, "AAAA");

        let mut bom_valid = UTF8_BOM.to_vec();
        bom_valid.extend_from_slice(valid);
        let bom_info = parse_encrypted_playlist("https://cdn.example/dir/index.m3u8", &bom_valid)
            .expect("BOM M3U8")
            .expect("encrypted");
        assert_eq!(bom_info.file_url, "https://cdn.example/dir/track.mp4");

        let mut ws_valid = b"  \r\n\t".to_vec();
        ws_valid.extend_from_slice(valid);
        let ws_info = parse_encrypted_playlist("https://cdn.example/dir/index.m3u8", &ws_valid)
            .expect("whitespace-prefixed M3U8")
            .expect("encrypted");
        assert_eq!(ws_info.file_url, "https://cdn.example/dir/track.mp4");

        assert!(looks_like_m3u8_prefix(b"#EXTM3U\n"));
        assert!(looks_like_m3u8_prefix(b"\xEF\xBB\xBF  #EXTM3U\n"));
        assert!(!looks_like_m3u8_prefix(b"\x00\x00\x00\x18ftypM4A "));
        assert_eq!(classify_m3u8_prefix(b"#EXT"), M3u8Prefix::NeedMore);
        assert_eq!(classify_m3u8_prefix(b"\xEF\xBB"), M3u8Prefix::NeedMore);
        assert_eq!(
            classify_m3u8_prefix(b"\xEF\xBB\xBF  "),
            M3u8Prefix::NeedMore
        );
        assert_eq!(
            classify_m3u8_prefix(b"\xEF\xBB\xBF#EXT"),
            M3u8Prefix::NeedMore
        );
        assert_eq!(
            classify_m3u8_prefix(b"\xEF\xBB\xBF#EXTM3U"),
            M3u8Prefix::Match
        );
        assert_eq!(classify_m3u8_prefix(b"\xEF\x00"), M3u8Prefix::NoMatch);
        assert!(is_binary_audio_content_type("audio/mp4; codecs=mp4a.40.2"));
        assert!(!is_binary_audio_content_type(
            "application/vnd.apple.mpegurl"
        ));
        assert!(!is_binary_audio_content_type("audio/mpegurl"));
        assert!(!is_binary_audio_content_type("audio/x-mpegurl"));
    }

    #[test]
    fn plain_sidecar_is_recognized_under_ciphertext_policy() {
        let dir = temp_dir("plain-sidecar");
        let audio = dir.join("i.upload1.m4a");
        write_plain_sidecar(&audio).expect("write plain sidecar");
        let raw = std::fs::read(sidecar_path(&audio)).unwrap();
        assert_eq!(parse_cache_kind(&raw), Some(CacheKind::Plain));
        assert_eq!(read_sidecar(&audio), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lru_eviction_removes_oldest_tracks_and_sidecars_first() {
        let dir = temp_dir("lru");
        let now = std::time::SystemTime::now();
        let oldest = dir.join("old.m4a");
        let middle = dir.join("mid.m4a");
        let newest = dir.join("new.m4a");

        for (path, age_secs) in [(&oldest, 300), (&middle, 200), (&newest, 100)] {
            std::fs::write(path, vec![1u8; 1000]).unwrap();
            write_plain_sidecar(path).unwrap();
            let f = std::fs::OpenOptions::new().write(true).open(path).unwrap();
            f.set_modified(now - std::time::Duration::from_secs(age_secs))
                .unwrap();
        }

        enforce_cache_limit(&dir, 1500, Some(&newest));
        assert!(!oldest.exists(), "oldest track should be evicted");
        assert!(
            !sidecar_path(&oldest).exists(),
            "oldest sidecar should be evicted"
        );
        assert!(
            !middle.exists(),
            "middle track should be evicted to fit cap"
        );
        assert!(newest.exists(), "newest protected track must remain");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn web_playback_error_surfaces_customer_message_dialog_and_failure_type() {
        let with_customer = serde_json::json!({
            "failureType": "3005",
            "customerMessage": "This item is no longer available."
        });
        assert_eq!(
            web_playback_error(&with_customer, "no songList in response"),
            "This item is no longer available. (failureType 3005)"
        );

        let with_dialog = serde_json::json!({
            "failureType": 9610,
            "dialog": {
                "message": "Item Not Available",
                "explanation": "This song is not currently available in your country or region."
            }
        });
        assert_eq!(
            web_playback_error(&with_dialog, "no songList in response"),
            "This song is not currently available in your country or region. (failureType 9610)"
        );

        let dialog_message_only = serde_json::json!({
            "dialog": { "message": "Playback unavailable" }
        });
        assert_eq!(
            web_playback_error(&dialog_message_only, "no songList in response"),
            "Playback unavailable"
        );

        let code_only = serde_json::json!({ "failureType": "3005" });
        assert_eq!(
            web_playback_error(&code_only, "no songList in response"),
            "Apple Music playback refused (failureType 3005)"
        );

        let empty = serde_json::json!({});
        assert_eq!(
            web_playback_error(&empty, "no songList in response"),
            "no songList in response"
        );
    }
}
