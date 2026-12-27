//! One shelf card: the shared tile, sized for a shelf, with what its play button starts.

use api::QueueContext;
use components::{PlayState, Slot, TileRow, style};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, Pixels, Styled as _, div, px};
use store::{PlayerModel, QueueModel, actions};

use crate::data::{Play, Tile};

/// `gap-5` between cards.
pub(crate) const GAP: f32 = 20.;

/// The catalog's shelf tile (`discover/src/shelves.rs:26`), so Home's rows and the feed's line up.
pub(crate) const TILE: Pixels = px(176.);

/// A phone's card: two and a half to the screen's width, so a shelf reads as a row that scrolls.
const PHONE_TILE: Pixels = px(148.);

/// How wide a shelf's cards are drawn here.
pub(crate) fn tile_size(cx: &App) -> Pixels {
    match components::phone::is_compact(cx) {
        true => PHONE_TILE,
        false => TILE,
    }
}

/// The queue's current track, as far as a card's play button cares.
#[derive(Clone, Default)]
pub(crate) struct Now {
    album_id: String,
    key: String,
    /// The playlist the queue was built from, when it was built from one.
    playlist: Option<String>,
    playing: bool,
}

impl Now {
    pub(crate) fn read(playing: bool, cx: &App) -> Self {
        let queue = QueueModel::global(cx);
        let Some(track) = queue.read(cx).current() else {
            return Self::default();
        };
        Self {
            album_id: track.album_id.clone(),
            key: track.key.clone(),
            playlist: match store::PlayerModel::global(cx).read(cx).queue_context() {
                Some(api::QueueContext::Playlist { id, .. }) => Some(id.clone()),
                _ => None,
            },
            playing,
        }
    }

    /// Whether the current track is what `play` names.
    pub(crate) fn is(&self, play: &Play) -> bool {
        match play {
            Play::Album(id) => !self.album_id.is_empty() && &self.album_id == id,
            Play::Track(key) => !self.key.is_empty() && &self.key == key,
            Play::Playlist(id) => self.playlist.as_ref() == Some(id),
            _ => false,
        }
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.playing
    }
}

pub(crate) fn card(tile: &Tile, now: &Now, size: Pixels, slot: Slot) -> AnyElement {
    let mut card = components::Tile::new(tile.key.clone(), tile.title.clone())
        .slot(slot)
        .subtitle(tile.subtitle.clone())
        .artwork(tile.artwork.as_ref())
        .size(size)
        .round(tile.round)
        .placeholder(tile.placeholder)
        // Upstream only artists and playlists take the accent; an album title stays white.
        .tint(tile.round || matches!(tile.play, Play::Playlist(_)))
        .pictured(tile.pictured.clone())
        .menu(Some(tile.target.clone()));
    if let Some(route) = tile.route.clone() {
        card = card.route(route);
    }
    if let Play::Radio(key) = &tile.play {
        let key = key.clone();
        card = card.on_click(move |_, _, cx| actions::start_track_radio(key.clone(), cx));
    }
    if !matches!(tile.play, Play::None) {
        let current = now.is(&tile.play);
        let state = match current && now.playing {
            true => PlayState::Playing,
            false => PlayState::Idle,
        };
        let play = tile.play.clone();
        card = card.play(state, move |_, _, cx| start(&play, current, cx));
    }
    card.into_any_element()
}

/// The same card as a raised row, for a shelf laid out as a list.
pub(crate) fn row(tile: &Tile, now: &Now, cx: &App) -> AnyElement {
    let current = now.is(&tile.play);
    let mut row = TileRow::new(tile.key.clone(), tile.title.clone())
        .subtitle(tile.subtitle.clone())
        .artwork(tile.artwork.as_ref())
        .placeholder(tile.placeholder)
        .pictured(tile.pictured.clone())
        .playing(current)
        .menu(Some(tile.target.clone()));
    if let Some(route) = tile.route.clone() {
        row = row.route(route);
    }
    if !matches!(tile.play, Play::None) {
        let state = match current && now.playing {
            true => PlayState::Playing,
            false => PlayState::Idle,
        };
        let play = tile.play.clone();
        row = row.play(state, move |_, _, cx| start(&play, current, cx));
    }
    div()
        .min_w_0()
        .rounded(style::radius_xl())
        .border_1()
        .border_color(style::white(style::BORDER_SOFT, cx))
        .bg(style::white(style::RAISED, cx))
        .child(row)
        .into_any_element()
}

pub(crate) fn start(play: &Play, current: bool, cx: &mut App) {
    if current {
        PlayerModel::global(cx).update(cx, |player, cx| player.toggle(cx));
        return;
    }
    match play {
        Play::Album(id) => {
            actions::play_context(QueueContext::Album { id: id.clone() }, Some(0), cx)
        }
        Play::Playlist(id) => {
            actions::play_context(QueueContext::Playlist { id: id.clone() }, Some(0), cx)
        }
        Play::Track(key) => actions::play_tracks(vec![key.clone()], Some(0), cx),
        Play::Radio(key) => actions::start_track_radio(key.clone(), cx),
        Play::None => {}
    }
}
