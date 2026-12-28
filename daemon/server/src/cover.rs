//! Source-agnostic cover resolution against the active server, as free functions because they run per row and must not allocate a `Box<dyn MediaSource>`.

use std::path::PathBuf;

use config::{MusicServer, MusicService};
use reader::{CoverRef, Track};
use utils::CoverUrl;

pub(crate) fn jellyfin_item_url(
    server_url: &str,
    item_id: &str,
    image_tag: Option<&str>,
    access_token: Option<&str>,
    max_width: u32,
    quality: u32,
) -> String {
    let base = server_url.trim_end_matches('/');
    let encoded_item = urlencoding::encode(item_id);
    let path = format!("{base}/Items/{encoded_item}/Images/Primary");
    if let Ok(mut url) = reqwest::Url::parse(&path) {
        {
            let mut pairs = url.query_pairs_mut();
            pairs
                .append_pair("maxWidth", &max_width.to_string())
                .append_pair("quality", &quality.to_string());
            if let Some(tag) = image_tag {
                pairs.append_pair("tag", tag);
            }
            if let Some(token) = access_token {
                pairs.append_pair("api_key", token);
            }
        }
        return url.to_string();
    }
    let mut params = vec![
        format!("maxWidth={max_width}"),
        format!("quality={quality}"),
    ];
    if let Some(tag) = image_tag {
        params.push(format!("tag={}", urlencoding::encode(tag)));
    }
    if let Some(token) = access_token {
        params.push(format!("api_key={}", urlencoding::encode(token)));
    }
    format!("{path}?{}", params.join("&"))
}

/// A signed Subsonic `getCoverArt` URL. The Subsonic source itself is a
/// plugin, but covers resolve per row on a synchronous path that cannot call
/// into one, so the signing it needs lives here.
pub(crate) fn subsonic_cover_art_url(
    base_url: &str,
    username: &str,
    password: &str,
    cover_art_id: &str,
    max_size: Option<u32>,
) -> Result<String, String> {
    use rand::{RngExt, distr::Alphanumeric};

    let base_url = base_url.trim_end_matches('/');
    let mut url = reqwest::Url::parse(&format!("{base_url}/rest/getCoverArt.view"))
        .map_err(|e| format!("Invalid Subsonic base URL '{base_url}': {e}"))?;
    let use_legacy =
        url.scheme().eq_ignore_ascii_case("https") && crate::subsonic::uses_legacy_auth(base_url);
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("u", username);
        if use_legacy {
            pairs.append_pair("p", &format!("enc:{}", hex::encode(password)));
        } else {
            let salt: String = rand::rng()
                .sample_iter(&Alphanumeric)
                .take(16)
                .map(char::from)
                .collect();
            let token = format!("{:x}", md5::compute(format!("{password}{salt}")));
            pairs.append_pair("t", &token).append_pair("s", &salt);
        }
        pairs
            .append_pair("v", "1.16.1")
            .append_pair("c", "kopuz")
            .append_pair("f", "json")
            .append_pair("id", cover_art_id);
        if let Some(size) = max_size {
            pairs.append_pair("size", &size.to_string());
        }
    }
    Ok(url.to_string())
}

fn remote_artwork_url_at_size(url: String, max_width: u32) -> String {
    let Ok(mut parsed) = reqwest::Url::parse(&url) else {
        return url;
    };
    if !parsed.path().ends_with("/rest/getCoverArt.view") {
        return url;
    }

    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(key, _)| key != "size")
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    {
        let mut query = parsed.query_pairs_mut();
        query.clear();
        query.extend_pairs(
            pairs
                .iter()
                .map(|(key, value)| (key.as_str(), value.as_str())),
        );
        query.append_pair("size", &max_width.to_string());
    }
    parsed.to_string()
}

/// Where a cover's bytes actually are.
///
/// [`resolve`] answers the same question as a URL, which forces whoever wants
/// the bytes to parse the URL back apart. Anything that reads a cover rather
/// than rendering it -- the daemon's artwork service, palette extraction --
/// asks for this instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Located {
    File(PathBuf),
    /// Already signed where the service needs it, so it must not be logged.
    Url(String),
}

/// Locate a cover's bytes: an on-disk file, or a URL to fetch.
pub fn locate(server: Option<&MusicServer>, cover: CoverRef, max_width: u32) -> Option<Located> {
    if let CoverRef::Local(path) = cover {
        return Some(Located::File(path));
    }
    match resolve(server, cover, max_width)? {
        // Neither is fetchable: a data URL carries its own bytes, and
        // `artwork://` is the app's scheme for asking the daemon -- which is
        // whoever is calling this.
        url if url.starts_with("data:") || url.starts_with("artwork://") => None,
        url => Some(Located::Url(url.as_ref().to_string())),
    }
}

/// Resolve a typed cover reference to a renderable URL against the active server, if any.
fn resolve(server: Option<&MusicServer>, cover: CoverRef, max_width: u32) -> Option<CoverUrl> {
    let url = match cover {
        CoverRef::Local(path) => return utils::format_artwork_url(Some(&path)),
        CoverRef::EmbeddedUrl(url) => remote_artwork_url_at_size(url, max_width),
        CoverRef::JellyfinItem { item_id, tag } => {
            let server = server.filter(|server| server.service == MusicService::Jellyfin)?;
            jellyfin_item_url(
                &server.url,
                &item_id,
                tag.as_deref(),
                server.access_token.as_deref(),
                max_width,
                80,
            )
        }
        CoverRef::SubsonicItem { item_id } => {
            let server = server.filter(|server| {
                matches!(
                    server.service,
                    MusicService::Subsonic | MusicService::Custom
                )
            })?;
            let (Some(password), Some(username)) =
                (server.access_token.as_deref(), server.user_id.as_deref())
            else {
                return None;
            };
            subsonic_cover_art_url(&server.url, username, password, &item_id, Some(max_width))
                .ok()?
        }
        CoverRef::PlexThumb { path } => {
            let server = server.filter(|server| server.service == MusicService::Plex)?;
            let base = server.url.trim_end_matches('/');
            let mut url = format!("{base}{path}");
            if let Some(token) = server.access_token.as_deref().filter(|t| !t.is_empty()) {
                let sep = if url.contains('?') { '&' } else { '?' };
                url.push_str(&format!("{sep}X-Plex-Token={}", urlencoding::encode(token)));
            }
            url
        }
        CoverRef::None => return None,
    };
    Some(CoverUrl::from(url))
}

/// Resolve a cover from a stored cover-path ref — album covers and artist-grid
/// images, where the ref is a filesystem path (local) or a remote image path /
/// `directurl:` form (a server). `max_width` sizes the request.
///
/// Dispatches on the ref's own shape, NOT the active source: a local cover is an
/// absolute filesystem path; a remote cover is a service-encoded ref
/// (`ytmusic:_:urlhex_…`, `jellyfin:id:tag`, `directurl:…`) — never absolute. A
/// frame of stale content from a just-switched-away source must not resolve a
/// remote ref against the wrong arm — feeding a remote ref to the local
/// `artwork://` path makes the artwork server `open()` it as a filename (→
/// `ENAMETOOLONG`), and a stale local path would hit the remote resolver.
#[cfg(test)]
fn from_path(
    server: Option<&MusicServer>,
    cover_path: Option<&std::path::Path>,
    max_width: u32,
) -> Option<CoverUrl> {
    let stored = cover_path?.to_string_lossy();
    resolve(server, CoverRef::parse(&stored), max_width)
}

/// Resolve a track's cover, dispatching on the **track's own source** (not the
/// active source) so a mixed list — e.g. a server track in the now-playing queue
/// while Local is active — still resolves correctly. Every track self-describes
/// its cover via `track.cover`: a local row's `cover_path` is projected from its
/// album by the DB read layer (so it's a filesystem path), a server row carries
/// the per-service remote ref. No caller-side album lookup.
pub fn track(server: Option<&MusicServer>, track: &Track, max_width: u32) -> Option<CoverUrl> {
    resolve(server, CoverRef::for_track(track), max_width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn local_active() -> Option<MusicServer> {
        None
    }

    fn subsonic_track(item_id: &str, cover: Option<&str>) -> Track {
        Track {
            id: reader::TrackId::Server {
                service: MusicService::Subsonic,
                item_id: item_id.to_string(),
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

    fn subsonic_config(with_creds: bool) -> Option<MusicServer> {
        Some(MusicServer {
            url: "https://sub.example.com".into(),
            service: MusicService::Subsonic,
            access_token: with_creds.then(|| "pw".to_string()),
            user_id: with_creds.then(|| "alice".to_string()),
            ..Default::default()
        })
    }

    fn jellyfin_config() -> Option<MusicServer> {
        Some(MusicServer {
            url: "https://jelly.example.com".into(),
            service: MusicService::Jellyfin,
            access_token: Some("token".to_string()),
            ..Default::default()
        })
    }

    #[test]
    fn subsonic_track_without_cover_path_falls_back_to_getcoverart() {
        let track = subsonic_track("TR-42", Some("none"));
        let got =
            super::track(subsonic_config(true).as_ref(), &track, 800).expect("fallback cover url");
        let s: &str = &got;
        assert!(s.contains("getCoverArt"), "got: {s}");
        assert!(s.contains("TR-42"), "keyed by the track id: {s}");
        assert!(s.contains("alice"), "signed with the username: {s}");

        // Without credentials the fallback can't sign a request → no cover.
        assert!(super::track(subsonic_config(false).as_ref(), &track, 800).is_none());
    }

    #[test]
    fn a_stored_subsonic_cover_id_is_signed_when_resolved() {
        let stored = CoverRef::stored_item_ref(MusicService::Subsonic, "AL-7", None);
        let got = from_path(
            subsonic_config(true).as_ref(),
            Some(Path::new(&stored)),
            512,
        )
        .expect("cover url");
        let parsed = reqwest::Url::parse(&got).expect("valid cover URL");
        let param = |name: &str| {
            parsed
                .query_pairs()
                .find_map(|(key, value)| (key == name).then(|| value.into_owned()))
        };
        assert_eq!(parsed.path(), "/rest/getCoverArt.view");
        assert_eq!(param("id").as_deref(), Some("AL-7"), "keyed by the item");
        assert_eq!(param("size").as_deref(), Some("512"), "sized by the view");
        assert_eq!(param("u").as_deref(), Some("alice"));
        assert!(
            param("t").is_some() && param("s").is_some(),
            "signed: {got}"
        );
        assert!(param("p").is_none() && param("access_token").is_none());
        assert!(
            from_path(
                subsonic_config(false).as_ref(),
                Some(Path::new(&stored)),
                512
            )
            .is_none()
        );

        assert!(
            resolve(
                subsonic_config(true).as_ref(),
                CoverRef::JellyfinItem {
                    item_id: "AL-7".to_string(),
                    tag: None
                },
                512
            )
            .is_none()
        );
    }

    /// SoundCloud stores the artwork URL itself, so its covers resolve with no
    /// server configured at all.
    #[test]
    fn soundcloud_track_resolves_without_a_server() {
        let url = "https://i1.sndcdn.com/artworks-1:2-large.jpg";
        let mut track = subsonic_track("SC-1", Some(url));
        track.id = reader::TrackId::Server {
            service: MusicService::SoundCloud,
            item_id: "SC-1".to_string(),
        };
        let got = super::track(local_active().as_ref(), &track, 500).expect("artwork url");
        assert_eq!(&*got, url);
    }

    #[test]
    fn from_path_resolves_a_remote_ref_while_local_is_active() {
        let url = "https://example.com/cover.jpg";
        let reff = format!("ytmusic:_:{}", CoverRef::encode_url(url));
        let got =
            from_path(local_active().as_ref(), Some(Path::new(&reff)), 200).expect("resolves");
        assert_eq!(
            &*got, url,
            "self-contained remote ref → its URL, not artwork://"
        );
    }

    #[test]
    fn typed_jellyfin_ref_resolves_the_referenced_item_and_tag() {
        let got = resolve(
            jellyfin_config().as_ref(),
            CoverRef::JellyfinItem {
                item_id: "album-42".to_string(),
                tag: Some("primary-tag".to_string()),
            },
            640,
        )
        .expect("jellyfin cover");
        assert!(got.contains("/Items/album-42/Images/Primary"));
        assert!(got.contains("tag=primary-tag"));
        assert!(got.contains("maxWidth=640"));
    }

    #[test]
    fn jellyfin_cover_url_trims_trailing_slash_and_encodes_components() {
        let server = MusicServer {
            url: "https://jelly.example.com/jf///".into(),
            service: MusicService::Jellyfin,
            access_token: Some("tok+1&evil=yes".to_string()),
            ..Default::default()
        };
        let got = resolve(
            Some(&server),
            CoverRef::JellyfinItem {
                item_id: "id/with?hash#1".to_string(),
                tag: Some("tag&x=1".to_string()),
            },
            512,
        )
        .expect("jellyfin cover");
        let raw: &str = &got;
        assert!(
            !raw.contains("//Items"),
            "must not produce double slash: {raw}"
        );
        assert!(
            raw.starts_with(
                "https://jelly.example.com/jf/Items/id%2Fwith%3Fhash%231/Images/Primary?"
            ),
            "unexpected path: {raw}"
        );
        let parsed = reqwest::Url::parse(raw).expect("valid url");
        let param = |name: &str| {
            parsed
                .query_pairs()
                .find_map(|(k, v)| (k == name).then(|| v.into_owned()))
        };
        assert_eq!(param("maxWidth").as_deref(), Some("512"));
        assert_eq!(param("quality").as_deref(), Some("80"));
        assert_eq!(param("tag").as_deref(), Some("tag&x=1"));
        assert_eq!(param("api_key").as_deref(), Some("tok+1&evil=yes"));
        assert_eq!(param("evil"), None);
        assert_eq!(param("x"), None);
    }

    #[test]
    fn embedded_url_resolves_without_an_active_server() {
        let url = "https://images.example/cover.jpg";
        let got = resolve(
            local_active().as_ref(),
            CoverRef::EmbeddedUrl(url.to_string()),
            320,
        )
        .expect("embedded cover");
        assert_eq!(&*got, url);
    }

    #[test]
    fn persisted_subsonic_urls_follow_the_view_size() {
        let url =
            "https://music.example/rest/getCoverArt.view?u=user&t=token&s=salt&id=cover-1&size=512";
        let got = resolve(
            local_active().as_ref(),
            CoverRef::EmbeddedUrl(url.to_string()),
            1920,
        )
        .expect("embedded cover");
        let parsed = reqwest::Url::parse(&got).expect("valid cover URL");

        assert_eq!(
            parsed
                .query_pairs()
                .find_map(|(key, value)| (key == "size").then(|| value.into_owned())),
            Some("1920".to_string())
        );
        assert!(
            parsed
                .query_pairs()
                .any(|(key, value)| key == "t" && value == "token")
        );
        assert!(
            parsed
                .query_pairs()
                .any(|(key, value)| key == "id" && value == "cover-1")
        );
    }

    #[test]
    fn local_artwork_uses_the_shared_cached_protocol() {
        let path = Path::new("/music/album/cover.png");
        for max_width in [80, 1400] {
            let cover =
                from_path(local_active().as_ref(), Some(path), max_width).expect("local cover");
            assert!(
                cover.starts_with("artwork://"),
                "local cover must use the artwork protocol: {cover}"
            );
        }
    }
}
