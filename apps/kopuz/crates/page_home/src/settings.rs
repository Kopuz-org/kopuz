//! Settings → Interface → Home: which shelves the page draws, and in what order.

use components::format::t;
use components::settings::{order_row, section, toggle_row};
use gpui_kit::component::v_flex;
use gpui_kit::{
    App, AppContext as _, Context, IntoElement, ParentElement as _, Render, Styled, Window,
};
use store::layout::{CATALOG_SHELVES, SHELVES, Section as Group};
use store::{LayoutModel, SourcesModel};

/// Registered by the app at startup, beside the other Interface sections.
pub fn register(cx: &mut App) {
    settings_interface::register(
        "home",
        "customize_home",
        3,
        Some(Group::Home),
        |window, cx| cx.new(|cx| Shelves::new(window, cx)).into(),
        cx,
    );
}

struct Shelves;

impl Shelves {
    fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&LayoutModel::global(cx), |_, _, cx| cx.notify())
            .detach();
        // The layout being arranged is the one Home draws for the active source.
        cx.observe(&SourcesModel::global(cx), |_, _, cx| cx.notify())
            .detach();
        Self
    }
}

impl Render for Shelves {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = store::layout(cx);
        let sources = SourcesModel::global(cx).read(cx);
        let forced_random =
            sources.capabilities().pages.iter().any(
                |page| matches!(&page.label, api::Text::Key(k) if k == "catalog_page_history"),
            );
        let speed_dial_random = layout.home.speed_dial_random;
        let mut rows = match sources.has_catalog() {
            true => CATALOG_SHELVES
                .iter()
                .filter_map(|name| {
                    order_row(
                        "home",
                        name,
                        t(crate::shelf::title(name)),
                        &layout.catalog_home,
                        |layout| &mut layout.catalog_home,
                        cx,
                    )
                    .shown(cx)
                })
                .collect::<Vec<_>>(),
            false => SHELVES
                .iter()
                .filter_map(|name| {
                    order_row(
                        "home",
                        name,
                        t(crate::shelf::title(name)),
                        &layout.home,
                        |layout| &mut layout.home,
                        cx,
                    )
                    .shown(cx)
                })
                .collect::<Vec<_>>(),
        };
        if !forced_random {
            rows.extend(
                toggle_row(
                    "home-speed-dial-random",
                    t("speed_dial_random"),
                    speed_dial_random,
                    |on, cx| LayoutModel::edit(cx, |layout| layout.home.speed_dial_random = on),
                )
                .shown(cx),
            );
        }
        v_flex()
            .w_full()
            .child(section(t("home")).children(rows))
            .into_any_element()
    }
}
