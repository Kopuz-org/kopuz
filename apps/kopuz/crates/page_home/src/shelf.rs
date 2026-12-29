//! A shelf: the shared carousel, titled by its name and filled with its cards.

use components::format::t;
use components::{Arrows, Carousel, Heading, SectionHeading};
use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, Pixels, ScrollHandle, Styled as _, Window,
    div, px,
};

use crate::cards::{GAP, Now, card, row};
use crate::data::{Form, LISTEN_NOW_ROWS, Shelf};

pub(crate) fn shelf(shelf: &Shelf, handle: &ScrollHandle, now: &Now, size: Pixels) -> AnyElement {
    carousel(shelf, handle, now, size).into_any_element()
}

/// A Listen Now row's least width before another column is worth it.
const ROW_MIN: Pixels = px(300.);
/// The grid's `gap_4`.
const ROW_GAP: Pixels = px(16.);

/// Listen Now as `ListenNowStyle::List` draws it: a grid of album rows, one to three columns by the room it has.
pub(crate) fn rows(shelf: &Shelf, now: &Now, window: &mut Window, cx: &mut App) -> AnyElement {
    let room = components::measure::width("home-listen-now-width", window, cx);
    let columns: u16 = match (components::phone::is_compact(cx), room.get(cx)) {
        (true, _) => 1,
        (false, Some(width)) => {
            (((width + ROW_GAP) / (ROW_MIN + ROW_GAP)).floor() as u16).clamp(1, 3)
        }
        (false, None) => match window.viewport_size().width {
            width if width >= px(1400.) => 3,
            width if width >= px(900.) => 2,
            _ => 1,
        },
    };
    v_flex()
        .relative()
        .w_full()
        .gap_6()
        .child(room.probe())
        .child(SectionHeading::new(t(title(shelf.name))).heading(Heading::Shelf))
        .child(
            div().grid().grid_cols(columns).gap_4().children(
                shelf
                    .tiles
                    .iter()
                    .take(LISTEN_NOW_ROWS)
                    .map(|tile| row(tile, now, cx)),
            ),
        )
        .into_any_element()
}

pub(crate) fn carousel(shelf: &Shelf, handle: &ScrollHandle, now: &Now, size: Pixels) -> Carousel {
    let tiles = shelf.tiles.clone();
    let now = now.clone();
    Carousel::new(
        shelf.name,
        t(title(shelf.name)),
        tiles.len(),
        size,
        move |index, slot, _, _| card(&tiles[index], &now, size, slot),
    )
    .gap(px(GAP))
    .arrows(Arrows::Always)
    .grow_arrows(true)
    .heading(match shelf.form {
        Form::Mosaic => Heading::Lead,
        _ => Heading::Shelf,
    })
    .handle(handle.clone())
}

/// The i18n key a shelf is titled by.
pub(crate) fn title(name: &str) -> &'static str {
    match name {
        "speed_dial" => "home_section_speed_dial",
        "hero" => "home_section_hero",
        "jump_back_in" => "jump_back_in",
        "listen_now" => "listen_now",
        "new_releases" => "new_releases",
        "for_you" => "for_you",
        "recently_added" => "recently_added",
        "made_for_you" => "made_for_you",
        "top_artists" => "top_artists",
        "your_playlists" => "playlists",
        "catalog" => "home_section_catalog",
        _ => "recently_played",
    }
}

#[cfg(test)]
mod tests {
    use components::format::t;

    #[test]
    fn the_for_you_row_has_its_own_title() {
        assert_ne!(t(super::title("for_you")), "for_you");
        assert_ne!(super::title("for_you"), super::title("made_for_you"));
    }
}
