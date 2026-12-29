use components::format::t;
use components::settings::{Choice, Toggle};
use components::{Lockable as _, icons, style};
use config::apo::{apo_frequency, apo_number};
use config::{EQ_MAX_PARAMETRIC_BANDS, EqFilterKind, EqualizerSettings, ParametricBand};
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Escape, Input, InputState};
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    Styled, Subscription, div, rems,
};

use super::{DIMMED, Equalizer, GRAPH_BORDER, STEP_DB};

pub(super) struct Typing {
    pub(super) index: usize,
    pub(super) dial: Dial,
    pub(super) from: f32,
    pub(super) input: Entity<InputState>,
    pub(super) _events: Subscription,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Dial {
    Frequency,
    Gain,
    Q,
}

impl Dial {
    pub(super) fn of(self, band: &mut ParametricBand) -> &mut f32 {
        match self {
            Dial::Frequency => &mut band.frequency,
            Dial::Gain => &mut band.gain_db,
            Dial::Q => &mut band.q,
        }
    }

    pub(super) fn read(self, text: &str) -> Option<f32> {
        let text = text.to_ascii_lowercase().replace(char::is_whitespace, "");
        if self != Dial::Frequency {
            return apo_number(&text);
        }
        match text.trim_end_matches("hz").strip_suffix('k') {
            Some(thousands) => apo_number(thousands).map(|khz| khz * 1_000.0),
            None => apo_frequency(&text),
        }
    }

    pub(super) fn set(self, band: &mut ParametricBand, value: f32) {
        *self.of(band) = match self {
            Dial::Frequency => value.clamp(10.0, 24_000.0),
            Dial::Gain => value.clamp(-24.0, 24.0),
            Dial::Q => value.clamp(0.1, 24.0),
        };
    }

    pub(super) fn step(self, band: &mut ParametricBand, up: bool) {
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

    pub(super) fn readout(self, value: f32) -> String {
        match self {
            Dial::Frequency => format_hz(value),
            Dial::Gain => format!("{value:+.1} dB"),
            Dial::Q => format!("Q {value:.2}"),
        }
    }
}

pub(super) fn parametric_editor(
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
                    this.cancel_typing(window, cx);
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

pub(super) fn add_band(settings: &mut EqualizerSettings) {
    if settings.parametric_bands.len() < EQ_MAX_PARAMETRIC_BANDS {
        settings.parametric_bands.push(ParametricBand {
            frequency: next_suggested_freq(&settings.parametric_bands),
            ..Default::default()
        });
    }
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
