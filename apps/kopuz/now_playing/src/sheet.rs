//! The sheet: the bar grown to fill the page, with the cover travelling out of its bar slot.

#[cfg(test)]
#[path = "sheet_tests.rs"]
mod tests;

use components::format::t;
use components::{
    Cover, IconButton, IconTone, MetaLayout, NowPlayingMeta, Picture, TransportMetrics,
    TransportOverflow, WithContextMenu as _, icons, menus, motion, style,
};
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{ActiveTheme as _, FocusTrapElement as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Styled, Window, div, point, px, relative, rems,
};
use store::layout::{Backdrop, SheetTab, Side};
use store::{Chrome, ConfigModel, actions};

use crate::NowPlaying;
use crate::meta::{cover_size, playing_from, track_picture, track_target};
use crate::swap::SwapFrame;

// The column the title, the clocks and the transport share, and the panel beside them.
// A cover never takes more of the stage's width than this, so a narrow window keeps its edges.
const HERO_WIDTH: f32 = 0.9;
const COLUMN: f32 = 40.;
const PANEL: f32 = 0.38;
const ACTION: Pixels = px(44.);
const ACTION_GLYPH: Pixels = px(18.);
const CLOSE: Pixels = px(40.);
const CLOSE_GLYPH: Pixels = px(22.);
const TOGGLE: Pixels = px(32.);
const TOGGLE_GLYPH: Pixels = px(14.);
const REVEAL: Pixels = px(36.);
const VIDEO_ASPECT: f32 = 16. / 9.;
// `bg-black/72` at the least: the sheet is read over, never a bright wallpaper.
const SHEET_DARKENING: u8 = 72;

pub(crate) struct ModalFocus {
    handle: FocusHandle,
    previous: Option<FocusHandle>,
    open: bool,
}

impl ModalFocus {
    pub(crate) fn new(cx: &mut App) -> Self {
        Self {
            handle: cx.focus_handle(),
            previous: None,
            open: false,
        }
    }

    pub(crate) fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut App) {
        if self.open == open {
            return;
        }
        self.open = open;
        if open {
            self.previous = window.focused(cx);
            self.handle.focus(window, cx);
        } else if let Some(previous) = self.previous.take()
            && self.handle.contains_focused(window, cx)
        {
            previous.focus(window, cx);
        }
    }
}

fn surface() -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id("sheet")
        .size_full()
        .relative()
        .occlude()
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_mouse_up(gpui_kit::MouseButton::Left, |_, _, cx| {
            cx.stop_propagation()
        })
        .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
}

impl NowPlaying {
    pub(crate) fn render_sheet(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let layout = store::layout(cx).sheet.clone();
        let track = self.track(cx);
        let artwork = track.as_ref().and_then(|track| track.artwork.clone());
        let open = self.detached || Chrome::global(cx).read(cx).is_sheet_open();
        // It grows in over the slower span and folds away over the quicker one.
        let shown = self.sheet_fade.sample(
            open,
            if open { motion::SLOW } else { motion::FAST },
            window,
            cx,
        );
        if !open && shown <= 0. {
            // One more frame lets the shell see the fade is over and take the sheet down.
            window.request_animation_frame();
        }
        let swap = self.swap.frame(
            components::cover::is_ready(artwork.as_ref(), false, cx),
            window,
            cx,
        );
        if theme::mobile::is_compact(cx) {
            let drag = self.sheet_drag(open);
            let body = self.render_phone_sheet(&swap, window, cx);
            let sheet = surface()
                .top(drag)
                .key_context("NowPlaying")
                .on_key_down(
                    cx.listener(|this, event: &gpui_kit::KeyDownEvent, window, cx| {
                        if event.keystroke.key == "space"
                            && this.sheet_focus.handle.is_focused(window)
                        {
                            store::PlayerModel::global(cx)
                                .update(cx, |player, cx| player.toggle(cx));
                            cx.stop_propagation();
                        }
                    }),
                )
                .overflow_hidden()
                .opacity(shown)
                .bg(cx.theme().background)
                .text_color(cx.theme().foreground)
                .children(self.backdrop(layout.backdrop, artwork.as_ref(), window, cx))
                .child(body);
            return div()
                .size_full()
                .relative()
                .map(|layer| match open {
                    true => {
                        layer.child(sheet.focus_trap("now-playing-focus", &self.sheet_focus.handle))
                    }
                    false => layer.child(sheet),
                })
                .into_any_element();
        }
        let owner = cx.entity().downgrade();
        let showing = self.tab;
        let config = ConfigModel::global(cx).read(cx).config();
        let use_bar = config.ui.fullscreen_use_player_bar;
        let bar_at_top = config.ui.player_bar_position == config::PlayerBarPosition::Top;
        let collapsed = store::layout(cx).ui.fullscreen_tabs_collapsed;

        let stage = self.stage(&swap, window, cx);
        let panel = (!collapsed).then(|| self.side_panel(showing, layout.side, window, cx));
        let reveal = collapsed.then(|| reveal_button(layout.side));

        let sheet = surface()
            .key_context("NowPlaying")
            .on_key_down(
                cx.listener(|this, event: &gpui_kit::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "space" && this.sheet_focus.handle.is_focused(window)
                    {
                        store::PlayerModel::global(cx).update(cx, |player, cx| player.toggle(cx));
                        cx.stop_propagation();
                    }
                }),
            )
            .overflow_hidden()
            .opacity(shown)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .on_prepaint(move |bounds, _, cx| {
                owner
                    .update(cx, |this, cx| {
                        if this.root != Some(bounds) {
                            this.root = Some(bounds);
                            cx.notify();
                        }
                    })
                    .ok();
            })
            .children(self.backdrop(layout.backdrop, artwork.as_ref(), window, cx))
            .child(
                v_flex()
                    .size_full()
                    .when(use_bar && bar_at_top, |body| {
                        body.children(self.sheet_bar.clone())
                    })
                    .child(
                        h_flex()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .items_stretch()
                            .map(|row| match layout.side {
                                Side::Left => row.children(panel).child(stage),
                                Side::Right => row.child(stage).children(panel),
                            })
                            .children(reveal),
                    )
                    .when(use_bar && !bar_at_top, |body| {
                        body.children(self.sheet_bar.clone())
                    }),
            );
        let flying = self.flying_cover(&swap, open, window, cx);
        // The cover is outside the fade, so it travels back to the bar whole while the sheet goes.
        div()
            .size_full()
            .relative()
            .map(|layer| match open {
                true => {
                    layer.child(sheet.focus_trap("now-playing-focus", &self.sheet_focus.handle))
                }
                false => layer.child(sheet),
            })
            .children(flying)
            .into_any_element()
    }

    /// The Up next and Lyrics column, with the chevron that folds it into the stage's edge.
    fn side_panel(
        &mut self,
        showing: SheetTab,
        side: Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let showing = self.resolve_tab(showing, cx);
        let body = self.tab_body(showing, window, cx);
        let strip = h_flex()
            .flex_1()
            .min_w_0()
            .justify_center()
            .child(self.tab_strip(showing, false, cx));
        let hide = IconButton::new(
            "sheet-hide-panel",
            match side {
                Side::Right => icons::CHEVRON_RIGHT,
                Side::Left => icons::CHEVRON_LEFT,
            },
        )
        .size(TOGGLE)
        .glyph(TOGGLE_GLYPH)
        .tooltip(t("hide_side_panel"))
        .on_click(|_, _, cx| set_collapsed(true, cx));
        let balance = div().size(TOGGLE).flex_shrink_0();

        v_flex()
            .h_full()
            .w(relative(PANEL))
            .flex_shrink_0()
            .map(|panel| match side {
                Side::Right => panel.border_l_1(),
                Side::Left => panel.border_r_1(),
            })
            .border_color(style::white(style::BORDER_SOFT, cx))
            .bg(style::black(0.45, cx))
            .child(
                h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .map(|header| match side {
                        Side::Right => header.child(balance).child(strip).child(hide),
                        Side::Left => header.child(hide).child(strip).child(balance),
                    }),
            )
            .child(div().flex_1().min_h_0().w_full().child(body))
    }

    /// The left half: the cover's landing place, the title, the transport and the clocks.
    fn stage(&self, swap: &SwapFrame, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let use_bar = ConfigModel::global(cx)
            .read(cx)
            .config()
            .ui
            .fullscreen_use_player_bar;
        let track = self.track(cx);
        let owner = cx.entity().downgrade();
        let hero = store::layout(cx).sheet.cover;
        let version = crate::video::current_version(cx);
        let video = self.video();
        let open = self.detached || Chrome::global(cx).read(cx).is_sheet_open();
        let detached = self.detached;

        v_flex()
            .relative()
            .h_full()
            .flex_1()
            .min_w_0()
            .items_center()
            .justify_center()
            .gap_6()
            .p_10()
            .child(
                div().absolute().top_6().left_6().child(
                    IconButton::new("sheet-close", icons::CHEVRON_DOWN)
                        .size(CLOSE)
                        .glyph(CLOSE_GLYPH)
                        // Over a bright cover a bare glyph disappears, so the button carries a scrim of its own.
                        .tone(IconTone::Scrim)
                        // A tooltip re-shown during the fade-out outlives the button, so it is offered only while open.
                        .when(open, |button| button.tooltip(t("close")))
                        .on_click(move |_, _, cx| match detached {
                            true => crate::stage::close_stage(cx),
                            false => Chrome::global(cx)
                                .update(cx, |chrome, cx| chrome.set_sheet(false, cx)),
                        }),
                ),
            )
            .children(version.map(|version| self.version_switch(version, cx)))
            .child(
                // The hero cover is drawn by the flying layer; this only says where it lands.
                div()
                    .id("sheet-hero-slot")
                    .flex_shrink_0()
                    .max_h(relative(hero.max_height()))
                    .max_w(relative(HERO_WIDTH))
                    .map(|slot| match video {
                        Some(video) => slot
                            .w(px(hero.side() * VIDEO_ASPECT))
                            .aspect_ratio(VIDEO_ASPECT)
                            .child(video),
                        None => slot.size(px(hero.side())),
                    })
                    .on_prepaint(move |bounds, _, cx| {
                        owner
                            .update(cx, |this, cx| {
                                // A closing sheet's cover is headed for the bar, not back to this slot.
                                if this.sheet_focus.open && this.hero != Some(bounds) {
                                    this.hero = Some(bounds);
                                    cx.notify();
                                }
                            })
                            .ok();
                    }),
            )
            .children(track.map(|track| self.title_block(&track, swap, window, cx)))
            .when(!use_bar, |stage| {
                stage.child(
                    v_flex()
                        .w_full()
                        .max_w(rems(COLUMN))
                        .items_center()
                        .gap_4()
                        .children(self.seek.clone())
                        .child(
                            h_flex()
                                .items_center()
                                .gap_4()
                                .child(div().w(ACTION).flex_shrink_0())
                                .child(self.transport(TransportMetrics::HERO, true, cx))
                                .child(TransportOverflow::new(
                                    "transport-overflow",
                                    ACTION,
                                    ACTION_GLYPH,
                                )),
                        )
                        .child(self.volume_control(true, cx)),
                )
            })
            .into_any_element()
    }

    /// Title, artist, album and where the queue came from, with the track's own marks beside them.
    fn title_block(
        &self,
        track: &api::TrackInfo,
        swap: &SwapFrame,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let marks = self
            .marks("sheet", true, Some(track), cx)
            .size(ACTION, ACTION_GLYPH)
            .tone(IconTone::Soft)
            .share(true)
            .on_share({
                let key = track.key.clone();
                move |_, cx| actions::share_track(key.clone(), cx)
            });

        v_flex()
            .w_full()
            .max_w(rems(COLUMN))
            .items_center()
            .gap_1()
            .child({
                let origin = playing_from(cx);
                let leave: fn(&mut Window, &mut App) = match self.detached {
                    true => leave_stage,
                    false => close_sheet,
                };
                let meta = |id: &'static str, track: &api::TrackInfo| {
                    NowPlayingMeta::new(id, track)
                        .layout(MetaLayout::Hero)
                        .origin(origin.clone())
                        .on_before_navigate(leave)
                };
                match swap.leaving.as_ref() {
                    Some(old) if swap.title < 1. => crate::meta::crossfade(
                        meta("sheet-leaving", old),
                        meta("sheet", track),
                        swap.title,
                    )
                    .w_full()
                    .into_any_element(),
                    _ => meta("sheet", track).into_any_element(),
                }
            })
            .child(div().pt_2().child(marks))
            .when_some(stats(track, cx), |block, stats| {
                block.child(
                    div()
                        .pt_1()
                        .text_size(style::text_10())
                        .text_color(style::white(0.6, cx))
                        .child(stats),
                )
            })
    }

    /// The cover itself, drawn once, travelling between the bar's slot and the hero's.
    fn flying_cover(
        &self,
        swap: &SwapFrame,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let root = self.root?;
        let track = self.track(cx);
        let artwork = track.as_ref().and_then(|track| track.artwork.clone());
        let picture = track.as_ref().and_then(track_picture);
        let menu = track
            .as_ref()
            .map(|track| menus::menu_for(track_target(track)));
        let bar = crate::cover_slot(cx);
        // A video's own frames replace the cover once they come; until then the cover stands in for them.
        if open && self.video().is_some_and(|video| video.read(cx).framed()) {
            return None;
        }
        // Before the hero has been laid out there is nowhere to fly to, so it starts in the bar.
        let (origin, size) = match self.hero {
            Some(hero) => {
                let side = hero.size.width.min(hero.size.height);
                let inset = (hero.size.width - side) / 2.;
                (point(hero.origin.x + inset, hero.origin.y), side)
            }
            None => {
                let bar = bar?;
                (bar.origin, bar.size.width)
            }
        };
        let local = point(origin.x - root.origin.x, origin.y - root.origin.y);
        // Back to the bar as quickly as the sheet fades, out of it as slowly as the sheet grows.
        let travel = if open { motion::SLOW } else { motion::FAST };
        let left = motion::length("sheet-cover-x", local.x, travel, window, cx);
        let top = motion::length("sheet-cover-y", local.y, travel, window, cx);
        let side = motion::length("sheet-cover-size", size, travel, window, cx);
        let radius = style::to_px(style::radius_xl(), window)
            * (f32::from(side)
                / f32::from(cover_size(store::layout(cx).player.size.scale(), cx)).max(1.))
            .clamp(0.4, 1.);

        let leaving = swap
            .leaving
            .as_ref()
            .filter(|_| swap.cover < 1.)
            .map(|old| {
                div().absolute().top_0().left_0().child(
                    Cover::new(old.artwork.as_ref())
                        .size(side)
                        .rounded(radius)
                        .hq(true),
                )
            });
        Some(
            div()
                .id("sheet-cover")
                .absolute()
                .left(left)
                .top(top)
                .size(side)
                .shadow_lg()
                .children(leaving)
                .child(
                    div()
                        .relative()
                        .opacity(swap.cover)
                        // The bar's thumbnail is already decoded, so it holds the place while the full picture fades in.
                        .child(
                            div().absolute().top_0().left_0().child(
                                Cover::new(artwork.as_ref())
                                    .size(side)
                                    .hq(false)
                                    .rounded(radius),
                            ),
                        )
                        .child(
                            Cover::new(artwork.as_ref())
                                .size(side)
                                .rounded(radius)
                                .hq(true)
                                .spot(picture.as_ref().map(Picture::spot)),
                        ),
                )
                .with_context_menu(menus::pictured(menu, picture)),
        )
    }

    /// What is behind the sheet: the cover itself, the colour taken from it, or nothing at all.
    fn backdrop(
        &self,
        backdrop: Backdrop,
        artwork: Option<&api::ArtworkRef>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        match backdrop {
            Backdrop::Solid => None,
            Backdrop::Palette => {
                let wash = theme::wash_for(theme::Surface::Sheet, window, cx)?;
                let tinted = motion::color_over(
                    "sheet-wash",
                    wash.opacity(0.35),
                    theme::ACCENT_TWEEN,
                    window,
                    cx,
                );
                Some(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .bg(cx.theme().background)
                        .child(div().absolute().top_0().left_0().size_full().bg(tinted))
                        .into_any_element(),
                )
            }
            Backdrop::Artwork => components::backdrop::layer(artwork, SHEET_DARKENING, window, cx),
        }
    }
}

/// Brings the folded side panel back, from the edge it folded into.
fn reveal_button(side: Side) -> impl IntoElement {
    let glyph = match side {
        Side::Right => icons::CHEVRON_LEFT,
        Side::Left => icons::CHEVRON_RIGHT,
    };
    div()
        .absolute()
        .top(relative(0.5))
        .mt(REVEAL * -0.5)
        .map(|anchor| match side {
            Side::Right => anchor.right_4(),
            Side::Left => anchor.left_4(),
        })
        .child(
            IconButton::new("sheet-show-panel", glyph)
                .size(REVEAL)
                .glyph(TOGGLE_GLYPH)
                .tone(IconTone::Scrim)
                .tooltip(t("show_side_panel"))
                .on_click(|_, _, cx| set_collapsed(false, cx)),
        )
}

/// The line under the sheet's marks: the full audio quality when the preference asks, else the bitrate alone.
fn stats(track: &api::TrackInfo, cx: &App) -> Option<String> {
    let parts = match store::layout(cx).player.quality {
        true => track.quality(true),
        false => (track.bitrate > 0)
            .then(|| format!("{} kbps", track.bitrate))
            .into_iter()
            .collect(),
    };
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn set_collapsed(collapsed: bool, cx: &mut App) {
    store::LayoutModel::edit(cx, move |layout| {
        layout.ui.fullscreen_tabs_collapsed = collapsed
    });
}

/// A link out of the sheet folds it away first, so the page it opens is not hidden behind it.
pub(crate) fn close_sheet(_: &mut Window, cx: &mut App) {
    Chrome::global(cx).update(cx, |chrome, cx| chrome.set_sheet(false, cx));
}

/// The same from the other display: the page opens in the main window, so the stage steps aside.
fn leave_stage(_: &mut Window, cx: &mut App) {
    crate::stage::close_stage(cx);
}
