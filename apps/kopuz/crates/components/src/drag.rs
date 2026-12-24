//! What follows the pointer while something is dragged: a chip naming what is being carried.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Pixels, Point, Render,
    RenderOnce, SharedString, Styled as _, Window, div, point, px,
};

/// Where a dragged label sits from the pointer, clear of the arrow.
const BESIDE_POINTER: Point<Pixels> = point(px(12.), px(4.));

/// A drag payload drawn beside the pointer: GPUI places it where the whole dragged row would be.
pub struct Carried<D> {
    payload: Entity<D>,
    grabbed: Point<Pixels>,
}

/// What `on_drag` draws for `payload`, picked up at `grabbed` from its element's corner.
pub fn carry<D: Clone + Render + 'static>(
    payload: &D,
    grabbed: Point<Pixels>,
    cx: &mut App,
) -> Entity<Carried<D>> {
    let payload = cx.new(|_| payload.clone());
    cx.new(|_| Carried { payload, grabbed })
}

impl<D: Render + 'static> Render for Carried<D> {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let at = self.grabbed + BESIDE_POINTER;
        div().pl(at.x).pt(at.y).child(self.payload.clone())
    }
}

/// A sidebar pin payload dragged from an album, artist, or playlist card.
#[derive(Clone)]
pub struct PinItemDrag {
    pub pin: store::layout::Pin,
}

impl Render for PinItemDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        DragChip::new(self.pin.name.clone())
    }
}

/// The chip every drag payload renders, whatever it carries.
#[derive(IntoElement)]
pub struct DragChip {
    label: SharedString,
}

impl DragChip {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
        }
    }
}

impl RenderOnce for DragChip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded(cx.theme().radius)
            .bg(cx.theme().popover)
            .text_color(cx.theme().popover_foreground)
            .text_sm()
            .child(self.label)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        InteractiveElement as _, Modifiers, MouseButton, StatefulInteractiveElement as _,
        TestAppContext,
    };

    use super::*;

    #[derive(Clone)]
    struct Label;

    impl Render for Label {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().debug_selector(|| "label".into()).size(px(40.))
        }
    }

    struct Row;

    impl Render for Row {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let row = div().id("row").w(px(700.)).h(px(40.));
            row.on_drag(Label, |label, grabbed, _, cx| carry(label, grabbed, cx))
        }
    }

    #[gpui_kit::test]
    fn the_label_follows_the_pointer_wherever_the_row_was_grabbed(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Row);
        for grabbed in [10., 650.] {
            cx.simulate_mouse_down(
                point(px(grabbed), px(20.)),
                MouseButton::Left,
                Modifiers::none(),
            );
            let pointer = point(px(300.), px(200.));
            for at in [point(px(400.), px(100.)), pointer] {
                cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
            }
            let label = cx.debug_bounds("label").expect("the label is drawn");
            assert_eq!(label.origin, pointer + BESIDE_POINTER);
            cx.simulate_mouse_up(pointer, MouseButton::Left, Modifiers::none());
        }
    }
}
