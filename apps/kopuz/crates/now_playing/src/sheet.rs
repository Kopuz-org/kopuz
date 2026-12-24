//! The sheet: the bar grown to fill the page, with the cover travelling out of its bar slot.

#[cfg(test)]
#[path = "sheet_tests.rs"]
mod tests;

use std::rc::Rc;

use components::format::{t, t_with};
use components::{
    Cover, IconButton, IconTone, Menu, MenuButton, MenuVariant, MetaLayout, NowPlayingMeta,
    Picture, TransportMetrics, WithContextMenu as _, icons, menu_item, menus, motion, style,
};
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{ActiveTheme as _, FocusTrapElement as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Context, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Size, Styled, Window, div, point, px, relative, rems,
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
/// The share of a stacked sheet's height the panel takes under the stage.
const PANEL_STACKED: f32 = 0.42;
/// The stage's own padding on every side, `p_10`.
const STAGE_PAD: Pixels = px(40.);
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
        let extent = self.root.map_or(window.viewport_size(), |root| root.size);
        let stacked = is_stacked(extent);

        let stage = self.stage(&swap, window, cx);
        let panel =
            (!collapsed).then(|| self.side_panel(showing, layout.side, stacked, window, cx));
        let reveal = collapsed.then(|| reveal_button(layout.side, stacked));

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
                        match stacked {
                            true => v_flex(),
                            false => h_flex().items_stretch(),
                        }
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .map(|row| match (stacked, layout.side) {
                            (true, _) => row.child(stage).children(panel),
                            (false, Side::Left) => row.children(panel).child(stage),
                            (false, Side::Right) => row.child(stage).children(panel),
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
        stacked: bool,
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
            match (stacked, side) {
                (true, _) => icons::CHEVRON_DOWN,
                (false, Side::Right) => icons::CHEVRON_RIGHT,
                (false, Side::Left) => icons::CHEVRON_LEFT,
            },
        )
        .size(TOGGLE)
        .glyph(TOGGLE_GLYPH)
        .tooltip(t("hide_side_panel"))
        .on_click(|_, _, cx| set_collapsed(true, cx));
        let balance = div().size(TOGGLE).flex_shrink_0();

        v_flex()
            .flex_shrink_0()
            .map(|panel| match (stacked, side) {
                (true, _) => panel.w_full().h(relative(PANEL_STACKED)).border_t_1(),
                (false, Side::Right) => panel.h_full().w(relative(PANEL)).border_l_1(),
                (false, Side::Left) => panel.h_full().w(relative(PANEL)).border_r_1(),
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
        let landed = owner.clone();
        let hero = store::layout(cx).sheet.cover;
        let stage_size = self.stage.map(|bounds| bounds.size);
        let side = hero_in_box(hero.side().map(px), stage_size);
        let extent = self.root.map_or(window.viewport_size(), |root| root.size);
        let stacked = is_stacked(extent);
        let version = crate::video::current_version(cx);
        let video = self.video();
        let open = self.detached || Chrome::global(cx).read(cx).is_sheet_open();
        let detached = self.detached;
        let top_inset = if cfg!(target_os = "macos") && !window.is_fullscreen() {
            px(38.)
        } else {
            px(20.)
        };
        let controls_policy = store::layout(cx).sheet.controls_policy;
        let controls_focused =
            self.controls_focus.contains_focused(window, cx) && window.last_input_was_keyboard();

        v_flex()
            .group("sheet-stage")
            .relative()
            .h_full()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                h_flex()
                    .w_full()
                    .flex_shrink_0()
                    .pt(top_inset)
                    .px_6()
                    .pb_2()
                    .items_center()
                    .justify_between()
                    .child(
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
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .justify_center()
                            .children(version.map(|version| self.version_switch(version, cx))),
                    )
                    .child(div().size(CLOSE).flex_shrink_0()),
            )
            .child(
                // Dedicated middle slot for cover or video: measured on its own so Auto fills it
                // while the header above and multimedia controls below stay completely stationary.
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px_10()
                    .py_3()
                    .child(
                        // The hero cover is drawn by the flying layer; this only says where it lands.
                        div()
                            .id("sheet-hero-slot")
                            // First, because after the video the probe would be placed below it.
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
                            })
                            .map(|slot| match video {
                                Some(video) => {
                                    let (max_w, max_h) =
                                        stage_size.map_or((side * VIDEO_ASPECT, side), |area| {
                                            (
                                                ((area.width - STAGE_PAD * 2.) * HERO_WIDTH)
                                                    .max(px(0.)),
                                                (area.height - px(24.)).max(px(0.)),
                                            )
                                        });
                                    let width =
                                        (side * VIDEO_ASPECT).min(max_w).min(max_h * VIDEO_ASPECT);
                                    slot.flex_shrink_0()
                                        .w(width)
                                        .h(width / VIDEO_ASPECT)
                                        .child(video)
                                }
                                None => match slot_box(side, stacked) {
                                    SlotBox::Fixed(side) => slot.flex_shrink_0().size(side),
                                    SlotBox::Fill { width, max } => {
                                        slot.w(width).max_h(max).flex_1().min_h_0()
                                    }
                                },
                            }),
                    )
                    .on_prepaint(move |bounds, window, cx| {
                        landed
                            .update(cx, |this, cx| {
                                if this.stage != Some(bounds) {
                                    this.stage = Some(bounds);
                                    cx.notify();
                                    window.request_animation_frame();
                                }
                            })
                            .ok();
                    }),
            )
            .child(
                // Stationary multimedia block pinned to the bottom of the stage.
                // Keep track title/metadata visible; apply controls_policy only to transport/seek/volume.
                v_flex()
                    .flex_shrink_0()
                    .w_full()
                    .items_center()
                    .gap_5()
                    .px_10()
                    .pb_8()
                    .pt_2()
                    .children(track.map(|track| self.title_block(&track, swap, window, cx)))
                    .when(
                        !use_bar
                            && controls_policy
                                != store::layout::FullscreenControlsPolicy::AlwaysHidden,
                        |footer| {
                            footer.child(
                                v_flex()
                                    .w_full()
                                    .max_w(rems(COLUMN))
                                    .items_center()
                                    .gap_4()
                                    .when(
                                        controls_policy
                                            == store::layout::FullscreenControlsPolicy::Automatic,
                                        |controls| {
                                            controls
                                                .track_focus(&self.controls_focus)
                                                .opacity(match controls_focused {
                                                    true => 1.0,
                                                    false => 0.18,
                                                })
                                                .group_hover("sheet-stage", |f| f.opacity(1.0))
                                        },
                                    )
                                    .children(self.seek.clone())
                                    .child(self.transport(TransportMetrics::HERO, true, cx))
                                    .child(self.volume_control(true, cx)),
                            )
                        },
                    ),
            )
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
            .marks("sheet", false, Some(track), cx)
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
            .child(
                h_flex()
                    .pt_2()
                    .gap(px(8.))
                    .items_center()
                    .child(marks)
                    .child(sheet_menu(track)),
            )
            .child(
                // Fixed height so tracks with or without bitrate never shift the multimedia controls.
                div()
                    .h(px(20.))
                    .pt_1()
                    .text_xs()
                    .text_color(style::slate_400(cx))
                    .children(stats(track, cx)),
            )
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
        // A video stage owns the hero slot immediately so the flying cover never overlaps the video box or seek bar while buffering.
        if open && self.video().is_some() {
            return None;
        }
        // Before the hero has been laid out there is nowhere to fly to, so it starts in the bar.
        let (origin, size) = match self.hero {
            Some(hero) => {
                let side = hero.size.width.min(hero.size.height);
                let across = (hero.size.width - side) / 2.;
                let down = (hero.size.height - side) / 2.;
                (point(hero.origin.x + across, hero.origin.y + down), side)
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
            // The page is right behind the sheet, so it stays solid in a see-through window.
            Backdrop::Artwork => {
                components::backdrop::layer(artwork, SHEET_DARKENING, 1., window, cx)
            }
        }
    }
}

/// Size of the hero cover inside its dedicated middle slot (between the stationary header and footer).
fn hero_in_box(preset: Option<Pixels>, area: Option<Size<Pixels>>) -> Pixels {
    let Some(area) = area else {
        return preset.unwrap_or(AUTO_FALLBACK_SIDE);
    };
    let max_w = ((area.width - STAGE_PAD * 2.) * HERO_WIDTH).max(px(0.));
    let max_h = (area.height - px(24.)).max(px(0.));
    let fit = max_w.min(max_h);
    match preset {
        Some(cap) => cap.min(fit),
        None => fit,
    }
    .max(px(0.))
}

/// The hero's side: its preset, held inside the stage's padded box by width share and height share.
/// Minimum vertical room reserved under the cover for title, seek bar, transport and volume in `Auto` mode.
#[cfg(test)]
const AUTO_CONTROLS_RESERVE: Pixels = px(310.);
/// Fallback cover side for `Auto` before the stage is first measured.
const AUTO_FALLBACK_SIDE: Pixels = px(420.);

#[cfg(test)]
fn hero_side(preset: Option<Pixels>, stage: Option<Size<Pixels>>, max_height: f32) -> Pixels {
    let Some(stage) = stage else {
        return preset.unwrap_or(AUTO_FALLBACK_SIDE);
    };
    let inner = gpui_kit::size(stage.width - STAGE_PAD * 2., stage.height - STAGE_PAD * 2.);
    let max_w = inner.width * HERO_WIDTH;
    let max_h = match preset {
        Some(_) => inner.height * max_height,
        None => (inner.height * max_height).min(inner.height - AUTO_CONTROLS_RESERVE),
    };
    let fit = max_w.min(max_h);
    match preset {
        Some(cap) => cap.min(fit),
        None => fit,
    }
    .max(px(0.))
}

/// How the hero slot is sized: a fixed square beside the panel, or, stacked, as much of `side` as the rest leaves.
#[derive(Debug, Clone, Copy, PartialEq)]
enum SlotBox {
    Fixed(Pixels),
    Fill { width: Pixels, max: Pixels },
}

fn slot_box(side: Pixels, stacked: bool) -> SlotBox {
    match stacked {
        true => SlotBox::Fill {
            width: side,
            max: side,
        },
        false => SlotBox::Fixed(side),
    }
}

/// Whether the sheet is tall and narrow enough to put the panel under the stage.
fn is_stacked(extent: Size<Pixels>) -> bool {
    extent.height > extent.width * 1.2
}

/// Brings the folded side panel back, from the edge it folded into.
fn reveal_button(side: Side, stacked: bool) -> impl IntoElement {
    let glyph = match (stacked, side) {
        (true, _) => icons::CHEVRON_UP,
        (false, Side::Right) => icons::CHEVRON_LEFT,
        (false, Side::Left) => icons::CHEVRON_RIGHT,
    };
    div()
        .absolute()
        .map(|anchor| match (stacked, side) {
            (true, _) => anchor.bottom_4().left(relative(0.5)).ml(REVEAL * -0.5),
            (false, side) => anchor
                .top(relative(0.5))
                .mt(REVEAL * -0.5)
                .map(|anchor| match side {
                    Side::Right => anchor.right_4(),
                    Side::Left => anchor.left_4(),
                }),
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
            .then(|| t_with("bitrate_kbps", &[("kbps", track.bitrate.into())]).to_string())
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

/// The sheet's one dots menu: the track's own actions, then the playback extras.
fn sheet_menu(track: &api::TrackInfo) -> MenuButton {
    let target = track_target(track);
    let menu: Menu = Rc::new(move |popup, window, cx| {
        let popup = menus::build(target.clone(), popup, window, cx).separator();
        #[cfg(not(target_os = "android"))]
        let popup = popup
            .item(
                menu_item(t("mini_player"), Some(icons::COLLAPSE))
                    .on_click(|_, _, cx| crate::open_mini(cx))
                    .build(cx),
            )
            .separator();
        components::transport::playback_extras(popup, window, cx)
    });
    MenuButton::new("sheet-menu", menu)
        .label(t_with(
            "more_actions_for",
            &[("name", track.title.clone().into())],
        ))
        .variant(MenuVariant::Icon {
            size: ACTION,
            glyph: ACTION_GLYPH,
            tone: IconTone::Soft,
        })
}

/// A link out of the sheet folds it away first, so the page it opens is not hidden behind it.
pub(crate) fn close_sheet(_: &mut Window, cx: &mut App) {
    Chrome::global(cx).update(cx, |chrome, cx| chrome.set_sheet(false, cx));
}

/// The same from the other display: the page opens in the main window, so the stage steps aside.
fn leave_stage(_: &mut Window, cx: &mut App) {
    crate::stage::close_stage(cx);
}
