//! The equalizer panel, heard live through `preview_equalizer`.

use std::collections::VecDeque;

use components::dialogs::NamePrompt;
use components::format::{t, t_with};
use components::settings::{Choice, READOUT, SliderRow, Toggle, set_slider, slider_state};
use components::{Lockable as _, icons, motion, style, thin_slider};
use config::apo::{
    apo_frequency, apo_number, band_centers, curve_peak_db, export_equalizer_apo,
    frequency_response_db, parse_equalizer_apo,
};
use config::{
    EQ_DEVICE_FALLBACK_KEY, EQ_MAX_PARAMETRIC_BANDS, EqFilterKind, EqPreset, EqProfile,
    EqualizerSettings, ParametricBand, PlaybackEdit, SettingsEdit,
};
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Escape, Input, InputEvent, InputState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Div, ElementId, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, Pixels, Rems, Render, SharedString, Styled,
    Subscription, Window, div, px, relative, rems,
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
const PREAMP_MAX_DB: f32 = 24.0;
const TONE_MIN_DB: f32 = -12.0;
const TONE_MAX_DB: f32 = 12.0;
const STEP_DB: f32 = 0.5;
/// The width a tone box asks for before the two stack: under it the arrows and the value leave no track.
const TONE_ROOM: Rems = rems(21.);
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
/// Narrower than this each band drops its own readout and one line names the band last moved.
const READOUTS_BELOW: Pixels = px(480.);
/// Narrower than this the ten bands sit in two rows of five.
const SPLIT_BELOW: Pixels = px(360.);
/// Narrower than this the preamp's label sits over its slider, which then takes the panel's whole width.
const PREAMP_STACK_BELOW: Pixels = px(560.);

/// Log-spaced sample points (20 Hz..20 kHz) for the live frequency-response graph.
const RESPONSE_POINTS: usize = 48;

fn response_frequencies() -> [f32; RESPONSE_POINTS] {
    std::array::from_fn(|i| {
        let t = i as f32 / (RESPONSE_POINTS - 1) as f32;
        20.0 * (20_000.0_f32 / 20.0).powf(t)
    })
}

/// Where `hz` lies on the graph's logarithmic axis, from 0 to 1.
fn response_position(hz: f32) -> f32 {
    (hz / 20.0).log10() / 3.0
}

/// The level each bar draws: its own point's, or that of a band centred beside it that reaches further.
fn response_bars(settings: &EqualizerSettings, sample_rate: u32) -> Vec<f32> {
    let mut bars = frequency_response_db(settings, sample_rate, &response_frequencies());
    let centers = band_centers(settings);
    let levels = frequency_response_db(settings, sample_rate, &centers);
    for (hz, db) in centers.into_iter().zip(levels) {
        let nearest = (response_position(hz) * (RESPONSE_POINTS - 1) as f32).round();
        if nearest >= 0.0
            && let Some(bar) = bars.get_mut(nearest as usize)
            && db.abs() > bar.abs()
        {
            *bar = db;
        }
    }
    bars
}

/// A band's number being typed over its readout.
struct Typing {
    index: usize,
    dial: Dial,
    /// The value the input opened on.
    from: f32,
    input: Entity<InputState>,
    _events: Subscription,
}

pub struct Equalizer {
    preamp: Entity<SliderState>,
    bass: Entity<SliderState>,
    treble: Entity<SliderState>,
    bands: Vec<Entity<SliderState>>,
    /// The band last moved, by pointer or keys, which a narrow graph reads out.
    touched: Option<usize>,
    drag_baseline: Option<EqualizerSettings>,
    typing: Option<Typing>,
    /// The output whose curve the sliders show.
    route: Option<String>,
    undo_stack: VecDeque<EqualizerSettings>,
    redo_stack: Vec<EqualizerSettings>,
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
        let mut subscriptions = vec![
            cx.observe_in(&config, window, |this, _, window, cx| this.sync(window, cx)),
            cx.observe_in(&player, window, |this, _, window, cx| {
                // Another output can play another rule's curve.
                match route_id(cx) == this.route {
                    true => cx.notify(),
                    false => this.sync(window, cx),
                }
            }),
            Self::on_slide(&preamp, |eq, db| eq.preamp_db = db, cx),
            Self::on_slide(&bass, |eq, db| eq.bass_db = db, cx),
            Self::on_slide(&treble, |eq, db| eq.treble_db = db, cx),
        ];
        for (index, band) in bands.iter().enumerate() {
            subscriptions.push(cx.subscribe(band, move |this, _, event: &SliderEvent, cx| {
                this.touched = Some(index);
                this.slide(event, |eq, db| set_band(eq, index, db), cx);
            }));
        }

        Self {
            preamp,
            bass,
            treble,
            bands,
            touched: None,
            drag_baseline: None,
            typing: None,
            route: route_id(cx),
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            _subscriptions: subscriptions,
        }
    }

    fn push_undo(&mut self, snapshot: EqualizerSettings) {
        if self.undo_stack.len() >= MAX_UNDO_STEPS {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(snapshot);
    }

    /// A press or drag that ends where it began is no step, and keeps what can be redone.
    fn record_undo(&mut self, prior: EqualizerSettings, cx: &App) {
        if prior != stored(cx) {
            self.push_undo(prior);
            self.redo_stack.clear();
        }
    }

    fn on_slide(
        slider: &Entity<SliderState>,
        write: fn(&mut EqualizerSettings, f32),
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.subscribe(slider, move |this, _, event: &SliderEvent, cx| {
            this.slide(event, write, cx)
        })
    }

    /// One undo step per drag: the settings before its first change.
    fn slide(
        &mut self,
        event: &SliderEvent,
        write: impl FnOnce(&mut EqualizerSettings, f32),
        cx: &mut Context<Self>,
    ) {
        let (value, settled) = match event {
            SliderEvent::Change(value) => (value.end(), false),
            SliderEvent::Release(value) => (value.end(), true),
        };
        let prior = self.drag_baseline.take().unwrap_or_else(|| stored(cx));
        let mut next = current(cx);
        write(&mut next, value);
        apply(next, settled, cx);
        match settled {
            true => self.record_undo(prior, cx),
            false => self.drag_baseline = Some(prior),
        }
    }

    /// Change what `current` shows and keep the result.
    fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut EqualizerSettings)) {
        // Pressing a button does not blur an open number, which has to land before the change does.
        self.finish_typing(cx);
        let mut next = current(cx);
        change(&mut next);
        self.commit(next, cx);
    }

    fn edit_band(
        &mut self,
        cx: &mut Context<Self>,
        index: usize,
        change: impl FnOnce(&mut ParametricBand),
    ) {
        self.edit(cx, |eq| {
            if let Some(band) = eq.parametric_bands.get_mut(index) {
                change(band);
            }
        });
    }

    /// [`Self::edit`] as a control's handler for the value it picked.
    fn edits<T, F: Fn(&mut EqualizerSettings, T) + 'static>(
        cx: &Context<Self>,
        change: F,
    ) -> impl Fn(T, &mut App) + use<T, F> {
        let this = cx.weak_entity();
        move |value, cx| {
            this.update(cx, |this, cx| this.edit(cx, |eq| change(eq, value)))
                .ok();
        }
    }

    /// Keep `next`, an edited copy of what `current` shows.
    fn commit(&mut self, next: EqualizerSettings, cx: &mut Context<Self>) {
        self.store(stored(cx).keep_edit(next, route_id(cx).as_deref()), cx);
    }

    fn store(&mut self, next: EqualizerSettings, cx: &mut Context<Self>) {
        let prior = stored(cx);
        if prior == next {
            return;
        }
        write(next, true, cx);
        self.record_undo(prior, cx);
        cx.notify();
    }

    /// Bind `device` to the picked profile, or let it go; the user's own curve is not touched.
    fn rule_setter(
        cx: &Context<Self>,
        device: String,
    ) -> impl Fn(Option<String>, &mut App) + use<> {
        let this = cx.weak_entity();
        move |profile, cx| {
            let mut next = stored(cx);
            match profile {
                Some(name) => next.device_profiles.insert(device.clone(), name),
                None => next.device_profiles.remove(&device),
            };
            this.update(cx, |this, cx| this.store(next, cx)).ok();
        }
    }

    fn start_typing(
        &mut self,
        index: usize,
        dial: Dial,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.finish_typing(cx);
        let Some(mut band) = current(cx).parametric_bands.into_iter().nth(index) else {
            return;
        };
        let from = *dial.of(&mut band);
        let input = cx.new(|cx| InputState::new(window, cx).default_value(from.to_string()));
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        let events = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if let InputEvent::PressEnter { .. } | InputEvent::Blur = event {
                this.finish_typing(cx);
            }
        });
        self.typing = Some(Typing {
            index,
            dial,
            from,
            input,
            _events: events,
        });
        cx.notify();
    }

    /// Keep the number typed; anything else leaves the band as it was.
    fn finish_typing(&mut self, cx: &mut Context<Self>) {
        let Some(typing) = self.typing.take() else {
            return;
        };
        let typed = typing.input.read(cx).value();
        if let Some(value) = typing.dial.read(&typed) {
            self.edit_band(cx, typing.index, |band| typing.dial.set(band, value));
        }
        cx.notify();
    }

    /// Ask what to save the curve as, suggesting the profile it came from.
    fn ask_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = current(cx);
        let suggested = settings
            .active_profile
            .unwrap_or_else(|| next_profile_name(&settings.profiles));
        let this = cx.weak_entity();
        NamePrompt::create(t("eq_save_profile"), suggested, move |name, cx| {
            this.update(cx, |this, cx| {
                let mut next = current(cx);
                match save_profile(&mut next, profile_name(&name)) {
                    true => this.commit(next, cx),
                    false => name_taken(&name, cx),
                }
            })
            .ok();
        })
        .required(t("eq_profile_name_required"))
        .open(window, cx);
    }

    fn ask_rename(&mut self, from: String, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        NamePrompt::rename(t("eq_rename_profile"), from.clone(), move |name, cx| {
            this.update(cx, |this, cx| {
                // Past `commit`, which would take the new name under a device rule for another profile.
                let mut next = stored(cx);
                match rename_profile(&mut next, &from, profile_name(&name)) {
                    true => this.store(next, cx),
                    false => name_taken(&name, cx),
                }
            })
            .ok();
        })
        .required(t("eq_profile_name_required"))
        .open(window, cx);
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        let Some(prev) = self.undo_stack.pop_back() else {
            return;
        };
        self.redo_stack.push(stored(cx));
        write(prev, true, cx);
        cx.notify();
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        self.finish_typing(cx);
        let Some(next) = self.redo_stack.pop() else {
            return;
        };
        self.push_undo(stored(cx));
        write(next, true, cx);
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
            let Some(paths) = store::picked(picked, cx).await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let bytes = match std::fs::read(&path) {
                Ok(bytes) => bytes,
                Err(error) => {
                    let error = error.to_string().into();
                    cx.update(|cx| {
                        Notices::error(t_with("eq_apo_read_failed", &[("error", error)]), cx)
                    });
                    return;
                }
            };
            // An older tool may write a comment in a local code page; the numbers are ASCII all the same.
            let Some(profile) = parse_equalizer_apo(&String::from_utf8_lossy(&bytes)) else {
                cx.update(|cx| Notices::error(t("eq_apo_no_filters"), cx));
                return;
            };
            this.update(cx, |this, cx| {
                let mut next = current(cx);
                let name = path
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .map(profile_name)
                    .filter(|name| !name.is_empty())
                    .map_or_else(|| next_profile_name(&next.profiles), str::to_string);
                next.enabled = true;
                let imported = EqProfile {
                    name: name.clone(),
                    preamp_db: profile.preamp_db,
                    bands: profile.bands,
                    // The file's preamp is the headroom; more of it plays the curve too quietly.
                    auto_preamp: profile.preamp_db == 0.0,
                    // The file is the whole curve, so shelves it does not give are flat.
                    bass_db: Some(profile.bass_db),
                    treble_db: Some(profile.treble_db),
                };
                next.apply_profile(&imported);
                upsert_profile(&mut next.profiles, imported);
                this.commit(next, cx);
                let notice = match profile.skipped {
                    0 => t_with("eq_apo_imported", &[("name", name.into())]),
                    skipped => t_with(
                        "eq_apo_imported_partly",
                        &[("name", name.into()), ("count", skipped.into())],
                    ),
                };
                Notices::info(notice, cx);
            })
            .ok();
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
        let chosen = cx.prompt_for_new_path(&crate::logs::export_dir(), Some(&default_name));
        cx.spawn(async move |_, cx| {
            let Some(path) = store::picked(chosen, cx).await else {
                return;
            };
            cx.update(|cx| match std::fs::write(&path, text) {
                Ok(()) => Notices::info(t("eq_apo_exported"), cx),
                Err(error) => Notices::error(
                    t_with(
                        "eq_apo_write_failed",
                        &[("error", error.to_string().into())],
                    ),
                    cx,
                ),
            });
        })
        .detach();
    }

    /// Follow the config: a preset, a daemon-side change or another row moved the curve.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let route = route_id(cx);
        let mut settings = current(cx);
        // An open number belongs to the value it was opened on, not to what took its place.
        self.typing.take_if(|typing| {
            route != self.route
                || settings
                    .parametric_bands
                    .get_mut(typing.index)
                    .is_none_or(|band| *typing.dial.of(band) != typing.from)
        });
        self.route = route;
        set_slider(&self.preamp, settings.preamp_db, window, cx);
        set_slider(&self.bass, settings.bass_db, window, cx);
        set_slider(&self.treble, settings.treble_db, window, cx);
        // A preset's ten bands are swept by `render` instead, so they are left alone here.
        if settings.preset == EqPreset::Custom {
            for (band, gain) in self.bands.iter().zip(settings.resolved_bands()) {
                set_slider(band, gain, window, cx);
            }
        }
        cx.notify();
    }

    /// The ten sliders a preset moves at once, each tweened; sampled even mid-drag so the next sweep starts there.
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
        let ruling = settings
            .rule_profile(route.as_ref().map(|route| route.id.as_str()))
            .map(|profile| profile.name.clone());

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

        v_flex()
            .w_full()
            .gap_3()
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
                            .on_change(cx.listener(|this, on: &bool, _, cx| {
                                this.edit(cx, |eq| eq.enabled = *on);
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
                        .on_change(Self::edits(cx, set_mode))
                        // A profile holds a parametric curve only.
                        .lock(locked || ruling.is_some()),
                    )
                    .child(
                        Button::new("eq-undo")
                            .ghost()
                            .small()
                            .disabled(!can_undo)
                            .label(t("undo"))
                            .on_click(cx.listener(|this, _, _, cx| this.undo(cx))),
                    )
                    .child(
                        Button::new("eq-redo")
                            .ghost()
                            .small()
                            .disabled(!can_redo)
                            .label(t("redo"))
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
            .when_some(ruling, |root, name| {
                root.child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(t_with("eq_device_rule_plays", &[("name", name.into())])),
                )
            })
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
                                    .on_change(Self::edits(cx, set_preset))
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
                                                this.edit(cx, |eq| eq.auto_preamp = *on);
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
                                                this.edit(cx, |eq| eq.limiter = *on);
                                            })),
                                    ),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .flex_wrap()
                    .when(!enabled, |row| row.opacity(DIMMED))
                    .child(
                        panel(cx)
                            .flex_1()
                            .flex_basis(TONE_ROOM)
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
                            .flex_basis(TONE_ROOM)
                            .child(div().text_xs().text_color(muted).child(t("eq_treble")))
                            .child(
                                SliderRow::new(&self.treble)
                                    .fill(true)
                                    .readout(|db| SharedString::from(format!("{db:+.1} dB")))
                                    .lock(locked),
                            ),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .when(!enabled, |graph| graph.opacity(DIMMED))
                    .child(response_graph(&settings, cx)),
            )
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
                    self.typing.as_ref(),
                    enabled,
                    locked,
                    cx,
                ))
            })
            .child(profiles_and_device_rules(
                &settings,
                route.as_ref(),
                locked,
                cx,
            ))
    }
}

fn response_graph(settings: &EqualizerSettings, cx: &App) -> impl IntoElement {
    let sample_rate = PlayerModel::global(cx)
        .read(cx)
        .state()
        .signal_path
        .as_ref()
        .map(|s| s.output_sample_rate)
        .filter(|&r| r > 0)
        .unwrap_or(48_000);
    let curve = response_bars(settings, sample_rate);
    let peak = curve_peak_db(settings, sample_rate);
    let effective_peak = if settings.auto_preamp {
        settings.preamp_db
    } else {
        peak + settings.preamp_db
    };
    let clip_risk = !settings.limiter && effective_peak > 0.2;

    let accent = cx.theme().primary;
    let muted = cx.theme().muted_foreground;
    let danger = cx.theme().danger;
    let border = cx.theme().border;
    let half_h = 34.0_f32;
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
                            t_with("eq_peak_level", &[("db", format!("{peak:+.1}").into())])
                        }),
                ),
        )
        .child(
            div()
                .relative()
                .w_full()
                .h(px(half_h * 2.0))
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
            div()
                .relative()
                .w_full()
                .h(rems(1.))
                .text_size(style::text_11())
                .text_color(style::ink(BAND_LABEL, cx))
                .child(div().absolute().left_0().child("20 Hz"))
                .children(
                    [
                        (100.0, "100 Hz"),
                        (500.0, "500 Hz"),
                        (1_000.0, "1 kHz"),
                        (5_000.0, "5 kHz"),
                    ]
                    .map(|(hz, label)| {
                        // A box without a width centres its label on the frequency.
                        h_flex()
                            .absolute()
                            .left(relative(response_position(hz)))
                            .w_0()
                            .justify_center()
                            .child(div().flex_none().whitespace_nowrap().child(label))
                    }),
                )
                .child(div().absolute().right_0().child("20 kHz")),
        )
}

fn parametric_editor(
    settings: &EqualizerSettings,
    typing: Option<&Typing>,
    enabled: bool,
    locked: bool,
    cx: &Context<Equalizer>,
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
                        .on_click(cx.listener(|this, _, _, cx| this.edit(cx, add_band))),
                ),
        )
        .children(
            settings
                .parametric_bands
                .iter()
                .enumerate()
                .map(|(idx, band)| {
                    let dial = |dial: Dial| {
                        let label = dial.readout(*dial.of(&mut band.clone()));
                        let input = typing
                            .filter(|typing| (typing.index, typing.dial) == (idx, dial))
                            .map(|typing| &typing.input);
                        stepper(idx, dial, label, input, locked, cx)
                    };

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
                                .enabled(band.enabled)
                                .disabled(locked)
                                .on_change(cx.listener(move |this, on: &bool, _, cx| {
                                    this.edit_band(cx, idx, |band| band.enabled = *on);
                                })),
                        )
                        .child(
                            Choice::listed(
                                SharedString::from(format!("eq-p-kind-{idx}")),
                                band.kind,
                                EqFilterKind::ALL.iter().copied(),
                                filter_kind_label,
                            )
                            .on_change(Equalizer::edits(cx, move |eq, kind| {
                                if let Some(band) = eq.parametric_bands.get_mut(idx) {
                                    band.kind = kind;
                                }
                            }))
                            .lock(locked),
                        )
                        .child(dial(Dial::Frequency))
                        .when(band.kind.uses_gain(), |row| row.child(dial(Dial::Gain)))
                        .child(dial(Dial::Q))
                        .child(
                            Button::new(SharedString::from(format!("eq-p-del-{idx}")))
                                .ghost()
                                .small()
                                .disabled(locked)
                                .child(icons::icon(icons::CLOSE).text_color(muted))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.edit(cx, |eq| {
                                        if idx < eq.parametric_bands.len() {
                                            eq.parametric_bands.remove(idx);
                                        }
                                    });
                                })),
                        )
                }),
        )
}

/// A number a parametric band holds.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Dial {
    Frequency,
    Gain,
    Q,
}

impl Dial {
    fn of(self, band: &mut ParametricBand) -> &mut f32 {
        match self {
            Dial::Frequency => &mut band.frequency,
            Dial::Gain => &mut band.gain_db,
            Dial::Q => &mut band.q,
        }
    }

    fn read(self, text: &str) -> Option<f32> {
        let text = text.to_ascii_lowercase().replace(char::is_whitespace, "");
        if self != Dial::Frequency {
            return apo_number(&text);
        }
        match text.trim_end_matches("hz").strip_suffix('k') {
            Some(thousands) => apo_number(thousands).map(|khz| khz * 1_000.0),
            None => apo_frequency(&text),
        }
    }

    fn set(self, band: &mut ParametricBand, value: f32) {
        *self.of(band) = match self {
            Dial::Frequency => value.clamp(10.0, 24_000.0),
            Dial::Gain => value.clamp(-24.0, 24.0),
            Dial::Q => value.clamp(0.1, 24.0),
        };
    }

    fn step(self, band: &mut ParametricBand, up: bool) {
        let value = *self.of(band);
        let (step, ratio) = match self {
            Dial::Frequency => (0.0, 1.15),
            Dial::Gain => (STEP_DB, 1.0),
            Dial::Q => (0.0, 1.2),
        };
        let next = match up {
            true => value * ratio + step,
            false => value / ratio - step,
        };
        self.set(band, next);
    }

    fn readout(self, value: f32) -> String {
        match self {
            Dial::Frequency => format_hz(value),
            Dial::Gain => format!("{value:+.1} dB"),
            Dial::Q => format!("Q {value:.2}"),
        }
    }
}

fn stepper(
    idx: usize,
    dial: Dial,
    label: String,
    input: Option<&Entity<InputState>>,
    locked: bool,
    cx: &Context<Equalizer>,
) -> impl IntoElement {
    let button = |glyph: &'static str, up: bool| {
        Button::new(SharedString::from(format!("eq-p-{dial:?}-{up}-{idx}")))
            .ghost()
            .xsmall()
            .disabled(locked)
            .label(glyph)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.edit_band(cx, idx, |band| dial.step(band, up));
            }))
    };
    h_flex()
        .gap_1()
        .items_center()
        .child(button("-", false))
        .child(match input {
            Some(input) => div()
                .w(rems(5.))
                .on_action(cx.listener(|this, _: &Escape, window, cx| {
                    // Dropped before the field blurs, which would keep the number.
                    this.typing = None;
                    window.blur(cx);
                    cx.notify();
                }))
                .child(Input::new(input).xsmall())
                .into_any_element(),
            None => Button::new(SharedString::from(format!("eq-p-{dial:?}-{idx}")))
                .ghost()
                .xsmall()
                .min_w(rems(3.625))
                .disabled(locked)
                .label(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.start_typing(idx, dial, window, cx);
                }))
                .into_any_element(),
        })
        .child(button("+", true))
}

fn profiles_and_device_rules(
    settings: &EqualizerSettings,
    route: Option<&api::OutputRoute>,
    locked: bool,
    cx: &Context<Equalizer>,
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
    // Under a rule there is always a profile; the rule itself is what lets go of it.
    let mut active_choices = profile_choices.clone();
    if settings.rule_profile(route_id.as_deref()).is_some() {
        active_choices.remove(0);
    }
    let route_name = route
        .map(|r| r.name.clone())
        .unwrap_or_else(|| t("eq_current_device").to_string());
    // ALSA's default does not say which output the sound server put behind it.
    let shares_rule = route.is_some_and(|r| r.system_default && r.id == "alsa:default");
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
                        active_choices,
                    )
                    .on_change(Equalizer::edits(cx, pick_profile))
                    .lock(locked),
                )
                .child(
                    Button::new("eq-save-profile")
                        .custom(style::soft_button(fg, cx))
                        .small()
                        .disabled(locked)
                        .label(t("eq_save_profile"))
                        .on_click(cx.listener(|this, _, window, cx| this.ask_save(window, cx))),
                )
                .when_some(settings.active_profile.clone(), |row, active| {
                    let renamed = active.clone();
                    row.child(
                        Button::new("eq-rename-profile")
                            .ghost()
                            .small()
                            .disabled(locked)
                            .label(t("eq_rename_profile"))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.ask_rename(renamed.clone(), window, cx);
                            })),
                    )
                    .child(
                        Button::new("eq-delete-profile")
                            .ghost()
                            .small()
                            .disabled(locked)
                            .label(t("eq_delete_profile"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.edit(cx, |eq| delete_profile(eq, &active));
                            })),
                    )
                }),
        )
        .when(!settings.profiles.is_empty(), |panel| {
            panel
                .when_some(route_id, |panel, device| {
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
                                .on_change(Equalizer::rule_setter(cx, device))
                                .lock(locked),
                            ),
                    )
                })
                .when(shares_rule, |panel| {
                    panel.child(
                        div()
                            .text_xs()
                            .text_color(style::slate_500(cx))
                            .child(t("eq_device_rule_default")),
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
                            .on_change(Equalizer::rule_setter(
                                cx,
                                EQ_DEVICE_FALLBACK_KEY.to_string(),
                            ))
                            .lock(locked),
                        ),
                )
        })
}

fn set_mode(settings: &mut EqualizerSettings, parametric: bool) {
    if parametric && settings.parametric_bands.is_empty() {
        settings.parametric_bands = settings.curve_bands();
    }
    if parametric != settings.parametric_mode {
        settings.parametric_mode = parametric;
        // The other mode's curve is not the profile's, and saving it must not write over the profile.
        settings.active_profile = None;
    }
}

fn set_preset(settings: &mut EqualizerSettings, preset: EqPreset) {
    settings.preset = preset;
    if let Some(preamp_db) = preset.default_preamp_db() {
        settings.preamp_db = preamp_db;
    }
}

fn add_band(settings: &mut EqualizerSettings) {
    if settings.parametric_bands.len() < EQ_MAX_PARAMETRIC_BANDS {
        settings.parametric_bands.push(ParametricBand {
            frequency: next_suggested_freq(&settings.parametric_bands),
            ..Default::default()
        });
    }
}

fn pick_profile(settings: &mut EqualizerSettings, picked: Option<String>) {
    let profile = settings
        .profiles
        .iter()
        .find(|profile| Some(&profile.name) == picked.as_ref())
        .cloned();
    match profile {
        Some(profile) => settings.apply_profile(&profile),
        None => settings.active_profile = None,
    }
}

/// Save the curve as `name`, unless that would write over a profile other than the active one.
fn save_profile(settings: &mut EqualizerSettings, name: &str) -> bool {
    if settings.active_profile.as_deref() != Some(name) && has_profile(settings, name) {
        return false;
    }
    let profile = EqProfile {
        name: name.to_string(),
        preamp_db: settings.preamp_db,
        bands: settings.curve_bands(),
        auto_preamp: settings.auto_preamp,
        bass_db: Some(settings.bass_db),
        treble_db: Some(settings.treble_db),
    };
    upsert_profile(&mut settings.profiles, profile);
    settings.active_profile = Some(name.to_string());
    true
}

/// Rename a profile along with the rules that name it, unless `to` is taken.
fn rename_profile(settings: &mut EqualizerSettings, from: &str, to: &str) -> bool {
    if from != to && has_profile(settings, to) {
        return false;
    }
    settings
        .profiles
        .iter_mut()
        .map(|profile| &mut profile.name)
        .chain(settings.device_profiles.values_mut())
        .chain(&mut settings.active_profile)
        .filter(|name| *name == from)
        .for_each(|name| *name = to.to_string());
    true
}

fn has_profile(settings: &EqualizerSettings, name: &str) -> bool {
    settings.profiles.iter().any(|held| held.name == name)
}

fn name_taken(name: &str, cx: &mut App) {
    let name = profile_name(name).to_string().into();
    Notices::error(t_with("eq_profile_name_taken", &[("name", name)]), cx);
}

fn delete_profile(settings: &mut EqualizerSettings, name: &str) {
    settings.profiles.retain(|profile| profile.name != name);
    settings.device_profiles.retain(|_, rule| rule != name);
    settings.active_profile = None;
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

/// `name` as a profile can hold it, 80 bytes at most.
fn profile_name(name: &str) -> &str {
    let name = name.trim();
    name[..name.floor_char_boundary(80)].trim_end()
}

fn next_profile_name(profiles: &[EqProfile]) -> String {
    (1..=profiles.len() + 1)
        .map(|n| t_with("eq_profile_numbered", &[("number", n.into())]).to_string())
        .find(|name| profiles.iter().all(|profile| profile.name != *name))
        .unwrap_or_default()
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

fn stored(cx: &App) -> EqualizerSettings {
    ConfigModel::global(cx)
        .read(cx)
        .config()
        .playback
        .equalizer
        .clone()
}

fn route_id(cx: &App) -> Option<String> {
    let state = PlayerModel::global(cx).read(cx).state();
    state.output.as_ref().map(|route| route.id.clone())
}

/// What plays on the current output, the way the daemon resolves its rule.
fn current(cx: &App) -> EqualizerSettings {
    stored(cx).resolved_for_device(route_id(cx).as_deref())
}

fn apply(edited: EqualizerSettings, settled: bool, cx: &mut App) {
    let next = stored(cx).keep_edit(edited, route_id(cx).as_deref());
    write(next, settled, cx);
}

/// Save the settings and preview them; a `settled` drag always previews, or the engine would sit on a stale curve.
fn write(settings: EqualizerSettings, settled: bool, cx: &mut App) {
    let preview = settings.resolved_for_device(route_id(cx).as_deref());
    ConfigModel::edit(
        cx,
        SettingsEdit::Playback(PlaybackEdit::Equalizer(settings)),
    );
    if !settled && !crate::preview_due(cx) {
        return;
    }
    Link::global(cx).fire(cx, "preview equalizer", move |api| async move {
        api.preview_equalizer(preview).await
    });
}

fn set_band(settings: &mut EqualizerSettings, index: usize, gain: f32) {
    let mut bands = settings.resolved_bands();
    let Some(band) = bands.get_mut(index) else {
        return;
    };
    *band = gain.clamp(BAND_MIN_DB, BAND_MAX_DB);
    settings.bands = bands;
    settings.preset = EqPreset::Custom;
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
    use gpui_kit::{TestAppContext, VisualTestContext};

    use super::*;

    fn open(cx: &mut TestAppContext) -> (Entity<Equalizer>, &mut VisualTestContext) {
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
        cx.add_window_view(Equalizer::new)
    }

    #[gpui_kit::test]
    fn a_slider_that_ends_where_it_began_keeps_the_redo_steps(cx: &mut TestAppContext) {
        let (panel, cx) = open(cx);
        let drag = |to: &[f32], cx: &mut VisualTestContext| {
            let preamp = panel.read_with(cx, |panel, _| panel.preamp.clone());
            for db in to {
                preamp.update(cx, |_, cx| cx.emit(SliderEvent::Change((*db).into())));
            }
            let last = to[to.len() - 1];
            preamp.update(cx, |_, cx| cx.emit(SliderEvent::Release(last.into())));
        };
        let steps = |cx: &mut VisualTestContext| {
            panel.read_with(cx, |panel, _| {
                (panel.undo_stack.len(), panel.redo_stack.len())
            })
        };

        drag(&[-1.0, -3.0], cx);
        assert_eq!(steps(cx), (1, 0), "a drag is one step");
        panel.update(cx, |panel, cx| panel.undo(cx));
        drag(&[0.0], cx);
        drag(&[-2.0, 0.0], cx);
        assert_eq!(steps(cx), (0, 1));
        panel.update(cx, |panel, cx| panel.redo(cx));
        assert_eq!(cx.update(|_, cx| stored(cx).preamp_db), -3.0);
    }

    #[gpui_kit::test]
    fn a_band_takes_the_number_typed_over_its_readout(cx: &mut TestAppContext) {
        let (panel, cx) = open(cx);
        panel.update(cx, |panel, cx| {
            panel.edit(cx, |eq| set_mode(eq, true));
        });
        for (dial, typed, kept) in [
            (Dial::Frequency, "3,150", 3_150.0),
            (Dial::Frequency, "100 Hz", 100.0),
            (Dial::Frequency, "3.15 kHz", 3_150.0),
            (Dial::Frequency, "2k", 2_000.0),
            (Dial::Frequency, "99999", 24_000.0),
            (Dial::Frequency, "loud", 24_000.0),
            (Dial::Gain, "+3 dB", 3.0),
        ] {
            panel.update_in(cx, |panel, window, cx| {
                panel.start_typing(4, dial, window, cx);
            });
            cx.simulate_input(typed);
            cx.simulate_keystrokes("enter");
            let mut settings = cx.update(|_, cx| current(cx));
            let value = *dial.of(&mut settings.parametric_bands[4]);
            assert_eq!(value, kept, "after typing {typed}");
            assert!(panel.read_with(cx, |panel, _| panel.typing.is_none()));
        }
    }

    #[gpui_kit::test]
    fn escape_leaves_the_band_as_it_was(cx: &mut TestAppContext) {
        let (panel, cx) = open(cx);
        cx.update(|window, _| window.activate_window());
        panel.update(cx, |panel, cx| {
            panel.edit(cx, |eq| set_mode(eq, true));
        });
        let before = cx.update(|_, cx| stored(cx));
        panel.update_in(cx, |panel, window, cx| {
            panel.start_typing(4, Dial::Frequency, window, cx);
        });
        cx.simulate_input("715");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert!(panel.read_with(cx, |panel, _| panel.typing.is_none()));
        assert_eq!(cx.update(|_, cx| stored(cx)), before);
    }

    #[gpui_kit::test]
    fn an_open_number_does_not_write_over_a_later_change(cx: &mut TestAppContext) {
        let (panel, cx) = open(cx);
        cx.update(|window, _| window.activate_window());
        panel.update(cx, |panel, cx| {
            panel.edit(cx, |eq| set_mode(eq, true));
        });
        let start = |typed: &str, cx: &mut VisualTestContext| {
            panel.update_in(cx, |panel, window, cx| {
                panel.start_typing(4, Dial::Gain, window, cx);
            });
            cx.simulate_input(typed);
        };
        let step = |cx: &mut VisualTestContext| {
            panel.update(cx, |panel, cx| {
                panel.edit_band(cx, 4, |band| Dial::Gain.step(band, true));
            });
        };
        let blurred = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| window.blur(cx));
            cx.run_until_parked();
            cx.update(|_, cx| current(cx).parametric_bands[4].gain_db)
        };

        start("", cx);
        step(cx);
        assert_eq!(blurred(cx), 0.5);
        start("6", cx);
        panel.update(cx, |panel, cx| panel.undo(cx));
        assert_eq!(blurred(cx), 0.5, "the number typed is the step undone");
        start("", cx);
        panel.update(cx, |panel, cx| panel.redo(cx));
        assert_eq!(blurred(cx), 6.0);

        start("3", cx);
        step(cx);
        assert_eq!(blurred(cx), 3.5, "the step counts from the number typed");

        start("6", cx);
        cx.update(|_, cx| {
            let mut elsewhere = stored(cx);
            elsewhere.parametric_bands[4].gain_db = -2.0;
            write(elsewhere, true, cx);
        });
        assert_eq!(blurred(cx), -2.0);

        start("6", cx);
        panel.update(cx, |panel, _| panel.route = Some("dac".into()));
        cx.update(|_, cx| PlayerModel::global(cx).update(cx, |_, cx| cx.notify()));
        assert_eq!(blurred(cx), -2.0, "another output's curve is showing");

        start("6", cx);
        assert_eq!(blurred(cx), 6.0);
    }

    #[test]
    fn a_curve_saved_after_a_mode_switch_leaves_the_old_profile_alone() {
        let mut settings = EqualizerSettings::default();
        let headphones = EqProfile {
            name: "Headphones".into(),
            preamp_db: -6.0,
            bands: vec![ParametricBand::default()],
            auto_preamp: false,
            bass_db: None,
            treble_db: None,
        };
        settings.profiles.push(headphones.clone());
        pick_profile(&mut settings, Some("Headphones".into()));
        set_mode(&mut settings, false);
        set_preset(&mut settings, EqPreset::BassBoost);
        assert_eq!(settings.active_profile, None);
        assert!(!save_profile(&mut settings, "Headphones"));
        assert_eq!(settings.profiles, [headphones]);

        assert!(save_profile(&mut settings, "Speakers"));
        assert!(save_profile(&mut settings, "Speakers"));
        assert_eq!(
            settings.profiles.len(),
            2,
            "a second save updates the first"
        );
    }

    #[test]
    fn a_profile_picked_again_brings_its_shelves_back() {
        let mut settings = EqualizerSettings {
            bass_db: 2.0,
            treble_db: -3.0,
            ..Default::default()
        };
        assert!(save_profile(&mut settings, "Shelved"));
        settings.bass_db = 0.0;
        settings.treble_db = 0.0;
        settings.active_profile = None;
        assert!(save_profile(&mut settings, "Flat"));

        pick_profile(&mut settings, Some("Shelved".into()));
        assert_eq!((settings.bass_db, settings.treble_db), (2.0, -3.0));
        pick_profile(&mut settings, Some("Flat".into()));
        assert_eq!((settings.bass_db, settings.treble_db), (0.0, 0.0));
    }

    #[test]
    fn a_renamed_profile_keeps_its_rules() {
        let profile = |name: &str| EqProfile {
            name: name.into(),
            preamp_db: 0.0,
            bands: Vec::new(),
            auto_preamp: true,
            bass_db: None,
            treble_db: None,
        };
        let mut settings = EqualizerSettings {
            profiles: vec![profile("a"), profile("b")],
            active_profile: Some("a".into()),
            device_profiles: [("dac".into(), "a".into()), ("tv".into(), "b".into())].into(),
            ..Default::default()
        };
        assert!(!rename_profile(&mut settings, "a", "b"));
        assert!(rename_profile(&mut settings, "a", "c"));
        assert_eq!(settings.profiles, [profile("c"), profile("b")]);
        assert_eq!(settings.active_profile.as_deref(), Some("c"));
        assert_eq!(settings.device_profiles["dac"], "c");
        assert_eq!(settings.device_profiles["tv"], "b");
    }

    #[test]
    fn a_long_name_is_cut_to_what_the_config_takes() {
        assert_eq!(profile_name("  Living room "), "Living room");
        assert_eq!(profile_name(&"ş".repeat(60)), "ş".repeat(40));
    }

    #[test]
    fn axis_labels_sit_where_the_curve_is_sampled() {
        let freqs = response_frequencies();
        for (index, hz) in freqs.into_iter().enumerate() {
            let sampled_at = index as f32 / (RESPONSE_POINTS - 1) as f32;
            assert!((response_position(hz) - sampled_at).abs() < 1e-3, "{hz} Hz");
        }
    }

    #[test]
    fn a_narrow_band_between_two_bars_still_shows() {
        let freqs = response_frequencies();
        let settings = EqualizerSettings {
            parametric_mode: true,
            parametric_bands: vec![ParametricBand {
                frequency: (freqs[20] * freqs[21]).sqrt(),
                gain_db: 12.0,
                q: 24.0,
                ..Default::default()
            }],
            ..Default::default()
        };
        let highest = response_bars(&settings, 48_000)
            .into_iter()
            .fold(0.0, f32::max);
        assert!((highest - 12.0).abs() < 0.1, "{highest}");
    }

    #[test]
    fn preamp_stack_threshold_sits_above_the_floor() {
        assert!(PREAMP_STACK_BELOW > px(16. * 16.));
    }
}
