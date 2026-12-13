//! The track table's columns, and the flex frame a row and its header share since GPUI has no grid.

use std::rc::Rc;

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::{App, Div, Pixels, Styled as _, div, px};
use store::layout::Column;

use crate::format::{t, t_with};
use crate::track_header::{ColumnMove, OnMove};

/// The index column, as wide as the skin draws it: the number, the play glyph, or the selection box.
pub fn index() -> Pixels {
    crate::skin::arrangement().rows.lead
}
/// The row-menu column, which the header keeps clear for the rows' dots.
pub const MENU: Pixels = px(40.);

/// One column the table can draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spec {
    pub id: &'static str,
    pub label_key: &'static str,
    /// A column with no natural width shares the leftover space this many ways.
    pub grow: f32,
    /// What a flexible column never goes below, or what a fixed one is.
    pub base: f32,
    pub align_end: bool,
    /// The title column carries the cover and can never be hidden; without it there is no row.
    pub required: bool,
}

/// Every column, in the order the table ships with.
pub const SPECS: &[Spec] = &[
    Spec {
        id: "title",
        label_key: "title",
        grow: 2.,
        base: 200.,
        align_end: false,
        required: true,
    },
    Spec {
        id: "artist",
        label_key: "artist",
        grow: 1.,
        base: 150.,
        align_end: false,
        required: false,
    },
    Spec {
        id: "album",
        label_key: "album",
        grow: 1.,
        base: 150.,
        align_end: false,
        required: false,
    },
    Spec {
        id: "genre",
        label_key: "genre",
        grow: 1.,
        base: 120.,
        align_end: false,
        required: false,
    },
    Spec {
        id: "plays",
        label_key: "library_column_plays",
        grow: 0.,
        base: 64.,
        align_end: true,
        required: false,
    },
    Spec {
        id: "rating",
        label_key: "library_column_rating",
        grow: 0.,
        base: 88.,
        align_end: false,
        required: false,
    },
    Spec {
        id: "format",
        label_key: "library_column_format",
        grow: 0.,
        base: 72.,
        align_end: false,
        required: false,
    },
    Spec {
        id: "sample_rate",
        label_key: "sample_rate",
        grow: 0.,
        base: 88.,
        align_end: true,
        required: false,
    },
    Spec {
        id: "bit_depth",
        label_key: "bit_depth",
        grow: 0.,
        base: 72.,
        align_end: true,
        required: false,
    },
    Spec {
        id: "bitrate",
        label_key: "bitrate",
        grow: 0.,
        base: 88.,
        align_end: true,
        required: false,
    },
    Spec {
        id: "duration",
        label_key: "duration",
        grow: 0.,
        base: 64.,
        align_end: true,
        required: false,
    },
];

pub fn spec(id: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|spec| spec.id == id)
}

/// A column as drawn: what it is, and the width it was dragged to if it was.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown {
    pub spec: &'static Spec,
    pub width: Option<f32>,
}

/// The columns a row and its header draw, built once a frame and shared by every row.
pub type Layout = Rc<[Shown]>;

/// The shown columns of a saved layout, in draw order.
pub fn visible(columns: &[Column]) -> Layout {
    columns
        .iter()
        .filter(|column| column.visible)
        .filter_map(|column| {
            spec(&column.id).map(|spec| Shown {
                spec,
                width: column.width,
            })
        })
        .collect()
}

/// The fixed table a page list draws: title, artist, the album unless the page is one, duration.
pub fn standard(album: bool) -> Layout {
    SPECS
        .iter()
        .filter(|spec| match spec.id {
            "title" | "artist" | "duration" => true,
            "album" => album,
            _ => false,
        })
        .map(|spec| Shown { spec, width: None })
        .collect()
}

/// Below this a table drops its columns for the two-line row.
pub const STACK_BELOW: Pixels = px(520.);

/// Optional columns, the first shed first when the table runs out of room.
pub const SHED: &[&str] = &[
    "genre",
    "format",
    "sample_rate",
    "bit_depth",
    "bitrate",
    "plays",
    "rating",
    "album",
    "artist",
];

/// The least a row of `columns` takes: their floors, the index and menu cells, the gaps and `px-2`.
pub fn needed(columns: &[Shown], rem: Pixels) -> Pixels {
    let rows = crate::skin::arrangement().rows;
    let floors: f32 = columns
        .iter()
        .map(|shown| shown.width.unwrap_or(shown.spec.base))
        .sum();
    let gaps = rem * (rows.gap.0 * (columns.len() + 1) as f32);
    px(floors) + index() + MENU + px(16.) + gaps
}

/// Whether a table of `layout` should draw two-line rows: too narrow outright, or so tight that `fit` sheds the artist.
pub fn should_stack(layout: &Layout, available: Pixels, rem: Pixels) -> bool {
    let has_artist = |columns: &[Shown]| columns.iter().any(|shown| shown.spec.id == "artist");
    available < STACK_BELOW || (has_artist(layout) && !has_artist(&fit(layout, available, rem)))
}

/// `layout` cut to `available`: saved widths dropped when they overflow, then optional columns shed.
pub fn fit(layout: &Layout, available: Pixels, rem: Pixels) -> Layout {
    let mut columns: Vec<Shown> = layout.to_vec();
    if needed(&columns, rem) > available {
        columns.iter_mut().for_each(|shown| shown.width = None);
    }
    for id in SHED {
        if needed(&columns, rem) <= available {
            break;
        }
        columns.retain(|shown| shown.spec.id != *id);
    }
    columns.into()
}

/// The frame a row and a header share: `items-center px-2` with the skin's column gap and row padding.
pub fn frame() -> Div {
    let rows = crate::skin::arrangement().rows;
    div()
        .flex()
        .w_full()
        .items_center()
        .px_2()
        .py(rows.pad_y)
        .gap(rows.gap)
}

/// A fixed column: the index, the menu, or one whose width is set.
pub fn fixed(width: Pixels) -> Div {
    div().flex().items_center().w(width).flex_shrink_0()
}

/// A `minmax(min, Nfr)` column, sharing the free space `grow` ways.
pub fn flexible(min: Pixels, grow: f32) -> Div {
    div()
        .flex()
        .items_center()
        .flex_grow(grow)
        .flex_shrink(1.)
        .flex_basis(px(0.))
        .min_w(min)
}

/// A column's box: the width it was dragged to, or the one its kind ships with.
pub fn sized(shown: &Shown) -> Div {
    match (shown.width, shown.spec.grow > 0.) {
        (Some(width), _) => fixed(px(width)),
        (None, true) => flexible(px(shown.spec.base), shown.spec.grow),
        (None, false) => fixed(px(shown.spec.base)),
    }
}

/// What ticking a column in the hide menu does.
pub type OnToggle = Rc<dyn Fn(&str, &mut App)>;

/// The show-and-hide menu: a tick per column that can be hidden, and what a click toggles.
pub fn hide_menu(held: &[Column], toggle: OnToggle, mut menu: PopupMenu) -> PopupMenu {
    for column in held {
        let Some(spec) = spec(&column.id) else {
            continue;
        };
        if spec.required {
            continue;
        }
        let toggle = toggle.clone();
        menu = menu.item(
            PopupMenuItem::new(t(spec.label_key))
                .checked(column.visible)
                .on_click(move |_, _, cx| toggle(spec.id, cx)),
        );
    }
    menu
}

/// "Move ‹column› left" and "right" for every shown column that has a neighbour that way.
pub fn move_menu(held: &[Column], on_move: OnMove, menu: PopupMenu) -> PopupMenu {
    let shown = visible(held);
    move_menu_shown(&shown, on_move, menu)
}

/// The same over the columns already laid out, which is what a header holds.
pub fn move_menu_shown(shown: &[Shown], on_move: OnMove, mut menu: PopupMenu) -> PopupMenu {
    for (at, column) in shown.iter().enumerate() {
        let id = column.spec.id;
        let name = t(column.spec.label_key).to_string();
        if let Some(left) = at.checked_sub(1).and_then(|left| shown.get(left)) {
            let (on_move, before) = (on_move.clone(), left.spec.id);
            menu = menu.item(
                PopupMenuItem::new(t_with(
                    "column_move_left",
                    &[("column", name.clone().into())],
                ))
                .on_click(move |_, window, cx| {
                    on_move(&ColumnMove { moved: id, before }, window, cx)
                }),
            );
        }
        if let Some(right) = shown.get(at + 1) {
            let (on_move, moved) = (on_move.clone(), right.spec.id);
            menu = menu.item(
                PopupMenuItem::new(t_with("column_move_right", &[("column", name.into())]))
                    .on_click(move |_, window, cx| {
                        on_move(&ColumnMove { moved, before: id }, window, cx)
                    }),
            );
        }
    }
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_list_draws_the_album_column_only_when_asked() {
        let ids = |layout: Layout| layout.iter().map(|shown| shown.spec.id).collect::<Vec<_>>();
        assert_eq!(
            ids(standard(true)),
            ["title", "artist", "album", "duration"]
        );
        assert_eq!(ids(standard(false)), ["title", "artist", "duration"]);
    }

    fn ids(layout: &Layout) -> Vec<&'static str> {
        layout.iter().map(|shown| shown.spec.id).collect()
    }

    #[test]
    fn a_narrow_table_sheds_album_then_artist_and_keeps_title_and_duration() {
        let tight = fit(&standard(true), px(436.), px(16.));
        assert_eq!(ids(&tight), ["title", "duration"]);
        let medium = fit(&standard(true), px(600.), px(16.));
        assert_eq!(ids(&medium), ["title", "artist", "duration"]);
        let roomier = fit(&standard(true), px(800.), px(16.));
        assert_eq!(ids(&roomier), ["title", "artist", "album", "duration"]);
    }

    #[test]
    fn a_saved_width_that_overflows_is_dropped() {
        let layout: Layout = standard(true)
            .iter()
            .map(|shown| match shown.spec.id {
                "title" => Shown {
                    spec: shown.spec,
                    width: Some(600.),
                },
                _ => *shown,
            })
            .collect();
        let fitted = fit(&layout, px(700.), px(16.));
        assert!(fitted.iter().all(|shown| shown.width.is_none()));
    }

    #[test]
    fn a_roomy_table_keeps_its_saved_widths() {
        let layout: Layout = standard(false)
            .iter()
            .map(|shown| Shown {
                spec: shown.spec,
                width: Some(shown.spec.base),
            })
            .collect();
        let fitted = fit(&layout, px(4000.), px(16.));
        assert_eq!(fitted.as_ref(), layout.as_ref());
    }

    #[test]
    fn below_the_floor_a_table_always_stacks() {
        assert!(should_stack(&standard(true), STACK_BELOW - px(1.), px(16.)));
    }

    #[test]
    fn a_table_stacks_as_soon_as_it_would_lose_the_artist() {
        let edge = needed(&standard(false), px(16.)).max(STACK_BELOW);
        assert!(!should_stack(&standard(false), edge, px(16.)));
        assert!(should_stack(&standard(false), edge - px(1.), px(16.)));
    }

    #[test]
    fn a_table_without_an_artist_column_stacks_only_on_width() {
        let layout: Layout = SPECS
            .iter()
            .filter(|spec| matches!(spec.id, "title" | "duration"))
            .map(|spec| Shown { spec, width: None })
            .collect();
        assert!(!should_stack(&layout, px(600.), px(16.)));
    }

    #[test]
    fn a_hidden_or_unknown_column_is_not_drawn() {
        let mut hidden = Column::new("artist");
        hidden.visible = false;
        let layout = visible(&[Column::new("title"), hidden, Column::new("gone")]);
        assert_eq!(layout.len(), 1);
        assert_eq!(layout[0].spec.id, "title");
    }
}
