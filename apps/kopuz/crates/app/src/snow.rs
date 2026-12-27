//! Snow for a moment at launch on Christmas Eve and Christmas Day, stirred by the pointer and by moving the window.

use std::time::Instant;

use chrono::{Datelike as _, NaiveDate};
use components::style;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    App, Bounds, BoxShadow, Context, Corners, Global, Hsla, IntoElement, ParentElement as _,
    Pixels, Point, Render, Size, Styled as _, Window, canvas, div, fill, point, px, size,
};

/// Seconds that new flakes keep arriving, thickening and thinning at either end.
const SNOWFALL: f32 = 16.;
const THICKEN: f32 = 3.;
const THIN: f32 = 5.;
/// When whatever is still in the air fades out.
const LIFE: f32 = 32.;
const FADE: f32 = 0.6;
/// A stalled frame counts as this much, so the snow resumes where it was.
const LONGEST_STEP: f32 = 0.05;

/// The window area one flake has to itself, and the most a large window gets.
const ROOM: f32 = 8_000.;
const MOST: f32 = 220.;

/// Seconds a flake takes to give in to the air around it, near and far.
const SETTLE_NEAR: f32 = 0.6;
const SETTLE_FAR: f32 = 0.35;
const FASTEST: f32 = 700.;

const REACH: f32 = 130.;
const FASTEST_POINTER: f32 = 2_000.;

/// How long the window's speed is averaged over, since its position arrives in uneven jumps.
const WINDOW_SMOOTHING: f32 = 0.06;
const FASTEST_WINDOW: f32 = 1_500.;
/// A jump this far in one frame is the window being placed, not dragged.
const PLACED: f32 = 400.;

/// The launch has had its chance at snow, whether or not any fell.
struct Launched;

impl Global for Launched {}

/// Whether to start the snow now; answers yes at most once per launch, after the stored preferences and settings are in.
pub(crate) fn due(cx: &mut App) -> bool {
    let loaded = store::LayoutModel::global(cx).read(cx).is_loaded()
        && store::ConfigModel::global(cx).read(cx).is_loaded();
    if cx.has_global::<Launched>() || !loaded {
        return false;
    }
    cx.set_global(Launched);
    festive(chrono::Local::now().date_naive()) && wanted(cx)
}

fn festive(date: NaiveDate) -> bool {
    date.month() == 12 && matches!(date.day(), 24 | 25)
}

fn wanted(cx: &App) -> bool {
    let layout = store::layout(cx);
    layout.interface.snow && layout.motion.animates() && !cx.reduce_motion()
}

struct Flake {
    at: Point<f32>,
    velocity: Point<f32>,
    /// From 0, far off, to 1, right behind the glass.
    depth: f32,
    phase: f32,
}

impl Flake {
    fn radius(&self) -> f32 {
        1.2 + 2.3 * self.depth
    }

    fn fall(&self) -> f32 {
        60. + 80. * self.depth
    }

    fn push(&mut self, by: Point<f32>) {
        self.velocity = clamped(self.velocity + by, FASTEST);
    }
}

#[derive(Clone, Copy)]
struct Pointer {
    at: Point<f32>,
    velocity: Point<f32>,
}

fn length(vector: Point<f32>) -> f32 {
    vector.x.hypot(vector.y)
}

fn clamped(vector: Point<f32>, longest: f32) -> Point<f32> {
    let length = length(vector);
    match length > longest {
        true => vector * (longest / length),
        false => vector,
    }
}

/// The acceleration `pointer` gives a flake at `at`: aside, along with it, and round behind it.
fn stir(at: Point<f32>, pointer: Pointer) -> Point<f32> {
    let offset = at - pointer.at;
    let distance = length(offset);
    if distance >= REACH || distance <= f32::EPSILON {
        return point(0., 0.);
    }
    let near = (1. - distance / REACH).powi(2);
    let away = offset * (1. / distance);
    let speed = length(pointer.velocity);
    let side = (pointer.velocity.x * away.y - pointer.velocity.y * away.x).signum();
    let round = point(away.y, -away.x) * side;
    (away * (50. + 1.2 * speed) + pointer.velocity * 2.5 + round * (1.5 * speed)) * near
}

struct Snow {
    flakes: Vec<Flake>,
    random: fastrand::Rng,
    age: f32,
    /// The part of the next flake that has already built up.
    owed: f32,
    fade: f32,
    leaving: bool,
}

impl Snow {
    fn new(random: fastrand::Rng) -> Self {
        Self {
            flakes: Vec::new(),
            random,
            age: 0.,
            owed: 0.,
            fade: 1.,
            leaving: false,
        }
    }

    fn is_over(&self) -> bool {
        self.fade <= 0. || (self.age >= SNOWFALL && self.flakes.is_empty())
    }

    /// Flakes per second for a window of `area`: what keeps it evenly filled, less at either end.
    fn rate(&self, area: Size<f32>) -> f32 {
        let filled = (area.width * area.height / ROOM).min(MOST);
        let crossing = area.height.max(1.) / 100.;
        let ends = (self.age / THICKEN).min((SNOWFALL - self.age) / THIN);
        filled / crossing * ends.clamp(0., 1.)
    }

    fn step(&mut self, dt: f32, area: Size<f32>, pointer: Option<Pointer>) {
        self.age += dt;
        self.leaving |= self.age >= LIFE;
        if self.leaving {
            self.fade -= dt / FADE;
        }
        self.owed += self.rate(area) * dt;
        while self.owed >= 1. {
            self.owed -= 1.;
            // Squared, so most of the snow is far off and small.
            let depth = self.random.f32().powi(2);
            let mut flake = Flake {
                at: point(self.random.f32() * area.width, 0.),
                velocity: point(0., 0.),
                depth,
                phase: self.random.f32() * std::f32::consts::TAU,
            };
            flake.at.y = -flake.radius();
            flake.velocity.y = flake.fall();
            self.flakes.push(flake);
        }
        for flake in &mut self.flakes {
            let sway = (self.age * (0.6 + 0.5 * flake.depth) + flake.phase).sin();
            let resting = point(sway * (12. + 14. * flake.depth), flake.fall());
            let settle = SETTLE_FAR + (SETTLE_NEAR - SETTLE_FAR) * flake.depth;
            let given_in = 1. - (-dt / settle).exp();
            flake.push((resting - flake.velocity) * given_in);
            if let Some(pointer) = pointer {
                flake.push(stir(flake.at, pointer) * dt);
            }
            flake.at += flake.velocity * dt;
            // Blown out of one side, back in at the other.
            let margin = flake.radius();
            flake.at.x = (flake.at.x + margin).rem_euclid(area.width + 2. * margin) - margin;
        }
        self.flakes
            .retain(|flake| flake.at.y < area.height + flake.radius());
    }

    /// The window changed speed by `change` and the air in it did not, yet.
    fn swing(&mut self, change: Point<f32>) {
        for flake in &mut self.flakes {
            flake.push(change * -(0.5 + 0.4 * flake.depth));
        }
    }

    /// One gust up and aside, for a window that is being moved without saying where.
    fn gust(&mut self) {
        let side = match self.random.bool() {
            true => 1.,
            false => -1.,
        };
        for flake in &mut self.flakes {
            let strength = 0.6 + 0.4 * self.random.f32();
            flake.push(point(side * 260., -220.) * strength);
        }
    }
}

/// The window's own speed, from where it was on each frame.
#[derive(Default)]
struct Carried {
    bounds: Option<Bounds<Pixels>>,
    velocity: Point<f32>,
}

impl Carried {
    /// How much the window's speed changed over the `dt` it took to get to `bounds`.
    fn follow(&mut self, bounds: Bounds<Pixels>, dt: f32) -> Point<f32> {
        let last = self.bounds.replace(bounds);
        // Resizing from the top or the left moves the origin while the window stays put.
        let moved = last
            .filter(|last| last.size == bounds.size)
            .map(|last| plain(bounds.origin - last.origin))
            .filter(|moved| length(*moved) < PLACED)
            .unwrap_or_default();
        let speed = clamped(moved * (1. / dt), FASTEST_WINDOW);
        let change = (speed - self.velocity) * (1. - (-dt / WINDOW_SMOOTHING).exp());
        self.velocity += change;
        change
    }
}

fn plain(vector: Point<Pixels>) -> Point<f32> {
    point(vector.x.into(), vector.y.into())
}

/// The layer the launch's snow falls in; it takes no input and asks for frames only while it is mounted.
pub(crate) struct Snowfall {
    snow: Snow,
    carried: Carried,
    pointer: Option<Point<f32>>,
    grabs: usize,
    last: Instant,
}

impl Snowfall {
    pub(crate) fn new(cx: &App) -> Self {
        Self {
            snow: Snow::new(fastrand::Rng::new()),
            carried: Carried::default(),
            pointer: None,
            grabs: topbar::frame::grabs(cx),
            last: Instant::now(),
        }
    }

    pub(crate) fn is_over(&self) -> bool {
        self.snow.is_over()
    }

    fn advance(&mut self, layer: Bounds<Pixels>, window: &Window, cx: &App) {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(LONGEST_STEP);
        self.last = now;
        if dt <= 0. {
            return;
        }
        self.snow.leaving |= !wanted(cx);
        let change = self.carried.follow(window.bounds(), dt);
        self.snow.swing(change);
        // Wayland never tells a window where it is, only that its titlebar was grabbed.
        let grabs = topbar::frame::grabs(cx);
        if grabs != self.grabs && cx.compositor_name() == "Wayland" {
            self.snow.gust();
        }
        self.grabs = grabs;
        let at = window
            .is_window_hovered()
            .then(|| plain(window.mouse_position() - layer.origin));
        let pointer = at.map(|at| Pointer {
            at,
            velocity: self.pointer.map_or_else(Default::default, |last| {
                clamped((at - last) * (1. / dt), FASTEST_POINTER)
            }),
        });
        self.pointer = at;
        let area = size(layer.size.width.into(), layer.size.height.into());
        self.snow.step(dt, area, pointer);
    }

    /// Every flake as a disc and its colour, with whether it is near enough to glow.
    fn discs(&self, layer: Bounds<Pixels>, cx: &App) -> Vec<(Bounds<Pixels>, Hsla, bool)> {
        // Snow in a light theme's own text colour is soot, so there it takes the muted one, thinned.
        let (color, strength) = match cx.theme().is_dark() {
            true => (style::white(1., cx), 1.),
            false => (style::slate_400(cx), 0.55),
        };
        let strength = strength * self.snow.fade.clamp(0., 1.);
        self.snow
            .flakes
            .iter()
            .map(|flake| {
                let center = layer.origin + point(px(flake.at.x), px(flake.at.y));
                let across = px(flake.radius() * 2.);
                let opacity = (0.35 + 0.5 * flake.depth) * strength;
                (
                    Bounds::centered_at(center, size(across, across)),
                    color.opacity(opacity),
                    flake.depth > 0.3,
                )
            })
            .collect()
    }
}

impl Render for Snowfall {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.request_animation_frame();
        let snowfall = cx.entity();
        div().absolute().inset_0().overflow_hidden().child(
            canvas(
                move |layer, window, cx| {
                    snowfall.update(cx, |this, cx| {
                        this.advance(layer, window, cx);
                        this.discs(layer, cx)
                    })
                },
                |_, discs, window, _| {
                    for (bounds, color, glows) in discs {
                        let radius = bounds.size.width / 2.;
                        if glows {
                            let glow = BoxShadow {
                                color: color.opacity(0.6),
                                offset: point(px(0.), px(0.)),
                                blur_radius: radius * 1.5,
                                spread_radius: px(0.5),
                                inset: false,
                            };
                            window.paint_drop_shadows(bounds, Corners::all(radius), &[glow]);
                        }
                        window.paint_quad(fill(bounds, color).corner_radii(radius));
                    }
                },
            )
            .size_full(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Size<f32> = Size {
        width: 1350.,
        height: 800.,
    };

    fn snow() -> Snow {
        Snow::new(fastrand::Rng::with_seed(24))
    }

    fn fallen_for(seconds: f32) -> Snow {
        let mut snow = snow();
        for _ in 0..(seconds * 60.) as usize {
            snow.step(1. / 60., AREA, None);
        }
        snow
    }

    fn one(at: Point<f32>) -> Snow {
        let mut snow = snow();
        snow.age = SNOWFALL;
        snow.flakes.push(Flake {
            at,
            velocity: point(0., 100.),
            depth: 0.5,
            phase: 0.,
        });
        snow
    }

    fn at(x: f32, y: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(1350.), px(800.)))
    }

    #[test]
    fn it_snows_on_christmas_eve_and_christmas_day_only() {
        let on = |month, day| festive(NaiveDate::from_ymd_opt(2026, month, day).expect("a date"));
        assert!(on(12, 24) && on(12, 25));
        assert!(!on(12, 23) && !on(12, 26) && !on(11, 24) && !on(1, 25));
    }

    #[test]
    fn it_starts_with_a_few_flakes_and_never_exceeds_the_cap() {
        assert!(fallen_for(0.5).flakes.len() < 10);
        assert!(fallen_for(8.).flakes.len() > 60);
        let mut wide = snow();
        for _ in 0..600 {
            wide.step(1. / 60., size(7680., 4320.), None);
        }
        assert!(wide.flakes.len() as f32 <= MOST * 1.5);
    }

    #[test]
    fn it_ends_by_itself() {
        let snow = fallen_for(LIFE + 1.);
        assert!(snow.is_over());
        assert!(!fallen_for(SNOWFALL / 2.).is_over());
    }

    #[test]
    fn turning_it_off_fades_it_out() {
        let mut snow = fallen_for(6.);
        snow.leaving = true;
        for _ in 0..60 {
            snow.step(1. / 60., AREA, None);
        }
        assert!(snow.is_over());
    }

    #[test]
    fn a_flake_falls_as_far_at_any_frame_rate() {
        let fallen = |rate: usize| {
            let mut snow = one(point(600., 0.));
            for _ in 0..rate * 3 {
                snow.step(1. / rate as f32, AREA, None);
            }
            snow.flakes[0].at
        };
        let apart = length(fallen(30) - fallen(144));
        assert!(apart < 3., "{apart}px apart after three seconds");
    }

    #[test]
    fn a_swipe_moves_a_flake_that_a_resting_pointer_hardly_does() {
        let moved = |velocity: Point<f32>| {
            let mut stirred = one(point(600., 400.));
            let mut left = one(point(600., 400.));
            let pointer = Pointer {
                at: point(570., 390.),
                velocity,
            };
            for _ in 0..6 {
                stirred.step(1. / 60., AREA, Some(pointer));
                left.step(1. / 60., AREA, None);
            }
            stirred.flakes[0].at - left.flakes[0].at
        };
        assert!(length(moved(point(0., 0.))) < 1.);
        assert!(moved(point(1_500., 0.)).x > 8.);
    }

    #[test]
    fn a_pointer_out_of_reach_or_right_on_a_flake_does_nothing() {
        let pointer = Pointer {
            at: point(0., 0.),
            velocity: point(900., 0.),
        };
        assert_eq!(stir(point(REACH, 0.), pointer), point(0., 0.));
        assert_eq!(stir(pointer.at, pointer), point(0., 0.));
    }

    #[test]
    fn flakes_lag_behind_a_moving_window_and_swing_on_when_it_stops() {
        let mut carried = Carried::default();
        let mut snow = one(point(600., 100.));
        let mut x = 0.;
        carried.follow(at(x, 0.), 1. / 60.);
        for _ in 0..12 {
            x += 10.;
            snow.swing(carried.follow(at(x, 0.), 1. / 60.));
        }
        assert!(snow.flakes[0].velocity.x < -200.);
        for _ in 0..30 {
            snow.swing(carried.follow(at(x, 0.), 1. / 60.));
        }
        assert!(snow.flakes[0].velocity.x.abs() < 5.);
    }

    #[test]
    fn placing_or_resizing_the_window_is_not_a_drag() {
        let mut carried = Carried::default();
        carried.follow(at(0., 0.), 1. / 60.);
        assert_eq!(carried.follow(at(1920., 0.), 1. / 60.), point(0., 0.));
        let resized = Bounds::new(point(px(1900.), px(0.)), size(px(1370.), px(800.)));
        assert_eq!(carried.follow(resized, 1. / 60.), point(0., 0.));
    }

    #[test]
    fn a_push_has_a_limit_and_a_flake_stays_within_the_sides() {
        let mut snow = one(point(5., 400.));
        snow.swing(point(1e6, 0.));
        assert!(length(snow.flakes[0].velocity) <= FASTEST + 0.1);
        snow.step(1. / 60., AREA, None);
        let radius = snow.flakes[0].radius();
        assert!((-radius..=AREA.width + radius).contains(&snow.flakes[0].at.x));
    }
}
