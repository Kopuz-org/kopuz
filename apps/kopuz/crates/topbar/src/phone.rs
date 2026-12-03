//! The phone's chrome, drawn only under the Android host: a slim header over the page and a tab
//! bar under the player bar, each reaching into the safe area it borders. A tablet trades the tab
//! bar for a rail down the left edge, as the legacy app's tablet layout did with its sidebar.

use std::rc::Rc;

use api::SourceInfo;
use components::format::t;
use components::{icons, style};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, AnyView, App, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _, Styled, div, px,
};
use store::layout::Ordered as _;
use store::{ConfigModel, Navigator, Route, SourcesModel};
use theme::mobile::{HEADER_HEIGHT, TAB_BAR_HEIGHT, TOUCH_TARGET};

use crate::{SCRIM, tabs};

/// How many of the nav's destinations take a tab; Settings always takes the one after them.
const DESTINATION_TABS: usize = 4;
const TAB_GLYPH: Pixels = px(22.);
const TAB_LABEL: Pixels = px(12.);
/// Material's active indicator: a pill behind the lit tab's glyph.
const PILL_WIDTH: Pixels = px(56.);
const PILL_HEIGHT: Pixels = px(28.);
const PILL_TINT: f32 = 0.18;
const PILL_PRESSED: f32 = 0.30;
const HEADER_GLYPH: Pixels = px(20.);
const MENU_GLYPH: Pixels = px(16.);
const MENU_WIDTH: Pixels = px(220.);
/// Material's navigation rail: glyph over label, upright.
const RAIL_WIDTH: Pixels = px(80.);
/// Sideways there is room for the label beside the glyph.
const RAIL_WIDE_WIDTH: Pixels = px(220.);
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
    h_flex()
        .w_full()
        .h(HEADER_HEIGHT + insets.top)
        .flex_shrink_0()
        .pt(insets.top)
        .pl(lead)
        .pr(insets.right)
        .bg(style::black(SCRIM, cx))
        .border_b_1()
        .border_color(style::white(style::BORDER_SOFT, cx))
        .child(
            h_flex()
                .size_full()
                .min_w_0()
                .items_center()
                .gap_0p5()
                .px_1()
                .when(back, |header| {
                    header.child(
                        header_button("phone-back", icons::CHEVRON_LEFT, cx).on_click(
                            |_, _, cx| {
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
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(cx.theme().foreground)
                        .child(title),
                )
                .child(
                    header_button("phone-search", icons::SEARCH, cx)
                        .on_click(|_, _, cx| store::Chrome::open_quick_search(cx)),
                )
                .child(
                    div()
                        .relative()
                        .flex_shrink_0()
                        .size(TOUCH_TARGET)
                        .child(
                            header_button("phone-more", icons::MORE, cx)
                                .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, cx| {
                                    overflow(menu, &rest, entries.as_ref(), cx)
                                }),
                        )
                        .children(
                            activity.map(|cluster| div().absolute().inset_0().child(cluster)),
                        ),
                ),
        )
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
pub fn tab_bar(cx: &App) -> AnyElement {
    let insets = theme::mobile::safe_insets(cx);
    let (destinations, _) = split(cx);
    let (lit, settings) = current(cx);
    let tabs = destinations.into_iter().filter_map(|name| {
        let route = Route::destination(name)?;
        Some(tab(
            name,
            tabs::icon(name),
            t(tabs::label(name)),
            lit == Some(name),
            route,
            Place::TabBar,
            cx,
        ))
    });
    h_flex()
        .w_full()
        .h(TAB_BAR_HEIGHT + insets.bottom)
        .flex_shrink_0()
        .pb(insets.bottom)
        .pl(insets.left)
        .pr(insets.right)
        .bg(style::black(SCRIM, cx))
        .border_t_1()
        .border_color(style::white(style::BORDER_SOFT, cx))
        .children(tabs)
        .child(tab(
            "settings",
            icons::SETTINGS,
            t("settings"),
            settings,
            Route::Settings { section: None },
            Place::TabBar,
            cx,
        ))
        .into_any_element()
}

/// A tablet's navigation: every destination down the left edge, Settings at its foot, reaching into
/// the safe areas above, below and to the left. Upright it is a slim rail of glyphs over labels;
/// sideways, labels beside the glyphs.
pub fn side_rail(cx: &App) -> AnyElement {
    let insets = theme::mobile::safe_insets(cx);
    let place = match theme::mobile::is_wide(cx) {
        true => Place::WideRail,
        false => Place::Rail,
    };
    let width = match place {
        Place::WideRail => RAIL_WIDE_WIDTH,
        _ => RAIL_WIDTH,
    };
    let (destinations, _) = split(cx);
    let (lit, settings) = current(cx);
    let tabs = destinations.into_iter().filter_map(|name| {
        let route = Route::destination(name)?;
        Some(tab(
            name,
            tabs::icon(name),
            t(tabs::label(name)),
            lit == Some(name),
            route,
            place,
            cx,
        ))
    });
    v_flex()
        .id("tablet-rail")
        .h_full()
        .w(width + insets.left)
        .flex_shrink_0()
        .pt(insets.top + px(8.))
        .pb(insets.bottom + px(8.))
        .pl(insets.left)
        .bg(style::black(SCRIM, cx))
        .border_r_1()
        .border_color(style::white(style::BORDER_SOFT, cx))
        .child(
            v_flex()
                .id("tablet-rail-destinations")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .children(tabs),
        )
        .child(tab(
            "settings",
            icons::SETTINGS,
            t("settings"),
            settings,
            Route::Settings { section: None },
            place,
            cx,
        ))
        .into_any_element()
}

fn tab(
    name: &'static str,
    glyph: &'static str,
    label: SharedString,
    lit: bool,
    route: Route,
    place: Place,
    cx: &App,
) -> impl IntoElement {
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
    let group = SharedString::from(format!("phone-tab-group-{name}"));
    let pill = div()
        .id(SharedString::from(format!("phone-tab-pill-{name}")))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .w(PILL_WIDTH)
        .h(PILL_HEIGHT)
        .rounded_full()
        .when(lit, |pill| pill.bg(cx.theme().primary.opacity(PILL_TINT)))
        .group_active(group.clone(), move |pill| pill.bg(press))
        .child(icons::icon(glyph).size(TAB_GLYPH).text_color(glyph_ink));
    let label = div()
        .text_color(ink)
        .truncate()
        .when(lit, |label| label.font_weight(FontWeight::SEMIBOLD))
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
    item.cursor_pointer()
        .on_click(move |_, _, cx| Navigator::navigate(route.clone(), cx))
}

/// The header's icon buttons: a full touch target, no fill, a wash under the finger.
fn header_button(id: &'static str, glyph: &'static str, cx: &App) -> Button {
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
