//! The one accent's recolour on a track change, eased from the hue showing to the one the cover resolves to.

use components::motion;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{App, Hsla, Rgba, Window};
use store::PlayerModel;
use store::layout::Accent;

/// What the resolved accent depends on; while it holds still there is nothing to do.
#[derive(Clone, Copy, PartialEq)]
struct Seed {
    theme: Hsla,
    background: Hsla,
    vibrant: Option<Hsla>,
    pref: Accent,
    dark: bool,
    system: bool,
}

impl Seed {
    fn resolve(&self) -> theme::Resolved {
        let adaptive = self.pref == Accent::On && !self.system;
        theme::resolve(self.theme, self.vibrant, self.background, adaptive)
    }
}

/// Where the chrome's accent is easing from and to, and how far along it is.
#[derive(Default)]
pub struct AccentEase {
    seed: Option<Seed>,
    from: Hsla,
    goal: Hsla,
    cover: bool,
    fade: motion::Fade,
    landed: bool,
}

impl AccentEase {
    /// Take up a new target when there is one, then lay where the ease stands over the theme; call it from a render.
    pub fn follow(&mut self, window: &mut Window, cx: &mut App) {
        let seed = self.seed_of(window, cx);
        if self.seed != Some(seed) {
            self.retarget(seed, cx);
            self.seed = Some(seed);
        }
        if self.landed {
            return;
        }
        let amount = self.fade.sample(true, theme::ACCENT_TWEEN, window, cx);
        let landed = amount >= 1.;
        self.landed = landed;
        let (cover, goal) = (self.cover, self.goal);
        let hue = if landed {
            goal
        } else {
            mix(self.from, goal, amount)
        };
        // A refresh does nothing mid-draw, so the theme is written on the next frame, where the cached views are rebuilt too.
        window.on_next_frame(move |window, cx| {
            let worn = cx.default_global::<theme::Worn>();
            if landed && !cover {
                worn.shown = None;
                theme::restore(window, cx);
            } else {
                worn.shown = Some(hue);
                theme::rewear(cx);
            }
            window.refresh();
        });
    }

    fn seed_of(&self, window: &mut Window, cx: &mut App) -> Seed {
        let (accent, background, dark) = theme::settled_accent(cx);
        let artwork = PlayerModel::global(cx)
            .read(cx)
            .track()
            .and_then(|track| track.artwork.clone());
        let swatches = theme::swatches(artwork.as_ref(), window, cx);
        // A cover still being read keeps the hue it had, rather than easing back to the theme's and out again.
        let vibrant = match (&artwork, swatches) {
            (Some(_), None) => self.seed.and_then(|seed| seed.vibrant),
            (_, swatches) => swatches.map(|swatches| swatches.vibrant),
        };
        let system = theme::is_dynamic(&store::ConfigModel::global(cx).read(cx).config().ui.theme);
        Seed {
            theme: accent,
            background,
            vibrant,
            pref: store::layout(cx).accent,
            dark,
            system,
        }
    }

    fn retarget(&mut self, seed: Seed, cx: &mut App) {
        let resolved = seed.resolve();
        let shown = cx.default_global::<theme::Worn>().shown;
        if shown.is_none() && !resolved.cover {
            cx.default_global::<theme::Worn>().cover_target = false;
            self.landed = true;
            return;
        }
        cx.default_global::<theme::Worn>().cover_target = resolved.cover;
        self.from = shown.unwrap_or(cx.theme().primary);
        self.goal = resolved.accent;
        self.cover = resolved.cover;
        // The first hue has nothing of its own on screen to come from, and a flip of appearance or of System is not a recolour.
        let snap = seed.system || self.seed.is_some_and(|before| before.dark != seed.dark);
        self.fade = if snap {
            motion::Fade::shown()
        } else {
            motion::Fade::hidden()
        };
        self.landed = false;
    }
}

/// `from` `amount` of the way to `to`, channel by channel in RGB; an `Hsla` tween would sweep the hue wheel.
fn mix(from: Hsla, to: Hsla, amount: f32) -> Hsla {
    let (from, to): (Rgba, Rgba) = (from.into(), to.into());
    let amount = amount.clamp(0., 1.);
    let at = |from: f32, to: f32| from + (to - from) * amount;
    Rgba {
        r: at(from.r, to.r),
        g: at(from.g, to.g),
        b: at(from.b, to.b),
        a: 1.,
    }
    .into()
}

#[cfg(test)]
mod tests {
    use gpui_kit::hsla;

    use super::*;

    fn seed(pref: Accent, system: bool) -> Seed {
        Seed {
            theme: hsla(30. / 360., 0.7, 0.5, 1.),
            background: hsla(0., 0., 0., 1.),
            vibrant: Some(hsla(185. / 360., 0.8, 0.5, 1.)),
            pref,
            dark: true,
            system,
        }
    }

    #[test]
    fn on_wears_a_vibrant_cover() {
        let resolved = seed(Accent::On, false).resolve();
        assert!(resolved.cover);
        assert_ne!(resolved.accent, seed(Accent::On, false).theme);
    }

    #[test]
    fn sheet_only_and_off_keep_the_chrome_on_the_theme() {
        for pref in [Accent::SheetOnly, Accent::Off] {
            let resolved = seed(pref, false).resolve();
            assert!(!resolved.cover, "{pref:?}");
            assert_eq!(resolved.accent, seed(pref, false).theme, "{pref:?}");
        }
    }

    #[test]
    fn system_leaves_the_hue_to_its_own_scheme() {
        assert!(!seed(Accent::On, true).resolve().cover);
    }

    #[test]
    fn a_mix_runs_from_one_hue_to_the_other_the_short_way() {
        let (red, orange) = (
            hsla(350. / 360., 0.8, 0.5, 1.),
            hsla(20. / 360., 0.8, 0.5, 1.),
        );
        let close = |a: Hsla, b: Hsla| {
            let (a, b): (Rgba, Rgba) = (a.into(), b.into());
            (a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs() < 1e-3
        };
        assert!(close(mix(red, orange, 0.), red));
        assert!(close(mix(red, orange, 1.), orange));
        let hue = mix(red, orange, 0.5).h * 360.;
        assert!(!(30.0..=340.0).contains(&hue), "{hue}");
    }
}
