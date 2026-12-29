use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use reqwest::StatusCode;
use serde::Deserialize;

use reader::{CoverRef, Track};

const MUSICBRAINZ_API: &str = "https://musicbrainz.org/ws/2";
const COVER_ART_ARCHIVE: &str = "https://coverartarchive.org";
const ITUNES: &str = "https://itunes.apple.com/search";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const MUSICBRAINZ_BACKOFF: Duration = Duration::from_secs(300);

static MUSICBRAINZ_BACKOFF_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

fn musicbrainz_backed_off(api_base: &str) -> bool {
    if api_base != MUSICBRAINZ_API {
        return false;
    }
    MUSICBRAINZ_BACKOFF_UNTIL
        .lock()
        .ok()
        .and_then(|guard| *guard)
        .is_some_and(|until| Instant::now() < until)
}

fn note_musicbrainz_overload(api_base: &str) {
    if api_base != MUSICBRAINZ_API {
        return;
    }
    if let Ok(mut guard) = MUSICBRAINZ_BACKOFF_UNTIL.lock() {
        *guard = Some(Instant::now() + MUSICBRAINZ_BACKOFF);
    }
}

pub const USER_AGENT: &str = concat!(
    "Kopuz/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/temidaradev/kopuz)"
);

static HTTP_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

pub fn source_cover_art_url(track: &Track) -> Option<String> {
    let service = track.id.service()?;
    if !matches!(
        service,
        config::MusicService::YtMusic
            | config::MusicService::SoundCloud
            | config::MusicService::Spotify
            | config::MusicService::AppleMusic
    ) {
        return None;
    }

    let CoverRef::EmbeddedUrl(url) = CoverRef::for_track(track) else {
        return None;
    };

    if service == config::MusicService::YtMusic
        && reqwest::Url::parse(&url)
            .ok()
            .is_some_and(|parsed| parsed.host_str() == Some("i.ytimg.com"))
    {
        let video_id = track.id.key();
        if !video_id.is_empty() {
            return Some(format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"));
        }
    }

    is_public_image(&url).then_some(url)
}

/// Whether `url` is an image on a service's public host, the only kind of source picture that may be handed to others.
/// An allow-list, since a self-hosted server's URL can carry its access token under any name.
pub fn is_public_image(url: &str) -> bool {
    const HOSTS: &[&str] = &[
        "lh3.googleusercontent.com",
        "yt3.googleusercontent.com",
        "yt3.ggpht.com",
        "ytimg.com",
        "sndcdn.com",
        "scdn.co",
        "spotifycdn.com",
        "mzstatic.com",
        "dzcdn.net",
    ];
    let Ok(parsed) = reqwest::Url::parse(url) else {
        return false;
    };
    parsed.scheme() == "https"
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed.port().is_none()
        && parsed.host_str().is_some_and(|host| {
            HOSTS.iter().any(|allowed| {
                host.strip_suffix(allowed)
                    .is_some_and(|sub| sub.is_empty() || sub.ends_with('.'))
            })
        })
}

fn http_client() -> Result<&'static reqwest::Client, reqwest::Error> {
    if let Some(client) = HTTP_CLIENT.get() {
        return Ok(client);
    }
    let client = utils::http::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .build()?;
    Ok(HTTP_CLIENT.get_or_init(|| client))
}

#[derive(Debug, Deserialize)]
struct ReleaseSearchResponse {
    releases: Option<Vec<ReleaseSearchResult>>,
}

#[derive(Debug, Deserialize)]
struct ReleaseSearchResult {
    id: String,
    score: Option<u8>,
}

pub fn cover_art_url(release_mbid: &str) -> String {
    cover_art_url_at(COVER_ART_ARCHIVE, release_mbid)
}

fn cover_art_url_at(base: &str, release_mbid: &str) -> String {
    format!("{base}/release/{release_mbid}/front")
}

fn escape_lucene(input: &str) -> String {
    let special = [
        '\\', '+', '-', '!', '(', ')', ':', '^', '[', ']', '"', '{', '}', '~', '*', '?', '|', '&',
        '/',
    ];
    let mut out = String::with_capacity(input.len() + 8);
    for ch in input.chars() {
        if special.contains(&ch) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

async fn search_release_mbid_at(
    api_base: &str,
    artist: &str,
    album: &str,
) -> Result<Option<String>, Box<dyn std::error::Error + Send + Sync>> {
    if artist.is_empty() && album.is_empty() {
        return Ok(None);
    }

    let mut query_parts: Vec<String> = Vec::new();
    if !album.is_empty() {
        query_parts.push(format!("release:\"{}\"", escape_lucene(album)));
    }
    if !artist.is_empty() {
        query_parts.push(format!("artist:\"{}\"", escape_lucene(artist)));
    }
    let query = query_parts.join(" AND ");

    let client = http_client()?;
    let resp = client
        .get(format!("{api_base}/release/"))
        .query(&[("query", query.as_str()), ("fmt", "json"), ("limit", "1")])
        .send()
        .await?;

    let status = resp.status();
    if status == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !status.is_success() {
        if matches!(
            status,
            StatusCode::SERVICE_UNAVAILABLE | StatusCode::TOO_MANY_REQUESTS
        ) {
            note_musicbrainz_overload(api_base);
        }
        tracing::warn!("MusicBrainz search returned HTTP {status}");
        return Err(format!("MusicBrainz search returned HTTP {status}").into());
    }

    let body: ReleaseSearchResponse = resp.json().await?;
    if let Some(releases) = body.releases
        && let Some(first) = releases.first()
    {
        let score = first.score.unwrap_or(0);
        if score >= 80 {
            tracing::info!("MusicBrainz match: release={} (score={})", first.id, score);
            return Ok(Some(first.id.clone()));
        }
        tracing::info!(
            "MusicBrainz top result score {} too low (need >= 80)",
            score
        );
    }

    Ok(None)
}

#[derive(Debug, Deserialize)]
struct ItunesSearchResponse {
    #[serde(rename = "resultCount")]
    result_count: u32,
    results: Vec<ItunesResult>,
}

#[derive(Debug, Deserialize)]
struct ItunesResult {
    #[serde(rename = "artworkUrl100")]
    artwork_url_100: Option<String>,
}

async fn resolve_via_itunes_at(
    endpoint: &str,
    artist: &str,
    album: &str,
) -> Result<Option<String>, Box<dyn std::error::Error + Send + Sync>> {
    if artist.is_empty() && album.is_empty() {
        return Ok(None);
    }

    let term = format!("{artist} {album}");
    let client = http_client()?;
    let resp = client
        .get(endpoint)
        .query(&[("term", term.as_str()), ("entity", "album"), ("limit", "1")])
        .send()
        .await?;

    let status = resp.status();
    if status == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !status.is_success() {
        tracing::warn!("iTunes returned HTTP {status}");
        return Err(format!("iTunes returned HTTP {status}").into());
    }

    let body: ItunesSearchResponse = resp.json().await?;
    if body.result_count == 0 {
        return Ok(None);
    }

    if let Some(result) = body.results.first()
        && let Some(url) = &result.artwork_url_100
    {
        let hires = url.replace("100x100bb", "600x600bb");
        tracing::info!("iTunes match -> {}", hires);
        return Ok(Some(hires));
    }

    Ok(None)
}

async fn verify_cover_exists_at(
    caa_base: &str,
    release_mbid: &str,
) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    let url = cover_art_url_at(caa_base, release_mbid);
    let client = http_client()?;
    let resp = client.head(&url).send().await?;
    let status = resp.status();
    if status.is_success() || status.is_redirection() {
        Ok(true)
    } else if status == StatusCode::NOT_FOUND || status == StatusCode::BAD_REQUEST {
        Ok(false)
    } else {
        Err(format!("Cover Art Archive returned HTTP {status}").into())
    }
}

const COVER_META_KIND: &str = "cover_art";
const COVER_NEGATIVE_TTL_SECS: u64 = 7 * 24 * 60 * 60;

fn cover_cache_key(mbid: Option<&str>, artist: &str, album: &str) -> String {
    format!(
        "{}|{}|{}",
        mbid.unwrap_or(""),
        artist.to_lowercase(),
        album.to_lowercase()
    )
}

#[derive(Debug, PartialEq, Eq)]
enum CoverLookup {
    Found(String),
    NotFound,
    TransientError,
}

/// The MusicBrainz/iTunes cover for an album. The answer, including "no
/// cover" for a while, persists in the metadata cache so songs aren't
/// re-resolved across restarts.
pub async fn resolve_cover_art_url_cached(
    mbid: Option<&str>,
    artist: &str,
    album: &str,
) -> Option<String> {
    let key = cover_cache_key(mbid, artist, album);
    if let Some(handle) = db::cache::get()
        && let Ok(Some(payload)) = handle.meta_get(&key, COVER_META_KIND).await
    {
        if let Some(url) = payload.strip_prefix("url:") {
            return Some(url.to_string());
        }
        if let Some(ts) = payload.strip_prefix("none:")
            && (utils::unix_now() as u64).saturating_sub(ts.parse().unwrap_or(0))
                < COVER_NEGATIVE_TTL_SECS
        {
            return None;
        }
    }

    let lookup = resolve_cover_art_lookup_at(
        MUSICBRAINZ_API,
        COVER_ART_ARCHIVE,
        ITUNES,
        mbid,
        artist,
        album,
    )
    .await;
    if let Some(handle) = db::cache::get() {
        let payload = match &lookup {
            CoverLookup::Found(url) => Some(format!("url:{url}")),
            CoverLookup::NotFound => Some(format!("none:{}", (utils::unix_now() as u64))),
            CoverLookup::TransientError => None,
        };
        if let Some(payload) = payload {
            let _ = handle.meta_put(&key, COVER_META_KIND, &payload).await;
        }
    }
    match lookup {
        CoverLookup::Found(url) => Some(url),
        CoverLookup::NotFound | CoverLookup::TransientError => None,
    }
}

async fn resolve_cover_art_lookup_at(
    mb_api: &str,
    caa_base: &str,
    itunes_endpoint: &str,
    mbid: Option<&str>,
    artist: &str,
    album: &str,
) -> CoverLookup {
    let mut saw_error = false;

    if let Some(id) = mbid
        && !id.is_empty()
    {
        match verify_cover_exists_at(caa_base, id).await {
            Ok(true) => {
                let url = cover_art_url_at(caa_base, id);
                tracing::info!("Resolved via embedded MBID -> {}", url);
                return CoverLookup::Found(url);
            }
            Ok(false) => {
                tracing::warn!("Embedded MBID {} has no front cover, falling back", id)
            }
            Err(e) => {
                saw_error = true;
                tracing::warn!("Error verifying MBID {}: {}", id, e);
            }
        }
    }

    if musicbrainz_backed_off(mb_api) {
        saw_error = true;
        tracing::debug!("Skipping MusicBrainz search during overload backoff");
    } else {
        match search_release_mbid_at(mb_api, artist, album).await {
            Ok(Some(release_id)) => match verify_cover_exists_at(caa_base, &release_id).await {
                Ok(true) => {
                    let url = cover_art_url_at(caa_base, &release_id);
                    tracing::info!("Resolved via MusicBrainz search -> {}", url);
                    return CoverLookup::Found(url);
                }
                Ok(false) => tracing::warn!("Release {} has no front cover", release_id),
                Err(e) => {
                    saw_error = true;
                    tracing::warn!("Error verifying release {}: {}", release_id, e);
                }
            },
            Ok(None) => tracing::info!(
                "No MusicBrainz match for artist=\"{}\" album=\"{}\"",
                artist,
                album
            ),
            Err(e) => {
                saw_error = true;
                tracing::warn!("MusicBrainz search failed: {}", e);
            }
        }
    }

    match resolve_via_itunes_at(itunes_endpoint, artist, album).await {
        Ok(Some(url)) => return CoverLookup::Found(url),
        Ok(None) => tracing::info!("No iTunes match"),
        Err(e) => {
            saw_error = true;
            tracing::warn!("iTunes error: {}", e);
        }
    }

    tracing::info!(
        "All sources exhausted for artist=\"{}\" album=\"{}\"",
        artist,
        album
    );
    if saw_error {
        CoverLookup::TransientError
    } else {
        CoverLookup::NotFound
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use config::MusicService;
    use reader::TrackId;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn track(service: MusicService, cover: Option<&str>) -> Track {
        Track {
            id: TrackId::Server {
                service,
                item_id: "video-id".to_string(),
            },
            cover: cover.map(str::to_string),
            album_id: String::new(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            duration: 0,
            khz: 0,
            bitrate: 0,
            bit_depth: 0,
            bpm: None,
            track_number: None,
            disc_number: None,
            musicbrainz_release_id: None,
            musicbrainz_recording_id: None,
            musicbrainz_track_id: None,
            playlist_item_id: None,
            credits: Vec::new(),
            artists: Vec::new(),
            replay_gain: config::ReplayGainInfo::default(),
            explicit: false,
            plays: None,
            counterpart: None,
        }
    }

    async fn serve_status(status_line: &'static str, body: &'static str) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn rate_limits_and_server_errors_return_transient_error_not_not_found() {
        let mb_503 = serve_status("503 Service Unavailable", r#"{"error":"rate limit"}"#).await;
        let itunes_empty = serve_status("200 OK", r#"{"resultCount":0,"results":[]}"#).await;
        let caa_404 = serve_status("404 Not Found", "").await;

        assert_eq!(
            resolve_cover_art_lookup_at(&mb_503, &caa_404, &itunes_empty, None, "Artist", "Album")
                .await,
            CoverLookup::TransientError
        );

        let mb_empty = serve_status("200 OK", r#"{"releases":[]}"#).await;
        let itunes_429 = serve_status("429 Too Many Requests", "").await;
        assert_eq!(
            resolve_cover_art_lookup_at(&mb_empty, &caa_404, &itunes_429, None, "Artist", "Album")
                .await,
            CoverLookup::TransientError
        );

        let caa_503 = serve_status("503 Service Unavailable", "").await;
        assert_eq!(
            resolve_cover_art_lookup_at(
                &mb_empty,
                &caa_503,
                &itunes_empty,
                Some("release-mbid"),
                "Artist",
                "Album"
            )
            .await,
            CoverLookup::TransientError
        );

        assert_eq!(
            resolve_cover_art_lookup_at(
                &mb_empty,
                &caa_404,
                &itunes_empty,
                Some("release-mbid"),
                "Artist",
                "Album"
            )
            .await,
            CoverLookup::NotFound
        );
    }

    #[test]
    fn youtube_tracks_prefer_their_source_artwork() {
        let url = "https://lh3.googleusercontent.com/youtube-cover=w800-h800";
        assert_eq!(
            source_cover_art_url(&track(MusicService::YtMusic, Some(url))).as_deref(),
            Some(url)
        );
    }

    #[test]
    fn youtube_video_thumbnails_use_the_stable_public_url() {
        let signed = "https://i.ytimg.com/vi/video-id/hqdefault.jpg?sqp=temporary&rs=signature";
        assert_eq!(
            source_cover_art_url(&track(MusicService::YtMusic, Some(signed))).as_deref(),
            Some("https://i.ytimg.com/vi/video-id/hqdefault.jpg")
        );
    }

    #[test]
    fn only_images_on_public_service_hosts_are_public() {
        for url in [
            "https://lh3.googleusercontent.com/a=w544-h544",
            "https://yt3.ggpht.com/photo=s512",
            "https://i.ytimg.com/vi/abc/hqdefault.jpg",
            "https://i1.sndcdn.com/avatars-1-t500x500.jpg",
            "https://i.scdn.co/image/ab67616d",
            "https://image-cdn-ak.spotifycdn.com/image/ab67",
            "https://is1-ssl.mzstatic.com/image/thumb/a.jpg",
            "https://cdn-images.dzcdn.net/images/artist/1/1000x1000.jpg",
        ] {
            assert!(is_public_image(url), "{url}");
        }
        for url in [
            "https://jelly.example.org/Items/a/Images/Primary?tag=t&api_key=SECRET",
            "https://jelly.example.org/Items/a/Images/Primary",
            "https://media.example.org/library/metadata/1/thumb?token=SECRET",
            "https://203.0.113.7/cover.jpg",
            "https://user:SECRET@i.scdn.co/image/a",
            "https://i.scdn.co:8443/image/a",
            "http://i.scdn.co/image/a",
            "https://eviliscdn.co/image/a",
            "https://i.scdn.co.example.org/image/a",
            "https://7.113.0.203.bc.googleusercontent.com/jellyfin/a.jpg",
            "subsonic:ar-1",
            "",
        ] {
            assert!(!is_public_image(url), "{url}");
        }
        assert_eq!(
            source_cover_art_url(&track(
                MusicService::AppleMusic,
                Some("https://my.server.example/cover?token=SECRET")
            )),
            None
        );
    }

    #[test]
    fn soundcloud_tracks_prefer_their_source_artwork() {
        let url = "https://i1.sndcdn.com/artworks-m95GEj534cwraokF-7baVyw-t500x500.jpg";
        assert_eq!(
            source_cover_art_url(&track(MusicService::SoundCloud, Some(url))).as_deref(),
            Some(url)
        );
    }

    #[test]
    fn source_tracks_without_artwork_keep_the_existing_lookup_path() {
        for service in [MusicService::YtMusic, MusicService::SoundCloud] {
            assert_eq!(source_cover_art_url(&track(service, None)), None);
        }
    }

    #[test]
    fn other_sources_keep_the_existing_lookup_path() {
        let url = "https://example.com/source-cover.jpg";
        assert_eq!(
            source_cover_art_url(&track(MusicService::Subsonic, Some(url))),
            None
        );
    }
}
