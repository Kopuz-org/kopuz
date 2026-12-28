//! The bar across the bottom: the one presentation that is always there.

use std::rc::Rc;

use components::format::{t, t_with};
use components::skin::{self, BarLayout};
use components::{
    IconButton, IconTone, Menu, MenuButton, MenuVariant, TransportMetrics, icons, lit_accent,
    menu_item, menus, style,
};
use gpui_kit::component::menu::PopupMenu;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, IntoElement, ParentElement as _, Pixels, Styled, Window, div, px,
    rems,
};
use store::layout::SheetTab;
use store::{Chrome, ConfigModel, SidePanel, SourcesModel, actions};

use crate::{BarRows, NowPlaying};

const UTILITY_GLYPH: Pixels = px(16.);
const TRANSPORT_WIDTH: Pixels = px(640.);
/// Material's surface-container: the text colour at 7% over the window.
const FLOATING_TINT: f32 = 0.07;

/// Below this a bar stacks: transport and seek on top, the track and its utilities under them.
const STACK_BELOW: Pixels = px(820.);
/// The compact transport's own width, which its column never squeezes: 36+40+40+40+36 and four 8px gaps, plus Material's slack.
const TRANSPORT_MIN: Pixels = px(232.);
/// The least an inline bar's title and seek share before the seek moves under the bar.
const INLINE_TRACK_MIN: Pixels = px(160.);
/// `components::volume_control`'s track width beside the mute glyph.
const LEVEL_SLIDER: Pixels = px(96.);
/// The volume control's own gap between its mute glyph and its track.
const LEVEL_GAP: Pixels = px(8.);
/// The thin seek row an inline bar adds under itself when its middle is too narrow.
const SEEK_ROW: Pixels = px(28.);
/// The bar's side padding and the gap between its columns, before scaling.
const EDGE: Pixels = px(16.);
/// The gap between an inline bar's five columns, before scaling.
const INLINE_GAP: Pixels = px(12.);

/// The width from which the transport takes its wide share.
const WIDE_FROM: Pixels = px(1200.);
/// The gap between the buttons at the bar's right end, before scaling.
const UTILITY_GAP: Pixels = px(8.);
const WIDE_TRANSPORT: f32 = 0.4;
const TIGHT_TRANSPORT: f32 = 0.28;

/// The utilities that may fold into the overflow, in the order they give way.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Folds {
    lyrics: bool,
    queue: bool,
    level: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Rows {
    One,
    Two,
    SeekBelow,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Plan {
    rows: Rows,
    /// What the transport column takes, which is the rest of what the title has to live on.
    transport: Pixels,
    shown: Folds,
}

/// What the bar is asked to hold besides its fixed parts.
#[derive(Debug, Clone, Copy)]
struct Wanted {
    inline: bool,
    /// Whether the bar may grow a second row; the sheet's own bar has a fixed height and may not.
    stacks: bool,
    /// Whether the dots are drawn even when nothing folded: the main bar always carries the track's menu.
    overflow: bool,
    /// The buttons that never fold: the sheet, and devices, plugins and the mute glyph when present.
    fixed: usize,
    /// The heart an inline bar keeps beside its utilities.
    marks: usize,
    /// Which utilities are asked for at all; `level` is the slider beside the mute glyph.
    folds: Folds,
}

fn span(count: usize, button: Pixels, gap: Pixels) -> Pixels {
    match count {
        0 => px(0.),
        count => button * count + gap * (count - 1),
    }
}

/// How a bar `width` wide at `scale` lays itself out: rows, the transport column, and which utilities stay out of the overflow.
fn plan(width: Pixels, scale: f32, button: Pixels, wanted: Wanted) -> Plan {
    fit(width, scale, button, wanted).0
}

/// `plan`, and the room the utilities have left once all that could fold has; negative when they still overflow.
fn fit(width: Pixels, scale: f32, button: Pixels, wanted: Wanted) -> (Plan, Pixels) {
    let s = scale;
    let (pad, gap, tool_gap) = (EDGE * s, EDGE * s, UTILITY_GAP * s);
    let ruler = width / s;
    let share = match ruler >= WIDE_FROM {
        true => WIDE_TRANSPORT,
        false => TIGHT_TRANSPORT,
    };
    let transport = (width * share).clamp(TRANSPORT_MIN * s, TRANSPORT_WIDTH * s);
    let stacked = wanted.stacks && ruler < STACK_BELOW;

    let side = match (stacked, wanted.inline) {
        (true, _) => width - pad * 2. - gap - INLINE_TRACK_MIN * s,
        (false, false) => (width - pad * 2. - gap * 2. - transport) / 2.,
        (false, true) => {
            width
                - pad * 2.
                - TRANSPORT_MIN * s
                - INLINE_GAP * s * 4.
                - px(2.)
                - span(wanted.marks, button, gap)
                - INLINE_TRACK_MIN * s
        }
    };
    let used = |shown: &Folds| {
        let panels = usize::from(shown.lyrics) + usize::from(shown.queue);
        let folded = (wanted.folds.lyrics && !shown.lyrics) || (wanted.folds.queue && !shown.queue);
        let slider = match shown.level {
            true => (LEVEL_SLIDER + LEVEL_GAP) * s,
            false => px(0.),
        };
        span(
            wanted.fixed + panels + usize::from(wanted.overflow || folded),
            button,
            tool_gap,
        ) + slider
    };

    let mut shown = wanted.folds;
    for step in 0..3 {
        if used(&shown) <= side {
            break;
        }
        match step {
            0 => shown.lyrics = false,
            1 => shown.level = false,
            _ => shown.queue = false,
        }
    }

    let slack = side - used(&shown);
    let rows = match (stacked, wanted.stacks && wanted.inline && slack < px(0.)) {
        (true, _) => Rows::Two,
        (false, true) => Rows::SeekBelow,
        (false, false) => Rows::One,
    };
    let plan = Plan {
        rows,
        transport,
        shown,
    };
    (plan, slack)
}

// `bg-black/40` when something is painted behind the bar, `bg-black/60` when nothing is.
const SCRIM_OVER_ART: f32 = 0.4;
const SCRIM_PLAIN: f32 = 0.6;
// `bg-black/70`: the inline bar is darker over a bare window.
const SCRIM_INLINE: f32 = 0.7;
// `w-px h-5 bg-white/10`: the rules either side of an inline bar's middle.
const RULE: Pixels = px(20.);

impl NowPlaying {
    pub(crate) fn render_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let scale = self.scale(cx);
        // Anything behind the window is worth seeing through the bar, including the cover's own light.
        let over_art = theme::ambient(cx).is_some() || {
            let config = ConfigModel::global(cx);
            let config = config.read(cx);
            let config = config.config();
            config.background.cover_art_background
                || !config.background.custom_background_path.is_empty()
        };
        let inline = skin::arrangement().bar == BarLayout::Inline;
        let scrim = match (over_art, inline) {
            (true, _) => SCRIM_OVER_ART,
            (false, true) => SCRIM_INLINE,
            (false, false) => SCRIM_PLAIN,
        };
        if theme::mobile::is_compact(cx) && self.presentation == crate::Presentation::Bar {
            return self.render_compact_bar(scrim, window, cx);
        }

        let skin = style::chrome();
        let prefs = &store::layout(cx).player;
        let transparent = prefs.transparent_bar;
        let island = self.presentation == crate::Presentation::Bar
            && prefs.bar_style == store::layout::PlayerBarStyle::FloatingIsland;
        let floating = skin.pane_radius > px(0.) || island;
        let tint = match (island, floating) {
            (true, _) if transparent => style::black(0.32, cx),
            (true, _) if over_art => style::black(scrim, cx),
            (true, _) => cx.theme().popover,
            (false, true) => style::white(if transparent { 0.03 } else { FLOATING_TINT }, cx),
            (false, false) if transparent => style::black(0.22, cx),
            (false, false) if over_art => style::black(scrim, cx),
            (false, false) => cx.theme().popover,
        };
        let at_top = ConfigModel::global(cx)
            .read(cx)
            .config()
            .ui
            .player_bar_position
            == config::PlayerBarPosition::Top;
        let room = components::measure::width(("player-bar", cx.entity_id()), window, cx);
        let pad = match floating {
            true => skin.pane_gap * 3. + if island { px(32.) } else { px(0.) },
            false => px(0.),
        };
        self.bar_room = room.get(cx).unwrap_or(window.viewport_size().width - pad);
        let wanted = self.bar_wanted(inline, cx);
        let plan = plan(self.bar_room, scale, skin.round_button * scale, wanted);
        if self.presentation == crate::Presentation::Bar {
            let rows = BarRows {
                two: plan.rows == Rows::Two,
                seek_below: plan.rows == Rows::SeekBelow,
            };
            if cx.try_global::<BarRows>().copied() != Some(rows) {
                cx.set_global(rows);
                // The shell reads the bar's height, so it has to draw again when that changes.
                Chrome::global(cx).update(cx, |_, cx| cx.notify());
            }
        }

        let base = skin.player_height * scale;
        let height = base
            + rows_extra(
                plan.rows == Rows::Two,
                plan.rows == Rows::SeekBelow,
                scale,
                cx,
            );
        let frame = v_flex()
            .w_full()
            .h(height)
            .flex_shrink_0()
            .relative()
            .bg(tint)
            .when(island, |bar| {
                bar.mx_4()
                    .map(|bar| match at_top {
                        true => bar.mt_3(),
                        false => bar.mb_3(),
                    })
                    .w_auto()
                    .rounded(style::radius_xl())
                    .border_1()
                    .border_color(style::white(style::BORDER, cx))
                    .shadow_lg()
            })
            .when(floating && !island, |bar| bar.rounded(skin.pane_radius))
            .when(!floating, |bar| {
                bar.border_t_1().border_color(style::white(
                    if over_art {
                        style::BORDER_SOFT
                    } else {
                        style::BORDER
                    },
                    cx,
                ))
            })
            .child(room.probe());
        let frame = match plan.rows {
            Rows::One => frame.child(self.bar_row(plan, wanted, true, window, cx)),
            Rows::SeekBelow => frame
                .child(self.bar_row(plan, wanted, false, window, cx))
                .child(
                    v_flex()
                        .w_full()
                        .h(SEEK_ROW * scale)
                        .flex_shrink_0()
                        .justify_center()
                        .px(rems(scale))
                        .children(self.seek.clone()),
                ),
            Rows::Two => frame
                .child(
                    v_flex()
                        .w_full()
                        .h(top_row(base, scale))
                        .flex_shrink_0()
                        .items_center()
                        .justify_center()
                        .gap(rems(0.5 * scale))
                        .child(self.transport(TransportMetrics::COMPACT.scaled(scale), true, cx))
                        .child(
                            div()
                                .w_full()
                                .max_w(TRANSPORT_WIDTH * scale)
                                .px(rems(scale))
                                .children(self.seek.clone()),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .flex_1()
                        .min_h_0()
                        .items_center()
                        .gap(rems(scale))
                        .px(rems(scale))
                        .child(self.track_meta(window, cx))
                        .child(self.utilities(plan, wanted, window, cx)),
                ),
        };
        match floating {
            true => div()
                .w_full()
                .flex_shrink_0()
                .py(skin.pane_gap)
                .px(skin.pane_gap * 1.5)
                .child(frame)
                .into_any_element(),
            false => frame.into_any_element(),
        }
    }

    /// What the bar is asked to hold, from the preferences, the source and what is plugged in.
    fn bar_wanted(&self, inline: bool, cx: &App) -> Wanted {
        let prefs = &store::layout(cx).player;
        let plugins = self
            .quick
            .as_ref()
            .is_some_and(|(quick, _)| quick.read(cx).any());
        Wanted {
            inline,
            stacks: self.presentation == crate::Presentation::Bar,
            overflow: self.presentation == crate::Presentation::Bar,
            fixed: 2 + usize::from(plugins) + usize::from(prefs.volume),
            marks: usize::from(prefs.favorite),
            folds: Folds {
                lyrics: prefs.lyrics,
                queue: prefs.queue,
                level: prefs.volume,
            },
        }
    }

    /// One row of a bar: the transport, track and utilities side by side, with or without its own seek.
    fn bar_row(
        &mut self,
        plan: Plan,
        wanted: Wanted,
        seek: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let scale = self.scale(cx);
        let inline = wanted.inline;
        h_flex()
            .w_full()
            // The frame's top border takes a pixel of this, so the row may give it up.
            .h(style::chrome().player_height * scale)
            // `px-4`, and `gap-4` or the inline bar's `gap-3`, at the bar's scale.
            .px(rems(scale))
            .map(|bar| match inline {
                true => bar.items_center().gap(rems(0.75 * scale)),
                false => bar.justify_between().gap(rems(scale)),
            })
            .when(inline, |bar| {
                let ink = style::white(style::BORDER, cx);
                let rule = || div().w(px(1.)).h(RULE * scale).flex_shrink_0().bg(ink);
                bar.child(div().flex_shrink_0().child(self.transport(
                    TransportMetrics::COMPACT.scaled(scale),
                    true,
                    cx,
                )))
                .child(rule())
                .child(self.track_inline(seek, window, cx))
                .child(rule())
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .items_center()
                        .gap(rems(0.5 * scale))
                        .child(self.bar_marks(cx))
                        .child(self.utilities(plan, wanted, window, cx)),
                )
            })
            .when(!inline, |bar| {
                bar.child(self.track_meta(window, cx))
                    .child(
                        v_flex()
                            .w(plan.transport)
                            // Past this the seek bar sprawls and the title beside it starves.
                            .max_w(TRANSPORT_WIDTH * scale)
                            .flex_shrink_0()
                            .items_center()
                            .justify_center()
                            .gap(rems(0.5 * scale))
                            .child(self.transport(
                                TransportMetrics::COMPACT.scaled(scale),
                                true,
                                cx,
                            ))
                            .children(self.seek.clone()),
                    )
                    .child(self.utilities(plan, wanted, window, cx))
            })
    }

    /// Open or close a panel from the bar, or switch the sheet bar's own tab.
    fn show_panel(&mut self, panel: SidePanel, cx: &mut Context<Self>) {
        self.devices_open = false;
        if self.presentation == crate::Presentation::SheetBar {
            let tab = match panel {
                SidePanel::Lyrics => SheetTab::Lyrics,
                _ => SheetTab::Queue,
            };
            self.set_tab(tab, cx);
            return;
        }
        Chrome::global(cx).update(cx, |chrome, cx| chrome.toggle_panel(panel, cx));
    }

    /// The right end of the bar: level, the two panels, where else it can play, and the two sizes.
    fn utilities(
        &self,
        plan: Plan,
        wanted: Wanted,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let sheet_bar = self.presentation == crate::Presentation::SheetBar;
        let panel = if sheet_bar {
            match self.tab {
                SheetTab::Lyrics => Some(SidePanel::Lyrics),
                SheetTab::Queue => Some(SidePanel::Queue),
                _ => None,
            }
        } else {
            Chrome::global(cx).read(cx).panel()
        };
        let scale = self.scale(cx);
        let accent = lit_accent(window, cx);
        let queued = panel == Some(SidePanel::Queue);
        let lyrical = panel == Some(SidePanel::Lyrics);

        h_flex()
            // The same weight the meta block carries, so the transport between them is centred.
            .map(
                |row| match (plan.rows == Rows::Two, skin::arrangement().bar) {
                    (true, _) => row.flex_shrink_0(),
                    (false, BarLayout::Split) => row.flex_1().min_w_0(),
                    (false, BarLayout::Inline) => row.flex_shrink_0(),
                },
            )
            .gap(rems(0.5 * scale))
            .justify_end()
            .when(wanted.folds.queue && plan.shown.queue, |row| {
                row.child(
                    utility("bar-queue", icons::LIST, scale)
                        .toggled(queued)
                        .accent(accent)
                        .tooltip(t("up_next"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_panel(SidePanel::Queue, cx);
                        })),
                )
            })
            .when(wanted.folds.lyrics && plan.shown.lyrics, |row| {
                row.child(
                    utility("bar-lyrics", icons::LYRICS, scale)
                        .toggled(lyrical)
                        .accent(accent)
                        .tooltip(t("lyrics"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_panel(SidePanel::Lyrics, cx);
                        })),
                )
            })
            .children(
                self.quick
                    .as_ref()
                    .map(|(quick, _)| quick.clone())
                    .filter(|quick| quick.read(cx).any()),
            )
            .child(self.output_button(accent, cx))
            .when(wanted.folds.level, |row| {
                row.child(self.volume_control(plan.shown.level, cx))
            })
            .children(self.overflow(plan, wanted, scale, cx))
            .child(
                utility("bar-sheet", icons::EXPAND, scale)
                    .tooltip(t("now_playing"))
                    .on_click(|_, _, cx| {
                        Chrome::global(cx).update(cx, |chrome, cx| chrome.toggle_sheet(cx))
                    }),
            )
    }
}

impl NowPlaying {
    /// One menu holding the panels the bar's width dropped, then Don't recommend, share, the mini player and the track's menu.
    fn overflow(
        &self,
        plan: Plan,
        wanted: Wanted,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Option<MenuButton> {
        let Overflow {
            queue,
            lyrics,
            track: menu,
        } = overflow_for(plan, wanted)?;
        let track = self.track(cx)?;
        let key = track.key.clone();
        let target = crate::meta::track_target(&track);
        let owner = cx.entity().downgrade();
        let label = match menu {
            true => t_with("more_actions_for", &[("name", track.title.clone().into())]),
            false => t("more_options"),
        };
        let dislike = menu
            && SourcesModel::global(cx)
                .read(cx)
                .capabilities()
                .dont_recommend;
        let menu_items: Menu = Rc::new(
            move |popup: PopupMenu, window: &mut Window, cx: &mut Context<PopupMenu>| {
                let mut popup = popup;
                let mut any = false;
                if queue {
                    let owner = owner.clone();
                    popup = popup.item(
                        menu_item(t("up_next"), Some(icons::LIST))
                            .on_click(move |_, _, cx| {
                                owner
                                    .update(cx, |this, cx| this.show_panel(SidePanel::Queue, cx))
                                    .ok();
                            })
                            .build(cx),
                    );
                    any = true;
                }
                if lyrics {
                    let owner = owner.clone();
                    popup = popup.item(
                        menu_item(t("lyrics"), Some(icons::LYRICS))
                            .on_click(move |_, _, cx| {
                                owner
                                    .update(cx, |this, cx| this.show_panel(SidePanel::Lyrics, cx))
                                    .ok();
                            })
                            .build(cx),
                    );
                    any = true;
                }
                if menu {
                    if any {
                        popup = popup.separator();
                    }
                    if dislike {
                        let key = key.clone();
                        popup = popup.item(
                            menu_item(t("dont_recommend"), Some(icons::THUMBS_DOWN))
                                .on_click(move |_, _, cx| actions::dont_recommend(key.clone(), cx))
                                .build(cx),
                        );
                    }
                    let key = key.clone();
                    popup = popup.item(
                        menu_item(t("share"), Some(icons::SHARE))
                            .on_click(move |_, _, cx| actions::share_track(key.clone(), cx))
                            .build(cx),
                    );
                    if cfg!(not(target_os = "android")) {
                        popup = popup.item(
                            menu_item(t("mini_player"), Some(icons::COLLAPSE))
                                .on_click(|_, _, cx| crate::open_mini(cx))
                                .build(cx),
                        );
                    }
                    popup = menus::build(target.clone(), popup.separator(), window, cx);
                }
                popup
            },
        );
        Some(
            MenuButton::new("bar-overflow", menu_items)
                .label(label)
                .variant(MenuVariant::Icon {
                    size: style::chrome().round_button * scale,
                    glyph: UTILITY_GLYPH * scale,
                    tone: IconTone::Quiet,
                }),
        )
    }
}

/// What the bar's dots hold: the panels that folded, and the track's own actions on the main bar.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Overflow {
    queue: bool,
    lyrics: bool,
    track: bool,
}

/// The dots' contents for `plan`, or nothing when the bar has no use for them.
fn overflow_for(plan: Plan, wanted: Wanted) -> Option<Overflow> {
    let overflow = Overflow {
        queue: wanted.folds.queue && !plan.shown.queue,
        lyrics: wanted.folds.lyrics && !plan.shown.lyrics,
        track: wanted.overflow,
    };
    (overflow.queue || overflow.lyrics || overflow.track).then_some(overflow)
}

/// The shape every button at the right end of the bar takes.
pub(crate) fn utility(id: &'static str, glyph: &'static str, scale: f32) -> IconButton {
    IconButton::new(id, glyph)
        .size(style::chrome().round_button * scale)
        .glyph(UTILITY_GLYPH * scale)
}

/// The shape and glyph size of one bar-slot button, for a package contributing another.
pub fn utility_metrics(cx: &App) -> (Pixels, Pixels) {
    let scale = store::layout(cx).player.size.scale();
    (style::chrome().round_button * scale, UTILITY_GLYPH * scale)
}

/// A stacked bar's top row: the compact transport, its gap and the seek under it.
const TWO_TOP: Pixels = px(72.);

/// The stacked bar's top row, never shorter than the skin's own bar.
fn top_row(base: Pixels, scale: f32) -> Pixels {
    base.max(TWO_TOP * scale)
}

/// What a stacked bar's second row and a seek moved under the bar add to its one-row height.
fn rows_extra(two: bool, seek_below: bool, scale: f32, cx: &App) -> Pixels {
    let second = match two {
        true => {
            let base = style::chrome().player_height * scale;
            top_row(base, scale) - base + crate::meta::cover_size(scale, cx) + px(16.) * scale
        }
        false => px(0.),
    };
    let seek = match seek_below {
        true => SEEK_ROW * scale,
        false => px(0.),
    };
    second + seek
}

/// The bar owns its height; the shell does not have to guess it.
pub fn bar_height(cx: &App) -> Pixels {
    if theme::mobile::is_compact(cx) {
        return crate::phone::BAR_HEIGHT;
    }
    let player_prefs = &store::layout(cx).player;
    let scale = player_prefs.size.scale();
    let rows = cx.try_global::<BarRows>().copied().unwrap_or_default();
    let island_margin = if player_prefs.bar_style == store::layout::PlayerBarStyle::FloatingIsland {
        px(12.)
    } else {
        px(0.)
    };
    style::chrome().player_height * scale
        + rows_extra(rows.two, rows.seek_below, scale, cx)
        + island_margin
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUTTON: Pixels = px(36.);

    fn wanted(inline: bool, extra: usize) -> Wanted {
        Wanted {
            inline,
            stacks: true,
            overflow: true,
            fixed: 2 + extra,
            marks: 1,
            folds: Folds {
                lyrics: true,
                queue: true,
                level: true,
            },
        }
    }

    fn whole(plan: Plan) -> bool {
        plan.shown.level && plan.shown.lyrics && plan.shown.queue
    }

    #[test]
    fn a_short_skin_s_top_row_holds_transport_and_seek() {
        assert_eq!(top_row(px(64.), 1.), px(72.));
    }

    #[test]
    fn a_tall_skin_keeps_its_own_height() {
        assert_eq!(top_row(px(96.), 1.), px(96.));
    }

    #[test]
    fn the_top_row_scales() {
        assert_eq!(top_row(px(64.), 1.25), px(90.));
    }

    #[test]
    fn a_wide_window_keeps_the_whole_bar() {
        let (plan, slack) = fit(px(1500.), 1., BUTTON, wanted(false, 0));
        assert_eq!(plan.rows, Rows::One);
        assert!(whole(plan) && slack >= px(0.));
        assert_eq!(plan.transport, px(600.));
    }

    #[test]
    fn a_wide_window_keeps_today_s_set_at_1400() {
        let plan = plan(px(1400.), 1., BUTTON, wanted(false, 0));
        assert_eq!(plan.rows, Rows::One);
        assert!(whole(plan));
        assert_eq!(plan.transport, px(560.));
    }

    #[test]
    fn the_sheets_own_bar_never_grows_a_second_row() {
        let mut ask = wanted(true, 4);
        ask.stacks = false;
        assert_eq!(plan(px(600.), 1., BUTTON, ask).rows, Rows::One);
    }

    #[test]
    fn the_utilities_fold_before_they_overlap_the_transport() {
        let (plan, slack) = fit(px(1000.), 1., BUTTON, wanted(false, 1));
        assert_eq!(plan.rows, Rows::One);
        assert!(!plan.shown.lyrics && slack >= px(0.));
    }

    #[test]
    fn a_window_under_the_stacking_width_draws_two_rows() {
        let (plan, slack) = fit(px(720.), 1., BUTTON, wanted(false, 1));
        assert_eq!(plan.rows, Rows::Two);
        assert!(slack >= px(0.));
        let (inline, slack) = fit(px(720.), 1., BUTTON, wanted(true, 1));
        assert_eq!(inline.rows, Rows::Two);
        assert!(slack >= px(0.));
    }

    #[test]
    fn an_inline_bar_keeps_its_title_or_moves_the_seek_under_it() {
        let (plan, slack) = fit(px(900.), 1., BUTTON, wanted(true, 1));
        assert_ne!(plan.rows, Rows::Two);
        assert!(plan.rows == Rows::SeekBelow || slack >= px(0.));
    }

    #[test]
    fn an_inline_bar_that_cannot_fit_moves_the_seek_under_it() {
        let (plan, slack) = fit(px(830.), 1., BUTTON, wanted(true, 6));
        assert!(slack < px(0.));
        assert_eq!(plan.rows, Rows::SeekBelow);
    }

    #[test]
    fn the_transport_never_gets_squeezed_below_its_own_width() {
        let plan = plan(px(696.), 1., BUTTON, wanted(false, 1));
        assert!(plan.transport >= TRANSPORT_MIN);
    }

    #[test]
    fn the_transport_never_takes_more_of_a_narrow_window_than_a_wide_one() {
        let narrow = plan(px(924.), 1., BUTTON, wanted(false, 0));
        let wide = plan(px(1400.), 1., BUTTON, wanted(false, 0));
        assert!(narrow.transport < wide.transport);
    }

    #[test]
    fn the_transport_never_outgrows_its_cap() {
        let large = store::layout::PlayerSize::Large.scale();
        for scale in [1., large] {
            for width in [400., 696., 820., 1000., 1400., 2400.] {
                let plan = plan(px(width), scale, BUTTON * scale, wanted(false, 1));
                assert!(plan.transport <= TRANSPORT_WIDTH * scale);
            }
        }
    }

    #[test]
    fn a_larger_bar_gives_up_its_extras_before_crowding_the_title() {
        let large = store::layout::PlayerSize::Large.scale();
        let plan = plan(px(1200.), large, BUTTON * large, wanted(false, 0));
        assert!(plan.shown.level && plan.shown.queue && !plan.shown.lyrics);
    }

    #[test]
    fn volume_shows_at_900_with_lyrics_in_the_overflow() {
        let (plan, slack) = fit(px(900.), 1., BUTTON, wanted(false, 0));
        assert!(plan.shown.level && plan.shown.queue && !plan.shown.lyrics);
        assert_eq!(plan.rows, Rows::One);
        assert!((f32::from(slack) - 20.).abs() < 0.01);
    }

    #[test]
    fn the_whole_set_fits_on_a_1014_monitor() {
        let (plan, slack) = fit(px(1014.), 1., BUTTON, wanted(false, 0));
        assert!(whole(plan) && slack >= px(0.));
        assert_eq!(plan.transport, px(1014. * TIGHT_TRANSPORT));
    }

    #[test]
    fn the_whole_set_fits_at_1080_and_1440() {
        for width in [1080., 1440.] {
            let (plan, slack) = fit(px(width), 1., BUTTON, wanted(false, 0));
            assert!(whole(plan) && slack >= px(0.));
        }
    }

    #[test]
    fn plugins_and_devices_fall_back_to_the_mute_glyph_at_1014() {
        let (plan, slack) = fit(px(1014.), 1., BUTTON, wanted(false, 2));
        assert!(!plan.shown.level && plan.shown.queue && !plan.shown.lyrics);
        assert!(slack >= px(0.));
    }

    #[test]
    fn a_stacked_720_bar_keeps_volume_with_plugins_and_devices() {
        let plan = plan(px(720.), 1., BUTTON, wanted(false, 2));
        assert!(plan.rows == Rows::Two && whole(plan));
    }

    #[test]
    fn the_bar_s_overflow_always_carries_the_track() {
        let ask = wanted(false, 0);
        let plan = plan(px(1440.), 1., BUTTON, ask);
        assert_eq!(
            overflow_for(plan, ask),
            Some(Overflow {
                queue: false,
                lyrics: false,
                track: true,
            })
        );
    }

    #[test]
    fn the_sheet_bar_has_no_overflow_when_nothing_folds() {
        let mut ask = wanted(false, 0);
        ask.overflow = false;
        ask.stacks = false;
        assert_eq!(overflow_for(plan(px(1440.), 1., BUTTON, ask), ask), None);
    }

    #[test]
    fn the_sheet_bar_overflow_holds_only_folded_panels() {
        let mut ask = wanted(false, 0);
        ask.overflow = false;
        ask.stacks = false;
        let held = overflow_for(plan(px(700.), 1., BUTTON, ask), ask);
        assert!(matches!(
            held,
            Some(Overflow {
                track: false,
                lyrics: true,
                ..
            })
        ));
    }
}
