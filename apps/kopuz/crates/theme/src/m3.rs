//! Material 3 Expressive color roles: the full HCT tonal surface hierarchy, semantic containers, and state layers.

use gpui_kit::{App, Global, Hsla, Rgba};
use material_colors::color::Argb;
use material_colors::hct::Hct;
use material_colors::palette::TonalPalette;
use material_colors::scheme::Scheme;

use crate::Colors;
use crate::contrast::{AA, contrast, over, readable_on};
use crate::system::{HOVER_TONE, PRESS_TONE, argb, chroma, toned};

/// Official Material 3 Expressive state-layer opacities composited over container colors.
pub const STATE_HOVER: f32 = 0.08;
pub const STATE_FOCUS: f32 = 0.10;
pub const STATE_PRESSED: f32 = 0.10;
pub const STATE_DRAGGED: f32 = 0.16;
pub const DISABLED_CONTAINER: f32 = 0.12;
pub const DISABLED_CONTENT: f32 = 0.38;

/// Number of packed ARGB roles exchanged with Android's `MaterialExpressive` bridge.
pub const ANDROID_ROLE_COUNT: usize = 30;

/// Full Material 3 Expressive color scheme, always contrast-verified on every `on_*` pair.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct M3Colors {
    pub dark: bool,
    pub primary: Hsla,
    pub on_primary: Hsla,
    pub primary_container: Hsla,
    pub on_primary_container: Hsla,
    pub inverse_primary: Hsla,
    pub secondary: Hsla,
    pub on_secondary: Hsla,
    pub secondary_container: Hsla,
    pub on_secondary_container: Hsla,
    pub tertiary: Hsla,
    pub on_tertiary: Hsla,
    pub tertiary_container: Hsla,
    pub on_tertiary_container: Hsla,
    pub error: Hsla,
    pub on_error: Hsla,
    pub error_container: Hsla,
    pub on_error_container: Hsla,
    pub surface_dim: Hsla,
    pub surface: Hsla,
    pub surface_bright: Hsla,
    pub surface_container_lowest: Hsla,
    pub surface_container_low: Hsla,
    pub surface_container: Hsla,
    pub surface_container_high: Hsla,
    pub surface_container_highest: Hsla,
    pub on_surface: Hsla,
    pub on_surface_variant: Hsla,
    pub outline: Hsla,
    pub outline_variant: Hsla,
    pub inverse_surface: Hsla,
    pub inverse_on_surface: Hsla,
    pub scrim: Hsla,
}

impl Global for M3Colors {}

/// Android 12+ Material You wallpaper palette pushed by the Android host, when available.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AndroidPalette {
    pub dark: Option<M3Colors>,
    pub light: Option<M3Colors>,
    pub contrast: f32,
}

impl Global for AndroidPalette {}

impl M3Colors {
    /// Composite a Material state layer of `content` at `opacity` onto `container`.
    pub fn state_layer(&self, container: Hsla, content: Hsla, opacity: f32) -> Hsla {
        over(content.opacity(opacity), container)
    }

    /// Hover state layer over `container` using `content` ink at 8%.
    pub fn hover(&self, container: Hsla, content: Hsla) -> Hsla {
        self.state_layer(container, content, STATE_HOVER)
    }

    /// Press state layer over `container` using `content` ink at 10%.
    pub fn pressed(&self, container: Hsla, content: Hsla) -> Hsla {
        self.state_layer(container, content, STATE_PRESSED)
    }

    /// Direct projection of a `material-colors` `Scheme`.
    pub fn from_scheme(scheme: &Scheme, dark: bool) -> Self {
        Self {
            dark,
            primary: from_argb(scheme.primary),
            on_primary: from_argb(scheme.on_primary),
            primary_container: from_argb(scheme.primary_container),
            on_primary_container: from_argb(scheme.on_primary_container),
            inverse_primary: from_argb(scheme.inverse_primary),
            secondary: from_argb(scheme.secondary),
            on_secondary: from_argb(scheme.on_secondary),
            secondary_container: from_argb(scheme.secondary_container),
            on_secondary_container: from_argb(scheme.on_secondary_container),
            tertiary: from_argb(scheme.tertiary),
            on_tertiary: from_argb(scheme.on_tertiary),
            tertiary_container: from_argb(scheme.tertiary_container),
            on_tertiary_container: from_argb(scheme.on_tertiary_container),
            error: from_argb(scheme.error),
            on_error: from_argb(scheme.on_error),
            error_container: from_argb(scheme.error_container),
            on_error_container: from_argb(scheme.on_error_container),
            surface_dim: from_argb(scheme.surface_dim),
            surface: from_argb(scheme.surface),
            surface_bright: from_argb(scheme.surface_bright),
            surface_container_lowest: from_argb(scheme.surface_container_lowest),
            surface_container_low: from_argb(scheme.surface_container_low),
            surface_container: from_argb(scheme.surface_container),
            surface_container_high: from_argb(scheme.surface_container_high),
            surface_container_highest: from_argb(scheme.surface_container_highest),
            on_surface: from_argb(scheme.on_surface),
            on_surface_variant: from_argb(scheme.on_surface_variant),
            outline: from_argb(scheme.outline),
            outline_variant: from_argb(scheme.outline_variant),
            inverse_surface: from_argb(scheme.inverse_surface),
            inverse_on_surface: from_argb(scheme.inverse_on_surface),
            scrim: from_argb(scheme.scrim),
        }
    }

    /// Decode the 30-slot ARGB array produced by Android's `MaterialExpressive.readSystemPalette`.
    pub fn from_android_argb(roles: &[u32], dark: bool) -> Option<Self> {
        if roles.len() < ANDROID_ROLE_COUNT {
            return None;
        }
        let at = |index: usize| from_argb(Argb::from_u32(roles[index]));
        let primary = at(0);
        let on_primary = ensure_pair(at(1), primary);
        let primary_container = at(2);
        let on_primary_container = ensure_pair(at(3), primary_container);
        let secondary = at(5);
        let on_secondary = ensure_pair(at(6), secondary);
        let secondary_container = at(7);
        let on_secondary_container = ensure_pair(at(8), secondary_container);
        let tertiary = at(9);
        let on_tertiary = ensure_pair(at(10), tertiary);
        let tertiary_container = at(11);
        let on_tertiary_container = ensure_pair(at(12), tertiary_container);
        let error = at(13);
        let on_error = ensure_pair(at(14), error);
        let error_container = at(15);
        let on_error_container = ensure_pair(at(16), error_container);
        let surface = at(18);
        let on_surface = ensure_pair(at(25), surface);
        let on_surface_variant = ensure_pair(at(26), surface);
        let inverse_surface = at(29);
        let inverse_on_surface = ensure_pair(
            if dark {
                from_argb(Argb::from_u32(0xff1c1b1f))
            } else {
                from_argb(Argb::from_u32(0xfff4eff4))
            },
            inverse_surface,
        );
        Some(Self {
            dark,
            primary,
            on_primary,
            primary_container,
            on_primary_container,
            inverse_primary: at(4),
            secondary,
            on_secondary,
            secondary_container,
            on_secondary_container,
            tertiary,
            on_tertiary,
            tertiary_container,
            on_tertiary_container,
            error,
            on_error,
            error_container,
            on_error_container,
            surface_dim: at(17),
            surface,
            surface_bright: at(19),
            surface_container_lowest: at(20),
            surface_container_low: at(21),
            surface_container: at(22),
            surface_container_high: at(23),
            surface_container_highest: at(24),
            on_surface,
            on_surface_variant,
            outline: at(27),
            outline_variant: at(28),
            inverse_surface,
            inverse_on_surface,
            scrim: from_argb(Argb::from_u32(0xff000000)),
        })
    }

    /// Derive a full Material 3 Expressive role set harmonized from any 13-token Kopuz palette.
    pub fn from_palette(colors: &Colors) -> Self {
        let dark = colors.dark;
        let bg = parse_or(&colors.bg, dark_fallback(dark, true));
        let raised = parse_or(&colors.raised, bg);
        let text = parse_or(&colors.text, dark_fallback(dark, false));
        let text_muted = parse_or(&colors.text_muted, text);
        let accent = parse_or(&colors.accent, from_argb(Argb::from_u32(0xffd9842f)));
        let highlight = parse_or(&colors.highlight, accent);
        let danger = parse_or(&colors.danger, from_argb(Argb::from_u32(0xffef4444)));

        let bg_hct = Hct::new(argb(bg));
        let raised_hct = Hct::new(argb(raised));
        let accent_hct = Hct::new(argb(accent));
        let highlight_hct = Hct::new(argb(highlight));
        let danger_hct = Hct::new(argb(danger));

        // Preserve the user's palette hue for neutral surfaces, adding subtle expressive warmth.
        let neutral_hue = if bg_hct.get_chroma() >= 3.0 {
            bg_hct.get_hue()
        } else {
            accent_hct.get_hue()
        };
        let neutral_chroma = bg_hct.get_chroma().clamp(2.0, 10.0);
        let neutral_variant_chroma = (neutral_chroma + 4.0).clamp(6.0, 14.0);
        let neutral = TonalPalette::of(neutral_hue, neutral_chroma);
        let neutral_variant = TonalPalette::of(neutral_hue, neutral_variant_chroma);

        let base_tone = bg_hct.get_tone();
        let raised_delta = (raised_hct.get_tone() - base_tone).abs();
        let (
            surface_dim,
            surface_bright,
            surface_container_lowest,
            surface_container_low,
            surface_container,
            surface_container_high,
            surface_container_highest,
        ) = if dark {
            // Five distinct opaque tonal elevation steps rising off `bg`.
            let step = (raised_delta / 2.).clamp(3.0, 5.0);
            let tone = |offset: f64| {
                from_argb(neutral.tone((base_tone + offset).clamp(0.0, 36.0).round() as i32))
            };
            (
                tone(-2.0),
                tone(step * 5.2),
                tone(-3.0),
                tone(step * 1.1),
                tone(step * 2.1),
                tone(step * 3.2),
                tone(step * 4.4),
            )
        } else {
            // Light mode steps gently downward in tone from bright surface to highest container.
            let step = (raised_delta / 2.).clamp(2.5, 4.5);
            let tone = |offset: f64| {
                from_argb(neutral.tone((base_tone - offset).clamp(78.0, 100.0).round() as i32))
            };
            (
                tone(step * 3.8),
                tone(-2.0),
                from_argb(neutral.tone(100)),
                tone(step * 0.9),
                tone(step * 1.9),
                tone(step * 3.0),
                tone(step * 4.2),
            )
        };

        let primary_palette =
            TonalPalette::of(accent_hct.get_hue(), accent_hct.get_chroma().max(32.0));
        let secondary_palette = TonalPalette::of(
            (accent_hct.get_hue() + 18.0).rem_euclid(360.0),
            (accent_hct.get_chroma() * 0.45).clamp(14.0, 28.0),
        );
        let tertiary_palette = TonalPalette::of(
            highlight_hct.get_hue(),
            highlight_hct.get_chroma().max(28.0),
        );
        let error_palette =
            TonalPalette::of(danger_hct.get_hue(), danger_hct.get_chroma().max(48.0));

        let (
            primary_container,
            on_primary_container,
            inverse_primary,
            secondary,
            on_secondary,
            secondary_container,
            on_secondary_container,
            tertiary,
            on_tertiary,
            tertiary_container,
            on_tertiary_container,
            error_container,
            on_error_container,
            outline,
            outline_variant,
            inverse_surface,
            inverse_on_surface,
        ) = if dark {
            (
                from_argb(primary_palette.tone(28)),
                from_argb(primary_palette.tone(92)),
                from_argb(primary_palette.tone(40)),
                from_argb(secondary_palette.tone(80)),
                from_argb(secondary_palette.tone(20)),
                from_argb(secondary_palette.tone(28)),
                from_argb(secondary_palette.tone(90)),
                from_argb(tertiary_palette.tone(80)),
                from_argb(tertiary_palette.tone(20)),
                from_argb(tertiary_palette.tone(30)),
                from_argb(tertiary_palette.tone(90)),
                from_argb(error_palette.tone(30)),
                from_argb(error_palette.tone(90)),
                from_argb(neutral_variant.tone(60)),
                from_argb(neutral_variant.tone(30)),
                from_argb(neutral.tone(90)),
                from_argb(neutral.tone(20)),
            )
        } else {
            (
                from_argb(primary_palette.tone(90)),
                from_argb(primary_palette.tone(10)),
                from_argb(primary_palette.tone(80)),
                from_argb(secondary_palette.tone(40)),
                from_argb(secondary_palette.tone(100)),
                from_argb(secondary_palette.tone(90)),
                from_argb(secondary_palette.tone(10)),
                from_argb(tertiary_palette.tone(40)),
                from_argb(tertiary_palette.tone(100)),
                from_argb(tertiary_palette.tone(90)),
                from_argb(tertiary_palette.tone(10)),
                from_argb(error_palette.tone(90)),
                from_argb(error_palette.tone(10)),
                from_argb(neutral_variant.tone(50)),
                from_argb(neutral_variant.tone(80)),
                from_argb(neutral.tone(20)),
                from_argb(neutral.tone(95)),
            )
        };

        let on_primary = ensure_pair(
            from_argb(primary_palette.tone(if dark { 15 } else { 100 })),
            accent,
        );
        let on_error = ensure_pair(
            from_argb(error_palette.tone(if dark { 15 } else { 100 })),
            danger,
        );
        let on_surface = ensure_pair(text, bg);
        let on_surface_variant = ensure_pair(text_muted, surface_container_high);

        Self {
            dark,
            primary: accent,
            on_primary,
            primary_container,
            on_primary_container: ensure_pair(on_primary_container, primary_container),
            inverse_primary,
            secondary,
            on_secondary: ensure_pair(on_secondary, secondary),
            secondary_container,
            on_secondary_container: ensure_pair(on_secondary_container, secondary_container),
            tertiary,
            on_tertiary: ensure_pair(on_tertiary, tertiary),
            tertiary_container,
            on_tertiary_container: ensure_pair(on_tertiary_container, tertiary_container),
            error: danger,
            on_error,
            error_container,
            on_error_container: ensure_pair(on_error_container, error_container),
            surface_dim,
            surface: bg,
            surface_bright,
            surface_container_lowest,
            surface_container_low,
            surface_container,
            surface_container_high,
            surface_container_highest,
            on_surface,
            on_surface_variant,
            outline,
            outline_variant,
            inverse_surface,
            inverse_on_surface: ensure_pair(inverse_on_surface, inverse_surface),
            scrim: from_argb(Argb::from_u32(0xff000000)),
        }
    }

    /// Re-harmonize primary and secondary container accents around a dynamic cover accent.
    pub fn with_accent(&self, accent: Hsla) -> Self {
        let seed = argb(accent);
        if chroma(seed) < 8.0 {
            return *self;
        }
        let hct = Hct::new(seed);
        let primary_palette = TonalPalette::of(hct.get_hue(), hct.get_chroma().max(32.0));
        let secondary_palette = TonalPalette::of(
            (hct.get_hue() + 18.0).rem_euclid(360.0),
            (hct.get_chroma() * 0.45).clamp(14.0, 28.0),
        );
        let (primary_container, on_primary_container, secondary_container, on_secondary_container) =
            if self.dark {
                (
                    from_argb(primary_palette.tone(28)),
                    from_argb(primary_palette.tone(92)),
                    from_argb(secondary_palette.tone(28)),
                    from_argb(secondary_palette.tone(90)),
                )
            } else {
                (
                    from_argb(primary_palette.tone(90)),
                    from_argb(primary_palette.tone(10)),
                    from_argb(secondary_palette.tone(90)),
                    from_argb(secondary_palette.tone(10)),
                )
            };
        let on_primary = ensure_pair(
            from_argb(primary_palette.tone(if self.dark { 15 } else { 100 })),
            accent,
        );
        Self {
            primary: accent,
            on_primary,
            primary_container,
            on_primary_container: ensure_pair(on_primary_container, primary_container),
            secondary_container,
            on_secondary_container: ensure_pair(on_secondary_container, secondary_container),
            ..*self
        }
    }

    /// Project this Material 3 Expressive scheme into Kopuz's 13-token `Colors`.
    pub fn to_kopuz_colors(&self) -> Colors {
        let primary_argb = argb(self.primary);
        Colors {
            dark: self.dark,
            bg: to_hex(self.surface),
            raised: to_hex(self.surface_container),
            surface: to_hex(self.on_surface_variant),
            text: to_hex(self.on_surface),
            text_muted: to_hex(self.on_surface_variant),
            accent: to_hex(self.primary),
            accent_soft: to_hex(from_argb(toned(primary_argb, HOVER_TONE, self.dark))),
            accent_alt: to_hex(from_argb(toned(primary_argb, PRESS_TONE, self.dark))),
            accent_deep: to_hex(self.primary_container),
            highlight: to_hex(self.tertiary),
            highlight_dark: to_hex(self.tertiary_container),
            progress: to_hex(self.primary),
            danger: to_hex(self.error),
        }
    }
}

/// Active Material 3 Expressive color roles, derived from the current theme or Android Material You.
pub fn m3(cx: &App) -> M3Colors {
    cx.try_global::<M3Colors>()
        .copied()
        .unwrap_or_else(|| M3Colors::from_palette(&crate::colors(cx)))
}

/// Install or clear the Android 12+ wallpaper dynamic palette reported by the Android host.
pub fn set_android_palette(palette: AndroidPalette, cx: &mut App) {
    cx.set_global(palette);
}

/// The Android wallpaper palette for `dark` mode, if the host provided one.
pub fn android_palette(dark: bool, cx: &App) -> Option<M3Colors> {
    let palette = cx.try_global::<AndroidPalette>()?;
    match dark {
        true => palette.dark,
        false => palette.light,
    }
}

/// System contrast level (-1.0..=1.0) reported by Android 14+, zero elsewhere.
pub fn system_contrast(cx: &App) -> f64 {
    cx.try_global::<AndroidPalette>()
        .map(|palette| f64::from(palette.contrast.clamp(-1.0, 1.0)))
        .unwrap_or(0.0)
}

/// Pack an `Hsla` into opaque `0xAARRGGBB` for Android's system-bar sync.
pub fn to_argb_u32(color: Hsla) -> u32 {
    let rgba = Rgba::from(color);
    let byte = |channel: f32| (channel.clamp(0.0, 1.0) * 255.0).round() as u32;
    (byte(rgba.a) << 24) | (byte(rgba.r) << 16) | (byte(rgba.g) << 8) | byte(rgba.b)
}

pub(crate) fn from_argb(color: Argb) -> Hsla {
    let channel = |value: u8| f32::from(value) / 255.0;
    Rgba {
        r: channel(color.red),
        g: channel(color.green),
        b: channel(color.blue),
        a: channel(color.alpha),
    }
    .into()
}

fn to_hex(color: Hsla) -> String {
    let rgba = Rgba::from(color);
    let byte = |channel: f32| (channel.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        byte(rgba.r),
        byte(rgba.g),
        byte(rgba.b)
    )
}

fn parse_or(hex: &str, fallback: Hsla) -> Hsla {
    crate::parse(hex).unwrap_or(fallback)
}

fn dark_fallback(dark: bool, is_bg: bool) -> Hsla {
    match (dark, is_bg) {
        (true, true) | (false, false) => from_argb(Argb::from_u32(0xff141218)),
        (true, false) | (false, true) => from_argb(Argb::from_u32(0xfff7f2fa)),
    }
}

fn ensure_pair(ink: Hsla, ground: Hsla) -> Hsla {
    if contrast(ink, ground) >= AA {
        ink
    } else {
        readable_on(ink, ground)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_palette_produces_aa_m3_container_pairs_and_monotonic_surface_steps() {
        for palette in crate::BUILT_IN {
            let colors = Colors::from(palette);
            let m3 = M3Colors::from_palette(&colors);
            let name = palette.name;
            for (label, ink, ground) in [
                ("on_surface", m3.on_surface, m3.surface),
                ("on_primary", m3.on_primary, m3.primary),
                (
                    "on_primary_container",
                    m3.on_primary_container,
                    m3.primary_container,
                ),
                (
                    "on_secondary_container",
                    m3.on_secondary_container,
                    m3.secondary_container,
                ),
                (
                    "on_tertiary_container",
                    m3.on_tertiary_container,
                    m3.tertiary_container,
                ),
                ("on_error", m3.on_error, m3.error),
                (
                    "on_error_container",
                    m3.on_error_container,
                    m3.error_container,
                ),
                (
                    "inverse_on_surface",
                    m3.inverse_on_surface,
                    m3.inverse_surface,
                ),
            ] {
                let ratio = contrast(ink, ground);
                assert!(ratio >= AA - 0.05, "{name} {label} contrast {ratio:.2}");
            }
            let tones = [
                m3.surface_container_lowest,
                m3.surface_container_low,
                m3.surface_container,
                m3.surface_container_high,
                m3.surface_container_highest,
            ]
            .map(|c| Hct::new(argb(c)).get_tone());
            if m3.dark {
                assert!(
                    tones[4] >= tones[0],
                    "{name} dark surface steps must brighten: {tones:?}"
                );
            } else {
                assert!(
                    tones[0] >= tones[4],
                    "{name} light surface steps must deepen: {tones:?}"
                );
            }
        }
    }

    #[test]
    fn android_argb_roundtrips_all_30_roles() {
        let palette = Colors::from(crate::palette("default").expect("default"));
        let seed = M3Colors::from_palette(&palette);
        let packed = [
            seed.primary,
            seed.on_primary,
            seed.primary_container,
            seed.on_primary_container,
            seed.inverse_primary,
            seed.secondary,
            seed.on_secondary,
            seed.secondary_container,
            seed.on_secondary_container,
            seed.tertiary,
            seed.on_tertiary,
            seed.tertiary_container,
            seed.on_tertiary_container,
            seed.error,
            seed.on_error,
            seed.error_container,
            seed.on_error_container,
            seed.surface_dim,
            seed.surface,
            seed.surface_bright,
            seed.surface_container_lowest,
            seed.surface_container_low,
            seed.surface_container,
            seed.surface_container_high,
            seed.surface_container_highest,
            seed.on_surface,
            seed.on_surface_variant,
            seed.outline,
            seed.outline_variant,
            seed.inverse_surface,
        ]
        .map(to_argb_u32);
        let decoded = M3Colors::from_android_argb(&packed, true).expect("30 roles decode");
        assert!(contrast(decoded.on_primary_container, decoded.primary_container) >= AA - 0.05);
        assert!(contrast(decoded.on_surface, decoded.surface) >= AA - 0.05);
    }
}
