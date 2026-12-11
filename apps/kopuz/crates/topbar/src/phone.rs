//! The phone's chrome, drawn only under the Android host: a slim header over the page and a tab
//! bar under the player bar, each reaching into the safe area it borders. A tablet trades the tab
//! bar for a rail down the left edge, as the legacy app's tablet layout did with its sidebar.

use std::rc::Rc;

use api::SourceInfo;
use components::format::t;
use components::m3::{SpringToken, TypeRole};
use components::{icons, motion, skin, style};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, AnyView, App, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _, Styled, Window, div,
    px,
};
use store::layout::Ordered as _;
use store::{ConfigModel, Navigator, Route, SourcesModel};
use theme::mobile::{TOUCH_TARGET, header_height, tab_bar_height};

use crate::{SCRIM, tabs};

/// How many of the nav's destinations take a tab; Settings always takes the one after them.
const DESTINATION_TABS: usize = 4;
const TAB_GLYPH: Pixels = px(22.);
const TAB_LABEL: Pixels = px(12.);
/// Material's active indicator: a pill behind the lit tab's glyph.
const PILL_WIDTH: Pixels = px(56.);
const M3_PILL_WIDTH: Pixels = px(64.);
const PILL_HEIGHT: Pixels = px(28.);
const M3_PILL_HEIGHT: Pixels = px(32.);
const PILL_TINT: f32 = 0.18;
const PILL_PRESSED: f32 = 0.30;
const HEADER_GLYPH: Pixels = px(20.);
const MENU_GLYPH: Pixels = px(16.);
const MENU_WIDTH: Pixels = px(220.);
/// Material's navigation rail: glyph over label, upright.
const RAIL_WIDTH: Pixels = px(80.);
const M3_RAIL_WIDTH: Pixels = px(88.);
/// Sideways there is room for the label beside the glyph.
const RAIL_WIDE_WIDTH: Pixels = px(220.);
const M3_RAIL_WIDE_WIDTH: Pixels = px(236.);
const RAIL_ITEM_HEIGHT: Pixels = px(72.);
const RAIL_WIDE_ITEM_HEIGHT: Pixels = px(56.);

/// Where a destination's button sits.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    TabBar,
    Rail,
    WideRail,
}

/// What a phone header's overflow menu takes from elsewhere: the status cluster's lists, which have no
/// buttons of their own on a phone.
pub type MenuEntries = Rc<dyn Fn(PopupMenu, &App) -> PopupMenu>;

/// The nav's visible destinations in its order: those that take a tab, then those the overflow menu
/// holds. A tablet's rail has room for all of them.
fn split(cx: &App) -> (Vec<&'static str>, Vec<&'static str>) {
    let mut tabs: Vec<&'static str> = store::layout(cx)
        .nav
        .visible()
        .into_iter()
        .filter_map(|name| {
            store::layout::DESTINATIONS
                .iter()
                .copied()
                .find(|d| *d == name)
        })
        .collect();
    let rest = match theme::mobile::is_tablet(cx) {
        true => Vec::new(),
        false => tabs.split_off(DESTINATION_TABS.min(tabs.len())),
    };
    (tabs, rest)
}

fn artists_remote(cx: &App) -> bool {
    SourcesModel::global(cx).read(cx).capabilities().artists == api::ArtistPresentation::Remote
}

/// The destination the current route lights, and whether it is Settings, which has none.
fn current(cx: &App) -> (Option<&'static str>, bool) {
    let artists_remote = artists_remote(cx);
    let (tabs, rest) = split(cx);
    let shown: Vec<&'static str> = tabs.into_iter().chain(rest).collect();
    let navigator = Navigator::global(cx).read(cx);
    (
        navigator.lit(artists_remote, &shown),
        matches!(navigator.current(), Route::Settings { .. }),
    )
}

/// Whether `route` is the top of a destination the tab bar or its overflow opens, rather than a page
/// below one: Settings in any section, and the library under any facet or filter, count as its top.
fn at_root(route: &Route, roots: &[&'static str]) -> bool {
    match route {
        Route::Settings { .. } => true,
        Route::LibraryView(_) => roots.contains(&"library"),
        route => roots
            .iter()
            .any(|name| Route::destination(name).map(Route::redirect).as_ref() == Some(route)),
    }
}

/// The destination a header names: a top page names itself, a detail names the tab it was opened from.
fn title_key(
    route: &Route,
    lit: Option<&'static str>,
    artists_remote: bool,
) -> Option<&'static str> {
    match route.is_detail() {
        true => lit,
        false => route.destination_of(artists_remote).or(lit),
    }
}

/// The slim header: back below a tab's top, the page's name, search and the overflow menu with the status lists.
pub(crate) fn header(
    activity: Option<AnyView>,
    entries: Option<MenuEntries>,
    cx: &App,
) -> AnyElement {
    let insets = theme::mobile::safe_insets(cx);
    let (tab_names, rest) = split(cx);
    let (lit, settings) = current(cx);
    let named = title_key(
        Navigator::global(cx).read(cx).current(),
        lit,
        artists_remote(cx),
    );
    let title: SharedString = match (settings, named) {
        (true, _) => t("settings"),
        (false, Some(name)) => t(tabs::label(name)),
        (false, None) => config::flavor::Flavor::current().display_name().into(),
    };
    let back = {
        let navigator = Navigator::global(cx).read(cx);
        let roots: Vec<&'static str> = tab_names.iter().chain(&rest).copied().collect();
        navigator.can_go_back() && !at_root(navigator.current(), &roots)
    };
    // A tablet's rail already keeps clear of the left edge.
    let lead = match theme::mobile::is_tablet(cx) {
        true => px(0.),
        false => insets.left,
    };
    let material = skin::material();
    let m3 = theme::m3(cx);
    let title_style = TypeRole::TitleLarge.emphasized();
    // On Android root tabs in Material 3 Expressive, use the flagship M3E Search-Pill Top App Bar.
    let search_bar_header = material && !back && !settings;
    h_flex()
        .w_full()
        .h(header_height(cx) + insets.top)
        .flex_shrink_0()
        .pt(insets.top)
        .pl(lead)
        .pr(insets.right)
        .map(|bar| match material {
            true => bar.bg(m3.surface),
            false => bar
                .bg(style::black(SCRIM, cx))
                .border_b_1()
                .border_color(style::white(style::BORDER_SOFT, cx)),
        })
        .child(if search_bar_header {
            h_flex()
                .size_full()
                .min_w_0()
                .items_center()
                .gap_2()
                .px_3()
                .child(
                    h_flex()
                        .id("phone-search-pill")
                        .flex_1()
                        .min_w_0()
                        .h(TOUCH_TARGET)
                        .px_4()
                        .gap_3()
                        .items_center()
                        .rounded_full()
                        .bg(m3.surface_container_high)
                        .active(move |pill| {
                            pill.bg(m3.pressed(m3.surface_container_high, m3.on_surface))
                        })
                        .cursor_pointer()
                        .on_click(|_, _, cx| {
                            theme::mobile::haptic(theme::mobile::Haptic::Click, cx);
                            store::Chrome::open_quick_search(cx);
                        })
                        .child(
                            icons::icon(icons::SEARCH)
                                .size(px(20.))
                                .text_color(m3.on_surface_variant)
                                .flex_shrink_0(),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_sm()
                                .text_color(m3.on_surface_variant)
                                .child(t("search_placeholder")),
                        ),
                )
                .child(
                    div()
                        .relative()
                        .flex_shrink_0()
                        .size(TOUCH_TARGET)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            header_button("phone-more", icons::MORE, true, cx)
                                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, cx| {
                                    overflow(menu, &rest, entries.as_ref(), cx)
                                }),
                        )
                        .children(
                            activity.map(|cluster| div().absolute().inset_0().child(cluster)),
                        ),
                )
        } else {
            h_flex()
                .size_full()
                .min_w_0()
                .items_center()
                .gap(if material { px(4.) } else { px(2.) })
                .px(if material { px(8.) } else { px(4.) })
                .when(back, |header| {
                    header.child(
                        header_button("phone-back", icons::CHEVRON_LEFT, material, cx).on_click(
                            |_, _, cx| {
                                theme::mobile::haptic(theme::mobile::Haptic::Click, cx);
                                Navigator::global(cx).update(cx, |this, cx| this.go_back(cx));
                            },
                        ),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(!back, |title| title.pl_3())
                        .truncate()
                        .map(|title| match material {
                            true => title
                                .text_size(title_style.size)
                                .font_weight(title_style.weight)
                                .text_color(m3.on_surface),
                            false => title
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(cx.theme().foreground),
                        })
                        .child(title),
                )
                .child(
                    header_button("phone-search", icons::SEARCH, material, cx).on_click(
                        |_, _, cx| {
                            theme::mobile::haptic(theme::mobile::Haptic::Click, cx);
                            store::Chrome::open_quick_search(cx);
                        },
                    ),
                )
                .child(
                    div()
                        .relative()
                        .flex_shrink_0()
                        .size(TOUCH_TARGET)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            header_button("phone-more", icons::MORE, false, cx)
                                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, cx| {
                                    overflow(menu, &rest, entries.as_ref(), cx)
                                }),
                        )
                        .children(
                            activity.map(|cluster| div().absolute().inset_0().child(cluster)),
                        ),
                )
        })
        .into_any_element()
}

/// What the tabs leave out: the other destinations, the status cluster's lists, the sources and
/// offline mode, whose sign has no room in the header either.
fn overflow(
    menu: PopupMenu,
    rest: &[&'static str],
    entries: Option<&MenuEntries>,
    cx: &Context<PopupMenu>,
) -> PopupMenu {
    let mut menu = menu.min_w(MENU_WIDTH);
    for name in rest {
        let Some(route) = Route::destination(name) else {
            continue;
        };
        menu = menu.item(
            components::menus::entry(
                t(tabs::label(name)),
                Some(Icon::default().path(tabs::icon(name)).size(MENU_GLYPH)),
                false,
                cx,
            )
            .on_click(move |_, _, cx| Navigator::navigate(route.clone(), cx)),
        );
    }
    if let Some(entries) = entries {
        if !rest.is_empty() {
            menu = menu.separator();
        }
        menu = entries(menu, cx);
    }
    let show_source_toggle = ConfigModel::global(cx)
        .read(cx)
        .config()
        .ui
        .show_source_toggle;
    if show_source_toggle {
        let sources: Vec<SourceInfo> = SourcesModel::global(cx).read(cx).sources().to_vec();
        if !rest.is_empty() || entries.is_some() {
            menu = menu.separator();
        }
        menu = menu.label(t("sources"));
        for source in sources {
            let id = source.id.clone();
            menu = menu.item(
                components::menus::entry(SharedString::from(source.name.clone()), None, false, cx)
                    .checked(source.active)
                    .on_click(move |_, window, cx| {
                        SourcesModel::global(cx)
                            .update(cx, |sources, cx| sources.switch(id.clone(), window, cx));
                    }),
            );
        }
    }
    crate::offline::item(menu.separator(), cx).item(
        components::menus::entry(
            t("manage_sources"),
            Some(Icon::default().path(icons::SLIDERS).size(MENU_GLYPH)),
            false,
            cx,
        )
        .on_click(|_, _, cx| {
            Navigator::navigate(
                Route::Settings {
                    section: Some("library".into()),
                },
                cx,
            );
        }),
    )
}

/// The bottom tab bar: the nav's first destinations, then Settings, each a full-height touch target.
pub fn tab_bar(window: &mut Window, cx: &mut App) -> AnyElement {
    let insets = theme::mobile::safe_insets(cx);
    let material = skin::material();
    let m3 = theme::m3(cx);
    let (destinations, _) = split(cx);
    let (lit, settings) = current(cx);
    let tabs: Vec<AnyElement> = destinations
        .into_iter()
        .filter_map(|name| {
            let route = Route::destination(name)?;
            Some(
                tab(
                    name,
                    tabs::icon(name),
                    t(tabs::label(name)),
                    lit == Some(name),
                    route,
                    Place::TabBar,
                    window,
                    cx,
                )
                .into_any_element(),
            )
        })
        .collect();
    let settings_tab = tab(
        "settings",
        icons::SETTINGS,
        t("settings"),
        settings,
        Route::Settings { section: None },
        Place::TabBar,
        window,
        cx,
    );
    h_flex()
        .w_full()
        .h(tab_bar_height(cx) + insets.bottom)
        .flex_shrink_0()
        .pb(insets.bottom)
        .pl(insets.left + if material { px(8.) } else { px(0.) })
        .pr(insets.right + if material { px(8.) } else { px(0.) })
        .map(|bar| match material {
            true => bar.bg(m3.surface_container),
            false => bar
                .bg(style::black(SCRIM, cx))
                .border_t_1()
                .border_color(style::white(style::BORDER_SOFT, cx)),
        })
        .children(tabs)
        .child(settings_tab)
        .into_any_element()
}

/// A tablet's navigation: every destination down the left edge, Settings at its foot, reaching into
/// the safe areas above, below and to the left. Upright it is a slim rail of glyphs over labels;
/// sideways, labels beside the glyphs.
pub fn side_rail(window: &mut Window, cx: &mut App) -> AnyElement {
    let insets = theme::mobile::safe_insets(cx);
    let material = skin::material();
    let m3 = theme::m3(cx);
    let place = match theme::mobile::is_wide(cx) {
        true => Place::WideRail,
        false => Place::Rail,
    };
    let width = match (place, material) {
        (Place::WideRail, true) => M3_RAIL_WIDE_WIDTH,
        (Place::WideRail, false) => RAIL_WIDE_WIDTH,
        (_, true) => M3_RAIL_WIDTH,
        (_, false) => RAIL_WIDTH,
    };
    let (destinations, _) = split(cx);
    let (lit, settings) = current(cx);
    let tabs: Vec<AnyElement> = destinations
        .into_iter()
        .filter_map(|name| {
            let route = Route::destination(name)?;
            Some(
                tab(
                    name,
                    tabs::icon(name),
                    t(tabs::label(name)),
                    lit == Some(name),
                    route,
                    place,
                    window,
                    cx,
                )
                .into_any_element(),
            )
        })
        .collect();
    let settings_tab = tab(
        "settings",
        icons::SETTINGS,
        t("settings"),
        settings,
        Route::Settings { section: None },
        place,
        window,
        cx,
    );
    // Leading Material 3 Expressive FAB in the tablet Navigation Rail.
    let rail_fab = material.then(|| match place {
        Place::WideRail => h_flex()
            .id("tablet-rail-search-fab")
            .w_full()
            .h(px(52.))
            .mb_3()
            .px_4()
            .gap_3()
            .items_center()
            .rounded(px(16.))
            .bg(m3.tertiary_container)
            .text_color(m3.on_tertiary_container)
            .shadow_sm()
            .cursor_pointer()
            .on_click(|_, _, cx| {
                theme::mobile::haptic(theme::mobile::Haptic::Click, cx);
                store::Chrome::open_quick_search(cx);
            })
            .child(
                icons::icon(icons::SEARCH)
                    .size(px(20.))
                    .text_color(m3.on_tertiary_container),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t("search")),
            )
            .into_any_element(),
        _ => div()
            .w_full()
            .flex()
            .justify_center()
            .mb_3()
            .child(
                div()
                    .id("tablet-rail-search-fab")
                    .size(px(56.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(16.))
                    .bg(m3.tertiary_container)
                    .shadow_sm()
                    .cursor_pointer()
                    .on_click(|_, _, cx| {
                        theme::mobile::haptic(theme::mobile::Haptic::Click, cx);
                        store::Chrome::open_quick_search(cx);
                    })
                    .child(
                        icons::icon(icons::SEARCH)
                            .size(px(22.))
                            .text_color(m3.on_tertiary_container),
                    ),
            )
            .into_any_element(),
    });
    v_flex()
        .id("tablet-rail")
        .h_full()
        .w(width + insets.left)
        .flex_shrink_0()
        .pt(insets.top + px(12.))
        .pb(insets.bottom + px(12.))
        .pl(insets.left)
        .map(|rail| match material {
            true => rail.bg(m3.surface_container).px_2(),
            false => rail
                .bg(style::black(SCRIM, cx))
                .border_r_1()
                .border_color(style::white(style::BORDER_SOFT, cx)),
        })
        .children(rail_fab)
        .child(
            v_flex()
                .id("tablet-rail-destinations")
                .flex_1()
                .min_h_0()
                .gap(if material { px(4.) } else { px(0.) })
                .overflow_y_scroll()
                .children(tabs),
        )
        .child(settings_tab)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn tab(
    name: &'static str,
    glyph: &'static str,
    label: SharedString,
    lit: bool,
    route: Route,
    place: Place,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let material = skin::material();
    let m3 = theme::m3(cx);
    let (ink, glyph_ink, pill_bg, press) = if material {
        (
            if lit {
                m3.secondary
            } else {
                m3.on_surface_variant
            },
            if lit {
                m3.on_secondary_container
            } else {
                m3.on_surface_variant
            },
            if lit {
                m3.secondary_container
            } else {
                gpui_kit::transparent_black()
            },
            if lit {
                m3.pressed(m3.secondary_container, m3.on_secondary_container)
            } else {
                m3.on_surface.opacity(theme::STATE_PRESSED)
            },
        )
    } else {
        let ink = match lit {
            true => cx.theme().foreground,
            false => style::white(style::TEXT_SUBTLE, cx),
        };
        let glyph_ink = match lit {
            true => cx.theme().primary,
            false => ink,
        };
        let press = match lit {
            true => cx.theme().primary.opacity(PILL_PRESSED),
            false => style::white(style::HOVER, cx),
        };
        let pill_bg = match lit {
            true => cx.theme().primary.opacity(PILL_TINT),
            false => gpui_kit::transparent_black(),
        };
        (ink, glyph_ink, pill_bg, press)
    };
    let group = SharedString::from(format!("phone-tab-group-{name}"));
    let (pill_w, pill_h) = if material {
        let target_w = if lit { M3_PILL_WIDTH } else { px(32.) };
        let animated_w = motion::spring_px(
            SharedString::from(format!("m3-nav-pill-{name}")),
            target_w,
            SpringToken::DefaultSpatial,
            window,
            cx,
        );
        (animated_w, M3_PILL_HEIGHT)
    } else {
        (PILL_WIDTH, PILL_HEIGHT)
    };
    let pill = div()
        .id(SharedString::from(format!("phone-tab-pill-{name}")))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .w(pill_w)
        .h(pill_h)
        .rounded_full()
        .bg(pill_bg)
        .group_active(group.clone(), move |pill| pill.bg(press))
        .child(icons::icon(glyph).size(TAB_GLYPH).text_color(glyph_ink));
    let label = div()
        .text_color(ink)
        .truncate()
        .when(lit, |label| {
            label.font_weight(if material {
                FontWeight::BOLD
            } else {
                FontWeight::SEMIBOLD
            })
        })
        .child(label);
    let id = SharedString::from(format!("phone-tab-{name}"));
    let item = match place {
        Place::TabBar => v_flex()
            .id(id)
            .flex_1()
            .min_w(TOUCH_TARGET)
            .h_full()
            .items_center()
            .justify_center()
            .gap_1()
            .group(group)
            .child(pill)
            .child(label.text_size(TAB_LABEL)),
        Place::Rail => v_flex()
            .id(id)
            .w_full()
            .h(RAIL_ITEM_HEIGHT)
            .flex_shrink_0()
            .px_1()
            .items_center()
            .justify_center()
            .gap_1()
            .group(group)
            .child(pill)
            .child(label.max_w_full().text_size(TAB_LABEL)),
        // Expanded navigation rail: in M3 Expressive the whole row becomes a secondary-container full pill.
        Place::WideRail if material => h_flex()
            .id(id)
            .w_full()
            .h(RAIL_WIDE_ITEM_HEIGHT)
            .flex_shrink_0()
            .px_4()
            .items_center()
            .gap_3()
            .rounded_full()
            .bg(pill_bg)
            .active(move |row| row.bg(press))
            .child(icons::icon(glyph).size(TAB_GLYPH).text_color(glyph_ink))
            .child(label.flex_1().min_w_0().text_sm()),
        // The pill keeps its place at the left, so the glyphs line up as they do upright.
        Place::WideRail => h_flex()
            .id(id)
            .w_full()
            .h(RAIL_WIDE_ITEM_HEIGHT)
            .flex_shrink_0()
            .px_3()
            .items_center()
            .gap_3()
            .rounded(style::radius_lg())
            .active(move |row| row.bg(press))
            .child(pill)
            .child(label.flex_1().min_w_0().text_sm()),
    };
    item.cursor_pointer().on_click(move |_, _, cx| {
        if material {
            theme::mobile::haptic(theme::mobile::Haptic::SegmentTick, cx);
        }
        Navigator::navigate(route.clone(), cx);
    })
}

/// The header's icon buttons: a full touch target, optional M3 tonal circle fill, a wash under the finger.
fn header_button(id: &'static str, glyph: &'static str, tonal: bool, cx: &App) -> Button {
    if skin::material() {
        let m3 = theme::m3(cx);
        let base = Button::new(id)
            .with_size(HEADER_GLYPH)
            .size(if tonal { px(44.) } else { TOUCH_TARGET })
            .rounded_full()
            .icon(icons::icon(glyph));
        return if tonal {
            // Opaque tonal container fill must go through `dress`, since `style::button` caps resting alpha at 0.2.
            style::dress(
                base,
                m3.surface_container_high,
                m3.hover(m3.surface_container_high, m3.on_surface),
                m3.on_surface,
                gpui_kit::transparent_black(),
                cx,
            )
        } else {
            base.custom(style::button(
                gpui_kit::transparent_black(),
                m3.on_surface.opacity(theme::STATE_HOVER),
                m3.on_surface,
                cx,
            ))
        };
    }
    Button::new(id)
        .custom(style::quiet_button(cx.theme().foreground, cx))
        .with_size(HEADER_GLYPH)
        .size(TOUCH_TARGET)
        .rounded(style::icon_corner(TOUCH_TARGET))
        .icon(icons::icon(glyph))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_top_page_is_titled_by_itself() {
        assert_eq!(
            title_key(&Route::Radio, Some("discover"), false),
            Some("radio")
        );
        assert_eq!(
            title_key(&Route::Favorites, Some("library"), false),
            Some("favorites")
        );
    }

    #[test]
    fn a_detail_is_titled_by_its_tab() {
        assert_eq!(
            title_key(&Route::Album("x".into()), Some("library"), false),
            Some("library")
        );
    }
}
