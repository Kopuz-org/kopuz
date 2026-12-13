//! The Activity page's analytical Recap and unified listening log across all
//! connected music sources.

use api::{ListenLogEntry, ListeningRecap, RecapEntry, RecapPeak, RecapPeriod, RecapUnit, Table};
use components::format::{t, t_with};
use components::{
    Cover, EmptyState, Loading, RankedList, Segment, Segmented, TileRow, icons, style,
};
use gpui_kit::component::button::Button;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, PathPromptOptions, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px, relative,
};
use store::{Link, Query, Route};

use crate::bar::stat_card;

// A counted listen announces itself as a recents change.
const TABLES: &[Table] = &[Table::Tracks, Table::Recents];
const LOG_LIMIT: u32 = 100;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RecapMode {
    Summary,
    History,
}

pub(crate) struct Recap {
    period: RecapPeriod,
    all_sources: bool,
    mode: RecapMode,
    importing: bool,
    import_status: Option<SharedString>,
    recap: Entity<Query<ListeningRecap>>,
    log: Entity<Query<Vec<ListenLogEntry>>>,
    scroll: ScrollHandle,
    _observe_recap: Subscription,
    _observe_log: Subscription,
}

fn period_label(period: RecapPeriod) -> SharedString {
    t(match period {
        RecapPeriod::Day => "recap_period_day",
        RecapPeriod::Week => "recap_period_week",
        RecapPeriod::Month => "recap_period_month",
        RecapPeriod::Year => "recap_period_year",
        RecapPeriod::AllTime => "recap_period_all_time",
    })
}

fn period_key(period: RecapPeriod) -> &'static str {
    match period {
        RecapPeriod::Day => "day",
        RecapPeriod::Week => "week",
        RecapPeriod::Month => "month",
        RecapPeriod::Year => "year",
        RecapPeriod::AllTime => "all-time",
    }
}

/// The busiest stretch's label and value, in the unit its period counts in.
fn peak_text(peak: &RecapPeak) -> (SharedString, SharedString) {
    let month = || t_with("recap_month", &[("month", peak.month.into())]).to_string();
    match peak.unit {
        RecapUnit::Hour => (
            t("recap_busiest_hour"),
            t_with(
                "recap_peak_hour",
                &[("hour", format!("{:02}", peak.hour).into())],
            ),
        ),
        RecapUnit::Day => (
            t("recap_busiest_day"),
            t_with(
                "recap_peak_day",
                &[("month", month().into()), ("day", peak.day.into())],
            ),
        ),
        RecapUnit::Month => (
            t("recap_busiest_month"),
            t_with(
                "recap_peak_month",
                &[
                    ("month", month().into()),
                    ("year", peak.year.to_string().into()),
                ],
            ),
        ),
    }
}

fn format_duration_mmss(ms: u64) -> String {
    let total_secs = ms / 1000;
    format!("{}:{:02}", total_secs / 60, total_secs % 60)
}

impl Recap {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let period = RecapPeriod::default();
        let all_sources = true;
        let recap = cx.new(|cx| {
            Query::new(
                TABLES,
                move |api| async move { api.listening_recap(period, all_sources).await },
                cx,
            )
        });
        let log = cx.new(|cx| {
            Query::new(
                TABLES,
                move |api| async move { api.listening_log(all_sources, LOG_LIMIT, 0).await },
                cx,
            )
        });
        let observe_recap = cx.observe(&recap, |_, _, cx| cx.notify());
        let observe_log = cx.observe(&log, |_, _, cx| cx.notify());
        Self {
            period,
            all_sources,
            mode: RecapMode::Summary,
            importing: false,
            import_status: None,
            recap,
            log,
            scroll: ScrollHandle::new(),
            _observe_recap: observe_recap,
            _observe_log: observe_log,
        }
    }

    fn import_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.importing {
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t("recap_import_history")),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            if paths.is_empty() {
                return;
            }
            let _ = this.update(cx, |this, cx| {
                this.importing = true;
                this.import_status = None;
                cx.notify();
            });
            let mut total: u64 = 0;
            let mut first_error: Option<SharedString> = None;
            for path in paths {
                let raw = path.to_string_lossy().to_string();
                let Ok(call) = cx.update(|_, cx| {
                    Link::global(cx)
                        .call(move |api| async move { api.import_listening_history(raw).await })
                }) else {
                    break;
                };
                match call.await {
                    Ok(count) => total = total.saturating_add(count),
                    Err(err) => {
                        if first_error.is_none() {
                            first_error = Some(store::human(&err));
                        }
                    }
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.importing = false;
                this.import_status = Some(match first_error {
                    Some(err) if total == 0 => err,
                    _ => t_with("recap_import_done", &[("count", total.into())]),
                });
                this.reload(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let period = self.period;
        let all_sources = self.all_sources;
        self.recap.update(cx, |query, cx| {
            query.set_fetch(
                move |api| async move { api.listening_recap(period, all_sources).await },
                cx,
            )
        });
        self.log.update(cx, |query, cx| {
            query.set_fetch(
                move |api| async move { api.listening_log(all_sources, LOG_LIMIT, 0).await },
                cx,
            )
        });
        cx.notify();
    }

    fn pick(&mut self, period: RecapPeriod, cx: &mut Context<Self>) {
        if self.period == period {
            return;
        }
        self.period = period;
        self.reload(cx);
    }

    fn set_all_sources(&mut self, all_sources: bool, cx: &mut Context<Self>) {
        if self.all_sources == all_sources {
            return;
        }
        self.all_sources = all_sources;
        self.reload(cx);
    }

    fn set_mode(&mut self, mode: RecapMode, cx: &mut Context<Self>) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        cx.notify();
    }

    fn controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let page = cx.entity().downgrade();
        let page_scope = cx.entity().downgrade();
        let page_mode = cx.entity().downgrade();

        let mode_picker = Segmented::new("recap-mode")
            .pill(true)
            .segment(Segment::new("summary").label(t("recap_tab")))
            .segment(
                Segment::new("history")
                    .icon(icons::HISTORY)
                    .label(t("recap_mode_history")),
            )
            .selected(Some(match self.mode {
                RecapMode::Summary => 0,
                RecapMode::History => 1,
            }))
            .on_select(move |index, _, cx| {
                let mode = match *index {
                    1 => RecapMode::History,
                    _ => RecapMode::Summary,
                };
                page_mode
                    .update(cx, |this, cx| this.set_mode(mode, cx))
                    .ok();
            });

        let scope_picker = Segmented::new("recap-scope")
            .pill(true)
            .segment(Segment::new("all").label(t("recap_scope_all")))
            .segment(Segment::new("current").label(t("recap_scope_current")))
            .selected(Some(if self.all_sources { 0 } else { 1 }))
            .on_select(move |index, _, cx| {
                let all = *index == 0;
                page_scope
                    .update(cx, |this, cx| this.set_all_sources(all, cx))
                    .ok();
            });

        let period_picker = Segmented::new("recap-period")
            .pill(true)
            .segments(
                RecapPeriod::ALL
                    .iter()
                    .map(|period| Segment::new(period_key(*period)).label(period_label(*period))),
            )
            .selected(
                RecapPeriod::ALL
                    .iter()
                    .position(|period| *period == self.period),
            )
            .on_select(move |index, _, cx| {
                let Some(period) = RecapPeriod::ALL.get(*index).copied() else {
                    return;
                };
                page.update(cx, |this, cx| this.pick(period, cx)).ok();
            });

        let page_import = cx.entity().downgrade();
        let import_btn = Button::new("recap-import-history")
            .label(if self.importing {
                t("recap_importing")
            } else {
                t("recap_import_history")
            })
            .disabled(self.importing)
            .on_click(move |_, window, cx| {
                page_import
                    .update(cx, |this, cx| this.import_history(window, cx))
                    .ok();
            });

        let mut bar = h_flex()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap_3()
            .child(mode_picker)
            .child(scope_picker);
        if self.mode != RecapMode::History {
            bar = bar.child(period_picker);
        }
        bar = bar.child(import_btn);
        if let Some(status) = &self.import_status {
            bar = bar.child(
                div()
                    .text_xs()
                    .text_color(style::white(style::TEXT_SECONDARY, cx))
                    .child(status.clone()),
            );
        }
        bar.into_any_element()
    }

    fn summary(&self, recap: &ListeningRecap, cx: &mut Context<Self>) -> AnyElement {
        let time_label = format_listened_time(recap.listened_ms);
        let (peak_label, peak_value) = recap
            .peak
            .as_ref()
            .map(|p| {
                let (lbl, val) = peak_text(p);
                let with_plays = SharedString::from(format!("{val} ({})", p.plays));
                (lbl, with_plays)
            })
            .unwrap_or_default();
        let streak = t_with(
            "recap_streak_days",
            &[("count", recap.longest_streak_days.into())],
        );
        let avg_per_day = if recap.active_days > 0 {
            format!("{:.1}", recap.plays as f64 / f64::from(recap.active_days))
        } else {
            "0".to_string()
        };
        let highlights = [
            (
                t("recap_minutes_listened"),
                icons::CLOCK,
                SharedString::from(time_label),
            ),
            (
                t("plays"),
                icons::PLAY,
                SharedString::from(format_count(recap.plays)),
            ),
            (peak_label, icons::HISTORY, peak_value),
            (t("recap_streak"), icons::FLAME, streak),
        ];
        let counts = [
            (t("tracks"), icons::MUSIC, format_count(recap.tracks)),
            (t("artists"), icons::MIC, format_count(recap.artists)),
            (t("albums"), icons::DISC, format_count(recap.albums)),
            (
                t("recap_active_days"),
                icons::ACTIVITY,
                format_count(u64::from(recap.active_days)),
            ),
            (t("recap_avg_per_day"), icons::FLAME, avg_per_day),
        ];
        v_flex()
            .w_full()
            .gap_3()
            .child(
                h_flex().w_full().gap_3().children(
                    highlights
                        .into_iter()
                        .map(|(label, icon, value)| stat_card(label, icon, value, cx)),
                ),
            )
            .child(
                h_flex().w_full().gap_3().children(
                    counts
                        .into_iter()
                        .map(|(label, icon, value)| stat_card(label, icon, value, cx)),
                ),
            )
            .into_any_element()
    }

    fn timeline_card(&self, recap: &ListeningRecap, cx: &App) -> Option<AnyElement> {
        if recap.timeline.len() < 2 {
            return None;
        }
        let max_plays = recap
            .timeline
            .iter()
            .map(|p| p.plays)
            .max()
            .unwrap_or(1)
            .max(1);
        let peak_point = recap.timeline.iter().max_by_key(|p| p.plays);
        let first_lbl = recap
            .timeline
            .first()
            .map(|p| p.label.clone())
            .unwrap_or_default();
        let last_lbl = recap
            .timeline
            .last()
            .map(|p| p.label.clone())
            .unwrap_or_default();
        let accent = cx.theme().primary;
        let peak_badge = peak_point.map(|p| format!("{} · {} {}", p.label, p.plays, t("plays")));

        let bars = h_flex()
            .w_full()
            .h(px(88.))
            .items_end()
            .gap(px(2.))
            .children(recap.timeline.iter().map(|point| {
                let share = point.plays as f32 / max_plays as f32;
                let is_peak = point.plays == max_plays && max_plays > 0;
                div()
                    .flex_1()
                    .min_w(px(2.))
                    .h(px((88. * share).max(3.)))
                    .rounded_t(px(3.))
                    .bg(if is_peak {
                        accent
                    } else {
                        accent.opacity(0.55)
                    })
            }));

        Some(
            v_flex()
                .w_full()
                .gap_3()
                .p_4()
                .rounded(style::radius_xl())
                .border_1()
                .border_color(style::white(style::BORDER_SOFT, cx))
                .bg(style::white(style::RAISED, cx))
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(t("recap_timeline")),
                        )
                        .children(peak_badge.map(|badge| {
                            div()
                                .text_xs()
                                .text_color(style::slate_400(cx))
                                .child(badge)
                        })),
                )
                .child(bars)
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .text_xs()
                        .text_color(style::slate_500(cx))
                        .child(first_lbl)
                        .child(last_lbl),
                )
                .into_any_element(),
        )
    }

    fn rhythm_cards(&self, recap: &ListeningRecap, cx: &App) -> Option<AnyElement> {
        if recap.by_hour.len() != 24 || recap.by_weekday.len() != 7 {
            return None;
        }
        let accent = cx.theme().primary;

        let max_hour = recap.by_hour.iter().copied().max().unwrap_or(1).max(1);
        let peak_hour = recap
            .by_hour
            .iter()
            .enumerate()
            .max_by_key(|(_, p)| *p)
            .map(|(h, p)| format!("{h:02}:00 · {p}"))
            .unwrap_or_default();
        let hour_card = v_flex()
            .flex_1()
            .min_w_0()
            .gap_3()
            .p_4()
            .rounded(style::radius_xl())
            .border_1()
            .border_color(style::white(style::BORDER_SOFT, cx))
            .bg(style::white(style::RAISED, cx))
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("recap_by_hour")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(style::slate_400(cx))
                            .child(peak_hour),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .h(px(64.))
                    .items_end()
                    .gap(px(3.))
                    .children(recap.by_hour.iter().map(|&plays| {
                        let share = plays as f32 / max_hour as f32;
                        let color = if plays == 0 {
                            style::white(style::HOVER, cx)
                        } else if plays == max_hour {
                            accent
                        } else {
                            accent.opacity(0.55)
                        };
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px((64. * share).max(2.)))
                            .rounded_t(px(2.))
                            .bg(color)
                    })),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .text_xs()
                    .text_color(style::slate_500(cx))
                    .child("00:00")
                    .child("06:00")
                    .child("12:00")
                    .child("18:00")
                    .child("23:00"),
            );

        let day_names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
        let max_day = recap.by_weekday.iter().copied().max().unwrap_or(1).max(1);
        let peak_day = recap
            .by_weekday
            .iter()
            .enumerate()
            .max_by_key(|(_, p)| *p)
            .map(|(i, p)| format!("{} · {p}", day_names[i]))
            .unwrap_or_default();
        let weekday_card = v_flex()
            .flex_1()
            .min_w_0()
            .gap_3()
            .p_4()
            .rounded(style::radius_xl())
            .border_1()
            .border_color(style::white(style::BORDER_SOFT, cx))
            .bg(style::white(style::RAISED, cx))
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("recap_by_weekday")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(style::slate_400(cx))
                            .child(peak_day),
                    ),
            )
            .child(h_flex().w_full().h(px(64.)).items_end().gap_2().children(
                recap.by_weekday.iter().map(|&plays| {
                    let share = plays as f32 / max_day as f32;
                    let color = if plays == 0 {
                        style::white(style::HOVER, cx)
                    } else if plays == max_day {
                        accent
                    } else {
                        accent.opacity(0.55)
                    };
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px((64. * share).max(2.)))
                        .rounded_t(px(3.))
                        .bg(color)
                }),
            ))
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .text_xs()
                    .text_color(style::slate_500(cx))
                    .children(
                        day_names
                            .into_iter()
                            .map(|name| div().flex_1().text_center().child(name)),
                    ),
            );

        Some(
            h_flex()
                .w_full()
                .gap_4()
                .child(hour_card)
                .child(weekday_card)
                .into_any_element(),
        )
    }

    fn sources_card(&self, recap: &ListeningRecap, cx: &App) -> Option<AnyElement> {
        if recap.by_source.len() < 2 {
            return None;
        }
        let total = recap.plays.max(1);
        let accent = cx.theme().primary;
        Some(
            v_flex()
                .w_full()
                .gap_3()
                .p_4()
                .rounded(style::radius_xl())
                .border_1()
                .border_color(style::white(style::BORDER_SOFT, cx))
                .bg(style::white(style::RAISED, cx))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t("recap_by_source")),
                )
                .children(recap.by_source.iter().map(|src| {
                    let pct = ((src.plays * 100) / total).min(100);
                    let frac = (src.plays as f32 / total as f32).clamp(0.02, 1.0);
                    let detail = format!(
                        "{} · {} · {pct}%",
                        t_with("home_plays", &[("count", src.plays.into())]),
                        format_short_duration(src.listened_ms),
                    );
                    v_flex()
                        .w_full()
                        .gap_1()
                        .child(
                            h_flex()
                                .w_full()
                                .justify_between()
                                .text_xs()
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(src.source_name.clone()),
                                )
                                .child(div().text_color(style::slate_400(cx)).child(detail)),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(6.))
                                .rounded_full()
                                .bg(style::white(style::HOVER, cx))
                                .child(div().w(relative(frac)).h_full().rounded_full().bg(accent)),
                        )
                }))
                .into_any_element(),
        )
    }

    fn history_log(&self, entries: &[ListenLogEntry], cx: &mut Context<Self>) -> AnyElement {
        if entries.is_empty() {
            return EmptyState::new(t("recap_empty"))
                .icon(icons::HISTORY)
                .flex()
                .into_any_element();
        }
        v_flex()
            .w_full()
            .gap_2()
            .children(entries.iter().map(|entry| {
                let subtitle = if entry.album.is_empty() {
                    entry.artist.clone()
                } else if entry.artist.is_empty() {
                    entry.album.clone()
                } else {
                    format!("{} · {}", entry.artist, entry.album)
                };
                let badge = if entry.origin == "sync" {
                    format!("{} · synced", entry.source_name)
                } else {
                    entry.source_name.clone()
                };
                h_flex()
                    .id(("listen-log", entry.id as usize))
                    .w_full()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .items_center()
                    .rounded(style::radius_lg())
                    .border_1()
                    .border_color(style::white(style::BORDER_SOFT, cx))
                    .child(
                        Cover::new(entry.artwork.as_ref())
                            .size(px(40.))
                            .rounded(px(6.))
                            .placeholder(icons::MUSIC),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(if entry.title.is_empty() {
                                        entry.track_key.clone()
                                    } else {
                                        entry.title.clone()
                                    }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(style::slate_500(cx))
                                    .truncate()
                                    .child(subtitle),
                            ),
                    )
                    .child(
                        div()
                            .px_2()
                            .py_1()
                            .rounded_full()
                            .bg(style::white(style::RAISED, cx))
                            .text_xs()
                            .text_color(style::white(style::TEXT_SECONDARY, cx))
                            .child(badge),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(style::slate_500(cx))
                            .child(format_duration_mmss(entry.duration_ms)),
                    )
            }))
            .into_any_element()
    }

    fn loaded(&self, recap: &ListeningRecap, cx: &mut Context<Self>) -> AnyElement {
        if recap.plays == 0 {
            return EmptyState::new(t("recap_empty"))
                .icon(icons::ACTIVITY)
                .flex()
                .into_any_element();
        }
        v_flex()
            .w_full()
            .gap_6()
            .child(self.summary(recap, cx))
            .children(self.timeline_card(recap, cx))
            .children(self.rhythm_cards(recap, cx))
            .children(self.sources_card(recap, cx))
            .child(
                h_flex()
                    .w_full()
                    .gap_8()
                    .items_start()
                    .child(ranking("recap_top_tracks", Kind::Track, &recap.top_tracks))
                    .child(ranking(
                        "recap_top_artists",
                        Kind::Artist,
                        &recap.top_artists,
                    ))
                    .child(ranking("recap_top_albums", Kind::Album, &recap.top_albums)),
            )
            .into_any_element()
    }
}

fn format_count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn format_listened_time(ms: u64) -> String {
    let mins = ms / 60_000;
    if mins >= 120 {
        format!("{:.1}h ({}m)", mins as f64 / 60.0, format_count(mins))
    } else {
        format!("{}m", format_count(mins))
    }
}

fn format_short_duration(ms: u64) -> String {
    let mins = ms / 60_000;
    if mins >= 60 {
        format!("{:.1}h", mins as f64 / 60.0)
    } else {
        format!("{mins}m")
    }
}

/// One ranking, its rows opening what they name where the library can.
fn ranking(title: &str, kind: Kind, entries: &[RecapEntry]) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .child(
            RankedList::new(t(title))
                .columns(1)
                .rows(entries.iter().map(|entry| row(kind, entry))),
        )
        .into_any_element()
}

#[derive(Clone, Copy)]
enum Kind {
    Track,
    Artist,
    Album,
}

fn row(kind: Kind, entry: &RecapEntry) -> TileRow {
    let (prefix, placeholder) = match kind {
        Kind::Track => ("recap-track", icons::MUSIC),
        Kind::Artist => ("recap-artist", icons::MIC),
        Kind::Album => ("recap-album", icons::DISC),
    };
    let identity = entry
        .key
        .clone()
        .unwrap_or_else(|| format!("{}\u{1f}{}", entry.title, entry.subtitle));
    let detail = if entry.listened_ms >= 60_000 {
        SharedString::from(format!(
            "{} · {}",
            t_with("home_plays", &[("count", entry.plays.into())]),
            format_short_duration(entry.listened_ms),
        ))
    } else {
        t_with("home_plays", &[("count", entry.plays.into())])
    };
    let row = TileRow::new(format!("{prefix}:{identity}"), entry.title.clone())
        .subtitle(entry.subtitle.clone())
        .artwork(entry.artwork.as_ref())
        .placeholder(placeholder)
        .round(matches!(kind, Kind::Artist))
        .detail(detail);
    let route = match (kind, entry.key.clone()) {
        (Kind::Album, Some(id)) => Some(Route::Album(id.into())),
        (Kind::Artist, Some(key)) => Some(Route::Artist(key)),
        _ => None,
    };
    match route {
        Some(route) => row.route(route),
        None => row,
    }
}

impl Render for Recap {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = if self.mode == RecapMode::History {
            let query = self.log.read(cx);
            match (query.value().cloned(), query.error().cloned()) {
                (Some(entries), _) => self.history_log(&entries, cx),
                (None, Some(error)) => {
                    let page = cx.entity().downgrade();
                    crate::states::failed(&error, move |_, _, cx| {
                        page.update(cx, |this, cx| {
                            this.log.update(cx, |query, cx| query.refresh(cx))
                        })
                        .ok();
                    })
                    .into_any_element()
                }
                (None, None) => Loading::new().into_any_element(),
            }
        } else {
            let query = self.recap.read(cx);
            match (query.value().cloned(), query.error().cloned()) {
                (Some(recap), _) => self.loaded(&recap, cx),
                (None, Some(error)) => {
                    let page = cx.entity().downgrade();
                    crate::states::failed(&error, move |_, _, cx| {
                        page.update(cx, |this, cx| {
                            this.recap.update(cx, |query, cx| query.refresh(cx))
                        })
                        .ok();
                    })
                    .into_any_element()
                }
                (None, None) => Loading::new().into_any_element(),
            }
        };
        v_flex()
            .id("recap-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .gap_6()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .pb_32()
            .child(self.controls(cx))
            .child(body)
    }
}
