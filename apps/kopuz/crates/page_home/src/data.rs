//! What the shelves hold: every tile derived once per data change, never per frame.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use api::{
    AlbumInfo, AlbumPage, ArtistPage, ArtworkRef, CatalogItem, CatalogItemKind, PlaylistInfo,
    QuickDialItem, TrackInfo, TrackPage,
};
use components::format::t_with;
use components::icons;
use gpui_kit::SharedString;
use store::{Pictured, Route, Target};

/// Recently Added shows a shelf, but untitled albums drop out afterwards.
pub(crate) const RECENTLY_ADDED_WINDOW: u32 = 64;
pub(crate) const RECENT_TRACKS_WINDOW: u32 = 50;

/// How far a shelf reaches. Only the tiles in view are built, so this is reach, not cost.
const SHELF: usize = 18;

/// How many quick-launch entries Speed Dial holds (3 pages of 3x3).
const SPEED_DIAL: usize = 27;

/// Listen Now holds ten albums as cards; its list layout shows the first [`LISTEN_NOW_ROWS`].
const LISTEN_NOW: usize = 10;
pub(crate) const LISTEN_NOW_ROWS: usize = 8;

/// What a tile's play button starts; an artist has no button of its own.
#[derive(Clone)]
pub(crate) enum Play {
    None,
    Album(String),
    Track(String),
    Playlist(String),
    /// A new track radio from this key, whatever is playing.
    Radio(String),
}

/// One card, with everything a frame needs already in the shape the frame wants it.
pub(crate) struct Tile {
    pub key: SharedString,
    pub title: SharedString,
    pub subtitle: SharedString,
    pub artwork: Option<ArtworkRef>,
    // `None` for a track with neither an album nor an artist the daemon keyed.
    pub route: Option<Route>,
    pub target: Target,
    pub play: Play,
    pub round: bool,
    pub placeholder: &'static str,
    pub pictured: Pictured,
}

/// How a shelf is drawn, which follows from what it holds rather than from where it sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    /// Paged 3x3 grid of recent listens and quick picks.
    SpeedDial,
    /// One album across the page, the one the last session was in.
    Featured,
    /// A flat list of equals: a row that glides sideways.
    Row,
    /// The newest session leads, because it is the one most likely wanted back.
    Mosaic,
    /// A ranking, so it is numbered and carries the count it is ranked by.
    Ranked,
}

/// One row of the page, under the name the layout orders it by.
pub(crate) struct Shelf {
    pub name: &'static str,
    // Shared with the carousel, which builds its cards after the page has rendered.
    pub tiles: Rc<[Tile]>,
    pub form: Form,
}

impl Shelf {
    fn new(name: &'static str, tiles: Vec<Tile>) -> Self {
        let form = match name {
            "speed_dial" => Form::SpeedDial,
            "hero" => Form::Featured,
            "jump_back_in" => Form::Mosaic,
            "top_artists" => Form::Ranked,
            _ => Form::Row,
        };
        Self {
            name,
            tiles: tiles.into(),
            form,
        }
    }
}

pub(crate) struct Inputs<'a> {
    pub albums: Option<&'a AlbumPage>,
    pub recently_added: Option<&'a AlbumPage>,
    /// Newest year first, as the daemon sorted them.
    pub new_releases: Option<&'a AlbumPage>,
    pub artists: Option<&'a ArtistPage>,
    pub recents: Option<&'a TrackPage>,
    /// The most-played tracks, in the daemon's own play order, so an artist can be ranked.
    pub played: Option<&'a TrackPage>,
    pub plays: Option<&'a HashMap<String, u64>>,
    pub genre: Option<&'a String>,
    pub playlists: &'a [PlaylistInfo],
    pub for_you: &'a [TrackInfo],
    pub quick_dial: &'a [QuickDialItem],
    pub catalog_history: &'a [CatalogItem],
    pub seed: u64,
}

pub(crate) fn is_unknown_artist(value: &str) -> bool {
    let normalized = value.trim().to_lowercase();
    normalized.is_empty() || normalized == "unknown artist"
}

pub(crate) fn is_unknown_album(value: &str) -> bool {
    let normalized = value.trim().to_lowercase();
    normalized.is_empty() || normalized == "unknown album"
}

fn named(album: &AlbumInfo) -> bool {
    !is_unknown_album(&album.title) && !is_unknown_artist(&album.artist)
}

/// Up to `limit` named albums in the order given.
fn take_named(albums: impl Iterator<Item = AlbumInfo>, limit: usize) -> Vec<AlbumInfo> {
    albums.filter(named).take(limit).collect()
}

pub(crate) fn build(inputs: Inputs<'_>) -> Vec<Shelf> {
    let albums = inputs
        .albums
        .map(|page| page.albums.as_slice())
        .unwrap_or(&[]);
    let by_id: HashMap<&str, &AlbumInfo> = albums
        .iter()
        .map(|album| (album.id.as_str(), album))
        .collect();
    let recents = inputs
        .recents
        .map(|page| page.items.as_slice())
        .unwrap_or(&[]);

    let recently_added = take_named(
        inputs
            .recently_added
            .map(|page| page.albums.clone())
            .unwrap_or_default()
            .into_iter(),
        SHELF,
    );

    let genre = inputs.genre.cloned().unwrap_or_default();
    let mut made_for_you: Vec<AlbumInfo> = if genre.is_empty() {
        Vec::new()
    } else {
        albums
            .iter()
            .filter(|album| album.genre == genre && named(album))
            .cloned()
            .collect()
    };
    shuffle(&mut made_for_you, inputs.seed);
    made_for_you.truncate(SHELF);

    let mut listen_now: Vec<&AlbumInfo> = albums.iter().filter(|album| named(album)).collect();
    // Its own stream, so Listen Now and Made For You do not open on the same albums.
    shuffle(&mut listen_now, inputs.seed.rotate_left(17));
    listen_now.truncate(LISTEN_NOW);

    let new_releases = take_named(
        inputs
            .new_releases
            .map(|page| page.albums.clone())
            .unwrap_or_default()
            .into_iter(),
        SHELF,
    );

    vec![
        Shelf::new(
            "speed_dial",
            speed_dial(
                inputs.quick_dial,
                inputs.catalog_history,
                recents,
                inputs.for_you,
                &recently_added,
                albums,
            ),
        ),
        Shelf::new("for_you", for_you(inputs.for_you)),
        Shelf::new("hero", hero(recents, &by_id).into_iter().collect()),
        Shelf::new("jump_back_in", jump_back_in(recents, &by_id)),
        Shelf::new(
            "listen_now",
            listen_now
                .into_iter()
                .map(|album| album_tile("listen-now", album))
                .collect(),
        ),
        Shelf::new(
            "recently_added",
            recently_added
                .iter()
                .map(|album| album_tile("recently-added", album))
                .collect(),
        ),
        Shelf::new(
            "new_releases",
            new_releases
                .iter()
                .map(|album| album_tile("new-releases", album))
                .collect(),
        ),
        Shelf::new(
            "made_for_you",
            made_for_you
                .iter()
                .map(|album| album_tile("made-for-you", album))
                .collect(),
        ),
        Shelf::new(
            "top_artists",
            top_artists(inputs.played, inputs.plays, inputs.artists),
        ),
        Shelf::new(
            "your_playlists",
            inputs
                .playlists
                .iter()
                .rev()
                .take(SHELF)
                .map(playlist_tile)
                .collect(),
        ),
        Shelf::new("recently_played", recently_played(recents)),
    ]
}

fn speed_dial(
    quick_dial: &[QuickDialItem],
    history: &[CatalogItem],
    recents: &[TrackInfo],
    for_you: &[TrackInfo],
    recently_added: &[AlbumInfo],
    albums: &[AlbumInfo],
) -> Vec<Tile> {
    let mut seen = HashSet::new();
    let mut tiles = Vec::new();
    for item in quick_dial {
        if tiles.len() >= SPEED_DIAL {
            break;
        }
        let tile = match item {
            QuickDialItem::Album(album) => {
                if !named(album) || !seen.insert(format!("a:{}", album.id)) {
                    None
                } else {
                    Some(album_tile("speed-dial", album))
                }
            }
            QuickDialItem::Track(track) => {
                if track.title.trim().is_empty() || !seen.insert(format!("t:{}", track.key)) {
                    None
                } else {
                    Some(track_dial_tile(track))
                }
            }
            QuickDialItem::Catalog(catalog) => catalog_dial_tile(catalog, &mut seen),
        };
        if let Some(tile) = tile {
            tiles.push(tile);
        }
    }
    for item in history {
        if tiles.len() >= SPEED_DIAL {
            break;
        }
        let Some(tile) = catalog_dial_tile(item, &mut seen) else {
            continue;
        };
        tiles.push(tile);
    }
    for track in recents.iter().chain(for_you.iter()) {
        if tiles.len() >= SPEED_DIAL {
            break;
        }
        if track.title.trim().is_empty() || !seen.insert(format!("t:{}", track.key)) {
            continue;
        }
        tiles.push(track_dial_tile(track));
    }
    for album in recently_added
        .iter()
        .chain(albums.iter().filter(|a| named(a)))
    {
        if tiles.len() >= SPEED_DIAL {
            break;
        }
        if !seen.insert(format!("a:{}", album.id)) {
            continue;
        }
        tiles.push(album_tile("speed-dial", album));
    }
    tiles
}

fn catalog_dial_tile(item: &CatalogItem, seen: &mut HashSet<String>) -> Option<Tile> {
    if item.title.trim().is_empty() {
        return None;
    }
    if let Some(track) = &item.track {
        if !seen.insert(format!("t:{}", track.key)) {
            return None;
        }
        return Some(track_dial_tile(track));
    }
    let subtitle: SharedString = item.subtitle.clone().unwrap_or_default().into();
    match item.kind {
        CatalogItemKind::Album => {
            if !seen.insert(format!("a:{}", item.id)) {
                return None;
            }
            Some(Tile {
                key: SharedString::from(format!("speed-dial-album-{}", item.id)),
                title: item.title.clone().into(),
                subtitle: subtitle.clone(),
                artwork: item.artwork.clone(),
                route: Some(Route::Album(item.id.clone().into())),
                target: Target::Album {
                    id: item.id.clone().into(),
                    title: item.title.clone().into(),
                },
                play: Play::Album(item.id.clone()),
                round: false,
                placeholder: icons::DISC,
                pictured: Pictured::Album {
                    artist: subtitle,
                    title: item.title.clone().into(),
                },
            })
        }
        CatalogItemKind::Playlist => {
            if !seen.insert(format!("p:{}", item.id)) {
                return None;
            }
            Some(Tile {
                key: SharedString::from(format!("speed-dial-playlist-{}", item.id)),
                title: item.title.clone().into(),
                subtitle,
                artwork: item.artwork.clone(),
                route: Some(Route::DiscoverPlaylist {
                    id: item.id.clone().into(),
                    title: item.title.clone().into(),
                }),
                target: Target::Playlist {
                    id: item.id.clone().into(),
                    name: item.title.clone().into(),
                },
                play: Play::Playlist(item.id.clone()),
                round: false,
                placeholder: icons::LIST,
                pictured: Pictured::Playlist(item.title.clone().into()),
            })
        }
        _ => None,
    }
}

fn track_dial_tile(track: &TrackInfo) -> Tile {
    let route = match track.album_id.is_empty() {
        false => Some(Route::Album(track.album_id.clone().into())),
        true => Route::artist_of(track),
    };
    Tile {
        key: SharedString::from(format!("speed-dial-track-{}", track.key)),
        title: track.title.clone().into(),
        subtitle: track.artist.clone().into(),
        artwork: track.artwork.clone(),
        route,
        target: Target::track(track.key.clone(), track.title.clone()),
        play: Play::Track(track.key.clone()),
        round: false,
        placeholder: icons::MUSIC,
        pictured: Pictured::Track {
            artist: track.artist.clone().into(),
            title: track.title.clone().into(),
        },
    }
}

fn album_tile(scope: &str, album: &AlbumInfo) -> Tile {
    Tile {
        key: SharedString::from(format!("{scope}-{}", album.id)),
        title: album.title.clone().into(),
        subtitle: album.artist.clone().into(),
        artwork: album.artwork.clone(),
        route: Some(Route::Album(album.id.clone().into())),
        target: Target::Album {
            id: album.id.clone().into(),
            title: album.title.clone().into(),
        },
        play: Play::Album(album.id.clone()),
        round: false,
        placeholder: icons::DISC,
        pictured: Pictured::Album {
            artist: album.artist.clone().into(),
            title: album.title.clone().into(),
        },
    }
}

/// The album of the newest recent track filed under one, billed to the album's artist where it names one.
fn hero(recents: &[TrackInfo], by_id: &HashMap<&str, &AlbumInfo>) -> Option<Tile> {
    recents.iter().find_map(|track| {
        if track.album_id.trim().is_empty() {
            return None;
        }
        let album = by_id.get(track.album_id.as_str()).copied();
        let title = album.map_or(track.album.as_str(), |album| album.title.as_str());
        if is_unknown_album(title) {
            return None;
        }
        let artist = album
            .map(|album| album.artist.as_str())
            .filter(|artist| !is_unknown_artist(artist))
            .unwrap_or(track.artist.as_str());
        // The albums read lags the recents one, and not every album row has art of its own.
        let artwork = album
            .and_then(|album| album.artwork.clone())
            .or_else(|| track.artwork.clone());
        Some(Tile {
            key: SharedString::from(format!("hero-{}", track.album_id)),
            title: title.to_string().into(),
            subtitle: artist.to_string().into(),
            artwork,
            route: Some(Route::Album(track.album_id.clone().into())),
            target: Target::Album {
                id: track.album_id.clone().into(),
                title: title.to_string().into(),
            },
            play: Play::Album(track.album_id.clone()),
            round: false,
            placeholder: icons::DISC,
            pictured: Pictured::Album {
                artist: artist.to_string().into(),
                title: title.to_string().into(),
            },
        })
    })
}

/// The albums the last listening session was in, newest first, one tile per album.
fn jump_back_in(recents: &[TrackInfo], by_id: &HashMap<&str, &AlbumInfo>) -> Vec<Tile> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for track in recents {
        if track.title.trim().is_empty() {
            continue;
        }
        let album = by_id.get(track.album_id.as_str()).copied();
        match album {
            Some(album) if !named(album) => continue,
            Some(album) if !seen.insert(album.id.clone()) => continue,
            None if is_unknown_artist(&track.artist) => continue,
            _ => {}
        }
        out.push(match album {
            // The menu is the track's that put the album here, so it can start a radio or be shared.
            Some(album) => Tile {
                target: Target::track(track.key.clone(), track.title.clone()),
                ..album_tile("jump-back-in", album)
            },
            // A single, or anything the library holds no album row for, stands as the track it is.
            None => track_tile("jump-back-in", track),
        });
        if out.len() >= SHELF {
            break;
        }
    }
    out
}

/// Every recent track in the order it was played, so a one-off song is still findable.
fn recently_played(recents: &[TrackInfo]) -> Vec<Tile> {
    recents
        .iter()
        .filter(|track| !track.title.trim().is_empty())
        .take(SHELF)
        .map(|track| track_tile("recently-played", track))
        .collect()
}

/// The daemon's mix as it came, each tile starting a radio of its own rather than the row as a queue.
fn for_you(tracks: &[TrackInfo]) -> Vec<Tile> {
    tracks
        .iter()
        .map(|track| Tile {
            route: None,
            play: Play::Radio(track.key.clone()),
            ..track_tile("for-you", track)
        })
        .collect()
}

fn track_tile(scope: &str, track: &TrackInfo) -> Tile {
    // Without an album row there is no album page to open, so the tile goes to the artist.
    let route = match track.album_id.is_empty() {
        false => Some(Route::Album(track.album_id.clone().into())),
        true => Route::artist_of(track),
    };
    Tile {
        key: SharedString::from(format!("{scope}-{}", track.uid)),
        title: track.title.clone().into(),
        subtitle: track.artist.clone().into(),
        artwork: track.artwork.clone(),
        route,
        target: Target::track(track.key.clone(), track.title.clone()),
        play: Play::Track(track.key.clone()),
        round: false,
        placeholder: icons::MUSIC,
        pictured: Pictured::Track {
            artist: track.artist.clone().into(),
            title: track.title.clone().into(),
        },
    }
}

fn playlist_tile(playlist: &PlaylistInfo) -> Tile {
    Tile {
        key: SharedString::from(format!("playlist-{}", playlist.id)),
        title: playlist.name.clone().into(),
        subtitle: t_with(
            "playlist_track_count",
            &[("count", playlist.track_keys.len().into())],
        ),
        artwork: playlist.artwork.clone(),
        route: Some(Route::Playlist(playlist.id.clone().into())),
        target: Target::Playlist {
            id: playlist.id.clone().into(),
            name: playlist.name.clone().into(),
        },
        play: Play::Playlist(playlist.id.clone()),
        round: false,
        placeholder: icons::LIST,
        pictured: Pictured::Playlist(playlist.name.clone().into()),
    }
}

/// How many artists a ranking is worth reading; past this it stops being a top anything.
pub(crate) const RANKED: usize = 8;

/// Sum the listen counts per artist. An artist with no plays is not in the ranking.
pub(crate) fn plays_by_artist(
    played: &[TrackInfo],
    plays: &HashMap<String, u64>,
) -> Vec<(String, String, u64)> {
    let mut totals: HashMap<String, (String, u64)> = HashMap::new();
    for track in played {
        if is_unknown_artist(&track.artist) {
            continue;
        }
        let Some(credit) = track.primary_credit() else {
            continue;
        };
        let Some(key) = credit.key.clone() else {
            continue;
        };
        // The counts are keyed by uid; `key` is the library ref and would match nothing.
        let Some(count) = plays.get(&track.uid) else {
            continue;
        };
        totals
            .entry(key)
            .or_insert_with(|| (credit.name.clone(), 0))
            .1 += count;
    }
    let mut ranked: Vec<(String, String, u64)> = totals
        .into_iter()
        .map(|(key, (name, count))| (key, name, count))
        .collect();
    // Ties settle by name, then key, so a redraw cannot shuffle two artists past each other.
    ranked.sort_by(|left, right| {
        right
            .2
            .cmp(&left.2)
            .then_with(|| left.1.cmp(&right.1))
            .then_with(|| left.0.cmp(&right.0))
    });
    ranked.truncate(RANKED);
    ranked
}

/// Who actually gets played, in order. Empty until the counts arrive, rather than alphabetical.
fn top_artists(
    played: Option<&TrackPage>,
    plays: Option<&HashMap<String, u64>>,
    artists: Option<&ArtistPage>,
) -> Vec<Tile> {
    let (Some(played), Some(plays)) = (played, plays) else {
        return Vec::new();
    };
    let played = played.items.as_slice();
    let photos: HashMap<&String, &ArtworkRef> = artists
        .map(|page| page.artists.as_slice())
        .unwrap_or(&[])
        .iter()
        .filter_map(|artist| Some((&artist.key, artist.artwork.as_ref()?)))
        .collect();
    plays_by_artist(played, plays)
        .into_iter()
        .map(|(artist, name, count)| Tile {
            key: SharedString::from(format!("artist-{artist}")),
            title: name.clone().into(),
            pictured: Pictured::Artist(name.clone().into()),
            subtitle: t_with("home_plays", &[("count", count.into())]),
            artwork: photos.get(&artist).map(|art| (*art).clone()),
            route: Some(Route::Artist(artist.clone())),
            target: Target::Artist {
                key: artist,
                name: name.into(),
            },
            play: Play::None,
            round: true,
            placeholder: icons::MIC,
        })
        .collect()
}

/// Fisher-Yates from the page's own seed, so a row keeps its order until its data changes.
fn shuffle<T>(items: &mut [T], seed: u64) {
    let mut state = seed | 1;
    for index in (1..items.len()).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        items.swap(index, (state % (index as u64 + 1)) as usize);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use api::ArtistCredit;

    fn track(uid: &str, title: &str, artist: &str, album_id: &str) -> TrackInfo {
        TrackInfo {
            uid: uid.into(),
            key: format!("key-{uid}"),
            title: title.into(),
            artist: artist.into(),
            album_id: album_id.into(),
            credits: vec![ArtistCredit {
                name: artist.into(),
                key: Some(String::from(artist)),
            }],
            ..Default::default()
        }
    }

    fn album(id: &str, title: &str, artist: &str) -> AlbumInfo {
        AlbumInfo {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            ..Default::default()
        }
    }

    #[test]
    fn jump_back_in_holds_one_tile_per_album() {
        let first = album("a1", "Pixel Down", "NONEP");
        let by_id = HashMap::from([("a1", &first)]);
        let recents = vec![
            track("t1", "One", "NONEP", "a1"),
            track("t2", "Two", "NONEP", "a1"),
        ];
        let tiles = jump_back_in(&recents, &by_id);
        assert_eq!(tiles.len(), 1);
        assert_eq!(tiles[0].title, "Pixel Down");
        assert!(matches!(&tiles[0].target, Target::Tracks { keys, .. } if keys[0] == "key-t1"));
    }

    #[test]
    fn the_hero_is_the_newest_recent_album_billed_to_its_artist() {
        let first = album("a1", "Kyougen", "Ado");
        let by_id = HashMap::from([("a1", &first)]);
        let recents = vec![
            track("t0", "Loose", "Someone", ""),
            track("t1", "Usseewa", "Ado feat. X", "a1"),
        ];
        let hero = hero(&recents, &by_id).expect("an album");
        assert_eq!(hero.title, "Kyougen");
        assert_eq!(hero.subtitle, "Ado");
        assert!(matches!(&hero.play, Play::Album(id) if id == "a1"));
    }

    #[test]
    fn the_hero_names_the_track_album_before_the_albums_arrive() {
        let mut played = track("t1", "Usseewa", "Ado", "a1");
        played.album = "Kyougen".into();
        let hero = hero(&[played], &HashMap::new()).expect("an album");
        assert_eq!(hero.title, "Kyougen");
    }

    #[test]
    fn a_track_under_no_known_album_is_never_the_hero() {
        let mut unknown = track("t1", "Link", "Ado", "dir1");
        unknown.album = "Unknown Album".into();
        assert!(hero(&[track("t0", "Link", "Ado", ""), unknown], &HashMap::new()).is_none());
    }

    #[test]
    fn listen_now_and_new_releases_hold_only_named_albums() {
        let albums = AlbumPage {
            total: 3,
            albums: vec![
                album("a1", "Kyougen", "Ado"),
                album("a2", "Unknown Album", "Ado"),
                album("a3", "Zanmu", "Unknown Artist"),
            ],
        };
        let shelves = build(Inputs {
            albums: Some(&albums),
            recently_added: None,
            new_releases: Some(&albums),
            artists: None,
            recents: None,
            played: None,
            plays: None,
            genre: None,
            playlists: &[],
            for_you: &[],
            quick_dial: &[],
            catalog_history: &[],
            seed: 1,
        });
        let titles = |name: &str| -> Vec<SharedString> {
            let shelf = shelves.iter().find(|shelf| shelf.name == name).expect(name);
            shelf.tiles.iter().map(|tile| tile.title.clone()).collect()
        };
        assert_eq!(titles("listen_now"), ["Kyougen"]);
        assert_eq!(titles("new_releases"), ["Kyougen"]);
    }

    #[test]
    fn a_track_with_no_album_row_still_gets_a_tile() {
        let by_id = HashMap::new();
        let recents = vec![track("t1", "A single", "Someone", "")];
        let tiles = jump_back_in(&recents, &by_id);
        assert_eq!(tiles.len(), 1);
        assert!(matches!(tiles[0].play, Play::Track(_)));
    }

    #[test]
    fn a_for_you_tile_starts_a_radio_from_its_own_track() {
        let tiles = for_you(&[
            track("t1", "One", "NONEP", "a1"),
            track("t2", "Two", "AKASAKI", ""),
        ]);
        assert_eq!(tiles.len(), 2);
        assert!(tiles.iter().all(|tile| tile.route.is_none()));
        assert!(matches!(&tiles[1].play, Play::Radio(key) if key == "key-t2"));
    }

    #[test]
    fn recently_played_keeps_every_play_in_order() {
        let recents = vec![
            track("t1", "One", "NONEP", "a1"),
            track("t2", "Two", "NONEP", "a1"),
            track("t3", "", "NONEP", "a1"),
        ];
        let tiles = recently_played(&recents);
        assert_eq!(tiles.len(), 2);
        assert_eq!(tiles[1].title, "Two");
    }

    #[test]
    fn every_shelf_the_layout_names_is_built() {
        let shelves = build(Inputs {
            albums: None,
            recently_added: None,
            new_releases: None,
            artists: None,
            recents: None,
            played: None,
            plays: None,
            genre: None,
            playlists: &[],
            for_you: &[],
            quick_dial: &[],
            catalog_history: &[],
            seed: 1,
        });
        let names: Vec<&str> = shelves.iter().map(|shelf| shelf.name).collect();
        assert_eq!(names, store::layout::SHELVES);
    }

    #[test]
    fn speed_dial_prefers_daemon_quick_dial_items_and_deduplicates() {
        let lead = album("a1", "Lead Album", "Ado");
        let recents = vec![track("t1", "Recent Song", "Ado", "a1")];
        let quick_dial = vec![
            QuickDialItem::Album(lead.clone()),
            QuickDialItem::Track(Box::new(recents[0].clone())),
        ];
        let tiles = speed_dial(&quick_dial, &[], &recents, &[], &[lead], &[]);
        assert_eq!(tiles.len(), 2);
        assert_eq!(tiles[0].title, "Lead Album");
        assert_eq!(tiles[1].title, "Recent Song");
    }

    #[test]
    fn a_shelf_is_drawn_the_way_its_contents_ask_to_be() {
        assert_eq!(Shelf::new("speed_dial", Vec::new()).form, Form::SpeedDial);
        assert_eq!(Shelf::new("hero", Vec::new()).form, Form::Featured);
        assert_eq!(Shelf::new("jump_back_in", Vec::new()).form, Form::Mosaic);
        assert_eq!(Shelf::new("top_artists", Vec::new()).form, Form::Ranked);
        assert_eq!(Shelf::new("recently_added", Vec::new()).form, Form::Row);
    }

    #[test]
    fn an_artist_is_ranked_by_the_plays_of_every_track_of_theirs() {
        let played = vec![
            track("t1", "One", "NONEP", "a1"),
            track("t2", "Two", "NONEP", "a1"),
            track("t3", "Three", "AKASAKI", "a2"),
        ];
        // Keyed by uid, which is what the daemon counts against.
        let plays = HashMap::from([
            ("t1".to_string(), 3),
            ("t2".to_string(), 4),
            ("t3".to_string(), 5),
        ]);
        // NONEP's two tracks outweigh AKASAKI's one, which counting tracks would miss.
        assert_eq!(
            plays_by_artist(&played, &plays),
            vec![
                (String::from("NONEP"), "NONEP".to_string(), 7),
                (String::from("AKASAKI"), "AKASAKI".to_string(), 5)
            ]
        );
    }

    #[test]
    fn a_track_nobody_has_played_is_not_in_the_ranking() {
        let played = vec![track("t1", "One", "NONEP", "a1")];
        assert!(plays_by_artist(&played, &HashMap::new()).is_empty());
    }

    #[test]
    fn without_the_counts_the_ranking_is_empty_rather_than_alphabetical() {
        let played = TrackPage {
            total: 1,
            offset: 0,
            items: vec![track("t1", "One", "NONEP", "a1")],
        };
        assert!(top_artists(None, None, None).is_empty());
        assert!(top_artists(Some(&played), None, None).is_empty());
    }
}
