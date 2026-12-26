//! Smooth scrolling. GPUI turns a wheel notch into `line_height * delta` and applies it at once,
//! so the view teleports; here the drawn offset glides toward where the wheel has put it.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::ElementExt as _;
use gpui_kit::base::motion::{Transition, transition};
use gpui_kit::{
    AnyElement, App, Bounds, ElementId, IntoElement as _, ParentElement as _, Pixels, ScrollDelta,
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
        true => transition(id, target, Transition::new(Duration::ZERO), window, cx),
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
        let _ = transition(id, target, Transition::new(Duration::ZERO), window, cx);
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
    record(state, target, drawn, WHEEL_SEQ.get(), cx);
}

/// A row a list wants its page scroller to show. The page's glide lives in the page's own element
/// scope, so the list hands the row over and the page's [`smooth_revealing`] re-aims the glide.
#[derive(Clone)]
pub struct Reveal {
    handle: ScrollHandle,
    asked: Rc<Cell<Option<(Pixels, Pixels)>>>,
}

impl Reveal {
    pub fn new(handle: ScrollHandle) -> Self {
        Self {
            handle,
            asked: Rc::default(),
        }
    }

    /// The page's offset now, which a list records beside where it painted its rows.
    pub fn offset(&self) -> Pixels {
        self.handle.offset().y
    }

    /// Show a row `height` tall whose window top, with the page at offset zero, is `rest`.
    pub fn ask(&self, rest: Pixels, height: Pixels) {
        self.asked.set(Some((rest, height)));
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
        let view = (viewport.top() + px(4.), viewport.bottom() - px(4.));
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
    let key = ElementId::Name(format!("{id:?}-{axis}").into());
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

/// Whether `bounds` sits farther than [`REACH`] screens past the viewport.
fn out_of_reach(bounds: Bounds<Pixels>, height: Pixels) -> bool {
    bounds.bottom() < -height * REACH || bounds.top() > height * (1. + REACH)
}

/// A long page's sections, each built only near the viewport: one farther than [`REACH`] away
/// stands in as an empty box of the size it last had, so a scroll lays out what can be seen
/// rather than everything the page has loaded.
#[derive(Clone, Default)]
pub struct Windowed {
    bounds: Rc<RefCell<HashMap<SharedString, Bounds<Pixels>>>>,
    wakeup: Rc<Cell<bool>>,
}

impl Windowed {
    /// `build`'s section under `key`, or its stand-in while it is out of reach.
    pub fn section(
        &self,
        key: impl Into<SharedString>,
        window: &Window,
        build: impl FnOnce() -> AnyElement,
    ) -> AnyElement {
        let key = key.into();
        let height = window.viewport_size().height;
        let owner = window.current_view();
        self.section_at(key, height, owner, build)
    }

    /// Like [`Self::section`], handing `&mut Window` to `build` when the section is near the viewport.
    pub fn section_in(
        &self,
        key: impl Into<SharedString>,
        window: &mut Window,
        build: impl FnOnce(&mut Window) -> AnyElement,
    ) -> AnyElement {
        let key = key.into();
        let height = window.viewport_size().height;
        let owner = window.current_view();
        self.section_at(key, height, owner, || build(window))
    }

    fn section_at(
        &self,
        key: SharedString,
        height: Pixels,
        owner: gpui_kit::EntityId,
        build: impl FnOnce() -> AnyElement,
    ) -> AnyElement {
        let last = self.bounds.borrow().get(&key).copied();
        let culled = last.is_some_and(|bounds| out_of_reach(bounds, height));
        let section = match (last, culled) {
            (Some(bounds), true) => div().w_full().flex_shrink_0().h(bounds.size.height),
            _ => div().w_full().flex_shrink_0().child(build()),
        };
        let drawn = self.bounds.clone();
        let wakeup = self.wakeup.clone();
        section
            .on_prepaint(move |bounds, window, _| {
                drawn.borrow_mut().insert(key, bounds);
                // When glides are off (reduce motion or touch), a scroll step can move a culled
                // placeholder into reach with no follow-up frame; notify the owner once so it paints.
                if culled
                    && !out_of_reach(bounds, window.viewport_size().height)
                    && !wakeup.replace(true)
                {
                    let wakeup = wakeup.clone();
                    window.on_next_frame(move |_, cx| {
                        wakeup.set(false);
                        cx.notify(owner);
                    });
                }
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn windowed_reach_culls_only_far_sections() {
        let viewport = px(1000.);
        let far_above = Bounds::new(point(px(0.), px(-500.)), gpui_kit::size(px(800.), px(200.)));
        let near_above = Bounds::new(point(px(0.), px(-300.)), gpui_kit::size(px(800.), px(200.)));
        let inside = Bounds::new(point(px(0.), px(200.)), gpui_kit::size(px(800.), px(300.)));
        let far_below = Bounds::new(point(px(0.), px(1300.)), gpui_kit::size(px(800.), px(200.)));
        assert!(out_of_reach(far_above, viewport));
        assert!(!out_of_reach(near_above, viewport));
        assert!(!out_of_reach(inside, viewport));
        assert!(out_of_reach(far_below, viewport));
    }
}
