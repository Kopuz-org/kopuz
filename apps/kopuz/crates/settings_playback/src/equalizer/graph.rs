use components::format::{t, t_with};
use components::style;
use config::EqualizerSettings;
use config::apo::{band_centers, curve_peak_db, frequency_response_db};
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::{App, IntoElement, ParentElement as _, Styled, div, px, relative, rems};

use super::{BAND_LABEL, GRAPH_BORDER};

pub(super) const RESPONSE_POINTS: usize = 48;

pub(super) fn response_frequencies() -> [f32; RESPONSE_POINTS] {
    std::array::from_fn(|i| {
        let t = i as f32 / (RESPONSE_POINTS - 1) as f32;
        20.0 * (20_000.0_f32 / 20.0).powf(t)
    })
}

pub(super) fn response_position(hz: f32) -> f32 {
    (hz / 20.0).log10() / 3.0
}

pub(super) fn response_bars(settings: &EqualizerSettings, sample_rate: u32) -> Vec<f32> {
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

pub(super) fn response_graph(settings: &EqualizerSettings, cx: &App) -> impl IntoElement {
    let sample_rate = 48_000;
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
