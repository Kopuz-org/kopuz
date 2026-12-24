//! Albums as virtualized tiles or rows, in the order the daemon listed them.

use std::cmp::Ordering;
use std::rc::Rc;

use api::AlbumInfo;
use config::AlbumSortField;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, IntoElement as _, Pixels, SharedString, Window, px,
};

use crate::cards::{Frame, album_row, album_tile, album_tile_dated};
use crate::cover_overlay::PlayState;
use crate::format::t;
use crate::grid::{GridMode, TileGrid};
use crate::phone;

// `grid-cols-[repeat(auto-fill,minmax(180px,1fr))]`: GPUI wraps flex children instead, at the column's minimum.
const TILE: Pixels = px(180.);
// The framed tile's `p-4` on both sides, which its cover sits inside.
const CARD_INSET: Pixels = px(32.);

type Play = Rc<dyn Fn(&AlbumInfo, &mut Window, &mut App)>;

/// Every album of a listing, drawn in bands of tiles or as rows, built only once on screen.
pub struct AlbumCollection {
    grid: TileGrid,
    playing: Option<SharedString>,
    on_play: Option<Play>,
    dated: bool,
    guests: Option<(usize, SharedString)>,
}

impl AlbumCollection {
    pub fn new(id: &'static str) -> Self {
        Self {
            grid: TileGrid::new(id).stretch(true),
            playing: None,
            on_play: None,
            dated: false,
            guests: None,
        }
    }

    /// The album whose tracks are playing now, which its tile marks.
    pub fn set_playing(&mut self, album_id: Option<SharedString>) {
        self.playing = album_id;
    }

    /// What the play button on a tile or row does; without one the tiles carry no button.
    pub fn set_on_play(&mut self, play: impl Fn(&AlbumInfo, &mut Window, &mut App) + 'static) {
        self.on_play = Some(Rc::new(play));
    }

    /// Put the year under each title, for a listing that is not read by artist.
    pub fn set_dated(&mut self, dated: bool) {
        self.dated = dated;
    }

    /// Where other artists' albums start in the listing, and the title they go under.
    pub fn set_guests(&mut self, guests: Option<(usize, SharedString)>) {
        self.guests = guests;
    }

    /// The albums as the page's own scroller; `albums` is shared so a band never clones the listing.
    pub fn bands<V: 'static>(
        &self,
        albums: Rc<[AlbumInfo]>,
        mode: GridMode,
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> AnyElement {
        let compact = phone::is_compact(cx);
        let tile = self.grid.tile_width(TILE, cx);
        let slots = self.grid.slots();
        let live = store::PlayerModel::global(cx).read(cx).is_playing();
        let own = self.guests.as_ref().map_or(albums.len(), |(at, _)| *at);
        let alone = own == albums.len();
        let (playing, on_play, dated) = (self.playing.clone(), self.on_play.clone(), self.dated);
        self.grid
            .bands(
                albums.len(),
                tile,
                mode,
                move |_: &mut V, index, window, cx| {
                    let album = &albums[index];
                    let here = playing.as_deref() == Some(album.id.as_str());
                    let state = match here && live {
                        true => PlayState::Playing,
                        false => PlayState::Idle,
                    };
                    let slot = slots.slot(index, window);
                    let press = on_play.clone().map(|play| {
                        let album = album.clone();
                        move |_: &ClickEvent, window: &mut Window, cx: &mut App| match here {
                            true => store::PlayerModel::global(cx)
                                .update(cx, |player, cx| player.toggle(cx)),
                            false => play(&album, window, cx),
                        }
                    });
                    match mode {
                        GridMode::Tiles => {
                            let base = match dated {
                                // Bands take the first one's height, so among guests no tile goes without a subtitle.
                                true if index < own && (alone || album.year > 0) => {
                                    album_tile_dated(album)
                                }
                                true if album.year > 0 => album_tile(album)
                                    .subtitle(format!("{} · {}", album.artist, album.year)),
                                _ => album_tile(album),
                            };
                            let base = match compact {
                                true => base.size(tile),
                                false => base.size(tile - CARD_INSET).frame(Frame::Card),
                            };
                            let base = base.playing(here).slot(slot);
                            let tile = match press {
                                Some(press) => base.play(state, press),
                                None => base,
                            };
                            tile.into_any_element()
                        }
                        GridMode::Rows => {
                            let base = album_row(album)
                                .thumb(store::ConfigModel::global(cx).read(cx).row_images())
                                .playing(here)
                                .slot(slot);
                            let row = match press {
                                Some(press) => base.play(state, press),
                                None => base,
                            };
                            row.into_any_element()
                        }
                    }
                },
            )
            .section(self.guests.clone())
            .keyboard(true)
            .build(window, cx)
    }
}

/// The fields worth offering: one nothing carries a value for would sort the list into the order it had.
pub fn available_fields(albums: &[AlbumInfo], with_artist: bool) -> Vec<AlbumSortField> {
    let mut fields = vec![AlbumSortField::Title];
    if with_artist {
        fields.push(AlbumSortField::Artist);
    }
    if albums.iter().any(|album| album.year > 0) {
        fields.push(AlbumSortField::Year);
    }
    if albums.iter().any(|album| !album.genre.trim().is_empty()) {
        fields.push(AlbumSortField::Genre);
    }
    fields
}

pub fn field_label(field: AlbumSortField) -> SharedString {
    t(match field {
        AlbumSortField::Title => "sort_field_title",
        AlbumSortField::Artist => "sort_field_artist",
        AlbumSortField::Year => "sort_field_year",
        AlbumSortField::Genre => "sort_field_genre",
        AlbumSortField::RecentlyAdded => "sort_field_date_added",
        AlbumSortField::TrackCount => "sort_field_tracks",
        AlbumSortField::LastPlayed => "sort_field_last_played",
    })
}

/// Case-insensitive without allocating: a comparator runs O(n log n) times over a whole library.
pub fn compare_text(left: &str, right: &str) -> Ordering {
    left.trim()
        .chars()
        .flat_map(char::to_lowercase)
        .cmp(right.trim().chars().flat_map(char::to_lowercase))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn album(title: &str, year: u16) -> AlbumInfo {
        AlbumInfo {
            title: title.to_string(),
            year,
            ..AlbumInfo::default()
        }
    }

    #[test]
    fn a_field_nothing_carries_is_not_offered() {
        let fields = available_fields(&[album("a", 0)], false);
        assert_eq!(fields, [AlbumSortField::Title]);
    }
}
