//! The phone layout, taken only when `theme::mobile::is_compact`: a compact bar, and the full-screen player it opens.
//!
//! The player is the sheet's phone face: the shell already lays the sheet over the whole window
//! whenever `Chrome::is_sheet_open`, so opening and closing go through the same state as on desktop.

use components::format::t;
use components::m3::{ShapeScale, SpringToken};
use components::phone::{Pan, Swipe, on_pan};
use components::{
    Cover, IconButton, IconTone, MetaLayout, NowPlayingMeta, Picture, PlayPauseButton,
    TransportMetrics, TransportOverflow, icons, lit_accent, motion, skin, style,
};
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, SharedString, Size, StatefulInteractiveElement as _, Styled as _,
    Window, div, px, relative, size,
};
use store::layout::SheetTab;
use store::{Chrome, PlayerModel, actions};
use theme::mobile::{TOUCH_TARGET, is_tablet, is_wide, safe_insets};

use crate::NowPlaying;
use crate::meta::{crossfade, playing_from, track_picture};
use crate::swap::SwapFrame;

/// The compact bar's height: a thumbnail and two touch targets with a little room around them.
pub(crate) const BAR_HEIGHT: Pixels = px(64.);
/// Floating Material 3 Expressive mini-player card (64dp card + 12dp breathing room above the nav bar).
pub(crate) const M3_BAR_HEIGHT: Pixels = px(76.);
const BAR_COVER: Pixels = px(44.);

/// Compact bar slot height on a phone: 76dp for the floating M3 Expressive card, 64dp otherwise.
pub(crate) fn compact_bar_height() -> Pixels {
    match skin::material() {
        true => M3_BAR_HEIGHT,
        false => BAR_HEIGHT,
    }
}
const BAR_GLYPH: Pixels = px(22.);
const GLYPH: Pixels = px(20.);
const CLOSE_GLYPH: Pixels = px(24.);
/// The player's side margin, inside the safe area.
const GUTTER: Pixels = px(20.);
/// How wide the player's column grows on a tablet, as the legacy app capped it: past this the
/// artwork would crowd the controls off a sideways screen, and the transport would stretch.
const TABLET_COLUMN: Pixels = px(640.);
/// What the player keeps besides the artwork: header, title, marks, seek, transport, volume and the tab row.
const CONTROLS_HEIGHT: Pixels = px(470.);
const MIN_ARTWORK: Pixels = px(120.);
/// The stage's own gap between the artwork and the title under it, `gap_4`.
const TITLE_GAP: Pixels = px(16.);
/// Android's back gesture strip at each side.
const EDGE: Pixels = px(24.);
const ROW_COVER: Pixels = px(56.);
/// The seek bar's hit area and knob, grown for a finger.
pub(crate) const SEEK_SCALE: f32 = 1.4;

/// The player's transport in a column `width` wide: touch-sized buttons, the gap giving way first, then the steps.
fn transport_for(width: Pixels, material: bool) -> TransportMetrics {
    let step = match material && width < px(340.) {
        true => px(48.),
        false => px(56.),
    };
    let fixed = TOUCH_TARGET * 2. + step * 2. + px(72.);
    TransportMetrics {
        side: TOUCH_TARGET,
        step,
        play: px(72.),
        side_glyph: px(20.),
        step_glyph: px(28.),
        play_glyph: px(30.),
        gap: ((width - fixed) / 4.).clamp(px(8.), px(12.)),
    }
}

fn set_player(open: bool, cx: &mut App) {
    Chrome::global(cx).update(cx, |chrome, cx| chrome.set_sheet(open, cx));
}

fn skip(swipe: Option<Swipe>, cx: &mut App) {
    match swipe {
        Some(Swipe::Left) => PlayerModel::global(cx).update(cx, |player, cx| player.next(cx)),
        Some(Swipe::Right) => PlayerModel::global(cx).update(cx, |player, cx| player.previous(cx)),
        _ => {}
    }
}

/// How far a sideways drag fades the bar's words: gone by this far.
const BAR_FADE: f32 = 160.;

/// Title over artist, each held to one line.
fn two_lines(track: &api::TrackInfo, muted: Hsla) -> gpui_kit::Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap(px(2.))
        .child(
            div()
                .w_full()
                .truncate()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(SharedString::from(track.title.clone())),
        )
        .child(
            div()
                .w_full()
                .truncate()
                .text_xs()
                .text_color(muted)
                .child(SharedString::from(track.artist.clone())),
        )
}

impl NowPlaying {
    /// The phone's bar: cover, title and artist, play-pause and next; a tap anywhere else opens the player.
    pub(crate) fn render_compact_bar(
        &mut self,
        scrim: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let track = self.track(cx);
        let swap = self.swap_frame(track.as_ref(), window, cx);
        let cover = self.cover_slot(BAR_COVER, track.as_ref(), &swap, cx);
        let (playing, loaded, played) = {
            let player = PlayerModel::global(cx).read(cx);
            (
                player.is_playing(),
                player.track().is_some(),
                crate::played_fraction(player),
            )
        };
        let material = skin::material();
        let m3 = theme::m3(cx);
        let muted = match material {
            true => m3.on_surface_variant,
            false => cx.theme().muted_foreground,
        };
        let drag = self.bar_drag;
        let text = match track.as_ref() {
            Some(track) => two_lines(track, muted),
            None => div().flex_1().min_w_0(),
        }
        .relative()
        .left(drag)
        .opacity(1. - (f32::from(drag).abs() / BAR_FADE).min(0.8));
        let owner = cx.entity().downgrade();
        let pan = move |pan: Pan, _: &mut Window, cx: &mut App| {
            owner.update(cx, |this, cx| this.bar_pan(pan, cx)).ok();
        };

        if material {
            let shapes = ShapeScale::of(window);
            let card = v_flex()
                .id("bar-compact")
                .w_full()
                .h(BAR_HEIGHT)
                .flex_shrink_0()
                .overflow_hidden()
                .rounded(shapes.large_increased)
                .bg(m3.surface_container_high)
                .shadow_md()
                .cursor_pointer()
                .on_click(|_, _, cx| {
                    theme::mobile::haptic(theme::mobile::Haptic::Click, cx);
                    set_player(true, cx);
                })
                .child(
                    h_flex()
                        .w_full()
                        .flex_1()
                        .min_h_0()
                        .px(px(10.))
                        .gap(px(10.))
                        .items_center()
                        .child(cover)
                        .child(text)
                        .child(
                            PlayPauseButton::new("bar-compact-play")
                                .playing(playing)
                                .size(px(44.), px(20.))
                                .disabled(!loaded)
                                .stop_propagation(true)
                                .on_click(|_, _, cx| {
                                    PlayerModel::global(cx)
                                        .update(cx, |player, cx| player.toggle(cx))
                                }),
                        )
                        .child(
                            IconButton::new("bar-compact-next", icons::SKIP_FORWARD)
                                .size(px(44.))
                                .glyph(BAR_GLYPH)
                                .disabled(!loaded)
                                .stop_propagation(true)
                                .tooltip(t("next_track"))
                                .on_click(|_, _, cx| {
                                    theme::mobile::haptic(theme::mobile::Haptic::Click, cx);
                                    PlayerModel::global(cx).update(cx, |player, cx| player.next(cx))
                                }),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(3.))
                        .flex_shrink_0()
                        .bg(m3.secondary_container)
                        .child(
                            div()
                                .h_full()
                                .w(relative(played.clamp(0.0, 1.0)))
                                .rounded_r_full()
                                .bg(m3.primary),
                        ),
                );
            return div()
                .w_full()
                .h(M3_BAR_HEIGHT)
                .flex_shrink_0()
                .px(px(12.))
                .py(px(6.))
                .bg(m3.surface)
                .child(on_pan(card, pan, cx))
                .into_any_element();
        }

        let bar = h_flex()
            .id("bar-compact")
            .w_full()
            .h(BAR_HEIGHT)
            .flex_shrink_0()
            .px(px(12.))
            .gap(px(8.))
            .items_center()
            .border_t_1()
            .border_color(style::white(style::BORDER_SOFT, cx))
            .bg(style::black(scrim, cx))
            .cursor_pointer()
            .on_click(|_, _, cx| set_player(true, cx))
            .child(cover)
            .child(text)
            .child(
                PlayPauseButton::new("bar-compact-play")
                    .playing(playing)
                    .size(TOUCH_TARGET, BAR_GLYPH)
                    .disabled(!loaded)
                    .stop_propagation(true)
                    .on_click(|_, _, cx| {
                        PlayerModel::global(cx).update(cx, |player, cx| player.toggle(cx))
                    }),
            )
            .child(
                IconButton::new("bar-compact-next", icons::SKIP_FORWARD)
                    .size(TOUCH_TARGET)
                    .glyph(BAR_GLYPH)
                    .disabled(!loaded)
                    .stop_propagation(true)
                    .tooltip(t("next_track"))
                    .on_click(|_, _, cx| {
                        PlayerModel::global(cx).update(cx, |player, cx| player.next(cx))
                    }),
            );
        on_pan(bar, pan, cx).into_any_element()
    }

    /// The bar follows a sideways drag; let go, a swipe left or right skips and one up opens the player.
    fn bar_pan(&mut self, pan: Pan, cx: &mut Context<Self>) {
        let sideways = pan.offset.x.abs() > pan.offset.y.abs();
        self.bar_drag = match (pan.is_over(), sideways) {
            (false, true) => pan.offset.x,
            _ => Pixels::ZERO,
        };
        match pan.swipe() {
            Some(Swipe::Up) => set_player(true, cx),
            swipe => skip(swipe, cx),
        }
        cx.notify();
    }

    /// The player follows a pull down and closes past a swipe; a swipe across the artwork skips.
    /// Closing keeps the pull, so the player folds away from where the finger left it.
    fn sheet_pan(&mut self, pan: Pan, skips: bool, cx: &mut Context<Self>) {
        let down = pan.offset.y > pan.offset.x.abs();
        let swipe = pan.swipe();
        self.sheet_pulling = !pan.is_over();
        self.sheet_drag = match (pan.is_over(), down) {
            (false, true) => pan.offset.y,
            (true, _) if swipe == Some(Swipe::Down) => self.sheet_drag,
            _ => Pixels::ZERO,
        };
        match swipe {
            Some(Swipe::Down) => set_player(false, cx),
            swipe if skips && !self.pan_from_edge => skip(swipe, cx),
            _ => {}
        }
        cx.notify();
    }

    /// How far the player is pulled down: only while a finger pulls it, or while it folds away after one.
    pub(crate) fn sheet_drag(&mut self, open: bool) -> Pixels {
        if open && !self.sheet_pulling {
            self.sheet_drag = Pixels::ZERO;
        }
        self.sheet_drag
    }

    fn sheet_pan_listener(
        &self,
        skips: bool,
        cx: &mut Context<Self>,
    ) -> impl Fn(Pan, &mut Window, &mut App) + 'static {
        let owner = cx.entity().downgrade();
        move |pan, _, cx| {
            owner
                .update(cx, |this, cx| this.sheet_pan(pan, skips, cx))
                .ok();
        }
    }

    /// The full-screen player inside the sheet's surface: header, artwork or a tab, then the controls.
    /// On a tablet that column is capped and centred; sideways, the tab stands beside it instead of
    /// taking the artwork's place.
    pub(crate) fn render_phone_sheet(
        &mut self,
        swap: &SwapFrame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let insets = safe_insets(cx);
        let track = self.track(cx);
        let accent = lit_accent(window, cx);
        let material = skin::material();
        let m3 = theme::m3(cx);
        let shapes = ShapeScale::of(window);
        let muted = match material {
            true => m3.on_surface_variant,
            false => cx.theme().muted_foreground,
        };
        let room = self.artwork_room(window, cx);

        let context_label: SharedString = playing_from(cx)
            .map(|(name, _)| name)
            .unwrap_or_else(|| t("now_playing"));
        let header = h_flex()
            .id("sheet-header")
            .w_full()
            .h(TOUCH_TARGET)
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .child(
                IconButton::new("sheet-close", icons::CHEVRON_DOWN)
                    .size(if material { px(44.) } else { TOUCH_TARGET })
                    .glyph(CLOSE_GLYPH)
                    .tone(if material {
                        IconTone::Soft
                    } else {
                        IconTone::Scrim
                    })
                    .tooltip(t("close"))
                    .on_click(move |_, _, cx| {
                        if material {
                            theme::mobile::haptic(theme::mobile::Haptic::Click, cx);
                        }
                        set_player(false, cx);
                    }),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .justify_center()
                    .child(if material {
                        div()
                            .max_w_full()
                            .px_3()
                            .py_1()
                            .rounded_full()
                            .bg(m3.surface_container_high)
                            .truncate()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(m3.on_surface_variant)
                            .child(context_label)
                    } else {
                        div()
                            .w_full()
                            .text_center()
                            .truncate()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(muted)
                            .child(t("now_playing"))
                    }),
            )
            .child(TransportOverflow::new(
                "transport-overflow",
                if material { px(44.) } else { TOUCH_TARGET },
                GLYPH,
            ));
        let header = on_pan(header, self.sheet_pan_listener(false, cx), cx);

        // Sideways the queue shows beside the artwork until another tab is picked.
        let beside = is_wide(cx).then(|| self.phone_tab.unwrap_or_default());
        let in_place = match beside {
            Some(_) => None,
            None => self.phone_tab,
        };
        let body = match in_place {
            None => {
                let stage = self.phone_stage(track.as_ref(), swap, room, window, cx);
                on_pan(
                    v_flex()
                        .id("sheet-stage")
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_hidden()
                        .child(stage),
                    self.sheet_pan_listener(true, cx),
                    cx,
                )
                // Runs before the pan's own listener, so it sees where the touch began.
                .on_scroll_wheel(cx.listener(
                    |this, event: &gpui_kit::ScrollWheelEvent, window, _| {
                        if event.touch_phase == gpui_kit::TouchPhase::Started {
                            let x = event.position.x;
                            this.pan_from_edge =
                                x < EDGE || x > window.viewport_size().width - EDGE;
                        }
                    },
                ))
                .into_any_element()
            }
            Some(tab) => v_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .gap_3()
                .children(track.as_ref().map(|track| {
                    let row = h_flex()
                        .w_full()
                        .flex_shrink_0()
                        .items_center()
                        .gap_3()
                        .child(
                            Cover::new(track.artwork.as_ref())
                                .size(if material { px(48.) } else { ROW_COVER })
                                .rounded(if material {
                                    shapes.medium
                                } else {
                                    style::thumb_radius()
                                }),
                        )
                        .child(two_lines(track, muted));
                    if material {
                        row.px_3()
                            .py_2()
                            .rounded(shapes.large)
                            .bg(m3.surface_container)
                    } else {
                        row
                    }
                }))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .child(self.tab_body(tab, window, cx)),
                )
                .into_any_element(),
        };

        let volume_scale =
            f32::from(TOUCH_TARGET) / f32::from(style::chrome().round_button).max(1.);
        let controls = v_flex()
            .w_full()
            .flex_shrink_0()
            .items_center()
            .gap_3()
            .child(div().w_full().children(self.seek.clone()))
            .child(self.transport(
                transport_for(room.width, components::skin::material()),
                true,
                cx,
            ))
            .child(self.volume_control(true, cx).scale(volume_scale))
            .child(self.phone_tabs(accent, cx));

        let column = v_flex()
            .h_full()
            .min_w_0()
            .gap_3()
            .child(body)
            .child(controls);
        let column = match is_tablet(cx) {
            true => column.flex_1().max_w(TABLET_COLUMN),
            false => column.w_full(),
        };
        let stage = h_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .justify_center()
            .gap(GUTTER * 2.)
            .child(column);
        let stage = match beside {
            Some(tab) => stage.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.tab_body(tab, window, cx)),
            ),
            None => stage,
        };

        let handle = material.then(|| {
            div().w_full().flex().justify_center().pt_1().child(
                div()
                    .w(px(36.))
                    .h(px(4.))
                    .rounded_full()
                    .bg(m3.outline_variant),
            )
        });
        v_flex()
            .size_full()
            .pt(insets.top)
            .pb(insets.bottom + px(8.))
            .pl(insets.left + GUTTER)
            .pr(insets.right + GUTTER)
            .gap_2()
            .children(handle)
            .child(header)
            .child(stage)
            .into_any_element()
    }

    /// What the artwork may take: the stage as last laid out less its title, or a guess before the first frame.
    fn artwork_room(&self, window: &Window, cx: &App) -> Size<Pixels> {
        let fallback = {
            let viewport = window.viewport_size();
            let insets = safe_insets(cx);
            let width = viewport.width - insets.left - insets.right - GUTTER * 2.;
            let width = match is_tablet(cx) {
                true => width.min(TABLET_COLUMN),
                false => width,
            };
            size(
                width,
                viewport.height - insets.top - insets.bottom - CONTROLS_HEIGHT,
            )
        };
        self.phone_room.map_or(fallback, |bounds| {
            size(
                bounds.size.width,
                bounds.size.height - self.phone_title - TITLE_GAP,
            )
        })
    }

    /// The artwork as large as the screen allows, with the title, artist and the track's marks under it.
    fn phone_stage(
        &self,
        track: Option<&api::TrackInfo>,
        swap: &SwapFrame,
        room: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let base_side = room.width.min(room.height).max(MIN_ARTWORK);
        let material = skin::material();
        let playing = PlayerModel::global(cx).read(cx).is_playing();
        // Material 3 Expressive media artwork springs down softly when paused and expands when playing.
        let side = if material {
            let target = if playing {
                base_side
            } else {
                (base_side * 0.88).max(MIN_ARTWORK)
            };
            motion::spring_px(
                "m3-phone-artwork-side",
                target,
                SpringToken::DefaultSpatial,
                window,
                cx,
            )
        } else {
            base_side
        };
        let owner = cx.entity().downgrade();
        let radius = if material {
            ShapeScale::of(window).extra_large
        } else {
            style::to_px(style::radius_xl(), window)
        };
        let artwork = track.and_then(|track| track.artwork.clone());
        let picture = track.and_then(track_picture);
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
        let cover = div()
            .relative()
            .size(side)
            .flex_shrink_0()
            .shadow_lg()
            .children(leaving)
            .child(
                div().opacity(swap.cover).child(
                    Cover::new(artwork.as_ref())
                        .size(side)
                        .rounded(radius)
                        .hq(true)
                        .spot(picture.as_ref().map(Picture::spot)),
                ),
            );

        v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .items_center()
            .justify_center()
            .gap_4()
            .overflow_hidden()
            .child(cover)
            .children(track.map(|track| self.phone_title(track, swap, cx)))
            .on_prepaint(move |bounds, window, cx| {
                owner
                    .update(cx, |this, cx| {
                        if this.phone_room != Some(bounds) {
                            this.phone_room = Some(bounds);
                            cx.notify();
                            window.request_animation_frame();
                        }
                    })
                    .ok();
            })
            .into_any_element()
    }

    /// Title, artist and album as the sheet draws them, and the heart, share and menu at touch size.
    fn phone_title(
        &self,
        track: &api::TrackInfo,
        swap: &SwapFrame,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let origin = playing_from(cx);
        let meta = |id: &'static str, track: &api::TrackInfo| {
            NowPlayingMeta::new(id, track)
                .layout(MetaLayout::Hero)
                .origin(origin.clone())
                .on_before_navigate(crate::sheet::close_sheet)
        };
        let title = match swap.leaving.as_ref() {
            Some(old) if swap.title < 1. => {
                crossfade(meta("sheet-leaving", old), meta("sheet", track), swap.title)
                    .w_full()
                    .into_any_element()
            }
            _ => meta("sheet", track).into_any_element(),
        };
        let marks = self
            .marks("sheet", true, Some(track), cx)
            .size(TOUCH_TARGET, GLYPH)
            .tone(IconTone::Soft)
            .share(true)
            .on_share({
                let key = track.key.clone();
                move |_, cx| actions::share_track(key.clone(), cx)
            });

        let owner = cx.entity().downgrade();
        // Material 3 Expressive phone player uses an editorial left-aligned title row with tonal trailing actions.
        let content = if skin::material() {
            let m3 = theme::m3(cx);
            let title_style = components::m3::TypeRole::HeadlineSmall.emphasized();
            let artist_style = components::m3::TypeRole::BodyLarge.baseline();
            let m3_marks = self
                .marks("sheet", true, Some(track), cx)
                .size(px(44.), GLYPH)
                .tone(IconTone::Soft)
                .share(true)
                .on_share({
                    let key = track.key.clone();
                    move |_, cx| actions::share_track(key.clone(), cx)
                });
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .w_full()
                                .truncate()
                                .text_size(title_style.size)
                                .line_height(title_style.line_height)
                                .font_weight(title_style.weight)
                                .text_color(m3.on_surface)
                                .child(SharedString::from(track.title.clone())),
                        )
                        .child(
                            div()
                                .w_full()
                                .truncate()
                                .text_size(artist_style.size)
                                .line_height(artist_style.line_height)
                                .text_color(m3.on_surface_variant)
                                .child(SharedString::from(track.artist.clone())),
                        ),
                )
                .child(m3_marks)
                .into_any_element()
        } else {
            v_flex()
                .w_full()
                .items_center()
                .gap_1()
                .child(title)
                .child(marks)
                .into_any_element()
        };
        div()
            .w_full()
            .child(content)
            .on_prepaint(move |bounds, window, cx| {
                owner
                    .update(cx, |this, cx| {
                        if this.phone_title != bounds.size.height {
                            this.phone_title = bounds.size.height;
                            cx.notify();
                            window.request_animation_frame();
                        }
                    })
                    .ok();
            })
    }

    /// Where else it can play, and the queue and lyrics, each shown in place of the artwork until tapped
    /// again. Sideways on a tablet one of them is always beside the artwork, so a tap only switches it.
    fn phone_tabs(&self, accent: Hsla, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let devices = self.devices_button(accent, cx);
        let wide = is_wide(cx);
        let showing = match wide {
            true => Some(self.phone_tab.unwrap_or_default()),
            false => self.phone_tab,
        };
        let material = skin::material();
        let m3 = theme::m3(cx);
        let tab = |id: &'static str, glyph: &'static str, tip: &'static str, tab: SheetTab| {
            IconButton::new(id, glyph)
                .size(TOUCH_TARGET)
                .glyph(GLYPH)
                .toggled(showing == Some(tab))
                .accent(accent)
                .tooltip(t(tip))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if material {
                        theme::mobile::haptic(theme::mobile::Haptic::SegmentTick, cx);
                    }
                    this.phone_tab = match wide {
                        true => Some(tab),
                        false => (this.phone_tab != Some(tab)).then_some(tab),
                    };
                    cx.notify();
                }))
        };

        // Material 3 Expressive floating bottom toolbar pill with labeled active pills for Queue & Lyrics.
        if material {
            let m3_accent = m3.with_accent(accent);
            let m3_tab =
                |id: &'static str, glyph: &'static str, label: &'static str, tab: SheetTab| {
                    let active = showing == Some(tab);
                    let fill = if active {
                        m3_accent.secondary_container
                    } else {
                        gpui_kit::transparent_black()
                    };
                    let ink = if active {
                        m3_accent.on_secondary_container
                    } else {
                        m3.on_surface_variant
                    };
                    h_flex()
                        .id(id)
                        .h(px(40.))
                        .px_4()
                        .gap_2()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(fill)
                        .text_color(ink)
                        .text_xs()
                        .font_weight(if active {
                            FontWeight::BOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .cursor_pointer()
                        .child(icons::icon(glyph).size(px(18.)).text_color(ink))
                        .child(t(label))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            theme::mobile::haptic(theme::mobile::Haptic::SegmentTick, cx);
                            this.phone_tab = match wide {
                                true => Some(tab),
                                false => (this.phone_tab != Some(tab)).then_some(tab),
                            };
                            cx.notify();
                        }))
                };
            return h_flex().w_full().justify_center().child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded_full()
                    .bg(m3.surface_container_high)
                    .shadow_md()
                    .children(devices)
                    .child(m3_tab(
                        "sheet-queue",
                        icons::LIST,
                        "up_next",
                        SheetTab::Queue,
                    ))
                    .child(m3_tab(
                        "sheet-lyrics",
                        icons::LYRICS,
                        "lyrics",
                        SheetTab::Lyrics,
                    )),
            );
        }
        let row = h_flex()
            .items_center()
            .children(devices)
            .child(tab("sheet-queue", icons::LIST, "up_next", SheetTab::Queue))
            .child(tab(
                "sheet-lyrics",
                icons::LYRICS,
                "lyrics",
                SheetTab::Lyrics,
            ));
        row.w_full().justify_around()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(metrics: TransportMetrics) -> Pixels {
        metrics.side * 2. + metrics.step * 2. + metrics.play + metrics.gap * 4.
    }

    #[test]
    fn a_360dp_phones_transport_fits_its_column() {
        for material in [false, true] {
            assert!(total(transport_for(px(320.), material)) <= px(320.));
        }
    }

    #[test]
    fn a_wide_column_keeps_the_full_gap() {
        assert_eq!(transport_for(px(600.), false).gap, px(12.));
    }
}
