//! Smooth scrolling. GPUI turns a wheel notch into `line_height * delta` and applies it at once,
//! so the view teleports; here the drawn offset glides toward where the wheel has put it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Element, ElementId, EntityId, FocusHandle, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, ParentElement as _, Pixels, ScrollDelta,
    ScrollHandle, ScrollWheelEvent, SharedString, Styled as _, UniformListScrollHandle, Window,
    div, point, px,
};

use crate::motion;

/// How long the view takes to catch up with the wheel. Long enough to read as motion, short
/// enough that the list still feels bolted to the pointer.
pub const GLIDE: Duration = Duration::from_millis(140);

/// How close the drawn offset has to be to the target before a row is allowed to settle on a tile;
/// the drawn offset is on a device pixel, so up to half of one off the target is at rest.
const SETTLED: Pixels = px(0.5);

thread_local! {
    static PRECISE: Cell<bool> = const { Cell::new(false) };
    static WHEEL_SEQ: Cell<u64> = const { Cell::new(0) };
}

pub fn saw_wheel(event: &ScrollWheelEvent) {
    PRECISE.set(matches!(event.delta, ScrollDelta::Pixels(_)));
    WHEEL_SEQ.set(WHEEL_SEQ.get().wrapping_add(1));
}

fn follow(id: ElementId, target: Pixels, window: &mut Window, cx: &mut App) -> Pixels {
    match PRECISE.get() {
        true => motion::snap(id, target, window, cx),
        false => motion::length(id, target, GLIDE, window, cx),
    }
}

/// Overlays a vertical scrollbar for `handle` on the right edge of its `relative()` parent.
pub fn bar<H: gpui_kit::component::scroll::ScrollbarHandle + Clone + 'static>(
    id: impl Into<ElementId>,
    handle: &H,
) -> AnyElement {
    bar_with_right(id, handle, px(0.))
}

/// Overlays a vertical scrollbar shifted by `right` (negative values place it into a parent's right padding gutter).
pub fn bar_with_right<H: gpui_kit::component::scroll::ScrollbarHandle + Clone + 'static>(
    id: impl Into<ElementId>,
    handle: &H,
    right: Pixels,
) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .right(right)
        .child(
            gpui_kit::component::scroll::Scrollbar::vertical(handle)
                .id(id)
                .mode(gpui_kit::component::scroll::ScrollbarMode::Scrolling)
                .viewport_from_layout()
                .styles(|styles| {
                    styles
                        .track(|style| style.bg(gpui_kit::transparent_black()))
                        .track_hover(|style| style.bg(gpui_kit::transparent_black()))
                        .track_active(|style| style.bg(gpui_kit::transparent_black()))
                }),
        )
        .into_any_element()
}

/// Wraps a full-size scrollable view in a `relative()` frame with a vertical scrollbar overlay.
pub fn with_bar<H: gpui_kit::component::scroll::ScrollbarHandle + Clone + 'static>(
    id: impl Into<ElementId>,
    handle: &H,
    content: impl gpui_kit::IntoElement,
) -> gpui_kit::Div {
    div()
        .relative()
        .size_full()
        .child(content)
        .child(bar(id, handle))
}

/// Where the wheel has put this scroller, and what was last drawn for it.
#[derive(Default, Clone, Copy)]
struct Glide {
    target: Pixels,
    drawn: Pixels,
    wheel_seq: u64,
    started: bool,
}

/// Whether scrollers glide: not with motion off, and not on a touch screen, where the finger is the
/// motion and a glide would leave the page trailing behind it.
fn glides(cx: &App) -> bool {
    motion::span(GLIDE, cx).is_some() && !theme::mobile::is_touch(cx)
}

/// Glides `handle` toward wherever the wheel left it. Call it from the render that draws the
/// scroller, before the element is built.
///
/// GPUI owns the wheel: its handler adds the delta straight to the offset and there is no
/// cancelling it from a listener. So the offset it writes is read as the *target*, the tween
/// supplies what is actually drawn, and the difference between the two is how much wheel
/// arrived since the last frame.
pub fn smooth(id: impl Into<ElementId>, handle: &ScrollHandle, window: &mut Window, cx: &mut App) {
    let id: ElementId = id.into();
    // With motion off, leaving the offset alone is exactly GPUI's own scrolling.
    if !glides(cx) {
        return;
    }
    let state = held(&id, "glide", window, cx);
    let offset = handle.offset();
    let limit = handle.max_offset().y;
    let wheel_seq = WHEEL_SEQ.get();
    let from_wheel = wheel_seq != state.1.wheel_seq;

    let (mut target, snap) = match (state.1.started, from_wheel, offset.y != state.1.drawn) {
        // A wheel event arrived since the last frame: accumulate its delta on top of the glide target.
        (true, true, _) => (state.1.target + (offset.y - state.1.drawn), false),
        // Offset changed without a wheel event (scrollbar drag or programmatic seek): treat as absolute and snap.
        (true, false, true) => (offset.y, true),
        // No new input: keep gliding toward the existing target.
        (true, false, false) => (state.1.target, false),
        (false, _, _) => (offset.y, false),
    };
    // Offsets run negative going down, and `max_offset` is a magnitude.
    target = target.clamp(-limit, px(0.));

    let drawn = if snap {
        let _ = motion::snap(id, target, window, cx);
        on_pixel(target, window.scale_factor(), limit)
    } else {
        on_pixel(follow(id, target, window, cx), window.scale_factor(), limit)
    };
    handle.set_offset(point(offset.x, drawn));
    record(state, target, drawn, wheel_seq, cx);
}

/// The same glide sideways, settling on a multiple of `step` — a tile and its gap; `px(0.)` never settles.
pub fn smooth_x(
    id: impl Into<ElementId>,
    handle: &ScrollHandle,
    step: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    let id: ElementId = id.into();
    if !glides(cx) {
        return;
    }
    let state = held(&id, "glide-x", window, cx);
    let offset = handle.offset();
    let limit = handle.max_offset().x;

    let mut target = match state.1.started {
        true => state.1.target + (offset.x - state.1.drawn),
        false => offset.x,
    };
    target = target.clamp(-limit, px(0.));
    if step > px(0.) && !PRECISE.get() && (target - state.1.drawn).abs() <= SETTLED {
        target = settle(target, step, limit);
    }

    let drawn = on_pixel(follow(id, target, window, cx), window.scale_factor(), limit);
    handle.set_offset(point(drawn, offset.y));
    let wheel_seq = state.1.wheel_seq;
    record(state, target, drawn, wheel_seq, cx);
}

/// A row a list wants its page scroller to show. The page's glide lives in the page's own element
/// scope, so the list hands the row over and the page's [`smooth_revealing`] re-aims the glide.
#[derive(Clone)]
pub struct Reveal {
    handle: ScrollHandle,
    asked: Rc<Cell<Option<(Pixels, Pixels)>>>,
    covered: Rc<Cell<Pixels>>,
    /// The row now playing, as `ask` takes one, and the list it is in.
    playing: Rc<Cell<Option<(EntityId, Pixels, Pixels)>>>,
}

impl Reveal {
    pub fn new(handle: ScrollHandle) -> Self {
        Self {
            handle,
            asked: Rc::default(),
            covered: Rc::default(),
            playing: Rc::default(),
        }
    }

    pub fn handle(&self) -> &ScrollHandle {
        &self.handle
    }

    /// How much of the page's top a bar drawn over it hides; no row is brought into view under it.
    pub fn cover(&self, height: Pixels) {
        self.covered.set(height);
    }

    /// The page's offset now, which a list records beside where it painted its rows.
    pub fn offset(&self) -> Pixels {
        self.handle.offset().y
    }

    /// Show a row `height` tall whose window top, with the page at offset zero, is `rest`.
    pub fn ask(&self, rest: Pixels, height: Pixels) {
        self.asked.set(Some((rest, height)));
    }

    /// Where `list` has the row now playing, or that it has none; the page marks it on its scrollbar.
    pub fn mark(&self, list: EntityId, row: Option<(Pixels, Pixels)>, window: &Window) {
        let held = self.playing.get();
        let next = match row {
            Some((rest, height)) => Some((list, rest, height)),
            None => held.filter(|(by, _, _)| *by != list),
        };
        if next != held {
            self.playing.set(next);
            window.on_next_frame(|window, _| window.refresh());
        }
    }

    /// Forget the row now playing, for a page that replaces its lists.
    pub fn unmark(&self) {
        self.playing.set(None);
    }

    /// How far down the whole page the playing row's middle is, from 0 to 1, when the page scrolls at all.
    pub fn playing_at(&self) -> Option<f32> {
        let (_, rest, height) = self.playing.get()?;
        let (viewport, room) = (self.handle.bounds(), self.handle.max_offset().y);
        (room > px(0.))
            .then(|| (rest + height / 2. - viewport.top()) / (viewport.size.height + room))
    }

    /// Scroll the playing row to the middle of the page.
    pub fn show_playing(&self) {
        let Some((_, rest, height)) = self.playing.get() else {
            return;
        };
        let (offset, viewport) = (self.handle.offset(), self.handle.bounds());
        let y = viewport.center().y - (rest + height / 2.);
        let y = y.clamp(-self.handle.max_offset().y, px(0.));
        self.handle.set_offset(point(offset.x, y));
    }
}

/// [`smooth`], first bringing into view the row a list asked for since the last frame.
pub fn smooth_revealing(
    id: impl Into<ElementId>,
    reveal: &Reveal,
    window: &mut Window,
    cx: &mut App,
) {
    let id: ElementId = id.into();
    let handle = &reveal.handle;
    if let Some((rest, height)) = reveal.asked.take() {
        let viewport = handle.bounds();
        // Room for the row's focus outline, which a flush edge would clip.
        let top = viewport.top() + reveal.covered.get();
        let view = (top + px(4.), viewport.bottom() - px(4.));
        let offset = handle.offset();
        let (target, drawn) = match motion::span(GLIDE, cx) {
            Some(_) => match held(&id, "glide", window, cx).1 {
                glide if glide.started => (glide.target, glide.drawn),
                _ => (offset.y, offset.y),
            },
            None => (offset.y, offset.y),
        };
        if let Some(y) = aim(target, drawn, offset.y, view, rest + drawn, height) {
            handle.set_offset(point(offset.x, y));
        }
    }
    smooth(id, handle, window, cx);
}

/// The offset to write so [`smooth`] lands where a row starting at `top` (as drawn at `drawn`)
/// is in `view`. [`smooth`] reads `offset - drawn` as fresh wheel on top of `target`.
fn aim(
    target: Pixels,
    drawn: Pixels,
    offset: Pixels,
    (view_top, view_bottom): (Pixels, Pixels),
    top: Pixels,
    height: Pixels,
) -> Option<Pixels> {
    let heading = target + (offset - drawn);
    let landed = top + (heading - drawn);
    let wanted = if landed < view_top {
        heading + (view_top - landed)
    } else if landed + height > view_bottom {
        heading - (landed + height - view_bottom)
    } else {
        return None;
    };
    Some(drawn + (wanted - target))
}

/// Move a horizontal scroller by `by`; [`smooth_x`] reads the new offset as target, so an arrow glides too.
pub fn nudge_x(handle: &ScrollHandle, by: Pixels) {
    let offset = handle.offset();
    let x = (offset.x - by).clamp(-handle.max_offset().x, px(0.));
    handle.set_offset(point(x, offset.y));
}

/// How much room a horizontal scroller has left, either way: what the edge fades and arrows read.
pub fn room_x(handle: &ScrollHandle) -> (bool, bool) {
    let offset = handle.offset().x;
    let limit = handle.max_offset().x;
    (offset < px(-1.), offset > px(1.) - limit)
}

/// The tile edge nearest `offset`, keeping the far end reachable when it is not a whole step away.
fn settle(offset: Pixels, step: Pixels, limit: Pixels) -> Pixels {
    let (step, limit) = (step.as_f32(), limit.as_f32());
    if offset <= px(step * 0.5 - limit) {
        return px(-limit);
    }
    px(-((-offset.as_f32() / step).round() * step)).clamp(px(-limit), px(0.))
}

/// `offset` on the nearest device pixel, inside the scroller's ends. Text and covers drawn at a
/// fraction of a pixel are resampled each frame, which reads as shimmer while a glide runs. The
/// target keeps the fraction, so a run of small touchpad deltas still adds up.
fn on_pixel(offset: Pixels, scale: f32, limit: Pixels) -> Pixels {
    let scale = if scale > 0. { scale } else { 1. };
    px((offset.as_f32() * scale).round() / scale).clamp(-limit, px(0.))
}

/// The glide this scroller left behind last frame, keyed off the element's own id.
fn held(
    id: &ElementId,
    axis: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> (gpui_kit::Entity<Glide>, Glide) {
    let key = ElementId::NamedChild(
        std::sync::Arc::new(id.clone()),
        SharedString::new_static(axis),
    );
    let state = window.use_keyed_state(key, cx, |_, _| Glide::default());
    let held = *state.read(cx);
    (state, held)
}

/// Remember what this frame drew, so the next one can tell wheel from tween.
fn record(
    state: (gpui_kit::Entity<Glide>, Glide),
    target: Pixels,
    drawn: Pixels,
    wheel_seq: u64,
    cx: &mut App,
) {
    let (entity, held) = state;
    if held.target == target && held.drawn == drawn && held.wheel_seq == wheel_seq && held.started {
        return;
    }
    entity.update(cx, |glide, _| {
        glide.target = target;
        glide.drawn = drawn;
        glide.wheel_seq = wheel_seq;
        glide.started = true;
    });
}

/// The same for a `uniform_list`, which keeps an ordinary handle underneath.
pub fn smooth_list(
    id: impl Into<ElementId>,
    handle: &UniformListScrollHandle,
    window: &mut Window,
    cx: &mut App,
) {
    let base = handle.0.borrow().base_handle.clone();
    smooth(id, &base, window, cx);
}

/// How far past the screen's edges, in screens, a section is still built: enough lead for a fling's
/// next frames, little enough that a frame lays out about the screen it shows.
const REACH: f32 = 0.25;

#[derive(Clone, Copy)]
struct Measured {
    bounds: Bounds<Pixels>,
    // Width when last built, so a container resize re-measures wrapped heights.
    built_width: Pixels,
}

fn is_offscreen(entry: Measured, viewport_height: Pixels) -> bool {
    let same_width = (entry.bounds.size.width - entry.built_width).abs() < px(1.);
    same_width
        && (entry.bounds.bottom() < -viewport_height * REACH
            || entry.bounds.top() > viewport_height * (1. + REACH))
}

/// The shortest scroll that shows `section` in `view`, or fills the view with it when it is the taller.
fn into_view(section: Bounds<Pixels>, view: Bounds<Pixels>) -> Pixels {
    let above = view.top() - section.top();
    let below = section.bottom() - view.bottom();
    match (above > px(0.), below > px(0.)) {
        (true, false) => above.min(-below),
        (false, true) => -below.min(-above),
        _ => px(0.),
    }
}

/// A built section that can say whether focus is inside it; `track_focus` would also take its clicks.
struct FocusScope {
    focus: FocusHandle,
    child: AnyElement,
}

impl IntoElement for FocusScope {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for FocusScope {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.set_focus_handle(&self.focus, cx);
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

/// A long page's sections: one farther than [`REACH`] off screen, and neither holding focus nor next to it, is an empty box of the size it last had.
#[derive(Clone)]
pub struct Windowed {
    page: ScrollHandle,
    sections: Rc<RefCell<HashMap<SharedString, (FocusHandle, Measured)>>>,
    /// The section focus went into last, which is brought into view once rather than held there.
    entered: Rc<RefCell<Option<SharedString>>>,
}

impl Windowed {
    /// For sections that `page` scrolls.
    pub fn new(page: ScrollHandle) -> Self {
        Self {
            page,
            sections: Rc::default(),
            entered: Rc::default(),
        }
    }

    /// Drop cached heights when section contents or layout rules change.
    pub fn clear(&self) {
        self.sections.borrow_mut().clear();
    }

    /// Drop one section's cached height when its contents change.
    pub fn invalidate(&self, key: &str) {
        self.sections.borrow_mut().remove(key);
    }

    /// Whether focus is in the section right above or below `section`.
    fn beside_focus(&self, section: Bounds<Pixels>, window: &Window, cx: &App) -> bool {
        let sections = self.sections.borrow();
        let mut held = sections.values();
        let Some((_, held)) = held.find(|(focus, _)| focus.contains_focused(window, cx)) else {
            return false;
        };
        let (upper, lower) = match section.top() < held.bounds.top() {
            true => (section, held.bounds),
            false => (held.bounds, section),
        };
        !sections
            .values()
            .any(|(_, at)| at.bounds.top() > upper.top() && at.bounds.top() < lower.top())
    }

    /// `build`'s section under `key`, or its stand-in while it is out of reach.
    pub fn section<T: 'static>(
        &self,
        key: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<T>,
        build: impl FnOnce(&mut Window, &mut Context<T>) -> AnyElement,
    ) -> AnyElement {
        let key = key.into();
        let height = window.viewport_size().height;
        let (focus, measured) = match self.sections.borrow().get(&key).cloned() {
            Some((focus, measured)) => (focus, Some(measured)),
            None => (cx.focus_handle(), None),
        };
        let focused = focus.contains_focused(window, cx);
        let entered = focused && self.entered.replace(Some(key.clone())).as_ref() != Some(&key);
        // Focus alone does not scroll, so a section Tab enters is brought into view.
        let revealed = (entered && window.last_input_was_keyboard()).then(|| self.page.clone());
        // A section's focus handles live in its element state, which goes when it is not built.
        // Tab walks only what is built, so the sections beside the focused one are its next stops.
        let placeholder = measured.filter(|entry| {
            is_offscreen(*entry, height) && !focused && !self.beside_focus(entry.bounds, window, cx)
        });
        let content = placeholder.is_none().then(|| FocusScope {
            focus: focus.clone(),
            child: build(window, cx),
        });
        let drawn = self.sections.clone();
        div()
            .w_full()
            .flex_shrink_0()
            // First, because after in-flow content the probe would be placed below it.
            .on_prepaint(move |bounds, window, _| {
                let built_width = placeholder.map_or(bounds.size.width, |entry| entry.built_width);
                let entry = Measured {
                    bounds,
                    built_width,
                };
                // A jump can land on a stand-in, and nothing else may ask for another frame.
                if placeholder.is_some() && !is_offscreen(entry, height) {
                    window.request_animation_frame();
                }
                if let Some(page) = revealed {
                    let offset = page.offset();
                    page.set_offset(point(offset.x, offset.y + into_view(bounds, page.bounds())));
                    window.request_animation_frame();
                }
                drawn.borrow_mut().insert(key, (focus, entry));
            })
            .when_some(placeholder, |section, entry| {
                section.h(entry.bounds.size.height)
            })
            .children(content)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::AppContext as _;

    #[test]
    fn a_reveal_mid_glide_aims_the_glide_instead_of_adding_to_it() {
        let view = (px(100.), px(500.));
        // Resting: the row 20 below the viewport moves the page by exactly that.
        assert_eq!(
            aim(px(0.), px(0.), px(0.), view, px(480.), px(40.)),
            Some(px(-20.))
        );
        assert_eq!(aim(px(0.), px(0.), px(0.), view, px(200.), px(40.)), None);
        // Drawn at -100 but heading to -500: the glide is re-aimed to end with the row at the bottom.
        let written = aim(px(-500.), px(-100.), px(-100.), view, px(1000.), px(40.));
        assert_eq!(written, Some(px(-240.)));
        // What `smooth` then makes of it: the old target plus the new wheel.
        assert_eq!(px(-500.) + (px(-240.) - px(-100.)), px(-640.));
        // A row that lands in view once the glide ends needs nothing.
        assert_eq!(
            aim(px(-500.), px(-100.), px(-100.), view, px(660.), px(40.)),
            None
        );
    }

    #[test]
    fn a_drawn_offset_lands_on_a_device_pixel() {
        assert_eq!(on_pixel(px(-10.3), 1., px(100.)), px(-10.));
        assert_eq!(on_pixel(px(-10.3), 2., px(100.)), px(-10.5));
        assert_eq!(on_pixel(px(-10.2), 1.5, px(100.)), px(-10.));
        // Never past either end, even when the end itself sits between pixels.
        assert_eq!(on_pixel(px(-99.9), 1., px(99.6)), px(-99.6));
        assert_eq!(on_pixel(px(0.2), 1., px(100.)), px(0.));
    }

    #[test]
    fn a_row_settles_on_the_nearest_tile() {
        assert_eq!(settle(px(-220.), px(200.), px(1000.)), px(-200.));
        assert_eq!(settle(px(-120.), px(200.), px(1000.)), px(-200.));
        assert_eq!(settle(px(-80.), px(200.), px(1000.)), px(0.));
    }

    #[test]
    fn the_last_tile_stays_reachable() {
        // The end is 50px past the last whole step, which rounding would otherwise refuse to show.
        assert_eq!(settle(px(-1050.), px(200.), px(1050.)), px(-1050.));
    }

    #[test]
    fn a_row_never_settles_past_its_own_ends() {
        assert_eq!(settle(px(0.), px(200.), px(1000.)), px(0.));
        assert_eq!(settle(px(-1000.), px(200.), px(1000.)), px(-1000.));
    }

    #[test]
    fn offscreen_section_rebuilds_when_container_width_changes() {
        let offscreen = Measured {
            bounds: Bounds::new(point(px(0.), px(1500.)), gpui_kit::size(px(800.), px(300.))),
            built_width: px(800.),
        };
        assert!(is_offscreen(offscreen, px(900.)));

        let resized = Measured {
            bounds: Bounds::new(point(px(0.), px(1500.)), gpui_kit::size(px(600.), px(300.))),
            built_width: px(800.),
        };
        assert!(!is_offscreen(resized, px(900.)));

        let near_edge = Measured {
            bounds: Bounds::new(point(px(0.), px(1000.)), gpui_kit::size(px(800.), px(300.))),
            built_width: px(800.),
        };
        assert!(!is_offscreen(near_edge, px(900.)));
    }

    /// Sections of the given heights in screens, each a tab stop.
    struct Page {
        windowed: Windowed,
        scroll: ScrollHandle,
        stops: Vec<FocusHandle>,
        screens: Vec<f32>,
        built: Vec<usize>,
    }

    impl gpui_kit::Render for Page {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            use gpui_kit::{InteractiveElement as _, StatefulInteractiveElement as _};
            let screen = window.viewport_size().height;
            self.built.clear();
            let windowed = self.windowed.clone();
            let mut sections = Vec::new();
            for (index, screens) in self.screens.clone().into_iter().enumerate() {
                let key = format!("section-{index}");
                sections.push(windowed.section(key, window, cx, |_, _| {
                    self.built.push(index);
                    div()
                        .h(screen * screens)
                        .track_focus(&self.stops[index])
                        .into_any_element()
                }));
            }
            div()
                .id("page")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .flex()
                .flex_col()
                .children(sections)
        }
    }

    impl Page {
        fn new(screens: &[f32], cx: &mut App) -> Self {
            let scroll = ScrollHandle::new();
            Self {
                windowed: Windowed::new(scroll.clone()),
                scroll,
                stops: screens
                    .iter()
                    .map(|_| crate::focus::stop_handle(cx))
                    .collect(),
                screens: screens.to_vec(),
                built: Vec::new(),
            }
        }
    }

    fn page(screens: &[f32], cx: &mut gpui_kit::TestAppContext) -> gpui_kit::WindowHandle<Page> {
        cx.add_window(|_, cx| Page::new(screens, cx))
    }

    /// Draws the next frame with the page scrolled `screens` down: what it built, and the frames it then asked for.
    fn frame(
        page: gpui_kit::WindowHandle<Page>,
        screens: f32,
        cx: &mut gpui_kit::TestAppContext,
    ) -> (Vec<usize>, usize) {
        cx.update_window(page.into(), |root, window, cx| {
            let view = root.downcast::<Page>().expect("the page is the root");
            let offset = -window.viewport_size().height * screens;
            view.read(cx).scroll.set_offset(point(px(0.), offset));
            window.draw(cx).clear(cx);
            (view.read(cx).built.clone(), window.simulate_next_frame(cx))
        })
        .expect("the window is open")
    }

    #[gpui_kit::test]
    fn a_tall_section_on_screen_is_built_every_frame(cx: &mut gpui_kit::TestAppContext) {
        let page = page(&[0.5, 0.25, 1.5, 0.5, 0.5], cx);
        frame(page, 0., cx);
        for _ in 0..4 {
            assert_eq!(frame(page, 0., cx), (vec![0, 1, 2], 0));
        }
    }

    #[gpui_kit::test]
    fn a_jump_onto_stand_ins_asks_for_the_frame_that_builds_them(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let page = page(&[1.; 10], cx);
        frame(page, 0., cx);
        assert_eq!(frame(page, 0., cx), (vec![0, 1], 0));
        let (_, asked) = frame(page, 6., cx);
        assert!(asked > 0);
        assert_eq!(frame(page, 6., cx), (vec![5, 6, 7], 0));
        assert_eq!(frame(page, 6., cx), (vec![5, 6, 7], 0));
    }

    #[gpui_kit::test]
    fn a_section_holding_focus_stays_built_off_screen(cx: &mut gpui_kit::TestAppContext) {
        let page = page(&[1.; 10], cx);
        frame(page, 0., cx);
        cx.update_window(page.into(), |root, window, cx| {
            let view = root.downcast::<Page>().expect("the page is the root");
            view.read(cx).stops[0].clone().focus(window, cx);
        })
        .expect("the window is open");
        frame(page, 0., cx);
        frame(page, 6., cx);
        assert_eq!(frame(page, 6., cx), (vec![0, 1, 5, 6, 7], 0));
        cx.update_window(page.into(), |_, window, cx| window.blur(cx))
            .expect("the window is open");
        frame(page, 6., cx);
        assert_eq!(frame(page, 6., cx), (vec![5, 6, 7], 0));
    }

    /// Presses `key`, then checks that `section` holds focus and is in view.
    fn press(
        key: &str,
        section: usize,
        page: &gpui_kit::Entity<Page>,
        cx: &mut gpui_kit::VisualTestContext,
    ) {
        cx.simulate_keystrokes(key);
        for _ in 0..3 {
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
        cx.update(|window, cx| {
            let page = page.read(cx);
            assert!(page.stops[section].is_focused(window), "{key} {section}");
            let sections = page.windowed.sections.borrow();
            let bounds = sections[&*format!("section-{section}")].1.bounds;
            assert_eq!(into_view(bounds, page.scroll.bounds()), px(0.), "{section}");
        });
    }

    #[gpui_kit::test]
    fn tab_walks_every_section_and_brings_each_into_view(cx: &mut gpui_kit::TestAppContext) {
        cx.update(gpui_kit::init);
        let screens = [0.75, 0.75, 3., 0.75, 0.75, 3., 3., 0.75];
        let page = cx.update(|cx| cx.new(|cx| Page::new(&screens, cx)));
        let view = page.clone();
        let root = cx.add_window(|window, cx| gpui_kit::component::Root::new(view, window, cx));
        let mut cx = gpui_kit::VisualTestContext::from_window(root.into(), cx);
        cx.simulate_click(point(px(10.), px(10.)), Default::default());
        for section in 1..8 {
            press("tab", section, &page, &mut cx);
        }
        for section in (0..7).rev() {
            press("shift-tab", section, &page, &mut cx);
        }
    }

    #[test]
    fn a_section_is_scrolled_no_further_than_it_takes() {
        let across = |top: f32, height: f32| {
            Bounds::new(point(px(0.), px(top)), gpui_kit::size(px(10.), px(height)))
        };
        let view = across(100., 400.);
        assert_eq!(into_view(across(150., 200.), view), px(0.));
        assert_eq!(into_view(across(40., 200.), view), px(60.));
        assert_eq!(into_view(across(450., 200.), view), px(-150.));
        // Taller than the view: only as far as fills it, and not at all once it does.
        assert_eq!(into_view(across(450., 900.), view), px(-350.));
        assert_eq!(into_view(across(50., 900.), view), px(0.));
    }
}
