//! Albums, artists and playlists: one virtualized band grid, with a jump rail and type-ahead.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use api::{AlbumInfo, ArtistInfo, PlaylistInfo, QueueContext};
use components::format::t_with;
use components::style;
use components::{
    DownloadToggle, Frame, GridMode, JumpRail, PlayState, TileRow, ToggleSize, rail_letter,
};
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, IntoElement, Pixels, SharedString, Window, px, rems,
};
use store::layout::ViewMode;
use store::{Navigator, Pictured, PlayerModel, Route, Target, actions};

use crate::facet::Facet;
use crate::{Library, Tile};

/// Below this, every tile is on screen already and a rail would be decoration.
const RAIL_FROM: usize = 40;

/// A random order that `seed` alone decides. Each entry's place hangs on its own id, so one that comes or
/// goes leaves the others in order.
fn shuffle<T>(entries: &mut [T], seed: u32, id: impl Fn(&T) -> &str) {
    entries.sort_by_cached_key(|entry| {
        let mut hasher = DefaultHasher::new();
        (seed, id(entry)).hash(&mut hasher);
        hasher.finish()
    });
}

impl Library {
    /// The tiles this facet draws, built once per change rather than once per frame.
    pub(crate) fn rebuild_tiles(&mut self, cx: &mut Context<Self>) {
        let mut tiles = match self.filters().facet {
            Facet::Albums => self.album_tiles(cx),
            Facet::Artists => self.artist_tiles(cx),
            Facet::Playlists => self.playlist_tiles(cx),
            Facet::Tracks => Vec::new(),
        };
        // The daemon orders albums and artists; only the playlist catalog is held and ordered here.
        if self.filters().facet == Facet::Playlists {
            let descending = self.sort().descending;
            let field = self.sort().field.clone();
            tiles.sort_by(|left, right| {
                let order = match field.as_str() {
                    "tracks" => left.sort_rank.cmp(&right.sort_rank),
                    _ => left.sort_key.cmp(&right.sort_key),
                };
                let order = match descending {
                    true => order.reverse(),
                    false => order,
                };
                // Folders lead whichever way the playlists run, the way the Dioxus page laid them out.
                right.folder.cmp(&left.folder).then(order)
            });
        }
        if let Some(seed) = self.shuffle {
            shuffle(&mut tiles, seed, |tile| &tile.id);
        }
        self.rail_letters = self.whole.then(|| {
            tiles
                .iter()
                .map(|tile| rail_letter(&tile.sort_key))
                .collect()
        });
        self.tiles = tiles;
    }

    fn album_tiles(&self, cx: &Context<Self>) -> Vec<Tile> {
        let Some(page) = self.albums.read(cx).value() else {
            return Vec::new();
        };
        page.albums
            .iter()
            .map(|album| self.album_tile(album))
            .collect()
    }

    fn album_tile(&self, album: &AlbumInfo) -> Tile {
        let playing = self.playing.is_album(&album.id);
        Tile {
            id: SharedString::from(album.id.clone()),
            title: SharedString::from(album.title.clone()),
            subtitle: SharedString::from(album.artist.clone()),
            artwork: album.artwork.clone(),
            sort_key: album.title.to_lowercase(),
            sort_rank: album.year as u64,
            playing,
            target: Target::Album {
                id: album.id.clone().into(),
                title: album.title.clone().into(),
            },
            route: Route::Album(album.id.clone().into()),
            pictured: Some(Pictured::Album {
                artist: album.artist.clone().into(),
                title: album.title.clone().into(),
            }),
            placeholder: Facet::Albums.placeholder(),
            folder: false,
            offline: None,
        }
    }

    fn artist_tiles(&self, cx: &Context<Self>) -> Vec<Tile> {
        let Some(page) = self.artists.read(cx).value() else {
            return Vec::new();
        };
        page.artists
            .iter()
            .map(|artist| self.artist_tile(artist))
            .collect()
    }

    fn artist_tile(&self, artist: &ArtistInfo) -> Tile {
        let playing = self.playing.is_artist(&artist.key);
        Tile {
            // The id is the key, since a selection hands it back to `artist_tracks`.
            id: SharedString::from(artist.key.to_string()),
            title: SharedString::from(artist.name.clone()),
            subtitle: t_with(
                "library_artist_tracks",
                &[("count", artist.track_count.into())],
            ),
            artwork: artist.artwork.clone(),
            sort_key: artist.name.to_lowercase(),
            sort_rank: artist.track_count as u64,
            playing,
            target: Target::Artist {
                key: artist.key.clone(),
                name: artist.name.clone().into(),
            },
            route: Route::Artist(artist.key.clone()),
            pictured: Some(Pictured::Artist(artist.name.clone().into())),
            placeholder: Facet::Artists.placeholder(),
            folder: false,
            offline: None,
        }
    }

    /// The grid itself: bands of tiles, or one row per entry, beside the jump rail.
    pub(crate) fn grid(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let facet = self.filters().facet;
        let mode = match self.mode {
            ViewMode::Grid => GridMode::Tiles,
            ViewMode::Table => GridMode::Rows,
        };
        let rail = self.jump_rail(cx);
        self.grid.set_phone_columns(self.phone_columns());
        let tile = self.grid.tile_width(px(self.tile.width()), cx);
        self.grid
            .bands(
                self.total(),
                tile,
                mode,
                move |this: &mut Library, index, window, cx| {
                    this.cell(index, mode, facet, window, cx)
                },
            )
            .visit(|this: &mut Library, shown, window, cx| this.ensure_window(&shown, window, cx))
            .rail(rail)
            .bottom_inset(crate::phone_clearance(cx))
            .build(window, cx)
    }

    /// How many tiles a phone's band holds: three at the small size, two otherwise.
    pub(crate) fn phone_columns(&self) -> usize {
        match self.tile {
            store::layout::TileSize::Small => 3,
            _ => 2,
        }
    }

    /// One entry of the grid, or the shape that stands in for it until its page arrives.
    fn cell(
        &mut self,
        index: usize,
        mode: GridMode,
        facet: Facet,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        profile::elements::built();
        let width = self.grid.tile_width(px(self.tile.width()), cx);
        let Some(tile) = self.tile_at(index).cloned() else {
            return match mode {
                GridMode::Tiles => {
                    crate::skeleton::tile(width, facet.round_tiles(), cx).into_any_element()
                }
                GridMode::Rows => crate::skeleton::catalog_row(
                    store::ConfigModel::global(cx).read(cx).row_images(),
                    cx,
                )
                .into_any_element(),
            };
        };
        match mode {
            GridMode::Tiles => self.card(&tile, index, width, facet, window, cx),
            GridMode::Rows => self.line_of(&tile, index, facet, cx),
        }
    }

    fn card(
        &self,
        tile: &Tile,
        index: usize,
        width: Pixels,
        facet: Facet,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let corner = tile.offline.clone().map(|(keys, offline)| {
            DownloadToggle::new(format!("download-{}", tile.id), keys)
                .size(ToggleSize::Corner)
                .offline(offline)
                .on_toggle(commands::set_offline)
        });
        let (cover, frame) = match components::phone::is_compact(cx) {
            true => (width, Frame::Bare),
            false => (width - style::to_px(rems(2.), window), Frame::Card),
        };
        let card = components::Tile::new(tile.id.clone(), tile.title.clone())
            .subtitle(tile.subtitle.clone())
            .artwork(tile.artwork.as_ref())
            .size(cover)
            .round(facet.round_tiles())
            .placeholder(tile.placeholder)
            .frame(frame)
            .tab_stop(false)
            .playing(tile.playing)
            .selected(self.selection.contains(&tile.id))
            .cursor(self.selection.cursor() == Some(index))
            .on_click(self.click_listener(tile.clone(), index, cx))
            .corner(corner)
            .menu(Some(tile.target.clone()));
        let context = match &tile.target {
            Target::Album { id, .. } => Some(QueueContext::Album { id: id.to_string() }),
            Target::Playlist { id, .. } => Some(QueueContext::Playlist { id: id.to_string() }),
            _ => None,
        };
        let card = match context {
            Some(context) => {
                let current = tile.playing;
                let state = match current && PlayerModel::global(cx).read(cx).is_playing() {
                    true => PlayState::Playing,
                    false => PlayState::Idle,
                };
                card.play(state, move |_, _, cx| match current {
                    true => PlayerModel::global(cx).update(cx, |player, cx| player.toggle(cx)),
                    false => actions::play_context(context.clone(), Some(0), cx),
                })
            }
            None => card,
        };
        match tile.pictured.clone() {
            Some(pictured) => card.pictured(pictured),
            None => card,
        }
        .into_any_element()
    }

    fn line_of(
        &self,
        tile: &Tile,
        index: usize,
        facet: Facet,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = TileRow::new(tile.id.clone(), tile.title.clone())
            .thumb(store::ConfigModel::global(cx).read(cx).row_images())
            .subtitle(tile.subtitle.clone())
            .artwork(tile.artwork.as_ref())
            .round(facet.round_tiles())
            .placeholder(tile.placeholder)
            .tab_stop(false)
            .playing(tile.playing)
            .selected(self.selection.contains(&tile.id))
            .cursor(self.selection.cursor() == Some(index))
            .on_click(self.click_listener(tile.clone(), index, cx))
            .menu(Some(tile.target.clone()));
        match tile.pictured.clone() {
            Some(pictured) => row.pictured(pictured),
            None => row,
        }
        .into_any_element()
    }

    /// A plain click opens; ctrl and shift build a selection, the same as in the table.
    fn click_listener(
        &self,
        tile: Tile,
        index: usize,
        cx: &mut Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this: &mut Library, event: &ClickEvent, window, cx| {
            window.focus(&this.focus, cx);
            let modifiers = event.modifiers();
            let id = tile.id.to_string();
            if modifiers.secondary() {
                this.selection.toggle(&id, index);
            } else if modifiers.shift && this.selection.is_active() {
                let ids: Vec<String> = this.tiles.iter().map(|tile| tile.id.to_string()).collect();
                let offset = this.tile_offset();
                this.selection.extend_to(index, move |slot| {
                    crate::window_item(&ids, offset, slot).cloned()
                });
            } else if this.selection.is_active() {
                this.selection.toggle(&id, index);
            } else {
                this.selection.set_cursor(Some(index));
                Navigator::navigate(tile.route.clone(), cx);
                return;
            }
            cx.notify();
        })
    }

    /// The letters down the right edge, while every tile is held and they are in title order.
    fn jump_rail(&self, cx: &mut Context<Self>) -> Option<JumpRail> {
        if components::phone::is_compact(cx) {
            return None;
        }
        if self.total() < RAIL_FROM || self.sort().field != "title" || self.shuffle.is_some() {
            return None;
        }
        let page = cx.entity().downgrade();
        if !self.whole {
            let letters = self.letters.read(cx);
            let offsets = match (self.filters().facet, letters.is_stale()) {
                (Facet::Albums | Facet::Artists, false) => letters.value().cloned()?,
                _ => return None,
            };
            if offsets.is_empty() {
                return None;
            }
            return Some(JumpRail::new_offsets(
                "library-rail",
                offsets,
                move |offset, window, cx| {
                    page.update(cx, |this, cx| this.jump_to_offset(offset, window, cx))
                        .ok();
                },
            ));
        }
        let present = self.rail_letters.clone()?;
        Some(JumpRail::new(
            "library-rail",
            present,
            move |letter, _, cx| {
                page.update(cx, |this, cx| this.jump_to_letter(letter, cx))
                    .ok();
            },
        ))
    }

    /// Land on an entry of a paged catalog, and ask for the window around it before it scrolls into view.
    fn jump_to_offset(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.selection.set_cursor(Some(offset));
        self.jump_to(offset);
        let reach = self.grid.columns().max(1) * 4;
        self.ensure_window(&(offset..offset + reach), window, cx);
        cx.notify();
    }

    fn jump_to_letter(&mut self, letter: char, cx: &mut Context<Self>) {
        let Some(index) = self
            .tiles
            .iter()
            .position(|tile| rail_letter(&tile.sort_key) == letter)
        else {
            return;
        };
        let index = index + self.tile_offset();
        self.selection.set_cursor(Some(index));
        self.jump_to(index);
        cx.notify();
    }
}

pub(crate) fn playlist_tile(playlist: &PlaylistInfo, playing: bool) -> Tile {
    Tile {
        id: SharedString::from(playlist.id.clone()),
        title: SharedString::from(playlist.name.clone()),
        subtitle: t_with(
            "playlist_track_count",
            &[("count", playlist.track_keys.len().into())],
        ),
        artwork: playlist.artwork.clone(),
        sort_key: playlist.name.to_lowercase(),
        sort_rank: playlist.track_keys.len() as u64,
        playing,
        target: Target::Playlist {
            id: playlist.id.clone().into(),
            name: playlist.name.clone().into(),
        },
        route: Route::Playlist(playlist.id.clone().into()),
        pictured: Some(Pictured::Playlist(playlist.name.clone().into())),
        placeholder: Facet::Playlists.placeholder(),
        folder: false,
        offline: None,
    }
}

#[cfg(test)]
mod tests {
    use super::shuffle;

    fn shuffled(ids: &[&'static str], seed: u32) -> Vec<&'static str> {
        let mut ids = ids.to_vec();
        shuffle(&mut ids, seed, |id| id);
        ids
    }

    #[test]
    fn a_random_order_survives_a_refresh_and_changes_with_the_seed() {
        let ids = ["a", "b", "c", "d", "e", "f", "g", "h"];
        let order = shuffled(&ids, 7);
        assert_ne!(order, ids);
        assert_ne!(order, shuffled(&ids, 8));
        // The daemon answering in another order, or without one entry, moves none of the others.
        assert_eq!(
            shuffled(&["h", "c", "a", "g", "b", "f", "e", "d"], 7),
            order
        );
        let without: Vec<&str> = order.iter().copied().filter(|id| *id != "d").collect();
        assert_eq!(shuffled(&["a", "b", "c", "e", "f", "g", "h"], 7), without);
    }
}
