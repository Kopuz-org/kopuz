//! Presentation preferences: what the app looks like, kept in the daemon's per-frontend store.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use api::{ApiEvent, FrontendPref, PrefEntry};
use config::{
    AlbumSortField, AlbumViewMode, ArtistSortField, SortCriterion, SortDirection, TitlebarMode,
};
use futures::channel::oneshot;
use gpui_kit::{App, Context, Decorations, Entity, Subscription, Task};
use link::Link;
use serde::{Deserialize, Serialize};

// Dragging a width or nudging a slider settles before the daemon is written to.
const SAVE_DELAY: Duration = Duration::from_millis(600);

/// The name this app's preferences are kept under in the daemon.
pub const FRONTEND: &str = "gpui";

// Stored once `layout.toml` has been carried over, so the file is never read again.
const IMPORTED: &str = "layout_toml_imported";

// Where the skin was picked before `ui_style` drove it; read once to carry the choice over, then deleted.
const LEGACY_SKIN: &str = "skin";

/// How big the UI may be scaled, either way of 100%.
pub const SCALE_RANGE: std::ops::RangeInclusive<f32> = 0.8..=1.4;

/// Where the navigation lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NavPosition {
    #[default]
    Top,
    Left,
}

/// How much of the app follows the current cover's colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Accent {
    On,
    #[default]
    SheetOnly,
    Off,
}

/// How far the playing cover's light reaches across the window behind everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ambient {
    #[default]
    Off,
    Glow,
    Full,
}

/// How much things move.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    #[default]
    Full,
    Reduced,
    Off,
}

impl Motion {
    /// Whether a tween should run at all; `Reduced` keeps state changes but drops the travel.
    pub fn animates(self) -> bool {
        self == Motion::Full
    }

    /// The factor a duration is multiplied by, so one switch reaches every tween.
    pub fn scale(self) -> f32 {
        match self {
            Motion::Full => 1.,
            Motion::Reduced => 0.4,
            Motion::Off => 0.,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    #[default]
    Right,
    Left,
}

/// What is behind the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Backdrop {
    #[default]
    Artwork,
    Palette,
    Solid,
}

/// The sheet's opening tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetTab {
    #[default]
    Queue,
    Lyrics,
    Related,
    /// A tab a plugin adds; which one is kept by the view, not here.
    Plugin,
}

/// How a listing is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewMode {
    #[default]
    Grid,
    Table,
}

/// Row height in a table, and how much padding a tile gets; what a step measures is the skin's to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    Compact,
    #[default]
    Comfortable,
}

/// How wide a tile is in a band grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TileSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl TileSize {
    pub fn width(self) -> f32 {
        match self {
            TileSize::Small => 140.,
            TileSize::Medium => 180.,
            TileSize::Large => 240.,
        }
    }
}

/// One column of a library table, in the order it is drawn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Column {
    pub id: String,
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
}

impl Column {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            visible: true,
            width: None,
        }
    }
}

/// What a listing is ordered by.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sort {
    pub field: String,
    #[serde(default)]
    pub descending: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Self {
            field: "title".into(),
            descending: false,
        }
    }
}

/// Everything one library facet remembers about how it was left.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Facet {
    pub mode: ViewMode,
    pub density: Density,
    pub tile: TileSize,
    pub sort: Sort,
    pub shuffle: Option<u32>,
    pub group_by: Option<String>,
    pub columns: Vec<Column>,
}

/// The navigation bar: where it sits, what it holds, and where the app opens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Nav {
    pub position: NavPosition,
    /// Route names in the order they are drawn; unknown names are ignored, missing ones placed by their neighbours.
    pub order: Vec<String>,
    pub hidden: Vec<String>,
    pub start: String,
    pub controls_up_top: bool,
    pub rail_hidden: bool,
}

impl Default for Nav {
    fn default() -> Self {
        Self {
            position: NavPosition::Top,
            order: DESTINATIONS.iter().map(|name| name.to_string()).collect(),
            hidden: DESTINATIONS
                .iter()
                .filter(|name| !PRIMARY.contains(*name))
                .map(|name| name.to_string())
                .collect(),
            start: "home".into(),
            controls_up_top: false,
            rail_hidden: false,
        }
    }
}

/// The destinations the bar shows until someone asks for more; the rest start hidden.
pub const PRIMARY: &[&str] = &["home", "library", "discover", "radio", "favorites"];

/// The destinations a nav bar can hold, in their designed order.
pub const DESTINATIONS: &[&str] = &[
    "home",
    "library",
    "discover",
    "radio",
    "playlists",
    "favorites",
    "downloader",
    "activity",
];

/// A list of names a person can reorder and hide, laid over the names it knows.
pub trait Ordered {
    /// Every name the list can hold, in its designed order.
    const KNOWN: &'static [&'static str];

    fn order(&self) -> &[String];

    fn hidden(&self) -> &[String];

    fn lists(&mut self) -> (&mut Vec<String>, &mut Vec<String>);

    /// Every known name, hidden ones too, in order: the saved order with anything new placed by its neighbours.
    fn arranged(&self) -> Vec<&'static str> {
        let mut names: Vec<String> = self
            .order()
            .iter()
            .filter(|name| Self::KNOWN.contains(&name.as_str()))
            .cloned()
            .collect();
        place_missing(&mut names, Self::KNOWN);
        names
            .iter()
            .filter_map(|name| Self::KNOWN.iter().find(|known| **known == name).copied())
            .collect()
    }

    /// The visible names, in order.
    fn visible(&self) -> Vec<&str> {
        self.arranged()
            .into_iter()
            .filter(|name| self.shows(name))
            .collect()
    }

    fn shows(&self, name: &str) -> bool {
        !self.hidden().iter().any(|hidden| hidden == name)
    }

    fn show(&mut self, name: &str, shown: bool) {
        let (_, hidden) = self.lists();
        match shown {
            true => hidden.retain(|held| held != name),
            false => {
                if !hidden.iter().any(|held| held == name) {
                    hidden.push(name.to_string());
                }
            }
        }
    }

    /// Move one name a place along the full order rather than the visible one.
    fn step(&mut self, name: &str, delta: isize) {
        let (order, _) = self.lists();
        // A file written by hand or before a name existed may lack some; fill them in before moving one.
        place_missing(order, Self::KNOWN);
        // Names this build does not draw keep their slots, so every move is one the page shows.
        let known: Vec<usize> = (0..order.len())
            .filter(|&at| Self::KNOWN.contains(&order[at].as_str()))
            .collect();
        let Some(from) = known.iter().position(|&at| order[at] == name) else {
            return;
        };
        let Some(&to) = from.checked_add_signed(delta).and_then(|to| known.get(to)) else {
            return;
        };
        order.swap(known[from], to);
    }
}

/// Put each known name the order lacks just before its next designed neighbour it holds, else just after its previous one.
fn place_missing(order: &mut Vec<String>, known: &[&str]) {
    let at = |order: &[String], name: &str| order.iter().position(|held| held == name);
    for (index, name) in known.iter().enumerate() {
        if at(order, name).is_some() {
            continue;
        }
        let slot = known[index + 1..]
            .iter()
            .find_map(|next| at(order, next))
            .or_else(|| {
                known[..index]
                    .iter()
                    .rev()
                    .find_map(|previous| at(order, previous).map(|found| found + 1))
            })
            .unwrap_or(order.len());
        order.insert(slot, name.to_string());
    }
}

impl Ordered for Nav {
    const KNOWN: &'static [&'static str] = DESTINATIONS;

    fn order(&self) -> &[String] {
        &self.order
    }

    fn hidden(&self) -> &[String] {
        &self.hidden
    }

    fn lists(&mut self) -> (&mut Vec<String>, &mut Vec<String>) {
        (&mut self.order, &mut self.hidden)
    }
}

/// The optional playlists column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Panel {
    pub shown: bool,
    pub width: f32,
    pub pinned: Vec<String>,
    pub pins: Vec<Pin>,
    pub show_pins: bool,
    pub show_playlists: bool,
    pub playlist_covers: bool,
    pub side: Side,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            shown: true,
            width: 260.,
            pinned: Vec::new(),
            pins: Vec::new(),
            show_pins: true,
            show_playlists: true,
            playlist_covers: false,
            side: Side::Left,
        }
    }
}

impl Panel {
    pub fn is_pinned(&self, kind: PinKind, id: &str) -> bool {
        self.pins.iter().any(|pin| pin.kind == kind && pin.id == id)
    }

    pub fn is_pinned_in(&self, kind: PinKind, id: &str, source: Option<&str>) -> bool {
        self.pins
            .iter()
            .any(|pin| pin.kind == kind && pin.id == id && pin.matches_source(source))
    }

    pub fn pins_for(&self, source: Option<&str>) -> Vec<Pin> {
        self.pins
            .iter()
            .filter(|pin| pin.matches_source(source))
            .cloned()
            .collect()
    }

    pub fn toggle_pin(&mut self, pin: Pin) {
        let exists = match pin.source.as_deref() {
            Some(source) => self.is_pinned_in(pin.kind, &pin.id, Some(source)),
            None => self.is_pinned(pin.kind, &pin.id),
        };
        if exists {
            let source = pin.source.as_deref();
            self.pins.retain(|held| {
                !(held.kind == pin.kind
                    && held.id == pin.id
                    && match source {
                        Some(_) => held.matches_source(source),
                        None => true,
                    })
            });
        } else {
            self.pins.push(pin);
        }
    }

    pub fn move_pin(&mut self, kind: PinKind, id: &str, to: usize) {
        let Some(from) = self
            .pins
            .iter()
            .position(|pin| pin.kind == kind && pin.id == id)
        else {
            return;
        };
        let pin = self.pins.remove(from);
        let to = if to > from { to - 1 } else { to };
        self.pins.insert(to.min(self.pins.len()), pin);
    }

    pub fn move_pin_in(&mut self, kind: PinKind, id: &str, source: Option<&str>, to: usize) {
        let Some(from) = self
            .pins
            .iter()
            .position(|pin| pin.kind == kind && pin.id == id && pin.matches_source(source))
        else {
            return;
        };
        let visible: Vec<usize> = self
            .pins
            .iter()
            .enumerate()
            .filter(|(_, pin)| pin.matches_source(source))
            .map(|(index, _)| index)
            .collect();
        let target = visible.get(to).copied().unwrap_or(self.pins.len());
        let pin = self.pins.remove(from);
        let target = if target > from { target - 1 } else { target };
        self.pins.insert(target.min(self.pins.len()), pin);
    }

    pub fn remove_pin_in(&mut self, kind: PinKind, id: &str, source: Option<&str>) {
        self.pins
            .retain(|held| !(held.kind == kind && held.id == id && held.matches_source(source)));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PinKind {
    Album,
    Artist,
    Playlist,
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    pub kind: PinKind,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

impl Pin {
    pub fn of(target: &crate::Target) -> Option<Self> {
        use crate::Target;
        let (kind, id, name) = match target {
            Target::Album { id, title } => (PinKind::Album, id.to_string(), title.to_string()),
            Target::Artist { key, name } => (PinKind::Artist, key.clone(), name.to_string()),
            Target::Playlist { id, name } => (PinKind::Playlist, id.to_string(), name.to_string()),
            Target::Folder { id, name } => (PinKind::Folder, id.to_string(), name.to_string()),
            _ => return None,
        };
        Some(Self {
            kind,
            id,
            name,
            source: None,
        })
    }

    pub fn with_source(mut self, source: Option<String>) -> Self {
        self.source = source;
        self
    }

    pub fn matches_source(&self, active: Option<&str>) -> bool {
        match (&self.source, active) {
            (None, _) => true,
            (Some(source), Some(active)) => source == active,
            (Some(_), None) => false,
        }
    }

    pub fn route(&self) -> crate::Route {
        use crate::Route;
        match self.kind {
            PinKind::Album => Route::Album(self.id.clone().into()),
            PinKind::Artist => Route::Artist(self.id.clone()),
            PinKind::Playlist => Route::Playlist(self.id.clone().into()),
            PinKind::Folder => Route::PlaylistFolder(self.id.clone().into()),
        }
    }

    pub fn target(&self) -> crate::Target {
        use crate::Target;
        match self.kind {
            PinKind::Album => Target::Album {
                id: self.id.clone().into(),
                title: self.name.clone().into(),
            },
            PinKind::Artist => Target::Artist {
                key: self.id.clone(),
                name: self.name.clone().into(),
            },
            PinKind::Playlist => Target::Playlist {
                id: self.id.clone().into(),
                name: self.name.clone().into(),
            },
            PinKind::Folder => Target::Folder {
                id: self.id.clone().into(),
                name: self.name.clone().into(),
            },
        }
    }
}

/// How large the whole player bar is drawn: its height, cover, text and controls together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerSize {
    Small,
    #[default]
    Normal,
    Large,
}

impl PlayerSize {
    /// The factor every measure of the bar is multiplied by.
    pub fn scale(self) -> f32 {
        match self {
            Self::Small => 0.875,
            Self::Normal => 1.,
            Self::Large => 1.25,
        }
    }
}

/// How the player bar sits inside the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerBarStyle {
    #[default]
    Docked,
    FloatingIsland,
}

/// When fullscreen sheet transport controls are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FullscreenControlsPolicy {
    #[default]
    AlwaysShown,
    Automatic,
    AlwaysHidden,
}

/// The player bar's size, and which of its optional controls are drawn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Player {
    pub size: PlayerSize,
    pub bar_style: PlayerBarStyle,
    pub transparent_bar: bool,
    pub shuffle: bool,
    pub repeat: bool,
    pub volume: bool,
    pub lyrics: bool,
    pub queue: bool,
    pub favorite: bool,
    /// The track's format, bit depth and sample rate beside it, and its full stats in Now Playing.
    pub quality: bool,
    pub cover: TileSize,
    pub mini_frameless: bool,
    pub mini_hides_main: bool,
    pub tray_lyrics: bool,
    /// Automatically seek past SponsorBlock segments returned by the daemon.
    pub skip_sponsors: bool,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            size: PlayerSize::Normal,
            bar_style: PlayerBarStyle::Docked,
            transparent_bar: false,
            shuffle: true,
            repeat: true,
            volume: true,
            lyrics: true,
            queue: true,
            favorite: true,
            quality: false,
            cover: TileSize::Medium,
            mini_frameless: false,
            mini_hides_main: false,
            tray_lyrics: false,
            skip_sponsors: false,
        }
    }
}

/// The expanded now-playing surface.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Sheet {
    pub tab: SheetTab,
    pub side: Side,
    pub backdrop: Backdrop,
    pub cover: HeroSize,
    pub queue: QueueStyle,
    pub lyrics: LyricsScale,
    pub panel_lyrics: LyricsScale,
    pub controls_policy: FullscreenControlsPolicy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LyricsScale(pub u16);

impl Default for LyricsScale {
    fn default() -> Self {
        Self(100)
    }
}

impl LyricsScale {
    pub const MIN: u16 = 80;
    pub const MAX: u16 = 300;

    pub fn scale(self) -> f32 {
        f32::from(self.0.clamp(Self::MIN, Self::MAX)) / 100.
    }
}

/// How the queue lists its rows, in the sheet and the docked column alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueueStyle {
    /// History folded away above what plays now and what is next; a new song takes the list back to the top.
    #[default]
    Sections,
    /// One flat list, the playing row kept in view, the way the Dioxus rightbar drew it.
    Classic,
}

/// How large the now-playing sheet draws its cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeroSize {
    #[default]
    Auto,
    Small,
    Medium,
    Large,
    ExtraLarge,
}

impl HeroSize {
    /// The cover's side in pixels before the window caps it, or `None` for `Auto` (fill available stage space).
    pub fn side(self) -> Option<f32> {
        match self {
            Self::Auto => None,
            Self::Small => Some(320.),
            Self::Medium => Some(420.),
            Self::Large => Some(540.),
            Self::ExtraLarge => Some(960.),
        }
    }

    /// The share of the sheet's height the cover may take, so the title and transport still fit under it.
    pub fn max_height(self) -> f32 {
        match self {
            Self::Auto => 0.68,
            Self::Small | Self::Medium => 0.5,
            Self::Large => 0.58,
            Self::ExtraLarge => 0.72,
        }
    }
}

/// The Favorites page's layout, kept apart from the library's tracks.
pub const FAVORITES: &str = "favorites";

/// The Activity page's layout, so its order by plays never becomes the library tracks' order.
pub const ACTIVITY: &str = "activity";

/// The library's per-facet state, keyed by facet name.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, transparent)]
pub struct Library(pub BTreeMap<String, Facet>);

impl Library {
    /// How `facet` was left, or how it is drawn by default.
    pub fn facet(&self, name: &str) -> Facet {
        self.0.get(name).cloned().unwrap_or_default()
    }
}

/// The ids the albums grid offers, as the daemon's album order.
pub fn album_sort_field(id: &str) -> Option<AlbumSortField> {
    Some(match id {
        "title" => AlbumSortField::Title,
        "artist" => AlbumSortField::Artist,
        "year" => AlbumSortField::Year,
        "genre" => AlbumSortField::Genre,
        "added" => AlbumSortField::RecentlyAdded,
        "tracks" => AlbumSortField::TrackCount,
        "played" => AlbumSortField::LastPlayed,
        _ => return None,
    })
}

fn album_sort_id(field: AlbumSortField) -> &'static str {
    match field {
        AlbumSortField::Title => "title",
        AlbumSortField::Artist => "artist",
        AlbumSortField::Year => "year",
        AlbumSortField::Genre => "genre",
        AlbumSortField::RecentlyAdded => "added",
        AlbumSortField::TrackCount => "tracks",
        AlbumSortField::LastPlayed => "played",
    }
}

/// The ids the artists grid offers, as the daemon's artist order.
pub fn artist_sort_field(id: &str) -> Option<ArtistSortField> {
    Some(match id {
        "title" => ArtistSortField::Name,
        "tracks" => ArtistSortField::Tracks,
        "albums" => ArtistSortField::Albums,
        _ => return None,
    })
}

fn artist_sort_id(field: ArtistSortField) -> &'static str {
    match field {
        ArtistSortField::Name => "title",
        ArtistSortField::Tracks => "tracks",
        ArtistSortField::Albums => "albums",
    }
}

fn shared_mode(mode: AlbumViewMode) -> ViewMode {
    match mode {
        AlbumViewMode::Grid => ViewMode::Grid,
        AlbumViewMode::List => ViewMode::Table,
    }
}

fn shared_view(mode: ViewMode) -> AlbumViewMode {
    match mode {
        ViewMode::Grid => AlbumViewMode::Grid,
        ViewMode::Table => AlbumViewMode::List,
    }
}

fn shared_sort<F: Copy>(criteria: &[SortCriterion<F>], id: fn(F) -> &'static str) -> Option<Sort> {
    criteria.first().map(|criterion| Sort {
        field: id(criterion.field).into(),
        descending: criterion.direction == SortDirection::Desc,
    })
}

fn shared_criteria<F>(sort: &Sort, field: fn(&str) -> Option<F>) -> Option<Vec<SortCriterion<F>>> {
    let direction = match sort.descending {
        true => SortDirection::Desc,
        false => SortDirection::Asc,
    };
    field(&sort.field).map(|field| vec![SortCriterion::new(field, direction)])
}

impl Layout {
    /// How a library facet was left; albums and artists keep their order and view in the prefs every frontend shares.
    pub fn library_facet(&self, name: &str) -> Facet {
        // Until Favorites is arranged on its own it wears the tracks' columns, in the order things were liked.
        if name == FAVORITES && !self.library.0.contains_key(FAVORITES) {
            return Facet {
                sort: Sort {
                    field: String::new(),
                    descending: false,
                },
                ..self.library.facet("tracks")
            };
        }
        // Until Activity is arranged on its own it is the Dioxus most-played table.
        if name == ACTIVITY && !self.library.0.contains_key(ACTIVITY) {
            return Facet {
                sort: Sort {
                    field: "plays".into(),
                    descending: true,
                },
                columns: ["title", "artist", "album", "genre", "duration", "plays"]
                    .map(Column::new)
                    .to_vec(),
                ..self.library.facet("tracks")
            };
        }
        let mut facet = self.library.facet(name);
        let (mode, sort) = match name {
            "albums" => (
                self.ui.album_view_mode,
                shared_sort(&self.ui.album_sort, album_sort_id),
            ),
            "artists" => (
                self.ui.artists_view_mode,
                shared_sort(&self.ui.artist_sort, artist_sort_id),
            ),
            _ => return facet,
        };
        facet.mode = shared_mode(mode);
        if let Some(sort) = sort {
            facet.sort = sort;
        }
        facet
    }

    /// Edit a library facet, writing a changed order or view back to the shared prefs it was read from.
    pub fn edit_library_facet(&mut self, name: &str, edit: impl FnOnce(&mut Facet)) {
        let before = self.library_facet(name);
        let mut facet = before.clone();
        edit(&mut facet);
        let (mode_changed, sort_changed) = (facet.mode != before.mode, facet.sort != before.sort);
        match name {
            "albums" => {
                if mode_changed {
                    self.ui.album_view_mode = shared_view(facet.mode);
                }
                if sort_changed && let Some(sort) = shared_criteria(&facet.sort, album_sort_field) {
                    self.ui.album_sort = sort;
                }
            }
            "artists" => {
                if mode_changed {
                    self.ui.artists_view_mode = shared_view(facet.mode);
                }
                if sort_changed && let Some(sort) = shared_criteria(&facet.sort, artist_sort_field)
                {
                    self.ui.artist_sort = sort;
                }
            }
            _ => {}
        }
        self.library.0.insert(name.to_string(), facet);
    }
}

/// Which home shelves are drawn, and in what order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub order: Vec<String>,
    pub hidden: Vec<String>,
    /// Show the Random quick-play tile in Speed Dial on sources that do not require it.
    pub speed_dial_random: bool,
}

impl Default for Home {
    fn default() -> Self {
        Self {
            order: SHELVES.iter().map(|name| name.to_string()).collect(),
            hidden: Vec::new(),
            speed_dial_random: false,
        }
    }
}

/// The home shelves, in their designed order.
pub const SHELVES: &[&str] = &[
    "speed_dial",
    "for_you",
    "hero",
    "jump_back_in",
    "listen_now",
    "recently_added",
    "new_releases",
    "made_for_you",
    "top_artists",
    "your_playlists",
    "recently_played",
];

impl Ordered for Home {
    const KNOWN: &'static [&'static str] = SHELVES;

    fn order(&self) -> &[String] {
        &self.order
    }

    fn hidden(&self) -> &[String] {
        &self.hidden
    }

    fn lists(&mut self) -> (&mut Vec<String>, &mut Vec<String>) {
        (&mut self.order, &mut self.hidden)
    }
}

/// Home while the active source has a catalog of its own: For you leads, then its feed, and the library shelves it repeats start hidden.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CatalogHome {
    pub order: Vec<String>,
    pub hidden: Vec<String>,
}

impl Default for CatalogHome {
    fn default() -> Self {
        Self {
            order: CATALOG_SHELVES
                .iter()
                .map(|name| name.to_string())
                .collect(),
            hidden: CATALOG_SHELVES
                .iter()
                .filter(|name| !CATALOG_SHOWN.contains(name))
                .map(|name| name.to_string())
                .collect(),
        }
    }
}

/// The shelves a catalog Home can draw, in their designed order.
pub const CATALOG_SHELVES: &[&str] = &[
    "speed_dial",
    "for_you",
    "catalog",
    "your_playlists",
    "jump_back_in",
    "recently_added",
    "made_for_you",
    "top_artists",
    "recently_played",
];

/// What a catalog Home shows before anyone arranges it.
const CATALOG_SHOWN: &[&str] = &["speed_dial", "for_you", "catalog", "your_playlists"];

impl Ordered for CatalogHome {
    const KNOWN: &'static [&'static str] = CATALOG_SHELVES;

    fn order(&self) -> &[String] {
        &self.order
    }

    fn hidden(&self) -> &[String] {
        &self.hidden
    }

    fn lists(&mut self) -> (&mut Vec<String>, &mut Vec<String>) {
        (&mut self.order, &mut self.hidden)
    }
}

/// What the command palette remembers, and how much of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Palette {
    pub history: bool,
    pub recents: usize,
    pub current_track_first: bool,
    pub recent_commands: Vec<String>,
    pub recent_searches: Vec<String>,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            history: true,
            recents: 5,
            current_track_first: true,
            recent_commands: Vec::new(),
            recent_searches: Vec::new(),
        }
    }
}

impl Palette {
    /// Put `entry` at the front of `list`, deduped, keeping at most `keep` of them.
    pub fn remember(list: &mut Vec<String>, entry: String, keep: usize) {
        if entry.is_empty() || keep == 0 {
            return;
        }
        list.retain(|held| held != &entry);
        list.insert(0, entry);
        list.truncate(keep);
    }
}

/// Window backdrop surface mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowBackdrop {
    #[default]
    Opaque,
    Blurred,
    Transparent,
}

impl WindowBackdrop {
    pub fn appearance(self) -> gpui_kit::WindowBackgroundAppearance {
        match self {
            WindowBackdrop::Opaque => gpui_kit::WindowBackgroundAppearance::Opaque,
            WindowBackdrop::Blurred => gpui_kit::WindowBackgroundAppearance::Blurred,
            WindowBackdrop::Transparent => gpui_kit::WindowBackgroundAppearance::Transparent,
        }
    }

    /// How much of the desktop the window's background covers.
    pub fn opacity(self) -> f32 {
        match self {
            WindowBackdrop::Opaque => 1.,
            WindowBackdrop::Blurred => 0.68,
            WindowBackdrop::Transparent => 0.45,
        }
    }
}

/// Window outer corner rounding mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowCorners {
    #[default]
    Default,
    Rounded,
    Square,
}

/// Window button style in client-drawn titlebars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrafficLights {
    #[default]
    #[serde(alias = "native")]
    Auto,
    MacOs,
}

/// Whether the app draws a titlebar strip with its own window buttons.
pub fn draws_titlebar(mode: TitlebarMode, decorations: Decorations) -> bool {
    match mode {
        TitlebarMode::Custom => cfg!(any(target_os = "linux", target_os = "windows")),
        TitlebarMode::System => {
            cfg!(target_os = "linux") && matches!(decorations, Decorations::Client { .. })
        }
        TitlebarMode::Off => false,
    }
}

/// Frame rate cap for continuous animations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameCap {
    #[default]
    Unlimited,
    Fps120,
    Fps60,
    Fps30,
}

impl FrameCap {
    pub fn interval(self) -> Option<Duration> {
        match self {
            FrameCap::Unlimited => None,
            FrameCap::Fps120 => Some(Duration::from_micros(8_333)),
            FrameCap::Fps60 => Some(Duration::from_micros(16_667)),
            FrameCap::Fps30 => Some(Duration::from_micros(33_333)),
        }
    }
}

/// Customizable chrome slots along the top panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelSlot {
    Navigation,
    Search,
    Sources,
    Controls,
}

impl PanelSlot {
    pub fn default_order() -> Vec<Self> {
        vec![
            Self::Navigation,
            Self::Search,
            Self::Sources,
            Self::Controls,
        ]
    }
}

/// Type size and face, over whatever the theme asks for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Interface {
    pub scale: f32,
    pub font: Option<String>,
    pub page_width: PageWidth,
    pub similar_artists: bool,
    pub queue_side: Side,
    /// The docked queue and lyrics column, as last dragged; `None` keeps the default.
    pub queue_width: Option<f32>,
    /// Snow at launch on Christmas Eve and Christmas Day.
    pub snow: bool,
    pub window_backdrop: WindowBackdrop,
    pub window_corners: WindowCorners,
    pub traffic_lights: TrafficLights,
    pub frame_cap: FrameCap,
    pub battery_saver: bool,
    pub compact_folding_headers: bool,
    pub panel_slots: Vec<PanelSlot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageWidth {
    #[default]
    Standard,
    Wide,
    Full,
}

impl Default for Interface {
    fn default() -> Self {
        Self {
            scale: 1.,
            font: None,
            page_width: PageWidth::Standard,
            similar_artists: false,
            queue_side: Side::Right,
            queue_width: None,
            snow: true,
            window_backdrop: WindowBackdrop::Opaque,
            window_corners: WindowCorners::Default,
            traffic_lights: TrafficLights::Auto,
            frame_cap: FrameCap::Unlimited,
            battery_saver: false,
            compact_folding_headers: true,
            panel_slots: PanelSlot::default_order(),
        }
    }
}

/// What interrupts, and what only lands in the notification centre.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Notifications {
    pub errors: bool,
    /// Per job kind; a kind with no entry toasts.
    pub jobs: BTreeMap<String, bool>,
    pub track_change: TrackToast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackToast {
    #[default]
    Off,
    InApp,
    Desktop,
}

impl Default for Notifications {
    fn default() -> Self {
        Self {
            errors: true,
            jobs: BTreeMap::new(),
            track_change: TrackToast::Off,
        }
    }
}

impl Notifications {
    pub fn toasts(&self, kind: &str) -> bool {
        self.jobs.get(kind).copied().unwrap_or(true)
    }
}

/// Where the window was, so it opens there again.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowState {
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub mini_x: Option<f32>,
    pub mini_y: Option<f32>,
    /// The display the mini player was on, by uuid, where its place is counted from that display.
    pub mini_display: Option<[u8; 16]>,
    pub maximized: bool,
}

/// Every presentation preference; each top-level field is one stored key holding its JSON.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub nav: Nav,
    pub panel: Panel,
    pub player: Player,
    pub sheet: Sheet,
    pub library: Library,
    /// The encoded facet and filter set the library was last left on, so a restart opens it again.
    pub library_view: Option<String>,
    pub home: Home,
    pub catalog_home: CatalogHome,
    pub interface: Interface,
    pub palette: Palette,
    pub notifications: Notifications,
    pub window: WindowState,
    pub accent: Accent,
    pub ambient: Ambient,
    pub motion: Motion,
    /// Command id to keystroke, overriding what the registry binds by default.
    pub shortcuts: BTreeMap<String, String>,
    /// The after-setup tips card was closed, so it never shows again.
    pub first_use_hint_dismissed: bool,
    /// The sorts and view modes every Kopuz frontend keeps, under the same keys the daemon seeded.
    #[serde(flatten)]
    pub ui: config::UiPrefs,
}

/// A group of preferences that resets together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Nav,
    Panel,
    Player,
    Sheet,
    Library,
    Home,
    Interface,
    Palette,
    Notifications,
    Shortcuts,
    All,
}

impl Section {
    fn reset(self, layout: &mut Layout) {
        let fresh = Layout::default();
        match self {
            Section::Nav => layout.nav = fresh.nav,
            Section::Panel => layout.panel = fresh.panel,
            Section::Player => layout.player = fresh.player,
            Section::Sheet => layout.sheet = fresh.sheet,
            Section::Library => {
                layout.library = fresh.library;
                layout.library_view = fresh.library_view;
                layout.ui.album_view_mode = fresh.ui.album_view_mode;
                layout.ui.album_sort = fresh.ui.album_sort;
                layout.ui.artists_view_mode = fresh.ui.artists_view_mode;
                layout.ui.artist_sort = fresh.ui.artist_sort;
            }
            Section::Home => {
                layout.home = fresh.home;
                layout.catalog_home = fresh.catalog_home;
            }
            Section::Interface => {
                layout.interface = fresh.interface;
                layout.ambient = fresh.ambient;
                layout.accent = fresh.accent;
                layout.motion = fresh.motion;
            }
            Section::Palette => layout.palette = fresh.palette,
            Section::Notifications => layout.notifications = fresh.notifications,
            Section::Shortcuts => layout.shortcuts = fresh.shortcuts,
            // The window is where the person left it, not a preference; resetting all keeps it.
            Section::All => {
                let window = layout.window;
                *layout = fresh;
                layout.window = window;
            }
        }
    }
}

fn yes() -> bool {
    true
}

/// Where the old `layout.toml` lived, read once to carry it into the daemon; `KOPUZ_GPUI_LAYOUT` moves it.
pub fn layout_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("KOPUZ_GPUI_LAYOUT") {
        return Some(PathBuf::from(path));
    }
    let base = directories::BaseDirs::new()?;
    Some(base.config_dir().join("kopuz-gpui").join("layout.toml"))
}

type Fields = BTreeMap<String, String>;

/// One stored key per top-level field, each holding that field as JSON.
fn fields(layout: &Layout) -> Fields {
    match serde_json::to_value(layout) {
        Ok(serde_json::Value::Object(object)) => object
            .into_iter()
            .map(|(key, value)| (key, value.to_string()))
            .collect(),
        _ => Fields::new(),
    }
}

/// `base` with every stored field laid over it; a value that no longer reads drops only itself.
fn overlay(base: &Layout, stored: &Fields) -> Layout {
    let Ok(serde_json::Value::Object(mut object)) = serde_json::to_value(base) else {
        return base.clone();
    };
    for (key, text) in stored {
        if !object.contains_key(key) {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
            tracing::warn!(key, "stored preference is not JSON");
            continue;
        };
        let previous = object.insert(key.clone(), value);
        if serde_json::from_value::<Layout>(serde_json::Value::Object(object.clone())).is_err() {
            tracing::warn!(key, "stored preference ignored");
            if let Some(previous) = previous {
                object.insert(key.clone(), previous);
            }
        }
    }
    serde_json::from_value(serde_json::Value::Object(object)).unwrap_or_else(|_| base.clone())
}

/// The app's own look, mirrored from the daemon's preference store and written back debounced.
pub struct LayoutModel {
    layout: Layout,
    /// What the daemon is known to hold, per field; a field that differs is waiting to be sent.
    synced: Fields,
    generation: u64,
    import_checked: bool,
    send_imported: bool,
    legacy_skin: Option<String>,
    drop_legacy_skin: bool,
    ready: Option<oneshot::Sender<()>>,
    waiter: Option<oneshot::Receiver<()>>,
    _load: Option<Task<()>>,
    _save: Option<Task<()>>,
    _subscription: Subscription,
    _quit: Subscription,
}

impl LayoutModel {
    pub fn global(cx: &App) -> Entity<Self> {
        crate::handle(cx)
    }

    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let connection = Link::connection(cx);
        let subscription = cx.subscribe(&connection, |this, _, event: &ApiEvent, cx| match event {
            ApiEvent::FrontendPrefsChanged { frontend, .. } if frontend == FRONTEND => {
                this.reload(cx)
            }
            ApiEvent::Resync => this.reload(cx),
            _ => {}
        });
        let quit = cx.on_app_quit(|this, cx| this.flush(cx));
        let layout = Layout::default();
        let (ready, waiter) = oneshot::channel();
        Self {
            synced: fields(&layout),
            layout,
            generation: 0,
            import_checked: false,
            send_imported: false,
            legacy_skin: None,
            drop_legacy_skin: false,
            ready: Some(ready),
            waiter: Some(waiter),
            _load: None,
            _save: None,
            _subscription: subscription,
            _quit: quit,
        }
    }

    pub fn get(&self) -> &Layout {
        &self.layout
    }

    /// Whether the daemon's stored preferences have been read, rather than the defaults standing in for them.
    pub fn is_loaded(&self) -> bool {
        self.import_checked
    }

    /// The skin picked before `ui_style` existed, until `forget_legacy_skin` deletes it.
    pub fn legacy_skin(&self) -> Option<&str> {
        self.legacy_skin.as_deref()
    }

    /// Delete the old skin key from the daemon, once its choice has been carried over or found moot.
    pub fn forget_legacy_skin(&mut self, cx: &mut Context<Self>) {
        if self.legacy_skin.take().is_some() {
            self.drop_legacy_skin = true;
            self.schedule_save(cx);
        }
    }

    /// Resolves once the daemon's preferences have been read the first time; taken once.
    pub fn take_ready(&mut self) -> Option<oneshot::Receiver<()>> {
        self.waiter.take()
    }

    /// Change a preference; the daemon catches up once edits settle.
    pub fn update(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Layout)) {
        let before = self.layout.clone();
        edit(&mut self.layout);
        if self.layout == before {
            return;
        }
        cx.notify();
        self.schedule_save(cx);
    }

    /// Put one group of preferences back the way it shipped.
    pub fn reset(&mut self, section: Section, cx: &mut Context<Self>) {
        self.update(cx, |layout| section.reset(layout));
    }

    /// Change a preference from anywhere holding an `App`.
    pub fn edit(cx: &mut App, edit: impl FnOnce(&mut Layout)) {
        Self::global(cx).update(cx, |this, cx| this.update(cx, edit));
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        let may_import = !self.import_checked;
        let call = Link::global(cx)
            .call(|api| async move { api.frontend_prefs(FRONTEND.to_string()).await });
        self._load = Some(cx.spawn(async move |this, cx| {
            let stored = match call.await {
                Ok(stored) => stored,
                Err(error) => {
                    tracing::warn!(%error, "could not read the layout from the daemon");
                    return;
                }
            };
            let imported = match stored.is_empty() && may_import {
                true => cx.background_executor().spawn(async { import() }).await,
                false => None,
            };
            this.update(cx, |this, cx| {
                if this.generation == generation {
                    this.adopt(stored, imported, cx);
                }
            })
            .ok();
        }));
    }

    /// Take what the daemon holds, keeping any local edit that has not been sent yet.
    fn adopt(
        &mut self,
        stored: Vec<FrontendPref>,
        imported: Option<(Layout, Option<String>)>,
        cx: &mut Context<Self>,
    ) {
        let current = fields(&self.layout);
        let stored: Fields = stored
            .into_iter()
            .map(|pref| (pref.key, pref.value))
            .collect();
        let (imported, imported_skin) = imported.unzip();
        // A delete still on its way out would otherwise read the key back in.
        if !self.drop_legacy_skin {
            let legacy = legacy_skin(&stored).or(imported_skin.flatten());
            // The migration waits on this even when the layout itself comes back unchanged.
            if legacy != self.legacy_skin {
                self.legacy_skin = legacy;
                cx.notify();
            }
        }
        let remote = overlay(&Layout::default(), &stored);
        let mut merged = fields(imported.as_ref().unwrap_or(&remote));
        for (key, value) in &current {
            if self.synced.get(key) != Some(value) {
                merged.insert(key.clone(), value.clone());
            }
        }
        self.synced = fields(&remote);
        if !self.import_checked {
            self.import_checked = true;
            cx.notify();
        }
        self.send_imported |= imported.is_some();
        let layout = overlay(&Layout::default(), &merged);
        if layout != self.layout {
            self.layout = layout;
            cx.notify();
        }
        if let Some(ready) = self.ready.take() {
            ready.send(()).ok();
        }
        if !self.unsent().is_empty() {
            self.schedule_save(cx);
        }
    }

    /// Every field the daemon does not hold yet, as the entries that would store it.
    fn unsent(&self) -> Vec<PrefEntry> {
        let mut entries: Vec<PrefEntry> = fields(&self.layout)
            .into_iter()
            .filter(|(key, value)| self.synced.get(key) != Some(value))
            .map(|(key, value)| PrefEntry {
                key,
                value: Some(value),
            })
            .collect();
        if self.send_imported {
            entries.push(PrefEntry {
                key: IMPORTED.into(),
                value: Some("1".into()),
            });
        }
        if self.drop_legacy_skin {
            entries.push(PrefEntry {
                key: LEGACY_SKIN.into(),
                value: None,
            });
        }
        entries
    }

    /// Send what the save delay is still holding back.
    fn flush(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let entries = self.unsent();
        if entries.is_empty() {
            return Task::ready(());
        }
        let call = Link::global(cx).call(move |api| async move {
            api.set_frontend_prefs(FRONTEND.to_string(), entries).await
        });
        cx.background_executor().spawn(async move {
            if let Err(error) = call.await {
                tracing::warn!(%error, "could not store the layout while quitting");
            }
        })
    }

    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        let link = Link::global(cx).clone();
        self._save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            let Ok(entries) = this.read_with(cx, |this, _| this.unsent()) else {
                return;
            };
            if entries.is_empty() {
                return;
            }
            let sent = entries.clone();
            let call = link.call(move |api| async move {
                api.set_frontend_prefs(FRONTEND.to_string(), entries).await
            });
            if let Err(error) = call.await {
                tracing::warn!(%error, "could not store the layout in the daemon");
                return;
            }
            this.update(cx, |this, _| {
                for entry in sent {
                    match (entry.key.as_str(), entry.value) {
                        (IMPORTED, _) => this.send_imported = false,
                        (LEGACY_SKIN, None) => this.drop_legacy_skin = false,
                        (_, Some(value)) => {
                            this.synced.insert(entry.key, value);
                        }
                        (_, None) => {}
                    }
                }
            })
            .ok();
        }));
    }
}

/// The old file's look and the skin it named, if there is one; it is left where it is.
fn import() -> Option<(Layout, Option<String>)> {
    let path = layout_path()?;
    path.exists().then(|| (read(&path), read_skin(&path)))
}

/// The old `skin` key as the daemon holds it, a JSON string.
fn legacy_skin(stored: &Fields) -> Option<String> {
    let text = stored.get(LEGACY_SKIN)?;
    serde_json::from_str(text).ok()
}

/// The `skin` the old file named; the layout no longer reads it.
fn read_skin(path: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let table: toml::Table = toml::from_str(&text).ok()?;
    table.get(LEGACY_SKIN)?.as_str().map(str::to_owned)
}

/// An unreadable file is the default look, not a failure worth stopping for.
fn read(path: &std::path::Path) -> Layout {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Layout::default();
    };
    match toml::from_str(&text) {
        Ok(layout) => layout,
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "layout file ignored");
            Layout::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_default_layout_round_trips() {
        let layout = Layout::default();
        let text = toml::to_string_pretty(&layout).expect("serialise");
        let back: Layout = toml::from_str(&text).expect("deserialise");
        assert_eq!(layout, back);
    }

    fn pin(kind: PinKind, id: &str) -> Pin {
        Pin {
            kind,
            id: id.into(),
            name: id.into(),
            source: None,
        }
    }

    fn sourced_pin(kind: PinKind, id: &str, source: &str) -> Pin {
        Pin {
            kind,
            id: id.into(),
            name: id.into(),
            source: Some(source.into()),
        }
    }

    #[test]
    fn legacy_pin_without_source_deserializes_and_matches_any_source() {
        let legacy: Pin = toml::from_str("kind = 'artist'\nid = 'a1'\nname = 'Artist'")
            .expect("deserialise legacy pin");
        assert_eq!(legacy.source, None);
        assert!(legacy.matches_source(Some("local")));
        assert!(legacy.matches_source(Some("navidrome")));
        assert!(legacy.matches_source(None));
    }

    #[test]
    fn pins_filter_and_toggle_independently_per_source() {
        let mut panel = Panel::default();
        panel.toggle_pin(sourced_pin(PinKind::Artist, "1", "local"));
        panel.toggle_pin(sourced_pin(PinKind::Artist, "1", "navidrome"));
        panel.toggle_pin(pin(PinKind::Album, "legacy"));

        assert!(panel.is_pinned_in(PinKind::Artist, "1", Some("local")));
        assert!(panel.is_pinned_in(PinKind::Artist, "1", Some("navidrome")));
        assert!(!panel.is_pinned_in(PinKind::Artist, "1", Some("yt")));

        let local_ids: Vec<String> = panel
            .pins_for(Some("local"))
            .into_iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(local_ids, ["1", "legacy"]);

        let yt_ids: Vec<String> = panel
            .pins_for(Some("yt"))
            .into_iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(yt_ids, ["legacy"]);

        panel.toggle_pin(sourced_pin(PinKind::Artist, "1", "local"));
        assert!(!panel.is_pinned_in(PinKind::Artist, "1", Some("local")));
        assert!(panel.is_pinned_in(PinKind::Artist, "1", Some("navidrome")));
    }

    #[test]
    fn move_pin_in_reorders_only_within_active_source() {
        let mut panel = Panel::default();
        panel.toggle_pin(sourced_pin(PinKind::Artist, "a1", "a"));
        panel.toggle_pin(sourced_pin(PinKind::Artist, "b1", "b"));
        panel.toggle_pin(sourced_pin(PinKind::Artist, "a2", "a"));
        panel.toggle_pin(sourced_pin(PinKind::Artist, "b2", "b"));
        panel.toggle_pin(sourced_pin(PinKind::Artist, "b3", "b"));

        panel.move_pin_in(PinKind::Artist, "b1", Some("b"), 3);
        let b_ids: Vec<String> = panel
            .pins_for(Some("b"))
            .into_iter()
            .map(|p| p.id)
            .collect();
        let a_ids: Vec<String> = panel
            .pins_for(Some("a"))
            .into_iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(b_ids, ["b2", "b3", "b1"]);
        assert_eq!(a_ids, ["a1", "a2"]);
    }

    #[test]
    fn pinning_twice_unpins() {
        let mut panel = Panel::default();
        panel.toggle_pin(pin(PinKind::Album, "a"));
        panel.toggle_pin(pin(PinKind::Artist, "a"));
        assert!(panel.is_pinned(PinKind::Album, "a"));
        panel.toggle_pin(pin(PinKind::Album, "a"));
        assert!(!panel.is_pinned(PinKind::Album, "a"));
        assert!(panel.is_pinned(PinKind::Artist, "a"));
    }

    #[test]
    fn a_pin_moves_to_the_gap_it_is_dropped_on() {
        let mut panel = Panel::default();
        for id in ["a", "b", "c"] {
            panel.toggle_pin(pin(PinKind::Playlist, id));
        }
        panel.move_pin(PinKind::Playlist, "a", 3);
        let ids: Vec<&str> = panel.pins.iter().map(|pin| pin.id.as_str()).collect();
        assert_eq!(ids, ["b", "c", "a"]);
        panel.move_pin(PinKind::Playlist, "a", 0);
        let ids: Vec<&str> = panel.pins.iter().map(|pin| pin.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c"]);
    }

    #[test]
    fn the_catalog_home_opens_on_speed_dial_for_you_feed_and_playlists() {
        let home = CatalogHome::default();
        assert_eq!(
            home.visible(),
            &["speed_dial", "for_you", "catalog", "your_playlists"]
        );
        assert_eq!(home.order.len(), CATALOG_SHELVES.len());
    }

    #[test]
    fn a_home_saved_before_the_hero_gets_it_and_keeps_its_hidden_shelves() {
        let home = Home {
            order: vec![
                "for_you".into(),
                "jump_back_in".into(),
                "top_artists".into(),
            ],
            hidden: vec!["top_artists".into()],
            ..Home::default()
        };
        let arranged = home.arranged();
        assert_eq!(
            &arranged[..4],
            &["speed_dial", "for_you", "hero", "jump_back_in"]
        );
        assert!(arranged.contains(&"top_artists"));
        assert!(!home.visible().contains(&"top_artists"));
        assert_eq!(arranged.len(), SHELVES.len());
    }

    #[test]
    fn activity_opens_by_plays_and_never_moves_the_tracks_order() {
        let mut layout = Layout::default();
        let activity = layout.library_facet(ACTIVITY);
        assert_eq!(activity.sort.field, "plays");
        assert!(activity.sort.descending);
        assert!(activity.columns.iter().any(|column| column.id == "genre"));

        layout.edit_library_facet("tracks", |facet| facet.sort.field = "artist".into());
        assert_eq!(layout.library_facet(ACTIVITY).sort.field, "plays");
        layout.edit_library_facet(ACTIVITY, |facet| facet.sort.field = "album".into());
        assert_eq!(layout.library_facet("tracks").sort.field, "artist");
        assert_eq!(layout.library_facet(ACTIVITY).sort.field, "album");
    }

    #[test]
    fn favorites_borrow_the_tracks_columns_but_not_their_order() {
        let mut layout = Layout::default();
        layout.edit_library_facet("tracks", |facet| facet.density = Density::Compact);
        let favorites = layout.library_facet(FAVORITES);
        assert_eq!(favorites.density, Density::Compact);
        assert!(favorites.sort.field.is_empty());

        layout.edit_library_facet(FAVORITES, |facet| facet.sort.field = "artist".into());
        assert_eq!(layout.library_facet(FAVORITES).sort.field, "artist");
        assert_eq!(layout.library_facet("tracks").sort.field, "title");
    }

    #[test]
    fn an_empty_file_is_the_default_look() {
        let layout: Layout = toml::from_str("").expect("deserialise");
        assert_eq!(layout, Layout::default());
    }

    #[test]
    fn a_key_from_a_later_version_is_ignored() {
        let layout: Layout =
            toml::from_str("what_is_this = 3\n[panel]\nshown = false\n").expect("deserialise");
        assert!(!layout.panel.shown);
        assert_eq!(layout.nav, Nav::default());
    }

    #[test]
    fn the_retired_native_window_controls_read_as_automatic() {
        let layout: Layout =
            toml::from_str("[interface]\ntraffic_lights = \"native\"\nbattery_saver = true\n")
                .expect("deserialise");
        assert_eq!(layout.interface.traffic_lights, TrafficLights::Auto);
        assert!(layout.interface.battery_saver);
    }

    #[test]
    fn a_partial_section_keeps_its_other_defaults() {
        let layout: Layout = toml::from_str("[panel]\nshown = false\n").expect("deserialise");
        assert!(!layout.panel.shown);
        assert_eq!(layout.panel.width, Panel::default().width);
    }

    #[test]
    fn hiding_a_destination_drops_it_from_the_bar() {
        let mut nav = Nav::default();
        nav.hidden.push("discover".into());
        assert!(!nav.visible().contains(&"discover"));
        assert!(nav.visible().contains(&"home"));
    }

    #[test]
    fn a_destination_added_later_shows_up_at_the_end() {
        let nav = Nav {
            order: vec!["home".into(), "library".into()],
            hidden: Vec::new(),
            ..Nav::default()
        };
        let visible = nav.visible();
        assert_eq!(&visible[..2], &["home", "library"]);
        assert_eq!(visible.len(), DESTINATIONS.len());
    }

    #[test]
    fn the_bar_ships_holding_the_primary_destinations() {
        assert_eq!(Nav::default().visible(), PRIMARY);
        assert_eq!(
            PRIMARY,
            ["home", "library", "discover", "radio", "favorites"]
        );
    }

    #[test]
    fn a_layout_without_a_stored_nav_opens_on_five_tabs() {
        let layout = overlay(&Layout::default(), &Fields::new());
        assert_eq!(layout.nav.visible(), PRIMARY);
        assert_eq!(layout.nav.visible().len(), 5);
    }

    #[test]
    fn a_stored_nav_keeps_the_tabs_it_was_saved_with() {
        let saved = Nav {
            hidden: vec!["radio".into(), "downloader".into(), "activity".into()],
            ..Nav::default()
        };
        let stored = Fields::from([(
            "nav".to_string(),
            serde_json::to_string(&saved).expect("serialise"),
        )]);
        let layout = overlay(&Layout::default(), &stored);
        assert_eq!(
            layout.nav.visible(),
            &["home", "library", "discover", "playlists", "favorites"]
        );
    }

    #[test]
    fn resetting_navigation_returns_to_five_tabs() {
        let mut layout = Layout::default();
        layout.nav.hidden = vec![
            "radio".into(),
            "favorites".into(),
            "playlists".into(),
            "downloader".into(),
            "activity".into(),
        ];
        assert_eq!(layout.nav.visible().len(), 3);
        Section::Nav.reset(&mut layout);
        assert_eq!(layout.nav.visible(), PRIMARY);
        assert_eq!(layout.nav.visible().len(), 5);
    }

    #[test]
    fn showing_a_destination_puts_it_back_in_its_designed_place() {
        let mut nav = Nav::default();
        nav.hidden.retain(|name| name != "playlists");
        assert_eq!(
            nav.visible(),
            &[
                "home",
                "library",
                "discover",
                "radio",
                "playlists",
                "favorites"
            ]
        );
    }

    #[test]
    fn reordering_the_bar_survives_a_round_trip() {
        let mut nav = Nav::default();
        nav.order.swap(0, 1);
        let text = toml::to_string_pretty(&nav).expect("serialise");
        let back: Nav = toml::from_str(&text).expect("deserialise");
        assert_eq!(
            back.visible(),
            &["library", "home", "discover", "radio", "favorites"]
        );
    }

    #[test]
    fn moving_a_destination_changes_what_the_bar_draws() {
        let mut nav = Nav::default();
        nav.step("library", -1);
        assert_eq!(
            nav.visible(),
            &["library", "home", "discover", "radio", "favorites"]
        );
    }

    #[test]
    fn the_first_destination_cannot_walk_off_the_front() {
        let mut nav = Nav::default();
        nav.step("home", -1);
        assert_eq!(nav.visible(), Nav::default().visible());
    }

    #[test]
    fn a_partial_order_still_moves_the_right_one() {
        let mut nav = Nav {
            order: vec!["home".into()],
            hidden: Vec::new(),
            ..Nav::default()
        };
        nav.step("radio", -1);
        assert_eq!(
            &nav.visible()[..4],
            &["home", "library", "radio", "discover"]
        );
    }

    #[test]
    fn showing_and_hiding_a_name_is_idempotent() {
        let mut home = Home::default();
        home.show("top_artists", false);
        home.show("top_artists", false);
        assert_eq!(home.hidden, vec!["top_artists".to_string()]);
        home.show("top_artists", true);
        assert!(home.hidden.is_empty());
    }

    #[test]
    fn moving_a_shelf_changes_what_the_page_draws() {
        let mut home = Home::default();
        home.step("jump_back_in", -1);
        assert_eq!(
            &home.visible()[..4],
            &["speed_dial", "for_you", "jump_back_in", "hero"]
        );
    }

    #[test]
    fn a_move_steps_over_a_name_this_build_does_not_draw() {
        let mut home = saved(&["for_you", "from_a_newer_build", "hero", "jump_back_in"]);
        home.step("hero", -1);
        assert_eq!(
            &home.visible()[..4],
            &["speed_dial", "hero", "for_you", "jump_back_in"]
        );
        assert_eq!(home.order[2], "from_a_newer_build");
    }

    #[test]
    fn speed_dial_leads_a_fresh_home() {
        assert_eq!(
            &Home::default().visible()[..4],
            &["speed_dial", "for_you", "hero", "jump_back_in"]
        );
    }

    fn saved(names: &[&str]) -> Home {
        Home {
            order: names.iter().map(|name| name.to_string()).collect(),
            hidden: Vec::new(),
            ..Home::default()
        }
    }

    // The order a person saved before for_you existed, with their own moves in it.
    const BEFORE_FOR_YOU: &[&str] = &[
        "recently_added",
        "jump_back_in",
        "made_for_you",
        "your_playlists",
        "top_artists",
        "recently_played",
    ];

    #[test]
    fn a_shelf_new_to_a_saved_order_lands_by_its_designed_neighbour() {
        let home = saved(BEFORE_FOR_YOU);
        assert_eq!(
            home.visible(),
            &[
                "listen_now",
                "recently_added",
                "speed_dial",
                "for_you",
                "hero",
                "jump_back_in",
                "new_releases",
                "made_for_you",
                "your_playlists",
                "top_artists",
                "recently_played",
            ]
        );
    }

    #[test]
    fn moving_a_shelf_in_an_old_order_keeps_the_new_one_by_its_neighbour() {
        let mut home = saved(BEFORE_FOR_YOU);
        home.step("recently_played", -1);
        assert_eq!(
            home.order,
            [
                "listen_now",
                "recently_added",
                "speed_dial",
                "for_you",
                "hero",
                "jump_back_in",
                "new_releases",
                "made_for_you",
                "your_playlists",
                "recently_played",
                "top_artists",
            ]
        );
    }

    #[test]
    fn a_new_shelf_never_unhides_or_moves_the_ones_placed_by_hand() {
        let mut home = saved(BEFORE_FOR_YOU);
        home.hidden.push("jump_back_in".into());
        let visible = home.visible();
        assert!(!visible.contains(&"jump_back_in"));
        assert_eq!(
            &visible[..3],
            &["listen_now", "recently_added", "speed_dial"]
        );
        assert_eq!(visible.last(), Some(&"recently_played"));
    }

    #[test]
    fn a_new_last_name_follows_its_previous_neighbour() {
        let mut order = vec!["library".to_string(), "home".to_string()];
        place_missing(&mut order, &["library", "home", "later"]);
        assert_eq!(order, ["library", "home", "later"]);
    }

    #[test]
    fn a_hidden_new_shelf_stays_hidden() {
        let mut home = saved(BEFORE_FOR_YOU);
        home.hidden.push("for_you".into());
        assert!(!home.visible().contains(&"for_you"));
    }

    #[test]
    fn an_unknown_destination_name_is_dropped() {
        let nav = Nav {
            order: vec!["gone".into(), "home".into()],
            ..Nav::default()
        };
        assert!(!nav.visible().contains(&"gone"));
    }

    #[test]
    fn resetting_a_section_leaves_the_others_alone() {
        let mut layout = Layout::default();
        layout.panel.shown = false;
        layout.first_use_hint_dismissed = true;
        Section::Panel.reset(&mut layout);
        assert!(layout.panel.shown);
        assert!(layout.first_use_hint_dismissed);
    }

    #[test]
    fn resetting_everything_keeps_where_the_window_was() {
        let mut layout = Layout::default();
        layout.window.width = Some(1200.);
        layout.first_use_hint_dismissed = true;
        Section::All.reset(&mut layout);
        assert_eq!(layout.window.width, Some(1200.));
        assert!(!layout.first_use_hint_dismissed);
    }

    #[test]
    fn a_remembered_entry_moves_to_the_front_and_the_list_stays_capped() {
        let mut list = vec!["b".to_string(), "c".to_string()];
        Palette::remember(&mut list, "b".into(), 2);
        assert_eq!(list, ["b", "c"]);
        Palette::remember(&mut list, "a".into(), 2);
        assert_eq!(list, ["a", "b"]);
    }

    #[test]
    fn a_job_kind_nobody_configured_still_toasts() {
        let notifications = Notifications::default();
        assert!(notifications.toasts("scan"));
    }

    #[test]
    fn what_is_stored_is_what_comes_back() {
        let mut layout = Layout::default();
        layout.panel.shown = true;
        layout.interface.scale = 1.25;
        layout.nav.position = NavPosition::Left;
        layout
            .shortcuts
            .insert("play.toggle".into(), "ctrl-space".into());
        assert_eq!(overlay(&Layout::default(), &fields(&layout)), layout);
    }

    #[test]
    fn a_stored_player_without_a_size_keeps_the_normal_bar() {
        let stored = Fields::from([(
            "player".to_string(),
            "{\"cover\": \"large\", \"shuffle\": false}".to_string(),
        )]);
        let layout = overlay(&Layout::default(), &stored);
        assert_eq!(layout.player.size, PlayerSize::Normal);
        assert_eq!(layout.player.cover, TileSize::Large);
        assert!(!layout.player.shuffle);
    }

    #[test]
    fn each_player_size_is_stored_and_resets_with_the_player() {
        for size in [PlayerSize::Small, PlayerSize::Normal, PlayerSize::Large] {
            let mut layout = Layout::default();
            layout.player.size = size;
            layout.interface.scale = 1.25;
            let mut stored = overlay(&Layout::default(), &fields(&layout));
            assert_eq!(stored.player.size, size);
            Section::Player.reset(&mut stored);
            assert_eq!(stored.player.size, PlayerSize::Normal);
            assert_eq!(stored.interface.scale, 1.25);
        }
    }

    #[test]
    fn every_top_level_field_is_its_own_key() {
        let keys: Vec<String> = fields(&Layout::default()).into_keys().collect();
        assert!(keys.contains(&"nav".to_string()));
        assert!(keys.contains(&"window".to_string()));
        assert!(!keys.contains(&IMPORTED.to_string()));
        assert!(keys.contains(&"album_sort".to_string()));
        assert!(!keys.contains(&"ui".to_string()));
    }

    #[test]
    fn a_sort_the_daemon_seeded_reads_back() {
        let stored = Fields::from([(
            "album_sort".to_string(),
            r#"[{"field":"Year","direction":"Desc"}]"#.to_string(),
        )]);
        let layout = overlay(&Layout::default(), &stored);
        assert_eq!(
            layout.ui.album_sort,
            vec![config::SortCriterion::new(
                config::AlbumSortField::Year,
                config::SortDirection::Desc
            )]
        );
    }

    #[test]
    fn the_albums_facet_reads_and_writes_the_seeded_prefs() {
        let stored = Fields::from([
            ("album_view_mode".to_string(), r#""List""#.to_string()),
            (
                "album_sort".to_string(),
                r#"[{"field":"Year","direction":"Desc"},{"field":"Title","direction":"Asc"}]"#
                    .to_string(),
            ),
            (
                "artist_sort".to_string(),
                r#"[{"field":"Albums","direction":"Desc"}]"#.to_string(),
            ),
        ]);
        let mut layout = overlay(&Layout::default(), &stored);
        let albums = layout.library_facet("albums");
        assert_eq!(albums.mode, ViewMode::Table);
        assert_eq!(albums.sort.field, "year");
        assert!(albums.sort.descending);
        assert_eq!(layout.library_facet("artists").sort.field, "albums");

        let stack = layout.ui.album_sort.clone();
        layout.edit_library_facet("albums", |facet| facet.tile = TileSize::Large);
        assert_eq!(layout.ui.album_sort, stack);

        layout.edit_library_facet("albums", |facet| {
            facet.mode = ViewMode::Grid;
            facet.sort = Sort {
                field: "artist".into(),
                descending: false,
            };
        });
        assert_eq!(layout.ui.album_view_mode, AlbumViewMode::Grid);
        assert_eq!(
            layout.ui.album_sort,
            vec![SortCriterion::new(
                AlbumSortField::Artist,
                SortDirection::Asc
            )]
        );
    }

    #[test]
    fn a_value_that_no_longer_reads_drops_only_itself() {
        let stored = Fields::from([
            ("library_view".to_string(), "\"albums\"".to_string()),
            ("panel".to_string(), "{\"shown\": \"yes\"}".to_string()),
            ("motion".to_string(), "not json".to_string()),
            (IMPORTED.to_string(), "1".to_string()),
        ]);
        let layout = overlay(&Layout::default(), &stored);
        assert_eq!(layout.library_view.as_deref(), Some("albums"));
        assert_eq!(layout.panel, Panel::default());
        assert_eq!(layout.motion, Motion::default());
    }

    #[test]
    fn preferences_stored_before_the_snow_existed_have_it_on() {
        let stored = Fields::from([("interface".to_string(), "{\"scale\": 1.1}".to_string())]);
        let layout = overlay(&Layout::default(), &stored);
        assert_eq!(layout.interface.scale, 1.1);
        assert!(layout.interface.snow);
    }

    #[test]
    fn the_old_skin_key_reads_from_the_daemon_and_from_the_old_file() {
        let stored = Fields::from([(LEGACY_SKIN.to_string(), "\"material3\"".to_string())]);
        assert_eq!(legacy_skin(&stored).as_deref(), Some("material3"));
        assert_eq!(legacy_skin(&Fields::new()), None);
        let dir = std::env::temp_dir().join(format!("kopuz-skin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("layout.toml");
        std::fs::write(&path, "skin = \"material3\"\n[panel]\nshown = true\n").expect("write");
        assert_eq!(read_skin(&path).as_deref(), Some("material3"));
        std::fs::write(&path, "[panel]\nshown = true\n").expect("write");
        assert_eq!(read_skin(&path), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_old_file_still_reads_for_its_import() {
        let dir = std::env::temp_dir().join(format!("kopuz-layout-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("layout.toml");
        std::fs::write(&path, "library_view = \"albums\"\n[panel]\nshown = false\n")
            .expect("write");
        let layout = read(&path);
        assert_eq!(layout.library_view.as_deref(), Some("albums"));
        assert!(!layout.panel.shown);
        std::fs::remove_dir_all(&dir).ok();
    }
}
