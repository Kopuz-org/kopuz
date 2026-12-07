//! Material 3 Expressive tokens: 10-step shape scale, dual emphasized typography, spring physics, and vector geometry.

use std::f32::consts::TAU;
use std::time::Duration;

use gpui_kit::base::motion::Spring;
use gpui_kit::{FontWeight, Path, PathBuilder, Pixels, Point, Rems, Window, point, px, rems};

/// Scale factor relative to the 16px baseline rem, so M3 Expressive geometry tracks UI scale and Android fontScale.
pub fn rem_scale(window: &Window) -> f32 {
    (f32::from(window.rem_size()) / 16.0).clamp(0.75, 1.5)
}

/// Official Material 3 Expressive 10-step corner scale, resolved in logical pixels at the window's rem scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeScale {
    pub none: Pixels,
    pub extra_small: Pixels,
    pub small: Pixels,
    pub medium: Pixels,
    pub large: Pixels,
    pub large_increased: Pixels,
    pub extra_large: Pixels,
    pub extra_large_increased: Pixels,
    pub extra_extra_large: Pixels,
}

impl ShapeScale {
    /// Unscaled 1x dp reference tokens from the Material 3 Expressive spec.
    pub const BASE: Self = Self {
        none: px(0.),
        extra_small: px(4.),
        small: px(8.),
        medium: px(12.),
        large: px(16.),
        large_increased: px(20.),
        extra_large: px(28.),
        extra_large_increased: px(32.),
        extra_extra_large: px(48.),
    };

    /// Corner tokens scaled to the active interface / font scale.
    pub fn scaled(scale: f32) -> Self {
        let s = scale.clamp(0.75, 1.5);
        Self {
            none: px(0.),
            extra_small: px(4. * s),
            small: px(8. * s),
            medium: px(12. * s),
            large: px(16. * s),
            large_increased: px(20. * s),
            extra_large: px(28. * s),
            extra_large_increased: px(32. * s),
            extra_extra_large: px(48. * s),
        }
    }

    /// Corner tokens resolved against `window`'s current rem size.
    pub fn of(window: &Window) -> Self {
        Self::scaled(rem_scale(window))
    }

    /// Full pill / circular radius for a control of `extent`.
    pub fn full(extent: Pixels) -> Pixels {
        extent / 2.
    }
}

/// Official Material 3 Expressive dual type scale (baseline + emphasized roles).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeRole {
    DisplayLarge,
    DisplayMedium,
    DisplaySmall,
    HeadlineLarge,
    HeadlineMedium,
    HeadlineSmall,
    TitleLarge,
    TitleMedium,
    TitleSmall,
    BodyLarge,
    BodyMedium,
    BodySmall,
    LabelLarge,
    LabelMedium,
    LabelSmall,
}

/// Resolved typography metrics in rems so every role scales cleanly with UI scale and Android fontScale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypeStyle {
    pub size: Rems,
    pub line_height: Rems,
    pub weight: FontWeight,
}

impl TypeRole {
    /// Baseline Material 3 type metrics.
    pub const fn baseline(self) -> TypeStyle {
        match self {
            Self::DisplayLarge => TypeStyle {
                size: rems(57. / 16.),
                line_height: rems(64. / 16.),
                weight: FontWeight::NORMAL,
            },
            Self::DisplayMedium => TypeStyle {
                size: rems(45. / 16.),
                line_height: rems(52. / 16.),
                weight: FontWeight::NORMAL,
            },
            Self::DisplaySmall => TypeStyle {
                size: rems(36. / 16.),
                line_height: rems(44. / 16.),
                weight: FontWeight::NORMAL,
            },
            Self::HeadlineLarge => TypeStyle {
                size: rems(32. / 16.),
                line_height: rems(40. / 16.),
                weight: FontWeight::NORMAL,
            },
            Self::HeadlineMedium => TypeStyle {
                size: rems(28. / 16.),
                line_height: rems(36. / 16.),
                weight: FontWeight::NORMAL,
            },
            Self::HeadlineSmall => TypeStyle {
                size: rems(24. / 16.),
                line_height: rems(32. / 16.),
                weight: FontWeight::NORMAL,
            },
            Self::TitleLarge => TypeStyle {
                size: rems(22. / 16.),
                line_height: rems(28. / 16.),
                weight: FontWeight::NORMAL,
            },
            Self::TitleMedium => TypeStyle {
                size: rems(1.),
                line_height: rems(24. / 16.),
                weight: FontWeight::MEDIUM,
            },
            Self::TitleSmall => TypeStyle {
                size: rems(14. / 16.),
                line_height: rems(20. / 16.),
                weight: FontWeight::MEDIUM,
            },
            Self::BodyLarge => TypeStyle {
                size: rems(1.),
                line_height: rems(24. / 16.),
                weight: FontWeight::NORMAL,
            },
            Self::BodyMedium => TypeStyle {
                size: rems(14. / 16.),
                line_height: rems(20. / 16.),
                weight: FontWeight::NORMAL,
            },
            Self::BodySmall => TypeStyle {
                size: rems(12. / 16.),
                line_height: rems(1.),
                weight: FontWeight::NORMAL,
            },
            Self::LabelLarge => TypeStyle {
                size: rems(14. / 16.),
                line_height: rems(20. / 16.),
                weight: FontWeight::MEDIUM,
            },
            Self::LabelMedium => TypeStyle {
                size: rems(12. / 16.),
                line_height: rems(1.),
                weight: FontWeight::MEDIUM,
            },
            Self::LabelSmall => TypeStyle {
                size: rems(11. / 16.),
                line_height: rems(1.),
                weight: FontWeight::MEDIUM,
            },
        }
    }

    /// Material 3 Expressive emphasized type metrics (bolder weights for editorial hierarchy).
    pub const fn emphasized(self) -> TypeStyle {
        let base = self.baseline();
        let weight = match self {
            Self::DisplayLarge | Self::DisplayMedium | Self::DisplaySmall => FontWeight::EXTRA_BOLD,
            Self::HeadlineLarge | Self::HeadlineMedium | Self::HeadlineSmall => FontWeight::BOLD,
            Self::TitleLarge | Self::TitleMedium | Self::TitleSmall => FontWeight::SEMIBOLD,
            Self::BodyLarge | Self::BodyMedium | Self::BodySmall => FontWeight::MEDIUM,
            Self::LabelLarge | Self::LabelMedium | Self::LabelSmall => FontWeight::BOLD,
        };
        TypeStyle { weight, ..base }
    }
}

/// The six official Material 3 Expressive spring physics tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpringToken {
    /// Small interactive components (switches, button shape morphs, slider handle): stiffness 800, damping 0.6.
    FastSpatial,
    /// Medium transitions (nav pill, artwork scale, sheets): stiffness 380, damping 0.8.
    DefaultSpatial,
    /// Large structural transitions: stiffness 200, damping 0.8.
    SlowSpatial,
    /// Fast color/opacity changes (zero overshoot): stiffness 3800, damping 1.0.
    FastEffects,
    /// Standard color/opacity changes (zero overshoot): stiffness 1600, damping 1.0.
    DefaultEffects,
    /// Slow color/opacity changes (zero overshoot): stiffness 800, damping 1.0.
    SlowEffects,
}

impl SpringToken {
    /// Exact `(stiffness, damping_ratio)` parameters from the Material 3 Expressive MotionScheme.
    pub const fn params(self) -> (f32, f32) {
        match self {
            Self::FastSpatial => (800.0, 0.6),
            Self::DefaultSpatial => (380.0, 0.8),
            Self::SlowSpatial => (200.0, 0.8),
            Self::FastEffects => (3800.0, 1.0),
            Self::DefaultEffects => (1600.0, 1.0),
            Self::SlowEffects => (800.0, 1.0),
        }
    }

    /// Convert to GPUI's physical `Spring`, honoring `motion_scale` (<= 0 snaps immediately).
    pub fn spring(self, motion_scale: f32, epsilon: f32) -> Spring {
        let (stiffness, damping) = self.params();
        if motion_scale <= 0.0 || !motion_scale.is_finite() {
            return Spring::new(Duration::ZERO)
                .with_damping(damping)
                .with_epsilon(epsilon);
        }
        // `gpui_base::motion::Spring` computes omega = TAU / response, so stiffness = omega^2.
        let response_secs = (TAU / stiffness.sqrt()) * motion_scale;
        Spring::new(Duration::from_secs_f32(response_secs.max(1e-4)))
            .with_damping(damping)
            .with_epsilon(epsilon)
    }
}

/// Build a stroked Material 3 Expressive wavy line path (used by wavy sliders and wavy linear progress).
///
/// When `amplitude` is near zero the path degrades smoothly into a flat rounded stroke.
pub fn wavy_path(
    origin: Point<Pixels>,
    width: Pixels,
    center_y: Pixels,
    thickness: Pixels,
    amplitude: Pixels,
    wavelength: Pixels,
    phase: f32,
) -> Option<Path<Pixels>> {
    let w = f32::from(width);
    let thick = f32::from(thickness).max(1.0);
    if w <= 0.5 {
        return None;
    }
    let amp = f32::from(amplitude).max(0.0);
    let lambda = f32::from(wavelength).max(8.0);
    let half = thick * 0.5;
    let x0 = f32::from(origin.x) + half;
    let x1 = (f32::from(origin.x) + w - half).max(x0 + 0.5);
    let span = x1 - x0;
    let cy = f32::from(origin.y) + f32::from(center_y);

    // Taper wave amplitude gently at both ends so the wave meets the track cap and handle gap cleanly.
    let mut builder = PathBuilder::stroke(px(thick));
    let steps = ((span / 2.5).ceil() as usize).clamp(8, 180);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = x0 + span * t;
        let y = if amp < 0.05 {
            cy
        } else {
            let edge_fade = (t * 8.0).min(1.0) * ((1.0 - t) * 8.0).min(1.0);
            let angle = (x - x0) / lambda * TAU - phase * TAU;
            cy + amp * edge_fade * angle.sin()
        };
        let pt = point(px(x), px(y));
        if i == 0 {
            builder.move_to(pt);
        } else {
            builder.line_to(pt);
        }
    }
    builder.build().ok()
}

/// Build a filled Material 3 Expressive morphing loader polygon (Soft Burst -> Clover -> Pentagon -> Scallop).
///
/// `phase` runs in `0.0..1.0` across a full shape cycle and rotates smoothly as it morphs.
pub fn morph_shape_path(center: Point<Pixels>, radius: Pixels, phase: f32) -> Option<Path<Pixels>> {
    let r = f32::from(radius);
    if r <= 1.0 {
        return None;
    }
    // Four canonical expressive shapes expressed as radial harmonic descriptors `(lobes, depth)`.
    const SHAPES: [(f32, f32); 4] = [
        (8.0, 0.14), // 8-scallop Cookie / Soft Burst
        (4.0, 0.20), // 4-leaf Clover
        (5.0, 0.12), // Rounded Pentagon
        (6.0, 0.16), // 6-petal Scallop
    ];
    let wrapped = phase.rem_euclid(1.0);
    let scaled = wrapped * SHAPES.len() as f32;
    let idx = (scaled.floor() as usize) % SHAPES.len();
    let next = (idx + 1) % SHAPES.len();
    let local = scaled.fract();
    // Smoothstep blend so each iconic shape briefly holds before morphing to the next.
    let blend = local * local * (3.0 - 2.0 * local);
    let (lobe_a, amp_a) = SHAPES[idx];
    let (lobe_b, amp_b) = SHAPES[next];
    let rotation = wrapped * TAU;

    let samples = 72usize;
    let mut points = Vec::with_capacity(samples);
    let cx = f32::from(center.x);
    let cy = f32::from(center.y);
    for i in 0..samples {
        let theta = (i as f32 / samples as f32) * TAU;
        let radius_a = 1.0 + amp_a * (lobe_a * theta).cos();
        let radius_b = 1.0 + amp_b * (lobe_b * theta).cos();
        let rad = r * (radius_a + (radius_b - radius_a) * blend) / (1.0 + amp_a.max(amp_b));
        let angle = theta + rotation;
        points.push(point(
            px(cx + rad * angle.cos()),
            px(cy + rad * angle.sin()),
        ));
    }
    let mut builder = PathBuilder::fill();
    builder.add_polygon(&points, true);
    builder.build().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_scale_follows_the_10_step_expressive_spec() {
        let s = ShapeScale::BASE;
        assert_eq!(s.none, px(0.));
        assert_eq!(s.extra_small, px(4.));
        assert_eq!(s.small, px(8.));
        assert_eq!(s.medium, px(12.));
        assert_eq!(s.large, px(16.));
        assert_eq!(s.large_increased, px(20.));
        assert_eq!(s.extra_large, px(28.));
        assert_eq!(s.extra_large_increased, px(32.));
        assert_eq!(s.extra_extra_large, px(48.));
        assert_eq!(ShapeScale::full(px(40.)), px(20.));
    }

    #[test]
    fn spring_tokens_match_published_material_3_expressive_parameters() {
        assert_eq!(SpringToken::FastSpatial.params(), (800.0, 0.6));
        assert_eq!(SpringToken::DefaultSpatial.params(), (380.0, 0.8));
        assert_eq!(SpringToken::SlowSpatial.params(), (200.0, 0.8));
        assert_eq!(SpringToken::FastEffects.params(), (3800.0, 1.0));
        assert_eq!(SpringToken::DefaultEffects.params(), (1600.0, 1.0));
        assert_eq!(SpringToken::SlowEffects.params(), (800.0, 1.0));
    }

    #[test]
    fn wavy_and_morph_paths_build_cleanly() {
        let wave = wavy_path(
            point(px(0.), px(0.)),
            px(120.),
            px(10.),
            px(6.),
            px(3.),
            px(28.),
            0.25,
        );
        assert!(wave.is_some());
        let flat = wavy_path(
            point(px(0.), px(0.)),
            px(120.),
            px(10.),
            px(6.),
            px(0.),
            px(28.),
            0.0,
        );
        assert!(flat.is_some());
        let loader = morph_shape_path(point(px(24.), px(24.)), px(20.), 0.35);
        assert!(loader.is_some());
    }
}
