//! "Listen on Kopuz" links; Discord buttons take only https, so the website hands the fragment to `kopuz://j/`.
//! `kopuz://s/` links name a track, album or artist instead of carrying ids, so they open on any source.

use std::cmp::Reverse;
use std::time::Duration;

use api::{
    ApiError, ApiEvent, CatalogDetailRequest, CatalogItemKind, Intent, Phase, PlayerCommand,
    PlayerState, QueueContext, QueueMode, SetQueueRequest, SourceInfo,
};
use config::MusicService;
use futures_util::StreamExt;
use server::matching;
use tokio::sync::broadcast;

const SITE: &str = "https://kopuz.moe/j#";
const SCHEME: &str = "kopuz://j/";
const SHARE_SCHEME: &str = "kopuz://s/";
const VERSION: &str = "1";
/// Discord refuses a button whose URL is longer.
const MAX_URL: usize = 512;
/// A link older than this would land somewhere arbitrary in the song, so it starts from the top.
const STALE_SECS: u64 = 12 * 60 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ShareKind {
    Track,
    Album,
    Artist,
}

impl ShareKind {
    fn id(self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Album => "album",
            Self::Artist => "artist",
        }
    }

    fn from_id(raw: &str) -> Option<Self> {
        [Self::Track, Self::Album, Self::Artist]
            .into_iter()
            .find(|kind| kind.id() == raw)
    }
}

/// What a `kopuz://s/` link names; the listener's own source is searched for it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ShareLink {
    kind: ShareKind,
    artist: String,
    /// Empty for an artist.
    title: String,
}

impl ShareLink {
    fn url(&self) -> String {
        format!(
            "{SHARE_SCHEME}{VERSION}/{}/{}/{}",
            self.kind.id(),
            urlencoding::encode(&self.artist),
            urlencoding::encode(&self.title),
        )
    }

    fn parse(link: &str) -> Option<Self> {
        let decode = |raw: &str| Some(urlencoding::decode(raw).ok()?.into_owned());
        let mut parts = strip_link_prefix(link.trim(), SHARE_SCHEME)?.split('/');
        if parts.next()? != VERSION {
            return None;
        }
        let kind = ShareKind::from_id(parts.next()?)?;
        let artist = decode(parts.next()?)?;
        let title = decode(parts.next().unwrap_or_default())?;
        let name = match kind {
            ShareKind::Artist => &artist,
            ShareKind::Track | ShareKind::Album => &title,
        };
        if parts.next().is_some() || name.trim().is_empty() {
            return None;
        }
        Some(Self {
            kind,
            artist,
            title,
        })
    }
}

/// `text` after `prefix` in any case: neither a scheme nor the word after it is case-sensitive.
fn strip_link_prefix<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let (head, rest) = text.split_at_checked(prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then_some(rest)
}

/// The link naming the track with this key, or the album with this id.
pub(crate) async fn share(
    kind: CatalogItemKind,
    id: &str,
    library: &crate::library::LibraryService,
    catalog: &crate::catalog::CatalogService,
) -> Result<String, ApiError> {
    let (kind, artist, title) = match kind {
        CatalogItemKind::Track => {
            let track = match library.track_by_key(id).await {
                Some(track) => track,
                None => catalog
                    .track(id)
                    .await?
                    .ok_or_else(|| ApiError::not_found("no track with that key"))?,
            };
            (ShareKind::Track, track.artist, track.title)
        }
        CatalogItemKind::Album => {
            let (artist, title) = match library.album(id).await? {
                Some(album) => (album.artist, album.title),
                None => {
                    let album = catalog.detail(CatalogDetailRequest::new(kind, id)).await?;
                    (album.subtitle.unwrap_or_default(), album.title)
                }
            };
            (ShareKind::Album, artist, title)
        }
        _ => {
            return Err(ApiError::invalid_input(
                "only a track or an album has a share link",
            ));
        }
    };
    if title.trim().is_empty() {
        return Err(ApiError::invalid_input("it has no title to share it by"));
    }
    let link = ShareLink {
        kind,
        artist,
        title,
    };
    Ok(link.url())
}

/// Where the sharer is in the first song.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// Playing, and at 0:00 at this Unix time.
    Since(u64),
    /// Paused this many seconds in.
    Paused(u64),
}

impl At {
    /// Playing `elapsed_secs` into the song as of now, or paused there.
    pub fn now(elapsed_secs: u64, playing: bool) -> Self {
        match playing {
            true => Self::Since((utils::unix_now() as u64).saturating_sub(elapsed_secs)),
            false => Self::Paused(elapsed_secs),
        }
    }

    /// Milliseconds into the first song to start at, `now` being Unix seconds.
    pub fn position_ms(self, now: u64) -> u64 {
        let secs = match self {
            Self::Since(since) if since > now => 0,
            Self::Since(since) => now - since,
            Self::Paused(secs) => secs,
        };
        if secs > STALE_SECS { 0 } else { secs * 1000 }
    }

    fn encode(self) -> String {
        match self {
            Self::Since(since) => format!("s{since}"),
            Self::Paused(secs) => format!("p{secs}"),
        }
    }

    fn decode(raw: &str) -> Option<Self> {
        let (kind, value) = raw.split_at_checked(1)?;
        let value = value.parse().ok()?;
        match kind {
            "s" => Some(Self::Since(value)),
            "p" => Some(Self::Paused(value)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListenLink {
    pub service: MusicService,
    pub at: At,
    /// The song first, then what follows it; never empty.
    pub keys: Vec<String>,
}

impl ListenLink {
    /// The button's URL with as many of `keys` as fit; `None` when the first is not one a link can carry.
    pub fn url<'a>(
        service: MusicService,
        at: At,
        keys: impl IntoIterator<Item = &'a str>,
    ) -> Option<String> {
        let mut url = format!("{SITE}{VERSION}/{}/{}/", service.id(), at.encode());
        let mut keys = keys.into_iter();
        let first = keys.next().filter(|key| is_key(key))?;
        url.push_str(first);
        for key in keys.filter(|key| is_key(key)) {
            if url.len() + 1 + key.len() > MAX_URL {
                break;
            }
            url.push(',');
            url.push_str(key);
        }
        (url.len() <= MAX_URL).then_some(url)
    }

    /// A link as the website hands it over, as the button carries it, or its bare payload.
    pub fn parse(link: &str) -> Option<Self> {
        let link = link.trim();
        let payload = strip_link_prefix(link, SCHEME)
            .or_else(|| strip_link_prefix(link, SITE))
            .unwrap_or(link)
            .trim_end_matches('/');
        let mut parts = payload.split('/');
        if parts.next()? != VERSION {
            return None;
        }
        let service = MusicService::from_id(parts.next()?)?;
        let at = At::decode(parts.next()?)?;
        let keys: Vec<String> = parts.next()?.split(',').map(str::to_string).collect();
        if parts.next().is_some() || !keys.iter().all(|key| is_key(key)) {
            return None;
        }
        Some(Self { service, at, keys })
    }
}

/// What a link may name: a bare source id, so no key can be read as a path or reach past the fields around it.
fn is_key(key: &str) -> bool {
    (1..=64).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Why a link did not play, as the notice key that says so.
pub(crate) struct Refusal {
    pub notice: &'static str,
    pub error: ApiError,
}

impl Refusal {
    fn new(notice: &'static str, error: ApiError) -> Self {
        Self { notice, error }
    }
}

/// Lookups in flight at once while resolving the queued songs.
const RESOLVING: usize = 6;

/// Switch to a source of the link's service, then play its songs from where the sharer is.
pub(crate) async fn play(
    link: &str,
    sources: &crate::sources::SourceService,
    library: &crate::library::LibraryService,
    catalog: &crate::catalog::CatalogService,
    session: &crate::session::SessionHandle,
) -> Result<(), Refusal> {
    if let Some(shared) = ShareLink::parse(link) {
        return play_shared(shared, library, session).await;
    }
    let link = ListenLink::parse(link).ok_or_else(|| {
        Refusal::new(
            "listen_link_invalid",
            ApiError::invalid_input("not a Listen on Kopuz link"),
        )
    })?;
    let all = sources
        .sources()
        .await
        .map_err(|error| Refusal::new("listen_link_failed", error))?;
    let previous = all
        .iter()
        .find(|source| source.active)
        .map(|source| source.id.clone());
    let candidates: Vec<SourceInfo> = all
        .into_iter()
        .filter(|source| source.service.id == link.service.id())
        .collect();
    let source = candidates
        .iter()
        .find(|source| source.active)
        .or_else(|| {
            candidates
                .iter()
                .find(|source| source.authenticated || source.anonymous)
        })
        .or_else(|| candidates.first())
        .ok_or_else(|| {
            Refusal::new(
                "listen_link_no_source",
                ApiError::not_found(format!("no {} source to play from", link.service.id())),
            )
        })?;
    let switched = !source.active;
    if switched {
        sources
            .switch_source(&source.id)
            .await
            .map_err(|error| Refusal::new("listen_link_failed", error))?;
    }

    let found: Vec<Option<String>> = futures_util::stream::iter(link.keys)
        .map(|key: String| async move {
            match catalog.track(&key).await {
                Ok(Some(_)) => Some(key),
                Ok(None) => None,
                Err(error) => {
                    tracing::debug!(%error, key, "a shared song did not resolve");
                    None
                }
            }
        })
        .buffered(RESOLVING)
        .collect()
        .await;
    if found.first().is_none_or(Option::is_none) {
        if switched
            && let Some(previous) = previous.as_deref()
            && previous != source.id
            && sources
                .sources()
                .await
                .is_ok_and(|list| list.iter().any(|s| s.active && s.id == source.id))
        {
            let _ = sources.switch_source(previous).await;
        }
        return Err(Refusal::new(
            "listen_link_failed",
            ApiError::not_found("the shared song is not on this source"),
        ));
    }
    let keys: Vec<String> = found.into_iter().flatten().collect();
    let first = keys[0].clone();

    let mut events = session.subscribe();
    session
        .set_queue(SetQueueRequest {
            mode: QueueMode::Replace,
            context: QueueContext::Tracks { keys },
            start_index: Some(0),
            shuffle: None,
        })
        .await
        .map_err(|error| Refusal::new("listen_link_failed", error))?;
    if link.at.position_ms(utils::unix_now() as u64) > 0 {
        let state = session.state();
        let expected = if state.track.as_ref().is_some_and(|track| track.key == first) {
            match state.intent {
                Intent::Committed { token } | Intent::Loading { token, .. } => Some(token),
                Intent::Stopped => None,
            }
        } else {
            None
        };
        catch_up(session, &mut events, &first, link.at, expected).await;
    }
    Ok(())
}

/// Play what the active source has under the link's names.
async fn play_shared(
    link: ShareLink,
    library: &crate::library::LibraryService,
    session: &crate::session::SessionHandle,
) -> Result<(), Refusal> {
    let mut failed = None;
    for query in matching::queries(&link.artist, &link.title) {
        let results = match library.search(&query).await {
            Ok(results) => {
                failed = None;
                results
            }
            Err(error) => {
                failed = Some(error);
                continue;
            }
        };
        for context in shared_contexts(&link, &results) {
            let artist = matches!(context, QueueContext::Artist { .. });
            let played = session
                .set_queue(SetQueueRequest {
                    mode: QueueMode::Replace,
                    context,
                    // Only a track names the song to start on; a filter may drop a listing's first.
                    start_index: (link.kind == ShareKind::Track).then_some(0),
                    shuffle: None,
                })
                .await;
            match played {
                Ok(_) => return Ok(()),
                // A streaming source names artists the library does not file; their songs in the results still play.
                Err(error) if artist && error.code == api::ErrorCode::NotFound => {}
                Err(error) => return Err(Refusal::new("listen_link_failed", error)),
            }
        }
    }
    Err(Refusal::new(
        "listen_link_failed",
        failed
            .unwrap_or_else(|| ApiError::not_found("no matching item found on the active source")),
    ))
}

/// What in `results` is the item `link` names, in the order to try; empty when nothing is.
fn shared_contexts(link: &ShareLink, results: &api::SearchResults) -> Vec<QueueContext> {
    let rank = |title: &str, artist: &str| matching::rank(title, artist, &link.title, &link.artist);
    match link.kind {
        ShareKind::Track => results
            .tracks
            .iter()
            .filter_map(|track| Some((rank(&track.title, &track.artist)?, &track.key)))
            .min_by_key(|(rank, _)| Reverse(*rank))
            .map(|(_, key)| QueueContext::Tracks {
                keys: vec![key.clone()],
            })
            .into_iter()
            .collect(),
        ShareKind::Album => {
            let albums = results
                .albums
                .iter()
                .map(|album| (&album.title, &album.artist, &album.id));
            let of_tracks = results
                .tracks
                .iter()
                .filter(|track| !track.album_id.is_empty())
                .map(|track| (&track.album, &track.artist, &track.album_id));
            albums
                .chain(of_tracks)
                .filter_map(|(title, artist, id)| Some((rank(title, artist)?, id)))
                .min_by_key(|(rank, _)| Reverse(*rank))
                .map(|(_, id)| QueueContext::Album { id: id.clone() })
                .into_iter()
                .collect()
        }
        ShareKind::Artist => {
            let name = &link.artist;
            let artist = results
                .tracks
                .iter()
                .flat_map(|track| &track.credits)
                .filter(|credit| matching::same_artist(&credit.name, name))
                .find_map(|credit| credit.key.clone())
                .or_else(|| {
                    results
                        .albums
                        .iter()
                        .filter(|album| matching::same_artist(&album.artist, name))
                        .find_map(|album| album.artist_key.clone())
                })
                .map(|artist| QueueContext::Artist { artist });
            let keys: Vec<String> = results
                .tracks
                .iter()
                .filter(|track| matching::credits_artist(&track.artist, name))
                .map(|track| track.key.clone())
                .collect();
            artist
                .into_iter()
                .chain((!keys.is_empty()).then_some(QueueContext::Tracks { keys }))
                .collect()
        }
    }
}

/// A stream still resolving drops a seek, so this waits for the song's first sound.
const SEEK_PATIENCE: Duration = Duration::from_secs(20);

/// Seek `key` to where the sharer is by now, once it is audibly playing.
async fn catch_up(
    session: &crate::session::SessionHandle,
    events: &mut broadcast::Receiver<ApiEvent>,
    key: &str,
    at: At,
    expected: Option<u64>,
) {
    let sounding_token = |state: &PlayerState| -> Option<u64> {
        if state.track.as_ref().is_none_or(|track| track.key != key)
            || state.phase != Phase::Playing
        {
            return None;
        }
        match state.intent {
            Intent::Committed { token } if expected.is_none_or(|expected| token == expected) => {
                Some(token)
            }
            _ => None,
        }
    };
    let committed = tokio::time::timeout(SEEK_PATIENCE, async {
        loop {
            if let Some(token) = sounding_token(&session.state()) {
                return Some(token);
            }
            if let Err(broadcast::error::RecvError::Closed) = events.recv().await {
                return None;
            }
        }
    })
    .await;
    let Ok(Some(committed_token)) = committed else {
        tracing::debug!("the shared song never started; it plays from the top");
        return;
    };
    let position_ms = at.position_ms(utils::unix_now() as u64);
    if let Err(error) = session
        .player_command(PlayerCommand::Seek {
            position_ms,
            expected_token: Some(committed_token),
        })
        .await
    {
        tracing::debug!(%error, "could not seek to where the sharer is");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_link_reads_back_what_it_names() {
        for (kind, artist, title, url) in [
            (
                ShareKind::Track,
                "Şebnem Ferah",
                "So What / Live?",
                "kopuz://s/1/track/%C5%9Eebnem%20Ferah/So%20What%20%2F%20Live%3F",
            ),
            (ShareKind::Album, "", "100%", "kopuz://s/1/album//100%25"),
            (
                ShareKind::Artist,
                "AC/DC",
                "",
                "kopuz://s/1/artist/AC%2FDC/",
            ),
        ] {
            let link = shared(kind, artist, title);
            assert_eq!(link.url(), url);
            assert_eq!(ShareLink::parse(url), Some(link));
        }
        let artist = Some(shared(ShareKind::Artist, "Ada", ""));
        assert_eq!(ShareLink::parse("KOPUZ://S/1/artist/Ada"), artist);
        for broken in [
            "kopuz://s/1/track/Ada/",
            "kopuz://s/1/artist//Ada",
            "kopuz://s/1/track/Ada/Song/more",
            "kopuz://s/2/track/Ada/Song",
        ] {
            assert_eq!(ShareLink::parse(broken), None, "{broken}");
        }
    }

    fn track(key: &str, title: &str, artist: &str) -> api::TrackInfo {
        api::TrackInfo {
            key: key.into(),
            title: title.into(),
            artist: artist.into(),
            album: format!("{title} LP"),
            album_id: format!("album-{key}"),
            credits: vec![api::ArtistCredit {
                name: artist.into(),
                key: Some(format!("artist-{key}")),
            }],
            ..Default::default()
        }
    }

    fn shared(kind: ShareKind, artist: &str, title: &str) -> ShareLink {
        ShareLink {
            kind,
            artist: artist.into(),
            title: title.into(),
        }
    }

    #[test]
    fn a_share_link_plays_the_item_it_names_or_nothing() {
        let results = api::SearchResults {
            tracks: vec![
                track("other", "Yeniden Doğup Gelsem", "Şebnem Ferah"),
                track("remaster", "Sil Baştan (2015 Remaster)", "Şebnem Ferah"),
                track("exact", "Sil Baştan", "Şebnem Ferah"),
                track("later", "Sil Baştan", "Şebnem Ferah"),
            ],
            ..Default::default()
        };
        let contexts =
            |kind, artist, title| shared_contexts(&shared(kind, artist, title), &results);
        let keys = |keys: &[&str]| QueueContext::Tracks {
            keys: keys.iter().map(|key| key.to_string()).collect(),
        };

        assert_eq!(
            contexts(ShareKind::Track, "Şebnem Ferah", "sil baştan"),
            [keys(&["exact"])]
        );
        assert_eq!(
            contexts(ShareKind::Album, "Şebnem Ferah", "Sil Baştan LP"),
            [QueueContext::Album {
                id: "album-exact".into()
            }]
        );
        assert_eq!(
            contexts(ShareKind::Artist, "Şebnem Ferah", ""),
            [
                QueueContext::Artist {
                    artist: "artist-other".into()
                },
                keys(&["other", "remaster", "exact", "later"])
            ]
        );
        for (kind, artist, title) in [
            (ShareKind::Track, "Şebnem Ferah", "Qxzzv Nonexistent"),
            (ShareKind::Track, "Someone Else", "Sil Baştan"),
            (ShareKind::Track, "", ""),
            (ShareKind::Album, "Şebnem Ferah", "Zzqx No Such Album"),
            (ShareKind::Artist, "Ferah", ""),
        ] {
            assert_eq!(contexts(kind, artist, title), [], "{artist} / {title}");
        }
    }

    #[test]
    fn a_link_reads_back_as_written_from_every_form_it_arrives_in() {
        let url = ListenLink::url(
            MusicService::YtMusic,
            At::Since(1_731_000_000),
            ["dQw4w9WgXcQ", "kJQP7kiw5Fk"],
        )
        .expect("url");
        assert_eq!(
            url,
            "https://kopuz.moe/j#1/ytmusic/s1731000000/dQw4w9WgXcQ,kJQP7kiw5Fk"
        );
        let expected = ListenLink {
            service: MusicService::YtMusic,
            at: At::Since(1_731_000_000),
            keys: vec!["dQw4w9WgXcQ".into(), "kJQP7kiw5Fk".into()],
        };
        let payload = url.strip_prefix(SITE).expect("site prefix");
        assert_eq!(ListenLink::parse(&url), Some(expected.clone()));
        assert_eq!(
            ListenLink::parse(&format!("kopuz://j/{payload}/")),
            Some(expected.clone())
        );
        assert_eq!(
            ListenLink::parse(&format!("KOPUZ://J/{payload}")),
            Some(expected.clone())
        );
        assert_eq!(ListenLink::parse(payload), Some(expected));
    }

    #[test]
    fn the_queue_stops_where_discord_would_refuse_the_url() {
        let keys: Vec<String> = (0..100).map(|n| format!("video{n:06}")).collect();
        let url = ListenLink::url(
            MusicService::YtMusic,
            At::Paused(42),
            keys.iter().map(String::as_str),
        )
        .expect("url");
        assert!(url.len() <= MAX_URL);
        let link = ListenLink::parse(&url).expect("parse");
        assert!(link.keys.len() > 30, "it packs as many as fit");
        assert_eq!(link.keys[..], keys[..link.keys.len()]);
    }

    #[test]
    fn a_key_that_could_be_a_path_or_split_the_fields_is_never_carried() {
        assert_eq!(
            ListenLink::url(MusicService::YtMusic, At::Paused(0), ["/home/a.flac"]),
            None
        );
        let url = ListenLink::url(
            MusicService::YtMusic,
            At::Paused(0),
            ["ok", "a,b", "../x", "fine"],
        )
        .expect("url");
        assert_eq!(
            ListenLink::parse(&url).map(|link| link.keys),
            Some(vec!["ok".to_string(), "fine".to_string()])
        );
        assert_eq!(ListenLink::parse("1/ytmusic/p0/..%2Fx"), None);
        assert_eq!(ListenLink::parse("1/ytmusic/p0/a/b"), None);
        assert_eq!(ListenLink::parse("1/ytmusic/p0/"), None);
        assert_eq!(ListenLink::parse("2/ytmusic/p0/abc"), None);
        assert_eq!(ListenLink::parse("1/nope/p0/abc"), None);
    }

    #[test]
    fn the_position_follows_the_clock_while_playing_and_holds_while_paused() {
        assert_eq!(At::Since(1_000).position_ms(1_090), 90_000);
        assert_eq!(At::Paused(30).position_ms(9_999_999), 30_000);
        assert_eq!(
            At::Since(2_000).position_ms(1_000),
            0,
            "a clock ahead of ours"
        );
        assert_eq!(
            At::Since(0).position_ms(STALE_SECS + 1),
            0,
            "a day-old link"
        );
    }
}
