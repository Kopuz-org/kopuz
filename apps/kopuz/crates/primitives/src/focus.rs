//! One tab stop per group, arrows within it: the keyboard shape every strip, list and grid wears.

use gpui_kit::base::FocusableExt as _;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::Button;
use gpui_kit::{
    AnyElement, App, Div, Entity, FocusHandle, Global, InteractiveElement, IntoElement,
    KeyDownEvent, Rems, SharedString, Stateful, Styled as _, Window, div,
};

gpui_kit::actions!(kopuz, [Escape]);

/// How the arrows walk a group: one row, one column, or a grid that many columns wide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Row,
    Column,
    Grid(usize),
}

/// What a keystroke did, so the caller can scroll, open, or decline it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Moved(usize),
    Activate(usize),
    Ignored,
}

/// A group of things sharing one tab stop; the cursor inside it is what the arrows move.
pub struct Roving {
    focus: FocusHandle,
    axis: Axis,
    cursor: usize,
    len: usize,
    space: bool,
}

impl Roving {
    pub fn new(axis: Axis, cx: &mut App) -> Self {
        Self {
            focus: stop_handle(cx),
            axis,
            cursor: 0,
            len: 0,
            space: false,
        }
    }

    /// A radio group in a form: Space picks, as a radio button's should; every other group leaves Space to playback.
    pub fn activates_on_space(&mut self, on: bool) {
        self.space = on;
    }

    /// How many things the group holds now; the cursor is clamped to them.
    pub fn set_len(&mut self, len: usize) {
        self.len = len;
        self.cursor = self.cursor.min(len.saturating_sub(1));
    }

    /// Widen or narrow a grid as its container resizes.
    pub fn set_axis(&mut self, axis: Axis) {
        self.axis = axis;
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn set_cursor(&mut self, index: usize) {
        self.cursor = index.min(self.len.saturating_sub(1));
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    /// Whether `index` should wear the ring: the group holds focus and the cursor is there.
    pub fn is_active(&self, index: usize, window: &Window) -> bool {
        self.cursor == index && self.focus.is_focused(window)
    }

    /// The group frame: one tab stop for the whole strip, plus the context its arrows are bound in.
    pub fn group(&self, element: Stateful<Div>, context: &'static str) -> Stateful<Div> {
        let framed = element
            .track_focus(&self.focus)
            .key_context(context)
            .tab_index(0);
        match self.space {
            true => framed,
            false => space_plays(framed, &self.focus),
        }
    }

    /// Move the cursor for `event` and say what happened; `Ignored` means let the key through.
    pub fn walk(&mut self, event: &KeyDownEvent) -> Step {
        let step = step(
            self.axis,
            self.cursor,
            self.len,
            event.keystroke.key.as_str(),
            self.space,
        );
        if let Step::Moved(cursor) = step {
            self.cursor = cursor;
        }
        step
    }
}

/// Where one keystroke takes a cursor; the whole of the arrow walk, with nothing to render.
fn step(axis: Axis, cursor: usize, len: usize, key: &str, space: bool) -> Step {
    if len == 0 {
        return Step::Ignored;
    }
    let last = len - 1;
    let stride = match axis {
        Axis::Grid(columns) => columns.max(1),
        _ => 1,
    };
    let moved = match (axis, key) {
        (_, "enter") => return Step::Activate(cursor),
        (_, "space") if space => return Step::Activate(cursor),
        (_, "home") => 0,
        (_, "end") => last,
        (Axis::Row, "left") | (Axis::Column, "up") | (Axis::Grid(_), "left") => {
            cursor.saturating_sub(1)
        }
        (Axis::Row, "right") | (Axis::Column, "down") | (Axis::Grid(_), "right") => {
            (cursor + 1).min(last)
        }
        (Axis::Grid(_), "up") => cursor.saturating_sub(stride),
        (Axis::Grid(_), "down") => (cursor + stride).min(last),
        _ => return Step::Ignored,
    };
    Step::Moved(moved)
}

/// Which device is driving focus. A ring answers "where will the keys land", which a pointer
/// never has to ask: clicking a button and being left with a ring on it is the web's old
/// `:focus` rather than its `:focus-visible`.
#[derive(Default)]
struct Modality {
    keyboard: bool,
}

impl Global for Modality {}

/// Whether focus is being moved by the keyboard, and so whether a ring is worth drawing.
pub fn keyboard(cx: &App) -> bool {
    cx.try_global::<Modality>()
        .is_some_and(|modality| modality.keyboard)
}

fn drive(keyboard: bool, cx: &mut App) {
    if self::keyboard(cx) == keyboard {
        return;
    }
    cx.default_global::<Modality>().keyboard = keyboard;
    // Rings are drawn wherever focus is, so the switch is a whole-window repaint; it is rare.
    cx.refresh_windows();
}

/// Tab drives focus in every window. The toolkit binds it, so [`watch`]'s own key listener never hears it.
pub fn watch_tab(cx: &mut App) {
    cx.intercept_keystrokes(|event, _, cx| {
        if event.keystroke.key == "tab" {
            drive(true, cx);
        }
    })
    .detach();
}

/// A bound key moved a cursor, which [`watch`]'s key listener does not hear either.
pub fn moved_by_key(cx: &mut App) {
    drive(true, cx);
}

/// Watch a root for what is driving focus. Every ring in the window follows it.
pub fn watch(root: Div) -> Div {
    root.capture_any_mouse_down(|_, _, cx| drive(false, cx))
        .capture_key_down(|_, _, cx| drive(true, cx))
}

/// A button that rings for the keyboard and stays quiet under a click.
pub fn quiet(button: Button, cx: &App) -> Button {
    button.focus_ring(keyboard(cx))
}

/// The focus ring, drawn over a thing rather than around it, so focusing never moves anything.
pub fn ring(radius: Rems, cx: &App) -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .rounded(radius)
        .border_2()
        .border_color(cx.theme().ring)
        .into_any_element()
}

/// Whether a `focused` element should wear its ring: only while the keyboard is driving focus.
pub fn visible(focused: bool, cx: &App) -> bool {
    focused && keyboard(cx)
}

/// Whether the keyboard is on `handle` or a control inside it: a control built only for that must outlive Tab reaching it.
pub fn within(handle: &FocusHandle, window: &Window, cx: &App) -> bool {
    handle.is_focused(window) || (keyboard(cx) && handle.contains_focused(window, cx))
}

/// The one way a `RenderOnce` component holds a roving group, kept across frames by `key`.
pub fn roving(
    key: impl Into<SharedString>,
    axis: Axis,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Roving> {
    window.use_keyed_state(key.into(), cx, |_, cx| Roving::new(axis, cx))
}

/// A handle that is a tab stop: `track_focus` keeps the handle's own flags, never the div's.
pub fn stop_handle(cx: &mut App) -> FocusHandle {
    cx.focus_handle().tab_stop(true)
}

/// A focus handle for an element with no view to hold one; keyed by id, kept across frames.
pub fn handle(key: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> FocusHandle {
    let held: Entity<FocusHandle> = window.use_keyed_state(key.into(), cx, |_, cx| stop_handle(cx));
    held.read(cx).clone()
}

/// A tab stop whose own `on_click` is its action: GPUI clicks the focused element on Enter and Space.
pub fn tab_stop(element: Stateful<Div>, focus: &FocusHandle) -> Stateful<Div> {
    element.track_focus(focus).tab_index(0)
}

/// A tab stop with no click of its own: Enter and Space run `open`, and only while it holds focus itself.
pub fn stop(
    element: Stateful<Div>,
    focus: &FocusHandle,
    open: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let held = focus.clone();
    tab_stop(element, focus).on_key_down(move |event: &KeyDownEvent, window, cx| {
        let stroke = &event.keystroke;
        let pressed =
            matches!(stroke.key.as_str(), "enter" | "space") && !stroke.modifiers.modified();
        if !pressed || !held.is_focused(window) {
            return;
        }
        open(window, cx);
        cx.stop_propagation();
    })
}

/// Whether `event` is a bare Space aimed at `held` itself, not at something nested inside it.
fn space_hits(held: &FocusHandle, event: &KeyDownEvent, window: &Window) -> bool {
    let stroke = &event.keystroke;
    stroke.key == "space" && !stroke.modifiers.modified() && held.is_focused(window)
}

/// Space on `focus` itself plays and pauses: a group, list, slider or page, whose own members take Enter.
pub fn space_plays<E: InteractiveElement>(element: E, focus: &FocusHandle) -> E {
    let held = focus.clone();
    element.on_key_down(move |event: &KeyDownEvent, window, cx| {
        if !space_hits(&held, event, window) {
            return;
        }
        store::PlayerModel::global(cx).update(cx, |player, cx| player.toggle(cx));
        cx.stop_propagation();
    })
}

/// A hover-only affordance rests here rather than vanishing: `Div::paint` drops a popup it hides.
pub const RESTING: f32 = 0.4;

/// What a dots button or a hover glyph is drawn at, revealed by hover *or* focus.
pub fn reveal(shown: bool) -> f32 {
    match shown {
        true => 1.,
        false => RESTING,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::component::Root;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AppContext as _, Context, InputEvent as _, KeyUpEvent, Keystroke, ParentElement as _,
        Render, StatefulInteractiveElement as _, TestAppContext, px,
    };
    use std::cell::Cell;
    use std::rc::Rc;

    /// Walk a cursor the way `Roving` does, without a window to hold a focus handle.
    fn walk(axis: Axis, cursor: &mut usize, len: usize, key: &str) -> Step {
        let step = step(axis, *cursor, len, key, false);
        if let Step::Moved(moved) = step {
            *cursor = moved;
        }
        step
    }

    #[test]
    fn a_row_walks_with_left_and_right_and_stops_at_the_ends() {
        let mut at = 0;
        assert_eq!(walk(Axis::Row, &mut at, 3, "left"), Step::Moved(0));
        assert_eq!(walk(Axis::Row, &mut at, 3, "right"), Step::Moved(1));
        assert_eq!(walk(Axis::Row, &mut at, 3, "end"), Step::Moved(2));
        assert_eq!(walk(Axis::Row, &mut at, 3, "right"), Step::Moved(2));
    }

    #[test]
    fn a_column_declines_the_horizontal_arrows() {
        let mut at = 0;
        assert_eq!(walk(Axis::Column, &mut at, 3, "down"), Step::Moved(1));
        assert_eq!(walk(Axis::Column, &mut at, 3, "left"), Step::Ignored);
        assert_eq!(walk(Axis::Column, &mut at, 3, "enter"), Step::Activate(1));
    }

    #[test]
    fn a_grid_moves_a_whole_band_at_a_time() {
        let grid = Axis::Grid(4);
        let mut at = 0;
        assert_eq!(walk(grid, &mut at, 10, "down"), Step::Moved(4));
        assert_eq!(walk(grid, &mut at, 10, "down"), Step::Moved(8));
        assert_eq!(walk(grid, &mut at, 10, "down"), Step::Moved(9));
        assert_eq!(walk(grid, &mut at, 10, "up"), Step::Moved(5));
    }

    #[test]
    fn an_empty_group_swallows_nothing() {
        let mut at = 0;
        assert_eq!(walk(Axis::Row, &mut at, 0, "right"), Step::Ignored);
        assert_eq!(walk(Axis::Row, &mut at, 0, "enter"), Step::Ignored);
    }

    #[test]
    fn space_is_not_an_activation_key_by_default() {
        assert_eq!(step(Axis::Column, 1, 3, "space", false), Step::Ignored);
    }

    #[test]
    fn a_radio_group_activates_on_space() {
        assert_eq!(step(Axis::Column, 1, 3, "space", true), Step::Activate(1));
    }

    struct Watched(FocusHandle);

    impl Render for Watched {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            watch(div())
                .size_full()
                .child(div().id("stop").size(px(40.)).track_focus(&self.0))
        }
    }

    #[gpui_kit::test]
    fn tab_shows_the_rings_until_the_pointer_is_pressed(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            watch_tab(cx);
        });
        let view = cx.update(|cx| cx.new(|cx| Watched(stop_handle(cx))));
        let root = cx.add_window(|window, cx| Root::new(view, window, cx));
        let mut cx = gpui_kit::VisualTestContext::from_window(root.into(), cx);
        for keys in ["tab", "shift-tab"] {
            cx.simulate_click(gpui_kit::point(px(10.), px(10.)), Default::default());
            assert!(!cx.update(|_, cx| keyboard(cx)));
            cx.simulate_keystrokes(keys);
            assert!(cx.update(|_, cx| keyboard(cx)), "{keys}");
        }
    }

    struct Fixture {
        outer: FocusHandle,
        inner: FocusHandle,
        opens: Rc<Cell<usize>>,
        clicks: Rc<Cell<usize>>,
    }

    impl Render for Fixture {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (opens, clicks) = (self.opens.clone(), self.clicks.clone());
            let child = div()
                .id("inner")
                .size(px(40.))
                .track_focus(&self.inner)
                .tab_index(0)
                .on_click(move |_, _, _| clicks.set(clicks.get() + 1));
            stop(
                div().id("outer").size(px(100.)),
                &self.outer,
                move |_, _| opens.set(opens.get() + 1),
            )
            .child(child)
        }
    }

    fn press(key: &str, window: &mut Window, cx: &mut App) {
        let stroke = Keystroke::parse(key).expect("the key parses");
        window.dispatch_keystroke(stroke.clone(), cx);
        window.dispatch_event(KeyUpEvent { keystroke: stroke }.to_platform_input(), cx);
    }

    fn press_enter(window: &mut Window, cx: &mut App) {
        press("enter", window, cx);
    }

    struct GroupFixture {
        group: FocusHandle,
        child: FocusHandle,
        spaces: Rc<Cell<usize>>,
        clicks: Rc<Cell<usize>>,
    }

    impl Render for GroupFixture {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (spaces, clicks) = (self.spaces.clone(), self.clicks.clone());
            let held = self.group.clone();
            let child = div()
                .id("child")
                .size(px(40.))
                .track_focus(&self.child)
                .tab_index(0)
                .on_click(move |_, _, _| clicks.set(clicks.get() + 1));
            div()
                .id("group")
                .size(px(100.))
                .track_focus(&self.group)
                .on_key_down(move |event: &KeyDownEvent, window, _| {
                    if space_hits(&held, event, window) {
                        spaces.set(spaces.get() + 1);
                    }
                })
                .child(child)
        }
    }

    #[gpui_kit::test]
    fn space_on_a_group_plays_only_while_the_group_itself_is_focused(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (group, child) = cx.update(|cx| (stop_handle(cx), stop_handle(cx)));
        let (spaces, clicks) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let view = cx.add_window({
            let (group, child) = (group.clone(), child.clone());
            let (spaces, clicks) = (spaces.clone(), clicks.clone());
            move |window, cx| {
                let fixture = cx.new(|_| GroupFixture {
                    group,
                    child,
                    spaces,
                    clicks,
                });
                Root::new(fixture, window, cx)
            }
        });
        cx.update_window(view.into(), |_, window, cx| {
            window.render_frame(cx);
            child.focus(window, cx);
            window.render_frame(cx);
            press("space", window, cx);
            assert_eq!((spaces.get(), clicks.get()), (0, 1));
            group.focus(window, cx);
            window.render_frame(cx);
            press("space", window, cx);
            assert_eq!((spaces.get(), clicks.get()), (1, 1));
        })
        .expect("the window is open");
    }

    #[gpui_kit::test]
    fn enter_on_a_nested_control_clicks_it_and_does_not_open_the_stop(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (outer, inner) = cx.update(|cx| (stop_handle(cx), stop_handle(cx)));
        let (opens, clicks) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let view = cx.add_window({
            let (outer, inner) = (outer.clone(), inner.clone());
            let (opens, clicks) = (opens.clone(), clicks.clone());
            move |window, cx| {
                let fixture = cx.new(|_| Fixture {
                    outer,
                    inner,
                    opens,
                    clicks,
                });
                Root::new(fixture, window, cx)
            }
        });
        cx.update_window(view.into(), |_, window, cx| {
            window.render_frame(cx);
            inner.focus(window, cx);
            window.render_frame(cx);
            press_enter(window, cx);
            assert_eq!((opens.get(), clicks.get()), (0, 1));
            outer.focus(window, cx);
            window.render_frame(cx);
            press_enter(window, cx);
            assert_eq!(opens.get(), 1);
        })
        .expect("the window is open");
    }
}
