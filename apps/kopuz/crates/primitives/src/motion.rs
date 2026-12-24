//! Kopuz's transitions in GPUI terms; every one asks [`next_frame`] for its frames, which holds the cap.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::base::animation::Lerp;
use gpui_kit::base::motion::Easing;
use gpui_kit::{
    Animation, AnyElement, App, ElementId, EntityId, Hsla, IntoElement, Pixels, RenderOnce, Rgba,
    Styled, Window, WindowId, pulsating_between,
};

/// Tailwind's bare `transition-*`, which is what most Kopuz hovers carry.
pub const FAST: Duration = Duration::from_millis(150);
/// `duration-200`.
pub const MEDIUM: Duration = Duration::from_millis(200);
/// `duration-300`, the carousels and the larger reveals.
pub const SLOW: Duration = Duration::from_millis(300);

/// Minimum frame interval for continuous animations under the active frame cap and battery saver.
pub fn frame_interval(window: &Window, cx: &App) -> Option<Duration> {
    let iface = &store::layout(cx).interface;
    if iface.battery_saver && !window.is_window_active() {
        return Some(Duration::from_millis(250));
    }
    iface.frame_cap.interval()
}

/// When a view's next capped frame is due, and whether one is already on its way.
struct Pace {
    due: Instant,
    waiting: bool,
}

thread_local! {
    static PACES: RefCell<HashMap<(WindowId, EntityId), Pace>> = RefCell::default();
}

/// The frame after the one due at `last`: on the beat, so a late frame does not push back every later one.
fn next_due(last: Instant, now: Instant, interval: Duration) -> Instant {
    let due = last + interval;
    match due + interval < now {
        true => now,
        false => due,
    }
}

/// Draw the current view again for its animation, as soon as the frame cap and the battery saver let it.
pub fn next_frame(window: &Window, cx: &App) {
    let Some(interval) = frame_interval(window, cx) else {
        window.request_animation_frame();
        return;
    };
    let view = window.current_view();
    let key = (window.window_handle().window_id(), view);
    let now = cx.background_executor().now();
    let wait = PACES.with_borrow_mut(|paces| {
        paces.retain(|_, pace| pace.waiting || pace.due + interval * 2 > now);
        let pace = paces.entry(key).or_insert(Pace {
            due: now,
            waiting: false,
        });
        if pace.waiting {
            return None;
        }
        pace.waiting = true;
        pace.due = next_due(pace.due, now, interval);
        Some(pace.due.saturating_duration_since(now))
    });
    let Some(wait) = wait else {
        return;
    };
    window
        .spawn(cx, async move |cx| {
            cx.background_executor().timer(wait).await;
            PACES.with_borrow_mut(|paces| {
                if let Some(pace) = paces.get_mut(&key) {
                    pace.waiting = false;
                }
            });
            let _ = cx.update(|_, cx| cx.notify(view));
        })
        .detach();
}

/// Whether continuous idle animations (animated wallpaper) should pause to save power.
pub fn is_idle_throttled(window: &Window, cx: &App) -> bool {
    let iface = &store::layout(cx).interface;
    iface.battery_saver
        && (!window.is_window_active() || !store::PlayerModel::global(cx).read(cx).is_playing())
}

/// How long a tween may take once the motion preference has had its say; `None` means snap.
pub fn span(duration: Duration, cx: &App) -> Option<Duration> {
    let layout = store::layout(cx);
    if layout.interface.battery_saver && !store::PlayerModel::global(cx).read(cx).is_playing() {
        return None;
    }
    scaled(duration, false, layout.motion.scale())
}

/// A colour on its way to `target`: `transition-colors` for one property.
///
/// `id` must be stable and unique within the element, since it keys the channel.
pub fn color(id: impl Into<ElementId>, target: Hsla, window: &mut Window, cx: &mut App) -> Hsla {
    color_over(id, target, FAST, window, cx)
}

/// The same over `duration`, for a `duration-300` hover or a slower fade.
pub fn color_over(
    id: impl Into<ElementId>,
    target: Hsla,
    duration: Duration,
    window: &mut Window,
    cx: &mut App,
) -> Hsla {
    let Some(duration) = span(duration, cx) else {
        return target;
    };
    let mixed = tween(
        id.into(),
        Mixed(target.into()),
        duration,
        Easing::EaseInOut,
        window,
        cx,
    );
    mixed.0.into()
}

/// A value on its way to `target`, and where and when it set out.
#[derive(Clone)]
struct Tween<T> {
    from: T,
    target: T,
    since: Instant,
    duration: Duration,
    /// The share of a full run left to cover, so turning back mid-way takes only as long as it took to get there.
    share: f32,
}

/// `target` eased into from wherever the value stood when it changed; gpui-base's `transition`, but paced by [`next_frame`].
fn tween<T: Lerp + PartialEq + 'static>(
    id: ElementId,
    target: T,
    duration: Duration,
    easing: Easing,
    window: &mut Window,
    cx: &mut App,
) -> T {
    let now = cx.background_executor().now();
    let resting = |target: T| Tween {
        from: target.clone(),
        target,
        since: now,
        duration,
        share: 1.,
    };
    let state = window.use_keyed_state(id, cx, |_, _| resting(target.clone()));
    let held = state.read(cx).clone();
    if cx.reduce_motion() || duration.is_zero() {
        if held.from != target || held.target != target {
            state.update(cx, |state, _| *state = resting(target.clone()));
        }
        return target;
    }

    let linear = match held.duration.is_zero() {
        true => 1.,
        false => (now.saturating_duration_since(held.since).as_secs_f32()
            / held.duration.as_secs_f32())
        .min(1.),
    };
    let eased = easing.sample(linear);
    let value = held.from.lerp(&held.target, eased);
    if held.target != target {
        let share = match target == held.from {
            true => (eased * held.share + (1. - held.share)).clamp(0., 1.),
            false => 1.,
        };
        state.update(cx, |state, _| {
            *state = Tween {
                from: value.clone(),
                target,
                since: now,
                duration: duration.mul_f32(share),
                share,
            }
        });
        next_frame(window, cx);
    } else if linear < 1. && held.from != held.target {
        next_frame(window, cx);
    }
    value
}

/// `target` at once, keeping the channel current for a later tween from it.
pub fn snap(id: impl Into<ElementId>, target: Pixels, window: &mut Window, cx: &mut App) -> Pixels {
    tween(
        id.into(),
        target,
        Duration::ZERO,
        Easing::Linear,
        window,
        cx,
    )
}

/// A colour eased channel by channel in RGB; gpui's `Hsla` tween lerps hue, so red to orange sweeps the whole wheel.
#[derive(Clone, Copy, PartialEq)]
struct Mixed(Rgba);

impl Lerp for Mixed {
    fn lerp(&self, target: &Self, t: f32) -> Self {
        let at = |from: f32, to: f32| from + (to - from) * t;
        let (from, to) = (self.0, target.0);
        Mixed(Rgba {
            r: at(from.r, to.r),
            g: at(from.g, to.g),
            b: at(from.b, to.b),
            a: at(from.a, to.a),
        })
    }
}

/// The accent `surface` wears, eased over a track change; `base` is what the theme would paint.
pub fn accent(surface: theme::Surface, base: Hsla, window: &mut Window, cx: &mut App) -> Hsla {
    use gpui_kit::component::ActiveTheme as _;
    if theme::worn(cx) && surface.allowed(store::layout(cx).accent) {
        // A zero-length tween snaps, and keeps the channel current for a later per-site one.
        let primary = cx.theme().primary;
        return color_over(
            id("accent", surface.key()),
            primary,
            Duration::ZERO,
            window,
            cx,
        );
    }
    let target = theme::accent_for(surface, window, cx).unwrap_or(base);
    color_over(
        id("accent", surface.key()),
        target,
        theme::ACCENT_TWEEN,
        window,
        cx,
    )
}

/// A length on its way to `target`: the cover zoom a `group-hover:scale-105` reads as.
pub fn length(
    id: impl Into<ElementId>,
    target: Pixels,
    duration: Duration,
    window: &mut Window,
    cx: &mut App,
) -> Pixels {
    let Some(duration) = span(duration, cx) else {
        return target;
    };
    tween(id.into(), target, duration, Easing::EaseOut, window, cx)
}

/// A bare number on its way to `target`, for an opacity or a progress fraction.
pub fn amount(
    id: impl Into<ElementId>,
    target: f32,
    duration: Duration,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    let Some(duration) = span(duration, cx) else {
        return target;
    };
    tween(id.into(), target, duration, Easing::EaseInOut, window, cx)
}

/// A cover's hovered size: `scale-105` over the frame it sits in, clipped by `overflow_hidden`.
pub fn zoom(
    id: impl Into<ElementId>,
    base: Pixels,
    hovered: bool,
    window: &mut Window,
    cx: &mut App,
) -> Pixels {
    zoom_over(id, base, hovered, SLOW, window, cx)
}

/// The same over `duration`, for the covers upstream marks `duration-500`.
pub fn zoom_over(
    id: impl Into<ElementId>,
    base: Pixels,
    hovered: bool,
    duration: Duration,
    window: &mut Window,
    cx: &mut App,
) -> Pixels {
    let target = if hovered { base * 1.05 } else { base };
    length(id, target, duration, window, cx)
}

/// `duration-500`, which several cover zooms upstream use.
pub const SLOWEST: Duration = Duration::from_millis(500);

/// A stable motion id from a prefix and a domain key, which is what every channel wants.
pub fn id(prefix: &str, key: impl std::fmt::Display) -> ElementId {
    ElementId::Name(format!("{prefix}-{key}").into())
}

/// The same for a row of a list, keyed by slot: a `NamedInteger` allocates nothing per frame.
pub fn row_id(prefix: &'static str, index: usize) -> ElementId {
    ElementId::from((prefix, index))
}

/// One of an element's channels, keyed off an id it already holds: a clone, not a `format!`.
pub fn channel(key: &gpui_kit::SharedString, channel: u64) -> ElementId {
    ElementId::NamedInteger(key.clone(), channel)
}

/// The incoming page's rise, and the palette's: far enough to read as arriving, not as sliding.
pub const RISE: Pixels = gpui_kit::px(8.);
/// A popup's drop, as gpui-component's own Select popup takes it.
pub const NUDGE: Pixels = gpui_kit::px(4.);
/// A menu's entrance, a hair quicker than a hover.
pub const MENU: Duration = Duration::from_millis(120);
/// A glyph swapping for another in place, such as play for pause.
pub const GLYPH: Duration = Duration::from_millis(100);

/// The tween length once both reduced-motion settings have had their say; `None` means snap.
pub fn live(duration: Duration, cx: &App) -> Option<Duration> {
    scaled(
        duration,
        cx.reduce_motion(),
        store::layout(cx).motion.scale(),
    )
}

/// `duration` under the two settings: `reduce_animations` snaps, and the layout's motion scales or snaps.
pub fn scaled(duration: Duration, reduce: bool, scale: f32) -> Option<Duration> {
    (!reduce && scale > 0.).then(|| duration.mul_f32(scale))
}

/// One breath of a pulsing dot or badge.
pub const PULSE: Duration = Duration::from_millis(1_100);

/// An element an [`Animation`] plays on, frame by frame through [`next_frame`]; gpui's own wrapper knows no cap.
#[derive(IntoElement)]
pub struct Moving<E: IntoElement + 'static> {
    id: ElementId,
    element: E,
    animation: Animation,
    animator: Box<dyn Fn(E, f32) -> E>,
}

pub trait MotionExt: IntoElement + Sized + 'static {
    /// gpui's `with_animation`, under the frame cap and the battery saver.
    fn with_motion(
        self,
        id: impl Into<ElementId>,
        animation: Animation,
        animator: impl Fn(Self, f32) -> Self + 'static,
    ) -> Moving<Self> {
        Moving {
            id: id.into(),
            element: self,
            animation,
            animator: Box::new(animator),
        }
    }
}

impl<E: IntoElement + 'static> MotionExt for E {}

impl<E: IntoElement + 'static> RenderOnce for Moving<E> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let once = self.animation.oneshot;
        let delta = match cx.reduce_motion() || self.animation.duration.is_zero() {
            true => f32::from(once),
            false => {
                let now = cx.background_executor().now();
                let start = *window.use_keyed_state(self.id, cx, |_, _| now).read(cx);
                let run = now.saturating_duration_since(start).as_secs_f32()
                    / self.animation.duration.as_secs_f32();
                if !once || run < 1. {
                    next_frame(window, cx);
                }
                match once {
                    true => run.min(1.),
                    false => run % 1.,
                }
            }
        };
        (self.animator)(self.element, (self.animation.easing)(delta))
    }
}

/// `element` breathing between 40% and full opacity, or resting at 70% when motion is off.
pub fn pulse<E: IntoElement + Styled + 'static>(
    element: E,
    id: impl Into<ElementId>,
    cx: &App,
) -> AnyElement {
    match live(PULSE, cx) {
        Some(period) => element
            .with_motion(
                id,
                Animation::new(period)
                    .repeat()
                    .with_easing(pulsating_between(0.4, 1.)),
                |element, delta| element.opacity(delta),
            )
            .into_any_element(),
        None => element.opacity(0.7).into_any_element(),
    }
}

/// Ease-out cubic progress `elapsed` into `duration`, settled at 1; a zero duration is already there.
pub fn progress(elapsed: Duration, duration: Duration) -> f32 {
    if duration.is_zero() {
        return 1.;
    }
    let linear = (elapsed.as_secs_f32() / duration.as_secs_f32()).clamp(0., 1.);
    1. - (1. - linear).powi(3)
}

/// A fade between hidden and shown that the owning view keeps, so an unmount and remount does not replay it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fade {
    shown: bool,
    from: f32,
    since: Option<Instant>,
    duration: Duration,
}

impl Default for Fade {
    fn default() -> Self {
        Self::hidden()
    }
}

impl Fade {
    pub const fn hidden() -> Self {
        Self {
            shown: false,
            from: 0.,
            since: None,
            duration: Duration::ZERO,
        }
    }

    pub const fn shown() -> Self {
        Self {
            shown: true,
            from: 1.,
            since: None,
            duration: Duration::ZERO,
        }
    }

    fn target(&self) -> f32 {
        if self.shown { 1. } else { 0. }
    }

    /// Where the fade stands at `now`, from wherever it last turned.
    pub fn value_at(&self, now: Instant) -> f32 {
        match self.since {
            None => self.target(),
            Some(since) => {
                let eased = progress(now.saturating_duration_since(since), self.duration);
                self.from + (self.target() - self.from) * eased
            }
        }
    }

    /// Whether the fade has reached its target by `now`.
    pub fn settled_at(&self, now: Instant) -> bool {
        self.since
            .is_none_or(|since| now.saturating_duration_since(since) >= self.duration)
    }

    /// Head for `shown` from wherever the fade stands, so a reversal mid-way never jumps.
    pub fn turn_at(&mut self, shown: bool, now: Instant, duration: Duration) {
        if shown == self.shown {
            return;
        }
        self.from = self.value_at(now);
        self.shown = shown;
        self.since = Some(now);
        self.duration = duration;
    }

    /// Land on `shown` at once, for a reduced-motion snap.
    pub fn snap(&mut self, shown: bool) {
        *self = if shown { Self::shown() } else { Self::hidden() };
    }

    pub fn is_shown(&self) -> bool {
        self.shown
    }

    /// Whether any of it is on screen yet or still: shown, or fading out.
    pub fn is_visible(&self) -> bool {
        self.shown || self.value_at(Instant::now()) > 0.
    }

    /// Head for `shown` over `duration` and say where the fade stands, asking for frames until it lands.
    pub fn sample(
        &mut self,
        shown: bool,
        duration: Duration,
        window: &mut Window,
        cx: &App,
    ) -> f32 {
        let Some(duration) = live(duration, cx) else {
            self.snap(shown);
            return self.target();
        };
        let now = Instant::now();
        self.turn_at(shown, now, duration);
        if !self.settled_at(now) {
            next_frame(window, cx);
        }
        self.value_at(now)
    }
}

/// Fades in on the frame an element first renders, and again on every remount: keep a [`Fade`] where that is wrong.
pub fn enter(
    id: impl Into<ElementId>,
    duration: Duration,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    let id: ElementId = id.into();
    // Without a tween there is nothing to fade, and the blank first frame would just flicker.
    if span(duration, cx).is_none() {
        return 1.;
    }
    let shown = window.use_keyed_state(
        ElementId::Name(format!("{id:?}-entered").into()),
        cx,
        |_, _| false,
    );
    let entered = *shown.read(cx);
    if !entered {
        shown.update(cx, |shown, cx| {
            *shown = true;
            cx.notify();
        });
    }
    amount(id, if entered { 1. } else { 0. }, duration, window, cx)
}

/// `scale-105`, the square cards.
pub const ZOOM_SM: f32 = 1.05;
/// `scale-110`, the round artist card.
pub const ZOOM_LG: f32 = 1.10;

/// A cover's hovered size at an explicit factor, for the cards that zoom further.
pub fn zoom_by(
    id: impl Into<ElementId>,
    base: Pixels,
    factor: f32,
    hovered: bool,
    duration: Duration,
    window: &mut Window,
    cx: &mut App,
) -> Pixels {
    let target = if hovered { base * factor } else { base };
    length(id, target, duration, window, cx)
}

/// Hover as a value a tween can read; `.hover()` refines a style instead of reporting the state.
pub fn hovered(
    id: impl Into<ElementId>,
    window: &mut Window,
    cx: &mut App,
) -> (bool, gpui_kit::Entity<bool>) {
    let state = window.use_keyed_state(id.into(), cx, |_, _| false);
    let hovered = *state.read(cx);
    (hovered, state)
}

/// The `on_hover` listener that keeps a [`hovered`] flag in step with the pointer.
pub fn track(
    state: gpui_kit::Entity<bool>,
) -> impl Fn(&bool, &mut Window, &mut App) + 'static + use<> {
    move |over, _, cx| {
        let over = *over;
        state.update(cx, |flag, cx| {
            if *flag != over {
                *flag = over;
                cx.notify();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit::component::ActiveTheme as _;
    use gpui_kit::{Context, Render, TestAppContext, div};
    use store::layout::Accent;

    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    struct Probe {
        surface: theme::Surface,
        base: Hsla,
        shown: Rc<Cell<Option<Hsla>>>,
    }

    impl Render for Probe {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.shown
                .set(Some(accent(self.surface, self.base, window, cx)));
            div()
        }
    }

    fn boot(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            i18n::init("en");
            link::init(
                link::Address::Socket("/nonexistent/kopuz.sock".into()),
                false,
                cx,
            )
            .expect("an unconnected link");
            store::init(cx);
            theme::apply_named("default", None, cx);
        });
    }

    fn cyan() -> Hsla {
        gpui_kit::hsla(185. / 360., 0.8, 0.5, 1.)
    }

    fn hex(color: &str) -> Hsla {
        Rgba::try_from(color)
            .expect("a palette colour parses")
            .into()
    }

    fn close(a: Hsla, b: Hsla) -> bool {
        let (a, b): (Rgba, Rgba) = (a.into(), b.into());
        [(a.r, b.r), (a.g, b.g), (a.b, b.b)]
            .iter()
            .all(|(a, b)| (a - b).abs() < 1e-3)
    }

    #[gpui_kit::test]
    fn a_theme_change_keeps_the_worn_accent(cx: &mut TestAppContext) {
        boot(cx);
        cx.update(|cx| {
            cx.set_global(theme::Worn {
                shown: Some(cyan()),
                cover_target: true,
            });
            theme::apply_named("nord", None, cx);
            let nord = theme::palette("nord").expect("nord is built in");
            assert!(close(cx.theme().primary, cyan()));
            assert!(close(cx.theme().background, hex(nord.bg)));
        });
    }

    #[gpui_kit::test]
    fn motion_accent_returns_primary_while_worn(cx: &mut TestAppContext) {
        boot(cx);
        cx.update(|cx| {
            cx.set_global(theme::Worn {
                shown: Some(cyan()),
                cover_target: true,
            });
            theme::apply_named("default", None, cx);
        });
        let base = gpui_kit::hsla(0., 0.8, 0.5, 1.);
        let shown = Rc::new(Cell::new(None));
        let (_, cx) = cx.add_window_view(|_, _| Probe {
            surface: theme::Surface::Chrome,
            base,
            shown: shown.clone(),
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let shown = shown.get().expect("probe rendered");
            assert!(close(shown, cx.theme().primary));
            assert!(close(shown, cyan()));
            assert!(!close(shown, base));
        });
    }

    #[gpui_kit::test]
    fn sheet_only_leaves_chrome_on_the_theme(cx: &mut TestAppContext) {
        boot(cx);
        cx.update(|cx| {
            store::LayoutModel::edit(cx, |layout| layout.accent = Accent::SheetOnly);
            let default = theme::palette("default").expect("default is built in");
            assert!(close(cx.theme().primary, hex(default.accent)));
            assert!(!theme::worn(cx));
        });
        let base = gpui_kit::hsla(0., 0.8, 0.5, 1.);
        let shown = Rc::new(Cell::new(None));
        let (_, cx) = cx.add_window_view(|_, _| Probe {
            surface: theme::Surface::Chrome,
            base,
            shown: shown.clone(),
        });
        cx.run_until_parked();
        assert!(close(shown.get().expect("probe rendered"), base));
    }

    /// Counts its own renders, and animates with `next_frame` for as long as it is shown.
    struct Runner {
        renders: Rc<Cell<usize>>,
    }

    impl Render for Runner {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            div().with_motion("run", Animation::new(MS(700)).repeat(), |el, delta| {
                el.opacity(delta)
            })
        }
    }

    #[gpui_kit::test]
    fn a_looping_animation_draws_no_faster_than_the_cap(cx: &mut TestAppContext) {
        boot(cx);
        cx.update(|cx| {
            store::LayoutModel::edit(cx, |layout| {
                layout.interface.frame_cap = store::layout::FrameCap::Fps30
            })
        });
        let renders = Rc::new(Cell::new(0));
        let (_, cx) = cx.add_window_view(|_, _| Runner {
            renders: renders.clone(),
        });
        cx.run_until_parked();
        // Nothing may wait on the display's own frames, which come at its full rate.
        assert_eq!(cx.update(|window, cx| window.simulate_next_frame(cx)), 0);
        renders.set(0);
        for _ in 0..1000 {
            cx.executor().advance_clock(MS(1));
            cx.run_until_parked();
        }
        assert!((28..=31).contains(&renders.get()), "{}", renders.get());
    }

    #[gpui_kit::test]
    fn the_battery_saver_slows_an_unfocused_window(cx: &mut TestAppContext) {
        boot(cx);
        cx.update(|cx| {
            store::LayoutModel::edit(cx, |layout| layout.interface.battery_saver = true)
        });
        let renders = Rc::new(Cell::new(0));
        let (_, cx) = cx.add_window_view(|_, _| Runner {
            renders: renders.clone(),
        });
        cx.deactivate_window();
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
        renders.set(0);
        for _ in 0..100 {
            cx.executor().advance_clock(MS(10));
            cx.run_until_parked();
        }
        assert!((3..=5).contains(&renders.get()), "{}", renders.get());
    }

    #[test]
    fn a_late_frame_keeps_the_beat() {
        let start = Instant::now();
        assert_eq!(next_due(start, start, MS(33)), start + MS(33));
        assert_eq!(next_due(start, start + MS(40), MS(33)), start + MS(33));
        // Far behind, it starts over rather than drawing the missed frames in a burst.
        assert_eq!(next_due(start, start + MS(500), MS(33)), start + MS(500));
    }

    #[test]
    fn progress_eases_out_from_nothing_to_settled() {
        assert_eq!(progress(MS(0), FAST), 0.);
        assert_eq!(progress(FAST, FAST), 1.);
        assert_eq!(progress(MS(900), FAST), 1.);
        let half = progress(MS(75), FAST);
        assert!(
            half > 0.5 && half < 1.,
            "ease-out is past halfway at half time: {half}"
        );
        let mut last = 0.;
        for at in 0..=150 {
            let now = progress(MS(at), FAST);
            assert!(now >= last, "never backs up");
            last = now;
        }
    }

    #[test]
    fn a_colour_eases_the_short_way_rather_than_round_the_wheel() {
        let red = Mixed(gpui_kit::hsla(350. / 360., 0.8, 0.5, 1.).into());
        let orange = Mixed(gpui_kit::hsla(20. / 360., 0.8, 0.5, 1.).into());
        for step in 1..10 {
            let hue = Hsla::from(red.lerp(&orange, step as f32 / 10.).0).h * 360.;
            assert!(
                !(30.0..=340.0).contains(&hue),
                "step {step} passed through hue {hue}"
            );
        }
    }

    #[test]
    fn a_zero_duration_is_already_there() {
        assert_eq!(progress(MS(0), Duration::ZERO), 1.);
    }

    #[test]
    fn either_setting_snaps_and_the_layout_scales() {
        assert_eq!(scaled(FAST, true, 1.), None);
        assert_eq!(scaled(FAST, false, 0.), None);
        assert_eq!(scaled(FAST, true, 0.4), None);
        let ms = |scale| scaled(MEDIUM, false, scale).map(|span| span.as_secs_f32() * 1000.);
        assert!(ms(1.).is_some_and(|ms| (ms - 200.).abs() < 0.01));
        assert!(ms(0.4).is_some_and(|ms| (ms - 80.).abs() < 0.01));
    }

    #[test]
    fn a_fade_in_runs_from_hidden_to_shown() {
        let start = Instant::now();
        let mut fade = Fade::hidden();
        assert_eq!(fade.value_at(start), 0.);
        fade.turn_at(true, start, FAST);
        assert_eq!(fade.value_at(start), 0.);
        assert!(!fade.settled_at(start + MS(100)));
        let mid = fade.value_at(start + MS(75));
        assert!(mid > 0. && mid < 1.);
        assert_eq!(fade.value_at(start + FAST), 1.);
        assert!(fade.settled_at(start + FAST));
    }

    #[test]
    fn turning_back_mid_way_starts_from_where_it_stood() {
        let start = Instant::now();
        let mut fade = Fade::hidden();
        fade.turn_at(true, start, SLOW);
        let at = start + MS(100);
        let stood = fade.value_at(at);
        fade.turn_at(false, at, FAST);
        assert_eq!(fade.value_at(at), stood, "no jump on the turn");
        assert_eq!(fade.value_at(at + FAST), 0.);
        assert!(!fade.is_shown());
    }

    #[test]
    fn asking_for_the_same_side_again_does_not_restart_it() {
        let start = Instant::now();
        let mut fade = Fade::hidden();
        fade.turn_at(true, start, FAST);
        fade.turn_at(true, start + MS(100), FAST);
        assert_eq!(fade.value_at(start + FAST), 1.);
    }

    #[test]
    fn a_snap_lands_at_once() {
        let start = Instant::now();
        let mut fade = Fade::hidden();
        fade.turn_at(true, start, SLOW);
        fade.snap(false);
        assert_eq!(fade.value_at(start), 0.);
        assert!(fade.settled_at(start));
        fade.snap(true);
        assert_eq!(fade.value_at(start), 1.);
        assert!(fade.is_visible());
    }

    #[test]
    fn a_settled_hidden_fade_is_off_screen() {
        assert!(!Fade::hidden().is_visible());
        assert!(Fade::shown().is_visible());
    }
}
