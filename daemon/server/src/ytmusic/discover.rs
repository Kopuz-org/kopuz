//! YouTube Music Home feed parser. Three shelves come back per page; the
//! section-list-level continuation token feeds the next three.

use reader::models::{ArtistCredit, Track};
use serde_json::{Value, json};

use super::actions;
use super::clients::{ORIGIN_YOUTUBE_MUSIC, WEB_REMIX};
use super::innertube::{http_client, sapisid_hash, signed};
use super::search::album_id as album_id_of;

#[derive(Debug, Clone, PartialEq)]
pub struct DiscoverHome {
    pub shelves: Vec<DiscoverShelf>,
    pub continuation: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DiscoverShelf {
    pub title: String,
    pub strapline: Option<String>,
    pub more: Option<PageLink>,
    pub items: Vec<DiscoverItem>,
    pub layout: ShelfLayout,
    /// More items for this shelf, not more shelves for the page.
    pub continuation: Option<String>,
    /// On a search's All results, the filter showing every result of this kind.
    pub search_filter: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ShelfLayout {
    #[default]
    Carousel,
    Grid,
    /// Song rows with numbers and durations, as an artist's "Top songs".
    List,
    TrackGrid,
    Hero,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageLink {
    pub kind: LinkKind,
    pub id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    Album,
    Artist,
    Playlist,
    Page,
}

impl PageLink {
    /// Albums and playlists open by id whatever the link carries; anything else
    /// with `params` is a view of a page (an artist's "Singles") and opens as one.
    pub fn endpoint(endpoint: &Value) -> Option<Self> {
        let browse = endpoint.get("browseEndpoint")?;
        let id = browse.get("browseId")?.as_str()?;
        let params = browse
            .get("params")
            .and_then(Value::as_str)
            .map(super::browse::decode_percent);
        Some(match params {
            Some(params) if !id.starts_with("MPRE") && !id.starts_with("VL") => Self {
                kind: LinkKind::Page,
                id: super::browse::page_id(id, Some(&params)),
            },
            _ => Self::browse(id),
        })
    }

    /// A playlist keeps its `VL` prefix, which the playlist walk accepts.
    pub fn browse(browse_id: &str) -> Self {
        let kind = match browse_id {
            id if id.starts_with("VL") => LinkKind::Playlist,
            id if id.starts_with("MPRE") => LinkKind::Album,
            id if id.starts_with("UC") => LinkKind::Artist,
            _ => LinkKind::Page,
        };
        Self {
            kind,
            id: browse_id.to_string(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BrowsePage {
    pub header: PageHeader,
    pub title: String,
    pub subtitle: Option<String>,
    pub description: Option<String>,
    pub thumbnail: Option<String>,
    /// The playlist that plays the whole page.
    pub playback_id: Option<String>,
    pub owner: Option<String>,
    /// "6.9M views", where the header counts them.
    pub plays: Option<String>,
    pub chips: Vec<PageChip>,
    pub shelves: Vec<DiscoverShelf>,
    pub continuation: Option<String>,
    pub actions: ItemActions,
    /// Set on a playlist the account owns.
    pub privacy: Option<Privacy>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rating {
    Indifferent,
    Like,
    Dislike,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Privacy {
    Private,
    Unlisted,
    Public,
}

/// `None` means the page offers no such action, or for a state, did not say.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemActions {
    pub rate_ref: Option<String>,
    pub rating: Option<Rating>,
    pub save_ref: Option<String>,
    pub saved: Option<bool>,
    pub follow_ref: Option<String>,
    pub followed: Option<bool>,
    pub history_token: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PageHeader {
    #[default]
    None,
    Title,
    Detail,
    Artist,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageChip {
    pub title: String,
    pub page_id: String,
    pub selected: bool,
}

/// The home feed's browse id, which is also its page id.
pub const HOME: &str = "FEmusic_home";

impl From<DiscoverHome> for BrowsePage {
    fn from(home: DiscoverHome) -> Self {
        Self {
            shelves: home.shelves,
            continuation: home.continuation,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DiscoverItem {
    Song(Box<Track>, ItemActions),
    /// A music video or an upload to YouTube rather than an album track.
    Video(Box<Track>, ItemActions),
    Episode {
        track: Box<Track>,
        browse_id: String,
        /// As the page wrote it ("Feb 25, 2024", "10h ago").
        published: Option<String>,
    },
    Playlist {
        playlist_id: String,
        title: String,
        subtitle: String,
        thumbnail: Option<String>,
        actions: ItemActions,
    },
    Album {
        browse_id: String,
        title: String,
        subtitle: String,
        thumbnail: Option<String>,
        actions: ItemActions,
        explicit: bool,
    },
    Artist {
        channel_id: String,
        name: String,
        subtitle: Option<String>,
        thumbnail: Option<String>,
        actions: ItemActions,
    },
    /// `browse_id` is a page id, params and all.
    Mood {
        browse_id: String,
        title: String,
        thumbnail: Option<String>,
        /// `0xAARRGGBB`
        accent: Option<u32>,
    },
    Podcast {
        browse_id: String,
        title: String,
        subtitle: String,
        thumbnail: Option<String>,
    },
    /// A button to another page, as Explore's New releases.
    Page {
        page_id: String,
        title: String,
    },
}

#[tracing::instrument(name = "yt.discover_home", skip(cookies))]
pub async fn fetch_home(cookies: &str) -> Result<DiscoverHome, String> {
    let body = build_browse_body(Some(HOME));
    let resp = post(
        &format!("{ORIGIN_YOUTUBE_MUSIC}/youtubei/v1/browse?prettyPrint=false"),
        &body,
        cookies,
    )
    .await?;
    Ok(parse_initial(&resp))
}

/// YT InnerTube returns polymorphic arrays where each entry is keyed by
/// which renderer it is (e.g. `{musicResponsiveHeaderRenderer: {...}}`
/// vs `{musicShelfRenderer: {...}}`). Positional indexing into those
/// arrays breaks the moment YT reorders, so every lookup here iterates
/// and dispatches on the renderer key.
///
/// Album browse shape:
///   /contents/twoColumnBrowseResultsRenderer/tabs[i]/tabRenderer
///     /content/sectionListRenderer/contents[j]/musicResponsiveHeaderRenderer
///   …holds title, straplineTextOne (artist + UC… browseEndpoint),
///   subtitle (kind + year), thumbnail, and buttons[] containing a
///   musicPlayButtonRenderer with the album's OLAK5uy_… audio playlist.
///
///   /contents/singleColumnBrowseResultsRenderer/tabs[i]/tabRenderer
///     /content/sectionListRenderer/contents[j]/musicShelfRenderer/contents
///   …each entry is a `musicResponsiveListItemRenderer` with flexColumns:
///     [0] title + watchEndpoint{videoId, playlistId}
///     [1] empty (text: {}) for single-artist albums — fall back to the
///         strapline artist; the per-row column doesn't exist
///     [2] play-count label, never artist
///   plus fixedColumns[0] = "mm:ss" duration and index.runs[0] = track #.
///
/// Track rows carry no thumbnail of their own, so we stamp the header
/// cover onto every track for the typed cover resolver to pick up.
#[derive(Debug, Clone, PartialEq)]
pub struct YtAlbum {
    pub browse_id: String,
    pub title: String,
    pub artist: Option<String>,
    pub artist_id: Option<String>,
    pub year: Option<String>,
    pub kind: Option<crate::source::ReleaseKind>,
    pub description: Option<String>,
    pub thumbnail: Option<String>,
    pub audio_playlist_id: Option<String>,
    pub tracks: Vec<Track>,
    pub actions: ItemActions,
}

pub async fn fetch_album_tracks(browse_id: &str, cookies: &str) -> Result<Vec<Track>, String> {
    fetch_album(browse_id, cookies).await.map(|a| a.tracks)
}

/// `/browse?browseId=UC…` returns a `musicImmersiveHeaderRenderer` at
/// /header (with banner + subscribers + a shuffle play button) and a
/// section list whose entries are either `musicShelfRenderer` (the
/// "Top songs" list) or `musicCarouselShelfRenderer` (Albums / Singles
/// & EPs / Videos / Playlists / From your library / Fans might also
/// like). Carousel tiles are the same `musicTwoRowItemRenderer` shape
/// used in Discover home, so we reuse the existing tile classifier.
#[derive(Debug, Clone, PartialEq)]
pub struct YtArtist {
    pub channel_id: String,
    pub name: String,
    pub subscribers: Option<String>,
    /// "80.8M monthly audience", where the header shows it.
    pub monthly_listeners: Option<String>,
    pub description: Option<String>,
    pub banner_thumbnail: Option<String>,
    /// Playlist refs of the header's Shuffle and Mix, for a playlist radio.
    pub shuffle_ref: Option<String>,
    pub mix_ref: Option<String>,
    pub sections: Vec<DiscoverShelf>,
    pub actions: ItemActions,
}

#[tracing::instrument(name = "yt.fetch_artist", skip(cookies), fields(channel_id = %channel_id))]
pub async fn fetch_artist(channel_id: &str, cookies: &str) -> Result<YtArtist, String> {
    let body = build_browse_body(Some(channel_id));
    let resp = post(
        &format!("{ORIGIN_YOUTUBE_MUSIC}/youtubei/v1/browse?prettyPrint=false"),
        &body,
        cookies,
    )
    .await?;
    let artist = parse_artist(channel_id, &resp);
    // Ghost channels exist: songs (and even the artists search, typed
    // MUSIC_PAGE_TYPE_UNKNOWN) link them, but the browse returns an empty
    // shell — no header, no contents. Failing beats rendering a blank page.
    if artist.name.is_empty() && artist.sections.is_empty() {
        return Err("YouTube Music has no page for this artist".to_string());
    }
    Ok(artist)
}

pub(super) fn parse_artist(channel_id: &str, resp: &Value) -> YtArtist {
    let header = find_artist_header(resp);

    let name = header
        .and_then(|h| runs_text(h, "/title/runs"))
        .unwrap_or_default();
    let subscribers = header.and_then(|h| {
        runs_text(
            h,
            "/subscriptionButton/subscribeButtonRenderer/longSubscriberCountText/runs",
        )
        .or_else(|| runs_text(h, "/subscriberCountText/runs"))
    });
    let monthly_listeners = header.and_then(|h| runs_text(h, "/monthlyListenerCount/runs"));
    let description = header.and_then(|h| runs_text(h, "/description/runs"));
    let banner_thumbnail = header.and_then(best_artist_banner);
    let mix = |button: &str| {
        header?
            .get(button)?
            .pointer("/buttonRenderer/navigationEndpoint/watchEndpoint/playlistId")?
            .as_str()
    };
    let shuffle_ref = mix("playButton")
        .map(|playlist_id| super::mix::artist_shuffle_ref(playlist_id, channel_id));
    let mix_ref = mix("startRadioButton").map(super::mix::issued_mix_ref);

    let mut sections = Vec::new();
    for section in album_section_contents(resp) {
        if let Some(shelf) = parse_artist_carousel(section) {
            sections.push(shelf);
        } else if let Some(shelf) = parse_artist_song_list(section) {
            sections.push(shelf);
        }
    }

    YtArtist {
        channel_id: channel_id.to_string(),
        name,
        subscribers,
        monthly_listeners,
        description,
        banner_thumbnail,
        shuffle_ref,
        mix_ref,
        sections,
        actions: header.map(actions::subscription).unwrap_or_default(),
    }
}

fn find_artist_header(resp: &Value) -> Option<&Value> {
    // The immersive header sits at the root, not in the section list.
    if let Some(h) = resp.pointer("/header/musicImmersiveHeaderRenderer") {
        return Some(h);
    }
    if let Some(h) = resp.pointer("/header/musicVisualHeaderRenderer") {
        return Some(h);
    }
    None
}

/// A channel as its own header names and pictures it.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ChannelHeader {
    pub name: Option<String>,
    /// The square avatar: `foregroundThumbnail` on visual/user-channel headers (their `thumbnail` is the wide banner), plain `thumbnail` on the immersive artist header.
    pub avatar: Option<String>,
}

/// The channel's header, which names the artist and holds the photo the Artists grid shows.
pub async fn artist_header(channel_id: &str, cookies: &str) -> Result<ChannelHeader, String> {
    let body = build_browse_body(Some(channel_id));
    let resp = post(
        &format!("{ORIGIN_YOUTUBE_MUSIC}/youtubei/v1/browse?prettyPrint=false"),
        &body,
        cookies,
    )
    .await?;
    let Some(header) = find_artist_header(&resp) else {
        return Ok(ChannelHeader::default());
    };
    let name = runs_text(header, "/title/runs").filter(|name| !name.trim().is_empty());
    let avatar = [
        "/foregroundThumbnail/musicThumbnailRenderer/thumbnail/thumbnails",
        "/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails",
    ]
    .iter()
    .find_map(|ptr| {
        header
            .pointer(ptr)
            .and_then(|v| v.as_array())
            .and_then(|arr| {
                arr.iter()
                    .max_by_key(|t| t.get("width").and_then(|v| v.as_u64()).unwrap_or(0))
            })
            .and_then(|t| t.get("url").and_then(|u| u.as_str()))
            .map(|s| normalize_yt_thumbnail(s.to_string()))
    });
    Ok(ChannelHeader { name, avatar })
}

fn best_artist_banner(header: &Value) -> Option<String> {
    for ptr in [
        "/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails",
        "/foregroundThumbnail/musicThumbnailRenderer/thumbnail/thumbnails",
    ] {
        if let Some(arr) = header.pointer(ptr).and_then(|v| v.as_array()) {
            let best = arr
                .iter()
                .max_by_key(|t| t.get("width").and_then(|v| v.as_u64()).unwrap_or(0))
                .and_then(|t| t.get("url").and_then(|u| u.as_str()))
                .map(|s| normalize_yt_thumbnail(s.to_string()));
            if best.is_some() {
                return best;
            }
        }
    }
    None
}

/// Carousel shelf — same tile shape (musicTwoRowItemRenderer) as the
/// Discover home parser, so we hand each tile back to `parse_tile`.
fn parse_artist_carousel(section: &Value) -> Option<DiscoverShelf> {
    let shelf = section.get("musicCarouselShelfRenderer")?;
    let header = shelf.pointer("/header/musicCarouselShelfBasicHeaderRenderer");
    let title = header
        .and_then(|h| runs_text(h, "/title/runs"))
        .unwrap_or_default();
    if title.is_empty() {
        return None;
    }
    let strapline = header.and_then(|h| runs_text(h, "/strapline/runs"));
    let more = header.and_then(more_button);
    let items: Vec<DiscoverItem> = shelf
        .get("contents")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(parse_tile).collect())
        .unwrap_or_default();
    if items.is_empty() {
        return None;
    }
    Some(DiscoverShelf {
        title,
        strapline,
        more,
        items,
        layout: ShelfLayout::Carousel,
        continuation: None,
        search_filter: None,
    })
}

fn more_button(header: &Value) -> Option<PageLink> {
    PageLink::endpoint(header.pointer("/moreContentButton/buttonRenderer/navigationEndpoint")?)
}

/// "Top songs" comes back as a list shelf (musicShelfRenderer), not a
/// carousel — rows are `musicResponsiveListItemRenderer` like album
/// tracks. We turn each row into a `DiscoverItem::Song(Track)` so the
/// same `ShelfRow` component renders it as a row of song tiles.
fn parse_artist_song_list(section: &Value) -> Option<DiscoverShelf> {
    let shelf = section.get("musicShelfRenderer")?;
    let title = runs_text(shelf, "/title/runs").unwrap_or_default();
    if title.is_empty() {
        return None;
    }
    let more = shelf
        .pointer("/bottomEndpoint/browseEndpoint/browseId")
        .and_then(|v| v.as_str())
        .map(PageLink::browse);
    let items: Vec<DiscoverItem> = shelf
        .get("contents")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|i| i.get("musicResponsiveListItemRenderer"))
                .filter_map(|row| {
                    let track = parse_artist_song_row(row)?;
                    let actions = actions::track(&row["menu"], &track.id.key());
                    Some(DiscoverItem::Song(Box::new(track), actions))
                })
                .collect()
        })
        .unwrap_or_default();
    if items.is_empty() {
        return None;
    }
    Some(DiscoverShelf {
        title,
        strapline: None,
        more,
        items,
        layout: ShelfLayout::List,
        continuation: None,
        search_filter: None,
    })
}

fn parse_artist_song_row(row: &Value) -> Option<Track> {
    // Classify every flex column by what it carries: the artist Top Songs
    // shelf orders its 4 columns title/artist/play-count/album, so a
    // positional read would take the play count for the album.
    let cols = classify_flex_columns(row);
    let mut video_id: Option<String> = None;
    let mut title = String::new();
    let mut artist = String::new();
    let mut credits: Vec<ArtistCredit> = Vec::new();
    let mut album = String::new();
    let mut album_id = String::new();
    let mut flex_duration: Option<u64> = None;
    let mut plays = None;
    for c in &cols {
        match c {
            RowColumn::Title {
                text,
                video_id: vid,
                ..
            } => {
                if title.is_empty() {
                    title = text.clone();
                }
                if video_id.is_none()
                    && let Some(v) = vid
                {
                    video_id = Some(v.clone());
                }
            }
            RowColumn::Artist {
                text,
                credits: linked,
            } if artist.is_empty() => {
                artist = text.clone();
                credits = linked.clone();
            }
            RowColumn::Album { text, browse_id } if album.is_empty() => {
                album = text.clone();
                album_id = browse_id.as_deref().map(album_id_of).unwrap_or_default();
            }
            RowColumn::Duration { secs } if flex_duration.is_none() => {
                flex_duration = Some(*secs);
            }
            RowColumn::PlayCount { text } if plays.is_none() => plays = Some(text.clone()),
            _ => {}
        }
    }
    let video_id = video_id.or_else(|| {
        row.pointer("/playlistItemData/videoId")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    })?;
    if title.is_empty() {
        return None;
    }
    let duration = fixed_columns_duration(row).or(flex_duration).unwrap_or(0);

    let thumbnail = row
        .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter()
                .max_by_key(|t| t.get("width").and_then(|v| v.as_u64()).unwrap_or(0))
        })
        .and_then(|t| t.get("url").and_then(|u| u.as_str()))
        .map(|s| normalize_yt_thumbnail(s.to_string()));

    let cover = thumbnail.filter(|u| !u.is_empty());
    let artists: Vec<String> = match credits.is_empty() {
        false => credits.iter().map(|c| c.name.clone()).collect(),
        true if artist.is_empty() => Vec::new(),
        true => vec![artist.clone()],
    };
    Some(Track {
        id: super::yt_id(video_id),
        cover,
        album_id,
        title,
        artist,
        album,
        duration,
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
        artists,
        replay_gain: config::ReplayGainInfo::default(),
        counterpart: None,
        credits,
        explicit: super::has_explicit_badge(row),
        plays,
    })
}

#[tracing::instrument(name = "yt.fetch_album", skip(cookies), fields(browse_id = %browse_id))]
pub async fn fetch_album(browse_id: &str, cookies: &str) -> Result<YtAlbum, String> {
    let body = build_browse_body(Some(browse_id));
    let resp = post(
        &format!("{ORIGIN_YOUTUBE_MUSIC}/youtubei/v1/browse?prettyPrint=false"),
        &body,
        cookies,
    )
    .await?;
    Ok(parse_album(browse_id, &resp))
}

pub(super) fn parse_album(browse_id: &str, resp: &Value) -> YtAlbum {
    let sections = album_section_contents(resp);
    let header = find_album_header(resp, &sections);

    let title = header
        .and_then(|h| runs_text(h, "/title/runs"))
        .unwrap_or_default();

    let artist = pick_album_artist(header);
    let year = pick_album_year(header);
    let kind = pick_album_kind(header);
    let description = header.and_then(|h| {
        runs_text(
            h,
            "/description/musicDescriptionShelfRenderer/description/runs",
        )
        .or_else(|| runs_text(h, "/description/runs"))
    });
    let thumbnail = best_album_thumbnail(header).map(normalize_yt_thumbnail);
    let audio_playlist_id_header = header.and_then(find_audio_playlist_id);
    let album_id = super::search::album_browse_id(browse_id)
        .map(|id| album_id_of(&id))
        .unwrap_or_default();

    let mut tracks = Vec::new();
    let mut audio_pid_from_rows: Option<String> = None;
    for section in &sections {
        let Some(items) = section
            .get("musicShelfRenderer")
            .and_then(|s| s.get("contents"))
            .and_then(|v| v.as_array())
        else {
            continue;
        };
        for item in items {
            let Some(row) = item.get("musicResponsiveListItemRenderer") else {
                continue;
            };
            // OLAK… playlist id lives on the Title column's watch
            // endpoint — `classify_flex_columns` pulls it out by name,
            // no /flexColumns/N positional dive.
            if audio_pid_from_rows.is_none() {
                for c in classify_flex_columns(row) {
                    if let RowColumn::Title {
                        playlist_id: Some(pid),
                        ..
                    } = c
                    {
                        audio_pid_from_rows = Some(pid);
                        break;
                    }
                }
            }
            if let Some(track) = parse_album_row(
                row,
                &album_id,
                &title,
                artist.as_ref(),
                thumbnail.as_deref(),
            ) {
                tracks.push(track);
            }
        }
    }

    let audio_playlist_id = audio_playlist_id_header.or(audio_pid_from_rows);
    YtAlbum {
        browse_id: browse_id.to_string(),
        title,
        artist_id: artist.as_ref().and_then(|credit| credit.id.clone()),
        artist: artist.map(|credit| credit.name),
        year,
        kind,
        description,
        thumbnail,
        actions: header
            .map(|h| actions::detail_header(h, audio_playlist_id.as_deref()))
            .unwrap_or_default(),
        audio_playlist_id,
        tracks,
    }
}

/// Every `sectionListRenderer.contents` array reachable from the album
/// response — iterates `tabs[]` looking for `tabRenderer` rather than
/// indexing positionally, and merges in `secondaryContents` (where the
/// track shelf actually lives in the new two-column layout).
fn album_section_contents(resp: &Value) -> Vec<&Value> {
    let mut out = Vec::new();
    for tab_root in [
        resp.pointer("/contents/twoColumnBrowseResultsRenderer/tabs"),
        resp.pointer("/contents/singleColumnBrowseResultsRenderer/tabs"),
    ]
    .into_iter()
    .flatten()
    .filter_map(|v| v.as_array())
    {
        for tab in tab_root {
            let Some(contents) = tab
                .get("tabRenderer")
                .and_then(|t| t.get("content"))
                .and_then(|c| c.get("sectionListRenderer"))
                .and_then(|s| s.get("contents"))
                .and_then(|v| v.as_array())
            else {
                continue;
            };
            out.extend(contents.iter());
        }
    }
    if let Some(sec) = resp
        .pointer("/contents/twoColumnBrowseResultsRenderer/secondaryContents/sectionListRenderer/contents")
        .and_then(|v| v.as_array())
    {
        out.extend(sec.iter());
    }
    out
}

fn find_album_header<'a>(resp: &'a Value, sections: &[&'a Value]) -> Option<&'a Value> {
    // Two-pass: prefer the Responsive header across all
    // sections before falling back to the legacy Detail header. A
    // single-pass interleaved scan would let a stray Detail in
    // section[0] win over a Responsive in section[1] during a YT
    // layout-migration window, silently dropping artist / audio
    // playlist id (Detail header has neither).
    for section in sections {
        if let Some(h) = section.get("musicResponsiveHeaderRenderer") {
            return Some(h);
        }
    }
    for section in sections {
        if let Some(h) = section.get("musicDetailHeaderRenderer") {
            return Some(h);
        }
    }
    // Legacy layout puts the header object at the response root.
    if let Some(header_obj) = resp.pointer("/header").and_then(|v| v.as_object()) {
        for (key, value) in header_obj {
            if key.ends_with("HeaderRenderer") {
                return Some(value);
            }
        }
    }
    None
}

fn pick_album_artist(header: Option<&Value>) -> Option<ArtistCredit> {
    let header = header?;
    // New layout splits these: straplineTextOne is the artist (with a
    // UC… browseEndpoint), subtitle is "<Kind> • <Year>" with no artist.
    let strapline = header
        .pointer("/straplineTextOne/runs")
        .and_then(|v| v.as_array());
    if let Some(runs) = strapline {
        if let Some(credit) = linked_credits(runs).into_iter().next() {
            return Some(credit);
        }
        let named = runs
            .iter()
            .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
            .map(|s| s.trim())
            .find(|s| !s.is_empty() && *s != "•");
        if let Some(name) = named {
            return Some(ArtistCredit::unlinked(name));
        }
    }
    // Legacy layout crammed "<Kind> • <Artist> • <Year>" into subtitle.
    // Use `let else continue` instead of `?` so a single empty/structural
    // run in the middle doesn't abort the whole scan and miss the real
    // artist later in the array.
    let arr = header
        .pointer("/subtitle/runs")
        .and_then(|v| v.as_array())?;
    for r in arr {
        let Some(text) = r.get("text").and_then(|v| v.as_str()) else {
            continue;
        };
        let t = text.trim();
        if t.is_empty() || t == "•" {
            continue;
        }
        if t.len() == 4 && t.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if matches!(
            t,
            "Album" | "Single" | "EP" | "Song" | "Video" | "Audio" | "Playlist"
        ) {
            continue;
        }
        let id = r
            .pointer("/navigationEndpoint/browseEndpoint/browseId")
            .and_then(|v| v.as_str())
            .filter(|id| id.starts_with("UC"));
        return Some(match id {
            Some(id) => ArtistCredit::linked(t, id),
            None => ArtistCredit::unlinked(t),
        });
    }
    None
}

fn pick_album_year(header: Option<&Value>) -> Option<String> {
    let header = header?;
    for ptr in ["/subtitle/runs", "/secondSubtitle/runs"] {
        if let Some(arr) = header.pointer(ptr).and_then(|v| v.as_array()) {
            for r in arr {
                if let Some(t) = r.get("text").and_then(|v| v.as_str()) {
                    let t = t.trim();
                    if t.len() == 4 && t.chars().all(|c| c.is_ascii_digit()) {
                        return Some(t.to_string());
                    }
                }
            }
        }
    }
    None
}

/// The release kind the header's subtitle opens with, in either layout ("Single • 2019", "Album • Artist • 2019").
fn pick_album_kind(header: Option<&Value>) -> Option<crate::source::ReleaseKind> {
    use crate::source::ReleaseKind;
    let first = header?
        .pointer("/subtitle/runs/0/text")
        .and_then(|v| v.as_str())?;
    match first.trim() {
        "Album" => Some(ReleaseKind::Album),
        "Single" => Some(ReleaseKind::Single),
        "EP" => Some(ReleaseKind::Ep),
        "Audiobook" => Some(ReleaseKind::Audiobook),
        _ => None,
    }
}

fn find_audio_playlist_id(header: &Value) -> Option<String> {
    let buttons = header.get("buttons").and_then(|v| v.as_array())?;
    for button in buttons {
        if let Some(pid) = button
            .get("musicPlayButtonRenderer")
            .and_then(|p| p.pointer("/playNavigationEndpoint/watchEndpoint/playlistId"))
            .and_then(|v| v.as_str())
        {
            return Some(pid.to_string());
        }
    }
    None
}

fn best_album_thumbnail(header: Option<&Value>) -> Option<String> {
    let header = header?;
    for ptr in [
        "/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails",
        "/thumbnail/croppedSquareThumbnailRenderer/thumbnail/thumbnails",
    ] {
        if let Some(arr) = header.pointer(ptr).and_then(|v| v.as_array()) {
            let best = arr
                .iter()
                .max_by_key(|t| t.get("width").and_then(|v| v.as_u64()).unwrap_or(0))
                .and_then(|t| t.get("url").and_then(|u| u.as_str()))
                .map(|s| s.to_string());
            if best.is_some() {
                return best;
            }
        }
    }
    None
}

fn parse_album_row(
    row: &Value,
    album_id: &str,
    album_title: &str,
    album_artist: Option<&ArtistCredit>,
    album_thumbnail: Option<&str>,
) -> Option<Track> {
    let cols = classify_flex_columns(row);
    let mut video_id: Option<String> = None;
    let mut title = String::new();
    let mut row_artist: Option<String> = None;
    let mut row_credits: Vec<ArtistCredit> = Vec::new();
    let mut flex_duration: Option<u64> = None;
    let mut plays = None;
    for c in &cols {
        match c {
            RowColumn::Title {
                text,
                video_id: vid,
                ..
            } => {
                if title.is_empty() {
                    title = text.clone();
                }
                if video_id.is_none()
                    && let Some(v) = vid
                {
                    video_id = Some(v.clone());
                }
            }
            RowColumn::Artist {
                text,
                credits: linked,
            } if row_artist.is_none() => {
                row_artist = Some(text.clone());
                row_credits = linked.clone();
            }
            RowColumn::Duration { secs } if flex_duration.is_none() => {
                flex_duration = Some(*secs);
            }
            RowColumn::PlayCount { text } if plays.is_none() => plays = Some(text.clone()),
            _ => {}
        }
    }
    let video_id = video_id.or_else(|| {
        row.pointer("/playlistItemData/videoId")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    })?;
    if title.is_empty() {
        return None;
    }
    let primary_artist = row_artist
        .or_else(|| album_artist.map(|credit| credit.name.clone()))
        .unwrap_or_default();
    let duration = fixed_columns_duration(row).or(flex_duration).unwrap_or(0);
    let track_number = row_index_text(row).and_then(|s| s.parse::<u32>().ok());

    // A row with no artist column of its own belongs to the album's artist.
    let credits: Vec<ArtistCredit> = match (row_credits.is_empty(), album_artist) {
        (false, _) => row_credits,
        (true, Some(credit)) => vec![credit.clone()],
        (true, None) => Vec::new(),
    };
    let artists: Vec<String> = match credits.is_empty() {
        false => credits.iter().map(|c| c.name.clone()).collect(),
        true if primary_artist.is_empty() => Vec::new(),
        true => vec![primary_artist.clone()],
    };
    let cover = album_thumbnail
        .map(|u| u.to_string())
        .filter(|u| !u.is_empty());
    Some(Track {
        id: super::yt_id(video_id),
        cover,
        album_id: album_id.to_string(),
        title,
        artist: primary_artist,
        album: album_title.to_string(),
        duration,
        khz: 0,
        bitrate: 0,
        bit_depth: 0,
        bpm: None,
        track_number,
        disc_number: None,
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        artists,
        replay_gain: config::ReplayGainInfo::default(),
        counterpart: None,
        credits,
        explicit: super::has_explicit_badge(row),
        plays,
    })
}

fn parse_mm_ss(s: &str) -> Option<u64> {
    let mut parts = s.split(':').rev();
    let secs: u64 = parts.next()?.parse().ok()?;
    let mins: u64 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let hours: u64 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    Some(hours * 3600 + mins * 60 + secs)
}

pub async fn fetch_continuation(token: &str, cookies: &str) -> Result<DiscoverHome, String> {
    let body = build_browse_body(None);
    let url = format!(
        "{ORIGIN_YOUTUBE_MUSIC}/youtubei/v1/browse?ctoken={token}&continuation={token}&prettyPrint=false"
    );
    let resp = post(&url, &body, cookies).await?;
    Ok(parse_continuation(&resp))
}

fn build_browse_body(browse_id: Option<&str>) -> Value {
    let client = WEB_REMIX;
    let mut body = json!({
        "context": {
            "client": {
                "clientName": client.client_name,
                "clientVersion": client.version(),
                "hl": "en",
                "gl": "US",
                "userAgent": client.user_agent,
            },
            "user": { "lockedSafetyMode": false },
        },
    });
    if let Some(id) = browse_id {
        body["browseId"] = Value::String(id.to_string());
    }
    body
}

/// Anonymous-friendly POST against the YT browse endpoint. When
/// cookies is None / empty, omits Cookie + SAPISID auth so anonymous
/// YT mode can hit discover/album/artist endpoints. Private surfaces
/// (FEmusic_liked_playlists, the user's library) silently fall back
/// to a sign-in shelf the parsers will surface as empty.
async fn post(url: &str, body: &Value, cookies: &str) -> Result<Value, String> {
    let client = WEB_REMIX;
    let mut req = http_client()
        .post(url)
        .header("User-Agent", client.user_agent)
        .header("Content-Type", "application/json")
        .header("X-Goog-Api-Format-Version", "1")
        .header("X-YouTube-Client-Name", client.client_id)
        .header("X-YouTube-Client-Version", client.version())
        .header("X-Origin", ORIGIN_YOUTUBE_MUSIC)
        .header("Referer", format!("{ORIGIN_YOUTUBE_MUSIC}/"));
    // Attach auth only when we have cookies that actually yield a
    // SAPISIDHASH. Empty cookies (anonymous mode) or a partial/expired
    // jar with no SAPISID both fall through to an anonymous request —
    // discover still returns generic recommendations rather than
    // hard-failing with "SAPISID missing".
    let mut body = body.clone();
    if !cookies.is_empty()
        && let Some(auth) = sapisid_hash(cookies, ORIGIN_YOUTUBE_MUSIC)
    {
        req = signed(req, &mut body, cookies, auth);
    }
    req.json(&body)
        .send()
        .await
        .map_err(|e| format!("discover HTTP: {}", e.without_url()))?
        .error_for_status()
        .map_err(|e| format!("discover HTTP: {}", e.without_url()))?
        .json::<Value>()
        .await
        .map_err(|e| format!("discover JSON: {}", e.without_url()))
}

pub(super) fn parse_initial(resp: &Value) -> DiscoverHome {
    let sections = tab_section_contents(resp, "/contents/singleColumnBrowseResultsRenderer/tabs");
    let continuation = resp
        .pointer("/contents/singleColumnBrowseResultsRenderer/tabs")
        .and_then(|v| v.as_array())
        .and_then(|tabs| {
            tabs.iter().find_map(|tab| {
                first_continuation(
                    tab,
                    "/tabRenderer/content/sectionListRenderer/continuations",
                )
            })
        });
    DiscoverHome {
        shelves: sections.iter().filter_map(|s| parse_shelf(s)).collect(),
        continuation,
    }
}

pub(super) fn parse_continuation(resp: &Value) -> DiscoverHome {
    let contents = resp
        .pointer("/continuationContents/sectionListContinuation/contents")
        .and_then(|v| v.as_array());
    let continuation = first_continuation(
        resp,
        "/continuationContents/sectionListContinuation/continuations",
    );
    DiscoverHome {
        shelves: contents
            .map(|arr| arr.iter().filter_map(parse_shelf).collect())
            .unwrap_or_default(),
        continuation,
    }
}

fn parse_shelf(section: &Value) -> Option<DiscoverShelf> {
    let shelf = section.get("musicCarouselShelfRenderer")?;
    let header = shelf.pointer("/header/musicCarouselShelfBasicHeaderRenderer");
    let title = header
        .and_then(|h| runs_text(h, "/title/runs"))
        .unwrap_or_default();
    if title.is_empty() {
        return None;
    }
    let strapline = header.and_then(|h| runs_text(h, "/strapline/runs"));
    let more = header.and_then(more_button);

    let items: Vec<DiscoverItem> = shelf
        .get("contents")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(parse_tile).collect())
        .unwrap_or_default();

    if items.is_empty() {
        return None;
    }

    Some(DiscoverShelf {
        title,
        strapline,
        more,
        items,
        layout: ShelfLayout::Carousel,
        continuation: None,
        search_filter: None,
    })
}

fn parse_tile(item: &Value) -> Option<DiscoverItem> {
    let r = item.get("musicTwoRowItemRenderer")?;
    let title = runs_text(r, "/title/runs").unwrap_or_default();
    if title.is_empty() {
        return None;
    }
    let subtitle = runs_text(r, "/subtitle/runs").unwrap_or_default();
    let thumbnail = best_thumbnail(r).map(normalize_yt_thumbnail);
    let menu = &r["menu"];

    if let Some(video_id) = r
        .pointer("/navigationEndpoint/watchEndpoint/videoId")
        .and_then(|v| v.as_str())
    {
        let mut track = build_song_track(video_id, &title, &subtitle, thumbnail.as_deref());
        track.explicit = super::has_explicit_badge(r);
        track.plays = subtitle
            .split('•')
            .map(str::trim)
            .find(|part| super::is_count(part))
            .map(str::to_string);
        return Some(DiscoverItem::Song(
            Box::new(track),
            actions::track(menu, video_id),
        ));
    }

    if let Some(playlist_id) = r
        .pointer("/navigationEndpoint/watchPlaylistEndpoint/playlistId")
        .and_then(|v| v.as_str())
    {
        return Some(DiscoverItem::Playlist {
            playlist_id: playlist_id.to_string(),
            title,
            subtitle,
            thumbnail,
            actions: actions::playlist(menu, Some(playlist_id)),
        });
    }

    if let Some(browse_id) = r
        .pointer("/navigationEndpoint/browseEndpoint/browseId")
        .and_then(|v| v.as_str())
    {
        if let Some(rest) = browse_id.strip_prefix("VL") {
            return Some(DiscoverItem::Playlist {
                playlist_id: rest.to_string(),
                title,
                subtitle,
                thumbnail,
                actions: actions::playlist(menu, Some(rest)),
            });
        }
        if browse_id.starts_with("MPRE") {
            return Some(DiscoverItem::Album {
                browse_id: browse_id.to_string(),
                title,
                subtitle,
                thumbnail,
                actions: actions::playlist(
                    menu,
                    actions::overlay_playlist_id(&r["thumbnailOverlay"]),
                ),
                explicit: super::has_explicit_badge(r),
            });
        }
        if browse_id.starts_with("UC") {
            return Some(DiscoverItem::Artist {
                channel_id: browse_id.to_string(),
                name: title,
                subtitle: None,
                thumbnail,
                actions: actions::artist(browse_id),
            });
        }
        if browse_id.starts_with("FEmusic_") {
            let params = r
                .pointer("/navigationEndpoint/browseEndpoint/params")
                .and_then(|v| v.as_str())
                .map(super::browse::decode_percent);
            return Some(DiscoverItem::Mood {
                browse_id: super::browse::page_id(browse_id, params.as_deref()),
                title,
                thumbnail,
                accent: None,
            });
        }
    }

    None
}

fn build_song_track(video_id: &str, title: &str, subtitle: &str, thumbnail: Option<&str>) -> Track {
    // Subtitle for songs/videos is typically "Artist • N views" — take
    // the first run as the primary artist; everything after the first
    // dot is metadata that doesn't belong in the artist field.
    let primary_artist = subtitle.split('•').next().unwrap_or("").trim().to_string();
    let artists = if primary_artist.is_empty() {
        Vec::new()
    } else {
        vec![primary_artist.clone()]
    };
    let cover = thumbnail.map(|u| u.to_string()).filter(|u| !u.is_empty());
    Track {
        id: super::yt_id(video_id),
        cover,
        album_id: String::new(),
        title: title.to_string(),
        artist: primary_artist,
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
        artists,
        replay_gain: config::ReplayGainInfo::default(),
        explicit: false,
        plays: None,
        counterpart: None,
    }
}

fn best_thumbnail(r: &Value) -> Option<String> {
    r.pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails")
        .and_then(|v| v.as_array())
        .and_then(|arr| {
            arr.iter()
                .max_by_key(|t| t.get("width").and_then(|v| v.as_u64()).unwrap_or(0))
        })
        .and_then(|t| t.get("url").and_then(|u| u.as_str()))
        .map(|s| s.to_string())
}

// Every positional /N/ pointer in this module goes through one of these
// helpers, so the parser survives YT reordering a column, a tab or a run.

/// Join every `text` fragment in a runs array. Replaces
/// `.pointer("…/runs/0/text")` reads that silently drop multi-run text.
fn runs_text(v: &Value, pointer: &str) -> Option<String> {
    let arr = v.pointer(pointer).and_then(|x| x.as_array())?;
    let joined: String = arr
        .iter()
        .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
        .collect();
    (!joined.is_empty()).then_some(joined)
}

/// Scan a continuations array for any `nextContinuationData.continuation`
/// token. Replaces `…/continuations/0/nextContinuationData/continuation`.
fn first_continuation(v: &Value, pointer: &str) -> Option<String> {
    let arr = v.pointer(pointer).and_then(|x| x.as_array())?;
    for c in arr {
        if let Some(t) = c
            .pointer("/nextContinuationData/continuation")
            .and_then(|v| v.as_str())
        {
            return Some(t.to_string());
        }
    }
    None
}

/// Iterate every `tabs[].tabRenderer.content.sectionListRenderer.contents`
/// reachable from a tabs root. Replaces `tabs/0/tabRenderer/…`.
fn tab_section_contents<'a>(resp: &'a Value, tabs_pointer: &str) -> Vec<&'a Value> {
    let mut out = Vec::new();
    let Some(tabs) = resp.pointer(tabs_pointer).and_then(|v| v.as_array()) else {
        return out;
    };
    for tab in tabs {
        let Some(contents) = tab
            .get("tabRenderer")
            .and_then(|t| t.get("content"))
            .and_then(|c| c.get("sectionListRenderer"))
            .and_then(|s| s.get("contents"))
            .and_then(|v| v.as_array())
        else {
            continue;
        };
        out.extend(contents.iter());
    }
    out
}

#[derive(Debug, Clone)]
pub(crate) enum RowColumn {
    Title {
        text: String,
        video_id: Option<String>,
        playlist_id: Option<String>,
    },
    Artist {
        text: String,
        credits: Vec<ArtistCredit>,
    },
    Album {
        text: String,
        /// The `MPRE…` release the column links, absent when it links only the album's playlist.
        browse_id: Option<String>,
    },
    Duration {
        secs: u64,
    },
    PlayCount {
        text: String,
    },
    Other,
    Empty,
}

/// Classify each flex column on a `musicResponsiveListItemRenderer` by
/// what it actually carries, identifying columns by endpoint type or
/// text shape — NOT by position. Critical for artist Top Songs rows
/// where the column order is title/artist/play-count/album, not the
/// usual title/artist/album.
/// A column reading "A & B" is two artists; joined, it is one nobody is called.
fn linked_credits(runs: &[Value]) -> Vec<ArtistCredit> {
    runs.iter()
        .filter_map(|run| {
            let name = run.get("text").and_then(|t| t.as_str())?.trim();
            let id = run
                .pointer("/navigationEndpoint/browseEndpoint/browseId")
                .and_then(|v| v.as_str())?;
            (!name.is_empty() && id.starts_with("UC")).then(|| ArtistCredit::linked(name, id))
        })
        .collect()
}

fn classify_flex_columns(row: &Value) -> Vec<RowColumn> {
    let mut out = Vec::new();
    let Some(cols) = row.get("flexColumns").and_then(|v| v.as_array()) else {
        return out;
    };
    for col in cols {
        let Some(runs) = col
            .pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs")
            .and_then(|v| v.as_array())
        else {
            out.push(RowColumn::Empty);
            continue;
        };
        if runs.is_empty() {
            out.push(RowColumn::Empty);
            continue;
        }
        let text: String = runs
            .iter()
            .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
            .collect();
        if text.trim().is_empty() {
            out.push(RowColumn::Empty);
            continue;
        }
        // The title is checked against runs[0] first, where the
        // watchEndpoint lives. A multi-run title with an inline artist
        // mention has no endpoint on run[0], and taking any run's endpoint
        // would tag the column as Artist from run[1] and drop the row.
        let first_nav = runs.first().and_then(|r| r.get("navigationEndpoint"));
        if let Some(nav) = first_nav
            && let Some(vid) = nav
                .pointer("/watchEndpoint/videoId")
                .and_then(|v| v.as_str())
        {
            let pid = nav
                .pointer("/watchEndpoint/playlistId")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            out.push(RowColumn::Title {
                text,
                video_id: Some(vid.to_string()),
                playlist_id: pid,
            });
            continue;
        }
        // Artist / Album: any run carrying a typed browseEndpoint
        // wins. Also recognise the album column's OLAK5uy_… audio
        // playlist endpoint (some artist Top Songs rows link the
        // album cell to its playlist instead of the MPRE browseId).
        let mut classified = false;
        for r in runs {
            let Some(nav) = r.get("navigationEndpoint") else {
                continue;
            };
            if let Some(bid) = nav
                .pointer("/browseEndpoint/browseId")
                .and_then(|v| v.as_str())
            {
                if bid.starts_with("UC") {
                    out.push(RowColumn::Artist {
                        text: text.clone(),
                        credits: linked_credits(runs),
                    });
                    classified = true;
                    break;
                }
                if bid.starts_with("MPRE") {
                    out.push(RowColumn::Album {
                        text: text.clone(),
                        browse_id: Some(bid.to_string()),
                    });
                    classified = true;
                    break;
                }
            }
            if let Some(pid) = nav
                .pointer("/watchPlaylistEndpoint/playlistId")
                .or_else(|| nav.pointer("/watchEndpoint/playlistId"))
                .and_then(|v| v.as_str())
                && pid.starts_with("OLAK5uy_")
            {
                out.push(RowColumn::Album {
                    text: text.clone(),
                    browse_id: None,
                });
                classified = true;
                break;
            }
        }
        if classified {
            continue;
        }
        if let Some(secs) = parse_mm_ss(text.trim()) {
            out.push(RowColumn::Duration { secs });
        } else if is_play_count_text(&text) {
            out.push(RowColumn::PlayCount {
                text: text.trim().to_string(),
            });
        } else {
            out.push(RowColumn::Other);
        }
    }
    out
}

fn is_play_count_text(s: &str) -> bool {
    let lower = s.to_lowercase();
    lower.contains("play") || lower.contains("view") || lower.contains("listener")
}

/// Scan fixedColumns for an mm:ss text. Replaces
/// `/fixedColumns/0/musicResponsiveListItemFixedColumnRenderer/text/runs/0/text`.
fn fixed_columns_duration(row: &Value) -> Option<u64> {
    let cols = row.get("fixedColumns").and_then(|v| v.as_array())?;
    for col in cols {
        // `let else continue` — a textless column (e.g. a like-toggle
        // fixedColumn before the duration column) must not abort the
        // whole scan; iterate until we find one that parses as mm:ss.
        let Some(text) = runs_text(col, "/musicResponsiveListItemFixedColumnRenderer/text/runs")
        else {
            continue;
        };
        if let Some(secs) = parse_mm_ss(text.trim()) {
            return Some(secs);
        }
    }
    None
}

/// Index-shelf row number (e.g. "1") — `index.runs[0].text` is a single
/// run by design; helper exists so future-us doesn't have to remember
/// that and re-introduce a /0 by hand.
fn row_index_text(row: &Value) -> Option<String> {
    runs_text(row, "/index/runs").map(|s| s.trim().to_string())
}

pub(super) fn normalize_yt_thumbnail(url: String) -> String {
    // Photo-CDN URLs end with =wNNN-hNNN-... and accept rewriting to a
    // bigger size. Mix-art URLs (music.youtube.com/image/mixart?r=…)
    // and any other token-style URL can't take that suffix; appending
    // it breaks the request.
    if let Some(idx) = url.rfind("=w")
        && url[idx + 2..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
    {
        return format!("{}=w544-h544-l90-rj", &url[..idx]);
    }
    url
}

/// A comment posted on a YouTube Music track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YtTrackComment {
    pub author: String,
    pub text: String,
    pub published: String,
    pub likes: String,
}

/// Fetch the followed-artist & editorial New Releases feed (`FEmusic_new_releases`)
/// via InnerTube `browse`, preserving every required InnerTube header.
pub async fn fetch_new_releases(cookies: &str) -> Result<DiscoverHome, String> {
    let body = build_browse_body(Some(super::browse::NEW_RELEASES));
    let url = format!("{ORIGIN_YOUTUBE_MUSIC}/youtubei/v1/browse?prettyPrint=false");
    let raw = post(&url, &body, cookies).await?;
    if !cookies.is_empty() && super::innertube::answered_signed_out(&raw) {
        return Err(super::innertube::SIGNED_OUT.to_string());
    }
    Ok(parse_initial(&raw))
}

/// Fetch top comments for a YouTube Music video via InnerTube `next` (preserving all headers).
pub async fn fetch_track_comments(
    video_id: &str,
    cookies: &str,
) -> Result<Vec<YtTrackComment>, String> {
    let mut body = build_browse_body(None);
    body["videoId"] = json!(video_id);
    let url = format!("{ORIGIN_YOUTUBE_MUSIC}/youtubei/v1/next?prettyPrint=false");
    let raw = post(&url, &body, cookies).await?;
    if !cookies.is_empty() && super::innertube::answered_signed_out(&raw) {
        return Err(super::innertube::SIGNED_OUT.to_string());
    }
    let mut out = Vec::new();
    collect_comment_renderers(&raw, &mut out);
    Ok(out)
}

fn collect_comment_renderers(val: &Value, out: &mut Vec<YtTrackComment>) {
    match val {
        Value::Object(map) => {
            if let Some(cr) = map.get("commentRenderer") {
                let author = cr
                    .pointer("/authorText/simpleText")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let text = cr
                    .pointer("/contentText/runs")
                    .and_then(Value::as_array)
                    .map(|runs| {
                        runs.iter()
                            .filter_map(|r| r.get("text").and_then(Value::as_str))
                            .collect::<String>()
                    })
                    .unwrap_or_default();
                let published = cr
                    .pointer("/publishedTimeText/runs/0/text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let likes = cr
                    .pointer("/voteCount/simpleText")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                if !text.trim().is_empty() {
                    out.push(YtTrackComment {
                        author,
                        text,
                        published,
                        likes,
                    });
                }
            }
            for child in map.values() {
                collect_comment_renderers(child, out);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_comment_renderers(item, out);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod link_tests {
    use super::{LinkKind, PageLink};

    #[test]
    fn a_browse_id_says_what_it_opens() {
        let kind = |id: &str| PageLink::browse(id).kind;
        assert_eq!(kind("VLOLAK5uy_x"), LinkKind::Playlist);
        assert_eq!(PageLink::browse("VLOLAK5uy_x").id, "VLOLAK5uy_x");
        assert_eq!(kind("MPREb_x"), LinkKind::Album);
        assert_eq!(kind("UCabc"), LinkKind::Artist);
        assert_eq!(kind("FEmusic_moods_and_genres"), LinkKind::Page);
    }
}

#[cfg(test)]
mod credit_tests {
    use super::{
        RowColumn, classify_flex_columns, parse_album, parse_artist_song_row, pick_album_artist,
        pick_album_kind,
    };
    use serde_json::{Value, json};

    fn title_column() -> Value {
        json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{
            "text": "Song",
            "navigationEndpoint": { "watchEndpoint": { "videoId": "vid" } }
        }] } } })
    }

    #[test]
    fn an_artist_song_files_under_the_release_its_album_column_links() {
        let linked = json!({ "flexColumns": [
            title_column(),
            column(&[("Ada", Some("UCada"))]),
            column(&[("Hits", Some("MPREb_one"))]),
        ] });
        let track = parse_artist_song_row(&linked).expect("a song row");
        assert_eq!(track.album, "Hits");
        assert_eq!(track.album_id, "ytmusic:album:MPREb_one");

        let unlinked =
            json!({ "flexColumns": [title_column(), column(&[("Ada", Some("UCada"))])] });
        let track = parse_artist_song_row(&unlinked).expect("a song row");
        assert_eq!(track.album_id, "");
    }

    #[test]
    fn an_album_page_track_files_under_the_album_it_was_fetched_by() {
        let row = json!({ "musicResponsiveListItemRenderer": {
            "flexColumns": [title_column(), column(&[("Ada", Some("UCada"))])]
        } });
        let resp = json!({ "contents": { "twoColumnBrowseResultsRenderer": {
            "secondaryContents": { "sectionListRenderer": { "contents": [
                { "musicShelfRenderer": { "contents": [row] } }
            ] } }
        } } });
        let album = parse_album("MPREb_one", &resp);
        assert_eq!(album.tracks.len(), 1);
        assert_eq!(album.tracks[0].album_id, "ytmusic:album:MPREb_one");
    }

    fn column(runs: &[(&str, Option<&str>)]) -> Value {
        let runs: Vec<Value> = runs
            .iter()
            .map(|(text, browse)| match browse {
                Some(id) => json!({
                    "text": text,
                    "navigationEndpoint": { "browseEndpoint": { "browseId": id } }
                }),
                None => json!({ "text": text }),
            })
            .collect();
        json!({ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": runs } } })
    }

    /// The joined text is the byline as shown, while each channel stays its own credit.
    #[test]
    fn a_two_artist_column_keeps_each_channel_but_one_joined_name() {
        let row = json!({
            "flexColumns": [column(&[("Ada & Boris", Some("UCada")), ("Boris", Some("UCboris"))])]
        });

        let cols = classify_flex_columns(&row);

        match &cols[0] {
            RowColumn::Artist { text, credits } => {
                assert_eq!(text, "Ada & BorisBoris", "joined text is unchanged");
                let names: Vec<&str> = credits.iter().map(|c| c.name.as_str()).collect();
                assert_eq!(names, ["Ada & Boris", "Boris"]);
                assert_eq!(credits[1].id.as_deref(), Some("UCboris"));
            }
            other => panic!("expected an artist column, got {other:?}"),
        }
    }

    /// Every track on the album inherits this rather than resolving a name.
    #[test]
    fn the_album_strapline_names_the_artist_it_links() {
        let header = json!({
            "straplineTextOne": {
                "runs": [{
                    "text": "Ada",
                    "navigationEndpoint": { "browseEndpoint": { "browseId": "UCada" } }
                }]
            }
        });

        let credit = pick_album_artist(Some(&header)).expect("a strapline artist");

        assert_eq!(credit.name, "Ada");
        assert_eq!(credit.id.as_deref(), Some("UCada"));
    }

    #[test]
    fn an_unlinked_strapline_still_names_the_artist() {
        let header = json!({ "straplineTextOne": { "runs": [{ "text": "Ada" }] } });

        let credit = pick_album_artist(Some(&header)).expect("a strapline artist");

        assert_eq!(credit.name, "Ada");
        assert!(credit.id.is_none());
    }

    #[test]
    fn the_header_subtitle_says_what_kind_of_release_it_is() {
        use crate::source::ReleaseKind;
        let kind = |runs: Value| pick_album_kind(Some(&json!({ "subtitle": { "runs": runs } })));

        assert_eq!(
            kind(json!([{ "text": "Single" }, { "text": " • " }, { "text": "2019" }])),
            Some(ReleaseKind::Single)
        );
        assert_eq!(
            kind(json!([{ "text": "EP" }, { "text": " • " }, { "text": "2021" }])),
            Some(ReleaseKind::Ep)
        );
        assert_eq!(
            kind(json!([{ "text": "Album" }, { "text": " • " }, { "text": "Ada" }])),
            Some(ReleaseKind::Album)
        );
        assert_eq!(kind(json!([{ "text": "2019" }])), None);
    }
}
