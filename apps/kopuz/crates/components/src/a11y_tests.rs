//! What assistive technology reads from core components, taken from the elements themselves: GPUI's test
//! platform never activates accessibility, so a test window has no tree to read.

#[cfg(test)]
mod tests {
    use gpui_kit::accesskit::Node;
    use gpui_kit::{
        AppContext as _, Element as _, IntoElement, Render, RenderOnce as _, Role, Window, div,
    };

    use crate::{Link, QueueRow, Tile};
    use store::Route;

    /// The accessibility node GPUI would build for `element`.
    fn node(element: impl IntoElement) -> Node {
        let element = element.into_element();
        let mut node = Node::new(element.a11y_role().expect("the element has a role"));
        element.write_a11y_info(&mut node);
        node
    }

    #[test]
    fn a_queue_row_says_its_name_and_place() {
        let row = QueueRow::new(2, "uid-2", "Nocturne", "Chopin")
            .active(true)
            .set_size(12);
        let node = node(row.spoken());
        assert_eq!(node.role(), Role::ListItem);
        assert_eq!(node.label(), Some("Nocturne — Chopin"));
        assert_eq!(node.is_selected(), Some(true));
        assert_eq!(node.position_in_set(), Some(2));
        assert_eq!(node.size_of_set(), Some(12));
    }

    #[test]
    fn a_name_without_a_second_part_has_no_dangling_dash() {
        let row = QueueRow::new(0, "uid-0", "Nocturne", "");
        assert_eq!(node(row.spoken()).label(), Some("Nocturne"));
        let tile = Tile::new("tile-1", "Kind of Blue");
        assert_eq!(node(tile.spoken("tile-1")).label(), Some("Kind of Blue"));
    }

    #[test]
    fn a_tile_is_a_button_named_by_title_and_subtitle() {
        let tile = Tile::new("tile-1", "Kind of Blue")
            .subtitle("Miles Davis")
            .selected(true);
        let node = node(tile.spoken("tile-1"));
        assert_eq!(node.role(), Role::Button);
        assert_eq!(node.label(), Some("Kind of Blue — Miles Davis"));
        assert_eq!(node.is_selected(), Some(true));
    }

    #[derive(Default)]
    struct LinkFixture {
        read: Option<Node>,
    }

    impl Render for LinkFixture {
        fn render(
            &mut self,
            window: &mut Window,
            cx: &mut gpui_kit::Context<Self>,
        ) -> impl IntoElement {
            let link = Link::new("a11y-link")
                .label("Open Album")
                .route(Some(Route::Album("alb-1".into())));
            self.read = Some(node(link.render(window, cx)));
            div()
        }
    }

    #[gpui_kit::test]
    fn a_link_is_a_link_named_by_its_label(cx: &mut gpui_kit::TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            link::init(
                link::Address::Socket("/nonexistent/kopuz-a11y.sock".into()),
                false,
                cx,
            )
            .expect("unconnected link");
            store::init(cx);
            theme::apply_named("default", None, cx);
        });
        let window = cx.add_window(|_, _| LinkFixture::default());
        let read = cx
            .update_window(window.into(), |root, window, cx| {
                window.draw(cx).clear(cx);
                let fixture = root
                    .downcast::<LinkFixture>()
                    .expect("the fixture is the root");
                fixture.read(cx).read.clone().expect("the link was drawn")
            })
            .expect("the window is open");
        assert_eq!(read.role(), Role::Link);
        assert_eq!(read.label(), Some("Open Album"));
    }
}
