//! Opt-in GPU-accelerated live audio visualizer for the fullscreen Now Playing sheet.
//!
//! Subscribes to the daemon's `WatchSpectrum` stream only while enabled, visible on
//! an opted-in screen, and allowed by the motion setting. Dropping the stream task
//! disconnects the gRPC stream and immediately stops daemon-side PCM capture.

use futures::StreamExt as _;
use gpui_kit::{
    AnyElement, Bounds, Context, Hsla, IntoElement as _, PathBuilder, Styled as _, Task, canvas,
    fill, point, px, size,
};
use link::Link;
use store::layout::VisualizerStyle;

const BAND_COUNT: u32 = 48;
const STREAM_FPS: u32 = 30;
const ATTACK: f32 = 0.55;
const DECAY: f32 = 0.22;
const WAVE_SMOOTH: f32 = 0.50;

pub(crate) struct AudioVisualizer {
    active: bool,
    playing: bool,
    bands: Vec<f32>,
    waveform: Vec<f32>,
    level: f32,
    bass: f32,
    _stream: Option<Task<()>>,
}

impl AudioVisualizer {
    pub(crate) fn new() -> Self {
        Self {
            active: false,
            playing: false,
            bands: vec![0.0; BAND_COUNT as usize],
            waveform: vec![0.0; 64],
            level: 0.0,
            bass: 0.0,
            _stream: None,
        }
    }

    pub(crate) fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.active == active {
            return;
        }
        self.active = active;
        if active {
            self.start_stream(cx);
        } else {
            self._stream = None;
            self.playing = false;
            self.bands.fill(0.0);
            self.waveform.fill(0.0);
            self.level = 0.0;
            self.bass = 0.0;
            cx.notify();
        }
    }

    pub(crate) fn reconnect(&mut self, cx: &mut Context<Self>) {
        if self.active {
            self.start_stream(cx);
        }
    }

    fn start_stream(&mut self, cx: &mut Context<Self>) {
        let mut rx = Link::global(cx).watch_spectrum(BAND_COUNT, STREAM_FPS);
        self._stream = Some(cx.spawn(async move |this, cx| {
            while let Some(frame) = rx.next().await {
                let keep = this
                    .update(cx, |this, cx| {
                        let was_idle = !this.playing
                            && this.level < 0.002
                            && this.bass < 0.002
                            && this.bands.iter().all(|&v| v == 0.0);
                        this.ingest(&frame);
                        let now_idle = !this.playing
                            && this.level < 0.002
                            && this.bass < 0.002
                            && this.bands.iter().all(|&v| v == 0.0);
                        if !(was_idle && now_idle) {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !keep {
                    break;
                }
            }
        }));
    }

    fn ingest(&mut self, frame: &api::SpectrumFrame) {
        self.playing = frame.active;
        if self.bands.len() != frame.bands.len() && !frame.bands.is_empty() {
            self.bands.resize(frame.bands.len(), 0.0);
        }
        for (dst, &src) in self.bands.iter_mut().zip(frame.bands.iter()) {
            let target = src.clamp(0.0, 1.0);
            let alpha = if target >= *dst { ATTACK } else { DECAY };
            *dst += (target - *dst) * alpha;
            if *dst < 0.002 {
                *dst = 0.0;
            }
        }
        if self.waveform.len() != frame.waveform.len() && !frame.waveform.is_empty() {
            self.waveform.resize(frame.waveform.len(), 0.0);
        }
        for (dst, &src) in self.waveform.iter_mut().zip(frame.waveform.iter()) {
            let target = src.clamp(-1.0, 1.0);
            *dst += (target - *dst) * WAVE_SMOOTH;
        }
        let target_level = frame.level.clamp(0.0, 1.0);
        let level_alpha = if target_level >= self.level {
            ATTACK
        } else {
            DECAY
        };
        self.level += (target_level - self.level) * level_alpha;
        let target_bass = frame.bass.clamp(0.0, 1.0);
        let bass_alpha = if target_bass >= self.bass {
            ATTACK
        } else {
            DECAY
        };
        self.bass += (target_bass - self.bass) * bass_alpha;
    }

    /// Paint a non-interactive full-bleed GPU canvas layer behind sheet content.
    pub(crate) fn render_layer(
        &self,
        style: VisualizerStyle,
        scale: f32,
        accent: Hsla,
    ) -> Option<AnyElement> {
        let scale = scale.clamp(0.0, 1.0);
        if !self.active || scale <= 0.001 || (!self.playing && self.level < 0.003) {
            return None;
        }
        let bands = self.bands.clone();
        let waveform = self.waveform.clone();
        let bass = (self.bass * scale).clamp(0.0, 1.0);

        Some(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let width = f32::from(bounds.size.width);
                    let height = f32::from(bounds.size.height);
                    if width <= 4.0 || height <= 24.0 {
                        return;
                    }

                    // Soft ambient bass bloom rising from the bottom edge.
                    if bass > 0.02 {
                        let bloom_h = height * (0.18 + bass * 0.22);
                        let bloom = Bounds::new(
                            point(bounds.origin.x, bounds.origin.y + px(height - bloom_h)),
                            size(bounds.size.width, px(bloom_h)),
                        );
                        window.paint_quad(fill(bloom, accent.opacity(0.05 + bass * 0.08)));
                    }

                    if matches!(style, VisualizerStyle::Bars | VisualizerStyle::Both) {
                        paint_bars(bounds, &bands, scale, accent, window);
                    }
                    if matches!(style, VisualizerStyle::Wave | VisualizerStyle::Both) {
                        let y_center = match style {
                            VisualizerStyle::Both => 0.62,
                            _ => 0.72,
                        };
                        paint_wave(bounds, &waveform, &bands, scale, y_center, accent, window);
                    }
                },
            )
            .absolute()
            .inset_0()
            .into_any_element(),
        )
    }
}

fn paint_bars(
    bounds: Bounds<gpui_kit::Pixels>,
    bands: &[f32],
    scale: f32,
    accent: Hsla,
    window: &mut gpui_kit::Window,
) {
    if bands.is_empty() {
        return;
    }
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    let count = bands.len() as f32;
    let slot = width / count;
    let gap = (slot * 0.24).clamp(1.5, 6.0);
    let bar_w = (slot - gap).max(1.5);
    let max_bar_h = height * 0.44;
    let bottom = f32::from(bounds.origin.y) + height;

    for (index, &raw) in bands.iter().enumerate() {
        let energy = (raw * scale).clamp(0.0, 1.0);
        if energy < 0.005 {
            continue;
        }
        let bar_h = (energy * max_bar_h).max(2.0);
        let x = f32::from(bounds.origin.x) + index as f32 * slot + gap * 0.5;
        let radius = px((bar_w * 0.45).min(4.0));

        // Soft outer glow behind the bar.
        let glow_pad = (bar_w * 0.25).min(3.0);
        let glow_h = (bar_h * 1.12).min(max_bar_h);
        let glow_bounds = Bounds::new(
            point(px(x - glow_pad), px(bottom - glow_h)),
            size(px(bar_w + glow_pad * 2.0), px(glow_h)),
        );
        window.paint_quad(
            fill(glow_bounds, accent.opacity(0.07 + energy * 0.10)).corner_radii(radius),
        );

        let bar_bounds = Bounds::new(point(px(x), px(bottom - bar_h)), size(px(bar_w), px(bar_h)));
        window.paint_quad(
            fill(bar_bounds, accent.opacity(0.22 + energy * 0.34)).corner_radii(radius),
        );
    }
}

fn paint_wave(
    bounds: Bounds<gpui_kit::Pixels>,
    waveform: &[f32],
    bands: &[f32],
    scale: f32,
    y_center_ratio: f32,
    accent: Hsla,
    window: &mut gpui_kit::Window,
) {
    if waveform.len() < 2 {
        return;
    }
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    let x0 = f32::from(bounds.origin.x);
    let y0 = f32::from(bounds.origin.y);
    let base_y = y0 + height * y_center_ratio;
    let bottom_y = y0 + height;
    let amp = height * 0.16 * scale;
    let count = waveform.len();
    let step = width / (count - 1) as f32;

    // Blend subtle low-frequency envelope so the wave breathes cleanly even on quiet passages.
    let points: Vec<gpui_kit::Point<gpui_kit::Pixels>> = waveform
        .iter()
        .enumerate()
        .map(|(i, &sample)| {
            let t = i as f32 / (count - 1) as f32;
            let band_idx = ((t * (bands.len().saturating_sub(1)) as f32).round() as usize)
                .min(bands.len().saturating_sub(1));
            let lift = bands.get(band_idx).copied().unwrap_or(0.0) * height * 0.08 * scale;
            // Taper edges softly so the wave melts into the viewport sides.
            // Clamp sin >= 0 because f32::PI rounds slightly above true pi (sin(PI) < 0 -> NaN).
            let edge = (t * std::f32::consts::PI).sin().max(0.0).powf(0.45);
            let min_y = y0 + 16.0;
            let max_y = (bottom_y - 4.0).max(min_y);
            let y = (base_y - lift - sample * amp * edge).clamp(min_y, max_y);
            point(px(x0 + i as f32 * step), px(y))
        })
        .collect();

    // Filled translucent ribbon under the crest.
    let mut ribbon = PathBuilder::fill();
    ribbon.move_to(point(px(x0), px(bottom_y)));
    ribbon.line_to(points[0]);
    for &pt in &points[1..] {
        ribbon.line_to(pt);
    }
    ribbon.line_to(point(px(x0 + width), px(bottom_y)));
    ribbon.close();
    if let Ok(path) = ribbon.build() {
        window.paint_path(path, accent.opacity(0.14));
    }

    // Secondary soft halo stroke.
    let mut halo = PathBuilder::stroke(px(5.0));
    halo.move_to(points[0]);
    for &pt in &points[1..] {
        halo.line_to(pt);
    }
    if let Ok(path) = halo.build() {
        window.paint_path(path, accent.opacity(0.14));
    }

    // Crisp luminous primary crest line.
    let mut crest = PathBuilder::stroke(px(2.0));
    crest.move_to(points[0]);
    for &pt in &points[1..] {
        crest.line_to(pt);
    }
    if let Ok(path) = crest.build() {
        window.paint_path(path, accent.opacity(0.55));
    }
}
