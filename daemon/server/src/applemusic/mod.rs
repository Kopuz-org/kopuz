pub mod api;
pub mod auth;

pub mod cenc;
pub mod pcm;
pub mod progressive;
pub mod signin;
pub mod stream;
pub mod types;
pub mod widevine;

pub use api::AppleMusicApi;

use std::collections::HashMap;

use config::MusicService;
use reader::models::{ArtistCredit, Track, TrackId};

use crate::source::{PlaylistPage, ReleaseKind, RemoteAlbum};
use crate::ytmusic::discover::{
    BrowsePage, DiscoverItem, DiscoverShelf, ItemActions, LinkKind, PageHeader, PageLink,
    ShelfLayout, YtArtist,
};

pub const ARTIST_VIEW_PREFIX: &str = "am:artist-view:";

pub fn apple_music_id(adam_id: impl Into<String>) -> TrackId {
    TrackId::Server {
        service: MusicService::AppleMusic,
        item_id: adam_id.into(),
    }
}

pub fn artwork_url(template: &str, size: u32) -> String {
    template
        .replace("{w}", &size.to_string())
        .replace("{h}", &size.to_string())
}

pub fn is_catalog_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_digit())
}

pub fn is_library_artist_id(id: &str) -> bool {
    id.starts_with("r.") && id.len() > 2
}

pub fn is_library_album_id(id: &str) -> bool {
    id.starts_with("l.") && id.len() > 2
}

pub fn is_catalog_playlist_id(id: &str) -> bool {
    id.starts_with("pl.") && id.len() > 3
}

pub fn raw_album_id(id: &str) -> &str {
    id.strip_prefix("applemusic:")
        .and_then(|rest| rest.split(':').next())
        .filter(|part| !part.is_empty())
        .unwrap_or(id)
}

pub fn encode_artist_view(artist_id: &str, view: &str) -> String {
    format!("{ARTIST_VIEW_PREFIX}{artist_id}:{view}")
}

pub fn decode_artist_view(id: &str) -> Option<(&str, &str)> {
    let rest = id.strip_prefix(ARTIST_VIEW_PREFIX)?;
    let (artist_id, view) = rest.split_once(':')?;
    (!artist_id.is_empty() && !view.is_empty()).then_some((artist_id, view))
}

pub fn artist_view_default_title(view: &str) -> &'static str {
    match view {
        "latest-release" => "Latest Release",
        "top-songs" => "Top Songs",
        "featured-albums" => "Essential Albums",
        "full-albums" => "Albums",
        "singles" => "Singles & EPs",
        "live-albums" => "Live Albums",
        "compilation-albums" => "Compilations",
        "appears-on-albums" => "Appears On",
        "featured-playlists" => "Playlists",
        "similar-artists" => "Similar Artists",
        _ => "Catalog",
    }
}

/// Strip simple HTML tags and common entities from Apple Music editorial notes.
pub fn strip_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find('>') else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let tag = rest[open + 1..open + close].trim();
        rest = &rest[open + close + 1..];
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect();
        if matches!(
            name.to_ascii_lowercase().as_str(),
            "br" | "p" | "div" | "li"
        ) && !out.is_empty()
            && !out.ends_with('\n')
        {
            out.push('\n');
        }
    }
    out.push_str(rest);

    out.replace("&nbsp;", " ")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .trim()
        .to_string()
}

pub fn editorial_notes_text(notes: &types::EditorialNotes) -> Option<String> {
    [notes.standard.as_deref(), notes.short.as_deref()]
        .into_iter()
        .flatten()
        .map(strip_html)
        .find(|text| !text.is_empty())
}

pub fn editorial_description(
    notes: Option<&types::EditorialNotes>,
    bio: Option<&types::EditorialBio>,
) -> Option<String> {
    let note_standard = notes
        .and_then(|n| n.standard.as_deref())
        .map(strip_html)
        .filter(|s| !s.is_empty());
    if note_standard.is_some() {
        return note_standard;
    }
    let bio_text = bio.and_then(|b| match b {
        types::EditorialBio::Plain(text) => {
            let cleaned = strip_html(text);
            (!cleaned.is_empty()).then_some(cleaned)
        }
        types::EditorialBio::Structured(structured) => editorial_notes_text(structured),
    });
    if bio_text.is_some() {
        return bio_text;
    }
    notes
        .and_then(|n| n.short.as_deref())
        .map(strip_html)
        .filter(|s| !s.is_empty())
}

pub fn artist_banner_url(attrs: &types::CatalogArtistAttributes) -> Option<String> {
    if let Some(artwork) = attrs.artwork.as_ref().filter(|a| !a.url.is_empty()) {
        return Some(artwork_url(&artwork.url, 1200));
    }
    attrs
        .hero
        .iter()
        .flat_map(|hero| hero.content.iter())
        .filter_map(|content| content.artwork.as_ref())
        .find(|artwork| !artwork.url.is_empty())
        .map(|artwork| artwork_url(&artwork.url, 1200))
}

fn normalize_name(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn canonical_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut prev_space = true;
    for ch in name.chars() {
        if ch == '&' {
            if !prev_space {
                out.push(' ');
            }
            out.push_str("and");
            prev_space = false;
        } else if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

fn primary_artist_name(name: &str) -> Option<&str> {
    let lower = name.to_ascii_lowercase();
    for sep in [" feat. ", " ft. ", " featuring ", ", "] {
        if let Some(pos) = lower.find(sep) {
            let head = name[..pos].trim();
            if !head.is_empty() {
                return Some(head);
            }
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ArtistTierMatch {
    None,
    Unique(String),
    Ambiguous,
}

fn match_artist_tier(
    candidates: &[types::ArtistSearchData],
    matches: impl Fn(&types::ArtistSearchData) -> bool,
) -> ArtistTierMatch {
    let mut matched: Option<&str> = None;
    for candidate in candidates {
        if !is_catalog_id(&candidate.id) || !matches(candidate) {
            continue;
        }
        match matched {
            None => matched = Some(candidate.id.as_str()),
            Some(existing) if existing == candidate.id => {}
            Some(_) => return ArtistTierMatch::Ambiguous,
        }
    }
    match matched {
        Some(id) => ArtistTierMatch::Unique(id.to_string()),
        None => ArtistTierMatch::None,
    }
}

fn match_artist_name(name: &str, candidates: &[types::ArtistSearchData]) -> ArtistTierMatch {
    let target_norm = normalize_name(name);
    if target_norm.is_empty() {
        return ArtistTierMatch::None;
    }
    match match_artist_tier(candidates, |c| {
        normalize_name(&c.attributes.name) == target_norm
    }) {
        ArtistTierMatch::None => {}
        resolved => return resolved,
    }

    let target_canon = canonical_name(name);
    if target_canon.is_empty() {
        return ArtistTierMatch::None;
    }
    match_artist_tier(candidates, |c| {
        canonical_name(&c.attributes.name) == target_canon
    })
}

/// Choose the best Apple Music catalog artist id matching `query`, avoiding
/// unrelated fuzzy matches and ambiguous namesakes so uploaded artists fall
/// back to the library view.
pub fn best_artist_match(query: &str, candidates: &[types::ArtistSearchData]) -> Option<String> {
    match match_artist_name(query, candidates) {
        ArtistTierMatch::Unique(id) => return Some(id),
        ArtistTierMatch::Ambiguous => return None,
        ArtistTierMatch::None => {}
    }

    if let Some(primary) = primary_artist_name(query)
        && let ArtistTierMatch::Unique(id) = match_artist_name(primary, candidates)
    {
        return Some(id);
    }

    None
}

/// At most `max` bytes of `s`, backed off to a character boundary.
///
/// For truncating a response body into a log line. Apple's bodies are UTF-8 and
/// routinely non-ASCII — any track title outside Latin-1 will do it — so a plain
/// `&body[..max]` can land inside a character and panic. These call sites are
/// all on error paths, so that panic would replace the diagnostic being written.
pub(crate) fn head(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn credits_from_artist_refs(refs: &[types::ArtistRef], fallback_name: &str) -> Vec<ArtistCredit> {
    if refs.is_empty() {
        return if fallback_name.is_empty() {
            Vec::new()
        } else {
            vec![ArtistCredit::unlinked(fallback_name)]
        };
    }
    let single = refs.len() == 1;
    refs.iter()
        .map(|a| {
            let name = a
                .attributes
                .as_ref()
                .map(|att| att.name.clone())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| {
                    if single && !fallback_name.is_empty() {
                        fallback_name.to_string()
                    } else {
                        "Unknown Artist".to_string()
                    }
                });
            if a.id.is_empty() {
                ArtistCredit::unlinked(name)
            } else {
                ArtistCredit::linked(name, &a.id)
            }
        })
        .collect()
}

/// Convert a catalog track response to a reader::Track.
pub fn track_from_song_data(song: &types::TrackData) -> Track {
    let cover = if !song.attributes.artwork.url.is_empty() {
        Some(artwork_url(&song.attributes.artwork.url, 600))
    } else {
        None
    };

    let credits = credits_from_artist_refs(
        &song.relationships.artists.data,
        &song.attributes.artist_name,
    );
    let artist = if !song.attributes.artist_name.is_empty() {
        song.attributes.artist_name.clone()
    } else if !credits.is_empty() {
        credits
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        String::new()
    };
    let artists: Vec<String> = if credits.is_empty() {
        Vec::new()
    } else {
        credits.iter().map(|c| c.name.clone()).collect()
    };

    let album_id = song
        .relationships
        .albums
        .data
        .first()
        .map(|a| format!("applemusic:{}", a.id))
        .unwrap_or_default();

    Track {
        id: apple_music_id(&song.id),
        cover,
        album_id,
        title: song.attributes.name.clone(),
        artist,
        album: song.attributes.album_name.clone(),
        duration: song.attributes.durationInMillis / 1000,
        khz: 0,
        bitrate: 0,
        bit_depth: 0,
        bpm: None,
        track_number: Some(song.attributes.trackNumber),
        disc_number: Some(song.attributes.discNumber),
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        artists,
        replay_gain: config::ReplayGainInfo::default(),
        counterpart: None,
        credits,
        explicit: song
            .attributes
            .contentRating
            .eq_ignore_ascii_case("explicit"),
        plays: None,
    }
}

/// Convert one row of a library playlist to a reader::Track.
///
/// A library playlist returns *library* songs: the resource id identifies that
/// row — it's what removal has to target, and the same song added twice is two
/// rows with two ids — while playback still needs the catalog Adam ID.
pub fn track_from_playlist_entry(song: &types::TrackData) -> Track {
    let mut track = track_from_song_data(song);
    if let Some(catalog_id) = song
        .attributes
        .playParams
        .as_ref()
        .and_then(|p| p.catalog_id.as_deref())
        .filter(|s| !s.is_empty())
    {
        track.id = apple_music_id(catalog_id);
    }
    track.playlist_item_id = Some(song.id.clone());
    track
}

/// Convert a library song resource to a reader::Track.
/// Uses playParams.catalogId (the Adam ID) when available, falling back to the
/// library ID. The web playback API requires Adam IDs, not library IDs.
pub fn track_from_library_song(song: &types::LibrarySongResource) -> Track {
    let cover = song
        .attributes
        .artwork
        .as_ref()
        .filter(|a| !a.url.is_empty())
        .map(|a| artwork_url(&a.url, 600));

    let playback_id = song
        .attributes
        .playParams
        .as_ref()
        .and_then(|p| p.catalog_id.as_deref())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            song.relationships
                .catalog
                .data
                .first()
                .map(|c| c.id.as_str())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or(&song.id);

    tracing::debug!(
        "am.track_from_library_song: library_id={}, catalog_id={:?}, playback_id={}",
        song.id,
        song.attributes
            .playParams
            .as_ref()
            .and_then(|p| p.catalog_id.as_deref()),
        playback_id
    );

    let album_id = song
        .relationships
        .albums
        .data
        .first()
        .map(|a| format!("applemusic:{}", a.id))
        .unwrap_or_default();

    let catalog_artists = song
        .relationships
        .catalog
        .data
        .first()
        .map(|c| c.relationships.artists.data.as_slice())
        .filter(|list| !list.is_empty());
    let credits = match catalog_artists {
        Some(refs) => credits_from_artist_refs(refs, &song.attributes.artistName),
        None => credits_from_artist_refs(
            &song.relationships.artists.data,
            &song.attributes.artistName,
        ),
    };
    let artists = if credits.is_empty() {
        vec![song.attributes.artistName.clone()]
    } else {
        credits.iter().map(|c| c.name.clone()).collect()
    };

    Track {
        id: apple_music_id(playback_id),
        cover,
        album_id,
        title: song.attributes.name.clone(),
        artist: song.attributes.artistName.clone(),
        album: song.attributes.albumName.clone(),
        duration: song.attributes.durationInMillis / 1000,
        khz: 0,
        bitrate: 0,
        bit_depth: 0,
        bpm: None,
        track_number: Some(song.attributes.trackNumber),
        disc_number: Some(song.attributes.discNumber),
        musicbrainz_release_id: None,
        musicbrainz_recording_id: None,
        musicbrainz_track_id: None,
        playlist_item_id: None,
        credits,
        artists,
        replay_gain: config::ReplayGainInfo::default(),
        explicit: song
            .attributes
            .contentRating
            .eq_ignore_ascii_case("explicit"),
        plays: None,
        counterpart: None,
    }
}

/// Convert a library album resource to a reader::Album.
pub fn album_from_library(album: &types::LibraryAlbumResource) -> reader::Album {
    let artist_id = album
        .relationships
        .catalog
        .data
        .first()
        .and_then(|c| c.relationships.artists.data.first())
        .map(|a| a.id.clone())
        .filter(|id| !id.is_empty())
        .or_else(|| {
            album
                .relationships
                .artists
                .data
                .first()
                .map(|a| a.id.clone())
                .filter(|id| !id.is_empty())
        });

    reader::Album {
        id: format!("applemusic:{}", album.id),
        title: album.attributes.name.clone(),
        artist: album.attributes.artistName.clone(),
        genre: album.attributes.genreNames.join(", "),
        year: album
            .attributes
            .releaseDate
            .split('-')
            .next()
            .and_then(|y| y.parse().ok())
            .unwrap_or(0),
        cover_path: album
            .attributes
            .artwork
            .as_ref()
            .filter(|a| !a.url.is_empty())
            .map(|a| {
                std::path::PathBuf::from(format!(
                    "applemusic:{}:{}",
                    album.id,
                    artwork_url(&a.url, 600)
                ))
            }),
        manual_cover: false,
        artist_key: artist_id.clone(),
        artist_id,
    }
}

fn record_unique_artist_name<'a>(
    by_name: &mut HashMap<String, Option<&'a str>>,
    raw: &str,
    target: Option<&'a str>,
) {
    let key = normalize_name(raw);
    if key.is_empty() {
        return;
    }
    match (by_name.entry(key), target) {
        (std::collections::hash_map::Entry::Vacant(slot), value) => {
            slot.insert(value);
        }
        (std::collections::hash_map::Entry::Occupied(mut slot), Some(cid)) => {
            if *slot.get() != Some(cid) {
                slot.insert(None);
            }
        }
        (std::collections::hash_map::Entry::Occupied(mut slot), None) => {
            slot.insert(None);
        }
    }
}

/// Upgrade library artist ids (`r.…`) and unlinked names on synced albums and
/// tracks to their catalog artist ids, returning artist listings with photos.
pub fn resolve_library_artist_ids(
    albums: &mut [reader::Album],
    tracks: &mut [reader::Track],
    library_artists: &[types::LibraryArtistResource],
) -> Vec<(ArtistCredit, Option<String>)> {
    let mut by_lib_id: HashMap<&str, &str> = HashMap::new();
    let mut by_name: HashMap<String, Option<&str>> = HashMap::new();
    let mut listed = Vec::new();

    for artist in library_artists {
        let catalog = artist.relationships.catalog.data.first();
        let catalog_id = catalog
            .map(|c| c.id.as_str())
            .filter(|id| is_catalog_id(id));
        if let Some(cid) = catalog_id {
            by_lib_id.insert(artist.id.as_str(), cid);
            let name = catalog
                .map(|c| c.attributes.name.as_str())
                .filter(|n| !n.is_empty())
                .unwrap_or(artist.attributes.name.as_str());
            record_unique_artist_name(&mut by_name, name, Some(cid));
            record_unique_artist_name(&mut by_name, &artist.attributes.name, Some(cid));
            let photo = catalog
                .and_then(|c| c.attributes.artwork.as_ref())
                .filter(|a| !a.url.is_empty())
                .or_else(|| {
                    artist
                        .attributes
                        .artwork
                        .as_ref()
                        .filter(|a| !a.url.is_empty())
                })
                .map(|a| artwork_url(&a.url, 600));
            if !name.is_empty() {
                listed.push((ArtistCredit::linked(name, cid), photo));
            }
        } else {
            record_unique_artist_name(&mut by_name, &artist.attributes.name, None);
        }
    }

    let upgrade = |existing_id: Option<&str>, name: &str| -> Option<String> {
        match existing_id.filter(|id| !id.is_empty()) {
            Some(id) => by_lib_id.get(id).copied().map(str::to_string),
            None => by_name
                .get(&normalize_name(name))
                .copied()
                .flatten()
                .map(str::to_string),
        }
    };

    for album in albums {
        if let Some(cid) = upgrade(album.artist_id.as_deref(), &album.artist) {
            album.artist_key = Some(cid.clone());
            album.artist_id = Some(cid);
        }
    }

    for track in tracks {
        for credit in &mut track.credits {
            if let Some(cid) = upgrade(credit.id.as_deref(), &credit.name) {
                credit.key = Some(cid.clone());
                credit.id = Some(cid);
            }
        }
    }

    listed
}

fn release_kind_for(attrs: &types::AlbumAttributes) -> ReleaseKind {
    if attrs.name.ends_with(" - EP") {
        ReleaseKind::Ep
    } else if attrs.isSingle {
        ReleaseKind::Single
    } else {
        ReleaseKind::Album
    }
}

fn album_subtitle(attrs: &types::AlbumAttributes) -> String {
    let year = attrs
        .releaseDate
        .split('-')
        .next()
        .filter(|y| !y.is_empty());
    let kind = if attrs.name.ends_with(" - EP") {
        Some("EP")
    } else if attrs.isSingle {
        Some("Single")
    } else if attrs.isCompilation {
        Some("Compilation")
    } else {
        None
    };
    match (year, kind) {
        (Some(year), Some(kind)) => format!("{year} • {kind}"),
        (Some(year), None) => year.to_string(),
        (None, Some(kind)) => kind.to_string(),
        (None, None) => attrs.artist_name.clone(),
    }
}

pub fn album_to_discover_item(album: &types::AlbumData) -> DiscoverItem {
    let thumbnail = (!album.attributes.artwork.url.is_empty())
        .then(|| artwork_url(&album.attributes.artwork.url, 600));
    DiscoverItem::Album {
        browse_id: album.id.clone(),
        title: album.attributes.name.clone(),
        subtitle: album_subtitle(&album.attributes),
        thumbnail,
        actions: ItemActions::default(),
        explicit: album
            .attributes
            .content_rating
            .eq_ignore_ascii_case("explicit"),
    }
}

pub fn playlist_to_discover_item(playlist: &types::PlaylistData) -> DiscoverItem {
    let thumbnail = playlist
        .attributes
        .artwork
        .as_ref()
        .filter(|a| !a.url.is_empty())
        .map(|a| artwork_url(&a.url, 600));
    let subtitle = if !playlist.attributes.curator_name.is_empty() {
        playlist.attributes.curator_name.clone()
    } else {
        playlist
            .attributes
            .description
            .as_ref()
            .and_then(|d| d.short.as_deref().or(d.standard.as_deref()))
            .map(strip_html)
            .unwrap_or_default()
    };
    DiscoverItem::Playlist {
        playlist_id: playlist.id.clone(),
        title: playlist.attributes.name.clone(),
        subtitle,
        thumbnail,
        actions: ItemActions::default(),
    }
}

pub fn artist_to_discover_item(artist: &types::ArtistSearchData) -> DiscoverItem {
    let thumbnail = artist
        .attributes
        .artwork
        .as_ref()
        .filter(|a| !a.url.is_empty())
        .map(|a| artwork_url(&a.url, 600));
    DiscoverItem::Artist {
        channel_id: artist.id.clone(),
        name: artist.attributes.name.clone(),
        subtitle: None,
        thumbnail,
        actions: ItemActions::default(),
    }
}

fn song_item_with_artist_fallback(
    song: &types::TrackData,
    artist_id: Option<(&str, &str)>,
) -> DiscoverItem {
    let mut track = track_from_song_data(song);
    if let Some((aid, aname)) = artist_id {
        for credit in &mut track.credits {
            if credit.id.is_none() && normalize_name(&credit.name) == normalize_name(aname) {
                credit.id = Some(aid.to_string());
                credit.key = Some(aid.to_string());
            }
        }
    }
    DiscoverItem::Song(Box::new(track), ItemActions::default())
}

fn build_view_shelf<T>(
    artist_id: &str,
    view_name: &str,
    section: Option<&types::ArtistViewSection<T>>,
    layout: ShelfLayout,
    map_item: impl Fn(&T) -> DiscoverItem,
) -> Option<DiscoverShelf> {
    let section = section?;
    if section.data.is_empty() {
        return None;
    }
    let title = if !section.attributes.title.trim().is_empty() {
        section.attributes.title.trim().to_string()
    } else {
        artist_view_default_title(view_name).to_string()
    };
    let more = section
        .next
        .as_deref()
        .map(str::trim)
        .filter(|next| !next.is_empty())
        .map(|_| PageLink {
            kind: LinkKind::Page,
            id: encode_artist_view(artist_id, view_name),
        });
    Some(DiscoverShelf {
        title,
        strapline: None,
        more,
        items: section.data.iter().map(map_item).collect(),
        layout,
        continuation: None,
        search_filter: None,
    })
}

/// Map a full Apple Music catalog artist response into the shared `YtArtist`
/// presentation model with Apple Music's section order.
pub fn artist_to_yt_artist(artist: &types::CatalogArtistData) -> YtArtist {
    let mut sections = Vec::new();
    let views = &artist.views;
    let id = artist.id.as_str();
    let artist_ctx = (!id.is_empty() && !artist.attributes.name.is_empty())
        .then_some((id, artist.attributes.name.as_str()));

    if let Some(shelf) = build_view_shelf(
        id,
        "latest-release",
        views.latest_release.as_ref(),
        ShelfLayout::Carousel,
        album_to_discover_item,
    ) {
        sections.push(shelf);
    }
    if let Some(shelf) = build_view_shelf(
        id,
        "top-songs",
        views.top_songs.as_ref(),
        ShelfLayout::List,
        |song| song_item_with_artist_fallback(song, artist_ctx),
    ) {
        sections.push(shelf);
    }
    if let Some(shelf) = build_view_shelf(
        id,
        "featured-albums",
        views.featured_albums.as_ref(),
        ShelfLayout::Carousel,
        album_to_discover_item,
    ) {
        sections.push(shelf);
    }
    if let Some(shelf) = build_view_shelf(
        id,
        "full-albums",
        views.full_albums.as_ref(),
        ShelfLayout::Carousel,
        album_to_discover_item,
    ) {
        sections.push(shelf);
    }
    if let Some(shelf) = build_view_shelf(
        id,
        "singles",
        views.singles.as_ref(),
        ShelfLayout::Carousel,
        album_to_discover_item,
    ) {
        sections.push(shelf);
    }
    if let Some(shelf) = build_view_shelf(
        id,
        "live-albums",
        views.live_albums.as_ref(),
        ShelfLayout::Carousel,
        album_to_discover_item,
    ) {
        sections.push(shelf);
    }
    if let Some(shelf) = build_view_shelf(
        id,
        "compilation-albums",
        views.compilation_albums.as_ref(),
        ShelfLayout::Carousel,
        album_to_discover_item,
    ) {
        sections.push(shelf);
    }
    if let Some(shelf) = build_view_shelf(
        id,
        "appears-on-albums",
        views.appears_on_albums.as_ref(),
        ShelfLayout::Carousel,
        album_to_discover_item,
    ) {
        sections.push(shelf);
    }
    if let Some(shelf) = build_view_shelf(
        id,
        "featured-playlists",
        views.featured_playlists.as_ref(),
        ShelfLayout::Carousel,
        playlist_to_discover_item,
    ) {
        sections.push(shelf);
    }
    if let Some(shelf) = build_view_shelf(
        id,
        "similar-artists",
        views.similar_artists.as_ref(),
        ShelfLayout::Carousel,
        artist_to_discover_item,
    ) {
        sections.push(shelf);
    }

    YtArtist {
        channel_id: artist.id.clone(),
        name: artist.attributes.name.clone(),
        subscribers: None,
        monthly_listeners: None,
        description: editorial_description(
            artist.attributes.editorial_notes.as_ref(),
            artist.attributes.editorial_bio.as_ref(),
        ),
        banner_thumbnail: artist_banner_url(&artist.attributes),
        shuffle_ref: None,
        mix_ref: None,
        sections,
        actions: ItemActions::default(),
    }
}

pub fn artist_view_to_browse_page(
    view: &str,
    title: &str,
    items: Vec<DiscoverItem>,
    next: Option<String>,
    is_continuation: bool,
) -> BrowsePage {
    let layout = match view {
        "top-songs" => ShelfLayout::List,
        _ => ShelfLayout::Grid,
    };
    let page_title = if !title.trim().is_empty() {
        title.trim().to_string()
    } else {
        artist_view_default_title(view).to_string()
    };
    if is_continuation {
        return BrowsePage {
            shelves: vec![DiscoverShelf {
                title: String::new(),
                strapline: None,
                more: None,
                items,
                layout,
                continuation: next,
                search_filter: None,
            }],
            ..BrowsePage::default()
        };
    }
    BrowsePage {
        header: PageHeader::Title,
        title: page_title,
        shelves: vec![DiscoverShelf {
            title: String::new(),
            strapline: None,
            more: None,
            items,
            layout,
            continuation: next,
            search_filter: None,
        }],
        ..BrowsePage::default()
    }
}

pub fn album_to_remote_album(album: &types::AlbumData) -> RemoteAlbum {
    let album_cover_tile = (!album.attributes.artwork.url.is_empty())
        .then(|| artwork_url(&album.attributes.artwork.url, 600));
    let album_cover_hq = (!album.attributes.artwork.url.is_empty())
        .then(|| artwork_url(&album.attributes.artwork.url, 1200));
    let album_credits = credits_from_artist_refs(
        &album.relationships.artists.data,
        &album.attributes.artist_name,
    );
    let artist_id = album
        .relationships
        .artists
        .data
        .first()
        .map(|a| a.id.clone())
        .filter(|id| !id.is_empty());
    let album_ref_id = format!("applemusic:{}", album.id);
    let tracks = album
        .relationships
        .tracks
        .data
        .iter()
        .map(|song| {
            let mut track = track_from_song_data(song);
            if track.cover.is_none() {
                track.cover = album_cover_tile.clone();
            }
            if track.album_id.is_empty() {
                track.album_id = album_ref_id.clone();
            }
            if track.album.is_empty() {
                track.album = album.attributes.name.clone();
            }
            if track.artist.is_empty() {
                track.artist = album.attributes.artist_name.clone();
            }
            if track.credits.iter().all(|c| c.id.is_none())
                && !album_credits.is_empty()
                && normalize_name(&track.artist) == normalize_name(&album.attributes.artist_name)
            {
                track.credits = album_credits.clone();
                track.artists = album_credits.iter().map(|c| c.name.clone()).collect();
            }
            track
        })
        .collect();

    RemoteAlbum {
        browse_id: album.id.clone(),
        title: album.attributes.name.clone(),
        artist: (!album.attributes.artist_name.is_empty())
            .then(|| album.attributes.artist_name.clone()),
        artist_id,
        year: album
            .attributes
            .releaseDate
            .split('-')
            .next()
            .filter(|y| !y.is_empty())
            .map(str::to_string),
        kind: Some(release_kind_for(&album.attributes)),
        description: album
            .attributes
            .editorial_notes
            .as_ref()
            .and_then(editorial_notes_text),
        thumbnail: album_cover_hq,
        audio_playlist_id: None,
        tracks,
        actions: ItemActions::default(),
    }
}

pub fn catalog_playlist_to_page(page: api::CatalogPlaylistPage) -> PlaylistPage {
    let header = page.header.map(|playlist| {
        let description = playlist.attributes.description.as_ref().and_then(|desc| {
            [desc.standard.as_deref(), desc.short.as_deref()]
                .into_iter()
                .flatten()
                .map(strip_html)
                .find(|text| !text.is_empty())
        });
        let thumbnail = playlist
            .attributes
            .artwork
            .as_ref()
            .filter(|a| !a.url.is_empty())
            .map(|a| artwork_url(&a.url, 1200));
        BrowsePage {
            header: PageHeader::Detail,
            title: playlist.attributes.name,
            owner: (!playlist.attributes.curator_name.is_empty())
                .then_some(playlist.attributes.curator_name),
            description,
            thumbnail,
            ..BrowsePage::default()
        }
    });
    let tracks = page.tracks.iter().map(track_from_song_data).collect();
    PlaylistPage {
        tracks,
        next: page.next,
        header,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A playlist row carries two ids and they aren't interchangeable: the
    /// library id addresses the row (removal needs it), the catalog id is what
    /// plays. Mapping the row id into `Track::id` produces tracks that can't be
    /// streamed; dropping it produces tracks that can't be removed.
    #[test]
    fn a_playlist_entry_keeps_the_row_id_and_plays_the_catalog_id() {
        let entry: types::TrackData = serde_json::from_value(serde_json::json!({
            "id": "i.rowid123",
            "type": "library-songs",
            "attributes": {
                "name": "Kool-Aid",
                "artistName": "Bring Me The Horizon",
                "albumName": "POST HUMAN: NeX GEn",
                "durationInMillis": 208_000,
                "playParams": { "id": "i.rowid123", "kind": "song", "catalogId": "1811922756" }
            }
        }))
        .expect("library song");

        let track = track_from_playlist_entry(&entry);
        assert_eq!(track.id.key(), "1811922756", "playback needs the Adam ID");
        assert_eq!(track.playlist_item_id.as_deref(), Some("i.rowid123"));
        assert_eq!(track.title, "Kool-Aid");
        assert_eq!(track.duration, 208);
    }

    /// A catalog song reached through a playlist has no `catalogId`; its own id
    /// already is one, so it must not be blanked.
    #[test]
    fn a_playlist_entry_without_a_catalog_id_keeps_its_own() {
        let entry: types::TrackData = serde_json::from_value(serde_json::json!({
            "id": "1811922756",
            "type": "songs",
            "attributes": { "name": "Kool-Aid" }
        }))
        .expect("catalog song");

        let track = track_from_playlist_entry(&entry);
        assert_eq!(track.id.key(), "1811922756");
        assert_eq!(track.playlist_item_id.as_deref(), Some("1811922756"));
    }

    #[test]
    fn full_catalog_artist_deserializes_all_views_editorial_notes_and_next_links() {
        let raw: types::CatalogArtistResp = serde_json::from_value(serde_json::json!({
            "data": [{
                "id": "657515",
                "type": "artists",
                "attributes": {
                    "name": "Radiohead",
                    "genreNames": ["Alternative"],
                    "artwork": {
                        "width": 2400,
                        "height": 2400,
                        "url": "https://is1-ssl.mzstatic.com/image/thumb/artist/{w}x{h}bb.jpg"
                    },
                    "editorialNotes": {
                        "standard": "<p>Formed in Oxford, <i>Radiohead</i> reshaped rock &amp; electronic music.</p><br/>Essential listening.",
                        "short": "Oxford art-rock pioneers."
                    }
                },
                "views": {
                    "latest-release": {
                        "attributes": { "title": "Latest Release" },
                        "next": null,
                        "data": [{
                            "id": "1700001",
                            "type": "albums",
                            "attributes": {
                                "name": "KID A MNESIA",
                                "artistName": "Radiohead",
                                "releaseDate": "2021-11-05",
                                "artwork": { "url": "https://is1-ssl.mzstatic.com/a/{w}x{h}bb.jpg" }
                            }
                        }]
                    },
                    "top-songs": {
                        "attributes": { "title": "Top Songs" },
                        "next": "/v1/catalog/us/artists/657515/view/top-songs?offset=10",
                        "data": [{
                            "id": "1097862062",
                            "type": "songs",
                            "attributes": {
                                "name": "Creep",
                                "artistName": "Radiohead",
                                "albumName": "Pablo Honey",
                                "durationInMillis": 238640,
                                "contentRating": "explicit",
                                "artwork": { "url": "https://is1-ssl.mzstatic.com/s/{w}x{h}bb.jpg" }
                            }
                        }]
                    },
                    "featured-albums": {
                        "attributes": { "title": "Essential Albums" },
                        "data": [{
                            "id": "1097861387",
                            "type": "albums",
                            "attributes": {
                                "name": "OK Computer",
                                "artistName": "Radiohead",
                                "releaseDate": "1997-05-21",
                                "artwork": { "url": "https://is1-ssl.mzstatic.com/ok/{w}x{h}bb.jpg" }
                            }
                        }]
                    },
                    "full-albums": {
                        "attributes": { "title": "Albums" },
                        "next": "/v1/catalog/us/artists/657515/view/full-albums?offset=10",
                        "data": [{
                            "id": "1109714933",
                            "type": "albums",
                            "attributes": {
                                "name": "In Rainbows",
                                "artistName": "Radiohead",
                                "releaseDate": "2007-10-10",
                                "artwork": { "url": "https://is1-ssl.mzstatic.com/ir/{w}x{h}bb.jpg" }
                            }
                        }]
                    },
                    "singles": {
                        "attributes": { "title": "Singles & EPs" },
                        "next": "/v1/catalog/us/artists/657515/view/singles?offset=10",
                        "data": [{
                            "id": "111222333",
                            "type": "albums",
                            "attributes": {
                                "name": "Spectre - Single",
                                "artistName": "Radiohead",
                                "releaseDate": "2015-12-25",
                                "isSingle": true,
                                "artwork": { "url": "https://is1-ssl.mzstatic.com/sp/{w}x{h}bb.jpg" }
                            }
                        }]
                    },
                    "live-albums": {
                        "attributes": { "title": "Live Albums" },
                        "data": [{
                            "id": "111222444",
                            "type": "albums",
                            "attributes": {
                                "name": "I Might Be Wrong",
                                "artistName": "Radiohead",
                                "releaseDate": "2001-11-12",
                                "artwork": { "url": "https://is1-ssl.mzstatic.com/live/{w}x{h}bb.jpg" }
                            }
                        }]
                    },
                    "compilation-albums": {
                        "attributes": { "title": "Compilations" },
                        "data": [{
                            "id": "111222555",
                            "type": "albums",
                            "attributes": {
                                "name": "The Best Of",
                                "artistName": "Radiohead",
                                "releaseDate": "2008-06-02",
                                "isCompilation": true,
                                "artwork": { "url": "https://is1-ssl.mzstatic.com/comp/{w}x{h}bb.jpg" }
                            }
                        }]
                    },
                    "appears-on-albums": {
                        "attributes": { "title": "Appears On" },
                        "data": [{
                            "id": "111222666",
                            "type": "albums",
                            "attributes": {
                                "name": "Twilight Soundtrack",
                                "artistName": "Various Artists",
                                "releaseDate": "2008-11-04",
                                "artwork": { "url": "https://is1-ssl.mzstatic.com/app/{w}x{h}bb.jpg" }
                            }
                        }]
                    },
                    "featured-playlists": {
                        "attributes": { "title": "Playlists" },
                        "next": "/v1/catalog/us/artists/657515/view/featured-playlists?offset=10",
                        "data": [{
                            "id": "pl.f4d106fed2bd41149aaacabb233eb5eb",
                            "type": "playlists",
                            "attributes": {
                                "name": "Radiohead Essentials",
                                "curatorName": "Apple Music Alternative",
                                "artwork": { "url": "https://is1-ssl.mzstatic.com/pl/{w}x{h}bb.jpg" }
                            }
                        }]
                    },
                    "similar-artists": {
                        "attributes": { "title": "Similar Artists" },
                        "next": "/v1/catalog/us/artists/657515/view/similar-artists?offset=10",
                        "data": [{
                            "id": "47123955",
                            "type": "artists",
                            "attributes": {
                                "name": "Thom Yorke",
                                "artwork": { "url": "https://is1-ssl.mzstatic.com/ty/{w}x{h}bb.jpg" }
                            }
                        }]
                    }
                }
            }]
        }))
        .expect("full artist parses");

        let artist = artist_to_yt_artist(&raw.data[0]);
        assert_eq!(artist.channel_id, "657515");
        assert_eq!(artist.name, "Radiohead");
        assert_eq!(
            artist.banner_thumbnail.as_deref(),
            Some("https://is1-ssl.mzstatic.com/image/thumb/artist/1200x1200bb.jpg")
        );
        assert_eq!(
            artist.description.as_deref(),
            Some(
                "Formed in Oxford, Radiohead reshaped rock & electronic music.\nEssential listening."
            )
        );

        let titles: Vec<&str> = artist.sections.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Latest Release",
                "Top Songs",
                "Essential Albums",
                "Albums",
                "Singles & EPs",
                "Live Albums",
                "Compilations",
                "Appears On",
                "Playlists",
                "Similar Artists",
            ]
        );

        assert_eq!(artist.sections[0].more, None);
        assert_eq!(artist.sections[1].layout, ShelfLayout::List);
        assert_eq!(
            artist.sections[1].more,
            Some(PageLink {
                kind: LinkKind::Page,
                id: "am:artist-view:657515:top-songs".to_string(),
            })
        );
        match &artist.sections[1].items[0] {
            DiscoverItem::Song(track, _) => {
                assert_eq!(track.id.key(), "1097862062");
                assert!(track.explicit);
                assert_eq!(track.credits[0].id.as_deref(), Some("657515"));
                assert_eq!(track.credits[0].key.as_deref(), Some("657515"));
            }
            other => panic!("expected song item, got {other:?}"),
        }

        assert_eq!(
            artist.sections[3].more,
            Some(PageLink {
                kind: LinkKind::Page,
                id: "am:artist-view:657515:full-albums".to_string(),
            })
        );
        match &artist.sections[4].items[0] {
            DiscoverItem::Album {
                browse_id,
                subtitle,
                ..
            } => {
                assert_eq!(browse_id, "111222333");
                assert_eq!(subtitle, "2015 • Single");
            }
            other => panic!("expected album item, got {other:?}"),
        }
        match &artist.sections[8].items[0] {
            DiscoverItem::Playlist {
                playlist_id,
                title,
                subtitle,
                ..
            } => {
                assert_eq!(playlist_id, "pl.f4d106fed2bd41149aaacabb233eb5eb");
                assert_eq!(title, "Radiohead Essentials");
                assert_eq!(subtitle, "Apple Music Alternative");
            }
            other => panic!("expected playlist item, got {other:?}"),
        }
        match &artist.sections[9].items[0] {
            DiscoverItem::Artist {
                channel_id,
                name,
                thumbnail,
                ..
            } => {
                assert_eq!(channel_id, "47123955");
                assert_eq!(name, "Thom Yorke");
                assert_eq!(
                    thumbnail.as_deref(),
                    Some("https://is1-ssl.mzstatic.com/ty/600x600bb.jpg")
                );
            }
            other => panic!("expected artist item, got {other:?}"),
        }
    }

    #[test]
    fn artist_banner_falls_back_to_hero_and_editorial_bio_plain_string() {
        let raw: types::CatalogArtistData = serde_json::from_value(serde_json::json!({
            "id": "42",
            "type": "artists",
            "attributes": {
                "name": "Solo",
                "editorialBio": "<i>Indie</i> artist.",
                "hero": [{
                    "content": [{
                        "artwork": { "url": "https://is1-ssl.mzstatic.com/hero/{w}x{h}sr.jpg" }
                    }]
                }]
            }
        }))
        .expect("parses");

        let artist = artist_to_yt_artist(&raw);
        assert_eq!(
            artist.banner_thumbnail.as_deref(),
            Some("https://is1-ssl.mzstatic.com/hero/1200x1200sr.jpg")
        );
        assert_eq!(artist.description.as_deref(), Some("Indie artist."));
        assert!(artist.sections.is_empty());
    }

    #[test]
    fn artist_view_browse_page_encodes_and_paginates() {
        let encoded = encode_artist_view("657515", "top-songs");
        assert_eq!(encoded, "am:artist-view:657515:top-songs");
        assert_eq!(decode_artist_view(&encoded), Some(("657515", "top-songs")));
        assert_eq!(decode_artist_view("not-a-view"), None);

        let first = artist_view_to_browse_page(
            "full-albums",
            "Albums",
            Vec::new(),
            Some("/v1/catalog/us/artists/657515/view/full-albums?offset=10".to_string()),
            false,
        );
        assert_eq!(first.header, PageHeader::Title);
        assert_eq!(first.title, "Albums");
        assert_eq!(first.shelves.len(), 1);
        assert_eq!(first.shelves[0].layout, ShelfLayout::Grid);
        assert_eq!(
            first.shelves[0].continuation.as_deref(),
            Some("/v1/catalog/us/artists/657515/view/full-albums?offset=10")
        );

        let cont = artist_view_to_browse_page("top-songs", "", Vec::new(), None, true);
        assert_eq!(cont.header, PageHeader::None);
        assert_eq!(cont.shelves[0].layout, ShelfLayout::List);
        assert_eq!(cont.shelves[0].continuation, None);
    }

    #[test]
    fn catalog_album_maps_tracks_credits_kind_and_editorial_notes() {
        let album: types::AlbumData = serde_json::from_value(serde_json::json!({
            "id": "1097861387",
            "type": "albums",
            "attributes": {
                "name": "OK Computer",
                "artistName": "Radiohead",
                "releaseDate": "1997-05-21",
                "artwork": { "url": "https://is1-ssl.mzstatic.com/ok/{w}x{h}bb.jpg" },
                "editorialNotes": { "short": "A landmark <i>alternative</i> album." }
            },
            "relationships": {
                "artists": {
                    "data": [{ "id": "657515", "type": "artists", "attributes": { "name": "Radiohead" } }]
                },
                "tracks": {
                    "data": [{
                        "id": "1097861394",
                        "type": "songs",
                        "attributes": {
                            "name": "Airbag",
                            "artistName": "Radiohead",
                            "durationInMillis": 284000,
                            "trackNumber": 1,
                            "discNumber": 1
                        }
                    }]
                }
            }
        }))
        .expect("album parses");

        let remote = album_to_remote_album(&album);
        assert_eq!(remote.browse_id, "1097861387");
        assert_eq!(remote.title, "OK Computer");
        assert_eq!(remote.artist.as_deref(), Some("Radiohead"));
        assert_eq!(remote.artist_id.as_deref(), Some("657515"));
        assert_eq!(remote.year.as_deref(), Some("1997"));
        assert_eq!(remote.kind, Some(ReleaseKind::Album));
        assert_eq!(
            remote.description.as_deref(),
            Some("A landmark alternative album.")
        );
        assert_eq!(
            remote.thumbnail.as_deref(),
            Some("https://is1-ssl.mzstatic.com/ok/1200x1200bb.jpg")
        );
        assert_eq!(remote.tracks.len(), 1);
        assert_eq!(remote.tracks[0].id.key(), "1097861394");
        assert_eq!(remote.tracks[0].album_id, "applemusic:1097861387");
        assert_eq!(remote.tracks[0].album, "OK Computer");
        assert_eq!(
            remote.tracks[0].cover.as_deref(),
            Some("https://is1-ssl.mzstatic.com/ok/600x600bb.jpg")
        );
        assert_eq!(remote.tracks[0].credits[0].id.as_deref(), Some("657515"));
    }

    #[test]
    fn catalog_playlist_page_maps_header_tracks_and_cursor() {
        let playlist: types::PlaylistData = serde_json::from_value(serde_json::json!({
            "id": "pl.f4d106fed2bd41149aaacabb233eb5eb",
            "type": "playlists",
            "attributes": {
                "name": "Radiohead Essentials",
                "curatorName": "Apple Music",
                "description": { "standard": "The <b>essential</b> tracks." },
                "artwork": { "url": "https://is1-ssl.mzstatic.com/pl/{w}x{h}bb.jpg" }
            }
        }))
        .expect("playlist parses");
        let track: types::TrackData = serde_json::from_value(serde_json::json!({
            "id": "1097862062",
            "type": "songs",
            "attributes": {
                "name": "Creep",
                "artistName": "Radiohead",
                "durationInMillis": 238000
            }
        }))
        .expect("track parses");

        let page = catalog_playlist_to_page(api::CatalogPlaylistPage {
            header: Some(playlist),
            tracks: vec![track],
            next: Some("/v1/catalog/us/playlists/pl.abc/tracks?offset=100".to_string()),
        });
        assert_eq!(page.tracks.len(), 1);
        assert_eq!(page.tracks[0].id.key(), "1097862062");
        assert_eq!(
            page.next.as_deref(),
            Some("/v1/catalog/us/playlists/pl.abc/tracks?offset=100")
        );
        let header = page.header.expect("header");
        assert_eq!(header.title, "Radiohead Essentials");
        assert_eq!(header.owner.as_deref(), Some("Apple Music"));
        assert_eq!(header.description.as_deref(), Some("The essential tracks."));
        assert_eq!(
            header.thumbnail.as_deref(),
            Some("https://is1-ssl.mzstatic.com/pl/1200x1200bb.jpg")
        );
    }

    #[test]
    fn library_artists_upgrade_library_song_and_album_artist_ids_to_catalog_ids() {
        let library_artist: types::LibraryArtistResource = serde_json::from_value(serde_json::json!({
            "id": "r.LIB123",
            "type": "library-artists",
            "attributes": { "name": "Radiohead" },
            "relationships": {
                "catalog": {
                    "data": [{
                        "id": "657515",
                        "attributes": {
                            "name": "Radiohead",
                            "artwork": { "url": "https://is1-ssl.mzstatic.com/rh/{w}x{h}bb.jpg" }
                        }
                    }]
                }
            }
        }))
        .expect("library artist");
        let library_album: types::LibraryAlbumResource =
            serde_json::from_value(serde_json::json!({
                "id": "l.ALB1",
                "type": "library-albums",
                "attributes": { "name": "OK Computer", "artistName": "Radiohead" },
                "relationships": {
                    "artists": { "data": [{ "id": "r.LIB123" }] }
                }
            }))
            .expect("library album");
        let library_song: types::LibrarySongResource = serde_json::from_value(serde_json::json!({
            "id": "i.SNG1",
            "type": "library-songs",
            "attributes": {
                "name": "Airbag",
                "artistName": "Radiohead",
                "albumName": "OK Computer",
                "playParams": { "catalogId": "1097861394" }
            },
            "relationships": {
                "artists": { "data": [{ "id": "r.LIB123" }] }
            }
        }))
        .expect("library song");

        let mut albums = vec![album_from_library(&library_album)];
        let mut tracks = vec![track_from_library_song(&library_song)];
        assert_eq!(albums[0].artist_id.as_deref(), Some("r.LIB123"));
        assert_eq!(tracks[0].credits[0].id.as_deref(), Some("r.LIB123"));

        let listed = resolve_library_artist_ids(&mut albums, &mut tracks, &[library_artist]);
        assert_eq!(albums[0].artist_id.as_deref(), Some("657515"));
        assert_eq!(albums[0].artist_key.as_deref(), Some("657515"));
        assert_eq!(tracks[0].credits[0].id.as_deref(), Some("657515"));
        assert_eq!(tracks[0].credits[0].key.as_deref(), Some("657515"));
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].0.id.as_deref(), Some("657515"));
        assert_eq!(
            listed[0].1.as_deref(),
            Some("https://is1-ssl.mzstatic.com/rh/600x600bb.jpg")
        );
    }

    #[test]
    fn best_artist_match_handles_exact_canonical_and_rejects_unrelated() {
        let candidates: Vec<types::ArtistSearchData> = serde_json::from_value(serde_json::json!([
            { "id": "100", "attributes": { "name": "Simon & Garfunkel" } },
            { "id": "200", "attributes": { "name": "Radiohead" } },
            { "id": "300", "attributes": { "name": "Garage" } }
        ]))
        .expect("candidates");

        assert_eq!(
            best_artist_match("radiohead", &candidates).as_deref(),
            Some("200")
        );
        assert_eq!(
            best_artist_match("Simon and Garfunkel", &candidates).as_deref(),
            Some("100")
        );
        assert_eq!(
            best_artist_match("Radiohead feat. Guest", &candidates).as_deref(),
            Some("200")
        );
        assert_eq!(best_artist_match("My Garage Band 2024", &candidates), None);
    }

    #[test]
    fn best_artist_match_rejects_ambiguous_namesakes_at_exact_and_canonical_tiers() {
        let exact_ambiguous: Vec<types::ArtistSearchData> =
            serde_json::from_value(serde_json::json!([
                { "id": "500", "attributes": { "name": "Foo" } },
                { "id": "501", "attributes": { "name": "foo" } }
            ]))
            .expect("candidates");
        assert_eq!(best_artist_match("Foo", &exact_ambiguous), None);
        assert_eq!(best_artist_match("Foo feat. Guest", &exact_ambiguous), None);

        let canonical_ambiguous: Vec<types::ArtistSearchData> =
            serde_json::from_value(serde_json::json!([
                { "id": "600", "attributes": { "name": "A & B" } },
                { "id": "601", "attributes": { "name": "A-and-B" } }
            ]))
            .expect("candidates");
        assert_eq!(best_artist_match("A and B", &canonical_ambiguous), None);

        let duplicate_same_id: Vec<types::ArtistSearchData> =
            serde_json::from_value(serde_json::json!([
                { "id": "500", "attributes": { "name": "Foo" } },
                { "id": "500", "attributes": { "name": "FOO" } }
            ]))
            .expect("candidates");
        assert_eq!(
            best_artist_match("Foo", &duplicate_same_id).as_deref(),
            Some("500")
        );
    }

    #[test]
    fn resolve_library_artist_ids_preserves_unlinked_library_id_with_same_name() {
        let linked_artist: types::LibraryArtistResource =
            serde_json::from_value(serde_json::json!({
                "id": "r.A",
                "type": "library-artists",
                "attributes": { "name": "Foo" },
                "relationships": {
                    "catalog": {
                        "data": [{ "id": "100", "attributes": { "name": "Foo" } }]
                    }
                }
            }))
            .expect("linked artist");
        let linked_album: types::LibraryAlbumResource = serde_json::from_value(serde_json::json!({
            "id": "l.A",
            "type": "library-albums",
            "attributes": { "name": "Catalog Album", "artistName": "Foo" },
            "relationships": { "artists": { "data": [{ "id": "r.A" }] } }
        }))
        .expect("linked album");
        let unlinked_album: types::LibraryAlbumResource =
            serde_json::from_value(serde_json::json!({
                "id": "l.B",
                "type": "library-albums",
                "attributes": { "name": "Uploaded Album", "artistName": "Foo" },
                "relationships": { "artists": { "data": [{ "id": "r.B" }] } }
            }))
            .expect("unlinked album");
        let unlinked_song: types::LibrarySongResource = serde_json::from_value(serde_json::json!({
            "id": "i.B",
            "type": "library-songs",
            "attributes": {
                "name": "Uploaded Track",
                "artistName": "Foo",
                "albumName": "Uploaded Album"
            },
            "relationships": { "artists": { "data": [{ "id": "r.B" }] } }
        }))
        .expect("unlinked song");
        let nameless_id_album: types::LibraryAlbumResource =
            serde_json::from_value(serde_json::json!({
                "id": "l.C",
                "type": "library-albums",
                "attributes": { "name": "No Id Album", "artistName": "Foo" }
            }))
            .expect("no-id album");
        let nameless_id_song: types::LibrarySongResource =
            serde_json::from_value(serde_json::json!({
                "id": "i.C",
                "type": "library-songs",
                "attributes": {
                    "name": "No Id Track",
                    "artistName": "Foo",
                    "albumName": "No Id Album"
                }
            }))
            .expect("no-id song");

        let mut albums = vec![
            album_from_library(&linked_album),
            album_from_library(&unlinked_album),
            album_from_library(&nameless_id_album),
        ];
        let mut tracks = vec![
            track_from_library_song(&unlinked_song),
            track_from_library_song(&nameless_id_song),
        ];

        resolve_library_artist_ids(&mut albums, &mut tracks, &[linked_artist]);

        assert_eq!(albums[0].artist_id.as_deref(), Some("100"));
        assert_eq!(albums[0].artist_key.as_deref(), Some("100"));
        assert_eq!(albums[1].artist_id.as_deref(), Some("r.B"));
        assert_eq!(albums[1].artist_key.as_deref(), Some("r.B"));
        assert_eq!(tracks[0].credits[0].id.as_deref(), Some("r.B"));
        assert_eq!(tracks[0].credits[0].key.as_deref(), Some("r.B"));
        assert_eq!(albums[2].artist_id.as_deref(), Some("100"));
        assert_eq!(tracks[1].credits[0].id.as_deref(), Some("100"));
    }

    #[test]
    fn resolve_library_artist_ids_skips_ambiguous_name_upgrade_for_idless_entries() {
        let artist_a: types::LibraryArtistResource = serde_json::from_value(serde_json::json!({
            "id": "r.A",
            "type": "library-artists",
            "attributes": { "name": "Foo" },
            "relationships": {
                "catalog": { "data": [{ "id": "100", "attributes": { "name": "Foo" } }] }
            }
        }))
        .expect("artist a");
        let artist_b: types::LibraryArtistResource = serde_json::from_value(serde_json::json!({
            "id": "r.C",
            "type": "library-artists",
            "attributes": { "name": "Foo" },
            "relationships": {
                "catalog": { "data": [{ "id": "200", "attributes": { "name": "Foo" } }] }
            }
        }))
        .expect("artist b");
        let no_id_album: types::LibraryAlbumResource = serde_json::from_value(serde_json::json!({
            "id": "l.1",
            "type": "library-albums",
            "attributes": { "name": "Ambiguous", "artistName": "Foo" }
        }))
        .expect("album");
        let no_id_song: types::LibrarySongResource = serde_json::from_value(serde_json::json!({
            "id": "i.1",
            "type": "library-songs",
            "attributes": { "name": "Ambiguous Track", "artistName": "Foo", "albumName": "Ambiguous" }
        }))
        .expect("song");

        let mut albums = vec![album_from_library(&no_id_album)];
        let mut tracks = vec![track_from_library_song(&no_id_song)];

        resolve_library_artist_ids(&mut albums, &mut tracks, &[artist_a, artist_b]);

        assert_eq!(albums[0].artist_id, None);
        assert_eq!(albums[0].artist_key, None);
        assert_eq!(tracks[0].credits[0].id, None);
        assert_eq!(tracks[0].credits[0].key, None);
    }
}
