//! A hair-thin slider in a hit area you can actually hit: the paint the seek bar and the level share.

use gpui_kit::base::slider::{
    Slider as BareSlider, SliderEvent, SliderIndicator, SliderState, SliderTrack, SliderValue,
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, Axis, Div, Entity, HitboxBehavior, Hsla,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Pixels, RenderOnce,
    Role, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, TouchDragEvent,
    TouchPhase, Window, canvas, div, px, relative,
};

use crate::m3::SpringToken;
use crate::{focus, m3, motion, skin, style};

const KNOB_CHANNEL: u64 = 90;
const WAVE_AMP_CHANNEL: u64 = 92;
const HANDLE_W_CHANNEL: u64 = 93;
const HANDLE_H_CHANNEL: u64 = 94;
const SCAN_PERIOD: std::time::Duration = std::time::Duration::from_millis(1_400);
/// How much of the track the sweep covers; the rest is how far it has to travel.
const SCAN_WIDTH: f32 = 0.25;

// Scaled Material 3 Expressive slider ratios anchored to the caller's hit height (24dp desktop, 33.6dp phone hero).
const M3_HANDLE_REST_W: f32 = 4.0;
const M3_HANDLE_ACTIVE_W: f32 = 2.5;
const M3_STOP: Pixels = px(4.);
const M3_INNER: Pixels = px(2.);
const M3_DISABLED: f32 = theme::DISABLED_CONTENT;

/// Resolve Material 3 Expressive track, handle, gap, and wave dimensions proportionally to `hit`.
fn m3_geometry(hit: Pixels) -> (Pixels, Pixels, Pixels, Pixels, Pixels) {
    let s = (f32::from(hit) / 24.0).clamp(0.85, 1.5);
    let track = px((8.0 * s).clamp(6.0, 14.0));
    let handle_h = px((26.0 * s).clamp(24.0, 40.0));
    let gap = px((5.0 * s).clamp(4.0, 6.5));
    let wave_amp = px((2.4 * s).clamp(1.8, 3.8));
    let wavelength = px((24.0 * s).clamp(20.0, 36.0));
    (track, handle_h, gap, wave_amp, wavelength)
}

/// A slider's track, fill and knob over a `SliderState` the caller owns.
#[derive(IntoElement)]
pub struct ThinSlider {
    id: SharedString,
    state: Entity<SliderState>,
    filled: f32,
    hit: Pixels,
    bar: Pixels,
    knob: Pixels,
    show_knob: bool,
    disabled: bool,
    buffered: Vec<(f32, f32)>,
    scanning: bool,
    wavy: bool,
    fill: Option<Hsla>,
    focusable: bool,
    label: Option<SharedString>,
    key_step: Option<f32>,
}

/// What one key does to a slider: a number of steps, or a jump to an end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyStep {
    By(f32),
    Min,
    Max,
}

/// The step a key stands for on a slider, if it stands for one.
pub fn key_step(key: &str) -> Option<KeyStep> {
    match key {
        "left" | "down" => Some(KeyStep::By(-1.)),
        "right" | "up" => Some(KeyStep::By(1.)),
        "pageup" => Some(KeyStep::By(10.)),
        "pagedown" => Some(KeyStep::By(-10.)),
        "home" => Some(KeyStep::Min),
        "end" => Some(KeyStep::Max),
        _ => None,
    }
}

/// Move a slider from code and tell its listeners, since `set_value` alone emits nothing.
pub fn step(state: &Entity<SliderState>, step: KeyStep, window: &mut Window, cx: &mut App) {
    let unit = state.read(cx).step_value();
    step_by(state, step, unit, window, cx);
}

/// The same, where one `By` step is `unit` in the slider's own units rather than the state's step.
pub fn step_by(
    state: &Entity<SliderState>,
    step: KeyStep,
    unit: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let (min, max, current) = {
        let state = state.read(cx);
        (state.min_value(), state.max_value(), state.value().end())
    };
    let next = match step {
        KeyStep::By(count) => current + count * unit,
        KeyStep::Min => min,
        KeyStep::Max => max,
    }
    .clamp(min, max);
    state.update(cx, |state, cx| {
        state.set_value(next, window, cx);
        cx.emit(SliderEvent::Change(next.into()));
        cx.emit(SliderEvent::Release(next.into()));
    });
}

/// Make a slider's frame a tab stop that the arrows, Page keys, Home and End move, named for a reader.
pub fn focusable(
    element: Stateful<Div>,
    key: &SharedString,
    state: &Entity<SliderState>,
    label: Option<SharedString>,
    disabled: bool,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    frame(element, key, state, label, disabled, None, window, cx)
}

#[allow(clippy::too_many_arguments)]
fn frame(
    element: Stateful<Div>,
    key: &SharedString,
    state: &Entity<SliderState>,
    label: Option<SharedString>,
    disabled: bool,
    key_unit: Option<f32>,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let handle = focus::handle(format!("slider-focus:{key}"), window, cx);
    let ringed = focus::visible(handle.is_focused(window), cx);
    let (min, max, state_step, value) = {
        let state = state.read(cx);
        (
            state.min_value(),
            state.max_value(),
            state.step_value(),
            state.value().end(),
        )
    };
    let unit = key_unit.unwrap_or(state_step);
    let target = state.clone();
    element
        .when(!disabled, |element| {
            focus::space_plays(
                element
                    .key_context("Slider")
                    .track_focus(&handle)
                    .tab_index(0),
                &handle,
            )
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if let Some(next) = key_step(event.keystroke.key.as_str()) {
                    step_by(&target, next, unit, window, cx);
                    cx.stop_propagation();
                }
            })
        })
        .role(Role::Slider)
        .aria_numeric_value(f64::from(value))
        .aria_min_numeric_value(f64::from(min))
        .aria_max_numeric_value(f64::from(max))
        .aria_numeric_value_step(f64::from(unit))
        .when_some(label, |element, label| element.aria_label(label))
        .relative()
        .when(ringed && !disabled, |element| {
            element.child(focus::ring(style::radius_lg(), cx))
        })
}

impl ThinSlider {
    pub fn new(id: impl Into<SharedString>, state: &Entity<SliderState>) -> Self {
        Self {
            id: id.into(),
            state: state.clone(),
            filled: 0.,
            hit: px(24.),
            bar: px(3.),
            knob: px(10.),
            show_knob: false,
            disabled: false,
            buffered: Vec::new(),
            scanning: false,
            wavy: false,
            fill: None,
            focusable: true,
            label: None,
            key_step: None,
        }
    }

    /// How far one arrow moves it, in the slider's own units; the state's step when unset.
    pub fn key_step(mut self, step: f32) -> Self {
        self.key_step = Some(step.max(f32::EPSILON));
        self
    }

    /// Whether the slider is its own tab stop; off when a row around it already is one.
    pub fn focusable(mut self, on: bool) -> Self {
        self.focusable = on;
        self
    }

    /// The name a screen reader announces for the slider.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// How much of the track is filled, as a 0..1 fraction.
    pub fn filled(mut self, filled: f32) -> Self {
        self.filled = filled.clamp(0., 1.);
        self
    }

    /// The hit area's height, the paint's, and the knob's diameter when it is out.
    pub fn metrics(mut self, hit: Pixels, bar: Pixels, knob: Pixels) -> Self {
        self.hit = hit;
        self.bar = bar;
        self.knob = knob;
        self
    }

    /// Whether the knob is out, which it grows to and shrinks from rather than snapping.
    pub fn knob(mut self, shown: bool) -> Self {
        self.show_knob = shown;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Ranges already fetched, as `(left, right)` percentages of the track.
    pub fn buffered(mut self, ranges: Vec<(f32, f32)>) -> Self {
        self.buffered = ranges;
        self
    }

    /// A sweep across the track, saying a fetch is live rather than stalled.
    pub fn scanning(mut self, scanning: bool) -> Self {
        self.scanning = scanning;
        self
    }

    /// Animate the Material 3 Expressive sinusoidal audio wave along the played track while active.
    pub fn wavy(mut self, wavy: bool) -> Self {
        self.wavy = wavy;
        self
    }

    /// The fill and knob colour; the chrome's accent unless set.
    pub fn fill(mut self, fill: Hsla) -> Self {
        self.fill = Some(fill);
        self
    }
}

impl ThinSlider {
    /// How tall the slider stands for a hit area of `hit`: scaled to Material's handle height so it never clips.
    pub fn height(hit: Pixels) -> Pixels {
        match skin::material() {
            true => {
                let (_, handle_h, _, _, _) = m3_geometry(hit);
                hit.max(handle_h + px(4.))
            }
            false => hit,
        }
    }

    /// The Material 3 Expressive form: wavy or flat active track, spring-morphing handle, tonal container rest, stop dot.
    fn material(self, fill: Hsla, window: &mut Window, cx: &mut App) -> gpui_kit::AnyElement {
        let m3 = theme::m3(cx);
        let rest = m3.secondary_container;
        let (track_h, base_handle_h, gap, max_amp, wavelength) = m3_geometry(self.hit);
        let active_drag = self.show_knob && !self.disabled;
        let handle_width = motion::spring_px(
            motion::channel(&self.id, HANDLE_W_CHANNEL),
            px(if active_drag {
                M3_HANDLE_ACTIVE_W
            } else {
                M3_HANDLE_REST_W
            }),
            SpringToken::FastSpatial,
            window,
            cx,
        );
        let handle_height = motion::spring_px(
            motion::channel(&self.id, HANDLE_H_CHANNEL),
            if active_drag {
                base_handle_h + px(3.)
            } else {
                base_handle_h
            },
            SpringToken::FastSpatial,
            window,
            cx,
        );
        let slot_height = Self::height(self.hit);
        let notch = gap * 2. + px(M3_HANDLE_REST_W);
        let disabled = self.disabled;
        let live_motion = motion::live(std::time::Duration::from_secs(1), cx).is_some();
        let amplitude = if self.wavy || !disabled {
            let target_amp = if self.wavy && !disabled && live_motion {
                max_amp
            } else {
                px(0.)
            };
            if self.wavy {
                motion::spring_px(
                    motion::channel(&self.id, WAVE_AMP_CHANNEL),
                    target_amp,
                    SpringToken::DefaultSpatial,
                    window,
                    cx,
                )
            } else {
                px(0.)
            }
        } else {
            px(0.)
        };
        let wavy_live = f32::from(amplitude) > 0.15 && self.filled > 0.002;
        // Keep the expressive wavy track without scheduling 60-120Hz root-window animation frames
        // while playback runs; SeekRow already redraws on playhead ticks alone.
        let phase = 0.0;
        let wave_thickness = (track_h * 0.55).clamp(px(3.5), px(5.5));
        let active_track = if wavy_live {
            div()
                .h(slot_height)
                .w(relative(self.filled))
                .flex_shrink(1.)
                .child(
                    canvas(
                        |_, _, _| {},
                        move |bounds, _, window, _| {
                            if let Some(path) = m3::wavy_path(
                                bounds.origin,
                                bounds.size.width,
                                bounds.size.height / 2.,
                                wave_thickness,
                                amplitude,
                                wavelength,
                                phase,
                            ) {
                                window.paint_path(path, fill);
                            }
                        },
                    )
                    .size_full(),
                )
        } else {
            div()
                .h(track_h)
                .w(relative(self.filled))
                .flex_shrink(1.)
                .rounded_l(track_h / 2.)
                .rounded_r(M3_INNER)
                .bg(fill)
        };
        BareSlider::new(&self.state)
            .axis(Axis::Horizontal)
            .disabled(disabled)
            .w_full()
            .when(disabled, |slider| slider.opacity(M3_DISABLED))
            .child(
                SliderTrack::new(&self.state)
                    .axis(Axis::Horizontal)
                    .disabled(disabled)
                    .w_full()
                    .child(
                        // Only the indicator records the bounds a press maps against.
                        SliderIndicator::new(&self.state)
                            .w_full()
                            .h(slot_height)
                            .flex()
                            .items_center()
                            .child(active_track)
                            .child(
                                div()
                                    .flex_none()
                                    .w(notch)
                                    .h(slot_height)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        div()
                                            .w(handle_width)
                                            .h(handle_height)
                                            .rounded(handle_width / 2.)
                                            .bg(fill),
                                    ),
                            )
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_w_0()
                                    .h(track_h)
                                    .rounded_l(M3_INNER)
                                    .rounded_r(track_h / 2.)
                                    .bg(rest)
                                    .child(
                                        div()
                                            .absolute()
                                            .top((track_h - M3_STOP) / 2.)
                                            .right(gap)
                                            .size(M3_STOP)
                                            .rounded_full()
                                            .bg(fill),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl RenderOnce for ThinSlider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let wrap = self.focusable.then(|| {
            (
                self.id.clone(),
                self.state.clone(),
                self.label.clone(),
                self.disabled,
                self.key_step,
            )
        });
        let inner = if !crate::phone::is_touch(cx) {
            self.render_slider(window, cx)
        } else {
            let touch = touch_input(&self.id, self.state.clone(), self.disabled, window, cx);
            div()
                .relative()
                .w_full()
                .min_h(crate::phone::TOUCH_TARGET)
                .flex()
                .items_center()
                .child(self.render_slider(window, cx))
                .child(touch)
                .into_any_element()
        };
        match wrap {
            Some((id, state, label, disabled, key_unit)) => frame(
                div()
                    .id(SharedString::from(format!("{id}-focus")))
                    .w_full()
                    .child(inner),
                &id,
                &state,
                label,
                disabled,
                key_unit,
                window,
                cx,
            )
            .into_any_element(),
            None => inner,
        }
    }
}

impl ThinSlider {
    fn render_slider(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let fill = self.fill.unwrap_or_else(|| {
            motion::accent(theme::Surface::Chrome, cx.theme().foreground, window, cx)
        });
        if skin::material() {
            return self.material(fill, window, cx);
        }
        let track = style::white(style::ACTIVE, cx);
        let spans = style::white(style::TEXT_DIM, cx);
        let knob = motion::length(
            motion::channel(&self.id, KNOB_CHANNEL),
            if self.show_knob && !self.disabled {
                self.knob
            } else {
                px(0.)
            },
            motion::FAST,
            window,
            cx,
        );
        let (bar, filled) = (self.bar, self.filled);
        let sweeping = motion::live(SCAN_PERIOD, cx).is_some();

        BareSlider::new(&self.state)
            .axis(Axis::Horizontal)
            .disabled(self.disabled)
            .w_full()
            .child(
                SliderTrack::new(&self.state)
                    .axis(Axis::Horizontal)
                    .disabled(self.disabled)
                    .w_full()
                    .h(self.hit)
                    .flex()
                    .items_center()
                    .child(
                        SliderIndicator::new(&self.state)
                            .relative()
                            .w_full()
                            .h(bar)
                            .rounded_full()
                            .bg(track)
                            .children(
                                self.buffered
                                    .into_iter()
                                    .map(|(left, right)| span(left, right, spans)),
                            )
                            .when(self.scanning, |bar| match sweeping {
                                true => bar.child(scan(fill)),
                                false => bar.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .rounded_full()
                                        .bg(fill.opacity(0.35)),
                                ),
                            })
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .h_full()
                                    .w(relative(filled))
                                    .rounded_full()
                                    .bg(fill),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .top(-(knob - bar) / 2.)
                                    .left(relative(filled))
                                    .ml(-knob / 2.)
                                    .size(knob)
                                    .rounded_full()
                                    .bg(fill),
                            ),
                    ),
            )
            .into_any_element()
    }
}

/// Claims the finger before GPUI turns its movement into scrolling; state survives redraws mid-drag.
fn touch_input(
    id: &SharedString,
    state: Entity<SliderState>,
    disabled: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let held = window.use_keyed_state(motion::channel(id, 91), cx, |_, _| None::<SliderValue>);
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                if !phase.bubble() || disabled {
                    return;
                }
                if event.phase == TouchPhase::Started {
                    if window.default_prevented() || !hitbox.is_hovered(window) {
                        return;
                    }
                    let value = state.read(cx).value();
                    held.update(cx, |held, _| *held = Some(value));
                    window.prevent_default();
                }
                let Some(original) = *held.read(cx) else {
                    return;
                };
                cx.stop_propagation();
                let prev_bucket = (state.read(cx).percentage().end * 20.0).floor() as i32;
                state.update(cx, |state, cx| {
                    if event.phase == TouchPhase::Cancelled {
                        state.set_value(original, window, cx);
                        cx.emit(SliderEvent::Change(original));
                    } else if state.bounds().size.width > px(0.) {
                        state.update_value_by_position(
                            Axis::Horizontal,
                            event.position,
                            false,
                            window,
                            cx,
                        );
                    }
                    if matches!(event.phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                        state.handle_release(cx);
                    }
                });
                let next_bucket = (state.read(cx).percentage().end * 20.0).floor() as i32;
                if next_bucket != prev_bucket && event.phase == TouchPhase::Moved {
                    theme::mobile::haptic(theme::mobile::Haptic::SliderTick, cx);
                }
                if matches!(event.phase, TouchPhase::Ended | TouchPhase::Cancelled) {
                    held.update(cx, |held, _| *held = None);
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// One buffered range, as a fraction of the track it covers.
fn span(left: f32, right: f32, color: Hsla) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .h_full()
        .left(relative(left / 100.))
        .w(relative((right - left).max(0.) / 100.))
        .rounded_full()
        .bg(color)
}

fn scan(color: Hsla) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .h_full()
        .rounded_full()
        .bg(color)
        .with_animation(
            "seek-scan",
            Animation::new(SCAN_PERIOD).repeat(),
            |bar, progress| {
                // Both edges stay inside the track, since an overflow clip is a rectangle here.
                let lead = progress * (1. + SCAN_WIDTH);
                let (left, right) = ((lead - SCAN_WIDTH).max(0.), lead.min(1.));
                bar.left(relative(left)).w(relative(right - left))
            },
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{AppContext as _, Context, Render, TestAppContext, point};

    #[test]
    fn keys_map_to_slider_steps() {
        assert_eq!(key_step("left"), Some(KeyStep::By(-1.)));
        assert_eq!(key_step("up"), Some(KeyStep::By(1.)));
        assert_eq!(key_step("pagedown"), Some(KeyStep::By(-10.)));
        assert_eq!(key_step("home"), Some(KeyStep::Min));
        assert_eq!(key_step("end"), Some(KeyStep::Max));
        assert_eq!(key_step("enter"), None);
    }

    #[test]
    fn material_slider_scales_proportionally_between_desktop_and_phone() {
        let (d_track, d_handle, _, d_amp, _) = m3_geometry(px(24.));
        let (p_track, p_handle, _, p_amp, _) = m3_geometry(px(33.6));
        assert!(d_track < p_track);
        assert!(d_handle < p_handle);
        assert!(d_amp < p_amp);
        assert!(
            d_handle <= px(30.),
            "desktop handle stays compact: {d_handle:?}"
        );
        assert!(
            p_handle <= px(42.),
            "phone handle fits touch target: {p_handle:?}"
        );
    }

    struct Fixture {
        state: Entity<SliderState>,
    }

    #[gpui_kit::test]
    fn an_arrow_moves_by_the_key_step(cx: &mut TestAppContext) {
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
        let state = cx.new(|_| SliderState::new().min(0.).max(1.).step(0.001));
        let (_, cx) = cx.add_window_view(|_, _| Fixture {
            state: state.clone(),
        });
        cx.update(|window, cx| {
            state.update(cx, |state, cx| state.set_value(0.5, window, cx));
            step_by(&state, KeyStep::By(1.), 0.05, window, cx);
        });
        let value = state.read_with(cx, |state, _| state.value().end());
        assert!(
            (value - 0.55).abs() < 1e-4,
            "one arrow of 0.05 from 0.5, got {value}"
        );
    }

    impl Render for Fixture {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(200.))
                .child(ThinSlider::new("probe", &self.state))
        }
    }

    #[gpui_kit::test]
    fn a_press_on_a_material_slider_lands_where_it_was_pressed(cx: &mut TestAppContext) {
        skin::register(Box::new(skin::Material3));
        skin::select("material3");
        assert!(skin::material());
        // The link talks to its tokio runtime from another thread, which the test scheduler refuses by default.
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_kit::init(cx);
            i18n::init("en");
            link::init(
                link::Address::Socket("/nonexistent/kopuz.sock".into()),
                false,
                cx,
            )
            .expect("a link that has not connected yet");
            store::init(cx);
            theme::apply_named("default", None, cx);
        });
        let state = cx.new(|_| SliderState::new().min(0.).max(1.).step(0.001));
        let (_, cx) = cx.add_window_view(|_, _| Fixture {
            state: state.clone(),
        });
        cx.run_until_parked();
        cx.simulate_click(point(px(150.), px(22.)), Default::default());
        let value = state.read_with(cx, |state, _| state.value().end());
        assert!((value - 0.75).abs() < 0.01, "pressed at 3/4, got {value}");
    }

    struct TouchFixture {
        state: Entity<SliderState>,
        disabled: bool,
        _events: gpui_kit::Subscription,
    }

    impl Render for TouchFixture {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(200.)).child(
                ThinSlider::new("touch-probe", &self.state)
                    .fill(gpui_kit::Hsla::default())
                    .disabled(self.disabled),
            )
        }
    }

    #[gpui_kit::test]
    fn touch_slider_drags_release_once_and_cancel_restores_value(cx: &mut TestAppContext) {
        use gpui_kit::{TouchEvent, TouchId};
        use std::{cell::RefCell, rc::Rc};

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
            theme::mobile::set_mobile(Default::default(), cx);
        });
        let state = cx.new(|_| SliderState::new().min(0.).max(1.).step(0.001));
        let releases = Rc::new(RefCell::new(Vec::new()));
        let (view, cx) = cx.add_window_view(|_, cx| TouchFixture {
            state: state.clone(),
            disabled: false,
            _events: cx.subscribe(&state, {
                let releases = releases.clone();
                move |_, _, event, _| {
                    if let SliderEvent::Release(value) = event {
                        releases.borrow_mut().push(value.end());
                    }
                }
            }),
        });
        cx.run_until_parked();
        let touch = |id, phase, x| TouchEvent {
            id: TouchId(id),
            phase,
            position: point(px(x), px(24.)),
            ..Default::default()
        };
        cx.simulate_event(touch(1, TouchPhase::Started, 50.));
        cx.simulate_event(touch(1, TouchPhase::Moved, 150.));
        cx.run_until_parked();
        assert!((state.read_with(cx, |state, _| state.value().end()) - 0.75).abs() < 0.01);
        cx.simulate_event(touch(1, TouchPhase::Ended, 180.));
        cx.run_until_parked();
        assert_eq!(releases.borrow().len(), 1);
        assert!((releases.borrow()[0] - 0.9).abs() < 0.01);

        cx.simulate_event(touch(2, TouchPhase::Started, 20.));
        cx.simulate_event(touch(2, TouchPhase::Moved, 50.));
        cx.simulate_event(touch(2, TouchPhase::Cancelled, 50.));
        cx.run_until_parked();
        assert!((state.read_with(cx, |state, _| state.value().end()) - 0.9).abs() < 0.01);
        assert_eq!(releases.borrow().len(), 2);

        view.update(cx, |view, cx| {
            view.disabled = true;
            cx.notify();
        });
        cx.run_until_parked();
        cx.simulate_event(touch(3, TouchPhase::Started, 40.));
        cx.simulate_event(touch(3, TouchPhase::Moved, 100.));
        cx.simulate_event(touch(3, TouchPhase::Ended, 100.));
        cx.run_until_parked();
        assert_eq!(releases.borrow().len(), 2);
    }
}
