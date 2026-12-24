//! The accent the playing cover lends the chrome, once the *Accent from artwork* preference has had its say.

use std::time::Duration;

use gpui_kit::component::{ActiveTheme as _, Theme, ThemeColor};
use gpui_kit::{App, Hsla, Window};
use store::ambient::{Ground, Spread};
use store::layout::{Accent, Ambient};
use store::{PlayerModel, Swatches, api::ArtworkRef};

use crate::contrast::{AA_LARGE, contrast, over, readable_on};
use crate::system::{HOVER_TONE, PRESS_TONE, argb, chroma, toned};

/// How long the accent takes to travel on a track change.
pub const ACCENT_TWEEN: Duration = Duration::from_millis(600);

/// What a swatch is saturated to before chrome wears it; extraction favours mid-lightness over colour.
const WORN_SATURATION: f32 = 0.62;
/// Below this HCT chroma a cover has no colour of its own, and saturating it would invent one.
pub const CHROMA_FLOOR: f64 = 15.0;

/// What the accent resolves to, and whether it is the cover's rather than the theme's.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Resolved {
    pub accent: Hsla,
    pub cover: bool,
}

/// The one accent: the cover's when it has colour and reads on `background`, else the theme's.
pub fn resolve(theme: Hsla, vibrant: Option<Hsla>, background: Hsla, adaptive: bool) -> Resolved {
    let kept = Resolved {
        accent: theme,
        cover: false,
    };
    let Some(vibrant) = vibrant.filter(|_| adaptive) else {
        return kept;
    };
    if chroma(argb(vibrant)) < CHROMA_FLOOR {
        return kept;
    }
    let worn = lend(vibrant, background);
    // A ground the clamp cannot clear in either direction keeps the theme's own accent.
    if contrast(worn, background) < AA_LARGE {
        return kept;
    }
    Resolved {
        accent: worn,
        cover: true,
    }
}

/// What the chrome is wearing: `shown` is `None` while the theme's own accent shows.
#[derive(Debug, Default, Clone, Copy)]
pub struct Worn {
    pub shown: Option<Hsla>,
    pub cover_target: bool,
}

impl gpui_kit::Global for Worn {}

/// Write `accent` into every role the theme paints it through, leaving the surfaces alone.
pub fn wear(colors: &mut ThemeColor, accent: Hsla, background: Hsla, dark: bool) {
    let tone = |by: f64| {
        let moved = toned(argb(accent), by, dark);
        let channel = |value: u8| f32::from(value) / 255.;
        let rgba = gpui_kit::Rgba {
            r: channel(moved.red),
            g: channel(moved.green),
            b: channel(moved.blue),
            a: 1.,
        };
        Hsla::from(rgba)
    };
    let (hover, press) = (tone(HOVER_TONE), tone(PRESS_TONE));
    let wash = over(accent.opacity(0.35), background);
    colors.primary = accent;
    colors.primary_hover = hover;
    colors.primary_active = press;
    colors.ring = accent;
    colors.link = accent;
    colors.link_hover = hover;
    colors.link_active = press;
    colors.caret = accent;
    colors.button_primary = accent;
    colors.button_primary_hover = hover;
    colors.button_primary_active = press;
    colors.sidebar_primary = accent;
    colors.list_active_border = accent;
    colors.drag_border = accent;
    colors.selection = wash;
    colors.drop_target = wash;
}

/// Lay the worn accent over the theme just applied, so a recolour never flashes the theme's own.
pub fn rewear(cx: &mut App) {
    let Some(shown) = cx.try_global::<Worn>().and_then(|worn| worn.shown) else {
        return;
    };
    let theme = Theme::global_mut(cx);
    let (background, dark) = (theme.background, theme.is_dark());
    wear(&mut theme.colors, shown, background, dark);
    // The library fills its primary buttons, checkboxes and radios from this copy, made when a theme is applied.
    theme.tokens = theme.colors.into();
    Theme::sync_base(cx);
}

/// Whether the driver owns the hue: it is heading to a cover's, or System colours already are the cover's.
pub fn worn(cx: &App) -> bool {
    cx.try_global::<Worn>()
        .is_some_and(|worn| worn.cover_target)
        || on_system(cx)
}

fn on_system(cx: &App) -> bool {
    store::ConfigModel::global(cx).read(cx).config().ui.theme == crate::SYSTEM
}

/// The accent, background and appearance of the theme as it will land, for the driver to resolve against.
pub fn settled_accent(cx: &App) -> (Hsla, Hsla, bool) {
    let settled = crate::settled(cx);
    let theme = cx.theme();
    (
        crate::parse(&settled.accent).unwrap_or(theme.primary),
        crate::parse(&settled.bg).unwrap_or(theme.background),
        settled.dark,
    )
}

/// Where an accent is being asked for, which is what *sheet only* discriminates on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    /// The now-playing sheet and anything that opens with it.
    Sheet,
    /// The bar, the seek fill, the playing row: everything that is always on screen.
    Chrome,
}

impl Surface {
    /// A stable name, for the motion channel a tween on this surface is keyed by.
    pub fn key(self) -> &'static str {
        match self {
            Surface::Sheet => "sheet",
            Surface::Chrome => "chrome",
        }
    }

    pub fn allowed(self, accent: Accent) -> bool {
        match accent {
            Accent::On => true,
            Accent::SheetOnly => self == Surface::Sheet,
            Accent::Off => false,
        }
    }
}

/// One cover's colours, with no regard for the preference; extraction starts on the first call.
pub fn swatches(
    artwork: Option<&ArtworkRef>,
    window: &mut Window,
    cx: &mut App,
) -> Option<Swatches> {
    store::palette::of(artwork?, window, cx)
}

/// The accent a given cover lends, with no regard for the preference.
pub fn accent_from(
    artwork: Option<&ArtworkRef>,
    window: &mut Window,
    cx: &mut App,
) -> Option<Hsla> {
    let vibrant = swatches(artwork, window, cx)?.vibrant;
    let theme = cx.theme();
    let resolved = resolve(theme.primary, Some(vibrant), theme.background, true);
    resolved.cover.then_some(resolved.accent)
}

/// A swatch as chrome wears it: saturated to the floor, then lifted or darkened until it reads on `background`.
fn lend(color: Hsla, background: Hsla) -> Hsla {
    let saturated = Hsla {
        s: color.s.max(WORN_SATURATION),
        ..color
    };
    readable_on(saturated, background)
}

/// The accent `surface` should be wearing: the playing cover's, or `None` to stay on the theme's.
pub fn accent_for(surface: Surface, window: &mut Window, cx: &mut App) -> Option<Hsla> {
    playing(surface, cx).and_then(|artwork| accent_from(Some(&artwork), window, cx))
}

/// The wash behind `surface`: the playing cover's bulk colour rather than its liveliest.
pub fn wash_for(surface: Surface, window: &mut Window, cx: &mut App) -> Option<Hsla> {
    let artwork = playing(surface, cx)?;
    swatches(Some(&artwork), window, cx).map(|swatches| swatches.dominant)
}

/// The cover that lights the window and how far, or `None` where a preference keeps it the theme's.
pub fn ambient(cx: &App) -> Option<(ArtworkRef, Spread)> {
    // Album art's gradient is the theme itself, so neither the ambient nor the accent preference turns it off.
    if store::ConfigModel::global(cx).read(cx).config().ui.theme == crate::ALBUM_ART {
        return playing_artwork(cx).map(|artwork| (artwork, Spread::Full));
    }
    let spread = match store::layout(cx).ambient {
        Ambient::Off => return None,
        Ambient::Glow => Spread::Glow,
        Ambient::Full => Spread::Full,
    };
    playing(Surface::Chrome, cx).map(|artwork| (artwork, spread))
}

/// What that light falls on: the theme's background, and the faintest ink it has to leave readable.
pub fn ground(cx: &App) -> Ground {
    let bytes = |colour: Hsla| {
        let colour: gpui_kit::Rgba = colour.into();
        [colour.r, colour.g, colour.b].map(|channel| (channel * 255.).round() as u8)
    };
    // Mid-ease the field is rendered once, for where the theme lands, not again for every frame on the way.
    let settled = crate::settled(cx);
    let or = |hex: &str, showing: Hsla| crate::parse(hex).unwrap_or(showing);
    Ground {
        background: bytes(or(&settled.bg, cx.theme().background)),
        ink: bytes(or(&settled.text_muted, cx.theme().muted_foreground)),
        dark: settled.dark,
    }
}

fn playing(surface: Surface, cx: &App) -> Option<ArtworkRef> {
    if !surface.allowed(store::layout(cx).accent) {
        return None;
    }
    playing_artwork(cx)
}

fn playing_artwork(cx: &App) -> Option<ArtworkRef> {
    PlayerModel::global(cx)
        .read(cx)
        .track()
        .and_then(|track| track.artwork.clone())
}

#[cfg(test)]
mod tests {
    use gpui_kit::hsla;
    use material_colors::color::Argb;
    use material_colors::hct::Hct;

    use super::*;

    const AA: f32 = crate::AA;

    fn black() -> Hsla {
        hsla(0., 0., 0., 1.)
    }

    /// The orange the default theme paints, standing in for any theme accent.
    fn theme_accent() -> Hsla {
        hsla(30. / 360., 0.7, 0.5, 1.)
    }

    /// The steel blue a real cover extracted to, which read as dim and cleared only 4.12 on black.
    fn measured() -> Hsla {
        hsla(210. / 360., 0.386, 0.447, 1.)
    }

    /// A swatch at an exact HCT hue, chroma and tone.
    fn hct(hue: f64, chroma: f64, tone: f64) -> Hsla {
        let argb = Argb::from(Hct::from(hue, chroma, tone));
        let channel = |value: u8| f32::from(value) / 255.;
        gpui_kit::Rgba {
            r: channel(argb.red),
            g: channel(argb.green),
            b: channel(argb.blue),
            a: 1.,
        }
        .into()
    }

    fn parse(color: &str) -> Hsla {
        crate::parse(color).expect("a palette colour parses")
    }

    #[test]
    fn a_grey_cover_keeps_the_theme_accent() {
        let grey = hsla(0., 0.04, 0.5, 1.);
        let resolved = resolve(theme_accent(), Some(grey), black(), true);
        assert!(!resolved.cover);
        assert_eq!(resolved.accent, theme_accent());
    }

    #[test]
    fn a_near_black_tinted_cover_is_not_given_colour() {
        let tinted = hsla(0.6, 0.5, 0.08, 1.);
        assert!(chroma(argb(tinted)) < CHROMA_FLOOR);
        assert!(!resolve(theme_accent(), Some(tinted), black(), true).cover);
    }

    #[test]
    fn a_faint_but_real_colour_still_lends_it() {
        let faint = hct(260., CHROMA_FLOOR + 5., 50.);
        assert!(chroma(argb(faint)) >= CHROMA_FLOOR);
        assert!(resolve(theme_accent(), Some(faint), black(), true).cover);
    }

    #[test]
    fn the_measured_steel_blue_is_worn_louder_and_clears_aa() {
        let resolved = resolve(theme_accent(), Some(measured()), black(), true);
        assert!(resolved.cover);
        assert!(
            resolved.accent.s >= WORN_SATURATION,
            "{} is still muted",
            resolved.accent.s
        );
        assert!(contrast(resolved.accent, black()) >= AA);
    }

    #[test]
    fn a_ground_the_clamp_cannot_clear_keeps_the_theme_accent() {
        let ground = hsla(0., 0., 0.5, 1.);
        let red = hsla(0., 0.8, 0.5, 1.);
        let resolved = resolve(theme_accent(), Some(red), ground, true);
        match resolved.cover {
            true => assert!(contrast(resolved.accent, ground) >= AA_LARGE),
            false => assert_eq!(resolved.accent, theme_accent()),
        }
    }

    #[test]
    fn adaptive_off_always_returns_the_theme_accent() {
        let red = hsla(0., 0.8, 0.5, 1.);
        let resolved = resolve(theme_accent(), Some(red), black(), false);
        assert!(!resolved.cover);
        assert_eq!(resolved.accent, theme_accent());
    }

    #[test]
    fn every_built_in_palette_resolves_to_aa() {
        let swatches = [
            hsla(0., 0.8, 0.5, 1.),
            hsla(185. / 360., 0.8, 0.5, 1.),
            hsla(40. / 360., 0.9, 0.5, 1.),
            measured(),
        ];
        for palette in crate::BUILT_IN {
            let (accent, background) = (parse(palette.accent), parse(palette.bg));
            for swatch in swatches {
                let resolved = resolve(accent, Some(swatch), background, true);
                let name = palette.name;
                match resolved.cover {
                    true => assert!(
                        contrast(resolved.accent, background) >= AA - 0.01,
                        "{name} {swatch:?}"
                    ),
                    false => assert_eq!(resolved.accent, accent, "{name} {swatch:?}"),
                }
            }
        }
    }

    #[test]
    fn a_light_theme_darkens_the_accent_rather_than_brightening_it() {
        let pale = hsla(210. / 360., 0.6, 0.75, 1.);
        let resolved = resolve(theme_accent(), Some(pale), hsla(0., 0., 1., 1.), true);
        assert!(resolved.cover);
        assert!(resolved.accent.l < pale.l);
    }

    #[test]
    fn wear_patches_every_accent_role_and_nothing_else() {
        let (background, foreground, label) = (
            hsla(0., 0., 0.05, 1.),
            hsla(0., 0., 0.95, 1.),
            hsla(0., 0., 0.05, 1.),
        );
        let mut colors = ThemeColor {
            background,
            foreground,
            primary_foreground: label,
            ..ThemeColor::default()
        };
        let accent = hsla(190. / 360., 0.7, 0.5, 1.);
        wear(&mut colors, accent, background, true);
        for role in [
            colors.primary,
            colors.ring,
            colors.link,
            colors.caret,
            colors.button_primary,
            colors.sidebar_primary,
            colors.list_active_border,
            colors.drag_border,
        ] {
            assert_eq!(role, accent);
        }
        assert_eq!(colors.background, background);
        assert_eq!(colors.foreground, foreground);
        assert_eq!(colors.primary_foreground, label);
    }

    #[gpui_kit::test]
    fn a_worn_accent_reaches_what_the_library_fills_buttons_from(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            for palette in crate::BUILT_IN {
                cx.set_global(Worn::default());
                crate::apply_named(palette.name, None, cx);
                let worn = lend(hsla(80. / 360., 0.8, 0.5, 1.), cx.theme().background);
                cx.default_global::<Worn>().shown = Some(worn);
                let others = (cx.theme().tokens.button, cx.theme().tokens.popover);
                rewear(cx);

                let (theme, name) = (cx.theme(), palette.name);
                assert_eq!(theme.tokens.primary, worn.into(), "{name}");
                for fill in [
                    theme.tokens.button_primary,
                    theme.tokens.button_primary_hover,
                    theme.tokens.button_primary_active,
                ] {
                    let ratio = contrast(theme.button_primary_foreground, fill.color);
                    assert!(ratio >= AA - 0.1, "{name} {ratio}");
                }
                assert_eq!(others, (theme.tokens.button, theme.tokens.popover));
            }
        });
    }

    #[test]
    fn wear_derives_distinct_hover_and_press() {
        let background = hsla(0., 0., 0.05, 1.);
        let mut colors = ThemeColor {
            background,
            ..ThemeColor::default()
        };
        let accent = hsla(0., 0.7, 0.45, 1.);
        wear(&mut colors, accent, background, true);
        assert_ne!(colors.primary_hover, colors.primary);
        assert_ne!(colors.primary_active, colors.primary_hover);
        let on = |fill: Hsla| contrast(fill, background);
        assert!(on(colors.primary_hover) >= on(colors.primary));
        assert!(on(colors.primary_active) >= on(colors.primary_hover));
    }

    #[test]
    fn off_lends_its_accent_to_nothing() {
        assert!(!Surface::Sheet.allowed(Accent::Off));
        assert!(!Surface::Chrome.allowed(Accent::Off));
    }

    #[test]
    fn sheet_only_leaves_the_always_on_chrome_alone() {
        assert!(Surface::Sheet.allowed(Accent::SheetOnly));
        assert!(!Surface::Chrome.allowed(Accent::SheetOnly));
    }

    #[test]
    fn on_reaches_every_surface() {
        assert!(Surface::Sheet.allowed(Accent::On));
        assert!(Surface::Chrome.allowed(Accent::On));
    }

    #[test]
    fn every_surface_keys_its_own_motion_channel() {
        assert_ne!(Surface::Sheet.key(), Surface::Chrome.key());
    }
}
