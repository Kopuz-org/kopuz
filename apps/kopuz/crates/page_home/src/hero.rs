//! The hero: the album the last session was in, across the page, with play, a heart and its menu.

use std::ops::RangeInclusive;

use api::QueueContext;
use components::format::{t, t_with};
use components::menus::WithContextMenu as _;
use components::{
    Cover, IconButton, IconTone, MenuButton, MenuVariant, Picture, Scrim, focus, icons, menus,
    style,
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyView, App, AppContext as _, Context, Div, DragMoveEvent, ElementId, FontWeight,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ParentElement as _, Pixels,
    Render, SharedString, Stateful, StatefulInteractiveElement as _, Styled, Window, div,
    linear_color_stop, linear_gradient, px, relative, rems,
};
use store::{FavoritesModel, LayoutModel, Navigator, actions};

use crate::data::{Play, Tile};

/// How tall the hero may be set, tall enough to hold its title and Play.
pub(crate) const HEIGHT: RangeInclusive<u32> = 220..=800;
/// The step of the shorter and taller buttons in edit mode.
pub(crate) const HEIGHT_STEP: u32 = 40;
/// The tallest a phone draws the hero.
const PHONE_HEIGHT: u32 = 280;
/// The hero's album title on a phone, where `text-5xl` would fit one word.
const PHONE_TITLE: Pixels = px(28.);
/// What the hero's body holds besides its title, in rems: the title's gap and Play.
const FIXED_REMS: f32 = 1. + 2.75;
/// The artist line and its gap, in rems.
const ARTIST_REMS: f32 = 1.75 + 2.;
/// Where the wash starts to thin, as a share of the hero's width.
const WASH_HOLD: f32 = 0.5;
/// How far across the title and artist may run, so they stay on the held part of the wash.
const TEXT_REACH: f32 = 0.6;
const WASH_FULL: f32 = 0.95;
const WASH_EDGE: f32 = 0.2;

/// The wash's alpha at `x` across the hero, as the two-stop gradient draws it.
#[cfg(test)]
fn wash_at(x: f32) -> f32 {
    let t = ((x - WASH_HOLD) / (1. - WASH_HOLD)).clamp(0., 1.);
    WASH_FULL + (WASH_EDGE - WASH_FULL) * t
}

/// `w-11 h-11`: the heart and the dots beside Start listening.
const SIDE_BUTTON: Pixels = px(44.);
const SIDE_GLYPH: Pixels = px(18.);

/// How much room the hero has across.
#[derive(Clone, Copy)]
struct Fit {
    narrow: bool,
    tight: bool,
}

/// What the hero needs beyond its tile: how tall it is, the album's tracks for the heart, and whether it is being arranged.
pub(crate) struct Hero<'a> {
    pub tile: Option<&'a Tile>,
    pub height: u32,
    pub keys: &'a [String],
    pub editing: bool,
}

pub(crate) fn hero(hero: Hero<'_>, window: &mut Window, cx: &mut App) -> AnyElement {
    let height = hero.height.clamp(*HEIGHT.start(), *HEIGHT.end());
    let height = match components::phone::is_compact(cx) {
        true => height.min(PHONE_HEIGHT),
        false => height,
    };
    let radius = style::to_px(style::radius_xl(), window);
    let frame = div()
        .id("home-hero")
        .relative()
        .w_full()
        .flex_shrink_0()
        .h(px(height as f32))
        .rounded(radius)
        .overflow_hidden();
    let Some(tile) = hero.tile else {
        // With nothing played yet the hero is a blank block, there only to be sized.
        return frame
            .bg(style::white(style::RAISED, cx))
            .children(hero.editing.then(|| grip(height, window, cx)))
            .into_any_element();
    };
    let room = components::measure::width("home-hero-width", window, cx);
    let viewport = window.viewport_size().width;
    let below = |at: Pixels| room.below_or(at, viewport < at, cx);
    let fit = Fit {
        narrow: below(style::to_px(rems(40.), window)),
        tight: below(style::to_px(rems(26.), window)),
    };
    let menu = menus::menu_for(tile.target.clone());
    let picture = Picture::new(tile.artwork.as_ref(), tile.pictured.clone());
    let handle = focus::handle("home-hero-focus", window, cx);
    let ringed = focus::visible(handle.is_focused(window), cx);
    let route = tile.route.clone();
    let open = {
        let route = route.clone();
        move |_: &mut Window, cx: &mut App| {
            if let Some(route) = route.clone() {
                Navigator::navigate(route, cx);
            }
        }
    };
    focus::tab_stop(frame.aria_label(t("featured_album")), &handle)
        .when(route.is_some() && !hero.editing, |frame| {
            frame
                .cursor_pointer()
                .on_click(move |_, window, cx| open(window, cx))
        })
        .child(
            Cover::new(tile.artwork.as_ref())
                .fill()
                .hq(true)
                .rounded(radius)
                .spot(picture.as_ref().map(Picture::spot))
                .scrim(Scrim {
                    foot: 0.5,
                    top: 0.,
                    reach: 1.,
                }),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(radius)
                .bg(linear_gradient(
                    90.,
                    linear_color_stop(style::black(WASH_FULL, cx), WASH_HOLD),
                    linear_color_stop(style::black(WASH_EDGE, cx), 1.),
                )),
        )
        .child(room.probe())
        .child(body(
            tile,
            hero.keys,
            menu.clone(),
            height,
            fit,
            window.rem_size(),
            cx,
        ))
        .children(hero.editing.then(|| grip(height, window, cx)))
        .when(ringed, |frame| {
            frame.child(focus::ring(style::radius_xl(), cx))
        })
        .with_context_menu(menus::pictured(Some(menu), picture))
}

/// Title lines and whether the artist line shows, the most of both that `inner` holds.
fn fit_lines(inner: Pixels, line: Pixels, rem: Pixels, artist: bool) -> (usize, bool) {
    let need = |lines: f32, with_artist: bool| {
        let artist = match with_artist {
            true => rem * ARTIST_REMS,
            false => px(0.),
        };
        rem * FIXED_REMS + line * lines + artist
    };
    match () {
        _ if need(2., artist) <= inner => (2, artist),
        _ if need(1., artist) <= inner => (1, artist),
        _ => (1, false),
    }
}

fn body(
    tile: &Tile,
    keys: &[String],
    menu: components::Menu,
    height: u32,
    fit: Fit,
    rem: Pixels,
    cx: &mut App,
) -> AnyElement {
    let compact = components::phone::is_compact(cx);
    let pad = match compact {
        true => components::phone::PAGE_PAD + px(4.),
        false => rem * 2.,
    };
    let line = match (compact, fit.narrow) {
        (true, _) => PHONE_TITLE * 1.25,
        (false, true) => rem * 1.875 * 1.25,
        (false, false) => rem * 3. * 1.25,
    };
    let (lines, artist) = fit_lines(
        px(height as f32) - pad * 2.,
        line,
        rem,
        !tile.subtitle.is_empty(),
    );
    let favorites = FavoritesModel::global(cx).read(cx);
    let favorite = !keys.is_empty() && keys.iter().all(|key| favorites.is_favorite(key));
    let heart: Vec<String> = keys
        .iter()
        .filter(|key| favorites.is_favorite(key) == favorite)
        .cloned()
        .collect();
    let album = match &tile.play {
        Play::Album(id) => Some(id.clone()),
        _ => None,
    };
    let artist_ink = style::ink(style::TEXT_STRONG, cx);
    v_flex()
        .absolute()
        .inset_0()
        .justify_center()
        .map(|body| match compact {
            true => body.p(pad),
            false => body.px_12().py(pad),
        })
        .child(
            div()
                .id("home-hero-title")
                .flex_shrink_0()
                .mb_4()
                .max_w(relative(TEXT_REACH))
                .line_clamp(lines)
                .text_ellipsis()
                .tooltip(tip(tile.title.clone()))
                .map(|title| match (compact, fit.narrow) {
                    (true, _) => title.text_size(PHONE_TITLE),
                    (false, true) => title.text_3xl(),
                    (false, false) => title.text_size(style::text_5xl()),
                })
                .line_height(relative(1.25))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .child(tile.title.clone()),
        )
        .when(artist, |body| {
            body.child(
                div()
                    .flex_shrink_0()
                    .mb_8()
                    .max_w(relative(TEXT_REACH))
                    .truncate()
                    .text_lg()
                    .line_height(rems(1.75))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(artist_ink)
                    .child(t_with(
                        "by_artist_full",
                        &[("artist", tile.subtitle.to_string().into())],
                    )),
            )
        })
        .child(
            h_flex()
                .flex_wrap()
                .gap_x_4()
                .gap_y_3()
                .items_center()
                .child(held(
                    "home-hero-play-hold",
                    style::inverted(Button::new("home-hero-play"), cx)
                        .h_11()
                        .rounded_full()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .icon(icons::icon(icons::PLAY))
                        .map(|play| match fit.tight {
                            true => play
                                .w_11()
                                .tooltip(t("start_listening"))
                                .accessibility_label(t("start_listening")),
                            false => play.px_8().label(t("start_listening")),
                        })
                        .on_click(move |_, _, cx| {
                            if let Some(id) = album.clone() {
                                actions::play_context(QueueContext::Album { id }, Some(0), cx);
                            }
                        }),
                ))
                .child(held(
                    "home-hero-favorite-hold",
                    IconButton::new("home-hero-favorite", icons::HEART)
                        .size(SIDE_BUTTON)
                        .glyph(SIDE_GLYPH)
                        .tone(IconTone::Soft)
                        .lit(favorite)
                        .accent(cx.theme().danger)
                        .disabled(keys.is_empty())
                        .stop_propagation(true)
                        .tooltip(t(if favorite {
                            "remove_from_favorites"
                        } else {
                            "add_to_favorites"
                        }))
                        // Only the tracks not already where the heart is going are asked about.
                        .on_click(move |_, _, cx| {
                            actions::set_favorites(heart.clone(), !favorite, cx)
                        }),
                ))
                .child(held(
                    "home-hero-menu-hold",
                    MenuButton::new("home-hero-menu", menu)
                        .label(t_with(
                            "more_actions_for",
                            &[("name", tile.title.to_string().into())],
                        ))
                        .variant(MenuVariant::Icon {
                            size: SIDE_BUTTON,
                            glyph: SIDE_GLYPH,
                            tone: IconTone::Soft,
                        }),
                )),
        )
        .into_any_element()
}

/// A hero control's press stays its own and never also opens the album behind it.
fn held(id: &'static str, control: impl IntoElement) -> Stateful<Div> {
    div()
        .id(id)
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(control)
}

fn tip(text: SharedString) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| Tooltip::new(text.clone()).build(window, cx)
}

/// The payload of a hero resize; the handle is the only thing listening for it.
#[derive(Clone)]
struct HeroDrag;

impl Render for HeroDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::Empty
    }
}

/// The strip along the hero's foot that drags its height, saved as `hero_height`.
fn grip(height: u32, window: &mut Window, cx: &mut App) -> AnyElement {
    let start = window.use_keyed_state(
        ElementId::from(SharedString::new_static("home-hero-grip")),
        cx,
        |_, _| None::<(Pixels, u32)>,
    );
    let pressed = start.clone();
    let lit = cx.theme().primary.opacity(0.4);
    div()
        .id("home-hero-grip")
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h_3()
        .flex()
        .items_center()
        .justify_center()
        .occlude()
        .cursor_row_resize()
        .bg(style::black(0.4, cx))
        .hover(move |grip| grip.bg(lit))
        .child(div().w_10().h_1().rounded_full().bg(style::white(0.6, cx)))
        .on_drag(HeroDrag, |drag, _, _, cx| {
            cx.stop_propagation();
            cx.new(|_| drag.clone())
        })
        .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
            pressed.update(cx, |held, _| *held = Some((event.position.y, height)));
            cx.stop_propagation();
        })
        .on_drag_move(move |event: &DragMoveEvent<HeroDrag>, _, cx| {
            let Some((from, base)) = *start.read(cx) else {
                return;
            };
            let moved = (event.event.position.y - from).as_f32().round() as i64;
            let height = (i64::from(base) + moved)
                .clamp(i64::from(*HEIGHT.start()), i64::from(*HEIGHT.end()))
                as u32;
            LayoutModel::edit(cx, |layout| layout.ui.hero_height = height);
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(hex: u32, shift: u32) -> f32 {
        ((hex >> shift) & 0xff) as f32 / 255.
    }

    fn mix(top: u32, over: [f32; 3], alpha: f32) -> [f32; 3] {
        let top = [channel(top, 16), channel(top, 8), channel(top, 0)];
        [0, 1, 2].map(|i| top[i] * alpha + over[i] * (1. - alpha))
    }

    fn luminance(rgb: [f32; 3]) -> f32 {
        let lin = |c: f32| match c <= 0.03928 {
            true => c / 12.92,
            false => ((c + 0.055) / 1.055).powf(2.4),
        };
        0.2126 * lin(rgb[0]) + 0.7152 * lin(rgb[1]) + 0.0722 * lin(rgb[2])
    }

    fn ratio(a: [f32; 3], b: [f32; 3]) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn the_wash_holds_under_the_text() {
        assert!(wash_at(TEXT_REACH) >= 0.8 - f32::EPSILON);
        assert_eq!(wash_at(0.), WASH_FULL);
    }

    #[test]
    fn hero_text_reads_over_any_cover_in_dark_and_light() {
        for (bg, fg) in [(0x141415, 0xffffff), (0xfafafa, 0x111111)] {
            for cover in [[1.; 3], [0.; 3]] {
                let ground = mix(bg, cover, wash_at(TEXT_REACH));
                let title = mix(fg, [0.; 3], 1.);
                assert!(ratio(title, ground) >= 3.0, "title {bg:x} over {cover:?}");
                let artist = mix(fg, ground, 0.9);
                assert!(ratio(artist, ground) >= 4.5, "artist {bg:x} over {cover:?}");
            }
        }
    }

    #[test]
    fn the_default_hero_keeps_one_full_line_and_the_artist() {
        assert_eq!(fit_lines(px(236.), px(60.), px(16.), true), (1, true));
    }

    #[test]
    fn the_title_wraps_once_two_lines_and_the_artist_fit_exactly() {
        assert_eq!(fit_lines(px(239.), px(60.), px(16.), true), (1, true));
        assert_eq!(fit_lines(px(240.), px(60.), px(16.), true), (2, true));
    }

    #[test]
    fn the_artist_drops_the_moment_one_line_and_it_no_longer_fit() {
        assert_eq!(fit_lines(px(180.), px(60.), px(16.), true), (1, true));
        assert_eq!(fit_lines(px(179.), px(60.), px(16.), true), (1, false));
    }

    #[test]
    fn a_taller_hero_wraps_the_title() {
        assert_eq!(fit_lines(px(296.), px(60.), px(16.), true), (2, true));
    }

    #[test]
    fn a_narrow_hero_fits_two_lines_at_the_default() {
        assert_eq!(fit_lines(px(236.), px(37.5), px(16.), true), (2, true));
    }

    #[test]
    fn the_shortest_hero_drops_the_artist_before_the_title() {
        assert_eq!(fit_lines(px(156.), px(60.), px(16.), true), (1, false));
    }
}
