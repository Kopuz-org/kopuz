//! A picture behind a whole surface: blurred, darkened, and read over rather than looked at.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ImageSource, IntoElement, ObjectFit, ParentElement as _, RenderImage, Styled,
    StyledImage as _, Window, div, img, relative,
};
use store::ambient::Cast;

use crate::motion;

/// The opacities to draw a background, a leaving picture and an arriving one at, each faded as given, so that together they cover `opacity` of what is behind, `share` of it picture.
fn see_through(opacity: f32, share: f32, from: f32, light: f32) -> (f32, f32, f32) {
    let left = opacity * share * from * (1. - light);
    let lit = opacity * share * light;
    let under = |part: f32, over: f32| (part / (1. - over).max(f32::EPSILON)).clamp(0., 1.);
    (
        under(opacity - left - lit, left + lit),
        under(left, lit),
        lit,
    )
}

/// `source` filling its parent, under a scrim of the theme's own background at `darkening` percent; a new picture crossfades in once it is ready. All of it covers `opacity` of what is behind.
pub fn wallpaper(
    source: ImageSource,
    darkening: u8,
    blur: u8,
    opacity: f32,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let scrim = f32::from(darkening.min(95)) / 100.;
    // Overscanned by the blur radius, so the softened edge never shows as a seam.
    let scale = 1. + f32::from(blur.min(100)) * 0.004;
    let inset = (1. - scale) / 2.;
    let picture = |(image, opacity): (Arc<RenderImage>, f32)| {
        img(ImageSource::Render(image))
            .absolute()
            .top(relative(inset))
            .left(relative(inset))
            .w(relative(scale))
            .h(relative(scale))
            .object_fit(ObjectFit::Cover)
            .opacity(opacity)
    };
    let is_gif = store::is_gif_source(&source);
    let wanted = store::resolve_backdrop(source, blur, window, cx);
    let (from, light) = if is_gif {
        (None, wanted.flatten().map(|img| (img, 1.0)))
    } else {
        let faded = crossfade("window-wallpaper", wanted, window, cx);
        faded.map_or((None, None), |faded| (faded.from, faded.light))
    };
    let shown = |picture: &Option<(Arc<RenderImage>, f32)>| picture.as_ref().map_or(0., |p| p.1);
    let (ground, from, light, scrim) = match opacity < 1. {
        true => {
            let (ground, left, lit) = see_through(opacity, 1. - scrim, shown(&from), shown(&light));
            let at = |picture: Option<(Arc<RenderImage>, f32)>, opacity| {
                picture.map(|(image, _)| (image, opacity))
            };
            (ground, at(from, left), at(light, lit), 0.)
        }
        false => (1., from, light, scrim),
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .overflow_hidden()
        .bg(cx.theme().background.opacity(ground))
        .children(from.map(picture))
        .children(light.map(picture))
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(cx.theme().background.opacity(scrim)),
        )
        .into_any_element()
}

/// A chosen picture outranks `artwork`, and either outranks its light: the order the settings promise.
pub fn layer(
    artwork: Option<&api::ArtworkRef>,
    min_darkening: u8,
    opacity: f32,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let (custom, cover, darkening, blur) = {
        let config = store::ConfigModel::global(cx);
        let config = config.read(cx).config();
        (
            config.background.custom_background_path.clone(),
            config.background.cover_art_background,
            config.background.cover_art_darkening.max(min_darkening),
            config.background.cover_art_blur,
        )
    };
    let custom = (!custom.is_empty()).then(|| ImageSource::from(std::path::PathBuf::from(custom)));
    if !custom.as_ref().is_some_and(store::is_gif_source) {
        store::stop_gif_backdrop(window, cx);
    }
    if let Some(source) = custom {
        return Some(wallpaper(source, darkening, blur, opacity, window, cx));
    }
    if cover {
        let source = store::artwork_source(artwork?, true);
        return Some(wallpaper(source, darkening, blur, opacity, window, cx));
    }
    ambient(opacity, window, cx)
}

/// The accent's own ease, so the light and the tint it casts land together.
const CROSSFADE: Duration = theme::ACCENT_TWEEN;

/// The picture that is up, the one it is fading from, and a count that keys each change's own fade.
#[derive(Default)]
struct Shown {
    light: Option<Arc<RenderImage>>,
    from: Option<Arc<RenderImage>>,
    turn: u64,
}

/// One frame of a crossfade: the picture leaving and the one arriving, each with its opacity.
struct Faded {
    from: Option<(Arc<RenderImage>, f32)>,
    light: Option<(Arc<RenderImage>, f32)>,
}

/// Crossfade the window-wide picture kept under `key` to `wanted`; `None` is still loading, so whatever is up stays up.
fn crossfade(
    key: &'static str,
    wanted: Option<Option<Arc<RenderImage>>>,
    window: &mut Window,
    cx: &mut App,
) -> Option<Faded> {
    let shown = window.use_keyed_state(key, cx, |_, _| Shown::default());
    if let Some(wanted) = wanted {
        let changed = match (&shown.read(cx).light, &wanted) {
            (Some(up), Some(wanted)) => !Arc::ptr_eq(up, wanted),
            (None, None) => false,
            _ => true,
        };
        if changed {
            shown.update(cx, |shown, cx| {
                shown.from = shown.light.take();
                shown.light = wanted;
                shown.turn += 1;
                cx.notify();
            });
        }
    }

    let (light, from, turn) = {
        let shown = shown.read(cx);
        (shown.light.clone(), shown.from.clone(), shown.turn)
    };
    let arrived = motion::enter(motion::id(key, turn), CROSSFADE, window, cx);
    if arrived >= 1. && from.is_some() {
        shown.update(cx, |shown, _| shown.from = None);
    }
    if light.is_none() && from.is_none() {
        return None;
    }
    // An opaque picture fades in over the old one; with nothing arriving, the old one fades out.
    let leaving = match light.is_some() {
        true => 1.,
        false => 1. - arrived,
    };
    Some(Faded {
        from: from.map(|image| (image, leaving)),
        light: light.map(|image| (image, arrived)),
    })
}

/// The light the playing cover casts, crossfaded between tracks; `None` while nothing is lit.
pub fn ambient(opacity: f32, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let wanted = match theme::ambient(cx) {
        None => Some(None),
        Some((artwork, spread)) => {
            match store::ambient::cast(&artwork, theme::ground(cx), spread, window, cx) {
                Cast::Pending => None,
                Cast::Nothing => Some(None),
                Cast::Light(field) => Some(Some(field)),
            }
        }
    };
    let mut faded = crossfade("window-ambient", wanted, window, cx)?;
    let ground = (opacity < 1.).then(|| {
        let shown = |field: &Option<(_, f32)>| field.as_ref().map_or(0., |field| field.1);
        let (ground, from, light) =
            see_through(opacity, 1., shown(&faded.from), shown(&faded.light));
        faded.from = faded.from.take().map(|(field, _)| (field, from));
        faded.light = faded.light.take().map(|(field, _)| (field, light));
        cx.theme().background.opacity(ground)
    });
    Some(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .when_some(ground, |layer, ground| layer.bg(ground))
            .children(faded.from.map(|(field, opacity)| stretched(field, opacity)))
            .children(
                faded
                    .light
                    .map(|(field, opacity)| stretched(field, opacity)),
            )
            .into_any_element(),
    )
}

/// How far past each edge a field is stretched: over one of its own pixels, the reach of the GPU's blending.
const OVERSCAN: f32 = 1. / 200.;

/// The field is a colour field with no shape of its own, so it is stretched rather than fitted.
///
/// Its outermost pixels blend with whatever picture sits next to it in GPUI's atlas, so they stay out of sight.
fn stretched(field: Arc<RenderImage>, opacity: f32) -> impl IntoElement {
    img(ImageSource::Render(field))
        .absolute()
        .top(relative(-OVERSCAN))
        .left(relative(-OVERSCAN))
        .size(relative(1. + 2. * OVERSCAN))
        .object_fit(ObjectFit::Fill)
        .opacity(opacity)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit::{AnyView, AppContext as _, Context, Render, StyleRefinement, TestAppContext};

    use super::*;

    /// Two frames of one pixel, 100 ms each.
    const BLINK: &[u8] = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff\
        \x21\xf9\x04\0\x0a\0\0\0\x2c\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\
        \x21\xf9\x04\0\x0a\0\0\0\x2c\0\0\0\0\x01\0\x01\0\0\x02\x02\x4c\x01\0\x3b";

    struct Counted(Rc<Cell<usize>>);

    impl Render for Counted {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.0.set(self.0.get() + 1);
            div()
        }
    }

    struct Page {
        gif: std::path::PathBuf,
        beside: AnyView,
        renders: usize,
    }

    impl Render for Page {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.renders += 1;
            let beside = self.beside.clone().cached(StyleRefinement::default());
            let source = ImageSource::from(self.gif.clone());
            div()
                .size_full()
                .child(wallpaper(source, 0, 0, 1., window, cx))
                .child(beside)
        }
    }

    #[gpui_kit::test]
    fn a_playing_gif_leaves_the_cached_views_beside_it_alone(cx: &mut TestAppContext) {
        crate::motion::tests::boot(cx);
        let gif = std::env::temp_dir().join(format!("kopuz-{}-blink.gif", std::process::id()));
        std::fs::write(&gif, BLINK).expect("a file to play");
        let beside = Rc::new(Cell::new(0));
        let (page, cx) = cx.add_window_view(|_, cx| Page {
            gif: gif.clone(),
            beside: cx.new(|_| Counted(beside.clone())).into(),
            renders: 0,
        });
        // The decoder is a real thread, and playback goes by the real clock.
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(20));
            cx.executor().advance_clock(Duration::from_millis(20));
            cx.run_until_parked();
            if page.read_with(cx, |page, _| page.renders) > 5 {
                break;
            }
        }
        std::fs::remove_file(&gif).expect("the file is still there");
        let renders = page.read_with(cx, |page, _| page.renders);
        assert!(renders > 5, "drawn {renders} times");
        assert_eq!(beside.get(), 1);
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn a_see_through_backdrop_covers_the_same_whatever_is_fading_in_it() {
        for opacity in [0.45, 0.68, 1.] {
            for share in [0.05, 0.4, 1.] {
                for (from, light) in [
                    (0., 0.),
                    (0., 0.5),
                    (0., 1.),
                    (1., 0.3),
                    (1., 1.),
                    (0.6, 0.),
                ] {
                    let (ground, old, new) = see_through(opacity, share, from, light);
                    let covered = 1. - (1. - ground) * (1. - old) * (1. - new);
                    assert!(close(covered, opacity), "{covered} of {opacity}");
                    // The arriving picture's part of what shows, which the scrim leaves `share` of.
                    assert!(close(new, opacity * share * light));
                }
            }
        }
    }

    #[test]
    fn an_opaque_backdrop_would_mix_as_the_scrim_does() {
        let scrim = 0.6;
        let (ground, _, picture) = see_through(1., 1. - scrim, 0., 1.);
        assert!(close(picture, 1. - scrim));
        assert!(close(ground, 1.));
    }
}
