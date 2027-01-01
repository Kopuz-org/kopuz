//! Speed dial: a compact, paged 3x3 grid of recent listens and quick picks.

use std::hash::{BuildHasher as _, Hasher as _};
use std::rc::Rc;

use components::format::t;
use components::menus::{self, Picture, WithContextMenu as _};
use components::{Cover, Heading, IconButton, SectionHeading, icons, style};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use store::{Navigator, SourcesModel, actions};

use crate::cards::{Now, start};
use crate::data::{Play, Shelf, Tile};

const ROWS: usize = 3;
const COVER: Pixels = px(48.);
const TILE_MIN: Pixels = px(260.);
const GRID_GAP: Pixels = px(10.);

/// Render `shelf` as a paged speed-dial grid, placing a Random tile at the end of page 1 when `show_random` is set.
pub(crate) fn grid(
    shelf: &Shelf,
    now: &Now,
    show_random: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let compact = components::phone::is_compact(cx);
    let room = components::measure::width("home-speed-dial-width", window, cx);
    let columns: usize = if compact {
        2
    } else if let Some(width) = room.get(cx) {
        (((width + GRID_GAP) / (TILE_MIN + GRID_GAP)).floor() as usize).clamp(1, 3)
    } else {
        match window.viewport_size().width {
            width if width >= px(1080.) => 3,
            width if width >= px(720.) => 2,
            _ => 1,
        }
    };
    let per_page = columns * ROWS;
    let total_items = shelf.tiles.len() + usize::from(show_random && !shelf.tiles.is_empty());
    let total_pages = total_items.div_ceil(per_page).max(1);
    let page_state = window.use_keyed_state("home-speed-dial-page", cx, |_, _| 0usize);
    let page = (*page_state.read(cx)).min(total_pages - 1);
    let first_page_tiles = if show_random && !shelf.tiles.is_empty() {
        per_page.saturating_sub(1)
    } else {
        per_page
    };
    let (slice, include_random) = if page == 0 {
        let end = first_page_tiles.min(shelf.tiles.len());
        (&shelf.tiles[..end], show_random && !shelf.tiles.is_empty())
    } else {
        let offset = first_page_tiles + (page - 1) * per_page;
        let start_idx = offset.min(shelf.tiles.len());
        let end = (start_idx + per_page).min(shelf.tiles.len());
        (&shelf.tiles[start_idx..end], false)
    };

    let header = h_flex()
        .w_full()
        .items_center()
        .justify_between()
        .gap_2()
        .child(SectionHeading::new(t("home_section_speed_dial")).heading(Heading::Shelf))
        .when(total_pages > 1, |row| {
            let prev = page_state.clone();
            let next = page_state.clone();
            row.child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(style::slate_400(cx))
                            .px_1()
                            .child(format!("{} / {}", page + 1, total_pages)),
                    )
                    .child(
                        IconButton::new("speed-dial-prev", icons::CHEVRON_LEFT)
                            .size(style::chrome().tool_button)
                            .glyph(px(14.))
                            .disabled(page == 0)
                            .on_click(move |_, _, cx| {
                                prev.update(cx, |idx, cx| {
                                    *idx = page.saturating_sub(1);
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        IconButton::new("speed-dial-next", icons::CHEVRON_RIGHT)
                            .size(style::chrome().tool_button)
                            .glyph(px(14.))
                            .disabled(page + 1 >= total_pages)
                            .on_click(move |_, _, cx| {
                                next.update(cx, |idx, cx| {
                                    *idx = (page + 1).min(total_pages - 1);
                                    cx.notify();
                                });
                            }),
                    ),
            )
        });

    let mut cells: Vec<AnyElement> = slice.iter().map(|tile| cell(tile, now, cx)).collect();
    if include_random {
        cells.push(random_cell(shelf.tiles.clone(), window, cx));
    }

    v_flex()
        .relative()
        .w_full()
        .gap_4()
        .child(room.probe())
        .child(header)
        .child(
            div()
                .grid()
                .grid_cols(columns as u16)
                .gap(GRID_GAP)
                .children(cells),
        )
        .into_any_element()
}

fn random_cell(tiles: Rc<[Tile]>, window: &mut Window, cx: &mut App) -> AnyElement {
    let focus = components::focus::handle("speed-dial-random-focus", window, cx);
    let focused = components::focus::visible(focus.is_focused(window), cx);
    let base = if theme::ambient(cx).is_some() {
        style::white(style::RAISED, cx)
    } else {
        cx.theme().popover
    };
    let hover = if theme::ambient(cx).is_some() {
        style::white(style::HOVER, cx)
    } else {
        base.blend(style::white(style::RAISED, cx))
    };
    let accent = cx.theme().primary;

    let cell = h_flex()
        .id("speed-dial-random")
        .relative()
        .min_w_0()
        .items_center()
        .gap_3()
        .p_2()
        .rounded(style::radius_lg())
        .border_1()
        .border_color(style::white(style::BORDER_SOFT, cx))
        .bg(base)
        .hover(move |cell| cell.bg(hover))
        .cursor_pointer()
        .on_click(move |_, _, cx| play_random(&tiles, cx))
        .child(
            div()
                .size(COVER)
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(style::thumb_radius())
                .bg(accent.opacity(0.16))
                .child(icons::icon(icons::DICES).size(px(22.)).text_color(accent)),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(
                    div()
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(style::white(style::TEXT_STRONG, cx))
                        .child(t("speed_dial_random")),
                )
                .child(
                    div()
                        .truncate()
                        .text_xs()
                        .text_color(style::slate_400(cx))
                        .child(t("shuffle")),
                ),
        )
        .when(focused, |cell| {
            cell.child(components::focus::ring(style::radius_lg(), cx))
        });
    components::focus::tab_stop(cell, &focus).into_any_element()
}

fn play_random(tiles: &[Tile], cx: &mut App) {
    let capabilities = SourcesModel::global(cx).read(cx).capabilities();
    if let Some(id) = capabilities.random_playlist.clone() {
        actions::start_playlist_radio(id, cx);
        return;
    }
    let track_radio = capabilities.track_radio;
    let playable: Vec<&Play> = tiles
        .iter()
        .map(|tile| &tile.play)
        .filter(|play| !matches!(play, Play::None))
        .collect();
    if playable.is_empty() {
        return;
    }
    let pick = (std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish() as usize)
        % playable.len();
    match playable[pick] {
        Play::Track(key) if track_radio => actions::start_track_radio(key.clone(), cx),
        other => start(other, false, cx),
    }
}

fn cell(tile: &Tile, now: &Now, cx: &App) -> AnyElement {
    let current = now.is(&tile.play);
    let playing = current && now.is_playing();
    let group: SharedString = format!("sd-{}", tile.key).into();
    let play = tile.play.clone();
    let route = tile.route.clone();
    let picture = Picture::new(tile.artwork.as_ref(), tile.pictured.clone());
    let base = if theme::ambient(cx).is_some() {
        style::white(style::RAISED, cx)
    } else {
        cx.theme().popover
    };
    let hover = if theme::ambient(cx).is_some() {
        style::white(style::HOVER, cx)
    } else {
        base.blend(style::white(style::RAISED, cx))
    };

    h_flex()
        .id(SharedString::from(format!("speed-dial-{}", tile.key)))
        .group(group.clone())
        .min_w_0()
        .items_center()
        .gap_3()
        .p_2()
        .rounded(style::radius_lg())
        .border_1()
        .border_color(if current {
            cx.theme().primary.opacity(0.45)
        } else {
            style::white(style::BORDER_SOFT, cx)
        })
        .bg(if current {
            style::accent(style::PLAYING, cx)
        } else {
            base
        })
        .hover(move |cell| cell.bg(hover))
        .cursor_pointer()
        .on_click(move |_, _, cx| match &play {
            Play::None => {
                if let Some(route) = route.clone() {
                    Navigator::navigate(route, cx);
                }
            }
            _ => start(&play, current, cx),
        })
        .child(
            div()
                .relative()
                .flex_shrink_0()
                .child(
                    Cover::new(tile.artwork.as_ref())
                        .size(COVER)
                        .rounded(style::thumb_radius())
                        .placeholder(tile.placeholder)
                        .spot(picture.as_ref().map(Picture::spot)),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(style::thumb_radius())
                        .bg(style::black(0.45, cx))
                        .text_color(style::white(1., cx))
                        .opacity(if playing { 1. } else { 0. })
                        .group_hover(group, |scrim| scrim.opacity(1.))
                        .child(
                            icons::icon(if playing { icons::PAUSE } else { icons::PLAY })
                                .size(px(16.)),
                        ),
                ),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(
                    div()
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if current {
                            cx.theme().primary
                        } else {
                            style::white(style::TEXT_STRONG, cx)
                        })
                        .child(tile.title.clone()),
                )
                .when(!tile.subtitle.is_empty(), |col| {
                    col.child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(style::slate_400(cx))
                            .child(tile.subtitle.clone()),
                    )
                }),
        )
        .with_context_menu(menus::pictured(
            Some(menus::menu_for(tile.target.clone())),
            picture,
        ))
        .into_any_element()
}
