//! Live audio visualizer canvas fed by `SpectrumModel`.

use std::f32::consts::TAU;

use components::lit_accent;
use gpui_kit::{
    Bounds, Context, Hsla, IntoElement, ParentElement as _, Pixels, Render, Styled as _,
    Subscription, Window, canvas, div, fill, point, px, size,
};
use store::layout::{VisualizerPlace, VisualizerStyle};
use store::{ConfigModel, LayoutModel, PlayerModel, SpectrumModel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Surface {
    Bar,
    Sheet,
}

impl Surface {
    fn shown_in(self, place: VisualizerPlace) -> bool {
        match self {
            Self::Bar => place.on_bar(),
            Self::Sheet => place.on_sheet(),
        }
    }
}

/// Isolated entity observing `SpectrumModel` so 30 fps spectrum updates redraw only the canvas.
pub(crate) struct VisualizerView {
    surface: Surface,
    _subscriptions: Vec<Subscription>,
}

impl VisualizerView {
    pub(crate) fn new(surface: Surface, cx: &mut Context<Self>) -> Self {
        let subscriptions = vec![
            cx.observe(&SpectrumModel::global(cx), |_, _, cx| cx.notify()),
            cx.observe(&LayoutModel::global(cx), |_, _, cx| cx.notify()),
            cx.observe(&ConfigModel::global(cx), |_, _, cx| cx.notify()),
            cx.observe(&PlayerModel::global(cx), |_, _, cx| cx.notify()),
        ];
        Self {
            surface,
            _subscriptions: subscriptions,
        }
    }
}

struct PaintData {
    style: VisualizerStyle,
    bands: Vec<f32>,
    waveform: Vec<f32>,
    color: Hsla,
    intensity: f32,
    surface: Surface,
}

impl Render for VisualizerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let player_prefs = &store::layout(cx).player;
        let style = player_prefs.visualizer;
        let place = player_prefs.visualizer_place;
        let intensity = (f32::from(player_prefs.visualizer_intensity.clamp(15, 100))) / 100.0;
        let active = style != VisualizerStyle::Off
            && self.surface.shown_in(place)
            && SpectrumModel::motion_allowed(cx)
            && PlayerModel::global(cx).read(cx).is_playing();
        if !active {
            return div().into_any_element();
        }
        let frame = SpectrumModel::global(cx).read(cx).frame().clone();
        if !frame.active && frame.bands.is_empty() && frame.waveform.is_empty() {
            return div().into_any_element();
        }
        let data = PaintData {
            style,
            bands: frame.bands,
            waveform: frame.waveform,
            color: lit_accent(window, cx),
            intensity,
            surface: self.surface,
        };
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .child(
                canvas(
                    move |bounds, _, _| bounds,
                    move |bounds, _, window, _| paint(bounds, &data, window),
                )
                .size_full(),
            )
            .into_any_element()
    }
}

fn paint(bounds: Bounds<Pixels>, data: &PaintData, window: &mut Window) {
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    if width <= 1.0 || height <= 1.0 {
        return;
    }
    let alpha_base = match data.surface {
        Surface::Bar => 0.22 * data.intensity,
        Surface::Sheet => 0.34 * data.intensity,
    };
    match data.style {
        VisualizerStyle::Off => {}
        VisualizerStyle::Bars => paint_bars(
            bounds,
            &data.bands,
            data.color,
            alpha_base,
            data.intensity,
            false,
            window,
        ),
        VisualizerStyle::Mirror => paint_bars(
            bounds,
            &data.bands,
            data.color,
            alpha_base,
            data.intensity,
            true,
            window,
        ),
        VisualizerStyle::Wave => paint_wave(
            bounds,
            &data.waveform,
            &data.bands,
            data.color,
            alpha_base,
            data.intensity,
            window,
        ),
        VisualizerStyle::Radial => paint_radial(
            bounds,
            &data.bands,
            data.color,
            alpha_base,
            data.intensity,
            window,
        ),
    }
}

fn clamp_unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn clamp_signed(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

fn paint_bars(
    bounds: Bounds<Pixels>,
    bands: &[f32],
    color: Hsla,
    alpha_base: f32,
    intensity: f32,
    mirror: bool,
    window: &mut Window,
) {
    if bands.is_empty() {
        return;
    }
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    let count = bands.len();
    let slot = width / count as f32;
    let bar_w = (slot * 0.62).clamp(2.0, 24.0);
    let inset = (slot - bar_w) * 0.5;
    let scale = 0.35 + 0.65 * intensity;
    let max_h = if mirror { height * 0.42 } else { height * 0.55 };
    let radius = px(bar_w * 0.5);

    for (idx, raw) in bands.iter().enumerate() {
        let level = clamp_unit(*raw);
        let h = (level * max_h * scale).max(2.0);
        let x = f32::from(bounds.origin.x) + idx as f32 * slot + inset;
        let fill_color = color.opacity((alpha_base * (0.45 + 0.55 * level)).clamp(0.04, 0.75));
        let rect = if mirror {
            let cy = f32::from(bounds.origin.y) + height * 0.5;
            Bounds::new(point(px(x), px(cy - h)), size(px(bar_w), px(h * 2.0)))
        } else {
            let y = f32::from(bounds.origin.y) + height - h;
            Bounds::new(point(px(x), px(y)), size(px(bar_w), px(h)))
        };
        window.paint_quad(fill(rect, fill_color).corner_radii(radius));
    }
}

fn paint_wave(
    bounds: Bounds<Pixels>,
    waveform: &[f32],
    bands: &[f32],
    color: Hsla,
    alpha_base: f32,
    intensity: f32,
    window: &mut Window,
) {
    let samples: Vec<f32> = if !waveform.is_empty() {
        waveform.iter().copied().map(clamp_signed).collect()
    } else if !bands.is_empty() {
        bands
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
                clamp_unit(*v) * sign
            })
            .collect()
    } else {
        return;
    };
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    let cy = f32::from(bounds.origin.y) + height * 0.5;
    let amp = height * 0.36 * (0.35 + 0.65 * intensity);
    let step = width / samples.len() as f32;
    let seg_w = (step * 0.85).clamp(2.0, 12.0);
    let radius = px(seg_w * 0.5);

    for (idx, sample) in samples.iter().enumerate() {
        let mag = sample.abs();
        let h = (mag * amp).max(2.0);
        let x = f32::from(bounds.origin.x) + idx as f32 * step;
        let y = if *sample >= 0.0 { cy - h } else { cy };
        let rect = Bounds::new(point(px(x), px(y)), size(px(seg_w), px(h.max(2.5))));
        let fill_color = color.opacity((alpha_base * (0.5 + 0.5 * mag)).clamp(0.05, 0.8));
        window.paint_quad(fill(rect, fill_color).corner_radii(radius));
    }
}

fn paint_radial(
    bounds: Bounds<Pixels>,
    bands: &[f32],
    color: Hsla,
    alpha_base: f32,
    intensity: f32,
    window: &mut Window,
) {
    if bands.is_empty() {
        return;
    }
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    let cx = f32::from(bounds.origin.x) + width * 0.5;
    let cy = f32::from(bounds.origin.y) + height * 0.5;
    let min_side = width.min(height);
    let base_r = min_side * 0.24;
    let max_reach = min_side * 0.22 * (0.35 + 0.65 * intensity);
    let count = bands.len();

    for (idx, raw) in bands.iter().enumerate() {
        let level = clamp_unit(*raw);
        let angle = (idx as f32 / count as f32) * TAU;
        let r = base_r + level * max_reach;
        let dot = (3.5 + level * (min_side * 0.022).clamp(4.0, 14.0)).clamp(3.0, 18.0);
        let x = cx + angle.cos() * r;
        let y = cy + angle.sin() * r;
        let rect = Bounds::centered_at(point(px(x), px(y)), size(px(dot), px(dot)));
        let fill_color = color.opacity((alpha_base * (0.45 + 0.55 * level)).clamp(0.05, 0.8));
        window.paint_quad(fill(rect, fill_color).corner_radii(px(dot * 0.5)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_finite_and_out_of_range_samples_are_clamped() {
        assert_eq!(clamp_unit(f32::NAN), 0.0);
        assert_eq!(clamp_unit(f32::INFINITY), 0.0);
        assert_eq!(clamp_unit(-0.5), 0.0);
        assert_eq!(clamp_unit(1.8), 1.0);
        assert_eq!(clamp_signed(f32::NAN), 0.0);
        assert_eq!(clamp_signed(-2.0), -1.0);
        assert_eq!(clamp_signed(2.0), 1.0);
    }

    #[test]
    fn visualizer_surface_matches_place_preference() {
        assert!(Surface::Sheet.shown_in(VisualizerPlace::NowPlaying));
        assert!(!Surface::Bar.shown_in(VisualizerPlace::NowPlaying));
        assert!(!Surface::Sheet.shown_in(VisualizerPlace::Bar));
        assert!(Surface::Bar.shown_in(VisualizerPlace::Bar));
        assert!(Surface::Sheet.shown_in(VisualizerPlace::Both));
        assert!(Surface::Bar.shown_in(VisualizerPlace::Both));
    }
}
