//! Equalizer panel: 10-band graphic or 20-band parametric EQ (8 filter shapes),
//! Equalizer APO import/export, Bass/Treble tone shelves, output limiter,
//! named profiles, per-output-device rules, 50-step undo/redo, and a live
//! frequency-response curve graph.

use std::collections::VecDeque;
use std::path::PathBuf;

use components::format::{t, t_with};
use components::settings::{Choice, READOUT, SliderRow, Toggle, set_slider, slider_state};
use components::{Lockable as _, icons, motion, style, thin_slider};
use config::apo::{
    active_biquads, export_equalizer_apo, frequency_response_db, parse_equalizer_apo, peak_boost_db,
};
use config::{
    EQ_DEVICE_FALLBACK_KEY, EQ_GRAPHIC_FREQUENCIES, EQ_GRAPHIC_Q, EQ_MAX_PARAMETRIC_BANDS,
    EqFilterKind, EqPreset, EqProfile, EqualizerSettings, ParametricBand, PlaybackEdit,
    SettingsEdit,
};
use futures::StreamExt as _;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Div, ElementId, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, Pixels, Render, SharedString, Styled, Subscription,
    Task, Window, div, px, relative, rems,
};
use link::Link;
use store::{ConfigModel, Notices, PlayerModel};

/// `border-white/8` around the band graph.
const GRAPH_BORDER: f32 = 0.08;
/// `text-white/58` under each band, the way the graph labelled its axis.
const BAND_LABEL: f32 = 0.58;

const BAND_MIN_DB: f32 = -12.0;
const BAND_MAX_DB: f32 = 12.0;
const PREAMP_MIN_DB: f32 = -24.0;
const PREAMP_MAX_DB: f32 = 12.0;
const TONE_MIN_DB: f32 = -12.0;
const TONE_MAX_DB: f32 = 12.0;
const STEP_DB: f32 = 0.5;
const CONFIG_KEY: &str = "equalizer";
const MAX_UNDO_STEPS: usize = 50;
/// How faint the controls read while the equalizer is off.
const DIMMED: f32 = 0.5;

const BAND_LABELS: [&str; 10] = [
    "32 Hz", "64 Hz", "125 Hz", "250 Hz", "500 Hz", "1 kHz", "2 kHz", "4 kHz", "8 kHz", "16 kHz",
];
/// The band names where a column has no room for the unit.
const BAND_SHORT: [&str; 10] = [
    "32", "64", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
];
const READOUTS_BELOW: Pixels = px(480.);
const SPLIT_BELOW: Pixels = px(360.);
const PREAMP_STACK_BELOW: Pixels = px(560.);

/// Log-spaced sample points (20 Hz..20 kHz) for the live frequency-response graph.
const RESPONSE_POINTS: usize = 48;
const SPECTRUM_FPS: u32 = 24;
const CLIP_HOLD_FRAMES: u8 = 36;

fn response_frequencies() -> [f32; RESPONSE_POINTS] {
    std::array::from_fn(|i| {
        let t = i as f32 / (RESPONSE_POINTS - 1) as f32;
        20.0 * (20_000.0_f32 / 20.0).powf(t)
    })
}

fn linear_to_meter_fraction(level: f32) -> f32 {
    if level <= 1e-4 {
        return 0.0;
    }
    let db = 20.0 * level.log10();
    ((db + 60.0) / 60.0).clamp(0.0, 1.0)
}

struct LiveMeter {
    bands: Vec<f32>,
    level: f32,
    peak: f32,
    clip_hold: u8,
    active: bool,
}

impl Default for LiveMeter {
    fn default() -> Self {
        Self {
            bands: vec![0.0; RESPONSE_POINTS],
            level: 0.0,
            peak: 0.0,
            clip_hold: 0,
            active: false,
        }
    }
}

pub struct Equalizer {
    preamp: Entity<SliderState>,
    bass: Entity<SliderState>,
    treble: Entity<SliderState>,
    bands: Vec<Entity<SliderState>>,
    touched: Option<usize>,
    undo_stack: VecDeque<EqualizerSettings>,
    redo_stack: Vec<EqualizerSettings>,
    spectrum_running: bool,
    live: LiveMeter,
    _spectrum: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Equalizer {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = current(cx);
        let gains = settings.resolved_bands();
        let preamp =
            cx.new(|_| slider_state(PREAMP_MIN_DB, PREAMP_MAX_DB, STEP_DB, settings.preamp_db));
        let bass = cx.new(|_| slider_state(TONE_MIN_DB, TONE_MAX_DB, STEP_DB, settings.bass_db));
        let treble =
            cx.new(|_| slider_state(TONE_MIN_DB, TONE_MAX_DB, STEP_DB, settings.treble_db));
        let bands: Vec<Entity<SliderState>> = gains
            .iter()
            .map(|gain| cx.new(|_| slider_state(BAND_MIN_DB, BAND_MAX_DB, STEP_DB, *gain)))
            .collect();

        let config = ConfigModel::global(cx);
        let player = PlayerModel::global(cx);
        let nav = store::Navigator::global(cx);
        let mut subscriptions = vec![
            cx.observe_in(&config, window, |this, _, window, cx| this.sync(window, cx)),
            cx.observe(&player, |_, _, cx| cx.notify()),
            cx.observe(&nav, |this, _, cx| {
                this.sync_spectrum(current(cx).enabled, cx);
            }),
            cx.observe(&Link::connection(cx), |this, connection, cx| {
                let connected = connection.read(cx).is_connected();
                this.sync_spectrum(current(cx).enabled && connected, cx);
                if connected && this.spectrum_running {
                    this.start_spectrum(cx);
                }
            }),
            cx.subscribe(&preamp, |this, _, event: &SliderEvent, cx| {
                let (value, settled) = match event {
                    SliderEvent::Change(value) => (value, false),
                    SliderEvent::Release(value) => (value, true),
                };
                let mut settings = current(cx);
                if settled {
                    this.record_undo(&settings);
                }
                settings.preamp_db = value.end();
                apply(settings, settled, cx);
            }),
            cx.subscribe(&bass, |this, _, event: &SliderEvent, cx| {
                let (value, settled) = match event {
                    SliderEvent::Change(value) => (value, false),
                    SliderEvent::Release(value) => (value, true),
                };
                let mut settings = current(cx);
                if settled {
                    this.record_undo(&settings);
                }
                settings.bass_db = value.end();
                apply(settings, settled, cx);
            }),
            cx.subscribe(&treble, |this, _, event: &SliderEvent, cx| {
                let (value, settled) = match event {
                    SliderEvent::Change(value) => (value, false),
                    SliderEvent::Release(value) => (value, true),
                };
                let mut settings = current(cx);
                if settled {
                    this.record_undo(&settings);
                }
                settings.treble_db = value.end();
                apply(settings, settled, cx);
            }),
        ];
        for (index, band) in bands.iter().enumerate() {
            subscriptions.push(cx.subscribe(band, move |this, _, event: &SliderEvent, cx| {
                let (value, settled) = match event {
                    SliderEvent::Change(value) => (value, false),
                    SliderEvent::Release(value) => (value, true),
                };
                this.touched = Some(index);
                if settled {
                    let prior = current(cx);
                    this.record_undo(&prior);
                }
                set_band(index, value.end(), settled, cx);
            }));
        }

        let mut this = Self {
            preamp,
            bass,
            treble,
            bands,
            touched: None,
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            spectrum_running: false,
            live: LiveMeter::default(),
            _spectrum: None,
            _subscriptions: subscriptions,
        };
        this.sync_spectrum(settings.enabled, cx);
        this
    }

    fn sync_spectrum(&mut self, eq_enabled: bool, cx: &mut Context<Self>) {
        let on_settings = matches!(
            store::Navigator::global(cx).read(cx).current(),
            store::Route::Settings { .. }
        );
        let connected = Link::connection(cx).read(cx).is_connected();
        let want = eq_enabled && on_settings && connected;
        if self.spectrum_running == want {
            return;
        }
        self.spectrum_running = want;
        if want {
            self.start_spectrum(cx);
        } else {
            self._spectrum = None;
            self.live = LiveMeter::default();
            cx.notify();
        }
    }

    fn start_spectrum(&mut self, cx: &mut Context<Self>) {
        let mut rx = Link::global(cx).watch_spectrum(RESPONSE_POINTS as u32, SPECTRUM_FPS);
        self._spectrum = Some(cx.spawn(async move |this, cx| {
            while let Some(frame) = rx.next().await {
                let keep = this
                    .update(cx, |this, cx| {
                        let was_idle = !this.live.active
                            && this.live.level < 0.002
                            && this.live.peak < 0.002
                            && this.live.clip_hold == 0;
                        this.live.active = frame.active;
                        if this.live.bands.len() != frame.bands.len() && !frame.bands.is_empty() {
                            this.live.bands.resize(frame.bands.len(), 0.0);
                        }
                        for (dst, &src) in this.live.bands.iter_mut().zip(frame.bands.iter()) {
                            let target = src.clamp(0.0, 1.0);
                            let alpha = if target >= *dst { 0.55 } else { 0.25 };
                            *dst += (target - *dst) * alpha;
                        }
                        let level = frame.level.clamp(0.0, 1.0);
                        let alpha = if level >= this.live.level { 0.6 } else { 0.25 };
                        this.live.level += (level - this.live.level) * alpha;
                        let peak = frame.peak.clamp(0.0, 1.5);
                        if peak >= this.live.peak {
                            this.live.peak = peak.min(1.0);
                        } else {
                            this.live.peak = (this.live.peak * 0.94).max(this.live.level);
                        }
                        if peak >= 0.99 {
                            this.live.clip_hold = CLIP_HOLD_FRAMES;
                        } else if this.live.clip_hold > 0 {
                            this.live.clip_hold -= 1;
                        }
                        let now_idle = !this.live.active
                            && this.live.level < 0.002
                            && this.live.peak < 0.002
                            && this.live.clip_hold == 0;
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

    fn record_undo(&mut self, snapshot: &EqualizerSettings) {
        if self.undo_stack.back() == Some(snapshot) {
            return;
        }
        if self.undo_stack.len() >= MAX_UNDO_STEPS {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(snapshot.clone());
        self.redo_stack.clear();
    }

    fn commit(&mut self, next: EqualizerSettings, cx: &mut Context<Self>) {
        let prior = current(cx);
        if prior == next {
            return;
        }
        self.record_undo(&prior);
        apply(next, true, cx);
        cx.notify();
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(prev) = self.undo_stack.pop_back() else {
            return;
        };
        self.redo_stack.push(current(cx));
        apply(prev, true, cx);
        cx.notify();
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        let Some(next) = self.redo_stack.pop() else {
            return;
        };
        let prior = current(cx);
        if self.undo_stack.len() >= MAX_UNDO_STEPS {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(prior);
        apply(next, true, cx);
        cx.notify();
    }

    fn import_apo(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("eq_import_apo")),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let content = match std::fs::read_to_string(&path) {
                Ok(text) => text,
                Err(error) => {
                    cx.update(|cx| {
                        Notices::error(format!("Could not read APO file: {error}"), cx);
                    });
                    return;
                }
            };
            match parse_equalizer_apo(&content) {
                Ok(profile) => {
                    let raw_name = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("Imported APO");
                    let mut end = raw_name.len().min(80);
                    while !raw_name.is_char_boundary(end) {
                        end -= 1;
                    }
                    let name = raw_name[..end].to_string();
                    this.update(cx, |this, cx| {
                        let mut next = current(cx);
                        next.enabled = true;
                        next.parametric_mode = true;
                        next.preamp_db = profile.preamp_db;
                        next.parametric_bands = profile.bands.clone();
                        next.active_profile = Some(name.clone());
                        upsert_profile(
                            &mut next.profiles,
                            EqProfile {
                                name: name.clone(),
                                preamp_db: profile.preamp_db,
                                bands: profile.bands,
                            },
                        );
                        this.commit(next, cx);
                        Notices::info(t_with("eq_apo_imported", &[("name", name.into())]), cx);
                    })
                    .ok();
                }
                Err(reason) => {
                    cx.update(|cx| {
                        Notices::error(reason, cx);
                    });
                }
            }
        })
        .detach();
    }

    fn export_apo(&self, cx: &mut Context<Self>) {
        let settings = current(cx);
        let text = export_equalizer_apo(&settings);
        let default_name = settings
            .active_profile
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .map(|name| format!("{name}.txt"))
            .unwrap_or_else(|| "kopuz-eq.txt".to_string());
        let dir = dirs_fallback();
        let chosen = cx.prompt_for_new_path(&dir, Some(&default_name));
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            match std::fs::write(&path, text) {
                Ok(()) => {
                    cx.update(|cx| {
                        Notices::info(t("eq_apo_exported"), cx);
                    });
                }
                Err(error) => {
                    cx.update(|cx| {
                        Notices::error(format!("Could not write APO file: {error}"), cx);
                    });
                }
            }
        })
        .detach();
    }

    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = current(cx);
        set_slider(&self.preamp, settings.preamp_db, window, cx);
        set_slider(&self.bass, settings.bass_db, window, cx);
        set_slider(&self.treble, settings.treble_db, window, cx);
        if settings.preset == EqPreset::Custom {
            for (band, gain) in self.bands.iter().zip(settings.resolved_bands()) {
                set_slider(band, gain, window, cx);
            }
        }
        self.sync_spectrum(settings.enabled, cx);
        cx.notify();
    }

    fn sweep(
        &self,
        gains: &[f32],
        sweeping: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<f32> {
        let mut shown = Vec::with_capacity(self.bands.len());
        for (index, band) in self.bands.iter().enumerate() {
            let Some(gain) = gains.get(index).copied() else {
                continue;
            };
            let value = motion::amount(
                (ElementId::from("eq-band"), BAND_LABELS[index]),
                gain,
                motion::SLOW,
                window,
                cx,
            );
            if sweeping {
                set_slider(band, value, window, cx);
                shown.push(value);
            } else {
                shown.push(gain);
            }
        }
        shown
    }
}

impl Render for Equalizer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = ConfigModel::global(cx);
        let locked = model.read(cx).is_locked(CONFIG_KEY);
        let settings = current(cx);
        let enabled = settings.enabled;
        let parametric = settings.parametric_mode;
        let preset = settings.preset;
        let gains = self.sweep(
            &settings.resolved_bands(),
            !parametric && preset != EqPreset::Custom,
            window,
            cx,
        );
        let muted = cx.theme().muted_foreground;
        let fg = cx.theme().foreground;
        let readout = style::ink(READOUT, cx);
        let compact = ::theme::mobile::is_compact(cx);
        let room = components::measure::width(("eq-graph-width", cx.entity_id()), window, cx);
        let viewport = window.viewport_size().width;
        let unmeasured = |at: Pixels| compact || viewport < at;
        let quiet = room.below_or(READOUTS_BELOW, unmeasured(READOUTS_BELOW), cx);
        let split = room.below_or(SPLIT_BELOW, unmeasured(SPLIT_BELOW), cx);
        let preamp_room =
            components::measure::width(("eq-preamp-width", cx.entity_id()), window, cx);
        let preamp_stacked =
            preamp_room.below_or(PREAMP_STACK_BELOW, unmeasured(PREAMP_STACK_BELOW), cx);

        let can_undo = !self.undo_stack.is_empty() && !locked;
        let can_redo = !self.redo_stack.is_empty() && !locked;

        let route = PlayerModel::global(cx).read(cx).state().output.clone();

        // Graphic 10-band sliders
        let columns: Vec<Div> = self
            .bands
            .iter()
            .enumerate()
            .map(|(index, band)| {
                let label = SharedString::from(BAND_LABELS[index]);
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .items_center()
                    .when(!quiet, |column| {
                        column.child(
                            div()
                                .text_size(style::text_11())
                                .text_color(readout)
                                .child(SharedString::from(format!("{:+.1}", gains[index]))),
                        )
                    })
                    .child(
                        thin_slider::focusable(
                            div().id(SharedString::from(format!("eq-band-{index}"))),
                            &SharedString::from(format!("eq-band-{index}")),
                            band,
                            Some(label),
                            locked,
                            window,
                            cx,
                        )
                        .child(Slider::new(band).vertical().disabled(locked)),
                    )
                    .child(
                        div()
                            .max_w_full()
                            .truncate()
                            .text_size(style::text_11())
                            .text_color(style::ink(BAND_LABEL, cx))
                            .child(SharedString::from(match quiet {
                                true => BAND_SHORT[index],
                                false => BAND_LABELS[index],
                            })),
                    )
            })
            .collect();
        let mut first = columns;
        let second = first.split_off(5.min(first.len()));
        let graphic_bands = match split {
            false => h_flex()
                .w_full()
                .gap_1()
                .items_end()
                .children(first)
                .children(second),
            true => v_flex()
                .w_full()
                .gap_3()
                .child(h_flex().w_full().gap_1().items_end().children(first))
                .child(h_flex().w_full().gap_1().items_end().children(second)),
        };
        let touched = self
            .touched
            .and_then(|at| gains.get(at).map(|gain| (at, *gain)));

        let this = cx.entity().downgrade();

        v_flex()
            .w_full()
            .gap_3()
            // Top bar: enable, mode switch, undo/redo, APO import/export
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(
                        Toggle::new(CONFIG_KEY)
                            .enabled(enabled)
                            .disabled(locked)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                let mut next = current(cx);
                                next.enabled = *checked;
                                this.commit(next, cx);
                            })),
                    )
                    .child(
                        Choice::new(
                            "eq-mode",
                            parametric,
                            vec![
                                (false, t("eq_mode_graphic")),
                                (true, t("eq_mode_parametric")),
                            ],
                        )
                        .on_change({
                            let this = this.clone();
                            move |mode: bool, cx| {
                                this.update(cx, |this, cx| {
                                    let mut next = current(cx);
                                    next.parametric_mode = mode;
                                    if mode && next.parametric_bands.is_empty() {
                                        next.parametric_bands = seed_parametric_from_graphic(&next);
                                    }
                                    this.commit(next, cx);
                                })
                                .ok();
                            }
                        })
                        .lock(locked),
                    )
                    .child(
                        Button::new("eq-undo")
                            .ghost()
                            .small()
                            .disabled(!can_undo)
                            .label(t("eq_undo"))
                            .on_click(cx.listener(|this, _, _, cx| this.undo(cx))),
                    )
                    .child(
                        Button::new("eq-redo")
                            .ghost()
                            .small()
                            .disabled(!can_redo)
                            .label(t("eq_redo"))
                            .on_click(cx.listener(|this, _, _, cx| this.redo(cx))),
                    )
                    .child(
                        Button::new("eq-import-apo")
                            .custom(style::soft_button(fg, cx))
                            .small()
                            .disabled(locked)
                            .label(t("eq_import_apo"))
                            .on_click(cx.listener(|this, _, _, cx| this.import_apo(cx))),
                    )
                    .child(
                        Button::new("eq-export-apo")
                            .custom(style::soft_button(fg, cx))
                            .small()
                            .label(t("eq_export_apo"))
                            .on_click(cx.listener(|this, _, _, cx| this.export_apo(cx))),
                    ),
            )
            // Preset (graphic) + Preamp + Auto-Preamp + Limiter row
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .items_stretch()
                    .flex_wrap()
                    .when(compact, |row| row.flex_col().items_start())
                    .when(!parametric, |row| {
                        row.child(
                            panel(cx)
                                .w_56()
                                .when(!enabled, |preset| preset.opacity(DIMMED))
                                .when(compact, |preset| preset.w_full())
                                .child(div().text_xs().text_color(muted).child(t("eq_preset")))
                                .child(
                                    Choice::listed(
                                        "eq-preset",
                                        preset,
                                        EqPreset::all(),
                                        preset_label,
                                    )
                                    .fill(true)
                                    .on_change({
                                        let this = this.clone();
                                        move |preset, cx| {
                                            this.update(cx, |this, cx| {
                                                let mut next = current(cx);
                                                next.preset = preset;
                                                if let Some(preamp_db) = preset.default_preamp_db()
                                                {
                                                    next.preamp_db = preamp_db;
                                                }
                                                this.commit(next, cx);
                                            })
                                            .ok();
                                        }
                                    })
                                    .lock(locked),
                                ),
                        )
                    })
                    .child(
                        panel(cx)
                            .relative()
                            .flex_1()
                            .min_w(rems(16.))
                            .when(!enabled, |preamp| preamp.opacity(DIMMED))
                            .when(compact, |preamp| preamp.flex_none().w_full())
                            .when(preamp_stacked, |preamp| preamp.flex_col().items_stretch())
                            .gap_3()
                            .child(preamp_room.probe())
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .map(|label| match preamp_stacked {
                                        true => label.w_full(),
                                        false => label.flex_shrink_0().max_w(rems(12.)),
                                    })
                                    .child(div().text_xs().text_color(muted).child(t("eq_preamp")))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(style::slate_500(cx))
                                            .child(t("eq_preamp_desc")),
                                    ),
                            )
                            .child(
                                SliderRow::new(&self.preamp)
                                    .fill(true)
                                    .readout(|db| SharedString::from(format!("{db:+.1} dB")))
                                    .lock(locked),
                            ),
                    )
                    .child(
                        panel(cx)
                            .gap_3()
                            .when(!enabled, |box_| box_.opacity(DIMMED))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(t("eq_auto_preamp")),
                                    )
                                    .child(
                                        Toggle::new("eq-auto-preamp")
                                            .enabled(settings.auto_preamp)
                                            .disabled(locked)
                                            .on_change(cx.listener(|this, on: &bool, _, cx| {
                                                let mut next = current(cx);
                                                next.auto_preamp = *on;
                                                this.commit(next, cx);
                                            })),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(div().text_xs().text_color(muted).child(t("eq_limiter")))
                                    .child(
                                        Toggle::new("eq-limiter")
                                            .enabled(settings.limiter)
                                            .disabled(locked)
                                            .on_change(cx.listener(|this, on: &bool, _, cx| {
                                                let mut next = current(cx);
                                                next.limiter = *on;
                                                this.commit(next, cx);
                                            })),
                                    ),
                            ),
                    ),
            )
            // Quick Bass & Treble tone shelves
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .flex_wrap()
                    .when(!enabled, |row| row.opacity(DIMMED))
                    .child(
                        panel(cx)
                            .flex_1()
                            .min_w(rems(13.))
                            .child(div().text_xs().text_color(muted).child(t("eq_bass")))
                            .child(
                                SliderRow::new(&self.bass)
                                    .fill(true)
                                    .readout(|db| SharedString::from(format!("{db:+.1} dB")))
                                    .lock(locked),
                            ),
                    )
                    .child(
                        panel(cx)
                            .flex_1()
                            .min_w(rems(13.))
                            .child(div().text_xs().text_color(muted).child(t("eq_treble")))
                            .child(
                                SliderRow::new(&self.treble)
                                    .fill(true)
                                    .readout(|db| SharedString::from(format!("{db:+.1} dB")))
                                    .lock(locked),
                            ),
                    ),
            )
            // Live frequency-response curve graph + spectrum underlay + output level meter
            .child(
                div()
                    .w_full()
                    .when(!enabled, |graph| graph.opacity(DIMMED))
                    .child(response_graph(&settings, &self.live, cx)),
            )
            // Graphic or Parametric band controls
            .when(!parametric, |root| {
                root.child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(style::slate_500(cx))
                                .child(t("eq_graph_hint")),
                        )
                        .when(!enabled, |hint| {
                            hint.child(
                                div()
                                    .text_xs()
                                    .text_color(style::slate_500(cx))
                                    .child(t("eq_applies_when_on")),
                            )
                        }),
                )
                .child(
                    div()
                        .relative()
                        .w_full()
                        .p_4()
                        .when(compact, |graph| graph.px_2())
                        .when(!enabled, |graph| graph.opacity(DIMMED))
                        .rounded(style::radius_lg())
                        .border_1()
                        .border_color(style::white(GRAPH_BORDER, cx))
                        .bg(style::white(style::RAISED, cx))
                        .child(room.probe())
                        .when(quiet, |graph| {
                            graph.child(
                                div()
                                    .h(rems(1.25))
                                    .mb_2()
                                    .text_xs()
                                    .text_color(readout)
                                    .children(touched.map(|(at, gain)| {
                                        SharedString::from(format!(
                                            "{} · {gain:+.1} dB",
                                            BAND_LABELS[at]
                                        ))
                                    })),
                            )
                        })
                        .child(graphic_bands),
                )
            })
            .when(parametric, |root| {
                root.child(parametric_editor(
                    &settings,
                    enabled,
                    locked,
                    this.clone(),
                    cx,
                ))
            })
            // Named Profiles & Per-Device Auto-Switch Rules
            .child(profiles_and_device_rules(
                &settings,
                route.as_ref(),
                locked,
                this,
                cx,
            ))
    }
}

fn response_graph(settings: &EqualizerSettings, live: &LiveMeter, cx: &App) -> impl IntoElement {
    let sample_rate = PlayerModel::global(cx)
        .read(cx)
        .state()
        .signal_path
        .as_ref()
        .map(|s| s.output_sample_rate)
        .filter(|&r| r > 0)
        .unwrap_or(48_000);
    let freqs = response_frequencies();
    let curve = frequency_response_db(settings, sample_rate, &freqs);
    let stages = active_biquads(settings, sample_rate);
    let peak = peak_boost_db(&stages, sample_rate);
    let effective_peak = if settings.auto_preamp {
        settings.preamp_db
    } else {
        peak + settings.preamp_db
    };
    let clip_risk = !settings.limiter && effective_peak > 0.2;
    let live_clipping = live.clip_hold > 0;
    let show_live = settings.enabled && (live.active || live.level > 0.002);
    let meter_frac = linear_to_meter_fraction(live.level);
    let peak_frac = linear_to_meter_fraction(live.peak);

    let accent = cx.theme().primary;
    let muted = cx.theme().muted_foreground;
    let danger = cx.theme().danger;
    let border = cx.theme().border;
    let half_h = 34.0_f32;
    let total_h = half_h * 2.0;
    let scale_db = 18.0_f32;

    v_flex()
        .w_full()
        .gap_1p5()
        .p_3()
        .rounded(style::radius_lg())
        .border_1()
        .border_color(style::white(GRAPH_BORDER, cx))
        .bg(style::white(style::RAISED, cx))
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(muted)
                        .child(t("eq_response_graph")),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(if clip_risk { danger } else { muted })
                        .child(if clip_risk {
                            t_with(
                                "eq_clip_warning",
                                &[("db", format!("{effective_peak:+.1}").into())],
                            )
                        } else {
                            SharedString::from(format!("Peak {peak:+.1} dB"))
                        }),
                ),
        )
        .child(
            div()
                .relative()
                .w_full()
                .h(px(total_h))
                // Live FFT spectrum underlay behind the EQ response curve.
                .when(show_live, |graph| {
                    graph.child(
                        h_flex()
                            .absolute()
                            .inset_0()
                            .items_end()
                            .gap(px(1.0))
                            .children(live.bands.iter().take(RESPONSE_POINTS).map(|&energy| {
                                let bar_h = (energy.clamp(0.0, 1.0) * (total_h - 4.0)).max(0.0);
                                div().flex_1().h_full().flex().items_end().child(
                                    div()
                                        .w_full()
                                        .h(px(bar_h))
                                        .rounded_xs()
                                        .bg(accent.opacity(0.18)),
                                )
                            })),
                    )
                })
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(half_h))
                        .h(px(1.0))
                        .bg(border),
                )
                .child(
                    h_flex()
                        .w_full()
                        .h_full()
                        .gap(px(1.0))
                        .children(curve.into_iter().map(|db| {
                            let clamped = db.clamp(-scale_db, scale_db);
                            let mag = (clamped.abs() / scale_db) * (half_h - 2.0);
                            let h = mag.max(1.5);
                            let top = if clamped >= 0.0 { half_h - h } else { half_h };
                            let color = if clamped >= 0.0 {
                                if clip_risk { danger } else { accent }
                            } else {
                                accent.opacity(0.45)
                            };
                            div().relative().flex_1().h_full().child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .top(px(top))
                                    .h(px(h))
                                    .rounded_xs()
                                    .bg(color),
                            )
                        })),
                ),
        )
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .text_size(style::text_11())
                .text_color(style::ink(BAND_LABEL, cx))
                .child("20 Hz")
                .child("100 Hz")
                .child("500 Hz")
                .child("1 kHz")
                .child("5 kHz")
                .child("20 kHz"),
        )
        // Real-time output level meter + peak hold + clip indicator.
        .child(
            h_flex()
                .w_full()
                .pt_1()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .text_size(style::text_11())
                        .text_color(muted)
                        .child(t("eq_output_meter")),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .h(px(6.0))
                        .rounded_full()
                        .overflow_hidden()
                        .bg(style::white(0.08, cx))
                        .child(
                            div()
                                .h_full()
                                .w(relative(meter_frac))
                                .rounded_full()
                                .bg(if live_clipping { danger } else { accent }),
                        )
                        .when(peak_frac > 0.01, |bar| {
                            bar.child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .left(relative(peak_frac.min(0.99)))
                                    .w(px(2.0))
                                    .bg(if live_clipping {
                                        danger
                                    } else {
                                        cx.theme().foreground.opacity(0.75)
                                    }),
                            )
                        }),
                )
                .child(
                    div()
                        .text_size(style::text_11())
                        .font_semibold()
                        .text_color(if live_clipping { danger } else { muted })
                        .child(if live_clipping {
                            t("eq_output_clip")
                        } else if show_live && live.peak > 1e-4 {
                            let db = 20.0 * live.peak.log10();
                            SharedString::from(format!("{db:+.1} dBFS"))
                        } else {
                            SharedString::from("−∞ dBFS")
                        }),
                ),
        )
}

fn parametric_editor(
    settings: &EqualizerSettings,
    enabled: bool,
    locked: bool,
    this: gpui_kit::WeakEntity<Equalizer>,
    cx: &App,
) -> impl IntoElement {
    let muted = cx.theme().muted_foreground;
    let fg = cx.theme().foreground;
    let can_add = settings.parametric_bands.len() < EQ_MAX_PARAMETRIC_BANDS && !locked;

    v_flex()
        .w_full()
        .gap_2()
        .p_3()
        .when(!enabled, |box_| box_.opacity(DIMMED))
        .rounded(style::radius_lg())
        .border_1()
        .border_color(style::white(GRAPH_BORDER, cx))
        .bg(style::white(style::RAISED, cx))
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(muted)
                        .child(SharedString::from(format!(
                            "{} ({}/{})",
                            t("eq_parametric_bands"),
                            settings.parametric_bands.len(),
                            EQ_MAX_PARAMETRIC_BANDS
                        ))),
                )
                .child(
                    Button::new("eq-add-band")
                        .custom(style::soft_button(fg, cx))
                        .small()
                        .disabled(!can_add)
                        .label(t("eq_add_band"))
                        .on_click({
                            let this = this.clone();
                            move |_, _, cx| {
                                this.update(cx, |this, cx| {
                                    let mut next = current(cx);
                                    if next.parametric_bands.len() < EQ_MAX_PARAMETRIC_BANDS {
                                        let freq = next_suggested_freq(&next.parametric_bands);
                                        next.parametric_bands.push(ParametricBand {
                                            frequency: freq,
                                            ..Default::default()
                                        });
                                        this.commit(next, cx);
                                    }
                                })
                                .ok();
                            }
                        }),
                ),
        )
        .children(
            settings
                .parametric_bands
                .iter()
                .enumerate()
                .map(|(idx, band)| {
                    let kind = band.kind;
                    let freq = band.frequency;
                    let gain = band.gain_db;
                    let q = band.q;
                    let band_on = band.enabled;
                    let this_toggle = this.clone();
                    let this_kind = this.clone();
                    let this_fdown = this.clone();
                    let this_fup = this.clone();
                    let this_gdown = this.clone();
                    let this_gup = this.clone();
                    let this_qdown = this.clone();
                    let this_qup = this.clone();
                    let this_del = this.clone();

                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_center()
                        .flex_wrap()
                        .py_1()
                        .border_b_1()
                        .border_color(style::white(0.05, cx))
                        .child(
                            Toggle::new(SharedString::from(format!("eq-p-on-{idx}")))
                                .enabled(band_on)
                                .disabled(locked)
                                .on_change(move |on: &bool, _, cx| {
                                    this_toggle
                                        .update(cx, |this, cx| {
                                            let mut next = current(cx);
                                            if let Some(b) = next.parametric_bands.get_mut(idx) {
                                                b.enabled = *on;
                                                this.commit(next, cx);
                                            }
                                        })
                                        .ok();
                                }),
                        )
                        .child(
                            Choice::listed(
                                SharedString::from(format!("eq-p-kind-{idx}")),
                                kind,
                                EqFilterKind::ALL.iter().copied(),
                                filter_kind_label,
                            )
                            .on_change(move |new_kind, cx| {
                                this_kind
                                    .update(cx, |this, cx| {
                                        let mut next = current(cx);
                                        if let Some(b) = next.parametric_bands.get_mut(idx) {
                                            b.kind = new_kind;
                                            this.commit(next, cx);
                                        }
                                    })
                                    .ok();
                            })
                            .lock(locked),
                        )
                        .child(stepper(
                            format!("eq-p-freq-{idx}"),
                            format_hz(freq),
                            locked,
                            move |cx| {
                                this_fdown
                                    .update(cx, |this, cx| {
                                        let mut next = current(cx);
                                        if let Some(b) = next.parametric_bands.get_mut(idx) {
                                            b.frequency =
                                                (b.frequency / 1.15).clamp(10.0, 24_000.0);
                                            this.commit(next, cx);
                                        }
                                    })
                                    .ok();
                            },
                            move |cx| {
                                this_fup
                                    .update(cx, |this, cx| {
                                        let mut next = current(cx);
                                        if let Some(b) = next.parametric_bands.get_mut(idx) {
                                            b.frequency =
                                                (b.frequency * 1.15).clamp(10.0, 24_000.0);
                                            this.commit(next, cx);
                                        }
                                    })
                                    .ok();
                            },
                            cx,
                        ))
                        .when(kind.uses_gain(), |row| {
                            row.child(stepper(
                                format!("eq-p-gain-{idx}"),
                                format!("{gain:+.1} dB"),
                                locked,
                                move |cx| {
                                    this_gdown
                                        .update(cx, |this, cx| {
                                            let mut next = current(cx);
                                            if let Some(b) = next.parametric_bands.get_mut(idx) {
                                                b.gain_db = (b.gain_db - 0.5).clamp(-24.0, 24.0);
                                                this.commit(next, cx);
                                            }
                                        })
                                        .ok();
                                },
                                move |cx| {
                                    this_gup
                                        .update(cx, |this, cx| {
                                            let mut next = current(cx);
                                            if let Some(b) = next.parametric_bands.get_mut(idx) {
                                                b.gain_db = (b.gain_db + 0.5).clamp(-24.0, 24.0);
                                                this.commit(next, cx);
                                            }
                                        })
                                        .ok();
                                },
                                cx,
                            ))
                        })
                        .child(stepper(
                            format!("eq-p-q-{idx}"),
                            format!("Q {q:.2}"),
                            locked,
                            move |cx| {
                                this_qdown
                                    .update(cx, |this, cx| {
                                        let mut next = current(cx);
                                        if let Some(b) = next.parametric_bands.get_mut(idx) {
                                            b.q = (b.q / 1.2).clamp(0.1, 24.0);
                                            this.commit(next, cx);
                                        }
                                    })
                                    .ok();
                            },
                            move |cx| {
                                this_qup
                                    .update(cx, |this, cx| {
                                        let mut next = current(cx);
                                        if let Some(b) = next.parametric_bands.get_mut(idx) {
                                            b.q = (b.q * 1.2).clamp(0.1, 24.0);
                                            this.commit(next, cx);
                                        }
                                    })
                                    .ok();
                            },
                            cx,
                        ))
                        .child(
                            Button::new(SharedString::from(format!("eq-p-del-{idx}")))
                                .ghost()
                                .small()
                                .disabled(locked)
                                .child(icons::icon(icons::CLOSE).text_color(muted))
                                .on_click(move |_, _, cx| {
                                    this_del
                                        .update(cx, |this, cx| {
                                            let mut next = current(cx);
                                            if idx < next.parametric_bands.len() {
                                                next.parametric_bands.remove(idx);
                                                this.commit(next, cx);
                                            }
                                        })
                                        .ok();
                                }),
                        )
                }),
        )
}

fn stepper(
    id: String,
    label: String,
    locked: bool,
    on_down: impl Fn(&mut App) + 'static,
    on_up: impl Fn(&mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let fg = cx.theme().foreground;
    h_flex()
        .gap_1()
        .items_center()
        .child(
            Button::new(SharedString::from(format!("{id}-dn")))
                .ghost()
                .xsmall()
                .disabled(locked)
                .label("-")
                .on_click(move |_, _, cx| on_down(cx)),
        )
        .child(
            div()
                .min_w(px(58.0))
                .text_center()
                .text_xs()
                .text_color(fg)
                .child(label),
        )
        .child(
            Button::new(SharedString::from(format!("{id}-up")))
                .ghost()
                .xsmall()
                .disabled(locked)
                .label("+")
                .on_click(move |_, _, cx| on_up(cx)),
        )
}

fn profiles_and_device_rules(
    settings: &EqualizerSettings,
    route: Option<&api::OutputRoute>,
    locked: bool,
    this: gpui_kit::WeakEntity<Equalizer>,
    cx: &App,
) -> impl IntoElement {
    let muted = cx.theme().muted_foreground;
    let fg = cx.theme().foreground;
    let mut profile_choices: Vec<(Option<String>, SharedString)> =
        vec![(None, t("eq_profile_none"))];
    for profile in &settings.profiles {
        profile_choices.push((
            Some(profile.name.clone()),
            SharedString::from(profile.name.clone()),
        ));
    }

    let route_id = route.map(|r| r.id.clone());
    let route_name = route
        .map(|r| r.name.clone())
        .unwrap_or_else(|| t("eq_current_device").to_string());
    let bound_device = route_id
        .as_deref()
        .and_then(|id| settings.device_profiles.get(id))
        .cloned();
    let fallback_profile = settings
        .device_profiles
        .get(EQ_DEVICE_FALLBACK_KEY)
        .cloned();

    v_flex()
        .w_full()
        .gap_2()
        .p_3()
        .rounded(style::radius_lg())
        .border_1()
        .border_color(style::white(GRAPH_BORDER, cx))
        .bg(style::white(style::RAISED, cx))
        .child(
            h_flex()
                .w_full()
                .gap_2()
                .items_center()
                .flex_wrap()
                .child(div().text_xs().text_color(muted).child(t("eq_profiles")))
                .child(
                    Choice::new(
                        "eq-active-profile",
                        settings.active_profile.clone(),
                        profile_choices.clone(),
                    )
                    .on_change({
                        let this = this.clone();
                        move |picked: Option<String>, cx| {
                            this.update(cx, |this, cx| {
                                let mut next = current(cx);
                                next.active_profile = picked.clone();
                                if let Some(name) = picked
                                    && let Some(profile) =
                                        next.profiles.iter().find(|p| p.name == name).cloned()
                                {
                                    next.parametric_mode = true;
                                    next.preamp_db = profile.preamp_db;
                                    next.parametric_bands = profile.bands;
                                }
                                this.commit(next, cx);
                            })
                            .ok();
                        }
                    })
                    .lock(locked),
                )
                .child(
                    Button::new("eq-save-profile")
                        .custom(style::soft_button(fg, cx))
                        .small()
                        .disabled(locked)
                        .label(t("eq_save_profile"))
                        .on_click({
                            let this = this.clone();
                            move |_, _, cx| {
                                this.update(cx, |this, cx| {
                                    let mut next = current(cx);
                                    let bands = if next.parametric_mode {
                                        next.parametric_bands.clone()
                                    } else {
                                        seed_parametric_from_graphic(&next)
                                    };
                                    let name = next
                                        .active_profile
                                        .clone()
                                        .unwrap_or_else(|| next_profile_name(&next.profiles));
                                    upsert_profile(
                                        &mut next.profiles,
                                        EqProfile {
                                            name: name.clone(),
                                            preamp_db: next.preamp_db,
                                            bands,
                                        },
                                    );
                                    next.active_profile = Some(name);
                                    this.commit(next, cx);
                                })
                                .ok();
                            }
                        }),
                )
                .when(settings.active_profile.is_some(), |row| {
                    let active = settings.active_profile.clone();
                    let this = this.clone();
                    row.child(
                        Button::new("eq-delete-profile")
                            .ghost()
                            .small()
                            .disabled(locked)
                            .label(t("eq_delete_profile"))
                            .on_click(move |_, _, cx| {
                                this.update(cx, |this, cx| {
                                    let mut next = current(cx);
                                    if let Some(name) = active.as_deref() {
                                        next.profiles.retain(|p| p.name != name);
                                        next.device_profiles.retain(|_, v| v != name);
                                        next.active_profile = None;
                                        this.commit(next, cx);
                                    }
                                })
                                .ok();
                            }),
                    )
                }),
        )
        .when(!settings.profiles.is_empty(), |panel| {
            panel
                .when_some(route_id, |panel, dev_id| {
                    let this = this.clone();
                    panel.child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(div().text_xs().text_color(muted).child(t_with(
                                "eq_device_rule_for",
                                &[("device", route_name.into())],
                            )))
                            .child(
                                Choice::new(
                                    "eq-device-rule-current",
                                    bound_device,
                                    profile_choices.clone(),
                                )
                                .on_change(move |picked: Option<String>, cx| {
                                    this.update(cx, |this, cx| {
                                        let mut next = current(cx);
                                        match picked {
                                            Some(name) => {
                                                next.device_profiles.insert(dev_id.clone(), name);
                                            }
                                            None => {
                                                next.device_profiles.remove(&dev_id);
                                            }
                                        }
                                        this.commit(next, cx);
                                    })
                                    .ok();
                                })
                                .lock(locked),
                            ),
                    )
                })
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .gap_2()
                        .items_center()
                        .flex_wrap()
                        .child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child(t("eq_device_rule_fallback")),
                        )
                        .child(
                            Choice::new(
                                "eq-device-rule-fallback",
                                fallback_profile,
                                profile_choices,
                            )
                            .on_change(move |picked: Option<String>, cx| {
                                this.update(cx, |this, cx| {
                                    let mut next = current(cx);
                                    match picked {
                                        Some(name) => {
                                            next.device_profiles
                                                .insert(EQ_DEVICE_FALLBACK_KEY.to_string(), name);
                                        }
                                        None => {
                                            next.device_profiles.remove(EQ_DEVICE_FALLBACK_KEY);
                                        }
                                    }
                                    this.commit(next, cx);
                                })
                                .ok();
                            })
                            .lock(locked),
                        ),
                )
        })
}

fn seed_parametric_from_graphic(settings: &EqualizerSettings) -> Vec<ParametricBand> {
    EQ_GRAPHIC_FREQUENCIES
        .iter()
        .zip(&EQ_GRAPHIC_Q)
        .zip(settings.resolved_bands())
        .map(|((&frequency, &q), gain_db)| ParametricBand {
            enabled: true,
            kind: EqFilterKind::Peak,
            frequency,
            gain_db,
            q,
        })
        .collect()
}

fn next_suggested_freq(existing: &[ParametricBand]) -> f32 {
    const DEFAULTS: [f32; 10] = [
        60.0, 120.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 12_000.0, 16_000.0,
    ];
    for &freq in &DEFAULTS {
        if existing
            .iter()
            .all(|b| (b.frequency - freq).abs() > freq * 0.15)
        {
            return freq;
        }
    }
    1_000.0
}

fn upsert_profile(profiles: &mut Vec<EqProfile>, profile: EqProfile) {
    if let Some(existing) = profiles.iter_mut().find(|p| p.name == profile.name) {
        *existing = profile;
    } else {
        profiles.push(profile);
    }
}

fn next_profile_name(profiles: &[EqProfile]) -> String {
    for n in 1..=99 {
        let candidate = format!("Profile {n}");
        if profiles.iter().all(|p| p.name != candidate) {
            return candidate;
        }
    }
    "Custom Profile".to_string()
}

fn dirs_fallback() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn format_hz(hz: f32) -> String {
    if hz >= 1_000.0 {
        format!("{:.2} kHz", hz / 1_000.0)
    } else {
        format!("{hz:.0} Hz")
    }
}

fn filter_kind_label(kind: EqFilterKind) -> SharedString {
    t(match kind {
        EqFilterKind::Peak => "eq_filter_peak",
        EqFilterKind::LowShelf => "eq_filter_low_shelf",
        EqFilterKind::HighShelf => "eq_filter_high_shelf",
        EqFilterKind::LowPass => "eq_filter_low_pass",
        EqFilterKind::HighPass => "eq_filter_high_pass",
        EqFilterKind::Notch => "eq_filter_notch",
        EqFilterKind::BandPass => "eq_filter_band_pass",
        EqFilterKind::AllPass => "eq_filter_all_pass",
    })
}

/// `bg-white/5 border border-white/10 rounded-xl px-3 py-2`: one control box of the top row.
fn panel(cx: &App) -> Div {
    h_flex()
        .min_w_0()
        .gap_2()
        .items_center()
        .px_3()
        .py_2()
        .rounded(style::radius_xl())
        .border_1()
        .border_color(style::white(style::BORDER, cx))
        .bg(style::white(style::RAISED, cx))
}

fn current(cx: &App) -> EqualizerSettings {
    ConfigModel::global(cx)
        .read(cx)
        .config()
        .playback
        .equalizer
        .clone()
}

fn apply(settings: EqualizerSettings, settled: bool, cx: &mut App) {
    let preview = settings.clone();
    if settled {
        ConfigModel::edit(
            cx,
            SettingsEdit::Playback(PlaybackEdit::Equalizer(settings)),
        );
    }
    if !settled && !crate::preview_due(cx) {
        return;
    }
    Link::global(cx).fire(cx, "preview equalizer", move |api| async move {
        api.preview_equalizer(preview).await
    });
}

fn set_band(index: usize, gain: f32, settled: bool, cx: &mut App) {
    let mut settings = current(cx);
    let mut bands = settings.resolved_bands();
    let Some(band) = bands.get_mut(index) else {
        return;
    };
    *band = gain.clamp(BAND_MIN_DB, BAND_MAX_DB);
    settings.bands = bands;
    settings.preset = EqPreset::Custom;
    apply(settings, settled, cx);
}

fn preset_label(preset: EqPreset) -> SharedString {
    t(match preset {
        EqPreset::Flat => "eq_preset_flat",
        EqPreset::BassBoost => "eq_preset_bass_boost",
        EqPreset::TrebleBoost => "eq_preset_treble_boost",
        EqPreset::VocalBoost => "eq_preset_vocal_boost",
        EqPreset::Loudness => "eq_preset_loudness",
        EqPreset::Custom => "eq_preset_custom",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preamp_stack_threshold_sits_above_the_floor() {
        assert!(PREAMP_STACK_BELOW > px(16. * 16.));
    }
}
