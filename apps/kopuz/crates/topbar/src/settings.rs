//! Settings → Interface → Navigation: where the bar sits, what it holds, and where the app opens.

use components::format::t;
use components::settings::{SettingRow, choice, order_row, section, toggle_row};
use gpui_kit::component::v_flex;
use gpui_kit::{
    App, AppContext as _, Context, IntoElement, ParentElement as _, Render, Styled, Window,
};
use store::LayoutModel;
use store::layout::{DESTINATIONS, NavPosition, Section as Group};

pub fn register(cx: &mut App) {
    settings_interface::register(
        "navigation",
        "interface_nav",
        1,
        Some(Group::Nav),
        |window, cx| cx.new(|cx| Navigation::new(window, cx)).into(),
        cx,
    );
    // Android uses the mobile bottom navigation bar / rail, not the desktop customizable sidebar.
    if !cfg!(target_os = "android") {
        settings_interface::register(
            "sidebar",
            "interface_sidebar",
            1,
            None,
            |window, cx| cx.new(|cx| Sidebar::new(window, cx)).into(),
            cx,
        );
    }
}

struct Navigation;

impl Navigation {
    fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&LayoutModel::global(cx), |_, _, cx| cx.notify())
            .detach();
        Self
    }
}

struct Sidebar;

impl Sidebar {
    fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&LayoutModel::global(cx), |_, _, cx| cx.notify())
            .detach();
        Self
    }
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = store::layout(cx);
        let (pins, playlists) = (layout.panel.show_pins, layout.panel.show_playlists);
        let covers = layout.panel.playlist_covers;
        let nav = &layout.nav;
        let strip = components::skin::arrangement().nav == components::skin::Nav::Strip;
        let rows = DESTINATIONS
            .iter()
            .filter(|_| strip)
            .filter_map(|name| {
                order_row(
                    "nav",
                    name,
                    t(crate::tabs::label(name)),
                    nav,
                    |layout| &mut layout.nav,
                    cx,
                )
                .shown(cx)
            })
            .collect::<Vec<_>>();
        v_flex().w_full().child(
            section(t("interface_sidebar"))
                .children(rows)
                .children(
                    toggle_row(
                        "interface-panel-show-pins",
                        t("interface_panel_show_pins"),
                        pins,
                        |on, cx| LayoutModel::edit(cx, |layout| layout.panel.show_pins = on),
                    )
                    .shown(cx),
                )
                .children(
                    toggle_row(
                        "interface-panel-show-playlists",
                        t("interface_panel_show_playlists"),
                        playlists,
                        |on, cx| LayoutModel::edit(cx, |layout| layout.panel.show_playlists = on),
                    )
                    .shown(cx),
                )
                .children(
                    toggle_row(
                        "interface-panel-playlist-covers",
                        t("interface_panel_playlist_covers"),
                        covers,
                        |on, cx| LayoutModel::edit(cx, |layout| layout.panel.playlist_covers = on),
                    )
                    .shown(cx),
                ),
        )
    }
}

impl Render for Navigation {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let nav = &store::layout(cx).nav;
        let position = nav.position;
        let start = nav.start.clone();
        let mobile = cfg!(target_os = "android") || components::phone::is_compact(cx);
        v_flex()
            .w_full()
            .child(
                section(t("interface_nav"))
                    // A skin that sections the navigation keeps it down the side, and mobile has a fixed bar.
                    .children(
                        (!mobile
                            && components::skin::arrangement().nav == components::skin::Nav::Strip)
                            .then(|| {
                                SettingRow::new(t("interface_nav_position"))
                                    .description(t("interface_nav_position_description"))
                                    .control(choice(
                                        "interface-nav-position",
                                        &position,
                                        vec![
                                            (NavPosition::Top, t("interface_nav_position_top")),
                                            (NavPosition::Left, t("interface_nav_position_left")),
                                        ],
                                        |value, cx| {
                                            LayoutModel::edit(cx, |layout| {
                                                layout.nav.position = value
                                            })
                                        },
                                    ))
                                    .shown(cx)
                            })
                            .flatten(),
                    )
                    .children(
                        (!mobile && components::skin::nav_position(position) == NavPosition::Left)
                            .then(|| {
                                toggle_row(
                                    "interface-nav-controls-up-top",
                                    t("interface_nav_controls_up_top"),
                                    nav.controls_up_top,
                                    |on, cx| {
                                        LayoutModel::edit(cx, |layout| {
                                            layout.nav.controls_up_top = on
                                        })
                                    },
                                )
                                .description(t("interface_nav_controls_up_top_description"))
                                .shown(cx)
                            })
                            .flatten(),
                    )
                    .children(
                        SettingRow::new(t("interface_nav_start"))
                            .description(t("interface_nav_start_description"))
                            .control(choice(
                                "interface-nav-start",
                                &start,
                                DESTINATIONS
                                    .iter()
                                    .map(|name| (name.to_string(), t(crate::tabs::label(name))))
                                    .collect(),
                                |value, cx| {
                                    LayoutModel::edit(cx, |layout| layout.nav.start = value)
                                },
                            ))
                            .shown(cx),
                    ),
            )
            .into_any_element()
    }
}
