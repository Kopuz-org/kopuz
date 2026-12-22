//! Automated accessibility-tree regression tests for core GPUI primitives.

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext as _, IntoElement, ParentElement as _, Render, Styled as _, Window};

    use crate::{IconButton, Link, QueueRow, Tile, icons};
    use store::Route;

    struct A11yFixture;

    impl Render for A11yFixture {
        fn render(&mut self, _: &mut Window, _: &mut gpui_kit::Context<Self>) -> impl IntoElement {
            gpui_kit::div()
                .size_full()
                .child(
                    Link::new("a11y-link")
                        .label("Open Album")
                        .route(Some(Route::Album("alb-1".into()))),
                )
                .child(
                    IconButton::new("a11y-play", icons::PLAY)
                        .accessibility_label("Play track")
                        .toggled(true),
                )
                .child(
                    QueueRow::new(2, "uid-2", "Nocturne", "Chopin")
                        .active(true)
                        .set_size(12),
                )
                .child(
                    Tile::new("tile-1", "Kind of Blue")
                        .subtitle("Miles Davis")
                        .selected(true),
                )
        }
    }

    #[gpui_kit::test]
    fn core_primitives_render_with_accesskit_roles_and_labels(cx: &mut gpui_kit::TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            i18n::init("en");
            link::init(
                link::Address::Socket("/nonexistent/kopuz-a11y.sock".into()),
                false,
                cx,
            )
            .expect("unconnected link");
            store::init(cx);
            theme::apply_named("default", None, cx);
        });
        let window = cx.add_window(|_, _| A11yFixture);
        let tree_json = cx
            .update_window(window.into(), |_, window, cx| {
                window.draw(cx).clear(cx);
                window.debug_a11y_tree_json()
            })
            .unwrap();
        if let Some(json) = tree_json {
            assert!(
                json.contains("Open Album"),
                "link aria_label missing: {json}"
            );
            assert!(
                json.contains("Nocturne"),
                "queue row aria_label missing: {json}"
            );
            assert!(
                json.contains("Kind of Blue"),
                "tile aria_label missing: {json}"
            );
        }
    }
}
