//! Checks accessibility nodes on the elements themselves, since GPUI's test platform builds no tree.

use gpui_kit::accesskit::Node;
use gpui_kit::{
    AppContext as _, Element as _, IntoElement, Render, RenderOnce as _, Role, Window, div,
};

use crate::format::t;
use crate::{Link, QueueRow, Tile, TileRow};
use store::Route;

/// The accessibility node GPUI would build for `element`.
fn node(element: impl IntoElement) -> Node {
    let element = element.into_element();
    let mut node = Node::new(element.a11y_role().expect("the element has a role"));
    element.write_a11y_info(&mut node);
    node
}

#[test]
fn a_queue_row_says_its_name_and_place_and_whether_it_is_picked() {
    let playing = QueueRow::new(2, "Nocturne", "Chopin")
        .active(true)
        .set_size(12);
    let playing = node(playing.spoken());
    assert_eq!(playing.role(), Role::ListItem);
    assert_eq!(playing.label(), Some("Nocturne, Chopin"));
    assert_eq!(playing.description(), Some(t("now_playing").as_ref()));
    assert_eq!(playing.is_selected(), Some(false));
    assert_eq!(playing.position_in_set(), Some(3));
    assert_eq!(playing.size_of_set(), Some(12));

    let picked = node(
        QueueRow::new(3, "Ballade", "Chopin")
            .selected(true)
            .spoken(),
    );
    assert_eq!(picked.is_selected(), Some(true));
    assert_eq!(picked.description(), None);
}

#[test]
fn a_name_without_a_second_part_is_said_alone() {
    let row = QueueRow::new(0, "Nocturne", "");
    assert_eq!(node(row.spoken()).label(), Some("Nocturne"));
    let tile = Tile::new("tile-1", "Kind of Blue");
    assert_eq!(node(tile.spoken("tile-1")).label(), Some("Kind of Blue"));
}

#[test]
fn a_card_is_a_button_named_by_title_and_subtitle_in_either_form() {
    let tile = Tile::new("tile-1", "Kind of Blue")
        .subtitle("Miles Davis")
        .selected(true);
    let row = TileRow::new("row-1", "Kind of Blue")
        .subtitle("Miles Davis")
        .selected(true);
    for node in [node(tile.spoken("tile-1")), node(row.spoken("row-1"))] {
        assert_eq!(node.role(), Role::Button);
        assert_eq!(node.label(), Some("Kind of Blue, Miles Davis"));
        assert_eq!(node.is_selected(), Some(true));
    }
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
            .tooltip(Some("Go there"))
            .route(Some(Route::Album("alb-1".into())));
        self.read = Some(node(link.render(window, cx)));
        div()
    }
}

pub(crate) fn boot(cx: &mut gpui_kit::TestAppContext) {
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
}

#[gpui_kit::test]
fn a_link_is_named_by_its_label_and_not_by_its_tooltip(cx: &mut gpui_kit::TestAppContext) {
    boot(cx);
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
